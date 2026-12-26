#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
// (the file is called as the service is)
#![allow(non_snake_case)]
//! The background service of Windowsill. While the app is not running, above all while nobody is signed in, it
//! tells Home Assistant how the PC is doing and shuts it down when asked. What it is told, and what it may do, is in
//! src/core/service.rs. It never runs another program.
//!
//!   run                   as Windows starts it
//!   turn-on, turn-off     installs or removes it, after Windows has asked for approval (--window <its parent>)
//!   remove                the same as turn-off, and says when it did not work
//!   install <user>, uninstall    what those two start as an administrator
//!   try <folder> <pipe>   for trying it out: an ordinary program that shuts nothing down

#[cfg(not(windows))]
fn main() {}

#[cfg(windows)]
#[path = "../app/machine.rs"]
mod machine;
#[cfg(windows)]
#[path = "../app/scm.rs"]
mod scm;
#[cfg(windows)]
#[path = "../app/tls.rs"]
#[allow(dead_code)]
mod tls;

#[cfg(windows)]
mod files;
#[cfg(windows)]
mod install;
#[cfg(windows)]
mod net;
#[cfg(windows)]
mod pipe;
#[cfg(windows)]
mod power;
#[cfg(windows)]
mod run;

#[cfg(windows)]
fn main() {
    use windows::Win32::System::LibraryLoader::{SetDefaultDllDirectories, LOAD_LIBRARY_SEARCH_SYSTEM32};
    // (the program may lie where others can put files beside it: only libraries of Windows itself)
    if unsafe { SetDefaultDllDirectories(LOAD_LIBRARY_SEARCH_SYSTEM32) }.is_err() {
        std::process::exit(1);
    }
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let window = |rest: &[&str]| match rest {
        ["--window", h] => h.parse().unwrap_or(0),
        _ => 0,
    };
    let code = match &args[..] {
        ["run"] => run::as_service(),
        ["try", folder, pipe] => run::to_try(folder.into(), pipe),
        ["turn-on", rest @ ..] => install::turn(true, window(rest)),
        ["turn-off", rest @ ..] => install::turn(false, window(rest)),
        ["remove"] => install::remove(),
        ["install", owner] => install::install(owner),
        ["uninstall"] => install::uninstall(),
        _ => 1,
    };
    std::process::exit(code);
}
