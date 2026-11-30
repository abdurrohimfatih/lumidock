# Tahap 2: Dock (status 30 November 2026)

## Sudah ada

- Pin + aplikasi berjalan, indikator, magnification, label nama, ikon seragam bergaya macOS
- Klik: buka, tampilkan, minimize, atau berpindah antar jendela; klik tengah: jendela baru
- Menu klik kanan (jendela, pin/lepas, administrator, lokasi file, tutup semua, separator)
- Drag untuk mengurutkan, menarik keluar untuk menghapus pin
- Drop file dari Explorer: pin program/folder, buka file dengan app, buang ke Recycle Bin
- Recycle Bin, animasi loncat saat membuka app
- Auto-hide `never` / `smart` / `always`, hilang saat aplikasi fullscreen
- Impor pin dari `ico.ini` MyDockFinder saat pertama kali dijalankan

## Belum ada

- Folder sebagai grid/fan (sekarang folder dibuka di Explorer)
- Dock di kiri, kanan, atau atas; multi-layar
- Menu bergaya kaca (sekarang menu bawaan Windows)
- Launchpad (tahap 5)

## Diverifikasi otomatis

`cargo test`, `scripts\e2e-dock.ps1`, `scripts\e2e-taskbar.ps1`, `scripts\screenshot.ps1`.

Idle 20 detik: 32,8 MB private (dua proses), CPU 0%, 687 handle, 23 thread.

## Kelancaran magnification

Laporan: pembesaran ikon patah-patah. Tiga penyebab, sudah diperbaiki:

1. Label nama digambar ulang di jalur gerakan mouse: p95 14,8 ms (satu frame 60 Hz = 16,7 ms).
   Sekarang label adalah visual di jendela Dock, digambar lebih dulu. p95 0,36 ms.
2. Animasi implisit diulang pada setiap gerakan mouse, sehingga ikon tertinggal. Sekarang
   animasi hanya saat masuk, keluar, dan drag.
3. Rumus posisi menggeser seluruh Dock sekitar 2,4 px setiap melewati celah ikon.
   Rumus baru dijaga oleh test `edges_hold_still...` dan `no_sudden_steps`.

Kelancaran di layar belum bisa diukur otomatis; perlu dinilai langsung.

## Belum diverifikasi (butuh mouse sungguhan)

Klik, hover bergerak, menu, drag urut, drop file, loncat saat membuka, ikon Recycle Bin
yang berubah penuh/kosong, tema terang, ganti skala DPI.

## Dipantau: kaca kadang hitam pekat

Host backdrop brush merender hitam, sehingga kaca hanya berupa warna tint di atas hitam.

- Pukul 9:47 prototipe `glass` merender blur dengan benar; sekitar pukul 10:36 prototipe
  yang sama persis merender hitam. Jadi bukan perubahan kode.
- Accent policy 3/4/5 (blur milik DWM) juga hitam.
- Windows melaporkan transparansi aktif, energy saver mati, dan efek komposisi
  didukung serta cepat. Aplikasi tidak bisa mendeteksi kondisi ini.
- Pukul 10:58, dengan charger terpasang, blur merender normal lagi tanpa perubahan kode kaca.
  Dugaan kuat: Windows tidak merender blur saat memakai baterai rendah. Belum dibuktikan
  dengan mencabut charger lagi.

Cara memeriksa: `cargo run --release -p spikes --bin backdrop`, lalu lihat
`spikes\out\backdrop-.png`. Garis warna harus tampak kabur di dalam kotak.
