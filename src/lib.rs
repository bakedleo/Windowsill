//! Windowsill core: everything that does not touch Windows, so it can be unit-tested anywhere.

pub mod core {
    pub mod address;
    pub mod appearance;
    pub mod auto;
    pub mod button;
    pub mod camwin;
    pub mod card;
    pub mod chat;
    pub mod choose;
    pub mod demo;
    pub mod film;
    pub mod follow;
    pub mod glyph;
    pub mod graph;
    pub mod hand;
    pub mod home;
    pub mod icon;
    pub mod keep;
    pub mod limit;
    pub mod live;
    pub mod monitor;
    pub mod notice;
    pub mod patch;
    pub mod pc;
    pub mod picture;
    pub mod place;
    pub mod problem;
    pub mod protocol;
    pub mod risk;
    pub mod rope;
    pub mod run;
    pub mod said;
    pub mod service;
    pub mod settings;
    pub mod setup;
    pub mod shortcut;
    pub mod stack;
    pub mod tiles;
    pub mod timers;
    pub mod update;
    pub mod wake;
    pub mod watch;
    pub mod wav;
}

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
