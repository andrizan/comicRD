# Perbandingan desain: app Rust dan versi Flutter

24 Desember 2026, untuk T2.9 dan gerbang G1. Lima layar difoto pada ukuran yang
sama dengan `docs/screenshots` (1440x900, skala 100%) lalu disandingkan:
Pustaka terang dan gelap, halaman komik, reader, dan sambutan. Letak, ukuran,
jarak, warna, ikon, dan huruf sama; selisih letak yang ditemukan sudah
dibetulkan.

## Yang masih berbeda, dan sengaja

| Di mana | Flutter | Rust | Alasan |
| --- | --- | --- | --- |
| Batang progres di kartu "Lanjut Membaca" dan halaman komik | hanya bagian terisi yang terlihat | jalur kosongnya ikut terlihat | di Flutter batangnya menyusut selebar isinya; jalurnya memang ada di desain |
| Pengaturan, sorotan navigasi | bagian terakhir tidak pernah tersorot | ikut guliran sampai bagian terakhir, dan bagian yang diklik tetap tersorot | perbaikan |
| Kolom cari di halaman komik | selalu 220 px | 160–220 px | supaya tombol terakhir tidak turun baris |
| Petunjuk tombol di panel Tampilan | `0` | `Home / 0` | diminta; kedua tombol memang berfungsi |
| Format yang didukung di layar sambutan | sampai CBT | ditambah TAR | memang didukung |
| Tebal huruf | sedikit lebih tipis | sedikit lebih tebal | perender teksnya berbeda, hurufnya sama |

Bayangan di `docs/screenshots` tampak sebagai garis tegas karena alat tes Flutter
tidak menggambar bayangan kabur. Di app aslinya bayangannya kabur, sama seperti
di app Rust.

## Yang juga dilihat, tanpa pembanding Flutter

Mode daftar, panel Tandai dan Tampilan, menu komik, menu bab, mode pilih bab,
semua bagian pengaturan, dialog reset progres, ujung bab dan peralihan ke bab
berikutnya, jendela sempit (960x640), dan bahasa Indonesia.
