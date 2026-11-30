# im-dock

Pengganti taskbar Windows bergaya macOS. Rencana lengkap: [docs/PLAN.md](docs/PLAN.md).

**Status:** Tahap 2 (Dock). Lihat [docs/STAGE2.md](docs/STAGE2.md) untuk yang sudah, belum, dan masalah terbuka.

## Menjalankan

Tutup MyDockFinder dulu.

```
cargo build --release
.\target\release\im-dock.exe
```

Keluar: klik kanan area kosong atau separator di Dock > Keluar, atau `Ctrl+Alt+Shift+Q`, atau `im-dock.exe --quit`.

Kalau taskbar Windows tidak muncul lagi: `.\target\release\im-dock.exe --restore-taskbar`

## File

| Lokasi | Isi |
|---|---|
| `%APPDATA%\im-dock\config.toml` | pengaturan, langsung berlaku saat disimpan |
| `%LOCALAPPDATA%\im-dock\im-dock.log` | log |
| `%LOCALAPPDATA%\im-dock\crash\` | minidump |

## Pengembangan

```
cargo test
cargo clippy --workspace --all-targets
.\scripts\e2e-taskbar.ps1   # menyembunyikan/memulihkan taskbar sungguhan
.\scripts\measure.ps1       # RAM, handle, thread, CPU idle
```

`crates/common` (config, log), `crates/shell` (taskbar), `crates/ui` (render kaca),
`crates/app` (`im-dock.exe` dan watchdog), `spikes` (prototipe Tahap 0,
lihat [docs/STAGE0.md](docs/STAGE0.md)).

Toolchain MSVC dipilih dengan `rustup override`. Jangan menambah `rust-toolchain.toml`.
