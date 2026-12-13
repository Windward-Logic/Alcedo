//! What a send takes from the settings, and the notice the composer shows
//! while two of them are on. Both apps use it. Pure: it reads a settings
//! value it is given and never the page's.
//!
//! - A read receipt is asked for only while "Request read receipts" is on.
//! - The tracking pixel goes in only while "Insert tracking pixel" is on and
//!   its address is a well-formed `https` one
//!   ([`effective_tracking_pixel_url`]).
//! - The recipients are added to the address book only while "Add outgoing
//!   addresses to Unapproved" is on.

use std::fmt;

use alcedo_core::ComposeDraft;
use alcedo_i18n::{n_, trm};

use crate::contract::SettingsDto;
use crate::settings_rules::effective_tracking_pixel_url;

const MDN_DISCLOSURE: &str = n_!("Recipients may be notified when this is read.");
const PIXEL_DISCLOSURE: &str = n_!("A tracking image will be inserted.");

/// The three settings a message is sent with, fixed when it is sent.
#[derive(Clone, PartialEq, Eq)]
pub struct SendOptions {
    pub request_mdn: bool,
    pub tracking_pixel_url: Option<String>,
    pub collect_outgoing_contacts: bool,
}

// By hand: the tracking address is the user's, and no log line may carry it.
impl fmt::Debug for SendOptions {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SendOptions")
            .field("request_mdn", &self.request_mdn)
            .field("has_tracking_pixel", &self.tracking_pixel_url.is_some())
            .field("collect_outgoing_contacts", &self.collect_outgoing_contacts)
            .finish()
    }
}

impl SendOptions {
    pub fn from_settings(settings: &SettingsDto) -> Self {
        Self {
            request_mdn: settings.request_mdn,
            tracking_pixel_url: effective_tracking_pixel_url(
                settings.insert_tracking_pixel,
                &settings.tracking_pixel_url,
            ),
            collect_outgoing_contacts: settings.collect_outgoing_contacts,
        }
    }

    /// Put these on `draft`, in place of what it holds.
    pub fn apply(&self, draft: &mut ComposeDraft) {
        draft.request_mdn = self.request_mdn;
        draft
            .tracking_pixel_url
            .clone_from(&self.tracking_pixel_url);
        draft.collect_outgoing_contacts = self.collect_outgoing_contacts;
    }
}

/// The composer's notice while read receipts or the tracking pixel are on,
/// as GNOME's banner words it: keyed on the two switches, so it also shows
/// while the pixel's address cannot be used. `None` while both are off.
pub fn disclosure(request_mdn: bool, insert_tracking_pixel: bool) -> Option<String> {
    match (request_mdn, insert_tracking_pixel) {
        (true, true) => Some(format!(
            "{} {}",
            trm!(MDN_DISCLOSURE),
            trm!(PIXEL_DISCLOSURE)
        )),
        (true, false) => Some(trm!(MDN_DISCLOSURE).to_string()),
        (false, true) => Some(trm!(PIXEL_DISCLOSURE).to_string()),
        (false, false) => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn settings(mdn: bool, pixel: bool, url: &str, collect: bool) -> SettingsDto {
        SettingsDto {
            request_mdn: mdn,
            insert_tracking_pixel: pixel,
            tracking_pixel_url: url.into(),
            collect_outgoing_contacts: collect,
            ..SettingsDto::default()
        }
    }

    #[test]
    fn the_notice_names_what_is_on() {
        assert_eq!(disclosure(false, false), None);
        assert_eq!(
            disclosure(true, false).as_deref(),
            Some("Recipients may be notified when this is read.")
        );
        assert_eq!(
            disclosure(false, true).as_deref(),
            Some("A tracking image will be inserted.")
        );
        assert_eq!(
            disclosure(true, true).as_deref(),
            Some(
                "Recipients may be notified when this is read. A tracking image will be inserted."
            )
        );
    }

    #[test]
    fn the_options_follow_the_settings() {
        let on =
            SendOptions::from_settings(&settings(true, true, "https://t.example/p.gif", false));
        assert!(on.request_mdn);
        assert_eq!(
            on.tracking_pixel_url.as_deref(),
            Some("https://t.example/p.gif")
        );
        assert!(!on.collect_outgoing_contacts);
    }

    #[test]
    fn a_debug_line_never_holds_the_tracking_address() {
        let options = SendOptions::from_settings(&settings(
            false,
            true,
            "https://secret.example/p.gif",
            true,
        ));
        assert!(!format!("{options:?}").contains("secret"));
    }
}
