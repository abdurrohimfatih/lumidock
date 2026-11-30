# im-dock

Pengganti taskbar Windows bergaya macOS. Rencana lengkap: [docs/PLAN.md](docs/PLAN.md).

**Status:** Tahap 5 (preview jendela dan Launchpad). Yang sudah, belum, dan catatan: [docs/STAGE5.md](docs/STAGE5.md), [STAGE4](docs/STAGE4.md), [STAGE3](docs/STAGE3.md), [STAGE2](docs/STAGE2.md).

## Menjalankan

Tutup MyDockFinder dulu.

```
cargo build --release
.\target\release\im-dock.exe
```

Keluar: menu logo > Keluar im-dock, atau `Ctrl+Alt+Shift+Q`, atau `im-dock.exe --quit`.

Kalau taskbar Windows tidak muncul lagi: `.\target\release\im-dock.exe --restore-taskbar`

## File

| Lokasi | Isi |
|---|---|
| `%APPDATA%\im-dock\config.toml` | pengaturan, langsung berlaku saat disimpan |
| `%APPDATA%\im-dock\dock.toml` | daftar pin, urut dari kiri |
| `%APPDATA%\im-dock\menus.toml` | menu aplikasi buatan sendiri (opsional) |
| `%LOCALAPPDATA%\im-dock\im-dock.log` | log |
| `%LOCALAPPDATA%\im-dock\crash\` | minidump |

## Pengembangan

```
cargo test
cargo clippy --workspace --all-targets
.\scripts\e2e-taskbar.ps1   # menyembunyikan/memulihkan taskbar sungguhan
.\scripts\e2e-dock.ps1      # perilaku Dock tanpa mouse
.\scripts\e2e-bar.ps1       # menu bar, tray, ruang layar
.\scripts\e2e-panel.ps1     # control center (mengubah kecerahan lalu mengembalikannya)
.\scripts\e2e-launchpad.ps1 # Launchpad dan preview jendela
.\scripts\e2e-peek.ps1      # peek dari preview, dan desktop selalu kembali
cargo test -p system --test hardware -- --ignored --nocapture --test-threads=1
.\scripts\measure.ps1       # RAM, handle, thread, CPU idle
```

`crates/common` (config, log), `crates/shell` (taskbar, jendela, tray), `crates/system`
(baterai, volume, jaringan, Bluetooth, jam), `crates/ui` (render kaca),
`crates/app` (`im-dock.exe` dan watchdog), `spikes` (prototipe Tahap 0,
lihat [docs/STAGE0.md](docs/STAGE0.md)).

Toolchain MSVC dipilih dengan `rustup override`. Jangan menambah `rust-toolchain.toml`.
