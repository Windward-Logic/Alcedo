//! Sorting and the list's columns, through intents.

use super::*;
use crate::contract::{ColumnChange, SortColumn, SortOrder};

fn intent(state: &mut AppState, intent: Intent) -> Outcome {
    state.apply_intent(intent, &base()).unwrap()
}

fn sort_by(state: &mut AppState, column: &str) -> Outcome {
    let column = SortColumn::of_column(column).expect("a column that sorts");
    intent(state, Intent::SortBy { column })
}

fn set_columns(state: &mut AppState, change: ColumnChange) -> Outcome {
    intent(state, Intent::SetColumns { change })
}

fn show(column: &str, visible: bool) -> ColumnChange {
    ColumnChange::Show {
        column: column.into(),
        visible,
    }
}

fn senders(state: &AppState) -> Vec<String> {
    state
        .list_window(state.view, 0, 500, &base())
        .rows
        .into_iter()
        .map(|row| row.sender.to_lowercase())
        .collect()
}

fn ids(state: &AppState) -> Vec<MessageId> {
    state.list.ids().collect()
}

fn column_ids(state: &AppState) -> Vec<String> {
    state
        .list_meta()
        .columns
        .into_iter()
        .map(|c| c.id)
        .collect()
}

fn saved_settings(out: &Outcome) -> Option<&SettingsDto> {
    out.effects.iter().find_map(|effect| match effect {
        Effect::SaveSettings { settings } => Some(settings.as_ref()),
        _ => None,
    })
}

fn sort_of(state: &AppState) -> (String, bool) {
    let sort = state.list_meta().sort;
    (sort.column, sort.ascending)
}

fn is_sorted(values: &[String]) -> bool {
    values.windows(2).all(|pair| pair[0] <= pair[1])
}

#[test]
fn a_header_click_sorts_saves_and_a_second_one_reverses() {
    let (_, mut state, _) = inbox_state();
    let out = sort_by(&mut state, "from");
    assert_eq!(sort_of(&state), ("from".to_string(), true));
    assert!(is_sorted(&senders(&state)));
    let saved = saved_settings(&out).expect("sort is saved");
    assert_eq!(
        (saved.sort_column, saved.sort_order),
        (SortColumn::From, SortOrder::Ascending)
    );
    assert!(
        out.patches
            .iter()
            .any(|p| matches!(p, PatchKind::ListChanged { .. }))
    );

    sort_by(&mut state, "from");
    let mut reversed = senders(&state);
    reversed.reverse();
    assert!(is_sorted(&reversed));
}

#[test]
fn sort_and_columns_come_back_after_a_restart() {
    let (fixture, mut state, inbox) = inbox_state();
    sort_by(&mut state, "from");
    set_columns(&mut state, show("size", false));
    set_columns(
        &mut state,
        ColumnChange::Resize {
            column: "from".into(),
            width: 240,
        },
    );
    let before = (ids(&state), state.list_meta().columns);

    let mut restarted = AppState::new(config(), state.settings().clone());
    for account in &fixture.accounts {
        restarted.apply_event(SyncEvent::AccountAdded(account.clone()), &base());
    }
    for (account, folders) in &fixture.folders {
        restarted.apply_event(
            SyncEvent::FoldersUpdated {
                account: *account,
                folders: folders.clone(),
            },
            &base(),
        );
    }
    restarted.apply_event(
        SyncEvent::EnvelopesReplaced {
            envelopes: folder_list(&fixture, inbox),
            kind: EnvelopeListKind::Folder(inbox),
        },
        &base(),
    );
    // Opening the first row marks it read; the order and columns are the same.
    assert_eq!((ids(&restarted), restarted.list_meta().columns), before);
    assert!(!column_ids(&restarted).contains(&"size".to_string()));
}

#[test]
fn new_mail_arrives_in_the_sorted_order() {
    let (fixture, mut state, inbox) = inbox_state();
    sort_by(&mut state, "from");
    let mut envelopes = folder_list(&fixture, inbox);
    let mut newest = envelopes[0].clone();
    newest.id = MessageId(999_999);
    newest.date = base();
    newest.from[0].name = Some("zzz last".into());
    envelopes.push(newest);
    state.apply_event(
        SyncEvent::EnvelopesAppended {
            folder: inbox,
            envelopes,
        },
        &base(),
    );
    assert_eq!(ids(&state).last(), Some(&MessageId(999_999)));
    assert!(is_sorted(&senders(&state)));
}

#[test]
fn trash_has_its_own_sort_and_leaving_it_restores_the_saved_one() {
    let (fixture, mut state, inbox) = inbox_state();
    sort_by(&mut state, "subject");
    let trash = fixture.folders[0]
        .1
        .iter()
        .find(|folder| folder.special == SpecialUse::Trash)
        .unwrap()
        .id;
    let view = ViewKey::Folder { id: trash };
    intent(&mut state, Intent::SelectView { view });
    assert_eq!(sort_of(&state), ("deleted".to_string(), false));
    let columns = column_ids(&state);
    let date = columns.iter().position(|id| id == "date").unwrap();
    assert_eq!(columns[date + 1], "deleted");

    // The Deleted sort is never saved.
    let out = sort_by(&mut state, "deleted");
    assert_eq!(sort_of(&state), ("deleted".to_string(), true));
    assert!(saved_settings(&out).is_none());
    assert_eq!(state.settings().sort_column, SortColumn::Subject);

    intent(
        &mut state,
        Intent::SelectView {
            view: ViewKey::Folder { id: inbox },
        },
    );
    assert_eq!(sort_of(&state), ("subject".to_string(), true));
    assert!(!column_ids(&state).contains(&"deleted".to_string()));
    intent(&mut state, Intent::SelectView { view });
    assert_eq!(sort_of(&state), ("deleted".to_string(), false));
}

#[test]
fn a_folder_sort_orders_by_name_and_is_saved_as_folder() {
    let fixture = MockFixture::standard(base());
    let mut state = state_with(&fixture, ViewKey::Everything);
    state.apply_event(
        SyncEvent::EnvelopesReplaced {
            envelopes: fixture.envelopes.clone(),
            kind: EnvelopeListKind::UnifiedInbox,
        },
        &base(),
    );
    set_columns(&mut state, show("folder", true));
    let out = sort_by(&mut state, "folder");
    let labels: Vec<String> = state
        .list_window(ViewKey::Everything, 0, 500, &base())
        .rows
        .into_iter()
        .map(|row| row.folder_label.to_ascii_lowercase())
        .collect();
    assert!(labels.first() != labels.last(), "needs two folders");
    assert!(is_sorted(&labels));
    assert_eq!(
        saved_settings(&out).unwrap().sort_column,
        SortColumn::Folder
    );
}

#[test]
fn each_view_keeps_its_own_columns() {
    let (_, mut state, inbox) = inbox_state();
    set_columns(
        &mut state,
        ColumnChange::Move {
            column: "date".into(),
            before: Some("from".into()),
        },
    );
    set_columns(&mut state, show("star", false));
    let changed = column_ids(&state);
    assert_eq!(changed[1..3], ["date".to_string(), "from".to_string()]);

    let view = ViewKey::Everything;
    intent(&mut state, Intent::SelectView { view });
    assert!(column_ids(&state).contains(&"star".to_string()));
    let view = ViewKey::Folder { id: inbox };
    intent(&mut state, Intent::SelectView { view });
    assert_eq!(column_ids(&state), changed);
}

#[test]
fn subject_expands_and_from_does_when_it_is_hidden() {
    let (_, mut state, _) = inbox_state();
    let expanding = |state: &AppState| {
        let columns = state.list_meta().columns;
        columns.into_iter().find(|c| c.expand).unwrap().id
    };
    assert_eq!(expanding(&state), "subject");
    set_columns(&mut state, show("subject", false));
    assert_eq!(expanding(&state), "from");
}

#[test]
fn column_changes_a_user_cannot_make_are_refused() {
    let (_, mut state, _) = inbox_state();
    for column in ["from", "size", "date"] {
        set_columns(&mut state, show(column, false));
    }
    let refused = |state: &mut AppState, intent: Intent| {
        let settings = state.settings().clone();
        let error = state.apply_intent(intent, &base()).unwrap_err();
        assert_eq!(error, IntentError::ColumnNotAllowed);
        assert_eq!(state.settings(), &settings);
    };
    let change = |change| Intent::SetColumns { change };
    // Subject is the last column with words in it.
    refused(&mut state, change(show("subject", false)));
    refused(&mut state, change(show("deleted", true)));
    refused(&mut state, change(show("nonsense", true)));
    refused(
        &mut state,
        change(ColumnChange::Resize {
            column: "star".into(),
            width: 90,
        }),
    );
    // A hidden column has no header to click; a column that does not sort
    // has no sort to send.
    refused(
        &mut state,
        Intent::SortBy {
            column: SortColumn::From,
        },
    );
    for column in ["star", "nonsense"] {
        let sent = serde_json::json!({"type": "SortBy", "column": column});
        assert!(serde_json::from_value::<Intent>(sent).is_err(), "{column}");
    }
}

#[test]
fn a_dragged_width_stays_between_the_minimum_and_the_limit() {
    let (_, mut state, _) = inbox_state();
    let mut resize = |width| {
        set_columns(
            &mut state,
            ColumnChange::Resize {
                column: "from".into(),
                width,
            },
        );
        let columns = state.list_meta().columns;
        columns.into_iter().find(|c| c.id == "from").unwrap().width
    };
    assert_eq!(resize(10), 80);
    assert_eq!(resize(u32::MAX), 2000);
}

#[test]
fn the_header_menu_switches_a_column() {
    let (_, mut state, _) = inbox_state();
    let out = intent(&mut state, Intent::OpenColumnMenu);
    assert!(
        out.patches
            .iter()
            .any(|p| matches!(p, PatchKind::Menu { menu: Some(_) }))
    );
    let out = run(&mut state, "cols.size");
    assert!(
        out.patches
            .iter()
            .any(|p| matches!(p, PatchKind::Menu { menu: None }))
    );
    assert!(!column_ids(&state).contains(&"size".to_string()));
    run(&mut state, "cols.size");
    assert!(column_ids(&state).contains(&"size".to_string()));
}
