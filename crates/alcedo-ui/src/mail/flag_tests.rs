//! Marking a collapsed conversation row read or starred acts on the whole
//! conversation, as a click on its star does. These drive a real `MailModel`
//! on demo data with the demo conversation of three grouped.

use super::account_move_tests::{Harness, pump};
use super::*;

/// The demo mail that `add_conversation_replies` answers.
const CONVERSATION_SUBJECT: &str = "Team lunch on Friday?";

use crate::test_helpers::gtk_test_run;

/// The conversation's messages, oldest first: the first read, the replies
/// unread.
fn grouped_with_unread_replies() -> (Harness, [MessageId; 3]) {
    let harness = Harness::launch_with(|mock| {
        mock.add_conversation_replies();
        let reply = format!("Re: {CONVERSATION_SUBJECT}");
        let thread = mock
            .envelopes
            .iter()
            .find(|env| env.subject == reply)
            .expect("a demo reply")
            .thread_id;
        let mut members: Vec<&mut Envelope> = mock
            .envelopes
            .iter_mut()
            .filter(|env| env.thread_id == thread)
            .collect();
        members.sort_by_key(|env| env.date);
        // The first message read and starred, the replies unread and not.
        for (position, env) in members.into_iter().enumerate() {
            env.seen = position == 0;
            env.flagged = position == 0;
        }
    });
    harness.send(MailMsg::ListModeChanged(MessageListMode::Conversation));
    // The demo applies a list when a view is chosen, not when the mode changes.
    harness.send(MailMsg::SelectUnifiedInbox);
    let members: Vec<MessageId> = {
        let model = harness.mail.model();
        // Other demo mails share the subject; the thread with replies is it.
        let reply = format!("Re: {CONVERSATION_SUBJECT}");
        let thread = model
            .envelopes
            .iter()
            .find(|env| env.subject == reply)
            .expect("a demo reply")
            .thread_id;
        let mut members: Vec<&Envelope> = model
            .envelopes
            .iter()
            .filter(|env| env.thread_id == thread)
            .collect();
        members.sort_by_key(|env| env.date);
        members.iter().map(|env| env.id).collect()
    };
    let members: [MessageId; 3] = members.try_into().expect("three messages");
    harness.select_only_row(members[0]);
    (harness, members)
}

impl Harness {
    fn select_only_row(&self, id: MessageId) {
        {
            let model = self.mail.model();
            let selection = &model.list_view.selection_model;
            let found = (0..selection.n_items()).any(|position| {
                selection.select_item(position, true);
                selected_member_ids(&model.list_view) == [id]
            });
            assert!(found, "the conversation's first row is listed");
        }
        pump();
    }

    fn is_flagged(&self, id: MessageId) -> bool {
        self.mail
            .model()
            .source_envelopes
            .iter()
            .find(|env| env.id == id)
            .expect("a message")
            .flagged
    }

    pub(super) fn is_seen(&self, id: MessageId) -> bool {
        self.mail
            .model()
            .source_envelopes
            .iter()
            .find(|env| env.id == id)
            .expect("a message")
            .seen
    }
}

/// Phase 2 review finding 7: before, the selected first message was read
/// already, so Mark as Read was off and did nothing.
#[test]
fn mark_as_read_on_a_collapsed_conversation_reads_the_whole_conversation() {
    gtk_test_run(|| {
        let (harness, members) = grouped_with_unread_replies();
        assert!(harness.is_seen(members[0]) && !harness.is_seen(members[1]));
        assert!(
            harness.mail.model().mail_actions.mark_read.is_enabled(),
            "Mark as Read is on for a conversation with unread replies"
        );

        harness.send(MailMsg::MarkSelectionRead);

        for id in members {
            assert!(harness.is_seen(id));
        }
    });
}

/// Menu Star and the `S` key: the selected first message is starred, the
/// replies are not. The row speaks for the conversation, so Star is on and
/// stars the replies; before, only Unstar was on.
#[test]
fn star_on_a_collapsed_conversation_stars_the_whole_conversation() {
    gtk_test_run(|| {
        let (harness, members) = grouped_with_unread_replies();
        assert!(harness.is_flagged(members[0]) && !harness.is_flagged(members[1]));
        {
            let model = harness.mail.model();
            assert!(model.mail_actions.star.is_enabled(), "Star is on");
            assert!(model.mail_actions.unstar.is_enabled(), "Unstar is on");
        }

        harness.send(MailMsg::StarSelection);

        for id in members {
            assert!(harness.is_flagged(id));
        }
        harness.send(MailMsg::UnstarSelection);
        for id in members {
            assert!(!harness.is_flagged(id));
        }
    });
}
