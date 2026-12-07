//! The tasks Windows lists when an app is right-clicked in the Start menu or the taskbar ("New
//! window", "New incognito window"), for the browsers that have them. Pure logic.
//!
//! Windows keeps the tasks of an app in files written by the app itself, which are not
//! documented, so these are the ones the browsers are known to offer, by program name.

/// One task: the words in the menu and the arguments that start it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Task {
    pub label: &'static str,
    pub args: &'static str,
}

const CHROMIUM: [Task; 2] = [
    Task {
        label: "New Window",
        args: "--new-window",
    },
    Task {
        label: "New Incognito Window",
        args: "--incognito",
    },
];

const EDGE: [Task; 2] = [
    Task {
        label: "New Window",
        args: "--new-window",
    },
    Task {
        label: "New InPrivate Window",
        args: "--inprivate",
    },
];

const FIREFOX: [Task; 2] = [
    Task {
        label: "New Window",
        args: "-new-window",
    },
    Task {
        label: "New Private Window",
        args: "-private-window",
    },
];

/// The tasks of the program with this name (the executable without `.exe`, in lowercase);
/// none for most programs.
pub fn tasks_of(program: &str) -> &'static [Task] {
    match program {
        "chrome" | "brave" | "chromium" | "vivaldi" => &CHROMIUM,
        "msedge" => &EDGE,
        "firefox" => &FIREFOX,
        _ => &[],
    }
}

/// The task that opens a private window, for programs that have one.
pub fn private_window(program: &str) -> Option<Task> {
    tasks_of(program).get(1).copied()
}

/// Whether a shortcut's arguments make its browser a web app (WhatsApp Web) and not a browser
/// window.
pub fn is_web_app_launch(args: &str) -> bool {
    let args = args.to_ascii_lowercase();
    args.contains("--app-id") || args.contains("--app=")
}

/// The arguments to start with: those the pin already has (a profile, say), then the task's.
pub fn arguments(pinned: &str, task: &str) -> String {
    let pinned = pinned.trim();
    if pinned.is_empty() {
        task.to_string()
    } else {
        format!("{pinned} {task}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn browsers_have_a_private_window_and_other_programs_have_nothing() {
        let labels = |program| {
            tasks_of(program)
                .iter()
                .map(|t| t.label)
                .collect::<Vec<_>>()
        };
        assert_eq!(labels("chrome"), ["New Window", "New Incognito Window"]);
        assert_eq!(labels("brave"), labels("chrome"));
        assert_eq!(labels("msedge"), ["New Window", "New InPrivate Window"]);
        assert_eq!(labels("firefox"), ["New Window", "New Private Window"]);
        assert!(tasks_of("notepad").is_empty());
        assert!(tasks_of("").is_empty());
        // The proxy that starts a web app is not a browser window.
        assert!(tasks_of("chrome_proxy").is_empty());
    }

    #[test]
    fn the_private_window_is_the_second_task_and_web_apps_are_told_by_their_arguments() {
        assert_eq!(private_window("brave").unwrap().args, "--incognito");
        assert_eq!(private_window("msedge").unwrap().args, "--inprivate");
        assert_eq!(private_window("firefox").unwrap().args, "-private-window");
        assert!(private_window("notepad").is_none());
        assert!(is_web_app_launch(
            "--profile-directory=\"Profile 2\" --app-id=abc"
        ));
        assert!(is_web_app_launch("--APP=https://example.com"));
        assert!(!is_web_app_launch("--profile-directory=\"Profile 2\""));
        assert!(!is_web_app_launch(""));
    }

    #[test]
    fn a_pins_own_arguments_stay() {
        assert_eq!(arguments("", "--incognito"), "--incognito");
        assert_eq!(arguments("  ", "--incognito"), "--incognito");
        assert_eq!(
            arguments("--profile-directory=\"Profile 2\"", "--incognito"),
            "--profile-directory=\"Profile 2\" --incognito"
        );
    }
}
