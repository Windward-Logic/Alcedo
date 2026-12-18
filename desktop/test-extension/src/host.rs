//! The echo extension's host side: the app-side I/O of the seam, here a
//! reply to the rules, toasts, and a file asked for with the app's dialog.

use std::io::Read;
use std::path::Path;

use alcedo_desktop_app::{FilePick, HostContext, HostExtension, PickAnswer};
use serde_json::Value;

use crate::{HostAnswer, HostRequest, NAME};

/// The most of a picked file echo reads.
const PICK_READ_MAX: u64 = 64 * 1024;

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
            Ok(HostRequest::PickFile) => pick_file(ctx),
            // Said aloud: this is a test extension, and a silent drop would hide a typo.
            Err(_) => ctx.toast("Echo host: unknown request".into()),
        }
    }
}

/// Ask for a text file; toast its size, never its name or path. The file is
/// read on a thread of its own: the answer comes on the app's bridge task.
fn pick_file(ctx: HostContext) {
    let pick = match FilePick::new("Echo file", "Echo text", &["txt"]) {
        Ok(pick) => pick,
        Err(err) => return ctx.toast(format!("Echo pick refused: {err}")),
    };
    let answered = ctx.clone();
    ctx.pick_file(pick, move |answer| match answer {
        PickAnswer::Chosen(path) => {
            std::thread::spawn(move || {
                let text = match read_capped(&path) {
                    Ok(bytes) => format!("Echo picked {bytes} bytes"),
                    Err(_) => "Echo could not read the file".to_string(),
                };
                answered.toast(text);
            });
        }
        PickAnswer::Cancelled => answered.toast("Echo pick cancelled".into()),
        PickAnswer::Busy => answered.toast("Echo picker busy".into()),
    });
}

/// How many bytes `path` holds, up to [`PICK_READ_MAX`].
fn read_capped(path: &Path) -> std::io::Result<usize> {
    let mut bytes = Vec::new();
    std::fs::File::open(path)?
        .take(PICK_READ_MAX)
        .read_to_end(&mut bytes)
}
