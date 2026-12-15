//! The echo extension's engine side: runs on the sync runtime.

use alcedo_core::{EnvelopeListKind, ExtensionMessage, SyncEvent};
use alcedo_sync::server_rules::BoxFuture;
use alcedo_sync::{SyncContext, SyncExtension};

use crate::{LIST_LENGTH, NAME, Request, reply_to};

pub struct EchoSync;

impl SyncExtension for EchoSync {
    fn name(&self) -> &'static str {
        NAME
    }

    fn handle_command(&self, payload: serde_json::Value, ctx: SyncContext) -> BoxFuture<'_, ()> {
        Box::pin(async move {
            let Ok(request) = serde_json::from_value::<Request>(payload) else {
                ctx.emit_error("echo: unknown request");
                return;
            };
            if let Some(event) = reply_to(&request) {
                ctx.emit(SyncEvent::Extension(ExtensionMessage::new(NAME, &event)));
                return;
            }
            if let Request::Fill { list } = request {
                match ctx.store().unified_inbox(LIST_LENGTH, 0).await {
                    Ok(envelopes) => ctx.emit(SyncEvent::EnvelopesReplaced {
                        envelopes,
                        kind: EnvelopeListKind::Extension(list),
                    }),
                    Err(error) => {
                        ctx.emit_error(format!("echo: could not read the Inbox: {error}"))
                    }
                }
            }
        })
    }
}
