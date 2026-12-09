//! Rounded bottom window corners, as GNOME Alcedo has them (libadwaita, 15 px).
//!
//! GTK keeps drawing the frame: title bar, shadow and resize edges. A style
//! rule rounds the frame's bottom corners, the webview leaves those corners
//! see-through, and the page is told whether to round its own corners. The
//! corners are square when the window is maximized, tiled (snapped to an edge)
//! or fullscreen, and when GTK does not draw the frame itself.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use serde::Serialize;

/// Event the page listens to; it carries a [`WindowFrame`].
pub const FRAME_EVENT: &str = "alcedo://window-frame";

/// libadwaita's window radius, which Yaru's GTK 3 frame also uses on top.
pub const CORNER_RADIUS_PX: u32 = 15;

/// What the page needs to draw its corners.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct WindowFrame {
    pub rounded: bool,
    pub radius_px: u32,
}

/// The window states that decide the corners, as GTK reports them.
#[derive(Clone, Copy, Debug, Default)]
pub struct Placement {
    /// GTK draws the frame itself, with a see-through shadow area.
    pub is_client_drawn: bool,
    pub is_maximized: bool,
    pub is_fullscreen: bool,
    /// Snapped to one or more screen edges.
    pub is_tiled: bool,
}

/// Rounded only when the window floats freely in a frame GTK draws.
pub fn frame_for(placement: Placement) -> WindowFrame {
    let fills_an_edge = placement.is_maximized || placement.is_fullscreen || placement.is_tiled;
    WindowFrame {
        rounded: placement.is_client_drawn && !fills_an_edge,
        radius_px: CORNER_RADIUS_PX,
    }
}

/// GTK style rule rounding the frame's bottom corners. The top corners stay as
/// the theme draws them, and the rule matches only the states [`frame_for`]
/// rounds, so maximized and tiled windows keep the theme's square corners.
pub fn gtk_frame_css(radius_px: u32) -> String {
    format!(
        "window.csd:not(.solid-csd):not(.maximized):not(.fullscreen):not(.tiled)\
         :not(.tiled-top):not(.tiled-right):not(.tiled-bottom):not(.tiled-left) decoration {{\
         border-bottom-left-radius: {radius_px}px; border-bottom-right-radius: {radius_px}px; }}"
    )
}

/// The latest frame, shared by the GTK signal (writer, main thread) and the
/// `window_frame` command (reader). Starts square until GTK reports a state.
#[derive(Clone, Default)]
pub struct FrameState(Arc<AtomicBool>);

impl FrameState {
    pub fn current(&self) -> WindowFrame {
        WindowFrame {
            rounded: self.0.load(Ordering::Relaxed),
            radius_px: CORNER_RADIUS_PX,
        }
    }

    /// Stores `frame`; true when it differs from the stored one.
    fn replace(&self, frame: WindowFrame) -> bool {
        self.0.swap(frame.rounded, Ordering::Relaxed) != frame.rounded
    }
}

/// Rounds the main window's corners and keeps the page told. Linux only: other
/// systems draw their own frames, and the page stays square there.
#[cfg(target_os = "linux")]
pub fn install(window: &tauri::WebviewWindow, state: FrameState) -> tauri::Result<()> {
    use gtk::prelude::*;
    use tauri::{Emitter, window::Color};

    // See-through window background and webview: the page paints everything
    // inside its own rounded corners.
    window.set_background_color(Some(Color(0, 0, 0, 0)))?;

    let gtk_window = window.gtk_window()?;
    let provider = gtk::CssProvider::new();
    if let Err(err) = provider.load_from_data(gtk_frame_css(CORNER_RADIUS_PX).as_bytes()) {
        tracing::warn!(%err, "window corners stay square");
        return Ok(());
    }
    gtk_window
        .style_context()
        .add_provider(&provider, gtk::STYLE_PROVIDER_PRIORITY_APPLICATION);

    let page = window.clone();
    gtk_window.connect_window_state_event(move |gtk_window, event| {
        let frame = frame_for(placement_of(gtk_window, event.new_window_state()));
        if state.replace(frame) {
            tracing::debug!(rounded = frame.rounded, "window corners changed");
            if let Err(err) = page.emit_to(page.label(), FRAME_EVENT, frame) {
                tracing::debug!(%err, "page not told about the corners");
            }
        }
        gtk::glib::Propagation::Proceed
    });
    Ok(())
}

#[cfg(target_os = "linux")]
fn placement_of(gtk_window: &gtk::ApplicationWindow, state: gtk::gdk::WindowState) -> Placement {
    use gtk::gdk::WindowState;
    use gtk::prelude::*;

    let style = gtk_window.style_context();
    let tiled = WindowState::TILED
        | WindowState::TOP_TILED
        | WindowState::RIGHT_TILED
        | WindowState::BOTTOM_TILED
        | WindowState::LEFT_TILED;
    Placement {
        is_client_drawn: style.has_class("csd") && !style.has_class("solid-csd"),
        is_maximized: state.contains(WindowState::MAXIMIZED),
        is_fullscreen: state.contains(WindowState::FULLSCREEN),
        is_tiled: state.intersects(tiled),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn floating() -> Placement {
        Placement {
            is_client_drawn: true,
            ..Placement::default()
        }
    }

    #[test]
    fn floating_window_in_a_gtk_frame_is_rounded() {
        assert!(frame_for(floating()).rounded);
    }

    #[test]
    fn window_filling_an_edge_is_square() {
        for placement in [
            Placement {
                is_maximized: true,
                ..floating()
            },
            Placement {
                is_fullscreen: true,
                ..floating()
            },
            Placement {
                is_tiled: true,
                ..floating()
            },
        ] {
            assert!(!frame_for(placement).rounded, "{placement:?}");
        }
    }

    #[test]
    fn window_framed_by_the_desktop_is_square() {
        assert!(!frame_for(Placement::default()).rounded);
    }

    #[test]
    fn gtk_rule_rounds_only_the_bottom_corners_of_a_floating_frame() {
        let css = gtk_frame_css(15);
        assert!(css.contains("border-bottom-left-radius: 15px"));
        assert!(css.contains("border-bottom-right-radius: 15px"));
        assert!(
            !css.contains("border-radius:"),
            "top corners stay the theme's"
        );
        for state in [".maximized", ".fullscreen", ".tiled", ".solid-csd"] {
            assert!(css.contains(&format!(":not({state})")), "{state}");
        }
    }

    #[test]
    fn frame_state_reports_changes_only() {
        let state = FrameState::default();
        assert!(!state.current().rounded);
        assert!(state.replace(frame_for(floating())));
        assert!(!state.replace(frame_for(floating())));
        assert!(state.current().rounded);
    }
}
