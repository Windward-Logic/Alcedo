//! IDLE on INBOX: DONE on command, 25-minute restart, EXISTS/EXPUNGE handling.

use std::time::Duration;

use alcedo_core::Result;
use async_imap::{
    Session,
    extensions::idle::{Handle, IdleResponse},
    imap_proto::{Response, types::MailboxDatum},
};
use stop_token::StopSource;
use tracing::debug;

use crate::client::ImapContext;
use crate::tls::ImapTransport;

/// RFC 2177 recommends restarting IDLE before 29 minutes; we use 25.
const IDLE_RESTART_TIMEOUT: Duration = Duration::from_secs(25 * 60);

/// Unsolicited mailbox change while IDLE is active.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum IdleNotification {
    Exists(u32),
    Expunge(u32),
    Updated,
}

/// Result of one IDLE wait cycle.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum IdleWaitResult {
    Notification(IdleNotification),
    Timeout,
    Interrupted,
}

/// IDLE controller for a selected mailbox (typically INBOX).
pub struct IdleSession {
    handle: Handle<ImapTransport>,
}

impl IdleSession {
    /// Take ownership of the session and prepare for IDLE (mailbox must already be SELECTed).
    pub fn new(session: Session<ImapTransport>) -> Self {
        Self {
            handle: session.idle(),
        }
    }

    /// Send `IDLE` and wait for the server continuation.
    pub async fn init(&mut self) -> Result<()> {
        let result = self.handle.init().await;
        result.imap_ctx(|| "IDLE init failed".to_string())
    }

    /// Block until a mailbox update, manual `DONE` (via stop token), or 25-minute timeout.
    ///
    /// Returns a [`StopSource`] that sends `DONE` when stopped.
    pub fn wait(
        &mut self,
    ) -> (
        impl std::future::Future<Output = Result<IdleWaitResult>> + '_,
        StopSource,
    ) {
        let (fut, stop) = self.handle.wait_with_timeout(IDLE_RESTART_TIMEOUT);
        let mapped = async move {
            Ok(
                match fut.await.imap_ctx(|| "IDLE wait failed".to_string())? {
                    IdleResponse::Timeout => IdleWaitResult::Timeout,
                    IdleResponse::ManualInterrupt => IdleWaitResult::Interrupted,
                    IdleResponse::NewData(resp) => {
                        IdleWaitResult::Notification(parse_idle_notification(resp.parsed()))
                    }
                },
            )
        };
        (mapped, stop)
    }

    /// Send `DONE` and return the underlying authenticated session.
    pub async fn done(self) -> Result<Session<ImapTransport>> {
        let result = self.handle.done().await;
        result.imap_ctx(|| "IDLE DONE failed".to_string())
    }
}

fn parse_idle_notification(resp: &Response<'_>) -> IdleNotification {
    match resp {
        Response::MailboxData(MailboxDatum::Exists(count)) => {
            debug!(count, "IDLE EXISTS");
            IdleNotification::Exists(*count)
        }
        Response::Expunge(seq) => {
            debug!(seq, "IDLE EXPUNGE");
            IdleNotification::Expunge(*seq)
        }
        // RECENT, flag FETCHes and anything else: re-sync to find out what changed.
        _ => IdleNotification::Updated,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn idle_restart_is_25_minutes() {
        assert_eq!(IDLE_RESTART_TIMEOUT, Duration::from_secs(1500));
    }

    #[test]
    fn idle_notifications_map_exists_expunge_and_other_data() {
        assert_eq!(
            parse_idle_notification(&Response::MailboxData(MailboxDatum::Exists(7))),
            IdleNotification::Exists(7)
        );
        assert_eq!(
            parse_idle_notification(&Response::Expunge(3)),
            IdleNotification::Expunge(3)
        );
        assert_eq!(
            parse_idle_notification(&Response::MailboxData(MailboxDatum::Recent(1))),
            IdleNotification::Updated
        );
    }
}
