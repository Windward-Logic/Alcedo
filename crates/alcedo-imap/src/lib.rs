//! IMAP client (P6).
//!
//! `client` owns the session and every non-FETCH command, `fetch` the FETCH
//! commands. `structure`, `message` and `decode` are pure: they interpret
//! BODYSTRUCTURE, RFC822 bytes and transfer encodings without I/O.

#![cfg_attr(not(test), deny(clippy::too_many_lines))]

mod answer;
mod client;
mod decode;
mod fetch;
mod fetch_item;
mod idle;
mod message;
#[cfg(any(test, feature = "test-support"))]
pub mod scripted_server;
mod structure;
#[cfg(test)]
mod test_support;
mod tls;
mod xoauth2;

pub use alcedo_core::attachment_bytes_are_undecoded_base64;
pub use client::{
    AppendedMail, ImapAuth, ImapClient, ImapConnectOptions, ImapServerCaps, ListedFolder,
    MailboxStatus, SelectedMailbox, format_uid_set_chunks, imap_header_message_id_search,
    imap_quoted_astring, imap_search_before_inclusive,
};
pub use fetch::{
    DisplayFetch, FetchedEnvelope, FullMessageWithDate, fetch_envelope_meta_by_seq,
    fetch_envelopes_by_seq, fetch_server_flags, uid_fetch_attachment_flags,
    uid_fetch_attachment_sections, uid_fetch_display_message, uid_fetch_display_plan,
    uid_fetch_envelope_meta, uid_fetch_envelopes, uid_fetch_full_message,
    uid_fetch_full_message_with_date, uid_fetch_full_messages, uid_fetch_reply_headers,
    uid_fetch_rfc822_sizes, uid_fetch_routing_headers,
};
pub use idle::{IdleNotification, IdleSession, IdleWaitResult};
pub use message::{
    FetchedAttachment, FullMessage, compose_draft_from_full_message, parse_full_message,
};
pub use structure::{
    AttachmentSection, DISPLAY_FULL_MAX_BYTES, DisplayPartKind, DisplayPlan, DisplaySection,
};
pub use tls::{ImapTransport, connect_tcp, upgrade_to_tls};
