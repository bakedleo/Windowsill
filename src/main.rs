#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
//! Windowsill: rooms from Home Assistant in the Windows notification area.

#[cfg(not(windows))]
fn main() {
    eprintln!("Windowsill runs on Windows only.");
}

#[cfg(windows)]
slint::include_modules!();

#[cfg(windows)]
mod app {
    pub mod assistant;
    pub mod auto;
    pub mod autoedit;
    pub mod board;
    pub mod boarddraw;
    pub mod bubble;
    pub mod buttons;
    pub mod camera;
    pub mod camwin;
    pub mod cards;
    pub mod decoder;
    pub mod designer;
    pub mod ears;
    pub mod faces;
    pub mod field;
    pub mod film;
    pub mod frame;
    pub mod gdi;
    pub mod graph;
    pub mod hand;
    pub mod lists;
    pub mod live;
    pub mod look;
    pub mod machine;
    pub mod media;
    pub mod net;
    pub mod notes;
    pub mod notify;
    pub mod numbers;
    pub mod nvidia;
    pub mod out;
    pub mod paint;
    pub mod panel;
    pub mod pc;
    pub mod pctiles;
    pub mod picture;
    pub mod pictures;
    pub mod popupstack;
    pub mod programs;
    pub mod scm;
    pub mod service;
    pub mod setup;
    pub mod sheet;
    pub mod shortcuts;
    pub mod slotmark;
    pub mod sound;
    pub mod state;
    pub mod styles;
    pub mod sys;
    pub mod text;
    pub mod theme;
    pub mod tiles;
    pub mod timing;
    pub mod tls;
    pub mod tray;
    pub mod ui;
    pub mod ui_queue;
    pub mod updater;
    pub mod voice;
    pub mod weather;
    pub mod wol;
}

#[cfg(windows)]
fn main() {
    use app::state::{App, Args};
    use app::ui_queue::{push, set_handler, Cmd};
    use std::cell::RefCell;
    use std::rc::Rc;
    use std::sync::Arc;
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::{GetLastError, ERROR_ALREADY_EXISTS, LPARAM, WPARAM};
    use windows::Win32::System::Threading::{CreateMutexW, GetCurrentProcess, TerminateProcess};
    use windows::Win32::UI::HiDpi::{SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2};
    use windows::Win32::UI::WindowsAndMessaging::{AllowSetForegroundWindow, FindWindowW, PostMessageW, ASFW_ANY};

    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
    if std::env::args().any(|a| a == "--demo") {
        app::sys::start_demo();
    }
    app::sys::init_logging();
    // A panic on the UI thread would otherwise leave the process hanging on its way out
    // (seen with the window system's event loop); log it and end the process outright.
    let default_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        log::error!("crash: {info}");
        default_hook(info);
        if std::thread::current().name() == Some("main") {
            log::logger().flush();
            unsafe {
                let _ = TerminateProcess(GetCurrentProcess(), 3);
            }
        }
    }));

    let mut args = Args { after_update: None };
    let mut open_settings = false;
    let mut script = String::new();
    let mut argv = std::env::args().skip(1);
    while let Some(a) = argv.next() {
        match a.as_str() {
            "--after-update" => args.after_update = argv.next().and_then(|p| p.parse().ok()),
            "--autostart" => {}
            "--settings" => open_settings = true,
            // (seen to already)
            "--demo" => {}
            "--script" => script = argv.next().unwrap_or_default(),
            other => log::warn!("unknown argument {other}"),
        }
    }
    log::info!("Windowsill {} starting (after_update={:?})", windowsill::VERSION, args.after_update);

    // One Windowsill per user session. A second start opens Settings in the first one. An update
    // hand-over shares the mutex with the old process.
    unsafe {
        // (a copy with its own folders is a test copy, and runs beside the real one)
        let name = app::sys::wide(&format!("Local\\WindowsillSingleInstance{}", app::sys::copy_name()));
        let one = CreateMutexW(None, false, PCWSTR(name.as_ptr()));
        if GetLastError() == ERROR_ALREADY_EXISTS && args.after_update.is_none() {
            let (cls, title) = (app::sys::wide(app::tray::CLASS), app::sys::wide(&app::tray::title()));
            if let Ok(h) = FindWindowW(PCWSTR(cls.as_ptr()), PCWSTR(title.as_ptr())) {
                // this start has the right to the foreground; the running one needs it
                let _ = AllowSetForegroundWindow(ASFW_ANY);
                let _ = PostMessageW(h, app::tray::WM_SHOW_SETTINGS, WPARAM(0), LPARAM(0));
            }
            log::info!("already running; asked it to open Settings");
            return;
        }
        std::mem::forget(one);
    }
    if !app::sys::is_demo() {
        app::updater::cleanup_old();
        app::updater::cleanup_licences();
        app::sys::name_the_exe();
        app::sys::sync_installed_version();
    }
    app::paint::startup();

    let rt = Arc::new(tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().thread_name("windowsill-net").build().expect("tokio runtime"));
    app::tray::create();
    let first_run = !app::sys::config_dir().join("settings.json").exists();
    let state = Rc::new(RefCell::new(App::new(rt.clone(), args)));
    {
        let st = state.clone();
        set_handler(Box::new(move |c| {
            if let Ok(mut a) = st.try_borrow_mut() {
                a.handle(c);
            } else {
                // a nested message loop while handling: try again shortly
                slint::Timer::single_shot(std::time::Duration::from_millis(15), move || push(c));
            }
        }));
    }
    if !app::sys::is_demo() {
        app::shortcuts::sync(app::theme::icon());
    }
    // Only now: what the network says before the event loop runs would be lost, and a home in the same
    // network answers within milliseconds.
    slint::Timer::single_shot(std::time::Duration::ZERO, || push(Cmd::Connect));
    app::pc::start();
    let tick = slint::Timer::default();
    tick.start(slint::TimerMode::Repeated, std::time::Duration::from_millis(250), || push(Cmd::Tick));
    if app::sys::is_demo() && !open_settings {
        slint::Timer::single_shot(std::time::Duration::from_millis(500), || push(Cmd::TrayClick));
    } else if first_run || open_settings {
        slint::Timer::single_shot(std::time::Duration::from_millis(300), || push(Cmd::ShowSettings));
    }
    run_script(&script, &state);

    if let Err(e) = slint::run_event_loop_until_quit() {
        log::error!("event loop: {e}");
    }
    state.borrow_mut().shutdown();
    log::info!("Windowsill stopped");
    drop(state);
    app::sys::closing("network");
    if let Ok(rt) = Arc::try_unwrap(rt) {
        rt.shutdown_timeout(std::time::Duration::from_millis(500));
    }
    app::sys::end_process();
}

/// Test hook: `--script "2000:trayclick;4000:press=2;6000:quit"` does these things at the given
/// times (ms after start), so that menus and windows can be checked without clicking.
#[cfg(windows)]
fn run_script(script: &str, state: &std::rc::Rc<std::cell::RefCell<app::state::App>>) {
    use app::ui_queue::{push, Cmd};
    use windowsill::core::settings::Bar;
    for step in script.split(';').filter(|s| !s.trim().is_empty()) {
        let Some((at, action)) = step.split_once(':') else {
            continue;
        };
        let Ok(at) = at.trim().parse::<u64>() else {
            continue;
        };
        let (name, arg) = action.split_once('=').unwrap_or((action, ""));
        let (name, arg) = (name.trim().to_string(), arg.trim().to_string());
        let number = arg.parse::<u32>().unwrap_or(0);
        let state = state.clone();
        slint::Timer::single_shot(std::time::Duration::from_millis(at), move || {
            match name.as_str() {
                "trayclick" => push(Cmd::TrayClick),
                "shortcut" => push(Cmd::Shortcut(number)),
                "press" => app::panel::press(number as usize),
                "settings" => state.borrow_mut().open_settings(Some(number as i32)),
                // address|code|name
                "pair" => {
                    if let (Some(w), [a, c, n]) = (&state.borrow().settings_win, &arg.split('|').collect::<Vec<_>>()[..]) {
                        w.set_address((*a).into());
                        w.set_code((*c).into());
                        w.set_pc_name((*n).into());
                        push(Cmd::Ui(app::ui::UiAct::Pair));
                    }
                }
                // a request as from Home Assistant: name|data
                "pc" => {
                    let (what, data) = arg.split_once('|').unwrap_or((&arg, "{}"));
                    let data = serde_json::from_str(data).unwrap_or_default();
                    push(Cmd::PcAsked { seq: 0, action: what.into(), data });
                }
                // one of the app itself: title|text|what a click is
                "report" => {
                    if let [title, text, launch] = arg.split('|').collect::<Vec<_>>()[..] {
                        state.borrow_mut().report(title, text, launch);
                    }
                }
                "ring" => state.borrow_mut().ring_card("t", "Pasta timer", "Time is up. It is 6:42 PM.", "Pasta"),
                // where notifications are: the corner's number, the columns
                "notes" => {
                    let n: Vec<usize> = arg.split(',').filter_map(|n| n.parse().ok()).collect();
                    if let [corner, columns] = n[..] {
                        let mut s = state.borrow_mut();
                        s.settings.notes.corner = windowsill::core::stack::Corner::ALL[corner];
                        s.settings.notes.columns = columns;
                        app::notes::set(&s.settings.notes);
                    }
                }
                // types a reply: into the field of the first one that has one
                "reply" => app::notes::type_reply(&arg),
                "places" => app::notes::places().iter().for_each(|p| log::info!("{p:?}")),
                // the buttons of the countdown: 0 cancel, 1 now, 2 later
                "countdown" => push(Cmd::Countdown(match number {
                    1 => app::ui_queue::Chosen::Now,
                    2 => app::ui_queue::Chosen::Later,
                    _ => app::ui_queue::Chosen::Skip,
                })),
                "pretend" => push(Cmd::Pretend(arg.clone())),
                // an automation as in settings.json (~ for ; and ' for "), and what the editor does: see AutoAct::read
                "rule" => state.borrow_mut().pretend_auto(&arg.replace('~', ";").replace('\'', "\"")),
                "auto" => push(Cmd::Ui(app::ui::UiAct::Auto(app::autoedit::AutoAct::read(&arg)))),
                // stands in for the Windows theme
                "wintheme" => {
                    std::env::set_var("WINDOWSILL_THEME", &arg);
                    push(Cmd::ThemeChanged);
                }
                // "sensor.x,above,75"
                // the button editor: see Edit::read
                "button" => push(Cmd::Ui(app::ui::UiAct::Button(app::buttons::Edit::read(&arg)))),
                // the assistant: its page, or a question
                "assistant" => push(Cmd::Panel(if arg.is_empty() { app::panel::Act::Assistant } else { app::panel::Act::Ask(arg.clone()) })),
                "type" => app::field::set(&arg),
                "bar" => state.borrow_mut().settings.assistant.bar = [Bar::Off, Bar::Top, Bar::Bottom][number as usize],
                "listen" => push(Cmd::Panel(app::panel::Act::Listen)),
                "woken" => push(Cmd::Woken),
                "mute" => push(Cmd::Panel(app::panel::Act::Mute)),
                "over" => app::panel::point_at(number as i32),
                "limit" => {
                    let part: Vec<&str> = arg.split(',').collect();
                    if let [id, side, text] = part[..] {
                        state.borrow_mut().set_limit(id, side == "above", text);
                    }
                }
                // id=value: what a device says from now on ("sensor.x=120", "cover.garage=open")
                "says" => {
                    if let Some((id, value)) = arg.split_once('=') {
                        state.borrow_mut().pretend_says(id, value);
                    }
                }
                // id=target, or id=+index of the minutes
                "live" => {
                    if let Some((id, what)) = arg.split_once('=') {
                        match what.strip_prefix('+') {
                            Some(i) => state.borrow_mut().set_live_after(id, i.parse().unwrap_or(0)),
                            None => {
                                state.borrow_mut().put_live(id, Some(Default::default()));
                                state.borrow_mut().set_live_target(id, what);
                            }
                        }
                    }
                }
                "setup" => push(Cmd::SetupFile { save: arg.starts_with('+'), file: arg.trim_start_matches('+').into() }),
                "offline" => state.borrow_mut().pretend_offline(),
                // the page of a device on the popup
                "open" => push(Cmd::Panel(app::panel::Act::Open { device: arg.clone() })),
                // puts a device on a page of its own popup: page|id|size, then what of it is hidden: |icon or |name, and its |style
                "tile" => {
                    if let [page, id, size, ref with @ ..] = arg.split('|').collect::<Vec<_>>()[..] {
                        state.borrow_mut().pretend_tile(page.parse().unwrap_or(0), id, size.parse().unwrap_or(0), with);
                    }
                }
                // a page of the popup shows cards
                "cards" => state.borrow_mut().show_cards(number as usize, true),
                "flip" => push(Cmd::Panel(app::panel::Act::Flip(number as usize))),
                // the default style, by its number
                "style" => state.borrow_mut().settings.popup.style = windowsill::core::tiles::STYLES[number as usize].0,
                "size" => state.borrow_mut().resize_popup(number as u32),
                // a room, as a notification opens it
                "room" => state.borrow_mut().show_room(&arg),
                "camera" => push(Cmd::Panel(app::panel::Act::Camera(arg.clone()))),
                "icons" => app::tray::picture(&arg),
                "quit" => push(Cmd::Quit),
                other => log::warn!("script: unknown action {other}"),
            }
        });
    }
}
