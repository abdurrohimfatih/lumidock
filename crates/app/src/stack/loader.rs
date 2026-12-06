//! A background thread that reads a folder and fetches the pictures of what is in it, so
//! that a slow folder (a network share, ten thousand downloads) never holds up the Dock.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, channel};

use common::dock_file::StackSort;
use shell::apps::{self, Image};
use system::Notify;
use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize};

use super::listing::{self, Listing};

/// The side of the pictures asked for: the largest a stack shows, at a high scale.
const PICTURE: u32 = 128;

pub enum Done {
    Listed(Listing),
    /// The folder could not be read.
    Failed,
    /// The picture of the entry at `index` of the listing.
    Picture {
        index: usize,
        image: Option<Image>,
    },
}

/// One go at one folder. Dropping it stops the thread at its next answer.
pub struct Loader {
    done: Receiver<Done>,
    /// A notice is on its way and not yet read.
    notified: Arc<AtomicBool>,
}

impl Loader {
    pub fn start(
        folder: PathBuf,
        limit: usize,
        sort: StackSort,
        notify: Notify,
    ) -> std::io::Result<Self> {
        let (outbox, done) = channel();
        let notified = Arc::new(AtomicBool::new(false));
        let pending = notified.clone();
        std::thread::Builder::new()
            .name("stack-loader".into())
            .spawn(move || {
                // SAFETY: first thing on a new thread, balanced below.
                if unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }.is_err() {
                    log::error!("stack loader: COM unavailable");
                    return;
                }
                let tell = |answer: Done| {
                    if outbox.send(answer).is_err() {
                        return false;
                    }
                    if !pending.swap(true, Ordering::SeqCst) {
                        notify.post(0);
                    }
                    true
                };
                match listing::list(&folder, limit, sort) {
                    Ok(listing) => {
                        let paths: Vec<String> =
                            listing.entries.iter().map(|e| e.path.clone()).collect();
                        if tell(Done::Listed(listing)) {
                            for (index, path) in paths.iter().enumerate() {
                                let image = apps::icon(path, PICTURE);
                                if !tell(Done::Picture { index, image }) {
                                    break;
                                }
                            }
                        }
                    }
                    Err(e) => {
                        log::warn!("stack: cannot read {}: {e}", folder.display());
                        tell(Done::Failed);
                    }
                }
                unsafe { CoUninitialize() };
            })?;
        Ok(Self { done, notified })
    }

    /// Everything finished since the last call.
    pub fn collect(&self) -> Vec<Done> {
        self.notified.store(false, Ordering::SeqCst);
        self.done.try_iter().collect()
    }
}
