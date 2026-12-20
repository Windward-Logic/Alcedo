//! One log line when files are dragged into a window, dropped on it or taken
//! away again, so a drop that attaches nothing shows where it stopped. A drop
//! the system cancels reads as "dragged in" then "left". Never the paths or
//! names: they are the person's own.

use tauri::{DragDropEvent, Window, WindowEvent};

pub fn record(window: &Window, event: &WindowEvent) {
    let WindowEvent::DragDrop(drag) = event else {
        return;
    };
    let window = window.label();
    match drag {
        DragDropEvent::Enter { paths, .. } => {
            tracing::info!(window, files = paths.len(), "files dragged in");
        }
        DragDropEvent::Drop { paths, position } => {
            let (files, x, y) = (paths.len(), position.x, position.y);
            tracing::info!(window, files, x, y, "files dropped");
        }
        DragDropEvent::Leave => tracing::info!(window, "file drag left"),
        // Every movement: not worth a line.
        _ => {}
    }
}
