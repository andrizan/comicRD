# Arsitektur ComicRD: Rust penuh dengan GPUI Kit dan GPUI Fast

Status: **disetujui** 23 Desember 2026 dan sedang dikerjakan. Urutan kerja dan
kemajuannya ada di [`tasks.md`](tasks.md), hasil ukur prototipe di
[`benchmark.md`](benchmark.md).

Dokumen ini menjawab empat hal: bentuk arsitekturnya, struktur filenya,
algoritma yang dipakai, dan cara menjaganya tetap mudah dirawat.

## 1. Tujuan dan batasan

- Satu bahasa dan satu proses: UI dengan GPUI Kit 1.1 di atas mesin GPUI Fast
  0.1.24, langsung memanggil `comicrd_core`. Tidak ada bridge dan tidak ada kode
  hasil generate.
- Fitur setara dengan versi 2.11 dan desainnya dipertahankan.
- Data pengguna ikut pindah: folder data dan kunci pengaturan sama. Database
  dimigrasi otomatis satu kali karena cara mengenali komik berubah (bagian 17),
  dengan salinan cadangan sebelum migrasi.
- Windows, Linux, dan macOS.
- Bukan tujuan: fitur baru di luar yang disebut di dokumen ini, mobile, web.

Kinerja tidak boleh lebih buruk dari prototipe. Batasnya diukur dengan
`--bench` pada PC acuan (spesifikasinya di `benchmark.md`):

| Ukuran | Batas | Terukur |
| --- | --- | --- |
| Buka sampai gambar pertama, cache hangat | ≤ 0,35 detik | 0,26–0,28 detik |
| Scroll 12.000 px/detik: jeda antar-frame di atas 33 ms | ≤ 2 per 12 detik | 0 |
| Scroll 12.000 px/detik: jeda di atas 50 ms | 0 | 0 |
| Scroll 12.000 px/detik: layar kosong rata-rata | ≤ 0,5% | 0,12% |
| Scroll 25.000 px/detik: layar kosong rata-rata | ≤ 1% | 0,23–0,47% |
| Memori milik app saat scroll (alokasi sendiri + buffer GPU) | ≤ 250 MB | ±190 MB |
| CPU saat scroll 12.000 px/detik | ≤ 50% satu core | 41–47% |

Memori dihitung dari alokasi app sendiri ditambah buffer GPU-nya. Laporan pertama
memakai angka lain (PSS, ±366 MB) yang ikut menghitung pustaka driver grafik;
angka itu ternyata berubah mengikuti program lain yang memakai pustaka yang sama,
jadi tidak cocok sebagai batas. Termasuk pustaka itu, app sekarang memakai ±390
MB. Batas-batas ini diperiksa `xtask bench`, yang harus dijalankan saat mesin
diam dan sudah dingin: tepat setelah build panjang, biner yang sama kehilangan
beberapa frame dan memakai CPU beberapa persen lebih banyak.

## 2. Keputusan utama

| No | Keputusan | Alasan singkat |
| --- | --- | --- |
| D1 | Empat crate berlapis ditambah `xtask`; arah dependensi satu arah | Batas lapisan dijaga compiler, bukan kesepakatan |
| D2 | Di dalam app, kode dikelompokkan per fitur; fitur tidak saling mengimpor | Satu fitur bisa diubah tanpa membaca fitur lain |
| D3 | State: store + `Query` + bus event; view tidak pernah memanggil core | Satu pola untuk semua halaman, aturan muat ulang ada di satu tabel |
| D4 | Reader memakai "inti fungsional, kulit imperatif": semua aturannya di crate murni | Aturan reader paling banyak dan paling mahal kalau salah; di kode murni semuanya bisa diuji tanpa jendela |
| D5 | Satuan daftar = halaman, satuan tekstur = tile, satuan kerja = halaman | Satu decode per halaman dan tidak ada sambungan antar-tile |
| D6 | Geometri dalam piksel perangkat bulat; posisi baca disimpan sebagai jangkar | Tidak ada galat pembulatan; satu mekanisme untuk zoom, ubah ukuran, sisip, dan pangkas |
| D7 | Tiga jalur kerja terpisah: metadata, tulis, decode | Menghilangkan kelas bug "antre di belakang decode" |
| D8 | Kebijakan memori dihitung dalam byte dan tinggi layar, bukan jumlah tile | Batasnya tetap sama pada zoom dan ukuran layar apa pun |
| D9 | Tes memakai core asli dengan pustaka contoh di folder sementara | Tidak ada API palsu yang harus dijaga tetap sama dengan aslinya |
| D10 | Teks dua bahasa sebagai struct bertipe | Teks yang belum diterjemahkan menjadi galat kompilasi |
| D11 | Satu workspace Cargo sejak awal, `default-members` menjaga perintah lama | Satu `Cargo.lock`, satu kali "update deps", tidak ada pemindahan folder di akhir |
| D12 | Branch ini hanya untuk app Rust: Flutter tidak dibangun dan tidak diuji di sini, dan core bebas berubah | `master` tetap merilis app Flutter dan tidak tersentuh, jadi menjaga keduanya di sini hanya memperlambat |
| D13 | Komik dikenali lewat path relatif terhadap folder pustaka, bukan path lengkap | Pustaka boleh pindah drive, PC, atau OS; backup tetap berguna |
| D14 | Rust terbaru: edisi 2024 untuk crate baru, versi minimum = stabil terbaru, API usang ditolak | Tidak menumpuk cara lama; lint `deprecated = "deny"` menjaganya |
| D15 | Grafik lewat API native: Vulkan di Linux, Direct3D 11 di Windows, Metal di macOS; tanpa OpenGL | Jalur yang dipakai dan diuji GPUI Fast di tiap OS |

D8 dan D11 mengubah aturan yang berlaku sebelumnya; keduanya sudah disetujui
(bagian 16).

## 3. Lapisan

```text
┌────────────────────────────────────────────────────────────────┐
│ comicrd_app (biner)   shell · features · services · platform   │
└───────┬───────────────────┬───────────────────┬────────────────┘
        │                   │                   │
┌───────▼───────┐   ┌───────▼────────┐   ┌──────▼─────────────────┐
│ comicrd_ui    │   │ comicrd_reader │   │ comicrd_core           │
│ tema, token,  │   │ mesin reader   │   │ data, arsip, gambar    │
│ komponen      │   │ murni          │   │ (tanpa UI)             │
└───────┬───────┘   └────────────────┘   └────────────────────────┘
        │
    gpui-kit  (GPUI Kit + GPUI Fast)
```

| Crate | Isi | Boleh bergantung pada | Tidak boleh |
| --- | --- | --- | --- |
| `comicrd_core` | Pustaka, bab, progres, bookmark, riwayat, pengaturan, backup, arsip, decode gambar | crate data dan gambar | GPUI, crate lain di sini |
| `comicrd_reader` | Tata letak strip, jangkar, jendela simpan, rencana kerja, aturan progres | `std` saja | GPUI, IO, `comicrd_core` |
| `comicrd_ui` | Token desain, tema, font, ikon, komponen | `gpui-kit` | `comicrd_core`, state app |
| `comicrd_app` | Jendela, navigasi, fitur, layanan, platform | ketiganya | — |
| `xtask` | Bench, pemeriksaan, paket | `std`, crate CLI kecil | crate app |

`comicrd_reader` sengaja tidak bergantung pada apa pun. App yang memetakan
`PageInfo` milik core ke `PageMeta` milik mesin. Akibatnya tes mesin terkompilasi
dalam hitungan detik dan tidak bisa diam-diam menyentuh disk atau jendela.

## 4. Struktur file

### Akar repo

```text
comicRD/
├── Cargo.toml               # workspace: anggota, dependensi & lint bersama, profil
├── crates/
│   ├── comicrd_core/
│   ├── comicrd_reader/
│   ├── comicrd_ui/
│   └── comicrd_app/
├── xtask/                   # cargo run -p xtask -- bench | check
├── packaging/
│   ├── windows/             # comicrd-setup.iss, ikon, manifest
│   ├── linux/               # .desktop, ikon, skrip tarball
│   └── macos/               # Info.plist, ikon
├── docs/
│   ├── gpui/                # architecture.md, tasks.md, benchmark.md, adr/
│   └── technical.md
└── site/
```

`app_flutter/`, `crates/comicrd_bridge/`, dan `flutter_rust_bridge.yaml` masih ada
sebagai rujukan sampai semua fitur setara, lalu dihapus. Ketiganya di luar
workspace.

### `comicrd_reader`: mesin reader murni

```text
crates/comicrd_reader/
├── src/
│   ├── lib.rs        # API publik: Engine, Input, Command
│   ├── model.rs      # PageMeta, ChapterMeta, ViewSpec, PageKey, TileKey
│   ├── sizing.rs     # lebar tampil halaman: potret, lanskap, spread, batas zoom
│   ├── tiles.rs      # kisi tile per halaman dalam baris piksel perangkat
│   ├── layout.rs     # tata letak bab dan strip, pencarian posisi
│   ├── anchor.rs     # jangkar: tangkap dan pulihkan posisi baca
│   ├── strip.rs      # rantai bab: sambung, sisip di depan, pangkas, muat tetangga
│   ├── window.rs     # jendela simpan: tile mana yang dipertahankan
│   ├── schedule.rs   # rencana kerja halaman: prioritas, tanpa duplikat, batal
│   ├── progress.rs   # bab dan halaman aktif, apa yang ditulis dan kapan
│   └── engine.rs     # mesin keadaan: Input -> Vec<Command>
└── tests/
    ├── properties.rs # invarian tata letak, jangkar, jendela
    └── scenarios.rs  # alur utuh: buka, baca lintas bab, tutup
```

### `comicrd_ui`: design system

```text
crates/comicrd_ui/
├── assets/           # Plus Jakarta Sans, ikon di luar bawaan Kit
├── examples/
│   └── gallery.rs    # semua komponen, tema terang dan gelap
├── tests/
│   └── components.rs # perilaku komponen: klik, tombol, seret, menu
└── src/
    ├── lib.rs        # init, follow_system
    ├── assets.rs     # font dan ikon yang ikut di dalam binary
    ├── tokens.rs     # jarak, radius, ukuran
    ├── palette.rs    # warna terang, gelap, dan reader
    ├── theme.rs      # memasang tema ke Kit
    ├── typography.rs # gaya teks
    ├── shadow.rs     # bayangan, dari satuan CSS ke satuan GPUI
    ├── icons.rs      # nama ikon yang dipakai app
    ├── motion.rs     # durasi dan kurva hover/tekan
    └── components/   # satu file per komponen
```

### `comicrd_app`: aplikasi

```text
crates/comicrd_app/src/
├── main.rs              # argumen -> bootstrap
├── bootstrap.rs         # urutan mulai: folder data, core, prefs, tema, keymap, jendela
├── cli.rs
├── nav.rs               # Route, tumpukan riwayat, kembali
├── page.rs              # yang sama di semua halaman: kolom isi, scroll, tombol
├── format.rs            # tanggal, ukuran, angka
├── shell/               # mod, view, sidebar
├── features/
│   ├── library/         # model, store, view, cards, history, welcome;
│   │                    # juga halaman Riwayat dan Favorit
│   ├── comic/           # model, store, view, header, chapter_row
│   ├── reader/          # session, view, strip, scrollbar, top_bar, panels,
│   │                    # marks, page_bar
│   └── settings/        # store, view, sections, rows; juga tampilan pembaruan
├── services/
│   ├── mod.rs           # Services: pegangan global ke semua layanan
│   ├── backend.rs       # satu-satunya pintu ke ComicRdCore
│   ├── lanes.rs         # jalur metadata, tulis, decode
│   ├── events.rs        # AppEvent dan bus-nya
│   ├── query.rs         # Query<T>: data lama tetap tampil selagi memuat ulang
│   ├── session.rs       # bab yang terakhir dibuka di sesi ini
│   ├── tiles.rs         # menjalankan kerja halaman
│   ├── animation.rs     # halaman GIF
│   ├── covers.rs        # sampul: sesuai yang terlihat, LRU berbatas byte
│   ├── watch.rs         # pengawas pustaka dan scan -> event
│   └── update/          # rilis baru: periksa, unduh, pasang, kabari
├── prefs/               # pengaturan bertipe, kunci sama dengan app Flutter
├── i18n/                # mod, en, id
├── platform/            # graphics, install, log, memory, notify, open, paths,
│                        # window_state
├── bench/               # --bench
└── tests/               # app di atas core asli dan pustaka kecil di disk
```

Riwayat dan Favorit berbagi store dengan Pustaka karena ketiganya memakai
pencarian, kartu, dan data yang sama. Pembaruan adalah layanan, bukan fitur:
ia berjalan sejak app dibuka, dan halaman pengaturan hanya menampilkannya. Tes
ada di dalam `src` karena app adalah binary; tes di luar `src` tidak bisa
memakai modulnya.

Pola tiap folder fitur sama: `store.rs` memegang state dan niat, `view.rs`
merender, sisanya potongan tampilan. Siapa pun yang sudah membaca satu fitur tahu
letak hal yang sama di fitur lain.

### `comicrd_core`: arah setelah peralihan

Sekarang core berisi file-file datar, tiga di antaranya di atas 1.400 baris.
Isinya dipindah ke bentuk ini tanpa mengubah perilaku (T7.10); karena core tidak
lagi terikat pada Flutter (D12), bagian yang sedang disentuh boleh dirapikan
lebih awal:

```text
crates/comicrd_core/src/
├── lib.rs           # hanya fasad ComicRdCore
├── model.rs         # tipe data publik
├── db/              # schema, migrations
├── library/         # listing, scan, source, watch
├── comic/           # chapters, info (ComicInfo.xml), resume, marking
├── reading/         # progress, history, bookmarks, favorites
├── archive/         # zip, rar, sevenz, tar, session, natural_sort
├── imaging/         # probe, decode, resize, page, thumbnail
├── maintenance/     # backup, optimize
└── settings.rs
```

## 5. Alur data dan state

```text
 input ──► View ──(niat)──► Store ──(async)──► Backend ──► ComicRdCore
            ▲                 │  ▲                │
            └──── notify ─────┘  └── AppEvent ◄───┘
                                 (pengawas pustaka, hasil tulis)
```

- **View** merender dari store dan mengirim niat. Tidak ada IO, tidak ada tipe
  `ComicRdCore`.
- **Store** adalah `Entity<T>` milik satu fitur. Ia memegang state, memanggil
  `Backend`, lalu `cx.notify()`.
- **Backend** adalah satu-satunya pintu ke core dan memilih jalur kerja yang
  benar (bagian 6).
- **Bus event** memberi tahu store lain bahwa datanya basi.

`Query<T>` dipakai semua store untuk data asinkron:

```rust
pub struct Query<T> {
    value: Option<T>,           // tetap tampil selagi memuat ulang
    error: Option<String>,      // hilang saat pemuatan berikutnya berhasil
    running: Option<Task<()>>,  // diganti = permintaan lama batal
}
```

Aturan "cache mana yang harus dibuang" yang sekarang tersebar menjadi satu tabel:

| Event | Sumber | Yang memuat ulang |
| --- | --- | --- |
| `LibraryChanged { listing, comics }` | pengawas, scan, ganti folder, impor backup, optimize | `LibraryStore` bila `listing`; `ComicStore` komik terkait |
| `ProgressChanged { comic }` | reader, tandai dibaca, reset progres | `LibraryStore`, `ComicStore` komik itu |
| `MarksChanged { comic }` | bookmark, favorit | `LibraryStore`, `ComicStore` |
| `PrefsChanged(key)` | pengaturan | tema, bahasa, reader |
| `ScanChanged` | scan | sidebar, halaman pengaturan |

Navigasi tidak memakai router pihak ketiga:

```rust
pub enum Route {
    Library(Tab),               // Pustaka | Riwayat | Favorit
    Comic { path: Arc<str> },
    Reader { chapter_id: i64 }, // di luar shell, tanpa sidebar
    Settings,
}
```

Umur state:

| State | Hidup selama |
| --- | --- |
| `Prefs`, `LibraryStore`, `Updates` | aplikasi |
| `ComicStore` | tiga komik terakhir, supaya "kembali" langsung tampil |
| `ReaderSession` | rute reader terbuka |
| View | hanya saat dirender; tab yang tidak aktif tidak punya view |

## 6. Thread dan jalur kerja

| Jalur | Isi | Batas |
| --- | --- | --- |
| UI | render, input, state | tidak pernah IO, tidak pernah menunggu core |
| Metadata | daftar pustaka, bab, halaman; konteks bab | executor latar, prioritas tinggi |
| Tulis | progres, bookmark, pengaturan | satu antrean berurutan; dikosongkan saat jendela ditutup |
| Decode | kerja halaman | paling banyak `W = clamp(core − 2, 1, 4)` sekaligus, dibagikan oleh dispatcher sendiri |
| Senggang | pemanasan daftar halaman bab berikutnya, sampul | `spawn_when_idle` atau prioritas rendah |

Pemisahan ini menutup dua bug yang pernah terjadi di versi Flutter, yang
keduanya berasal dari satu kolam thread bersama:

- Daftar halaman bab berikutnya antre di belakang decode, sehingga scroll cepat
  tertahan di ujung strip.
- Menyimpan progres dan menutup reader menunggu decode yang masih antre.

Karena antrean decode sekarang berupa "daftar yang diinginkan" di sisi app dan
hanya `W` kerja yang berjalan, pintu `set_reader_chapters` tidak diperlukan lagi.
Menutup reader berarti mengosongkan daftar itu dan menyalakan tanda batal.

## 7. Reader

### 7.1 Tiga satuan

| Satuan | Apa | Kenapa |
| --- | --- | --- |
| Item daftar | satu halaman, atau satu pemisah bab | jumlah item tidak berubah saat zoom; progres memang per halaman |
| Tile | potongan halaman setinggi paling banyak 1.024 baris piksel perangkat | tekstur kecil, pelepasan memori halus, biaya unggah per frame terbatas |
| Kerja | satu halaman: baca, decode, resize, potong | decode cukup sekali untuk semua tile halaman itu |

Versi Flutter memakai satu item per tile karena keterbatasan di sana. Di sini
tile ditempel di dalam item halaman pada baris bulat, jadi tidak ada celah.

### 7.2 Mesin keadaan

`comicrd_reader` tidak menjalankan apa pun. Ia menerima kejadian dan
mengembalikan perintah; `ReaderSession` di app yang menjalankannya. Bentuknya
(rinciannya di dokumentasi crate itu):

```rust
let mut engine = Engine::new(unlimited);
let commands = engine.handle(input);   // satu-satunya pintu masuk
let job = engine.next_job();           // ditarik saat ada worker kosong
```

| `Input` | Artinya |
| --- | --- |
| `Opened`, `ChapterLoaded`, `ChapterFailed` | bab pembuka dan bab tetangga yang diminta |
| `Viewport`, `Unlimited` | ukuran jendela, skala layar, zoom, jarak halaman, mode scroll |
| `Scrolled`, `Tick` | posisi daftar saat ini; waktu berlalu tanpa scroll |
| `PageReady`, `PageFailed` | hasil sebuah kerja halaman |
| `Jump`, `Close` | lompat ke halaman atau bab; tutup |

| `Command` | Yang dilakukan app |
| --- | --- |
| `Relayout { version, top, shift }` | baca ulang tinggi item dan pindahkan daftar ke `top` pada frame yang sama; `shift` ditambahkan ke animasi scroll yang sedang jalan |
| `ScrollTo { top }` | pindahkan daftar, hentikan animasi |
| `LoadChapter`, `OpenChapter` | muat bab tetangga; buka bab yang belum ada di strip |
| `SaveProgress { write, when }` | tulis progres, segera atau digabung |
| `ChapterEntered` | catat bab ini sebagai "terakhir dibuka" |
| `Keep`, `Discard`, `Drop`, `Cancel` | tile mana yang ditampilkan, dibuang, atau kerjanya dibatalkan |

Semua aturan yang sekarang tertulis di `AGENTS.md` untuk reader (bab aktif, kapan
bab ditandai selesai, apa yang ditulis saat tutup, kapan tetangga dimuat) menjadi
tes masukan-keluaran di crate ini: 112 tes, termasuk simulasi berjam.

### 7.3 Geometri

- Semua ukuran vertikal dihitung dalam **piksel perangkat bulat**. Konversi ke
  satuan GPUI hanya terjadi di `strip.rs`.
- Tata letak dua tingkat: tiap bab menyimpan prefix sum halamannya sendiri, strip
  menyimpan posisi awal tiap bab. Mencari halaman di sebuah posisi adalah dua
  binary search. Menyisipkan atau membuang satu bab hanya menggeser daftar bab.
- Bila halaman lebih besar dari ukurannya di layar, gambar tile dibuat sama
  persis dengan kotaknya, jadi hanya di-resample sekali, di CPU, dengan filter
  bermutu. Bila lebih kecil, piksel aslinya dikirim apa adanya dan GPU yang
  memperbesar, seperti di app Flutter sekarang.

### 7.4 Jangkar

Posisi baca disimpan sebagai `Anchor { chapter, page, fraction }` ditambah jarak
dari tepi atas layar. Setiap kali tata letak berubah (zoom, ubah ukuran jendela,
pindah monitor, bab disisipkan di depan, bab dipangkas), posisi dipulihkan dari
jangkar pada frame yang sama. Prototipe menangani tiap kasus itu dengan kode
terpisah; di sini satu mekanisme.

### 7.5 Rantai bab dan pemangkasan

- Aturan muat tetangga tetap: dalam tiga tinggi layar dari ujung strip, atau saat
  tengah layar melewati tengah bab terakhir. Bab yang gagal dimuat tidak dicoba
  lagi.
- Baru: bab yang seluruhnya lebih dari delapan tinggi layar dari layar dibuang
  dari strip, dan posisinya digeser lewat jangkar. Bila pengguna kembali, bab itu
  dirantai lagi dari cache daftar halaman.

Pemangkasan diperlukan karena GPUI menyimpan posisi sebagai `f32`. Secara
hitungan, di atas ±4 juta piksel ketelitiannya tinggal setengah piksel, dan satu
komik 354 bab pada zoom 0,7 panjangnya ±19 juta piksel. Ini hasil analisis, belum
pernah diamati, dan pemangkasan mencegahnya sejak awal.

### 7.6 Pipa gambar

```text
kerja halaman:
  byte halaman (entri arsip atau file)
    -> decode sekali
    -> perkecil sekali ke ukuran layar persis (CatmullRom, SIMD); tidak diperbesar
    -> potong per 1.024 baris layar -> tile BGRA
    -> kirim ke UI -> tampil
```

- Tanda batal diperiksa di antara tiap langkah.
- Sisa potongan di bawah 256 baris digabung ke tile sebelumnya.
- Halaman animasi (GIF, WebP) memakai jalur gambar bawaan GPUI supaya tetap
  bergerak.
- Halaman berukuran tak dikenal memakai kotak 900×1300 seperti sekarang dan
  gambarnya dipaskan ke dalam kotak itu, sehingga tata letak tidak bergeser.
- Bila halaman tidak diperkecil, tile-nya dipotong di baris gambar asli yang
  sebanding, jadi tingginya bisa berbeda satu baris. Tiap tile digambar ke
  kotaknya sendiri di layar, bukan dengan satu skala bersama.

Prototipe masih bekerja per tile: halaman 800×3000 (dua tile) bisa di-decode dua
kali bila kedua tile masuk jendela pada waktu berbeda. Kerja per halaman
menghapus pengulangan itu.

### 7.7 Jendela simpan dan urutan kerja

- Jendela simpan dihitung dari tinggi layar dan kecepatan scroll (bagian 9).
- Dispatcher memilih kerja berikutnya **saat ada worker kosong**, bukan saat
  permintaan dibuat: halaman yang terlihat dulu, lalu yang terdekat searah
  scroll, lalu yang di belakang. Halaman yang sudah keluar jendela dibuang dari
  daftar sebelum sempat dikerjakan.
- Tidak pernah ada dua kerja untuk satu halaman sekaligus, dan tidak ada kerja
  untuk tile yang sudah dipegang. Halaman yang muat di dalam batas di-decode
  sekali per lintasan (di simulasi: tepat 1,00 decode per halaman sampai 12.000
  px/detik). Halaman yang lebih tinggi dari batas butuh 2–3 decode, karena
  bagian yang sudah lewat harus dilepas sebelum sisanya dimuat.

### 7.8 Progres

Aturannya tidak berubah, hanya pindah tempat ke `progress.rs`:

- Bab aktif adalah bab di tengah layar.
- Berpindah ke bab berikutnya langsung menulis bab sebelumnya sebagai selesai dan
  bab baru, tanpa jeda.
- Di dalam satu bab, tulisan digabung: yang terakhir menang. Mesin menandai
  tiap tulisan `Now` atau `Coalesced`; jalur tulis menyimpan yang `Coalesced`
  setelah jeda tenang (di Flutter 450 ms) dan langsung menulis yang `Now`.
- Saat tutup, hanya bab aktif yang ditulis, tepat sekali. Navigasi tidak
  menunggu tulisan itu selesai.

### 7.9 Daftar yang menampilkan strip

Hanya `features/reader/strip.rs` yang tahu elemen daftar mana yang dipakai.
Ada tiga kandidat:

| Kandidat | Kelebihan | Kekurangan |
| --- | --- | --- |
| `v_virtual_list` dari Kit (dipakai prototipe) | tinggi item diberikan persis; sudah terukur 60 fps | posisi berupa offset `f32`; overdraw hanya ke bawah |
| `list` + `ListState` dari GPUI | posisi sudah berupa (item, offset); sisip di depan lewat `splice`; overdraw dua arah | tinggi item diukur, bukan diberikan; perilaku di ujung konten perlu diuji |
| Elemen khusus | kendali penuh, kerja per frame paling sedikit | penanganan roda, sentuh, dan klik ditulis sendiri |

Mulai dari yang sudah terbukti. Spike di `tasks.md` (T3.S1) membandingkan
ketiganya dengan bench dan hasilnya dicatat sebagai ADR.

### 7.10 Animasi scroll

Posisi scroll tidak pernah diubah di dalam `render`. Animasi tombol (Page Down
dan sejenisnya) maju lewat callback frame, lalu meminta gambar ulang. Di
prototipe posisi diubah di dalam `render`, dan itu dugaan penyebab frame terakhir
kadang tidak tergambar.

## 8. Algoritma yang dipilih

"Paling optimal" di sini berarti pilihan berbiaya terendah yang saya ketahui
untuk masalah itu. Yang belum terbukti ditandai dan punya tugas ukur sendiri;
bila hasil ukurnya tidak lebih baik, pilihan itu dibuang.

| No | Masalah | Pilihan | Biaya | Status |
| --- | --- | --- | --- | --- |
| 1 | Mencari halaman yang terlihat | prefix sum dua tingkat + binary search | O(log bab + log halaman) per frame | terbukti di prototipe (satu tingkat) |
| 2 | Posisi tetap saat sisip, pangkas, zoom | jangkar (bab, halaman, pecahan) | O(log n) per perubahan | terbukti sebagian, disatukan |
| 3 | Scroll tanpa batas di koordinat `f32` | jendela geser atas bab + geser titik asal | O(jumlah bab) per pangkas | baru; dari analisis |
| 4 | Decode halaman tinggi | satu kerja per halaman, hasilnya semua tile | 1 decode per halaman | baru; prototipe bisa 2 kali |
| 5 | Menyesuaikan ukuran gambar | diperkecil sekali di CPU ke ukuran layar persis (SIMD); pembesaran diserahkan ke GPU | 1 lintasan | terukur: memperbesar di CPU menambah ±65% waktu per halaman |
| 6 | Sambungan antar-tile | resize dulu, baru potong di baris bulat | 1 salinan memori per tile | baru; perlu diperiksa di layar |
| 7 | Urutan kerja saat scroll cepat | terdekat searah scroll, dipilih saat worker kosong | O(k), k ≤ ±12 | baru |
| 8 | Seberapa jauh memuat di depan | `max(1,5 layar, kecepatan × 0,2 detik)`, dibatasi byte | — | baru; perlu diukur |
| 9 | Daftar halaman sebuah bab | cache di DB, divalidasi dengan waktu ubah dan ukuran; dipanaskan saat senggang | arsip: 1 `stat` + 1 baca DB; folder: 1 `stat` per halaman | sudah ada di core (T3.8) |
| 10 | Decode JPEG | halaman yang tampil di ukuran aslinya: zune-jpeg langsung sebagai BGRA ke dalam tile; selebihnya lewat pustaka `image` | 1 lintasan, tanpa salinan RGB | terukur: 25–27% lebih cepat, piksel sama (T3.S2) |
| 11 | Biaya unggah tekstur per frame | tile ≤ 1.024 baris; overdraw daftar mengunggah sebelum terlihat | — | perlu diukur |
| 12 | Salinan gambar ganda (CPU + GPU) | tekstur dinamis GPUI Fast, tanpa salinan CPU | setengah memori tile | ada di ketiga OS; ditunda, lihat T3.S3 |
| 13 | Pencarian pustaka | judul huruf kecil dihitung sekali, saring sinkron tiap ketikan | O(total byte judul), ±50 KB | baru |
| 14 | Kisi sampul | baris seragam tervirtualisasi; sampul diminta saat terlihat, LRU berbatas byte | O(yang terlihat) | pola bawaan GPUI |
| 15 | Menyimpan progres | digabung di jalur tulis, dikosongkan saat tutup | 1 tulis kecil | terbukti sebagian |
| 16 | Perubahan di disk | pengawas di core -> event -> muat ulang, data lama tetap tampil | — | sudah ada di core |
| 17 | Mulai cepat | jendela dulu, data menyusul; opsional: simpan daftar terakhir | — | opsional |
| 18 | SIMD (AVX2, SSE4.1, NEON) | dipilih saat berjalan oleh pustaka decode dan resize; tidak ada AVX wajib saat kompilasi | — | terukur aktif: tanpa SIMD decode 1,6 kali dan resize 3 kali lebih lama |

Catatan untuk nomor 9: sekarang `get_chapter_pages` membuka arsip dan membaca
kepala tiap gambar setiap kali bab dibuka. Di HDD itu puluhan seek. Perubahan ini
ada di core, jadi app Flutter juga ikut mendapat manfaatnya.

Catatan untuk nomor 18: zune-jpeg (decode JPEG) dan fast_image_resize (resize)
memeriksa kemampuan CPU saat berjalan dan memakai AVX2 bila ada. App tidak
dikompilasi dengan AVX wajib, karena itu akan membuatnya gagal jalan di CPU
lama. AVX tulisan sendiri hanya dibuat untuk titik panas yang terukur dan belum
tercakup pustaka, selalu dengan jalur cadangan (T3.S2).

## 9. Kebijakan memori

Aturan sekarang: simpan tile saat ini ±2 tile. Ukuran satu tile bergantung pada
zoom dan layar, jadi batas itu bisa berarti 15 MB atau lebih dari 100 MB.

Kebijakan baru, dengan satuan "layar" = piksel satu tinggi layar pada lebar
halaman:

| Keadaan | Yang disimpan |
| --- | --- |
| Diam atau membaca pelan | yang terlihat + 1,5 layar di tiap sisi |
| Scroll | di depan `max(1,5 layar, kecepatan × 0,2 detik)`, di belakang 1 layar |
| Batas keras | total paling banyak 8 layar |

Pada pengaturan uji (jendela 1280×720, zoom 0,7, skala 125%) satu layar ±3 MB:

| | Prototipe | Kebijakan baru |
| --- | --- | --- |
| Diam, halaman pendek (sampai ±1,5 layar) | sampai ±55 MB piksel | ±12 MB |
| Diam, halaman tinggi (±4 layar, seperti komik uji) | sampai ±55 MB | sampai ±23 MB |
| Scroll cepat | sampai ±55 MB | sampai ±24 MB |

Halaman tinggi memakai lebih banyak saat diam karena sisa halaman ke arah baca
ikut disimpan; itulah yang membuatnya cukup di-decode sekali.

GPUI menyimpan satu salinan di CPU dan satu di GPU, jadi angka nyatanya dua kali
itu untuk kedua kolom. Batas 8 layar setara dengan yang dipakai prototipe
sekarang, jadi kebijakan baru tidak pernah memakai lebih banyak. Halaman yang
tingginya melebihi batas ditangani per potongan jendela dan diukur tersendiri.

Sumber halaman (arsip yang sedang terbuka) tetap LRU kecil, dua sampai tiga bab.

## 10. Design system

- Warna, radius, jarak, dan ukuran teks disalin dari `forui_theme.dart` ke
  `palette.rs` dan `tokens.rs`, lalu dipasang ke tema Kit supaya komponen Kit ikut
  berubah. Kode fitur hanya memakai token, tidak ada kode warna atau angka ajaib.
- Font Plus Jakarta Sans ditanam di biner.
- Ikon: app memakai 45 ikon Lucide. 44 ada di set bawaan Kit dengan nama yang
  sama, satu (`text`) perlu padanan.
- Komponen `Soft*` dari `soft_ui.dart` ditulis ulang sebagai komponen tanpa state
  di `comicrd_ui`. Yang sudah ada di Kit (dialog, menu, tooltip, input, slider,
  switch, sidebar, title bar, notifikasi) dipakai dan diberi gaya.
- `examples/gallery.rs` menampilkan semua komponen di kedua tema. Itu tempat
  memeriksa tampilan tanpa menjalankan app.
- Teks: `struct Strings` dengan satu field per teks, diisi `EN` dan `ID`. Kit
  tidak punya bahasa Indonesia untuk teks bawaannya, jadi semua label diberikan
  dari app.

## 11. Pengujian

| Lapisan | Alat | Menguji |
| --- | --- | --- |
| Core | tes Rust yang ada (143 lulus) + yang baru | data, arsip, gambar, aturan resume |
| Mesin reader | tes unit, properti, dan skenario; tanpa GPUI | tata letak, jangkar, jendela, progres, alur utuh |
| Komponen | `#[gpui_kit::test]` | `comicrd_ui` |
| App | `#[gpui_kit::test]` + `TestWindowExt` (cari, klik, ketik, scroll per id elemen) dengan core asli di folder sementara | alur pengguna per fitur |
| Kinerja | `xtask bench` terhadap batas di bagian 1 | regresi kecepatan dan memori |

190 tes Flutter dipetakan perilakunya, bukan disalin satu per satu:

| Tes Flutter | Jumlah | Tujuan |
| --- | --- | --- |
| reader_page, reader_state, reader_strip, reader_tiles | 57 | mesin reader, alur reader di app |
| reader_chrome | 8 | app: reader |
| resume_chapter | 9 | core |
| comic_page_ui, comic_marking, comic_info, comic_page, comic_bookmark | 27 | app: comic |
| library_page, library_source_actions, library_watch | 18 | app: library |
| settings_page | 12 | app: settings |
| update | 17 | app: update |
| soft_ui, back_to_top_button, comic_thumbnail (2 file) | 20 | `comicrd_ui` |
| app_shell, widget, strings | 18 | app: shell, i18n |
| screenshots | 4 | alat tangkapan layar |

Aturan yang dibawa dari `AGENTS.md`: tes progres reader harus menjalankan alur
utuh (buka, baca lintas bab, tutup) dan memeriksa apa yang benar-benar tertulis.

## 12. Build, paket, dan CI

- Profil: `dev` (dependensi dioptimalkan, seperti sekarang), `perf` untuk
  menjalankan dan mengukur selama pengembangan (tanpa LTO supaya build ulang
  cepat), `release` untuk rilis (LTO penuh, satu codegen unit, strip).
- Kode khusus OS hanya ada di `platform/`. Perbaikan untuk satu OS tidak boleh
  mengubah perilaku OS lain dan harus lolos tes serta bench di Linux.
- Rust: crate baru memakai edisi 2024, versi minimum workspace mengikuti rilis
  stabil terbaru (sekarang 1.100), dan API usang ditolak oleh lint.
- Jendela mengingat ukurannya dan apakah ia dimaksimalkan
  (`platform/window_state.rs`). Di Linux GPUI membuka jendela biasa walau
  diminta maksimal, jadi app memaksimalkannya setelah frame pertama; dan di
  Wayland dengan skala pecahan ukuran layar dilaporkan terlalu kecil, jadi
  ukuran layar tidak dipakai untuk mengecilkan jendela.
- CI di branch ini hanya untuk app Rust: `rust-app.yml` memeriksa dan memaketkan
  di tiga OS lewat `rust-app-system.yml`. Alur rilis Flutter sudah dihapus di
  sini, supaya satu tag tidak merilis dua app; di `master` ia tetap ada.
- Rilis dipicu tag. Versinya ditulis di `crates/comicrd_app/Cargo.toml`; tag yang
  tidak sama dengan versi itu ditolak sebelum ada yang dibangun. Tag dengan
  akhiran (`v3.0.0-beta.1`) menjadi pra-rilis dan tidak masuk AUR. Rilis tidak
  menunggu macOS; bundelnya menyusul.
- Paket tetap sama dari sisi pengguna: tarball Linux, zip portabel dan installer
  Inno untuk Windows, bundle macOS. `AppId` installer dan pengenal aplikasi
  (`com.andrizan.comicrd`) dipertahankan supaya installer baru menimpa yang lama.
- Windows tetap butuh dav1d untuk AVIF; action yang ada dipakai ulang.
- Pembaruan dalam app: aturannya tetap. Hanya installer Windows yang memperbarui
  diri, SHA-256 wajib cocok, app ditutup lewat jalur tutup biasa.

## 13. Aturan lama: ke mana perginya

| Aturan di `AGENTS.md` | Nasibnya |
| --- | --- |
| Listing dari filesystem dangkal; DB hanya untuk progres | tetap, di core |
| Daftar kejadian yang membuang cache listing | tetap di core; sisi app menjadi tabel event (bagian 5) |
| ComicInfo.xml, judul bab bernomor | tetap, di core |
| Aturan "Lanjutkan" (`resumeChapter`) | pindah dari Dart ke core, satu fungsi |
| Tandai dibaca tidak mengubah "Lanjutkan" dan Riwayat | tetap, di core |
| Jangan pegang mutex DB selama IO | tetap; ditambah: semua panggilan core di luar thread UI |
| Daftar halaman dulu, byte saat dibutuhkan | tetap; daftar halaman kini dari cache |
| Rust satu-satunya sumber tata letak tile | terpenuhi dengan sendirinya; kisi tile ada di `comicrd_reader::tiles` |
| Satu tile = satu item daftar | diganti: satu halaman = satu item (bagian 7.1) |
| Prefetch ±2 tile, 16 entri byte | diganti kebijakan memori di bagian 9 |
| Pintu `set_reader_chapters` | tidak diperlukan (bagian 6) |
| Keluar dari reader tidak menunggu bridge | tetap sebagai aturan: navigasi tidak menunggu IO |
| `ReaderSaveGuard` | diganti pengosongan jalur tulis saat tutup |
| Arsitektur provider Riverpod | diganti store + `Query` |
| Debounce pencarian 300 ms | tidak diperlukan; saringan sinkron |
| `switch`, bukan `IndexedStack` | terpenuhi: hanya rute aktif yang dirender |
| Aturan bridge dan FRB | hilang bersama bridge |
| Aturan pembaruan dalam app, aturan situs | tetap |

## 14. Migrasi dan gerbang keputusan

App Flutter terus dirilis dari `master`, yang tidak disentuh, sampai app Rust
lolos semua gerbang. Di branch ini `app_flutter/` dan `crates/comicrd_bridge/`
hanya bahan rujukan saat memindahkan fitur: tidak masuk workspace, tidak
dibangun, tidak diuji.

| Gerbang | Syarat | Kalau gagal |
| --- | --- | --- |
| G1 | Pustaka dengan desain asli, berdampingan dengan versi Flutter, kamu setujui | perbaiki desain atau berhenti |
| G2 | Semua fitur setara, semua tes lulus, batas kinerja terpenuhi di Linux | belum boleh diuji di OS lain |
| G3 | Berjalan baik di Windows (dan macOS bila bisa diuji) | perbaiki; perbaikannya harus lolos tes dan bench di Linux |
| G4 | Beta dipakai tanpa masalah berat | 3.0.0 ditunda |

Uji di Windows sengaja dilakukan setelah semua kode lengkap. Sampai saat itu
pengamannya adalah build dan tes otomatis di ketiga OS.

Setelah G4: `app_flutter` dan bridge dihapus, core dirapikan, `AGENTS.md` ditulis
ulang.

## 15. Risiko

| Risiko | Mitigasi |
| --- | --- |
| Windows dan macOS baru diuji setelah kode lengkap; masalah berat di sana ketahuan terlambat | build dan tes otomatis di ketiga OS sejak awal; kode khusus OS dipisah di `platform/` |
| GPUI Fast masih 0.1.x; API bisa berubah | versi dikunci persis; API tingkat rendah hanya dipakai di `strip.rs`, `services/tiles.rs`, dan `bench/`; upgrade selalu disertai bench |
| Bug Kit yang diketahui: scrollbar memicu banyak render ulang (#4956); pita resize menutupi tombol jendela di Windows (#4598) | scrollbar reader milik sendiri; #4598 tidak berlaku, karena bilah judulnya milik Windows (diperiksa di T7.5) |
| Frame terakhir animasi tombol kadang tidak tergambar (belum pasti) | T3.11 |
| Desain belum dibuktikan di layar | G1 |
| Kit tidak punya teks bahasa Indonesia | label selalu dari app |
| Tangkapan layar dari dalam app tidak tersedia di Linux (dicoba, gagal) | ambil di Windows/macOS atau tangkap jendela |
| Ukuran app 53 MB, lebih besar dari Flutter 40 MB | diukur dengan profil `release` di T7.4 |
| Core di branch ini menjauh dari yang dipakai Flutter di `master` | disengaja; peralihan mengganti app, bukan menggabungkan dua versi core |
| Perilaku halus (resume, progres) mundur lagi | aturan pindah ke kode murni beserta tesnya |
| Halaman yang lebih tinggi dari batas memori, dengan decoder lambat, bisa tampil kosong saat scroll cepat (di simulasi 12–55%) | JPEG tidak bisa di-decode sebagian; diukur pada file nyata di T3.12 |

## 16. Keputusan

Disetujui 23 Desember 2026:

1. **Kebijakan memori (D8):** batas byte di bagian 9 menggantikan "±2 tile".
2. **Satu workspace (D11):** crate baru masuk workspace utama.
3. **Kesetiaan desain:** tata letak dan warna sama; perbedaan kecil pada
   ketebalan teks dan rasa animasi diterima.
4. **Pengujian Windows:** dilakukan setelah semua kode lengkap (gerbang G3).
5. **Nama dan versi:** biner `comicrd`, rilis sebagai 3.0.0.

Ditambahkan setelahnya, atas permintaanmu:

6. Tugas yang tidak saling bergantung dikerjakan paralel oleh subagent
   (`tasks.md`, "Cara mengerjakan").
7. AVX dan SIMD lain dipakai bila memang diperlukan (bagian 8, nomor 18).
8. Komik tidak lagi dikenali lewat path lengkap (D13, bagian 17).
9. Memakai API Rust terbaru (D14).
10. API grafik modern dan native, tanpa OpenGL (D15, bagian 18).
11. Fokus ke Rust: Flutter tidak diuji di branch ini, karena `master` tidak
    tersentuh (D12).
12. Jendela mengingat keadaan maksimal dan ukurannya (T1.10).

## 17. Identitas komik dan backup

**Masalah.** Sekarang semua tabel menyimpan path lengkap: `comics`, `chapters`,
`favorites`, `bookmarks`, `comic_info`, dan `comic_meta`. Kalau folder pustaka
pindah (ganti drive, titik mount, PC, atau OS), tidak ada baris yang cocok lagi,
dan backup yang dipulihkan tidak berguna.

**Rancangan.**

- **Kunci** sebuah komik atau bab adalah path-nya relatif terhadap folder
  pustaka, dipisah `/`, dengan huruf besar-kecil apa adanya. Contoh:
  `Judul Komik` dan `Judul Komik/Chapter 12.cbz`.
- Database hanya menyimpan kunci. Path lengkap dibentuk saat dibaca: folder
  pustaka + kunci. Satu-satunya path lengkap yang tersimpan adalah folder pustaka
  itu sendiri.
- API publik core tetap menerima dan mengembalikan path lengkap, supaya app
  tidak perlu tahu soal kunci. Konversi terjadi di batas core, lewat satu modul
  dengan tipe tersendiri untuk kunci, supaya compiler menangkap yang tertukar.
- Hanya ada satu pustaka logis: folder mana pun yang dipilih adalah pustakanya,
  dan komik dengan nama relatif yang sama dianggap komik yang sama.
- **Migrasi** berjalan sekali saat database dibuka: tiap baris direlatifkan
  terhadap folder pustakanya, setelah database lama disalin sebagai cadangan.
  Backup 2.x yang diimpor dimigrasi dengan cara yang sama, memakai folder pustaka
  yang tercatat di dalam backup itu; folder itu tidak perlu ada di PC ini.
- Optimize tetap tidak membuang apa pun selama folder pustaka tidak tersedia.
- **Folder komik diganti nama.** Saat halaman komik yang belum dikenal dibuka,
  salah satu babnya dibuka, atau pustaka di-scan, dan di database ada komik yang
  foldernya hilang, keduanya dicocokkan lewat nama dan ukuran file bab. Bila
  cocok, progres, bookmark, dan favoritnya dipindahkan ke nama baru. File bab
  yang diganti nama di dalam satu komik dipasangkan lewat ukurannya.
- **Scan** mengambil tiap komik sekali, dari folder yang sedang dipakai lebih
  dulu.
- **Impor** disiapkan dan dimigrasi di file sebelah database, lalu baru
  menggantikannya; database lama disimpan sebagai `comicrd.db.pre-import-<waktu>`.
  Backup yang rusak tidak pernah menyentuh database yang dipakai.

**Akibat dan batasan.**

- Database yang sudah dimigrasi tidak bisa dibaca versi 2.x. Karena itu salinan
  cadangan dibuat sebelum migrasi.
- Nama dengan huruf beraksen bisa tersimpan dalam bentuk Unicode yang berbeda di
  macOS dan OS lain. Pindah pustaka antara macOS dan OS lain bisa membuat nama
  seperti itu tidak cocok.
- Pencocokan folder yang diganti nama adalah tebakan berdasar ukuran file, jadi
  hanya dipakai bila kecocokannya kuat, calonnya tepat satu, dan semua folder
  pustaka terbaca. Komik folder yang hanya punya satu bab tidak pernah
  dicocokkan.
- Bila dua folder pustaka lama ternyata berisi komik yang sama, barisnya
  digabung; bab yang hanya ada di folder lama tetap tercatat sampai Optimize.
- Migrasi yang gagal (misalnya disk penuh) meninggalkan satu salinan cadangan
  tiap kali app dibuka.

## 18. API grafik

| OS | API | Status |
| --- | --- | --- |
| Linux | Vulkan, lewat wgpu | terverifikasi di PC acuan (Radeon Vega 8, driver RADV) |
| Windows | Direct3D 11, teks lewat DirectWrite | terverifikasi di satu PC (GeForce RTX 4060, Windows 11) |
| macOS | Metal | dari kode GPUI Fast; belum dijalankan |

- App Flutter di Linux menggambar dengan OpenGL ES (Impeller). App Rust tidak.
- Di Windows GPUI Fast memakai Direct3D 11, bukan 12. Itu pilihan pustakanya dan
  tidak bisa diganti dari app.
- Satu pengecualian yang tidak bisa dimatikan dari app: di Linux, bila tidak ada
  GPU dengan Vulkan, GPUI Fast sendiri jatuh ke OpenGL supaya jendela tetap bisa
  tampil. Ia selalu mencoba Vulkan lebih dulu dan tidak memuat OpenGL sama sekali
  selama Vulkan tersedia. Mematikan cadangan itu berarti mem-fork pustakanya.
- Yang dilakukan app: mencatat GPU dan driver yang terpakai saat mulai, dan
  memberi peringatan bila ternyata bukan API native (T1.8). `xtask bench` gagal
  bila jalannya bukan di Vulkan, supaya angka tidak pernah diambil dari OpenGL.

## 19. Pembaruan

- Di Windows app memeriksa rilis baru setiap kali dibuka, dan bila ada,
  mengabarkannya lewat notifikasi sistem. Tombolnya langsung mengunduh; menekan
  notifikasinya membuka halaman pengaturan. Salinan yang tidak bisa memperbarui
  dirinya (zip portabel) membuka halaman rilis. Di Linux dan macOS hanya tombol
  di pengaturan yang memeriksa.
- Pemeriksaan berjalan dengan prioritas terendah dan paling lama 10 detik.
  Unduhan tidak dibatasi totalnya, tetapi dihentikan bila 30 detik tidak ada satu
  byte pun yang datang; file setengah jadi dihapus.
- Tanpa internet, pemeriksaan otomatis diam saja. Hanya pemeriksaan yang diminta
  lewat tombol yang menampilkan kegagalan.
- Installer hanya dijalankan bila SHA-256-nya sama dengan yang diterbitkan di
  rilis, dan app menutup lewat jalur tutup biasa supaya progres tersimpan.
