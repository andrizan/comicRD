//! The Indonesian texts.
//!
//! A text that shows values is a closure over them, in the order [`Strings`]
//! declares them: `{count}` in the text is where the count goes.

use super::Strings;

/// Every text in Indonesian.
pub static ID: Strings = Strings {
    // App identity
    app_name: "ComicRD",
    // Navigation
    theme: "Tema",
    theme_system: "Sistem",
    theme_light: "Terang",
    theme_dark: "Gelap",
    locale: "Bahasa",
    settings: "Pengaturan",
    history: "Riwayat",
    library: "Pustaka",
    favorites: "Favorit",
    search: "Cari",
    refresh: "Perbarui",
    back_to_top: "Kembali ke Atas",
    empty_library: "Tidak Ada Komik",
    comic: "Komik",
    // Language names
    english: "Inggris",
    indonesian: "Indonesia",
    // Reader
    unreadable_chapter: "Chapter ini tidak bisa dibaca",
    unreadable_empty: "Tidak ada berkas di dalamnya.",
    unreadable_formats_template: |found| {
        format!("Format berkasnya tidak didukung ComicRD: {found}")
    },
    supported_formats_template: |formats| format!("Yang didukung: {formats}"),
    no_extension: "tanpa ekstensi",
    close: "Tutup",
    previous_chapter: "Chapter Sebelumnya",
    previous_page: "Halaman Sebelumnya",
    next_page: "Halaman Berikutnya",
    next_chapter: "Chapter Berikutnya",
    reader_controls: "Kontrol Reader",
    zoom: "Perbesar",
    fullscreen: "Layar Penuh",
    unlimited_scroll: "Scroll Tanpa Batas",
    force_portrait: "Mode Potret",
    // Chapter status
    read: "Dibaca",
    reading: "Sedang Dibaca",
    unread: "Belum Dibaca",
    // Sort/filter
    chapter: "Chapter",
    name: "Nama",
    folder_date: "Tanggal Folder",
    size: "Ukuran",
    // Library view modes
    all: "Semua",
    progress: "Progres",
    grid: "Kisi",
    list: "Daftar",
    // Comic actions
    add_page_bookmark: "Bookmark Halaman",
    remove_page_bookmark: "Hapus Bookmark Halaman",
    add_bookmark: "Bookmark Chapter",
    remove_bookmark: "Hapus Bookmark Chapter",
    add_favorite: "Tambah Favorit",
    remove_favorite: "Hapus Favorit",
    open_folder: "Buka Folder",
    copy_title: "Salin Judul",
    copy_path: "Salin Path",
    // Redesign labels
    menu: "Menu",
    new_badge: "Baru",
    continue_reading: "Lanjut",
    total_size: "Total Ukuran",
    library_subtitle_template: |count| format!("{count} Judul Tersimpan"),
    favorites_subtitle_template: |count| format!("{count} Judul Disimpan"),
    latest_reading: "Bacaan Terakhir",
    // Comic detail labels
    back_to_library: "Kembali ke Pustaka",
    directory_path: "Path Direktori",
    last_read: "Terakhir Dibaca",
    reading_progress: "Progres Baca",
    reading_progress_template: |percent, read, total| {
        format!("{percent}% ({read} dari {total} chapter)")
    },
    start_from_beginning: "Mulai dari Awal",
    filter_chapters: "Filter Chapter...",
    bookmark_chapters: "Bookmark",
    // Settings panel
    library_section: "Pustaka",
    library_source: "Sumber Pustaka",
    library_source_description: "Folder root yang berisi komik Anda",
    refresh_source_status: "Perbarui Status Sumber",
    reader_section: "Reader",
    default_zoom: "Zoom Default",
    default_zoom_description: "Atur level zoom default untuk halaman",
    page_gap: "Jarak Halaman",
    page_gap_description: "Jarak antar halaman",
    // Update
    check_for_updates: "Periksa Pembaruan",
    checking_for_updates: "Memeriksa...",
    app_up_to_date: "Aplikasi sudah terbaru",
    update_available: "Pembaruan tersedia",
    download_update: "Unduh",
    view_release: "Lihat Rilis",
    ignore_update: "Abaikan",
    update_check_failed: "Gagal memeriksa pembaruan",
    update_now: "Perbarui Sekarang",
    update_downloading_template: |percent| format!("Mengunduh pembaruan… {percent}%"),
    update_ready: "Pembaruan siap dipasang",
    update_ready_body_template: |version| {
        format!("ComicRD akan ditutup, memasang v{version}, lalu terbuka lagi dengan sendirinya.")
    },
    restart_and_install: "Mulai Ulang & Pasang",
    later: "Nanti",
    update_download_failed: "Gagal mengunduh pembaruan",
    // Chapter actions and comic info
    chapter_actions: "Aksi Chapter",
    mark_as_read: "Tandai Sudah Dibaca",
    mark_as_unread: "Tandai Belum Dibaca",
    mark_previous_as_read: "Tandai Sebelumnya Sudah Dibaca",
    mark_all_as_read: "Tandai Semua Sudah Dibaca",
    reset_progress: "Reset Progres",
    reset_progress_title: "Reset progres baca?",
    reset_progress_body_template: |comic| {
        format!("Semua chapter {comic} kembali belum dibaca, dan komik ini keluar dari Riwayat.")
    },
    move_to_trash: "Pindahkan ke Tempat Sampah",
    delete_comic_title: "Pindahkan komik ini ke tempat sampah?",
    delete_comic_body_template: |comic| {
        format!(
            "{comic} dipindahkan ke tempat sampah beserta semua chapternya. Progres, bookmark, dan \
             favoritnya dihapus permanen, meskipun filenya nanti dipulihkan."
        )
    },
    delete_chapter_title: "Pindahkan chapter ini ke tempat sampah?",
    delete_chapter_body_template: |chapter| {
        format!(
            "{chapter} dipindahkan ke tempat sampah. Progres dan bookmarknya dihapus permanen, \
             meskipun filenya nanti dipulihkan."
        )
    },
    delete_chapters_title: "Pindahkan chapter-chapter ini ke tempat sampah?",
    delete_chapters_body_template: |count| {
        format!(
            "{count} chapter dipindahkan ke tempat sampah. Progres dan bookmarknya dihapus \
             permanen, meskipun filenya nanti dipulihkan."
        )
    },
    delete_failed: "Tidak semuanya bisa dipindahkan ke tempat sampah",
    select_chapters: "Pilih Chapter",
    select_all: "Pilih Semua",
    selected_count_template: |count| format!("{count} dipilih"),
    writer_label: "Penulis",
    artist_label: "Ilustrator",
    show_more: "Selengkapnya",
    show_less: "Ringkas",
    // About
    about_section: "Tentang",
    about_description: "Pembaca komik desktop untuk pustaka lokal.",
    view_on_github: "Lihat di GitHub",
    // Backup and saving
    export_backup: "Ekspor Cadangan",
    export_backup_description: "Ekspor database ke file cadangan",
    import_backup: "Impor Cadangan",
    import_backup_description: "Impor file cadangan untuk memulihkan data",
    save: "Simpan",
    settings_saved: "Pengaturan Disimpan",
    backup_exported: "Cadangan Diekspor",
    backup_imported: "Cadangan Diimpor",
    // Optimize Data
    optimize_data: "Optimalkan Data",
    optimize_data_description: "Hapus data komik yang sudah tidak ada di disk dan perkecil database",
    database_size: "Ukuran Database",
    optimize_data_completed: "Optimasi Selesai",
    optimize_removed_comics: |count| format!("{count} komik dihapus"),
    optimize_removed_chapters: |count| format!("{count} chapter dihapus"),
    optimize_removed_bookmarks: |count| format!("{count} bookmark dihapus"),
    optimize_removed_favorites: |count| format!("{count} favorit dihapus"),
    optimize_removed_thumbnails: |count| format!("{count} cover dihapus"),
    optimize_freed_space: |size| format!("{size} ruang dibebaskan"),
    optimize_skipped_libraries: |count| format!("{count} jalur pustaka tidak tersedia, dilewati"),
    // Scan
    scan_library: "Pindai Pustaka",
    scan_library_description: "Pindai pustaka untuk komik baru",
    scanning: "Memindai...",
    scan_no_change: "Tidak Ada Perubahan",
    scan_progress: "Memindai",
    scan_completed: |comics, chapters| {
        format!("Pemindaian Selesai: {comics} Komik, {chapters} Chapter Ditemukan")
    },
    // Per-setting descriptions (Win 11-style cards)
    theme_description: "Pilih tema aplikasi",
    locale_description: "Pilih bahasa aplikasi",
    unlimited_scroll_description: "Sambung chapter berikutnya dan sebelumnya dalam satu scroll",
    settings_description: "Kelola pustaka, pembaca, dan preferensi aplikasi Anda.",
    // Soft redesign
    continue_reading_section: "Lanjut Membaca",
    view_history: "Lihat Riwayat",
    sort_label: "Urutkan",
    sort_ascending: "Menaik",
    sort_descending: "Menurun",
    chapters_count_template: |count| format!("{count} chapter"),
    chapters_read_template: |read, total| format!("{read} dari {total} chapter"),
    chapters_done_template: |read, total| format!("{read} dari {total} chapter selesai"),
    page_of_template: |page, total| format!("Halaman {page} dari {total}"),
    chapter_page_template: |chapter, page, total| {
        format!("{chapter} · halaman {page} dari {total}")
    },
    finished: "Selesai",
    read_again: "Baca Lagi",
    local_library: "Pustaka Lokal",
    connected: "Terhubung",
    not_configured: "Belum Diatur",
    unavailable: "Tidak Tersedia",
    pick_comic_folder: "Pilih Folder Komik",
    change_folder: "Ganti Folder",
    works_offline: "Bekerja Sepenuhnya Offline",
    welcome_title: "Baca komik dari folder di komputermu.",
    welcome_body: "ComicRD membaca langsung dari folder dan arsip di perangkatmu, tanpa akun dan tanpa internet. Pilih satu folder induk, sisanya dipindai otomatis.",
    have_backup_import: "Sudah punya cadangan? Impor cadangan",
    supported: "Didukung",
    image_folder: "Folder Gambar",
    folder_structure_title: "Contoh Struktur Folder",
    folder_structure_note: "Satu folder atau arsip di dalam folder pustaka adalah satu judul. Subfolder atau arsip di dalamnya adalah chapter. Folder bisa diganti kapan saja di Pengaturan.",
    library_folder_tag: "folder pustaka",
    one_title_tag: "1 judul",
    chapter_tag: "chapter",
    mark_panel: "Tandai",
    display_panel: "Tampilan",
    page_bookmarked_template: |page| format!("Halaman {page} sudah ditandai"),
    page_not_bookmarked_template: |page| format!("Halaman {page} belum ditandai"),
    chapter_bookmarked_template: |chapter| format!("{chapter} sudah ditandai"),
    chapter_not_bookmarked_template: |chapter| format!("{chapter} belum ditandai"),
    in_favorites_template: |comic| format!("{comic} ada di favorit"),
    not_in_favorites_template: |comic| format!("{comic} belum di favorit"),
    force_portrait_description: "Samakan lebar semua halaman",
    key_exit: "keluar",
    key_scroll: "scroll",
    key_switch_chapter: "ganti chapter",
    key_zoom: "zoom",
    key_gap: "jarak halaman",
    appearance_section: "Tampilan",
    data_section: "Data & Cadangan",
    update_about_section: "Pembaruan & Tentang",
    export_action: "Ekspor",
    import_action: "Impor",
    optimize_action: "Optimalkan",
    cancel: "Batalkan",
    scan_progress_template: |processed, total| format!("Memindai · {processed} dari {total}"),
    titles_count_template: |count| format!("{count} judul"),
    pages_count_template: |count| format!("{count} halaman"),
    more_actions: "Aksi Lainnya",
    key_first_page: "halaman pertama",
    style: "Gaya",
    style_description: "Bentuk komponen dan reader",
    style_soft: "Lembut",
    style_graphite: "Grafit",
    chapter_list: "Daftar Chapter",
    auto_scroll: "Scroll Otomatis",
    auto_scroll_speed: "Kecepatan Scroll Otomatis",
    pause_auto_scroll: "Jeda Scroll Otomatis",
    slower: "Lebih Lambat",
    faster: "Lebih Cepat",
    pixels_per_second: "px/dtk",
    dim_pages: "Redupkan Halaman",
    zoom_in: "Perbesar",
    zoom_out: "Perkecil",
    keyboard_shortcuts: "Pintasan Keyboard",
    key_space: "Spasi",
    shortcut_scroll: "Scroll",
    shortcut_screen: "Satu layar",
    shortcut_chapter: "Ganti chapter",
    shortcut_ends: "Awal dan akhir chapter",
    shortcut_controls: "Tampilkan atau sembunyikan kontrol",
    shortcut_help: "Pintasan ini",
    shortcut_back: "Kembali",
};
