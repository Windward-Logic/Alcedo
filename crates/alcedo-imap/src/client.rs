//! IMAP connection: connect, login, folders, SELECT, UID STORE/MOVE/EXPUNGE, APPEND, IDLE entry.

use alcedo_core::{Error, Result, SpecialUse};
use async_imap::{
    self, Client, Session,
    imap_proto::{self, Response, Status},
    types::{Capabilities, Name, NameAttribute},
};
use chrono::NaiveDate;
use futures::{Stream, StreamExt};
use tokio::io::AsyncWriteExt;
use tracing::{debug, warn};

use crate::tls::{self, ImapTransport};
use crate::xoauth2::Xoauth2Authenticator;

/// Upper bound for greeting, LOGIN/AUTHENTICATE and the first CAPABILITY.
const LOGIN_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(45);
/// Most UIDs per STORE/COPY command, so a command line stays well under server limits.
const UID_CHUNK: usize = 250;
const DELETED_ADD: &str = "+FLAGS.SILENT (\\Deleted)";
const DELETED_REMOVE: &str = "-FLAGS.SILENT (\\Deleted)";

/// Wraps a protocol failure as `Error::Imap("{context}: {err}")`.
pub(crate) trait ImapContext<T> {
    fn imap_ctx(self, context: impl FnOnce() -> String) -> Result<T>;
}

impl<T, E: std::fmt::Display> ImapContext<T> for std::result::Result<T, E> {
    fn imap_ctx(self, context: impl FnOnce() -> String) -> Result<T> {
        self.map_err(|err| Error::Imap(format!("{}: {err}", context())))
    }
}

/// [`ImapContext::imap_ctx`] for a command on named folders: the text names
/// the command only (see [`folder_error`]).
pub(crate) trait ImapFolderContext<T> {
    fn imap_folder_ctx(self, command: &str, folders: &[&str]) -> Result<T>;
}

impl<T> ImapFolderContext<T> for async_imap::error::Result<T> {
    fn imap_folder_ctx(self, command: &str, folders: &[&str]) -> Result<T> {
        self.map_err(|err| folder_error(command, folders, &err))
    }
}

/// What stands in an error text for a folder name the server repeated.
const FOLDER_PLACEHOLDER: &str = "<folder>";

/// `Error::Imap("{command}: {err}")` for a failed command on `folders`.
///
/// Folder names are private: error texts reach warn-level logs and the
/// window, so the names go to a debug line only. Only the server's own
/// answer (`NO`, `BAD`) can repeat a name, so only that is redacted (see
/// [`refusal_error`]); a transport error keeps every word, for the matchers
/// that read them (`looks_like_network_failure`, `is_recoverable_disconnect`).
fn folder_error(command: &str, folders: &[&str], err: &async_imap::error::Error) -> Error {
    use async_imap::error::Error as ImapError;
    if matches!(err, ImapError::No(_) | ImapError::Bad(_)) {
        return refusal_error(command, folders, &err.to_string());
    }
    debug!(command, ?folders, error = %err, "wire: folder command failed");
    Error::Imap(format!("{command}: {err}"))
}

/// `Error::Imap("{command}: {answer}")` for a server's refusal of a command
/// on `folders`. Servers repeat the name in their answer (Dovecot: "Mailbox
/// doesn't exist: Taxes"), so each copy is replaced; the server's own words
/// stay, for the matchers that read them (the "name gone" check of a rename).
fn refusal_error(command: &str, folders: &[&str], answer: &str) -> Error {
    debug!(
        command,
        ?folders,
        answer,
        "wire: server refused a folder command"
    );
    let answer = redact_folder_names(answer, folders);
    Error::Imap(format!("{command}: {answer}"))
}

/// `text` with every copy of each name in `names` replaced by
/// [`FOLDER_PLACEHOLDER`], longest name first (a rename's old name is often
/// the start of its new one). Only whole copies count (no letter or digit
/// just before or after), so a folder named "No" leaves "Nothing" alone.
fn redact_folder_names(text: &str, names: &[&str]) -> String {
    let mut names: Vec<&str> = names.iter().copied().filter(|n| !n.is_empty()).collect();
    names.sort_by_key(|name| std::cmp::Reverse(name.len()));
    names.into_iter().fold(text.to_string(), |out, name| {
        redact_whole_copies(&out, name)
    })
}

fn redact_whole_copies(text: &str, name: &str) -> String {
    let is_word = |c: Option<char>| c.is_some_and(char::is_alphanumeric);
    let mut out = String::with_capacity(text.len());
    let mut copied = 0;
    for (at, _) in text.match_indices(name) {
        let end = at + name.len();
        if is_word(text[..at].chars().next_back()) || is_word(text[end..].chars().next()) {
            continue;
        }
        out.push_str(&text[copied..at]);
        out.push_str(FOLDER_PLACEHOLDER);
        copied = end;
    }
    out.push_str(&text[copied..]);
    out
}

/// Authentication credentials for IMAP login.
#[derive(Clone)]
pub enum ImapAuth {
    Password(String),
    XOAuth2(String),
}

impl std::fmt::Debug for ImapAuth {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let kind = match self {
            ImapAuth::Password(_) => "Password",
            ImapAuth::XOAuth2(_) => "XOAuth2",
        };
        f.debug_tuple(kind).field(&"***").finish()
    }
}

/// Connection options for one authenticated IMAP session. The account worker may
/// hold two sessions (Inbox IDLE + command) when the server allows it.
/// `Debug` is safe to log: [`ImapAuth`] redacts the secret.
#[derive(Clone, Debug)]
pub struct ImapConnectOptions {
    pub host: String,
    pub port: u16,
    pub email: String,
    pub username: String,
    pub auth: ImapAuth,
}

/// Server capabilities relevant to sync.
#[derive(Clone, Debug, Default)]
pub struct ImapServerCaps {
    pub idle: bool,
    pub unselect: bool,
    pub condstore: bool,
    pub supports_move: bool,
    pub uidplus: bool,
    /// Gmail's `X-GM-EXT-1`. Labels are folders, and `DELETE` does not follow RFC 3501.
    pub gmail_ext: bool,
}

/// Folder returned from `LIST`.
#[derive(Clone, Debug)]
pub struct ListedFolder {
    pub imap_name: String,
    pub delimiter: String,
    pub special: SpecialUse,
    pub selectable: bool,
}

/// UIDPLUS `[APPENDUID]` from a successful `APPEND`, when the server sent one.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AppendedMail {
    pub uidvalidity: Option<u32>,
    pub uid: Option<u32>,
}

/// Result of `SELECT` / `SELECT (CONDSTORE)`.
#[derive(Clone, Debug)]
pub struct SelectedMailbox {
    pub uidvalidity: Option<u32>,
    pub uidnext: Option<u32>,
    pub highest_modseq: Option<u64>,
    pub exists: u32,
}

/// `STATUS` data. `unseen` is the RFC 3501 STATUS UNSEEN count.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MailboxStatus {
    pub messages: u32,
    pub uidnext: Option<u32>,
    pub uidvalidity: Option<u32>,
    pub unseen: Option<u32>,
    pub highest_modseq: Option<u64>,
}

fn status_poll_items(include_modseq: bool) -> &'static str {
    if include_modseq {
        "(MESSAGES UIDNEXT UIDVALIDITY UNSEEN HIGHESTMODSEQ)"
    } else {
        "(MESSAGES UIDNEXT UIDVALIDITY UNSEEN)"
    }
}

/// One authenticated IMAP session. The account worker may hold two per account.
pub struct ImapClient {
    session: Session<ImapTransport>,
    capabilities: ImapServerCaps,
    email: String,
    /// Mailbox the server has selected on this connection, as far as we know.
    /// `None` after a failed, cancelled or unselected SELECT. The client owns
    /// this so it cannot drift from the connection the way a copy kept by
    /// callers can.
    selected: Option<String>,
}

impl ImapClient {
    /// Connect over TLS, authenticate, and run `CAPABILITY`.
    pub async fn connect(opts: ImapConnectOptions) -> Result<Self> {
        let stream = tls::connect_tls(&opts.host, opts.port).await?;
        let host = opts.host.clone();
        // TCP keepalive cannot catch a server that is alive but never sends its
        // greeting or answers LOGIN, so bound the whole handshake.
        tokio::time::timeout(LOGIN_TIMEOUT, Self::greet_and_login(stream, opts))
            .await
            .map_err(|_| {
                Error::Network(format!("connection timed out during IMAP login to {host}"))
            })?
    }

    async fn greet_and_login(stream: ImapTransport, opts: ImapConnectOptions) -> Result<Self> {
        let mut client = Client::new(stream);
        client
            .read_response()
            .await
            .map_err(|e| Error::Network(format!("imap greeting: {e}")))?
            .ok_or_else(|| Error::Imap("unexpected end of stream at greeting".to_string()))?;

        let mut session = match opts.auth {
            ImapAuth::Password(password) => client
                .login(&opts.username, &password)
                .await
                .map_err(|(e, _)| e)
                .imap_ctx(|| "login failed".to_string())?,
            ImapAuth::XOAuth2(token) => client
                .authenticate("XOAUTH2", Xoauth2Authenticator::new(&opts.username, token))
                .await
                .map_err(|(e, _)| e)
                .imap_ctx(|| "XOAUTH2 authenticate failed".to_string())?,
        };
        let caps = session
            .capabilities()
            .await
            .imap_ctx(|| "CAPABILITY failed".to_string())?;
        let caps = parse_capabilities(&caps);
        Ok(Self::from_session(session, opts.email, caps, None))
    }

    /// Re-wrap a session returned from [`crate::IdleSession::done`] into a client.
    pub fn from_session(
        session: Session<ImapTransport>,
        email: String,
        capabilities: ImapServerCaps,
        selected: Option<String>,
    ) -> Self {
        Self {
            session,
            capabilities,
            email,
            selected,
        }
    }

    /// Consume the client and return the underlying session for IDLE.
    pub fn into_session(self) -> Session<ImapTransport> {
        self.session
    }

    pub fn email(&self) -> &str {
        &self.email
    }

    pub fn capabilities(&self) -> &ImapServerCaps {
        &self.capabilities
    }

    /// The mailbox currently selected on this connection, if known.
    pub fn selected_mailbox(&self) -> Option<&str> {
        self.selected.as_deref()
    }

    pub(crate) fn session_mut(&mut self) -> &mut Session<ImapTransport> {
        &mut self.session
    }

    /// `LIST "" "*"` with SPECIAL-USE / XLIST attribute mapping.
    pub async fn list_folders(&mut self) -> Result<Vec<ListedFolder>> {
        let list = self.session.list(None, Some("*")).await;
        let mut stream = list.imap_ctx(|| "LIST failed".to_string())?;
        let mut folders = Vec::new();
        while let Some(item) = stream.next().await {
            let name = item.imap_ctx(|| "LIST response".to_string())?;
            folders.push(name_to_folder(&name));
        }
        apply_trash_name_fallback(&mut folders);
        Ok(folders)
    }

    /// `SELECT` with `CONDSTORE` when advertised.
    pub async fn select_mailbox(&mut self, mailbox: &str) -> Result<SelectedMailbox> {
        debug!(mailbox, "wire: SELECT");
        // Forget the old selection first: a SELECT that fails (the server drops
        // back to the authenticated state) or is cancelled by a timeout leaves
        // no known mailbox, so the next caller selects again.
        self.selected = None;
        let info = if self.capabilities.condstore {
            let result = self.session.select_condstore(mailbox).await;
            result.imap_folder_ctx("SELECT (CONDSTORE)", &[mailbox])?
        } else {
            let result = self.session.select(mailbox).await;
            result.imap_folder_ctx("SELECT", &[mailbox])?
        };
        self.selected = Some(mailbox.to_string());
        Ok(SelectedMailbox {
            uidvalidity: info.uid_validity,
            uidnext: info.uid_next,
            highest_modseq: info.highest_modseq,
            exists: info.exists,
        })
    }

    /// `STATUS mailbox (UIDNEXT)` without changing the selected mailbox.
    pub async fn status_uidnext(&mut self, mailbox: &str) -> Result<Option<u32>> {
        debug!(mailbox, "wire: STATUS (UIDNEXT)");
        let info = self.session.status(mailbox, "(UIDNEXT)").await;
        Ok(info
            .imap_folder_ctx("STATUS (UIDNEXT)", &[mailbox])?
            .uid_next)
    }

    /// `STATUS` for the folder poll. Does not change the selected mailbox.
    pub async fn status_mailbox(
        &mut self,
        mailbox: &str,
        include_modseq: bool,
    ) -> Result<MailboxStatus> {
        let items = status_poll_items(include_modseq);
        debug!(mailbox, "wire: STATUS");
        let info = self.session.status(mailbox, items).await;
        let info = info.imap_folder_ctx("STATUS", &[mailbox])?;
        Ok(MailboxStatus {
            messages: info.exists,
            uidnext: info.uid_next,
            uidvalidity: info.uid_validity,
            unseen: info.unseen,
            highest_modseq: info.highest_modseq,
        })
    }

    pub async fn create_mailbox(&mut self, mailbox: &str) -> Result<()> {
        debug!(mailbox, "wire: CREATE");
        let result = self.session.create(mailbox).await;
        result.imap_folder_ctx("CREATE", &[mailbox])
    }

    pub async fn rename_mailbox(&mut self, from: &str, to: &str) -> Result<()> {
        debug!(from, to, "wire: RENAME");
        let result = self.session.rename(from, to).await;
        result.imap_folder_ctx("RENAME", &[from, to])
    }

    pub async fn delete_mailbox(&mut self, mailbox: &str) -> Result<()> {
        debug!(mailbox, "wire: DELETE");
        let result = self.session.delete(mailbox).await;
        result.imap_folder_ctx("DELETE", &[mailbox])
    }

    /// `NOOP` keepalive for an idle command session.
    pub async fn noop(&mut self) -> Result<()> {
        self.session.noop().await.imap_ctx(|| "NOOP".to_string())
    }

    /// `UNSELECT` when advertised; otherwise returns `Error::Imap` so callers
    /// can fall back to SELECT-ing another mailbox.
    pub async fn unselect(&mut self) -> Result<()> {
        if !self.capabilities.unselect {
            return Err(Error::Imap("UNSELECT not advertised".to_string()));
        }
        let result = self.session.run_command_and_check_ok("UNSELECT").await;
        result.imap_ctx(|| "UNSELECT".to_string())?;
        self.selected = None;
        Ok(())
    }

    /// `UID SEARCH` with arbitrary criteria for the selected mailbox.
    ///
    /// A server's refusal (`NO`, `BAD`) or a connection that ends before the
    /// tagged answer is an error, never an empty result: callers read "no
    /// match" as "gone". async-imap's own `uid_search` drops the tagged status
    /// and returns what it read so far, so the answer is read here.
    pub async fn uid_search(&mut self, criteria: &str) -> Result<Vec<u32>> {
        // The criteria can carry a Message-ID or the words searched for, so
        // only a debug line names them.
        let criteria = search_criteria_with_charset(criteria);
        debug!(criteria, "wire: UID SEARCH");
        let tag = self
            .session
            .run_command(format!("UID SEARCH {criteria}"))
            .await;
        let tag = tag.imap_ctx(|| "UID SEARCH".to_string())?;
        read_search_answer(&mut self.session, &tag).await
    }

    /// `UID SEARCH ALL` for the selected mailbox.
    pub async fn uid_search_all(&mut self) -> Result<Vec<u32>> {
        self.uid_search("ALL").await
    }

    /// True when this UID still exists in the selected mailbox.
    ///
    /// RFC 6851 `UID MOVE` of a UID that is not in the selected mailbox is
    /// success with no action. Callers must not hide the local copy unless
    /// this returns `Ok(false)`; an error (a refused search included) means
    /// "unknown", not "gone".
    pub async fn uid_is_present(&mut self, uid: u32) -> Result<bool> {
        Ok(self.uid_search(&format!("UID {uid}")).await?.contains(&uid))
    }

    /// `UID STORE` and drain the responses (every STORE here is `.SILENT`).
    async fn store(&mut self, uid_set: &str, query: &str) -> async_imap::error::Result<()> {
        let mut stream = self.session.uid_store(uid_set, query).await?;
        while stream.next().await.is_some() {}
        Ok(())
    }

    async fn store_each(&mut self, uid_set: &str, queries: &[String]) -> Result<()> {
        for query in queries {
            let result = self.store(uid_set, query).await;
            result.imap_ctx(|| format!("UID STORE {uid_set}"))?;
        }
        Ok(())
    }

    /// `UID STORE` for junk classification keywords on a UID set.
    pub async fn uid_store_junk_keywords(&mut self, uid_set: &str, junk: bool) -> Result<()> {
        self.store_each(uid_set, &junk_keyword_queries(junk)).await
    }

    /// `UID STORE` for `\Seen` / `\Flagged` on a UID set (e.g. `"1:*"`).
    pub async fn uid_store_flags_set(
        &mut self,
        uid_set: &str,
        seen: Option<bool>,
        flagged: Option<bool>,
    ) -> Result<()> {
        let queries = flag_store_queries(seen, flagged);
        self.store_each(uid_set, &queries).await
    }

    /// `UID STORE` for `\Seen` / `\Flagged` on a single UID.
    pub async fn uid_store_flags(
        &mut self,
        uid: u32,
        seen: Option<bool>,
        flagged: Option<bool>,
    ) -> Result<()> {
        self.uid_store_flags_set(&uid.to_string(), seen, flagged)
            .await
    }

    /// Mark every message in the selected mailbox as `\Seen`.
    pub async fn uid_store_seen_all(&mut self) -> Result<()> {
        match self.uid_store_flags_set("1:*", Some(true), None).await {
            Err(Error::Imap(message)) if imap_empty_set_error(&message) => Ok(()),
            other => other,
        }
    }

    /// Flag `uid_set` `\Deleted`. `false` when the set matched no message.
    async fn flag_deleted(&mut self, uid_set: &str) -> Result<bool> {
        match self.store(uid_set, DELETED_ADD).await {
            Ok(()) => Ok(true),
            Err(err) if imap_empty_set_error(&err.to_string()) => Ok(false),
            Err(err) => Err(Error::Imap(format!("UID STORE {uid_set} \\Deleted: {err}"))),
        }
    }

    /// Flag every message `\Deleted` and expunge the mailbox.
    // Intentionally expunges all \Deleted mail (Empty Trash/Junk); no bystander protection.
    pub async fn uid_expunge_all(&mut self) -> Result<()> {
        debug!("wire: UID STORE 1:* +FLAGS.SILENT (\\Deleted) then EXPUNGE (uid_expunge_all)");
        if !self.flag_deleted("1:*").await? {
            return Ok(());
        }
        drain_expunge(self.session.expunge().await, || "EXPUNGE".to_string()).await
    }

    /// Flag `\Deleted` and expunge this UID from the selected mailbox.
    pub async fn uid_delete(&mut self, uid: u32) -> Result<()> {
        self.uid_delete_set(&uid.to_string()).await
    }

    /// Flag `\Deleted` and expunge a UID set from the selected mailbox.
    pub async fn uid_delete_set(&mut self, uid_set: &str) -> Result<()> {
        let uidplus = self.capabilities.uidplus;
        let expunge = if uidplus {
            "UID EXPUNGE"
        } else {
            "EXPUNGE (whole mailbox!)"
        };
        debug!(
            uid_set,
            uidplus, "wire: UID STORE +FLAGS.SILENT (\\Deleted) then {expunge}"
        );
        if !self.flag_deleted(uid_set).await? {
            return Ok(());
        }
        if uidplus {
            let result = self.session.uid_expunge(uid_set.to_string()).await;
            return drain_expunge(result, || format!("UID EXPUNGE {uid_set}")).await;
        }
        self.expunge_sparing_bystanders(uid_set).await
    }

    /// Whole-mailbox `EXPUNGE` (no UIDPLUS) that leaves other `\Deleted` mail
    /// alone: those messages are un-flagged around the EXPUNGE and re-flagged after.
    async fn expunge_sparing_bystanders(&mut self, uid_set: &str) -> Result<()> {
        let search = deleted_bystanders_search(uid_set);
        let bystanders = self.uid_search(&search).await.unwrap_or_else(|err| {
            warn!(
                uid_set,
                error = %err,
                "deleted bystander SEARCH failed; falling back to whole-mailbox EXPUNGE"
            );
            Vec::new()
        });
        let bystander_sets = format_uid_set_chunks(&bystanders, UID_CHUNK);
        for set in &bystander_sets {
            let result = self.store(set, DELETED_REMOVE).await;
            result.imap_ctx(|| format!("UID STORE {set} -\\Deleted"))?;
        }
        drain_expunge(self.session.expunge().await, || "EXPUNGE".to_string()).await?;
        for set in &bystander_sets {
            if let Err(err) = self.store(set, DELETED_ADD).await {
                warn!(
                    chunk_set = %set,
                    error = %err,
                    "re-flag bystander \\Deleted failed after successful expunge"
                );
                break;
            }
        }
        Ok(())
    }

    /// `UID COPY` of a UID set to `dest_mailbox`.
    pub async fn uid_copy(&mut self, uid_set: &str, dest_mailbox: &str) -> Result<()> {
        debug!(uid_set, dest_mailbox, "wire: UID COPY");
        let result = self.session.uid_copy(uid_set, dest_mailbox).await;
        result.imap_ctx(|| format!("UID COPY {uid_set}"))
    }

    async fn uid_copy_then_delete(&mut self, uid_set: &str, dest_mailbox: &str) -> Result<()> {
        self.uid_copy(uid_set, dest_mailbox).await?;
        self.uid_delete_set(uid_set).await
    }

    /// `UID MOVE` / `UID COPY` + delete for a UID set string.
    ///
    /// Some servers advertise MOVE, return tagged OK, and still leave the
    /// source (label-style COPY, delayed expunge, or a no-op). Others, including
    /// Migadu, answer `UID MOVE` with `NO [UNAVAILABLE]` while COPY still works.
    /// Finish leftovers with COPY + `\Deleted` + expunge so delete/move can succeed.
    pub async fn uid_move_or_copy_delete_set(
        &mut self,
        uid_set: &str,
        dest_mailbox: &str,
    ) -> Result<()> {
        self.move_or_copy_delete_set(uid_set, dest_mailbox)
            .await
            .map(|_| ())
    }

    /// Move one UID and confirm it is no longer in the selected mailbox.
    ///
    /// The MOVE path already searches for leftovers, so a clean result there
    /// is the confirmation and a second `UID SEARCH` would repeat it. Only a
    /// fallback or the COPY-and-delete path still needs one.
    pub async fn uid_move_or_copy_delete_verified(
        &mut self,
        uid: u32,
        dest_mailbox: &str,
    ) -> Result<()> {
        let uid_set = uid.to_string();
        let verified = self.move_or_copy_delete_set(&uid_set, dest_mailbox).await?;
        if !verified && self.uid_is_present(uid).await? {
            debug!(
                uid,
                dest_mailbox, "UID MOVE left the message in the source folder"
            );
            return Err(Error::Imap(format!(
                "UID MOVE {uid} left the message in the source folder"
            )));
        }
        Ok(())
    }

    /// Returns true when a `UID SEARCH` after the MOVE already showed the set gone.
    async fn move_or_copy_delete_set(&mut self, uid_set: &str, dest_mailbox: &str) -> Result<bool> {
        if !self.capabilities.supports_move {
            debug!(
                uid_set,
                dest_mailbox, "wire: UID COPY + delete fallback (no MOVE capability)"
            );
            self.uid_copy_then_delete(uid_set, dest_mailbox).await?;
            return Ok(false);
        }
        debug!(uid_set, dest_mailbox, "wire: UID MOVE");
        match self.session.uid_mv(uid_set, dest_mailbox).await {
            Ok(()) => {}
            Err(err) if imap_move_can_fall_back(&err) => warn!(
                error = %err,
                uid_set,
                "UID MOVE refused; falling back to COPY + expunge"
            ),
            Err(err) => return Err(Error::Imap(format!("UID MOVE {uid_set}: {err}"))),
        }
        let leftover = self.uid_search(&format!("UID {uid_set}")).await?;
        if leftover.is_empty() {
            return Ok(true);
        }
        warn!(
            uid_set,
            leftover = leftover.len(),
            "UID MOVE left source UIDs; falling back to COPY + expunge"
        );
        self.copy_delete_uids(&leftover, dest_mailbox).await?;
        Ok(false)
    }

    /// COPY + expunge. A refused set is retried one UID at a time so one stuck
    /// message does not keep the rest of the folder.
    ///
    /// Once a COPY succeeded, only the delete is retried. Copying again would
    /// leave a second copy of every message in the destination.
    async fn copy_delete_uids(&mut self, uids: &[u32], dest_mailbox: &str) -> Result<()> {
        let mut errors = Vec::new();
        for (set, chunk) in uid_set_chunks(uids, UID_CHUNK) {
            match self.uid_copy(&set, dest_mailbox).await {
                Ok(()) => self.delete_copied_chunk(&set, &chunk, &mut errors).await,
                Err(err) if chunk.len() == 1 => errors.push(imap_error_detail(&err)),
                Err(_) => {
                    warn!(
                        uid_set = %set,
                        "UID COPY set failed; retrying one UID at a time"
                    );
                    for uid in chunk {
                        let uid = uid.to_string();
                        if let Err(err) = self.uid_copy_then_delete(&uid, dest_mailbox).await {
                            errors.push(imap_error_detail(&err));
                        }
                    }
                }
            }
        }
        if errors.is_empty() {
            Ok(())
        } else {
            Err(Error::Imap(errors.join("; ")))
        }
    }

    /// Delete a chunk that is already copied, falling back to one UID at a time.
    async fn delete_copied_chunk(&mut self, set: &str, chunk: &[u32], errors: &mut Vec<String>) {
        let Err(err) = self.uid_delete_set(set).await else {
            return;
        };
        if chunk.len() == 1 {
            errors.push(imap_error_detail(&err));
            return;
        }
        warn!(uid_set = %set, error = %err, "delete after COPY failed; retrying one UID at a time");
        for uid in chunk {
            if let Err(err) = self.uid_delete_set(&uid.to_string()).await {
                errors.push(imap_error_detail(&err));
            }
        }
    }

    /// `APPEND` RFC822 bytes with `\Draft \Seen` flags.
    ///
    /// Some servers reject `\Draft` on APPEND; retry with `\Seen` only in that case.
    ///
    /// UIDPLUS servers return the new UID in `[APPENDUID]`. Callers must use that
    /// instead of searching: a follow-up `UID SEARCH` often misses the message
    /// that was just appended.
    pub async fn append_rfc822(&mut self, mailbox: &str, rfc822: &[u8]) -> Result<AppendedMail> {
        let draft_flags = self
            .append_rfc822_with_flags(mailbox, rfc822, r"(\Draft \Seen)")
            .await;
        match draft_flags {
            Err(err) if append_rejected_draft_flag(&err) => {
                debug!(error = %err, mailbox, "APPEND \\Draft rejected; retrying without it");
                self.append_rfc822_with_flags(mailbox, rfc822, r"(\Seen)")
                    .await
            }
            other => other,
        }
    }

    /// `APPEND` RFC822 bytes with the given IMAP flags string, e.g. `(\Seen)`.
    pub async fn append_rfc822_with_flags(
        &mut self,
        mailbox: &str,
        rfc822: &[u8],
        flags: &str,
    ) -> Result<AppendedMail> {
        debug!(mailbox, flags, bytes = rfc822.len(), "wire: APPEND");
        let flags = if flags.is_empty() {
            String::new()
        } else {
            format!(" {flags}")
        };
        let quoted = imap_quoted_astring(mailbox);
        let command = format!("APPEND {quoted}{flags} {{{}}}", rfc822.len());
        let id = self.session.run_command(&command).await;
        let id = id.imap_folder_ctx("APPEND", &[mailbox])?;

        let missing = "no continuation from server";
        read_append_response(&mut self.session, missing, |response| match response {
            Response::Continue { .. } => Some(Ok(())),
            Response::Done {
                tag,
                status,
                information,
                ..
            } if *tag == id => Some(Err(append_done_error(
                mailbox,
                status,
                information.as_deref(),
            ))),
            _ => None,
        })
        .await?;

        let stream = self.session.get_mut();
        let written = async {
            stream.write_all(rfc822).await?;
            stream.write_all(b"\r\n").await?;
            stream.flush().await
        };
        written.await.imap_ctx(|| "APPEND".to_string())?;

        let missing = "no tagged completion from server";
        read_append_response(&mut self.session, missing, |response| {
            let Response::Done {
                tag,
                status,
                code,
                information,
            } = response
            else {
                return None;
            };
            (*tag == id).then(|| match status {
                Status::Ok => Ok(appended_mail_from_code(code.as_ref())),
                _ => Err(append_done_error(mailbox, status, information.as_deref())),
            })
        })
        .await
    }
}

/// Drain an `EXPUNGE` / `UID EXPUNGE` response. An empty set is success.
async fn drain_expunge<S: Stream>(
    result: async_imap::error::Result<S>,
    context: impl FnOnce() -> String,
) -> Result<()> {
    match result {
        Ok(stream) => {
            tokio::pin!(stream);
            while stream.next().await.is_some() {}
            Ok(())
        }
        Err(err) if imap_empty_set_error(&err.to_string()) => Ok(()),
        Err(err) => Err(Error::Imap(format!("{}: {err}", context()))),
    }
}

/// One `+FLAGS` and/or one `-FLAGS` query: flags changing the same way share a
/// STORE, so "read and starred" is one round trip instead of two.
fn flag_store_queries(seen: Option<bool>, flagged: Option<bool>) -> Vec<String> {
    let mut add = Vec::new();
    let mut remove = Vec::new();
    for (flag, value) in [("\\Seen", seen), ("\\Flagged", flagged)] {
        match value {
            Some(true) => add.push(flag),
            Some(false) => remove.push(flag),
            None => {}
        }
    }
    [("+", add), ("-", remove)]
        .into_iter()
        .filter(|(_, flags)| !flags.is_empty())
        .map(|(sign, flags)| format!("{sign}FLAGS.SILENT ({})", flags.join(" ")))
        .collect()
}

/// `UID STORE` queries that set one junk classification and clear the other.
fn junk_keyword_queries(junk: bool) -> [String; 2] {
    const JUNK: &str = "$Junk Junk";
    const NOT_JUNK: &str = "$NotJunk NonJunk";
    let (add, remove) = if junk {
        (JUNK, NOT_JUNK)
    } else {
        (NOT_JUNK, JUNK)
    };
    [
        format!("+FLAGS.SILENT ({add})"),
        format!("-FLAGS.SILENT ({remove})"),
    ]
}

/// `UID SEARCH` criteria for `\Deleted` messages outside `uid_set`.
fn deleted_bystanders_search(uid_set: &str) -> String {
    format!("DELETED NOT UID {uid_set}")
}

fn parse_capabilities(caps: &Capabilities) -> ImapServerCaps {
    let parsed = ImapServerCaps {
        idle: caps.has_str("IDLE"),
        unselect: caps.has_str("UNSELECT"),
        condstore: caps.has_str("CONDSTORE"),
        supports_move: caps.has_str("MOVE"),
        uidplus: caps.has_str("UIDPLUS"),
        gmail_ext: caps.has_str("X-GM-EXT-1"),
    };
    debug!(?parsed, "wire: negotiated capabilities");
    parsed
}

fn name_to_folder(name: &Name) -> ListedFolder {
    let delimiter = name.delimiter().unwrap_or("/").to_string();
    let imap_name = name.name().to_string();
    ListedFolder {
        selectable: !name.attributes().contains(&NameAttribute::NoSelect),
        special: map_special_use(name.attributes(), &imap_name, &delimiter),
        imap_name,
        delimiter,
    }
}

/// Last path segment of a folder name, and whether the name had a parent.
fn leaf_name<'a>(imap_name: &'a str, delimiter: &str) -> (&'a str, bool) {
    delimiter
        .chars()
        .next()
        .and_then(|sep| imap_name.rsplit_once(sep))
        .map_or((imap_name, false), |(_, leaf)| (leaf, true))
}

fn map_special_use(attrs: &[NameAttribute<'_>], imap_name: &str, delimiter: &str) -> SpecialUse {
    if imap_name.eq_ignore_ascii_case("INBOX") {
        return SpecialUse::Inbox;
    }
    let (leaf, _) = leaf_name(imap_name, delimiter);
    if leaf.eq_ignore_ascii_case("Snoozed") {
        return SpecialUse::Snoozed;
    }
    attrs
        .iter()
        .find_map(|attr| match attr {
            NameAttribute::All => Some(SpecialUse::All),
            NameAttribute::Archive => Some(SpecialUse::Archive),
            NameAttribute::Drafts => Some(SpecialUse::Drafts),
            NameAttribute::Junk => Some(SpecialUse::Junk),
            NameAttribute::Sent => Some(SpecialUse::Sent),
            NameAttribute::Trash => Some(SpecialUse::Trash),
            NameAttribute::Extension(ext) if ext.eq_ignore_ascii_case("\\Inbox") => {
                Some(SpecialUse::Inbox)
            }
            _ => None,
        })
        .unwrap_or(SpecialUse::Other)
}

/// Names servers commonly use for Trash when they advertise no `\\Trash`
/// attribute. Matched case-insensitively against the folder's leaf name.
const TRASH_NAME_FALLBACKS: [&str; 5] = [
    "Trash",
    "Deleted Items",
    "Deleted Messages",
    "Deleted",
    "Bin",
];

/// Mark a Trash folder by name, but only when the server flagged none, so a
/// real `\\Trash` attribute always wins. A top-level match beats a nested one
/// and earlier names in `TRASH_NAME_FALLBACKS` beat later ones.
fn apply_trash_name_fallback(folders: &mut [ListedFolder]) {
    if folders.iter().any(|f| f.special == SpecialUse::Trash) {
        return;
    }
    let best = folders
        .iter()
        .enumerate()
        .filter(|(_, f)| f.selectable && f.special == SpecialUse::Other)
        .filter_map(|(index, f)| {
            let (leaf, nested) = leaf_name(&f.imap_name, &f.delimiter);
            let rank = TRASH_NAME_FALLBACKS
                .iter()
                .position(|name| leaf.eq_ignore_ascii_case(name))?;
            Some(((nested, rank), index))
        })
        .min_by_key(|(key, _)| *key);
    if let Some((_, index)) = best {
        folders[index].special = SpecialUse::Trash;
    }
}

/// RFC 3501 `date-text` for IMAP SEARCH (unpadded day, three-letter month).
fn imap_date_text(date: NaiveDate) -> String {
    date.format("%-d-%b-%Y").to_string()
}

/// Inclusive `on or before` filter: `BEFORE` the day after `through`.
pub fn imap_search_before_inclusive(through: NaiveDate) -> String {
    match through.succ_opt() {
        Some(next) => format!("BEFORE {}", imap_date_text(next)),
        None => "ALL".to_string(),
    }
}

/// Sort unique UIDs, compress consecutive ranges, and split into chunks of at most `chunk` UIDs.
pub fn format_uid_set_chunks(uids: &[u32], chunk: usize) -> Vec<String> {
    uid_set_chunks(uids, chunk)
        .into_iter()
        .map(|(set, _)| set)
        .collect()
}

/// Sorted, unique UIDs in chunks of at most `chunk`, each with its UID set string.
fn uid_set_chunks(uids: &[u32], chunk: usize) -> Vec<(String, Vec<u32>)> {
    if chunk == 0 {
        return Vec::new();
    }
    let mut unique = uids.to_vec();
    unique.sort_unstable();
    unique.dedup();
    unique
        .chunks(chunk)
        .map(|part| (format_uid_set(part), part.to_vec()))
        .collect()
}

/// `1:3,5,10` from sorted, unique UIDs.
pub(crate) fn format_uid_set(uids: &[u32]) -> String {
    let mut ranges: Vec<(u32, u32)> = Vec::new();
    for &uid in uids {
        match ranges.last_mut() {
            Some((_, end)) if end.checked_add(1) == Some(uid) => *end = uid,
            _ => ranges.push((uid, uid)),
        }
    }
    let parts: Vec<String> = ranges
        .into_iter()
        .map(|(start, end)| {
            if start == end {
                start.to_string()
            } else {
                format!("{start}:{end}")
            }
        })
        .collect();
    parts.join(",")
}

/// Tagged `NO` / `BAD` leaves the session usable. Connection loss does not.
fn imap_move_can_fall_back(err: &async_imap::error::Error) -> bool {
    matches!(
        err,
        async_imap::error::Error::No(_) | async_imap::error::Error::Bad(_)
    )
}

fn imap_error_detail(err: &Error) -> String {
    match err {
        Error::Imap(message) => message.clone(),
        other => other.to_string(),
    }
}

fn imap_empty_set_error(message: &str) -> bool {
    let lower = message.to_ascii_lowercase();
    lower.contains("no matching") || lower.contains("no messages")
}

/// Read a `UID SEARCH` answer up to its tagged status: every `* SEARCH` line
/// (a large result can span several) on `OK`, an error on `NO` or `BAD` or
/// when the connection ends first. Other untagged lines (`EXISTS`,
/// `EXPUNGE`) are skipped; nothing here reads async-imap's channel for them.
async fn read_search_answer(
    session: &mut Session<ImapTransport>,
    tag: &imap_proto::RequestId,
) -> Result<Vec<u32>> {
    use async_imap::imap_proto::MailboxDatum;
    let mut uids = Vec::new();
    loop {
        let response = session.read_response().await;
        let Some(response) = response.imap_ctx(|| "UID SEARCH".to_string())? else {
            return Err(Error::Imap("UID SEARCH: connection lost".to_string()));
        };
        match response.parsed() {
            Response::MailboxData(MailboxDatum::Search(found)) => uids.extend_from_slice(found),
            Response::Done {
                tag: done,
                status,
                code,
                information,
            } if done == tag => {
                return match status {
                    Status::Ok => Ok(uids),
                    _ => Err(search_refused(
                        status,
                        code.as_ref(),
                        information.as_deref(),
                    )),
                };
            }
            _ => {}
        }
    }
}

/// `UID SEARCH: server answered NO`. Servers echo a bad argument back (a
/// Message-ID, the words searched for), so their text goes to a debug line
/// only; the status alone cannot look like a dropped connection, a sign-in
/// failure or an empty set to the matchers that read error texts.
fn search_refused(
    status: &Status,
    code: Option<&imap_proto::ResponseCode<'_>>,
    information: Option<&str>,
) -> Error {
    let status = match status {
        Status::No => "NO",
        Status::Bad => "BAD",
        _ => "an unexpected status",
    };
    debug!(
        status,
        ?code,
        information,
        "wire: server refused UID SEARCH"
    );
    Error::Imap(format!("UID SEARCH: server answered {status}"))
}

const APPEND_UNTAGGED_LIMIT: usize = 32;

/// Read APPEND responses until `pick` returns a result, skipping at most
/// [`APPEND_UNTAGGED_LIMIT`] unrelated untagged responses.
async fn read_append_response<T>(
    session: &mut Session<ImapTransport>,
    missing: &str,
    mut pick: impl FnMut(&Response<'_>) -> Option<Result<T>>,
) -> Result<T> {
    for _ in 0..APPEND_UNTAGGED_LIMIT {
        let response = session.read_response().await;
        let response = response
            .imap_ctx(|| "APPEND".to_string())?
            .ok_or_else(|| Error::Imap("APPEND: connection lost".to_string()))?;
        if let Some(result) = pick(response.parsed()) {
            return result;
        }
    }
    Err(Error::Imap(format!("APPEND: {missing}")))
}

fn appended_mail_from_code(code: Option<&imap_proto::ResponseCode<'_>>) -> AppendedMail {
    let Some(imap_proto::ResponseCode::AppendUid(uidvalidity, members)) = code else {
        return AppendedMail::default();
    };
    let uid = members.first().map(|member| match member {
        imap_proto::UidSetMember::Uid(uid) => *uid,
        imap_proto::UidSetMember::UidRange(range) => *range.start(),
    });
    AppendedMail {
        uidvalidity: Some(*uidvalidity),
        uid: uid.filter(|uid| *uid != 0),
    }
}

fn append_done_error(mailbox: &str, status: &Status, information: Option<&str>) -> Error {
    let kind = match status {
        Status::Bad => "BAD",
        Status::No => "NO",
        Status::Bye => "BYE",
        _ => "error",
    };
    match information.map(str::trim).filter(|info| !info.is_empty()) {
        Some(info) => refusal_error("APPEND", &[mailbox], &format!("{kind} {info}")),
        None => Error::Imap(format!("APPEND: {kind}")),
    }
}

fn append_rejected_draft_flag(err: &Error) -> bool {
    let lower = err.to_string().to_ascii_lowercase();
    ["\\draft", "flag", "noperm", "not allowed"]
        .iter()
        .any(|needle| lower.contains(needle))
}

/// Prefix `CHARSET UTF-8` when the criteria carry non-ASCII text.
///
/// Without a charset the server must read search strings as US-ASCII, so a
/// name or address with accents is rejected or never matches.
fn search_criteria_with_charset(criteria: &str) -> String {
    if criteria.is_ascii() {
        criteria.to_string()
    } else {
        format!("CHARSET UTF-8 {criteria}")
    }
}

/// Quote a value for IMAP `astring` / quoted-string use in SEARCH criteria.
///
/// CR, LF and NUL cannot appear in a quoted string and would end the command
/// line, letting a crafted `Message-ID` or address inject another command, so
/// they are dropped. (async-imap's `uid_search` does not validate its input.)
pub fn imap_quoted_astring(value: &str) -> String {
    let mut out = String::from('"');
    for ch in value.chars().filter(|ch| !matches!(ch, '\r' | '\n' | '\0')) {
        if matches!(ch, '\\' | '"') {
            out.push('\\');
        }
        out.push(ch);
    }
    out.push('"');
    out
}

/// `UID SEARCH` criteria for a `Message-ID` header value.
pub fn imap_header_message_id_search(hdr: &str) -> String {
    format!("HEADER Message-ID {}", imap_quoted_astring(hdr.trim()))
}

#[cfg(test)]
mod error_texts;

#[cfg(test)]
mod refused_search;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn status_poll_items_exact_strings() {
        assert_eq!(
            status_poll_items(true),
            "(MESSAGES UIDNEXT UIDVALIDITY UNSEEN HIGHESTMODSEQ)"
        );
        assert_eq!(
            status_poll_items(false),
            "(MESSAGES UIDNEXT UIDVALIDITY UNSEEN)"
        );
    }

    #[test]
    fn appended_mail_from_code_reads_appenduid() {
        use async_imap::imap_proto::{ResponseCode, UidSetMember};

        let code = ResponseCode::AppendUid(9, vec![UidSetMember::Uid(42)]);
        assert_eq!(
            appended_mail_from_code(Some(&code)),
            AppendedMail {
                uidvalidity: Some(9),
                uid: Some(42),
            }
        );
        let range = ResponseCode::AppendUid(3, vec![(40..=41).into()]);
        assert_eq!(appended_mail_from_code(Some(&range)).uid, Some(40));
        assert_eq!(
            appended_mail_from_code(Some(&ResponseCode::UidNext(7))),
            AppendedMail::default()
        );
        assert_eq!(appended_mail_from_code(None), AppendedMail::default());
    }

    #[test]
    fn imap_header_message_id_search_quotes_angle_addr() {
        assert_eq!(
            imap_header_message_id_search("<a@b.com>"),
            "HEADER Message-ID \"<a@b.com>\""
        );
    }

    #[test]
    fn deleted_bystanders_search_excludes_uid_set() {
        assert_eq!(deleted_bystanders_search("1:3,5"), "DELETED NOT UID 1:3,5");
    }

    #[test]
    fn junk_keyword_queries_spam_and_not_spam() {
        assert_eq!(
            junk_keyword_queries(true),
            [
                "+FLAGS.SILENT ($Junk Junk)".to_string(),
                "-FLAGS.SILENT ($NotJunk NonJunk)".to_string(),
            ]
        );
        assert_eq!(
            junk_keyword_queries(false),
            [
                "+FLAGS.SILENT ($NotJunk NonJunk)".to_string(),
                "-FLAGS.SILENT ($Junk Junk)".to_string(),
            ]
        );
    }

    #[test]
    fn append_rejected_draft_flag_detects_server_no() {
        assert!(append_rejected_draft_flag(&Error::Imap(
            "APPEND: NO [NOPERM] The \\Draft flag is not supported".into()
        )));
        assert!(append_rejected_draft_flag(&Error::Imap(
            "APPEND: NO Invalid system flag".into()
        )));
        assert!(!append_rejected_draft_flag(&Error::Imap(
            "APPEND: NO Quota exceeded".into()
        )));
        assert!(!append_rejected_draft_flag(&Error::Imap(
            "APPEND: could not append mail to mailbox".into()
        )));
    }

    #[test]
    fn imap_quoted_astring_escapes_backslash_and_quote() {
        assert_eq!(imap_quoted_astring("a\"b"), "\"a\\\"b\"");
        assert_eq!(imap_quoted_astring("a\\b"), "\"a\\\\b\"");
    }

    #[test]
    fn non_ascii_search_criteria_get_a_utf8_charset() {
        assert_eq!(search_criteria_with_charset("UNDELETED"), "UNDELETED");
        assert_eq!(
            search_criteria_with_charset("FROM \"José\""),
            "CHARSET UTF-8 FROM \"José\""
        );
    }

    #[test]
    fn special_use_snoozed_follows_the_server_delimiter() {
        assert!(matches!(
            map_special_use(&[], "INBOX.Snoozed", "."),
            SpecialUse::Snoozed
        ));
        assert!(matches!(
            map_special_use(&[], "INBOX.Snoozed", "/"),
            SpecialUse::Other
        ));
    }

    #[test]
    fn imap_quoted_astring_cannot_end_the_command_line() {
        let quoted = imap_quoted_astring("<a@b>\"\r\nA1 DELETE INBOX\r\n\0");
        assert!(!quoted.contains(['\r', '\n', '\0']));
        assert_eq!(quoted, "\"<a@b>\\\"A1 DELETE INBOX\"");
    }

    #[test]
    fn maps_special_use_attributes() {
        let attrs = [NameAttribute::Sent];
        assert!(matches!(
            map_special_use(&attrs, "Sent Items", "/"),
            SpecialUse::Sent
        ));
        assert!(matches!(
            map_special_use(&[], "INBOX", "/"),
            SpecialUse::Inbox
        ));
        assert!(matches!(
            map_special_use(&[], "Snoozed", "/"),
            SpecialUse::Snoozed
        ));
        assert!(matches!(
            map_special_use(&[], "[Gmail]/Snoozed", "/"),
            SpecialUse::Snoozed
        ));
    }

    fn listed(name: &str, special: SpecialUse) -> ListedFolder {
        ListedFolder {
            imap_name: name.to_string(),
            delimiter: "/".to_string(),
            special,
            selectable: true,
        }
    }

    #[test]
    fn trash_fallback_marks_common_names_when_no_flag_present() {
        for name in ["Trash", "Deleted Items", "deleted messages", "INBOX/Trash"] {
            let mut folders = vec![
                listed("INBOX", SpecialUse::Inbox),
                listed(name, SpecialUse::Other),
            ];
            apply_trash_name_fallback(&mut folders);
            assert_eq!(folders[1].special, SpecialUse::Trash, "{name}");
        }
    }

    #[test]
    fn trash_fallback_marks_gmail_trash_by_leaf_name() {
        let mut folders = vec![listed("[Gmail]/Trash", SpecialUse::Other)];
        apply_trash_name_fallback(&mut folders);
        assert_eq!(folders[0].special, SpecialUse::Trash);
    }

    #[test]
    fn trash_fallback_defers_to_server_flagged_trash() {
        let mut folders = vec![
            listed("Bin", SpecialUse::Trash),
            listed("Trash", SpecialUse::Other),
        ];
        apply_trash_name_fallback(&mut folders);
        assert_eq!(folders[1].special, SpecialUse::Other);
    }

    #[test]
    fn trash_fallback_prefers_top_level_and_skips_unselectable() {
        let mut folders = vec![
            listed("Archive/Trash", SpecialUse::Other),
            listed("Deleted Items", SpecialUse::Other),
        ];
        apply_trash_name_fallback(&mut folders);
        assert_eq!(folders[0].special, SpecialUse::Other);
        assert_eq!(folders[1].special, SpecialUse::Trash);

        let mut hidden = vec![listed("Trash", SpecialUse::Other)];
        hidden[0].selectable = false;
        apply_trash_name_fallback(&mut hidden);
        assert_eq!(hidden[0].special, SpecialUse::Other);
    }

    #[test]
    fn trash_fallback_leaves_accounts_without_trash_alone() {
        let mut folders = vec![
            listed("INBOX", SpecialUse::Inbox),
            listed("Notes", SpecialUse::Other),
        ];
        apply_trash_name_fallback(&mut folders);
        assert_eq!(folders[1].special, SpecialUse::Other);
    }

    #[test]
    fn imap_server_caps_unselect_defaults_false() {
        let caps = ImapServerCaps::default();
        assert!(!caps.unselect);
        assert!(!caps.gmail_ext);
    }

    #[test]
    fn imap_auth_debug_redacts_secrets() {
        let auth = ImapAuth::Password("secret-pass".to_string());
        let debug = format!("{auth:?}");
        assert!(debug.contains("***"));
        assert!(!debug.contains("secret-pass"));

        let opts = ImapConnectOptions {
            host: "imap.example.com".to_string(),
            port: 993,
            email: "user@example.com".to_string(),
            username: "user@example.com".to_string(),
            auth: ImapAuth::XOAuth2("ya29.token".to_string()),
        };
        let debug = format!("{opts:?}");
        assert!(debug.contains("***"));
        assert!(!debug.contains("ya29.token"));
    }

    #[test]
    fn move_no_unavailable_can_fall_back() {
        let refused = async_imap::error::Error::No(
            "code: None, info: Some(\"[UNAVAILABLE] Service temporarily unavailable\")".into(),
        );
        assert!(imap_move_can_fall_back(&refused));
        assert!(imap_move_can_fall_back(&async_imap::error::Error::Bad(
            "unknown command".into()
        )));
        assert!(!imap_move_can_fall_back(
            &async_imap::error::Error::ConnectionLost
        ));
    }

    #[test]
    fn imap_empty_set_error_is_case_insensitive() {
        assert!(imap_empty_set_error(
            "NO UID STORE failed: No matching messages"
        ));
        assert!(imap_empty_set_error("No messages in mailbox"));
        assert!(!imap_empty_set_error("NO [ALERT] Server busy"));
    }

    #[test]
    fn imap_date_text_formats_rfc3501_date() {
        let date = NaiveDate::from_ymd_opt(2026, 8, 24).unwrap();
        assert_eq!(imap_date_text(date), "24-Aug-2026");
    }

    #[test]
    fn imap_search_before_inclusive_is_exclusive_of_next_day() {
        let through = NaiveDate::from_ymd_opt(2026, 8, 24).unwrap();
        assert_eq!(imap_search_before_inclusive(through), "BEFORE 25-Aug-2026");
    }

    #[test]
    fn imap_search_before_inclusive_handles_month_end() {
        let through = NaiveDate::from_ymd_opt(2026, 1, 31).unwrap();
        assert_eq!(imap_search_before_inclusive(through), "BEFORE 1-Feb-2026");
    }

    #[test]
    fn same_sign_flag_changes_share_one_store() {
        assert_eq!(
            flag_store_queries(Some(true), Some(true)),
            vec!["+FLAGS.SILENT (\\Seen \\Flagged)".to_string()]
        );
        assert_eq!(
            flag_store_queries(Some(false), Some(false)),
            vec!["-FLAGS.SILENT (\\Seen \\Flagged)".to_string()]
        );
    }

    #[test]
    fn opposite_flag_changes_need_two_stores_and_none_needs_none() {
        assert_eq!(
            flag_store_queries(Some(true), Some(false)),
            vec![
                "+FLAGS.SILENT (\\Seen)".to_string(),
                "-FLAGS.SILENT (\\Flagged)".to_string(),
            ]
        );
        assert_eq!(
            flag_store_queries(None, Some(true)),
            vec!["+FLAGS.SILENT (\\Flagged)".to_string()]
        );
        assert!(flag_store_queries(None, None).is_empty());
    }

    #[test]
    fn format_uid_set_chunks_handles_the_largest_uid() {
        assert_eq!(
            format_uid_set_chunks(&[u32::MAX - 1, u32::MAX], 250),
            vec![format!("{}:{}", u32::MAX - 1, u32::MAX)]
        );
        assert!(format_uid_set_chunks(&[], 250).is_empty());
        assert!(format_uid_set_chunks(&[1], 0).is_empty());
    }

    #[test]
    fn unsorted_search_output_becomes_one_unbounded_set() {
        assert_eq!(
            format_uid_set_chunks(&[9, 3, 1, 2, 3], usize::MAX),
            vec!["1:3,9".to_string()]
        );
    }

    #[test]
    fn format_uid_set_chunks_compresses_ranges() {
        assert_eq!(
            format_uid_set_chunks(&[1, 2, 3, 5, 10], 250),
            vec!["1:3,5,10".to_string()]
        );
    }

    #[test]
    fn format_uid_set_chunks_splits_by_uid_count() {
        assert_eq!(
            format_uid_set_chunks(&[1, 2, 3, 4], 2),
            vec!["1:2".to_string(), "3:4".to_string()]
        );
    }
}
