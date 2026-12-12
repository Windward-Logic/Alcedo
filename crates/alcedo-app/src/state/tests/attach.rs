//! Files and pictures in the composer: picked, dropped, pasted and removed; what
//! the page is told (names and sizes, never bytes); what is kept for a send.

use std::path::PathBuf;

use super::session::Session;
use super::*;
use crate::attachment_reader::{FailedRead, FileRead, ReadFailure, ReadFile};
use crate::compose_parts::{MAX_FILES_AT_ONCE, MAX_PASTED_IMAGE_BYTES};
use crate::contract::{BodyFormat, ComposerDto};

const PNG: &[u8] = b"\x89PNG\r\n\x1a\n pixels";

fn composer(session: &Session) -> ComposerDto {
    session
        .state
        .snapshot(0, &base())
        .composer
        .expect("a composer")
}

fn compose(session: &mut Session) -> u32 {
    session.apply(Intent::ComposeNew { to: None });
    composer(session).id
}

fn in_format(session: &mut Session, format: BodyFormat) -> u32 {
    let id = compose(session);
    session.apply(Intent::ComposerFormat {
        id,
        format,
        body: String::new(),
    });
    id
}

fn file(name: &str, bytes: &[u8]) -> FileRead {
    Ok(ReadFile {
        name: name.to_string(),
        bytes: bytes.to_vec(),
    })
}

fn picture(tag: u8) -> Vec<u8> {
    let mut bytes = PNG.to_vec();
    bytes.push(tag);
    bytes
}

fn names(dto: &ComposerDto) -> Vec<String> {
    dto.attachments.iter().map(|a| a.name.clone()).collect()
}

fn read_effects(out: &Outcome) -> Vec<(bool, Vec<PathBuf>)> {
    out.effects
        .iter()
        .filter_map(|effect| match effect {
            Effect::ReadFiles { inline, paths, .. } => Some((*inline, paths.clone())),
            _ => None,
        })
        .collect()
}

fn stored_images(out: &Outcome) -> Vec<(String, Vec<u8>)> {
    out.effects
        .iter()
        .flat_map(|effect| match effect {
            Effect::StoreInlineImages { images } => images.clone(),
            _ => Vec::new(),
        })
        .map(|image| (image.sha256, image.bytes))
        .collect()
}

fn toasts(session: &Session) -> Vec<String> {
    session.toast_texts()
}

#[test]
fn the_attach_button_asks_for_a_file_dialog_that_offers_the_typical_inline_extensions() {
    let mut session = Session::inbox();
    let id = compose(&mut session);
    session.state.settings.typical_inline_image_extensions = vec!["png".into(), "bmp".into()];
    let out = session.apply(Intent::AttachFiles { id });
    let asked: Vec<_> = out
        .effects
        .iter()
        .filter_map(|effect| match effect {
            Effect::PickFiles {
                composer,
                images_only,
                extensions,
            } => Some((*composer, *images_only, extensions.clone())),
            _ => None,
        })
        .collect();
    assert_eq!(
        asked,
        [(id, false, vec!["png".to_string(), "bmp".to_string()])]
    );
    let out = session.apply(Intent::InsertImages { id });
    assert!(matches!(
        out.effects.as_slice(),
        [Effect::PickFiles {
            images_only: true,
            ..
        }]
    ));
}

#[test]
fn picked_files_are_read_off_the_ui_and_then_shown_by_name_and_size() {
    let mut session = Session::inbox();
    let id = compose(&mut session);
    let paths = vec![
        PathBuf::from("/x/notes.txt"),
        PathBuf::from("/x/report.pdf"),
    ];
    let out = session.state.files_picked(id, paths.clone(), false);
    assert_eq!(read_effects(&out), [(false, paths)]);
    assert!(composer(&session).is_reading_files);

    let out = session.state.files_read(
        id,
        false,
        vec![file("notes.txt", b"hello"), file("report.pdf", &[0; 2048])],
    );
    let dto = composer(&session);
    assert!(!dto.is_reading_files);
    assert_eq!(names(&dto), ["notes.txt", "report.pdf"]);
    let sizes: Vec<_> = dto
        .attachments
        .iter()
        .map(|a| a.size_label.as_str())
        .collect();
    assert_eq!(sizes, ["5 B", "2 KB"]);
    assert!(
        out.patches
            .iter()
            .any(|p| matches!(p, PatchKind::Composer { .. }))
    );
}

#[test]
fn the_page_is_never_sent_the_bytes_of_a_file() {
    let mut session = Session::inbox();
    let id = compose(&mut session);
    session
        .state
        .files_picked(id, vec![PathBuf::from("/x/a.txt")], false);
    session
        .state
        .files_read(id, false, vec![file("a.txt", b"SECRET-BYTES-OF-THE-FILE")]);
    let json = serde_json::to_string(&composer(&session)).unwrap();
    assert!(json.contains("a.txt"));
    assert!(!json.contains("SECRET-BYTES"));
}

#[test]
fn a_file_that_could_not_be_read_says_so_and_the_others_are_still_taken() {
    let mut session = Session::inbox();
    let id = compose(&mut session);
    session
        .state
        .files_picked(id, vec![PathBuf::from("/x/a")], false);
    let broken: FileRead = Err(FailedRead {
        name: "gone.txt".into(),
        why: ReadFailure::Unreadable,
    });
    let huge: FileRead = Err(FailedRead {
        name: "huge.iso".into(),
        why: ReadFailure::TooLarge,
    });
    session
        .state
        .files_read(id, false, vec![broken, file("ok.txt", b"x"), huge]);
    assert_eq!(names(&composer(&session)), ["ok.txt"]);
    let said = toasts(&session);
    assert!(said.iter().any(|t| t == "Could not read file"), "{said:?}");
    assert!(
        said.iter()
            .any(|t| t.contains("huge.iso") && t.contains("too large")),
        "{said:?}"
    );
}

#[test]
fn a_read_that_ends_after_the_message_was_discarded_or_replaced_changes_nothing() {
    let mut session = Session::inbox();
    let old = compose(&mut session);
    session
        .state
        .files_picked(old, vec![PathBuf::from("/x/a")], false);
    // A message still waiting for a file is asked about, like one holding a file.
    session.apply(Intent::Discard { id: old });
    session.reply(true);
    let new = compose(&mut session);
    assert_ne!(old, new);
    let out = session
        .state
        .files_read(old, false, vec![file("late.txt", b"x")]);
    assert!(out.patches.is_empty() && out.effects.is_empty());
    let dto = composer(&session);
    assert!(dto.attachments.is_empty());
    assert!(!dto.is_reading_files);
}

#[test]
fn a_file_is_taken_away_by_its_number_and_an_old_click_changes_nothing() {
    let mut session = Session::inbox();
    let id = compose(&mut session);
    session
        .state
        .files_read(id, false, vec![file("a.txt", b"a"), file("b.txt", b"b")]);
    let [first, second] = <[_; 2]>::try_from(composer(&session).attachments).unwrap();
    session.apply(Intent::RemoveAttachment {
        id,
        attachment: first.id,
    });
    assert_eq!(names(&composer(&session)), ["b.txt"]);
    session.apply(Intent::RemoveAttachment {
        id,
        attachment: first.id,
    });
    assert_eq!(composer(&session).attachments[0].id, second.id);
}

#[test]
fn a_message_with_a_file_asks_before_it_is_discarded() {
    let mut session = Session::inbox();
    let id = compose(&mut session);
    session
        .state
        .files_read(id, false, vec![file("a.txt", b"a")]);
    session.apply(Intent::Discard { id });
    assert!(session.question().is_some());
}

#[test]
fn a_risky_file_warns_and_is_still_attached() {
    let mut session = Session::inbox();
    let id = compose(&mut session);
    session.state.files_read(
        id,
        false,
        vec![file("setup.exe", b"MZ"), file("notes.txt", b"hi")],
    );
    let dto = composer(&session);
    let risky: Vec<_> = dto
        .attachments
        .iter()
        .map(|a| (a.name.as_str(), a.is_risky))
        .collect();
    assert_eq!(risky, [("setup.exe", true), ("notes.txt", false)]);
    assert!(
        toasts(&session)
            .iter()
            .any(|t| t.contains("setup.exe") && t.contains("block"))
    );
}

#[test]
fn a_program_with_a_harmless_name_is_caught_by_its_first_bytes() {
    let mut session = Session::inbox();
    let id = compose(&mut session);
    session
        .state
        .files_read(id, false, vec![file("holiday.png", b"MZ\x90\x00")]);
    assert!(composer(&session).attachments[0].is_risky);
}

#[test]
fn the_risky_list_in_settings_decides_what_warns() {
    let mut session = Session::inbox();
    let id = compose(&mut session);
    session.state.settings.risky_attachment_extensions = vec!["pdf".into()];
    session.state.settings.risky_attachment_mime_types = Vec::new();
    session
        .state
        .files_read(id, false, vec![file("a.pdf", b"%PDF"), file("b.exe", b"x")]);
    let risky: Vec<_> = composer(&session)
        .attachments
        .iter()
        .map(|a| a.is_risky)
        .collect();
    assert_eq!(risky, [true, false]);
}

#[test]
fn files_over_the_usual_mail_limit_warn_but_are_attached() {
    let mut session = Session::inbox();
    let id = compose(&mut session);
    session
        .state
        .files_read(id, false, vec![file("big.bin", &vec![0; 26 * 1024 * 1024])]);
    assert_eq!(names(&composer(&session)), ["big.bin"]);
    assert!(
        toasts(&session)
            .iter()
            .any(|t| t.contains("Many mail servers reject"))
    );
}

#[test]
fn too_many_files_at_once_are_cut_with_a_notice() {
    let mut session = Session::inbox();
    let id = compose(&mut session);
    let paths: Vec<PathBuf> = (0..MAX_FILES_AT_ONCE + 3)
        .map(|n| PathBuf::from(format!("/x/{n}")))
        .collect();
    let out = session.state.files_picked(id, paths, false);
    assert_eq!(read_effects(&out)[0].1.len(), MAX_FILES_AT_ONCE);
    assert!(
        toasts(&session)
            .iter()
            .any(|t| t.contains("Too many files"))
    );
}

#[test]
fn a_closed_dialog_changes_nothing() {
    let mut session = Session::inbox();
    let id = compose(&mut session);
    let out = session.state.files_picked(id, Vec::new(), false);
    assert!(read_effects(&out).is_empty());
    assert!(!composer(&session).is_reading_files);
}

#[test]
fn pictures_in_an_html_message_go_into_the_body_and_are_held_in_rust() {
    let mut session = Session::inbox();
    let id = in_format(&mut session, BodyFormat::Html);
    session
        .state
        .files_picked(id, vec![PathBuf::from("/x/a.png")], true);
    let before = composer(&session).inline_request;
    let out = session
        .state
        .files_read(id, true, vec![file("a.png", &picture(1))]);
    let dto = composer(&session);
    assert!(dto.attachments.is_empty(), "a shown picture is not a chip");
    assert_eq!(dto.inline_request, before + 1);
    let [shown] = dto.inline_images.as_slice() else {
        panic!("{:?}", dto.inline_images)
    };
    assert_eq!(shown.name, "a.png");
    assert!(shown.content_id.ends_with("@alcedo.mail"));
    let stored = stored_images(&out);
    assert_eq!(stored.len(), 1);
    assert_eq!(stored[0].0, shown.sha256);
    assert_eq!(stored[0].1, picture(1));
    let json = serde_json::to_string(&dto).unwrap();
    assert!(!json.contains("pixels"));
}

#[test]
fn the_eleventh_picture_is_attached_with_a_notice() {
    let mut session = Session::inbox();
    let id = in_format(&mut session, BodyFormat::Html);
    let pictures: Vec<FileRead> = (0..11)
        .map(|n| file(&format!("p{n}.png"), &picture(n)))
        .collect();
    session.state.files_read(id, true, pictures);
    let dto = composer(&session);
    assert_eq!(dto.inline_images.len(), 10);
    assert_eq!(names(&dto), ["p10.png"]);
    assert!(
        toasts(&session)
            .iter()
            .any(|t| t.contains("Too many inline images"))
    );
}

#[test]
fn a_picture_type_some_mail_programs_cannot_show_inline_gets_a_notice() {
    let mut session = Session::inbox();
    let id = in_format(&mut session, BodyFormat::Html);
    session
        .state
        .files_read(id, true, vec![file("scan.bmp", b"BM pixels")]);
    assert_eq!(composer(&session).inline_images.len(), 1);
    assert!(
        toasts(&session)
            .iter()
            .any(|t| t.contains("BMP images may not display"))
    );
}

#[test]
fn a_picked_image_that_is_not_a_picture_is_attached_instead() {
    let mut session = Session::inbox();
    let id = in_format(&mut session, BodyFormat::Html);
    session
        .state
        .files_read(id, true, vec![file("fake.png", b"just text")]);
    let dto = composer(&session);
    assert!(dto.inline_images.is_empty());
    assert_eq!(names(&dto), ["fake.png"]);
}

#[test]
fn a_plain_text_message_has_no_place_for_pictures_so_they_are_attached() {
    let mut session = Session::inbox();
    let id = compose(&mut session);
    assert_eq!(composer(&session).format, BodyFormat::Plain);
    session
        .state
        .files_read(id, true, vec![file("a.png", &picture(1))]);
    let dto = composer(&session);
    assert!(dto.inline_images.is_empty());
    assert_eq!(names(&dto), ["a.png"]);
}

#[test]
fn a_drop_on_an_html_body_shows_pictures_and_attaches_the_rest() {
    let mut session = Session::inbox();
    let id = in_format(&mut session, BodyFormat::Html);
    let dropped = vec![
        "/x/a.png".to_string(),
        "/x/notes.pdf".to_string(),
        "/x/b.JPG".to_string(),
    ];
    let out = session.apply(Intent::AttachPaths {
        id,
        paths: dropped.clone(),
        over_body: true,
    });
    assert_eq!(
        read_effects(&out),
        [
            (
                true,
                vec![PathBuf::from("/x/a.png"), PathBuf::from("/x/b.JPG")]
            ),
            (false, vec![PathBuf::from("/x/notes.pdf")]),
        ]
    );
    let out = session.apply(Intent::AttachPaths {
        id,
        paths: dropped,
        over_body: false,
    });
    assert_eq!(read_effects(&out).len(), 1);
    assert!(!read_effects(&out)[0].0);
}

#[test]
fn a_drop_on_a_plain_text_body_attaches_everything() {
    let mut session = Session::inbox();
    let id = compose(&mut session);
    let out = session.apply(Intent::AttachPaths {
        id,
        paths: vec!["/x/a.png".into()],
        over_body: true,
    });
    assert_eq!(
        read_effects(&out),
        [(false, vec![PathBuf::from("/x/a.png")])]
    );
}

#[test]
fn the_typical_inline_extensions_in_settings_decide_which_dropped_files_are_pictures() {
    let mut session = Session::inbox();
    let id = in_format(&mut session, BodyFormat::Html);
    session.state.settings.typical_inline_image_extensions = vec!["xyz".into()];
    let out = session.apply(Intent::AttachPaths {
        id,
        paths: vec!["/x/a.xyz".into(), "/x/b.txt".into()],
        over_body: true,
    });
    assert_eq!(
        read_effects(&out)[0],
        (true, vec![PathBuf::from("/x/a.xyz")])
    );
}

#[test]
fn files_dropped_on_an_unknown_message_are_refused() {
    let mut session = Session::inbox();
    let result = session.state.apply_intent(
        Intent::AttachPaths {
            id: 99,
            paths: vec!["/x/a".into()],
            over_body: false,
        },
        &base(),
    );
    assert!(matches!(result, Err(IntentError::UnknownComposer)));
}

#[test]
fn a_pasted_picture_is_shown_in_an_html_body_and_held_in_rust() {
    let mut session = Session::inbox();
    let id = in_format(&mut session, BodyFormat::Html);
    let out = session.state.paste_image(id, picture(7)).unwrap();
    let dto = composer(&session);
    assert_eq!(dto.inline_images.len(), 1);
    assert_eq!(dto.inline_images[0].name, "image.png");
    assert!(dto.attachments.is_empty());
    assert_eq!(stored_images(&out)[0].1, picture(7));
}

#[test]
fn a_pasted_picture_in_plain_text_is_attached() {
    let mut session = Session::inbox();
    let id = compose(&mut session);
    session.state.paste_image(id, picture(7)).unwrap();
    assert_eq!(names(&composer(&session)), ["image.png"]);
}

#[test]
fn a_pasted_picture_over_the_limit_is_refused_with_its_size_in_the_notice() {
    let mut session = Session::inbox();
    let id = in_format(&mut session, BodyFormat::Html);
    let mut huge = PNG.to_vec();
    huge.resize(MAX_PASTED_IMAGE_BYTES + 1, 0);
    session.state.paste_image(id, huge).unwrap();
    let dto = composer(&session);
    assert!(dto.inline_images.is_empty() && dto.attachments.is_empty());
    assert!(
        toasts(&session)
            .iter()
            .any(|t| t.contains("too large to paste") && t.contains("10"))
    );
}

#[test]
fn the_page_can_report_a_picture_it_did_not_send_because_it_was_too_big() {
    let mut session = Session::inbox();
    let id = in_format(&mut session, BodyFormat::Html);
    session.apply(Intent::PastedImageTooLarge { id });
    assert!(
        toasts(&session)
            .iter()
            .any(|t| t.contains("too large to paste"))
    );
}

#[test]
fn pasted_bytes_that_are_not_a_picture_are_refused() {
    let mut session = Session::inbox();
    let id = in_format(&mut session, BodyFormat::Html);
    session
        .state
        .paste_image(id, b"<svg onload=alert(1)>".to_vec())
        .unwrap();
    let dto = composer(&session);
    assert!(dto.inline_images.is_empty() && dto.attachments.is_empty());
    assert!(
        toasts(&session)
            .iter()
            .any(|t| t == "Could not paste that image")
    );
}

#[test]
fn a_paste_for_an_unknown_message_is_refused() {
    let mut session = Session::inbox();
    compose(&mut session);
    assert!(matches!(
        session.state.paste_image(99, picture(1)),
        Err(IntentError::UnknownComposer)
    ));
}

#[test]
fn leaving_html_turns_the_pictures_in_the_body_into_attachments() {
    let mut session = Session::inbox();
    let id = in_format(&mut session, BodyFormat::Html);
    session.state.paste_image(id, picture(1)).unwrap();
    let shown = composer(&session).inline_images[0].clone();
    let html = format!(
        r#"<div>hi</div><img src="alcedo-cid://{}" alt="" data-cid="{}">"#,
        shown.sha256, shown.content_id
    );
    session.apply(Intent::ComposerBody {
        id,
        body: html.clone(),
        format: BodyFormat::Html,
    });
    session.apply(Intent::ComposerFormat {
        id,
        format: BodyFormat::Plain,
        body: html,
    });
    // Formatting is asked about first; the picture alone is not formatting.
    if session.question().is_some() {
        session.reply(true);
    }
    let dto = composer(&session);
    assert_eq!(dto.format, BodyFormat::Plain);
    assert_eq!(names(&dto), ["image.png"]);
    assert!(dto.inline_images.len() <= 1);
    assert!(!dto.body.contains("alcedo-cid"));
}

#[test]
fn a_picture_the_body_still_mentions_survives_the_html_source_round_trip() {
    let mut session = Session::inbox();
    let id = in_format(&mut session, BodyFormat::Html);
    session.state.paste_image(id, picture(1)).unwrap();
    let shown = composer(&session).inline_images[0].clone();
    let html = format!(
        r#"<p>hi</p><img src="alcedo-cid://{}" alt="" data-cid="{}">"#,
        shown.sha256, shown.content_id
    );
    session.apply(Intent::ComposerBody {
        id,
        body: html.clone(),
        format: BodyFormat::Html,
    });
    session.apply(Intent::ComposerHtmlSource { id, html });
    let body = composer(&session).body;
    assert!(
        body.contains(&shown.content_id),
        "the source view kept the picture: {body}"
    );
    // Still held: discarding asks, as for any message with a picture in it.
    session.apply(Intent::Discard { id });
    assert!(session.question().is_some());
}

#[test]
fn a_picture_the_body_no_longer_mentions_is_not_a_reason_to_ask_before_discarding() {
    let mut session = Session::inbox();
    let id = in_format(&mut session, BodyFormat::Html);
    session.state.paste_image(id, picture(1)).unwrap();
    // The writer deleted it: the next body has no picture.
    session.apply(Intent::ComposerBody {
        id,
        body: "<div><br></div>".into(),
        format: BodyFormat::Html,
    });
    session.apply(Intent::Discard { id });
    assert!(session.question().is_none());
    assert!(session.state.snapshot(0, &base()).composer.is_none());
}
