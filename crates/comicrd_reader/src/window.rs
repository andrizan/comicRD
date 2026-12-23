//! Which tiles are worth keeping around the viewport.
//!
//! The policy is counted in "screens": one screen is the viewport's height
//! in rows. At rest the viewport and a screen and a half on each side are
//! kept. While scrolling, more is kept ahead (as far as the strip moves in a
//! fifth of a second) and one screen behind. The page the window's leading
//! edge cuts through is kept to its end, because a page is decoded as a
//! whole. All of it never adds up to more than eight screens, whatever the
//! zoom or the window size; when that is too little, the far end gives way
//! before the near one and the screen behind before the page's end.

use std::collections::BTreeMap;

use crate::layout::StripLayout;
use crate::model::{Direction, PageKey, TileKey};

/// The most rows of tiles kept, in screens.
pub const CAP_SCREENS: i64 = 8;
/// Screens kept behind the viewport while scrolling.
const BEHIND_SCREENS: i64 = 1;
/// How far ahead to keep, in seconds of scrolling at the current speed.
const LOOKAHEAD_SECONDS: f64 = 0.2;
/// A tile already kept is let go only once it is this far outside the
/// window (a quarter screen), so an edge that wobbles does not make the
/// same tile come and go.
const SLACK_DIVISOR: i64 = 4;
/// With no scroll for this long the strip counts as standing still.
pub const REST_MS: u64 = 150;
/// How fast the speed estimate follows a scroll that is speeding up ...
const RISE_MS: f64 = 40.0;
/// ... and one that is slowing down. Slower, so the window does not shrink
/// between two flicks of the wheel.
const FALL_MS: f64 = 120.0;
/// Rows per second. Faster than any scroll; only keeps the arithmetic sane.
const MAX_SPEED: f64 = 2_000_000.0;

/// One and a half screens.
const fn rest_reach(screen: i64) -> i64 {
    screen * 3 / 2
}

/// How fast and which way the strip is being scrolled, from the scroll
/// positions as they come in.
#[derive(Clone, Copy, Debug)]
pub struct Motion {
    /// Rows per second; positive is down. Zero at rest.
    speed: f64,
    /// When the strip last moved.
    moved_at: Option<u64>,
    /// The last direction it moved in.
    heading: Direction,
}

impl Default for Motion {
    fn default() -> Self {
        Self {
            speed: 0.0,
            moved_at: None,
            heading: Direction::Down,
        }
    }
}

impl Motion {
    /// The strip moved by `delta` rows; the report came at `at_ms`.
    pub fn moved(&mut self, delta: i64, at_ms: u64) {
        if delta == 0 {
            return;
        }
        let elapsed = self
            .moved_at
            .map_or(REST_MS, |last| at_ms.saturating_sub(last));
        self.moved_at = Some(at_ms);
        self.heading = if delta > 0 {
            Direction::Down
        } else {
            Direction::Up
        };
        // A first step after a pause says little about speed: count it as
        // taking the whole pause, so one notch of the wheel does not look
        // like a fast scroll.
        let from_rest = elapsed >= REST_MS || self.speed == 0.0;
        let seconds = elapsed.clamp(1, REST_MS) as f64 / 1000.0;
        let instant = (delta as f64 / seconds).clamp(-MAX_SPEED, MAX_SPEED);
        let turned = (self.speed > 0.0) != (instant > 0.0);
        if from_rest || turned {
            self.speed = instant;
            return;
        }
        let pace = if instant.abs() > self.speed.abs() {
            RISE_MS
        } else {
            FALL_MS
        };
        let elapsed = elapsed as f64;
        self.speed += (instant - self.speed) * (elapsed / (elapsed + pace));
    }

    /// Time passed without a scroll. Says whether the strip just came to
    /// rest.
    pub fn tick(&mut self, at_ms: u64) -> bool {
        let rested = self.speed != 0.0
            && self
                .moved_at
                .is_none_or(|last| at_ms.saturating_sub(last) >= REST_MS);
        if rested {
            self.speed = 0.0;
        }
        rested
    }

    /// The strip was put somewhere at once (a jump): nothing is scrolling.
    pub const fn stop(&mut self) {
        self.speed = 0.0;
    }

    /// Rows per second; positive is down.
    #[must_use]
    pub const fn speed(&self) -> f64 {
        self.speed
    }

    /// Which way the strip is scrolling right now, if it is.
    #[must_use]
    pub fn direction(&self) -> Option<Direction> {
        (self.speed.abs() >= 1.0).then_some(if self.speed > 0.0 {
            Direction::Down
        } else {
            Direction::Up
        })
    }

    /// The way it last scrolled: reading goes on that way.
    #[must_use]
    pub const fn heading(&self) -> Direction {
        self.heading
    }

    /// When a [`Motion::tick`] would bring the strip to rest.
    #[must_use]
    pub fn rests_at(&self) -> Option<u64> {
        if self.speed == 0.0 {
            return None;
        }
        self.moved_at.map(|last| last.saturating_add(REST_MS))
    }
}

/// Where a kept tile lies, in the order missing tiles are fetched.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Zone {
    /// On screen.
    Visible,
    /// Where reading is heading.
    Ahead,
    /// Where it came from.
    Behind,
}

/// The order tiles are given room in when not all of them fit under the
/// cap: what is on screen, then where reading is heading, then the rest of
/// the page the window's leading edge cuts through, and only then what lies
/// behind.
///
/// The end of the page comes before the screen behind because a page is
/// decoded as a whole: with tall pages at a fast scroll there is not room
/// for both, and letting the page's last tile go meant decoding every page
/// twice (1.96 decodes a page against 1.00, simulated at 15,000 rows a
/// second with pages four screens tall).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Claim {
    Visible,
    Ahead,
    /// Past the window, to the end of the page its leading edge cuts
    /// through: taken while there is room, so that page is decoded once.
    PageEnd,
    Behind,
    /// Outside the window but already held: kept a little longer.
    Slack,
}

/// A tile worth keeping and how urgent it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Planned {
    pub zone: Zone,
    /// Rows from the viewport (from its centre for a tile on screen).
    pub distance: i64,
    pub rows: u32,
    /// Inside the window proper, so worth decoding its page for. A tile
    /// kept only because its page reaches past the window, or because it is
    /// held already, comes along with a decode but never starts one:
    /// otherwise a page taller than the cap would be decoded again for
    /// every tile that comes into reach.
    pub needed: bool,
}

/// The tiles worth keeping right now.
#[derive(Clone, Debug, Default)]
pub struct Plan {
    tiles: BTreeMap<TileKey, Planned>,
    rows: i64,
}

impl Plan {
    #[must_use]
    pub fn contains(&self, key: TileKey) -> bool {
        self.tiles.contains_key(&key)
    }

    #[must_use]
    pub fn get(&self, key: TileKey) -> Option<Planned> {
        self.tiles.get(&key).copied()
    }

    /// Every planned tile, by key.
    pub fn iter(&self) -> impl Iterator<Item = (TileKey, Planned)> + '_ {
        self.tiles.iter().map(|(&key, &planned)| (key, planned))
    }

    /// The planned tiles of one page, top to bottom.
    pub fn tiles_of(&self, page: PageKey) -> impl Iterator<Item = (TileKey, Planned)> + '_ {
        self.tiles
            .range(page.tile(0)..=page.tile(u32::MAX))
            .map(|(&key, &planned)| (key, planned))
    }

    #[must_use]
    pub fn has_page(&self, page: PageKey) -> bool {
        self.tiles_of(page).next().is_some()
    }

    #[must_use]
    pub fn len(&self) -> usize {
        self.tiles.len()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.tiles.is_empty()
    }

    /// Rows of all planned tiles together.
    #[must_use]
    pub const fn rows(&self) -> i64 {
        self.rows
    }
}

/// The most rows of tiles a viewport `screen` rows tall may keep.
#[must_use]
pub const fn cap_rows(screen: i64) -> i64 {
    CAP_SCREENS * screen
}

/// Picks the tiles to keep for a viewport at `top`, `screen` rows tall.
///
/// `kept` says whether a tile is held already: such a tile stays a little
/// longer than a new one would be asked for.
pub fn plan(
    layout: &StripLayout,
    screen: i64,
    top: i64,
    motion: &Motion,
    kept: impl Fn(TileKey) -> bool,
) -> Plan {
    let mut plan = Plan::default();
    if screen <= 0 || layout.slot_count() == 0 {
        return plan;
    }
    let cap = cap_rows(screen);
    let heading = motion.heading();
    let (above, below) = match motion.direction() {
        None => (rest_reach(screen), rest_reach(screen)),
        Some(direction) => {
            let behind = BEHIND_SCREENS * screen;
            let ahead = ((motion.speed().abs() * LOOKAHEAD_SECONDS) as i64)
                .clamp(rest_reach(screen), cap - screen - behind);
            match direction {
                Direction::Down => (behind, ahead),
                Direction::Up => (ahead, behind),
            }
        }
    };
    let (view_top, view_bottom) = (top, top + screen);
    let centre = top + screen / 2;
    let (from, to) = (view_top - above, view_bottom + below);
    // The page the leading edge cuts through is wanted to its end: its job
    // decodes all of it anyway.
    let (reach_from, reach_to) = match heading {
        Direction::Down => {
            let end = layout
                .image_span_at(to - 1)
                .map_or(to, |(_, bottom)| bottom);
            (from, end.max(to))
        }
        Direction::Up => {
            let start = layout.image_span_at(from).map_or(from, |(top, _)| top);
            (start.min(from), to)
        }
    };
    let slack = screen / SLACK_DIVISOR;

    let mut found: Vec<(Claim, i64, TileKey, u32, Zone)> = Vec::new();
    layout.for_each_tile_in(reach_from - slack, reach_to + slack, |tile| {
        let (tile_top, tile_bottom) = (tile.top, tile.top + i64::from(tile.rows));
        let in_window = tile_top < to && tile_bottom > from;
        let in_reach = tile_top < reach_to && tile_bottom > reach_from;
        if !in_reach && !kept(tile.key) {
            return;
        }
        if tile_top < view_bottom && tile_bottom > view_top {
            let distance = if tile_top <= centre && centre < tile_bottom {
                0
            } else {
                (tile_top - centre).abs().min((tile_bottom - centre).abs())
            };
            found.push((Claim::Visible, distance, tile.key, tile.rows, Zone::Visible));
            return;
        }
        let below = tile_top >= view_bottom;
        let distance = if below {
            tile_top - view_bottom
        } else {
            view_top - tile_bottom
        };
        let zone = if below == (heading == Direction::Down) {
            Zone::Ahead
        } else {
            Zone::Behind
        };
        let claim = match (in_window, in_reach, zone) {
            (true, _, Zone::Behind) => Claim::Behind,
            (true, _, _) => Claim::Ahead,
            (false, true, _) => Claim::PageEnd,
            (false, false, _) => Claim::Slack,
        };
        found.push((claim, distance, tile.key, tile.rows, zone));
    });
    found.sort_unstable_by_key(|&(claim, distance, key, ..)| (claim, distance, key));

    // Room is given claim by claim, nearest first. A claim stops at the
    // first tile that does not fit, so what is kept has no holes.
    let mut full: Option<Claim> = None;
    for (claim, distance, key, rows, zone) in found {
        if claim != Claim::Visible {
            if full == Some(claim) {
                continue;
            }
            if plan.rows + i64::from(rows) > cap {
                full = Some(claim);
                continue;
            }
        }
        plan.rows += i64::from(rows);
        plan.tiles.insert(
            key,
            Planned {
                zone,
                distance,
                rows,
                needed: matches!(claim, Claim::Visible | Claim::Ahead | Claim::Behind),
            },
        );
    }
    plan
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{PageMeta, ViewSpec};

    const VIEW: ViewSpec = ViewSpec {
        width: 1200,
        height: 800,
        scale: 1.0,
        zoom: 1.0,
        page_gap: 0.0,
        force_portrait: false,
        pad_top: 0.0,
        pad_bottom: 0.0,
    };

    /// Forty pages of 1000 rows each, a tile apiece.
    fn strip() -> StripLayout {
        let pages = vec![PageMeta::sized(900, 900); 40];
        StripLayout::new(&VIEW, [(1, pages.as_slice())])
    }

    fn pages_of(plan: &Plan) -> Vec<u32> {
        let mut pages: Vec<u32> = plan.iter().map(|(key, _)| key.page).collect();
        pages.dedup();
        pages
    }

    fn scrolling(rows_per_step: i64) -> Motion {
        let mut motion = Motion::default();
        for step in 0..40 {
            motion.moved(rows_per_step, 1000 + step * 16);
        }
        motion
    }

    #[test]
    fn at_rest_a_screen_and_a_half_is_kept_on_each_side() {
        // Viewport 10_000..10_800: the window is 8_800..12_000.
        let plan = plan(&strip(), 800, 10_000, &Motion::default(), |_| false);
        assert_eq!(pages_of(&plan), [8, 9, 10, 11]);
        let zone = |page| {
            plan.get(PageKey { chapter: 1, page }.tile(0))
                .map(|p| p.zone)
        };
        assert_eq!(zone(10), Some(Zone::Visible));
        assert_eq!(zone(11), Some(Zone::Ahead));
        assert_eq!(zone(9), Some(Zone::Behind));
    }

    #[test]
    fn scrolling_keeps_more_ahead_and_one_screen_behind() {
        // 250 rows every 16 ms is about 15_600 rows a second: 3_125 ahead.
        let motion = scrolling(250);
        assert_eq!(motion.direction(), Some(Direction::Down));
        let plan = plan(&strip(), 800, 10_000, &motion, |_| false);
        // 9_200..13_925, taken to the end of page 13.
        assert_eq!(pages_of(&plan), [9, 10, 11, 12, 13]);

        let up = scrolling(-250);
        assert_eq!(up.direction(), Some(Direction::Up));
        let plan = plan_up(&up);
        assert_eq!(pages_of(&plan), [6, 7, 8, 9, 10, 11]);
    }

    fn plan_up(motion: &Motion) -> Plan {
        plan(&strip(), 800, 10_000, motion, |_| false)
    }

    #[test]
    fn the_cap_holds_at_any_speed() {
        let motion = scrolling(4000);
        let plan = plan(&strip(), 800, 10_000, &motion, |_| false);
        assert!(plan.rows() <= cap_rows(800), "{} rows", plan.rows());
        // The viewport and everything ahead that fits. The screen behind
        // gives way first: reading is not heading there.
        assert_eq!(pages_of(&plan), [10, 11, 12, 13, 14, 15]);
    }

    #[test]
    fn a_tile_already_kept_stays_a_little_past_the_edge() {
        let page_8 = PageKey {
            chapter: 1,
            page: 8,
        }
        .tile(0);
        // Viewport at 10_200: the window starts at 9_000, where page 8 ends.
        let fresh = plan(&strip(), 800, 10_200, &Motion::default(), |_| false);
        assert!(!fresh.contains(page_8));
        // Held already, it stays for a quarter screen more ...
        let held = plan(&strip(), 800, 10_200, &Motion::default(), |_| true);
        assert!(held.contains(page_8));
        let held = plan(&strip(), 800, 10_399, &Motion::default(), |_| true);
        assert!(held.contains(page_8));
        // ... and no further.
        let gone = plan(&strip(), 800, 10_400, &Motion::default(), |_| true);
        assert!(!gone.contains(page_8));
    }

    #[test]
    fn the_page_the_leading_edge_cuts_is_taken_to_its_end() {
        // Pages of 3_750 rows in tiles of 1024, 1024, 1024 and 678.
        let pages = vec![PageMeta::sized(800, 3000); 10];
        let layout = StripLayout::new(&VIEW, [(1, pages.as_slice())]);
        // Viewport 0..800 at rest: the window ends at 2_000, inside tile 1.
        let plan = plan(&layout, 800, 0, &Motion::default(), |_| false);
        let tiles: Vec<(u32, bool)> = plan
            .iter()
            .map(|(key, planned)| (key.tile, planned.needed))
            .collect();
        // The tiles past the window come along, but would not start a
        // decode by themselves.
        assert_eq!(tiles, [(0, true), (1, true), (2, false), (3, false)]);
        assert_eq!(pages_of(&plan), [0]);
        assert_eq!(plan.rows(), 3750);
    }

    #[test]
    fn one_notch_of_the_wheel_is_not_a_fast_scroll() {
        let mut motion = Motion::default();
        motion.moved(120, 5_000);
        // 120 rows counted over the 150 ms of rest: 800 rows a second.
        assert!(motion.speed() < 1_000.0);
        assert_eq!(motion.rests_at(), Some(5_150));
        assert!(!motion.tick(5_100));
        assert!(motion.tick(5_150));
        assert_eq!(motion.direction(), None);
        assert_eq!(motion.heading(), Direction::Down);
        assert_eq!(motion.rests_at(), None);
    }

    #[test]
    fn turning_round_forgets_the_old_speed() {
        let mut motion = scrolling(250);
        motion.moved(-100, 1000 + 40 * 16);
        assert_eq!(motion.direction(), Some(Direction::Up));
        assert_eq!(motion.heading(), Direction::Up);
    }

    #[test]
    fn nothing_is_planned_without_a_strip_or_a_screen() {
        assert!(
            plan(
                &StripLayout::empty(&VIEW),
                800,
                0,
                &Motion::default(),
                |_| false
            )
            .is_empty()
        );
        assert!(plan(&strip(), 0, 0, &Motion::default(), |_| false).is_empty());
    }
}
