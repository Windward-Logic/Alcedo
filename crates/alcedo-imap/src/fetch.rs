//! UID FETCH operations: envelopes for list sync, flags, message bodies for
//! the reader, attachment sections and header backfills.

use alcedo_core::{
    Address, Error, FolderId, ListUnsubscribe, Result, RoutingHeaders, ServerFlags, ThreadId,
    clean_display_name, decode_mime_header, orphan_thread_id, thread_id_from_root,
    thread_root_token,
};
use async_imap::imap_proto::{BodyStructure, Response, SectionPath};
use async_imap::types::Flag;
use chrono::{DateTime, TimeZone, Utc};
use mail_parser::MessageParser;

use crate::answer::{Refusal, run_and_read};
use crate::client::{ImapClient, ImapServerCaps, format_uid_set};
use crate::decode::{decode_attachment_section_bytes, decode_display_section};
use crate::fetch_item::FetchItem as Fetch;
use crate::message::{
    FetchedAttachment, FullMessage, parse_full_message_owned, parse_list_headers,
    parse_list_headers_from_message, parse_routing_headers, routing_from_message,
    snippet_from_peek, subject_from_header, threading_from_message,
};
use crate::structure::{
    AttachmentSection, DISPLAY_FULL_MAX_BYTES, DisplayPartKind, DisplayPlan, DisplaySection,
    capped_prefix_is_whole_message, plan_display_fetch, prefix_parse_is_complete,
    section_paths_query, structure_boundary, structure_encoded_octets,
    structure_has_file_attachment, structure_has_reaction_candidate,
};

/// Threading, list and routing headers peeked for every listed message.
macro_rules! list_header_fields {
    () => {
        concat!(
            "BODY.PEEK[HEADER.FIELDS (MESSAGE-ID IN-REPLY-TO REFERENCES LIST-UNSUBSCRIBE LIST-UNSUBSCRIBE-POST ",
            "MAIL-REPLY-TO MAIL-FOLLOWUP-TO LIST-POST LIST-ID DELIVERED-TO X-ORIGINAL-TO)]"
        )
    };
}

/// IMAP UID FETCH query for first folder sync (envelope + header peek + text peek).
///
/// Multiple fetch-atts must be parenthesized (RFC 3501). Zoho rejects the bare
/// form with `BAD [CLIENTBUG] syntax: expecting '('`.
///
/// TEXT peek is 32KiB so HTML-only newsletters (large `<style>` blocks before
/// visible copy) still yield a plaintext snippet after tag stripping.
pub const ENVELOPE_FETCH_QUERY: &str = concat!(
    "(FLAGS UID INTERNALDATE RFC822.SIZE ENVELOPE BODYSTRUCTURE ",
    list_header_fields!(),
    " BODY.PEEK[TEXT]<0.32768>)"
);

/// Header-only FETCH used to paint new rows before BODYSTRUCTURE and text peek.
///
/// Those two items are what make a Drafts APPEND take several seconds on a
/// large mailbox. The list only needs flags, envelope, and threading headers
/// to show the row; the full query still runs afterwards for the snippet.
pub const ENVELOPE_META_QUERY: &str = concat!(
    "(FLAGS UID INTERNALDATE RFC822.SIZE ENVELOPE ",
    list_header_fields!(),
    ")"
);

/// Full RFC822 plus `INTERNALDATE` from one UID FETCH.
///
/// Draft open used to SELECT again and FETCH INTERNALDATE separately. One
/// parenthesized query saves those round trips.
const FULL_MESSAGE_WITH_DATE_QUERY: &str = "(BODY.PEEK[] INTERNALDATE)";

/// First-open FETCH: size, structure, headers, and a capped raw prefix.
///
/// The prefix is the entire RFC822 when `RFC822.SIZE` is within
/// [`DISPLAY_FULL_MAX_BYTES`]. Larger messages use it only as a cap so a
/// multi-megabyte attachment is not on the path that paints the reader.
const DISPLAY_PROBE_QUERY: &str =
    "(RFC822.SIZE BODYSTRUCTURE BODY.PEEK[HEADER] BODY.PEEK[]<0.262144>)";

/// The same probe without the raw prefix, for a message already known to be
/// larger than [`DISPLAY_FULL_MAX_BYTES`]: the prefix would be downloaded and
/// then thrown away, because only the text parts are fetched for such mail.
const DISPLAY_PROBE_QUERY_NO_PREFIX: &str = "(RFC822.SIZE BODYSTRUCTURE BODY.PEEK[HEADER])";

const ROUTING_HEADER_FETCH: &str = "(UID BODY.PEEK[HEADER.FIELDS (MAIL-REPLY-TO MAIL-FOLLOWUP-TO LIST-POST LIST-ID DELIVERED-TO X-ORIGINAL-TO)])";

/// Envelope-level data from a first-sync UID FETCH.
#[derive(Clone, Debug)]
pub struct FetchedEnvelope {
    pub uid: u32,
    pub size: u32,
    pub subject: String,
    pub date: DateTime<Utc>,
    pub from: Vec<Address>,
    pub to: Vec<Address>,
    pub cc: Vec<Address>,
    pub reply_to: Vec<Address>,
    pub sender: Vec<Address>,
    pub snippet: String,
    pub seen: bool,
    pub flagged: bool,
    pub answered: bool,
    pub draft: bool,
    /// IMAP `\Deleted`. The message is waiting to be expunged and is not a live draft.
    pub imap_deleted: bool,
    pub has_attachments: bool,
    pub message_id: Option<String>,
    pub in_reply_to: Option<String>,
    pub references: Option<String>,
    pub thread_id: ThreadId,
    pub modseq: Option<u64>,
    pub list_unsubscribe: Option<ListUnsubscribe>,
    pub reaction_candidate: bool,
    pub routing: RoutingHeaders,
}

/// Body bytes and the server receive time from a single UID FETCH.
pub struct FullMessageWithDate {
    pub message: FullMessage,
    pub internaldate: Option<DateTime<Utc>>,
}

/// Body shown on click, plus whether attachment bytes were left on the server.
#[derive(Clone, Debug)]
pub struct DisplayFetch {
    pub message: FullMessage,
    /// True when file or inline parts were not included in `message`.
    pub deferred_rest: bool,
    /// True when structure promises downloadable files but `message.attachments` is empty.
    pub files_pending: bool,
    /// What [`uid_fetch_display_plan`] would return for this UID, from the same
    /// BODYSTRUCTURE. `None` when no structure probe ran.
    pub plan: Option<DisplayPlan>,
}

impl DisplayFetch {
    fn whole(message: FullMessage, plan: DisplayPlan) -> Self {
        Self {
            message,
            deferred_rest: false,
            files_pending: false,
            plan: Some(plan),
        }
    }
}

/// The display plan for a probe answer; a message without structure is `Whole`.
fn display_plan_of(structure: Option<&BodyStructure<'_>>) -> DisplayPlan {
    structure.map_or(DisplayPlan::Whole, plan_display_fetch)
}

/// How a FETCH names its messages.
#[derive(Clone, Copy)]
enum FetchSet<'a> {
    Uids(&'a str),
    Seqs(&'a str),
}

/// What one FETCH returned, and the server's refusal if it ended with one.
struct FetchAnswer<T> {
    label: &'static str,
    items: Vec<T>,
    refusal: Option<Refusal>,
}

impl<T> FetchAnswer<T> {
    /// Every item, or the refusal as an error. For one message, where a
    /// missing item reads as "the message is gone".
    fn whole(self) -> Result<Vec<T>> {
        match self.refusal {
            Some(refusal) => Err(refusal.into_error(self.label)),
            None => Ok(self.items),
        }
    }

    /// What arrived, even when the server refused part of a set (Gmail: "Some
    /// messages could not be FETCHed"): the rest of the folder still syncs, as
    /// before. A refusal with nothing at all is an error.
    fn usable(self) -> Result<Vec<T>> {
        match self.refusal {
            Some(refusal) if self.items.is_empty() => Err(refusal.into_error(self.label)),
            Some(_) => {
                tracing::warn!(
                    kept = self.items.len(),
                    command = self.label,
                    "server refused part of the FETCH set; keeping what arrived"
                );
                Ok(self.items)
            }
            None => Ok(self.items),
        }
    }
}

/// FETCH `set` and keep what `read` returns for each FETCH response, reading
/// the whole answer to its tagged status (see [`crate::answer`]). Stopping
/// early would leave this command's untagged FETCHes to be read as the next
/// command's. `what` names the items in the debug line.
async fn fetch_each<T>(
    client: &mut ImapClient,
    set: FetchSet<'_>,
    query: &str,
    what: &str,
    mut read: impl FnMut(Fetch) -> Option<T>,
) -> Result<FetchAnswer<T>> {
    let (label, ids) = match set {
        FetchSet::Uids(ids) => ("UID FETCH", ids),
        FetchSet::Seqs(ids) => ("FETCH", ids),
    };
    tracing::debug!(ids, what, "wire: {label}");
    let mut items = Vec::new();
    let status = run_and_read(
        client.session_mut(),
        &format!("{label} {ids} {query}"),
        label,
        |response| {
            if !matches!(response.parsed, Response::Fetch(..)) {
                return;
            }
            let item = response.to_owned_response().and_then(Fetch::from_response);
            if let Some(value) = item.and_then(&mut read) {
                items.push(value);
            }
        },
    )
    .await?;
    Ok(FetchAnswer {
        label,
        items,
        refusal: status.err(),
    })
}

/// Build a UID FETCH query using RFC 4551 `CHANGEDSINCE` when CONDSTORE is advertised.
///
/// `CHANGEDSINCE` requires CONDSTORE, not QRESYNC. Gating on QRESYNC forced a full
/// `1:*` envelope refetch on every sync for servers that advertise CONDSTORE only.
fn uid_fetch_query_with_changedsince(
    base_query: &str,
    modseq: Option<u64>,
    caps: &ImapServerCaps,
) -> String {
    match modseq.filter(|_| caps.condstore) {
        Some(modseq) => format!("{base_query} (CHANGEDSINCE {modseq})"),
        None => base_query.to_string(),
    }
}

async fn fetch_envelopes(
    client: &mut ImapClient,
    folder_id: FolderId,
    set: FetchSet<'_>,
    query: &str,
) -> Result<Vec<FetchedEnvelope>> {
    fetch_each(client, set, query, "", |fetch| {
        parse_fetched_envelope(&fetch, folder_id)
    })
    .await?
    .usable()
}

/// UID FETCH envelopes for the given UID set (e.g. `"1:*"` or `"100:200"`).
pub async fn uid_fetch_envelopes(
    client: &mut ImapClient,
    folder_id: FolderId,
    uid_set: &str,
    changed_since_modseq: Option<u64>,
) -> Result<Vec<FetchedEnvelope>> {
    let caps = client.capabilities();
    let query = uid_fetch_query_with_changedsince(ENVELOPE_FETCH_QUERY, changed_since_modseq, caps);
    fetch_envelopes(client, folder_id, FetchSet::Uids(uid_set), &query).await
}

/// Sequence FETCH of envelopes (e.g. `"4901:*"` for the last 100 of a 5000-message mailbox).
pub async fn fetch_envelopes_by_seq(
    client: &mut ImapClient,
    folder_id: FolderId,
    seq_set: &str,
) -> Result<Vec<FetchedEnvelope>> {
    let set = FetchSet::Seqs(seq_set);
    fetch_envelopes(client, folder_id, set, ENVELOPE_FETCH_QUERY).await
}

/// UID FETCH of list metadata only (no BODYSTRUCTURE, no text peek).
pub async fn uid_fetch_envelope_meta(
    client: &mut ImapClient,
    folder_id: FolderId,
    uid_set: &str,
) -> Result<Vec<FetchedEnvelope>> {
    let set = FetchSet::Uids(uid_set);
    fetch_envelopes(client, folder_id, set, ENVELOPE_META_QUERY).await
}

/// Sequence FETCH of list metadata only (no BODYSTRUCTURE, no text peek).
pub async fn fetch_envelope_meta_by_seq(
    client: &mut ImapClient,
    folder_id: FolderId,
    seq_set: &str,
) -> Result<Vec<FetchedEnvelope>> {
    let set = FetchSet::Seqs(seq_set);
    fetch_envelopes(client, folder_id, set, ENVELOPE_META_QUERY).await
}

/// Flags only, for a UID set (`by_uid`) or a message-sequence set.
///
/// With `changed_since` (CONDSTORE) the server returns only messages whose
/// flags changed after that modseq. Far cheaper than re-fetching envelopes,
/// BODYSTRUCTURE and a text peek just to learn that a message was read.
pub async fn fetch_server_flags(
    client: &mut ImapClient,
    set: &str,
    by_uid: bool,
    changed_since_modseq: Option<u64>,
) -> Result<Vec<ServerFlags>> {
    let caps = client.capabilities();
    let query = uid_fetch_query_with_changedsince("(UID FLAGS)", changed_since_modseq, caps);
    let set = if by_uid {
        FetchSet::Uids(set)
    } else {
        FetchSet::Seqs(set)
    };
    fetch_each(client, set, &query, "flags ", |fetch| {
        Some(server_flags_from(fetch.uid?, fetch.flags()))
    })
    .await?
    .usable()
}

fn server_flags_from<'a>(uid: u32, flags: impl Iterator<Item = Flag<'a>>) -> ServerFlags {
    let mut out = ServerFlags {
        uid,
        seen: false,
        flagged: false,
        answered: false,
        draft: false,
        deleted: false,
    };
    for flag in flags {
        match flag {
            Flag::Seen => out.seen = true,
            Flag::Flagged => out.flagged = true,
            Flag::Answered => out.answered = true,
            Flag::Draft => out.draft = true,
            Flag::Deleted => out.deleted = true,
            _ => {}
        }
    }
    out
}

fn internal_date_utc(fetch: &Fetch) -> Option<DateTime<Utc>> {
    fetch.internal_date().map(|date| date.with_timezone(&Utc))
}

impl ImapClient {
    /// The first response for `uid` mapped by `read`. Unsolicited FETCHes for
    /// other messages are skipped; a response without a UID is accepted.
    async fn uid_fetch_first<T>(
        &mut self,
        uid: u32,
        query: &str,
        what: &str,
        read: impl Fn(&Fetch) -> T,
    ) -> Result<Option<T>> {
        let set = uid.to_string();
        let found = fetch_each(self, FetchSet::Uids(&set), query, what, |fetch| {
            fetch.uid.is_none_or(|got| got == uid).then(|| read(&fetch))
        })
        .await?
        .whole()?;
        Ok(found.into_iter().next())
    }

    /// Fetch `INTERNALDATE` for a single UID in the selected mailbox.
    pub async fn uid_fetch_internaldate(&mut self, uid: u32) -> Result<Option<DateTime<Utc>>> {
        let found = self
            .uid_fetch_first(uid, "INTERNALDATE", "INTERNALDATE ", internal_date_utc)
            .await?;
        Ok(found.flatten())
    }

    /// `INTERNALDATE` for every message of `uid_set` in one round trip.
    pub async fn uid_fetch_internaldates(
        &mut self,
        uid_set: &str,
    ) -> Result<Vec<(u32, Option<DateTime<Utc>>)>> {
        let set = FetchSet::Uids(uid_set);
        fetch_each(self, set, "(UID INTERNALDATE)", "INTERNALDATE ", |fetch| {
            Some((fetch.uid?, internal_date_utc(&fetch)))
        })
        .await?
        .usable()
    }

    /// Fetch `(seen, flagged)` for a single UID in the selected mailbox.
    pub async fn uid_fetch_flags(&mut self, uid: u32) -> Result<Option<(bool, bool)>> {
        self.uid_fetch_first(uid, "(FLAGS)", "FLAGS ", |fetch| {
            let flags = server_flags_from(uid, fetch.flags());
            (flags.seen, flags.flagged)
        })
        .await
    }
}

/// `UID FETCH {uid} (BODY.PEEK[] INTERNALDATE)` for OpenMessage.
pub async fn uid_fetch_full_message(client: &mut ImapClient, uid: u32) -> Result<FullMessage> {
    Ok(uid_fetch_full_message_with_date(client, uid).await?.message)
}

/// `UID FETCH {uid} (BODY.PEEK[] INTERNALDATE)`.
pub async fn uid_fetch_full_message_with_date(
    client: &mut ImapClient,
    uid: u32,
) -> Result<FullMessageWithDate> {
    // A stale `BODY[]<0>` probe response carries BODYSTRUCTURE and no
    // INTERNALDATE; requiring this response's shape keeps a 256 KiB prefix
    // from ever being parsed as the whole message.
    let query = FULL_MESSAGE_WITH_DATE_QUERY;
    let fetch = uid_fetch_matching(client, uid, query, is_full_message_response).await?;
    let raw = fetch
        .body()
        .ok_or_else(|| Error::Imap(format!("uid {uid} missing BODY.PEEK[]")))?
        .to_vec();
    let internaldate = internal_date_utc(&fetch);
    Ok(FullMessageWithDate {
        message: parse_full_message_owned(raw)?,
        internaldate,
    })
}

/// `UID FETCH` full bodies for a set of UIDs (reaction peek batches).
pub async fn uid_fetch_full_messages(
    client: &mut ImapClient,
    uids: &[u32],
) -> Result<Vec<(u32, FullMessage)>> {
    let mut wanted = uids.to_vec();
    wanted.sort_unstable();
    wanted.dedup();
    if wanted.is_empty() {
        return Ok(Vec::new());
    }
    let uid_set = format_uid_set(&wanted);
    let set = FetchSet::Uids(&uid_set);
    // Skip unsolicited FETCHes (flag updates, other UIDs) instead of failing,
    // and stale probe answers, which carry BODYSTRUCTURE and only a prefix.
    let bodies = fetch_each(client, set, "BODY.PEEK[]", "reaction bodies ", |fetch| {
        let uid = fetch.uid.filter(|uid| wanted.binary_search(uid).is_ok())?;
        if fetch.bodystructure().is_some() {
            return None;
        }
        Some((uid, fetch.body()?.to_vec()))
    })
    .await?
    .usable()?;
    bodies
        .into_iter()
        .map(|(uid, raw)| Ok((uid, parse_full_message_owned(raw)?)))
        .collect()
}

fn display_probe_query(known_size: Option<u32>) -> &'static str {
    match known_size {
        Some(size) if size > DISPLAY_FULL_MAX_BYTES => DISPLAY_PROBE_QUERY_NO_PREFIX,
        _ => DISPLAY_PROBE_QUERY,
    }
}

/// Fetch enough to paint the reader without downloading every attachment.
///
/// `known_size` is the `RFC822.SIZE` recorded by the list sync, when there is
/// one; a large message then skips the raw prefix it would not use.
#[expect(clippy::too_many_lines)]
pub async fn uid_fetch_display_message(
    client: &mut ImapClient,
    uid: u32,
    known_size: Option<u32>,
) -> Result<DisplayFetch> {
    let query = display_probe_query(known_size);
    let probe = uid_fetch_matching(client, uid, query, is_structure_response).await?;
    let size = probe.size;
    let header = probe.header().unwrap_or_default().to_vec();
    let structure = probe.bodystructure();
    let structure_has_files = structure.is_some_and(structure_has_file_attachment);
    let plan = display_plan_of(structure);
    let leaf_octets = structure.map(structure_encoded_octets);
    let boundary = structure.and_then(structure_boundary);
    // `BODY.PEEK[]<0.N>` stops at N even when RFC822.SIZE is missing or too
    // small. A full window whose BODYSTRUCTURE parts do not fit is a prefix,
    // not the message — parsing it stores a truncated attachment.
    let small_raw = probe
        .body()
        .filter(|raw| capped_prefix_is_whole_message(size, raw.len(), leaf_octets))
        .map(<[u8]>::to_vec);
    drop(probe);

    // A prefix cut inside a part never holds the `--boundary--` closing
    // delimiter, so its base64 would be saved as the file. Anything
    // unverifiable falls through to the full fetch below: an extra round
    // trip, never a corrupt file.
    if let Some(raw) = small_raw
        && let Ok(message) = parse_full_message_owned(raw)
        && message.incomplete_attachments.is_empty()
        && prefix_parse_is_complete(
            boundary.as_deref(),
            &message.raw,
            !message.attachments.is_empty(),
        )
    {
        return Ok(DisplayFetch::whole(message, plan));
    }

    let large = size.is_none_or(|n| n > DISPLAY_FULL_MAX_BYTES);
    let (sections, has_extra) = match &plan {
        DisplayPlan::Parts {
            sections,
            has_extra,
            ..
        } if large => (sections.clone(), *has_extra),
        _ => {
            let message = uid_fetch_full_message(client, uid).await?;
            return Ok(DisplayFetch::whole(message, plan));
        }
    };
    let paths = sections.iter().map(|section| section.path.as_slice());
    let fetched = uid_fetch_sections(client, uid, paths.collect()).await?;
    let (text, html) = decode_display_sections(&fetched, &sections);
    if text.is_empty() && html.is_empty() {
        let message = uid_fetch_full_message(client, uid).await?;
        return Ok(DisplayFetch::whole(message, plan));
    }
    Ok(DisplayFetch {
        message: FullMessage {
            raw: Vec::new(),
            subject: subject_from_header(&header),
            text,
            html,
            list_unsubscribe: parse_list_headers(&header),
            attachments: Vec::new(),
            reaction: None,
            incomplete_attachments: Vec::new(),
        },
        deferred_rest: has_extra,
        files_pending: structure_has_files,
        plan: Some(plan),
    })
}

/// Structure-only probe so a follow-up download can skip plain messages.
pub async fn uid_fetch_display_plan(client: &mut ImapClient, uid: u32) -> Result<DisplayPlan> {
    let fetch = uid_fetch_matching(client, uid, "BODYSTRUCTURE", is_structure_response).await?;
    Ok(display_plan_of(fetch.bodystructure()))
}

fn fetched_section<'a>(fetch: &'a Fetch, path: &[u32]) -> Option<&'a [u8]> {
    fetch.section(&SectionPath::Part(path.to_vec(), None))
}

/// `UID FETCH {uid} (BODY.PEEK[p1] BODY.PEEK[p2] …)`, matched on the first section.
async fn uid_fetch_sections(
    client: &mut ImapClient,
    uid: u32,
    paths: Vec<&[u32]>,
) -> Result<Fetch> {
    let first = paths.first().copied();
    let query = section_paths_query(paths.iter().copied());
    uid_fetch_matching(client, uid, &query, |fetch| has_first_section(fetch, first)).await
}

fn decode_display_sections(fetch: &Fetch, sections: &[DisplaySection]) -> (String, String) {
    let mut text = String::new();
    let mut html = String::new();
    for section in sections {
        let Some(bytes) = fetched_section(fetch, &section.path) else {
            continue;
        };
        let target = match section.kind {
            DisplayPartKind::Plain => &mut text,
            DisplayPartKind::Html => &mut html,
        };
        if target.is_empty() {
            *target = decode_display_section(bytes, section);
        }
    }
    (text, html)
}

/// Fetch attachment part bytes by IMAP section after the text body is on screen.
pub async fn uid_fetch_attachment_sections(
    client: &mut ImapClient,
    uid: u32,
    sections: &[AttachmentSection],
) -> Result<Vec<FetchedAttachment>> {
    if sections.is_empty() {
        return Ok(Vec::new());
    }
    let paths = sections.iter().map(|section| section.path.as_slice());
    let fetched = uid_fetch_sections(client, uid, paths.collect()).await?;
    let mut attachments = Vec::new();
    for section in sections {
        let required = section_requires_bytes(section);
        let Some(bytes) = fetched_section(&fetched, &section.path) else {
            if required {
                let path = &section.path;
                return Err(Error::Imap(format!("uid {uid} section {path:?} missing")));
            }
            continue;
        };
        // Never store a part we could not decode completely: the caller
        // falls back to a full-message fetch, and the user sees an error
        // instead of a corrupt file.
        let decoded = decode_attachment_section_bytes(bytes, section).map_err(|err| {
            let (path, name) = (&section.path, &section.filename);
            Error::Imap(format!("uid {uid} section {path:?} ({name}): {err}"))
        })?;
        if decoded.is_empty() {
            if required {
                let path = &section.path;
                return Err(Error::Imap(format!(
                    "uid {uid} section {path:?} decoded empty"
                )));
            }
            continue;
        }
        attachments.push(FetchedAttachment {
            filename: section.filename.clone(),
            cid: section.cid.clone(),
            bytes: decoded,
            content_type: (section.mime_type.clone(), section.mime_subtype.clone()),
            disposition_attachment: section.disposition_attachment,
        });
    }
    if attachments.is_empty() {
        return Err(Error::Imap(format!(
            "uid {uid} missing attachment sections"
        )));
    }
    Ok(attachments)
}

fn section_requires_bytes(section: &AttachmentSection) -> bool {
    ["video", "audio", "application"]
        .iter()
        .any(|ty| section.mime_type.eq_ignore_ascii_case(ty))
}

/// `UID FETCH {uid} {query}` returning the response for `uid` that has the
/// shape `wanted` expects, after draining the whole response stream.
///
/// The answer holds every untagged FETCH until the tagged completion,
/// including unsolicited flag updates and responses left over from an
/// earlier command that timed out. Taking the first item (and dropping the
/// stream) let a stale `BODY[]<0.262144>` probe prefix be parsed as the
/// full message; the truncated base64 attachment was then stored and saved
/// as the "file".
async fn uid_fetch_matching(
    client: &mut ImapClient,
    uid: u32,
    query: &str,
    wanted: impl Fn(&Fetch) -> bool,
) -> Result<Fetch> {
    let set = uid.to_string();
    let responses = fetch_each(client, FetchSet::Uids(&set), query, "", Some)
        .await?
        .whole()?;
    let (found, ignored) = select_fetch_response(responses, uid, wanted);
    if ignored > 0 {
        tracing::debug!(
            uid,
            ignored,
            query,
            "UID FETCH: skipped unrelated FETCH responses"
        );
    }
    found.ok_or_else(|| Error::Imap(format!("no matching FETCH response for uid {uid}")))
}

/// The parts of a FETCH response that decide whether it answers our
/// command. A trait so the selection rules are unit-testable without a
/// server (`async_imap::types::Fetch` cannot be built outside the crate).
pub(crate) trait FetchShape {
    fn response_uid(&self) -> Option<u32>;
    fn has_body(&self) -> bool;
    fn has_bodystructure(&self) -> bool;
    fn has_internal_date(&self) -> bool;
    fn has_section(&self, path: &[u32]) -> bool;
}

impl FetchShape for Fetch {
    fn response_uid(&self) -> Option<u32> {
        self.uid
    }
    fn has_body(&self) -> bool {
        self.body().is_some()
    }
    fn has_bodystructure(&self) -> bool {
        self.bodystructure().is_some()
    }
    fn has_internal_date(&self) -> bool {
        self.internal_date().is_some()
    }
    fn has_section(&self, path: &[u32]) -> bool {
        fetched_section(self, path).is_some()
    }
}

/// First response for `uid` that satisfies `wanted`, plus how many were
/// skipped. UID FETCH responses must carry UID (RFC 3501 §6.4.8); a missing
/// one is accepted only because `wanted` also checks the response shape.
pub(crate) fn select_fetch_response<F: FetchShape>(
    responses: Vec<F>,
    uid: u32,
    wanted: impl Fn(&F) -> bool,
) -> (Option<F>, usize) {
    let total = responses.len();
    let found = responses
        .into_iter()
        .find(|fetch| fetch.response_uid().is_none_or(|got| got == uid) && wanted(fetch));
    let ignored = total - usize::from(found.is_some());
    (found, ignored)
}

/// `(BODY.PEEK[] INTERNALDATE)` answer. A display probe answer also has a
/// `BODY[]` (only the first 256 KiB) but carries BODYSTRUCTURE and no
/// INTERNALDATE, so it can never pass as the whole message.
pub(crate) fn is_full_message_response<F: FetchShape>(fetch: &F) -> bool {
    fetch.has_body() && fetch.has_internal_date() && !fetch.has_bodystructure()
}

/// Display probe or structure-only answer.
pub(crate) fn is_structure_response<F: FetchShape>(fetch: &F) -> bool {
    fetch.has_bodystructure()
}

/// Section fetch answer: carries the first requested section.
pub(crate) fn has_first_section<F: FetchShape>(fetch: &F, first: Option<&[u32]>) -> bool {
    first.is_none_or(|path| fetch.has_section(path))
}

/// `UID RFC822.SIZE` for messages whose stored size is still unknown.
pub async fn uid_fetch_rfc822_sizes(
    client: &mut ImapClient,
    uid_set: &str,
) -> Result<Vec<(u32, u32)>> {
    let set = FetchSet::Uids(uid_set);
    fetch_each(client, set, "(UID RFC822.SIZE)", "RFC822.SIZE ", |fetch| {
        Some((fetch.uid?, fetch.size.unwrap_or(0)))
    })
    .await?
    .usable()
}

/// Reply-To and Sender from ENVELOPE only (no body structure or text peek).
pub async fn uid_fetch_reply_headers(
    client: &mut ImapClient,
    uid_set: &str,
) -> Result<Vec<(u32, Vec<Address>, Vec<Address>)>> {
    let set = FetchSet::Uids(uid_set);
    fetch_each(client, set, "(UID ENVELOPE)", "reply headers ", |fetch| {
        let envelope = fetch.envelope()?;
        let reply_to = imap_envelope_addresses(envelope.reply_to.as_deref());
        Some((
            fetch.uid?,
            reply_to,
            imap_envelope_addresses(envelope.sender.as_deref()),
        ))
    })
    .await?
    .usable()
}

/// Reply routing headers for cached rows fetched before they were stored.
pub async fn uid_fetch_routing_headers(
    client: &mut ImapClient,
    uid_set: &str,
) -> Result<Vec<(u32, RoutingHeaders)>> {
    let set = FetchSet::Uids(uid_set);
    fetch_each(
        client,
        set,
        ROUTING_HEADER_FETCH,
        "routing headers ",
        |fetch| {
            let routing = parse_routing_headers(fetch.header().unwrap_or_default());
            Some((fetch.uid?, routing))
        },
    )
    .await?
    .usable()
}

/// BODYSTRUCTURE-only UID FETCH for Sent attachment-flag backfill.
pub async fn uid_fetch_attachment_flags(
    client: &mut ImapClient,
    uid_set: &str,
) -> Result<Vec<(u32, bool)>> {
    let set = FetchSet::Uids(uid_set);
    fetch_each(
        client,
        set,
        "(UID BODYSTRUCTURE)",
        "attachment flags ",
        |fetch| {
            let has_files = fetch
                .bodystructure()
                .is_some_and(structure_has_file_attachment);
            Some((fetch.uid?, has_files))
        },
    )
    .await?
    .usable()
}

fn parse_fetched_envelope(fetch: &Fetch, folder_id: FolderId) -> Option<FetchedEnvelope> {
    let uid = fetch.uid?;
    let envelope = fetch.envelope()?;
    let flags = server_flags_from(uid, fetch.flags());
    // One header parse feeds threading, list and routing fields.
    let header_msg = MessageParser::default().parse_headers(fetch.header().unwrap_or_default());
    let (message_id, in_reply_to, references) = header_msg
        .as_ref()
        .map(threading_from_message)
        .unwrap_or_default();
    let thread_id = thread_id_from_headers(
        folder_id,
        uid,
        message_id.as_deref(),
        in_reply_to.as_deref(),
        references.as_deref(),
    );
    let structure = fetch.bodystructure();
    let reaction_candidate = in_reply_to_is_single_id(in_reply_to.as_deref())
        && structure.is_some_and(structure_has_reaction_candidate);
    let subject = envelope
        .subject
        .as_ref()
        .map(|subject| decode_mime_header(&String::from_utf8_lossy(subject)))
        .unwrap_or_default();
    let header_date = envelope.date.as_deref().and_then(parse_imap_envelope_date);

    Some(FetchedEnvelope {
        uid,
        size: fetch.size.unwrap_or(0),
        subject,
        date: pick_envelope_date(header_date, internal_date_utc(fetch)),
        from: imap_envelope_addresses(envelope.from.as_deref()),
        to: imap_envelope_addresses(envelope.to.as_deref()),
        cc: imap_envelope_addresses(envelope.cc.as_deref()),
        reply_to: imap_envelope_addresses(envelope.reply_to.as_deref()),
        sender: imap_envelope_addresses(envelope.sender.as_deref()),
        snippet: snippet_from_peek(fetch.text().unwrap_or_default()),
        seen: flags.seen,
        flagged: flags.flagged,
        answered: flags.answered,
        draft: flags.draft,
        imap_deleted: flags.deleted,
        has_attachments: structure.is_some_and(structure_has_file_attachment),
        message_id,
        in_reply_to,
        references,
        thread_id,
        modseq: fetch.modseq,
        list_unsubscribe: header_msg
            .as_ref()
            .and_then(parse_list_headers_from_message),
        reaction_candidate,
        routing: header_msg
            .as_ref()
            .map(routing_from_message)
            .unwrap_or_default(),
    })
}

fn thread_id_from_headers(
    folder_id: FolderId,
    uid: u32,
    message_id: Option<&str>,
    in_reply_to: Option<&str>,
    references: Option<&str>,
) -> ThreadId {
    match thread_root_token(message_id, in_reply_to, references) {
        Some(token) => thread_id_from_root(&token),
        None => orphan_thread_id(folder_id, uid),
    }
}

fn in_reply_to_is_single_id(in_reply_to: Option<&str>) -> bool {
    in_reply_to
        .map(str::trim)
        .is_some_and(|value| !value.is_empty() && !value.contains(char::is_whitespace))
}

fn imap_envelope_addresses(
    addrs: Option<&[async_imap::imap_proto::types::Address<'_>]>,
) -> Vec<Address> {
    addrs
        .unwrap_or_default()
        .iter()
        .filter_map(imap_addr_to_core)
        .collect()
}

fn imap_addr_to_core(addr: &async_imap::imap_proto::types::Address<'_>) -> Option<Address> {
    let mailbox = String::from_utf8_lossy(addr.mailbox.as_ref()?);
    let host = String::from_utf8_lossy(addr.host.as_ref()?);
    let name = addr
        .name
        .as_ref()
        .map(|name| clean_display_name(&String::from_utf8_lossy(name)))
        .filter(|name| !name.is_empty());
    Some(Address {
        name,
        email: format!("{mailbox}@{host}"),
    })
}

/// The message's `Date`, else the server receive time. `Utc::now()` is the
/// last resort: it changes on every re-fetch and floats the row to the top.
fn pick_envelope_date(
    header: Option<DateTime<Utc>>,
    internal: Option<DateTime<Utc>>,
) -> DateTime<Utc> {
    header.or(internal).unwrap_or_else(Utc::now)
}

fn parse_imap_envelope_date(bytes: &[u8]) -> Option<DateTime<Utc>> {
    let text = String::from_utf8_lossy(bytes);
    let text = text.trim();
    if let Ok(date) = DateTime::parse_from_rfc2822(text) {
        return Some(date.with_timezone(&Utc));
    }
    mail_parser::DateTime::parse_rfc822(text).map(|date| {
        Utc.timestamp_opt(date.to_timestamp(), 0)
            .single()
            .unwrap_or_else(Utc::now)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use alcedo_core::{sentinel_thread_id, thread_id_from_root};

    #[test]
    fn known_large_messages_skip_the_raw_prefix() {
        assert!(display_probe_query(None).contains("BODY.PEEK[]<0.262144>"));
        assert!(display_probe_query(Some(1_000)).contains("BODY.PEEK[]<0.262144>"));
        assert!(
            display_probe_query(Some(DISPLAY_FULL_MAX_BYTES)).contains("BODY.PEEK[]<0.262144>"),
            "a message that fits the cap still wants the one-round-trip prefix"
        );
        let large = display_probe_query(Some(DISPLAY_FULL_MAX_BYTES + 1));
        assert!(large.contains("BODYSTRUCTURE") && large.contains("BODY.PEEK[HEADER]"));
        assert!(!large.contains("BODY.PEEK[]"));
    }

    #[test]
    fn thread_id_is_stable() {
        let a = thread_id_from_root("<abc@example.com>");
        let b = thread_id_from_root("<abc@example.com>");
        assert_eq!(a, b);
    }

    #[test]
    fn references_first_token_wins() {
        let folder = FolderId(1);
        let a = thread_id_from_headers(
            folder,
            1,
            Some("<child@example.com>"),
            Some("<parent@example.com>"),
            Some("<root@example.com> <other@example.com>"),
        );
        let b = thread_id_from_root("<root@example.com>");
        assert_eq!(a, b);
    }

    #[test]
    fn in_reply_to_used_when_references_missing() {
        let folder = FolderId(1);
        let a = thread_id_from_headers(
            folder,
            1,
            Some("<child@example.com>"),
            Some("<parent@example.com>"),
            None,
        );
        let b = thread_id_from_root("<parent@example.com>");
        assert_eq!(a, b);
    }

    #[test]
    fn message_id_used_when_no_thread_headers() {
        let folder = FolderId(1);
        let a = thread_id_from_headers(folder, 1, Some("<solo@example.com>"), None, None);
        let b = thread_id_from_root("<solo@example.com>");
        assert_eq!(a, b);
    }

    #[test]
    fn two_orphans_do_not_share_thread_id() {
        let folder = FolderId(1);
        let a = thread_id_from_headers(folder, 1, None, None, None);
        let b = thread_id_from_headers(folder, 2, None, None, None);
        assert_ne!(a, b);
        assert_ne!(a, sentinel_thread_id());
    }

    #[test]
    fn decode_mime_subject_from_envelope_bytes() {
        let raw = "=?UTF-8?Q?New_announcement:_BACK_TO?= =?UTF-8?Q?_SCHOOL_BASH?=";
        assert_eq!(
            decode_mime_header(raw),
            "New announcement: BACK TO SCHOOL BASH"
        );
    }

    #[test]
    fn envelope_fetch_query_is_parenthesized() {
        assert!(
            ENVELOPE_FETCH_QUERY.starts_with('(') && ENVELOPE_FETCH_QUERY.ends_with(')'),
            "multi-att FETCH queries must be parenthesized for strict servers"
        );
        assert!(ENVELOPE_FETCH_QUERY.contains("BODYSTRUCTURE"));
        assert!(ENVELOPE_FETCH_QUERY.contains("INTERNALDATE"));
        assert!(ENVELOPE_META_QUERY.contains("INTERNALDATE"));
        assert!(ENVELOPE_FETCH_QUERY.contains("LIST-UNSUBSCRIBE"));
        assert!(ENVELOPE_FETCH_QUERY.contains("LIST-UNSUBSCRIBE-POST"));
        assert!(
            ENVELOPE_FETCH_QUERY.contains("BODY.PEEK[TEXT]<0.32768>"),
            "HTML-only mail needs more than 4KiB to skip <style> before visible copy"
        );
    }

    #[test]
    fn server_flags_map_system_flags_and_ignore_keywords() {
        use async_imap::types::Flag;
        let flags = server_flags_from(
            7,
            [
                Flag::Seen,
                Flag::Answered,
                Flag::Deleted,
                Flag::Custom("$Junk".into()),
            ]
            .into_iter(),
        );
        assert_eq!(
            flags,
            ServerFlags {
                uid: 7,
                seen: true,
                flagged: false,
                answered: true,
                draft: false,
                deleted: true,
            }
        );
        assert!(!server_flags_from(8, std::iter::empty()).seen);
    }

    #[test]
    fn envelope_date_prefers_header_then_internaldate() {
        let header = Utc.timestamp_opt(1_700_000_000, 0).unwrap();
        let internal = Utc.timestamp_opt(1_700_000_500, 0).unwrap();
        assert_eq!(pick_envelope_date(Some(header), Some(internal)), header);
        assert_eq!(pick_envelope_date(None, Some(internal)), internal);
        let now = Utc::now();
        let fallback = pick_envelope_date(None, None);
        assert!(fallback >= now && fallback - now < chrono::Duration::seconds(5));
    }

    #[test]
    fn envelope_meta_query_skips_slow_body_items() {
        assert!(
            ENVELOPE_META_QUERY.starts_with('(') && ENVELOPE_META_QUERY.ends_with(')'),
            "multi-att FETCH queries must be parenthesized for strict servers"
        );
        assert!(ENVELOPE_META_QUERY.contains("ENVELOPE"));
        assert!(ENVELOPE_META_QUERY.contains("LIST-UNSUBSCRIBE"));
        assert!(!ENVELOPE_META_QUERY.contains("BODYSTRUCTURE"));
        assert!(!ENVELOPE_META_QUERY.contains("BODY.PEEK[TEXT]"));
        assert!(
            FULL_MESSAGE_WITH_DATE_QUERY.starts_with('(')
                && FULL_MESSAGE_WITH_DATE_QUERY.ends_with(')')
        );
        assert!(FULL_MESSAGE_WITH_DATE_QUERY.contains("BODY.PEEK[]"));
        assert!(FULL_MESSAGE_WITH_DATE_QUERY.contains("INTERNALDATE"));
    }

    #[derive(Debug, PartialEq)]
    struct FakeFetch {
        uid: Option<u32>,
        body: bool,
        structure: bool,
        date: bool,
        sections: Vec<Vec<u32>>,
    }

    impl FetchShape for FakeFetch {
        fn response_uid(&self) -> Option<u32> {
            self.uid
        }
        fn has_body(&self) -> bool {
            self.body
        }
        fn has_bodystructure(&self) -> bool {
            self.structure
        }
        fn has_internal_date(&self) -> bool {
            self.date
        }
        fn has_section(&self, path: &[u32]) -> bool {
            self.sections.iter().any(|p| p == path)
        }
    }

    fn fake(uid: Option<u32>, body: bool, structure: bool, date: bool) -> FakeFetch {
        FakeFetch {
            uid,
            body,
            structure,
            date,
            sections: Vec::new(),
        }
    }

    /// Regression: a leftover probe response (`BODY[]<0>` + BODYSTRUCTURE)
    /// for the same UID arrives ahead of the real full-message answer.
    #[test]
    fn full_fetch_skips_stale_probe_response() {
        let responses = vec![
            fake(Some(911), true, true, false),
            fake(Some(911), true, false, true),
        ];
        let (found, ignored) = select_fetch_response(responses, 911, is_full_message_response);
        assert_eq!(found, Some(fake(Some(911), true, false, true)));
        assert_eq!(ignored, 1);
    }

    #[test]
    fn full_fetch_never_accepts_probe_prefix_alone() {
        let responses = vec![fake(Some(911), true, true, false)];
        let (found, _) = select_fetch_response(responses, 911, is_full_message_response);
        assert_eq!(found, None);
    }

    #[test]
    fn fetch_selection_skips_other_uids_and_flag_updates() {
        let responses = vec![
            fake(Some(7), true, false, true),
            fake(Some(911), false, false, false),
            fake(Some(911), true, false, true),
        ];
        let (found, ignored) = select_fetch_response(responses, 911, is_full_message_response);
        assert_eq!(found.and_then(|f| f.uid), Some(911));
        assert_eq!(ignored, 2);
    }

    #[test]
    fn section_fetch_requires_requested_section() {
        let mut stale = fake(Some(5), true, true, false);
        stale.sections = vec![vec![1]];
        let mut wanted = fake(Some(5), false, false, false);
        wanted.sections = vec![vec![3]];
        let path = vec![3u32];
        let (found, _) = select_fetch_response(vec![stale, wanted], 5, |f| {
            has_first_section(f, Some(path.as_slice()))
        });
        assert_eq!(found.map(|f| f.sections), Some(vec![vec![3]]));
    }

    #[test]
    fn imap_addr_to_core_parses_mailbox_and_host() {
        use async_imap::imap_proto::types::Address;
        let addr = Address {
            name: Some(b"Carter St.Clair".as_slice().into()),
            mailbox: Some(b"test".as_slice().into()),
            host: Some(b"codeinfusion.com".as_slice().into()),
            adl: None,
        };
        let parsed = imap_addr_to_core(&addr).expect("parse");
        assert_eq!(parsed.name.as_deref(), Some("Carter St.Clair"));
        assert_eq!(parsed.email, "test@codeinfusion.com");

        let missing_host = Address {
            name: None,
            mailbox: Some(b"test".as_slice().into()),
            host: None,
            adl: None,
        };
        assert!(imap_addr_to_core(&missing_host).is_none());
    }

    #[test]
    fn condstore_query_appends_changedsince() {
        let caps = ImapServerCaps {
            condstore: true,
            ..ImapServerCaps::default()
        };
        let q = uid_fetch_query_with_changedsince("(FLAGS UID)", Some(42), &caps);
        assert_eq!(q, "(FLAGS UID) (CHANGEDSINCE 42)");
    }

    #[test]
    fn without_condstore_changedsince_is_skipped() {
        let caps = ImapServerCaps::default();
        let q = uid_fetch_query_with_changedsince("(FLAGS UID)", Some(42), &caps);
        assert_eq!(q, "(FLAGS UID)");
    }
}
