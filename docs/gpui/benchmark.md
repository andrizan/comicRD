# Laporan perbandingan reader: GPUI dan Flutter

Diukur 22 Desember 2026. Prototipe GPUI (`crates/comicrd_gpui`, GPUI Kit 1.1.0
dengan GPUI Fast 0.1.24) dibandingkan dengan aplikasi Flutter pada commit
`9e4a223` (Flutter 3.50.4), keduanya build rilis.

## Ringkasan

| | GPUI | Flutter |
| --- | --- | --- |
| Buka sampai gambar pertama (median 5 kali) | 0,26 detik | 0,57 detik |
| Memori saat scroll (RAM + GPU) | ±366 MB | ±837 MB |
| CPU saat scroll (100% = 1 core) | 41–45% | 111% |
| Scroll 12.000 px/detik | 60 fps, sesekali 1 frame terlewat | 60 fps, tanpa frame terlewat |
| Layar kosong pada 25.000 px/detik | 0,4–0,5% | 41–44% |
| Ukuran aplikasi | 53 MB | 40 MB |

**Kesimpulan:** GPUI menang jelas di memori, waktu buka, CPU, dan scroll sangat
cepat. Kelancaran pada scroll cepat biasa setara, dengan Flutter sedikit lebih
rata.

**Saran:** coba dulu jalur sekali decode (lihat di bawah) di aplikasi Flutter
sebelum menulis ulang sekitar 15.300 baris UI. Kalau scroll cepatnya masih
kurang, angka di atas cukup kuat untuk mendukung pindah ke GPUI.

## Rincian

Scroll 12.000 px/detik selama 12 detik, dua kali, cache disk hangat:

| | GPUI | Flutter |
| --- | --- | --- |
| Jeda antar-frame p99 | 17,2 ms | 17,5 ms |
| Jeda di atas 20 ms | 1 dan 2 | 0 dan 0 |
| Kerja CPU per frame, p50 | 1,2–1,4 ms (draw) | 0,6 ms (build) |
| Kerja CPU per frame, p99 | 6,1–6,6 ms (draw) | 2,1–2,2 ms (build) |
| Kirim ke GPU per frame, p99 | 3,5–3,7 ms (present) | 3,5–4,1 ms (raster) |
| Layar kosong rata-rata | 0,12% | 0,16% |
| RAM proses (PSS) | 237–239 MB | 323–331 MB |
| Memori GPU | 129 MB | 510 MB |
| RAM + GPU saat diam di reader | 294 MB | 897 MB |

Uji lain, masing-masing sekali jalan:

| | GPUI | Flutter |
| --- | --- | --- |
| 12.000 px/detik, cache disk dingin: gambar pertama | 0,45 detik | 0,55 detik |
| 12.000 px/detik, cache disk dingin: layar kosong | 0,12% | 0,13% |
| 12.000 px/detik, cache disk dingin: jeda di atas 33 ms | 2 | 0 |
| 25.000 px/detik, cache dingin: layar kosong | 0,40% | 44,1% |
| 25.000 px/detik, cache hangat: layar kosong | 0,47% | 41,4% |
| 25.000 px/detik: CPU | 78% | 262% |
| 18.000 px/detik: layar kosong | tidak diukur | 3,8% |

## Cara membacanya

- **Layar kosong di Flutter** kemungkinan besar datang dari jalur gambarnya:
  halaman tinggi di-decode, dikompres ulang menjadi JPEG, lalu di-decode lagi.
  Prototipe memakai `ComicRdCore::render_page_tile_pixels`, yang cukup sekali
  decode. Jadi sebagian keunggulan ini belum tentu berasal dari GPUI, dan
  mungkin bisa dibawa ke Flutter. Itu belum dicoba.
- **Memori GPU Flutter** membengkak karena skala layar mesin ini 125%. Di Linux
  Flutter menggambar pada skala 200% lalu dikecilkan; GPUI menggambar langsung
  pada 125%. Di Windows selisihnya bisa lebih kecil.
- **RAM GPUI** sebagian besar adalah driver. Di layar pustaka totalnya 205 MB:
  sekitar 134 MB LLVM dan driver NVIDIA (ikut termuat walau yang dipakai GPU
  AMD), sekitar 56 MB aplikasinya sendiri.
- **Setelan `malloc`** yang sama dengan aplikasi Flutter memangkas RAM GPUI
  sekitar 170 MB saat scroll. Semua angka GPUI di atas sudah memakainya.
- **Kecepatan nyata** Flutter sedikit di bawah target (10.700 dari 12.000 dan
  22.100 dari 25.000 px/detik) karena pewaktu alat ukurnya; GPUI 11.500 dan
  24.000. Artinya Flutter diuji sedikit lebih ringan.
- **Ukuran** GPUI diukur dengan LTO `thin`; aplikasi Flutter memakai LTO penuh
  untuk pustaka Rust-nya. Profil `dist` untuk perbandingan setara belum
  dijalankan.

## Yang belum pasti

- Setelah tombol seperti Page Down ditekan, posisi baca selalu berpindah, tetapi
  beberapa kali tangkapan layarnya tidak berubah. Belum jelas apakah gambarnya
  memang terlambat tampil atau hanya cara memotretnya (lewat X11).
- Ketajaman gambar belum dibandingkan.
- Semua angka dari satu mesin dan satu komik. Windows dan macOS belum diuji.
- Prototipe hanya berisi reader dan pemilih bab sederhana. Aplikasi lengkap di
  GPUI akan memakai memori lebih banyak.

## Spesifikasi PC

| | |
| --- | --- |
| Model | HP Pavilion Gaming Laptop 15-ec0xxx |
| CPU | AMD Ryzen 5 3550H, 4 core / 8 thread, maks 3,7 GHz, L3 4 MB |
| RAM | 32 GB (29 GB terbaca sistem) |
| GPU yang dipakai kedua aplikasi | AMD Radeon Vega 8 (terintegrasi) |
| GPU kedua, tidak dipakai menggambar | NVIDIA GeForce GTX 1050 3 GB Max-Q |
| Layar | 1920x1080, 60 Hz, skala 125% |
| Disk sistem dan aplikasi | SSD NVMe WD SN520 512 GB |
| Disk komik | HDD Seagate ST2000LM015 2 TB, SATA, ext4 |
| Sistem | CachyOS, kernel 7.3.9, KDE Plasma 6.8.4 (Wayland) |
| Driver GPU | Mesa 26.3.3 (AMD), NVIDIA 580.196.07 |
| Mode CPU | `schedutil` |
| Compiler | Rust 1.100.1, Flutter 3.50.4 |

## Cara mengukur

- Jendela 1280x720, zoom 0,7, jarak halaman 0, scroll tanpa batas aktif.
- Komik webtoon CBZ: halaman JPEG selebar 800 px, tinggi sampai 3.000 px.
- Kedua aplikasi membuka bab yang sama dengan data kosong, menunggu 3 detik,
  lalu menerima satu event roda mouse setiap 16 ms. Dijalankan bergantian, tidak
  pernah bersamaan.
- "Layar kosong" adalah bagian tinggi layar yang belum menampilkan gambar.
- RAM adalah PSS dari `/proc/PID/smaps_rollup`, memori GPU dari
  `/proc/PID/fdinfo`, diambil dari luar aplikasi setiap 0,25 detik.

Sisi GPUI bisa diulang dengan `--bench` (lihat `README.md`).

## Angka acuan setelah workspace disatukan (23 Desember 2026)

Diukur dengan `cargo run -p xtask -- bench` pada PC yang sama, profil `perf`
(thin LTO), mesin diam dan sudah dingin, komik dan bab yang sama. App-nya masih
reader prototipe; mesin reader baru belum terpasang.

| Skenario | Hasil |
| --- | --- |
| Buka sampai gambar pertama (median 5 kali) | 0,28 detik |
| 12.000 px/detik, cache hangat | 60,1 fps; tanpa jeda di atas 20 ms; layar kosong 0,12%; CPU 45% |
| 12.000 px/detik, cache dingin | 59,6 fps; 5 jeda di atas 20 ms, tidak ada di atas 33 ms; gambar pertama 0,41 detik |
| 25.000 px/detik | 60,0 fps; tanpa jeda di atas 20 ms; layar kosong 0,23%; CPU 73% |
| Memori milik app saat scroll | 190 MB (puncak 228 MB); 116 MB saat diam di reader |
| Memori termasuk pustaka bersama | ±390 MB |
| Grafik | Vulkan (Radeon Vega 8, RADV) |

Dua hal berubah dari cara ukur laporan di atas:

- Memori sekarang dihitung dari alokasi app sendiri ditambah buffer GPU. Angka
  PSS yang dipakai di atas ikut berubah bila program lain memakai pustaka driver
  grafik yang sama, jadi tidak stabil untuk dijadikan batas.
- Tepat setelah build panjang (mesin masih panas), biner yang sama memakai CPU
  46–48% dan kehilangan 1–2 frame per 12 detik. Angka di tabel diambil setelah
  mesin didiamkan dua menit.

## Aplikasi lengkap (24 Desember 2026)

Diukur dengan `cargo run -p xtask -- bench` pada PC, komik, dan bab yang sama.
Semua layar sudah ada, dan JPEG di ukuran aslinya di-decode langsung ke tile
(T3.S2). Semua batas lolos.

| Skenario | Hasil |
| --- | --- |
| Buka sampai gambar pertama (median 5 kali) | 0,34 detik (0,32–0,35) |
| 12.000 px/detik, cache hangat | 60,1 fps; 2 jeda di atas 20 ms, 1 di antaranya di atas 33 ms; layar kosong 0,12%; CPU 38% |
| 12.000 px/detik, cache dingin | 59,5 fps; 8 jeda di atas 20 ms, 6 di antaranya di atas 33 ms; gambar pertama 0,39 detik |
| 25.000 px/detik | 59,2 fps; 9 jeda di atas 20 ms, 7 di antaranya di atas 33 ms; layar kosong 0,22%; CPU 98% |
| Memori milik app saat scroll | 182 MB (puncak 190 MB); 193 MB saat diam di reader |
| Memori termasuk pustaka bersama | ±315 MB |
| Grafik | Vulkan (Radeon Vega 8, RADV) |

Dibanding prototipe, memori saat scroll dan CPU pada kecepatan biasa turun. Yang
naik: waktu buka (0,28 -> 0,34 detik), memori saat diam (116 -> 193 MB), jeda
pada cache dingin (tidak ada -> 6 di atas 33 ms), serta jeda dan CPU pada 25.000
px/detik (73% -> 98%). Tidak satu pun melewati batas dan tidak ada macet di atas
50 ms, tetapi sisa ruang waktu buka hanya 10 ms.

Pengukuran pertama hari itu gagal: gambar pertama baru muncul setelah 0,99
detik. Sebabnya pengawas folder pustaka: ia menelusuri semua folder komik
sebelum siap (±0,7 detik), dan itu berjalan di thread UI sebelum jendela dibuka.
Sekarang ia berjalan di latar. Satu dari lima pembukaan waktu itu memakan 48
detik, yaitu yang paling pertama; dugaannya penelusuran yang sama dari HDD yang
belum masuk cache. Diperiksa malamnya, tepat setelah PC dinyalakan: menelusuri
semua folder dari HDD dingin memakan 67 detik, dari cache 4 detik, jadi dugaan
itu masuk akal. Daftar pustakanya sendiri 2,2 detik dari HDD dingin dan 8 ms dari
cache (T2.8).

### Kode terbaru (malamnya, commit `79d1b14`)

PC, komik, dan bab yang sama; kernelnya sudah naik dari 7.3.9 ke 7.4.0. Semua
batas lolos.

| Skenario | Hasil |
| --- | --- |
| Buka sampai gambar pertama (median 5 kali) | 0,30 detik (0,30–0,35) |
| 12.000 px/detik, cache hangat | 60,1 fps; 1 jeda di atas 20 ms, juga di atas 33 ms; layar kosong 0,12%; CPU 38% |
| 12.000 px/detik, cache dingin | 60,2 fps; tanpa jeda di atas 20 ms; gambar pertama 0,29 detik |
| 25.000 px/detik | 59,6 fps; 11 jeda di atas 20 ms, 2 di antaranya di atas 33 ms; layar kosong 0,22%; CPU 91% |
| Memori milik app saat scroll | 175 MB (puncak 188 MB); 182 MB saat diam di reader |
| Memori termasuk pustaka bersama | ±320 MB |

- Pada jalan "cache dingin" gambar pertama tidak lebih lambat daripada cache
  hangat, jadi disknya mungkin tidak benar-benar dingin. Angka 0,39 detik di atas
  lebih bisa dipegang.
- **Charger harus tercolok.** Dengan baterai, firmware laptop ini menahan CPU di
  2,4 dari 3,7 GHz, dan app yang sama gagal di dua batas: gambar pertama 0,47
  detik dan CPU 53%.

## Windows (24 Desember 2026)

Pengukuran pertama di Windows, dengan perintah dan batas yang sama. PC-nya jauh
lebih kencang daripada laptop acuan, jadi angkanya **tidak bisa dibandingkan**
dengan tabel Linux di atas; gunanya memeriksa batas dan mencari masalah khusus
Windows.

| | |
| --- | --- |
| CPU | AMD Ryzen 9 9900X, 12 core / 24 thread |
| RAM | 32 GB |
| GPU | NVIDIA GeForce RTX 4060, driver 32.0.16.2147, Direct3D 11 |
| Layar | 1920x1080, 165 Hz, skala 125% |
| Disk | NVMe |
| Sistem | Windows 11 Pro 26300 |

Dua komik: JPEG selebar 800 px, disamakan dengan komik acuan, dan WebP selebar
850 px. Semua batas lolos.

| Skenario | JPEG | WebP |
| --- | --- | --- |
| Buka sampai gambar pertama (median 5 kali) | 0,33 detik (0,29–0,36) | 0,25 detik (0,24–0,26) |
| 12.000 px/detik, cache hangat | 68 fps; tanpa jeda di atas 20 ms; layar kosong 0,12%; CPU 17% | 65 fps; 4 jeda di atas 20 ms, tidak ada di atas 33 ms; layar kosong 0,12%; CPU 20% |
| 12.000 px/detik, cache dingin | 68 fps; 2 jeda di atas 20 ms, tidak ada di atas 33 ms | tidak diukur |
| 25.000 px/detik | 82 fps; tanpa jeda di atas 20 ms; layar kosong 0,14%; CPU 33% | 77 fps; 6 jeda di atas 20 ms, tidak ada di atas 33 ms; layar kosong 0,15%; CPU 55% |
| Memori milik app saat scroll | 150 MB (puncak 159 MB) | 155 MB (puncak 180 MB) |
| Memori termasuk pustaka bersama | 201 MB | 206 MB |

- Bench mengirim ±56 event roda per detik, dan itu yang menentukan fps-nya,
  bukan kemampuan app. Scroll halus (PageDown) di jendela yang aktif berjalan di
  165 fps, sesuai layarnya.
- Memori milik app adalah RAM app sendiri ditambah memori GPU, seperti di Linux.
  Task Manager hanya menampilkan RAM-nya: ±60 MB saat membaca, ditambah ±70 MB
  memori GPU (sebagian besar di kartu grafis).
- Waktu buka JPEG berubah-ubah antar pengukuran (median 297, 328, dan 333 ms),
  jadi ruang ke batas 350 ms tipis di sini juga.

Tiga hal membuat pengukuran awal salah, dan semuanya ada di alat ukurnya:

- Timer GPUI di Windows berdetak tiap 15,6 ms, jadi event "tiap 16 ms" datang
  tiap 31 ms: scroll berjalan setengah kecepatan pada 30–35 fps. Bench sekarang
  menunggu dengan cara yang tepat waktu.
- GPUI membatasi jendela yang tidak aktif ke 30 fps. Itu wajar saat dipakai,
  tetapi hasil ukur jadi bergantung pada letak fokus. Batas itu dimatikan hanya
  saat bench.
- Memori dan CPU proses belum bisa dibaca di Windows; sekarang bisa.
