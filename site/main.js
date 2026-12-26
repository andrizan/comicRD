// ComicRD landing page: the style of the page (Soft / Graphite), the menu item
// of the section on screen, the language (English / Indonesian) and the latest
// release, read from the GitHub API on every visit so the version, file names
// and download links are never older than the newest release. Without
// JavaScript, or when the API is unreachable, every download link still
// points at /releases/latest.

const REPO = 'andrizan/comicRD';
const LANG_KEY = 'comicrd-site-lang';
const THEME_KEY = 'comicrd-site-theme'; // also in the script in index.html

// English lives in index.html; this is the Indonesian copy, keyed like the
// data-i18n* attributes there. Terms follow the app's own Indonesian strings
// (Pustaka, Riwayat, Lanjut, Scroll Tanpa Batas, Optimalkan Data, ...).
const ID = {
  'meta.title': 'ComicRD — pembaca komik desktop offline',
  'meta.description': 'Pembaca komik desktop untuk pustaka lokal. Membaca folder, ZIP/CBZ, RAR/CBR, 7Z/CB7, dan TAR/CBT langsung dari disk, ingat sampai mana kamu membaca, tanpa akun dan tanpa internet.',
  'nav.skip': 'Lewati ke konten',
  'nav.label': 'Utama',
  'nav.features': 'Fitur',
  'nav.tour': 'Tur',
  'nav.shortcuts': 'Pintasan',
  'nav.download': 'Unduh',
  'nav.language': 'Bahasa',
  'nav.theme': 'Gaya halaman ini',
  'theme.soft': 'Lembut',
  'theme.graphite': 'Grafit',
  'hero.badge': 'Rilis terbaru — lihat yang baru',
  'hero.title': 'Pustaka komikmu, dibaca offline.',
  'hero.lead': 'Pembaca komik desktop untuk pustaka lokal — tanpa akun, tanpa internet. Arahkan ke satu folder; ComicRD membaca folder, ZIP/CBZ, RAR/CBR, 7Z/CB7, dan TAR/CBT langsung dari disk dan ingat sampai mana kamu membaca.',
  'hero.download': 'Unduh gratis',
  'hero.source': 'Lihat kode di GitHub',
  'hero.meta': 'Gratis dan open source (MIT) · Linux · Windows · macOS · Bahasa Inggris & Indonesia',
  'alt.library': 'Pustaka ComicRD: rak Lanjut Membaca, filter, dan kisi sampul',
  'alt.welcome': 'Layar pertama kali dibuka dengan pemilih folder dan contoh struktur folder',
  'alt.comic': 'Detail komik: sampul, kartu progres, dan daftar chapter',
  'alt.reader': 'Reader: toolbar mengambang, bilah halaman bersegmen, dan panel Tampilan',
  'alt.reader.graphite': 'Reader dengan gaya Grafit: kontrol di sudut-sudut dan daftar chapter',
  'alt.dark': 'Pustaka ComicRD dengan gaya Lembut, gelap',
  'alt.graphite': 'Pustaka ComicRD dengan gaya Grafit, gelap',
  'alt.strip': 'Reader dengan Scroll Tanpa Batas: akhir sebuah chapter, jeda, lalu chapter berikutnya dimulai di bawahnya',
  'formats.label': 'Format yang didukung',
  'formats.reads': 'Membaca',
  'formats.folders': 'Folder',
  'features.eyebrow': 'Fitur',
  'features.title': 'Semua yang dibutuhkan pustaka lokal, tanpa yang tidak perlu.',
  'features.instant.title': 'Pustaka instan',
  'features.instant.body': 'Pilih satu folder dan daftarnya langsung muncul. Apa pun yang kamu tambahkan nanti muncul sendiri.',
  'features.formats.title': 'Format yang sudah kamu punya',
  'features.formats.body': 'Folder (halaman bersarang hingga tiga tingkat), ZIP/CBZ, RAR/CBR, 7Z/CB7, dan TAR/CBT, dengan halaman JPEG, PNG, WebP, GIF, BMP, dan AVIF. Judul, penulis, dan genre diambil dari ComicInfo.xml.',
  'features.resume.title': 'Lanjut dari terakhir kamu baca',
  'features.resume.body': 'Progres tersimpan sendiri. Rak Lanjut Membaca dan daftar Riwayat membawamu kembali, atau membaca ulang sebuah komik.',
  'features.strips.title': 'Dibuat untuk strip panjang',
  'features.strips.body': 'Reader vertikal untuk manga dan webtoon dengan zoom, jarak halaman, dan mode potret. Scroll Tanpa Batas menyambung chapter demi chapter.',
  'features.marks.title': 'Bookmark dan favorit',
  'features.marks.body': 'Tandai satu chapter atau satu halaman; bookmark halaman muncul sebagai penanda di bilah halaman. Favorit selalu sekali klik.',
  'features.offline.title': 'Milikmu, dan offline',
  'features.offline.body': 'Tanpa akun, tanpa internet, tanpa pelacakan. Ekspor cadangan progresmu, impor di komputer lain, dan bersihkan data usang dengan Optimalkan Data.',
  'tour.setup.eyebrow': 'Penyiapan',
  'tour.setup.title': 'Cukup satu folder.',
  'tour.setup.body': 'Pilih folder tempat komikmu disimpan. Setiap folder atau arsip di dalamnya menjadi satu judul, dan setiap subfolder atau arsip di dalam judul menjadi chapter. Daftarnya langsung muncul; pemindaian penuh berjalan di latar belakang.',
  'tour.comic.eyebrow': 'Detail komik',
  'tour.comic.title': 'Chapter berurutan seperti saat kamu membacanya.',
  'tour.comic.body': 'Urutan alami menaruh 06.5 setelah 06 dan 10 setelah 9. Kartu progres menunjukkan sejauh mana kamu membaca, Lanjut membuka chapter terakhir yang kamu baca, dan chapter yang baru kamu unduh muncul sendiri.',
  'tour.reader.eyebrow': 'Reader',
  'tour.reader.title': 'Reader yang tidak menghalangi.',
  'tour.reader.body': 'Toolbar mengambang yang menyingkir saat kamu membaca, panel Tampilan untuk zoom, jarak halaman, dan mode potret, serta bilah halaman lengkap dengan bookmark-mu.',
  'tour.strip.eyebrow': 'Scroll Tanpa Batas',
  'tour.strip.title': 'Chapter berikutnya sudah menunggu.',
  'tour.strip.body': 'Sampai di akhir chapter, terus saja scroll: jeda singkat menandai chapter yang selesai, dan chapter berikutnya langsung dimulai di bawahnya. Scroll ke atas, chapter sebelumnya juga ada. Progres dan bilah halaman mengikuti chapter yang sedang tampil.',
  'styles.eyebrow': 'Dua gaya, terang dan gelap',
  'styles.title': 'Lembut atau Grafit, siang atau malam.',
  'styles.body': 'Lembut itu membulat dan tenang. Grafit datar dan kotak, menaruh kontrol reader di sudut-sudut, dan menambah daftar chapter serta scroll otomatis. Keduanya punya versi terang dan gelap: ganti dengan <kbd>Ctrl</kbd> <kbd>T</kbd>. Halaman ini juga punya keduanya, lewat tombol di bagian atas.',
  'keys.eyebrow': 'Keyboard',
  'keys.title': 'Baca tanpa menyentuh mouse.',
  'keys.close': 'Tutup reader',
  'keys.scroll': 'Scroll',
  'keys.chapter': 'Chapter sebelumnya / berikutnya',
  'keys.zoom': 'Zoom',
  'keys.gap': 'Jarak halaman',
  'keys.first': 'Kembali ke halaman pertama',
  'keys.fullscreen': 'Layar penuh',
  'keys.theme': 'Ganti tema terang / gelap',
  'keys.language': 'Ganti bahasa',
  'keys.note': 'Tangan tetap di mouse? Tombol sampingnya mengganti chapter. Grafit punya lebih banyak tombol; tekan <kbd>?</kbd> di reader untuk melihat daftarnya.',
  'download.eyebrow': 'Unduh',
  'download.title': 'Unduh ComicRD',
  'download.sub': 'Setelah terpasang, ComicRD memeriksa pembaruan dari GitHub Releases; di Windows, pembaruan dipasang sendiri lalu aplikasi dimulai ulang.',
  'download.all': 'Semua rilis dan catatan perubahan →',
  'download.arch.note': 'Juga CachyOS, Manjaro, dan distro berbasis Arch lainnya. Pembaruan datang bersama paket sistem lainnya.',
  'download.arch.cta': 'Buka di AUR',
  'download.windows.tag': 'Installer',
  'download.windows.note': 'Terpasang per pengguna, tanpa hak admin. Tidak mau installer? Ambil versi portable .zip.',
  'download.windows.cta': 'Unduh .exe',
  'download.windows.zip': 'Portable .zip',
  'download.linux.note': 'Untuk distro x86_64 apa pun. Ekstrak, lalu jalankan ComicRD dari folder opt/comicrd.',
  'download.linux.cta': 'Unduh .tar.gz',
  'download.mac.tag': 'Belum diuji',
  'download.mac.note': 'Hanya untuk Apple Silicon. Belum pernah dicoba di Mac sungguhan, jadi laporan sangat diterima.',
  'download.mac.cta': 'Unduh .zip',
  'build.eyebrow': 'Build dari kode sumber',
  'build.title': 'Rust, dari jendela sampai arsip.',
  'build.body': 'Satu program native: antarmukanya GPUI, digambar dengan Vulkan, Direct3D, atau Metal, di atas inti untuk pemindaian, arsip, dekode gambar, dan pustaka SQLite. Kebutuhan, pengemasan, dan CI ada di <a href="https://github.com/andrizan/comicRD/blob/master/docs/technical.md">panduan teknis</a>.',
  'footer.license': 'Lisensi MIT · Dibuat dengan Rust',
  'footer.label': 'Tautan proyek',
  'footer.releases': 'Rilis',
  'footer.issues': 'Laporkan masalah',
};

const RELEASED = {
  en: (version, date) => `Version ${version}, released ${date}.`,
  id: (version, date) => `Versi ${version}, dirilis ${date}.`,
};

// Release assets by file name; the names carry the version, so they are
// matched by suffix rather than spelled out.
const ASSETS = {
  windows: /-windows-x86_64-setup\.exe$/,
  'windows-zip': /-windows-x86_64\.zip$/,
  linux: /-linux-x86_64\.tar\.gz$/,
  macos: /-macos\.zip$/,
};

// [element, kind, attribute] -> the English text index.html was written with.
const english = new Map();
let lang = 'en';
let release = null;

function translatable() {
  const found = [];
  for (const el of document.querySelectorAll('[data-i18n]')) found.push([el, 'text', el.dataset.i18n]);
  for (const el of document.querySelectorAll('[data-i18n-html]')) found.push([el, 'html', el.dataset.i18nHtml]);
  for (const el of document.querySelectorAll('[data-i18n-alt]')) found.push([el, 'alt', el.dataset.i18nAlt]);
  for (const el of document.querySelectorAll('[data-i18n-label]')) found.push([el, 'aria-label', el.dataset.i18nLabel]);
  for (const el of document.querySelectorAll('[data-i18n-content]')) found.push([el, 'content', el.dataset.i18nContent]);
  return found;
}

function read(el, kind) {
  if (kind === 'text') return el.textContent;
  if (kind === 'html') return el.innerHTML;
  return el.getAttribute(kind);
}

function write(el, kind, value) {
  if (kind === 'text') el.textContent = value;
  // Only strings from the ID table above (or the page's own markup) get here.
  else if (kind === 'html') el.innerHTML = value;
  else el.setAttribute(kind, value);
}

function applyLanguage(next) {
  lang = next;
  document.documentElement.lang = next;
  for (const [el, kind, key] of translatable()) {
    if (!english.has(el)) english.set(el, {});
    const saved = english.get(el);
    if (!(kind in saved)) saved[kind] = read(el, kind);
    const value = next === 'id' ? ID[key] : saved[kind];
    if (value !== undefined) write(el, kind, value);
  }
  for (const button of document.querySelectorAll('[data-lang]')) {
    button.setAttribute('aria-pressed', String(button.dataset.lang === next));
  }
  renderRelease();
}

function preferredLanguage() {
  const fromUrl = new URLSearchParams(location.search).get('lang');
  if (fromUrl === 'en' || fromUrl === 'id') return fromUrl;
  try {
    const stored = localStorage.getItem(LANG_KEY);
    if (stored === 'en' || stored === 'id') return stored;
  } catch (_) { /* storage blocked: fall through */ }
  const browser = navigator.languages || [navigator.language || ''];
  return browser.some((l) => /^(id|in)\b/i.test(l)) ? 'id' : 'en';
}

// The style of the page. Without a choice it follows the system: Graphite where
// that is dark. The choice is stored only while it differs from the system.
const systemDark = matchMedia('(prefers-color-scheme: dark)');
const GROUND = { soft: '#F6F5FA', graphite: '#22282A' };
const ICON = { soft: 'icon.svg', graphite: 'icon-graphite.svg' };

function systemTheme() {
  return systemDark.matches ? 'graphite' : 'soft';
}

function storedTheme() {
  try {
    const stored = localStorage.getItem(THEME_KEY);
    return stored in GROUND ? stored : null;
  } catch (_) {
    return null;
  }
}

function applyTheme(theme) {
  document.documentElement.dataset.theme = theme;
  document.querySelector('meta[name="color-scheme"]').content = theme === 'graphite' ? 'dark' : 'light';
  for (const meta of document.querySelectorAll('meta[name="theme-color"]')) meta.content = GROUND[theme];
  document.querySelector('link[rel="icon"]').href = ICON[theme];
  for (const button of document.querySelectorAll('[data-set-theme]')) {
    button.setAttribute('aria-pressed', String(button.dataset.setTheme === theme));
  }
}

function chooseTheme(theme) {
  try {
    if (theme === systemTheme()) localStorage.removeItem(THEME_KEY);
    else localStorage.setItem(THEME_KEY, theme);
  } catch (_) { /* storage blocked: it lasts for this visit */ }
  applyTheme(theme);
}

// Marks the menu item of the section that crosses a line in the upper part of
// the window. Sections without an item, such as the first, clear the mark.
function followSections() {
  const links = [...document.querySelectorAll('.nav-links a')];
  const observer = new IntersectionObserver((entries) => {
    const entered = entries.findLast((entry) => entry.isIntersecting);
    if (!entered) return;
    const { id, dataset } = entered.target;
    for (const link of links) {
      if (link.hash === `#${dataset.nav ?? id}`) link.setAttribute('aria-current', 'true');
      else link.removeAttribute('aria-current');
    }
  }, { rootMargin: '-35% 0px -65% 0px' });
  for (const section of document.querySelectorAll('main > section')) observer.observe(section);
}

function formatSize(bytes) {
  const mb = bytes / (1024 * 1024);
  return `${new Intl.NumberFormat(lang, { maximumFractionDigits: 1 }).format(mb)} MB`;
}

function renderRelease() {
  if (!release) return;
  const version = release.tag.replace(/^v/, '');
  const date = new Intl.DateTimeFormat(lang, { dateStyle: 'long' }).format(new Date(release.published));

  for (const el of document.querySelectorAll('[data-release]')) {
    const field = el.dataset.release;
    if (field === 'tag') el.textContent = release.tag;
    else if (field === 'version') el.textContent = version;
    else if (field === 'released') el.textContent = RELEASED[lang](version, date);
    el.hidden = false;
  }
  for (const el of document.querySelectorAll('[data-release-link]')) el.href = release.url;

  for (const [kind, pattern] of Object.entries(ASSETS)) {
    const asset = release.assets.find((a) => pattern.test(a.name));
    if (!asset) continue;
    for (const el of document.querySelectorAll(`[data-asset="${kind}"]`)) el.href = asset.url;
    for (const el of document.querySelectorAll(`[data-asset-name="${kind}"]`)) el.textContent = asset.name;
    for (const el of document.querySelectorAll(`[data-asset-size="${kind}"]`)) el.textContent = formatSize(asset.size);
  }
}

async function loadRelease() {
  try {
    const response = await fetch(`https://api.github.com/repos/${REPO}/releases/latest`, {
      headers: { Accept: 'application/vnd.github+json' },
      cache: 'no-cache',
    });
    if (!response.ok) return;
    const data = await response.json();
    if (!data || typeof data.tag_name !== 'string') return;
    release = {
      tag: data.tag_name,
      url: data.html_url,
      published: data.published_at,
      assets: (data.assets || []).map((a) => ({ name: a.name, url: a.browser_download_url, size: a.size })),
    };
    renderRelease();
  } catch (_) {
    // Offline or rate limited: the /releases/latest links stay.
  }
}

for (const button of document.querySelectorAll('[data-lang]')) {
  button.addEventListener('click', () => {
    const next = button.dataset.lang;
    try { localStorage.setItem(LANG_KEY, next); } catch (_) { /* storage blocked */ }
    applyLanguage(next);
  });
}

for (const button of document.querySelectorAll('[data-set-theme]')) {
  button.addEventListener('click', () => chooseTheme(button.dataset.setTheme));
}
systemDark.addEventListener('change', () => { if (!storedTheme()) applyTheme(systemTheme()); });
addEventListener('storage', (event) => {
  if (event.key === THEME_KEY) applyTheme(storedTheme() ?? systemTheme());
});

applyTheme(document.documentElement.dataset.theme);
followSections();
const initial = preferredLanguage();
if (initial !== 'en') applyLanguage(initial);
loadRelease();
