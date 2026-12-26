//! What plays on this PC, and its play and skip buttons. Through the same interface as the media controls of
//! Windows itself: no key presses are made up.

use windows::Media::Control::*;
use windowsill::core::pc::{Media, MediaKey};

fn session() -> windows::core::Result<GlobalSystemMediaTransportControlsSession> {
    GlobalSystemMediaTransportControlsSessionManager::RequestAsync()?.get()?.GetCurrentSession()
}

/// Asked only while the user shares this, or looks at its tile.
pub fn look() -> Media {
    let read = || -> windows::core::Result<Media> {
        let s = session()?;
        let status = s.GetPlaybackInfo()?.PlaybackStatus()?;
        let known = [GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing, GlobalSystemMediaTransportControlsSessionPlaybackStatus::Paused];
        if !known.contains(&status) {
            return Ok(Media::default());
        }
        let p = s.TryGetMediaPropertiesAsync()?.get()?;
        let short = |t: windows::core::HSTRING| t.to_string_lossy().chars().take(200).collect::<String>();
        Ok(Media { title: short(p.Title()?), artist: short(p.Artist()?), playing: status == known[0] })
    };
    read().unwrap_or_default()
}

pub fn press(key: MediaKey) -> Result<(), String> {
    let Ok(s) = session() else {
        return Err("Nothing on this PC can be played or skipped at the moment".into());
    };
    let done = match key {
        MediaKey::PlayPause => s.TryTogglePlayPauseAsync(),
        MediaKey::Next => s.TrySkipNextAsync(),
        MediaKey::Previous => s.TrySkipPreviousAsync(),
    };
    match done.and_then(|d| d.get()) {
        Ok(true) => Ok(()),
        Ok(false) => Err("What is playing does not take that".into()),
        Err(e) => Err(format!("Windows did not do it: {}", e.message())),
    }
}
