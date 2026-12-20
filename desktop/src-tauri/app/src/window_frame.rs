//! The app draws its own title bar on Linux, as GNOME Alcedo does: no system
//! bar, window buttons in the page's top row, and all four corners rounded
//! (libadwaita, 15 px).
//!
//! GTK keeps drawing the rest of the frame: shadow and resize edges. Its title
//! bar is replaced by an empty one, a style rule rounds the frame, the webview
//! leaves the corners see-through, and the page is told what to draw. The
//! corners are square when the window is maximized, tiled (snapped to an edge)
//! or fullscreen, and when the frame has no see-through shadow area. Other
//! systems keep their own title bar, and the page draws none there.

#[cfg(target_os = "linux")]
use alcedo_app::contract::AccentPaintDto;
use serde::{Deserialize, Serialize};
use tauri::WebviewWindow;

/// Event the page listens to; it carries a [`WindowFrame`].
#[cfg(target_os = "linux")]
pub const FRAME_EVENT: &str = "alcedo://window-frame";

/// libadwaita's window radius, which Yaru's GTK 3 frame also uses on top.
pub const CORNER_RADIUS_PX: u32 = 15;

/// What the page needs to draw its corners and title bar.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct WindowFrame {
    pub rounded: bool,
    pub radius_px: u32,
    pub maximized: bool,
    /// The window buttons the page draws; `None` where the system draws a
    /// title bar of its own.
    pub buttons: Option<ButtonLayout>,
}

impl WindowFrame {
    /// A window the system frames: square, and nothing for the page to draw.
    fn drawn_by_system() -> Self {
        Self {
            rounded: false,
            radius_px: CORNER_RADIUS_PX,
            maximized: false,
            buttons: None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum WindowButton {
    Minimize,
    Maximize,
    Close,
}

/// The window buttons at each end of the title bar, in the desktop's order.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct ButtonLayout {
    pub start: Vec<WindowButton>,
    pub end: Vec<WindowButton>,
}

#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
impl ButtonLayout {
    /// Reads GTK's `gtk-decoration-layout` ("menu:minimize,maximize,close":
    /// the start, a colon, the end). Names the app has no button for (the
    /// application menu, the window icon) are left out.
    pub fn parse(layout: &str) -> Self {
        let (start, end) = layout.split_once(':').unwrap_or((layout, ""));
        Self {
            start: buttons_in(start),
            end: buttons_in(end),
        }
    }
}

fn buttons_in(side: &str) -> Vec<WindowButton> {
    side.split(',')
        .filter_map(|name| match name.trim() {
            "minimize" => Some(WindowButton::Minimize),
            "maximize" => Some(WindowButton::Maximize),
            "close" => Some(WindowButton::Close),
            _ => None,
        })
        .collect()
}

/// What the page's title bar asks of its own window.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WindowAction {
    /// Move the window with the pointer, until the button is let go.
    Drag,
    Minimize,
    ToggleMaximize,
    /// As the system's close button: the window's close rules still decide.
    Close,
}

pub fn carry_out(window: &WebviewWindow, action: WindowAction) -> tauri::Result<()> {
    match action {
        WindowAction::Drag => window.start_dragging(),
        WindowAction::Minimize => window.minimize(),
        WindowAction::ToggleMaximize if window.is_maximized()? => window.unmaximize(),
        WindowAction::ToggleMaximize => window.maximize(),
        WindowAction::Close => window.close(),
    }
}

/// The window states that decide the corners, as GTK reports them.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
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
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub fn frame_for(placement: Placement, buttons: ButtonLayout) -> WindowFrame {
    let fills_an_edge = placement.is_maximized || placement.is_fullscreen || placement.is_tiled;
    WindowFrame {
        rounded: placement.is_client_drawn && !fills_an_edge,
        maximized: placement.is_maximized,
        buttons: Some(buttons),
        ..WindowFrame::drawn_by_system()
    }
}

/// GTK style rule rounding the frame's corners. It matches only the states
/// [`frame_for`] rounds, so maximized and tiled windows stay square.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub fn gtk_frame_css(radius_px: u32) -> String {
    format!(
        "window.csd:not(.solid-csd):not(.maximized):not(.fullscreen):not(.tiled)\
         :not(.tiled-top):not(.tiled-right):not(.tiled-bottom):not(.tiled-left) decoration {{\
         border-radius: {radius_px}px; }}"
    )
}

/// The frame of `window` now. Main thread.
#[cfg(target_os = "linux")]
pub fn current(window: &WebviewWindow) -> tauri::Result<WindowFrame> {
    use gtk::prelude::*;

    let gtk_window = window.gtk_window()?;
    let state = gtk_window
        .window()
        .map_or(gtk::gdk::WindowState::empty(), |shown| shown.state());
    Ok(frame_for(placement_of(&gtk_window, state), button_layout()))
}

#[cfg(not(target_os = "linux"))]
pub fn current(_window: &WebviewWindow) -> tauri::Result<WindowFrame> {
    Ok(WindowFrame::drawn_by_system())
}

/// Takes the system's title bar off a window built hidden, rounds its corners,
/// keeps its page told, and shows it. GTK can only change the title bar before
/// the first show. Main thread.
#[cfg(target_os = "linux")]
pub fn install_and_show(window: &WebviewWindow) -> tauri::Result<()> {
    use gtk::prelude::*;
    use tauri::{Emitter, window::Color};

    // See-through window background and webview: the page paints everything
    // inside its own rounded corners.
    window.set_background_color(Some(Color(0, 0, 0, 0)))?;

    let gtk_window = window.gtk_window()?;
    // An empty bar, not "undecorated": GTK then still draws the shadow and
    // takes the resize edges outside the page.
    let no_bar = gtk::EventBox::new();
    no_bar.set_no_show_all(true);
    gtk_window.set_titlebar(Some(&no_bar));

    let provider = gtk::CssProvider::new();
    match provider.load_from_data(gtk_frame_css(CORNER_RADIUS_PX).as_bytes()) {
        Ok(()) => gtk_window
            .style_context()
            .add_provider(&provider, gtk::STYLE_PROVIDER_PRIORITY_APPLICATION),
        Err(err) => tracing::warn!(%err, "the window's corners keep the theme's shape"),
    }

    let page = window.clone();
    let told = std::cell::RefCell::new(None);
    gtk_window.connect_window_state_event(move |gtk_window, event| {
        let frame = frame_for(
            placement_of(gtk_window, event.new_window_state()),
            button_layout(),
        );
        if told.borrow().as_ref() != Some(&frame) {
            tracing::debug!(?frame, "window frame changed");
            if let Err(err) = page.emit_to(page.label(), FRAME_EVENT, &frame) {
                tracing::debug!(%err, "page not told about its frame");
            }
            told.replace(Some(frame));
        }
        gtk::glib::Propagation::Proceed
    });
    window.show()
}

#[cfg(not(target_os = "linux"))]
pub fn install_and_show(_window: &WebviewWindow) -> tauri::Result<()> {
    Ok(())
}

/// Gives the help window, built hidden, a title bar in the accent colour, and
/// shows it. That window's page may call nothing (no IPC), so it cannot have
/// buttons of its own and keeps a bar GTK draws. Main thread.
#[cfg(target_os = "linux")]
pub fn install_accent_bar_and_show(
    window: &WebviewWindow,
    accent: &AccentPaintDto,
) -> tauri::Result<()> {
    use gtk::prelude::*;

    let gtk_window = window.gtk_window()?;
    let bar = gtk::HeaderBar::new();
    bar.set_show_close_button(true);
    bar.set_title(Some(&window.title()?));
    bar.style_context().add_class(ACCENT_BAR_CLASS);
    let provider = gtk::CssProvider::new();
    match provider.load_from_data(accent_bar_css(accent).as_bytes()) {
        Ok(()) => {
            if let Some(screen) = WidgetExt::screen(&gtk_window) {
                gtk::StyleContext::add_provider_for_screen(
                    &screen,
                    &provider,
                    gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
                );
                gtk_window.connect_destroy(move |_| {
                    gtk::StyleContext::remove_provider_for_screen(&screen, &provider);
                });
            }
        }
        Err(err) => tracing::warn!(%err, "the help window's bar keeps the theme's colours"),
    }
    bar.show_all();
    gtk_window.set_titlebar(Some(&bar));
    window.show()
}

#[cfg(target_os = "linux")]
const ACCENT_BAR_CLASS: &str = "alcedo-accent-bar";

/// The accent bar's GTK style: the accent behind, its text colour on the title
/// and the window buttons, in focused and unfocused windows alike.
#[cfg(target_os = "linux")]
fn accent_bar_css(accent: &AccentPaintDto) -> String {
    let AccentPaintDto {
        accent, accent_fg, ..
    } = accent;
    format!(
        "headerbar.{ACCENT_BAR_CLASS}, headerbar.{ACCENT_BAR_CLASS}:backdrop {{\
         background: {accent}; color: {accent_fg}; box-shadow: none; }}\
         headerbar.{ACCENT_BAR_CLASS} .title, headerbar.{ACCENT_BAR_CLASS} .title:backdrop,\
         headerbar.{ACCENT_BAR_CLASS} button.titlebutton,\
         headerbar.{ACCENT_BAR_CLASS} button.titlebutton:backdrop {{ color: {accent_fg}; }}"
    )
}

/// The desktop's window buttons, as GTK was told them.
#[cfg(target_os = "linux")]
fn button_layout() -> ButtonLayout {
    use gtk::prelude::*;

    gtk::Settings::default()
        .and_then(|settings| settings.gtk_decoration_layout())
        .map(|layout| ButtonLayout::parse(&layout))
        .unwrap_or_default()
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

    fn is_rounded(placement: Placement) -> bool {
        frame_for(placement, ButtonLayout::default()).rounded
    }

    #[test]
    fn floating_window_in_a_gtk_frame_is_rounded() {
        assert!(is_rounded(floating()));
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
            assert!(!is_rounded(placement), "{placement:?}");
        }
    }

    #[test]
    fn window_with_no_see_through_frame_is_square() {
        assert!(!is_rounded(Placement::default()));
    }

    #[test]
    fn gtk_rule_rounds_only_a_floating_frame() {
        let css = gtk_frame_css(15);
        assert!(css.contains("border-radius: 15px"));
        for state in [".maximized", ".fullscreen", ".tiled", ".solid-csd"] {
            assert!(css.contains(&format!(":not({state})")), "{state}");
        }
    }

    #[test]
    fn window_buttons_follow_the_desktops_layout() {
        use WindowButton::{Close, Maximize, Minimize};
        for (layout, start, end) in [
            (
                ":minimize,maximize,close",
                vec![],
                vec![Minimize, Maximize, Close],
            ),
            ("appmenu:close", vec![], vec![Close]),
            (
                "close,minimize:maximize",
                vec![Close, Minimize],
                vec![Maximize],
            ),
            ("close", vec![Close], vec![]),
            ("", vec![], vec![]),
        ] {
            assert_eq!(
                ButtonLayout::parse(layout),
                ButtonLayout { start, end },
                "{layout}"
            );
        }
    }
}
