//! im-dock entry point.
//!
//! | Argument            | Effect                                   |
//! |---------------------|------------------------------------------|
//! | (none)              | run                                      |
//! | `--quit`            | ask the running instance to exit         |
//! | `--launchpad`       | open or close Launchpad in that instance |
//! | `--restore-taskbar` | bring the Windows taskbar back           |
//! | `--watchdog <pid>`  | internal: restore after `<pid>` dies     |

#![windows_subsystem = "windows"]

mod app;
mod crash;
mod dock;
mod genie;
mod launchpad;
mod menubar;
mod panel;
mod popup;
mod scroll;
mod watchdog;

fn main() {
    let data = common::data_dir();
    // Without a log there is nowhere to report this; carry on regardless.
    let _ = common::logging::init(&data);
    crash::install(data.join("crash"));

    let mut args = std::env::args().skip(1);
    match args.next().as_deref() {
        None => {
            if let Err(e) = app::run() {
                log::error!("fatal: {e}");
                app::error_box(&format!("im-dock berhenti karena error:\n{e}"));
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
