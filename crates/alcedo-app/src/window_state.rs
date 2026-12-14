//! The main window's size, maximised state and place between runs (the
//! desktop app; plan decision 8). GNOME never saved its window size (it opens
//! at 1280×800), so the rule follows common mail apps (Thunderbird, Outlook,
//! Apple Mail): size, maximised and place are remembered, pop-out windows are
//! not.
//!
//! Pure: the monitors and whether the window system lets an app place its own
//! window are parameters. All sizes and places are logical pixels; each
//! monitor is turned into logical pixels by its own scale, so on a row of
//! monitors with mixed scales the overlap test is close, not exact.

use crate::contract::SettingsDto;
use crate::settings_rules::{WINDOW_HEIGHT, WINDOW_WIDTH};

/// How much of a saved window must still be on a monitor, in each direction,
/// for it to come back where it was (decision 8); else it is centred.
pub const MIN_VISIBLE_PX: u32 = 100;

/// Whether the window system lets the app say where its window goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Placing {
    /// Windows, macOS, X11.
    ByApp,
    /// Wayland: the shell places windows, reads back 0,0 and ignores a place
    /// asked for (spike S10). No place is saved or restored.
    BySystem,
}

/// How the window is shown when it reports a move or a size.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WindowMode {
    Normal,
    Maximized,
    /// Windows reports a minimised window at -32000,-32000 and 0×0.
    Minimized,
    /// macOS's green button. Neither size nor place is the normal one.
    Fullscreen,
}

/// A rectangle in logical pixels: a monitor's work area, or a window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
}

impl Rect {
    /// The width and height of the part both share (0 when apart).
    fn overlap(&self, other: &Rect) -> (u32, u32) {
        let span = |start_a: i32, len_a: u32, start_b: i32, len_b: u32| {
            let start = i64::from(start_a).max(i64::from(start_b));
            let end =
                (i64::from(start_a) + i64::from(len_a)).min(i64::from(start_b) + i64::from(len_b));
            // At most the shorter length, so it fits.
            (end - start).max(0) as u32
        };
        (
            span(self.x, self.width, other.x, other.width),
            span(self.y, self.height, other.y, other.height),
        )
    }

    fn area(&self) -> u64 {
        u64::from(self.width) * u64::from(self.height)
    }
}

/// The main window as the settings file keeps it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SavedWindow {
    /// The normal (un-maximised) size.
    pub width: u32,
    pub height: u32,
    pub maximized: bool,
    /// None: never saved, or saved where windows cannot be placed.
    pub position: Option<(i32, i32)>,
}

impl SavedWindow {
    pub fn from_settings(settings: &SettingsDto) -> Self {
        Self {
            width: settings.window_width,
            height: settings.window_height,
            maximized: settings.window_maximized,
            position: settings.window_x.zip(settings.window_y),
        }
    }
}

/// Where the window opens.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    At {
        x: i32,
        y: i32,
    },
    /// The window system chooses (first start, Wayland, no monitor known).
    BySystem,
}

/// How to build the main window at start.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RestorePlan {
    /// The normal size; a maximised window comes back to it.
    pub width: u32,
    pub height: u32,
    pub maximized: bool,
    pub place: Place,
}

/// How to open the main window from what was `saved`, on the monitors whose
/// work areas are `work_areas` (the primary first, when the system knows
/// it).
///
/// - A saved place is used only where the app may place its window, and
///   only if the saved frame still shows at least [`MIN_VISIBLE_PX`] in each
///   direction on one monitor; a frame on a monitor that is gone is centred
///   on the first monitor instead.
/// - The size is clamped to the work area of the monitor it opens on (a
///   window larger than the screen is maximised by the shell, and its normal
///   size would be the oversize one, spike S10). Where that monitor is not
///   known (Wayland, first start) it is clamped to the largest one: a window
///   that fits there is left alone, since the shell may well put it there.
pub fn restore_plan(saved: &SavedWindow, work_areas: &[Rect], placing: Placing) -> RestorePlan {
    let position = match placing {
        Placing::ByApp => saved.position,
        Placing::BySystem => None,
    };
    let frame = position.map(|(x, y)| Rect {
        x,
        y,
        width: saved.width,
        height: saved.height,
    });
    let showing_on = frame.and_then(|frame| most_overlapped(&frame, work_areas));
    let home = showing_on.or_else(|| largest(work_areas));
    let (width, height) = match home {
        Some(area) => clamp_size(saved.width, saved.height, area),
        None => (saved.width, saved.height),
    };
    let place = match (frame, showing_on, work_areas.first()) {
        (Some(frame), Some(_), _) => Place::At {
            x: frame.x,
            y: frame.y,
        },
        (Some(_), None, Some(first)) => centred(width, height, first),
        _ => Place::BySystem,
    };
    RestorePlan {
        width,
        height,
        maximized: saved.maximized,
        place,
    }
}

/// The work area that shows the most of `frame`, if any shows enough.
fn most_overlapped<'a>(frame: &Rect, work_areas: &'a [Rect]) -> Option<&'a Rect> {
    work_areas
        .iter()
        .map(|area| (area, frame.overlap(area)))
        .filter(|(_, (width, height))| *width >= MIN_VISIBLE_PX && *height >= MIN_VISIBLE_PX)
        .max_by_key(|(_, (width, height))| u64::from(*width) * u64::from(*height))
        .map(|(area, _)| area)
}

fn largest(work_areas: &[Rect]) -> Option<&Rect> {
    work_areas.iter().max_by_key(|area| area.area())
}

/// No larger than `area`, and no smaller than the settings allow (the
/// window's own minimum wins on a very small screen).
fn clamp_size(width: u32, height: u32, area: &Rect) -> (u32, u32) {
    (
        width.min(area.width).max(*WINDOW_WIDTH.start()),
        height.min(area.height).max(*WINDOW_HEIGHT.start()),
    )
}

fn centred(width: u32, height: u32, area: &Rect) -> Place {
    let offset =
        |room: u32, length: u32| i32::try_from(room.saturating_sub(length) / 2).unwrap_or(0);
    Place::At {
        x: area.x.saturating_add(offset(area.width, width)),
        y: area.y.saturating_add(offset(area.height, height)),
    }
}

/// What to write to the settings file, from the window's moves and resizes
/// since the last save. Each `None` keeps what the file has.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct WindowChanges {
    pub size: Option<(u32, u32)>,
    pub maximized: Option<bool>,
    pub position: Option<(i32, i32)>,
}

impl WindowChanges {
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    /// `settings` with these changes; the caller normalises (ranges).
    pub fn apply_to(&self, settings: &mut SettingsDto) {
        if let Some((width, height)) = self.size {
            settings.window_width = width;
            settings.window_height = height;
        }
        if let Some(maximized) = self.maximized {
            settings.window_maximized = maximized;
        }
        if let Some((x, y)) = self.position {
            settings.window_x = Some(x);
            settings.window_y = Some(y);
        }
    }
}

/// Follows the main window's moves and resizes and keeps what is worth
/// saving: the normal size and place, and whether it is maximised.
///
/// - A size or place reported while maximised, minimised or full screen is
///   not the normal one and is not kept; the normal size stays for
///   un-maximising.
/// - A window being maximised may first report its new frame before the
///   system says it is maximised (tao reads that flag from another signal).
///   When the very next report says maximised with that same frame, the
///   normal one kept before it comes back.
/// - No place is kept where the app may not place its window (Wayland).
#[derive(Clone, Debug)]
pub struct WindowTracker {
    placing: Placing,
    pending: WindowChanges,
    /// Right after a normal size was kept: the one kept before it.
    undo_size: Option<Option<(u32, u32)>>,
    /// The same for the place.
    undo_position: Option<Option<(i32, i32)>>,
}

impl Default for WindowTracker {
    /// Until the window system is known, no place is kept.
    fn default() -> Self {
        Self::new(Placing::BySystem)
    }
}

impl WindowTracker {
    pub fn new(placing: Placing) -> Self {
        Self {
            placing,
            pending: WindowChanges::default(),
            undo_size: None,
            undo_position: None,
        }
    }

    pub fn resized(&mut self, width: u32, height: u32, mode: WindowMode) {
        if width == 0 || height == 0 {
            return;
        }
        let size = Some((width, height));
        match mode {
            WindowMode::Normal => {
                if self.pending.size != size {
                    self.undo_size = Some(self.pending.size);
                    self.pending.size = size;
                }
                self.pending.maximized = Some(false);
            }
            WindowMode::Maximized => {
                if let Some(before) = self.undo_size.take()
                    && self.pending.size == size
                {
                    self.pending.size = before;
                }
                self.pending.maximized = Some(true);
            }
            WindowMode::Minimized | WindowMode::Fullscreen => {}
        }
    }

    pub fn moved(&mut self, x: i32, y: i32, mode: WindowMode) {
        if self.placing == Placing::BySystem {
            return;
        }
        let position = Some((x, y));
        match mode {
            WindowMode::Normal => {
                if self.pending.position != position {
                    self.undo_position = Some(self.pending.position);
                    self.pending.position = position;
                }
            }
            WindowMode::Maximized => {
                if let Some(before) = self.undo_position.take()
                    && self.pending.position == position
                {
                    self.pending.position = before;
                }
            }
            WindowMode::Minimized | WindowMode::Fullscreen => {}
        }
    }

    /// What changed since the last call; the tracker starts over.
    pub fn take(&mut self) -> WindowChanges {
        self.undo_size = None;
        self.undo_position = None;
        std::mem::take(&mut self.pending)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MONITOR: Rect = Rect {
        x: 0,
        y: 0,
        width: 1600,
        height: 900,
    };
    /// A second monitor to the right, larger.
    const RIGHT: Rect = Rect {
        x: 1600,
        y: 0,
        width: 2560,
        height: 1440,
    };

    fn saved(width: u32, height: u32, position: Option<(i32, i32)>) -> SavedWindow {
        SavedWindow {
            width,
            height,
            maximized: false,
            position,
        }
    }

    // Saving.

    #[test]
    fn maximised_keeps_the_normal_size() {
        let mut tracker = WindowTracker::new(Placing::ByApp);
        tracker.resized(1100, 700, WindowMode::Normal);
        tracker.moved(200, 100, WindowMode::Normal);
        tracker.resized(1600, 860, WindowMode::Maximized);
        tracker.moved(0, 0, WindowMode::Maximized);
        assert_eq!(
            tracker.take(),
            WindowChanges {
                size: Some((1100, 700)),
                maximized: Some(true),
                position: Some((200, 100)),
            }
        );
    }

    #[test]
    fn a_maximised_frame_reported_before_the_flag_is_not_kept() {
        let mut tracker = WindowTracker::new(Placing::ByApp);
        tracker.resized(1100, 700, WindowMode::Normal);
        tracker.moved(200, 100, WindowMode::Normal);
        // The frame changes first, the flag a moment later.
        tracker.moved(0, 0, WindowMode::Normal);
        tracker.resized(1600, 860, WindowMode::Normal);
        tracker.moved(0, 0, WindowMode::Maximized);
        tracker.resized(1600, 860, WindowMode::Maximized);
        assert_eq!(
            tracker.take(),
            WindowChanges {
                size: Some((1100, 700)),
                maximized: Some(true),
                position: Some((200, 100)),
            }
        );
    }

    #[test]
    fn a_start_maximised_keeps_the_saved_normal_size() {
        // Built maximised: the first report may come before the flag.
        let mut tracker = WindowTracker::new(Placing::ByApp);
        tracker.resized(1600, 860, WindowMode::Normal);
        tracker.resized(1600, 860, WindowMode::Maximized);
        assert_eq!(
            tracker.take(),
            WindowChanges {
                size: None,
                maximized: Some(true),
                position: None,
            }
        );
    }

    #[test]
    fn un_maximising_saves_the_normal_size_again() {
        let mut tracker = WindowTracker::new(Placing::ByApp);
        tracker.resized(1600, 860, WindowMode::Maximized);
        // A late flag on the way back is not taken for a maximised frame.
        tracker.resized(1100, 700, WindowMode::Maximized);
        tracker.resized(1100, 700, WindowMode::Normal);
        assert_eq!(
            tracker.take(),
            WindowChanges {
                size: Some((1100, 700)),
                maximized: Some(false),
                position: None,
            }
        );
    }

    #[test]
    fn a_resize_to_the_size_before_is_kept() {
        // Only a maximised report with the same frame undoes a size.
        let mut tracker = WindowTracker::new(Placing::ByApp);
        tracker.resized(1100, 700, WindowMode::Normal);
        tracker.resized(1200, 750, WindowMode::Normal);
        tracker.resized(1300, 800, WindowMode::Maximized);
        assert_eq!(tracker.take().size, Some((1200, 750)));
    }

    #[test]
    fn wayland_saves_no_position() {
        let mut tracker = WindowTracker::new(Placing::BySystem);
        tracker.moved(0, 0, WindowMode::Normal);
        tracker.moved(26, 23, WindowMode::Normal);
        tracker.resized(1100, 700, WindowMode::Normal);
        let changes = tracker.take();
        assert_eq!(changes.position, None);
        assert_eq!(changes.size, Some((1100, 700)), "the size is still saved");
    }

    #[test]
    fn no_position_is_kept_before_the_window_system_is_known() {
        let mut tracker = WindowTracker::default();
        tracker.moved(300, 200, WindowMode::Normal);
        assert_eq!(tracker.take().position, None);
    }

    #[test]
    fn minimised_and_full_screen_frames_are_not_kept() {
        let mut tracker = WindowTracker::new(Placing::ByApp);
        tracker.resized(1100, 700, WindowMode::Normal);
        tracker.moved(200, 100, WindowMode::Normal);
        // Windows: a minimised window sits at -32000,-32000, 0×0.
        tracker.moved(-32_000, -32_000, WindowMode::Minimized);
        tracker.resized(0, 0, WindowMode::Minimized);
        tracker.resized(160, 28, WindowMode::Minimized);
        tracker.moved(0, 0, WindowMode::Fullscreen);
        tracker.resized(2560, 1440, WindowMode::Fullscreen);
        assert_eq!(
            tracker.take(),
            WindowChanges {
                size: Some((1100, 700)),
                maximized: Some(false),
                position: Some((200, 100)),
            }
        );
    }

    #[test]
    fn a_zero_size_is_never_kept() {
        let mut tracker = WindowTracker::new(Placing::ByApp);
        tracker.resized(0, 0, WindowMode::Normal);
        assert!(tracker.take().is_empty());
    }

    #[test]
    fn take_starts_over() {
        let mut tracker = WindowTracker::new(Placing::ByApp);
        tracker.resized(1100, 700, WindowMode::Normal);
        assert!(!tracker.take().is_empty());
        assert!(tracker.take().is_empty());
    }

    #[test]
    fn changes_reach_only_their_settings() {
        let mut settings = SettingsDto {
            window_x: Some(5),
            window_y: Some(6),
            ..SettingsDto::default()
        };
        WindowChanges {
            size: Some((1100, 700)),
            maximized: Some(true),
            position: None,
        }
        .apply_to(&mut settings);
        assert_eq!((settings.window_width, settings.window_height), (1100, 700));
        assert!(settings.window_maximized);
        assert_eq!((settings.window_x, settings.window_y), (Some(5), Some(6)));
    }

    // Restoring.

    #[test]
    fn a_visible_position_comes_back() {
        let plan = restore_plan(
            &saved(1100, 700, Some((200, 100))),
            &[MONITOR],
            Placing::ByApp,
        );
        assert_eq!(
            plan,
            RestorePlan {
                width: 1100,
                height: 700,
                maximized: false,
                place: Place::At { x: 200, y: 100 },
            }
        );
    }

    #[test]
    fn off_screen_position_is_centred() {
        // Saved on the right-hand monitor, which is unplugged now.
        let plan = restore_plan(
            &saved(1000, 700, Some((2000, 300))),
            &[MONITOR],
            Placing::ByApp,
        );
        assert_eq!(plan.place, Place::At { x: 300, y: 100 });
        assert_eq!((plan.width, plan.height), (1000, 700));
    }

    #[test]
    fn a_window_barely_on_screen_is_centred() {
        // 99 px still show across: not enough to grab it.
        let plan = restore_plan(
            &saved(1000, 700, Some((1501, 100))),
            &[MONITOR],
            Placing::ByApp,
        );
        assert_eq!(plan.place, Place::At { x: 300, y: 100 });
        // 100 px show: it stays.
        let plan = restore_plan(
            &saved(1000, 700, Some((1500, 100))),
            &[MONITOR],
            Placing::ByApp,
        );
        assert_eq!(plan.place, Place::At { x: 1500, y: 100 });
    }

    #[test]
    fn a_window_above_the_screen_is_centred() {
        let plan = restore_plan(
            &saved(1000, 700, Some((100, -650))),
            &[MONITOR],
            Placing::ByApp,
        );
        assert_eq!(plan.place, Place::At { x: 300, y: 100 });
    }

    #[test]
    fn the_position_on_a_second_monitor_comes_back() {
        let plan = restore_plan(
            &saved(2000, 1200, Some((1800, 100))),
            &[MONITOR, RIGHT],
            Placing::ByApp,
        );
        assert_eq!(plan.place, Place::At { x: 1800, y: 100 });
        assert_eq!(
            (plan.width, plan.height),
            (2000, 1200),
            "fits the right-hand one"
        );
    }

    #[test]
    fn oversize_window_is_clamped_to_its_monitor() {
        // Spike S10: 1652×989 on a 1600×900 monitor was maximised by the shell.
        let plan = restore_plan(&saved(1652, 989, Some((0, 0))), &[MONITOR], Placing::ByApp);
        assert_eq!((plan.width, plan.height), (1600, 900));
        assert!(!plan.maximized);
    }

    #[test]
    fn wayland_restores_no_position_and_clamps_to_the_largest_monitor() {
        let plan = restore_plan(
            &saved(1652, 989, Some((40, 40))),
            &[MONITOR],
            Placing::BySystem,
        );
        assert_eq!(plan.place, Place::BySystem);
        assert_eq!((plan.width, plan.height), (1600, 900));
        let plan = restore_plan(
            &saved(2000, 1200, Some((40, 40))),
            &[MONITOR, RIGHT],
            Placing::BySystem,
        );
        assert_eq!(plan.place, Place::BySystem);
        assert_eq!((plan.width, plan.height), (2000, 1200));
    }

    #[test]
    fn a_first_start_leaves_the_place_to_the_system() {
        let plan = restore_plan(&saved(1280, 800, None), &[MONITOR], Placing::ByApp);
        assert_eq!(plan.place, Place::BySystem);
    }

    #[test]
    fn maximised_comes_back_with_its_normal_size() {
        let mut window = saved(1100, 700, None);
        window.maximized = true;
        let plan = restore_plan(&window, &[MONITOR], Placing::BySystem);
        assert!(plan.maximized);
        assert_eq!((plan.width, plan.height), (1100, 700));
    }

    #[test]
    fn a_tiny_screen_keeps_the_minimum_size() {
        let tiny = Rect {
            x: 0,
            y: 0,
            width: 600,
            height: 400,
        };
        let plan = restore_plan(&saved(1100, 700, Some((0, 0))), &[tiny], Placing::ByApp);
        assert_eq!((plan.width, plan.height), (640, 480));
    }

    #[test]
    fn no_monitor_known_keeps_the_size_and_leaves_the_place() {
        let plan = restore_plan(&saved(1652, 989, Some((200, 100))), &[], Placing::ByApp);
        assert_eq!((plan.width, plan.height), (1652, 989));
        assert_eq!(plan.place, Place::BySystem);
    }

    #[test]
    fn saved_settings_read_as_a_window() {
        let settings = SettingsDto {
            window_width: 1100,
            window_height: 700,
            window_maximized: true,
            window_x: Some(5),
            window_y: None,
            ..SettingsDto::default()
        };
        // Half a place is no place.
        assert_eq!(
            SavedWindow::from_settings(&settings),
            saved_maximized(1100, 700, None)
        );
    }

    fn saved_maximized(width: u32, height: u32, position: Option<(i32, i32)>) -> SavedWindow {
        SavedWindow {
            maximized: true,
            ..saved(width, height, position)
        }
    }
}
