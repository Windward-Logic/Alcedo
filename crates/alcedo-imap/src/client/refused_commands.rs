//! A `FETCH`, `STORE`, `EXPUNGE` or `LIST` the server refuses (`NO`, `BAD`)
//! or never finishes is an error, not "nothing there" or "done": callers
//! hide a message whose flags came back empty, show a flag change or a delete
//! as done, or drop every folder a `LIST` did not name.

use super::*;
use crate::scripted_server::{Reply, scripted_client};
use alcedo_core::{FolderId, is_auth_failure, looks_like_network_failure};

/// Outlook answers every command this way while its back end is down.
const OUTLOOK_DOWN: &str = "BAD User is authenticated but not connected.";

#[tokio::test]
async fn a_refused_flags_fetch_is_an_error_not_a_missing_message() {
    let mut client = scripted_client(vec![("UID FETCH", Reply::Tagged(OUTLOOK_DOWN.into()))]).await;

    let result = client.uid_fetch_flags(42).await;

    // `Ok(None)` reads as "the message is gone" and hides the local row.
    assert!(result.is_err(), "refused FETCH read as {result:?}");
}

#[tokio::test]
async fn a_refused_envelope_fetch_is_an_error_not_an_empty_list() {
    for (answer, status) in [
        ("NO [SERVERBUG] Internal error", "NO"),
        (OUTLOOK_DOWN, "BAD"),
    ] {
        let mut client = scripted_client(vec![("UID FETCH", Reply::Tagged(answer.into()))]).await;

        let err = crate::uid_fetch_envelopes(&mut client, FolderId(1), "5:*", None)
            .await
            .expect_err("a refused FETCH is not an empty list");

        assert_eq!(
            err.to_string(),
            format!("imap: UID FETCH: server answered {status}")
        );
    }
}

#[tokio::test]
async fn a_refused_fetch_keeps_the_servers_words_out_and_reads_as_no_other_failure() {
    let mut client = scripted_client(vec![(
        "FETCH",
        Reply::Tagged(
            "BAD Mailbox \"Taxes 2026\" unavailable (connection timed out, authenticate, \
             no messages)"
                .into(),
        ),
    )])
    .await;

    let err = crate::fetch_envelopes_by_seq(&mut client, FolderId(1), "1:*")
        .await
        .expect_err("BAD");

    let text = err.to_string();
    assert!(!text.contains("Taxes"), "{text}");
    assert!(!looks_like_network_failure(&text), "{text}");
    assert!(!is_auth_failure(&err), "{text}");
    assert!(!imap_empty_set_error(&text), "{text}");
}

#[tokio::test]
async fn a_fetch_cut_off_by_a_clean_close_is_a_lost_connection() {
    let mut client = scripted_client(vec![(
        "UID FETCH",
        Reply::cut_off(&["1 FETCH (UID 3 FLAGS (\\Seen))"]),
    )])
    .await;

    let err = crate::fetch_server_flags(&mut client, "1:*", true, None)
        .await
        .expect_err("half an answer is not the whole answer");

    assert_eq!(err.to_string(), "imap: UID FETCH: connection lost");
}

#[tokio::test]
async fn a_partly_refused_set_fetch_keeps_what_arrived() {
    // Gmail answers this way when one message of the set cannot be read; the
    // rest of the folder must still sync.
    let mut client = scripted_client(vec![(
        "UID FETCH",
        Reply::answer(
            &["1 FETCH (UID 3 FLAGS (\\Seen))"],
            "NO Some messages could not be FETCHed (Failure)",
        ),
    )])
    .await;

    let flags = crate::fetch_server_flags(&mut client, "1:*", true, None)
        .await
        .expect("partial answer");

    assert_eq!(flags.len(), 1);
    assert_eq!((flags[0].uid, flags[0].seen), (3, true));
}

#[tokio::test]
async fn a_fetched_body_literal_is_read_whole_with_its_date() {
    let raw = "Subject: Hello\r\nMessage-ID: <a@b.c>\r\n\r\nBody text\r\n";
    let line = format!(
        "1 FETCH (UID 42 INTERNALDATE \"17-Jul-2026 02:44:25 +0000\" BODY[] {{{}}}\r\n{raw})",
        raw.len()
    );
    let mut client = scripted_client(vec![(
        "UID FETCH",
        Reply::answer(
            &["2 FETCH (UID 7 FLAGS (\\Seen))", &line],
            "OK FETCH completed",
        ),
    )])
    .await;

    let fetched = crate::uid_fetch_full_message_with_date(&mut client, 42)
        .await
        .expect("fetch");

    assert_eq!(fetched.message.raw, raw.as_bytes());
    assert_eq!(fetched.message.subject, "Hello");
    assert_eq!(
        fetched.internaldate.map(|date| date.to_rfc3339()),
        Some("2026-07-17T02:44:25+00:00".to_string())
    );
}
