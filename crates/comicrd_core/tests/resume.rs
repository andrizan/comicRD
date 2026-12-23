//! Which chapter "Continue" goes to (`resume_chapter`).
use comicrd_core::{resume_chapter, RawChapter};

const COMIC: &str = "/library/Comic";

struct Chapter {
    index: i64,
    read: bool,
    page: i64,
    updated: i64,
}

fn chapter(index: i64) -> Chapter {
    Chapter {
        index,
        read: false,
        page: 0,
        updated: 0,
    }
}

impl Chapter {
    fn read(mut self) -> Self {
        self.read = true;
        self
    }

    fn page(mut self, page: i64) -> Self {
        self.page = page;
        self
    }

    fn updated(mut self, updated: i64) -> Self {
        self.updated = updated;
        self
    }
}

fn raw(chapter: &Chapter) -> RawChapter {
    RawChapter {
        title: format!("Chapter {}", chapter.index),
        chapter_index: chapter.index,
        source_path: format!("{COMIC}/Chapter {}", chapter.index),
        source_type: "folder".to_string(),
        date_modified: 1_700_000_000,
        page_count: 20,
        is_read: chapter.read,
        last_page: chapter.page,
        total_pages: 20,
        size_bytes: 5 * 1024 * 1024,
        progress_updated_at: chapter.updated,
    }
}

/// Title of the chapter to resume, like the "Continue" button shows it.
fn resume(chapters: &[Chapter], last_opened: Option<&str>) -> Option<String> {
    let chapters = chapters.iter().map(raw).collect::<Vec<_>>();
    resume_chapter(&chapters, last_opened).map(|index| chapters[index].title.clone())
}

#[test]
fn goes_to_the_first_chapter_when_nothing_was_read() {
    assert_eq!(
        resume(&[chapter(1), chapter(2), chapter(3)], None).as_deref(),
        Some("Chapter 1")
    );
}

#[test]
fn resumes_the_chapter_that_was_stopped_in_the_middle() {
    assert_eq!(
        resume(
            &[
                chapter(1).read().updated(100),
                chapter(2).page(7).updated(200),
                chapter(3),
            ],
            None
        )
        .as_deref(),
        Some("Chapter 2")
    );
}

#[test]
fn stays_on_the_chapter_last_read_even_when_it_is_finished() {
    // Finishing chapter 2 does not make Continue jump ahead to an unread
    // chapter: it points at where reading last was.
    assert_eq!(
        resume(
            &[
                chapter(1).read().updated(100),
                chapter(2).read().updated(200),
                chapter(3),
                chapter(4),
            ],
            None
        )
        .as_deref(),
        Some("Chapter 2")
    );
}

#[test]
fn stays_on_the_last_chapter_when_nothing_follows_it() {
    assert_eq!(
        resume(
            &[
                chapter(1).read().updated(100),
                chapter(2).read().updated(200),
            ],
            None
        )
        .as_deref(),
        Some("Chapter 2")
    );
}

#[test]
fn an_old_chapter_left_half_read_does_not_win_over_newer_reading() {
    // Chapter 1 was abandoned on page 5 long ago; reading since then ran
    // straight through 2-4 and into 5, which is only on page 0.
    assert_eq!(
        resume(
            &[
                chapter(1).page(5).updated(100),
                chapter(2).read().updated(200),
                chapter(3).read().updated(250),
                chapter(4).read().updated(300),
                chapter(5).updated(300),
            ],
            None
        )
        .as_deref(),
        Some("Chapter 5")
    );
}

#[test]
fn chapters_written_in_the_same_second_resolve_to_the_later_one() {
    // Scrolling out of 3 into 4 writes both within one second.
    assert_eq!(
        resume(
            &[
                chapter(3).read().updated(500),
                chapter(4).page(2).updated(500),
            ],
            None
        )
        .as_deref(),
        Some("Chapter 4")
    );
    // The list order must not matter.
    assert_eq!(
        resume(
            &[
                chapter(4).page(2).updated(500),
                chapter(3).read().updated(500),
            ],
            None
        )
        .as_deref(),
        Some("Chapter 4")
    );
}

#[test]
fn the_chapter_opened_in_this_session_wins_finished_or_not() {
    let opened = format!("{COMIC}/Chapter 2");
    assert_eq!(
        resume(
            &[
                chapter(1).read().updated(100),
                chapter(2).page(3).updated(200),
                chapter(3),
            ],
            Some(&opened)
        )
        .as_deref(),
        Some("Chapter 2")
    );
    // A finished last-opened chapter is still the one to resume.
    let opened = format!("{COMIC}/Chapter 1");
    assert_eq!(
        resume(
            &[
                chapter(1).read().updated(100),
                chapter(2).read().updated(150),
                chapter(3),
            ],
            Some(&opened)
        )
        .as_deref(),
        Some("Chapter 1")
    );
}

#[test]
fn ignores_a_last_opened_chapter_that_no_longer_exists() {
    let gone = format!("{COMIC}/Gone");
    assert_eq!(
        resume(
            &[
                chapter(1).read().updated(100),
                chapter(2).page(4).updated(200),
            ],
            Some(&gone)
        )
        .as_deref(),
        Some("Chapter 2")
    );
}

#[test]
fn is_none_for_a_comic_with_no_chapters() {
    assert_eq!(resume(&[], None), None);
}

/// Not in the Dart tests, but part of the rule they were written for:
/// chapters only marked as read from the chapter list (time 0) are not where
/// reading stopped, and with nothing else to go by the first unread one is.
#[test]
fn chapters_only_marked_as_read_are_not_where_reading_stopped() {
    assert_eq!(
        resume(
            &[chapter(1).read(), chapter(2).read(), chapter(3), chapter(4),],
            None
        )
        .as_deref(),
        Some("Chapter 3")
    );
    assert_eq!(
        resume(&[chapter(1).read(), chapter(2).read()], None).as_deref(),
        Some("Chapter 1")
    );
}
