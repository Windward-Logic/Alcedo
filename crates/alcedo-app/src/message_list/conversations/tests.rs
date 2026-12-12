//! GNOME's thread tests (`alcedo-ui/src/message_list`), then tests of the
//! grouped rows.

use std::cmp::Ordering;

use alcedo_core::{Address, Conversation};
use chrono::{Duration, TimeZone};
use uuid::Uuid;

use super::super::sort::{cmp_date, cmp_from, cmp_size, cmp_subject, from_thread_sort_key};
use super::*;
use crate::mock::MockData;

/// A message `hour` hours into a day, in thread `thread`.
fn message(id: i64, thread: u128, hour: i64, sender: &str, subject: &str) -> Envelope {
    let template = MockData::new().envelopes[0].clone();
    let start = Utc.with_ymd_and_hms(2026, 3, 1, 0, 0, 0).unwrap();
    Envelope {
        id: MessageId(id),
        thread_id: ThreadId(Uuid::from_u128(thread)),
        date: start + Duration::hours(hour),
        from: vec![Address {
            name: Some(sender.to_string()),
            email: format!("{sender}@example.com"),
        }],
        subject: subject.to_string(),
        size_bytes: id * 10,
        seen: true,
        flagged: false,
        has_attachments: false,
        deleted_at: None,
        ..template
    }
}

/// One conversation of `ids`, oldest first.
fn sample_conversation(ids: &[i64], thread: u128) -> Conversation {
    let messages: Vec<Envelope> = ids
        .iter()
        .enumerate()
        .map(|(hour, id)| message(*id, thread, hour as i64, "Al", "Lunch"))
        .collect();
    group_envelopes(&messages).remove(0)
}

fn expanded_rows(conversation: &Conversation) -> Vec<MessageRow> {
    flatten_conversation_rows(
        std::slice::from_ref(conversation),
        &HashSet::from([conversation.thread_id]),
    )
}

#[test]
fn flatten_collapsed_list_length_matches_conversation_count() {
    let conversations = vec![
        sample_conversation(&[1, 2], 10),
        sample_conversation(&[3], 11),
    ];
    let rows = flatten_conversation_rows(&conversations, &HashSet::new());
    assert_eq!(rows.len(), 2);
    assert!(rows.iter().all(|row| row.depth == 0));
}

#[test]
fn flatten_inserts_children_only_when_expanded() {
    let conversations = vec![sample_conversation(&[1, 2, 3], 10)];
    let collapsed = flatten_conversation_rows(&conversations, &HashSet::new());
    assert_eq!(collapsed.len(), 1);
    assert_eq!(collapsed[0].envelope.id, MessageId(1));

    let expanded = expanded_rows(&conversations[0]);
    assert_eq!(expanded.len(), 3);
    assert_eq!(expanded[0].depth, 0);
    assert!(expanded[1..].iter().all(|row| row.depth == 1));
    assert_eq!(expanded[1].envelope.id, MessageId(2));
    assert_eq!(expanded[2].envelope.id, MessageId(3));
}

#[test]
fn flatten_root_uses_oldest_member_envelope() {
    let conversations = vec![sample_conversation(&[1, 2], 10)];
    let rows = flatten_conversation_rows(&conversations, &HashSet::new());
    assert_eq!(rows[0].envelope.id, MessageId(1));
    assert_eq!(rows[0].sort_date, conversations[0].latest.date);
}

/// A column comparator, given which way the list sorts.
type Compare = fn(&MessageRow, &MessageRow, fn() -> bool) -> Ordering;

/// As GTK's column view sorts: the comparison as it is when ascending,
/// reversed when descending.
fn sorted_like_gtk(rows: &[MessageRow], compare: Compare, is_descending: bool) -> Vec<i64> {
    let mut rows = rows.to_vec();
    let direction: fn() -> bool = if is_descending { || true } else { || false };
    rows.sort_by(|a, b| {
        let order = compare(a, b, direction);
        if is_descending {
            order.reverse()
        } else {
            order
        }
    });
    rows.iter().map(|row| row.envelope.id.0).collect()
}

#[test]
fn a_conversation_keeps_its_first_message_on_top_whichever_way_it_sorts() {
    let rows = expanded_rows(&sample_conversation(&[1, 2, 3], 10));
    let columns: [(&str, Compare); 4] = [
        ("date", cmp_date),
        ("size", cmp_size),
        ("from", cmp_from),
        ("subject", cmp_subject),
    ];
    for (column, compare) in columns {
        for is_descending in [false, true] {
            assert_eq!(
                sorted_like_gtk(&rows, compare, is_descending),
                [1, 2, 3],
                "{column} descending={is_descending}"
            );
        }
    }
}

#[test]
fn cmp_from_and_subject_share_thread_sort_keys() {
    let rows = expanded_rows(&sample_conversation(&[1, 2, 3], 10));
    let (parent, child) = (&rows[0], &rows[1]);
    assert_eq!(from_thread_sort_key(parent), from_thread_sort_key(child));
    assert_eq!(parent.sort_subject, child.sort_subject);
    assert_eq!(cmp_from(parent, child, || false), Ordering::Less);
    assert_eq!(cmp_subject(parent, child, || false), Ordering::Less);
}

/// A conversation of three (Al first, newest reply at hour 9) and a single
/// message by Bea at hour 5.
fn mail() -> Vec<Envelope> {
    vec![
        message(1, 10, 1, "Al", "Lunch"),
        message(2, 11, 5, "Bea", "Budget"),
        message(3, 10, 9, "Cy", "Re: Lunch"),
        message(4, 10, 3, "Bea", "Re: Lunch"),
    ]
}

fn grouped(column: &'static str, is_ascending: bool, expanded: &[u128]) -> GroupedRows {
    let expanded = expanded
        .iter()
        .map(|thread| ThreadId(Uuid::from_u128(*thread)))
        .collect();
    let sort = Sort {
        column,
        is_ascending,
    };
    group_rows(mail(), &expanded, sort, &SortLabels::default())
}

fn ids(envelopes: &[Envelope]) -> Vec<i64> {
    envelopes.iter().map(|envelope| envelope.id.0).collect()
}

#[test]
fn a_collapsed_conversation_keeps_its_replies_out_of_the_rows() {
    let grouped = grouped("date", false, &[]);
    assert_eq!(ids(&grouped.rows), [1, 2]);
    let mut hidden = ids(&grouped.hidden);
    hidden.sort_unstable();
    assert_eq!(hidden, [3, 4]);
}

#[test]
fn conversations_sort_by_their_newest_reply_date() {
    assert_eq!(ids(&grouped("date", false, &[]).rows), [1, 2]);
    assert_eq!(ids(&grouped("date", true, &[]).rows), [2, 1]);
}

#[test]
fn replies_stay_under_their_first_message_whatever_the_sort() {
    for column in ["date", "from", "subject", "size"] {
        for is_ascending in [true, false] {
            let rows = ids(&grouped(column, is_ascending, &[10]).rows);
            let first = rows.iter().position(|id| *id == 1).unwrap();
            assert_eq!(rows[first..first + 3], [1, 4, 3], "{column} {is_ascending}");
        }
    }
}

#[test]
fn the_first_row_speaks_for_the_whole_conversation() {
    let mut mail = mail();
    mail[2].seen = false;
    mail[2].has_attachments = true;
    mail[3].flagged = true;
    let grouped = group_rows(
        mail,
        &HashSet::new(),
        Sort::NEWEST_FIRST,
        &SortLabels::default(),
    );

    assert_eq!(grouped.threads.len(), 1, "a single message has no summary");
    let summary = &grouped.threads[&ThreadId(Uuid::from_u128(10))];
    assert_eq!(summary.root, MessageId(1));
    assert_eq!(summary.members, [MessageId(1), MessageId(4), MessageId(3)]);
    assert_eq!(summary.unread_count, 1);
    assert!(summary.any_flagged && summary.any_attachments);
    assert_eq!(summary.latest_size, 30);
    let names: Vec<String> = summary
        .participants
        .iter()
        .map(Address::display_name)
        .collect();
    assert_eq!(names, ["Al", "Bea", "Cy"]);
}

#[test]
fn unstarring_a_conversation_row_unstars_every_starred_message() {
    let conversation = [
        (MessageId(1), false),
        (MessageId(2), true),
        (MessageId(3), true),
    ];
    assert_eq!(
        conversation_change_targets(MessageId(1), false, &conversation),
        [MessageId(2), MessageId(3)]
    );
}

#[test]
fn starring_a_conversation_row_stars_every_message_not_starred_yet() {
    let conversation = [
        (MessageId(1), false),
        (MessageId(2), true),
        (MessageId(3), false),
    ];
    assert_eq!(
        conversation_change_targets(MessageId(1), true, &conversation),
        [MessageId(1), MessageId(3)]
    );
}

#[test]
fn a_click_that_changes_nothing_still_changes_the_clicked_message() {
    let conversation = [(MessageId(1), true), (MessageId(2), true)];
    assert_eq!(
        conversation_change_targets(MessageId(1), true, &conversation),
        [MessageId(1)]
    );
}

#[test]
fn a_reply_or_a_single_message_changes_only_itself() {
    let conversation = [(MessageId(1), true), (MessageId(2), true)];
    assert_eq!(
        conversation_change_targets(MessageId(2), false, &conversation),
        [MessageId(2)]
    );
    assert_eq!(
        conversation_change_targets(MessageId(7), false, &[]),
        [MessageId(7)]
    );
}
