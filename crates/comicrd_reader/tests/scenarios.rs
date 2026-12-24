//! The reader's rules: chaining chapters, what is written when, and a whole
//! reading session.

mod support;

use comicrd_reader::{
    ChapterMeta, Command, End, Engine, Input, ItemKind, PageKey, PageMeta, ProgressWrite, Target,
    Tiles, ViewSpec, When,
};
use support::{Reader, VIEW, chapter, in_progress, series};

/// 900x240 pages are spreads: drawn 1176 wide (the window less its gutter),
/// 314 rows tall, 10 apart. Six of them are 1934 rows of chapter.
fn spreads(count: usize) -> Vec<PageMeta> {
    vec![PageMeta::sized(900, 240); count]
}

const PAGE: i64 = 314;
const STEP: i64 = PAGE + 10;
const CHAPTER: i64 = 6 * PAGE + 5 * 10;
const PAD: i64 = 78;
const BREAK: i64 = 168;

/// Chapters 7 and 8, six pages each, both left at their first page.
fn two_chapters() -> Reader {
    Reader::open(series(7, 8, &spreads(6), in_progress(0)), 7, VIEW, true)
}

fn write(chapter: i64, last_page: u32, total_pages: u32) -> ProgressWrite {
    ProgressWrite {
        chapter,
        last_page,
        total_pages,
        is_read: last_page + 1 >= total_pages,
    }
}

// --- chaining ----------------------------------------------------------------

#[test]
fn loads_the_next_chapter_ahead_without_leaving_the_reader() {
    let reader = two_chapters();
    // Within a few screens of the end, so it is already in the strip.
    assert_eq!(reader.loads, [8]);
    assert_eq!(reader.chapters(), [7, 8]);
    assert!(reader.opened.is_empty());
    assert_eq!(reader.top, PAD);
}

#[test]
fn loads_the_next_chapter_from_the_middle_of_a_long_one() {
    // 40 pages are ~12,900 rows: three screens from the end is far too late
    // for a fast scroll, so the middle of the chapter starts the load.
    let mut reader = Reader::open(series(7, 8, &spreads(40), in_progress(0)), 7, VIEW, true);
    assert!(reader.loads.is_empty());
    let before = reader.engine.layout().total();

    // The viewport's centre is still above page 20 of 40.
    reader.scroll_to(PAD + 19 * STEP - 400);
    assert!(reader.loads.is_empty());

    // Past the middle, yet still seven screens from the end.
    reader.scroll_to(PAD + 21 * STEP - 400);
    assert_eq!(reader.loads, [8]);
    assert!(reader.engine.max_top() - reader.top > 5 * 800);
    assert!(reader.engine.layout().total() > before);
}

#[test]
fn a_chapter_that_fails_to_load_is_skipped_not_retried() {
    let mut reader = Reader::new(series(7, 8, &spreads(6), in_progress(0)), true);
    reader.failing.insert(8);
    reader.send(Input::Viewport(VIEW));
    let opened = reader.library[&7].clone();
    reader.send(Input::Opened(opened));

    for top in [300, 700, 1200, 1500] {
        reader.scroll_to(top);
    }
    assert_eq!(reader.loads, [8]);
    assert_eq!(reader.chapters(), [7]);
    assert_eq!(reader.at().0, 7);
}

#[test]
fn a_chapter_that_cannot_be_read_ends_the_strip_with_a_notice() {
    let mut reader = Reader::new(series(6, 8, &spreads(6), in_progress(0)), true);
    reader.failing.insert(8);
    reader.send(Input::Viewport(VIEW));
    let opened = reader.library[&7].clone();
    reader.send(Input::Opened(opened));

    // The room it takes can be scrolled into, past the last page.
    let layout = reader.engine.layout();
    let bottom = layout.content_bottom(1);
    assert_eq!(layout.total(), bottom + 264 + 90);
    let stop = reader.engine.item(reader.engine.item_count() - 2);
    assert_eq!(
        stop.map(|item| (item.kind, item.top)),
        Some((
            ItemKind::Stop {
                chapter: 8,
                end: End::Bottom
            },
            bottom
        ))
    );
    // Reading ends at the chapter before it, which counts as read, and
    // nothing is written about the one that was never seen.
    reader.scroll_to(reader.engine.max_top());
    reader.send(Input::Close);
    assert_eq!(reader.at(), (7, 5));
    assert_eq!(reader.written().last(), Some(&(7, 5, true)));
    assert!(reader.written().iter().all(|write| write.0 != 8));
}

#[test]
fn a_notice_above_the_first_page_leaves_what_is_on_screen_in_place() {
    let mut reader = Reader::new(series(6, 7, &spreads(6), in_progress(3)), true);
    reader.auto_load = false;
    reader.send(Input::Viewport(VIEW));
    let opened = reader.library[&7].clone();
    reader.send(Input::Opened(opened));
    let place = |reader: &Reader| reader.engine.layout().image_top(0, 3) - reader.top;
    let before = (place(&reader), reader.at(), reader.written());

    reader.send(Input::ChapterFailed { id: 6 });
    assert_eq!(reader.relayouts.last().map(|it| it.2), Some(264));
    assert_eq!((place(&reader), reader.at(), reader.written()), before);
    assert_eq!(
        reader.engine.item(1).map(|item| item.kind),
        Some(ItemKind::Stop {
            chapter: 6,
            end: End::Top
        })
    );
}

#[test]
fn a_chapter_without_pages_is_skipped_too() {
    let mut library = series(7, 8, &spreads(6), in_progress(0));
    library.get_mut(&8).expect("chapter 8").pages.clear();
    let mut reader = Reader::open(library, 7, VIEW, true);
    reader.scroll_to(900);
    assert_eq!(reader.loads, [8]);
    assert_eq!(reader.chapters(), [7]);
}

#[test]
fn chains_the_previous_chapter_in_and_keeps_the_page_in_place() {
    let reader = Reader::open(series(7, 8, &spreads(6), in_progress(0)), 8, VIEW, true);

    assert_eq!(reader.chapters(), [7, 8]);
    // Chapter 8's first page was at the top; chapter 7 and the break now sit
    // above it, so the offset moved down by exactly their height.
    assert_eq!(reader.top, PAD + CHAPTER + BREAK);
    assert_eq!(
        reader.relayouts.last().map(|&(_, top, shift)| (top, shift)),
        Some((PAD + CHAPTER + BREAK, CHAPTER + BREAK))
    );
    // The centre is on the second page, as when the chapter opens alone:
    // chapter 7 changed nothing about what is read.
    assert_eq!(reader.at(), (8, 1));
    assert!(reader.writes.is_empty());
    assert!(reader.entered.is_empty());
}

#[test]
fn nothing_is_chained_without_unlimited_scroll() {
    let mut reader = Reader::open(series(7, 9, &spreads(6), in_progress(0)), 8, VIEW, false);
    for top in [0, 500, 1300, 0] {
        reader.scroll_to(top);
    }
    assert!(reader.loads.is_empty());
    assert_eq!(reader.chapters(), [8]);

    // Switched on, both neighbours come at once.
    reader.send(Input::Unlimited(true));
    assert_eq!(reader.loads, [9, 7]);
    assert_eq!(reader.chapters(), [7, 8, 9]);
}

#[test]
fn a_chapter_that_arrives_after_the_strip_moved_on_is_refused() {
    let mut reader = Reader::new(series(7, 8, &spreads(6), in_progress(0)), true);
    reader.auto_load = false;
    reader.send(Input::Viewport(VIEW));
    let opened = reader.library[&7].clone();
    reader.send(Input::Opened(opened));
    assert_eq!(reader.loads, [8]);
    assert!(reader.engine.is_loading(End::Bottom));

    // Something nobody asked for.
    reader.send(Input::ChapterLoaded(chapter(99, spreads(3))));
    assert_eq!(reader.chapters(), [7]);
    // One load per end at a time: nothing is asked for again meanwhile.
    reader.scroll_to(600);
    assert_eq!(reader.loads, [8]);

    let answer = reader.answer(8);
    reader.send(answer);
    assert_eq!(reader.chapters(), [7, 8]);
    assert!(!reader.engine.is_loading(End::Bottom));
}

/// Scrolls by `rows` and checks what must hold however the strip changed on
/// the way: the list ends up where the user put it, moved by exactly what a
/// relayout said, and the page reported is the one under the centre.
fn step(reader: &mut Reader, rows: i64) {
    let target = (reader.top + rows).clamp(0, reader.engine.max_top());
    let relayouts = reader.relayouts.len();
    reader.scroll_by(rows);
    let shift: i64 = reader.relayouts[relayouts..]
        .iter()
        .map(|&(_, _, shift)| shift)
        .sum();
    assert_eq!(reader.top, target + shift);
    let (slot, page) = reader
        .engine
        .layout()
        .page_at(reader.top + 400)
        .expect("a page");
    assert_eq!((reader.chapters()[slot], page as u32), reader.at());
}

#[test]
fn a_chapter_far_behind_leaves_the_strip_and_comes_back_when_needed() {
    // Chapters of 40 pages are about 16 screens each.
    let mut reader = Reader::open(series(1, 6, &spreads(40), None), 1, VIEW, true);
    let loads_of = |reader: &Reader, id| reader.loads.iter().filter(|&&load| load == id).count();
    let mut most = 0;
    while reader.at().0 < 5 {
        let before = reader.at();
        step(&mut reader, 350);
        assert!(reader.at() >= before);
        most = most.max(reader.chapters().len());
    }
    // Never more than the chapter being read and its neighbours ...
    assert!(most <= 3, "{most} chapters chained at once");
    // ... and what was read long ago has left.
    assert_eq!(reader.chapters(), [4, 5]);
    assert_eq!(loads_of(&reader, 3), 1);

    // Back up: chapter 3 comes back by the usual rule, once, and reading
    // goes on into it without a jolt.
    while reader.at().0 > 3 {
        let before = reader.at();
        step(&mut reader, -350);
        assert!(reader.at() <= before);
    }
    assert_eq!(loads_of(&reader, 3), 2);
    assert!(reader.chapters().contains(&3));
    assert!(!reader.chapters().contains(&6));
}

#[test]
fn trimming_moves_the_offset_by_exactly_what_left() {
    let mut reader = Reader::open(series(1, 3, &spreads(40), None), 1, VIEW, true);
    // Past the middle of chapter 1, chapter 2 is chained in.
    reader.centre_on(PAD + 25 * STEP);
    assert_eq!(reader.chapters(), [1, 2]);
    let before = reader.engine.layout().clone();
    reader.auto_load = false;
    reader.relayouts.clear();

    // Deep into chapter 2: chapter 1 is then far more than 8 screens up.
    reader.centre_on(before.image_top(1, 30) + 100);
    assert_eq!(reader.at(), (2, 30));
    assert_eq!(reader.chapters(), [2]);
    // Chapter 1 went, and the break chapter 2 no longer carries.
    let gone = before.content_top(1) - PAD;
    let top = before.image_top(1, 30) + 100 - 400 - gone;
    assert_eq!(reader.relayouts.len(), 1);
    assert_eq!(reader.relayouts[0].1, top);
    assert_eq!(reader.relayouts[0].2, -gone);
    assert_eq!(reader.top, top);
    assert_eq!(
        reader.engine.layout().image_top(0, 30) + 100,
        reader.top + 400
    );
    // Chapter 3 is wanted (past the middle of chapter 2), chapter 1 is not.
    assert_eq!(reader.loads.last(), Some(&3));
}

// --- what is being read --------------------------------------------------------

#[test]
fn the_page_being_read_is_the_one_under_the_centre() {
    let mut reader = two_chapters();
    // Opened at page 0, whose top is at the top of the viewport: the centre
    // is 400 rows down, on the second 314-row page.
    assert_eq!(reader.at(), (7, 1));
    // Page 2 covers rows 726..1040; the gap below it runs to 1050.
    reader.centre_on(PAD + 2 * STEP);
    assert_eq!(reader.at(), (7, 2));
    reader.centre_on(PAD + 2 * STEP + PAGE);
    assert_eq!(reader.at(), (7, 2));
    // In the gap below a page the next one is being read.
    reader.centre_on(PAD + 2 * STEP + PAGE + 5);
    assert_eq!(reader.at(), (7, 3));
}

#[test]
fn scrolling_across_the_boundary_switches_the_status_at_once() {
    let mut reader = two_chapters();
    assert_eq!(reader.at().0, 7);

    // The centre lands on the first page of chapter 8.
    reader.scroll_to(PAD + CHAPTER + BREAK - 300);

    assert_eq!(reader.at(), (8, 0));
    // The chapter left behind is finished at once.
    assert!(reader.writes.contains(&(write(7, 5, 6), When::Now)));
    assert_eq!(reader.entered, [8]);
    // Still the same reader: nothing was opened.
    assert!(reader.opened.is_empty());
}

#[test]
fn the_break_between_two_chapters_belongs_to_the_one_it_opens() {
    let mut reader = two_chapters();
    reader.centre_on(PAD + CHAPTER);
    assert_eq!(reader.at(), (7, 5));
    reader.centre_on(PAD + CHAPTER + 1);
    assert_eq!(reader.at(), (8, 0));
}

#[test]
fn crossing_writes_the_chapter_left_before_the_one_entered() {
    let mut library = series(7, 8, &spreads(6), in_progress(0));
    library.get_mut(&8).expect("chapter 8").progress = None;
    let mut reader = Reader::open(library, 7, VIEW, true);
    reader.writes.clear();

    reader.scroll_to(PAD + CHAPTER + BREAK - 300);

    // Both land in the same second, so the order is what makes the chapter
    // being read the most recent one.
    assert_eq!(
        reader.writes,
        [(write(7, 5, 6), When::Now), (write(8, 0, 6), When::Now)]
    );
}

#[test]
fn a_page_already_stored_is_not_written_again_on_crossing() {
    // Chapter 8 was left at its first page: entering it there writes nothing.
    let mut reader = two_chapters();
    reader.scroll_to(PAD + CHAPTER + BREAK - 300);
    assert_eq!(reader.writes, [(write(7, 5, 6), When::Now)]);
}

#[test]
fn scrolling_back_switches_the_status_back() {
    let mut reader = two_chapters();
    reader.scroll_to(PAD + CHAPTER + BREAK - 300);
    assert_eq!(reader.at().0, 8);
    reader.writes.clear();

    reader.scroll_to(400);
    assert_eq!(reader.at(), (7, 2));
    assert_eq!(reader.entered, [8, 7]);
    // Chapter 8 was left where it was (already stored); chapter 7 is
    // written at the page gone back to.
    assert_eq!(reader.writes, [(write(7, 2, 6), When::Now)]);
}

#[test]
fn a_fast_scroll_past_a_whole_chapter_finishes_it_too() {
    let mut reader = Reader::open(series(7, 9, &spreads(6), None), 7, VIEW, true);
    // Chapter 8 gets chained while chapter 7 is still being read.
    assert_eq!(reader.chapters(), [7, 8]);
    reader.scroll_to(PAD + CHAPTER - 450);
    assert_eq!(reader.chapters(), [7, 8, 9]);
    assert_eq!(reader.at(), (7, 5));
    reader.writes.clear();

    // One step from chapter 7 straight into chapter 9.
    reader.centre_on(PAD + 2 * (CHAPTER + BREAK) + 100);
    assert_eq!(reader.at(), (9, 0));
    assert_eq!(
        reader.written(),
        [(7, 5, true), (8, 5, true), (9, 0, false)]
    );
    assert_eq!(reader.entered, [9]);
}

#[test]
fn pages_read_within_a_chapter_are_written_coalesced_and_only_when_they_change() {
    let mut reader = two_chapters();
    reader.writes.clear();
    reader.scroll_by(STEP);
    assert_eq!(reader.at(), (7, 2));
    reader.scroll_by(20);
    reader.scroll_by(STEP);
    assert_eq!(
        reader.writes,
        [
            (write(7, 2, 6), When::Coalesced),
            (write(7, 3, 6), When::Coalesced)
        ]
    );
}

#[test]
fn multi_tile_pages_save_page_based_progress() {
    // 900x5000 pages are 5556 rows: six tiles each.
    let pages = vec![PageMeta::sized(900, 5000); 2];
    let mut reader = Reader::open(series(7, 7, &pages, in_progress(0)), 7, VIEW, false);
    let job = reader.engine.next_job().expect("a job");
    assert_eq!(
        (job.key, job.tile_heights.len()),
        (
            PageKey {
                chapter: 7,
                page: 0
            },
            6
        )
    );

    reader.send(Input::Jump(Target::PageBy(1)));
    // The jump lands on the first row of page 1, and progress saves the page
    // (1), not a tile.
    assert_eq!(reader.top, PAD + 5556 + 10);
    assert_eq!(reader.at(), (7, 1));
    assert_eq!(reader.writes, [(write(7, 1, 2), When::Coalesced)]);
}

// --- closing and switching -------------------------------------------------------

#[test]
fn opening_a_fresh_chapter_marks_it_started() {
    let reader = Reader::open(series(7, 7, &spreads(6), None), 7, VIEW, false);
    assert_eq!(reader.written(), [(7, 0, false)]);
    assert_eq!(reader.writes[0].1, When::Now);

    // One left unfinished opens where it stopped and is not written.
    let reader = Reader::open(series(7, 7, &spreads(20), in_progress(11)), 7, VIEW, false);
    assert!(reader.writes.is_empty());
    assert_eq!(reader.top, PAD + 11 * STEP);
    assert_eq!(reader.at(), (7, 12));
}

#[test]
fn closing_writes_the_chapter_being_read_exactly_once() {
    let mut reader = two_chapters();
    let commands = reader.send(Input::Close);
    // Opened at page 0; the centre is on page 1.
    assert_eq!(reader.writes, [(write(7, 1, 6), When::Now)]);
    assert!(reader.engine.is_closed());
    assert!(
        commands
            .iter()
            .all(|command| !matches!(command, Command::Relayout { .. }))
    );

    // Nothing is answered after that, whatever comes in.
    assert!(reader.send(Input::Close).is_empty());
    assert!(reader.scroll_to(900).is_empty());
    assert!(reader.send(Input::Jump(Target::NextChapter)).is_empty());
    assert_eq!(reader.engine.next_job(), None);
    assert_eq!(reader.writes.len(), 1);
}

#[test]
fn closing_never_rewrites_the_chapter_the_reader_was_opened_at() {
    // Opened at chapter 7, but the reading ends two pages into chapter 8.
    let mut reader = two_chapters();
    reader.centre_on(PAD + CHAPTER + BREAK + 2 * STEP + 50);
    assert_eq!(reader.at(), (8, 2));
    reader.writes.clear();

    reader.send(Input::Close);
    assert_eq!(reader.writes, [(write(8, 2, 6), When::Now)]);
}

#[test]
fn a_session_that_reads_on_for_several_chapters_ends_on_the_last() {
    let mut reader = Reader::open(series(7, 9, &spreads(6), None), 7, VIEW, true);

    reader.scroll_to(PAD + CHAPTER + BREAK + 100);
    reader.scroll_to(PAD + 2 * CHAPTER + BREAK - 500);
    reader.scroll_to(PAD + 2 * CHAPTER + 2 * BREAK + 400);
    assert_eq!(reader.at().0, 9);
    let written: Vec<i64> = reader
        .written()
        .iter()
        .map(|&(chapter, ..)| chapter)
        .collect();
    assert!(written.contains(&7) && written.contains(&8));
    reader.writes.clear();

    reader.send(Input::Close);
    assert_eq!(reader.writes.len(), 1);
    assert_eq!(reader.writes[0].0.chapter, 9);
}

#[test]
fn switching_to_a_chapter_outside_the_strip_saves_only_the_one_left() {
    let mut reader = Reader::open(series(7, 8, &spreads(6), in_progress(3)), 7, VIEW, false);
    assert!(reader.writes.is_empty());

    let commands = reader.send(Input::Jump(Target::NextChapter));
    // Opened at page 3; the centre is on page 4.
    assert_eq!(reader.writes, [(write(7, 4, 6), When::Now)]);
    assert_eq!(reader.opened, [(8, None)]);
    assert!(matches!(
        commands.last(),
        Some(Command::OpenChapter { id: 8, page: None })
    ));
    assert!(reader.engine.is_closed());
    assert!(reader.entered.is_empty());
}

#[test]
fn a_bookmarked_page_of_another_chapter_opens_that_chapter_there() {
    let mut reader = Reader::open(series(7, 9, &spreads(6), in_progress(0)), 7, VIEW, false);
    reader.send(Input::Jump(Target::ChapterPage {
        chapter: 9,
        page: 4,
    }));
    assert_eq!(reader.opened, [(9, Some(4))]);
    assert_eq!(reader.writes.len(), 1);
}

#[test]
fn the_next_chapter_jump_stays_in_the_strip_when_it_is_chained() {
    let mut library = series(7, 8, &spreads(6), in_progress(0));
    library.get_mut(&8).expect("chapter 8").progress = in_progress(2);
    let mut reader = Reader::open(library, 7, VIEW, true);

    reader.send(Input::Jump(Target::NextChapter));

    assert!(reader.opened.is_empty());
    assert_eq!(reader.loads, [8]);
    // It opens where it was left, the page's top at the top of the viewport.
    assert_eq!(reader.at(), (8, 2));
    assert_eq!(reader.top, PAD + CHAPTER + BREAK + 2 * STEP);
    assert_eq!(reader.jumps, [reader.top]);
    assert_eq!(reader.entered, [8]);
    // The chapter left is written where it was, not as finished.
    assert_eq!(reader.writes, [(write(7, 1, 6), When::Now)]);

    reader.send(Input::Jump(Target::PrevChapter));
    assert_eq!(reader.at().0, 7);
    let position = reader.engine.position().expect("a position");
    assert_eq!(
        (position.pages, position.prev, position.next),
        (6, None, Some(8))
    );
    // No chapter before 7: nothing happens.
    let nothing = reader.send(Input::Jump(Target::PrevChapter));
    assert!(nothing.is_empty(), "{nothing:?}");
}

#[test]
fn a_chapter_picked_from_the_list_goes_on_where_it_was_left() {
    // Chained in: there at once.
    let mut library = series(7, 8, &spreads(6), in_progress(0));
    library.get_mut(&8).expect("chapter 8").progress = in_progress(2);
    let mut reader = Reader::open(library, 7, VIEW, true);
    reader.send(Input::Jump(Target::Chapter(8)));
    assert_eq!(reader.at(), (8, 2));
    assert!(reader.opened.is_empty());
    // Not chained in, and not a neighbour either: it is opened.
    let mut reader = Reader::open(series(7, 9, &spreads(6), in_progress(0)), 7, VIEW, false);
    reader.send(Input::Jump(Target::Chapter(9)));
    assert_eq!(reader.opened, [(9, None)]);
    assert_eq!(reader.writes.len(), 1);
    assert!(reader.engine.is_closed());
}

#[test]
fn after_a_jump_the_page_stays_the_one_jumped_to() {
    // Opened at page 3 of six: the centre is on page 4.
    let mut reader = Reader::open(series(7, 7, &spreads(6), in_progress(3)), 7, VIEW, false);
    assert_eq!(reader.at(), (7, 4));

    // "0" and Home rewind the chapter to its first page.
    reader.send(Input::Jump(Target::ChapterStart));
    assert_eq!(reader.top, PAD);
    // The centre is on page 1, but page 0 was asked for; the list reporting
    // where it went changes nothing.
    assert_eq!(reader.at(), (7, 0));
    assert_eq!(reader.writes, [(write(7, 0, 6), When::Coalesced)]);

    // A real scroll goes back to the page under the centre.
    reader.scroll_by(5);
    assert_eq!(reader.at(), (7, 1));
}

#[test]
fn a_list_that_lands_a_row_off_does_not_undo_the_jump() {
    let mut reader = Reader::open(series(7, 7, &spreads(6), in_progress(3)), 7, VIEW, false);
    reader.echo_error = 1;
    reader.send(Input::Jump(Target::ChapterStart));
    // The list reports 79 where it was sent to 78: still the jump's echo.
    assert_eq!(reader.engine.top(), PAD + 1);
    assert_eq!(reader.at(), (7, 0));
    assert_eq!(reader.writes, [(write(7, 0, 6), When::Coalesced)]);
}

#[test]
fn stepping_pages_rolls_over_into_the_chained_neighbours() {
    let mut reader = two_chapters();
    reader.send(Input::Jump(Target::Page(5)));
    assert_eq!(reader.at(), (7, 5));
    reader.send(Input::Jump(Target::PageBy(1)));
    assert_eq!(reader.at(), (8, 0));
    reader.send(Input::Jump(Target::PageBy(-1)));
    assert_eq!(reader.at(), (7, 5));
    reader.send(Input::Jump(Target::PageBy(-9)));
    assert_eq!(reader.at(), (7, 0));
    // Past the last page of the last chapter is its last page.
    reader.send(Input::Jump(Target::ChapterPage {
        chapter: 8,
        page: 99,
    }));
    assert_eq!(reader.at(), (8, 5));
    reader.send(Input::Jump(Target::PageBy(1)));
    assert_eq!(reader.at(), (8, 5));
}

#[test]
fn the_end_of_the_chapter_shows_its_last_rows() {
    let mut reader = two_chapters();
    reader.send(Input::Jump(Target::ChapterEnd));
    assert_eq!(reader.top, PAD + CHAPTER - 800);
    assert_eq!(reader.at().0, 7);
}

// --- layout changes ---------------------------------------------------------------

#[test]
fn changing_the_zoom_keeps_the_page_in_view() {
    // 900x1300 pages draw 1000 wide at zoom 1 and 500 at zoom 0.5.
    let pages = vec![PageMeta::sized(900, 1300); 20];
    let mut reader = Reader::open(series(7, 7, &pages, in_progress(0)), 7, VIEW, false);
    let page_at_centre = |reader: &Reader| {
        reader
            .engine
            .layout()
            .page_at(reader.top + 400)
            .map(|(_, page)| page)
    };
    let half_way = reader.engine.layout().image_top(0, 10) + 722;
    reader.centre_on(half_way);
    assert_eq!(page_at_centre(&reader), Some(10));
    reader.writes.clear();

    for zoom in [0.5, 1.1, 0.5] {
        let generation = reader.engine.generation();
        reader.send(Input::Viewport(ViewSpec { zoom, ..VIEW }));
        assert_eq!(page_at_centre(&reader), Some(10), "zoom {zoom}");
        // The same spot, half-way down the page, is still under the centre.
        let layout = reader.engine.layout();
        let middle = (layout.image_top(0, 10) + layout.image_bottom(0, 10)) / 2;
        assert!((reader.top + 400 - middle).abs() <= 1, "zoom {zoom}");
        assert_eq!(reader.engine.generation(), generation + 1);
    }
    // Nobody read on: nothing was written.
    assert!(reader.writes.is_empty());

    // Scrolling on continues from that page instead of jumping ahead.
    reader.scroll_by(300);
    assert!(matches!(page_at_centre(&reader), Some(10 | 11)));
}

#[test]
fn a_layout_that_moves_under_the_viewport_writes_nothing() {
    // At the very end of the chapter the last page is being read.
    let mut reader = Reader::open(series(7, 7, &spreads(6), in_progress(0)), 7, VIEW, false);
    reader.scroll_to(reader.engine.max_top());
    assert_eq!(reader.at(), (7, 5));
    reader.writes.clear();

    // Zoomed out, the strip is so short that its end stops the viewport:
    // another page ends up under the centre. Nobody read on, though.
    reader.send(Input::Viewport(ViewSpec { zoom: 0.5, ..VIEW }));
    assert_eq!(reader.top, reader.engine.max_top());
    assert_eq!(reader.at(), (7, 4));
    assert!(reader.writes.is_empty(), "{:?}", reader.writes);
    assert!(reader.entered.is_empty());
}

#[test]
fn a_window_made_taller_moves_the_reading_point_like_a_scroll() {
    let mut reader = two_chapters();
    reader.scroll_to(900);
    let before = reader.at();
    reader.writes.clear();
    // 400 rows taller: the middle of the window is 200 rows further down.
    reader.send(Input::Viewport(ViewSpec {
        height: 1200,
        ..VIEW
    }));
    assert_eq!(reader.top, 900);
    assert_eq!(reader.at(), (before.0, before.1 + 1));
    assert_eq!(
        reader.writes,
        [(write(7, before.1 + 1, 6), When::Coalesced)]
    );
}

#[test]
fn a_window_without_height_keeps_the_strip_and_gives_the_pictures_back() {
    let mut reader = Reader::open(series(1, 3, &spreads(40), None), 2, VIEW, true);
    reader.pump();
    let chapters = reader.chapters();
    let loads = reader.loads.len();
    assert!(!reader.store.is_empty());

    reader.send(Input::Viewport(ViewSpec { height: 0, ..VIEW }));
    assert!(reader.store.is_empty());
    assert_eq!(reader.chapters(), chapters);
    assert_eq!(reader.loads.len(), loads);
    assert_eq!(reader.engine.next_job(), None);

    reader.send(Input::Viewport(VIEW));
    reader.pump();
    assert!(!reader.store.is_empty());
    reader.assert_store_matches();
}

#[test]
fn a_taller_window_moves_nothing() {
    let mut reader = two_chapters();
    reader.scroll_to(500);
    let version = reader.engine.layout_version();
    let generation = reader.engine.generation();
    let commands = reader.send(Input::Viewport(ViewSpec {
        height: 1000,
        ..VIEW
    }));
    assert_eq!(reader.top, 500);
    assert_eq!(reader.engine.layout_version(), version);
    assert_eq!(reader.engine.generation(), generation);
    assert!(
        commands
            .iter()
            .all(|command| !matches!(command, Command::Relayout { .. }))
    );
}

#[test]
fn a_page_gap_moves_pages_but_keeps_their_pictures() {
    let mut reader = two_chapters();
    reader.pump();
    let generation = reader.engine.generation();
    let held = reader.engine.stats().held_tiles;
    reader.send(Input::Viewport(ViewSpec {
        page_gap: 40.0,
        ..VIEW
    }));
    assert_eq!(reader.engine.generation(), generation);
    assert!(reader.relayouts.len() >= 2);
    assert_eq!(reader.engine.layout().image_top(0, 1), PAD + PAGE + 40);
    reader.pump();
    assert!(reader.engine.stats().held_tiles >= held.min(1));
    reader.assert_store_matches();
}

#[test]
fn the_scrollbar_span_starts_over_with_each_chapter() {
    let mut reader = two_chapters();
    // Chapter 7 spans from the very top to where chapter 8's break begins.
    assert_eq!(reader.engine.chapter_span(), Some((0, PAD + CHAPTER)));
    reader.scroll_to(PAD + CHAPTER + BREAK - 300);
    let total = reader.engine.layout().total();
    assert_eq!(reader.engine.chapter_span(), Some((PAD + CHAPTER, total)));
}

#[test]
fn the_list_items_are_the_pages_and_the_breaks() {
    let reader = two_chapters();
    // pad, 6 pages, break, 6 pages, pad.
    assert_eq!(reader.engine.item_count(), 15);
    let extents: Vec<u32> = reader.engine.extents().collect();
    assert_eq!(extents.len(), 15);
    assert_eq!(extents[0], 78);
    assert_eq!(extents[1], 324);
    assert_eq!(extents[6], 314);
    assert_eq!(extents[7], 168);
    assert_eq!(extents[14], 90);
    assert_eq!(
        extents.iter().map(|&rows| i64::from(rows)).sum::<i64>(),
        reader.engine.layout().total()
    );
    let page_box = reader
        .engine
        .page_box(PageKey {
            chapter: 8,
            page: 0,
        })
        .expect("box");
    assert_eq!(
        (page_box.width, page_box.height, page_box.contain),
        (1176, 314, false)
    );
}

// --- pictures ----------------------------------------------------------------------

#[test]
fn pages_on_screen_come_first_and_nearest_the_centre() {
    let mut reader = two_chapters();
    reader.take_jobs();
    let order: Vec<u32> = reader.requested.iter().map(|job| job.key.page).collect();
    // Viewport 78..878: pages 0, 1 and 2 show; the centre (478) is in page 1.
    assert_eq!(&order[..3], [1, 0, 2]);
    // Then what lies ahead, nearest first. Nothing is behind page 0.
    assert_eq!(&order[3..], [3, 4, 5]);
    assert!(
        reader
            .requested
            .iter()
            .all(|job| job.keep == [0] && !job.contain)
    );
}

#[test]
fn unknown_and_animated_pages_are_single_pictures() {
    let pages = vec![
        PageMeta::unknown(),
        PageMeta {
            animated: true,
            ..PageMeta::sized(900, 4000)
        },
    ];
    let mut reader = Reader::open(series(7, 7, &pages, in_progress(0)), 7, VIEW, false);
    reader.take_jobs();
    let first = &reader.requested[0];
    assert_eq!((first.width, first.height), (1000, 1444));
    assert!(first.contain);
    assert_eq!(first.tile_heights, [1444]);
    let second = reader
        .requested
        .iter()
        .find(|job| job.key.page == 1)
        .expect("job");
    assert!(second.contain);
    assert_eq!(second.tile_heights, [4444]);
}

#[test]
fn a_page_is_kept_by_what_the_window_wants_when_it_lands() {
    // One page of 3750 rows ... 20 of them.
    let pages = vec![PageMeta::sized(800, 3000); 20];
    let view = ViewSpec {
        pad_top: 0.0,
        pad_bottom: 0.0,
        page_gap: 0.0,
        ..VIEW
    };
    let mut reader = Reader::open(series(7, 7, &pages, in_progress(0)), 7, view, false);
    reader.take_jobs();
    // The first page is wanted whole: the window ends inside it, so it is
    // taken to its end.
    assert_eq!(reader.requested[0].keep, [0, 1, 2, 3]);
    assert_eq!(reader.requested.len(), 1);

    reader.finish_one();
    assert_eq!(
        reader.store[&PageKey {
            chapter: 7,
            page: 0
        }]
            .tiles
            .len(),
        4
    );
    reader.assert_store_matches();
}

#[test]
fn a_page_that_left_the_window_is_cancelled_and_its_result_refused() {
    let pages = vec![PageMeta::sized(900, 900); 40];
    let mut reader = Reader::open(series(7, 7, &pages, in_progress(0)), 7, VIEW, false);
    reader.take_jobs();
    let early: Vec<PageKey> = reader.flying.iter().map(|job| job.key).collect();
    assert!(!early.is_empty());

    // Far away: none of those pages is wanted any more.
    reader.scroll_to(30_000);
    assert_eq!(reader.cancelled, early);
    assert!(reader.flying.is_empty());

    // A job that reports back anyway is told to throw its work away.
    let late = reader.engine.handle(Input::PageReady {
        key: early[0],
        generation: reader.engine.generation(),
    });
    assert_eq!(
        late,
        [Command::Discard {
            key: early[0],
            generation: reader.engine.generation()
        }]
    );
}

#[test]
fn what_scrolls_out_of_the_window_is_dropped() {
    let pages = vec![PageMeta::sized(900, 900); 40];
    let mut reader = Reader::open(series(7, 7, &pages, in_progress(0)), 7, VIEW, false);
    reader.pump();
    assert!(reader.store.contains_key(&PageKey {
        chapter: 7,
        page: 0
    }));

    let commands = reader.scroll_to(20_000);
    assert!(commands.contains(&Command::Drop {
        key: PageKey {
            chapter: 7,
            page: 0
        },
        tiles: Tiles::All
    }));
    assert!(reader.store.is_empty());
    reader.pump();
    reader.assert_store_matches();
    assert!(reader.engine.stats().held_rows <= reader.engine.stats().cap_rows);
}

/// A chapter of pages as tall as 14,000 rows: 16 tiles each on this screen.
fn very_tall_pages() -> Reader {
    let pages = vec![PageMeta::sized(800, 14_000); 3];
    Reader::open(series(7, 7, &pages, in_progress(0)), 7, VIEW, false)
}

#[test]
fn a_tall_page_shows_its_tiles_as_they_get_decoded() {
    let mut reader = very_tall_pages();
    reader.take_jobs();
    let key = PageKey {
        chapter: 7,
        page: 0,
    };
    let job = reader.flying[0].clone();
    assert_eq!(job.key, key);
    let report = |reader: &mut Reader, tiles| {
        reader.send(Input::TilesReady {
            key,
            generation: job.generation,
            tiles,
        })
    };
    let kept = |tiles: &[u32]| {
        [Command::Keep {
            key,
            generation: job.generation,
            tiles: tiles.to_vec(),
        }]
    };

    // Each one is shown as it comes, and only once.
    assert_eq!(report(&mut reader, 1), kept(&[0]));
    assert!(reader.engine.is_held(key.tile(0)));
    assert_eq!(report(&mut reader, 1), []);
    assert_eq!(report(&mut reader, 3), kept(&[1, 2]));
    // The page is not asked for again meanwhile.
    reader.take_jobs();
    assert_eq!(reader.requests_of(key), 1);

    // Down to its end: the beginning goes, and what comes in there is not
    // wanted yet.
    reader.scroll_to(13_000);
    assert!(!reader.engine.is_held(key.tile(0)));
    assert_eq!(report(&mut reader, 4), []);
    // Back up again: the job still has the tiles that were let go.
    reader.scroll_to(0);
    assert_eq!(report(&mut reader, 5), kept(&[0, 1]));
    reader.assert_store_matches();

    reader.finish_one();
    assert!(reader.flying.iter().all(|job| job.key != key));
    assert!(reader.engine.is_held(key.tile(1)));
    reader.assert_store_matches();
    assert_eq!(reader.requests_of(key), 1);
}

#[test]
fn tiles_of_a_cancelled_or_outdated_job_are_not_shown() {
    let mut reader = very_tall_pages();
    reader.take_jobs();
    let job = reader.flying[0].clone();
    let ready = |generation| Input::TilesReady {
        key: job.key,
        generation,
        tiles: 1,
    };
    reader.send(Input::Jump(Target::Page(2)));
    assert!(reader.cancelled.contains(&job.key));
    assert_eq!(reader.send(ready(job.generation)), []);

    // Zoomed: the first tiles would replace pictures that cover the page.
    let mut reader = very_tall_pages();
    reader.pump();
    reader.send(Input::Viewport(ViewSpec { zoom: 0.8, ..VIEW }));
    reader.take_jobs();
    let job = reader.flying[0].clone();
    assert_eq!(reader.send(ready(job.generation - 1)), []);
    assert_eq!(reader.send(ready(job.generation)), []);
    assert_eq!(reader.engine.stats().held_tiles, 0);
    reader.pump();
    assert!(reader.engine.stats().held_tiles > 0);
    reader.assert_store_matches();
}

#[test]
fn a_new_zoom_keeps_the_old_pictures_until_the_new_ones_land() {
    let pages = vec![PageMeta::sized(900, 900); 40];
    let mut reader = Reader::open(series(7, 7, &pages, in_progress(0)), 7, VIEW, false);
    reader.pump();
    reader.take_jobs();
    let before = reader.store.clone();
    assert!(!before.is_empty());
    let old = reader.engine.generation();

    let commands = reader.send(Input::Viewport(ViewSpec { zoom: 0.8, ..VIEW }));
    // Nothing on screen was dropped: the app goes on showing it.
    assert!(commands.iter().all(|command| !matches!(command, Command::Drop { key, .. } if *key == PageKey { chapter: 7, page: 0 })));
    assert_eq!(
        reader.store[&PageKey {
            chapter: 7,
            page: 0
        }],
        before[&PageKey {
            chapter: 7,
            page: 0
        }]
    );
    assert_eq!(reader.engine.stats().held_tiles, 0);

    // A job cut for the old zoom is refused.
    let stale = reader.engine.handle(Input::PageReady {
        key: PageKey {
            chapter: 7,
            page: 1,
        },
        generation: old,
    });
    assert_eq!(
        stale,
        [Command::Discard {
            key: PageKey {
                chapter: 7,
                page: 1
            },
            generation: old
        }]
    );

    reader.pump();
    let pictures = &reader.store[&PageKey {
        chapter: 7,
        page: 0,
    }];
    assert_eq!(pictures.generation, old + 1);
    reader.assert_store_matches();
    // Every job after the change carries the new sizes.
    let job = reader.requested.last().expect("job");
    assert_eq!((job.generation, job.width, job.height), (old + 1, 800, 800));
}

#[test]
fn a_page_that_cannot_be_decoded_is_not_asked_for_again() {
    let mut reader = two_chapters();
    reader.take_jobs();
    let job = reader.flying.pop_front().expect("job");
    reader.send(Input::PageFailed {
        key: job.key,
        generation: job.generation,
    });
    assert!(reader.engine.is_failed(job.key));
    reader.pump();
    reader.scroll_by(40);
    reader.pump();
    assert_eq!(reader.requests_of(job.key), 1);
}

#[test]
fn the_window_shrinks_once_scrolling_stops() {
    let pages = vec![PageMeta::sized(900, 900); 60];
    let mut reader = Reader::open(series(7, 7, &pages, in_progress(0)), 7, VIEW, false);
    for _ in 0..40 {
        reader.scroll_by(300);
        reader.pump();
    }
    let moving = reader.engine.stats();
    assert!(moving.held_rows <= moving.cap_rows);
    let wake = reader.engine.next_wake().expect("a time to rest");
    assert_eq!(wake, reader.now + 150);

    reader.wait(150);
    reader.pump();
    let resting = reader.engine.stats();
    assert!(
        resting.held_rows < moving.held_rows,
        "{resting:?} vs {moving:?}"
    );
    assert_eq!(reader.engine.next_wake(), None);
    reader.assert_store_matches();
}

#[test]
fn closing_gives_every_picture_back() {
    let mut reader = two_chapters();
    reader.pump();
    reader.scroll_by(900);
    reader.take_jobs();
    assert!(!reader.store.is_empty());
    assert!(!reader.flying.is_empty());
    reader.send(Input::Close);
    assert!(reader.store.is_empty());
    assert!(reader.flying.is_empty());
}

// --- order of arrival and odd cases -------------------------------------------------

#[test]
fn the_chapter_may_arrive_before_the_view() {
    let library = series(7, 8, &spreads(6), None);
    let mut early = Reader::new(library.clone(), true);
    let opened = library[&7].clone();
    assert!(early.send(Input::Opened(opened)).is_empty());
    assert_eq!(early.engine.position(), None);
    early.send(Input::Viewport(VIEW));

    let late = Reader::open(library, 7, VIEW, true);
    assert_eq!(early.chapters(), late.chapters());
    assert_eq!(early.top, late.top);
    assert_eq!(early.writes, late.writes);
    assert_eq!(early.at(), late.at());
}

#[test]
fn a_chapter_without_pages_opens_to_nothing() {
    let mut reader = Reader::open(series(7, 8, &[], None), 7, VIEW, true);
    assert_eq!(reader.engine.position(), None);
    assert_eq!(reader.engine.item_count(), 0);
    assert!(reader.writes.is_empty() && reader.loads.is_empty());
    assert!(reader.scroll_to(100).is_empty());
    assert!(reader.send(Input::Jump(Target::NextChapter)).is_empty());
    assert!(reader.send(Input::Close).is_empty());
    assert!(reader.engine.is_closed());
}

#[test]
fn inputs_before_the_reader_is_open_are_ignored() {
    let mut engine = Engine::new(true);
    assert!(
        engine
            .handle(Input::Scrolled { top: 500, at_ms: 1 })
            .is_empty()
    );
    assert!(engine.handle(Input::Jump(Target::ChapterStart)).is_empty());
    assert!(engine.handle(Input::Tick { at_ms: 2 }).is_empty());
    assert!(
        engine
            .handle(Input::ChapterLoaded(chapter(8, spreads(3))))
            .is_empty()
    );
    assert_eq!(engine.next_job(), None);
    assert_eq!(engine.chapter_span(), None);
    assert_eq!(engine.next_wake(), None);
    // Closing a reader that never opened writes nothing.
    assert!(engine.handle(Input::Close).is_empty());
    assert!(engine.is_closed());
}

#[test]
fn a_second_chapter_cannot_be_opened_in_the_same_reader() {
    let mut reader = two_chapters();
    let again: ChapterMeta = chapter(50, spreads(3));
    assert!(reader.send(Input::Opened(again)).is_empty());
    assert_eq!(reader.chapters(), [7, 8]);
}

// --- a whole session ----------------------------------------------------------------

#[test]
fn a_whole_session_writes_exactly_what_was_read() {
    // Three fresh chapters. Opened at chapter 7, read on through chapter 8
    // into chapter 9, then closed.
    let mut reader = Reader::open(series(7, 9, &spreads(6), None), 7, VIEW, true);
    let top_of = |reader: &Reader, chapter: i64, page: usize| {
        let layout = reader.engine.layout();
        layout.image_top(layout.slot_of(chapter).expect("chained"), page)
    };

    // Read down chapter 7.
    let row = top_of(&reader, 7, 3) + 100;
    reader.centre_on(row);
    assert_eq!(reader.at(), (7, 3));
    // On into chapter 8: chapter 9 gets chained while reading it.
    let row = top_of(&reader, 8, 0) + 100;
    reader.centre_on(row);
    let row = top_of(&reader, 8, 4) + 100;
    reader.centre_on(row);
    assert_eq!(reader.chapters(), [7, 8, 9]);
    // And into chapter 9, to its second page.
    let row = top_of(&reader, 9, 1) + 100;
    reader.centre_on(row);
    assert_eq!(reader.at(), (9, 1));
    reader.send(Input::Close);

    assert_eq!(
        reader.writes,
        [
            // Opened: a fresh chapter is marked as started.
            (
                ProgressWrite {
                    chapter: 7,
                    last_page: 0,
                    total_pages: 6,
                    is_read: false
                },
                When::Now
            ),
            (write(7, 3, 6), When::Coalesced),
            // Crossing: the chapter left, read to its end, then the one entered.
            (write(7, 5, 6), When::Now),
            (write(8, 0, 6), When::Now),
            (write(8, 4, 6), When::Coalesced),
            (write(8, 5, 6), When::Now),
            (write(9, 1, 6), When::Now),
            // Closed: the chapter being read, once more, so it is the latest.
            (write(9, 1, 6), When::Now),
        ]
    );
    assert_eq!(reader.entered, [8, 9]);
    assert_eq!(reader.loads, [8, 9]);
    assert!(reader.opened.is_empty());
    assert!(reader.store.is_empty());
}
