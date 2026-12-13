//! Signatures and snippets in the message being written: which signature
//! goes in, swapping it when the message moves to another account, the
//! "Include signature" switch, and inserting a snippet. The rules themselves
//! are in `signature_rules` and `snippet_rules`; this decides when they apply.
//!
//! A signature is put in only when a new message, a reply or a forward starts,
//! when the account changes, and when the switch is used. A message opened
//! from a draft or taken back after a send keeps the body it had.

use std::collections::{HashMap, HashSet};

use alcedo_core::{
    AccountId, AccountSignature, ComposeFormat, ComposeInline, MAX_COMPOSE_INLINES, Snippet,
    SnippetId,
};
use alcedo_i18n::tr;

use super::composing::{self, Composer};
use super::snippets_prefs;
use super::{AppState, Effect, IntentError, Outcome, notices};
use crate::compose_attachments::referenced_inline_cids_in_text;
use crate::contract::SnippetDto;
use crate::signature_rules::{
    bare_signature_text, fit_pictures, has_text, signed_body, with_room_above,
};
use crate::snippet_rules::{in_menu_order, offers_search, text_to_insert};

/// What the engine told about signatures and snippets.
#[derive(Debug, Default)]
pub(super) struct Signing {
    signatures: HashMap<AccountId, AccountSignature>,
    snippets: Vec<Snippet>,
}

impl Signing {
    pub(super) fn signature_of(&self, account: AccountId) -> Option<&AccountSignature> {
        self.signatures.get(&account)
    }

    /// The snippets as the menu lists them.
    pub(super) fn menu(&self) -> Vec<SnippetDto> {
        in_menu_order(&self.snippets)
            .into_iter()
            .map(|snippet| SnippetDto {
                id: snippet.id,
                name: snippet.name.clone(),
            })
            .collect()
    }

    /// Every snippet, in the engine's order.
    pub(super) fn all(&self) -> &[Snippet] {
        &self.snippets
    }

    pub(super) fn offers_search(&self) -> bool {
        offers_search(self.snippets.len())
    }
}

/// An account's signature arrived, or went. Messages being written keep what
/// they have, as GNOME's do.
pub(super) fn signature_updated(
    state: &mut AppState,
    account: AccountId,
    signature: Option<AccountSignature>,
) {
    let signing = &mut state.composing.signing;
    match signature {
        Some(signature) => signing.signatures.insert(account, signature),
        None => signing.signatures.remove(&account),
    };
}

/// An account was removed: its signature goes with it.
pub(super) fn accounts_changed(state: &mut AppState) {
    let accounts = &state.accounts;
    state
        .composing
        .signing
        .signatures
        .retain(|id, _| accounts.iter().any(|account| account.id == *id));
}

pub(super) fn snippets_updated(state: &mut AppState, snippets: Vec<Snippet>, out: &mut Outcome) {
    state.composing.signing.snippets = snippets;
    composing::patch_every(state, out);
    snippets_prefs::snippets_changed(state, out);
}

/// Put the signature of the account of the message `id` into it, in place of
/// the one it has. The user's text is left as it is.
pub(super) fn resign(state: &mut AppState, id: u32, out: &mut Outcome) {
    let Some((composer, signing)) = state.composing.signing_mut(id) else {
        return;
    };
    let signature = signing.signatures.get(&composer.account);
    // Every signature picture is let go first and the right ones taken again,
    // so a picture of the old account is not kept and none counts twice.
    let all_pictures: HashSet<String> = signing
        .signatures
        .values()
        .flat_map(|signature| signature.inlines.iter().map(|i| i.content_id.clone()))
        .collect();
    // A body with no signature, for an account with none, is left as it is:
    // a "--" line the user wrote is theirs.
    if !composer.has_signature && !has_text(signature) {
        return;
    }
    let mut updated = signed_body(
        &composer.body,
        composer.format,
        signature,
        composer.include_signature,
    );
    if composer.format == ComposeFormat::Html {
        updated = with_room_above(updated);
    }
    composer.parts.forget(&all_pictures);
    composer
        .parts
        .park(&referenced_inline_cids_in_text(composer.format, &updated));
    let room = MAX_COMPOSE_INLINES.saturating_sub(composer.parts.live_inline_count());
    let fitted = fit_pictures(updated, signature, room);
    composer.has_signature = composer.include_signature && has_text(signature);
    composer.bare_signature = if composer.has_signature {
        bare_signature_text(signature, composer.format, true)
    } else {
        String::new()
    };
    let is_new_body = fitted.body != composer.body;
    if is_new_body {
        composer.set_signed_body(fitted.body);
    }
    hold_pictures(composer, fitted.inlines, out);
    if fitted.dropped {
        notices::say_about(
            state,
            id,
            tr!("Signature images were left out because this message already has 10 images.")
                .to_string(),
            out,
        );
    }
    if is_new_body {
        composing::patch(state, id, out);
        composing::changed(state, id, out);
    }
}

/// The signature's `pictures`, which the body shows, are held with the message
/// and given to the page to show.
pub(super) fn hold_pictures(
    composer: &mut Composer,
    pictures: Vec<ComposeInline>,
    out: &mut Outcome,
) {
    if pictures.is_empty() {
        return;
    }
    let shown = referenced_inline_cids_in_text(composer.format, &composer.body);
    let (kept, _) = composer.parts.add_inlines(pictures, &shown);
    if !kept.is_empty() {
        out.effects.push(Effect::StoreInlineImages {
            images: kept.iter().map(composing::cid_inline).collect(),
        });
    }
}

/// The "Include signature" switch was set. The page sent the body first.
pub(super) fn set_included(
    state: &mut AppState,
    id: u32,
    include: bool,
    out: &mut Outcome,
) -> Result<(), IntentError> {
    composing::known(state, id)?.include_signature = include;
    resign(state, id, out);
    composing::patch(state, id, out);
    Ok(())
}

/// A snippet was chosen: its text, made for the message's format, goes to the
/// page, which puts it in at the caret.
pub(super) fn insert_snippet(
    state: &mut AppState,
    id: u32,
    snippet: SnippetId,
    out: &mut Outcome,
) -> Result<(), IntentError> {
    let chosen = state
        .composing
        .signing
        .snippets
        .iter()
        .find(|known| known.id == snippet)
        .cloned()
        .ok_or(IntentError::UnknownSnippet)?;
    let first = composing::known(state, id)?.first_recipient_email();
    let contact = first.as_deref().and_then(|email| {
        state
            .contacts
            .iter()
            .find(|contact| contact.email.eq_ignore_ascii_case(email))
            .cloned()
    });
    let composer = composing::known(state, id)?;
    composer.snippet_text =
        text_to_insert(&chosen, composer.format, first.as_deref(), contact.as_ref());
    composer.snippet_request += 1;
    composing::patch(state, id, out);
    Ok(())
}
