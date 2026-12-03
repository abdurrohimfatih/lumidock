# Tahap 4: Control Center (status 30 November 2026)

## Sudah ada

| Dibuka dari | Isi |
|---|---|
| ikon pengaturan | Wi-Fi, Bluetooth, mode gelap, kecerahan, volume, media, layar, kunci |
| ikon Wi-Fi | nyalakan/matikan, daftar jaringan, sambung ke jaringan tersimpan, putuskan |
| ikon Bluetooth | nyalakan/matikan, perangkat terpasang (hanya tampil saat Bluetooth aktif) |
| ikon volume | slider, bisukan, pilih perangkat keluaran |
| ikon baterai | persen, sumber daya, perkiraan sisa |
| tombol Layar | kecerahan, proyeksi (PC saja, duplikat, perluas, layar kedua) |

Esc kembali ke halaman utama, lalu menutup. Klik di luar menutup.

## Yang diteruskan ke Windows

- Night light, Fokus, Mode pesawat: tidak ada API resmi, membuka halaman Settings.
- Jaringan baru (belum tersimpan): membuka flyout Wi-Fi Windows untuk kata sandi.
- Menyambungkan perangkat Bluetooth: halaman Settings.
- Mode daya: halaman Settings (PC ini hanya punya satu power plan).
- Notifikasi (klik jam): panel Windows.
- Kecerahan hanya untuk layar bawaan; monitor eksternal belum.

## Verifikasi

| Kontrol | Status |
|---|---|
| Kecerahan | **lewat UI**: `scripts\e2e-panel.ps1` membaca nilai dari Windows |
| Pilih output suara | dipanggil ke perangkat yang sedang aktif (hanya ada satu saat diuji) |
| Baca Wi-Fi, Bluetooth, media | `cargo test -p system --test hardware -- --ignored --nocapture` |
| Ubah volume | **belum**: suara sedang di-mute saat diuji |
| Nyalakan/matikan radio, sambung Wi-Fi | **belum** (akan memutus koneksi) |
| Mode gelap, kontrol media, proyeksi, kunci | **belum** |

Idle setelah panel dipakai: 31,8 MB private, CPU 0,007%, 776 handle (dua proses).

Catatan: `IPolicyConfig` (pilih output) tidak didokumentasikan Microsoft; bisa rusak setelah
update Windows. Set `LUMIDOCK_REDACT=1` untuk menyamarkan nama jaringan/perangkat saat
membuat screenshot.

## Bug yang diperbaiki di tahap ini

Berpindah dari satu menu atau panel ke yang lain membuat yang baru langsung tertutup
(sudah ada sejak tahap 3). Dijaga oleh `e2e-bar.ps1` dan `e2e-panel.ps1`.
