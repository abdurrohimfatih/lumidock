# Tahap 3: Menu bar (status 30 November 2026)

## Sudah ada

- Menu logo: Tentang PC, Pengaturan, Store, Task Manager, Tidur, Mulai ulang, Matikan,
  Kunci, Keluar akun (tiga terakhir yang berbahaya meminta konfirmasi)
- Nama aplikasi aktif beserta menunya. Isi menu adalah shortcut yang diketikkan ke jendela
  aktif; profil bawaan untuk browser, Explorer, dan umum; bisa diganti lewat
  `%APPDATA%\lumidock\menus.toml` (format: `crates\app\src\menubar\menus.toml`)
- Jam/tanggal, baterai, volume (scroll: atur, klik kanan: mute), jaringan, Bluetooth,
  bahasa input (kalau lebih dari satu), pencarian
- Ikon tray: klik kiri, kanan, tengah, ganda; tooltip; `hidden_tray` untuk menyembunyikan
- Ikon tray disimpan di balik tombol panah bawah (`tray_overflow`, default menyala); klik
  panah membuka jendela kaca berisi grid ikon (`overflow.rs`). `pinned_tray` menyisakan
  ikon tertentu langsung di menu bar
- Menu bergaya kaca (juga dipakai Dock), bisa dengan panah/Enter/Esc
- Bar hilang saat aplikasi fullscreen

## Klik ikon status

Sejak tahap 4 membuka Control Center (lihat STAGE4.md). Jam membuka panel notifikasi
Windows (Win+N), ikon cari membuka pencarian Windows (Win+S).

Belum ada: indikator media/lirik di bar.

## Cara kerja tray

`shell::tray` membuat jendela `Shell_TrayWnd` di thread sendiri, mencatat panggilan
`Shell_NotifyIcon`, lalu meneruskan semua pesan ke taskbar asli. Tanpa injeksi.

Karena jendela itu berada di depan explorer, pesan **AppBar** (milik lumidock maupun
aplikasi lain) juga lewat sini. Windows menaruh jawabannya di shared memory milik proses
pemilik jendela tersebut, yang tidak bisa dibuka explorer; tanpa terjemahan, pemesanan
ruang layar gagal diam-diam. `forward_appbar` menyalinnya ke memori explorer dan kembali.
Dijaga oleh `scripts\e2e-bar.ps1`.

Ikon volume, jaringan, dan baterai milik explorer disaring karena menu bar punya sendiri.

## Diverifikasi otomatis

`cargo test`, `scripts\e2e-bar.ps1`, `scripts\e2e-dock.ps1`, `scripts\e2e-taskbar.ps1`.

Idle 30 detik: 34,8 MB private (dua proses), CPU 0%, 766 handle, 22 thread.

## Belum diverifikasi

- Dengan aplikasi tray sungguhan: apakah semua ikon muncul dan menunya benar. Aplikasi yang
  meminta posisi ikonnya (`Shell_NotifyIconGetRect`) masih mendapat posisi taskbar asli,
  sehingga popup-nya bisa muncul di bawah layar.
- Ikon tray aplikasi yang berjalan sebagai Administrator mungkin menolak klik.
- Shortcut dari menu aplikasi pada program sungguhan.
- Aksi daya (tidak pernah dijalankan oleh uji), Win+N/A/S, hover antar menu, tema terang.

## Catatan: blur dan baterai

Di PC ini blur kaca hanya merender saat charger terpasang (dua kali diamati di tiap
keadaan). Saat memakai baterai, kaca tampil sebagai tint pekat. Penyebab di sisi Windows
belum diketahui.
