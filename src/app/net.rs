//! The connection to Home Assistant: pairing, and the WebSocket that stays open.

use crate::app::pictures::{self, Art};
use crate::app::tls::{self, PinState};
use crate::app::ui_queue::{post, Cmd};
use futures_util::{SinkExt, StreamExt};
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::sync::mpsc::{unbounded_channel, UnboundedReceiver, UnboundedSender};
use tokio::time::timeout;
use tokio_tungstenite::tungstenite::{self, Message};
use tokio_tungstenite::Connector;
use windowsill::core::address::Address;
use windowsill::core::protocol::{self, FromHome, PairRefused, PairRequest, Paired, PAIR_PATH, PROTOCOL, WS_PATH};

#[derive(Debug)]
pub enum NetMsg {
    Online {
        home: String,
        /// The version of the integration.
        version: String,
    },
    Message(FromHome),
    /// The cover asked for; None when it cannot be read.
    Picture {
        id: String,
        picture: String,
        art: Option<Arc<Art>>,
    },
    /// Of what a camera sees: the number of the watch, the kind and what it holds.
    Film {
        seq: u32,
        kind: u8,
        data: Vec<u8>,
    },
    /// Not connected, and why. It is tried again by itself.
    Offline(String),
    /// Home Assistant does not take this PC (any more). Not tried again.
    Unpaired,
}

#[derive(Debug)]
pub struct PairDone {
    pub key: String,
    pub home: String,
    pub certificates: BTreeMap<String, String>,
}

enum ToHome {
    Say(String),
    /// A piece of what is spoken to the assistant; an empty one is the end.
    Sound(Vec<u8>),
    /// Do not wait for the next try.
    Now,
}

/// An open or opening connection; dropping it ends it.
pub struct Link {
    tx: UnboundedSender<ToHome>,
}

impl Link {
    pub fn say(&self, text: String) {
        let _ = self.tx.send(ToHome::Say(text));
    }
    /// For the thread of the microphone.
    pub fn sounds(&self) -> Sounds {
        Sounds(self.tx.clone())
    }
    pub fn try_now(&self) {
        let _ = self.tx.send(ToHome::Now);
    }
}

pub struct Sounds(UnboundedSender<ToHome>);

impl Sounds {
    pub fn send(&self, piece: Vec<u8>) {
        let _ = self.0.send(ToHome::Sound(piece));
    }
}

pub struct Target {
    pub address: Address,
    pub pc_id: String,
    pub key: String,
    pub certificates: BTreeMap<String, String>,
}

pub fn open(rt: &tokio::runtime::Runtime, run: u64, target: Target) -> Link {
    let (tx, rx) = unbounded_channel();
    rt.spawn(keep(run, target, rx));
    Link { tx }
}

/// The made-up home of --demo, in place of a connection.
pub fn demo(rt: &tokio::runtime::Runtime, run: u64) -> Link {
    let (tx, mut rx) = unbounded_channel();
    rt.spawn(async move {
        let mut home = windowsill::core::demo::Demo::default();
        let say = move |msg| post(Cmd::Net { run, msg });
        let begin = Instant::now();
        let mut watches: std::collections::HashMap<u64, tokio::task::JoinHandle<()>> = Default::default();
        say(NetMsg::Online { home: windowsill::core::demo::HOME.into(), version: windowsill::VERSION.into() });
        say(NetMsg::Message(home.everything()));
        say(NetMsg::Message(FromHome::Assist { on: true, voice: true, speaks: true }));
        while let Some(m) = rx.recv().await {
            if let ToHome::Say(text) = m {
                if let Some((id, picture)) = home.picture(&text) {
                    let art = Some(Arc::new(pictures::made_up(&picture)));
                    say(NetMsg::Picture { id, picture, art });
                    continue;
                }
                let v: serde_json::Value = serde_json::from_str(&text).unwrap_or_default();
                let id = v["id"].as_str().unwrap_or("").to_string();
                if v["type"] == "picture" && id.starts_with("camera.") {
                    let art = Some(Arc::new(Art::new(pictures::porch(begin.elapsed().as_secs_f32()))));
                    say(NetMsg::Picture { id, picture: protocol::CAMERA.into(), art });
                    continue;
                }
                if let Some(seq) = v["seq"].as_u64().filter(|_| v["type"] == "speak") {
                    // (a made-up home has no voice: Windows takes over)
                    say(NetMsg::Film { seq: seq as u32, kind: protocol::SAID, data: vec![0] });
                    continue;
                }
                if let Some(seq) = v["seq"].as_u64().filter(|_| v["type"] == "watch") {
                    if let Some(w) = watches.remove(&seq) {
                        w.abort();
                    }
                    if v["stop"] != true {
                        let film = move |kind, data| say(NetMsg::Film { seq: seq as u32, kind, data });
                        watches.insert(seq, tokio::spawn(made_up_film(begin, v["video"] == true, film)));
                    }
                    continue;
                }
                // (about as long as a light takes)
                tokio::time::sleep(Duration::from_millis(120)).await;
                for a in home.answer(&text) {
                    // (about as long as somebody speaks, and as an assistant thinks)
                    let wait = match &a {
                        FromHome::AssistEvent(n) if n.event == "listened" => 2200,
                        FromHome::AssistEvent(_) => 500,
                        _ => 0,
                    };
                    tokio::time::sleep(Duration::from_millis(wait)).await;
                    say(NetMsg::Message(a));
                }
            }
        }
    });
    Link { tx }
}

/// What the camera of the demo sees: drawn, or a recorded one from the file in WINDOWSILL_FILM (each part its
/// kind, its length and what it holds).
async fn made_up_film(begin: Instant, video: bool, film: impl Fn(u8, Vec<u8>)) {
    if let Some(all) = std::env::var_os("WINDOWSILL_FILM").filter(|_| video).and_then(|f| std::fs::read(f).ok()) {
        let mut at = 0;
        while let Some(head) = all.get(at..at + 5) {
            let len = u32::from_le_bytes([head[1], head[2], head[3], head[4]]) as usize;
            let Some(data) = all.get(at + 5..at + 5 + len) else { return };
            film(head[0], data.to_vec());
            at += 5 + len;
        }
        return;
    }
    tokio::time::sleep(Duration::from_millis(700)).await;
    loop {
        let mut png = std::io::Cursor::new(vec![]);
        if pictures::porch(begin.elapsed().as_secs_f32()).write_to(&mut png, image::ImageFormat::Png).is_ok() {
            film(3, png.into_inner());
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

/// Why a connection ended.
enum End {
    /// The app let go of it.
    Dropped,
    Unpaired,
    /// Try again after a while.
    Failed {
        why: String,
        wait: Option<Duration>,
    },
}

fn failed(why: impl Into<String>) -> End {
    End::Failed { why: why.into(), wait: None }
}

async fn keep(run: u64, t: Target, mut rx: UnboundedReceiver<ToHome>) {
    let pins = Arc::new(Mutex::new(PinState { trust_new: false, pinned: t.certificates.clone().into_iter().collect() }));
    let tls = tls::pinned_config(pins);
    let mut tries = 0usize;
    loop {
        let begin = Instant::now();
        let (why, wait) = match session(run, &t, tls.clone(), &mut rx).await {
            End::Dropped => return,
            End::Unpaired => {
                post(Cmd::Net { run, msg: NetMsg::Unpaired });
                return;
            }
            End::Failed { why, wait } => (why, wait),
        };
        log::info!("not connected: {why}");
        post(Cmd::Net { run, msg: NetMsg::Offline(why) });
        tries = if begin.elapsed() > Duration::from_secs(60) { 0 } else { tries + 1 };
        let wait = wait.unwrap_or(Duration::from_secs([1, 2, 4, 8, 15, 30][tries.min(5)]));
        let until = tokio::time::Instant::now() + wait;
        loop {
            match tokio::time::timeout_at(until, rx.recv()).await {
                Ok(None) => return,
                // (what was asked while there was no connection is not done later)
                Ok(Some(ToHome::Say(_) | ToHome::Sound(_))) => {}
                Ok(Some(ToHome::Now)) => {
                    tries = 0;
                    break;
                }
                Err(_) => break,
            }
        }
    }
}

/// Home Assistant pings every 25 seconds.
const SILENCE: Duration = Duration::from_secs(65);

async fn session(run: u64, t: &Target, tls: Arc<rustls::ClientConfig>, rx: &mut UnboundedReceiver<ToHome>) -> End {
    let url = t.address.ws_url(WS_PATH);
    let connect = tokio_tungstenite::connect_async_tls_with_config(url, None, true, Some(Connector::Rustls(tls)));
    let mut ws = match timeout(Duration::from_secs(12), connect).await {
        Err(_) => return failed("Home Assistant does not answer"),
        Ok(Err(e)) => return failed(explain_ws(&e)),
        Ok(Ok((ws, _))) => ws,
    };
    if ws.send(Message::Text(protocol::auth(&t.pc_id, &t.key))).await.is_err() {
        return failed("The connection broke off");
    }
    let mut online = false;
    let mut pieces = protocol::Pieces::default();
    loop {
        tokio::select! {
            order = rx.recv() => match order {
                None => {
                    let _ = timeout(Duration::from_millis(300), ws.close(None)).await;
                    return End::Dropped;
                }
                Some(order) if online => {
                    let message = match order {
                        ToHome::Say(text) => Message::Text(text),
                        ToHome::Sound(piece) => Message::Binary(piece),
                        ToHome::Now => continue,
                    };
                    if !matches!(timeout(Duration::from_secs(10), ws.send(message)).await, Ok(Ok(()))) {
                        return failed("The connection broke off");
                    }
                }
                Some(_) => {}
            },
            msg = timeout(SILENCE, ws.next()) => {
                let text = match msg {
                    Err(_) => return failed("Home Assistant stopped answering"),
                    Ok(None) | Ok(Some(Err(_))) | Ok(Some(Ok(Message::Close(_)))) => return failed("Home Assistant closed the connection"),
                    Ok(Some(Ok(Message::Text(text)))) => text,
                    Ok(Some(Ok(Message::Binary(piece)))) => {
                        if let Some((seq, kind, data)) = pieces.add(&piece) {
                            post(Cmd::Net { run, msg: NetMsg::Film { seq, kind, data } });
                        }
                        continue;
                    }
                    Ok(Some(Ok(_))) => continue,
                };
                match protocol::read(&text) {
                    Some(FromHome::AuthOk { home, integration_version, .. }) => {
                        log::info!("connected (integration {integration_version})");
                        online = true;
                        post(Cmd::Net { run, msg: NetMsg::Online { home, version: integration_version } });
                    }
                    Some(FromHome::AuthInvalid { reason, protocol, integration_version }) => {
                        return match reason.as_str() {
                            "not_paired" => End::Unpaired,
                            "version" => End::Failed { why: version_text(protocol, integration_version.as_deref()), wait: Some(Duration::from_secs(300)) },
                            _ => failed("Windowsill is still starting in Home Assistant"),
                        };
                    }
                    Some(FromHome::Bye { reason }) => {
                        return match reason.as_str() {
                            "removed" => End::Unpaired,
                            // taking the connection back at once would only throw the other one out again
                            "replaced" => End::Failed { why: "Another copy of Windowsill took over the connection".into(), wait: Some(Duration::from_secs(120)) },
                            _ => End::Failed { why: "Home Assistant is restarting".into(), wait: Some(Duration::from_secs(5)) },
                        };
                    }
                    Some(FromHome::Unknown) => {}
                    // (reading it takes a moment: not on the thread that draws)
                    Some(FromHome::Picture { id, picture, data }) => {
                        let art = pictures::read(&data).map(Arc::new);
                        post(Cmd::Net { run, msg: NetMsg::Picture { id, picture, art } });
                    }
                    Some(m) => post(Cmd::Net { run, msg: NetMsg::Message(m) }),
                    None => return failed("Home Assistant sent something unreadable"),
                }
            }
        }
    }
}

fn version_text(theirs: Option<u32>, version: Option<&str>) -> String {
    let which = if theirs.unwrap_or(0) > PROTOCOL { "this app" } else { "the Windowsill integration in Home Assistant" };
    format!("The versions do not match: update {which} (app {}, integration {})", windowsill::VERSION, version.unwrap_or("unknown"))
}

const NOT_THERE: &str = "Home Assistant answers, but Windowsill is not installed there";

fn explain_ws(e: &tungstenite::Error) -> String {
    match e {
        tungstenite::Error::Http(r) if r.status().as_u16() == 404 => NOT_THERE.into(),
        tungstenite::Error::Http(r) if r.status().is_redirection() => redirected(r.headers().get("location").and_then(|l| l.to_str().ok())),
        tungstenite::Error::Http(r) => format!("Home Assistant answered with error {}", r.status().as_u16()),
        e => explain(&format!("{e}")),
    }
}

fn redirected(to: Option<&str>) -> String {
    match to.and_then(windowsill::core::address::parse) {
        Some(a) => format!("That address leads on to {}. Enter that one", a.url()),
        None => "That address leads on to another one".into(),
    }
}

/// Network errors in words. The raw text goes to the log.
fn explain(raw: &str) -> String {
    log::info!("connection error: {raw}");
    let r = raw.to_ascii_lowercase();
    if raw.contains(tls::UNKNOWN_CERT) || raw.contains(tls::CHANGED_CERT) {
        "The certificate is not the one from when this PC was paired. If you changed it yourself, pair again".into()
    } else if r.contains("corrupt message") || r.contains("invalidcontenttype") {
        "That address does not use https. Try it with http:// in front".into()
    } else if r.contains("certificate") {
        "The certificate of that address is not valid".into()
    } else if r.contains("no such host") || r.contains("11001") || r.contains("11004") || r.contains("dns") || r.contains("11002") {
        "No device with that name was found".into()
    } else if r.contains("10061") || r.contains("refused") {
        "Nothing answers at that address and port".into()
    } else {
        "Home Assistant cannot be reached".into()
    }
}

/// Trades a code for this PC's key.
pub fn pair(rt: &tokio::runtime::Runtime, address: Address, code: String, pc_id: String, name: String) {
    rt.spawn(async move {
        let result = pair_inner(&address, &code, &pc_id, &name).await;
        post(Cmd::Paired { address: address.url(), result });
    });
}

async fn pair_inner(address: &Address, code: &str, pc_id: &str, name: &str) -> Result<PairDone, String> {
    let pins = Arc::new(Mutex::new(PinState { trust_new: true, ..Default::default() }));
    let tls = Arc::unwrap_or_clone(tls::pinned_config(pins.clone()));
    let client = reqwest::Client::builder()
        .use_preconfigured_tls(tls)
        .user_agent(format!("Windowsill/{}", windowsill::VERSION))
        .redirect(reqwest::redirect::Policy::none())
        .connect_timeout(Duration::from_secs(10))
        .timeout(Duration::from_secs(20))
        .build()
        .map_err(|e| e.to_string())?;
    let body = PairRequest { protocol: PROTOCOL, app_version: windowsill::VERSION, code, pc_id, name };
    let r = client.post(format!("{}{PAIR_PATH}", address.url())).json(&body).send().await.map_err(|e| {
        if e.is_timeout() {
            "Home Assistant does not answer".to_string()
        } else {
            explain(&format!("{:#}", anyhow::Error::from(e)))
        }
    })?;
    let status = r.status();
    if status.is_redirection() {
        return Err(redirected(r.headers().get("location").and_then(|l| l.to_str().ok())));
    }
    if status.is_success() {
        let p: Paired = r.json().await.map_err(|_| "Something else than Home Assistant answers there".to_string())?;
        let certificates = pins.lock().unwrap().pinned.clone().into_iter().collect();
        return Ok(PairDone { key: p.key, home: p.home, certificates });
    }
    let refused: PairRefused = r.json().await.unwrap_or_default();
    Err(match (status.as_u16(), refused.error.as_str()) {
        (_, "bad_code") => "That code is wrong or has expired. Home Assistant shows a new one under Add PC".into(),
        (_, "version") => version_text(None, refused.integration_version.as_deref()),
        (_, "not_ready") => "Windowsill is not set up in Home Assistant yet, or is still starting".into(),
        (404, _) => NOT_THERE.into(),
        (s, _) => format!("Home Assistant answered with error {s}"),
    })
}
