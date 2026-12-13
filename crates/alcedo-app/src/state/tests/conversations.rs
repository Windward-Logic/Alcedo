//! Conversation mode, with GNOME's rules for a grouped list: what a collapsed
//! row shows and acts on, expanding, and which of the engine's lists count.
//! The demo data holds one conversation of three ("Team lunch on Friday?").

use alcedo_core::{Envelope, group_envelopes};

use super::session::Session;
use super::*;
use crate::contract::RowDto;
use crate::mock::CONVERSATION_SUBJECT;

/// The conversation's folder, and its messages oldest first.
fn lunch(fixture: &MockFixture) -> (FolderId, [MessageId; 3]) {
    // Other demo mails share the subject; the thread with the replies is it.
    let reply = format!("Re: {CONVERSATION_SUBJECT}");
    let thread = fixture
        .envelopes
        .iter()
        .find(|envelope| envelope.subject == reply)
        .expect("a demo reply")
        .thread_id;
    let mut members: Vec<&Envelope> = fixture
        .envelopes
        .iter()
        .filter(|envelope| envelope.thread_id == thread)
        .collect();
    members.sort_by_key(|envelope| envelope.date);
    let [first, second, third] = members[..] else {
        panic!("the demo conversation has three messages");
    };
    (first.folder_id, [first.id, second.id, third.id])
}

/// The folder holding the conversation, grouped, its first row open.
fn grouped() -> (Session, [MessageId; 3]) {
    let fixture = MockFixture::standard(base());
    let (folder, members) = lunch(&fixture);
    let mut session = Session::new(fixture, ViewKey::Folder { id: folder });
    session.apply(Intent::SetConversationMode { enabled: true });
    session.answer();
    (session, members)
}

fn rows(session: &Session) -> Vec<RowDto> {
    let view = session.state.view;
    session.state.list_window(view, 0, 100, &base()).rows
}

fn row_of(session: &Session, id: MessageId) -> RowDto {
    rows(session)
        .into_iter()
        .find(|row| row.id == id)
        .expect("a row")
}

fn expand(session: &mut Session, id: MessageId) {
    session.apply(Intent::ToggleThread { id });
}

#[test]
fn a_conversation_is_one_row_that_speaks_for_all_its_messages() {
    let (session, [first, second, third]) = grouped();

    let ids = session.ids();
    assert!(ids.contains(&first) && !ids.contains(&second) && !ids.contains(&third));
    let row = row_of(&session, first);
    assert_eq!((row.thread_count, row.indent), (3, 0));
    assert_eq!(row.expanded, Some(false));
    assert!(
        row.sender.contains("Priya") && row.sender.contains("Sam"),
        "{}",
        row.sender
    );
    assert_eq!(row.subject, CONVERSATION_SUBJECT);
}

#[test]
fn the_status_bar_counts_messages_not_rows() {
    let (session, _) = grouped();
    let rows = session.ids().len();

    let status = session.state.snapshot(0, &base()).status;

    assert!(
        status.stats_text.contains(&(rows + 2).to_string()),
        "{} rows, {}",
        rows,
        status.stats_text
    );
}

#[test]
fn expanding_shows_the_replies_indented_under_the_first_message() {
    let (mut session, [first, second, third]) = grouped();

    expand(&mut session, first);

    let ids = session.ids();
    let at = ids.iter().position(|id| *id == first).unwrap();
    assert_eq!(ids[at..at + 3], [first, second, third]);
    assert_eq!(row_of(&session, first).expanded, Some(true));
    let reply = row_of(&session, second);
    assert_eq!((reply.indent, reply.expanded), (1, None));
    assert_eq!(reply.sender, "Priya Shah");

    expand(&mut session, first);
    assert!(!session.ids().contains(&second));
}

#[test]
fn a_reply_folded_away_stays_in_the_reader_and_is_selected_again() {
    let (mut session, [first, second, _]) = grouped();
    expand(&mut session, first);
    session.apply(click(second));

    expand(&mut session, first);

    assert_eq!(session.state.open_id(), Some(second));
    assert!(session.selected().is_empty());
    // It is no longer a row, but its banner in the reader still works.
    session.apply(Intent::LoadRemoteImages { id: second });

    expand(&mut session, first);
    assert_eq!(session.selected(), [second]);
}

/// A screen that has not caught up must not act on a reply that is no longer a
/// row, or on a message that is not listed at all.
#[test]
fn a_folded_reply_refuses_every_row_action() {
    let (mut session, [first, second, _]) = grouped();
    session.apply(click(first));
    let folder = session.state.list.find(first).unwrap().folder_id;

    for intent in [
        Intent::ToggleThread { id: second },
        Intent::ToggleThread { id: MessageId(0) },
        Intent::OpenRowMenu { id: second },
        Intent::SetFlagged {
            target: Target::Message { id: second },
            flagged: true,
        },
        Intent::SetSeen {
            target: Target::Message { id: second },
            seen: false,
        },
        Intent::DropOnFolder {
            folder,
            id: second,
            copy: false,
        },
    ] {
        let refused = session.state.apply_intent(intent.clone(), &base());
        assert_eq!(
            refused.err(),
            Some(IntentError::UnknownMessage),
            "{intent:?}"
        );
    }
    assert_eq!(session.selected(), [first]);
}

#[test]
fn a_reply_marked_unread_counts_on_the_first_row() {
    let (mut session, [first, second, third]) = grouped();
    session.apply(click(first));
    expand(&mut session, first);

    for id in [second, third] {
        session.apply(Intent::SetSeen {
            target: Target::Message { id },
            seen: false,
        });
    }
    expand(&mut session, first);

    let row = row_of(&session, first);
    assert!(!row.seen);
    assert_eq!(row.unread_count, 2);
    assert_eq!(row.unread_label.as_deref(), Some("2 unread"));
}

/// The first row shows a star when a reply is starred; clicking it must clear
/// it, not unstar the first message alone (which changes nothing).
#[test]
fn unstarring_a_conversation_row_unstars_its_starred_replies() {
    let (mut session, [first, second, third]) = grouped();
    expand(&mut session, first);
    session.apply(Intent::SetFlagged {
        target: Target::Message { id: second },
        flagged: true,
    });
    expand(&mut session, first);
    assert!(row_of(&session, first).flagged);
    let starred: Vec<MessageId> = [first, second, third]
        .into_iter()
        .filter(|id| session.state.list.find(*id).unwrap().flagged)
        .collect();
    assert!(starred.contains(&second));

    let out = session.apply(Intent::SetFlagged {
        target: Target::Message { id: first },
        flagged: false,
    });

    assert!(sent_exactly(
        &out,
        vec![UiCommand::SetFlags {
            ids: starred,
            seen: None,
            flagged: Some(false),
        }]
    ));
    for id in [first, second, third] {
        assert!(!session.state.list.find(id).unwrap().flagged);
    }
    assert!(!row_of(&session, first).flagged);
}

/// As in Gmail, the first row stands for the whole conversation. The demo's
/// first message is starred already, so only the other two change.
#[test]
fn starring_a_conversation_row_stars_every_message_of_it() {
    let (mut session, [first, second, third]) = grouped();
    assert!(session.state.list.find(first).unwrap().flagged);

    let out = session.apply(Intent::SetFlagged {
        target: Target::Message { id: first },
        flagged: true,
    });

    assert!(sent_exactly(
        &out,
        vec![UiCommand::SetFlags {
            ids: vec![second, third],
            seen: None,
            flagged: Some(true),
        }]
    ));
    for id in [first, second, third] {
        assert!(session.state.list.find(id).unwrap().flagged);
    }
}

#[test]
fn marking_the_folder_read_marks_the_folded_replies() {
    let (mut session, [first, second, _]) = grouped();
    expand(&mut session, first);
    session.apply(Intent::SetSeen {
        target: Target::Message { id: second },
        seen: false,
    });
    expand(&mut session, first);
    let view = session.state.view;

    session.apply(Intent::MarkViewRead { view });

    assert!(session.state.list.find(second).unwrap().seen);
    assert!(row_of(&session, first).seen);
}

/// As in GNOME, a collapsed row selects its first message only.
#[test]
fn deleting_a_collapsed_row_takes_its_first_message_and_keeps_the_replies() {
    let (mut session, [first, second, third]) = grouped();
    session.apply(click(first));

    let out = session.apply(Intent::Delete);

    assert!(sent(&out, UiCommand::DeleteMessages { ids: vec![first] }));
    assert!(session.state.list.find(first).is_none());
    assert_eq!(row_of(&session, second).thread_count, 2);
    session.answer();
    assert!(session.state.list.find(first).is_none());
    assert!(session.state.list.find(third).is_some());

    session.apply(Intent::Undo);
    session.answer();
    assert_eq!(row_of(&session, first).thread_count, 3);
}

/// GNOME's `pending_delete_conversation_drops_only_held_member`: a grouped
/// list from before the engine did the delete must not bring the message back.
#[test]
fn a_pending_delete_drops_only_the_held_message_from_a_stale_grouped_list() {
    let (mut session, [first, second, third]) = grouped();
    session.apply(click(first));
    session.apply(Intent::Delete);
    let ViewKey::Folder { id: folder } = session.state.view else {
        panic!("a folder");
    };
    let stale = folder_list(&MockFixture::standard(base()), folder);

    session.state.apply_event(
        SyncEvent::ConversationsReplaced {
            conversations: group_envelopes(&stale),
            kind: EnvelopeListKind::Folder(folder),
        },
        &base(),
    );

    assert!(session.state.list.find(first).is_none());
    assert!(session.state.list.find(second).is_some());
    assert!(session.state.list.find(third).is_some());
}

#[test]
fn an_expanded_reply_can_be_moved_by_itself() {
    let (mut session, [first, second, third]) = grouped();
    expand(&mut session, first);
    session.apply(click(second));

    session.apply(Intent::MarkJunk { junk: true });
    session.answer();

    assert!(session.state.list.find(second).is_none());
    assert_eq!(row_of(&session, first).thread_count, 2);
    assert!(session.state.list.find(third).is_some());
}

#[test]
fn a_folded_reply_is_still_found_in_its_folder() {
    let (session, [first, second, _]) = grouped();
    let folder = session.state.list.find(first).unwrap().folder_id;

    assert_eq!(session.state.list.find(second).unwrap().folder_id, folder);
}

#[test]
fn select_all_selects_rows_and_no_folded_reply() {
    let (mut session, _) = grouped();

    session.apply(Intent::SelectAll);

    assert_eq!(session.selected(), session.ids());
}

#[test]
fn changing_the_mode_is_saved_and_asks_for_the_list_that_way() {
    let (mut session, [_, second, _]) = grouped();

    let out = session.apply(Intent::SetConversationMode { enabled: false });

    assert!(session.ids().contains(&second));
    assert!(out.effects.iter().any(|effect| matches!(
        effect,
        Effect::SaveSettings { settings } if settings.message_list_mode == crate::contract::MessageListMode::Flat
    )));
    assert!(out.commands.iter().any(|command| matches!(
        command,
        UiCommand::SelectFolder {
            mode: MessageListMode::Flat,
            sync: false,
            ..
        }
    )));
}

#[test]
fn each_mode_takes_only_its_own_kind_of_list() {
    let (mut session, [_, second, _]) = grouped();
    let ViewKey::Folder { id: folder } = session.state.view else {
        panic!("a folder");
    };
    let kind = EnvelopeListKind::Folder(folder);
    let before = session.ids();

    session.state.apply_event(
        SyncEvent::EnvelopesReplaced {
            envelopes: Vec::new(),
            kind,
        },
        &base(),
    );
    assert_eq!(session.ids(), before);

    session.apply(Intent::SetConversationMode { enabled: false });
    session.answer();
    session.state.apply_event(
        SyncEvent::ConversationsReplaced {
            conversations: Vec::new(),
            kind,
        },
        &base(),
    );
    assert!(session.ids().contains(&second));
}

#[test]
fn a_synced_folder_waits_for_the_grouped_list() {
    let (mut session, _) = grouped();
    let ViewKey::Folder { id: folder } = session.state.view else {
        panic!("a folder");
    };
    let before = session.ids();

    let out = session.state.apply_event(
        SyncEvent::EnvelopesAppended {
            folder,
            envelopes: Vec::new(),
        },
        &base(),
    );

    assert_eq!(session.ids(), before);
    assert!(out.commands.is_empty());
}

#[test]
fn new_mail_in_everything_asks_for_the_grouped_list_again() {
    let fixture = MockFixture::standard(base());
    let inbox = inbox_of(&fixture, 0).id;
    let mut session = Session::new(fixture, ViewKey::Everything);
    session.apply(Intent::SetConversationMode { enabled: true });
    session.answer();

    let out = session.state.apply_event(
        SyncEvent::EnvelopesAppended {
            folder: inbox,
            envelopes: Vec::new(),
        },
        &base(),
    );

    assert!(sent(
        &out,
        UiCommand::SelectUnifiedInbox {
            mode: MessageListMode::Conversation
        }
    ));
}

#[test]
fn deleting_a_single_message_takes_just_its_row() {
    let (mut session, [first, _, _]) = grouped();
    let before = session.ids();
    let single = *before.iter().find(|id| **id != first).expect("another row");
    session.apply(click(single));

    session.apply(Intent::Delete);

    let expected: Vec<MessageId> = before.into_iter().filter(|id| *id != single).collect();
    assert_eq!(session.ids(), expected);
    assert_eq!(row_of(&session, first).thread_count, 3);
}

/// The conversation of three, collapsed, with its first message read and both
/// replies unread. The row shows unread for the whole conversation.
fn collapsed_with_unread_replies() -> (Session, [MessageId; 3]) {
    let (mut session, members @ [first, second, third]) = grouped();
    session.apply(click(first));
    expand(&mut session, first);
    for id in [second, third] {
        session.apply(Intent::SetSeen {
            target: Target::Message { id },
            seen: false,
        });
    }
    expand(&mut session, first);
    assert!(session.state.list.find(first).unwrap().seen);
    assert!(!row_of(&session, first).seen, "the row shows unread");
    (session, members)
}

/// Phase 2 review finding 7, owner's decision: the unread dot on a collapsed
/// conversation speaks for the whole conversation, as the star does. Before,
/// it marked the first message, which was read already, and nothing changed.
#[test]
fn the_unread_dot_on_a_collapsed_conversation_reads_every_unread_message() {
    let (mut session, [first, second, third]) = collapsed_with_unread_replies();

    let out = session.apply(Intent::SetSeen {
        target: Target::Message { id: first },
        seen: true,
    });

    assert!(sent_exactly(
        &out,
        vec![UiCommand::SetFlags {
            ids: vec![second, third],
            seen: Some(true),
            flagged: None,
        }]
    ));
    for id in [first, second, third] {
        assert!(session.state.list.find(id).unwrap().seen);
    }
    assert!(row_of(&session, first).seen);
}

/// The same rule in the other direction, as for the star.
#[test]
fn the_unread_dot_on_a_read_conversation_marks_every_message_unread() {
    let (mut session, [first, second, third]) = grouped();
    for id in [first, second, third] {
        session.state.list.edit(id, |envelope| envelope.seen = true);
    }
    session.state.list.touch();

    let out = session.apply(Intent::SetSeen {
        target: Target::Message { id: first },
        seen: false,
    });

    assert!(sent_exactly(
        &out,
        vec![UiCommand::SetFlags {
            ids: vec![first, second, third],
            seen: Some(false),
            flagged: None,
        }]
    ));
}

#[test]
fn the_unread_dot_on_a_reply_changes_that_reply_only() {
    let (mut session, [first, second, _]) = collapsed_with_unread_replies();
    expand(&mut session, first);

    let out = session.apply(Intent::SetSeen {
        target: Target::Message { id: second },
        seen: true,
    });

    assert!(sent_exactly(
        &out,
        vec![UiCommand::SetFlag {
            id: second,
            seen: Some(true),
            flagged: None,
        }]
    ));
}

/// "Mark as Read" in the menus and the selection bar, with the collapsed
/// conversation row selected: it must be on, and it reads every unread
/// message of it. Before, the selected row (the read first message) said
/// there was nothing unread.
#[test]
fn mark_as_read_on_a_collapsed_conversation_reads_the_whole_conversation() {
    let (mut session, [first, second, third]) = collapsed_with_unread_replies();
    session.apply(click(first));

    let out = run(&mut session.state, "win.mail-mark-read");

    assert!(sent_exactly(
        &out,
        vec![UiCommand::SetFlags {
            ids: vec![second, third],
            seen: Some(true),
            flagged: None,
        }]
    ));
    assert!(!super::super::selecting::action_context(&session.state).any_unseen);
}
/// Menu Star and the `S` key, owner's decision: on a collapsed conversation
/// row they act on the whole conversation, as a click on its star does. The
/// demo's first message is starred already, so the row reads "starred" and
/// the old rule would unstar that one message.
#[test]
fn the_star_key_on_a_collapsed_conversation_stars_every_message_of_it() {
    let (mut session, [first, second, third]) = grouped();
    session.apply(click(first));
    assert!(session.state.list.find(first).unwrap().flagged);

    let out = run(&mut session.state, "win.mail-star");

    assert!(sent_exactly(
        &out,
        vec![UiCommand::SetFlags {
            ids: vec![second, third],
            seen: None,
            flagged: Some(true),
        }]
    ));
    for id in [first, second, third] {
        assert!(session.state.list.find(id).unwrap().flagged);
    }

    // Everything starred: the same key takes every star away.
    let out = run(&mut session.state, "win.mail-star");

    assert!(sent_exactly(
        &out,
        vec![UiCommand::SetFlags {
            ids: vec![first, second, third],
            seen: None,
            flagged: Some(false),
        }]
    ));
}

#[test]
fn the_star_key_on_one_reply_of_an_expanded_conversation_stars_that_reply_only() {
    let (mut session, [first, second, _]) = grouped();
    expand(&mut session, first);
    session.apply(click(second));

    let out = run(&mut session.state, "win.mail-star");

    assert!(sent_exactly(
        &out,
        vec![UiCommand::SetFlags {
            ids: vec![second],
            seen: None,
            flagged: Some(true),
        }]
    ));
}

#[test]
fn the_star_menu_item_on_a_collapsed_conversation_follows_the_whole_conversation() {
    let (mut session, [first, ..]) = grouped();
    session.apply(click(first));

    let context = super::super::selecting::action_context(&session.state);

    // The first message is starred, the replies are not: Star is on.
    assert!(context.any_unstarred && context.any_starred);
}
