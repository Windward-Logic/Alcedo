//! The GNOME app's column tests (`alcedo-ui/src/settings.rs` and
//! `message_list/mod.rs`), with the types adapted.

use uuid::Uuid;

use super::*;

fn owned(ids: &[&str]) -> Vec<String> {
    ids.iter().map(|id| id.to_string()).collect()
}

fn set(ids: &[&str]) -> HashSet<String> {
    ids.iter().map(|id| id.to_string()).collect()
}

fn percent_decode(value: &str) -> Option<String> {
    let bytes = value.as_bytes();
    let mut out = Vec::new();
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' {
            let hex = std::str::from_utf8(bytes.get(index + 1..index + 3)?).ok()?;
            out.push(u8::from_str_radix(hex, 16).ok()?);
            index += 3;
        } else {
            out.push(bytes[index]);
            index += 1;
        }
    }
    String::from_utf8(out).ok()
}

#[test]
fn message_list_column_scope_round_trip_mailbox_name() {
    let account = AccountId(Uuid::from_u128(7));
    let scope = ColumnScope::Mailbox {
        account,
        imap_name: "INBOX/Sub folder\u{1f}".to_string(),
    };
    let encoded = encode_scope(&scope);
    let imap = encoded
        .strip_prefix(&format!("mbox:{}:", account.0))
        .expect("mailbox prefix");
    assert_eq!(
        percent_decode(imap).as_deref(),
        Some("INBOX/Sub folder\u{1f}")
    );
}

#[test]
fn per_view_column_rows_do_not_change_the_shared_layout() {
    let inbox = ColumnScope::Mailbox {
        account: AccountId(Uuid::from_u128(1)),
        imap_name: "INBOX".to_string(),
    };
    let everything = ColumnScope::UnifiedInbox;
    let mut widths = owned(&["from:180", "date:120"]);
    upsert_view_row(&mut widths, &everything, "from:240,date:140");
    upsert_view_row(&mut widths, &inbox, "from:200");
    let shared = widths.iter().filter(|row| !row.contains(VIEW_SEPARATOR));
    assert_eq!(
        decode_widths(shared),
        HashMap::from([("from".to_string(), 180), ("date".to_string(), 120)])
    );
    assert_eq!(
        widths_for(&widths, &everything),
        HashMap::from([("from".to_string(), 240), ("date".to_string(), 140)])
    );
    assert_eq!(view_payload(&widths, &inbox), Some("from:200"));

    let mut order = owned(&["unread", "from", "date"]);
    upsert_view_row(&mut order, &everything, "date,from,unread");
    assert_eq!(order[..3], owned(&["unread", "from", "date"]));
    assert!(order.iter().any(|row| row.contains(VIEW_SEPARATOR)));

    upsert_view_row(&mut widths, &inbox, "");
    assert!(view_payload(&widths, &inbox).is_none());
    assert!(view_payload(&widths, &everything).is_some());
}

#[test]
fn message_list_column_widths_round_trip() {
    let map = HashMap::from([
        ("from".to_string(), 180),
        ("subject".to_string(), 240),
        ("date".to_string(), 140),
    ]);
    assert_eq!(decode_widths(encode_widths(&map)), map);
}

#[test]
fn message_list_column_widths_skips_malformed_rows() {
    let decoded = decode_widths([
        "",
        "from",
        "from:abc",
        "from:0",
        "from:-1",
        "from:50",
        "unknown:180",
        "from:180",
    ]);
    assert_eq!(decoded, HashMap::from([("from".to_string(), 180)]));
}

#[test]
fn message_list_column_widths_date_min_96() {
    let decoded = decode_widths(["date:80", "date:96", "from:180"]);
    assert_eq!(
        decoded,
        HashMap::from([("date".to_string(), 96), ("from".to_string(), 180)]),
    );
}

#[test]
fn message_list_column_widths_icon_min_24() {
    let decoded = decode_widths(["attachments:16", "attachments:32", "star:20", "star:40"]);
    assert_eq!(
        decoded,
        HashMap::from([("attachments".to_string(), 32), ("star".to_string(), 40)]),
    );
}

#[test]
fn message_list_column_widths_folder_min_80() {
    let min = |id| column(id).map(|c| c.min_width);
    assert_eq!(min("folder"), Some(80));
    assert_eq!(min("account"), Some(80));
    assert_eq!(min("size"), Some(96));
    assert_eq!(min("deleted"), Some(96));
}

#[test]
fn message_list_column_order_decode() {
    assert_eq!(
        decode_order(["date", "from", "unknown", "from"]),
        owned(&[
            "size",
            "date",
            "from",
            "folder",
            "account",
            "account-chip",
            "unread",
            "subject",
            "attachments",
            "star",
        ]),
    );
}

#[test]
fn message_list_column_order_inserts_folder_after_from() {
    let decoded = decode_order(["unread", "from", "subject", "date"]);
    let from = decoded.iter().position(|id| id == "from").unwrap();
    assert_eq!(from, 1);
    assert_eq!(decoded[from + 1], "folder");
}

#[test]
fn message_list_column_order_inserts_account_after_folder() {
    let decoded = decode_order(["unread", "from", "subject", "date"]);
    let folder = decoded.iter().position(|id| id == "folder").unwrap();
    assert_eq!(decoded[folder + 1], "account");
}

#[test]
fn message_list_column_order_inserts_account_chip_after_account() {
    let decoded = decode_order(["unread", "from", "subject", "date"]);
    let account = decoded.iter().position(|id| id == "account").unwrap();
    assert_eq!(decoded[account + 1], "account-chip");
}

#[test]
fn message_list_column_order_inserts_size_before_date() {
    let decoded = decode_order(["unread", "from", "subject", "date"]);
    let date = decoded.iter().position(|id| id == "date").unwrap();
    assert_eq!(decoded[date - 1], "size");
}

#[test]
fn message_list_column_visible_decode() {
    let defaults = default_visible();
    assert_eq!(decode_visible([] as [&str; 0]), defaults);
    assert!(!decode_visible([] as [&str; 0]).contains("folder"));
    assert_eq!(decode_visible(["unread", "star"]), defaults);
    assert_eq!(decode_visible(["from", "flags"]), set(&["from"]));
    assert_eq!(decode_visible(["from"]), set(&["from"]));
}

#[test]
fn message_list_sort_column_decode() {
    for kept in [
        "date",
        "from",
        "subject",
        "size",
        "folder",
        "account",
        "account-chip",
    ] {
        assert_eq!(decode_sort_column(kept), kept);
    }
    for other in ["", "flags", "deleted"] {
        assert_eq!(decode_sort_column(other), "date");
    }
}

#[test]
fn message_list_sort_order_decode() {
    assert_eq!(decode_sort_order("ascending"), "ascending");
    assert_eq!(decode_sort_order("descending"), "descending");
    assert_eq!(decode_sort_order(""), "descending");
    assert_eq!(decode_sort_order("random"), "descending");
}

#[test]
fn expand_column_is_subject_when_visible() {
    let all = ["unread", "from", "subject", "attachments", "star", "date"];
    assert_eq!(preferred_expand_column(&all), Some("subject"));
    let no_subject = ["unread", "from", "attachments", "star", "date"];
    assert_eq!(preferred_expand_column(&no_subject), Some("from"));
    let only_date = ["unread", "attachments", "star", "date"];
    assert_eq!(preferred_expand_column(&only_date), Some("date"));
}

#[test]
fn deleted_column_sits_after_date_and_shows_in_trash_only() {
    let order = decode_order(["date", "from"]);
    let visible = set(&["from"]);
    let ids = |is_trash| -> Vec<&str> {
        shown_columns(&order, &visible, is_trash)
            .iter()
            .map(|c| c.id)
            .collect()
    };
    // Date is hidden here: Deleted keeps its place after it all the same.
    assert_eq!(ids(true), ["deleted", "from"]);
    assert_eq!(ids(false), ["from"]);
    assert!(!decode_order(["deleted"]).contains(&DELETED.to_string()));
}

#[test]
fn the_last_text_column_cannot_be_hidden() {
    let one = set(&["unread", "date", "star"]);
    assert!(would_hide_last_text_column(&one, "date"));
    assert!(!would_hide_last_text_column(&one, "star"));
    assert!(!would_hide_last_text_column(&one, "from"));
    let two = set(&["from", "date"]);
    assert!(!would_hide_last_text_column(&two, "date"));
}

#[test]
fn a_dropped_header_lands_in_front_of_its_target() {
    let order = decode_order(user_column_ids());
    let moved = place_column(&order, "date", Some("from"));
    assert_eq!(moved[..3], owned(&["unread", "date", "from"]));
    let to_end = place_column(&order, "from", None);
    assert_eq!(to_end.last().map(String::as_str), Some("from"));
    assert_eq!(place_column(&order, "flags", Some("from")), order);
    assert_eq!(place_column(&order, "from", Some("from")), order);
}
