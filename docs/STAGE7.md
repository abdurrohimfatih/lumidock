# Tahap 7: Penyempurnaan (status 1 Desember 2026)

## Jendela Settings

- Dibuka dari menu logo, menu klik kanan Dock ("Settingsâ€¦"), atau `lumidock.exe --settings`
- Tab General, Dock, Menu Bar, Windows; tombol membuka `config.toml`
- Hanya mengubah `config.toml` (dengan `toml_edit`, komentar dan susunan tetap); program
  menerapkannya lewat pemantau folder yang sudah ada. Slider ditulis saat dilepas
- Yang tidak ada di jendela (format jam, tinggi menu bar, daftar yang disembunyikan,
  shortcut, `exclude`) diubah di file

## Mulai bersama Windows

Task Scheduler, task `lumidock`, untuk pengguna ini saja dan tanpa hak admin
(`shell\autostart.rs`): dipicu saat masuk, prioritas normal, tetap jalan di baterai, tanpa
batas waktu. Task menjalankan `lumidock.exe --startup`, yang menunggu taskbar Explorer dulu.
Juga lewat `lumidock.exe --autostart on` / `off`.

- Task menunjuk ke file `.exe` yang dipakai saat dinyalakan. Kalau folder proyek dipindah,
  matikan lalu nyalakan lagi
- Matikan autostart dock atau pengganti taskbar lain, atau keduanya akan berebut taskbar

## Layar penuh, game, dan layar

- Aplikasi layar penuh di depan: Dock dan menu bar hilang, **pemantau keyboard dilepas**
- Jendela yang sudah layar penuh saat pertama terlihat tidak diberi DLL
- Resolusi atau skala berubah: gambar jendela yang tersimpan dibuang, Settings dan
  Launchpad ditutup, Dock dan menu bar ditata ulang

## Multi-layar

Ditunda (Anda memakai satu layar). Dock dan menu bar selalu di layar utama.

## Perbaikan

`cargo build` biasa dulu menimpa helper 32-bit dengan versi 64-bit bernama sama, sehingga
aplikasi 32-bit diam-diam tidak beranimasi. Nama keluarannya kini dibedakan, dan lumidock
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
kejadian Anda belum pasti. Kalau terulang, log mencatat `dock: was covered by a window of â€¦`
bila memang itu penyebabnya.

**Tombol tutup di preview tidak menutup jendela:** Windows (build 26300) membuang diam-diam
`SC_CLOSE` yang dikirim proses latar belakang. Kini dipakai `WM_CLOSE`.

Test yang dulu bergantung pada pengaturan Anda (Launchpad atau Recycle Bin yang dimatikan
membuatnya gagal) kini memakai pengaturan sendiri.

## Verifikasi

- `scripts\e2e-settings.ps1`: Settings menulis file dan diterapkan, layar penuh,
  `WM_DISPLAYCHANGE` tiruan
- `scripts\e2e-dockontop.ps1`: Dock tetap terjangkau saat ada jendela besar selalu di atas
- Autostart diuji dengan task sementara (`LUMIDOCK_TASK_NAME`): dibuat, dijalankan Task
  Scheduler, dihapus
- `scripts\soak.ps1 -Minutes N`: minimize/restore 64 dan 32-bit, Launchpad, Settings, muat
  ulang pengaturan, perubahan layar

Hasil uji ketahanan 7 menit (45 siklus): handle 753 ke 767, GDI 45, USER 45 ke 46, thread
24, tidak ada kebocoran. Pengulangan 3,5 menit: 52 dari 52 minimize dan restore beranimasi.

| Metrik (diam) | Hasil | Target |
|---|---|---|
| Private memory (lumidock + watchdog) | 32 MB | di bawah 50 MB |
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

**Tema ikon** (`shell\icon_theme.rs`, `[dock] icon_theme`): `""` mati, nama folder di
`themes\` (di samping `lumidock.exe`, lalu `%APPDATA%\lumidock\themes`), atau path folder.
Settings > Dock > Icon theme menampilkan Off dan tiga tema pertama. Nama berkas = nama `.exe`
tanpa ekstensi; `pad` untuk Launchpad, `Trash_Empty` dan `Trash_Full` untuk Recycle Bin,
`folder` untuk folder; `_dark` untuk mode gelap. Tema bawaan: `assets\themes`, disalin ke
`target\release\themes` oleh `scripts\build.ps1`; hanya aset buatan sendiri yang boleh masuk.
Tema juga dipakai di grid Launchpad (`launchpad\loader.rs`): program desktop dicari menurut nama
`.exe` di balik entrinya, app Store menurut program yang ditulis manifest paketnya
(`shell\apps.rs: package_program`, mis. `CalculatorApp.exe`), lalu menurut kata terakhir nama
paketnya (`Microsoft.WindowsTerminal` menjadi `windowsterminal`). Entri yang hanya menjalankan
`explorer.exe` (pintasan folder) tidak dianggap File Explorer. Gambar tema dipakai apa adanya,
tanpa tile seragam.

Gambar PNG dari shell datang dengan alpha lurus, bukan terkali: piksel tepi yang hampir
transparan tampil terang (bintik di Launchpad, sudut putih di Recycle Bin). Kini dikonversi
(`shell\apps.rs: premultiply_if_straight`).

`cargo check -p shell` sendirian gagal karena fitur `Win32_System_Ole` hanya terpenuhi lewat
crate lain; sudah dicantumkan di `shell\Cargo.toml`.

**Warna kaca Dock dan menu bar** (`[dock] color`, `[menubar] color`, `ui\theme.rs: Theme::tinted`):
`"#RRGGBB"` menggantikan warna dasar kaca; alpha-nya tetap dari slider transparansi. Warna teks
dan titik ikut menyesuaikan kecerahan warna (gelap di atas warna terang, putih di atas warna
gelap). Yang berwarna hanya Dock (termasuk preview jendela) dan menu bar; Launchpad, panel, dan
menu tetap warna tema. Nilai yang bukan hex ditolak seperti salah ketik lain, dan pengaturan
sebelumnya dipertahankan. Settings hanya menyediakan lima pilihan cepat; warna bebas lewat file.

**Dua slider kaca** (`[appearance] transparency` dan `blur`): Color transparency mengatur
seberapa pekat warna dasar kaca (seperti sebelumnya), Blur menambahkan Gaussian blur D2D di atas
backdrop DWM (`ui\effect.rs`, simpangan baku (`standard deviation`) 0 sampai 24 px; `Theme::blur`). Blur
bawaan Windows tetap menjadi batas bawahnya: 0.0 tidak menambah efek apa pun (tanpa biaya), dan
tidak ada cara untuk mengurangi blur DWM. Berlaku untuk semua jendela kaca (Dock, menu bar,
Launchpad, panel, menu); `GlassWindow::set_theme` membuat ulang brush bila nilainya berubah.

**Belum terbukti secara visual:** di PC pengembangan (mode gelap), kaca tampil hitam pekat di
latar uji sehingga beda blur tidak terlihat di tangkapan layar. Yang terbukti: efek dibuat tanpa
galat, nilai ditulis dan dimuat ulang, dan semua uji lolos.

**Jendela Settings tampil di Dock** saat terbuka, seperti aplikasi lain, dengan ikon roda gigi
yang digambar sendiri (`Gfx::settings_icon`; `lumidock.exe` tidak punya ikon). Syaratnya tiga:
jendelanya diberi judul dan gaya `WS_EX_APPWINDOW` (`GlassWindow::set_listed`), pemindai jendela
tidak lagi melewatkannya (`LISTED_OWN_CLASSES` di `shell\tasks.rs`; jendela kita yang lain tetap
dilewatkan), dan Dock diminta memindai ulang saat Settings dibuka atau ditutup, karena event
dari proses sendiri memang dibuang (`WINEVENT_SKIPOWNPROCESS`). Belum diuji: klik ikonnya untuk
membawa Settings ke depan, dan preview jendelanya (jendela komposisi mungkin kosong di thumbnail).

**Tab Glass di Settings:** semua pengaturan kaca dikumpulkan di satu tab (General kembali tiga
baris): toggle `transparency_enabled` (mati: warna kaca pekat penuh) dan `blur_enabled` (mati:
backdrop DWM disembunyikan, sehingga desktop tampak tajam di balik warna), slider transparansi
dan blur, warna Dock dan menu bar, serta garis tepi Dock. `Theme` kini membawa `backdrop`.

**Garis tepi Dock** (`[dock] border`, `border_color`, `border_width`; `GlassWindow::set_edge_style`):
tanpa warna tetap kilau putih bergradasi seperti sebelumnya, dengan warna jadi garis polos.
Ketebalan 0.5-4 px dalam piksel fisik, dan garisnya selalu digambar di dalam tepi kaca.
Hanya Dock; jendela kaca lain (preview, Launchpad, panel) tidak berubah.

**Menu bar mengikuti warna jendela** (`[menubar] color = "window"`): saat jendela aktif berganti
atau bergeser, lumidock menyalin strip tipis (8 px logis, mulai 3 px dari tepi atas jendela itu,
di bawah menu bar dan tanpa sudut membulat) dari layar yang sudah dikomposisi (`ui\capture.rs:
screen_color`, satu `BitBlt` kecil), mengambil warna **median** tiap kanalnya, lalu memberikannya
ke `MenuBar::retint`. Strip sengaja tipis dan memakai median: strip setinggi 32 px dengan rata-rata
ikut menjangkau baris menu atau toolbar di bawah title bar (VLC: menu bar tampak lebih terang
dari title bar-nya, dan berbeda lagi antara jendela maximize dan biasa), dan rata-rata ikut
tertarik oleh teks serta tombol. Dijaga `scripts\e2e-barcolor.ps1` dengan jendela berjudul
berwarna di atas badan terang. Warna berpindah halus (350 ms, animasi DWM), dan teks digambar ulang hanya bila
harus berganti gelap/terang. Tanpa polling: pemicunya hanya pergantian jendela aktif (dibaca
dua kali, 150 ms dan 700 ms kemudian, karena jendela yang baru maju mungkin belum selesai
digambar) dan perpindahan jendela aktif (400 ms setelahnya).

Kaca menu bar dibuat pekat penuh di mode ini (`Theme::solid`: alpha 255, tanpa backdrop), sebab
transparansi akan memperlihatkan wallpaper yang kabur dan membuat warnanya kusam.

Batas: yang dibaca adalah yang tampak di layar, jadi jendela lain yang menutupi strip itu ikut
terbaca; isi yang digulirkan atau diganti tanpa jendelanya bergeser tidak memicu pembacaan
ulang; video yang dilindungi hak cipta dapat terbaca hitam. Selisih di bawah 5 per kanal
diabaikan agar tidak berkedip. Bila tidak ada jendela (desktop) atau jendela layar penuh, bar
kembali ke warna tema; jendela milik lumidock sendiri (menu, Settings) tidak mengubah warna.
Diuji dengan `scripts\e2e-barcolor.ps1`.

**Desktop di menu bar** (`MenuBar::follow`, `tasks::is_desktop`): saat desktop yang aktif (jendela
terakhir di-minimize, atau Show desktop), fokus jatuh ke `Progman`/`WorkerW`. Dulu `program_of`
mengabaikannya sehingga bar terus memakai nama dan menu aplikasi terakhir. Kini bar menandai
`desktop`: nama berubah menjadi "Desktop", menu aplikasi (File, Edit, ...) dihilangkan, dan
"Desktop" hanya label (`hit` tidak mengenainya, jadi tidak ada sorotan hover maupun menu). Menu
logo dan sisi kanan tetap ada, seperti di macOS. Setelah jendela terakhir hilang, bar dibaca
ulang oleh `TIMER_REFRESH`. Diuji dengan `scripts\e2e-bardesktop.ps1`.

**Menu desktop**: di samping "Desktop" ada tiga menu yang tidak mengetik shortcut ke jendela mana
pun (`MenuBar::desktop_menu`, `shell\desktop.rs`): **File** (New Folder, New Text Document di folder
Desktop dengan nama bebas "New folder (2)", Open Desktop Folder, Empty Recycle Bin…), **View**
(Hide/Show Desktop Icons lewat perintah `0x7402` ke `SHELLDLL_DefView`, status dibaca dari
keterlihatan `SysListView32`; Change Wallpaper…; Display Settings…) dan **Go** (This PC,
Documents, Downloads, Pictures, Music, Videos, Recycle Bin lewat URI `shell:`). Item baru
diumumkan ke shell dengan `SHChangeNotify` agar langsung tampak di desktop.

**Taskbar setelah lumidock keluar** (`taskbar::verify_after_exit`, dipanggil watchdog 1,2 detik
sesudah proses utama berakhir): mencatat posisi taskbar, status cloak (DWM), dan jendela
`DesktopWindowContentBridge` yang menggambarnya (Windows 11), dan bila taskbar atau isinya tidak
benar-benar tampil di monitor, menampilkannya lagi (`ShowWindow`, `HWND_TOPMOST`) lalu
menyegarkannya dengan menyalakan dan mematikan auto-hide sekejap, seperti mengubah opsinya di
Settings. Dilewati bila ada salinan lumidock lain yang berjalan. Pemulihan darurat manual:
`lumidock.exe --restore-taskbar`.

**Dialog konfirmasi bergaya macOS** (`crates\app\src\dialog.rs`): Restart, Shut Down, dan Sign Out
di menu logo tidak lagi memakai `MessageBox` Windows (yang memblokir loop utama dan tampil dengan
gaya Windows). Kini muncul kartu kaca di tengah layar (sedikit di atas tengah) dengan ikon, judul
tebal yang melipat baris (`Gfx::paragraph`), satu kalimat penjelas, dan dua tombol kapsul: Cancel
dan tombol biru bawaan. Return memilih tombol biru, Escape membatalkan, hover menerangkan tombol.
Tidak menutup sendiri bila kehilangan fokus (seperti alert macOS). Lock dan Sleep tetap langsung
tanpa pertanyaan. Untuk screenshot dan uji: `LUMIDOCK_PREVIEW_DIALOG=restart|shutdown|signout`
membukanya saat start (`scripts\screenshot.ps1 -Dialog restart`), dan `scripts\e2e-dialog.ps1`
hanya membatalkan serta memastikan tidak ada `shutdown.exe` yang dijalankan.

**Sleep di komputer Modern Standby** (`shell\session.rs`): `SetSuspendState(false, ...)` meminta S3,
yang tidak ada di komputer S0 low power idle, sehingga Windows jatuh ke hibernate (bangun harus
dengan tombol power, muncul logo pabrikan; log Kernel-Power mencatat "Sleep Reason: Application
API" dan "The driver \Driver\ACPI ... stopped the power transition"). `NtInitiatePowerAction`
dengan parameter yang kami coba menghasilkan perilaku yang sama atau `0xC000000D`. Yang berhasil:
mengunci layar (`LockWorkStation`) lalu mengirim `WM_SYSCOMMAND`/`SC_MONITORPOWER` (2 = mati) ke
`Shell_TrayWnd`; log mencatat "The system is entering Modern Standby, Reason: SC_MONITORPOWER"
dan bangun cukup dengan keyboard. Dipakai bila `GetPwrCapabilities` melaporkan `AoAc` tanpa S3
(log start: `sleep: modern standby ...`); selain itu tetap `SetSuspendState`.
