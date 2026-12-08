//! What the Spotlight box shows for what was typed: a sum or a conversion first, then the
//! apps, commands and settings pages whose names match, files, and last a search of the web.
//! A web address that was typed is opened as it is. Pure; the window only draws and acts on
//! the hits.

use std::net::Ipv4Addr;

use shell::session;

use super::files::{Entry, Index};
use super::pages::PAGES;
use super::{calc, units};
use crate::launchpad::search;

/// The most rows shown at once, and the most hits when everything is searched.
pub const MAX_HITS: usize = 8;

/// The most files listed when only files are searched; the list scrolls.
const MAX_LISTED_FILES: usize = 50;

/// The most of them that are files; apps and commands take the rest.
const MAX_FILE_HITS: usize = 3;

/// Files are looked for only from this many typed characters on.
const MIN_FILE_QUERY: usize = 2;

/// The most settings pages among the hits when everything is searched.
const MAX_PAGE_HITS: usize = 3;

/// The web is offered from this many typed characters on.
const MIN_WEB_QUERY: usize = 2;

/// Commands and settings pages are offered only from this many typed characters on. One letter and Enter must
/// never put the computer to sleep or quit lumidock.
const MIN_COMMAND_QUERY: usize = 2;

/// A thing the box can do besides opening an app.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Command {
    Session(session::Action),
    EmptyTrash,
    /// The Windows Settings app.
    WindowsSettings,
    /// Lumidock's own settings window.
    Settings,
    Launchpad,
    Quit,
}

/// Each command with the names it answers to; the first is shown.
const COMMANDS: &[(Command, &[&str])] = &[
    (
        Command::Session(session::Action::Lock),
        &["Lock Screen", "Lock"],
    ),
    (Command::Session(session::Action::Sleep), &["Sleep"]),
    (
        Command::Session(session::Action::Restart),
        &["Restart", "Reboot"],
    ),
    (
        Command::Session(session::Action::ShutDown),
        &["Shut Down", "Shutdown", "Power Off"],
    ),
    (
        Command::Session(session::Action::SignOut),
        &["Sign Out", "Log Out", "Logout"],
    ),
    (Command::EmptyTrash, &["Empty Recycle Bin", "Empty Trash"]),
    (Command::WindowsSettings, &["Windows Settings"]),
    (Command::Settings, &["Lumidock Settings", "Preferences"]),
    (Command::Launchpad, &["Launchpad"]),
    (Command::Quit, &["Quit Lumidock"]),
];

/// What Enter does with a hit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    /// Starts the app at this index of the list the search was given.
    Open(usize),
    /// Puts this text on the clipboard.
    Copy(String),
    Run(Command),
    /// Opens this file or folder.
    OpenFile(String),
    /// Opens the page of Windows Settings with this `ms-settings:` name.
    OpenPage(&'static str),
    /// Searches the web for this text.
    Web(String),
    /// Opens this web address.
    Visit(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hit {
    pub title: String,
    /// The line under the title.
    pub detail: String,
    pub action: Action,
}

/// What is searched: everything, or one kind, as the buttons beside the box choose.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    All,
    Apps,
    Files,
    Actions,
}

impl Mode {
    pub fn name(self) -> &'static str {
        match self {
            Self::All => "Spotlight Search",
            Self::Apps => "Applications",
            Self::Files => "Files",
            Self::Actions => "Actions",
        }
    }
}

/// Whether the first hit is chosen before the user chooses one. Not for the bare list of
/// actions, for the same reason as [`MIN_COMMAND_QUERY`]: Enter alone, or after one letter,
/// must not put the computer to sleep.
pub fn preselects(mode: Mode, query: &str) -> bool {
    mode != Mode::Actions || query.trim().chars().count() >= MIN_COMMAND_QUERY
}

/// The hits for `query` in `mode`. One kind alone is listed even with nothing typed. `web`
/// says whether a search of the web may be offered.
pub fn search(mode: Mode, query: &str, apps: &[&str], files: &Index, web: bool) -> Vec<Hit> {
    let query = query.trim();
    match mode {
        Mode::All => find(query, apps, files, web),
        Mode::Apps => {
            let mut found = search::filter(apps.iter().copied(), query);
            if query.is_empty() {
                found.sort_by_key(|&index| apps[index].to_lowercase());
            }
            found
                .into_iter()
                .map(|index| app_hit(apps, index))
                .collect()
        }
        Mode::Files => {
            let found = if query.is_empty() {
                files.recent(MAX_LISTED_FILES)
            } else {
                files.find(query, MAX_LISTED_FILES)
            };
            let home = std::env::var("USERPROFILE").unwrap_or_default();
            found
                .into_iter()
                .map(|file| file_hit(file, &home))
                .collect()
        }
        Mode::Actions => {
            let mut hits: Vec<Hit> = matching(COMMANDS, query)
                .into_iter()
                .map(command_hit)
                .collect();
            // The bare list is the commands alone; the pages are many.
            if query.chars().count() >= MIN_COMMAND_QUERY {
                let pages = matching(PAGES, query)
                    .into_iter()
                    .filter(|&i| PAGES[i].1.iter().any(|name| starts_a_word(name, query)));
                hits.extend(pages.map(page_hit));
            }
            hits
        }
    }
}

/// Indices of the entries of `list` with a name matching `query`, best first, each once.
fn matching<T>(list: &[(T, &[&str])], query: &str) -> Vec<usize> {
    let (names, owners): (Vec<&str>, Vec<usize>) = list
        .iter()
        .enumerate()
        .flat_map(|(index, (_, aliases))| aliases.iter().map(move |&a| (a, index)))
        .unzip();
    let mut listed = Vec::new();
    for found in search::filter(names.iter().copied(), query) {
        if !listed.contains(&owners[found]) {
            listed.push(owners[found]);
        }
    }
    listed
}

/// Whether `name`, or a word of it, starts with `query`. Settings pages are found only so:
/// by letters from the middle of a word, `cal` would bring up Display for its "Scale".
fn starts_a_word(name: &str, query: &str) -> bool {
    let (name, query) = (name.to_lowercase(), query.to_lowercase());
    name.starts_with(&query)
        || name
            .split(|c: char| !c.is_alphanumeric())
            .any(|word| !word.is_empty() && word.starts_with(&query))
}

fn page_hit(index: usize) -> Hit {
    let (page, names) = PAGES[index];
    Hit {
        title: names[0].to_string(),
        detail: "Windows Settings".into(),
        action: Action::OpenPage(page),
    }
}

fn app_hit(apps: &[&str], index: usize) -> Hit {
    Hit {
        title: apps[index].to_string(),
        detail: "Application".into(),
        action: Action::Open(index),
    }
}

fn command_hit(index: usize) -> Hit {
    Hit {
        title: COMMANDS[index].1[0].to_string(),
        detail: "Command".into(),
        action: Action::Run(COMMANDS[index].0),
    }
}

fn file_hit(file: &Entry, home: &str) -> Hit {
    Hit {
        title: file.name().to_string(),
        detail: place_of(file.folder(), home),
        action: Action::OpenFile(file.path.clone()),
    }
}

/// Where a name in the list that is searched leads.
#[derive(Clone, Copy)]
enum Target {
    App(usize),
    Command(usize),
    Page(usize),
}

/// The hits for `query`, best first, at most [`MAX_HITS`]. `apps` are the names of the
/// installed apps, `files` what lies in the folders searched; with `web`, a search of the web
/// is the last of them.
pub fn find(query: &str, apps: &[&str], files: &Index, web: bool) -> Vec<Hit> {
    let query = query.trim();
    if query.is_empty() {
        return Vec::new();
    }
    let mut hits = Vec::new();
    if let Some(value) = calc::eval(query) {
        let number = calc::format(value);
        hits.push(Hit {
            title: number.clone(),
            detail: format!("{query} = {number}  \u{00B7}  Enter copies"),
            action: Action::Copy(number),
        });
    } else if let Some(conversion) = units::convert(query) {
        hits.push(Hit {
            title: conversion.answer,
            detail: format!("{}  \u{00B7}  Enter copies", conversion.question),
            action: Action::Copy(conversion.number),
        });
    }

    // A sum has no file named after it; and the files keep their places among the rows.
    let files_found = if hits.is_empty() && query.chars().count() >= MIN_FILE_QUERY {
        files.find(query, MAX_FILE_HITS)
    } else {
        Vec::new()
    };
    // Nor is a sum something to look up, or an address.
    let visit = hits.is_empty().then(|| address(query)).flatten();
    let web = web && hits.is_empty() && query.chars().count() >= MIN_WEB_QUERY;
    let extra = usize::from(web) + usize::from(visit.is_some());
    let room = MAX_HITS.saturating_sub(files_found.len() + extra);

    // One list for apps, commands and pages, so that one search ranks them against each other.
    let mut names: Vec<&str> = apps.to_vec();
    let mut targets: Vec<Target> = (0..apps.len()).map(Target::App).collect();
    if query.chars().count() >= MIN_COMMAND_QUERY {
        for (index, (_, aliases)) in COMMANDS.iter().enumerate() {
            for alias in *aliases {
                names.push(alias);
                targets.push(Target::Command(index));
            }
        }
        for (index, (_, aliases)) in PAGES.iter().enumerate() {
            for alias in *aliases {
                names.push(alias);
                targets.push(Target::Page(index));
            }
        }
    }
    let mut seen_commands = Vec::new();
    let mut seen_pages = Vec::new();
    for found in search::filter(names.iter().copied(), query) {
        if hits.len() >= room {
            break;
        }
        match targets[found] {
            Target::App(index) => hits.push(app_hit(apps, index)),
            // A command answers to several names but is listed once.
            Target::Command(index) if !seen_commands.contains(&index) => {
                seen_commands.push(index);
                hits.push(command_hit(index));
            }
            Target::Command(_) => {}
            Target::Page(index)
                if seen_pages.len() < MAX_PAGE_HITS
                    && !seen_pages.contains(&index)
                    && starts_a_word(names[found], query) =>
            {
                seen_pages.push(index);
                hits.push(page_hit(index));
            }
            Target::Page(_) => {}
        }
    }
    let home = std::env::var("USERPROFILE").unwrap_or_default();
    hits.extend(files_found.into_iter().map(|file| file_hit(file, &home)));
    if let Some(url) = visit {
        let hit = Hit {
            title: query.to_string(),
            detail: "Website".into(),
            action: Action::Visit(url),
        };
        // First, unless there is something here by that very name (a file, an app).
        let typed = query.to_lowercase();
        if hits
            .iter()
            .any(|h| h.title.to_lowercase().starts_with(&typed))
        {
            hits.push(hit);
        } else {
            hits.insert(0, hit);
        }
    }
    if web {
        hits.push(Hit {
            title: format!("Search the web for \u{201C}{query}\u{201D}"),
            detail: "Opens in your browser".into(),
            action: Action::Web(query.to_string()),
        });
    }
    hits
}

/// Endings of file names that are not taken for the end of a domain.
const FILE_ENDINGS: [&str; 33] = [
    "apk", "avi", "bat", "css", "csv", "dll", "doc", "docx", "exe", "gif", "htm", "html", "ini",
    "iso", "jpeg", "jpg", "js", "json", "log", "mkv", "msi", "pdf", "png", "ppt", "pptx", "rar",
    "svg", "toml", "txt", "webp", "xls", "xlsx", "xml",
];

/// The web address `text` is, with its scheme: `example.com`, `www.example.co.id/page`,
/// `localhost:3000` or one that starts with `http`. `None` for anything else, a file name
/// such as `report.pdf` included.
pub fn address(text: &str) -> Option<String> {
    if text.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return None;
    }
    let lower = text.to_ascii_lowercase();
    let after_scheme = lower
        .strip_prefix("https://")
        .or_else(|| lower.strip_prefix("http://"));
    let rest = after_scheme.unwrap_or(&lower);
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let (host, port) = match rest[..end].split_once(':') {
        Some((host, port)) => (host, Some(port)),
        None => (&rest[..end], None),
    };
    let label_ok = |label: &str| {
        !label.is_empty()
            && !label.starts_with('-')
            && !label.ends_with('-')
            && label.chars().all(|c| c.is_alphanumeric() || c == '-')
    };
    if port.is_some_and(|p| p.parse::<u16>().is_err()) || !host.split('.').all(label_ok) {
        return None;
    }
    if after_scheme.is_some() {
        return Some(text.to_string());
    }
    // This computer and numbered ones seldom have a certificate.
    if host == "localhost" || host.parse::<Ipv4Addr>().is_ok() {
        return Some(format!("http://{text}"));
    }
    let (name, last) = host.rsplit_once('.')?;
    let ending_ok = last.chars().count() >= 2 && last.chars().all(char::is_alphabetic);
    // `www.` or a path leaves no doubt that a site is meant.
    let surely = name.starts_with("www.") || end < rest.len();
    (ending_ok && (surely || !FILE_ENDINGS.contains(&last))).then(|| format!("https://{text}"))
}

/// The address that searches the web for `query`: `template` with the query in place of `{}`,
/// or after it. `None` unless the template is a web address.
pub fn web_url(template: &str, query: &str) -> Option<String> {
    let template = template.trim();
    if !(template.starts_with("https://") || template.starts_with("http://")) {
        return None;
    }
    let mut encoded = String::new();
    for byte in query.bytes() {
        if byte.is_ascii_alphanumeric() || b"-._~".contains(&byte) {
            encoded.push(char::from(byte));
        } else {
            encoded.push_str(&format!("%{byte:02X}"));
        }
    }
    Some(if template.contains("{}") {
        template.replacen("{}", &encoded, 1)
    } else {
        format!("{template}{encoded}")
    })
}

/// The last two folders of a path, which is what tells two files of one name apart. A folder
/// inside `home` (the user's profile) is told from there: `Documents\Work`, not `x\Documents`.
fn place_of(folder: &str, home: &str) -> String {
    let inside = !home.is_empty()
        && folder.len() >= home.len()
        && folder.is_char_boundary(home.len())
        && folder[..home.len()].eq_ignore_ascii_case(home)
        && matches!(folder[home.len()..].chars().next(), None | Some('\\' | '/'));
    let folder = if inside {
        &folder[home.len()..]
    } else {
        folder
    };
    let parts: Vec<&str> = folder
        .split(['\\', '/'])
        .filter(|p| !p.is_empty())
        .collect();
    parts[parts.len().saturating_sub(2)..].join("\\")
}

#[cfg(test)]
mod tests {
    use super::*;

    const APPS: [&str; 6] = [
        "Brave",
        "Calculator",
        "Clock",
        "Command Prompt",
        "Visual Studio Code",
        "Windows PowerShell",
    ];

    fn find(query: &str, apps: &[&str]) -> Vec<Hit> {
        super::find(query, apps, &Index::default(), false)
    }

    fn titles(query: &str) -> Vec<String> {
        find(query, &APPS).into_iter().map(|h| h.title).collect()
    }

    fn listed(mode: Mode, query: &str) -> Vec<String> {
        search(mode, query, &APPS, &Index::default(), false)
            .into_iter()
            .map(|h| h.title)
            .collect()
    }

    #[test]
    fn one_kind_is_listed_with_nothing_typed() {
        assert_eq!(listed(Mode::Apps, ""), APPS);
        let actions = listed(Mode::Actions, "");
        assert_eq!(actions.len(), COMMANDS.len());
        assert_eq!(actions[0], "Lock Screen");
        assert!(listed(Mode::All, "").is_empty());
    }

    #[test]
    fn one_kind_holds_nothing_of_the_others() {
        assert_eq!(listed(Mode::Apps, "lock"), ["Clock"]);
        assert_eq!(
            listed(Mode::Actions, "lock"),
            ["Lock Screen", "Lock Screen Settings"]
        );
        assert!(listed(Mode::Files, "lock").is_empty());
        // A command that answers to several names is listed once.
        assert_eq!(listed(Mode::Actions, "shut"), ["Shut Down"]);
    }

    #[test]
    fn no_action_is_chosen_before_two_letters() {
        assert!(!preselects(Mode::Actions, ""));
        assert!(!preselects(Mode::Actions, "s "));
        assert!(preselects(Mode::Actions, "sl"));
        assert!(preselects(Mode::All, "s"));
        assert!(preselects(Mode::Apps, ""));
    }

    #[test]
    fn a_settings_page_is_found_by_any_of_its_names_from_two_letters() {
        assert_eq!(titles("bluetooth"), ["Bluetooth & Devices"]);
        assert_eq!(titles("wallpaper"), ["Background"]);
        assert_eq!(
            find("brightness", &APPS)[0].action,
            Action::OpenPage("display")
        );
        assert!(!titles("w").contains(&"Wi-Fi".to_string()));
        // Not by letters from the middle of a word ("Scale").
        assert_eq!(titles("cal"), ["Calculator"]);
        // A command comes before the page of the same name.
        assert_eq!(
            titles("lock screen")[..2],
            ["Lock Screen", "Lock Screen Settings"]
        );
    }

    #[test]
    fn pages_take_few_rows_and_join_the_actions_only_when_asked_for() {
        let pages = find("pr", &APPS)
            .iter()
            .filter(|h| matches!(h.action, Action::OpenPage(_)))
            .count();
        assert_eq!(pages, MAX_PAGE_HITS);
        assert_eq!(listed(Mode::Actions, "").len(), COMMANDS.len());
        assert_eq!(listed(Mode::Actions, "vpn"), ["VPN"]);
    }

    #[test]
    fn the_web_is_the_last_hit_when_it_is_offered() {
        let web = |query: &str| super::find(query, &APPS, &Index::default(), true);
        let hits = web("calc");
        assert_eq!(hits[0].title, "Calculator");
        assert_eq!(hits.last().unwrap().action, Action::Web("calc".into()));
        // Alone when nothing else matches; not for one letter, nor for a sum.
        assert_eq!(web(" xyzzy ")[0].action, Action::Web("xyzzy".into()));
        assert_eq!(web("xyzzy").len(), 1);
        assert!(web("x").is_empty());
        assert_eq!(web("2+2").len(), 1);
        // It keeps its place when the rows are full.
        assert!(web("co").len() <= MAX_HITS);
        assert!(matches!(web("co").last().unwrap().action, Action::Web(_)));
    }

    #[test]
    fn a_typed_domain_is_visited_and_not_searched_for() {
        let hits = super::find("meraihberkah.com", &APPS, &Index::default(), true);
        assert_eq!(
            hits[0].action,
            Action::Visit("https://meraihberkah.com".into())
        );
        assert_eq!(hits[0].title, "meraihberkah.com");
        // The search stays on offer under it.
        assert!(matches!(hits[1].action, Action::Web(_)));
        // Also with the web search turned off.
        assert_eq!(find("example.co.id", &APPS)[0].detail, "Website");
        // An app of that name comes first.
        let apps = find("draw.io", &["draw.io"]);
        assert_eq!(apps[0].action, Action::Open(0));
        assert!(matches!(apps[1].action, Action::Visit(_)));
    }

    #[test]
    fn an_address_gets_its_scheme() {
        let to = |text| address(text);
        assert_eq!(to("Example.COM").unwrap(), "https://Example.COM");
        assert_eq!(to("http://a.test/x?q=1").unwrap(), "http://a.test/x?q=1");
        assert_eq!(to("docs.rs/serde").unwrap(), "https://docs.rs/serde");
        assert_eq!(to("www.a.html").unwrap(), "https://www.a.html");
        assert_eq!(to("localhost:3000").unwrap(), "http://localhost:3000");
        assert_eq!(to("192.168.1.1").unwrap(), "http://192.168.1.1");
    }

    #[test]
    fn words_numbers_and_file_names_are_no_address() {
        for text in [
            "calc",
            "report.pdf",
            "node.js",
            "setup.exe",
            "1.5",
            "5.5km",
            "v1.2",
            "e.g",
            "example.",
            ".com",
            "a b.com",
            "me@example.com",
            r"C:\Users",
            "localhost:abc",
            "https://",
        ] {
            assert_eq!(address(text), None, "{text}");
        }
    }

    #[test]
    fn the_query_is_written_into_the_search_address() {
        assert_eq!(
            web_url("https://x.test/?q={}&l=id", "a b&c=d+e").unwrap(),
            "https://x.test/?q=a%20b%26c%3Dd%2Be&l=id"
        );
        assert_eq!(
            web_url("https://x.test/?q=", "caf\u{e9}").unwrap(),
            "https://x.test/?q=caf%C3%A9"
        );
        // Only web addresses are ever opened.
        assert_eq!(web_url("", "a"), None);
        assert_eq!(web_url("calc.exe", "a"), None);
    }

    #[test]
    fn nothing_typed_shows_nothing() {
        assert!(find("", &APPS).is_empty());
        assert!(find("   ", &APPS).is_empty());
    }

    #[test]
    fn a_sum_comes_first_and_is_copied() {
        let hits = find("12*(3+4)", &APPS);
        assert_eq!(hits[0].title, "84");
        assert_eq!(hits[0].action, Action::Copy("84".into()));
        assert!(hits[0].detail.contains("12*(3+4) = 84"));
    }

    #[test]
    fn a_conversion_comes_first_and_copies_the_number_only() {
        let hits = find("5 km in mi", &APPS);
        assert_eq!(hits[0].title, "3.106855961 mi");
        assert_eq!(hits[0].action, Action::Copy("3.106855961".into()));
        assert_eq!(hits[0].detail, "5 km  \u{00B7}  Enter copies");
    }

    #[test]
    fn a_lone_number_is_not_a_sum() {
        assert!(find("42", &APPS).is_empty());
    }

    #[test]
    fn apps_are_found_by_name_by_word_and_by_initials() {
        assert_eq!(find("brav", &APPS)[0].action, Action::Open(0));
        assert_eq!(find("studio", &APPS)[0].action, Action::Open(4));
        assert_eq!(find("vsc", &APPS)[0].action, Action::Open(4));
        assert_eq!(find("shell", &APPS)[0].action, Action::Open(5));
    }

    #[test]
    fn an_app_hit_names_the_app() {
        let hit = &find("calc", &APPS)[0];
        assert_eq!(hit.title, "Calculator");
        assert_eq!(hit.detail, "Application");
    }

    #[test]
    fn commands_answer_to_their_other_names() {
        let command = |query: &str| match find(query, &[])[0].action {
            Action::Run(command) => command,
            _ => panic!("{query} is not a command"),
        };
        assert_eq!(
            command("shutdown"),
            Command::Session(session::Action::ShutDown)
        );
        assert_eq!(
            command("power"),
            Command::Session(session::Action::ShutDown)
        );
        assert_eq!(
            command("log out"),
            Command::Session(session::Action::SignOut)
        );
        assert_eq!(
            command("reboot"),
            Command::Session(session::Action::Restart)
        );
        assert_eq!(command("trash"), Command::EmptyTrash);
        assert_eq!(command("sleep"), Command::Session(session::Action::Sleep));
        assert_eq!(command("quit"), Command::Quit);
    }

    #[test]
    fn a_command_is_listed_once_however_many_of_its_names_match() {
        // "Shut Down", "Shutdown" and "Power Off" all start with a word that begins with "s",
        // "sh" or "po"; only one hit comes out for them.
        let hits = find("sh", &[]);
        let shut_down = hits
            .iter()
            .filter(|h| h.action == Action::Run(Command::Session(session::Action::ShutDown)))
            .count();
        assert_eq!(shut_down, 1);
        assert_eq!(hits[0].title, "Shut Down");
    }

    #[test]
    fn a_name_that_starts_with_the_text_beats_one_that_only_contains_it() {
        // The command "Lock Screen" starts with "lock"; the app "Clock" only contains it.
        let titles = titles("lock");
        let command = titles.iter().position(|t| t == "Lock Screen").unwrap();
        let app = titles.iter().position(|t| t == "Clock").unwrap();
        assert!(command < app, "{titles:?}");
    }

    #[test]
    fn at_most_eight_hits() {
        let many: Vec<String> = (0..30).map(|i| format!("App {i}")).collect();
        let names: Vec<&str> = many.iter().map(String::as_str).collect();
        assert_eq!(find("app", &names).len(), MAX_HITS);
    }

    #[test]
    fn a_sum_counts_towards_the_limit_and_comes_before_the_apps() {
        let names: Vec<String> = (0..30).map(|i| format!("2+2 {i}")).collect();
        let names: Vec<&str> = names.iter().map(String::as_str).collect();
        let hits = find("2+2", &names);
        assert_eq!(hits.len(), MAX_HITS);
        assert_eq!(hits[0].action, Action::Copy("4".into()));
    }

    #[test]
    fn one_letter_never_offers_a_command() {
        // "s" would put "Sleep" and "Shut Down" in front of Enter.
        for letter in ["s", "q", "l", "r", "e"] {
            assert!(
                find(letter, &[])
                    .iter()
                    .all(|h| !matches!(h.action, Action::Run(_))),
                "{letter}"
            );
        }
        // Two letters are enough.
        assert!(matches!(find("sl", &[])[0].action, Action::Run(_)));
        assert!(matches!(find("qu", &[])[0].action, Action::Run(_)));
    }

    #[test]
    fn nothing_matches_nothing() {
        assert!(titles("zzzzzz").is_empty());
    }

    fn files(names: &[&str]) -> Index {
        use super::super::files::Entry;
        Index::new(
            names
                .iter()
                .map(|n| {
                    Entry::new(
                        format!(r"C:\Users\x\Documents\Work\{n}"),
                        false,
                        std::time::SystemTime::now(),
                    )
                })
                .collect(),
        )
    }

    #[test]
    fn a_file_comes_after_the_apps_and_names_its_place() {
        let index = files(&["Calendar plan.xlsx"]);
        let hits = super::find("cal", &APPS, &index, false);
        let titles: Vec<&str> = hits.iter().map(|h| h.title.as_str()).collect();
        assert_eq!(titles, ["Calculator", "Calendar plan.xlsx"]);
        assert_eq!(hits[1].detail, r"Documents\Work");
        assert_eq!(
            hits[1].action,
            Action::OpenFile(r"C:\Users\x\Documents\Work\Calendar plan.xlsx".into())
        );
    }

    #[test]
    fn a_place_inside_the_profile_is_told_from_the_profile() {
        let home = r"C:\Users\Sam";
        assert_eq!(place_of(r"C:\Users\Sam\Documents", home), "Documents");
        assert_eq!(
            place_of(r"c:\users\sam\Documents\Work\2024", home),
            r"Work\2024"
        );
        assert_eq!(place_of(r"D:\Projects\Site\docs", home), r"Site\docs");
        // A folder that only starts with the same letters is not inside it.
        assert_eq!(
            place_of(r"C:\Users\Samantha\Pictures", home),
            r"Samantha\Pictures"
        );
        assert_eq!(place_of(r"C:\Users\Sam\Music", ""), r"Sam\Music");
    }

    #[test]
    fn one_letter_finds_no_file_and_a_sum_finds_none_either() {
        let index = files(&["a.txt", "2+2 notes.txt"]);
        assert!(super::find("a", &[], &index, false).is_empty());
        let hits = super::find("2+2", &[], &index, false);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].action, Action::Copy("4".into()));
    }

    #[test]
    fn at_most_three_files_and_the_apps_leave_them_room() {
        let names: Vec<String> = (0..10).map(|i| format!("plan {i}.txt")).collect();
        let names: Vec<&str> = names.iter().map(String::as_str).collect();
        let index = files(&names);
        let many: Vec<String> = (0..30).map(|i| format!("Plan app {i}")).collect();
        let many: Vec<&str> = many.iter().map(String::as_str).collect();
        let hits = super::find("plan", &many, &index, false);
        assert_eq!(hits.len(), MAX_HITS);
        let in_files = hits
            .iter()
            .filter(|h| matches!(h.action, Action::OpenFile(_)))
            .count();
        assert_eq!(in_files, MAX_FILE_HITS);
        assert!(matches!(hits[MAX_HITS - 1].action, Action::OpenFile(_)));
    }
}
