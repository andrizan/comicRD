//! Scrolling by itself, at a steady pace.

/// A frame that took longer counts as this many seconds. After the window was
/// hidden or the machine slept, reading goes on where it stopped.
const LONGEST_FRAME: f64 = 0.1;

/// Turns the time that passes into rows to scroll.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct AutoScroll {
    /// The part of a row that is still owed.
    rest: f64,
}

impl AutoScroll {
    /// How many whole rows to move on, `seconds` after the last call, at
    /// `speed` rows per second.
    pub fn advance(&mut self, speed: f64, seconds: f64) -> i64 {
        let rows = speed.max(0.) * seconds.clamp(0., LONGEST_FRAME) + self.rest;
        let whole = rows.trunc();
        self.rest = rows - whole;
        whole as i64
    }
}

#[cfg(test)]
mod tests {
    use super::AutoScroll;

    /// Rows moved in one second at `speed`, at so many frames a second.
    fn second(speed: f64, frames: u32) -> i64 {
        let mut scroll = AutoScroll::default();
        (0..frames)
            .map(|_| scroll.advance(speed, 1. / f64::from(frames)))
            .sum()
    }

    #[test]
    fn the_speed_does_not_depend_on_the_frame_rate() {
        for frames in [30, 60, 144, 240] {
            // Slower than a row a frame too: nothing is rounded away.
            for speed in [30., 150., 637.] {
                let moved = second(speed, frames) as f64;
                assert!((moved - speed).abs() <= 1., "{speed} at {frames}: {moved}");
            }
        }
    }

    #[test]
    fn a_long_pause_does_not_skip_what_was_not_seen() {
        let mut scroll = AutoScroll::default();
        assert_eq!(scroll.advance(600., 3600.), 60);
    }

    #[test]
    fn it_never_goes_back() {
        let mut scroll = AutoScroll::default();
        assert_eq!(scroll.advance(-100., 0.05), 0);
        assert_eq!(scroll.advance(100., -1.), 0);
    }
}
