# Daftar tugas: ComicRD Rust penuh

Rencana kerja untuk [`architecture.md`](architecture.md). Disetujui 23 Desember
2026 dan sedang dikerjakan; kotak yang dicentang sudah selesai dan terverifikasi.

## Cara membaca

- Ukuran: **S** kecil (satu aturan atau satu file), **M** sedang, **L** besar
  (banyak file atau perlu beberapa putaran tampilan). Jumlahnya 72 tugas: 30 S,
  32 M, 10 L.
- Urutan fase adalah urutan kerja di jalur utama. Tugas di jalur lain berjalan
  bersamaan (lihat "Cara mengerjakan").
- Branch ini hanya untuk app Rust. `app_flutter/` dan bridge-nya tinggal sebagai
  rujukan: tidak dibangun dan tidak diuji di sini.
- Alat bantu dijalankan dengan `cargo run -p xtask -- <tugas>`; di bawah
  disingkat `xtask <tugas>`.

Setiap tugas baru selesai bila:

1. tesnya ada dan lulus, termasuk `cargo test` biasa;
2. `xtask check` bersih (sejak T0.3);
3. tugas yang menyentuh reader atau pipa gambar lolos `xtask bench` (sejak
   T0.2);
4. dokumen yang terkait ikut diperbarui.

## Posisi sekarang (23 Desember 2026)

Selesai dan terverifikasi: 15 dari 72 tugas.

- **Fondasi:** satu workspace (T0.1), `xtask bench` (T0.2), `xtask check`
  (T0.3), aturan di `AGENTS.md` (T0.5). Workflow CI (T0.4) sudah ditulis dan
  lolos `actionlint`; hasil jalan pertamanya di GitHub belum dilihat.
- **Mesin reader** lengkap sebagai crate murni (T3.1–T3.6), 112 tes.
- **Core:** aturan "Lanjutkan" (T4.1), cache daftar halaman (T3.8), piksel per
  halaman (T3.7), dan dua perbaikan balapan pada sesi arsip RAR/7z/TAR.
- **App:** teks dua bahasa (T1.4) dan jendela yang mengingat keadaannya (T1.10).
  Selebihnya app masih prototipe: `main.rs`, `reader.rs`, `strip.rs`,
  `picker.rs`, dan `bench.rs` akan digantikan tugas-tugas di bawah.

Berikutnya, dalam urutan yang disarankan:

1. Lihat hasil CI pertama (T0.4) dan perbaiki bila merah.
2. Jalur C: identitas komik, TC.1 lalu TC.2 lalu TC.3, mengikuti
   [`notes/comic-identity.md`](notes/comic-identity.md).
3. Jalur A: Fase 1 mulai dari T1.1 (jalur kerja dan `Backend`), T1.2, T1.3,
   lalu design system (T1.5, T1.6) dan shell (T1.7).
4. Setelah T1.1: pasang mesin reader ke app (T3.9, T3.10).

Catatan kerja untuk sesi berikutnya:

- `cargo run -p xtask -- check` harus bersih sebelum sebuah tugas disebut
  selesai. Terakhir: 330 tes lulus (core 178, reader 112, app 22, xtask 18).
- `bench` butuh folder komik: `--comic <folder> --chapter <file>`, atau variabel
  `COMICRD_BENCH_COMIC` dan `COMICRD_BENCH_CHAPTER`. Jalankan saat mesin diam dan
  dingin; ulangi sekali sebelum menganggap kegagalan sebagai kemunduran.
- Daftar file prototipe di `xtask/src/layering.rs` hanya boleh menyusut.
- Belum diselidiki: saat mesin sibuk, dua frame pertama sebuah scroll bisa
  berjarak ±40 ms (T3.11).
- Harness ukur Flutter dan skrip ukur lama hanya ada di satu PC
  (`target/bench-tools`, tidak masuk git). Tidak dibutuhkan lagi kecuali untuk
  mengulang perbandingan dengan Flutter.

## Cara mengerjakan

Tugas yang tidak saling bergantung dikerjakan bersamaan oleh subagent. Supaya dua
agen tidak pernah menyunting file yang sama, pembagiannya per crate:

| Jalur | Wilayah | Tugas |
| --- | --- | --- |
| A | `comicrd_app`, `comicrd_ui`, `xtask`, dokumen | Fase 0, 1, 2, 5, 6, 7, dan tampilan di Fase 3 dan 4 |
| B | `comicrd_reader` | T3.1–T3.6 |
| C | `comicrd_core` | T3.7, T3.8, T4.1, TC.1–TC.3 |

- Di dalam satu jalur, tugas tetap berurutan. Di jalur A, bagian yang foldernya
  terpisah (misalnya `i18n/`, `prefs/`, `comicrd_ui`) boleh dibagi lagi.
- Jalur B dan C memakai folder build sendiri (`target/track-…`) supaya tidak
  saling menunggu kunci cargo. Folder build utama milik jalur A.
- Build berat app GPUI tidak digandakan: satu profil untuk menjalankan dan
  mengukur (`perf`), satu untuk tes.
- Pengukuran kinerja hanya dijalankan saat tidak ada build atau tes lain.
- Hasil subagent diperiksa dulu (tes dijalankan ulang, kodenya dibaca) sebelum
  tugasnya dicentang.
- Perbaikan untuk satu OS tidak boleh mengubah perilaku OS lain: kode khusus OS
  hanya ada di `platform/`, dan setiap perbaikan harus lolos tes dan bench di
  Linux.

## Gerbang

| Gerbang | Setelah | Pertanyaan |
| --- | --- | --- |
| G1 | T2.9 | Apakah desainnya bisa dipertahankan? |
| G2 | Fase 6 | Fitur setara, tes lulus, batas kinerja terpenuhi di Linux? |
| G3 | T7.5 | Apakah berjalan baik di Windows (dan macOS)? |
| G4 | T7.7 | Beta aman dijadikan 3.0.0? |

Uji di Windows sengaja dilakukan setelah semua kode lengkap. Sampai saat itu,
pengamannya adalah build dan tes otomatis di ketiga OS (T0.4).

## Fase 0: fondasi

- [x] **T0.1 (M) Satukan workspace dan buat rangka crate.** `comicrd_reader`,
  `comicrd_ui`, `comicrd_app`, dan `xtask` masuk `Cargo.toml` utama dengan
  `default-members` = core dan reader; bridge Flutter keluar dari workspace.
  Prototipe pindah dari
  `crates/comicrd_gpui` ke `crates/comicrd_app` (biner `comicrd`); workspace
  bersarang dan `Cargo.lock`-nya dihapus. Versi `gpui-kit` dikunci persis. Profil
  `perf` untuk mengukur. *Selesai jika:* `cargo test` tanpa argumen lulus dan
  app berjalan dari workspace baru.
- [x] **T0.2 (M) `xtask bench`.** Skrip ukur dipindah ke Rust. Skenario: 12.000
  px/detik cache hangat, 12.000 cache dingin, 25.000, dan waktu buka. Mengambil
  memori milik app (alokasi sendiri ditambah buffer GPU) dan CPU dari `/proc`,
  lalu membandingkan dengan batas di `xtask/src/bench/budgets.rs`, dan gagal bila
  app tidak berjalan di Vulkan.
  *Selesai jika:* hasilnya sejalan dengan `benchmark.md` di PC acuan dan
  perintahnya gagal saat batas dilanggar.
- [x] **T0.3 (S) `xtask check`.** Format, clippy tanpa peringatan untuk crate
  baru, tes, dan aturan lapisan: fitur tidak mengimpor fitur lain, hanya
  `services/` yang menyebut `comicrd_core`. *Selesai jika:* pelanggaran buatan
  tertangkap.
- [ ] **T0.4 (M) Job CI untuk app Rust.** Build dan tes di Linux, Windows, dan
  macOS, dengan cache cargo dan action dav1d yang ada. Tidak menghalangi rilis
  Flutter. *Selesai jika:* ketiga OS hijau.
- [x] **T0.5 (S) Aturan di `AGENTS.md`.** Bagian untuk app Rust: lapisan, jalur
  kerja, larangan IO di thread UI, kerja paralel, SIMD, API grafik, tautan ke
  `docs/gpui`.

## Fase 1: kerangka aplikasi

Butuh: T0.1.

- [ ] **T1.1 (M) Jalur kerja dan `Backend`.** `services/lanes.rs` dan
  `services/backend.rs`: jalur metadata, jalur tulis berurutan, dispatcher decode
  berbatas `W`. *Selesai jika:* tes membuktikan (a) tulisan tiba berurutan, (b)
  panggilan metadata selesai walau `W` kerja decode sedang tertahan, (c)
  pengosongan saat tutup berbatas waktu.
- [ ] **T1.2 (S) `Query<T>` dan bus event.** *Selesai jika:* tes membuktikan
  permintaan terakhir menang, nilai lama tetap ada selagi memuat, dan kegagalan
  tidak menghapus nilai lama.
- [ ] **T1.3 (M) Pengaturan bertipe (`prefs`).** Model untuk semua kunci yang
  dipakai sekarang (tema, bahasa, zoom, jarak halaman, scroll tanpa batas, mode
  potret, tampilan dan urutan pustaka, tab terpilih, urutan bab, urutan dan
  tampilan favorit, folder pustaka). *Selesai jika:* nilai yang ditulis app
  Flutter terbaca benar dan sebaliknya.
- [x] **T1.4 (M) Teks dua bahasa.** `struct Strings` dari `AppStrings` (185
  teks: 156 biasa dan 29 yang menerima nilai), `EN` dan `ID`. *Selesai jika:*
  tidak ada teks kosong dan tes dari `strings_test.dart` terwakili. Tombol
  `Ctrl+L` dipasang bersama shell (T1.7).
- [ ] **T1.5 (M) Dasar design system.** `tokens`, `palette`, `theme`,
  `typography`, `icons` di `comicrd_ui`: warna dari `forui_theme.dart`, font Plus
  Jakarta Sans, 45 ikon Lucide (cari padanan untuk `text`), tema terang dan gelap,
  `Ctrl+T`. *Selesai jika:* komponen Kit ikut berubah warna dan font di kedua
  tema.
- [ ] **T1.6 (L) Komponen.** Semua komponen `Soft*` dari `soft_ui.dart` di
  `comicrd_ui/components` dan `examples/gallery.rs`. *Selesai jika:* galeri
  menampilkan semuanya di kedua tema dan perilaku dari `soft_ui_test.dart`
  teruji.
- [ ] **T1.7 (L) Shell.** Jendela (awal 1024×680, minimum 960×640), title bar,
  sidebar yang bisa diciutkan dengan hitungan dan kartu status pustaka,
  `navigator`, lapisan dialog dan notifikasi. *Selesai jika:* berpindah antar-rute
  dan "kembali" teruji; perilaku dari `app_shell_test.dart` terwakili.
- [ ] **T1.8 (S) Utilitas platform.** Folder data (tetap folder prototipe sampai
  T7.1), buka folder dan URL, log ke file. Saat mulai, GPU dan driver yang
  terpakai dicatat, dengan peringatan bila bukan API grafik native.
- [ ] **T1.9 (S) Alat bantu tes app.** Pembuat pustaka contoh (folder, CBZ,
  gambar kecil) dan pembuka app uji dengan core asli di folder sementara.
- [x] **T1.10 (S) Keadaan jendela diingat.** Ukuran jendela dan apakah ia
  dimaksimalkan disimpan saat ditutup dan dipulihkan saat dibuka
  (`platform/window_state.rs`). Jendela yang diminimalkan kembali ke keadaan
  sebelum diminimalkan; layar penuh kembali sebagai jendela biasa. *Selesai
  jika:* maksimalkan, tutup, buka lagi memulihkan keadaan maksimal, dan ukuran
  jendela biasa tidak hilang karenanya (teruji di X11 dan Wayland).

## Fase 2: Pustaka, Riwayat, Favorit

Butuh: Fase 1.

- [ ] **T2.1 (M) `LibraryStore`.** Daftar dari core, saringan (semua, sedang
  dibaca, belum dibaca), genre, urutan, pencarian sinkron, mode kisi atau daftar,
  semuanya tersimpan di `prefs`. *Selesai jika:* tes dari `library_page_test.dart`
  yang menyangkut data terwakili.
- [ ] **T2.2 (M) Sampul (`services/covers.rs`).** Diminta saat kartu terlihat,
  di-decode di jalur senggang, LRU berbatas byte, dilepas dari GPU saat dibuang.
  *Selesai jika:* tes membuktikan batas tidak pernah terlampaui dan scroll cepat
  tidak menumpuk kerja.
- [ ] **T2.3 (L) Tampilan Pustaka.** Judul dan ringkasan, pencarian, tombol
  segarkan, rak "Lanjutkan Membaca", saringan, chip genre, menu urutan, kisi
  sampul dan mode daftar yang tervirtualisasi, bintang favorit, menu klik kanan.
- [ ] **T2.4 (S) Keadaan khusus.** Sambutan saat belum ada pustaka, kartu contoh
  struktur folder, daftar kosong, spanduk galat sumber.
- [ ] **T2.5 (M) Riwayat.** Store dan tampilan: lanjutkan atau baca lagi.
- [ ] **T2.6 (M) Favorit.** Store dan tampilan, dengan urutan dan mode tampilnya.
- [ ] **T2.7 (S) Perubahan di disk.** Pengawas pustaka ke event, tombol Segarkan,
  status scan di sidebar. *Selesai jika:* tes dari `library_watch_test.dart`
  terwakili.
- [ ] **T2.8 (S, opsional) Daftar terakhir untuk mulai cepat.** Simpan daftar
  pustaka terakhir dan tampilkan sebelum disk selesai dibaca. Dikerjakan hanya
  bila terukur lebih cepat saat HDD dingin.
- [ ] **T2.9 (S) Perbandingan desain.** Tangkapan layar Pustaka berdampingan
  dengan tangkapan layar versi Flutter yang sudah ada di `docs/screenshots`, tema
  terang dan gelap, ditambah daftar perbedaannya.
  *Selesai jika:* G1 diputuskan.

## Fase 3: mesin reader dan pipa gambar

Butuh: T0.1 dan T0.2. Tugas T3.1 sampai T3.6 hanya menyentuh `comicrd_reader`
(jalur B); T3.7 dan T3.8 hanya menyentuh `comicrd_core` (jalur C).

- [x] **T3.1 (M) Model, ukuran, kisi tile, tata letak.** Aturan lebar halaman
  dari `_ReaderPageLayout`, kisi tile dalam baris piksel perangkat, prefix sum
  dua tingkat. *Selesai jika:* tes properti membuktikan hasil pencarian sama
  dengan cara naif dan semua ukuran bulat pada skala 1; 1,25; 1,5; 2.
- [x] **T3.2 (M) Jangkar.** *Selesai jika:* setelah zoom, ubah ukuran, ganti
  skala, sisip di depan, dan pangkas, titik yang dijangkar bergeser paling banyak
  satu piksel perangkat.
- [x] **T3.3 (M) Rantai bab dan pemangkasan.** Aturan muat tetangga, bab gagal
  tidak dicoba lagi, pangkas di delapan tinggi layar. *Selesai jika:* tes dari
  `reader_strip_test.dart` terwakili, termasuk "memuat bab berikutnya dari tengah
  bab yang panjang".
- [x] **T3.4 (M) Jendela simpan dan rencana kerja.** *Selesai jika:* untuk jejak
  scroll acak, batas memori tidak pernah terlampaui, setiap halaman yang terlihat
  diminta, tidak pernah ada dua kerja untuk satu halaman sekaligus, dan halaman
  yang muat di dalam batas di-decode sekali per lintasan.
- [x] **T3.5 (M) Aturan progres.** *Selesai jika:* tes progres dari
  `reader_state_test.dart` dan `reader_page_test.dart` terwakili.
- [x] **T3.6 (S) Mesin keadaan dan skenario utuh.** *Selesai jika:* skenario
  "buka di satu bab, baca melewati dua bab, tutup" menghasilkan tepat tulisan
  yang diharapkan.
- [x] **T3.7 (M) Core: piksel per halaman.** Decode sekali, perkecil sekali,
  potong per baris, dengan tanda batal; pembesaran diserahkan ke GPU. `render_page_tile_pixels` milik prototipe
  dihapus setelah app pindah ke jalur ini. *Selesai jika:* tile yang disusun
  ulang sama persis piksel demi piksel dengan halaman yang di-resize utuh.
- [x] **T3.8 (M) Core: cache daftar halaman.** Tabel baru berkunci bab, divalidasi
  dengan waktu ubah dan ukuran file, ikut terhapus bersama babnya. *Selesai
  jika:* pembukaan kedua tidak membuka arsip; file yang berubah membatalkan
  cache; waktu ubah di bawah satu detik tidak dipercaya.
- [ ] **T3.9 (M) App: `services/tiles.rs`.** Menjalankan kerja halaman di jalur
  decode, menyimpan gambar tile, melepasnya dari GPU saat dibuang.
- [ ] **T3.10 (L) App: sesi dan tampilan reader dasar.** `session.rs`,
  `strip_list.rs`, `view.rs`: item halaman, pemisah bab, kotak tunggu, scrollbar
  per bab. Kode prototipe dipakai ulang sejauh cocok.
- [ ] **T3.11 (S) Animasi scroll di luar `render`.** Sekaligus menyelidiki frame
  terakhir yang kadang tidak tergambar setelah Page Down. *Selesai jika:* sebab
  pastinya tercatat dan 50 kali tekan berturut-turut selalu tergambar.
- [ ] **T3.12 (S) Lolos batas kinerja.** *Selesai jika:* `xtask bench` lolos dan
  `benchmark.md` mendapat baris baru.

Dua perilaku Flutter dibawa apa adanya ke mesin dan perlu diputuskan saat reader
dipasang (T3.10): bab yang dimasuki tepat di halaman yang sudah tersimpan tidak
ditulis ulang, jadi bab sebelumnya tetap menjadi baris terbaru sampai ada tulisan
berikutnya; dan pada halaman yang lebih pendek dari setengah layar, halaman yang
disimpan saat tutup adalah yang di tengah layar, sehingga membuka lagi bergeser
maju sedikit.

Percobaan berbatas waktu. Hasilnya dicatat di `docs/gpui/adr/`, dan pilihan yang
tidak lebih baik dibuang:

- [ ] **T3.S1 (S) Elemen daftar.** `v_virtual_list`, `list` + `ListState`, atau
  elemen khusus, dibandingkan dengan bench.
- [ ] **T3.S2 (S) JPEG langsung dan SIMD.** Keluaran BGRA dan decode berskala
  dari zune-jpeg, dipakai bila satu kerja halaman minimal 15% lebih cepat.
  Sekaligus memastikan jalur AVX2 benar-benar terpakai saat berjalan dan mencari
  titik panas yang belum tercakup; AVX tulisan sendiri hanya untuk titik panas
  yang terukur, selalu dengan jalur cadangan.
- [ ] **T3.S3 (S) Tekstur dinamis.** Tanpa salinan CPU dan unggah bertahap.
  Dipakai hanya bila tersedia di ketiga OS.
- [ ] **T3.S4 (S) Ketajaman dan sambungan.** Bandingkan dengan halaman yang
  di-resize utuh; periksa batas tile di layar.

## Fase 4: halaman komik

Butuh: Fase 1. T4.1 hanya menyentuh `comicrd_core` (jalur C).

- [x] **T4.1 (S) Core: aturan "Lanjutkan".** Pindahkan `resumeChapter` dari Dart
  ke core beserta sembilan tesnya.
- [ ] **T4.2 (M) `ComicStore`.** Bab, info ComicInfo, bookmark, favorit, statistik,
  urutan, bab terakhir dibuka di sesi ini.
- [ ] **T4.3 (L) Tampilan komik.** Sampul, judul, genre, kredit, ringkasan, kartu
  progres, daftar bab tervirtualisasi dengan urutan alami, baris "Lanjutkan"
  disorot dan digulir otomatis, tombol Segarkan.
- [ ] **T4.4 (M) Menandai.** Menu baris, klik kanan, mode pilih, "tandai semua
  sebelumnya", "tandai semua", bookmark bab, dan Reset Progres dengan konfirmasi.
  *Selesai jika:* tes dari `comic_marking_test.dart` terwakili.
- [ ] **T4.5 (S) Buka bab dan kembali.** Posisi daftar bab tetap saat kembali dari
  reader, dan daftar memuat ulang progresnya.

## Identitas komik (jalur C)

Rancangannya di `architecture.md` bagian 17. Hanya menyentuh `comicrd_core`;
API publiknya tetap memakai path lengkap, jadi app tidak perlu berubah.

- [ ] **TC.1 (L) Core: kunci relatif.** Semua tabel menyimpan path relatif
  terhadap folder pustaka; konversi di batas core lewat satu modul bertipe;
  migrasi sekali saat database dibuka, dengan salinan cadangan lebih dulu.
  *Selesai jika:* semua tes core tetap lulus; database yang dipakai di satu
  folder pustaka terbaca utuh setelah folder itu dipindah dan dipilih ulang;
  database 2.x termigrasi tanpa kehilangan progres, bookmark, favorit, dan
  riwayat.
- [ ] **TC.2 (M) Core: backup lintas mesin.** Backup dari satu PC dipulihkan di
  PC dengan folder pustaka dan OS berbeda (pemisah `\` dan `/`). Backup 2.x
  ikut dimigrasi saat diimpor. *Selesai jika:* tes memulihkan backup berpath
  Windows di Linux dan sebaliknya, dan semua data cocok setelah folder pustaka
  dipilih.
- [ ] **TC.3 (M) Core: folder komik yang diganti nama.** Komik baru dicocokkan
  dengan komik yang foldernya hilang lewat nama dan ukuran file bab; bila cocok
  kuat, datanya dipindahkan. *Selesai jika:* tes ganti nama memindahkan progres,
  bookmark, dan favorit; komik berbeda dengan nama bab serupa tidak tertukar.

## Fase 5: reader lengkap

Butuh: Fase 3 dan T1.6.

- [ ] **T5.1 (M) Toolbar melayang.** Judul, tutup, bab sebelum dan berikut, layar
  penuh, tombol panel.
- [ ] **T5.2 (S) Panel Tampilan.** Zoom, jarak halaman, scroll tanpa batas, mode
  potret, terhubung ke `prefs`.
- [ ] **T5.3 (S) Panel Tandai.** Bookmark halaman (ikut membookmark bab), bookmark
  bab, favorit; titik kuning bila sebagian, kuning penuh bila ketiganya.
- [ ] **T5.4 (M) Page bar.** Segmen per halaman, penanda bookmark, melebar saat
  disorot, klik untuk lompat.
- [ ] **T5.5 (S) Perilaku scrollbar.** Klik jalur menggulir satu layar; menekan
  jempol hanya memegang, tidak melompat.
- [ ] **T5.6 (S) Tombol.** `Esc`, panah, `PgUp`/`PgDn`, `0`/`Home`, `←`/`→` sebagai
  aksi GPUI dengan konteks Reader.
- [ ] **T5.7 (M) Mode tanpa scroll tanpa batas.** Satu bab per tampilan dengan
  navigasi di ujung bab.
- [ ] **T5.8 (M) Halaman khusus.** GIF dan WebP animasi, file rusak, ukuran tak
  dikenal.
- [ ] **T5.9 (S) Layar penuh.**
- [ ] **T5.10 (M) Tes alur di app.** Alur utuh dengan core asli: buka, baca lintas
  bab, tutup dengan `Esc`, periksa yang tertulis. *Selesai jika:* skenario dari
  `reader_page_test.dart` dan `reader_chrome_test.dart` terwakili.

## Fase 6: pengaturan, data, pembaruan

Butuh: Fase 1.

- [ ] **T6.1 (L) Halaman pengaturan.** Navigasi bagian, lalu bagian pustaka
  (folder, status, pemilih folder), tampilan (tema, bahasa), reader, data,
  tentang.
- [ ] **T6.2 (M) Aksi data.** Ekspor dan impor backup, Optimize, statistik
  penyimpanan, scan dan batalkan scan.
- [ ] **T6.3 (L) Pembaruan.** Pemeriksa rilis GitHub, pemasang untuk Windows
  (unduh, cocokkan SHA-256, jalankan, tutup lewat jalur biasa), dialognya.
  *Selesai jika:* 17 tes dari `update_test.dart` terwakili.
- [ ] **T6.4 (S) Jalur tutup.** Permintaan tutup mengosongkan jalur tulis dengan
  batas waktu lalu memanggil `shutdown` core.

## Fase 7: rilis dan peralihan

Butuh: G2.

- [ ] **T7.1 (S) Folder data yang sama.** Butuh TC.1. Pakai folder data app
  Flutter di tiap OS. *Selesai jika:* salinan database 2.x termigrasi dan terbuka
  dengan progres, bookmark, dan pengaturan utuh.
- [ ] **T7.2 (L) Paket.** Tarball Linux, zip portabel dan installer Inno Windows
  (`AppId` sama, file Flutter lama dihapus, `/RELAUNCH=1` tetap jalan), bundle
  macOS, ikon dan manifest.
- [ ] **T7.3 (M) Alur rilis CI.** Build dan unggah artefak dengan nama yang sama
  seperti sekarang.
- [ ] **T7.4 (S) Ukuran app.** Ukur dengan profil `release`; kurangi fitur Kit
  yang tidak dipakai.
- [ ] **T7.5 (S) Uji di Windows dan macOS.** Butuh PC Windows sungguhan. Pasang
  dari artefak CI, baca satu komik, jalankan bench. Periksa: kelancaran scroll,
  tombol jendela (bug Kit #4598), ketajaman teks dan gambar pada skala 100%,
  125%, 150%, RAM di Task Manager. Masalah yang muncul menjadi tugas baru, dan
  perbaikannya harus lolos tes dan bench di Linux. *Selesai jika:* G3 diputuskan.
- [ ] **T7.6 (M) Dokumen dan situs.** `README.md`, `docs/technical.md`,
  tangkapan layar, teks situs dua bahasa.
- [ ] **T7.7 (S) Beta.** Rilis pra-rilis dan kumpulkan masalah. *Selesai jika:* G4
  diputuskan.
- [ ] **T7.8 (S) Rilis 3.0.0.**
- [ ] **T7.9 (M) Hapus Flutter dan bridge.** `app_flutter`, `comicrd_bridge`,
  konfigurasi FRB, job CI Flutter; `AGENTS.md` ditulis ulang. Keduanya sudah di
  luar workspace sejak T0.1; yang tersisa hanya menghapus rujukannya.
- [ ] **T7.10 (L) Rapikan core.** Hapus jalur tile ter-encode dan cache byte-nya,
  lalu pindahkan isi ke struktur modul di `architecture.md`, tanpa mengubah
  perilaku.

## Daftar periksa kesetaraan fitur

| Fitur di 2.11 | Tugas |
| --- | --- |
| Satu folder pustaka, daftar instan, scan latar, perubahan disk muncul sendiri | T2.1, T2.7, T6.2 |
| Folder, ZIP/CBZ, RAR/CBR, 7Z/CB7, TAR/CBT; JPEG, PNG, WebP, GIF, BMP, AVIF | core (tetap), T5.8 |
| Rak lanjut baca, kisi dan daftar, saringan, pencarian, urutan, saringan genre | T2.1, T2.3 |
| Riwayat, favorit | T2.5, T2.6 |
| Bookmark bab dan halaman | T4.4, T5.3 |
| ComicInfo.xml di halaman komik, judul bab bernomor | T4.3 |
| Kartu progres, terakhir dibaca, daftar bab urut alami, tandai dibaca, reset | T4.2–T4.4 |
| Reader vertikal, toolbar, panel Tampilan dan Tandai, page bar, layar penuh | T5.1–T5.9 |
| Progres tersimpan otomatis, bab sebelum dan berikut, scroll tanpa batas | Fase 3, T5.7 |
| Tombol keyboard | T1.4, T1.5, T5.6 |
| Tema terang dan gelap, Inggris dan Indonesia | T1.4, T1.5 |
| Baru: jendela mengingat ukuran dan keadaan maksimalnya | T1.10 |
| Backup, Optimize, pembaruan | T6.2, T6.3 |
| Baru: pustaka boleh pindah folder, PC, atau OS tanpa kehilangan data | TC.1–TC.3 |
