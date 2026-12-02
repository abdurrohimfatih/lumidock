# Tahap 7: Penyempurnaan (status 1 Desember 2026)

## Jendela Settings

- Dibuka dari menu logo, menu klik kanan Dock ("Settings…"), atau `im-dock.exe --settings`
- Tab General, Dock, Menu Bar, Windows; tombol membuka `config.toml`
- Hanya mengubah `config.toml` (dengan `toml_edit`, komentar dan susunan tetap); program
  menerapkannya lewat pemantau folder yang sudah ada. Slider ditulis saat dilepas
- Yang tidak ada di jendela (format jam, tinggi menu bar, daftar yang disembunyikan,
  shortcut, `exclude`) diubah di file

## Mulai bersama Windows

Task Scheduler, task `im-dock`, untuk pengguna ini saja dan tanpa hak admin
(`shell\autostart.rs`): dipicu saat masuk, prioritas normal, tetap jalan di baterai, tanpa
batas waktu. Task menjalankan `im-dock.exe --startup`, yang menunggu taskbar Explorer dulu.
Juga lewat `im-dock.exe --autostart on` / `off`.

- Task menunjuk ke file `.exe` yang dipakai saat dinyalakan. Kalau folder proyek dipindah,
  matikan lalu nyalakan lagi
- Matikan autostart MyDockFinder, atau keduanya akan berebut taskbar

## Layar penuh, game, dan layar

- Aplikasi layar penuh di depan: Dock dan menu bar hilang, **pemantau keyboard dilepas**
- Jendela yang sudah layar penuh saat pertama terlihat tidak diberi DLL
- Resolusi atau skala berubah: gambar jendela yang tersimpan dibuang, Settings dan
  Launchpad ditutup, Dock dan menu bar ditata ulang

## Multi-layar

Ditunda (Anda memakai satu layar). Dock dan menu bar selalu di layar utama.

## Perbaikan

`cargo build` biasa dulu menimpa helper 32-bit dengan versi 64-bit bernama sama, sehingga
aplikasi 32-bit diam-diam tidak beranimasi. Nama keluarannya kini dibedakan, dan im-dock
mencatat peringatan kalau helper-nya mati.

**Dock patah saat kursor masuk** (terutama dari samping): posisi ikon, ukuran, dan kotak
kaca diluncurkan sendiri-sendiri oleh Windows dan diulang tiap kursor bergerak, sehingga
tidak sampai bersamaan. Kini hanya kekuatan pembesaran yang berubah terhadap waktu (150 ms,
juga saat keluar), dan tiap frame layar seluruh baris dihitung darinya
(`dock\layout.rs: ramp, scaled`; `Dock::frame`). Diukur: jarak antar frame 17 ms.

**Dock tidak bisa dipanggil saat aplikasi terbuka** (mode auto-hide "smart"): jendela besar
berstatus "selalu di atas" bisa menutupi Dock, termasuk garis pemanggil di tepi bawah. Kini
Dock mengembalikan dirinya ke depan (`shell\zorder.rs`), seperti taskbar Windows. Jendela
kecil yang selalu di atas (widget notch, jam) dibiarkan, dan jendela yang memaksa dibiarkan
setelah 3 kali. Penyebab ini direproduksi dengan jendela uji; apakah itu yang terjadi pada
kejadian Anda belum pasti. Kalau terulang, log mencatat `dock: was covered by a window of …`
bila memang itu penyebabnya.

**Tombol tutup di preview tidak menutup jendela:** Windows (build 26300) membuang diam-diam
`SC_CLOSE` yang dikirim proses latar belakang. Kini dipakai `WM_CLOSE`.

Test yang dulu bergantung pada pengaturan Anda (Launchpad atau Recycle Bin yang dimatikan
membuatnya gagal) kini memakai pengaturan sendiri.

## Verifikasi

- `scripts\e2e-settings.ps1`: Settings menulis file dan diterapkan, layar penuh,
  `WM_DISPLAYCHANGE` tiruan
- `scripts\e2e-dockontop.ps1`: Dock tetap terjangkau saat ada jendela besar selalu di atas
- Autostart diuji dengan task sementara (`IMDOCK_TASK_NAME`): dibuat, dijalankan Task
  Scheduler, dihapus
- `scripts\soak.ps1 -Minutes N`: minimize/restore 64 dan 32-bit, Launchpad, Settings, muat
  ulang pengaturan, perubahan layar

Hasil uji ketahanan 7 menit (45 siklus): handle 753 ke 767, GDI 45, USER 45 ke 46, thread
24, tidak ada kebocoran. Pengulangan 3,5 menit: 52 dari 52 minimize dan restore beranimasi.

| Metrik (diam) | Hasil | Target |
|---|---|---|
| Private memory (im-dock + watchdog) | 32 MB | di bawah 50 MB |
| CPU | 0,007% | di bawah 0,05% |
| Handle | 633 (+139 watchdog) | di bawah 800 |

Saat dipakai terus-menerus (uji ketahanan), memory naik turun 43-54 MB, sesekali di atas
target 50 MB.

**Belum diuji:** uji ketahanan berjam-jam, autostart setelah restart sungguhan, sleep dan
resume, ganti resolusi atau skala sungguhan, game, dan antivirus.

## Tambahan sesudah Tahap 7

**Ikon bawaan yang lolos dari "Uniform icon shape" (Word, Excel, OneNote, Clock):** ikon
berbentuk bebas (lembaran dengan lencana, stopwatch) mengisi kotak pembatasnya sampai 90%,
sehingga dianggap "penuh kotak" dan hanya dipotong sudutnya. Kini ikon dianggap penuh kotak
hanya kalau keempat sudutnya juga terisi (`ui\mask.rs: corners_solid`); selain itu diberi kotak
putih seperti ikon lain. Dari 128 aplikasi di menu Start, 25 tetap penuh kotak (Claude, Photos,
Zed, dan sejenisnya), semuanya memang persegi.

**Tema ikon MyDockFinder** (`shell\icon_theme.rs`, `[dock] icon_theme`): `""` mati, `auto`
mengikuti `[themes] dockicons` di `config.ini` MyDockFinder, atau nama tema, atau path folder.
Nama berkas = nama `.exe` tanpa ekstensi; `pad` untuk Launchpad, `Trash_Empty` dan
`Trash_Full` untuk Recycle Bin, `folder` untuk folder; `_dark` untuk mode gelap. Aset tidak
disalin ke proyek atau repo. Hanya bagian ikon Dock; skin Dock, logo, jam, dan suara tema tidak
dipakai, begitu pula ikon di grid Launchpad.

Gambar PNG dari shell datang dengan alpha lurus, bukan terkali: piksel tepi yang hampir
transparan tampil terang (bintik di Launchpad, sudut putih di Recycle Bin). Kini dikonversi
(`shell\apps.rs: premultiply_if_straight`).

`cargo check -p shell` sendirian gagal karena fitur `Win32_System_Ole` hanya terpenuhi lewat
crate lain; sudah dicantumkan di `shell\Cargo.toml`.
