//! How long things take to change, and on which curve.

use std::time::Duration;

use gpui_kit::base::motion::{Transition, TransitionId, transition};
use gpui_kit::{App, Window};

/// Hover, press and toggle.
pub const FAST: Duration = Duration::from_millis(160);
/// Hover on glass, where the pointer moves between small targets.
pub const QUICK: Duration = Duration::from_millis(140);
/// A bar changing shape or a panel opening.
pub const PANEL: Duration = Duration::from_millis(180);

/// Follows `on` with a value between 0 and 1 over `duration`, easing out.
///
/// Call it while rendering. The first call adopts the target at once, so
/// nothing animates when a view appears, and the system's reduced-motion
/// setting skips the way there.
pub fn progress(
    id: impl Into<TransitionId>,
    on: bool,
    duration: Duration,
    window: &mut Window,
    cx: &mut App,
) -> f32 {
    let target = if on { 1. } else { 0. };
    // A transition eases out on a cubic curve unless told otherwise.
    transition(id, target, Transition::new(duration), window, cx)
}
