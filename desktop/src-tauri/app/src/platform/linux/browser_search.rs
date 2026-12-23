//! A web search with the default browser's own search engine. The system's
//! opener takes only addresses, so the browser is started as its desktop file
//! says, with its own way to ask for a search in the address's place. A
//! browser whose way is not known, or whose desktop file is unusual, is left
//! to the caller, which opens a search page's address instead.

use std::os::unix::process::CommandExt;
use std::process::{Command, Stdio};

use gtk::gio;
use gtk::gio::prelude::AppInfoExt;

/// How a browser is told on its command line to search.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SearchStyle {
    /// `--search TEXT`.
    Firefox,
    /// `? TEXT`, as in the address bar.
    Chromium,
}

/// Search for `query` in the default browser. `false`: nothing was started.
pub fn open(query: &str) -> bool {
    let Some(browser) = gio::AppInfo::default_for_uri_scheme("https") else {
        return false;
    };
    let (Some(id), Some(exec)) = (browser.id(), browser.commandline()) else {
        return false;
    };
    let Some(command) = search_command(&id, &exec.to_string_lossy(), query) else {
        return false;
    };
    let started = Command::new(&command[0])
        .args(&command[1..])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        // Not stopped with the app when a terminal stops that.
        .process_group(0)
        .spawn();
    match started {
        Ok(mut child) => {
            // Collects the browser's exit, which can be hours away.
            std::thread::spawn(move || child.wait());
            true
        }
        Err(err) => {
            tracing::warn!(%err, "the browser could not be started for a search");
            false
        }
    }
}

/// The program and arguments that search for `query` in the browser with this
/// desktop file name and `Exec` line, when both are understood.
fn search_command(id: &str, exec: &str, query: &str) -> Option<Vec<String>> {
    let style = search_style(id)?;
    let search = match style {
        // Firefox reads a text that starts with a dash as another option.
        SearchStyle::Firefox if query.starts_with('-') => return None,
        SearchStyle::Firefox => vec!["--search".to_string(), query.to_string()],
        SearchStyle::Chromium => vec![format!("? {query}")],
    };
    let mut command = Vec::new();
    let mut search = Some(search);
    for word in gtk::glib::shell_parse_argv(exec).ok()? {
        let word = word.into_string().ok()?;
        match word.as_str() {
            "%u" | "%U" | "%f" | "%F" => {
                let last: &String = command.last()?;
                // `--new-window %u`: that option would take the search's place.
                if style == SearchStyle::Firefox && last.starts_with('-') {
                    return None;
                }
                command.extend(search.take()?);
            }
            // Flatpak's marks around an address it should pass on.
            "@@" | "@@u" => {}
            _ => {
                let plain = word.replace("%%", "");
                if plain.contains('%') {
                    return None;
                }
                command.push(word.replace("%%", "%"));
            }
        }
    }
    // A line with no place for an address is no browser's usual one.
    search.is_none().then_some(command)
}

/// Known by the desktop file's name, which the packages of one browser share
/// in part: `firefox-esr`, `firefox_firefox` (Snap), `org.mozilla.firefox`
/// (Flatpak).
fn search_style(id: &str) -> Option<SearchStyle> {
    const FIREFOX: [&str; 2] = ["firefox", "librewolf"];
    const CHROMIUM: [&str; 7] = [
        "google-chrome",
        "com.google.chrome",
        "chromium",
        "brave",
        "microsoft-edge",
        "com.microsoft.edge",
        "vivaldi",
    ];
    let id = id.to_ascii_lowercase();
    if FIREFOX.iter().any(|name| id.contains(name)) {
        Some(SearchStyle::Firefox)
    } else if CHROMIUM.iter().any(|name| id.contains(name)) {
        Some(SearchStyle::Chromium)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_known_browser_is_asked_in_its_own_way() {
        for (id, exec, wanted) in [
            (
                "firefox.desktop",
                "firefox %u",
                &["firefox", "--search", "a b"][..],
            ),
            (
                "firefox_firefox.desktop",
                "env BAMF_DESKTOP_FILE_HINT=/x/firefox_firefox.desktop /snap/bin/firefox %u",
                &[
                    "env",
                    "BAMF_DESKTOP_FILE_HINT=/x/firefox_firefox.desktop",
                    "/snap/bin/firefox",
                    "--search",
                    "a b",
                ],
            ),
            (
                "org.mozilla.firefox.desktop",
                "/usr/bin/flatpak run --command=firefox --file-forwarding org.mozilla.firefox @@u %u @@",
                &[
                    "/usr/bin/flatpak",
                    "run",
                    "--command=firefox",
                    "--file-forwarding",
                    "org.mozilla.firefox",
                    "--search",
                    "a b",
                ],
            ),
            (
                "google-chrome.desktop",
                "/usr/bin/google-chrome-stable %U",
                &["/usr/bin/google-chrome-stable", "? a b"],
            ),
            (
                "com.brave.Browser.desktop",
                "\"/opt/my apps/brave\" --profile-directory=Default %U",
                &["/opt/my apps/brave", "--profile-directory=Default", "? a b"],
            ),
        ] {
            assert_eq!(search_command(id, exec, "a b").unwrap(), wanted, "{id}");
        }
    }

    #[test]
    fn what_is_not_understood_is_left_to_the_caller() {
        for (id, exec) in [
            ("org.gnome.Epiphany.desktop", "epiphany %U"),
            ("firefox.desktop", "firefox --new-window %u"),
            ("firefox.desktop", "sh -c 'firefox \"%u\"'"),
            ("firefox.desktop", "firefox"),
            ("firefox.desktop", "firefox 'unclosed %u"),
            ("firefox.desktop", "%u"),
            ("firefox.desktop", ""),
        ] {
            assert_eq!(search_command(id, exec, "a b"), None, "{id}: {exec}");
        }
    }

    #[test]
    fn a_mails_text_is_never_an_option_or_more_than_one_argument() {
        let query = "--profile=/x; $(id) \"q\" %u";
        assert_eq!(search_command("firefox.desktop", "firefox %u", query), None);
        assert_eq!(
            search_command("chromium.desktop", "chromium %U", query).unwrap(),
            ["chromium".to_string(), format!("? {query}")]
        );
        assert_eq!(
            search_command("firefox.desktop", "firefox %u", &query[2..]).unwrap(),
            ["firefox", "--search", &query[2..]]
        );
    }
}
