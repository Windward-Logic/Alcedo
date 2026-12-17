//! The echo extension's host side: the app-side I/O of the seam, here only a
//! reply to the rules and a toast.

use alcedo_desktop_app::{HostContext, HostExtension};
use serde_json::Value;

use crate::{HostAnswer, HostRequest, NAME};

pub struct EchoHost;

impl HostExtension for EchoHost {
    fn name(&self) -> &'static str {
        NAME
    }

    fn handle(&self, request: Value, ctx: HostContext) {
        match serde_json::from_value::<HostRequest>(request) {
            Ok(HostRequest::Hello) => {
                if let Ok(answer) = serde_json::to_value(HostAnswer::Hi) {
                    ctx.tell_rules(answer);
                }
            }
            Ok(HostRequest::GuideLength) => {
                let length = ctx.help_guide_text().chars().count();
                ctx.toast(format!("Echo guide: {length} characters"));
            }
            // Said aloud: this is a test extension, and a silent drop would hide a typo.
            Err(_) => ctx.toast("Echo host: unknown request".into()),
        }
    }
}
