//! The network state on macOS (Network.framework's path monitor, called by
//! hand: no crate in the lock wraps it).
//!
//! Read from docs/source, not run: only `cargo check` for
//! `x86_64-apple-darwin` reaches it on the build machine. The monitor calls
//! its handler on its own serial queue, once soon after it starts (the
//! state then) and again on each change of the default path. It watches for
//! the whole run, so the monitor and its queue are never cancelled or freed.

use std::ffi::c_void;

use block2::RcBlock;
use dispatch2::DispatchQueue;

use crate::network_state::{Reach, reach_of_path_status};

#[link(name = "Network", kind = "framework")]
unsafe extern "C" {
    fn nw_path_monitor_create() -> *mut c_void;
    fn nw_path_monitor_set_update_handler(
        monitor: *mut c_void,
        handler: &block2::Block<dyn Fn(*mut c_void)>,
    );
    fn nw_path_monitor_set_queue(monitor: *mut c_void, queue: *mut c_void);
    fn nw_path_monitor_start(monitor: *mut c_void);
    fn nw_path_get_status(path: *mut c_void) -> i32;
}

/// Start watching; `changed` gets the state at start and after each change,
/// on the monitor's own queue.
pub fn watch(changed: impl Fn(Option<Reach>) + 'static) {
    let queue = DispatchQueue::new("email.alcedo.Desktop.network", None);
    let handler = RcBlock::new(move |path: *mut c_void| {
        // SAFETY: the monitor hands its handler a valid `nw_path_t` for the
        // length of the call.
        let status = unsafe { nw_path_get_status(path) };
        changed(reach_of_path_status(status));
    });
    // SAFETY: plain C calls in the documented order (create, handler, queue,
    // start). The monitor copies the block; the queue is kept for the whole
    // run (below), so nothing the monitor uses is ever freed.
    unsafe {
        let monitor = nw_path_monitor_create();
        if monitor.is_null() {
            return;
        }
        nw_path_monitor_set_update_handler(monitor, &handler);
        let queue_ptr = &*queue as *const DispatchQueue as *mut c_void;
        nw_path_monitor_set_queue(monitor, queue_ptr);
        nw_path_monitor_start(monitor);
    }
    // Kept for the run, whether or not the monitor retains it.
    std::mem::forget(queue);
}
