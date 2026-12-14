//! When a re-sent list drops the open message (a rule moved it, say), the
//! message after it opens, as after Delete. These drive a real `MailModel` on
//! demo data.

use super::account_move_tests::{Harness, pump};
use super::*;

use crate::test_helpers::gtk_test_run;

impl Harness {
    /// The ids of the rows on screen.
    pub(super) fn listed(&self) -> Vec<MessageId> {
        let model = self.mail.model();
        let selection = &model.list_view.selection_model;
        (0..selection.n_items())
            .filter_map(|position| message_at(&model.list_view, position))
            .collect()
    }

    pub(super) fn open_message(&self) -> Option<MessageId> {
        self.mail.model().selected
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

    /// Open the row at `position` as a click does.
    pub(super) fn open_row(&self, position: u32) {
        self.mail
            .model()
            .list_view
            .selection_model
            .select_item(position, true);
        pump();
    }

    /// The sync worker sends the current view's list again, without `gone`.
    pub(super) fn resend_list_without(&self, gone: MessageId) {
        let (kind, envelopes) = {
            let model = self.mail.model();
            let kind = match model.mail_view {
                MailView::UnifiedInbox => EnvelopeListKind::UnifiedInbox,
                MailView::Folder(folder) => EnvelopeListKind::Folder(folder),
                MailView::Search => EnvelopeListKind::Search,
                other => panic!("no list kind for: {other:?}"),
            };
            let envelopes: Vec<Envelope> = model
                .envelopes
                .iter()
                .filter(|env| env.id != gone)
                .cloned()
                .collect();
            (kind, envelopes)
        };
        self.send(MailMsg::Sync(SyncEvent::EnvelopesReplaced {
            envelopes,
            kind,
        }));
    }
}

impl Harness {
    /// The sync worker sends the open message's folder again, as after rules
    /// ran in the flat list (`EnvelopesAppended`), without `gone`.
    fn append_folder_list_without(&self, gone: MessageId) {
        let (folder, envelopes) = {
            let model = self.mail.model();
            let folder = model
                .envelopes
                .iter()
                .find(|env| env.id == gone)
                .expect("listed")
                .folder_id;
            let envelopes: Vec<Envelope> = model
                .envelopes
                .iter()
                .filter(|env| env.folder_id == folder && env.id != gone)
                .cloned()
                .collect();
            (folder, envelopes)
        };
        self.send(MailMsg::Sync(SyncEvent::EnvelopesAppended {
            folder,
            envelopes,
        }));
    }
}

#[test]
fn the_message_after_the_open_one_opens_when_a_folder_update_drops_it() {
    gtk_test_run(|| {
        let harness = Harness::launch();
        let rows = harness.listed();
        harness.open_row(1);

        harness.append_folder_list_without(rows[1]);

        assert_eq!(harness.open_message(), Some(rows[2]), "row 3, not row 1");
    });
}

#[test]
fn the_message_after_the_open_one_opens_when_a_new_list_drops_it() {
    gtk_test_run(|| {
        let harness = Harness::launch();
        let rows = harness.listed();
        harness.open_row(1);
        assert_eq!(harness.open_message(), Some(rows[1]));

        harness.resend_list_without(rows[1]);

        assert_eq!(harness.open_message(), Some(rows[2]), "row 3, not row 1");
        assert!(harness.is_seen(rows[2]), "opened as after Delete");
    });
}

#[test]
fn the_message_before_opens_when_the_dropped_one_was_last() {
    gtk_test_run(|| {
        let harness = Harness::launch();
        let rows = harness.listed();
        let last = rows.len() as u32 - 1;
        harness.open_row(last);

        harness.resend_list_without(rows[last as usize]);

        assert_eq!(harness.open_message(), Some(rows[last as usize - 1]));
    });
}

#[test]
fn the_open_message_stays_when_a_new_list_still_has_it() {
    gtk_test_run(|| {
        let harness = Harness::launch();
        let rows = harness.listed();
        harness.open_row(1);

        harness.resend_list_without(rows[4]);

        assert_eq!(harness.open_message(), Some(rows[1]));
    });
}

#[test]
fn in_a_folder_the_message_after_the_open_one_opens_when_an_update_drops_it() {
    gtk_test_run(|| {
        let harness = Harness::launch();
        let inbox = harness
            .mail
            .model()
            .folders
            .values()
            .flatten()
            .find(|folder| folder.special == SpecialUse::Inbox)
            .expect("a demo inbox")
            .id;
        harness.send(MailMsg::SelectFolder(inbox));
        let rows = harness.listed();
        harness.open_row(1);

        harness.append_folder_list_without(rows[1]);
        let opened = harness.open_message();
        // The folder is remembered in the (shared, in-memory) settings: later
        // tests start in the Unified Inbox.
        harness.send(MailMsg::SelectUnifiedInbox);

        assert_eq!(opened, Some(rows[2]), "row 3, not row 1");
    });
}
