//! Opening an attachment and the dialogs that choose where it is saved
//! (task 6.7a). The dialogs' answers come back as platform events. Never a
//! path in a log: it can name the person's folders.

use alcedo_app::state::desktop::PlatformEvent;
use alcedo_app::state::desktop::attachments_open::{AttachmentCall, AttachmentEvent};
use chrono::{DateTime, Local};

use super::to_state;
use crate::bridge::{Bridge, Host, Request};

pub(super) fn on_event<H: Host>(
    bridge: &mut Bridge<H>,
    event: AttachmentEvent,
    now: &DateTime<Local>,
) {
    to_state(bridge, PlatformEvent::Attachment(event), now);
}

pub(super) fn carry_out<H: Host>(bridge: &mut Bridge<H>, call: AttachmentCall) {
    let replies = bridge.replies.clone();
    let answer = move |event: AttachmentEvent| {
        if let Some(replies) = replies.upgrade() {
            let _ = replies.send(Request::Platform(PlatformEvent::Attachment(event)));
        }
    };
    match call {
        AttachmentCall::Open { path } => {
            tracing::info!("opening an attachment with the system's app");
            bridge.platform.opener.open(&path);
        }
        AttachmentCall::ChooseSavePath {
            request,
            suggested_name,
        } => {
            tracing::info!(request, "asking where to save an attachment");
            bridge.platform.save_dialog.choose_file(
                &suggested_name,
                Box::new(move |path| answer(AttachmentEvent::SavePathChosen { request, path })),
            );
        }
        AttachmentCall::ChooseFolder { request } => {
            tracing::info!(request, "asking where to save every attachment");
            bridge
                .platform
                .save_dialog
                .choose_folder(Box::new(move |path| {
                    answer(AttachmentEvent::FolderChosen { request, path })
                }));
        }
    }
}
