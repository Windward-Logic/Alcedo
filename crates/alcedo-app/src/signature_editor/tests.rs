use alcedo_core::{AccountId, AccountSignature, ComposeFormat, ComposeInline};
use uuid::Uuid;

use super::*;

const ACCOUNT: AccountId = AccountId(Uuid::from_u128(3));

fn signature(format: ComposeFormat, body: &str, inlines: Vec<ComposeInline>) -> AccountSignature {
    AccountSignature {
        account_id: ACCOUNT,
        format,
        body: body.into(),
        inlines,
    }
}

fn picture(cid: &str, byte: u8) -> ComposeInline {
    ComposeInline {
        content_id: cid.into(),
        filename: format!("{cid}.png"),
        mime: "image/png".into(),
        bytes: vec![byte; 4],
    }
}

#[test]
fn a_plain_signature_opens_as_html_and_previews_as_gnome_shows_it() {
    let saved = signature(ComposeFormat::Plain, "Alice\nSent from Alcedo", Vec::new());
    let draft = SignatureDraft::open(ACCOUNT, Some(&saved));
    let html = draft.html_for_editor();
    assert!(
        html.contains("Alice") && html.contains("Sent from Alcedo"),
        "{html}"
    );
    assert_eq!(draft.plain_preview(), "Hi,\n-- \nAlice\nSent from Alcedo");
}

#[test]
fn no_signature_opens_empty() {
    let draft = SignatureDraft::open(ACCOUNT, None);
    assert_eq!(draft.html_for_editor(), "");
    assert_eq!(draft.plain_preview(), "Hi,");
    assert!(draft.pictures().is_empty());
}

#[test]
fn typed_html_is_cleaned_before_it_is_kept_or_shown() {
    let mut draft = SignatureDraft::open(ACCOUNT, None);
    draft.take_typed(
        r#"<p onclick="steal()">Carol</p><script>alert(1)</script><img src="https://tracker.example/p.gif"><img src="data:image/png;base64,AAAA">"#,
    );
    let shown = draft.html_for_editor();
    let saved = draft.to_signature().expect("a signature");
    for html in [&shown, &saved.body] {
        assert!(html.contains("Carol"), "{html}");
        for bad in ["onclick", "script", "tracker.example", "data:image"] {
            assert!(!html.contains(bad), "{bad} in {html}");
        }
    }
    assert_eq!(saved.format, ComposeFormat::Html);
    assert_eq!(saved.account_id, ACCOUNT);
}

#[test]
fn only_the_signatures_own_pictures_survive() {
    let logo = picture("logo@alcedo.mail", 1);
    let saved = signature(
        ComposeFormat::Html,
        r#"<p>Carol</p><img src="cid:logo@alcedo.mail">"#,
        vec![logo.clone()],
    );
    let mut draft = SignatureDraft::open(ACCOUNT, Some(&saved));
    let sha = crate::compose_parts::sha256_of(&logo.bytes);
    let shown = draft.html_for_editor();
    assert!(shown.contains(&format!("alcedo-cid://{sha}")), "{shown}");

    // The editor gives back the picture by address, plus one it was never given.
    draft.take_typed(&format!(
        r#"<p>Carol</p><img src="alcedo-cid://{sha}" data-cid="logo@alcedo.mail"><img src="cid:other@x">"#
    ));
    let kept = draft.to_signature().expect("a signature");
    assert!(kept.body.contains("cid:logo@alcedo.mail"), "{}", kept.body);
    assert!(!kept.body.contains("other@x"), "{}", kept.body);
    assert_eq!(kept.inlines, vec![logo]);
}

#[test]
fn a_picture_taken_out_of_the_text_is_not_kept() {
    let logo = picture("logo@alcedo.mail", 1);
    let saved = signature(
        ComposeFormat::Html,
        r#"<p>Carol</p><img src="cid:logo@alcedo.mail">"#,
        vec![logo],
    );
    let mut draft = SignatureDraft::open(ACCOUNT, Some(&saved));
    draft.take_typed("<p>Carol</p>");
    assert!(
        draft
            .to_signature()
            .expect("a signature")
            .inlines
            .is_empty()
    );
}

#[test]
fn opened_then_saved_unchanged_keeps_the_signature() {
    let logo = picture("logo@alcedo.mail", 1);
    let saved = signature(
        ComposeFormat::Html,
        r#"<p>Carol</p><img src="cid:logo@alcedo.mail">"#,
        vec![logo],
    );
    let draft = SignatureDraft::open(ACCOUNT, Some(&saved));
    let again = draft.to_signature().expect("a signature");
    assert_eq!(again.inlines, saved.inlines);
    assert_eq!(again.body, saved.body);
    // Saving what was saved gives the same body: nothing is wrapped again.
    let twice = SignatureDraft::open(ACCOUNT, Some(&again))
        .to_signature()
        .expect("a signature");
    assert_eq!(twice.body, again.body);
}

#[test]
fn a_signature_core_refuses_is_not_made() {
    let mut draft = SignatureDraft::open(ACCOUNT, None);
    draft.take_typed(&format!("<p>{}</p>", "x".repeat(200_000)));
    assert!(draft.to_signature().is_err());
}

#[test]
fn inserted_pictures_are_kept_once_they_are_shown() {
    let mut draft = SignatureDraft::open(ACCOUNT, None);
    let logo = picture("logo@alcedo.mail", 1);
    let (accepted, left_out) = draft.add_pictures(vec![logo.clone()]);
    assert_eq!(accepted, vec![logo.clone()]);
    assert!(!left_out);
    let sha = crate::compose_parts::sha256_of(&logo.bytes);
    draft.take_typed(&format!(
        r#"<p>Carol</p><img src="alcedo-cid://{sha}" alt="" data-cid="logo@alcedo.mail">"#
    ));
    let saved = draft.to_signature().expect("a signature");
    assert!(
        saved.body.contains("cid:logo@alcedo.mail"),
        "{}",
        saved.body
    );
    assert_eq!(saved.inlines, vec![logo]);
}

#[test]
fn a_signature_shows_ten_pictures_at_most() {
    let mut draft = SignatureDraft::open(ACCOUNT, None);
    let pictures: Vec<ComposeInline> = (0..10u8)
        .map(|n| picture(&format!("p{n}@alcedo.mail"), n))
        .collect();
    let html: String = pictures
        .iter()
        .map(|p| format!(r#"<img src="cid:{}">"#, p.content_id))
        .collect();
    assert_eq!(draft.add_pictures(pictures.clone()).0.len(), 10);
    draft.take_typed(&html);

    let (accepted, left_out) = draft.add_pictures(vec![picture("eleven@alcedo.mail", 11)]);
    assert!(accepted.is_empty());
    assert!(left_out);
    // One it has already takes no room.
    let (again, left_out) = draft.add_pictures(vec![pictures[0].clone()]);
    assert_eq!(again.len(), 1);
    assert!(!left_out);
}
