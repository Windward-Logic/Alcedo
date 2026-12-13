//! The unread badge and the urgency hint (task 6.4).

use alcedo_app::state::desktop::attention::AttentionCall;

use crate::bridge::{Bridge, Host};

pub(super) fn carry_out<H: Host>(bridge: &mut Bridge<H>, call: AttentionCall) {
    match call {
        AttentionCall::Set { unread, urgent } => {
            tracing::debug!(unread, urgent, "unread badge");
            bridge.platform.badge.set(unread, urgent);
        }
    }
}
