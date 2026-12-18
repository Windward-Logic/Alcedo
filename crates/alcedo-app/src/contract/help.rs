//! Help, the keyboard shortcuts dialog and About: what opens them and what
//! they show. The help page is a bundled file opened at a section; the
//! section is always one of [`HelpTopic`], never free text.

use serde::{Deserialize, Serialize};

/// A section of the bundled help page: GNOME's 18 anchors
/// (`data/resources/help/index.html`). On the wire, the anchor's id.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "lowercase")]
pub enum HelpTopic {
    #[default]
    Overview,
    Layout,
    Accounts,
    Folders,
    Search,
    Reading,
    Conversations,
    Compose,
    Identities,
    Snippets,
    Openpgp,
    Rules,
    Contacts,
    Privacy,
    Notifications,
    Appearance,
    Keyboard,
    Shortcuts,
}

impl HelpTopic {
    /// Every topic, in the page's order.
    pub const ALL: [Self; 18] = [
        Self::Overview,
        Self::Layout,
        Self::Accounts,
        Self::Folders,
        Self::Search,
        Self::Reading,
        Self::Conversations,
        Self::Compose,
        Self::Identities,
        Self::Snippets,
        Self::Openpgp,
        Self::Rules,
        Self::Contacts,
        Self::Privacy,
        Self::Notifications,
        Self::Appearance,
        Self::Keyboard,
        Self::Shortcuts,
    ];

    /// The anchor's id in the help page, as on the wire.
    pub fn anchor(self) -> &'static str {
        match self {
            Self::Overview => "overview",
            Self::Layout => "layout",
            Self::Accounts => "accounts",
            Self::Folders => "folders",
            Self::Search => "search",
            Self::Reading => "reading",
            Self::Conversations => "conversations",
            Self::Compose => "compose",
            Self::Identities => "identities",
            Self::Snippets => "snippets",
            Self::Openpgp => "openpgp",
            Self::Rules => "rules",
            Self::Contacts => "contacts",
            Self::Privacy => "privacy",
            Self::Notifications => "notifications",
            Self::Appearance => "appearance",
            Self::Keyboard => "keyboard",
            Self::Shortcuts => "shortcuts",
        }
    }

    /// The topic whose anchor is `anchor`, if any (a help window's address
    /// names its section this way).
    pub fn from_anchor(anchor: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|topic| topic.anchor() == anchor)
    }
}

/// Where the help window opens: a bundled topic, or a section an extension
/// added to the page the app serves (its id, one of
/// [`HelpPageSections`](crate::help_sections::HelpPageSections)). Not on the
/// wire: a page names a section by its anchor, which the state checks.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum HelpPlace {
    Topic(HelpTopic),
    Added(String),
}

impl HelpPlace {
    /// The section's id in the help page.
    pub fn anchor(&self) -> &str {
        match self {
            Self::Topic(topic) => topic.anchor(),
            Self::Added(id) => id,
        }
    }
}

/// The keyboard shortcuts dialog (GNOME's `adw::ShortcutsDialog`), while it
/// is open: a section per category, each command with a key in effect.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct ShortcutsDialogDto {
    pub title: String,
    pub close: String,
    pub sections: Vec<ShortcutGroupDto>,
}

/// One category's commands and their keys: a section of the shortcuts
/// dialog, a group of the Keyboard tab.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct ShortcutGroupDto {
    pub title: String,
    pub description: Option<String>,
    pub help: Option<HelpTopic>,
    pub rows: Vec<ShortcutRowDto>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct ShortcutRowDto {
    /// The id the user's own key is saved under.
    pub action: String,
    pub title: String,
    /// Where the key works ("When the message list is focused").
    pub subtitle: Option<String>,
    /// The keys to press, one label each (`["Shift", "Ctrl", "R"]`); empty
    /// when the command has none.
    pub keys: Vec<String>,
}

/// Where the host serves the third-party licence notice on the mail origin.
pub const THIRD_PARTY_LICENSES_PATH: &str = "/legal/third-party";

/// The About dialog (GNOME's `adw::AboutDialog`), while it is open: the main
/// page (icon, name, version, a "Legal" row) and the Legal page it opens.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct AboutDialogDto {
    pub title: String,
    pub name: String,
    /// The running app's version.
    pub version: String,
    pub close: String,
    /// The row that opens the Legal page, and that page's title.
    pub legal: String,
    /// The Legal page's "back" button.
    pub back: String,
    /// The licence's SPDX name, as GNOME's Legal page shows it (never
    /// translated).
    pub license: String,
    /// Where the licence text is read. The page sends it as `OpenLink`, so
    /// the one link policy decides; About has no way to open anything else.
    pub license_url: String,
    /// The Legal page's "Third-Party Licenses" row, with the notice's
    /// address on the mail origin. `None` when the app has no notice file
    /// (a development run), so there is no row.
    pub third_party: Option<ThirdPartyLicensesDto>,
}

/// The row that opens the bundled notice of third-party licences.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct ThirdPartyLicensesDto {
    /// The row's text, and the title of the page it opens.
    pub title: String,
    /// The notice, a plain text page the app serves; shown in a frame that
    /// can run nothing.
    pub url: String,
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::HelpTopic;

    const HELP_PAGE: &str = include_str!("../../../../data/resources/help/index.html");

    /// The `id="…"` values of the page's sections (`<section id=…>`).
    fn section_ids() -> BTreeSet<String> {
        HELP_PAGE
            .split("<section")
            .skip(1)
            .filter_map(|tag| {
                let tag = &tag[..tag.find('>')?];
                let start = tag.find("id=\"")? + 4;
                let end = start + tag[start..].find('"')?;
                Some(tag[start..end].to_string())
            })
            .collect()
    }

    #[test]
    fn every_topic_is_a_section_of_the_help_page_and_every_section_a_topic() {
        let topics: BTreeSet<String> = HelpTopic::ALL
            .iter()
            .map(|topic| topic.anchor().to_string())
            .collect();
        assert_eq!(topics.len(), 18);
        assert_eq!(topics, section_ids());
    }

    #[test]
    fn a_topic_travels_as_its_anchor() {
        for topic in HelpTopic::ALL {
            let wire = serde_json::to_value(topic).unwrap();
            assert_eq!(wire, serde_json::json!(topic.anchor()));
            assert_eq!(serde_json::from_value::<HelpTopic>(wire).unwrap(), topic);
        }
    }

    #[test]
    fn free_text_is_not_a_topic() {
        for text in ["", "Overview", "rules#x", "javascript:alert(1)"] {
            assert!(serde_json::from_value::<HelpTopic>(serde_json::json!(text)).is_err());
            assert_eq!(HelpTopic::from_anchor(text), None);
        }
        for topic in HelpTopic::ALL {
            assert_eq!(HelpTopic::from_anchor(topic.anchor()), Some(topic));
        }
    }
}
