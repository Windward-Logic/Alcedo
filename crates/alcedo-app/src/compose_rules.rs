//! Rules of the composer that both front ends follow: how the From list reads,
//! which format a new message starts in, when From follows the folder on
//! screen, and when a draft holds something.

use std::collections::HashMap;

use alcedo_core::{Account, AccountId, AccountIdentity, ComposeFormat, ComposeFromChoice};
use uuid::Uuid;

/// Between the account and the format in an entry of
/// `compose-format-by-account`.
const FORMAT_SEPARATOR: char = '\u{1f}';

/// An account in the composer's Account list.
pub fn from_account_label(account: &Account) -> String {
    let label = account.label();
    if label == account.email {
        account.email.clone()
    } else {
        format!("{label} <{}>", account.email)
    }
}

/// An identity in the From list.
pub fn from_identity_label(identity: &AccountIdentity) -> String {
    named_address(&identity.display_name, &identity.email)
}

/// What the From field shows for `choice`.
pub fn from_label(
    choice: &ComposeFromChoice,
    account: &Account,
    identities: &[AccountIdentity],
) -> String {
    match choice {
        ComposeFromChoice::Account => account.email.clone(),
        ComposeFromChoice::Identity(id) => identities
            .iter()
            .find(|identity| identity.id == *id)
            .map(from_identity_label)
            .unwrap_or_else(|| account.email.clone()),
        ComposeFromChoice::Custom {
            display_name,
            email,
        } => named_address(display_name, email),
    }
}

fn named_address(display_name: &str, email: &str) -> String {
    let name = display_name.trim();
    if name.is_empty() || name.eq_ignore_ascii_case(email) {
        email.to_string()
    } else {
        format!("{name} <{email}>")
    }
}

/// The From list of an account: its own address, then its identities.
pub fn from_choices(identities: &[AccountIdentity]) -> Vec<ComposeFromChoice> {
    let mut choices = vec![ComposeFromChoice::Account];
    choices.extend(
        identities
            .iter()
            .map(|identity| ComposeFromChoice::Identity(identity.id)),
    );
    choices
}

/// Whether a composer's From moves to the account now on screen. A reply or
/// forward stays with the account of the mail it answers.
pub fn should_retarget_from(
    composer_account: AccountId,
    selected_account: AccountId,
    is_reply_or_forward: bool,
) -> bool {
    !is_reply_or_forward && composer_account != selected_account
}

/// The `compose-format-by-account` entries for `overrides`, in a fixed order.
pub fn encode_format_overrides(overrides: &HashMap<AccountId, ComposeFormat>) -> Vec<String> {
    let mut entries: Vec<String> = overrides
        .iter()
        .map(|(account, format)| format!("{}{FORMAT_SEPARATOR}{}", account.0, format.as_str()))
        .collect();
    entries.sort();
    entries
}

/// Entries that do not name an account and a format are left out.
pub fn decode_format_overrides(
    entries: impl IntoIterator<Item = impl AsRef<str>>,
) -> HashMap<AccountId, ComposeFormat> {
    entries
        .into_iter()
        .filter_map(|entry| {
            let (account, format) = entry.as_ref().split_once(FORMAT_SEPARATOR)?;
            if format.is_empty() {
                return None;
            }
            let account = AccountId(Uuid::parse_str(account).ok()?);
            Some((account, ComposeFormat::from_gsettings(format)))
        })
        .collect()
}

/// The format a new message from `account` starts in: its own setting, else
/// the one for all accounts.
pub fn format_for_account(
    default: ComposeFormat,
    overrides: &HashMap<AccountId, ComposeFormat>,
    account: AccountId,
) -> ComposeFormat {
    overrides.get(&account).copied().unwrap_or(default)
}

/// The accounts' own formats after `chosen` was picked for `account`. One
/// that matches the format for all accounts is not kept, so a later change of
/// that format reaches the account too.
pub fn format_overrides_after_choice(
    default: ComposeFormat,
    mut overrides: HashMap<AccountId, ComposeFormat>,
    account: AccountId,
    chosen: ComposeFormat,
) -> HashMap<AccountId, ComposeFormat> {
    if chosen == default {
        overrides.remove(&account);
    } else {
        overrides.insert(account, chosen);
    }
    overrides
}

/// What changing a message's format does to what is written.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FormatSwitch {
    /// It is the format the message has already.
    Keep,
    /// Convert the body; nothing is lost.
    Convert,
    /// The body holds formatting the new format cannot keep: ask before
    /// converting.
    AskFirst,
}

/// What switching a body written in `from` to `to` does. GNOME converts
/// without asking; like Gmail, Outlook and Apple Mail, Alcedo asks first when
/// HTML formatting would be lost. Plain text and Markdown keep the text as it
/// is, and HTML keeps what either says.
pub fn format_switch(from: ComposeFormat, to: ComposeFormat, body: &str) -> FormatSwitch {
    if from == to {
        FormatSwitch::Keep
    } else if from == ComposeFormat::Html && alcedo_html::html_has_formatting(body) {
        FormatSwitch::AskFirst
    } else {
        FormatSwitch::Convert
    }
}

/// What a composer holds, as far as closing it without asking is concerned.
#[derive(Clone, Copy, Debug, Default)]
pub struct DraftContents<'a> {
    /// Something is typed in To, Cc or Bcc.
    pub has_recipients: bool,
    pub subject: &'a str,
    pub body: &'a str,
    /// An attachment or an inline image.
    pub has_files: bool,
}

impl DraftContents<'_> {
    /// Discarding this would lose something the user may want.
    pub fn has_something_to_lose(&self) -> bool {
        self.has_recipients
            || !self.subject.trim().is_empty()
            || !self.body.trim().is_empty()
            || self.has_files
    }
}

#[cfg(test)]
mod tests {
    use alcedo_core::{AuthMethod, IdentityId};

    use super::*;

    fn account(id: u128, display_name: &str, username: &str) -> Account {
        Account {
            id: AccountId(Uuid::from_u128(id)),
            email: "alice@example.com".to_string(),
            username: username.to_string(),
            split_credentials: false,
            smtp_username: String::new(),
            display_name: display_name.to_string(),
            sender_name: String::new(),
            imap_host: String::new(),
            imap_port: 993,
            smtp_host: String::new(),
            smtp_port: 465,
            smtp_starttls: false,
            auth: AuthMethod::Password,
            accent_color: String::new(),
            avatar_text: String::new(),
            avatar_image: Vec::new(),
        }
    }

    fn identity(id: u128, display_name: &str, email: &str) -> AccountIdentity {
        AccountIdentity {
            id: IdentityId(Uuid::from_u128(id)),
            account_id: AccountId(Uuid::nil()),
            display_name: display_name.to_string(),
            email: email.to_string(),
        }
    }

    #[test]
    fn composer_from_account_label_includes_email_when_named() {
        let named = account(0, "Work", "imapuser");
        assert_eq!(from_account_label(&named), "Work <alice@example.com>");
        let unnamed = account(0, "", "");
        assert_eq!(from_account_label(&unnamed), "alice@example.com");
    }

    #[test]
    fn the_from_list_has_the_account_address_and_each_identity() {
        let saved = identity(7, "Hamblin", "hamblin@codeinfusion.example");
        let choices = from_choices(std::slice::from_ref(&saved));
        assert_eq!(
            choices,
            vec![
                ComposeFromChoice::Account,
                ComposeFromChoice::Identity(saved.id),
            ]
        );
        let labels: Vec<String> = choices
            .iter()
            .map(|choice| {
                from_label(
                    choice,
                    &account(0, "Work", "u"),
                    std::slice::from_ref(&saved),
                )
            })
            .collect();
        assert_eq!(
            labels,
            [
                "alice@example.com",
                "Hamblin <hamblin@codeinfusion.example>"
            ]
        );
    }

    #[test]
    fn composer_from_identity_label_bare_email_when_empty_or_same() {
        for name in ["", "alias@example.com"] {
            let bare = identity(0, name, "alias@example.com");
            assert_eq!(from_identity_label(&bare), "alias@example.com");
        }
        let named = identity(0, "Work Alias", "alias@example.com");
        assert_eq!(
            from_identity_label(&named),
            "Work Alias <alias@example.com>"
        );
    }

    #[test]
    fn retarget_new_compose_when_account_changes() {
        let alcedo = AccountId(Uuid::from_u128(1));
        let codeinfusion = AccountId(Uuid::from_u128(2));
        assert!(should_retarget_from(alcedo, codeinfusion, false));
        assert!(!should_retarget_from(alcedo, alcedo, false));
        assert!(!should_retarget_from(alcedo, codeinfusion, true));
    }

    #[test]
    fn compose_format_overrides_round_trip() {
        let map = HashMap::from([
            (AccountId(Uuid::from_u128(1)), ComposeFormat::Html),
            (AccountId(Uuid::from_u128(2)), ComposeFormat::Markdown),
        ]);
        assert_eq!(decode_format_overrides(encode_format_overrides(&map)), map);
    }

    #[test]
    fn compose_format_overrides_skips_malformed_rows() {
        let account = AccountId(Uuid::from_u128(3));
        let valid = format!("{}{FORMAT_SEPARATOR}html", account.0);
        let entries = [
            "no separator".to_string(),
            format!("not-a-uuid{FORMAT_SEPARATOR}html"),
            format!("{}{FORMAT_SEPARATOR}", account.0),
            valid,
        ];
        assert_eq!(
            decode_format_overrides(entries),
            HashMap::from([(account, ComposeFormat::Html)])
        );
    }

    #[test]
    fn an_accounts_own_format_wins_over_the_general_one() {
        let own = AccountId(Uuid::from_u128(1));
        let other = AccountId(Uuid::from_u128(2));
        let overrides = HashMap::from([(own, ComposeFormat::Markdown)]);
        let format = |account| format_for_account(ComposeFormat::Html, &overrides, account);
        assert_eq!(format(own), ComposeFormat::Markdown);
        assert_eq!(format(other), ComposeFormat::Html);
    }

    #[test]
    fn a_chosen_format_is_kept_for_the_account_unless_it_is_the_general_one() {
        let own = AccountId(Uuid::from_u128(1));
        let other = AccountId(Uuid::from_u128(2));
        let start = HashMap::from([(other, ComposeFormat::Markdown)]);
        let chosen =
            format_overrides_after_choice(ComposeFormat::Plain, start, own, ComposeFormat::Html);
        assert_eq!(
            chosen,
            HashMap::from([(own, ComposeFormat::Html), (other, ComposeFormat::Markdown)])
        );
        let back =
            format_overrides_after_choice(ComposeFormat::Plain, chosen, own, ComposeFormat::Plain);
        assert_eq!(back, HashMap::from([(other, ComposeFormat::Markdown)]));
    }

    #[test]
    fn leaving_formatted_html_is_asked_about_first() {
        let bold = "<div><b>Hello</b></div>";
        for to in [ComposeFormat::Plain, ComposeFormat::Markdown] {
            assert_eq!(
                format_switch(ComposeFormat::Html, to, bold),
                FormatSwitch::AskFirst
            );
        }
        assert_eq!(
            format_switch(ComposeFormat::Html, ComposeFormat::Html, bold),
            FormatSwitch::Keep
        );
    }

    #[test]
    fn a_switch_that_loses_nothing_converts_at_once() {
        let cases = [
            (
                ComposeFormat::Html,
                ComposeFormat::Plain,
                "<div>Hello</div>",
            ),
            (ComposeFormat::Html, ComposeFormat::Markdown, ""),
            (
                ComposeFormat::Plain,
                ComposeFormat::Html,
                "**not yet bold**",
            ),
            (ComposeFormat::Markdown, ComposeFormat::Html, "**bold**"),
            (ComposeFormat::Markdown, ComposeFormat::Plain, "**bold**"),
            (ComposeFormat::Plain, ComposeFormat::Markdown, "text"),
        ];
        for (from, to, body) in cases {
            assert_eq!(
                format_switch(from, to, body),
                FormatSwitch::Convert,
                "{from:?} to {to:?}"
            );
        }
    }

    #[test]
    fn an_empty_or_blank_draft_has_nothing_to_lose() {
        let blank = DraftContents {
            subject: "  ",
            body: "\n\n",
            ..DraftContents::default()
        };
        assert!(!blank.has_something_to_lose());
    }

    #[test]
    fn a_recipient_a_subject_a_body_or_a_file_is_something_to_lose() {
        let empty = DraftContents::default();
        for draft in [
            DraftContents {
                has_recipients: true,
                ..empty
            },
            DraftContents {
                subject: "Hi",
                ..empty
            },
            DraftContents {
                body: "Hello",
                ..empty
            },
            DraftContents {
                has_files: true,
                ..empty
            },
        ] {
            assert!(draft.has_something_to_lose(), "{draft:?}");
        }
    }
}
