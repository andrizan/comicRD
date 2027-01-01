//! A smooth scroll: it starts at once, lands softly, and keeps its speed when
//! more is added on the way.

/// A scroll on its way from one row to another. Times are in seconds since it
/// began.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Glide {
    from: f64,
    to: f64,
    seconds: f64,
    /// The speed it begins with, as a multiple of its average speed.
    push: f64,
}

/// Begins fastest and only slows down from there: what a scroll out of a
/// standstill does. With a stronger push it would overshoot and come back.
const FULL_PUSH: f64 = 3.;

impl Glide {
    pub fn new(from: f64, to: f64, seconds: f64) -> Self {
        Self {
            from,
            to,
            seconds,
            push: FULL_PUSH,
        }
    }

    /// Goes on to another place, `now` seconds on. Without a jump in speed: a
    /// wheel sends one of these for every notch, and starting each anew makes
    /// the page lurch.
    #[must_use]
    pub fn redirected(&self, now: f64, to: f64, seconds: f64) -> Self {
        let from = self.at(now);
        let average = (to - from) / seconds;
        let push = if average == 0. {
            0.
        } else {
            (self.speed(now) / average).clamp(0., FULL_PUSH)
        };
        Self {
            from,
            to,
            seconds,
            push,
        }
    }

    /// Where it ends.
    pub const fn target(&self) -> f64 {
        self.to
    }

    pub fn is_over(&self, now: f64) -> bool {
        now >= self.seconds
    }

    /// The row it has reached.
    pub fn at(&self, now: f64) -> f64 {
        if self.is_over(now) {
            return self.to;
        }
        let t = (now / self.seconds).max(0.);
        let part = self.push * t * (1. - t).powi(2) + t * t * (3. - 2. * t);
        self.from + (self.to - self.from) * part
    }

    /// Rows per second.
    fn speed(&self, now: f64) -> f64 {
        if self.is_over(now) {
            return 0.;
        }
        let t = (now / self.seconds).max(0.);
        let slope = self.push * (1. - t) * (1. - 3. * t) + 6. * t * (1. - t);
        (self.to - self.from) / self.seconds * slope
    }

    /// The layout moved by so many rows, and the scroll with it.
    pub fn shift(&mut self, rows: f64) {
        self.from += rows;
        self.to += rows;
    }
}

#[cfg(test)]
mod tests {
    use super::Glide;

    const FRAME: f64 = 1. / 165.;
    const LONG: f64 = 0.18;

    /// The rows each frame moved while a wheel turned `notches` notches of 60
    /// rows, `every` seconds, and where it all ended.
    fn turn(notches: u32, every: f64) -> (Vec<f64>, f64) {
        let mut glide = Glide::new(0., 60., LONG);
        let (mut began, mut turned) = (0., 1);
        let (mut moved, mut last, mut now) = (Vec::new(), 0., 0.);
        while turned < notches || !glide.is_over(now - began) {
            now += FRAME;
            while turned < notches && now >= f64::from(turned) * every {
                let at = f64::from(turned) * every;
                glide = glide.redirected(at - began, glide.target() + 60., LONG);
                (began, turned) = (at, turned + 1);
            }
            let to = glide.at(now - began);
            moved.push(to - last);
            last = to;
        }
        (moved, last)
    }

    #[test]
    fn it_starts_at_once_and_lands_softly() {
        let glide = Glide::new(100., 700., LONG);
        assert_eq!(
            (glide.at(0.), glide.at(LONG), glide.at(9.)),
            (100., 700., 700.)
        );
        // Half of the way in a fifth of the time.
        assert!(glide.at(LONG / 5.) > 390.);
        assert!(glide.at(LONG * 0.9) > 699.);
        assert!(!glide.is_over(LONG * 0.99) && glide.is_over(LONG));
    }

    /// A turning wheel moves the page evenly, not in a lurch for every notch.
    #[test]
    fn a_turning_wheel_scrolls_evenly() {
        for per_second in [10., 15., 30., 60., 120.] {
            let (moved, _) = turn(60, 1. / per_second);
            let steady = &moved[moved.len() / 4..moved.len() / 2];
            let average = steady.iter().sum::<f64>() / steady.len() as f64;
            for &rows in steady {
                let off = (rows / average - 1.).abs();
                assert!(off < 0.2, "{per_second} a second: {rows} of {average}");
            }
        }
    }

    #[test]
    fn every_notch_counts_and_none_overshoots() {
        for per_second in [3., 7., 15., 60., 500.] {
            let (moved, end) = turn(40, 1. / per_second);
            assert!((end - 2400.).abs() < 1e-6, "{per_second}: {end}");
            assert!(moved.iter().all(|&rows| rows > -1e-9), "{per_second}");
        }
    }

    #[test]
    fn turning_back_goes_back() {
        let down = Glide::new(0., 600., LONG);
        let up = down.redirected(0.05, -300., LONG);
        assert_eq!(up.at(0.), down.at(0.05));
        assert!(up.at(0.03) < up.at(0.));
        assert_eq!(up.at(LONG), -300.);
        // Nowhere to go, such as at the end of the last chapter.
        let still = down.redirected(LONG, 600., LONG);
        assert_eq!(still.at(0.05), 600.);
    }

    #[test]
    fn it_moves_along_with_the_layout() {
        let mut glide = Glide::new(0., 600., LONG);
        let before = glide.at(0.07);
        glide.shift(5000.);
        assert!((glide.at(0.07) - before - 5000.).abs() < 1e-9);
        assert_eq!(glide.target(), 5600.);
    }
}
