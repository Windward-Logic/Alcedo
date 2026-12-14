//! "Move to Folder" on a selection that spans accounts: one picker per account.
//! These drive a real `MailModel` on demo data and click the real picker.

use super::*;

use std::sync::Arc;

use alcedo_app::mock::MockData;

use crate::activity_log::ActivityLog;
use crate::app::AppMsg;
use crate::browser_sign_in::testing::RecordingBackend;
use crate::status_bar::build_status_bar;
use crate::test_helpers::gtk_test_run;

pub(super) struct Harness {
    pub(super) mail: Controller<MailModel>,
    /// Stands in for the system browser: it records, and never signs in.
    pub(super) sign_in_backend: Arc<RecordingBackend>,
    window: adw::ApplicationWindow,
    // The model holds a handle to this runtime.
    _runtime: tokio::runtime::Runtime,
}

impl Harness {
    pub(super) fn launch() -> Self {
        Self::launch_with(|_| {})
    }

    /// The demo data, changed by `prepare` before the window starts.
    pub(super) fn launch_with(prepare: impl FnOnce(&mut MockData)) -> Self {
        adw::init().expect("adw init");
        let mut mock = MockData::new();
        prepare(&mut mock);
        let runtime = tokio::runtime::Builder::new_current_thread()
            .build()
            .expect("tokio runtime");
        let window = adw::ApplicationWindow::builder().build();
        let (cmd, _) = relm4::channel::<UiCommand>();
        let (app_sender, _) = relm4::channel::<AppMsg>();
        let sign_in_backend = Arc::new(RecordingBackend::default());
        let mail = MailModel::builder()
            .launch(MailInit {
                mock: true,
                mock_variant: Default::default(),
                cmd,
                runtime: runtime.handle().clone(),
                sign_in: BrowserSignIn::with_backend(
                    true,
                    runtime.handle().clone(),
                    sign_in_backend.clone(),
                ),
                toasts: adw::ToastOverlay::new(),
                status_bar: build_status_bar(),
                window: window.clone(),
                contact_book: Rc::new(RefCell::new(ContactBook {
                    contacts: Vec::new(),
                    groups: Vec::new(),
                })),
                sent_recipients: Rc::default(),
                remote_image_senders: Rc::default(),
                cid_cache: alcedo_widgets::new_cid_cache(),
                accounts: mock.accounts,
                folders: mock.folders,
                source_envelopes: mock.envelopes.clone(),
                envelopes: mock.envelopes,
                bodies: mock.bodies,
                mock_rich: mock.rich,
                app_sender: app_sender.clone(),
                activity: ActivityLog::new(),
            })
            .detach();
        // Events about accounts repaint the preferences pages.
        mail.emit(MailMsg::SetPreferences(Rc::new(
            crate::preferences::build_preferences_dialog(
                app_sender,
                mail.sender().clone(),
                runtime.handle().clone(),
            ),
        )));
        let harness = Self {
            mail,
            sign_in_backend,
            window,
            _runtime: runtime,
        };
        pump();
        harness
    }

    pub(super) fn send(&self, msg: MailMsg) {
        self.mail.emit(msg);
        pump();
    }

    /// Start a move of one message from each of two accounts.
    fn start_account_move(&self, first: MessageId, second: MessageId) {
        let groups = {
            let model = self.mail.model();
            vec![
                (model.accounts[0].id, vec![first]),
                (model.accounts[1].id, vec![second]),
            ]
        };
        self.send(MailMsg::StartAccountMove {
            mode: FolderPickerMode::Move,
            groups,
        });
    }

    /// Two listed messages of the first account and one of the second.
    fn listed_messages(&self) -> ([MessageId; 2], MessageId) {
        let model = self.mail.model();
        let first = model.accounts[0].id;
        let second = model.accounts[1].id;
        let of = |account| {
            model
                .envelopes
                .iter()
                .filter(move |env| env.account_id == account)
                .map(|env| env.id)
        };
        let mut firsts = of(first);
        let firsts = [
            firsts.next().expect("first message"),
            firsts.next().expect("second message"),
        ];
        (firsts, of(second).next().expect("other account message"))
    }

    fn folder_of(&self, id: MessageId) -> FolderId {
        let model = self.mail.model();
        model
            .message_lookup()
            .location(id)
            .expect("known message")
            .1
    }

    fn trash_of(&self, id: MessageId) -> FolderId {
        let model = self.mail.model();
        let account = model
            .message_lookup()
            .location(id)
            .expect("known message")
            .0;
        model.folders[&account]
            .iter()
            .find(|folder| folder.special == SpecialUse::Trash)
            .expect("trash folder")
            .id
    }

    fn select_only(&self, id: MessageId) {
        {
            let model = self.mail.model();
            let selection = &model.list_view.selection_model;
            let found = (0..selection.n_items()).any(|position| {
                selection.select_item(position, true);
                selected_member_ids(&model.list_view) == [id]
            });
            assert!(found, "message is not in the list");
        }
        pump();
    }

    fn picker(&self) -> adw::Dialog {
        self.window
            .visible_dialog()
            .expect("a folder picker is open")
    }

    /// The dialog on screen, if any.
    pub(super) fn dialog(&self) -> Option<adw::Dialog> {
        self.window.visible_dialog()
    }

    /// Click the button with this label in the dialog on screen.
    pub(super) fn click_in_dialog(&self, label: &str) {
        let dialog = self.window.visible_dialog().expect("a dialog is open");
        find_widget::<gtk::Button>(dialog.upcast_ref(), &|button| {
            button.label().is_some_and(|text| text == label)
        })
        .unwrap_or_else(|| panic!("no {label} button"))
        .emit_clicked();
        pump();
    }

    fn cancel_picker(&self) {
        find_widget::<gtk::Button>(self.picker().upcast_ref(), &|button| {
            button.label().is_some_and(|label| label == "Cancel")
        })
        .expect("cancel button")
        .emit_clicked();
        pump();
    }

    fn choose_in_picker(&self, folder: FolderId) {
        let picker = self.picker();
        let name = format!("alcedo-fp-{}", folder.0);
        let list = find_widget::<gtk::ListBox>(picker.upcast_ref(), &|_| true).expect("list");
        let row =
            find_widget::<gtk::ListBoxRow>(list.upcast_ref(), &|row| row.widget_name() == name)
                .expect("destination row");
        list.emit_by_name::<()>("row-activated", &[&row]);
        pump();
    }
}

fn find_widget<W: IsA<gtk::Widget>>(root: &gtk::Widget, matches: &dyn Fn(&W) -> bool) -> Option<W> {
    if let Some(found) = root.downcast_ref::<W>().filter(|widget| matches(widget)) {
        return Some(found.clone());
    }
    let mut child = root.first_child();
    while let Some(widget) = child {
        if let Some(found) = find_widget(&widget, matches) {
            return Some(found);
        }
        child = widget.next_sibling();
    }
    None
}

pub(super) fn pump() {
    let context = glib::MainContext::default();
    // Bounded: an animation or spinner can keep the context busy.
    for _ in 0..10_000 {
        if !context.iteration(false) {
            break;
        }
    }
}

#[test]
fn cancelling_an_account_picker_forgets_the_other_accounts() {
    gtk_test_run(|| {
        let harness = Harness::launch();
        let ([listed, selected], other) = harness.listed_messages();
        let inbox = harness.folder_of(listed);
        let trash = harness.trash_of(selected);
        harness.start_account_move(listed, other);
        harness.cancel_picker();

        harness.select_only(selected);
        harness.send(MailMsg::ChooseMoveFolder);
        harness.choose_in_picker(trash);

        assert_eq!(
            harness.folder_of(listed),
            inbox,
            "the cancelled move does not"
        );
        assert_eq!(harness.folder_of(selected), trash, "the selection moves");
        assert!(harness.window.visible_dialog().is_none());
    });
}

#[test]
fn choosing_in_each_account_picker_moves_every_group() {
    gtk_test_run(|| {
        let harness = Harness::launch();
        let ([first, _], second) = harness.listed_messages();
        let first_trash = harness.trash_of(first);
        let second_trash = harness.trash_of(second);
        harness.start_account_move(first, second);

        harness.choose_in_picker(first_trash);
        harness.choose_in_picker(second_trash);

        assert_eq!(harness.folder_of(first), first_trash);
        assert_eq!(harness.folder_of(second), second_trash);
        assert!(harness.window.visible_dialog().is_none());
    });
}
