//! OpenPGP on screen (Phase 7): the account page's section and its passphrase
//! dialogs, the reader's banner and details, and the composer's Sign and
//! Encrypt switches.
//!
//! Every rule and every word is in Rust (`alcedo_core::pgp_copy`,
//! `recipient_encrypt_ready`, `format_fingerprint_display`); the page draws
//! what these say. **No type here carries a key or a passphrase.** A
//! passphrase goes from the webview to Rust once, inside a [`FormSecret`] of
//! [`PgpAction`] (read in, never written out, `Debug` prints `<redacted>`);
//! a key file is picked and read by Rust and never reaches the webview.
//! Fingerprints are public and shown grouped.

use serde::{Deserialize, Serialize};

use super::accounts::FormSecret;
use super::dto::ConfirmDto;
use super::preferences::RemoveAnswer;

/// What the account page's OpenPGP group says, and what it can do now.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct AccountPgpDto {
    pub labels: AccountPgpLabels,
    /// The account has its own key.
    pub has_key: bool,
    /// "Fingerprint XXXX XXXX …" or "No key configured for this account".
    pub key_subtitle: String,
    pub sign_outgoing: bool,
    /// The Sign switch works only once there is a key.
    pub can_sign_outgoing: bool,
    /// Generate and Import show only while there is no key.
    pub can_generate: bool,
    pub can_export: bool,
    pub can_remove: bool,
    /// The passphrase dialog, while one is open over the page.
    pub dialog: Option<PassphraseDialogDto>,
    /// "Remove OpenPGP key?", while it is asked; Cancel is the default.
    pub remove_question: Option<ConfirmDto>,
}

/// The rows' words, GNOME's msgids.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct AccountPgpLabels {
    pub title: String,
    pub description: String,
    pub key_title: String,
    pub sign_title: String,
    pub sign_subtitle: String,
    pub generate_title: String,
    pub generate_subtitle: String,
    pub import_title: String,
    pub import_subtitle: String,
    pub export_title: String,
    pub export_subtitle: String,
    pub remove_title: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum PassphraseKind {
    /// "Choose a passphrase": a field and its confirmation.
    Generate,
    /// "Import OpenPGP key": one field, blank when the key is not encrypted.
    Import,
}

/// A passphrase dialog: labels and an error from Rust. It never holds what
/// was typed; the page keeps that until Continue.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct PassphraseDialogDto {
    /// Grows with each dialog opened; answers name it.
    pub id: u32,
    pub kind: PassphraseKind,
    pub title: String,
    pub body: String,
    pub passphrase_label: String,
    /// The confirmation field, for a new key only.
    pub confirm_label: Option<String>,
    pub accept_label: String,
    pub cancel_label: String,
    /// Why Continue kept the dialog open (empty or different passphrases).
    pub error: Option<String>,
}

/// What the account page's OpenPGP group sends, on the Preferences page
/// `page`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum PgpAction {
    /// The Generate key row: open the passphrase dialog.
    AskGenerate,
    /// Continue in the Generate dialog `dialog`. Rust compares the two and
    /// keeps the dialog open, with an error, when they are empty or differ.
    Generate {
        dialog: u32,
        #[serde(skip_serializing)]
        #[cfg_attr(feature = "ts", ts(type = "string"))]
        passphrase: FormSecret,
        #[serde(skip_serializing)]
        #[cfg_attr(feature = "ts", ts(type = "string"))]
        confirm: FormSecret,
    },
    /// The Import key row: Rust shows the file dialog and reads the file, then
    /// opens the import passphrase dialog.
    PickKeyFile,
    /// Continue in the Import dialog `dialog`; blank means the key is not
    /// encrypted.
    Import {
        dialog: u32,
        #[serde(skip_serializing)]
        #[cfg_attr(feature = "ts", ts(type = "string"))]
        passphrase: FormSecret,
    },
    /// Cancel, Escape or the close button of either dialog; a picked key is
    /// dropped.
    CancelDialog {
        dialog: u32,
    },
    /// The Export public key row: it goes to the clipboard.
    Export,
    SetSignOutgoing {
        on: bool,
    },
    /// The Remove OpenPGP key row: "Remove OpenPGP key?" is asked first.
    AskRemove,
    /// The answer to "Remove OpenPGP key?" `question`: Remove, or Cancel
    /// (and Escape).
    AnswerRemove {
        question: u32,
        answer: RemoveAnswer,
    },
}

/// The reader's OpenPGP banner: the status of the message, or an Autocrypt
/// key offered by its sender.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct PgpBannerDto {
    pub kind: PgpBannerKind,
    pub title: String,
    /// Drawn as a warning (a signature that did not check out, no decryption).
    pub is_warning: bool,
    /// "Show details", when there are details.
    pub details_label: Option<String>,
    /// "Use key", for an offer.
    pub accept_label: Option<String>,
    /// The details dialog, while it is open.
    pub details: Option<PgpDetailsDto>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum PgpBannerKind {
    Status,
    AutocryptOffer,
}

/// The signature details dialog (GNOME `show_details_dialog`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct PgpDetailsDto {
    pub title: String,
    pub verdict_label: String,
    pub verdict: String,
    pub signer_label: String,
    pub signer: String,
    pub fingerprint_label: String,
    /// Grouped by fours; a fingerprint is public.
    pub fingerprint: String,
    pub close_label: String,
}

/// The composer's Sign and Encrypt switches. Present when the From account
/// has its own key (GNOME shows them then), and while Encrypt is on after the
/// message lost its key, so it can be turned off (Send is refused till then).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct ComposerPgpDto {
    pub sign: bool,
    pub encrypt: bool,
    /// Every recipient has a key.
    pub can_encrypt: bool,
    pub sign_label: String,
    pub encrypt_label: String,
    /// Why Encrypt is off ("Missing public keys for: …", "Add an OpenPGP key
    /// to encrypt messages.").
    pub note: Option<String>,
    /// The explanation lines under the header while Sign or Encrypt is on.
    pub disclosure: Vec<String>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::contract::Intent;

    const SECRET: &str = "correct horse battery staple";

    fn generate(passphrase: &str) -> Intent {
        Intent::Pgp {
            page: 3,
            action: PgpAction::Generate {
                dialog: 1,
                passphrase: FormSecret::new(passphrase),
                confirm: FormSecret::new(passphrase),
            },
        }
    }

    #[test]
    fn a_passphrase_is_read_from_the_page_but_never_written_or_printed() {
        let text = format!(
            r#"{{"type":"Pgp","page":3,"action":{{"kind":"generate","dialog":1,"passphrase":"{SECRET}","confirm":"{SECRET}"}}}}"#
        );
        let read: Intent = serde_json::from_str(&text).expect("the page's intent");
        assert_eq!(read, generate(SECRET));

        let written = serde_json::to_string(&read).expect("serialises");
        assert!(!written.contains(SECRET), "serialised: {written}");
        let printed = format!("{read:?}");
        assert!(!printed.contains(SECRET), "debug: {printed}");
        assert!(printed.contains("<redacted>"));
    }

    #[test]
    fn the_import_passphrase_is_redacted_too() {
        let import = Intent::Pgp {
            page: 3,
            action: PgpAction::Import {
                dialog: 2,
                passphrase: FormSecret::new(SECRET),
            },
        };
        assert!(!format!("{import:?}").contains(SECRET));
        assert!(!serde_json::to_string(&import).unwrap().contains(SECRET));
    }
}
