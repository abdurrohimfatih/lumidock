# Tahap 5: Preview jendela dan Launchpad (status 30 November 2026)

## Preview jendela

- Muncul saat kursor diam 450 ms di ikon aplikasi yang punya jendela; berpindah ke ikon
  lain setelah kursor diam 180 ms di sana
- Jalur dari ikon naik ke preview tidak menutup atau mengganti preview: area di atas ikon,
  celah antar ikon, dan bagian atas ikon sebelah diabaikan (`dock/preview.rs: aim`)
- Thumbnail hidup digambar Windows sendiri (`DwmRegisterThumbnail`), maksimal 8 jendela
- Klik: tampilkan jendela. Tombol ✕ atau klik tengah: tutup jendela
- Jendela yang di-minimize juga tampil: Windows menyimpan gambar terakhirnya
  (prototipe: `spikes\src\bin\minimized.rs`)
- **Peek:** kursor diam 400 ms di sebuah kartu menampilkan jendela aslinya di layar, seperti
  taskbar Windows; pindah kartu langsung berganti; kursor keluar dari preview mengembalikan
  desktop. Pengaturan `[dock] peek`, `peek_delay_ms`
- Peek memakai ekspor `dwmapi.dll` nomor 113 yang **tidak didokumentasikan**
  (`shell\peek.rs`). Peek tetap aktif walau proses pembuatnya mati, jadi dimatikan juga oleh
  watchdog, `--restore-taskbar`, dan saat app dijalankan lagi. Dijaga `scripts\e2e-peek.ps1`
- Semua jendela lumidock dikecualikan dari peek
- Setelah ikon diklik, preview-nya diam sampai kursor pindah ke ikon lain atau keluar Dock
- Pengaturan: `[dock] previews`, `preview_delay_ms`

## Launchpad

- Dibuka dari ikon paling kiri di Dock, menu logo, `Ctrl+Alt+Space`, atau
  `lumidock.exe --launchpad`
- Aplikasi dari `shell:AppsFolder` (Start menu), tautan web dan uninstaller disaring
- Ketik untuk mencari (awalan, awal kata, tengah, inisial seperti "vsc"), Enter meluncurkan
- Panah untuk memilih, PageUp/PageDown, roda mouse, atau geser dua jari (mendatar maupun
  tegak) untuk ganti halaman: satu geseran satu halaman (`scroll.rs`)
- Esc menghapus pencarian lalu menutup
- Klik kanan: buka, jalankan sebagai administrator, pertahankan di Dock
- Ikon dimuat di thread terpisah hanya untuk halaman yang dilihat, dilepas 60 detik
  setelah ditutup
- Pengaturan: `[launchpad] show_in_dock`, `hotkey`, `hidden`

Belum ada: folder, mengatur urutan dengan drag, sumber dari ikon desktop.

## Verifikasi

`scripts\e2e-launchpad.ps1`: buka/tutup (baris perintah dan ikon Dock), cari, geser
halaman, pin ke Dock, meluncurkan Character Map, preview (termasuk kursor naik dari ikon)
dan tombol tutupnya.

Memory (dua proses): awal 34 MB, Launchpad terbuka 43 MB, setelah ditutup dan sepuluh kali
buka-tutup sekitar 41-42 MB. CPU idle 0,02% atau kurang.

Belum diuji dengan mouse/keyboard sungguhan: jeda hover, berpindah dari ikon ke preview,
shortcut `Ctrl+Alt+Space`, scroll antar halaman.
