//! A `FETCH`, `STORE`, `EXPUNGE` or `LIST` the server refuses (`NO`, `BAD`)
//! or never finishes is an error, not "nothing there" or "done": callers
//! hide a message whose flags came back empty, show a flag change or a delete
//! as done, or drop every folder a `LIST` did not name.

use super::*;
use crate::scripted_server::{Reply, scripted_client, scripted_client_with};
use alcedo_core::{FolderId, SpecialUse, is_auth_failure, looks_like_network_failure};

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

#[tokio::test]
async fn a_refused_flag_store_is_an_error_not_done() {
    let mut client = scripted_client(vec![(
        "UID STORE",
        Reply::Tagged("NO [NOPERM] Permission denied".into()),
    )])
    .await;

    let result = client.uid_store_flags(42, Some(true), None).await;

    assert!(result.is_err(), "refused STORE read as {result:?}");
}

#[tokio::test]
async fn a_refused_unflag_of_other_deleted_mail_stops_the_expunge() {
    // Without UIDPLUS, mail another client flagged \Deleted is un-flagged
    // around the whole-mailbox EXPUNGE. If that STORE is refused, the
    // EXPUNGE would delete it on the server.
    let (mut client, log) = scripted_client_with(
        ImapServerCaps::default(),
        vec![
            ("UID STORE 4 ", Reply::Tagged("OK Store completed".into())),
            ("UID SEARCH", Reply::answer(&["SEARCH 9"], "OK done")),
            ("UID STORE 9 ", Reply::Tagged(OUTLOOK_DOWN.into())),
            ("EXPUNGE", Reply::Tagged("OK Expunge completed".into())),
        ],
    )
    .await;

    let result = client.uid_delete(4).await;

    assert!(result.is_err(), "delete read as {result:?}");
    assert!(!log.has_command("EXPUNGE"), "{:?}", log.commands());
}

#[tokio::test]
async fn a_store_on_a_set_that_names_no_message_is_still_done() {
    let (mut client, log) = scripted_client_with(
        ImapServerCaps::default(),
        vec![("UID STORE", Reply::Tagged("NO No matching messages".into()))],
    )
    .await;

    client.uid_store_seen_all().await.expect("mark all read");
    client.uid_expunge_all().await.expect("empty");

    assert!(!log.has_command("EXPUNGE"), "{:?}", log.commands());
}

#[tokio::test]
async fn a_store_answer_with_flag_updates_is_done() {
    let mut client = scripted_client(vec![(
        "UID STORE",
        Reply::answer(&["3 FETCH (UID 42 FLAGS (\\Seen))"], "OK Store completed"),
    )])
    .await;

    client
        .uid_store_flags(42, Some(true), Some(false))
        .await
        .expect("store");
}

#[tokio::test]
async fn a_store_cut_off_by_a_clean_close_is_a_lost_connection() {
    let mut client = scripted_client(vec![("UID STORE", Reply::Close)]).await;

    let err = client
        .uid_store_junk_keywords("4:5", true)
        .await
        .expect_err("no answer is not done");

    assert_eq!(err.to_string(), "imap: UID STORE: connection lost");
}

fn uidplus() -> ImapServerCaps {
    ImapServerCaps {
        uidplus: true,
        ..ImapServerCaps::default()
    }
}

#[tokio::test]
async fn a_refused_uid_expunge_is_an_error_not_done() {
    let (mut client, _) = scripted_client_with(
        uidplus(),
        vec![
            ("UID STORE", Reply::Tagged("OK Store completed".into())),
            (
                "UID EXPUNGE",
                Reply::Tagged("NO [SERVERBUG] Internal error".into()),
            ),
        ],
    )
    .await;

    let result = client.uid_delete(4).await;

    assert!(result.is_err(), "refused UID EXPUNGE read as {result:?}");
}

#[tokio::test]
async fn a_refused_expunge_is_an_error_not_done() {
    let script = || {
        vec![
            ("UID STORE", Reply::Tagged("OK Store completed".into())),
            ("UID SEARCH", Reply::answer(&["SEARCH"], "OK done")),
            ("EXPUNGE", Reply::Tagged(OUTLOOK_DOWN.into())),
        ]
    };
    let mut client = scripted_client(script()).await;
    let delete = client.uid_delete(4).await;
    let mut client = scripted_client(script()).await;
    let empty = client.uid_expunge_all().await;

    assert!(delete.is_err(), "refused EXPUNGE read as {delete:?}");
    assert!(empty.is_err(), "refused EXPUNGE read as {empty:?}");
}

#[tokio::test]
async fn an_expunge_cut_off_by_a_clean_close_is_a_lost_connection() {
    let (mut client, _) = scripted_client_with(
        uidplus(),
        vec![
            ("UID STORE", Reply::Tagged("OK Store completed".into())),
            ("UID EXPUNGE", Reply::cut_off(&["3 EXPUNGE"])),
        ],
    )
    .await;

    let err = client
        .uid_delete_set("4:5")
        .await
        .expect_err("half an answer");

    assert_eq!(err.to_string(), "imap: UID EXPUNGE: connection lost");
}

#[tokio::test]
async fn an_expunge_answer_naming_the_removed_messages_is_done() {
    let (mut client, _) = scripted_client_with(
        uidplus(),
        vec![
            ("UID STORE", Reply::Tagged("OK Store completed".into())),
            (
                "UID EXPUNGE",
                Reply::answer(&["3 EXPUNGE", "3 EXPUNGE"], "OK Expunge completed"),
            ),
        ],
    )
    .await;

    client.uid_delete_set("4:5").await.expect("delete");
}

#[tokio::test]
async fn a_refused_folder_list_is_an_error_not_no_folders() {
    let mut client = scripted_client(vec![("LIST", Reply::Tagged(OUTLOOK_DOWN.into()))]).await;

    let result = client.list_folders().await;

    // An empty list reads as "every folder was deleted on the server".
    let err = result.expect_err("a refused LIST is not an empty folder list");
    assert_eq!(err.to_string(), "imap: LIST: server answered BAD");
}

#[tokio::test]
async fn a_folder_list_cut_off_by_a_clean_close_is_a_lost_connection() {
    let mut client = scripted_client(vec![(
        "LIST",
        Reply::cut_off(&["LIST (\\HasNoChildren) \"/\" INBOX"]),
    )])
    .await;

    let err = client
        .list_folders()
        .await
        .expect_err("half a folder list is not the folder list");

    assert_eq!(err.to_string(), "imap: LIST: connection lost");
}

#[tokio::test]
async fn a_whole_folder_list_keeps_every_folder() {
    let mut client = scripted_client(vec![(
        "LIST \"\" *",
        Reply::answer(
            &[
                "LIST (\\HasNoChildren) \"/\" INBOX",
                "LIST (\\HasNoChildren \\Sent) \"/\" \"Sent Items\"",
                "LIST (\\Noselect \\HasChildren) \"/\" Archive",
                "LIST () \"/\" {12}\r\nArchive/2026",
                "3 EXISTS",
            ],
            "OK LIST completed",
        ),
    )])
    .await;

    let folders = client.list_folders().await.expect("list");

    let names: Vec<(&str, &SpecialUse, bool)> = folders
        .iter()
        .map(|f| (f.imap_name.as_str(), &f.special, f.selectable))
        .collect();
    assert_eq!(
        names,
        vec![
            ("INBOX", &SpecialUse::Inbox, true),
            ("Sent Items", &SpecialUse::Sent, true),
            ("Archive", &SpecialUse::Other, false),
            ("Archive/2026", &SpecialUse::Other, true),
        ]
    );
    assert!(folders.iter().all(|f| f.delimiter == "/"));
}
