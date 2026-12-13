//! Error texts name the IMAP command, never the folder (or the search words):
//! they reach warn-level logs and the window, and a folder name is private.
//! Each test drives the client against a scripted loopback server, so the
//! text checked is the one a real server's answer produces.

use super::*;
use crate::scripted_server::{Reply, scripted_client};
use alcedo_core::{is_auth_failure, looks_like_network_failure};

/// Dovecot's answer for a folder that is gone; it repeats the name.
const GONE: &str = "NO [NONEXISTENT] Mailbox doesn't exist: Private/Taxes";

fn assert_no_folder(err: &Error, name: &str) {
    let text = err.to_string();
    assert!(!text.contains(name), "folder name in error text: {text}");
}

#[tokio::test]
async fn a_failed_status_uidnext_names_the_command_not_the_folder() {
    let mut client = scripted_client(vec![("STATUS", Reply::Tagged(GONE.into()))]).await;

    let err = client
        .status_uidnext("Private/Taxes")
        .await
        .expect_err("server said NO");

    assert_eq!(
        err.to_string(),
        "imap: STATUS (UIDNEXT): no response: code: None, \
         info: Some(\"[NONEXISTENT] Mailbox doesn't exist: <folder>\")"
    );
}

#[tokio::test]
async fn every_folder_command_names_only_itself_when_it_fails() {
    let mut client = scripted_client(vec![
        ("SELECT", Reply::Tagged(GONE.into())),
        ("STATUS", Reply::Tagged(GONE.into())),
        (
            "CREATE",
            Reply::Tagged("NO [ALREADYEXISTS] Mailbox exists: Private/Taxes".into()),
        ),
        (
            "RENAME",
            Reply::Tagged("NO [NONEXISTENT] Mailbox doesn't exist: Private/Taxes".into()),
        ),
        ("DELETE", Reply::Tagged(GONE.into())),
    ])
    .await;

    let select = client
        .select_mailbox("Private/Taxes")
        .await
        .expect_err("NO");
    let status = client
        .status_mailbox("Private/Taxes", false)
        .await
        .expect_err("NO");
    let create = client
        .create_mailbox("Private/Taxes")
        .await
        .expect_err("NO");
    let rename = client
        .rename_mailbox("Private/Taxes", "Private/Taxes 2026")
        .await
        .expect_err("NO");
    let delete = client
        .delete_mailbox("Private/Taxes")
        .await
        .expect_err("NO");

    for (err, command) in [
        (&select, "imap: SELECT: "),
        (&status, "imap: STATUS: "),
        (&create, "imap: CREATE: "),
        (&rename, "imap: RENAME: "),
        (&delete, "imap: DELETE: "),
    ] {
        assert_no_folder(err, "Private/Taxes");
        assert!(err.to_string().starts_with(command), "{err}");
    }
    // alcedo-sync's `rename_failure_name_gone` reads this text; its test
    // keeps a copy.
    assert_eq!(
        rename.to_string(),
        "imap: RENAME: no response: code: None, \
         info: Some(\"[NONEXISTENT] Mailbox doesn't exist: <folder>\")"
    );
}

#[tokio::test]
async fn a_refused_append_names_the_command_and_keeps_the_server_words() {
    let mut client = scripted_client(vec![(
        "APPEND",
        Reply::Tagged("NO [TRYCREATE] Mailbox doesn't exist: Private/Taxes".into()),
    )])
    .await;

    let err = client
        .append_rfc822("Private/Taxes", b"Subject: x\r\n\r\nbody\r\n")
        .await
        .expect_err("NO");

    assert_eq!(
        err.to_string(),
        "imap: APPEND: NO Mailbox doesn't exist: <folder>"
    );
}

#[tokio::test]
async fn a_folder_named_flagged_does_not_look_like_a_refused_draft_flag() {
    let mut client = scripted_client(vec![("APPEND", Reply::Tagged("NO Over quota".into()))]).await;

    let err = client
        .append_rfc822("Flagged", b"Subject: x\r\n\r\nbody\r\n")
        .await
        .expect_err("NO");

    assert!(!append_rejected_draft_flag(&err), "{err}");
}

#[tokio::test]
async fn a_failed_search_does_not_repeat_its_criteria() {
    // A dropped connection; a refusal is in `refused_search`.
    let mut client = scripted_client(vec![("UID SEARCH", Reply::Hangup)]).await;
    let criteria = imap_header_message_id_search("<tax-return@example.com>");

    let err = client.uid_search(&criteria).await.expect_err("closed");

    assert!(!err.to_string().contains("tax-return"), "{err}");
    assert!(err.to_string().starts_with("imap: UID SEARCH: "), "{err}");
}

/// A server that refuses a folder repeats its name; a name made of a network
/// or sign-in word must not turn that refusal into a dropped connection or a
/// rejected password. ("timeout" alone matches no marker; it is the plan's
/// example and stays as a guard.)
#[tokio::test]
async fn a_folder_named_like_a_failure_is_still_only_a_refusal() {
    for name in [
        "Timed out",
        "Connection lost",
        "Broken pipe",
        "Authenticate",
        "timeout",
    ] {
        let reply = format!("NO [NONEXISTENT] Mailbox doesn't exist: {name}");
        let mut client = scripted_client(vec![("STATUS", Reply::Tagged(reply))]).await;

        let err = client.status_mailbox(name, false).await.expect_err("NO");

        assert!(
            !looks_like_network_failure(&err.to_string()),
            "{name}: {err}"
        );
        assert!(!is_auth_failure(&err), "{name}: {err}");
    }
}

#[tokio::test]
async fn a_dropped_connection_still_reads_as_a_dropped_connection() {
    let mut client = scripted_client(vec![("STATUS", Reply::Hangup)]).await;

    let err = client
        .status_uidnext("Private/Taxes")
        .await
        .expect_err("connection closed");

    // The words alcedo-sync's `is_recoverable_disconnect` reads to reconnect.
    assert!(err.to_string().contains("peer closed connection"), "{err}");
    assert_no_folder(&err, "Private/Taxes");
}

/// A transport error never carries a folder name, so nothing in it is
/// replaced: a folder named like one of its words must not hide it.
#[tokio::test]
async fn a_dropped_connection_keeps_its_words_whatever_the_folder_is_called() {
    for name in ["closed", "peer", "connection"] {
        let mut client = scripted_client(vec![("STATUS", Reply::Hangup)]).await;

        let err = client
            .status_mailbox(name, false)
            .await
            .expect_err("closed");

        assert!(
            err.to_string().contains("peer closed connection"),
            "{name}: {err}"
        );
    }
}

#[test]
fn only_whole_copies_of_a_folder_name_are_replaced() {
    assert_eq!(
        redact_folder_names("Tax: no such folder Tax (Taxes, Tax2026 stay)", &["Tax"]),
        "<folder>: no such folder <folder> (Taxes, Tax2026 stay)"
    );
    assert_eq!(
        redact_folder_names("Taxes2026 exists; Taxes does not", &["Taxes"]),
        "Taxes2026 exists; <folder> does not"
    );
}

#[test]
fn the_longest_folder_name_is_replaced_first() {
    assert_eq!(
        redact_folder_names("Mailbox exists: Taxes 2026", &["Taxes", "Taxes 2026"]),
        "Mailbox exists: <folder>"
    );
}

#[test]
fn an_empty_folder_name_changes_nothing() {
    assert_eq!(redact_folder_names("NO Over quota", &[""]), "NO Over quota");
}

/// Review finding (finding 5 left over): a refused `UID COPY` kept the
/// server's words, which repeat the folder's name, and a refused `UID MOVE`
/// put them in a warn line. A rule moving mail to a folder deleted on the
/// server showed the name in the window and the log.
#[tokio::test]
async fn a_refused_copy_names_the_command_not_the_folder() {
    let mut client = scripted_client(vec![(
        "UID COPY",
        Reply::Tagged("NO [TRYCREATE] Mailbox doesn't exist: Private/Taxes".into()),
    )])
    .await;

    let err = client
        .uid_copy("42", "Private/Taxes")
        .await
        .expect_err("NO");

    assert_no_folder(&err, "Private/Taxes");
    assert!(err.to_string().starts_with("imap: UID COPY: "), "{err}");
}

#[test]
fn a_refused_move_is_logged_without_the_folder() {
    let refused = async_imap::error::Error::No(
        "[TRYCREATE] Mailbox doesn't exist: Private/Taxes".to_string(),
    );

    let logged = move_refusal(&refused, "Private/Taxes");

    assert_no_folder(&logged, "Private/Taxes");
    assert!(imap_move_can_fall_back(&refused), "the fallback still runs");
}
