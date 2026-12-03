//! A background thread that lists applications and extracts their icons.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};

use common::custom_icons::{self, CustomIcons};
use shell::apps::{self, Image};
use shell::catalog::{self, App};
use shell::icon_theme::IconTheme;
use system::Notify;
use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize};

pub enum Job {
    Scan,
    Icon {
        id: String,
        source: String,
        /// The picture of the icon theme in use is preferred, in its dark variant if `dark`.
        theme: Option<Arc<IconTheme>>,
        /// Pictures the user chose for single apps, preferred over the theme's.
        custom: Arc<CustomIcons>,
        dark: bool,
        /// The generation of pictures this is for; see `Done::Icon`.
        epoch: u32,
    },
}

pub enum Done {
    Apps(Vec<App>),
    Icon {
        id: String,
        image: Option<Image>,
        /// The picture came from the icon theme: a finished icon, to be drawn as it is.
        themed: bool,
        /// The generation of pictures this answers; an older one was thrown away since.
        epoch: u32,
    },
}

/// The names under which an icon theme may know an app: its program, then what its id says.
/// `exe` is the program behind the entry, `id` the entry's name in the apps folder.
pub fn theme_names(exe: Option<&str>, id: &str) -> Vec<String> {
    let stem = |path: &str| {
        std::path::Path::new(path)
            .file_stem()
            .and_then(|s| s.to_str())
            .map(str::to_lowercase)
    };
    let mut names = Vec::new();
    names.extend(exe.and_then(stem));
    if id.to_ascii_lowercase().ends_with(".exe") {
        names.extend(stem(id));
    }
    // A Store app's id is `Publisher.Name_hash!App`: "name" is what a theme would call it.
    if let Some((package, _)) = id.split_once('!')
        && let Some((package, _)) = package.split_once('_')
        && let Some(last) = package.rsplit('.').next()
    {
        names.push(last.to_lowercase());
    }
    // File Explorer is listed under a name that says nothing of its program. Any other entry
    // that merely runs explorer.exe (a shortcut to a folder) is not File Explorer.
    names.retain(|name| name != "explorer");
    if id.eq_ignore_ascii_case("Microsoft.Windows.Explorer") {
        names.push("explorer".into());
    }
    names.dedup();
    names
}

/// The picture the theme has for the app behind `source`, if any.
fn themed_picture(
    theme: &IconTheme,
    id: &str,
    source: &str,
    dark: bool,
) -> Option<std::path::PathBuf> {
    // Desktop programs have a shortcut to follow; Store apps name their program in a manifest.
    let exe = apps::program_behind(source).or_else(|| apps::package_program(id));
    theme_names(exe.as_deref(), id)
        .iter()
        .find_map(|name| theme.program(name, dark))
        .map(std::path::Path::to_path_buf)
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
                        Job::Icon {
                            id,
                            source,
                            theme,
                            custom,
                            dark,
                            epoch,
                        } => {
                            // A picture the user chose, or the theme's: both are finished icons.
                            let chosen = (!custom.is_empty())
                                .then(|| {
                                    let exe = apps::program_behind(&source);
                                    let keys = custom_icons::keys(&[id.as_str()], exe.as_deref());
                                    custom.find(&keys).and_then(|path| apps::icon(path, 256))
                                })
                                .flatten();
                            let themed = chosen.or_else(|| {
                                theme
                                    .as_deref()
                                    .and_then(|theme| themed_picture(theme, &id, &source, dark))
                                    .and_then(|path| apps::icon(&path.to_string_lossy(), 256))
                            });
                            let (image, themed) = match themed {
                                Some(image) => (Some(image), true),
                                None => {
                                    let mut image = apps::icon(&source, 256);
                                    if image.as_ref().is_some_and(|i| {
                                        ui::mask::is_framed_small_icon(&i.pixels, i.width, i.height)
                                    }) {
                                        image = apps::small_icon(&source, 48).or(image);
                                    }
                                    (image, false)
                                }
                            };
                            Done::Icon {
                                id,
                                image,
                                themed,
                                epoch,
                            }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_app_is_known_by_its_program_first() {
        assert_eq!(
            theme_names(Some(r"C:\Windows\System32\Notepad.exe"), r"{guid}\x.lnk"),
            ["notepad"]
        );
        // Without the program, a path-like id still names one.
        assert_eq!(theme_names(None, r"C:\Games\Foo\Foo.EXE"), ["foo"]);
        assert!(theme_names(None, "plain").is_empty());
    }

    #[test]
    fn only_file_explorer_itself_is_explorer() {
        assert_eq!(
            theme_names(None, "Microsoft.Windows.Explorer"),
            ["explorer"]
        );
        // A shortcut that opens a folder runs explorer.exe too.
        assert!(
            theme_names(
                Some(r"C:\WINDOWS\explorer.exe"),
                "Microsoft.AutoGenerated.{3B6E7DF3}"
            )
            .is_empty()
        );
    }

    #[test]
    fn a_store_app_is_known_by_the_last_word_of_its_package() {
        assert_eq!(
            theme_names(None, "Microsoft.WindowsTerminal_8wekyb3d8bbwe!App"),
            ["windowsterminal"]
        );
        assert_eq!(
            theme_names(None, "Microsoft.WindowsCalculator_8wekyb3d8bbwe!App"),
            ["windowscalculator"]
        );
    }
}
