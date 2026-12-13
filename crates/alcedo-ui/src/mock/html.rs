//! Rich HTML sample messages for `ALCEDO_MOCK=1`.
//!
//! Each message pairs an HTML part with a plain-text alternative. Markup uses
//! inline styles and no remote resources, so it renders the same with remote
//! content blocked. The one image is an inline `cid:` part.

pub(super) struct InlineImage {
    pub cid: &'static str,
    pub mime: &'static str,
    pub bytes: &'static [u8],
}

pub(super) struct HtmlMessage {
    pub account_index: usize,
    pub sender: (&'static str, &'static str),
    pub subject: &'static str,
    pub snippet: &'static str,
    pub minutes_ago: i64,
    pub seen: bool,
    pub flagged: bool,
    pub text: &'static str,
    pub html: &'static str,
    pub inline: Option<InlineImage>,
}

pub(super) const NEWSLETTER_SUBJECT: &str = "The Weekend Reader: Issue 42";

pub(super) const HTML_MESSAGES: [HtmlMessage; 5] = [
    HtmlMessage {
        account_index: 0,
        sender: ("Taylor Morgan", "taylor@example.org"),
        subject: "Saturday was lovely, and the plan for the hike",
        snippet: "Thanks again for having us over. I have pulled together the plan for the hike so we can settle it before the weekend.",
        minutes_ago: 35,
        seen: false,
        flagged: true,
        text: include_str!("personal.txt"),
        html: include_str!("personal.html"),
        inline: None,
    },
    HtmlMessage {
        account_index: 0,
        sender: ("Example Weekly", "weekly@news.example.com"),
        subject: NEWSLETTER_SUBJECT,
        snippet: "Slow mornings, one-pot dinners and the best things we read this week.",
        minutes_ago: 110,
        seen: false,
        flagged: false,
        text: include_str!("newsletter.txt"),
        html: include_str!("newsletter.html"),
        inline: None,
    },
    HtmlMessage {
        account_index: 1,
        sender: ("Orbit Team", "team@orbit.example.org"),
        subject: "Introducing Orbit 2.0: faster boards, calmer inboxes",
        snippet: "Today we are shipping the biggest update to Orbit since launch.",
        minutes_ago: 200,
        seen: false,
        flagged: false,
        text: include_str!("announcement.txt"),
        html: include_str!("announcement.html"),
        inline: Some(InlineImage {
            cid: "orbit-hero@example.org",
            mime: "image/png",
            bytes: include_bytes!("announcement-hero.png"),
        }),
    },
    HtmlMessage {
        account_index: 1,
        sender: ("Juniper Kitchen", "reservations@juniperkitchen.example.com"),
        subject: "Your table is booked for Friday at 7:30 pm",
        snippet: "Hello Bob, we are looking forward to seeing you. Here are the details of your reservation.",
        minutes_ago: 540,
        seen: true,
        flagged: false,
        text: include_str!("reservation.txt"),
        html: include_str!("reservation.html"),
        inline: None,
    },
    HtmlMessage {
        account_index: 2,
        sender: ("Example Shop", "orders@shop.example.net"),
        subject: "Your receipt for order #48213",
        snippet: "We have received your payment and your parcel is being packed. Total: $104.90.",
        minutes_ago: 300,
        seen: true,
        flagged: false,
        text: include_str!("receipt.txt"),
        html: include_str!("receipt.html"),
        inline: None,
    },
];
