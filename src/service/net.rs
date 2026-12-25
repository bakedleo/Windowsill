//! The connection of the service to Home Assistant. It is there all the time: Home Assistant itself listens to the
//! app as long as that is connected too.

use crate::run::Event;
use crate::tls::{self, PinState};
use futures_util::{SinkExt, StreamExt};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::sync::mpsc::{unbounded_channel, UnboundedReceiver, UnboundedSender};
use tokio::time::timeout;
use tokio_tungstenite::tungstenite::{self, protocol::WebSocketConfig, Message};
use tokio_tungstenite::Connector;
use windowsill::core::protocol::{self, FromHome, WS_PATH};
use windowsill::core::service::{auth, Config};

#[derive(Debug)]
pub enum News {
    Online,
    /// Not connected, and why.
    Offline(String),
    Asked {
        seq: i64,
        action: String,
        data: serde_json::Value,
    },
    /// Home Assistant does not take this PC any more.
    Unpaired,
}

/// Dropping it ends the connection.
pub struct Link(UnboundedSender<String>);

impl Link {
    pub fn say(&self, text: String) {
        let _ = self.0.send(text);
    }
}

/// `run` comes back with all it tells, to know what is of an earlier connection.
pub fn open(run: u64, c: Config, tell: UnboundedSender<Event>) -> Link {
    let (tx, rx) = unbounded_channel();
    tokio::spawn(keep(c, rx, move |n| {
        let _ = tell.send(Event::Net(run, n));
    }));
    Link(tx)
}

enum End {
    Dropped,
    Unpaired,
    /// Tried again after a while.
    Failed(String, Option<Duration>),
}

fn failed(why: impl Into<String>) -> End {
    End::Failed(why.into(), None)
}

async fn keep(c: Config, mut rx: UnboundedReceiver<String>, tell: impl Fn(News)) {
    let pins = Arc::new(Mutex::new(PinState { trust_new: false, pinned: c.certificates.clone().into_iter().collect() }));
    let tls = tls::pinned_config(pins);
    let mut tries = 0usize;
    loop {
        let begin = Instant::now();
        let (why, wait) = match session(&c, tls.clone(), &mut rx, &tell).await {
            End::Dropped => return,
            End::Unpaired => return tell(News::Unpaired),
            End::Failed(why, wait) => (why, wait),
        };
        tell(News::Offline(why));
        tries = if begin.elapsed() > Duration::from_secs(60) { 0 } else { tries + 1 };
        let wait = wait.unwrap_or(Duration::from_secs([1, 2, 4, 8, 15, 30][tries.min(5)]));
        let until = tokio::time::Instant::now() + wait;
        // (what is said while there is no connection is not said later)
        loop {
            match tokio::time::timeout_at(until, rx.recv()).await {
                Ok(None) => return,
                Ok(Some(_)) => {}
                Err(_) => break,
            }
        }
    }
}

/// Home Assistant pings every 25 seconds.
const SILENCE: Duration = Duration::from_secs(65);

async fn session(c: &Config, tls: Arc<rustls::ClientConfig>, rx: &mut UnboundedReceiver<String>, tell: &impl Fn(News)) -> End {
    let Some(address) = windowsill::core::address::parse(&c.address) else {
        return failed("The address cannot be read");
    };
    // (nothing long comes for the service)
    let limits = WebSocketConfig { max_message_size: Some(1 << 20), max_frame_size: Some(1 << 20), ..Default::default() };
    let connect = tokio_tungstenite::connect_async_tls_with_config(address.ws_url(WS_PATH), Some(limits), true, Some(Connector::Rustls(tls)));
    let mut ws = match timeout(Duration::from_secs(12), connect).await {
        Err(_) => return failed("Home Assistant does not answer"),
        Ok(Err(e)) => return failed(explain(&e)),
        Ok(Ok((ws, _))) => ws,
    };
    if ws.send(Message::Text(auth(&c.pc_id, &c.key))).await.is_err() {
        return failed("The connection broke off");
    }
    let mut online = false;
    loop {
        tokio::select! {
            said = rx.recv() => match said {
                None => {
                    let _ = timeout(Duration::from_millis(300), ws.close(None)).await;
                    return End::Dropped;
                }
                Some(text) if online => {
                    if !matches!(timeout(Duration::from_secs(10), ws.send(Message::Text(text))).await, Ok(Ok(()))) {
                        return failed("The connection broke off");
                    }
                }
                Some(_) => {}
            },
            msg = timeout(SILENCE, ws.next()) => {
                let text = match msg {
                    Err(_) => return failed("Home Assistant stopped answering"),
                    // (one from before the service hangs up on a greeting it does not know)
                    Ok(None) | Ok(Some(Ok(Message::Close(_)))) if !online => {
                        return End::Failed("The Windowsill integration in Home Assistant needs an update first".into(), Some(Duration::from_secs(120)));
                    }
                    Ok(None) | Ok(Some(Err(_))) | Ok(Some(Ok(Message::Close(_)))) => return failed("Home Assistant closed the connection"),
                    Ok(Some(Ok(Message::Text(text)))) => text,
                    Ok(Some(Ok(_))) => continue,
                };
                match protocol::read(&text) {
                    Some(FromHome::AuthOk { .. }) => {
                        online = true;
                        tell(News::Online);
                    }
                    Some(FromHome::AuthInvalid { reason, .. }) => {
                        return match reason.as_str() {
                            "not_paired" => End::Unpaired,
                            "version" => End::Failed("The versions of Windowsill and its integration do not match".into(), Some(Duration::from_secs(300))),
                            _ => failed("Windowsill is still starting in Home Assistant"),
                        };
                    }
                    Some(FromHome::Bye { reason }) => {
                        return match reason.as_str() {
                            "removed" => End::Unpaired,
                            "replaced" => End::Failed("Another PC took over the connection".into(), Some(Duration::from_secs(120))),
                            _ => End::Failed("Home Assistant is restarting".into(), Some(Duration::from_secs(5))),
                        };
                    }
                    Some(FromHome::PcCommand { seq, action, data }) if online => tell(News::Asked { seq, action, data }),
                    Some(_) => {}
                    None => return failed("Home Assistant sent something unreadable"),
                }
            }
        }
    }
}

fn explain(e: &tungstenite::Error) -> String {
    let text = e.to_string();
    match e {
        tungstenite::Error::Http(r) if r.status().as_u16() == 404 => "Home Assistant answers, but Windowsill is not installed there".into(),
        tungstenite::Error::Http(r) => format!("Home Assistant answered with error {}", r.status().as_u16()),
        _ if text.contains(tls::UNKNOWN_CERT) || text.contains(tls::CHANGED_CERT) => "Home Assistant's certificate is not the one from when this PC was paired".into(),
        _ => "Home Assistant cannot be reached".into(),
    }
}
