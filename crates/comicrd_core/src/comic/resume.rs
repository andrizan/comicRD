//! Which chapter "Continue" goes to.

use crate::model::RawChapter;

/// The chapter reading resumes from, as an index into `chapters`: shared by
/// the "Continue" button, the highlighted row and the chapter list's
/// auto-scroll, so they never disagree.
///
/// That is the chapter last read: the one opened last in this session
/// (`last_opened_path`), else the one whose progress was written most
/// recently, finished or not. Two chapters written in the same second
/// (scrolling out of one into the next writes both) resolve to the later one.
/// It deliberately never skips ahead to "the next unread chapter", and
/// half-read chapters older than the last one play no part: either is what
/// made Continue point somewhere other than where reading actually stopped.
///
/// A comic nobody has read yet resumes at its first unread chapter (its first
/// chapter when all were only marked as read). `None` for no chapters.
pub fn resume_chapter(chapters: &[RawChapter], last_opened_path: Option<&str>) -> Option<usize> {
    if let Some(path) = last_opened_path {
        let opened = chapters
            .iter()
            .position(|chapter| chapter.source_path == path);
        if opened.is_some() {
            return opened;
        }
    }
    let mut last: Option<usize> = None;
    for (index, chapter) in chapters.iter().enumerate() {
        // Time 0: marked as read from the chapter list, never opened.
        if chapter.progress_updated_at <= 0 {
            continue;
        }
        let later = match last.map(|index| &chapters[index]) {
            None => true,
            Some(best) => {
                chapter.progress_updated_at > best.progress_updated_at
                    || (chapter.progress_updated_at == best.progress_updated_at
                        && chapter.chapter_index > best.chapter_index)
            }
        };
        if later {
            last = Some(index);
        }
    }
    last.or_else(|| chapters.iter().position(|chapter| !chapter.is_read))
        .or(if chapters.is_empty() { None } else { Some(0) })
}
