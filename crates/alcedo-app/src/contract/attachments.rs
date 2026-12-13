//! The open message's attachments: what the reader's chips show and what
//! they send (GNOME `reader.rs` chips, Open, Save to File…, Save All…).
//!
//! Task 6.7a owns this file: the chips' rules, the risky question and the
//! open and save paths fill what is declared here.

use alcedo_core::{AttachmentKind, MessageId};
use serde::{Deserialize, Serialize};

/// One attachment of the open message.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct AttachmentDto {
    pub name: String,
    pub mime: String,
    pub size_label: String,
    pub sha256: String,
    /// The chip's tile, as GNOME draws it.
    pub kind: AttachmentKindDto,
    /// A type that asks before it is opened or saved
    /// (`risky-attachment-extensions`, `risky-attachment-mime-types`).
    pub is_risky: bool,
    /// Its bytes are here, so Open and Save work at once.
    pub is_ready: bool,
}

/// GNOME's attachment tiles (`alcedo_core::AttachmentKind`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum AttachmentKindDto {
    Pdf,
    Document,
    Spreadsheet,
    Presentation,
    Image,
    Audio,
    Video,
    Archive,
    Calendar,
    Contact,
    Email,
    Key,
    Code,
    Text,
    Generic,
}

impl From<AttachmentKind> for AttachmentKindDto {
    fn from(kind: AttachmentKind) -> Self {
        match kind {
            AttachmentKind::Pdf => Self::Pdf,
            AttachmentKind::Document => Self::Document,
            AttachmentKind::Spreadsheet => Self::Spreadsheet,
            AttachmentKind::Presentation => Self::Presentation,
            AttachmentKind::Image => Self::Image,
            AttachmentKind::Audio => Self::Audio,
            AttachmentKind::Video => Self::Video,
            AttachmentKind::Archive => Self::Archive,
            AttachmentKind::Calendar => Self::Calendar,
            AttachmentKind::Contact => Self::Contact,
            AttachmentKind::Email => Self::Email,
            AttachmentKind::Key => Self::Key,
            AttachmentKind::Code => Self::Code,
            AttachmentKind::Text => Self::Text,
            AttachmentKind::Generic => Self::Generic,
        }
    }
}

/// The reader's "Save all" button (GNOME shows it for two or more files).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum SaveAllDto {
    #[default]
    Hidden,
    /// Shown, but the files are still loading.
    Loading,
    Ready,
}

/// What a chip, its menu or "Save all" asks for. The page names an
/// attachment by its message and hash; Rust checks both against the reader.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum AttachmentAction {
    /// A click on the chip, or "Open": the system's app for its type.
    Open {
        #[cfg_attr(feature = "ts", ts(type = "number"))]
        message: MessageId,
        sha256: String,
    },
    /// "Save to File…": the system's save dialog.
    Save {
        #[cfg_attr(feature = "ts", ts(type = "number"))]
        message: MessageId,
        sha256: String,
    },
    /// "Save All…": a folder dialog, then every file of the message.
    SaveAll {
        #[cfg_attr(feature = "ts", ts(type = "number"))]
        message: MessageId,
    },
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::contract::Intent;

    #[test]
    fn every_gnome_tile_has_its_own_wire_name() {
        let names: std::collections::BTreeSet<String> = AttachmentKind::ALL
            .into_iter()
            .map(|kind| serde_json::to_string(&AttachmentKindDto::from(kind)).unwrap())
            .collect();
        assert_eq!(names.len(), AttachmentKind::ALL.len());
        assert!(names.contains("\"pdf\""));
    }

    #[test]
    fn an_attachment_intent_travels_tagged_by_its_action() {
        let intent: Intent = serde_json::from_value(serde_json::json!({
            "type": "Attachment",
            "action": {"kind": "open", "message": 7, "sha256": "ab"},
        }))
        .unwrap();
        assert_eq!(
            intent,
            Intent::Attachment {
                action: AttachmentAction::Open {
                    message: MessageId(7),
                    sha256: "ab".into(),
                },
            }
        );
        let save_all = serde_json::to_value(AttachmentAction::SaveAll {
            message: MessageId(7),
        })
        .unwrap();
        assert_eq!(
            save_all,
            serde_json::json!({"kind": "save_all", "message": 7})
        );
    }

    #[test]
    fn save_all_is_hidden_unless_set() {
        assert_eq!(SaveAllDto::default(), SaveAllDto::Hidden);
        assert_eq!(
            serde_json::to_string(&SaveAllDto::Loading).unwrap(),
            "\"loading\""
        );
    }
}
