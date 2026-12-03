# Tahap 6: Genie (status 30 November 2026)

Animasi saat jendela di-minimize dan di-restore: `genie` (bawaan), `scale`, atau `system`
(animasi Windows, tanpa DLL).

## Cara kerja

| Bagian | Isi |
|---|---|
| `crates\hook` (`lumidock_hook.dll`) | masuk ke aplikasi lain; hanya mengirim "jendela ini mau di-minimize/restore" lalu menunggu paling lama 1,5 detik |
| `crates\hook-host32` | memasang DLL 32-bit untuk aplikasi 32-bit; mati sendiri saat lumidock mati |
| `app\genie\server.rs` | thread tersendiri: menangkap jendela, mematikan animasi bawaan sesaat, menggambar animasi |
| `app\genie\hooks.rs` | memilih thread mana yang diberi DLL |
| `app\genie\store.rs` | gambar jendela yang di-minimize (setengah resolusi untuk jendela besar, terkompresi, maks. 12 MB) untuk animasi restore |
| `ui\warp.rs`, `ui\capture.rs`, `ui\sprite.rs` | bentuk animasi, tangkapan jendela, jendela overlay tembus klik |

## Cara mengambil gambar jendela

Aplikasinya tidak diminta menggambar, dan tidak ada apa pun yang tampil di layar:

1. DWM menggambar thumbnail jendela di jendela milik lumidock yang berada jauh di luar layar
2. Windows.Graphics.Capture (device Direct3D software) membaca jendela tersembunyi itu

Waktunya sekitar 90-130 ms (`ui\capture.rs`). Yang tidak dipakai, dan alasannya:

| Cara | Masalah |
|---|---|
| `PrintWindow` | tepat sebelum minimize, browser memberi gambar hitam, aplikasi Store (Settings) memberi splash screen berwarna aksen |
| Graphics.Capture langsung ke jendelanya | tidak ada frame untuk jendela yang sedang di-minimize |
| Menyalin thumbnail dari layar | salinannya harus ditampilkan: berkedip, terutama pada `Win+D` |

Sudah diperiksa utuh pada Kalkulator dan Brave,.

## Kapan ditangkap

| Peristiwa | Penangkap |
|---|---|
| Minimize lewat tombol atau Dock | DLL, `WH_CBT` / `HCBT_MINMAX` (sebelum ada yang bergerak) |
| Restore (termasuk lewat `Win+D` kedua) | DLL, `WH_CBT` / `HCBT_MINMAX` |
| `Win+D`, `Win+M` | pemantau keyboard di lumidock (`app\genie\keys.rs`) |

Beberapa jendela bisa beranimasi bersamaan (maksimal 6). Restore di tengah minimize membalik
animasinya. Selama ada animasi, Dock ditampilkan walaupun auto-hide, supaya jendela terlihat
masuk ke ikonnya.

## Win+D dan pemantau keyboard

`Win+D` tidak memberi tahu jendela sebelum bertindak: begitu kabarnya sampai, jendela sudah
dianggap minimized, aplikasi Store menampilkan splash screen, dan File Explorer menggambar
ulang. Karena itu lumidock memasang **low-level keyboard hook**: saat `Win+D` atau `Win+M`
ditekan, jendela paling depan dipotret dan ditutupi potretnya, baru tombolnya diteruskan ke
Windows. Hanya jendela depan yang dianimasikan.

**Hook itu dilewati semua ketikan** di sesi Anda. Kodenya hanya memeriksa D dan M saat tombol
Windows ditahan, meneruskan semuanya tanpa diubah, tidak menyimpan atau mencatat apa pun, dan
berjalan di thread sendiri sehingga ketikan lain tidak tertunda. Antivirus bisa
mencurigainya. Matikan dengan `animate_show_desktop = false` (Win+D lalu memakai animasi
Windows).

Setelah `Win+D`, status "selalu di atas" yang tiba-tiba muncul pada jendela di Dock dilepas
lagi: saat menguji, Zed beberapa kali tertinggal dalam status itu. Penyebabnya belum
diketahui.

Geser tiga jari di touchpad tidak lewat keyboard, jadi memakai animasi Windows.

## Aturan keamanan DLL

- Hanya dipasang pada thread jendela yang ada di Dock, tidak pernah global
- Tidak pernah: game (folder Steam, Epic, Riot, Xbox), program di `[windows] exclude`,
  program Administrator
- lumidock macet: aplikasi tetap minimize/restore setelah sekitar 1,5 detik
- lumidock mati: Windows melepas hook sendiri, aplikasi langsung normal
- Dikecualikan dari animasi: layar penuh dan jendela yang menolak ditangkap

## Keputusan yang berbeda dari rencana

- **Warp dihitung CPU, bukan Direct3D.** Bentuk genie bisa dihitung per baris piksel:
  tepi halus, tanpa menunggu device GPU dan tanpa memori GPU. Dibagi ke maksimal 4 core
- **Tanpa injeksi tidak memadai.** Menggerakkan irisan thumbnail DWM menghasilkan tepi
  bergerigi sekitar 32 fps (`spikes\src\bin\genie_slices.rs`)
- Animasi bawaan dimatikan dari proses lumidock, bukan dari dalam aplikasi

## Kalau animasi tidak muncul

Alasannya tercatat di log: `no animation for <program>: <alasan>`.

| Alasan | Arti |
|---|---|
| `no picture from when it was minimized` | di-minimize sebelum lumidock jalan, atau minimize-nya tanpa animasi |
| `full screen or protected` | layar penuh, atau jendela menolak ditangkap |
| `it has no dock icon` | dialog atau jendela alat |
| `too many at once` | sudah ada 6 animasi berjalan |

Program Administrator dan game tidak di-hook, jadi tidak tercatat.

## Keterbatasan

- Kehalusan, diukur di laptop dengan baterai pada jendela maximized 1920x1080: sekitar
  11 ms per jendela per frame (hitung 5,7 ms, tampil 5,4 ms). Satu jendela mendekati
  60 fps; empat sekaligus turun ke sekitar 20 fps
- Jendela maximized digambar hanya pada area kerja: File Explorer dan aplikasi Store
  melaporkan bingkai 9 piksel lebih tinggi, di bawah menu bar
- Setelah restore, gambar ditahan 150 ms lalu memudar 100 ms supaya jendela sempat
  menggambar dirinya
- Memory saat animasi naik sesaat (puncak 106 MB dengan empat jendela maximized), lalu
  kembali sekitar 31 MB
- Aplikasi tertunda sekitar 0,1-0,15 detik sebelum ter-minimize
- Hanya jendela yang punya ikon di Dock; animasi menuju Dock di tepi bawah
- DLL tidak ditandatangani; antivirus atau anti-cheat bisa mencurigainya

## Membangun

`.\scripts\build.ps1` (64-bit dan 32-bit). `cargo build --release` saja tidak
memperbarui bagian 32-bit.

## Verifikasi

`scripts\e2e-genie.ps1`, hanya pada jendela uji (64-bit dan 32-bit, lewat
`LUMIDOCK_HOOK_ONLY`): minimize/restore, maximized, dua jendela bersamaan, restore di tengah
minimize, lumidock dibekukan, dimatikan lewat config, dan dibunuh paksa. Dengan
`-ShowDesktop` juga `Win+D` sungguhan (memastikan hanya Windows yang menganimasikannya).
`scripts\e2e-flicker.ps1` mencuplik layar untuk memastikan tidak ada kedipan. Uji lain tidak
memuat DLL ke program apa pun.

Animasi mulai sekitar 0,16-0,17 detik setelah permintaan minimize (diukur di baterai).

**Belum diuji:** layar dengan skala berbeda, game, dan antivirus.
