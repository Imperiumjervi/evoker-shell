**English** | [Español](README.es.md)

# Evoker Shell

![Rust](https://img.shields.io/badge/Rust-2024_edition-orange?style=flat-square)
![Wayland / Niri](https://img.shields.io/badge/Wayland-Niri-blue?style=flat-square)
![License: GPL-3.0](https://img.shields.io/badge/License-GPL--3.0-green?style=flat-square)
![Release](https://img.shields.io/badge/release-v0.1.0-informational?style=flat-square)

A lightweight, single-binary Wayland desktop shell written in pure Rust (`smithay-client-toolkit`, `tiny-skia`, `cosmic-text`) designed specifically for the [Niri](https://github.com/YaLTeR/niri) scrollable-tiling compositor.  
Self-contained in user space with adaptive WCAG AA palettes, zero webview/Electron overhead, and instant IPC control via `evoker ctl`.

---

## Verified Resource Usage

Measured on Arch Linux / CachyOS (`x86_64`) with the stripped release binary (`lto = "fat"`, `opt-level = "s"`, `codegen-units = 1`):

| Metric | Value | Notes |
| --- | --- | --- |
| **Release Binary** | **7.18 MiB** (`7,530,384 B`) | Single statically-optimized ELF (`target/release/evoker`) |
| **Live Daemon (post-restart)** | **~15.6 MiB PSS** / **~24.8 MiB RSS** | Active session with bars, wallpaper, MPRIS, D-Bus & tray (`4.9 MiB` Private Dirty) |
| **Isolated Idle Audit (`measure-rss.fish`)** | **~11.4 MiB PSS** / **~16.6 MiB RSS** | **0 kB** drift over 60 s idle window |
| **Test Suite** | **237 unit tests** | All passing (`cargo test --workspace`) |

![Live Resource Footprint](assets/preview/02-real-metrics.png)

---

## Components & Previews

### Desktop Bars & Wallpaper Backdrop (`evoker:bar-top`, `evoker:bar-bottom`, `evoker:wallpaper`)
Top bar (workspaces, active apps, clock, battery, system tray, power profile, quick panel & power triggers) and bottom bar (CPU/RAM telemetry, launcher trigger, MPRIS ticker, `CAP`/`REC`, volume), rendered over a native Wayland wallpaper surface with optional Niri overview backdrop support.

![Desktop Bars & Wallpaper](assets/preview/01-desktop-bars.png)

### Launcher (`evoker:launcher` — `APPS` / `ASCII` / `CLIP`)
Three-tab keyboard-first launcher for `.desktop` applications, ASCII emoticons, and native Wayland clipboard history (`wlr-data-control`).

![Launcher](assets/preview/03-launcher.png)

### Wallpaper Gallery & WCAG AA Palette (`evoker:gallery`)
Cascading thumbnail gallery with automatic contrast-checked WCAG AA palette extraction and live swatches.

![Wallpaper Gallery](assets/preview/04-gallery.png)

### Quick Panel (`evoker:quick`)
Unified control panel for Do Not Disturb (DND), Caffeine (idle-lock inhibit), Power Profiles, Wi-Fi (`NetworkManager`), and Bluetooth (`BlueZ`).

![Quick Panel](assets/preview/05-quick-panel.png)

### Calendar & Weather (`evoker:calendar`)
Interactive monthly calendar with Open-Meteo weather forecasts and bounded disk caching (`8 MiB` cap).

![Calendar and Weather](assets/preview/06-calendar-weather.png)

### Now Playing MPRIS & Lyrics (`evoker:media`, `evoker:lyrics`)
Interactive MPRIS media player popup with album art, progress bar, playback controls, and synchronized `.lrc` / LRCLIB lyrics viewer.

![Now Playing Media](assets/preview/07-media-lyrics.png)

### Audio & Metrics Popups (`evoker:audio`, `evoker:metrics`)
Volume, mute, audio sink selection, screen brightness controls, and live CPU/RAM/thermal breakdown.

![Audio and Brightness Popup](assets/preview/08-audio-metrics.png)

### Power & Session Menu (`evoker:power`)
Confirmation-guarded modal for Lock, Logout (`niri`), Suspend, Reboot, and Poweroff, plus quick `btop` launch.

![Power Menu](assets/preview/09-power-menu.png)

### Additional Built-in Components
- **Notifications & OSD (`org.freedesktop.Notifications`)**: Toast stack with DND filtering and volume/brightness/profile OSD overlays.
- **System Tray (SNI)**: StatusNotifierWatcher/Item support with clickable tray menu popup (`evoker:tray`).
- **Native PAM Lockscreen**: Wayland `ext-session-lock-v1` lock surface with direct PAM authentication (not captured via screen-grab by design).
- **Screen Capture & Recording (`CAP` / `REC`)**: Interactive/screen/window screenshots via `niri msg` and screen recording via `wf-recorder`.

---

## Compatible Distros & Required Packages

### Build Dependencies
`rust` (edition 2024 / Cargo), `pkg-config`, `pam` headers, `libpulse` headers (optional with `--no-default-features`), `libxkbcommon` headers.

### Runtime Dependencies
- **Required**: `niri`, `fish` (for installer/uninstaller scripts), `JetBrains Mono` font.
- **Optional (clean degradation if absent)**: `pipewire-pulse` (audio), `networkmanager` (Wi-Fi), `bluez` (Bluetooth), `power-profiles-daemon` (power profiles), `upower` (battery), `wf-recorder` (recording), `swayidle` (auto-lock/DPMS), `mpd-mpris` (MPD media), `btop` (terminal monitor).

| Distribution | Status | Build Packages | Runtime & Optional Packages |
| --- | --- | --- | --- |
| **Arch Linux / CachyOS** | Verified | `rust pkgconf pam libpulse libxkbcommon` | `niri fish ttf-jetbrains-mono` + optional: `pipewire-pulse networkmanager bluez power-profiles-daemon upower wf-recorder swayidle btop` |
| **Fedora (41+)** | Compatible | `rust cargo pkgconf-pkg-config pam-devel pulseaudio-libs-devel libxkbcommon-devel` | `niri fish jetbrains-mono-fonts` + optional: `pipewire-pulseaudio NetworkManager bluez power-profiles-daemon upower wf-recorder swayidle btop` |
| **Debian (Testing/Sid) / Ubuntu (24.04+)** | Compatible | `rustc cargo pkg-config libpam0g-dev libpulse-dev libxkbcommon-dev` | `niri fish fonts-jetbrains-mono` + optional: `pipewire-pulse network-manager bluez power-profiles-daemon upower wf-recorder swayidle btop` |
| **openSUSE Tumbleweed** | Compatible | `rust cargo pkgconf pam-devel libpulse-devel libxkbcommon-devel` | `niri fish jetbrains-mono-fonts` + optional: `pipewire-pulseaudio NetworkManager bluez power-profiles-daemon upower wf-recorder swayidle btop` |

> **Building without PulseAudio / `libpulse`:** compile with `cargo build --release -p evoker --no-default-features` to disable the `audio` feature cleanly.

---

## Installation & Uninstallation

User-level installation (no `sudo` required, manifest-tracked):

```fish
# Build release binary and install to ~/.local/bin/evoker
./scripts/install.fish

# Skip build if target/release/evoker is already compiled
./scripts/install.fish --skip-build

# Clean uninstall (preserves ~/.config/evoker by default)
./scripts/uninstall.fish

# Full uninstall including configuration files
./scripts/uninstall.fish --purge-config
```

- **Configuration files**:
  - `~/.config/evoker/config.toml` (template: [`config/config.example.toml`](config/config.example.toml))
  - `~/.config/evoker/swayidle.conf` (template: [`config/swayidle-evoker.example`](config/swayidle-evoker.example))
- **`niri-shell-switcher` integration**: `install.fish` automatically installs the [`evoker.fish`](config/niri-shell-switcher-evoker.fish) adapter when `niri-shell-switcher` is detected under `$HOME`, without touching `config.kdl` or other shells.

---

## CLI / IPC (`evoker ctl`) & Keybinds

Control the running daemon over `$XDG_RUNTIME_DIR/evoker/ipc.sock`:

| Command | Description |
| --- | --- |
| `evoker ctl status \| ping \| reload \| quit` | Daemon status JSON, health check, hot-reload config, clean shutdown |
| `evoker ctl launcher toggle [apps\|ascii\|clip]` | Toggle launcher on a specific tab (`launcher close` to dismiss) |
| `evoker ctl gallery toggle` | Toggle wallpaper gallery |
| `evoker ctl wallpaper set <path>` | Set wallpaper and refresh adaptive palette |
| `evoker ctl bar toggle [top\|bottom]` | Toggle top, bottom, or both bars |
| `evoker ctl quick toggle` | Toggle Quick Panel (`dnd`, `caffeine`, `wifi`, `bluetooth` also accept `on\|off\|toggle\|status`) |
| `evoker ctl calendar toggle` / `weather refresh` | Toggle calendar/weather popup or force weather refresh |
| `evoker ctl media [toggle\|play-pause\|next\|prev]` | Toggle Now Playing popup or control MPRIS playback (`lyrics toggle` for lyrics) |
| `evoker ctl audio toggle` / `metrics toggle` | Toggle Audio/Brightness or Metrics popup |
| `evoker ctl power toggle` / `power-profile toggle` | Toggle Power menu or cycle power profile |
| `evoker ctl cap [ui\|screen\|window]` | Take screenshot via Niri |
| `evoker ctl rec [toggle\|start\|stop\|status]` | Control `wf-recorder` screen recording |
| `evoker ctl lock` | Lock session via native `ext-session-lock-v1` + PAM |

See [`config/niri-binds.example.kdl`](config/niri-binds.example.kdl) for ready-to-use Niri keybindings and backdrop layer rules.

---

## License

Licensed under the **GNU General Public License v3.0 (GPL-3.0-only)**. See [`LICENSE`](LICENSE) for the full text.
