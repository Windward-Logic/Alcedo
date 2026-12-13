//! One command's answer, read up to its own tagged status line.
//!
//! async-imap's `uid_search`, `fetch`, `uid_fetch`, `uid_store`, `expunge`,
//! `uid_expunge` and `list` stop at the tagged line
//! and drop it, so a server's `NO` or `BAD` comes back as success with
//! whatever arrived first (usually nothing), and so does a connection that
//! ends part way. Callers read that as "no such message", "nothing
//! changed" or "done". Those commands are sent with `run_command` and their answer is
//! read here instead.

use alcedo_core::{Error, Result};
use async_imap::Session;
use async_imap::imap_proto::{RequestId, Response, ResponseCode, Status};
use tracing::debug;

use crate::client::ImapContext;
use crate::tls::ImapTransport;

/// The server's `NO` or `BAD` to one command.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Refusal {
    status: &'static str,
    says_no_match: bool,
}

impl Refusal {
    fn new(status: &Status, information: Option<&str>) -> Self {
        let status = match status {
            Status::No => "NO",
            Status::Bad => "BAD",
            _ => "an unexpected status",
        };
        Self {
            says_no_match: status == "NO" && information.is_some_and(says_no_message_matched),
            status,
        }
    }

    /// `{command}: server answered NO`. Servers echo arguments back (a
    /// Message-ID, the words searched for, a folder name), so their own words
    /// went to a debug line only; the status alone cannot look like a dropped
    /// connection, a sign-in failure or an empty set to the matchers that
    /// read error texts.
    pub(crate) fn into_error(self, command: &str) -> Error {
        Error::Imap(format!("{command}: server answered {}", self.status))
    }

    /// A `NO` whose words say the set named no message ("No matching
    /// messages"), which a `STORE` or `EXPUNGE` of `1:*` on an empty folder
    /// can get. Only those commands may read it as "nothing to do"; a `BAD`
    /// never means that.
    pub(crate) fn says_no_match(self) -> bool {
        self.says_no_match
    }
}

fn says_no_message_matched(information: &str) -> bool {
    let lower = information.to_ascii_lowercase();
    lower.contains("no matching") || lower.contains("no messages")
}

/// One response that is not the awaited tagged line.
pub(crate) struct Untagged<'a> {
    pub(crate) parsed: &'a Response<'a>,
    raw: &'a [u8],
}

impl Untagged<'_> {
    /// An owned copy of this response, for answers kept after the read
    /// (FETCH data). async-imap's parsed response borrows its buffer and
    /// cannot be cloned, so the raw bytes are parsed again.
    pub(crate) fn to_owned_response(&self) -> Option<Response<'static>> {
        let parsed = async_imap::imap_proto::parser::parse_response(self.raw);
        parsed.ok().map(|(_, response)| response.into_owned())
    }
}

/// Send `command` (`label` names it in errors and logs) and read its answer
/// with [`read_tagged_answer`].
pub(crate) async fn run_and_read(
    session: &mut Session<ImapTransport>,
    command: &str,
    label: &str,
    untagged: impl FnMut(Untagged<'_>),
) -> Result<std::result::Result<(), Refusal>> {
    let tag = session.run_command(command).await;
    let tag = tag.imap_ctx(|| label.to_string())?;
    read_tagged_answer(session, &tag, label, untagged).await
}

/// Read the answer to the command tagged `tag` up to its own tagged line,
/// handing every other response (untagged data, a late answer to an earlier
/// command) to `untagged`.
///
/// `Ok(Ok(()))` on `OK`, `Ok(Err(refusal))` on `NO` or `BAD`. An error when
/// the transport fails, or `{label}: connection lost` when the connection
/// ends first (a clean TLS close: server restart, idle timeout), which the
/// worker reads as a reason to reconnect.
pub(crate) async fn read_tagged_answer(
    session: &mut Session<ImapTransport>,
    tag: &RequestId,
    label: &str,
    mut untagged: impl FnMut(Untagged<'_>),
) -> Result<std::result::Result<(), Refusal>> {
    loop {
        let response = session.read_response().await;
        let Some(response) = response.imap_ctx(|| label.to_string())? else {
            return Err(Error::Imap(format!("{label}: connection lost")));
        };
        if let Response::Done {
            tag: done,
            status,
            code,
            information,
        } = response.parsed()
            && done == tag
        {
            return Ok(tagged_status(
                label,
                status,
                code.as_ref(),
                information.as_deref(),
            ));
        }
        untagged(Untagged {
            parsed: response.parsed(),
            raw: response.borrow_owner(),
        });
    }
}

fn tagged_status(
    label: &str,
    status: &Status,
    code: Option<&ResponseCode<'_>>,
    information: Option<&str>,
) -> std::result::Result<(), Refusal> {
    if *status == Status::Ok {
        return Ok(());
    }
    debug!(
        label,
        ?status,
        ?code,
        information,
        "wire: server refused a command"
    );
    Err(Refusal::new(status, information))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_refusal_names_the_command_and_status_only() {
        let refusal = Refusal::new(&Status::Bad, Some("Unknown argument <a@b.c>"));

        assert_eq!(
            refusal.into_error("UID SEARCH").to_string(),
            "imap: UID SEARCH: server answered BAD"
        );
    }

    #[test]
    fn only_a_no_that_says_the_set_was_empty_reads_as_empty() {
        assert!(Refusal::new(&Status::No, Some("No matching messages")).says_no_match());
        assert!(Refusal::new(&Status::No, Some("NO MESSAGES in mailbox")).says_no_match());
        assert!(!Refusal::new(&Status::No, Some("Permission denied")).says_no_match());
        assert!(!Refusal::new(&Status::No, None).says_no_match());
        assert!(!Refusal::new(&Status::Bad, Some("No messages")).says_no_match());
    }
}
