//! What is playing, as the media keys see it. Blocking calls: use from a thread in the
//! multithreaded apartment.

use windows::Media::Control::{
    GlobalSystemMediaTransportControlsSession as Session,
    GlobalSystemMediaTransportControlsSessionManager as Manager,
    GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status,
};
use windows::core::Result;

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
