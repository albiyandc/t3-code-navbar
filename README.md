<img src="assets/icon.svg" width="64" height="64" alt="T3 Code Navbar">

# T3 Code Navbar

Widget taskbar Windows 11 yang ringan untuk memantau status tugas dan kuota provider T3 Code. Dibangun dengan **Rust (Win32 + Direct2D + DirectWrite)** tanpa WebView atau Electron.

![T3 Code Navbar Preview](assets/taskbar-mockup.png)

## Fitur Utama

- **4 pilihan layout taskbar**: `Single (5h+7d)`, `Dual 5h`, `All stacked`, dan `Icon switcher` (tab Antigravity, Claude Code, dan Codex).
- **5 status UI**: Running, Fail + Low quota (`<= 20%`), Idle, Loading/Syncing, dan Offline (klik untuk retry).
- **Flyout & indikator pace**: menampilkan rincian kuota, tugas aktif, serta opsi **Show pace indicator** (`Under`, `On`, `Ahead`) dan **Show pace arrow**.
- **4 tema & tampilan native**: `Black`, `Dark`, `Light`, dan `System` dengan efek acrylic pada widget taskbar dan flyout, serta window Settings solid.
- **System tray & pengaturan**: Show/Hide widget, Refresh quota, Settings (termasuk **Start with Windows** dan opsi estimasi biaya), tersimpan otomatis di `%APPDATA%\t3-code-navbar\settings.json`.
- **Keyboard friendly**: mendukung navigasi `Tab`/`Shift+Tab`, `Enter`/`Space`, tombol panah, dan `Escape`.

## Sumber Data

- **Kuota**: diambil dari `t3 usage limits` (Antigravity Gemini 5h/weekly + 3P, Codex, dan Claude Code jika tersedia). Provider yang tidak dilaporkan server ditampilkan sebagai `Unavailable`.
- **Estimasi biaya (opsional)**: diambil dari `t3 usage cost` hanya saat **Show dollar cost** diaktifkan.
- **Tugas aktif**: dibaca *read-only* dari `%USERPROFILE%\.t3\userdata\statev2.sqlite` (fallback ke `t3 thread list --json`). Tombol **Retry** menjalankan `t3 thread send` dan **Open T3 Code** membuka/memfokuskan T3 Code.
- **Mode demo**: hanya aktif dengan flag `--demo` dan diberi label `Sample data`.

## Instalasi (Windows 11)

### Cara cepat (pakai `.exe` dari Releases)

Download `t3-code-navbar.exe` dari halaman **Releases** di repo ini, lalu jalankan:

```powershell
.\t3-code-navbar.exe --install
```

Aplikasi akan terpasang per-user (tanpa perlu Run as Administrator), lengkap dengan shortcut Start Menu, auto-start Windows, dan entri di **Settings → Apps → Installed apps**.

### Build dari source

Pastikan Rust sudah terpasang, lalu jalankan:

```powershell
git clone https://github.com/albiyandc/t3-code-navbar.git
cd t3-code-navbar
cargo test
cargo build --release
.\scripts\install.ps1
```

### Uninstall

Hapus lewat **Settings → Apps → Installed apps**, atau jalankan:

```powershell
.\scripts\uninstall.ps1
# Tambahkan -PurgeSettings jika ingin sekalian menghapus %APPDATA%\t3-code-navbar\settings.json
```

## CLI Flags

- `--install` Install binary, icon, shortcut Start Menu, entri Installed apps, dan autostart
- `--install-dir <dir>` Folder kustom untuk `--install`
- `--no-autostart` Lewati pendaftaran startup Windows
- `--no-launch` Jangan langsung jalankan aplikasi setelah `--install`
- `--uninstall` Hapus aplikasi, shortcut, startup, dan entri Installed apps
- `--purge-settings` Ikut hapus `%APPDATA%\t3-code-navbar` saat uninstall
- `--quiet` Sembunyikan dialog konfirmasi/status
- `--demo` Gunakan data contoh dengan label `Sample data`
- `--demo-state <running|fail-low|idle|syncing|offline>` Pilih status data contoh
- `--demo-layout <single|dual5h|stackedAll|switcher>` Override layout saat mulai
- `--open-settings` Langsung buka jendela Settings saat mulai
- `--render-previews <dir>` Render gambar PNG verifikasi 2x untuk layout, status, flyout, dan settings
