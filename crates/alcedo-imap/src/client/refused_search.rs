//! A `UID SEARCH` the server refuses (`NO`, `BAD`) or never finishes is an
//! error, not "no message matched": callers hide local rows, skip a move or
//! call a delete done when a search finds nothing.

use super::*;
use crate::scripted_server::{Reply, scripted_client, scripted_client_with};
use alcedo_core::{is_auth_failure, looks_like_network_failure};

/// Outlook answers every command this way while its back end is down.
const OUTLOOK_DOWN: &str = "BAD User is authenticated but not connected.";

#[tokio::test]
async fn a_refused_search_is_an_error_not_an_empty_answer() {
    for (answer, status) in [
        ("NO [SERVERBUG] Internal error", "NO"),
        (OUTLOOK_DOWN, "BAD"),
    ] {
        let mut client = scripted_client(vec![("UID SEARCH", Reply::Tagged(answer.into()))]).await;

        let err = client
            .uid_search("UNDELETED")
            .await
            .expect_err("a refused search is not an empty result");

        assert_eq!(
            err.to_string(),
            format!("imap: UID SEARCH: server answered {status}")
        );
    }
}

#[tokio::test]
async fn a_refusal_keeps_the_search_words_out_and_reads_as_no_other_failure() {
    // Servers echo a bad argument back; the words searched for are private.
    let mut client = scripted_client(vec![(
        "UID SEARCH",
        Reply::Tagged(
            "BAD Error in IMAP command UID SEARCH: Unknown argument \"<tax-return@example.com>\" \
             (connection timed out, authenticate, no messages)"
                .into(),
        ),
    )])
    .await;
    let criteria = imap_header_message_id_search("<tax-return@example.com>");

    let err = client.uid_search(&criteria).await.expect_err("BAD");

    let text = err.to_string();
    assert!(!text.contains("tax-return"), "{text}");
    assert!(!looks_like_network_failure(&text), "{text}");
    assert!(!is_auth_failure(&err), "{text}");
    assert!(!imap_empty_set_error(&text), "{text}");
}

#[tokio::test]
async fn a_refused_presence_check_is_an_error_not_gone() {
    let mut client =
        scripted_client(vec![("UID SEARCH", Reply::Tagged(OUTLOOK_DOWN.into()))]).await;

    let result = client.uid_is_present(42).await;

    assert!(result.is_err(), "refused search read as {result:?}");
}

#[tokio::test]
async fn a_search_cut_off_by_a_clean_close_is_a_lost_connection() {
    // A server restart or idle timeout closes TLS cleanly in the middle.
    let mut client = scripted_client(vec![("UID SEARCH", Reply::Close)]).await;

    let err = client
        .uid_search("UNDELETED")
        .await
        .expect_err("a search with no answer is not an empty result");

    assert_eq!(err.to_string(), "imap: UID SEARCH: connection lost");
}

#[tokio::test]
async fn a_verified_move_is_not_confirmed_by_a_refused_search() {
    let caps = ImapServerCaps {
        supports_move: true,
        ..ImapServerCaps::default()
    };
    let (mut client, log) = scripted_client_with(
        caps,
        vec![
            ("UID MOVE", Reply::Tagged("OK moved".into())),
            ("UID SEARCH", Reply::Tagged(OUTLOOK_DOWN.into())),
        ],
    )
    .await;

    let result = client.uid_move_or_copy_delete_verified(42, "Archive").await;

    assert!(result.is_err(), "unconfirmed move read as {result:?}");
    assert!(!log.has_command("UID COPY"), "{:?}", log.commands());
}

#[tokio::test]
async fn a_search_answer_over_several_lines_keeps_every_uid() {
    let mut client = scripted_client(vec![(
        "UID SEARCH",
        Reply::answer(
            &["SEARCH 3 5", "4 EXISTS", "SEARCH 9", "2 EXPUNGE"],
            "OK SEARCH completed",
        ),
    )])
    .await;

    let mut uids = client.uid_search("ALL").await.expect("search");
    uids.sort_unstable();

    assert_eq!(uids, vec![3, 5, 9]);
}

#[tokio::test]
async fn a_search_that_matches_nothing_is_still_empty() {
    let mut client = scripted_client(vec![(
        "UID SEARCH",
        Reply::answer(&["SEARCH"], "OK SEARCH completed"),
    )])
    .await;

    assert_eq!(
        client.uid_search("UID 42").await.expect("search"),
        Vec::<u32>::new()
    );
    assert!(!client.uid_is_present(42).await.expect("search"));
}
