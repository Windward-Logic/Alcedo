//! Search: where it looks, what the results do to the list, the selection and
//! the columns, and the way back. The behaviour is GNOME's (`mail/search.rs`).

use alcedo_core::{Envelope, group_envelopes};

use super::session::{Session, special_folder};
use super::*;
use crate::contract::{ColumnChange, FilterChange, SearchDto, SearchFilter, SearchScope};

fn search_intent(query: &str, scope: SearchScope, filter: Option<FilterChange>) -> Intent {
    Intent::Search {
        query: query.into(),
        scope,
        filter,
    }
}

/// Type `query` and let the engine answer.
fn search(session: &mut Session, query: &str) -> Outcome {
    let out = session.apply(search_intent(query, SearchScope::Current, None));
    session.answer();
    out
}

fn dto(session: &Session) -> SearchDto {
    session.state.list_meta().search.expect("a search")
}

/// What a command asks the engine to search.
fn asked(out: &Outcome) -> (String, Option<Vec<FolderId>>) {
    out.commands
        .iter()
        .find_map(|command| match command {
            UiCommand::Search {
                query, folder_ids, ..
            } => Some((query.clone(), folder_ids.clone())),
            _ => None,
        })
        .expect("a search command")
}

fn senders(session: &Session) -> Vec<String> {
    session
        .state
        .list
        .messages()
        .map(|envelope| envelope.from[0].email.clone())
        .collect()
}

fn column_ids(session: &Session) -> Vec<String> {
    session
        .state
        .column_dtos()
        .into_iter()
        .map(|column| column.id)
        .collect()
}

/// The messages these outcomes asked the engine to mark read.
fn marked_read<'a>(outcomes: impl IntoIterator<Item = &'a Outcome>) -> Vec<MessageId> {
    outcomes
        .into_iter()
        .flat_map(|out| &out.commands)
        .filter_map(|command| match command {
            UiCommand::SetFlag {
                id,
                seen: Some(true),
                ..
            } => Some(*id),
            _ => None,
        })
        .collect()
}

/// Type `query`, let the engine answer, and say what that marked read.
fn marked_by_search(session: &mut Session, query: &str) -> Vec<MessageId> {
    let typed = session.apply(search_intent(query, SearchScope::Current, None));
    let answered = session.answer();
    marked_read(answered.iter().chain([&typed]))
}

fn seen(session: &Session, id: MessageId) -> bool {
    session.state.list.find(id).expect("listed").seen
}

/// The row search opened by itself.
fn opened(session: &Session) -> MessageId {
    session.state.reader.as_ref().expect("an open message").id
}

/// The demo data on "Everything".
fn everything() -> Session {
    Session::new(MockFixture::standard(base()), ViewKey::Everything)
}

#[test]
fn a_search_from_a_folder_looks_in_that_folder() {
    let mut session = Session::inbox();
    let ViewKey::Folder { id: inbox } = session.state.view else {
        panic!("the inbox");
    };

    let out = search(&mut session, "  from:sam  ");

    assert_eq!(asked(&out), ("from:sam".into(), Some(vec![inbox])));
    assert_eq!(session.state.view, ViewKey::Search);
    assert!(!session.ids().is_empty());
    assert!(senders(&session).iter().all(|s| s == "sam@client.org"));
    assert!(
        session
            .state
            .list
            .messages()
            .all(|envelope| envelope.folder_id == inbox)
    );
}

#[test]
fn a_search_from_everything_looks_in_every_inbox() {
    let mut session = everything();

    let out = search(&mut session, "from:sam");

    let mut folders = asked(&out).1.expect("scoped");
    folders.sort_by_key(|id| id.0);
    let fixture = MockFixture::standard(base());
    let mut inboxes: Vec<FolderId> = (0..3).map(|i| inbox_of(&fixture, i).id).collect();
    inboxes.sort_by_key(|id| id.0);
    assert_eq!(folders, inboxes);
}

#[test]
fn all_mail_and_a_folder_operator_drop_the_folder_scope() {
    let mut session = Session::inbox();

    let all = session.apply(search_intent("from:sam", SearchScope::All, None));
    assert_eq!(asked(&all).1, None);
    assert_eq!(dto(&session).scope, SearchScope::All);

    let named = search(&mut session, "from:sam in:trash");
    assert_eq!(asked(&named).1, None);
    assert!(dto(&session).folder_in_query);
}

#[test]
fn results_keep_the_open_mail_selected_when_it_is_among_them() {
    let mut session = everything();
    let open = session.selected()[0];
    let subject = session
        .state
        .list
        .find(open)
        .expect("listed")
        .display_subject();

    search(&mut session, &format!("subject:\"{subject}\""));

    assert_eq!(session.selected(), vec![open]);
    assert!(session.state.reader.is_some());
}

#[test]
fn results_without_the_open_mail_open_the_first_result() {
    let mut session = everything();
    let open = session.selected()[0];

    search(&mut session, "from:sam");

    let first = session.ids()[0];
    assert!(!session.ids().contains(&open));
    assert_eq!(session.selected(), vec![first]);
    assert_eq!(session.state.reader.as_ref().map(|r| r.id), Some(first));
}

#[test]
fn an_unread_search_shows_its_first_result_without_marking_it_read() {
    let mut session = everything();

    let marked = marked_by_search(&mut session, "is:unread");

    let first = session.row(0);
    assert_eq!(session.selected(), vec![first]);
    assert_eq!(opened(&session), first);
    assert_eq!(marked, vec![]);
    assert!(!seen(&session, first));
}

#[test]
fn typing_again_does_not_mark_the_next_first_result_read() {
    let mut session = everything();
    search(&mut session, "is:unread");
    let first = session.row(0);
    let sender = |id| {
        session.state.list.find(id).expect("listed").from[0]
            .email
            .clone()
    };
    let other = session
        .ids()
        .into_iter()
        .map(sender)
        .find(|email| *email != sender(first))
        .expect("unread mail from a second sender");

    let marked = marked_by_search(&mut session, &format!("is:unread from:{other}"));

    let next = opened(&session);
    assert_ne!(next, first);
    assert_eq!(marked, vec![]);
    assert!(!seen(&session, next));
    search(&mut session, "is:unread");
    assert!(session.ids().contains(&first), "the first stayed unread");
    assert!(session.ids().contains(&next), "the second stayed unread");
}

#[test]
fn clicking_the_result_search_opened_marks_it_read() {
    let mut session = everything();
    search(&mut session, "is:unread");
    let first = session.row(0);

    let out = session.apply(click(first));

    assert_eq!(marked_read([&out]), vec![first]);
    assert!(seen(&session, first));
    assert!(
        out.patches
            .iter()
            .any(|patch| matches!(patch, PatchKind::Reader { reader: Some(_) }))
    );
    let again = session.apply(click(first));
    assert_eq!(marked_read([&again]), vec![]);
}

#[test]
fn arrow_keys_mark_the_row_moved_to_and_leave_the_one_search_opened() {
    let mut session = everything();
    search(&mut session, "is:unread");
    let (first, second) = (session.row(0), session.row(1));

    let out = session.apply(Intent::RunAction {
        id: "win.mail-next-message".into(),
    });

    assert_eq!(marked_read([&out]), vec![second]);
    assert!(seen(&session, second));
    assert!(!seen(&session, first));
}

#[test]
fn an_empty_query_goes_back_to_the_view_searched_from() {
    let mut session = Session::inbox();
    let inbox = session.state.view;
    let before = session.ids();
    search(&mut session, "from:sam");
    search(&mut session, "from:priya");

    search(&mut session, "   ");

    assert_eq!(session.state.view, inbox);
    assert_eq!(session.ids(), before);
    assert_eq!(session.state.list_meta().search, None);
}

#[test]
fn an_empty_query_outside_a_search_changes_nothing() {
    let mut session = Session::inbox();

    let out = search(&mut session, "");

    assert!(out.commands.is_empty() && out.patches.is_empty());
}

#[test]
fn choosing_a_folder_leaves_the_search_and_drops_late_results() {
    let mut session = Session::inbox();
    let inbox = session.state.view;
    session.apply(search_intent("from:sam", SearchScope::Current, None));
    let search_commands = std::mem::take(&mut session.unsent);

    session.apply(Intent::SelectView { view: inbox });
    session.answer();
    let before = session.ids();
    session.unsent = search_commands;
    session.answer();

    assert_eq!(session.state.view, inbox);
    assert_eq!(session.ids(), before);
    assert_eq!(session.state.list_meta().search, None);
}

#[test]
fn filters_write_and_remove_their_operator() {
    let mut session = everything();
    search(&mut session, "from:sam");
    let revision = dto(&session).text_revision;
    let change = |on| {
        Some(FilterChange {
            filter: SearchFilter::Unread,
            on,
        })
    };

    session.apply(search_intent(
        "from:sam",
        SearchScope::Current,
        change(true),
    ));
    session.answer();
    let down = dto(&session);
    assert_eq!(down.query, "from:sam is:unread");
    assert!(down.unread && !down.starred && !down.attachment);
    assert!(down.text_revision > revision);
    // The first result is opened, but nobody picked it, so it stays unread.
    assert_eq!(opened(&session), session.row(0));
    assert!(session.state.list.messages().all(|e| !e.seen));

    session.apply(search_intent(
        &down.query,
        SearchScope::Current,
        change(false),
    ));
    session.answer();
    assert_eq!(dto(&session).query, "from:sam");
    assert!(!dto(&session).unread);
}

#[test]
fn typing_does_not_ask_the_field_to_take_the_query_back() {
    let mut session = everything();
    search(&mut session, "is:unread");
    let first = dto(&session);

    search(&mut session, "is:unread fro");

    assert!(first.unread);
    assert_eq!(dto(&session).text_revision, first.text_revision);
}

#[test]
fn folder_and_account_show_while_searching_without_being_saved() {
    let mut session = Session::inbox();
    let saved = session.state.settings.column_visible.clone();
    assert!(!column_ids(&session).iter().any(|id| id == "folder"));

    search(&mut session, "from:sam");

    for id in ["folder", "account", "account-chip"] {
        assert!(column_ids(&session).iter().any(|c| c == id), "{id}");
    }
    assert_eq!(session.state.settings.column_visible, saved);
}

#[test]
fn hiding_a_column_while_searching_does_not_save_the_forced_ones() {
    let mut session = Session::inbox();
    search(&mut session, "from:sam");

    session.apply(Intent::SetColumns {
        change: ColumnChange::Show {
            column: "size".into(),
            visible: false,
        },
    });

    let row = session
        .state
        .settings
        .column_visible
        .iter()
        .find(|row| row.starts_with("search\u{1f}"))
        .expect("the search's own columns");
    assert!(!row.contains("folder") && !row.contains("account"), "{row}");
    assert!(!column_ids(&session).iter().any(|id| id == "size"));
}

#[test]
fn grouped_search_lists_conversations_of_the_matches() {
    let mut session = everything();
    session.apply(Intent::SetConversationMode { enabled: true });
    session.answer();

    search(&mut session, "from:priya");

    let found: Vec<Envelope> = session.state.list.messages().cloned().collect();
    assert!(!found.is_empty());
    assert!(found.iter().all(|e| e.from[0].email == "priya@company.io"));
    assert_eq!(session.ids().len(), group_envelopes(&found).len());

    search(&mut session, "lunch");
    let rows = session
        .state
        .list_window(ViewKey::Search, 0, 100, &base())
        .rows;
    assert!(
        rows.iter().any(|row| row.thread_count == 3),
        "the demo conversation is one row"
    );
    assert!(session.state.list.message_count() > rows.len());
}

#[test]
fn switching_the_list_mode_searches_again() {
    let mut session = everything();
    search(&mut session, "lunch");

    let out = session.apply(Intent::SetConversationMode { enabled: true });

    assert_eq!(asked(&out).0, "lunch");
}

#[test]
fn a_result_can_be_deleted_and_brought_back() {
    let mut session = everything();
    search(&mut session, "from:sam");
    let first = session.row(0);
    session.apply(click(first));
    session.answer();
    let count = session.ids().len();

    session.apply(Intent::Delete);
    assert!(!session.ids().contains(&first));
    assert_eq!(session.state.view, ViewKey::Search);

    session.apply(Intent::Undo);
    assert_eq!(session.ids().len(), count);
    assert!(session.ids().contains(&first));
}

#[test]
fn a_folders_new_mail_does_not_change_the_results() {
    let mut session = everything();
    search(&mut session, "from:sam");
    let before = session.ids();
    let fixture = MockFixture::standard(base());
    let inbox = inbox_of(&fixture, 0).id;

    session.state.apply_event(
        SyncEvent::EnvelopesAppended {
            folder: inbox,
            envelopes: folder_list(&fixture, inbox),
        },
        &base(),
    );

    assert_eq!(session.ids(), before);
}

#[test]
fn a_search_that_finds_nothing_empties_the_list() {
    let mut session = everything();

    search(&mut session, "from:nobody@nowhere.invalid");

    assert!(session.ids().is_empty());
    assert!(session.state.reader.is_none());
}

#[test]
fn the_status_bar_says_where_the_results_come_from() {
    let mut session = everything();
    let status = |session: &Session| session.state.snapshot(0, &base()).status.folder_text;

    search(&mut session, "from:sam");
    assert_eq!(status(&session), "Search · Everything");

    session.apply(search_intent("from:sam", SearchScope::All, None));
    assert_eq!(status(&session), "Search · All mail");

    search(&mut session, "in:trash");
    assert_eq!(status(&session), "Search · trash");
}

#[test]
fn a_search_is_not_saved_as_the_folder_to_reopen() {
    let mut session = Session::inbox();
    let saved = session.state.settings.last_folder.clone();

    search(&mut session, "from:sam");

    assert_eq!(session.state.settings.last_folder, saved);
}

#[test]
fn a_search_view_cannot_be_chosen_synced_or_marked_read() {
    let mut session = Session::inbox();
    search(&mut session, "from:sam");

    for intent in [
        Intent::SelectView {
            view: ViewKey::Search,
        },
        Intent::SyncView {
            view: ViewKey::Search,
        },
        Intent::MarkViewRead {
            view: ViewKey::Search,
        },
    ] {
        assert_eq!(
            session.state.apply_intent(intent, &base()).unwrap_err(),
            IntentError::FolderNotAllowed
        );
    }
}

#[test]
fn an_overlong_query_is_refused() {
    let mut session = Session::inbox();

    let refused = session.state.apply_intent(
        search_intent(&"a".repeat(1001), SearchScope::Current, None),
        &base(),
    );

    assert_eq!(refused.unwrap_err(), IntentError::QueryTooLong);
}

#[test]
fn search_this_folder_opens_it_and_asks_for_the_field() {
    let mut session = everything();
    let fixture = MockFixture::standard(base());
    let trash = special_folder(&fixture, 0, SpecialUse::Trash);

    let out = session.apply(Intent::FocusSearch {
        view: Some(ViewKey::Folder { id: trash }),
    });

    assert_eq!(session.state.view, ViewKey::Folder { id: trash });
    assert!(matches!(
        out.patches.last(),
        Some(PatchKind::FocusSearch { select_all: true })
    ));
}

#[test]
fn the_view_searched_from_may_be_gone_on_the_way_back() {
    let mut session = Session::inbox();
    let ViewKey::Folder { id: inbox } = session.state.view else {
        panic!("the inbox");
    };
    search(&mut session, "from:sam");
    for folders in session.state.folders.values_mut() {
        folders.retain(|folder| folder.id != inbox);
    }

    search(&mut session, "");

    assert_eq!(session.state.view, ViewKey::Everything);
}

#[test]
fn escape_in_the_list_leaves_the_search() {
    let mut session = Session::inbox();
    let inbox = session.state.view;
    search(&mut session, "from:sam");

    run(&mut session.state, "win.mail-collapse-selection");

    assert_eq!(session.state.view, inbox);
    assert_eq!(session.state.list_meta().search, None);
}

/// Hand the state the demo address book, as the engine does at start-up.
fn with_address_book(mut session: Session) -> Session {
    let fixture = MockFixture::standard(base());
    let (contacts, groups) = crate::mock::mock_contacts(base().to_utc());
    session
        .state
        .apply_event(SyncEvent::ContactsChanged { contacts, groups }, &base());
    let folders = fixture.folders.iter().flat_map(|(_, folders)| folders);
    let addresses =
        crate::mock::mock_sent_recipients(&fixture.envelopes, folders, &fixture.accounts);
    session
        .state
        .apply_event(SyncEvent::SentRecipientsChanged { addresses }, &base());
    session
}

fn offered(session: &Session, text: &str, cursor: u32) -> Vec<(String, String, u32)> {
    session
        .state
        .search_suggestions(text, cursor, &base())
        .into_iter()
        .map(|item| {
            let label = item.label.into_iter().map(|part| part.text).collect();
            (label, item.query, item.cursor)
        })
        .collect()
}

#[test]
fn the_field_offers_people_from_the_address_book_and_sent_mail() {
    let session = with_address_book(Session::inbox());

    let carol = offered(&session, "from:car", 8);

    assert_eq!(
        carol,
        [(
            "Carol <carol@example.com>".to_string(),
            "from:carol@example.com ".to_string(),
            23
        )]
    );
    // Bob is only a suggested contact.
    assert!(offered(&session, "from:bob@example", 16).is_empty());
    let written_to = offered(&session, "to:", 3);
    assert!(written_to.len() > 2, "contacts and those written to");
}

#[test]
fn folder_suggestions_name_their_account() {
    let session = everything();

    let folders = offered(&session, "in:tra", 6);

    assert!(!folders.is_empty());
    assert!(folders.iter().all(|(label, _, _)| label.contains('(')));
}

#[test]
fn the_cursor_counts_as_the_dom_does() {
    let session = Session::inbox();
    // The emoji is two UTF-16 units and one character.
    let text = "📎 fr is:read";

    let from = offered(&session, text, 5);

    assert_eq!(
        from,
        [("from:".to_string(), "📎 from: is:read".to_string(), 8)]
    );
}

#[test]
fn an_overlong_field_is_offered_nothing() {
    let session = Session::inbox();
    let text = format!("{} fr", "a".repeat(1000));

    assert!(offered(&session, &text, 1003).is_empty());
}

/// The first row a folder opens by itself after the search is cleared is not
/// one the user picked, so it stays unread (as a search's own result does).
#[test]
fn leaving_a_search_opens_the_first_row_without_marking_it_read() {
    let mut session = everything();
    let first = session.row(0);
    session.apply(Intent::SetSeen {
        target: Target::Message { id: first },
        seen: false,
    });
    search(&mut session, "from:sam");

    let typed = session.apply(search_intent("", SearchScope::Current, None));
    let answered = session.answer();

    assert_eq!(session.state.view, ViewKey::Everything);
    assert_eq!(opened(&session), first);
    assert!(!seen(&session, first));
    assert_eq!(marked_read(answered.iter().chain([&typed])), vec![]);
}

#[test]
fn picking_a_folder_after_a_search_still_marks_its_first_row_read() {
    let mut session = Session::inbox();
    let inbox = session.state.view;
    search(&mut session, "from:sam");
    session.apply(search_intent("", SearchScope::Current, None));
    session.answer();
    let first = session.row(0);
    session.apply(Intent::SetSeen {
        target: Target::Message { id: first },
        seen: false,
    });

    session.apply(Intent::SelectView {
        view: ViewKey::Everything,
    });
    session.answer();
    session.apply(Intent::SelectView { view: inbox });
    session.answer();

    assert!(seen(&session, session.row(0)));
}

#[test]
fn a_mail_brought_back_by_undo_does_not_follow_into_a_search_it_does_not_match() {
    let mut session = Session::inbox();
    search(&mut session, "a");
    let gone = session.row(0);
    session.apply(click(gone));
    session.apply(Intent::Delete);
    session.answer();
    session.apply(Intent::Undo);
    session.answer();
    assert!(session.ids().contains(&gone), "undo brought it back");

    search(&mut session, "nothing-matches-this");

    assert!(session.ids().is_empty(), "{:?}", session.ids());
}

#[test]
fn a_search_typed_before_undo_is_done_keeps_the_mail_coming_back() {
    let mut session = Session::inbox();
    search(&mut session, "a");
    let back = session.row(0);
    session.apply(click(back));
    session.apply(Intent::Delete);
    session.answer();
    session.apply(Intent::Undo);
    // Typed before the engine has moved the mail out of Trash: the store
    // still has it there, so the engine's answer leaves it out.
    session.apply(search_intent("a", SearchScope::Current, None));
    session.unsent.clear();
    let results: Vec<Envelope> = session
        .state
        .list
        .messages()
        .filter(|envelope| envelope.id != back)
        .cloned()
        .collect();
    session.state.apply_event(
        SyncEvent::EnvelopesReplaced {
            envelopes: results,
            kind: EnvelopeListKind::Search,
        },
        &base(),
    );

    assert!(session.ids().contains(&back));
}
