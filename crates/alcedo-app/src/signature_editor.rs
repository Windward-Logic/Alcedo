//! The signature dialog's rules, without GTK: GNOME's `signature_dialog.rs`
//! as plain code. The page's editor sends what is typed; nothing it sends is
//! kept or shown before it is cleaned here (`sanitize_signature_html`, with
//! the signature's own pictures as the only ones allowed).
//!
//! - The first HTML shown is the saved signature, plain text and Markdown
//!   turned into HTML first (GNOME's `initial_signature_source`).
//! - Under the editor, the signature as a plain-text mail would carry it.
//! - Save makes an HTML signature that keeps the pictures it still shows, in
//!   the order they were added, and passes core's `AccountSignature::validate`.
//! - "Insert image" adds pictures while the signature shows fewer than ten.

use std::collections::HashMap;

use alcedo_core::{AccountId, AccountSignature, ComposeFormat, ComposeInline, MAX_COMPOSE_INLINES};
use alcedo_html::{
    cid_imgs_for_display, cid_imgs_for_send, render_signature_for_format, sanitize_signature_html,
    signature_plain_mail_preview,
};

use crate::compose_attachments::referenced_inline_cids_in_text;
use crate::compose_parts::sha256_of;

/// The signature being edited.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SignatureDraft {
    account: AccountId,
    /// The signature's pictures, in the order they were added.
    pictures: Vec<ComposeInline>,
    /// The HTML as kept: cleaned, pictures named `cid:<content id>`.
    html: String,
}

impl SignatureDraft {
    /// The dialog of `account`, opening on its saved `signature`.
    pub fn open(account: AccountId, signature: Option<&AccountSignature>) -> Self {
        let pictures = signature.map(|s| s.inlines.clone()).unwrap_or_default();
        let mut draft = Self {
            account,
            pictures,
            html: String::new(),
        };
        if let Some(signature) = signature {
            draft.html =
                draft.cleaned(&render_signature_for_format(signature, ComposeFormat::Html));
        }
        draft
    }

    /// What the editor sent, as it holds it (pictures by address, with their
    /// `data-cid`): kept cleaned.
    pub fn take_typed(&mut self, html: &str) {
        self.html = self.cleaned(&cid_imgs_for_send(html));
    }

    /// The HTML for the editor: cleaned, its pictures shown by address.
    pub fn html_for_editor(&self) -> String {
        let shas: HashMap<String, String> = self
            .pictures
            .iter()
            .map(|picture| (picture.content_id.clone(), sha256_of(&picture.bytes)))
            .collect();
        cid_imgs_for_display(&self.html, &shas)
    }

    /// The signature as a plain-text mail carries it (GNOME's preview).
    pub fn plain_preview(&self) -> String {
        signature_plain_mail_preview(&self.html)
    }

    /// The pictures the signature may show.
    pub fn pictures(&self) -> &[ComposeInline] {
        &self.pictures
    }

    /// Pictures picked for the signature. Those it can show come back, to be
    /// put in at the editor's caret; the flag says some did not fit (a
    /// signature shows ten at most). A picture it has already takes no room.
    pub fn add_pictures(&mut self, pictures: Vec<ComposeInline>) -> (Vec<ComposeInline>, bool) {
        let shown = referenced_inline_cids_in_text(ComposeFormat::Html, &self.html).len();
        let mut room = MAX_COMPOSE_INLINES.saturating_sub(shown);
        let mut accepted = Vec::new();
        let mut left_out = false;
        for picture in pictures {
            let is_own = self
                .pictures
                .iter()
                .any(|own| own.content_id == picture.content_id);
            if is_own {
                accepted.push(picture);
            } else if room > 0 {
                room -= 1;
                self.pictures.push(picture.clone());
                accepted.push(picture);
            } else {
                left_out = true;
            }
        }
        (accepted, left_out)
    }

    /// The signature Save sends, or core's words for why not.
    pub fn to_signature(&self) -> Result<AccountSignature, &'static str> {
        let shown = referenced_inline_cids_in_text(ComposeFormat::Html, &self.html);
        let signature = AccountSignature {
            account_id: self.account,
            format: ComposeFormat::Html,
            body: self.html.clone(),
            inlines: self
                .pictures
                .iter()
                .filter(|picture| shown.contains(&picture.content_id))
                .cloned()
                .collect(),
        };
        signature.validate()?;
        Ok(signature)
    }

    fn cleaned(&self, html: &str) -> String {
        let own: Vec<String> = self
            .pictures
            .iter()
            .map(|picture| picture.content_id.clone())
            .collect();
        sanitize_signature_html(html, &own)
    }
}

#[cfg(test)]
mod tests;
