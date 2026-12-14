//! Meeting invitation banner: summary, RSVP and "Add to Calendar".

use alcedo_i18n::tr;
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

pub use alcedo_app::invite_banner::response_summary;
use alcedo_app::invite_banner::{
    WhenFormat, format_invite_when as shared_invite_when, invitation_title, invite_text,
    loading_text, unreadable_text,
};
use alcedo_core::{
    BodyAttachment, MessageId, ParticipationStatus, is_calendar_part, parse_ics_with_method,
};
use alcedo_widgets::CidCache;
use chrono::{DateTime, Utc};
use relm4::Sender;
use relm4::adw::prelude::*;
use relm4::gtk;

use crate::app::AppMsg;
use crate::calendar_clock::clock_style;
use crate::extension::CalendarInvite;
use crate::meeting_rsvp::{MeetingBannerHandles, build_rsvp_buttons, offer_add_to_calendar};

/// Reader widgets for a calendar invitation banner.
pub struct MeetingBanner {
    pub root: gtk::Box,
    title: gtk::Label,
    when: gtk::Label,
    where_label: gtk::Label,
    rsvp_box: gtk::Box,
    /// Replaces the RSVP buttons once a reply has gone out.
    response_box: gtk::Box,
    response_label: gtk::Label,
    add_btn: gtk::Button,
    state: Rc<RefCell<Option<CalendarInvite>>>,
    cid_cache: Rc<RefCell<Option<CidCache>>>,
    button_ready: Rc<RefCell<bool>>,
    message_id: Rc<RefCell<Option<MessageId>>>,
    account_email: Rc<RefCell<String>>,
    /// Replies sent this session, so the banner keeps showing them when the
    /// reader is redrawn. Owned by this banner (one per reader), GTK thread only.
    responses: Rc<RefCell<HashMap<MessageId, ParticipationStatus>>>,
}

/// Format event start/end for the reader banner (viewer zone, with abbreviation).
pub fn format_invite_when(start: DateTime<Utc>, end: DateTime<Utc>, all_day: bool) -> String {
    format_invite_when_with_zones(start, end, all_day, chrono_tz::Tz::UTC)
}

/// Same as [`format_invite_when`] but uses explicit zones for tests (no machine zone).
pub fn format_invite_when_with_zones(
    start: DateTime<Utc>,
    end: DateTime<Utc>,
    all_day: bool,
    viewer: chrono_tz::Tz,
) -> String {
    shared_invite_when(start, end, all_day, &when_format(viewer))
}

/// The "when" line's look here: the desktop's clock setting and GLib's
/// dates in the user's language.
fn when_format(viewer: chrono_tz::Tz) -> WhenFormat<'static> {
    WhenFormat {
        viewer,
        clock: clock_style(),
        write_date: &crate::local_time::format_date,
    }
}

/// Build a hidden meeting banner inserted below the reader header zone.
pub fn build_meeting_banner() -> MeetingBanner {
    let icon = gtk::Image::from_icon_name("x-office-calendar-symbolic");
    icon.add_css_class("alcedo-attachment-card-icon");
    icon.set_valign(gtk::Align::Start);

    let title = gtk::Label::builder()
        .css_classes(["alcedo-meeting-banner-title"])
        .xalign(0.0)
        .hexpand(true)
        .ellipsize(gtk::pango::EllipsizeMode::End)
        .max_width_chars(40)
        .build();

    let when = gtk::Label::builder()
        .css_classes(["alcedo-meeting-banner-meta", "dim-label"])
        .xalign(0.0)
        .hexpand(true)
        .ellipsize(gtk::pango::EllipsizeMode::End)
        .max_width_chars(40)
        .build();

    let where_label = gtk::Label::builder()
        .css_classes(["alcedo-meeting-banner-meta", "dim-label"])
        .xalign(0.0)
        .hexpand(true)
        .ellipsize(gtk::pango::EllipsizeMode::End)
        .max_width_chars(40)
        .build();

    let rsvp_box = gtk::Box::builder()
        .orientation(gtk::Orientation::Horizontal)
        .spacing(0)
        .visible(false)
        .build();

    let response_label = gtk::Label::builder()
        .css_classes(["alcedo-meeting-banner-response"])
        .valign(gtk::Align::Center)
        .build();
    let change_btn = gtk::Button::builder()
        // TRANSLATORS: button (verb) after an invitation reply was sent; shows Accept / Tentative / Decline again.
        .label(tr!("Change"))
        .css_classes(["flat"])
        .tooltip_text(tr!("Send a different response"))
        .valign(gtk::Align::Center)
        .build();
    let response_box = gtk::Box::builder()
        .orientation(gtk::Orientation::Horizontal)
        .spacing(6)
        .valign(gtk::Align::Center)
        .visible(false)
        .build();
    response_box.append(&response_label);
    response_box.append(&change_btn);
    // Weak: the button lives inside `response_box`, so strong captures would
    // keep the reader page alive after its window closes.
    change_btn.connect_clicked({
        let rsvp_box = rsvp_box.downgrade();
        let response_box = response_box.downgrade();
        move |_| {
            let (Some(rsvp_box), Some(response_box)) = (rsvp_box.upgrade(), response_box.upgrade())
            else {
                return;
            };
            response_box.set_visible(false);
            rsvp_box.set_visible(true);
        }
    });

    let add_btn = gtk::Button::builder()
        .label(tr!("Add to Calendar"))
        .css_classes(["suggested-action"])
        .tooltip_text(tr!("Add this meeting to a calendar"))
        .valign(gtk::Align::Center)
        .halign(gtk::Align::End)
        .build();

    let labels = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(2)
        .hexpand(true)
        .build();
    labels.append(&title);
    labels.append(&when);
    labels.append(&where_label);

    let root = gtk::Box::builder()
        .orientation(gtk::Orientation::Horizontal)
        .spacing(8)
        .css_classes(["alcedo-meeting-banner"])
        .visible(false)
        .accessible_role(gtk::AccessibleRole::Group)
        .build();
    root.append(&icon);
    root.append(&labels);
    root.append(&rsvp_box);
    root.append(&response_box);
    root.append(&add_btn);

    let state = Rc::new(RefCell::new(None));
    let cid_cache = Rc::new(RefCell::new(None::<CidCache>));
    let button_ready = Rc::new(RefCell::new(false));
    let message_id = Rc::new(RefCell::new(None));
    let account_email = Rc::new(RefCell::new(String::new()));
    let responses = Rc::new(RefCell::new(HashMap::new()));

    add_btn.connect_clicked({
        let state = state.clone();
        let cid_cache = cid_cache.clone();
        let button_ready = button_ready.clone();
        move |add_btn| {
            if !*button_ready.borrow() {
                return;
            }
            let Some(invite) = state.borrow().clone() else {
                return;
            };
            offer_add_to_calendar(add_btn, &invite, cid_cache.borrow().as_ref());
        }
    });

    MeetingBanner {
        root,
        title,
        when,
        where_label,
        rsvp_box,
        response_box,
        response_label,
        add_btn,
        state,
        cid_cache,
        button_ready,
        message_id,
        account_email,
        responses,
    }
}

impl MeetingBanner {
    /// Widget the calendar chooser should point at.
    ///
    /// The banner itself: Accept disables the RSVP row while the reply sends,
    /// and a popover parented there would be disabled with it, leaving the
    /// calendar choices greyed out. "Add to Calendar" is hidden while the
    /// RSVP buttons show, and a popover on a hidden widget never appears.
    pub fn calendar_destination_anchor(&self) -> gtk::Widget {
        self.root.clone().upcast()
    }

    /// Record a sent reply and show it in place of the RSVP buttons.
    pub(crate) fn mark_responded(&self, message_id: MessageId, status: ParticipationStatus) {
        self.responses.borrow_mut().insert(message_id, status);
        if *self.message_id.borrow() == Some(message_id) {
            self.show_response(status);
        }
    }

    fn show_response(&self, status: ParticipationStatus) {
        self.response_label.set_label(&response_summary(status));
        self.rsvp_box.set_sensitive(true);
        self.rsvp_box.set_visible(false);
        self.response_box.set_visible(true);
    }

    /// Open the invitation file in the system's calendar app (used when no
    /// extension has calendars of its own).
    pub(crate) fn open_invitation_file(&self) {
        let Some(invite) = self.state.borrow().clone() else {
            return;
        };
        let Some(cache) = self.cid_cache.borrow().clone() else {
            return;
        };
        if invite.sha256.is_empty() {
            return;
        }
        let parent = self
            .root
            .root()
            .and_then(|root| root.downcast::<gtk::Window>().ok());
        crate::reader::open_attachment_file(&cache, &invite.sha256, &invite.filename, parent);
    }

    pub(crate) fn mark_rsvp_in_progress(&self) {
        self.rsvp_box.set_sensitive(false);
    }

    pub(crate) fn mark_rsvp_idle(&self) {
        self.rsvp_box.set_sensitive(true);
    }

    #[cfg(test)]
    pub(crate) fn rsvp_buttons_enabled(&self) -> bool {
        self.rsvp_box.is_sensitive()
    }

    pub(crate) fn handles(&self) -> MeetingBannerHandles {
        MeetingBannerHandles::new(self.add_btn.clone(), self.root.clone(), self.state.clone())
    }
}

/// Show or hide the banner based on calendar attachments in the current message.
pub fn update_meeting_banner(
    banner: &MeetingBanner,
    message_id: MessageId,
    account_email: &str,
    attachments: &[BodyAttachment],
    cid_cache: &CidCache,
    sender: &Sender<AppMsg>,
) {
    *banner.cid_cache.borrow_mut() = Some(cid_cache.clone());
    *banner.message_id.borrow_mut() = Some(message_id);
    *banner.account_email.borrow_mut() = account_email.to_string();

    while let Some(c) = banner.rsvp_box.first_child() {
        banner.rsvp_box.remove(&c);
    }
    banner.response_box.set_visible(false);

    let Some(att) = attachments
        .iter()
        .find(|att| is_calendar_part(&att.mime, &att.filename))
    else {
        banner.root.set_visible(false);
        banner
            .root
            .remove_css_class("alcedo-meeting-banner-cancelled");
        *banner.state.borrow_mut() = None;
        return;
    };

    banner.root.set_visible(true);
    banner.title.set_label(&invitation_title());
    banner.when.set_label(&loading_text());
    banner.where_label.set_label("");
    banner.where_label.set_visible(false);
    banner.add_btn.set_sensitive(false);
    banner.rsvp_box.set_visible(false);
    banner.add_btn.set_tooltip_text(Some(&loading_text()));
    *banner.button_ready.borrow_mut() = false;
    *banner.state.borrow_mut() = Some(CalendarInvite {
        drafts: Vec::new(),
        ics: String::new(),
        sha256: att.sha256.clone(),
        filename: att.filename.clone(),
    });

    let Some((bytes, _mime)) = cid_cache.borrow().get(&att.sha256).cloned() else {
        return;
    };

    let ics = String::from_utf8_lossy(&bytes).into_owned();
    let viewer = alcedo_core::system_zone_name()
        .as_deref()
        .and_then(|n| n.parse::<chrono_tz::Tz>().ok())
        .unwrap_or(chrono_tz::Tz::UTC);

    let parsed = parse_ics_with_method(&bytes).ok();
    let shown = parsed.and_then(|parsed| {
        let text = invite_text(
            parsed.method,
            &parsed.drafts,
            account_email,
            &when_format(viewer),
        )?;
        Some((parsed.drafts, text))
    });
    match shown {
        Some((drafts, text)) => {
            banner.title.set_label(&text.title);
            banner.when.set_label(&text.when);

            if text.is_cancelled {
                banner.root.add_css_class("alcedo-meeting-banner-cancelled");
            } else {
                banner
                    .root
                    .remove_css_class("alcedo-meeting-banner-cancelled");
            }

            if text.offers_reply {
                banner.add_btn.set_visible(false);
                banner.rsvp_box.set_visible(true);
                banner.rsvp_box.set_sensitive(true);
                let mid = message_id;
                let ics_for_send = ics.clone();
                let on_choice: Rc<dyn Fn(alcedo_core::ParticipationStatus)> = Rc::new({
                    let sender = sender.clone();
                    move |status| {
                        sender
                            .send(AppMsg::RespondToInvite {
                                message_id: mid,
                                status,
                                ics: ics_for_send.clone(),
                            })
                            .ok();
                    }
                });
                let row = build_rsvp_buttons(on_choice);
                banner.rsvp_box.append(&row);
                let sent = banner.responses.borrow().get(&message_id).copied();
                if let Some(status) = sent {
                    banner.show_response(status);
                }
            } else {
                banner.rsvp_box.set_visible(false);
                banner.add_btn.set_visible(true);
            }
            banner.add_btn.set_tooltip_text(Some(&text.add_tooltip));

            if let Some(location) = &text.location {
                banner.where_label.set_label(location);
                banner.where_label.set_visible(true);
            } else {
                banner.where_label.set_label("");
                banner.where_label.set_visible(false);
            }
            banner.add_btn.set_sensitive(true);
            *banner.button_ready.borrow_mut() = true;
            if let Some(state) = banner.state.borrow_mut().as_mut() {
                state.drafts = drafts;
                state.ics = ics;
            }
        }
        None => {
            banner.when.set_label("");
            banner.where_label.set_visible(false);
            banner.rsvp_box.set_visible(false);
            banner.add_btn.set_visible(true);
            banner
                .root
                .remove_css_class("alcedo-meeting-banner-cancelled");
            banner.add_btn.set_sensitive(false);
            banner.add_btn.set_tooltip_text(Some(&unreadable_text()));
            *banner.button_ready.borrow_mut() = false;
            *banner.state.borrow_mut() = None;
        }
    }
}

pub fn hide_meeting_banner(banner: &MeetingBanner) {
    banner.root.set_visible(false);
    banner
        .root
        .remove_css_class("alcedo-meeting-banner-cancelled");
    *banner.state.borrow_mut() = None;
    *banner.button_ready.borrow_mut() = false;
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;
    use chrono_tz::America::Los_Angeles;
    use chrono_tz::Europe::Paris;

    fn banner_showing_rsvp_for(message_id: MessageId) -> MeetingBanner {
        let banner = build_meeting_banner();
        *banner.message_id.borrow_mut() = Some(message_id);
        banner.rsvp_box.set_visible(true);
        banner
    }

    #[test]
    fn calendar_chooser_stays_usable_while_reply_sends() {
        crate::test_support::gtk_test_run(|| {
            let banner = banner_showing_rsvp_for(MessageId(1));
            let anchor = banner.calendar_destination_anchor();
            let popover = gtk::Popover::new();
            let choice = gtk::Button::with_label("Work");
            popover.set_child(Some(&choice));
            popover.set_parent(&anchor);

            banner.mark_rsvp_in_progress();

            assert!(
                choice.is_sensitive(),
                "calendar choices must stay clickable after Accept"
            );
            popover.unparent();
        });
    }

    #[test]
    fn sent_reply_replaces_rsvp_buttons() {
        crate::test_support::gtk_test_run(|| {
            let banner = banner_showing_rsvp_for(MessageId(1));
            banner.mark_rsvp_in_progress();

            banner.mark_responded(MessageId(1), ParticipationStatus::Accepted);

            assert!(!banner.rsvp_box.get_visible());
            assert!(banner.rsvp_box.is_sensitive());
            assert!(banner.response_box.get_visible());
            assert_eq!(
                banner.response_label.label(),
                response_summary(ParticipationStatus::Accepted)
            );
        });
    }

    #[test]
    fn reply_to_another_message_keeps_rsvp_buttons() {
        crate::test_support::gtk_test_run(|| {
            let banner = banner_showing_rsvp_for(MessageId(1));

            banner.mark_responded(MessageId(2), ParticipationStatus::Declined);

            assert!(banner.rsvp_box.get_visible());
            assert!(!banner.response_box.get_visible());
        });
    }

    #[test]
    fn response_summary_names_each_reply() {
        let accepted = response_summary(ParticipationStatus::Accepted);
        let tentative = response_summary(ParticipationStatus::Tentative);
        let declined = response_summary(ParticipationStatus::Declined);
        assert_ne!(accepted, tentative);
        assert_ne!(accepted, declined);
        assert_ne!(tentative, declined);
    }

    #[test]
    fn format_invite_when_all_day() {
        let start = Utc.with_ymd_and_hms(2025, 8, 21, 0, 0, 0).unwrap();
        let end = Utc.with_ymd_and_hms(2025, 8, 22, 0, 0, 0).unwrap();
        let formatted = format_invite_when_with_zones(start, end, true, Los_Angeles);
        assert!(formatted.contains("(all day)"));
        assert!(formatted.contains("Aug 21"));
        assert!(!formatted.contains("Aug 20"));
    }

    #[test]
    fn invite_when_includes_zone_abbreviation() {
        let start = Paris.with_ymd_and_hms(2026, 6, 15, 14, 0, 0).unwrap();
        let end = Paris.with_ymd_and_hms(2026, 6, 15, 15, 0, 0).unwrap();
        let s = format_invite_when_with_zones(
            start.with_timezone(&Utc),
            end.with_timezone(&Utc),
            false,
            Paris,
        );
        assert!(s.contains('·'));
    }
}
