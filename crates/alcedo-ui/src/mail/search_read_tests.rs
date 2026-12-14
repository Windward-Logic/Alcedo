//! A search shows its first result by itself without marking it read. These
//! drive a real `MailModel` on demo data, as the search field and list do.

use super::account_move_tests::{Harness, pump};
use super::*;

use crate::test_helpers::gtk_test_run;

impl Harness {
    fn search(&self, query: &str) {
        self.send(MailMsg::Search(query.to_string()));
    }

    /// The ids of the rows on screen.
    fn rows(&self) -> Vec<MessageId> {
        let model = self.mail.model();
        let selection = &model.list_view.selection_model;
        (0..selection.n_items())
            .filter_map(|position| message_at(&model.list_view, position))
            .collect()
    }

    /// The message in the reader.
    fn open(&self) -> MessageId {
        self.mail.model().selected.expect("an open message")
    }

    fn seen(&self, id: MessageId) -> bool {
        self.mail
            .model()
            .source_envelopes
            .iter()
            .find(|env| env.id == id)
            .expect("a message")
            .seen
    }

    fn sender_of(&self, id: MessageId) -> String {
        self.mail
            .model()
            .source_envelopes
            .iter()
            .find(|env| env.id == id)
            .expect("a message")
            .from[0]
            .email
            .clone()
    }

    /// What an arrow key does in the list: only this row selected.
    fn move_to_row(&self, position: u32) {
        self.mail
            .model()
            .list_view
            .selection_model
            .select_item(position, true);
        pump();
    }
}

#[test]
fn an_unread_search_shows_its_first_result_without_marking_it_read() {
    gtk_test_run(|| {
        let harness = Harness::launch();

        harness.search("is:unread");

        let first = harness.rows()[0];
        assert_eq!(harness.open(), first);
        assert!(!harness.seen(first));
    });
}

#[test]
fn typing_again_does_not_mark_the_next_first_result_read() {
    gtk_test_run(|| {
        let harness = Harness::launch();
        harness.search("is:unread");
        let first = harness.rows()[0];
        let other = harness
            .rows()
            .into_iter()
            .map(|id| harness.sender_of(id))
            .find(|email| *email != harness.sender_of(first))
            .expect("unread mail from a second sender");

        harness.search(&format!("is:unread from:{other}"));

        let next = harness.open();
        assert_ne!(next, first);
        assert!(!harness.seen(next), "the second stayed unread");
        assert!(!harness.seen(first), "the first stayed unread");
    });
}

#[test]
fn clicking_the_result_search_opened_marks_it_read() {
    gtk_test_run(|| {
        let harness = Harness::launch();
        harness.search("is:unread");
        let first = harness.open();
        assert!(!harness.seen(first), "opened unread");

        harness.send(MailMsg::PickMessage(first));

        assert!(harness.seen(first));
        assert_eq!(harness.open(), first);
    });
}

#[test]
fn arrow_keys_mark_the_row_moved_to_and_leave_the_one_search_opened() {
    gtk_test_run(|| {
        let harness = Harness::launch();
        harness.search("is:unread");
        let (first, second) = (harness.rows()[0], harness.rows()[1]);

        harness.move_to_row(1);

        assert_eq!(harness.open(), second);
        assert!(harness.seen(second));
        assert!(!harness.seen(first));
    });
}

#[test]
fn returning_to_the_row_search_opened_marks_it_read() {
    gtk_test_run(|| {
        let harness = Harness::launch();
        harness.search("is:unread");
        let first = harness.rows()[0];
        harness.move_to_row(1);

        harness.move_to_row(0);

        assert!(harness.seen(first));
    });
}

#[test]
fn a_new_search_list_that_drops_the_open_result_opens_nothing_new_as_read() {
    gtk_test_run(|| {
        let harness = Harness::launch();
        harness.search("is:unread");
        let (first, second) = (harness.rows()[0], harness.rows()[1]);
        assert_eq!(harness.open(), first);

        harness.resend_list_without(first);

        assert_eq!(harness.open(), second, "the first row, as search opens it");
        assert!(!harness.seen(second), "the neighbour rule is not used here");
    });
}

#[test]
fn clearing_the_search_opens_the_first_row_without_marking_it_read() {
    gtk_test_run(|| {
        let harness = Harness::launch();
        let top = harness.rows()[0];
        harness.move_to_row(0);
        harness.send(MailMsg::MarkSelectionUnread);
        assert!(!harness.seen(top));
        harness.search("from:nobody@nowhere.invalid");

        harness.search("");

        assert_eq!(harness.open(), top);
        assert!(!harness.seen(top));
    });
}

/// Clearing a search keeps the first-row rule (nothing opened is marked read)
/// for the list that follows, also when that list no longer has the result
/// that was open: the neighbour rule is for a re-sent list of the same view.
#[test]
fn after_clearing_a_search_a_list_without_the_open_result_marks_nothing_read() {
    gtk_test_run(|| {
        let harness = Harness::launch();
        harness.search("is:unread");
        harness.search("");
        let open = harness.open();
        let unread = |harness: &Harness| -> Vec<MessageId> {
            harness
                .rows()
                .into_iter()
                .filter(|id| !harness.seen(*id))
                .collect()
        };
        let unread_before: Vec<MessageId> = unread(&harness)
            .into_iter()
            .filter(|id| *id != open)
            .collect();

        harness.resend_list_without(open);

        assert_eq!(
            unread(&harness),
            unread_before,
            "no message was marked read"
        );
    });
}
