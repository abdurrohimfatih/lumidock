# Tema ikon bawaan

Setiap folder di sini adalah satu tema ikon. `scripts\build.ps1` menyalin isi folder ini ke
`target\release\themes`, di samping `lumidock.exe`, sehingga tema muncul di Settings > Dock >
Icon theme. Tema yang tidak dipilih tidak mengubah apa pun: `icon_theme` kosong secara bawaan.

## Isi

**Default**: ikon buatan sendiri bergaya macOS (tile squircle dengan gradasi lembut; folder dan
Recycle Bin berdiri bebas). Mencakup Launchpad (`pad`), Explorer, Windows Settings
(`systemsettings`), terminal (`windowsterminal`, `cmd`, `powershell`, `pwsh`), folder, dan
Recycle Bin kosong/berisi, masing-masing dengan varian `_dark` untuk Recycle Bin. Program
lain memakai ikon aslinya.

Mengubah gambar: edit SVG di `Default\source\`, lalu jalankan `Default\source\render.ps1`
(perlu Edge atau Chrome) dan commit PNG hasilnya di `Default\icons\`.

## Struktur

```
assets\themes\
  Nama\
    icons\
      explorer.png        # untuk explorer.exe
      explorer_dark.png   # varian mode gelap (opsional)
      pad.png             # Launchpad
      trash_empty.png     # Recycle Bin kosong
      trash_full.png      # Recycle Bin berisi
      folder.png          # folder
```

- Nama berkas = nama `.exe` tanpa ekstensi, huruf besar/kecil tidak dibedakan.
- Berkas `*_mask.png` dilewati. Program yang tidak ada di tema memakai ikon aslinya.
- Folder `icons` boleh dihilangkan: PNG langsung di folder tema juga dibaca.
- Pengguna bisa menambah tema sendiri di `%APPDATA%\lumidock\themes`.

## Aturan isi

Hanya aset buatan sendiri atau berlisensi yang jelas. Jangan memasukkan ikon dari tema
dock lain, ikon milik Apple, atau logo aplikasi bermerek. Simpan sumbernya (misalnya SVG) di
`Nama\source\` agar mudah diubah; folder itu tidak dibaca aplikasi.
