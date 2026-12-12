//! Selection, read and star changes, and the actions that drive them. The
//! click rules are those of the GNOME list (`ListSelectionChanged`,
//! `message_list_multi_selection`, `apply_flags_to_selection`).

use super::*;
use std::time::Instant;

fn ctrl_click(id: MessageId) -> Intent {
    Intent::Select {
        ids: vec![id],
        mode: SelectMode::Toggle,
    }
}

fn shift_click(id: MessageId) -> Intent {
    Intent::Select {
        ids: vec![id],
        mode: SelectMode::Range,
    }
}

fn apply(state: &mut AppState, intent: Intent) -> Outcome {
    state.apply_intent(intent, &base()).unwrap()
}

fn id_at(state: &AppState, row: usize) -> MessageId {
    state.list.get(row).unwrap().id
}

fn selected(state: &AppState) -> Vec<MessageId> {
    state.selected_rows().iter().map(|e| e.id).collect()
}

fn ids_of_rows(state: &AppState, rows: &[usize]) -> Vec<MessageId> {
    rows.iter().map(|row| id_at(state, *row)).collect()
}

/// A 50,000-message inbox, of which the front end has fetched nothing.
fn large_inbox_state() -> AppState {
    let fixture = MockFixture::large(50_000, base());
    let inbox = inbox_of(&fixture, 0).id;
    let mut state = state_with(&fixture, ViewKey::Folder { id: inbox });
    state.apply_event(
        SyncEvent::EnvelopesReplaced {
            envelopes: folder_list(&fixture, inbox),
            kind: EnvelopeListKind::Folder(inbox),
        },
        &base(),
    );
    state
}

fn opens_or_marks_anything(out: &Outcome) -> bool {
    out.commands.iter().any(|command| {
        matches!(
            command,
            UiCommand::OpenMessage(_) | UiCommand::SetFlag { .. }
        )
    })
}

#[test]
fn ctrl_click_adds_a_row_and_shows_the_placeholder_without_opening() {
    let (_, mut state, _) = inbox_state();
    let third = id_at(&state, 2);

    let out = apply(&mut state, ctrl_click(third));

    assert_eq!(selected(&state), ids_of_rows(&state, &[0, 2]));
    assert!(!opens_or_marks_anything(&out));
    assert!(
        out.patches
            .iter()
            .any(|p| matches!(p, PatchKind::Reader { reader: None }))
    );
    let selection = state.list_meta().selection;
    assert_eq!(selection.count, 2);
    assert_eq!(
        selection.placeholder.as_deref(),
        Some("2 messages selected")
    );
    assert_eq!(selection.focus.map(|f| (f.id, f.index)), Some((third, 2)));
    assert_eq!(
        state.status_dto().selection_text.as_deref(),
        Some("2 selected")
    );
}

#[test]
fn ctrl_click_back_to_one_row_opens_it() {
    let (_, mut state, _) = inbox_state();
    let (first, third) = (id_at(&state, 0), id_at(&state, 2));
    apply(&mut state, ctrl_click(third));

    let out = apply(&mut state, ctrl_click(first));

    assert_eq!(selected(&state), vec![third]);
    assert!(sent(&out, UiCommand::OpenMessage(third)));
    assert_eq!(state.open_id(), Some(third));
    assert_eq!(state.list_meta().selection.placeholder, None);
}

#[test]
fn ctrl_click_off_the_only_row_empties_the_reader() {
    let (_, mut state, _) = inbox_state();
    let first = id_at(&state, 0);

    let out = apply(&mut state, ctrl_click(first));

    assert!(selected(&state).is_empty());
    assert_eq!(state.open_id(), None);
    assert!(
        out.patches
            .iter()
            .any(|p| matches!(p, PatchKind::Reader { reader: None }))
    );
    assert_eq!(state.status_dto().selection_text, None);
}

#[test]
fn range_select_spans_rows_off_screen() {
    let mut state = large_inbox_state();
    let far = id_at(&state, 4_999);

    let out = apply(&mut state, shift_click(far));

    assert_eq!(state.list_meta().selection.count, 5_000);
    assert_eq!(
        state.status_dto().selection_text.as_deref(),
        Some("5,000 selected")
    );
    assert!(!opens_or_marks_anything(&out));
    let view = state.view;
    let middle = state.list_window(view, 2_500, 20, &base());
    assert!(middle.rows.iter().all(|row| row.selected));
    let after = state.list_window(view, 5_000, 20, &base());
    assert!(after.rows.iter().all(|row| !row.selected));
}

#[test]
fn next_shift_click_starts_from_the_same_row() {
    let (_, mut state, _) = inbox_state();
    let (second, fourth, first) = (id_at(&state, 1), id_at(&state, 3), id_at(&state, 0));
    apply(&mut state, click(second));
    apply(&mut state, shift_click(fourth));

    apply(&mut state, shift_click(first));

    assert_eq!(selected(&state), ids_of_rows(&state, &[0, 1]));
}

#[test]
fn flag_change_patches_all_selected() {
    let (_, mut state, _) = inbox_state();
    let third = id_at(&state, 2);
    apply(&mut state, shift_click(third));
    let ids = selected(&state);
    // One of them already has a star; only the others are sent.
    apply(
        &mut state,
        Intent::SetFlagged {
            target: Target::Message { id: ids[1] },
            flagged: true,
        },
    );
    let version = state.list.version();

    let out = apply(
        &mut state,
        Intent::SetFlagged {
            target: Target::Selection,
            flagged: true,
        },
    );

    assert!(sent_exactly(
        &out,
        vec![UiCommand::SetFlags {
            ids: vec![ids[0], ids[2]],
            seen: None,
            flagged: Some(true),
        }]
    ));
    let view = state.view;
    let rows = state.list_window(view, 0, 3, &base()).rows;
    assert!(rows.iter().all(|row| row.flagged && row.selected));
    assert!(state.list.version() > version);
    assert!(
        out.patches
            .iter()
            .any(|p| matches!(p, PatchKind::ListChanged { .. }))
    );
}

#[test]
fn marking_a_selection_that_is_already_read_does_nothing() {
    let (_, mut state, _) = inbox_state();
    // The open row is read.
    let out = apply(
        &mut state,
        Intent::SetSeen {
            target: Target::Selection,
            seen: true,
        },
    );
    assert!(out.commands.is_empty());
    assert!(out.patches.is_empty());
}

#[test]
fn marking_the_open_message_unread_updates_the_reader() {
    let (_, mut state, _) = inbox_state();
    let open = state.open_id().unwrap();

    let out = run(&mut state, "win.mail-mark-unread");

    assert!(sent_exactly(
        &out,
        vec![UiCommand::SetFlags {
            ids: vec![open],
            seen: Some(false),
            flagged: None,
        }]
    ));
    assert!(!reader_patch(&out).unwrap().seen);
}

#[test]
fn row_dot_click_changes_that_row_and_keeps_the_selection() {
    let (_, mut state, _) = inbox_state();
    let other = state.list.get(3).unwrap().clone();

    let out = apply(
        &mut state,
        Intent::SetSeen {
            target: Target::Message { id: other.id },
            seen: !other.seen,
        },
    );

    assert!(sent_exactly(
        &out,
        vec![UiCommand::SetFlag {
            id: other.id,
            seen: Some(!other.seen),
            flagged: None,
        }]
    ));
    assert_eq!(state.list.find(other.id).unwrap().seen, !other.seen);
    assert_eq!(selected(&state), ids_of_rows(&state, &[0]));
}

/// The toolbar is built from the same context as the menus, so every list
/// change pays for it. Measured on 50,000 rows: with one row selected it is a
/// few columns and a lookup; with every row selected it is the one pass over
/// the selection that the selection bar already needed.
#[test]
fn list_meta_with_the_full_action_context_is_cheap_on_a_50000_message_folder() {
    let mut state = large_inbox_state();
    let first = id_at(&state, 0);
    state.apply_intent(click(first), &base()).unwrap();

    let started = Instant::now();
    for _ in 0..20 {
        std::hint::black_box(state.list_meta());
    }
    let one_selected = started.elapsed() / 20;

    run(&mut state, "win.mail-select-all");
    let started = Instant::now();
    for _ in 0..20 {
        std::hint::black_box(state.list_meta());
    }
    let all_selected = started.elapsed() / 20;

    println!(
        "list_meta on 50,000 rows: one selected {one_selected:?}, all selected {all_selected:?}"
    );
    // Release builds have to stay well inside a frame; debug builds get slack.
    let (one_budget_us, all_budget_ms) = if cfg!(debug_assertions) {
        (5_000, 400)
    } else {
        (200, 15)
    };
    assert!(one_selected.as_micros() < one_budget_us, "{one_selected:?}");
    assert!(all_selected.as_millis() < all_budget_ms, "{all_selected:?}");
}

#[test]
fn select_all_covers_rows_never_fetched() {
    let mut state = large_inbox_state();
    let unread = state.list.unread();

    run(&mut state, "win.mail-select-all");
    let out = run(&mut state, "win.mail-mark-read");

    assert_eq!(state.list_meta().selection.count, 50_000);
    assert_eq!(state.list.unread(), 0);
    let [UiCommand::SetFlags { ids, .. }] = &out.commands[..] else {
        panic!("expected one SetFlags command");
    };
    assert_eq!(ids.len() as u32, unread);
}

#[test]
fn star_key_stars_the_selection_then_unstars_it() {
    let (_, mut state, _) = inbox_state();
    let target = id_at(&state, 2);
    apply(&mut state, shift_click(target));

    run(&mut state, "win.mail-star");
    assert!(state.selected_rows().iter().all(|e| e.flagged));
    run(&mut state, "win.mail-star");
    assert!(state.selected_rows().iter().all(|e| !e.flagged));
}

#[test]
fn shift_arrows_grow_and_shrink_the_selection() {
    let (_, mut state, _) = inbox_state();
    run(&mut state, "win.mail-extend-next");
    run(&mut state, "win.mail-extend-next");
    assert_eq!(selected(&state), ids_of_rows(&state, &[0, 1, 2]));

    run(&mut state, "win.mail-extend-previous");

    assert_eq!(selected(&state), ids_of_rows(&state, &[0, 1]));
}

#[test]
fn arrow_key_leaves_a_multi_selection_from_the_cursor_row() {
    let (_, mut state, _) = inbox_state();
    let target = id_at(&state, 3);
    apply(&mut state, ctrl_click(target));

    let out = run(&mut state, "win.mail-next-message");

    let below = id_at(&state, 4);
    assert_eq!(selected(&state), vec![below]);
    assert!(sent(&out, UiCommand::OpenMessage(below)));
}

#[test]
fn escape_goes_back_to_the_cursor_row() {
    let (_, mut state, _) = inbox_state();
    let third = id_at(&state, 2);
    apply(&mut state, ctrl_click(third));

    run(&mut state, "win.mail-collapse-selection");

    assert_eq!(selected(&state), vec![third]);
    assert_eq!(state.open_id(), Some(third));
}

#[test]
fn escape_empties_a_selection_the_cursor_row_is_not_part_of() {
    let (_, mut state, _) = inbox_state();
    let (second, third) = (id_at(&state, 1), id_at(&state, 2));
    apply(&mut state, shift_click(third));
    apply(&mut state, ctrl_click(second));

    run(&mut state, "win.mail-collapse-selection");

    assert!(selected(&state).is_empty());
    assert_eq!(state.open_id(), None);
}

#[test]
fn list_refresh_keeps_a_multi_selection() {
    let (fixture, mut state, inbox) = inbox_state();
    let target = id_at(&state, 2);
    apply(&mut state, ctrl_click(target));
    // The cursor row is one that is not selected: the open row was clicked off.
    let target = id_at(&state, 1);
    apply(&mut state, ctrl_click(target));
    let target = id_at(&state, 1);
    apply(&mut state, ctrl_click(target));
    let before = selected(&state);

    let out = state.apply_event(
        SyncEvent::EnvelopesReplaced {
            envelopes: folder_list(&fixture, inbox),
            kind: EnvelopeListKind::Folder(inbox),
        },
        &base(),
    );

    assert_eq!(selected(&state), before);
    assert!(!opens_or_marks_anything(&out));
    assert_eq!(state.open_id(), None);
}

#[test]
fn removed_rows_leave_the_selection_and_the_last_one_opens() {
    let (_, mut state, _) = inbox_state();
    let (first, second, third) = (id_at(&state, 0), id_at(&state, 1), id_at(&state, 2));
    apply(&mut state, shift_click(third));

    state.apply_event(SyncEvent::EnvelopeRemoved { id: third }, &base());
    assert_eq!(selected(&state), vec![first, second]);
    assert_eq!(state.open_id(), None);

    let out = state.apply_event(SyncEvent::EnvelopeRemoved { id: first }, &base());
    assert_eq!(selected(&state), vec![second]);
    assert!(sent(&out, UiCommand::OpenMessage(second)));
}

#[test]
fn another_view_starts_with_nothing_selected() {
    let (_, mut state, _) = inbox_state();
    let target = id_at(&state, 2);
    apply(&mut state, shift_click(target));

    apply(
        &mut state,
        Intent::SelectView {
            view: ViewKey::Everything,
        },
    );

    assert_eq!(state.list_meta().selection.count, 0);
}

#[test]
fn engine_echo_of_a_change_made_here_patches_nothing() {
    let (_, mut state, _) = inbox_state();
    run(&mut state, "win.mail-star");
    let starred = state.list.get(0).unwrap().clone();

    let out = state.apply_event(SyncEvent::EnvelopeUpdated(starred), &base());

    assert!(out.patches.is_empty());
}

#[test]
fn refuses_unlisted_messages_and_unknown_actions() {
    let (_, mut state, _) = inbox_state();
    let gone = MessageId(999_999);
    let refused = |state: &mut AppState, intent| state.apply_intent(intent, &base()).unwrap_err();

    assert_eq!(
        refused(&mut state, ctrl_click(gone)),
        IntentError::UnknownMessage
    );
    assert_eq!(
        refused(
            &mut state,
            Intent::SetSeen {
                target: Target::Message { id: gone },
                seen: true
            }
        ),
        IntentError::UnknownMessage
    );
    assert_eq!(
        refused(&mut state, Intent::RunAction { id: "nope".into() }),
        IntentError::UnknownAction
    );
    assert_eq!(state.list_meta().selection.count, 1);
}

#[test]
fn action_that_does_not_apply_does_nothing() {
    let (_, mut state, _) = inbox_state();
    let out = run(&mut state, "win.mail-collapse-selection");
    assert!(out.commands.is_empty() && out.patches.is_empty());
}

#[test]
fn removal_elsewhere_leaves_a_cleared_selection_cleared() {
    let (_, mut state, _) = inbox_state();
    let (first, third) = (id_at(&state, 0), id_at(&state, 2));
    apply(&mut state, ctrl_click(first));

    let out = state.apply_event(SyncEvent::EnvelopeRemoved { id: third }, &base());

    assert!(selected(&state).is_empty());
    assert_eq!(state.open_id(), None);
    assert!(!opens_or_marks_anything(&out));
}

#[test]
fn bar_appears_with_the_second_row_and_goes_with_it() {
    let (_, mut state, _) = inbox_state();
    assert_eq!(state.list_meta().selection.bar, None);

    let third = id_at(&state, 2);
    apply(&mut state, ctrl_click(third));
    let bar = state.list_meta().selection.bar.expect("two rows selected");
    assert_eq!(bar.label, "2 selected");

    apply(&mut state, ctrl_click(third));
    assert_eq!(state.list_meta().selection.bar, None);
}

#[test]
fn bar_toggles_follow_the_selected_rows() {
    let (_, mut state, _) = inbox_state();
    let third = id_at(&state, 2);
    apply(&mut state, shift_click(third));
    run(&mut state, "win.mail-mark-read");
    run(&mut state, "win.mail-star");

    let bar = state.list_meta().selection.bar.unwrap();
    assert_eq!(bar.read.state, ToggleState::On);
    assert_eq!(bar.read.button.action, "win.mail-mark-unread");
    assert_eq!(bar.star.state, ToggleState::On);
    assert_eq!(bar.star.button.action, "win.mail-unstar");

    // One row goes back to unread: the read button is half pressed.
    let first = id_at(&state, 0);
    apply(
        &mut state,
        Intent::SetSeen {
            target: Target::Message { id: first },
            seen: false,
        },
    );
    let bar = state.list_meta().selection.bar.unwrap();
    assert_eq!(bar.read.state, ToggleState::Mixed);
    assert_eq!(bar.read.button.action, "win.mail-mark-read");
}

#[test]
fn bar_select_all_is_used_up_once_everything_is_selected() {
    let (_, mut state, _) = inbox_state();
    let third = id_at(&state, 2);
    apply(&mut state, ctrl_click(third));
    let before = state.list_meta().selection.bar.unwrap();
    assert!(before.select_all.enabled);

    run(&mut state, &before.select_all.action);

    let after = state.list_meta().selection.bar.unwrap();
    assert_eq!(after.label, format!("{} selected", state.list.len()));
    assert!(!after.select_all.enabled);
}

#[test]
fn bar_counts_rows_never_fetched() {
    let mut state = large_inbox_state();
    run(&mut state, "win.mail-select-all");

    let bar = state.list_meta().selection.bar.unwrap();
    assert_eq!(bar.label, "50,000 selected");
}
