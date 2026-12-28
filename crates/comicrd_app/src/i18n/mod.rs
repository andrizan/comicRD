//! The app's texts in English and Indonesian.
//!
//! [`Strings`] has one field per text and each language fills all of them, so
//! a text that was not translated does not compile. A text that shows values,
//! such as a count or a title, is a function of those values. [`Locale`] names
//! a language and gives its table.

mod en;
mod id;

pub use self::{en::EN, id::ID};

/// A language the app shows its texts in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Locale {
    /// English.
    En,
    /// Indonesian.
    Id,
}

impl Locale {
    /// The language saved as `code`. Anything but `"id"` is English.
    pub fn from_code(code: &str) -> Self {
        match code {
            "id" => Self::Id,
            _ => Self::En,
        }
    }

    /// The code this language is saved as.
    pub const fn code(self) -> &'static str {
        match self {
            Self::En => "en",
            Self::Id => "id",
        }
    }

    /// The other language.
    #[must_use]
    pub const fn toggled(self) -> Self {
        match self {
            Self::En => Self::Id,
            Self::Id => Self::En,
        }
    }

    /// The texts in this language.
    pub const fn strings(self) -> &'static Strings {
        match self {
            Self::En => &EN,
            Self::Id => &ID,
        }
    }
}

/// Declares [`Strings`] from the one list of its texts and, for the tests,
/// the walks over that list: a text added to it is checked without touching
/// a test.
macro_rules! texts {
    (
        plain { $($plain:ident,)+ }
        functions { $($function:ident($($value:ident: $kind:ty),+),)+ }
    ) => {
        /// Every text of the app in one language.
        ///
        /// A plain text is a `&'static str`. A text that shows values is a
        /// function of them: `(strings.page_of_template)(3, 20)`.
        // The texts arrive before the screens that show them.
        #[allow(dead_code)]
        pub struct Strings {
            $(pub $plain: &'static str,)+
            $(pub $function: fn($($value: $kind),+) -> String,)+
        }

        #[cfg(test)]
        impl Strings {
            /// Every plain text with the name of its field.
            fn entries(&self) -> Vec<(&'static str, &'static str)> {
                vec![$((stringify!($plain), self.$plain)),+]
            }

            /// Every function text: the name of its field, what it gives for
            /// sample values, and those values as they read in a text.
            fn samples(&self) -> Vec<(&'static str, String, Vec<String>)> {
                vec![$({
                    let mut sample = tests::SampleValues::default();
                    $(let $value: $kind = sample.next();)+
                    (
                        stringify!($function),
                        (self.$function)($($value),+),
                        vec![$($value.to_string()),+],
                    )
                }),+]
            }

            /// Every function text with the names of its values, in order.
            fn signatures() -> Vec<(&'static str, Vec<&'static str>)> {
                vec![$((stringify!($function), vec![$(stringify!($value)),+])),+]
            }
        }
    };
}

// `en.rs` and `id.rs` keep this order, with the function texts among the plain
// ones, so the two can be read side by side.
texts! {
    plain {
        // App identity
        app_name,
        // Navigation
        theme,
        theme_system,
        theme_light,
        theme_dark,
        locale,
        settings,
        history,
        library,
        favorites,
        search,
        refresh,
        back_to_top,
        empty_library,
        comic,
        // Language names
        english,
        indonesian,
        // Reader
        unreadable_chapter,
        unreadable_empty,
        no_extension,
        close,
        previous_chapter,
        previous_page,
        next_page,
        next_chapter,
        reader_controls,
        zoom,
        fullscreen,
        unlimited_scroll,
        force_portrait,
        // Chapter status
        read,
        reading,
        unread,
        // Sort/filter
        chapter,
        name,
        folder_date,
        size,
        // Library view modes
        all,
        progress,
        grid,
        list,
        // Comic actions
        add_page_bookmark,
        remove_page_bookmark,
        add_bookmark,
        remove_bookmark,
        add_favorite,
        remove_favorite,
        open_folder,
        copy_title,
        copy_path,
        // Redesign labels
        menu,
        new_badge,
        continue_reading,
        total_size,
        latest_reading,
        // Comic detail labels
        back_to_library,
        directory_path,
        last_read,
        reading_progress,
        start_from_beginning,
        filter_chapters,
        bookmark_chapters,
        // Settings panel
        library_section,
        library_source,
        library_source_description,
        refresh_source_status,
        reader_section,
        default_zoom,
        default_zoom_description,
        page_gap,
        page_gap_description,
        // Update
        check_for_updates,
        checking_for_updates,
        app_up_to_date,
        update_available,
        download_update,
        view_release,
        ignore_update,
        update_check_failed,
        update_now,
        update_ready,
        restart_and_install,
        later,
        update_download_failed,
        // Chapter actions and comic info
        chapter_actions,
        mark_as_read,
        mark_as_unread,
        mark_previous_as_read,
        mark_all_as_read,
        reset_progress,
        reset_progress_title,
        move_to_trash,
        delete_comic_title,
        delete_chapter_title,
        delete_chapters_title,
        delete_failed,
        select_chapters,
        select_all,
        writer_label,
        artist_label,
        show_more,
        show_less,
        // About
        about_section,
        about_description,
        view_on_github,
        // Backup and saving
        export_backup,
        export_backup_description,
        import_backup,
        import_backup_description,
        save,
        settings_saved,
        backup_exported,
        backup_imported,
        // Optimize Data
        optimize_data,
        optimize_data_description,
        database_size,
        optimize_data_completed,
        // Scan
        scan_library,
        scan_library_description,
        scanning,
        scan_no_change,
        scan_progress,
        // Per-setting descriptions (Win 11-style cards)
        theme_description,
        locale_description,
        unlimited_scroll_description,
        settings_description,
        // Soft redesign
        continue_reading_section,
        view_history,
        sort_label,
        sort_ascending,
        sort_descending,
        finished,
        read_again,
        local_library,
        connected,
        not_configured,
        unavailable,
        pick_comic_folder,
        change_folder,
        works_offline,
        welcome_title,
        welcome_body,
        have_backup_import,
        supported,
        image_folder,
        folder_structure_title,
        folder_structure_note,
        library_folder_tag,
        one_title_tag,
        chapter_tag,
        mark_panel,
        display_panel,
        force_portrait_description,
        key_exit,
        key_scroll,
        key_switch_chapter,
        key_zoom,
        key_gap,
        appearance_section,
        data_section,
        update_about_section,
        export_action,
        import_action,
        optimize_action,
        cancel,
        more_actions,
        key_first_page,
        // The styles, and what the reader of the Graphite one adds
        style,
        style_description,
        style_soft,
        style_graphite,
        chapter_list,
        auto_scroll,
        auto_scroll_speed,
        pause_auto_scroll,
        slower,
        faster,
        pixels_per_second,
        dim_pages,
        zoom_in,
        zoom_out,
        keyboard_shortcuts,
        key_space,
        shortcut_scroll,
        shortcut_screen,
        shortcut_chapter,
        shortcut_ends,
        shortcut_controls,
        shortcut_help,
        shortcut_back,
    }
    // A function text names its values here, in the order every language
    // takes them.
    functions {
        // Reader
        unreadable_formats_template(found: &str),
        supported_formats_template(formats: &str),
        // Redesign labels
        library_subtitle_template(count: usize),
        favorites_subtitle_template(count: usize),
        // Comic detail labels
        reading_progress_template(percent: u32, read: usize, total: usize),
        // Update
        update_downloading_template(percent: u32),
        update_ready_body_template(version: &str),
        // Chapter actions and comic info
        reset_progress_body_template(comic: &str),
        delete_comic_body_template(comic: &str),
        delete_chapter_body_template(chapter: &str),
        delete_chapters_body_template(count: usize),
        selected_count_template(count: usize),
        // Optimize Data
        optimize_removed_comics(count: usize),
        optimize_removed_chapters(count: usize),
        optimize_removed_bookmarks(count: usize),
        optimize_removed_favorites(count: usize),
        optimize_removed_thumbnails(count: usize),
        optimize_freed_space(size: &str),
        optimize_skipped_libraries(count: usize),
        // Scan
        scan_completed(comics: usize, chapters: usize),
        // Soft redesign
        chapters_count_template(count: usize),
        chapters_read_template(read: usize, total: usize),
        chapters_done_template(read: usize, total: usize),
        page_of_template(page: usize, total: usize),
        chapter_page_template(chapter: &str, page: usize, total: usize),
        page_bookmarked_template(page: usize),
        page_not_bookmarked_template(page: usize),
        chapter_bookmarked_template(chapter: &str),
        chapter_not_bookmarked_template(chapter: &str),
        in_favorites_template(comic: &str),
        not_in_favorites_template(comic: &str),
        scan_progress_template(processed: usize, total: usize),
        titles_count_template(count: usize),
        pages_count_template(count: usize),
    }
}

#[cfg(test)]
mod tests {
    use std::ptr;

    use super::*;

    /// Hands out the values one function text is called with. Each differs
    /// from the others and is in no text by itself, so a text that contains
    /// it did use it.
    #[derive(Default)]
    pub(super) struct SampleValues(u8);

    impl SampleValues {
        pub(super) fn next<T: SampleValue>(&mut self) -> T {
            self.0 += 1;
            T::sample(self.0)
        }
    }

    /// A type a function text takes. `sample` gives what stands for the
    /// `nth` value of a call, counted from 1.
    pub(super) trait SampleValue {
        fn sample(nth: u8) -> Self;
    }

    impl SampleValue for usize {
        fn sample(nth: u8) -> Self {
            100 + Self::from(nth)
        }
    }

    impl SampleValue for u32 {
        fn sample(nth: u8) -> Self {
            100 + Self::from(nth)
        }
    }

    impl SampleValue for &str {
        fn sample(nth: u8) -> Self {
            ["<first>", "<second>", "<third>"][usize::from(nth) - 1]
        }
    }

    /// Both tables, each with the code of its language.
    fn tables() -> [(&'static str, &'static Strings); 2] {
        [Locale::En, Locale::Id].map(|locale| (locale.code(), locale.strings()))
    }

    #[test]
    fn the_code_id_gives_the_indonesian_table() {
        assert!(ptr::eq(Locale::from_code("id").strings(), &ID));
        assert_eq!(Locale::from_code("id").strings().library, "Pustaka");
    }

    #[test]
    fn any_other_code_falls_back_to_english() {
        for code in ["en", "xx", "", "ID"] {
            assert!(ptr::eq(Locale::from_code(code).strings(), &EN), "{code:?}");
        }
        assert_eq!(Locale::from_code("en").strings().library, "Library");
    }

    /// A function text has to show every value it is given.
    #[test]
    fn every_function_text_shows_its_values() {
        for (code, table) in tables() {
            for (name, text, values) in table.samples() {
                assert!(!text.trim().is_empty(), "{code}.{name} is empty");
                for value in &values {
                    assert!(text.contains(value), "{code}.{name} lost {value}: {text:?}");
                }
            }
        }
    }

    /// The labels UI tests find things by: a change here changes what users
    /// and those tests see.
    #[test]
    fn english_keeps_the_labels_the_ui_tests_look_up() {
        assert_eq!(EN.add_favorite, "Add Favorite");
        assert_eq!(EN.remove_favorite, "Remove Favorite");
        assert_eq!((EN.library_subtitle_template)(12), "12 Titles Saved");
        assert_eq!(EN.next_page, "Next Page");
        assert_eq!(EN.mark_panel, "Mark");
        assert_eq!(EN.display_panel, "Display");
        assert_eq!(
            EN.welcome_title,
            "Read comics from a folder on your computer."
        );
        assert_ne!(EN.key_first_page, "");
    }

    #[test]
    fn indonesian_differs_from_english_in_the_main_navigation() {
        assert_ne!(ID.library, EN.library);
        assert_ne!(ID.history, EN.history);
        assert_ne!(ID.favorites, EN.favorites);
        assert_ne!(ID.settings, EN.settings);
        assert_ne!(ID.mark_panel, EN.mark_panel);
        assert_ne!(ID.display_panel, EN.display_panel);
    }

    // Every text of both tables.

    #[test]
    fn no_text_is_empty_in_either_language() {
        for (code, table) in tables() {
            for (name, text) in table.entries() {
                assert!(!text.trim().is_empty(), "{code}.{name} is empty");
            }
        }
    }

    /// One struct fills both tables, so this holds by construction; it is
    /// here for the day a language gets a walk of its own.
    #[test]
    fn both_tables_have_the_same_number_of_entries() {
        assert_eq!(EN.entries().len(), ID.entries().len());
        assert_eq!(EN.samples().len(), ID.samples().len());
    }

    /// A closure takes its values by position: one that named them in another
    /// order than [`Strings`] would show them swapped and still pass
    /// `every_function_text_shows_its_values`. The compiler cannot see that,
    /// so this reads the two sources.
    #[test]
    fn every_function_text_names_its_values_as_declared() {
        for (code, source) in [("en", include_str!("en.rs")), ("id", include_str!("id.rs"))] {
            for (name, values) in Strings::signatures() {
                let closure = format!("{name}: |{}|", values.join(", "));
                let found = source
                    .lines()
                    .any(|line| line.trim_start().starts_with(&closure));
                assert!(found, "{code}.rs has no `{closure}`");
            }
        }
    }

    // The languages.

    #[test]
    fn a_locale_comes_back_from_its_code() {
        assert_eq!(Locale::En.code(), "en");
        assert_eq!(Locale::Id.code(), "id");
        for locale in [Locale::En, Locale::Id] {
            assert_eq!(Locale::from_code(locale.code()), locale);
        }
    }

    #[test]
    fn toggling_switches_between_the_two_languages() {
        assert_eq!(Locale::En.toggled(), Locale::Id);
        assert_eq!(Locale::Id.toggled(), Locale::En);
    }
}
