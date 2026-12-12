//! Which signature goes into a message and how it is put in: a new message,
//! a reply or a forward, and again when From moves to another account. Both
//! apps use it. The signature comes from account settings, so its HTML is
//! made safe here before it goes into a body.
//!
//! GNOME's rule, kept: a signature belongs to an account (its identities
//! share it); it sits at the end of what the user wrote and above any quote;
//! putting one in first takes the old one out, so the user's own text is never
//! touched.

use alcedo_core::{AccountSignature, ComposeFormat, ComposeInline};
use alcedo_html::html_to_plain_email;
use alcedo_html::signature::{
    apply_signature, body_is_only_signature, remove_inline_imgs, render_signature_for_format,
    sanitize_signature_html, signature_inlines_for_body,
};

/// What the HTML signature's block starts with (`alcedo-html` writes it).
const SIGNATURE_BLOCK_START: &str = "<div class=\"alcedo-signature\">";

/// An empty line of an HTML message, as the editor writes one.
const EMPTY_LINE: &str = "<p style=\"margin:0;line-height:1.5\"><br></p>";

/// A signature that is safe to put in a body of `format`. For an HTML body it
/// is turned into HTML first, then cleaned: scripts, handlers, remote and
/// data pictures go, and so does any `cid:` picture that is not the
/// signature's own.
pub fn cleaned_for(signature: &AccountSignature, format: ComposeFormat) -> AccountSignature {
    if format != ComposeFormat::Html {
        return signature.clone();
    }
    let own: Vec<String> = signature
        .inlines
        .iter()
        .map(|inline| inline.content_id.clone())
        .collect();
    let html = render_signature_for_format(signature, ComposeFormat::Html);
    AccountSignature {
        account_id: signature.account_id,
        format: ComposeFormat::Html,
        body: sanitize_signature_html(&html, &own),
        inlines: signature.inlines.clone(),
    }
}

/// `body` with its signature taken out and, when `include` is set, the one of
/// `signature` put in at the end of the user's part (above a quote). The
/// user's text is left as it is.
pub fn signed_body(
    body: &str,
    format: ComposeFormat,
    signature: Option<&AccountSignature>,
    include: bool,
) -> String {
    let clean = signature.map(|signature| cleaned_for(signature, format));
    apply_signature(body, format, clean.as_ref(), include)
}

/// An HTML message that holds only its signature starts with an empty line,
/// so there is somewhere above the signature to type: a caret cannot be put
/// before a block at the very start of an editor, or in a block with no
/// height. Any other body is returned as it is.
pub fn with_room_above(body: String) -> String {
    let Some(start) = body.rfind(SIGNATURE_BLOCK_START) else {
        return body;
    };
    if !body_is_only_signature(&body, ComposeFormat::Html) {
        return body;
    }
    // Whatever stood above the signature is empty: an editor may have left an
    // empty block that has no height, which a caret cannot be put in.
    format!("{EMPTY_LINE}{}", &body[start..])
}

/// What a reader would see in `body`, to compare two bodies by what they
/// say and not by how the editor wrote them: the words, trimmed, and for HTML
/// how many pictures there are.
pub fn visible_text(body: &str, format: ComposeFormat) -> String {
    match format {
        ComposeFormat::Html => format!(
            "{}|{}",
            html_to_plain_email(body).trim(),
            body.to_ascii_lowercase().matches("<img").count()
        ),
        ComposeFormat::Plain | ComposeFormat::Markdown => body.trim().to_string(),
    }
}

/// What [`visible_text`] gives for a message that holds only `signature`.
/// A message whose words are exactly this has had nothing written in it,
/// above or below the signature.
pub fn bare_signature_text(
    signature: Option<&AccountSignature>,
    format: ComposeFormat,
    include: bool,
) -> String {
    visible_text(&signed_body("", format, signature, include), format)
}

/// Whether `signature` writes anything into a message.
pub fn has_text(signature: Option<&AccountSignature>) -> bool {
    signature.is_some_and(|signature| !signature.body.trim().is_empty())
}

/// A signed body whose pictures were fitted to the room the message has.
#[derive(Debug, PartialEq, Eq)]
pub struct Fitted {
    pub body: String,
    /// The signature's pictures the body shows, to be held with the message.
    pub inlines: Vec<ComposeInline>,
    /// Some pictures did not fit; their `<img>` is gone from the body.
    pub dropped: bool,
}

/// The pictures of `signature` that `body` shows, at most `room` of them; a
/// message holds ten pictures at most, so the rest are taken out of the body.
pub fn fit_pictures(body: String, signature: Option<&AccountSignature>, room: usize) -> Fitted {
    let wanted = signature_inlines_for_body(signature, &body);
    if wanted.len() <= room {
        return Fitted {
            body,
            inlines: wanted,
            dropped: false,
        };
    }
    let mut body = body;
    let mut inlines = wanted;
    for left_out in inlines.split_off(room) {
        body = remove_inline_imgs(&body, std::slice::from_ref(&left_out.content_id));
    }
    Fitted {
        body,
        inlines,
        dropped: true,
    }
}

/// Most characters of the signature the account page's Signature row shows.
const ROW_SUMMARY_CHARS: usize = 40;

/// What the account page's Signature row says about `signature`: its first
/// line with words, as plain text, cut to 40 characters with "…". `None`
/// when it has no words.
pub fn row_summary(signature: &AccountSignature) -> Option<String> {
    let plain = match signature.format {
        ComposeFormat::Html => html_to_plain_email(&signature.body),
        ComposeFormat::Plain | ComposeFormat::Markdown => signature.body.clone(),
    };
    let first = plain.lines().map(str::trim).find(|line| !line.is_empty())?;
    if first.chars().count() > ROW_SUMMARY_CHARS {
        Some(format!(
            "{}…",
            first.chars().take(ROW_SUMMARY_CHARS).collect::<String>()
        ))
    } else {
        Some(first.to_string())
    }
}

#[cfg(test)]
mod tests {
    use alcedo_core::{AccountId, MAX_COMPOSE_INLINES};
    use uuid::Uuid;

    use super::*;

    fn signature(format: ComposeFormat, body: &str) -> AccountSignature {
        AccountSignature {
            account_id: AccountId(Uuid::from_u128(1)),
            format,
            body: body.into(),
            inlines: Vec::new(),
        }
    }

    fn picture(cid: &str) -> ComposeInline {
        ComposeInline {
            content_id: cid.into(),
            filename: format!("{cid}.png"),
            mime: "image/png".into(),
            bytes: vec![1],
        }
    }

    #[test]
    fn a_new_plain_message_gets_the_signature_after_the_usual_dashes() {
        let sig = signature(ComposeFormat::Plain, "Alice\nSent from Alcedo");
        let body = signed_body("", ComposeFormat::Plain, Some(&sig), true);
        assert_eq!(body, "-- \nAlice\nSent from Alcedo");
    }

    #[test]
    fn the_signature_follows_the_text_and_goes_above_the_quote() {
        let sig = signature(ComposeFormat::Plain, "Alice");
        let body = "Thanks!\n---\n> they wrote";
        let signed = signed_body(body, ComposeFormat::Plain, Some(&sig), true);
        assert_eq!(signed, "Thanks!\n-- \nAlice\n---\n> they wrote");
    }

    #[test]
    fn changing_account_swaps_the_signature_and_keeps_the_users_text() {
        let first = signature(ComposeFormat::Plain, "Alice");
        let second = signature(ComposeFormat::Plain, "Bea");
        let mine = "Dear Sam,\nsee you at 5.\n\n-\nmy own dash line";
        let with_first = signed_body(mine, ComposeFormat::Plain, Some(&first), true);
        let with_second = signed_body(&with_first, ComposeFormat::Plain, Some(&second), true);
        assert!(with_second.starts_with(mine), "{with_second}");
        assert!(with_second.ends_with("-- \nBea"), "{with_second}");
        assert!(!with_second.contains("Alice"));
    }

    #[test]
    fn an_account_without_a_signature_takes_the_old_one_out() {
        let first = signature(ComposeFormat::Plain, "Alice");
        let with_first = signed_body("Hello", ComposeFormat::Plain, Some(&first), true);
        assert_eq!(
            signed_body(&with_first, ComposeFormat::Plain, None, true),
            "Hello"
        );
    }

    #[test]
    fn switching_the_signature_off_takes_it_out_and_on_puts_it_back() {
        let sig = signature(ComposeFormat::Plain, "Alice");
        let on = signed_body("Hello", ComposeFormat::Plain, Some(&sig), true);
        let off = signed_body(&on, ComposeFormat::Plain, Some(&sig), false);
        assert_eq!(off, "Hello");
        assert_eq!(
            signed_body(&off, ComposeFormat::Plain, Some(&sig), true),
            on
        );
    }

    #[test]
    fn an_html_message_keeps_its_signature_in_a_block_of_its_own() {
        let sig = signature(ComposeFormat::Html, "<p>Alice</p>");
        let first = signed_body("<p>Hi</p>", ComposeFormat::Html, Some(&sig), true);
        assert!(first.starts_with("<p>Hi</p>"), "{first}");
        assert!(first.contains("alcedo-signature"), "{first}");
        let other = signature(ComposeFormat::Html, "<p>Bea</p>");
        let swapped = signed_body(&first, ComposeFormat::Html, Some(&other), true);
        assert!(swapped.starts_with("<p>Hi</p>"), "{swapped}");
        assert!(
            swapped.contains("Bea") && !swapped.contains("Alice"),
            "{swapped}"
        );
    }

    #[test]
    fn a_plain_signature_in_an_html_message_is_written_as_text_not_markup() {
        let sig = signature(ComposeFormat::Plain, "Tom <b>&</b> Jerry");
        let body = signed_body("", ComposeFormat::Html, Some(&sig), true);
        assert!(!body.contains("<b>"), "{body}");
        assert!(body.contains("&lt;b&gt;"), "{body}");
    }

    #[test]
    fn a_hostile_html_signature_is_made_safe_before_it_goes_in() {
        let mut sig = signature(
            ComposeFormat::Html,
            "<p onclick=\"steal()\">Alice</p>\
             <script>alert(1)</script>\
             <img src=\"https://tracker.example/p.png\">\
             <img src=\"data:image/png;base64,AAAA\">\
             <img src=\"cid:somebody-elses@x\" onerror=\"steal()\">\
             <img src=\"cid:logo@x\" onerror=\"steal()\">\
             <a href=\"javascript:steal()\">link</a>\
             <iframe src=\"https://evil.example\"></iframe>",
        );
        sig.inlines = vec![picture("logo@x")];
        for format in [ComposeFormat::Html, ComposeFormat::Plain] {
            let body = signed_body("", format, Some(&sig), true).to_ascii_lowercase();
            for bad in [
                "<script",
                "onclick",
                "onerror",
                "tracker.example",
                "data:image",
                "javascript:",
                "<iframe",
                "somebody-elses",
            ] {
                assert!(!body.contains(bad), "{format:?} kept {bad}: {body}");
            }
            assert!(body.contains("alice"), "{body}");
        }
        let html = signed_body("", ComposeFormat::Html, Some(&sig), true);
        assert!(html.contains("cid:logo@x"), "its own picture stays: {html}");
    }

    #[test]
    fn a_markdown_signature_cannot_bring_in_a_picture_it_does_not_own() {
        let sig = signature(
            ComposeFormat::Markdown,
            "![x](cid:somebody-elses@x)\n\n<script>alert(1)</script>",
        );
        let body = signed_body("", ComposeFormat::Html, Some(&sig), true).to_ascii_lowercase();
        assert!(
            !body.contains("somebody-elses") && !body.contains("<script"),
            "{body}"
        );
    }

    #[test]
    fn pictures_beyond_the_room_are_taken_out_of_the_body() {
        let mut sig = signature(
            ComposeFormat::Html,
            "<p>A</p><img src=\"cid:a@x\"><img src=\"cid:b@x\"><img src=\"cid:c@x\">",
        );
        sig.inlines = vec![picture("a@x"), picture("b@x"), picture("c@x")];
        let body = signed_body("", ComposeFormat::Html, Some(&sig), true);
        let fitted = fit_pictures(body.clone(), Some(&sig), 2);
        assert!(fitted.dropped);
        let kept: Vec<_> = fitted
            .inlines
            .iter()
            .map(|i| i.content_id.as_str())
            .collect();
        assert_eq!(kept, ["a@x", "b@x"]);
        assert!(!fitted.body.contains("cid:c@x"), "{}", fitted.body);
        assert!(fitted.body.contains("cid:b@x"));
        let roomy = fit_pictures(body, Some(&sig), MAX_COMPOSE_INLINES);
        assert!(!roomy.dropped);
        assert_eq!(roomy.inlines.len(), 3);
    }

    #[test]
    fn an_html_message_with_only_a_signature_gets_an_empty_line_above_it_once() {
        let sig = signature(ComposeFormat::Html, "<p>Alice</p>");
        let signed = signed_body("", ComposeFormat::Html, Some(&sig), true);
        let roomy = with_room_above(signed);
        assert!(roomy.starts_with("<p style"), "{roomy}");
        assert!(body_is_only_signature(&roomy, ComposeFormat::Html));
        // Signing it again does not add a second line, and the line stays
        // when the signature is swapped.
        let again = with_room_above(signed_body(&roomy, ComposeFormat::Html, Some(&sig), true));
        assert_eq!(again, roomy);
        let other = signature(ComposeFormat::Html, "<p>Bea</p>");
        let swapped = with_room_above(signed_body(&roomy, ComposeFormat::Html, Some(&other), true));
        assert!(
            swapped.starts_with("<p style") && swapped.contains("Bea"),
            "{swapped}"
        );
        assert_eq!(swapped.matches("<br></p>").count(), 1, "{swapped}");
    }

    #[test]
    fn an_empty_block_with_no_height_above_the_signature_becomes_a_line() {
        let sig = signature(ComposeFormat::Html, "<p>Alice</p>");
        let flat = signed_body("<p></p>", ComposeFormat::Html, Some(&sig), true);
        assert!(flat.starts_with("<p></p>"));
        let roomy = with_room_above(flat);
        assert!(roomy.starts_with(EMPTY_LINE), "{roomy}");
        assert_eq!(roomy.matches("<p").count(), 2, "{roomy}");
    }

    #[test]
    fn a_body_with_text_is_left_alone_by_the_empty_line() {
        let sig = signature(ComposeFormat::Html, "<p>Alice</p>");
        let written = signed_body("<p>Hi</p>", ComposeFormat::Html, Some(&sig), true);
        assert_eq!(with_room_above(written.clone()), written);
    }

    #[test]
    fn an_empty_signature_writes_nothing() {
        let sig = signature(ComposeFormat::Plain, "  \n ");
        assert!(!has_text(Some(&sig)));
        assert_eq!(
            signed_body("Hi", ComposeFormat::Plain, Some(&sig), true),
            "Hi"
        );
    }

    #[test]
    fn the_row_names_the_first_line_with_words() {
        let sig = signature(ComposeFormat::Plain, "\n  \nAlice\nSent from Alcedo");
        assert_eq!(row_summary(&sig).as_deref(), Some("Alice"));
        let html = signature(
            ComposeFormat::Html,
            "<p><br></p><p><b>Alice</b> Smith</p><p>Ltd</p>",
        );
        assert_eq!(row_summary(&html).as_deref(), Some("Alice Smith"));
    }

    #[test]
    fn a_long_first_line_is_cut_to_forty_characters() {
        let line = "é".repeat(41);
        let sig = signature(ComposeFormat::Markdown, &line);
        assert_eq!(row_summary(&sig), Some(format!("{}…", "é".repeat(40))));
        let exact = signature(ComposeFormat::Plain, &"x".repeat(40));
        assert_eq!(row_summary(&exact), Some("x".repeat(40)));
    }

    #[test]
    fn a_signature_without_words_has_no_summary() {
        assert_eq!(row_summary(&signature(ComposeFormat::Plain, " \n ")), None);
        assert_eq!(
            row_summary(&signature(ComposeFormat::Html, "<p><br></p>")),
            None
        );
    }
}
