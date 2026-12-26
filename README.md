<img src="assets/icon.svg" width="64" height="64" alt="T3 Code Navbar">

# T3 Code Navbar

Lightweight Windows 11 taskbar widget for monitoring T3 Code task status and provider quotas. Built with **Rust (Win32 + Direct2D + DirectWrite)** with no WebView or Electron overhead.

![T3 Code Navbar on Windows 11 taskbar](assets/screenshots/taskbar.png)

<p align="center">
  <img src="assets/screenshots/flyout.png" width="46%" alt="Flyout popover with provider quotas and pace indicators">
  &nbsp;&nbsp;
  <img src="assets/screenshots/settings.png" width="46%" alt="Settings window">
</p>

## Features

- **4 taskbar layouts**: `Single (5h+7d)`, `Dual 5h`, `All stacked`, and `Icon switcher` (clickable Antigravity, Claude Code, and Codex tabs).
- **5 UI states**: Running, Fail + Low quota (`<= 20%`), Idle, Loading/Syncing, and Offline (click to retry).
- **Flyout & pace indicator**: view detailed quotas, active tasks, and optional **Show pace indicator** (`Under`, `On`, `Ahead`) and **Show pace arrow** settings.
- **4 themes & native surfaces**: `Black`, `Dark`, `Light`, and `System` with acrylic blur on the taskbar widget and flyout, and a solid opaque Settings window.
- **System tray & settings**: Show/Hide widget, Refresh quota, Settings (including **Start with Windows** and optional cost estimate), saved automatically to `%APPDATA%\t3-code-navbar\settings.json`.
- **Keyboard accessible**: supports `Tab`/`Shift+Tab`, `Enter`/`Space`, arrow keys, and `Escape`.

## Data Sources

- **Quotas**: polled from `t3 usage limits` (Antigravity Gemini 5h/weekly + 3P, Codex, and Claude Code when reported by T3 Code). Missing providers are shown as `Unavailable`.
- **Dollar cost (optional)**: polled from `t3 usage cost` only when **Show dollar cost** is enabled (labeled as API-equivalent estimate).
- **Active tasks**: read strictly read-only from `%USERPROFILE%\.t3\userdata\statev2.sqlite` (with fallback to `t3 thread list --json`). **Retry** invokes `t3 thread send` and **Open T3 Code** focuses or launches T3 Code.
- **Demo mode**: strictly opt-in via `--demo` and labeled `Sample data`.

## Install (Windows 11)

### Quick install (using `.exe` from Releases)

Download `t3-code-navbar.exe` from the **Releases** page on this repository, then run:

```powershell
.\t3-code-navbar.exe --install
```

This installs per-user (no Administrator rights required), adds a Start Menu shortcut, registers optional Windows startup, and creates an entry under **Settings → Apps → Installed apps**.

### Build from source

Make sure Rust is installed, then run:

```powershell
git clone https://github.com/albiyandc/t3-code-navbar.git
cd t3-code-navbar
cargo test
cargo build --release
.\scripts\install.ps1
```

### Uninstall

Uninstall from **Settings → Apps → Installed apps**, or run:

```powershell
.\scripts\uninstall.ps1
# Add -PurgeSettings to also remove %APPDATA%\t3-code-navbar\settings.json
```

<details>
<summary><strong>CLI Flags</strong></summary>

- `--install` Install binary, icon, Start Menu shortcut, Installed apps entry, and autostart
- `--install-dir <dir>` Custom folder for `--install`
- `--no-autostart` Skip Windows startup registration
- `--no-launch` Do not launch the app after `--install`
- `--uninstall` Remove app, shortcut, startup, and Installed apps entry
- `--purge-settings` Also remove `%APPDATA%\t3-code-navbar` on uninstall
- `--quiet` Suppress confirmation and status dialogs
- `--demo` Use sample data labeled `Sample data`
- `--demo-state <running|fail-low|idle|syncing|offline>` Select sample state
- `--demo-layout <single|dual5h|stackedAll|switcher>` Override layout on startup
- `--open-settings` Open the Settings window on startup
- `--render-previews <dir>` Render 2x verification PNGs of layouts, states, flyout, and settings

</details>
