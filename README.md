# Lumidock

Pengganti taskbar Windows bergaya macOS (Dock, menu bar, Control Center, Launchpad, preview jendela, animasi genie).

Program ini dulu bernama im-dock. Saat pertama dijalankan, Lumidock menyalin isi
`%APPDATA%\im-dock` (pengaturan, pin, ikon, tema) ke `%APPDATA%\lumidock` dan mengganti tugas
autostart `im-dock` dengan `lumidock` kalau tadinya menyala. Folder lama tidak dihapus.

**Status:** Tahap 7 (Settings, autostart, penyempurnaan). Yang sudah, belum, dan catatan: [docs/STAGE7.md](docs/STAGE7.md), [STAGE6](docs/STAGE6.md), [STAGE5](docs/STAGE5.md), [STAGE4](docs/STAGE4.md), [STAGE3](docs/STAGE3.md), [STAGE2](docs/STAGE2.md).

## Menjalankan

Tutup dock atau pengganti taskbar lain yang sedang berjalan.

```
.\scripts\build.ps1
.\target\release\lumidock.exe
```

Pertama kali: `rustup target add i686-pc-windows-msvc` (untuk aplikasi 32-bit).

Pengaturan: menu logo > lumidock Settings, atau `lumidock.exe --settings`. Mulai bersama
Windows dinyalakan di sana (atau `lumidock.exe --autostart on`); matikan autostart dock
lain.

Animasi minimize memuat DLL kecil ke aplikasi yang ada di Dock. Untuk mematikannya, isi
`config.toml`:

```
[windows]
minimize_effect = "system"
```

Agar `Win+D` dan `Win+M` juga beranimasi, lumidock memantau keyboard: semua ketikan dilewatkan
pemantaunya, yang hanya memeriksa dua pintasan itu dan tidak menyimpan apa pun. Matikan
dengan `animate_show_desktop = false` di bagian `[windows]`.

Jendela yang baru dibuka otomatis diletakkan di tengah layar (area kerja di antara menu bar
dan Dock), sekali saja: jendela yang sudah ada saat lumidock mulai, yang maximize/layar penuh,
dan yang dipindah pengguna sesudahnya tidak disentuh. Matikan di Settings > Windows atau
`center_new = false` di bagian `[windows]`; program di `exclude` dan game Steam/Epic/Riot dilewati.

Tema ikon: taruh folder tema di `themes\` (di samping `lumidock.exe`, atau di
`%APPDATA%\lumidock\themes`), mis. `themes\Nama\icons\explorer.png`, lalu pilih di Settings > Dock >
Icon theme, atau `icon_theme = "Nama"` di bagian `[dock]`. Lumidock membaca PNG langsung dari folder
itu (tidak disalin). Ikon dicari menurut nama program (`explorer.png` untuk `explorer.exe`), dengan
varian `_dark` untuk mode gelap; `pad.png` untuk Launchpad, `trash_empty.png` dan `trash_full.png`
untuk Recycle Bin, `folder.png` untuk folder. Program yang tidak ada di tema tetap memakai ikon
aslinya, dan ikon yang Anda pilih sendiri di `dock.toml` didahulukan. Tema berlaku juga di grid
Launchpad (app Store dicari menurut program di manifest paketnya, mis. `calculatorapp.png`, lalu
menurut kata terakhir nama paketnya, mis. `windowsterminal.png`).
Settings menampilkan tiga
tema pertama; untuk yang lain, atau folder di luar `themes\`, tulis nama atau path-nya di
`icon_theme`. Tema bawaan disimpan di `assets\themes` dan disalin ke `themes\` oleh
`scripts\build.ps1` (lihat [assets/themes/README.md](assets/themes/README.md)). Yang disertakan:
`Default`, ikon buatan sendiri untuk Launchpad, Explorer, Settings, terminal, folder, dan
Recycle Bin. `icon_theme` kosong secara bawaan, jadi tema dipilih sendiri.

Ikon per aplikasi: klik kanan aplikasi di Dock atau di Launchpad > Change Icon…, pilih gambar
(PNG, JPG, BMP, atau ICO); Reset Icon mengembalikan ikon aslinya. Pilihan ini mengalahkan tema
ikon dan `icon` di `dock.toml`, dan berlaku sekaligus di Dock dan Launchpad untuk aplikasi yang
sama. Disimpan di `icons.toml` (nama aplikasi = path gambar; gambarnya tidak disalin, jadi
jangan dihapus atau dipindah). Web app Chrome/Edge/Brave dibedakan menurut ID-nya, bukan
program peramban.

Settings > Glass memuat semua pengaturan kaca. Toggle Transparent glass (mati = kaca pekat) dan
Blur (mati = tanpa backdrop kabur, desktop tampak tajam di balik warna); slider Color transparency
(pekat/beningnya warna latar) dan Blur amount (`[appearance] blur`, 0.0-1.0). Blur menambah kekaburan di atas blur bawaan Windows, jadi
0.0 sama dengan blur bawaan; Windows tidak menyediakan cara menguranginya.

Warna kaca Dock dan menu bar: Settings > Glass > Dock color / Menu bar color (Default, Blue,
Purple, Pink, Green), atau `color = "#RRGGBB"` di bagian `[dock]` dan `[menubar]` untuk warna
lain. Kosong = warna tema. Pekat/beningnya tetap mengikuti slider transparansi; teks otomatis
gelap atau terang mengikuti warna.

Keluar: menu logo > Quit lumidock, atau `Ctrl+Alt+Shift+Q`, atau `lumidock.exe --quit`.

Kalau taskbar Windows tidak muncul lagi: `.\target\release\lumidock.exe --restore-taskbar`

## File

| Lokasi | Isi |
|---|---|
| `%APPDATA%\lumidock\config.toml` | pengaturan, langsung berlaku saat disimpan |
| `%APPDATA%\lumidock\dock.toml` | daftar pin, urut dari kiri |
| `%APPDATA%\lumidock\icons.toml` | ikon pilihan per aplikasi (diatur lewat menu klik kanan) |
| `%APPDATA%\lumidock\menus.toml` | menu aplikasi buatan sendiri (opsional) |
| `%LOCALAPPDATA%\lumidock\lumidock.log` | log |
| `%LOCALAPPDATA%\lumidock\crash\` | minidump |

## Pengembangan

```
cargo test
cargo clippy --workspace --all-targets
.\scripts\e2e-taskbar.ps1   # menyembunyikan/memulihkan taskbar sungguhan
.\scripts\e2e-dock.ps1      # perilaku Dock tanpa mouse
.\scripts\e2e-bar.ps1       # menu bar, tray, ruang layar
.\scripts\e2e-bardesktop.ps1 # menu bar saat desktop aktif ("Desktop", tanpa menu)
.\scripts\e2e-dialog.ps1    # dialog Restart/Shut Down/Sign Out (hanya dibatalkan)
.\scripts\e2e-panel.ps1     # control center (mengubah kecerahan lalu mengembalikannya)
.\scripts\e2e-launchpad.ps1 # Launchpad dan preview jendela
.\scripts\e2e-peek.ps1      # peek dari preview, dan desktop selalu kembali
.\scripts\e2e-genie.ps1     # animasi minimize dan DLL hook, hanya pada jendela uji
.\scripts\e2e-flicker.ps1   # tidak ada kedipan saat minimize/restore
.\scripts\e2e-dockclick.ps1 # klik ikon Dock: preview tertutup, Dock tampil saat animasi
.\scripts\e2e-settings.ps1  # jendela Settings, layar penuh, perubahan layar
.\scripts\soak.ps1 -Minutes 120 # uji ketahanan; jalankan saat komputer ditinggal
cargo test -p system --test hardware -- --ignored --nocapture --test-threads=1
.\scripts\measure.ps1       # RAM, handle, thread, CPU idle
```

`crates/common` (config, log), `crates/shell` (taskbar, jendela, tray), `crates/system`
(baterai, volume, jaringan, Bluetooth, jam), `crates/ui` (render kaca),
`crates/app` (`lumidock.exe` dan watchdog), `crates/hook` dan `crates/hook-host32` (DLL animasi), `spikes` (prototipe Tahap 0,
lihat [docs/STAGE0.md](docs/STAGE0.md)).

Toolchain MSVC dipilih dengan `rustup override`. Jangan menambah `rust-toolchain.toml`.

Garis tepi Dock: Settings > Glass > Dock outline (nyala/mati), Outline color, dan Outline thickness,
atau `border`, `border_color` ("#RRGGBB"; kosong = kilau putih bawaan), dan `border_width`
(0.5-4 piksel) di bagian `[dock]`. Toggle kaca: `transparency_enabled` dan `blur_enabled` di
bagian `[appearance]`.

Menu bar yang mengikuti jendela: Settings > Glass > Menu bar color > Window, atau
`color = "window"` di bagian `[menubar]`. Warna diambil dari strip atas jendela maximize paling
depan, sekalipun jendela yang aktif lebih kecil (misalnya dialog file); tanpa jendela maximize,
menu bar tampil seperti di desktop. Warnanya berubah halus dan teks otomatis gelap atau terang. Di mode ini kaca menu bar
pekat penuh (tanpa wallpaper yang tembus), jadi persis sama dengan jendelanya; Color transparency
dan Blur tidak berlaku untuknya.

Saat desktop yang aktif (tidak ada jendela terbuka), menu bar hanya menampilkan "Desktop" tanpa
menu aplikasi dan tidak bisa diklik, seperti macOS. Di sampingnya ada menu File (folder atau dokumen baru,
Empty Recycle Bin), View (sembunyikan ikon desktop, wallpaper, pengaturan layar) dan Go (This PC,
Documents, Downloads, ...).
