//! A delete of mail that goes to Trash together with mail that can only be
//! erased (here: an account with no Trash folder) asks about the whole
//! selection before anything moves. These drive a real `MailModel` on demo
//! data and click the real dialog and toast.

use super::account_move_tests::{Harness, pump};
use super::*;

use crate::test_helpers::gtk_test_run;

impl Harness {
    /// Select exactly these messages in the list.
    fn select_all_of(&self, ids: &[MessageId]) {
        {
            let model = self.mail.model();
            let selection = &model.list_view.selection_model;
            let mut first = true;
            for position in 0..selection.n_items() {
                let Some(id) = message_at(&model.list_view, position) else {
                    continue;
                };
                if ids.contains(&id) {
                    selection.select_item(position, first);
                    first = false;
                }
            }
            assert_eq!(selected_member_ids(&model.list_view).len(), ids.len());
        }
        pump();
    }

    fn is_listed(&self, id: MessageId) -> bool {
        self.mail
            .model()
            .source_envelopes
            .iter()
            .any(|env| env.id == id)
    }

    fn location_of(&self, id: MessageId) -> Option<FolderId> {
        self.mail
            .model()
            .source_envelopes
            .iter()
            .find(|env| env.id == id)
            .map(|env| env.folder_id)
    }

    fn dialog_heading(&self) -> Option<String> {
        let dialog = self.dialog()?;
        let dialog = dialog.downcast::<adw::AlertDialog>().ok()?;
        dialog.heading().map(|heading| heading.to_string())
    }
}

/// The demo's second account has no Trash folder. Returns the harness, a
/// message of the first account (goes to Trash) and one of the second
/// (can only be erased).
fn mixed_selection() -> (Harness, MessageId, MessageId) {
    let harness = Harness::launch_with(|mock| {
        let second = mock.accounts[1].id;
        mock.folders
            .get_mut(&second)
            .expect("folders")
            .retain(|folder| folder.special != SpecialUse::Trash);
    });
    let (moves, erased) = {
        let model = harness.mail.model();
        let (first, second) = (model.accounts[0].id, model.accounts[1].id);
        let of = |account| {
            model
                .envelopes
                .iter()
                .find(|env| env.account_id == account)
                .map(|env| env.id)
                .expect("a message")
        };
        (of(first), of(second))
    };
    harness.select_all_of(&[moves, erased]);
    (harness, moves, erased)
}

#[test]
fn a_mixed_delete_asks_about_the_whole_selection_before_anything_moves() {
    gtk_test_run(|| {
        let (harness, moves, erased) = mixed_selection();
        let inbox = harness.location_of(moves);

        harness.send(MailMsg::DeleteSelected);

        assert_eq!(
            harness.dialog_heading().as_deref(),
            Some("Delete 2 messages?")
        );
        assert_eq!(harness.location_of(moves), inbox, "nothing moved yet");
        assert!(harness.is_listed(erased));

        harness.click_in_dialog("Cancel");

        assert_eq!(harness.location_of(moves), inbox, "No moves nothing");
        assert!(harness.is_listed(erased));
    });
}

#[test]
fn answering_yes_to_a_mixed_delete_moves_one_part_erases_the_other_and_undo_restores_the_moved_part()
 {
    gtk_test_run(|| {
        let (harness, moves, erased) = mixed_selection();
        let inbox = harness.location_of(moves).expect("in the inbox");
        harness.send(MailMsg::DeleteSelected);

        harness.click_in_dialog("Delete");

        assert_ne!(harness.location_of(moves), Some(inbox), "went to Trash");
        assert!(!harness.is_listed(erased), "erased");

        harness.send(MailMsg::UndoDelete);

        assert_eq!(
            harness.location_of(moves),
            Some(inbox),
            "Undo brings it back"
        );
        assert!(!harness.is_listed(erased), "the erased one stays erased");
    });
}
