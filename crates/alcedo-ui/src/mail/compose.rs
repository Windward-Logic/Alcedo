//! Inline and detached composer lifecycle, From binding, signatures and snippets.

use super::drafts::imap_draft_ref_matches_envelope;
use super::list_actions::adjacent_after_removed;
use super::send::send_from_mismatches_selected_account;
use super::*;
use alcedo_i18n::{tr, trf, trs};

impl MailModel {
    pub(super) fn update_compose(&mut self, msg: MailMsg, sender: ComponentSender<MailModel>) {
        match msg {
            MailMsg::Compose => {
                let prefill = take_mailto_prefill();
                if self.mail_content_pane != MailContentPane::Composer {
                    self.start_new_message(prefill);
                    return;
                }
                if let Some(prefill) = prefill {
                    self.ask_before_replacing_draft_with(prefill, &sender);
                    return;
                }
                if let Some(account) = self.compose_account() {
                    self.sync_inline_composer_from_account(account.id);
                }
                present_main_window();
                focus_composer_to(&self.composer);
            }
            MailMsg::ComposeFromLinkAfterDiscard(prefill) => {
                self.finish_composer_discard();
                self.start_new_message(Some(prefill));
            }
            MailMsg::CancelCompose => {
                if self.pending_send_draft.is_some() && !self.send_surface_released {
                    return;
                }
                let composer = self.composer.clone();
                let cmd = self.cmd.clone();
                let sender = sender.clone();
                confirm_discard_composer(&self.composer, Some(&self.window), move || {
                    // A flush already under way must not save the discarded draft back.
                    composer.suspend_autosave();
                    let account = composer
                        .draft_saved_account()
                        .unwrap_or_else(|| composer.from_account_id());
                    if let Some(command) = composer
                        .imap_draft
                        .borrow()
                        .as_ref()
                        .and_then(|imap| delete_imap_draft_command(account, imap))
                    {
                        cmd.emit(command);
                    }
                    sender.input(MailMsg::ComposerDiscarded);
                });
            }
            MailMsg::ComposerDiscarded => {
                self.finish_composer_discard();
            }
            MailMsg::ShowComposer => {
                self.show_composer();
            }
            MailMsg::ComposeMailto(address) => {
                // A message being written is kept: the address joins its To.
                // A mail link may name several addresses, handed over as one
                // comma list; each becomes its own recipient.
                let is_open = self.mail_content_pane == MailContentPane::Composer;
                if let Some(account) = self.compose_account() {
                    let account_id = account.id;
                    let mut draft = ComposeDraft {
                        account_id,
                        to: crate::composer::split_addresses(&address),
                        cc: Vec::new(),
                        bcc: Vec::new(),
                        subject: String::new(),
                        body_text: String::new(),
                        format: compose_format_for_account(account_id),
                        request_mdn: request_mdn(),
                        tracking_pixel_url: effective_tracking_pixel_url(),
                        attachments: Vec::new(),
                        inlines: Vec::new(),
                        collect_outgoing_contacts: crate::settings::collect_outgoing_contacts(),
                        in_reply_to: None,
                        references: None,
                        thread_id: None,
                        approve_contact_email: None,
                        sign: false,
                        encrypt: false,
                        autocrypt_header: None,
                        identity_id: None,
                        custom_from: None,
                        imap_draft: None,
                        reaction_emoji: None,
                    };
                    draft.body_text = apply_signature(
                        &draft.body_text,
                        draft.format,
                        self.signatures.get(&account_id),
                        true,
                    );
                    draft.inlines = signature_inlines_for_body(
                        self.signatures.get(&account_id),
                        &draft.body_text,
                    );
                    if is_open {
                        // As Compose does over an open composer: From follows
                        // the account on screen.
                        self.sync_inline_composer_from_account(account_id);
                    } else {
                        self.cmd.emit(UiCommand::Compose(draft.clone()));
                    }
                    self.show_composer();
                    if !is_open {
                        self.bind_composer_from(&self.composer, account_id);
                    }
                    start_message_to(&self.composer, &draft, is_open);
                    if !is_open {
                        self.apply_signing_default(&self.composer);
                    }
                } else {
                    self.show_composer();
                }
                present_main_window();
                focus_composer_to(&self.composer);
            }
            MailMsg::ComposerWindowClosed(id) => {
                // Windows released for Send are removed before they close, so
                // reaching here means the user discarded this one.
                if let Some(window) = self.composer_windows.remove(&id) {
                    let widgets = &window.widgets;
                    widgets.suspend_autosave();
                    let account = widgets
                        .draft_saved_account()
                        .unwrap_or_else(|| widgets.from_account_id());
                    if let Some(command) = widgets
                        .imap_draft
                        .borrow()
                        .as_ref()
                        .and_then(|imap| delete_imap_draft_command(account, imap))
                    {
                        self.cmd.emit(command);
                    }
                    widgets.clear_local_autosave();
                }
            }
            MailMsg::PopOutComposer => {
                if self.mail_content_pane != MailContentPane::Composer {
                    return;
                }
                if self.bind_resolved_composer_from(&self.composer).is_none() {
                    return;
                }
                let composer = self.composer.clone();
                flush_compose_draft_then(&composer, move |draft| {
                    sender.input(MailMsg::PopOutComposerWithDraft(draft));
                });
            }
            MailMsg::PopOutComposerWithDraft(draft) => {
                self.composer.clear_local_autosave();
                self.open_detached_composer(
                    draft,
                    &tr!("Compose"),
                    &sender,
                    DetachedComposerFocus::None,
                );
                self.show_reader();
            }
            MailMsg::OpenSnippetEditor(existing) => {
                open_snippet_editor(
                    &self.window,
                    existing.as_ref(),
                    sender.input_sender().clone(),
                );
            }
            MailMsg::IncludeSignatureToggled(window_id, include) => {
                if let Some(widgets) = self.composer_widgets(window_id) {
                    self.reapply_composer_signature(widgets, include);
                }
            }
            MailMsg::InsertSnippet(window_id, id) => {
                if let Some(widgets) = self.composer_widgets(window_id) {
                    self.insert_snippet(widgets, id);
                }
            }
            MailMsg::ComposeFromChanged(window_id) => {
                if let Some(widgets) = self.composer_widgets(window_id) {
                    self.retire_draft_left_in_previous_account(widgets);
                    self.reapply_composer_signature(widgets, widgets.include_signature.get());
                    self.reapply_composer_account_format(widgets);
                    self.follow_from_account_keys(widgets);
                }
            }
            _ => unreachable!("message not routed to compose"),
        }
    }

    pub(super) fn preferences_ui(&self) -> &PreferencesUi {
        self.preferences.as_deref().expect("preferences not set")
    }

    pub(super) fn compose_account(&self) -> Option<&Account> {
        self.selected_account
            .and_then(|id| self.accounts.iter().find(|account| account.id == id))
            .or_else(|| self.accounts.first())
    }

    pub(super) fn resolved_composer_account_id(
        &self,
        widgets: &ComposerWidgets,
    ) -> Option<AccountId> {
        let id = widgets.from_account_id();
        if self.accounts.iter().any(|account| account.id == id) {
            Some(id)
        } else {
            self.compose_account().map(|account| account.id)
        }
    }

    pub(super) fn bind_composer_from(&self, widgets: &ComposerWidgets, selected: AccountId) {
        let choice = widgets.from_choice.borrow().clone();
        self.bind_composer_from_choice(widgets, selected, choice);
    }

    /// Starts a message in the inline composer: binds the account, then fills
    /// in `draft`. A new draft carries no Sign choice of its own, so the
    /// account's default must stand after it is applied.
    pub(super) fn begin_inline_message(&self, draft: &ComposeDraft, focus_body_at_start: bool) {
        self.bind_composer_from(&self.composer, draft.account_id);
        apply_compose_draft(&self.composer, draft, focus_body_at_start);
        self.apply_signing_default(&self.composer);
    }

    /// From changed: the switches follow the new From account's keys, so an
    /// Encrypt that was on stays on, with the reason, and Send is refused if
    /// that account has no key. Moving to another account also applies its
    /// Sign default (never turning Sign off).
    pub(super) fn follow_from_account_keys(&self, widgets: &ComposerWidgets) {
        let account = widgets.from_account_id();
        let state = self.pgp_by_account.get(&account).cloned();
        let moved = widgets
            .pgp_state
            .borrow()
            .as_ref()
            .is_none_or(|previous| previous.account_id != account);
        *widgets.pgp_state.borrow_mut() = state.clone();
        if moved {
            self.apply_signing_default(widgets);
        }
        refresh_pgp_disclosure(widgets, state.as_ref());
    }

    /// Sign goes on when the account always signs; it is never turned off here.
    pub(super) fn apply_signing_default(&self, widgets: &ComposerWidgets) {
        if widgets
            .pgp_state
            .borrow()
            .as_ref()
            .is_some_and(PgpAccountState::signs_by_default)
        {
            widgets.set_sign_toggle_active(true);
        }
    }

    pub(super) fn bind_composer_from_identity(
        &self,
        widgets: &ComposerWidgets,
        selected: AccountId,
        identity: Option<IdentityId>,
    ) {
        let choice = match identity {
            Some(id) => ComposeFromChoice::Identity(id),
            None => ComposeFromChoice::Account,
        };
        self.bind_composer_from_choice(widgets, selected, choice);
    }

    pub(super) fn bind_composer_from_choice(
        &self,
        widgets: &ComposerWidgets,
        selected: AccountId,
        choice: ComposeFromChoice,
    ) {
        sync_composer_from_accounts(widgets, &self.accounts, &self.identities, selected, choice);
        widgets.toolbar.refresh_snippets(&self.snippets);
        *self.compose_hooks.snippets.borrow_mut() = self.snippets.clone();
        let state = self.pgp_by_account.get(&selected).cloned();
        *widgets.pgp_state.borrow_mut() = state.clone();
        self.apply_signing_default(widgets);
        refresh_pgp_disclosure(widgets, state.as_ref());
    }

    pub(super) fn sync_inline_composer_from_account(&self, account_id: AccountId) {
        if self.mail_content_pane != MailContentPane::Composer
            || (self.pending_send_draft.is_some() && !self.send_surface_released)
        {
            return;
        }
        if !should_retarget_composer_from(
            self.composer.from_account_id(),
            account_id,
            self.composer.is_reply_or_forward(),
        ) {
            return;
        }
        self.bind_composer_from_identity(&self.composer, account_id, None);
        self.retire_draft_left_in_previous_account(&self.composer);
        // A placeholder that never reached a server was minted from the old
        // account's address; start this composer's Drafts identity afresh.
        let _ = self.composer.take_imap_draft();
        ensure_compose_draft_identity(&self.composer);
        self.reapply_composer_signature(&self.composer, self.composer.include_signature.get());
        self.reapply_composer_account_format(&self.composer);
    }

    /// From moved to another account: the old account's Drafts still holds
    /// this composer's copy. Delete it there; the next save starts afresh in
    /// the new account.
    pub(super) fn retire_draft_left_in_previous_account(&self, widgets: &ComposerWidgets) {
        let Some(previous) =
            account_left_by_draft(widgets.draft_saved_account(), widgets.from_account_id())
        else {
            return;
        };
        let retired = widgets.take_imap_draft();
        // Never leave a live composer without a ref: a save answer for another
        // composer on this account would otherwise stamp its Message-ID here.
        ensure_compose_draft_identity(widgets);
        if let Some(command) = retired.and_then(|imap| delete_imap_draft_command(previous, &imap)) {
            self.cmd.emit(command);
        }
    }

    pub(super) fn compose_send_from_email(&self, draft: &ComposeDraft) -> String {
        let account = self
            .accounts
            .iter()
            .find(|account| account.id == draft.account_id);
        let identities = self
            .identities
            .get(&draft.account_id)
            .map(|values| values.as_slice())
            .unwrap_or(&[]);
        mime_from_for_draft(
            account.map(|account| account.email.as_str()).unwrap_or(""),
            account
                .map(|account| account.display_name.as_str())
                .unwrap_or(""),
            draft.identity_id,
            draft.custom_from.as_deref(),
            identities,
        )
        .0
    }

    pub(super) fn present_send_from_mismatch_if_needed(
        &self,
        draft: &ComposeDraft,
        window_id: Option<u64>,
        sender: &ComponentSender<Self>,
    ) -> bool {
        if !send_from_mismatches_selected_account(draft.account_id, self.selected_account) {
            return false;
        }
        let from_email = self.compose_send_from_email(draft);
        let viewing = self
            .selected_account
            .and_then(|id| self.accounts.iter().find(|account| account.id == id))
            .map(|account| account.email.as_str())
            .unwrap_or_else(|| trs!("another account"));
        let dialog = adw::AlertDialog::builder()
            .heading(tr!("Send from a different account?"))
            .body(trf!(
                "This will send from {from_email}. You're viewing {viewing}.",
                from_email = from_email,
                viewing = viewing
            ))
            .build();
        dialog.add_response("cancel", &tr!("Cancel"));
        dialog.add_response("send", &tr!("Send anyway"));
        dialog.set_response_appearance("send", adw::ResponseAppearance::Suggested);
        dialog.set_default_response(Some("cancel"));
        dialog.set_close_response("cancel");
        let sender = sender.clone();
        let draft = draft.clone();
        dialog.choose(
            Some(&self.window),
            None::<&gtk::gio::Cancellable>,
            move |response| {
                if response.as_str() == "send" {
                    sender.input(MailMsg::ConfirmedComposeSend { draft, window_id });
                }
            },
        );
        true
    }

    pub(super) fn bind_resolved_composer_from(
        &self,
        widgets: &ComposerWidgets,
    ) -> Option<AccountId> {
        let id = self.resolved_composer_account_id(widgets)?;
        if widgets.from_account_id() != id {
            self.bind_composer_from(widgets, id);
        }
        Some(id)
    }

    pub(super) fn refresh_all_composer_from(&self) {
        let inline_id = self.composer.from_account_id();
        let inline_keep = self
            .accounts
            .iter()
            .any(|account| account.id == inline_id)
            .then_some(inline_id)
            .or_else(|| self.compose_account().map(|account| account.id))
            .unwrap_or(inline_id);
        self.bind_composer_from(&self.composer, inline_keep);
        for window in self.composer_windows.values() {
            let id = window.account_id();
            let keep = self
                .accounts
                .iter()
                .any(|account| account.id == id)
                .then_some(id)
                .or_else(|| self.compose_account().map(|account| account.id))
                .unwrap_or(id);
            self.bind_composer_from(&window.widgets, keep);
        }
    }

    /// Starts a new message in the inline composer, from a `mailto:` link's
    /// fields when there is one. The mail pane must not show the composer yet.
    fn start_new_message(&mut self, prefill: Option<MailtoPrefill>) {
        if let Some(account) = self.compose_account() {
            let account_id = account.id;
            let mut draft = ComposeDraft {
                account_id,
                to: Vec::new(),
                cc: Vec::new(),
                bcc: Vec::new(),
                subject: String::new(),
                body_text: String::new(),
                format: compose_format_for_account(account_id),
                request_mdn: request_mdn(),
                tracking_pixel_url: effective_tracking_pixel_url(),
                attachments: Vec::new(),
                inlines: Vec::new(),
                collect_outgoing_contacts: crate::settings::collect_outgoing_contacts(),
                in_reply_to: None,
                references: None,
                thread_id: None,
                approve_contact_email: None,
                sign: false,
                encrypt: false,
                autocrypt_header: None,
                identity_id: None,
                custom_from: None,
                imap_draft: None,
                reaction_emoji: None,
            };
            // A `mailto:` launch parks its fields until a message
            // starts: they are this message's, not the empty draft's.
            if let Some(prefill) = &prefill {
                fill_draft_from_mailto(&mut draft, prefill);
            }
            draft.body_text = apply_signature(
                &draft.body_text,
                draft.format,
                self.signatures.get(&account_id),
                true,
            );
            draft.inlines =
                signature_inlines_for_body(self.signatures.get(&account_id), &draft.body_text);
            self.cmd.emit(UiCommand::Compose(draft.clone()));
            self.show_composer();
            self.begin_inline_message(&draft, false);
        } else {
            self.show_composer();
        }
        present_main_window();
        focus_composer_to(&self.composer);
    }

    /// A `mailto:` link arrived while a message is open. With something typed
    /// the user is asked (as for Cancel); Discard starts the link's message,
    /// Keep editing drops the link, so its fields cannot reach a later message.
    fn ask_before_replacing_draft_with(
        &mut self,
        prefill: MailtoPrefill,
        sender: &ComponentSender<MailModel>,
    ) {
        present_main_window();
        if self.pending_send_draft.is_some() && !self.send_surface_released {
            return;
        }
        let composer = self.composer.clone();
        let cmd = self.cmd.clone();
        let sender = sender.clone();
        confirm_discard_composer(&self.composer, Some(&self.window), move || {
            // A flush already under way must not save the discarded draft back.
            composer.suspend_autosave();
            let account = composer
                .draft_saved_account()
                .unwrap_or_else(|| composer.from_account_id());
            if let Some(command) = composer
                .imap_draft
                .borrow()
                .as_ref()
                .and_then(|imap| delete_imap_draft_command(account, imap))
            {
                cmd.emit(command);
            }
            sender.input(MailMsg::ComposeFromLinkAfterDiscard(prefill.clone()));
        });
    }

    /// Close the composer without writing Drafts. Used after an explicit discard.
    pub(super) fn finish_composer_discard(&mut self) {
        let remove_id = self
            .composer
            .imap_draft
            .borrow()
            .as_ref()
            .filter(|imap| imap_draft_has_server_uid(imap))
            .and_then(|imap| {
                self.envelopes
                    .iter()
                    .find(|env| imap_draft_ref_matches_envelope(imap, env))
                    .map(|env| env.id)
            })
            .or_else(|| {
                self.pending_imap_draft_open.and_then(|id| {
                    self.envelope_for(id).and_then(|env| {
                        (env.uid != 0 && self.is_imap_draft_envelope(env)).then_some(id)
                    })
                })
            });
        self.pending_imap_draft_open = None;
        clear_composer(&self.composer);
        self.mail_content_pane = MailContentPane::Reader;
        self.content_stack.set_visible_child_name("reader");
        if let Some(id) = remove_id {
            self.reopen_reader_after_send = false;
            let delete_set: HashSet<MessageId> = [id].into_iter().collect();
            let next_id = adjacent_after_removed(&self.envelopes, &delete_set);
            self.remove_envelopes_from_ui(&[id], next_id);
        } else {
            self.apply_reader_after_inline_send();
        }
        self.sync_detail_after_compose();
    }

    /// Drafts was emptied: close every composer whose saved copy lived there.
    ///
    /// Left open, a composer saves its draft again when the user leaves it, and
    /// the message the user just emptied comes back.
    pub(super) fn discard_composers_in_emptied_folder(&mut self, folder_id: FolderId) {
        let holds_draft_in = |widgets: &ComposerWidgets| {
            widgets
                .imap_draft
                .borrow()
                .as_ref()
                .is_some_and(|imap| composer_draft_is_in_folder(imap, folder_id))
        };
        let inline_is_sending = self.pending_send_draft.is_some() && !self.send_surface_released;
        if self.mail_content_pane == MailContentPane::Composer
            && !inline_is_sending
            && holds_draft_in(&self.composer)
        {
            // A flush already under way must not save the emptied draft back.
            self.composer.suspend_autosave();
            self.composer.clear_local_autosave();
            self.finish_composer_discard();
        }
        for window in self.composer_windows.values() {
            if window.is_sending() || !holds_draft_in(&window.widgets) {
                continue;
            }
            window.widgets.suspend_autosave();
            window.close_without_prompt();
        }
    }

    pub(super) fn show_composer(&mut self) {
        self.composer.resume_autosave();
        let entering = self.mail_content_pane != MailContentPane::Composer;
        if entering {
            clear_composer(&self.composer);
        }
        self.mail_content_pane = MailContentPane::Composer;
        self.content_stack.set_visible_child_name("composer");
        self.note_single_pane_detail();
    }

    pub(super) fn composer_widgets(&self, window_id: Option<u64>) -> Option<&ComposerWidgets> {
        match window_id {
            None => Some(&self.composer),
            Some(id) => self.composer_windows.get(&id).map(|window| &window.widgets),
        }
    }

    pub(super) fn reapply_composer_signature(&self, widgets: &ComposerWidgets, include: bool) {
        widgets.include_signature.set(include);
        let account_id = widgets.from_account_id();
        let format = widgets.toolbar.current_format();
        let body = widgets.toolbar.body_text_for_send(&widgets.body_view);
        let foreign_cids: Vec<String> = self
            .signatures
            .iter()
            .filter(|(id, _)| **id != account_id)
            .flat_map(|(_, sig)| sig.inlines.iter().map(|inline| inline.content_id.clone()))
            .collect();
        let signature = self.signatures.get(&account_id);
        let mut updated = apply_signature(&body, format, signature, include);
        let mut dropped = false;
        {
            let mut inlines = widgets.inlines_mut();
            // Images parked for undo must not use up the per-message limit.
            // `apply_body` drops them for good right after this anyway.
            let kept = crate::compose_attachments::referenced_inline_cids_in_text(format, &updated);
            inlines.retain(|cid, _| kept.contains(cid));
            let updated_lower = updated.to_ascii_lowercase();
            for cid in &foreign_cids {
                let needle = format!("cid:{cid}").to_ascii_lowercase();
                if !updated_lower.contains(&needle) {
                    inlines.remove(cid);
                }
            }
            if let Some(sig) = signature {
                for inline in &sig.inlines {
                    inlines.remove(&inline.content_id);
                }
            }
            for inline in signature_inlines_for_body(signature, &updated) {
                if inlines.len() >= MAX_COMPOSE_INLINES {
                    updated =
                        remove_inline_imgs(&updated, std::slice::from_ref(&inline.content_id));
                    dropped = true;
                } else {
                    inlines.insert(inline.content_id.clone(), inline);
                }
            }
        }
        if dropped {
            crate::compose_attachments::show_composer_toast(
                widgets.toolbar.root.upcast_ref(),
                &tr!("Signature images were left out because this message already has 10 images."),
            );
        }
        widgets.toolbar.apply_body(
            &widgets.body_view,
            &widgets.body_frame,
            format,
            &updated,
            false,
        );
    }

    pub(super) fn reapply_composer_account_format(&self, widgets: &ComposerWidgets) {
        if widgets.is_reply_or_forward() {
            return;
        }
        let format = compose_format_for_account(widgets.from_account_id());
        if widgets.toolbar.current_format() != format {
            widgets.toolbar.select_format(format);
        }
    }

    pub(super) fn insert_snippet(&self, widgets: &ComposerWidgets, id: SnippetId) {
        let Some(snippet) = self.snippets.iter().find(|snippet| snippet.id == id) else {
            return;
        };
        let to_strings = widgets.to_field.strings();
        let first_email = to_strings
            .first()
            .and_then(|s| parse_address_token(s))
            .map(|a| a.email);
        let contact = first_email.as_deref().and_then(|email| {
            self.contact_book
                .borrow()
                .contacts
                .iter()
                .find(|contact| contact.email.eq_ignore_ascii_case(email))
                .cloned()
        });
        let text =
            expand_snippet_placeholders(&snippet.body, first_email.as_deref(), contact.as_ref());
        let format = widgets.toolbar.current_format();
        if format == ComposeFormat::Html {
            widgets
                .html_editor
                .insert_html(&snippet_html_for_editor(&text));
            widgets.html_editor.focus_editor();
        } else {
            let buffer = widgets.body_view.buffer();
            let insert = buffer.get_insert();
            let mut iter = buffer.iter_at_mark(&insert);
            buffer.insert(&mut iter, &text);
            widgets.body_view.grab_focus();
        }
        (self.compose_hooks.on_compose_changed)();
    }

    pub(super) fn open_detached_composer(
        &mut self,
        draft: ComposeDraft,
        fallback_title: &str,
        sender: &ComponentSender<MailModel>,
        focus: DetachedComposerFocus,
    ) -> u64 {
        let id = self.next_composer_window_id;
        self.next_composer_window_id += 1;
        let title = if draft.subject.is_empty() {
            fallback_title.to_string()
        } else {
            draft.subject.clone()
        };
        let window = open_composer_window(
            self.contact_book.clone(),
            self.sent_recipients.clone(),
            self.runtime.clone(),
            &self.accounts,
            &self.identities,
            &title,
            &draft,
            matches!(focus, DetachedComposerFocus::Body),
            {
                let sender = sender.clone();
                let on_compose_changed = self.compose_hooks.on_compose_changed.clone();
                ComposerHooks {
                    on_include_signature_toggled: Rc::new({
                        let sender = sender.clone();
                        let on_compose_changed = on_compose_changed.clone();
                        let window_id = id;
                        move |include| {
                            sender
                                .input(MailMsg::IncludeSignatureToggled(Some(window_id), include));
                            on_compose_changed();
                        }
                    }),
                    on_snippet_chosen: Rc::new({
                        let sender = sender.clone();
                        let window_id = id;
                        move |snippet_id| {
                            sender.input(MailMsg::InsertSnippet(Some(window_id), snippet_id))
                        }
                    }),
                    on_manage_snippets: self.compose_hooks.on_manage_snippets.clone(),
                    on_from_changed: Rc::new({
                        let sender = sender.clone();
                        let window_id = id;
                        move || sender.input(MailMsg::ComposeFromChanged(Some(window_id)))
                    }),
                    on_compose_changed,
                    on_address_action: Rc::new({
                        let sender = sender.clone();
                        let window_id = id;
                        move |index, email| {
                            sender.input(MailMsg::ComposerAddressAction {
                                index,
                                window_id: Some(window_id),
                                email,
                            })
                        }
                    }),
                    snippets: self.compose_hooks.snippets.clone(),
                }
            },
            {
                let sender = sender.clone();
                move || sender.input(MailMsg::SendComposerWindow(id))
            },
            {
                let sender = sender.clone();
                move |choice| {
                    sender.input(MailMsg::SendWithExtension {
                        choice,
                        window_id: Some(id),
                    })
                }
            },
            {
                let sender = sender.clone();
                move || sender.input(MailMsg::ComposerWindowClosed(id))
            },
        );
        window.widgets.set_draft_slot(DraftSlot::window(id));
        // The Sign and Encrypt switches follow the account's keys, as in the
        // inline composer; the draft keeps its own Sign choice.
        let keys = self.pgp_by_account.get(&draft.account_id).cloned();
        *window.widgets.pgp_state.borrow_mut() = keys.clone();
        // The window was filled before it had the keys, which turned Sign off;
        // the refresh below turns it off again only if the account has no key.
        window.widgets.set_sign_toggle_active(draft.sign);
        refresh_pgp_disclosure(&window.widgets, keys.as_ref());
        window.present();
        if matches!(focus, DetachedComposerFocus::To) {
            focus_composer_to(&window.widgets);
        }
        self.composer_windows.insert(id, window);
        id
    }

    /// [`Self::open_detached_composer`] for a message that has just been
    /// started (a reply or forward): an account that signs everything starts it
    /// signed. A restored draft is opened with the plain method and keeps its own
    /// choice.
    pub(super) fn open_new_detached_composer(
        &mut self,
        draft: ComposeDraft,
        fallback_title: &str,
        sender: &ComponentSender<MailModel>,
        focus: DetachedComposerFocus,
    ) {
        let id = self.open_detached_composer(draft, fallback_title, sender, focus);
        if let Some(window) = self.composer_windows.get(&id) {
            self.apply_signing_default(&window.widgets);
        }
    }

    /// Re-add signature images a recovered body references (autosave drops inline bytes).
    pub(super) fn restore_signature_inlines(&self, draft: &mut ComposeDraft) {
        let Some(signature) = self.signatures.get(&draft.account_id) else {
            return;
        };
        for inline in &signature.inlines {
            let referenced = draft
                .body_text
                .contains(&format!("cid:{}", inline.content_id));
            let present = draft
                .inlines
                .iter()
                .any(|existing| existing.content_id == inline.content_id);
            if referenced && !present {
                draft.inlines.push(inline.clone());
            }
        }
    }
}

/// The account a draft's server copy was left in, when From now names another.
pub(super) fn account_left_by_draft(
    saved_to: Option<AccountId>,
    current: AccountId,
) -> Option<AccountId> {
    saved_to.filter(|account| *account != current)
}

/// Delete this composer's server copy in `account`, if it may have one.
pub(super) fn delete_imap_draft_command(
    account: AccountId,
    imap: &ImapDraftRef,
) -> Option<UiCommand> {
    imap_draft_may_be_on_server(imap).then(|| UiCommand::DeleteImapDraft {
        account,
        folder: imap.folder_id,
        uid: imap.uid,
        message_id: imap.message_id.clone(),
    })
}

/// True when this composer's saved copy is in `folder_id`. A ref that has not
/// heard back from its first save names no folder (`0`) and matches none.
pub(super) fn composer_draft_is_in_folder(imap: &ImapDraftRef, folder_id: FolderId) -> bool {
    imap.folder_id == folder_id
}

pub(super) fn should_retarget_composer_from(
    composer_account: AccountId,
    selected_account: AccountId,
    is_reply_or_forward: bool,
) -> bool {
    !is_reply_or_forward && composer_account != selected_account
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn retarget_new_compose_when_account_changes() {
        let alcedo = AccountId(Uuid::from_u128(1));
        let codeinfusion = AccountId(Uuid::from_u128(2));
        assert!(should_retarget_composer_from(alcedo, codeinfusion, false));
        assert!(!should_retarget_composer_from(alcedo, alcedo, false));
        assert!(!should_retarget_composer_from(alcedo, codeinfusion, true));
    }

    fn draft_ref(folder: i64, uid: u32, message_id: &str) -> ImapDraftRef {
        ImapDraftRef {
            folder_id: FolderId(folder),
            uid,
            uidvalidity: 1,
            message_id: message_id.to_string(),
            last_internaldate: None,
        }
    }

    #[test]
    fn discarding_before_the_first_save_answers_still_deletes_by_message_id() {
        let account = AccountId(Uuid::from_u128(1));
        let in_flight = draft_ref(0, 0, "<session@example.com>");
        let Some(UiCommand::DeleteImapDraft {
            account: target,
            folder,
            uid,
            message_id,
        }) = delete_imap_draft_command(account, &in_flight)
        else {
            panic!("a draft with a Message-ID may already be on the server");
        };
        assert_eq!(target, account);
        assert_eq!((folder, uid), (FolderId(0), 0));
        assert_eq!(message_id, "<session@example.com>");

        assert!(delete_imap_draft_command(account, &draft_ref(9, 42, "")).is_some());
        assert!(delete_imap_draft_command(account, &draft_ref(0, 0, "  ")).is_none());
    }

    #[test]
    fn composer_draft_is_in_the_folder_it_was_saved_to() {
        let drafts = FolderId(72);
        assert!(composer_draft_is_in_folder(
            &draft_ref(72, 869, "<a@b>"),
            drafts
        ));
        assert!(!composer_draft_is_in_folder(
            &draft_ref(73, 869, "<a@b>"),
            drafts
        ));
        assert!(!composer_draft_is_in_folder(
            &draft_ref(0, 0, "<a@b>"),
            drafts
        ));
    }

    #[test]
    fn switching_from_account_retires_the_copy_in_the_old_account() {
        let first = AccountId(Uuid::from_u128(1));
        let second = AccountId(Uuid::from_u128(2));
        assert_eq!(account_left_by_draft(Some(first), second), Some(first));
        assert_eq!(account_left_by_draft(Some(second), second), None);
        assert_eq!(account_left_by_draft(None, second), None);
    }
}

/// The HTML a filled snippet puts into the editor. The placeholders take names
/// and addresses from the recipient, which can come from received mail, so the
/// text is made safe as everything else that enters the editor is.
fn snippet_html_for_editor(filled: &str) -> String {
    alcedo_html::sanitize_compose_html(filled)
}

#[cfg(test)]
mod snippet_html_tests {
    use super::snippet_html_for_editor;

    #[test]
    fn a_recipient_name_in_a_snippet_cannot_bring_markup_that_runs() {
        let filled = "Hi <img src=x onerror=alert(1)><script>alert(2)</script>, thanks";

        let html = snippet_html_for_editor(filled);

        assert!(!html.contains("onerror"), "{html}");
        assert!(!html.contains("<script"), "{html}");
        assert!(html.contains("Hi "), "{html}");
    }
}
