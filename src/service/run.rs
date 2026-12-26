//! The service at work: one loop that everything comes to.

use crate::files::{self, Store};
use crate::machine::{allow_shutdown, battery, boot, disks, memory, Load};
use crate::net::{self, Link, News};
use crate::pipe;
use crate::power::Power;
use crate::scm;
use std::path::PathBuf;
use std::sync::mpsc::Sender;
use std::sync::OnceLock;
use std::time::Duration;
use tokio::sync::mpsc::{unbounded_channel, UnboundedReceiver, UnboundedSender};
use windows::core::{HSTRING, PWSTR};
use windows::Win32::Foundation::{ERROR_CALL_NOT_IMPLEMENTED, NO_ERROR};
use windows::Win32::System::Services::*;
use windows::Win32::System::SystemInformation::GetTickCount64;
use windows::Win32::UI::WindowsAndMessaging::{PBT_APMRESUMEAUTOMATIC, PBT_APMSUSPEND};
use windowsill::core::pc::{result, Facts, PcAction, Plan, Shared};
use windowsill::core::service::{self, Answer, Config, Order, DID_NOT_START, DONE, NAME, PIPE};

#[derive(Debug)]
pub enum Event {
    Order(Order, Sender<Answer>),
    Net(u64, News),
    /// The PC goes to sleep, or is awake again.
    Asleep(bool),
    Stop,
}

/// The first look at the load comes soon, the others are averages over this time.
const FIRST: u64 = 3_000;
const MEASURE: u64 = 30_000;

fn now() -> u64 {
    unsafe { GetTickCount64() }
}

struct Service {
    store: Store,
    power: Power,
    tell: UnboundedSender<Event>,
    config: Option<Config>,
    shared: Shared,
    link: Option<Link>,
    /// Counts the connections.
    run: u64,
    connected: bool,
    state: String,
    facts: Facts,
    load: Load,
    measure_at: u64,
    plan: Option<Plan>,
}

impl Service {
    fn new(store: Store, dry: bool, tell: UnboundedSender<Event>) -> Service {
        let mut s = Service {
            store,
            power: Power { dry },
            tell,
            config: None,
            shared: Config::default().shared(),
            link: None,
            run: 0,
            connected: false,
            state: String::new(),
            facts: Facts { boot: boot(), ..Default::default() },
            load: Load::new(),
            measure_at: now() + FIRST,
            plan: None,
        };
        s.look();
        s.use_config(s.store.load());
        s
    }

    fn use_config(&mut self, c: Option<Config>) {
        self.shared = c.clone().unwrap_or_default().shared();
        self.config = c;
        self.connect();
    }

    fn connect(&mut self) {
        self.run += 1;
        self.connected = false;
        self.state = if self.config.is_some() { service::CONNECTING } else { "Waiting for Windowsill to be connected to Home Assistant" }.into();
        self.link = self.config.clone().map(|c| net::open(self.run, c, self.tell.clone()));
    }

    /// (all but the loads, which take a while)
    fn look(&mut self) {
        self.facts.memory = memory();
        self.facts.disks = disks();
        (self.facts.battery, self.facts.charging) = battery();
    }

    fn report(&self) {
        if let Some(l) = self.link.as_ref().filter(|_| self.connected) {
            l.say(self.shared.message(&self.facts, self.plan.as_ref()));
        }
    }

    fn tick(&mut self) {
        let now = now();
        if now >= self.measure_at {
            self.measure_at = now + MEASURE;
            self.look();
            self.facts.cpu = self.load.cpu();
            self.facts.gpu = self.load.gpu();
            self.report();
        }
        if let Some(p) = self.plan.filter(|p| now >= p.at) {
            if matches!(p.action, PcAction::Sleep | PcAction::Hibernate) {
                self.plan = None;
                self.report();
                self.power.sleep(p.action);
            } else if now >= p.at + 60_000 {
                // (Windows has its own clock for a shutdown. It did not come: somebody called it off)
                self.plan = None;
                self.report();
            }
        }
    }

    /// Something Home Assistant wants.
    fn asked(&mut self, action: &str, data: &serde_json::Value) -> Result<(), String> {
        if action == "cancel" {
            return self.call_off();
        }
        let there = self.power.signed_in();
        let mut p = service::plan(&self.shared, action, data, there, now())?;
        self.call_off()?;
        p.ends = chrono::Utc::now().timestamp() + p.span as i64 / 1000;
        if matches!(p.action, PcAction::ShutDown | PcAction::Restart) {
            self.power.end(p.action, (p.span / 1000) as u32, p.force == Some(true))?;
        }
        log::info!("{:?} in {} s, somebody signed in: {there}", p.action, p.span / 1000);
        self.plan = Some(p);
        self.report();
        Ok(())
    }

    fn call_off(&mut self) -> Result<(), String> {
        if let Some(p) = self.plan.take() {
            let r = match p.action {
                PcAction::ShutDown | PcAction::Restart => self.power.call_off(),
                _ => Ok(()),
            };
            self.report();
            // (somebody at the PC may have been faster)
            if let Err(e) = r {
                log::info!("nothing to call off: {e}");
            }
        }
        Ok(())
    }

    fn order(&mut self, o: Order) -> Answer {
        let mut ok = true;
        match o {
            Order::Status => {}
            Order::Forget => {
                if self.config.is_some() {
                    log::info!("no longer paired");
                }
                let _ = self.call_off();
                self.store.forget();
                self.use_config(None);
            }
            Order::Set { config } if !config.is_good() => ok = false,
            Order::Set { config } => {
                if self.config.as_ref() != Some(&config) {
                    log::info!("the app tells: {config:?}");
                    if let Err(e) = self.store.save(&config) {
                        log::error!("cannot keep that: {e}");
                        ok = false;
                    }
                    let place = |c: &Config| (c.address.clone(), c.pc_id.clone(), c.key.clone(), c.certificates.clone());
                    if self.config.as_ref().map(place) == Some(place(&config)) {
                        self.shared = config.shared();
                        self.config = Some(config);
                        if self.plan.is_some_and(|p| !self.shared.allows(p.action)) {
                            let _ = self.call_off();
                        }
                        self.report();
                    } else {
                        self.use_config(Some(config));
                    }
                }
            }
        }
        Answer { ok, version: service::VERSION, set: self.config.is_some(), connected: self.connected, state: self.state.clone() }
    }

    fn news(&mut self, n: News) {
        match n {
            News::Online => {
                log::info!("connected");
                (self.connected, self.state) = (true, "Connected".into());
                self.report();
            }
            News::Offline(why) => {
                if self.state != why {
                    log::info!("not connected: {why}");
                }
                (self.connected, self.state) = (false, why);
            }
            News::Asked { seq, action, data } => {
                let r = self.asked(&action, &data);
                if let Err(e) = &r {
                    log::info!("asked to {action:?}: {e}");
                }
                if let Some(l) = &self.link {
                    l.say(result(seq, r.err().as_deref()));
                }
            }
            News::Unpaired => {
                self.order(Order::Forget);
                self.state = "Home Assistant no longer knows this PC".into();
            }
        }
    }
}

async fn work(folder: PathBuf, dry: bool, tell: UnboundedSender<Event>, mut events: UnboundedReceiver<Event>) {
    let mut s = Service::new(Store::new(folder), dry, tell);
    let mut tick = tokio::time::interval(Duration::from_secs(1));
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    loop {
        tokio::select! {
            e = events.recv() => match e {
                None | Some(Event::Stop) => break,
                Some(Event::Order(o, answer)) => {
                    let _ = answer.send(s.order(o));
                }
                Some(Event::Net(run, n)) if run == s.run => s.news(n),
                Some(Event::Net(..)) => {}
                Some(Event::Asleep(true)) => {
                    s.link = None;
                    s.run += 1;
                    s.connected = false;
                }
                Some(Event::Asleep(false)) => {
                    s.measure_at = now() + FIRST;
                    s.load = Load::new();
                    s.connect();
                }
            },
            _ = tick.tick() => s.tick(),
        }
    }
    // (so that Home Assistant hears it at once)
    s.link = None;
    tokio::time::sleep(Duration::from_millis(400)).await;
}

/// Works until it is stopped. `ready` is called once the app can reach it.
fn run(folder: PathBuf, pipe: &str, me: &str, owner: &str, dry: bool, channel: (UnboundedSender<Event>, UnboundedReceiver<Event>), ready: impl FnOnce()) -> anyhow::Result<()> {
    files::log_to(&folder);
    log::info!("service {} of Windowsill {} starting, somebody signed in: {}", service::VERSION, windowsill::VERSION, Power { dry }.signed_in());
    match unsafe { allow_shutdown() } {
        Ok(()) => log::info!("it has the right to shut down"),
        Err(e) => log::error!("it may not shut down: {e}"),
    }
    let (tx, rx) = channel;
    let done = pipe::listen(pipe, me, owner, tx.clone()).and_then(|_| {
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build()?;
        ready();
        rt.block_on(work(folder, dry, tx, rx));
        rt.shutdown_background();
        Ok(())
    });
    match &done {
        Ok(()) => log::info!("stopped"),
        Err(e) => log::error!("cannot work: {e}"),
    }
    done
}

/// An ordinary program with its own folder and pipe, which never shuts anything down.
pub fn to_try(folder: PathBuf, pipe: &str) -> i32 {
    let _ = std::fs::create_dir_all(&folder);
    let Ok(me) = scm::user() else { return 1 };
    run(folder, pipe, &me, &me, true, unbounded_channel(), || {}).map_or(1, |_| DONE)
}

static TELL: OnceLock<UnboundedSender<Event>> = OnceLock::new();

pub fn as_service() -> i32 {
    let mut name: Vec<u16> = NAME.encode_utf16().chain([0]).collect();
    let table = [SERVICE_TABLE_ENTRYW { lpServiceName: PWSTR(name.as_mut_ptr()), lpServiceProc: Some(service_main) }, SERVICE_TABLE_ENTRYW::default()];
    match unsafe { StartServiceCtrlDispatcherW(table.as_ptr()) } {
        Ok(()) => DONE,
        Err(_) => DID_NOT_START,
    }
}

fn say(h: SERVICE_STATUS_HANDLE, state: SERVICE_STATUS_CURRENT_STATE, error: u32) {
    let accepts = if state == SERVICE_RUNNING { SERVICE_ACCEPT_STOP | SERVICE_ACCEPT_SHUTDOWN | SERVICE_ACCEPT_POWEREVENT } else { 0 };
    let s = SERVICE_STATUS {
        dwServiceType: SERVICE_WIN32_OWN_PROCESS,
        dwCurrentState: state,
        dwControlsAccepted: accepts,
        dwWin32ExitCode: error,
        dwWaitHint: if state == SERVICE_START_PENDING { 10_000 } else { 0 },
        ..Default::default()
    };
    unsafe {
        let _ = SetServiceStatus(h, &s);
    }
}

unsafe extern "system" fn control(what: u32, kind: u32, _: *mut core::ffi::c_void, _: *mut core::ffi::c_void) -> u32 {
    let event = match what {
        SERVICE_CONTROL_STOP | SERVICE_CONTROL_SHUTDOWN => Event::Stop,
        SERVICE_CONTROL_POWEREVENT if kind == PBT_APMSUSPEND => Event::Asleep(true),
        SERVICE_CONTROL_POWEREVENT if kind == PBT_APMRESUMEAUTOMATIC => Event::Asleep(false),
        SERVICE_CONTROL_POWEREVENT | SERVICE_CONTROL_INTERROGATE => return NO_ERROR.0,
        _ => return ERROR_CALL_NOT_IMPLEMENTED.0,
    };
    if let Some(t) = TELL.get() {
        let _ = t.send(event);
    }
    NO_ERROR.0
}

unsafe extern "system" fn service_main(_: u32, _: *mut PWSTR) {
    let (tx, rx) = unbounded_channel();
    let _ = TELL.set(tx.clone());
    let Ok(h) = RegisterServiceCtrlHandlerExW(&HSTRING::from(NAME), Some(control), None) else { return };
    say(h, SERVICE_START_PENDING, 0);
    let r = (|| {
        let folder = std::env::current_exe()?.parent().map(|p| p.join("data")).unwrap_or_default();
        let owner = scm::installed().ok_or_else(|| anyhow::anyhow!("it is not installed properly"))?.owner;
        run(folder, PIPE, &crate::install::service_sid()?, &owner, false, (tx, rx), || say(h, SERVICE_RUNNING, 0))
    })();
    // (after an error Windows starts it again)
    say(h, SERVICE_STOPPED, r.is_err() as u32);
}
