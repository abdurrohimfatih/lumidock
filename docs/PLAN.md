# Plan: im-dock, pengganti taskbar Windows bergaya macOS

## Context

MyDockFinder berbayar dan bug-nya harus menunggu perbaikan dari developer. Tujuannya membuat aplikasi sendiri yang mirip, bertampilan macOS terbaru (27 "Golden Gate", Liquid Glass), ringan, dan terintegrasi dengan shell Windows. Folder `C:\Users\Lenovo\projects\im-dock` masih kosong (bukan repo git).

Keputusan Anda:
- Integrasi: taskbar diganti (explorer tetap jalan) **plus DLL hook**
- Bahasa: **Rust native**
- v1: Dock, Menu Bar + Control Center, **preview jendela + genie**, **Launchpad**
- Di luar v1: Stage Manager, hot corner, cuaca, monitor hardware, lirik, wallpaper dinamis, workshop tema

## Hasil analisis MyDockFinder di PC Anda

Sumber: proses yang berjalan, `config.ini`, `ico.ini`, dan `lang\English.ini` (daftar semua menu dan opsinya).

**Arsitektur:** `dock_64.exe` (UI, Direct2D/DirectComposition), `Mydock.exe` (service), `Dockmod*.exe/.dll` (hook), serta helper untuk tray, suhu, sudut layar, dan UiAccess.

**Pemakaian saat ini (4 proses):** sekitar 86 MB private / 143 MB working set. `dock_64` memakai CPU 0,12% saat idle (sampel 10 detik), 68 thread, 2024 handle.

**Fitur**

| Area | Fitur MyDockFinder | v1 |
|---|---|---|
| Dock | pin + app berjalan, magnification, indikator, loncat saat membuka, separator, folder (grid/fan), Recycle Bin, menu klik kanan, drag & drop, auto-hide pintar, posisi 4 sisi, multi-layar | Ya (posisi bawah dulu; kiri/kanan menyusul) |
| Menu bar | menu logo (About, Settings, Sleep, Restart, Shutdown, Lock, Logout), nama app + menu, tray, jam/tanggal, baterai, Wi-Fi, Bluetooth, volume, media, IME, search | Ya |
| Control Center | toggle, slider volume/brightness, media, output audio, dark mode, proyeksi layar | Ya |
| Jendela | preview thumbnail, minimize genie/scale/suck | Preview + genie + scale |
| Launchpad | grid layar penuh, halaman, cari, urutkan, sumber Start menu/desktop | Ya |
| Tampilan | tema, light/dark/auto, accent, blur & transparansi | Ya (tanpa editor tema) |
| Lainnya | Stage Manager, hot corner, cuaca, monitor, lirik, notifikasi app, sudut layar bulat | Tidak |

## Teknologi dan arsitektur

- Rust (toolchain MSVC, sudah terpasang; dipin di `rust-toolchain.toml` karena default Anda GNU) dan crate `windows` (windows-rs).
- Render: Windows.UI.Composition + Direct2D + DirectWrite. Animasi dijalankan oleh compositor Windows, sehingga hemat CPU. Tanpa Electron/WebView.
- Event-driven: tidak ada polling; saat idle hanya jam yang diperbarui per menit.

```
im-dock/
  crates/
    app/       im-dock.exe: message loop, dock, menubar, control_center,
               launchpad, preview, genie, settings, mode --watchdog
    ui/        material glass, animasi spring, teks, ikon, widget
    shell/     daftar jendela, daftar app & ikon, tray host, appbar, taskbar
    system/    audio, brightness, Wi-Fi, Bluetooth, power, media, tema
    hook/      DLL hook (x64 dan x86)
    hook-host32/  helper kecil untuk aplikasi 32-bit
    common/    config, log, protokol pesan app <-> hook
```

Config di `%APPDATA%\im-dock\config.toml` (hot reload); log dan crash dump di `%LOCALAPPDATA%\im-dock\`.

## Integrasi ke Windows

| Kebutuhan | Cara |
|---|---|
| Sembunyikan taskbar | auto-hide + sembunyikan `Shell_TrayWnd`; terapkan lagi saat explorer restart (`TaskbarCreated`) |
| Ruang menu bar | AppBar (`SHAppBarMessage`) |
| Daftar jendela | `SetWinEventHook`, shell hook |
| Tray icon | jendela host `Shell_TrayWnd` yang meneruskan pesan ke taskbar asli (teknik pustaka ManagedShell/RetroBar), tanpa injeksi |
| Preview | `DwmRegisterThumbnail` |
| Ikon & app | `IShellItemImageFactory`, `shell:AppsFolder` (termasuk app Store) |
| Control Center | Core Audio, WMI/DDC-CI (brightness), WLAN API, WinRT Radios/Media, powrprof |
| Genie | DLL hook + tangkapan jendela + mesh warp Direct3D |

### Aturan DLL hook (bagian paling rawan)

- Satu tugas saja: menangkap minimize/restore (`SetWindowsHookEx`, `WH_CBT`) dan mematikan animasi bawaan jendela itu.
- Dipasang **per thread jendela target**, bukan global, sehingga game dan proses di blacklist tidak pernah disuntik.
- Komunikasi ke app memakai batas waktu; kalau app macet atau mati, minimize tetap berjalan normal.
- Bisa dimatikan di config; semua fitur lain tetap jalan tanpa DLL.

## Tampilan (macOS 27)

- Liquid Glass: blur latar, saturasi, tint, garis highlight di tepi, sudut squircle, **slider transparansi** seperti macOS 27 (default di tengah).
- Menu ringkas dengan sedikit ikon, light/dark/auto, animasi spring.
- Ikon aplikasi diberi mask squircle; paket ikon sendiri bisa ditaruh di folder tema.
- Aset MyDockFinder dan font/ikon milik Apple tidak disalin ke proyek; glyph dibuat sendiri, font Segoe UI Variable.

## Keterbatasan yang perlu Anda tahu

- Efek kaca mirip, tetapi tidak identik: **pembiasan (refraksi) tidak ditiru** karena perlu menangkap layar terus-menerus (boros). Kekuatan blur latar bawaan Windows mungkin tidak bisa diatur penuh.
- Windows tidak punya menu bar global. Isinya: nama app + menu umum yang mengirim shortcut, dengan definisi per aplikasi.
- Night Light, Focus, dan Airplane Mode tidak punya API resmi: v1 membuka halaman Settings.
- Notification Center: v1 membuka panel bawaan Windows (Win+N).
- Daftar Wi-Fi membutuhkan izin Location di Windows 11.
- Jendela yang berjalan sebagai Administrator tidak bisa di-hook (tanpa animasi genie).
- DLL yang tidak ditandatangani bisa dicurigai antivirus atau anti-cheat.
- Ganti perangkat output audio memakai antarmuka tak terdokumentasi dan bisa rusak setelah update Windows.

## Tahapan

Setiap tahap menghasilkan sesuatu yang bisa dijalankan dan Anda coba.

| Tahap | Isi | Selesai bila |
|---|---|---|
| 0. Prototipe risiko | kaca di build 26300, ukur RAM dasar, hide/restore taskbar, terima tray icon, waktu tangkap untuk genie | Terbukti layak, atau pendekatannya diubah dan dilaporkan ke Anda |
| 1. Fondasi | `git init`, workspace, config, log, crash handler, **watchdog yang memulihkan taskbar**, hotkey darurat, UI kit | Kill paksa app, taskbar kembali sendiri |
| 2. Dock | semua fitur Dock di tabel; impor daftar pin dari `ico.ini` Anda | Dipakai harian menggantikan dock lama |
| 3. Menu bar | menu logo, nama app, jam, status, tray | Tray app berfungsi (klik kiri/kanan) |
| 4. Control Center | panel + popup Wi-Fi, Bluetooth, suara, baterai | Setiap kontrol mengubah sistem sungguhan |
| 5. Preview & Launchpad | thumbnail, grid, pencarian | |
| 6. Hook & genie | DLL x64/x86, animasi genie dan scale | Mulus di app umum, aman saat app dimatikan |
| 7. Penyempurnaan | jendela Settings, autostart (Task Scheduler), fullscreen/game, multi-layar | Soak test lolos |

Tahap 0 sampai 2 adalah milestone pertama. Ini proyek besar yang akan memakan banyak sesi.

## Target performa

Diukur di PC Anda (Ryzen 5 7520U, 1920x1080 @60 Hz, skala 125%). Ini target, dibuktikan sejak tahap 0.

| Metrik | MyDockFinder | Target im-dock |
|---|---|---|
| Private memory total | sekitar 86 MB | di bawah 50 MB |
| CPU idle | 0,12% | di bawah 0,05% |
| Handle | 2024 | di bawah 800 |

## Verifikasi

- `cargo test` untuk logika murni (rumus magnification, filter jendela, parsing pesan tray, config) dan `cargo clippy`.
- Script `scripts\measure.ps1`: memory, CPU idle, handle, dan thread; dibandingkan dengan angka di atas.
- Uji manual per tahap: restart explorer, kill paksa app, sleep/resume, ganti skala DPI, app fullscreen, app Administrator.
- Soak test beberapa jam untuk mendeteksi kebocoran.
- Saat uji coba, MyDockFinder harus ditutup dulu (keduanya berebut taskbar). Saya akan minta Anda menutupnya, bukan mematikannya sendiri.

## Yang akan diunduh saat eksekusi

Crate Rust dari crates.io dan target `i686-pc-windows-msvc` lewat rustup (untuk hook 32-bit).

## Referensi

- [9to5Mac: macOS 27 Golden Gate](https://9to5mac.com/2026/09/14/macos-27-golden-gate-now-available-here-is-everything-new/)
- [9to5Mac: perubahan desain Golden Gate](https://9to5mac.com/2026/06/09/macos-27-golden-gate-includes-these-changes-that-tahoe-critics-will-appreciate/)
- [RetroBar](https://github.com/dremin/RetroBar), [ManagedShell](https://github.com/Slion/ManagedShell)
- [Microsoft: CreateHostBackdropBrush](https://learn.microsoft.com/en-us/uwp/api/windows.ui.composition.compositor.createhostbackdropbrush)
- [Win32Acrylic](https://github.com/ALTaleX531/Win32Acrylic)
