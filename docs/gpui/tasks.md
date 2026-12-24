# Daftar tugas: ComicRD Rust penuh

Rencana kerja untuk [`architecture.md`](architecture.md). Disetujui 23 Desember
2026 dan sedang dikerjakan; kotak yang dicentang sudah selesai dan terverifikasi.

## Cara membaca

- Ukuran: **S** kecil (satu aturan atau satu file), **M** sedang, **L** besar
  (banyak file atau perlu beberapa putaran tampilan). Jumlahnya 72 tugas: 30 S,
  32 M, 10 L.
- Urutan fase adalah urutan kerja di jalur utama. Tugas di jalur lain berjalan
  bersamaan (lihat "Cara mengerjakan").
- Branch ini hanya berisi app Rust; app Flutter tinggal di branch `flutter`.
- Alat bantu dijalankan dengan `cargo run -p xtask -- <tugas>`; di bawah
  disingkat `xtask <tugas>`.

Setiap tugas baru selesai bila:

1. tesnya ada dan lulus, termasuk `cargo test` biasa;
2. `xtask check` bersih (sejak T0.3);
3. tugas yang menyentuh reader atau pipa gambar lolos `xtask bench` (sejak
   T0.2);
4. dokumen yang terkait ikut diperbarui.

## Posisi sekarang (24 Desember 2026)

Selesai dan terverifikasi: 69 dari 73 tugas. Semua layar dan fitur 2.11 sudah
ada di app Rust, berjalan di atas core asli.

- **Tes:** `xtask check` bersih, juga di PC Windows; di CI, tes Linux, Windows,
  dan macOS lulus.
- **Kinerja:** semua batas `xtask bench` lolos dengan app lengkap, di Linux dan di
  Windows, dengan kode terbaru (`benchmark.md`).
- **Identitas komik:** migrasinya dicoba pada salinan sebuah database sungguhan
  dengan puluhan ribu bab: tidak ada yang hilang atau tergabung, di bawah satu
  detik.
- **Paket:** `xtask package` membuat paket untuk OS tempat ia dijalankan; job
  `package` di CI mengunggahnya sebagai artefak untuk dicoba, tanpa menerbitkan
  apa pun.

Yang tersisa sebelum 3.0.0:

- Masa uji beta (T7.7, gerbang G4). Beta belum dicoba di Linux, dan app belum
  dicoba di macOS sungguhan; di sana baru tesnya yang lulus di CI.

Catatan kerja untuk sesi berikutnya:

- `cargo run -p xtask -- check` harus bersih sebelum sebuah tugas disebut
  selesai.
- `bench` butuh folder komik: `--comic <folder> --chapter <file>`, atau variabel
  `COMICRD_BENCH_COMIC` dan `COMICRD_BENCH_CHAPTER`. Jalankan saat mesin diam dan
  dingin, dengan charger tercolok; ulangi sekali sebelum menganggap kegagalan
  sebagai kemunduran.
- Notifikasi rilis baru hanya muncul bila ada rilis yang lebih baru dari app.
  Untuk mencobanya di Windows: `ComicRD.exe --as-version 2.0.0`.
- Versi `-dev` memakai folder data sendiri (`comicrd-gpui-prototype`): membuka
  database 2.x memigrasikannya, dan 2.x tidak bisa membacanya lagi. Begitu versinya
  diganti untuk rilis (termasuk beta), app memakai folder data 2.x.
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
| C | `comicrd_core` | T3.7, T3.8, T4.1, TC.1–TC.4 |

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
| G1 | T2.9 | Apakah desainnya bisa dipertahankan? **Ya** (24 Desember 2026). |
| G2 | Fase 6 | Fitur setara, tes lulus, batas kinerja terpenuhi di Linux? |
| G3 | T7.5 | Apakah berjalan baik di Windows (dan macOS)? **Ya** (24 Desember 2026); macOS baru lewat tes di CI. |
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
- [x] **T0.4 (M) Job CI untuk app Rust.** Build dan tes di Linux, Windows, dan
  macOS, dengan cache cargo dan action dav1d yang ada. Tidak menghalangi rilis
  Flutter. *Selesai jika:* ketiga OS hijau. Tes ketiganya lulus pada `681ee22`.
- [x] **T0.5 (S) Aturan di `AGENTS.md`.** Bagian untuk app Rust: lapisan, jalur
  kerja, larangan IO di thread UI, kerja paralel, SIMD, API grafik, tautan ke
  `docs/gpui`.

## Fase 1: kerangka aplikasi

Butuh: T0.1.

- [x] **T1.1 (M) Jalur kerja dan `Backend`.** `services/lanes.rs` dan
  `services/backend.rs`: jalur metadata, jalur tulis berurutan, dispatcher decode
  berbatas `W`. *Selesai jika:* tes membuktikan (a) tulisan tiba berurutan, (b)
  panggilan metadata selesai walau `W` kerja decode sedang tertahan, (c)
  pengosongan saat tutup berbatas waktu.
- [x] **T1.2 (S) `Query<T>` dan bus event.** *Selesai jika:* tes membuktikan
  permintaan terakhir menang, nilai lama tetap ada selagi memuat, dan kegagalan
  tidak menghapus nilai lama.
- [x] **T1.3 (M) Pengaturan bertipe (`prefs`).** Model untuk semua kunci yang
  dipakai sekarang (tema, bahasa, zoom, jarak halaman, scroll tanpa batas, mode
  potret, tampilan dan urutan pustaka, tab terpilih, urutan bab, urutan dan
  tampilan favorit, folder pustaka). *Selesai jika:* nilai yang ditulis app
  Flutter terbaca benar dan sebaliknya.
- [x] **T1.4 (M) Teks dua bahasa.** `struct Strings` dari `AppStrings` (185
  teks: 156 biasa dan 29 yang menerima nilai), `EN` dan `ID`. *Selesai jika:*
  tidak ada teks kosong dan tes dari `strings_test.dart` terwakili. Tombol
  `Ctrl+L` dipasang bersama shell (T1.7).
- [x] **T1.5 (M) Dasar design system.** `tokens`, `palette`, `theme`,
  `typography`, `icons` di `comicrd_ui`: warna dari `forui_theme.dart`, font Plus
  Jakarta Sans, 45 ikon Lucide (cari padanan untuk `text`), tema terang dan gelap,
  `Ctrl+T`. *Selesai jika:* komponen Kit ikut berubah warna dan font di kedua
  tema.
- [x] **T1.6 (L) Komponen.** Semua komponen `Soft*` dari `soft_ui.dart` di
  `comicrd_ui/components` dan `examples/gallery.rs`. *Selesai jika:* galeri
  menampilkan semuanya di kedua tema dan perilaku dari `soft_ui_test.dart`
  teruji.
- [x] **T1.7 (L) Shell.** Jendela (awal 1024×680, minimum 960×640), title bar,
  sidebar yang bisa diciutkan dengan hitungan dan kartu status pustaka,
  `navigator`, lapisan dialog dan notifikasi. *Selesai jika:* berpindah antar-rute
  dan "kembali" teruji; perilaku dari `app_shell_test.dart` terwakili.
- [x] **T1.8 (S) Utilitas platform.** Folder data (tetap folder prototipe sampai
  T7.1), buka folder dan URL, log ke file. Saat mulai, GPU dan driver yang
  terpakai dicatat, dengan peringatan bila bukan API grafik native.
- [x] **T1.9 (S) Alat bantu tes app.** Pembuat pustaka contoh (folder, CBZ,
  gambar kecil) dan pembuka app uji dengan core asli di folder sementara.
- [x] **T1.10 (S) Keadaan jendela diingat.** Ukuran jendela dan apakah ia
  dimaksimalkan disimpan saat ditutup dan dipulihkan saat dibuka
  (`platform/window_state.rs`). Jendela yang diminimalkan kembali ke keadaan
  sebelum diminimalkan; layar penuh kembali sebagai jendela biasa. *Selesai
  jika:* maksimalkan, tutup, buka lagi memulihkan keadaan maksimal, dan ukuran
  jendela biasa tidak hilang karenanya (teruji di X11 dan Wayland).

## Fase 2: Pustaka, Riwayat, Favorit

Butuh: Fase 1.

- [x] **T2.1 (M) `LibraryStore`.** Daftar dari core, saringan (semua, sedang
  dibaca, belum dibaca), genre, urutan, pencarian sinkron, mode kisi atau daftar,
  semuanya tersimpan di `prefs`. *Selesai jika:* tes dari `library_page_test.dart`
  yang menyangkut data terwakili.
- [x] **T2.2 (M) Sampul (`services/covers.rs`).** Diminta saat kartu terlihat,
  di-decode di jalur senggang, LRU berbatas byte, dilepas dari GPU saat dibuang.
  *Selesai jika:* tes membuktikan batas tidak pernah terlampaui dan scroll cepat
  tidak menumpuk kerja.
- [x] **T2.3 (L) Tampilan Pustaka.** Judul dan ringkasan, pencarian, tombol
  segarkan, rak "Lanjutkan Membaca", saringan, chip genre, menu urutan, kisi
  sampul dan mode daftar yang tervirtualisasi, bintang favorit, menu klik kanan.
- [x] **T2.4 (S) Keadaan khusus.** Sambutan saat belum ada pustaka, kartu contoh
  struktur folder, daftar kosong, spanduk galat sumber.
- [x] **T2.5 (M) Riwayat.** Store dan tampilan: lanjutkan atau baca lagi.
- [x] **T2.6 (M) Favorit.** Store dan tampilan, dengan urutan dan mode tampilnya.
- [x] **T2.7 (S) Perubahan di disk.** Pengawas pustaka ke event, tombol Segarkan,
  status scan di sidebar. *Selesai jika:* tes dari `library_watch_test.dart`
  terwakili.
- [x] **T2.8 (S, opsional) Daftar terakhir untuk mulai cepat.** Simpan daftar
  pustaka terakhir dan tampilkan sebelum disk selesai dibaca. Dikerjakan hanya
  bila terukur lebih cepat saat HDD dingin. Terukur 24 Desember 2026: membaca
  daftar pustaka dari HDD dingin 2,2 detik, dari cache 8 ms. Hasil: daftar
  terakhir disimpan di `library-list.json` di folder data dan siap dalam ±45 ms
  tanpa menyentuh disk pustaka, lengkap dengan progres terbaru. Sekalian
  dibetulkan: database tidak lagi terkunci selama disk pustaka dibaca.
- [x] **T2.9 (S) Perbandingan desain.** Tangkapan layar Pustaka berdampingan
  dengan tangkapan layar versi Flutter yang sudah ada di `docs/screenshots`, tema
  terang dan gelap, ditambah daftar perbedaannya
  ([`notes/design-comparison.md`](notes/design-comparison.md)).
  *Selesai jika:* G1 diputuskan. Disetujui 24 Desember 2026.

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
  potong per baris, dengan tanda batal; pembesaran diserahkan ke GPU. *Selesai jika:* tile yang disusun
  ulang sama persis piksel demi piksel dengan halaman yang di-resize utuh.
- [x] **T3.8 (M) Core: cache daftar halaman.** Tabel baru berkunci bab, divalidasi
  dengan waktu ubah dan ukuran file, ikut terhapus bersama babnya. *Selesai
  jika:* pembukaan kedua tidak membuka arsip; file yang berubah membatalkan
  cache; waktu ubah di bawah satu detik tidak dipercaya.
- [x] **T3.9 (M) App: `services/tiles.rs`.** Menjalankan kerja halaman di jalur
  decode, menyimpan gambar tile, melepasnya dari GPU saat dibuang.
- [x] **T3.10 (L) App: sesi dan tampilan reader dasar.** `session.rs`,
  `strip_list.rs`, `view.rs`: item halaman, pemisah bab, kotak tunggu, scrollbar
  per bab. Kode prototipe dipakai ulang sejauh cocok.
- [x] **T3.11 (S) Animasi scroll di luar `render`.** Sekaligus menyelidiki frame
  terakhir yang kadang tidak tergambar setelah Page Down. *Selesai jika:* sebab
  pastinya tercatat dan 50 kali tekan berturut-turut selalu tergambar.
- [x] **T3.12 (S) Lolos batas kinerja.** *Selesai jika:* `xtask bench` lolos dan
  `benchmark.md` mendapat baris baru. Pengukuran pertama menemukan pengawas
  folder pustaka yang menahan jendela saat app dibuka; sudah dipindahkan ke
  latar.

Dua perilaku Flutter dibawa apa adanya ke mesin dan dibiarkan begitu: bab yang
dimasuki tepat di halaman yang sudah tersimpan tidak langsung ditulis ulang
(menutup reader atau app selalu menulisnya, jadi "Lanjutkan" tetap benar); dan
pada halaman yang lebih pendek dari setengah layar, halaman yang disimpan saat
tutup adalah yang di tengah layar, sehingga membuka lagi bergeser maju sedikit.

Percobaan berbatas waktu. Hasilnya dicatat di `docs/gpui/adr/`, dan pilihan yang
tidak lebih baik dibuang:

- [ ] **T3.S1 (S) Elemen daftar.** `v_virtual_list`, `list` + `ListState`, atau
  elemen khusus, dibandingkan dengan bench.
- [x] **T3.S2 (S) JPEG langsung dan SIMD.** Keluaran BGRA dan decode berskala
  dari zune-jpeg, dipakai bila satu kerja halaman minimal 15% lebih cepat.
  Hasil: halaman yang tampil di ukuran aslinya 25–27% lebih cepat dan pikselnya
  sama, jadi dipakai; halaman yang diperkecil hampir tidak berubah, jadi tetap
  lewat jalur umum. Decode berskala ditolak: warnanya meleset sampai 30 dari 255
  tingkat. AVX2 terpakai di kedua pustaka. Satu titik panas yang tersisa
  (mengubah RGB menjadi BGRA) hanya naik 10–13% dengan AVX2, jadi tidak ada AVX
  tulisan sendiri.
- [x] **T3.S3 (S) Tekstur dinamis.** Tanpa salinan CPU dan unggah bertahap.
  Dipakai hanya bila tersedia di ketiga OS. Dari kode sumbernya (belum diukur):
  GPUI Fast 0.1.24 punya backend Vulkan, Direct3D 11, dan Metal. Harganya: tanpa
  salinan CPU, gambar hilang saat GPU di-reset (di Windows wajar terjadi) dan
  halamannya harus di-decode ulang, dan tekstur harus dilepas sendiri.
  Dikerjakan hanya bila RAM di Windows melewati batas (T7.5). Hasil: 150–155 MB
  dari 250 MB, jadi tidak dikerjakan.
- [x] **T3.S4 (S) Ketajaman dan sambungan.** Bandingkan dengan halaman yang
  di-resize utuh; periksa batas tile di layar. Hasil: halaman 1600x7000 berpola
  halus yang tampil selebar 1000 piksel berbeda paling banyak 2 dari 255 tingkat
  per warna dari hasil resize utuh ImageMagick, dan paling banyak 1 di batas
  tile.

## Fase 4: halaman komik

Butuh: Fase 1. T4.1 hanya menyentuh `comicrd_core` (jalur C).

- [x] **T4.1 (S) Core: aturan "Lanjutkan".** Pindahkan `resumeChapter` dari Dart
  ke core beserta sembilan tesnya.
- [x] **T4.2 (M) `ComicStore`.** Bab, info ComicInfo, bookmark, favorit, statistik,
  urutan, bab terakhir dibuka di sesi ini.
- [x] **T4.3 (L) Tampilan komik.** Sampul, judul, genre, kredit, ringkasan, kartu
  progres, daftar bab tervirtualisasi dengan urutan alami, baris "Lanjutkan"
  disorot dan digulir otomatis, tombol Segarkan.
- [x] **T4.4 (M) Menandai.** Menu baris, klik kanan, mode pilih, "tandai semua
  sebelumnya", "tandai semua", bookmark bab, dan Reset Progres dengan konfirmasi.
  *Selesai jika:* tes dari `comic_marking_test.dart` terwakili.
- [x] **T4.5 (S) Buka bab dan kembali.** Posisi daftar bab tetap saat kembali dari
  reader, dan daftar memuat ulang progresnya.

## Identitas komik (jalur C)

Rancangannya di `architecture.md` bagian 17. Hanya menyentuh `comicrd_core`;
API publiknya tetap memakai path lengkap, jadi app tidak perlu berubah.

- [x] **TC.1 (L) Core: kunci relatif.** Semua tabel menyimpan path relatif
  terhadap folder pustaka; konversi di batas core lewat satu modul bertipe;
  migrasi sekali saat database dibuka, dengan salinan cadangan lebih dulu.
  *Selesai jika:* semua tes core tetap lulus; database yang dipakai di satu
  folder pustaka terbaca utuh setelah folder itu dipindah dan dipilih ulang;
  database 2.x termigrasi tanpa kehilangan progres, bookmark, favorit, dan
  riwayat.
- [x] **TC.2 (M) Core: backup lintas mesin.** Backup dari satu PC dipulihkan di
  PC dengan folder pustaka dan OS berbeda (pemisah `\` dan `/`). Backup 2.x
  ikut dimigrasi saat diimpor. *Selesai jika:* tes memulihkan backup berpath
  Windows di Linux dan sebaliknya, dan semua data cocok setelah folder pustaka
  dipilih.
- [x] **TC.3 (M) Core: folder komik yang diganti nama.** Komik baru dicocokkan
  dengan komik yang foldernya hilang lewat nama dan ukuran file bab; bila cocok
  kuat, datanya dipindahkan. *Selesai jika:* tes ganti nama memindahkan progres,
  bookmark, dan favorit; komik berbeda dengan nama bab serupa tidak tertukar.
- [x] **TC.4 (S) Core: pengawas pustaka tidak menahan jalur tulis.** Di Linux,
  menyalakan pengawas berarti menelusuri semua folder komik. Saat app dibuka itu
  sudah berjalan di latar, tetapi mengganti folder pustaka atau mengimpor backup
  masih menunggunya di jalur tulis: daftar baru muncul terlambat, dan progres
  yang disimpan saat itu ikut antre. *Selesai jika:* `set_setting` dan impor
  kembali sebelum penelusuran selesai, dan tes pengawas tetap lulus.

  Hasil (24 Desember 2026): pengawas baru dinyalakan di thread sendiri. Isi folder
  dicatat sebelum dan dibandingkan sesudahnya, jadi komik yang datang atau hilang
  di sela itu tetap dilaporkan, dan pengawas yang terlambat menyala tidak
  menggantikan yang lebih baru.

## Fase 5: reader lengkap

Butuh: Fase 3 dan T1.6.

- [x] **T5.1 (M) Toolbar melayang.** Judul, tutup, bab sebelum dan berikut, layar
  penuh, tombol panel.
- [x] **T5.2 (S) Panel Tampilan.** Zoom, jarak halaman, scroll tanpa batas, mode
  potret, terhubung ke `prefs`.
- [x] **T5.3 (S) Panel Tandai.** Bookmark halaman (ikut membookmark bab), bookmark
  bab, favorit; titik kuning bila sebagian, kuning penuh bila ketiganya.
- [x] **T5.4 (M) Page bar.** Segmen per halaman, penanda bookmark, melebar saat
  disorot, klik untuk lompat.
- [x] **T5.5 (S) Perilaku scrollbar.** Klik jalur menggulir satu layar; menekan
  jempol hanya memegang, tidak melompat.
- [x] **T5.6 (S) Tombol.** `Esc`, panah, `PgUp`/`PgDn`, `0`/`Home`, `←`/`→` sebagai
  aksi GPUI dengan konteks Reader.
- [x] **T5.7 (M) Mode tanpa scroll tanpa batas.** Satu bab per tampilan dengan
  navigasi di ujung bab.
- [x] **T5.8 (M) Halaman khusus.** GIF bergerak (paling banyak 64 MB per halaman;
  yang lebih panjang menampilkan lebih sedikit gambar dengan kecepatan sama),
  file rusak, ukuran tak dikenal. WebP animasi menampilkan gambar pertamanya,
  sama seperti 2.11: tandanya baru terlihat setelah file dibuka.
- [x] **T5.9 (S) Layar penuh.**
- [x] **T5.10 (M) Tes alur di app.** Alur utuh dengan core asli: buka, baca lintas
  bab, tutup dengan `Esc`, periksa yang tertulis. *Selesai jika:* skenario dari
  `reader_page_test.dart` dan `reader_chrome_test.dart` terwakili.

## Fase 6: pengaturan, data, pembaruan

Butuh: Fase 1.

- [x] **T6.1 (L) Halaman pengaturan.** Navigasi bagian, lalu bagian pustaka
  (folder, status, pemilih folder), tampilan (tema, bahasa), reader, data,
  tentang.
- [x] **T6.2 (M) Aksi data.** Ekspor dan impor backup, Optimize, statistik
  penyimpanan, scan dan batalkan scan.
- [x] **T6.3 (L) Pembaruan.** Pemeriksa rilis GitHub, pemasang untuk Windows
  (unduh, cocokkan SHA-256, jalankan, tutup lewat jalur biasa), dialognya.
  *Selesai jika:* 17 tes dari `update_test.dart` terwakili.
- [x] **T6.4 (S) Jalur tutup.** Permintaan tutup mengosongkan jalur tulis dengan
  batas waktu lalu memanggil `shutdown` core.

## Fase 7: rilis dan peralihan

Butuh: G2.

- [x] **T7.1 (S) Folder data yang sama.** Butuh TC.1. Pakai folder data app
  Flutter di tiap OS. *Selesai jika:* salinan database 2.x termigrasi dan terbuka
  dengan progres, bookmark, dan pengaturan utuh.

  Hasil (24 Desember 2026): versi rilis memakai folder 2.x, versi `-dev` tetap
  memakai foldernya sendiri. Dicoba pada salinan database 2.x sungguhan (13 komik,
  311 chapter, 67 progres): tidak ada baris yang hilang dan semua pengaturan
  terbaca. Database itu tidak berisi bookmark; bookmark hanya diuji lewat
  `library_keys`. Di macOS tidak ada data yang diambil, karena 2.x berjalan di
  sandbox yang tidak bisa membuka pustaka di luarnya.
- [x] **T7.2 (L) Paket.** Tarball Linux, zip portabel dan installer Inno Windows
  (`AppId` sama, file 2.x dihapus, `/RELAUNCH=1` tetap jalan), bundle macOS
  (hanya Apple Silicon), ikon dan manifest.

  Hasil (24 Desember 2026): installer diuji di Windows dengan identitas uji.
  Pembaruan dari installer 2.x menghapus 35 file lamanya, file milik pengguna
  tetap, dan hanya ada satu entri uninstall; `/RELAUNCH=1` membuka app lagi;
  uninstall bersih. Skripnya sekarang menolak Inno Setup di bawah 7.1.1, dan CI
  mengunduh versi itu dari rilis resminya (hash diperiksa). Belum dicoba: installer
  dengan `AppId` asli di atas 2.x yang terpasang, dan bundle macOS di Mac.
- [x] **T7.3 (M) Alur rilis CI.** Build dan unggah artefak dengan nama yang sama
  seperti sekarang. Terbukti pada `v3.0.0-beta.1`: terbit sebagai pra-rilis, tidak
  masuk AUR, dan rilis terbaru tetap 2.11.2.
- [x] **T7.4 (S) Ukuran app.** Ukur dengan profil `release`; kurangi fitur Kit
  yang tidak dipakai.

  Hasil: program Windows 43,1 MiB; 53 MB yang dulu berasal dari LTO tipis. Zip
  Windows 16,5 MB (2.11.2: 19,4), installer 12,9 MB (15,7), tarball Linux 21,7 MB
  (16,3, jadi lebih besar). Fitur Kit sudah minimum; sisanya dibawa `gpui-fast`
  sendiri. Angkanya ada di `docs/technical.md`.
- [x] **T7.5 (S) Uji di Windows dan macOS.** Butuh PC Windows sungguhan. Pasang
  dari artefak CI, baca satu komik, jalankan bench. Periksa: kelancaran scroll,
  tombol jendela (bug Kit #4598), ketajaman teks dan gambar pada skala 100%,
  125%, 150%, RAM di Task Manager. Masalah yang muncul menjadi tugas baru, dan
  perbaikannya harus lolos tes dan bench di Linux. *Selesai jika:* G3 diputuskan.

  Hasil di Windows sejauh ini (24 Desember 2026, dari build lokal, bukan artefak
  CI): semua batas bench lolos, scroll halus 165 fps di layar 165 Hz, ±60 MB di
  Task Manager, teks dan gambar tajam pada skala 125%. Bug Kit #4598 tidak
  berlaku, karena bilah judulnya milik Windows: letak tombolnya sama dengan
  jendela Windows biasa. Yang ditemukan dan sudah diperbaiki, keduanya bukan
  khusus Windows:
  - Sampul webtoon pecah. Halaman pertama 720x5360 dikecilkan sampai muat di
    kotak sampul, sehingga lebarnya tinggal 40 px. Sekarang halaman yang terlalu
    tinggi dipotong dari atas setinggi sampul, dan yang terlalu lebar diambil
    tengahnya.
  - Pengaturan menghitung judul dari database, jadi komik yang belum pernah
    dibuka tidak terhitung. Sekarang dari isi folder.

  Skala 100%, 125%, dan 150% juga digambar di memori untuk pustaka, halaman komik,
  dan reader di kedua gaya: ukuran, garis, dan teksnya benar.

  Layar penuh dan notifikasi rilis baru juga sudah dicoba. Keduanya diperbaiki:
  `F11` tadinya hanya berlaku di reader, dan notifikasinya tidak punya tombol
  untuk mengunduh atau mengabaikan.

  Bench di Linux dengan kode terbaru juga lolos. Belum diperiksa: macOS sungguhan.
  G3 diputuskan 24 Desember 2026: ya.
- [ ] **T7.6 (M) Dokumen dan situs.** `README.md`, `docs/technical.md`,
  tangkapan layar, teks situs dua bahasa. Semua isi teknis dan hasil benchmark
  yang perlu bertahan pindah ke `docs/technical.md`, lalu `docs/gpui` dihapus.

  Selesai: README ditulis ulang, `docs/technical.md` berisi arsitektur dan hasil
  benchmark app Rust, tangkapan layar diambil dari app Rust
  (`cargo test -p comicrd_app pictures -- --ignored`), teks situs disesuaikan, dan
  kode tidak lagi merujuk `docs/gpui`. Sisanya: catatan "belum dirilis" di README
  dihapus dan `docs/gpui` dihapus saat 3.0.0 dirilis (T7.8).
- [ ] **T7.7 (S) Beta.** Rilis pra-rilis dan kumpulkan masalah. *Selesai jika:* G4
  diputuskan. `v3.0.0-beta.1` terbit 24 Desember 2026. Di Windows dipasang dengan
  installer di atas 2.x: berkas Flutter terhapus, favorit dan pengaturan lama
  terbawa, dan 66 dari 67 posisi baca juga. Dua bug ditemukan dan diperbaiki
  di `v3.0.0-beta.2`: posisi baca gambar lepas yang pindah ke
  chapter lain, dan jendela maksimal yang lupa keadaannya bila ditutup saat
  layar penuh, diminimalkan, atau Windows dimatikan. Belum dicoba di Linux.
- [ ] **T7.8 (S) Rilis 3.0.0.**
- [x] **T7.9 (M) Lepas dari Flutter.** `app_flutter`, `comicrd_bridge`,
  konfigurasi FRB, skrip dan langkah CI-nya dihapus dari branch ini; `AGENTS.md`
  ditulis ulang. Dikerjakan sebelum rilis atas permintaan; `master` tidak
  disentuh. Yang tersisa dari 2.x hanya yang dibutuhkan penggunanya: migrasi
  database, impor backup, dan daftar file lama yang dihapus installer.
- [x] **T7.10 (L) Rapikan core.** Jalur tile ter-encode dan cache byte-nya dihapus,
  begitu juga penyalinan database dari versi Tauri. Isinya pindah ke struktur
  modul di `architecture.md`, edisi 2024, dan ikut `xtask check` penuh (fmt,
  clippy, tes) seperti crate lain. Perilakunya tidak berubah.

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
