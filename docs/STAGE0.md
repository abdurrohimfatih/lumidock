# Tahap 0: hasil prototipe risiko

Diukur 30 November 2026 di Windows 11 build 26300 (Ryzen 5 7520U, Radeon 610M).

| Prototipe | Perintah | Status |
|---|---|---|
| Kaca Liquid Glass | `cargo run --release --bin glass` | **Layak** |
| Waktu tangkap jendela | `cargo run --release --bin capture` | **Layak** (PrintWindow) |
| Hide/restore taskbar | `cargo run --release --bin taskbar -- probe` | **Layak** (dengan jeda) |
| Terima tray icon | `cargo run --release --bin tray` | **Layak** |

Dua prototipe terakhir hanya boleh dijalankan setelah dock atau pengganti taskbar lain ditutup.

## Taskbar

- `ABM_SETSTATE` auto-hide membuat area kerja penuh; nilai lama bisa dikembalikan persis.
- `SW_HIDE` yang dipanggil **langsung** setelah auto-hide tidak bertahan: explorer
  menampilkan taskbar lagi. Kalau dipanggil setelah explorer selesai (jeda), tetap tersembunyi.
- Aplikasi memakai jeda, lalu memantau `EVENT_OBJECT_SHOW` untuk menyembunyikan ulang.

## Tray

Jendela bernama `Shell_TrayWnd` menerima 7 pesan untuk 4 ikon dalam 8 detik, tanpa kegagalan
penerusan ke taskbar asli. Belum dipastikan apakah semua aplikasi mendaftarkan ulang ikonnya.
Kalau taskbar tidak kembali: `cargo run --release --bin taskbar -- restore`.
Set `SPIKE_WARP=1` untuk memakai renderer software.

## Kaca

Host backdrop brush, efek saturasi D2D buatan sendiri, clip sudut membulat, dan
highlight tepi berfungsi pada jendela Win32 biasa. CPU time saat idle 0 ms selama 5 detik.

| Renderer Direct2D | Private memory | Handle |
|---|---|---|
| GPU (D3D hardware) | 29-37 MB | 1062 |
| Software (WARP) | 7 MB | 214 |

Tampilan keduanya sama. **Keputusan: UI memakai WARP.** Direct2D hanya menggambar ikon
dan teks sesekali; komposisi akhir tetap dikerjakan DWM.

## Tangkap jendela (jendela 1300x850 di proses lain)

| Cara | Waktu | Tambahan memory |
|---|---|---|
| PrintWindow (`PW_RENDERFULLCONTENT`) | 24-36 ms | tidak ada |
| Windows.Graphics.Capture, frame pertama | 80-140 ms | sekitar 25 MB (GPU) selama device hidup |

**Keputusan: genie memakai PrintWindow.** Device GPU untuk mesh warp dibuat saat animasi
lalu dilepas (private memory turun dari 26,6 ke 6,6 MB).

Belum diverifikasi, untuk tahap 6:
- PrintWindow pada aplikasi ber-GPU (browser, Electron).
- Memanggilnya saat thread target tertahan di hook. Kemungkinan lebih aman dipanggil dari
  dalam DLL dan hasilnya dikirim lewat shared memory.
- Waktu membuat device GPU di awal animasi.

## Catatan toolchain

Jangan menambah `rust-toolchain.toml`. File itu memicu rustup memperbarui toolchain MSVC;
pembaruannya gagal di tengah jalan dan merusak komponen `rust-src` (sudah dipasang ulang,
versi 1.100.0). Proyek ini memakai `rustup override set stable-x86_64-pc-windows-msvc`.
