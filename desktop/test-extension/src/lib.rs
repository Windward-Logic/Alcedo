//! The "echo" extension: the smallest extension that uses every layer of the
//! desktop extension seam, so the public repository can prove the seam in
//! end-to-end runs without any private code.
//!
//! One name, `echo`, ties its three sides together:
//! - [`EchoRules`] (screen rules): the "Echo" list in the sidebar, the "Echo"
//!   row action, the "Echo" Preferences page, the "Echo searches" section
//!   with its row menu and save item, the reader bar over mail opened in the
//!   "Echo" list and the "Echo group" switch under General; the own
//!   addresses and the network state it is told, an invitation it takes
//!   (named `echo-…`, or any while its page's switch is on), and its page
//!   opened at a focus from the echo space;
//! - [`EchoHost`] (app side): answers the rules' `Hello` with `Hi`, a toast
//!   of the help guide's length, and a toast of the size of a text file it
//!   asks the person for (the app's file dialog);
//! - [`EchoSync`] (engine side): answers `Ping` with `Pong` and fills the
//!   list from the stored Inbox;
//! - the web module in `web/`, which draws the Preferences page and group,
//!   the reader bar and the overlay the save item opens;
//! - [`help_sections`]: the "Echo guide" section of the help page, which its
//!   Preferences page opens.
//!
//! Test code, built only into `alcedo-desktop-test-ext`, which is never
//! bundled or shipped.

#![cfg_attr(not(test), deny(clippy::too_many_lines))]

mod host;
mod rules;
mod sync;

use alcedo_app::help_sections::HelpSectionSpec;
use alcedo_core::ExtensionListId;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

pub use host::EchoHost;
pub use rules::EchoRules;
pub use sync::EchoSync;

/// The extension's name on every side.
pub const NAME: &str = "echo";

/// The id of the section this extension adds to the help guide.
pub const HELP_SECTION: &str = "echo-guide";

/// The help guide's "Echo guide" section, after the overview.
pub fn help_sections() -> Vec<HelpSectionSpec> {
    vec![HelpSectionSpec {
        id: HELP_SECTION.into(),
        nav_label: "Echo guide".into(),
        html: "        <h2>Echo guide</h2>\n        <p>The echo extension's own section of the guide, for the end-to-end checks.</p>".into(),
        after: "overview".into(),
    }]
}

/// The one list this extension shows. Fixed, so the e2e run can name it.
pub const LIST: ExtensionListId =
    ExtensionListId(Uuid::from_u128(0xec80_0000_0000_4000_8000_0000_0000_0001));

/// The two saved searches in the "Echo searches" section, fixed as [`LIST`] is.
pub const STARRED: ExtensionListId =
    ExtensionListId(Uuid::from_u128(0xec80_0000_0000_4000_8000_0000_0000_0002));
pub const UNREAD: ExtensionListId =
    ExtensionListId(Uuid::from_u128(0xec80_0000_0000_4000_8000_0000_0000_0003));

/// How many Inbox messages the list holds.
pub const LIST_LENGTH: u32 = 3;

/// What the page and the rules ask of the engine side.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum Request {
    Ping { n: u32 },
    Fill { list: ExtensionListId },
}

/// What the rules ask of the host side (`Effect::Extension`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum HostRequest {
    /// Answered to the rules with [`HostAnswer::Hi`].
    Hello,
    /// Answered with a toast that holds the length of the help guide's text.
    GuideLength,
    /// Asks the person for a text file and toasts how many bytes it holds
    /// (never its name or path).
    PickFile,
}

/// What the host side tells the rules (`HostContext::tell_rules`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum HostAnswer {
    Hi,
}

/// What the engine side tells the rules.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum Event {
    Pong { n: u32 },
}

/// The engine side's answer to `request` that needs no store: `Ping{n}` is
/// answered with `Pong{n}`.
pub fn reply_to(request: &Request) -> Option<Event> {
    match request {
        Request::Ping { n } => Some(Event::Pong { n: *n }),
        Request::Fill { .. } => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_echo_guide_section_can_be_opened_by_its_id() {
        let sections = alcedo_app::help_sections::HelpPageSections::new(&help_sections());
        assert_eq!(
            sections.place(HELP_SECTION),
            Some(alcedo_app::contract::HelpPlace::Added(HELP_SECTION.into()))
        );
    }

    #[test]
    fn ping_answers_pong() {
        assert_eq!(
            reply_to(&Request::Ping { n: 7 }),
            Some(Event::Pong { n: 7 })
        );
        assert_eq!(reply_to(&Request::Fill { list: LIST }), None);
    }
}
