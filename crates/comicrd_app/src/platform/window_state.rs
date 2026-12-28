//! The window's size, place and whether it was maximised, kept between runs.
//!
//! A minimised window has no state of its own to keep: the state it goes back
//! to is saved, so the app never starts hidden. Full screen is a way of
//! reading, not of starting the app; a window closed in full screen comes back
//! as the window it was made from. That one may have been maximised, which the
//! window does not say any more in either case, so it is followed meanwhile
//! ([`LastSeen`]).

use gpui_kit::{Bounds, Pixels, Window, WindowBounds, point, px, size};
use serde_json::{Value, json};

/// The setting the window's state is stored under.
pub const SETTING: &str = "window_state";

/// The window on first launch, and the smallest one the app lays out well in.
pub const DEFAULT_SIZE: (f32, f32) = (1024., 680.);
pub const MIN_SIZE: (f32, f32) = (960., 640.);

/// How the window was left.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WindowState {
    /// The window when it is not maximised.
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    pub maximized: bool,
}

/// How the window was when it last was a plain or a maximised one.
#[derive(Clone, Copy, Debug, Default)]
pub struct LastSeen {
    /// Where it last sat as a plain window. Not every system reports that for
    /// a maximised or full-screen window (X11 gives the maximised size), and
    /// without it leaving the maximised state in the next run would have no
    /// smaller window to go back to.
    windowed: Option<Bounds<Pixels>>,
    maximized: bool,
}

impl LastSeen {
    /// For a window opened with the state `stored`.
    pub fn new(stored: Option<WindowState>) -> Self {
        Self {
            windowed: stored.map(WindowState::windowed),
            maximized: stored.is_some_and(|state| state.maximized),
        }
    }

    /// The window was moved, resized or changed its state.
    pub fn look(&mut self, window: &Window) {
        let minimized = is_minimized(window);
        self.note(reported(window, minimized), minimized);
    }

    fn note(&mut self, bounds: WindowBounds, minimized: bool) {
        match bounds {
            WindowBounds::Windowed(rect) if !minimized => {
                self.windowed = Some(rect);
                self.maximized = false;
            }
            WindowBounds::Maximized(_) => self.maximized = true,
            WindowBounds::Windowed(_) | WindowBounds::Fullscreen(_) => {}
        }
    }

    /// The state to remember for `window`.
    pub fn state(self, window: &Window) -> WindowState {
        let minimized = is_minimized(window);
        WindowState::of(reported(window, minimized), minimized, self)
    }
}

/// How the window is, a plain one with the place it is seen at: Windows
/// reports one that is snapped to an edge of the screen with the place it had
/// before.
fn reported(window: &Window, minimized: bool) -> WindowBounds {
    match window.window_bounds() {
        WindowBounds::Windowed(_) if cfg!(windows) && !minimized => {
            WindowBounds::Windowed(window.bounds())
        }
        bounds => bounds,
    }
}

/// Whether the window is minimised, where the system then reports it as a
/// plain window, also when it goes back to being maximised.
#[cfg(windows)]
fn is_minimized(window: &Window) -> bool {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use windows_sys::Win32::UI::WindowsAndMessaging::IsIconic;

    let Ok(handle) = HasWindowHandle::window_handle(window) else {
        return false;
    };
    let RawWindowHandle::Win32(handle) = handle.as_raw() else {
        return false;
    };
    // SAFETY: only asks about the window, which is there as long as `window`.
    unsafe { IsIconic(handle.hwnd.get() as _) != 0 }
}

#[cfg(not(windows))]
fn is_minimized(_: &Window) -> bool {
    false
}

impl WindowState {
    /// The state to remember for a window that reports `bounds`.
    fn of(bounds: WindowBounds, minimized: bool, last: LastSeen) -> Self {
        let (rect, maximized) = match bounds {
            WindowBounds::Windowed(rect) if !minimized => (rect, false),
            WindowBounds::Maximized(rect) => (last.windowed.unwrap_or(rect), true),
            WindowBounds::Windowed(rect) | WindowBounds::Fullscreen(rect) => {
                (last.windowed.unwrap_or(rect), last.maximized)
            }
        };
        Self {
            x: rect.origin.x.as_f32(),
            y: rect.origin.y.as_f32(),
            width: rect.size.width.as_f32(),
            height: rect.size.height.as_f32(),
            maximized,
        }
    }

    /// The window when it is not maximised.
    pub fn windowed(self) -> Bounds<Pixels> {
        Bounds {
            origin: point(px(self.x), px(self.y)),
            size: size(px(self.width), px(self.height)),
        }
    }

    /// Reads a stored state. `None` for anything that is not one, a size that
    /// is not a positive number included.
    pub fn from_json(text: &str) -> Option<Self> {
        let value: Value = serde_json::from_str(text).ok()?;
        let number = |key: &str| value[key].as_f64().map(|n| n as f32);
        let state = Self {
            x: number("x")?,
            y: number("y")?,
            width: number("width")?,
            height: number("height")?,
            maximized: value["maximized"].as_bool()?,
        };
        let sane = [state.x, state.y, state.width, state.height]
            .iter()
            .all(|n| n.is_finite());
        (sane && state.width > 0. && state.height > 0.).then_some(state)
    }

    pub fn to_json(self) -> String {
        json!({
            "x": self.x,
            "y": self.y,
            "width": self.width,
            "height": self.height,
            "maximized": self.maximized,
        })
        .to_string()
    }

    /// The bounds to open the window with, given the displays there are now
    /// (the first one is the main display).
    ///
    /// The window is never smaller than the smallest one, and one that would
    /// open outside every display (a monitor that is gone, a backup from
    /// another machine) is centred on the main one. `None` when there is no
    /// display to judge by: the caller opens the default window.
    ///
    /// The size is not cut down to the display: under Wayland with a
    /// fractional scale a display is reported at the next whole scale, smaller
    /// than it is (960x540 for a 1536x864 one), and a window cut to that came
    /// back smaller on every start. Window systems keep an oversized window
    /// on screen themselves.
    pub fn window_bounds(self, displays: &[Bounds<Pixels>]) -> Option<WindowBounds> {
        let main = *displays.first()?;
        let centre = (self.x + self.width / 2., self.y + self.height / 2.);
        let holds = |display: &&Bounds<Pixels>| {
            let (left, top) = (display.origin.x.as_f32(), display.origin.y.as_f32());
            let (right, bottom) = (
                left + display.size.width.as_f32(),
                top + display.size.height.as_f32(),
            );
            (left..right).contains(&centre.0) && (top..bottom).contains(&centre.1)
        };
        let home = displays.iter().find(holds);
        let display = home.copied().unwrap_or(main);
        let width = self.width.max(MIN_SIZE.0);
        let height = self.height.max(MIN_SIZE.1);
        let (x, y) = match home {
            Some(_) => (self.x, self.y),
            None => (
                display.origin.x.as_f32() + (display.size.width.as_f32() - width) / 2.,
                display.origin.y.as_f32() + (display.size.height.as_f32() - height) / 2.,
            ),
        };
        let rect = Bounds {
            origin: point(px(x), px(y)),
            size: size(px(width), px(height)),
        };
        Some(if self.maximized {
            WindowBounds::Maximized(rect)
        } else {
            WindowBounds::Windowed(rect)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect(x: f32, y: f32, width: f32, height: f32) -> Bounds<Pixels> {
        Bounds {
            origin: point(px(x), px(y)),
            size: size(px(width), px(height)),
        }
    }

    /// The state of a window closed after `steps`: what it reported, and
    /// whether it was minimised then.
    fn seen(steps: &[(WindowBounds, bool)]) -> WindowState {
        let mut last = LastSeen::default();
        for (bounds, minimized) in steps {
            last.note(*bounds, *minimized);
        }
        let (bounds, minimized) = steps.last().expect("a step");
        WindowState::of(*bounds, *minimized, last)
    }

    fn display() -> Bounds<Pixels> {
        rect(0., 0., 1536., 864.)
    }

    #[test]
    fn a_state_survives_being_stored() {
        let state = WindowState {
            x: 120.,
            y: 80.,
            width: 1100.,
            height: 700.,
            maximized: true,
        };
        assert_eq!(WindowState::from_json(&state.to_json()), Some(state));
    }

    #[test]
    fn what_is_not_a_state_is_refused() {
        for text in [
            "",
            "null",
            "{}",
            r#"{"x":0,"y":0,"width":0,"height":700,"maximized":false}"#,
            r#"{"x":0,"y":0,"width":-5,"height":700,"maximized":false}"#,
            r#"{"x":0,"y":0,"width":900,"height":700}"#,
            r#"{"x":"0","y":0,"width":900,"height":700,"maximized":false}"#,
        ] {
            assert_eq!(WindowState::from_json(text), None, "{text}");
        }
    }

    #[test]
    fn maximised_is_remembered_with_the_window_it_goes_back_to() {
        // The system reports the maximised size; the window it goes back to
        // is the one seen before it was maximised.
        let state = seen(&[
            (WindowBounds::Windowed(rect(100., 50., 1100., 700.)), false),
            (WindowBounds::Maximized(rect(0., 0., 1536., 800.)), false),
        ]);
        assert!(state.maximized);
        assert_eq!(state.windowed(), rect(100., 50., 1100., 700.));
        assert_eq!(
            state.window_bounds(&[display()]),
            Some(WindowBounds::Maximized(rect(100., 50., 1100., 700.)))
        );
        // Nothing seen before: what the system reports has to do.
        let unseen = seen(&[(WindowBounds::Maximized(rect(0., 0., 1536., 800.)), false)]);
        assert_eq!(unseen.windowed(), rect(0., 0., 1536., 800.));
    }

    /// Closed in full screen or minimised, from the taskbar for one, the
    /// window comes back as what it was before that.
    #[test]
    fn a_maximised_window_is_remembered_through_full_screen_and_the_taskbar() {
        let plain = rect(100., 50., 1100., 700.);
        let windowed = (WindowBounds::Windowed(plain), false);
        let maximized = (WindowBounds::Maximized(plain), false);
        let full = (WindowBounds::Fullscreen(plain), false);
        // What Windows says of a minimised window, whatever it was.
        let minimized = (WindowBounds::Windowed(plain), true);
        for (steps, expected) in [
            (vec![windowed, maximized, full], true),
            (vec![windowed, maximized, minimized], true),
            (vec![windowed, maximized, full, minimized], true),
            (vec![windowed, maximized, minimized, maximized], true),
            (vec![windowed, maximized, windowed, full], false),
            (vec![windowed, maximized, windowed, minimized], false),
            (vec![windowed, full], false),
            (vec![windowed, minimized], false),
        ] {
            let state = seen(&steps);
            assert_eq!(state.maximized, expected, "{steps:?}");
            assert_eq!(state.windowed(), plain);
        }
        // Nothing happened to it but that since it was opened.
        let opened = LastSeen::new(Some(seen(&[windowed, maximized])));
        assert!(WindowState::of(full.0, false, opened).maximized);
    }

    #[test]
    fn full_screen_comes_back_as_a_window() {
        let state = seen(&[(
            WindowBounds::Fullscreen(rect(100., 50., 1100., 700.)),
            false,
        )]);
        assert!(!state.maximized);
        assert_eq!(
            state.window_bounds(&[display()]),
            Some(WindowBounds::Windowed(rect(100., 50., 1100., 700.)))
        );
    }

    #[test]
    fn a_window_is_never_opened_smaller_than_the_smallest_one() {
        let small = seen(&[(WindowBounds::Windowed(rect(10., 10., 300., 200.)), false)]);
        assert_eq!(
            small.window_bounds(&[display()]),
            Some(WindowBounds::Windowed(rect(
                10., 10., MIN_SIZE.0, MIN_SIZE.1
            )))
        );
    }

    #[test]
    fn the_size_is_kept_even_when_the_display_claims_to_be_smaller() {
        // Wayland at 125%: the display reports itself as 960x540.
        let state = seen(&[(WindowBounds::Windowed(rect(100., 60., 1200., 760.)), false)]);
        assert_eq!(
            state.window_bounds(&[rect(0., 0., 960., 540.)]),
            Some(WindowBounds::Windowed(rect(100., 60., 1200., 760.)))
        );
    }

    #[test]
    fn a_window_left_on_a_display_that_is_gone_is_centred_on_the_main_one() {
        let state = seen(&[(
            WindowBounds::Windowed(rect(3000., 200., 1000., 700.)),
            false,
        )]);
        assert_eq!(
            state.window_bounds(&[display()]),
            Some(WindowBounds::Windowed(rect(268., 82., 1000., 700.)))
        );
        // Still there: left where it was, on the second display.
        let second = rect(1536., 0., 2560., 1440.);
        assert_eq!(
            state.window_bounds(&[display(), second]),
            Some(WindowBounds::Windowed(rect(3000., 200., 1000., 700.)))
        );
    }

    #[test]
    fn without_a_display_there_is_nothing_to_restore_to() {
        let state = seen(&[(WindowBounds::Windowed(rect(0., 0., 1000., 700.)), false)]);
        assert_eq!(state.window_bounds(&[]), None);
    }
}
