//! A background thread that lists applications and extracts their icons.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};

use shell::apps::{self, Image};
use shell::catalog::{self, App};
use system::Notify;
use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize};

pub enum Job {
    Scan,
    Icon { id: String, source: String },
}

pub enum Done {
    Apps(Vec<App>),
    Icon { id: String, image: Option<Image> },
}

pub struct Loader {
    jobs: Sender<Job>,
    done: Receiver<Done>,
    /// A notice is on its way and not yet read.
    notified: Arc<AtomicBool>,
}

impl Loader {
    /// The thread ends when the `Loader` is dropped.
    pub fn start(notify: Notify) -> std::io::Result<Self> {
        let (jobs, inbox) = channel::<Job>();
        let (outbox, done) = channel();
        let notified = Arc::new(AtomicBool::new(false));
        let pending = notified.clone();
        std::thread::Builder::new()
            .name("app-loader".into())
            .spawn(move || {
                // SAFETY: first thing on a new thread, balanced below.
                if unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }.is_err() {
                    log::error!("app loader: COM unavailable");
                    return;
                }
                while let Ok(job) = inbox.recv() {
                    let result = match job {
                        Job::Scan => Done::Apps(catalog::list().unwrap_or_else(|e| {
                            log::error!("listing applications: {e}");
                            Vec::new()
                        })),
                        Job::Icon { id, source } => {
                            let mut image = apps::icon(&source, 256);
                            if image.as_ref().is_some_and(|i| {
                                ui::mask::is_framed_small_icon(&i.pixels, i.width, i.height)
                            }) {
                                image = apps::small_icon(&source, 48).or(image);
                            }
                            Done::Icon { id, image }
                        }
                    };
                    if outbox.send(result).is_err() {
                        break;
                    }
                    if !pending.swap(true, Ordering::SeqCst) {
                        notify.post(0);
                    }
                }
                unsafe { CoUninitialize() };
            })?;
        Ok(Self {
            jobs,
            done,
            notified,
        })
    }

    pub fn send(&self, job: Job) {
        if self.jobs.send(job).is_err() {
            log::error!("the app loader is gone");
        }
    }

    /// Everything finished since the last call.
    pub fn collect(&self) -> Vec<Done> {
        self.notified.store(false, Ordering::SeqCst);
        self.done.try_iter().collect()
    }
}
