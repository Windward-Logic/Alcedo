//! The extensions' spaces: whole-window areas beside Mail and Contacts, each
//! with a rail button. Rust decides which one is shown; the page mounts the
//! extension's component for it in place of the mail.

use serde::{Deserialize, Serialize};

use super::dto::ActionIcon;

/// The rail's extension buttons and the space on screen.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct SpacesDto {
    /// One per space an extension offers, in rail order (after Contacts).
    /// Empty with no extension: the rail is as it was.
    pub spaces: Vec<SpaceDto>,
    /// The `action` of the space on screen; `None` while the mail or
    /// Contacts is.
    pub shown: Option<String>,
}

/// One space's rail button.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct SpaceDto {
    /// What the button runs (`RunAction`): `space:<extension>:<space>`.
    pub action: String,
    /// The extension whose web component draws it.
    pub extension: String,
    /// The space's id, under which that component is registered.
    pub space: String,
    /// The tooltip, the accessible name and the area's label.
    pub title: String,
    pub icon: ActionIcon,
}
