//! What is playing, as the media keys see it. Blocking calls: use from a thread in the
//! multithreaded apartment.

use std::sync::mpsc::{RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use windows::Media::Control::{
    GlobalSystemMediaTransportControlsSession as Session,
    GlobalSystemMediaTransportControlsSessionManager as Manager,
    GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status,
};
use windows::Win32::System::WinRT::{RO_INIT_MULTITHREADED, RoInitialize, RoUninitialize};
use windows::core::Result;

use crate::Notify;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Media {
    pub title: String,
    pub artist: String,
    pub playing: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MediaCommand {
    Previous,
    PlayPause,
    Next,
}

fn session() -> Result<Option<Session>> {
    // No current session is reported as an error: treat it as "nothing playing".
    Ok(Manager::RequestAsync()?.join()?.GetCurrentSession().ok())
}

pub fn current() -> Result<Option<Media>> {
    let Some(session) = session()? else {
        return Ok(None);
    };
    let properties = session.TryGetMediaPropertiesAsync()?.join()?;
    Ok(Some(Media {
        title: properties.Title()?.to_string(),
        artist: properties.Artist()?.to_string(),
        playing: session.GetPlaybackInfo()?.PlaybackStatus()? == Status::Playing,
    }))
}

pub fn send(command: MediaCommand) -> Result<()> {
    let Some(session) = session()? else {
        return Ok(());
    };
    match command {
        MediaCommand::Previous => session.TrySkipPreviousAsync()?.join()?,
        MediaCommand::PlayPause => session.TryTogglePlayPauseAsync()?.join()?,
        MediaCommand::Next => session.TrySkipNextAsync()?.join()?,
    };
    Ok(())
}

// ----- watching -----

/// How often the session is looked at.
const POLL: Duration = Duration::from_secs(2);
/// A player that has been paused this long is no longer "now playing".
const PAUSED_FOR: Duration = Duration::from_secs(60);

/// What the bar shows of `current`: nothing for a session without a title, and nothing once it
/// has been paused for [`PAUSED_FOR`] (`quiet` is how long it has not been playing).
pub fn shown(current: Option<Media>, quiet: Duration) -> Option<Media> {
    current.filter(|m| !m.title.trim().is_empty() && (m.playing || quiet < PAUSED_FOR))
}

/// Looks at what is playing in the background and posts a notice when it changes; the latest
/// is kept for [`Watch::latest`]. The thread ends when the `Watch` is dropped.
pub struct Watch {
    latest: Arc<Mutex<Option<Media>>>,
    _stop: Sender<()>,
}

impl Watch {
    pub fn start(notify: Notify) -> std::io::Result<Self> {
        let latest = Arc::new(Mutex::new(None));
        let (stop, signal) = channel::<()>();
        let shared = latest.clone();
        std::thread::Builder::new()
            .name("now-playing".into())
            .spawn(move || {
                // SAFETY: first thing on a new thread, balanced below.
                let initialized = unsafe { RoInitialize(RO_INIT_MULTITHREADED) }.is_ok();
                let mut manager: Option<Manager> = None;
                let mut quiet_since: Option<Instant> = None;
                loop {
                    let current = Self::read(&mut manager);
                    match current.as_ref() {
                        Some(m) if !m.playing => {
                            quiet_since.get_or_insert_with(Instant::now);
                        }
                        _ => quiet_since = None,
                    }
                    let quiet = quiet_since.map_or(Duration::ZERO, |at| at.elapsed());
                    let found = shown(current, quiet);
                    let changed = {
                        let mut slot = shared.lock().unwrap_or_else(|e| e.into_inner());
                        let changed = *slot != found;
                        *slot = found;
                        changed
                    };
                    if changed {
                        notify.post(0);
                    }
                    // Dropping the `Watch` drops the sender, which ends the wait.
                    if !matches!(signal.recv_timeout(POLL), Err(RecvTimeoutError::Timeout)) {
                        break;
                    }
                }
                if initialized {
                    unsafe { RoUninitialize() };
                }
            })?;
        Ok(Self {
            latest,
            _stop: stop,
        })
    }

    /// The session now, asking the system once and keeping its manager for the next time.
    fn read(manager: &mut Option<Manager>) -> Option<Media> {
        if manager.is_none() {
            *manager = Manager::RequestAsync()
                .and_then(|operation| operation.join())
                .inspect_err(|e| log::info!("no media sessions: {e}"))
                .ok();
        }
        let session = manager.as_ref()?.GetCurrentSession().ok()?;
        let properties = session.TryGetMediaPropertiesAsync().ok()?.join().ok()?;
        Some(Media {
            title: properties.Title().ok()?.to_string(),
            artist: properties.Artist().ok()?.to_string(),
            playing: session.GetPlaybackInfo().ok()?.PlaybackStatus().ok()? == Status::Playing,
        })
    }

    /// What was playing at the last look.
    pub fn latest(&self) -> Option<Media> {
        self.latest
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn song(title: &str, playing: bool) -> Option<Media> {
        Some(Media {
            title: title.into(),
            artist: "Someone".into(),
            playing,
        })
    }

    #[test]
    fn a_song_that_plays_is_shown() {
        assert_eq!(
            shown(song("Blue", true), Duration::ZERO),
            song("Blue", true)
        );
        // However long it has been since it last was not: it plays now.
        assert!(shown(song("Blue", true), Duration::from_secs(900)).is_some());
    }

    #[test]
    fn a_paused_song_is_shown_for_a_minute() {
        assert!(shown(song("Blue", false), Duration::from_secs(5)).is_some());
        assert!(shown(song("Blue", false), PAUSED_FOR).is_none());
    }

    #[test]
    fn nothing_without_a_title_or_a_session() {
        assert!(shown(None, Duration::ZERO).is_none());
        assert!(shown(song("", true), Duration::ZERO).is_none());
        assert!(shown(song("   ", true), Duration::ZERO).is_none());
    }
}
