//! lumidock entry point.
//!
//! | Argument            | Effect                                   |
//! |---------------------|------------------------------------------|
//! | (none)              | run                                      |
//! | `--quit`            | ask the running instance to exit         |
//! | `--launchpad`       | open or close Launchpad in that instance |
//! | `--settings`        | open the settings of that instance       |
//! | `--startup`         | run, started by Task Scheduler at logon  |
//! | `--autostart on/off`| start with Windows, or not               |
//! | `--restore-taskbar` | bring the Windows taskbar back           |
//! | `--watchdog <pid>`  | internal: restore after `<pid>` dies     |

#![windows_subsystem = "windows"]

mod app;
mod crash;
#[allow(dead_code)] // Until the application watches the pointer.
mod corners;
mod dialog;
mod dock;
mod genie;
mod launchpad;
mod menubar;
mod overflow;
mod panel;
mod popup;
mod scroll;
mod settings;
mod spotlight;
mod watchdog;

fn main() {
    common::migrate_legacy_folders();
    let data = common::data_dir();
    // Without a log there is nowhere to report this; carry on regardless.
    let _ = common::logging::init(&data);
    crash::install(data.join("crash"));

    let mut args = std::env::args().skip(1);
    let first = args.next();
    match first.as_deref() {
        None | Some(shell::autostart::STARTUP_ARGUMENT) => {
            if first.is_some() {
                // Right after logon Explorer may not have made its taskbar yet.
                app::wait_for_taskbar();
            }
            shell::autostart::migrate_legacy();
            if let Err(e) = app::run() {
                log::error!("fatal: {e}");
                app::error_box(&format!("lumidock stopped because of an error:\n{e}"));
                std::process::exit(1);
            }
        }
        Some("--settings") => app::open_settings_of_running_instance(),
        Some("--autostart") => {
            let on = match args.next().as_deref() {
                Some("on") => true,
                Some("off") => false,
                _ => return log::error!("--autostart needs on or off"),
            };
            if let Err(e) = shell::autostart::set(on) {
                log::error!("autostart: {e}");
                std::process::exit(1);
            }
        }
        Some("--quit") => app::quit_running_instance(),
        Some("--launchpad") => app::toggle_launchpad_of_running_instance(),
        Some("--restore-taskbar") => {
            shell::peek::cancel();
            shell::transitions::restore_all();
            shell::taskbar::restore(&common::taskbar_state_file());
        }
        Some("--watchdog") => match args.next().and_then(|pid| pid.parse().ok()) {
            Some(pid) => watchdog::run(pid),
            None => log::error!("--watchdog needs a process id"),
        },
        Some(other) => log::error!("unknown argument {other}"),
    }
}
