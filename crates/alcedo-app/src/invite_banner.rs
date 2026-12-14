//! The meeting-invite banner's words, shared by the GNOME reader
//! (`meeting_invite.rs`, `calendar_clock.rs`, `meeting_rsvp.rs`) and the
//! desktop's (`state/invites.rs`): the title, the "when" line with its time
//! zones, the place, whether Accept / Tentative / Decline are offered, and the
//! line that replaces them once a reply went.
//!
//! No I/O, no clock, no locale: the viewer's time zone, the 12- or 24-hour
//! clock and the way a date is written in the user's language (GLib in GNOME)
//! come in as [`WhenFormat`].

use std::fmt::Write as _;

use alcedo_core::{CalendarEventDraft, InviteMethod, ParticipationStatus, zone_abbreviation};
use alcedo_i18n::{ntr, tr, trc, trf};
use chrono::format::{Item, StrftimeItems};
use chrono::{DateTime, NaiveDate, Offset, TimeZone, Timelike, Utc};

/// How times of day are written.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ClockStyle {
    /// "15:30"
    #[default]
    TwentyFourHour,
    /// "3:30 PM"
    TwelveHour,
}

impl ClockStyle {
    /// The style a desktop's "24-hour clock" switch names.
    pub fn from_24h(is_24h: bool) -> Self {
        if is_24h {
            Self::TwentyFourHour
        } else {
            Self::TwelveHour
        }
    }
}

/// Writes a calendar date with a (translated) strftime pattern in the user's
/// language. GNOME passes GLib's; [`write_date_plain`] is the fallback.
pub type DateWriter<'a> = &'a dyn Fn(NaiveDate, &str) -> String;

/// What the "when" line is written for.
pub struct WhenFormat<'a> {
    /// The zone the person reads times in.
    pub viewer: chrono_tz::Tz,
    pub clock: ClockStyle,
    pub write_date: DateWriter<'a>,
}

/// A date written by chrono (English names). A pattern a translation broke
/// gives an ISO date instead of a panic.
pub fn write_date_plain(date: NaiveDate, pattern: &str) -> String {
    let items: Vec<Item<'_>> = StrftimeItems::new(pattern).collect();
    let mut text = String::new();
    let is_valid = !items.iter().any(|item| matches!(item, Item::Error))
        && write!(text, "{}", date.format_with_items(items.iter())).is_ok();
    if is_valid {
        text
    } else {
        date.format("%Y-%m-%d").to_string()
    }
}

/// Wall clock parts in `style`.
pub fn format_clock(hour: u32, minute: u32, style: ClockStyle) -> String {
    if style == ClockStyle::TwentyFourHour {
        return format!("{hour:02}:{minute:02}");
    }
    let mut h12 = hour % 12;
    if h12 == 0 {
        h12 = 12;
    }
    let ampm = if hour < 12 { "AM" } else { "PM" };
    format!("{h12}:{minute:02} {ampm}")
}

/// The time of day of a zoned instant in `style`.
pub fn format_time_of_day<Z: TimeZone>(dt: &DateTime<Z>, style: ClockStyle) -> String {
    format_clock(dt.hour(), dt.minute(), style)
}

/// "9:00 AM – 10:00 AM EST (event time zone, America/New_York)" when the event's
/// zone differs from the viewer's at `at`; `None` when they agree or the zone
/// is unknown.
pub fn event_time_zone_subline(
    start: DateTime<Utc>,
    end: DateTime<Utc>,
    at: DateTime<Utc>,
    viewer: chrono_tz::Tz,
    event_iana: &str,
    style: ClockStyle,
) -> Option<String> {
    let event_tz: chrono_tz::Tz = event_iana.parse().ok()?;
    let v_off = at.with_timezone(&viewer).offset().fix().local_minus_utc();
    let e_off = at.with_timezone(&event_tz).offset().fix().local_minus_utc();
    if v_off == e_off {
        return None;
    }
    let s = start.with_timezone(&event_tz);
    let e = end.with_timezone(&event_tz);
    let abbr = zone_abbreviation(start, event_iana).unwrap_or_else(|| event_iana.to_string());
    Some(format!(
        "{} – {} {} (event time zone, {})",
        format_time_of_day(&s, style),
        format_time_of_day(&e, style),
        abbr,
        event_iana
    ))
}

/// Event start and end for the banner, in the viewer's zone with its
/// abbreviation.
pub fn format_invite_when(
    start: DateTime<Utc>,
    end: DateTime<Utc>,
    all_day: bool,
    look: &WhenFormat<'_>,
) -> String {
    let write_date = look.write_date;
    if all_day {
        let day = write_date(
            start.naive_utc().date(),
            &trc!("strftime pattern: short month, day", "%b %d"),
        );
        return trf!("{date} (all day)", date = day);
    }

    let viewer = look.viewer;
    let start_v = start.with_timezone(&viewer);
    let end_v = end.with_timezone(&viewer);
    let abbr = zone_abbreviation(start, viewer.name()).unwrap_or_else(|| viewer.name().to_string());
    let day_pattern = trc!("strftime pattern: short weekday, month, day", "%a, %b %d");
    let start_day = write_date(start_v.date_naive(), &day_pattern);
    if start_v.date_naive() == end_v.date_naive() {
        // TRANSLATORS: a meeting on one day, e.g. "Mon, Sep 07, 9:00 AM – 10:00 AM · CEST".
        return trf!(
            "{date}, {start} – {end} · {zone}",
            date = start_day,
            start = format_time_of_day(&start_v, look.clock),
            end = format_time_of_day(&end_v, look.clock),
            zone = abbr
        );
    }
    // TRANSLATORS: a meeting across days, e.g. "Mon, Sep 07, 9:00 AM – Tue, Sep 08, 10:00 AM · CEST".
    trf!(
        "{start_date}, {start_time} – {end_date}, {end_time} · {zone}",
        start_date = start_day,
        start_time = format_time_of_day(&start_v, look.clock),
        end_date = write_date(end_v.date_naive(), &day_pattern),
        end_time = format_time_of_day(&end_v, look.clock),
        zone = abbr
    )
}

/// The "when" line with the event's own zone added when it differs from the
/// viewer's (first line of [`event_time_zone_subline`]).
fn when_with_event_zone(draft: &CalendarEventDraft, look: &WhenFormat<'_>) -> String {
    let base = format_invite_when(draft.start, draft.end, draft.all_day, look);
    if draft.all_day {
        return base;
    }
    let Some(iana) = draft.details.time_zone.as_deref().filter(|s| !s.is_empty()) else {
        return base;
    };
    let Some(extra) = event_time_zone_subline(
        draft.start,
        draft.end,
        draft.start,
        look.viewer,
        iana,
        look.clock,
    ) else {
        return base;
    };
    format!("{base} · {}", extra.lines().next().unwrap_or(&extra))
}

/// True when Accept / Tentative / Decline should appear: a request, not
/// cancelled, with an organizer who is not the account itself.
pub fn rsvp_available(
    method: InviteMethod,
    drafts: &[CalendarEventDraft],
    account_email: &str,
) -> bool {
    if method != InviteMethod::Request {
        return false;
    }
    let Some(d) = drafts.first() else {
        return false;
    };
    if d.cancelled {
        return false;
    }
    let Some(org) = d.details.organizer.as_ref() else {
        return false;
    };
    !org.email.eq_ignore_ascii_case(account_email.trim())
}

/// The line that replaces the RSVP buttons after a reply is sent.
pub fn response_summary(status: ParticipationStatus) -> String {
    match status {
        ParticipationStatus::Accepted => tr!("You accepted · reply sent"),
        ParticipationStatus::Tentative => tr!("You replied tentative · reply sent"),
        ParticipationStatus::Declined => tr!("You declined · reply sent"),
        ParticipationStatus::NeedsAction | ParticipationStatus::Delegated => {
            tr!("Reply sent")
        }
    }
}

/// The banner's title before the calendar file is read, or when it cannot be.
pub fn invitation_title() -> String {
    tr!("Calendar invitation")
}

/// The "when" line, and the Add button's tooltip, while the file loads.
pub fn loading_text() -> String {
    tr!("Loading calendar file…")
}

/// The Add button's tooltip when the file is not a calendar it can read.
pub fn unreadable_text() -> String {
    tr!("Could not read this calendar invitation")
}

/// What the banner says about a calendar file it read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InviteText {
    /// The first event's summary, with "(+n more)" for the others.
    pub title: String,
    pub when: String,
    pub location: Option<String>,
    pub is_cancelled: bool,
    /// Accept / Tentative / Decline show, in place of "Add to Calendar".
    pub offers_reply: bool,
    /// The Add button's tooltip (or, with the reply buttons, why it is not
    /// there).
    pub add_tooltip: String,
}

/// The banner of an invite with `method` and `drafts` that reached
/// `account_email`. `None` when the file holds no event (GNOME then says it
/// cannot read it).
pub fn invite_text(
    method: InviteMethod,
    drafts: &[CalendarEventDraft],
    account_email: &str,
    look: &WhenFormat<'_>,
) -> Option<InviteText> {
    let first = drafts.first()?;
    let extra = drafts.len().saturating_sub(1);
    let title = if extra > 0 {
        ntr!(
            "{title} (+{n} more)",
            "{title} (+{n} more)",
            extra,
            title = first.summary.clone()
        )
    } else {
        first.summary.clone()
    };
    let offers_reply = rsvp_available(method, drafts, account_email) && !first.cancelled;
    let add_tooltip = if offers_reply {
        tr!("Respond using the buttons")
    } else if first.cancelled {
        tr!("Add this cancelled meeting to a calendar")
    } else {
        tr!("Add this meeting to a calendar")
    };
    Some(InviteText {
        title,
        when: when_with_event_zone(first, look),
        location: first.location.clone(),
        is_cancelled: first.cancelled,
        offers_reply,
        add_tooltip,
    })
}

#[cfg(test)]
mod tests {
    use alcedo_core::{EventDetails, EventPerson};
    use chrono::TimeZone;
    use chrono_tz::America::Los_Angeles;
    use chrono_tz::Europe::Paris;

    use super::*;

    fn plain(viewer: chrono_tz::Tz) -> WhenFormat<'static> {
        WhenFormat {
            viewer,
            clock: ClockStyle::TwentyFourHour,
            write_date: &write_date_plain,
        }
    }

    fn draft_with_org(email: &str) -> CalendarEventDraft {
        CalendarEventDraft {
            uid: "u".into(),
            summary: "Design sync".into(),
            location: Some("Room 4".into()),
            description: None,
            start: Utc.with_ymd_and_hms(2026, 6, 15, 12, 0, 0).unwrap(),
            end: Utc.with_ymd_and_hms(2026, 6, 15, 13, 0, 0).unwrap(),
            all_day: false,
            recurrence_id: None,
            rrule: None,
            source_message_id: None,
            cancelled: false,
            details: EventDetails {
                organizer: Some(EventPerson {
                    email: email.into(),
                    name: None,
                }),
                ..Default::default()
            },
        }
    }

    #[test]
    fn the_clock_is_written_in_either_style() {
        assert_eq!(format_clock(15, 30, ClockStyle::TwentyFourHour), "15:30");
        assert_eq!(format_clock(15, 30, ClockStyle::TwelveHour), "3:30 PM");
        assert_eq!(format_clock(0, 0, ClockStyle::TwelveHour), "12:00 AM");
        assert_eq!(format_clock(12, 0, ClockStyle::TwelveHour), "12:00 PM");
    }

    #[test]
    fn an_all_day_meeting_names_only_its_day() {
        let start = Utc.with_ymd_and_hms(2025, 8, 21, 0, 0, 0).unwrap();
        let end = Utc.with_ymd_and_hms(2025, 8, 22, 0, 0, 0).unwrap();
        let text = format_invite_when(start, end, true, &plain(Los_Angeles));
        assert_eq!(text, "Aug 21 (all day)");
    }

    #[test]
    fn a_meeting_is_shown_in_the_viewers_zone_with_its_abbreviation() {
        let start = Paris.with_ymd_and_hms(2026, 6, 15, 14, 0, 0).unwrap();
        let end = Paris.with_ymd_and_hms(2026, 6, 15, 15, 0, 0).unwrap();
        let text = format_invite_when(
            start.with_timezone(&Utc),
            end.with_timezone(&Utc),
            false,
            &plain(Paris),
        );
        assert_eq!(text, "Mon, Jun 15, 14:00 – 15:00 · CEST");
    }

    #[test]
    fn a_meeting_across_days_names_both_days() {
        let start = Utc.with_ymd_and_hms(2026, 6, 15, 22, 0, 0).unwrap();
        let end = Utc.with_ymd_and_hms(2026, 6, 16, 1, 0, 0).unwrap();
        let text = format_invite_when(start, end, false, &plain(chrono_tz::UTC));
        assert_eq!(text, "Mon, Jun 15, 22:00 – Tue, Jun 16, 01:00 · UTC");
    }

    #[test]
    fn an_event_zone_unlike_the_viewers_is_added_to_the_when_line() {
        let mut draft = draft_with_org("org@x.com");
        draft.details.time_zone = Some("America/New_York".into());
        let text = invite_text(
            InviteMethod::Request,
            &[draft.clone()],
            "me@x.com",
            &plain(Paris),
        )
        .unwrap();
        assert_eq!(
            text.when,
            "Mon, Jun 15, 14:00 – 15:00 · CEST · 08:00 – 09:00 EDT (event time zone, America/New_York)"
        );
        draft.details.time_zone = Some("Europe/Berlin".into());
        let same = invite_text(InviteMethod::Request, &[draft], "me@x.com", &plain(Paris)).unwrap();
        assert_eq!(same.when, "Mon, Jun 15, 14:00 – 15:00 · CEST");
    }

    #[test]
    fn a_broken_date_pattern_gives_an_iso_date() {
        let day = NaiveDate::from_ymd_opt(2026, 6, 15).unwrap();
        assert_eq!(write_date_plain(day, "%b %d"), "Jun 15");
        assert_eq!(write_date_plain(day, "%Q %"), "2026-06-15");
        assert_eq!(write_date_plain(day, "%H:%M %Z"), "2026-06-15");
    }

    #[test]
    fn rsvp_is_offered_for_a_request_from_someone_else() {
        let d = draft_with_org("org@x.com");
        assert!(rsvp_available(
            InviteMethod::Request,
            std::slice::from_ref(&d),
            "me@x.com"
        ));
    }

    #[test]
    fn rsvp_is_hidden_for_the_organizer_a_cancelled_meeting_or_a_publish() {
        let d = draft_with_org("Me@X.com");
        assert!(!rsvp_available(InviteMethod::Request, &[d], " me@x.com "));
        let mut cancelled = draft_with_org("org@x.com");
        cancelled.cancelled = true;
        assert!(!rsvp_available(
            InviteMethod::Request,
            &[cancelled],
            "me@x.com"
        ));
        let d2 = draft_with_org("org@x.com");
        assert!(!rsvp_available(InviteMethod::Publish, &[d2], "me@x.com"));
        assert!(!rsvp_available(InviteMethod::Request, &[], "me@x.com"));
    }

    #[test]
    fn the_banner_offers_replies_or_add_to_calendar() {
        let request = invite_text(
            InviteMethod::Request,
            &[draft_with_org("org@x.com")],
            "me@x.com",
            &plain(chrono_tz::UTC),
        )
        .unwrap();
        assert!(request.offers_reply);
        assert_eq!(request.title, "Design sync");
        assert_eq!(request.location.as_deref(), Some("Room 4"));
        assert_eq!(request.add_tooltip, "Respond using the buttons");

        let mut cancelled = draft_with_org("org@x.com");
        cancelled.cancelled = true;
        let cancelled = invite_text(
            InviteMethod::Cancel,
            &[cancelled],
            "me@x.com",
            &plain(chrono_tz::UTC),
        )
        .unwrap();
        assert!(!cancelled.offers_reply);
        assert!(cancelled.is_cancelled);
        assert_eq!(
            cancelled.add_tooltip,
            "Add this cancelled meeting to a calendar"
        );

        let published = invite_text(
            InviteMethod::Publish,
            &[draft_with_org("org@x.com")],
            "me@x.com",
            &plain(chrono_tz::UTC),
        )
        .unwrap();
        assert_eq!(published.add_tooltip, "Add this meeting to a calendar");
    }

    #[test]
    fn more_events_in_one_file_are_counted_in_the_title() {
        let drafts = vec![draft_with_org("org@x.com"); 3];
        let text = invite_text(
            InviteMethod::Request,
            &drafts,
            "me@x.com",
            &plain(chrono_tz::UTC),
        )
        .unwrap();
        assert_eq!(text.title, "Design sync (+2 more)");
        assert!(
            invite_text(
                InviteMethod::Request,
                &[],
                "me@x.com",
                &plain(chrono_tz::UTC)
            )
            .is_none()
        );
    }

    #[test]
    fn each_reply_has_its_own_summary() {
        let accepted = response_summary(ParticipationStatus::Accepted);
        let tentative = response_summary(ParticipationStatus::Tentative);
        let declined = response_summary(ParticipationStatus::Declined);
        assert_ne!(accepted, tentative);
        assert_ne!(accepted, declined);
        assert_ne!(tentative, declined);
    }
}
