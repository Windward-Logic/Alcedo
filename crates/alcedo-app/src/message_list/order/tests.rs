use alcedo_core::{Address, MessageId};
use chrono::{Duration, TimeZone, Utc};

use super::super::row::MessageRow;
use super::super::sort::{cmp_from, cmp_size, cmp_subject};
use super::*;
use crate::mock::MockData;

/// Five messages: two senders and subjects that tie, in mixed case.
fn mail() -> Vec<Envelope> {
    let template = MockData::new().envelopes[0].clone();
    let rows = [
        (1, "bea", "Zulu", 30, 1),
        (2, "Al", "alpha", 10, 2),
        (3, "al", "Mike", 20, 3),
        (4, "Cy", "mike", 10, 4),
        (5, "Bea", "Echo", 40, 5),
    ];
    let start = Utc.with_ymd_and_hms(2026, 3, 1, 0, 0, 0).unwrap();
    rows.into_iter()
        .map(|(id, sender, subject, size, hour)| Envelope {
            id: MessageId(id),
            from: vec![Address {
                name: Some(sender.to_string()),
                email: format!("{sender}@example.com"),
            }],
            subject: subject.to_string(),
            size_bytes: size,
            date: start + Duration::hours(hour),
            deleted_at: None,
            ..template.clone()
        })
        .collect()
}

fn ids(envelopes: &[Envelope]) -> Vec<i64> {
    envelopes.iter().map(|e| e.id.0).collect()
}

fn sorted(column: &'static str, is_ascending: bool) -> Vec<i64> {
    let mut envelopes = mail();
    let sort = Sort {
        column,
        is_ascending,
    };
    sort_envelopes(&mut envelopes, sort, &SortLabels::default());
    ids(&envelopes)
}

/// The GNOME list's own comparator, over its model (newest first).
fn gnome_order(compare: GnomeCompare, ascending: bool) -> Vec<i64> {
    let mut envelopes = mail();
    envelopes.sort_by(newest_first);
    let mut rows: Vec<MessageRow> = envelopes
        .into_iter()
        .map(MessageRow::from_envelope)
        .collect();
    let is_descending: fn() -> bool = if ascending { || false } else { || true };
    rows.sort_by(|a, b| {
        let order = compare(a, b, is_descending);
        if ascending { order } else { order.reverse() }
    });
    rows.iter().map(|row| row.envelope.id.0).collect()
}

type GnomeCompare = fn(&MessageRow, &MessageRow, fn() -> bool) -> Ordering;

#[test]
fn columns_sort_as_the_gnome_list_does_both_ways() {
    let columns: [(&str, GnomeCompare); 3] = [
        ("from", cmp_from),
        ("subject", cmp_subject),
        ("size", cmp_size),
    ];
    for (column, compare) in columns {
        for ascending in [true, false] {
            assert_eq!(
                sorted(column, ascending),
                gnome_order(compare, ascending),
                "{column} ascending={ascending}"
            );
        }
    }
}

#[test]
fn equal_senders_stay_newest_first_both_ways() {
    assert_eq!(sorted("from", true), [3, 2, 5, 1, 4]);
    assert_eq!(sorted("from", false), [4, 5, 1, 3, 2]);
}

#[test]
fn newest_first_is_the_engines_order() {
    assert_eq!(sorted("date", false), [5, 4, 3, 2, 1]);
    assert_eq!(sorted("date", true), [1, 2, 3, 4, 5]);
}

#[test]
fn a_column_starts_ascending_and_a_second_click_turns_it_round() {
    let first = Sort::NEWEST_FIRST.clicked("from").unwrap();
    assert_eq!((first.column, first.is_ascending), ("from", true));
    let second = first.clicked("from").unwrap();
    assert_eq!((second.column, second.is_ascending), ("from", false));
    assert!(second.clicked("from").unwrap().is_ascending);
    assert!(Sort::NEWEST_FIRST.clicked("date").unwrap().is_ascending);
    assert_eq!(Sort::NEWEST_FIRST.clicked("star"), None);
    assert_eq!(Sort::NEWEST_FIRST.clicked("nonsense"), None);
}

/// GNOME's `cmp_deleted_stamped_sorts_before_unstamped_and_newer_first`, on
/// the order Trash opens in.
#[test]
fn deleted_stamped_sorts_before_unstamped_and_newer_first() {
    let mut envelopes = mail();
    envelopes.truncate(3);
    let now = Utc::now();
    envelopes[1].deleted_at = Some(now - Duration::hours(2));
    envelopes[2].deleted_at = Some(now);
    sort_envelopes(
        &mut envelopes,
        Sort::LAST_DELETED_FIRST,
        &SortLabels::default(),
    );
    assert_eq!(ids(&envelopes), [3, 2, 1]);
}
