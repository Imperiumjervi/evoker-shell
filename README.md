**English** | [Español](README.es.md)

<div align="center">

# Evoker Shell

A lightweight, self-contained TUI-inspired Wayland desktop shell for [Niri](https://github.com/YaLTeR/niri), written in pure Rust.

![Rust](https://img.shields.io/badge/Rust-2024_edition-orange?style=flat-square)
![Wayland / Niri](https://img.shields.io/badge/Wayland-Niri-blue?style=flat-square)
![License: GPL-3.0](https://img.shields.io/badge/License-GPL--3.0-green?style=flat-square)
![Release](https://img.shields.io/badge/release-v0.2.2-informational?style=flat-square)

</div>

https://github.com/user-attachments/assets/5eeb9902-6eff-4f16-b3a7-c0166e4a7118

---

## Highlights

- **Native lockscreen.** Built-in `ext-session-lock-v1` with PAM authentication, automatic `pam_faillock` reset on unlock, OS lockout detection, wake-up clock refresh, optional once-per-session lock on startup (`general.lock_on_startup`), and configurable idle timeouts (`[idle]` / `5:ENERGÍA` tab via `swayidle`).
- **Fully self-contained shell.** Own daemon, `evoker:*` layer surfaces, isolated keybinds, and user-level files designed not to interfere with other shells. Switches cleanly to and from iNiR or Noctalia via [niri-shell-switcher](https://github.com/Imperiumjervi/niri-shell-switcher).
- **Adaptive Light / Dark mode & optional isolated app themes.** WCAG AA palette extracted from your wallpaper with an `auto`/`dark`/`light` selector (`palette.scheme`, Quick Panel toggle, and wallpaper-tinted light surfaces). Can optionally theme Kitty, Foot, Alacritty, `btop`, `rmpc`, GTK 3/4, Qt 5/6, Vesktop, and Spicetify with automatic backups and clean restore.
- **Low memory footprint.** `~20.6 MiB` PSS (`~10.1 MiB` private dirty) in a live session ([details](#resource-usage)).
- **Everything in one `9.5 MiB` binary.** Bars, launcher (`APPS` with Flatpak & `$XDG_DATA_DIRS` support, `ASCII`, `CLIP`), wallpaper gallery, notifications, OSD, tray, quick panel, MPRIS & synced lyrics, calendar & weather, draggable desktop widgets, screen recording, and GUI settings. No webview, no Electron, no QML.

## Quick start

```sh
git clone https://github.com/Imperiumjervi/evoker-shell
cd evoker-shell
sh scripts/install.sh
```

Then add the keybinds from [`config/niri-binds.example.kdl`](config/niri-binds.example.kdl). See [Requirements](#installation) first.

## Components

### Desktop & Overview

<table>
<tr>
<td align="center"><img src="assets/preview/desktop/desktop-preview.png" width="280"><br><sub><b>Full desktop &amp; bars (dark mode)</b></sub></td>
<td align="center"><img src="assets/preview/desktop/preview-light-mode.png" width="280"><br><sub><b>Adaptive light mode</b></sub></td>
<td align="center"><img src="assets/preview/desktop/overview-wallpaper.png" width="280"><br><sub><b>Niri overview &amp; wallpaper backdrop</b></sub></td>
</tr>
</table>

### Launcher, Gallery, Settings & Power

<table>
<tr>
<td align="center"><img src="assets/preview/components/launcher-apps.png" width="280"><br><sub><b>Launcher — APPS</b></sub></td>
<td align="center"><img src="assets/preview/components/launcher-ascii.png" width="280"><br><sub><b>Launcher — ASCII emoticons</b></sub></td>
<td align="center"><img src="assets/preview/components/launcher-clipboard.png" width="280"><br><sub><b>Launcher — Clipboard history</b></sub></td>
</tr>
<tr>
<td align="center"><img src="assets/preview/components/wallpaper-gallery.png" width="280"><br><sub><b>Wallpaper gallery &amp; WCAG AA palette</b></sub></td>
<td align="center"><img src="assets/preview/components/settings-gui.png" width="280"><br><sub><b>Settings GUI</b></sub></td>
<td align="center"><img src="assets/preview/components/power-menu.png" width="280"><br><sub><b>Power &amp; session menu</b></sub></td>
</tr>
</table>

### Popups, Notifications & OSD

<table>
<tr>
<td align="center"><img src="assets/preview/components/quick-panel.png" width="280"><br><sub><b>Quick panel</b></sub></td>
<td align="center"><img src="assets/preview/components/calendar-weather.png" width="280"><br><sub><b>Calendar &amp; weather</b></sub></td>
<td align="center"><img src="assets/preview/components/now-playing-popup.png" width="280"><br><sub><b>Now playing (MPRIS)</b></sub></td>
</tr>
<tr>
<td align="center"><img src="assets/preview/components/audio-brightness-popup.png" width="280"><br><sub><b>Audio &amp; brightness controls</b></sub></td>
<td align="center"><img src="assets/preview/components/power-profiles-popup.png" width="280"><br><sub><b>Power profiles</b></sub></td>
<td align="center"><img src="assets/preview/components/notifications.png" width="280"><br><sub><b>TUI notifications</b></sub></td>
</tr>
<tr>
<td align="center"><img src="assets/preview/components/osd-volume.png" width="280"><br><sub><b>OSD — Volume</b></sub></td>
<td align="center"><img src="assets/preview/components/osd-brightness.png" width="280"><br><sub><b>OSD — Brightness</b></sub></td>
<td align="center"><img src="assets/preview/components/osd-power-profile.png" width="280"><br><sub><b>OSD — Power profile</b></sub></td>
</tr>
</table>

### Desktop TUI Widgets

<table>
<tr>
<td align="center"><img src="assets/preview/widgets/widget-pomodoro.png" width="320"><br><sub><b>Pomodoro</b></sub></td>
<td align="center"><img src="assets/preview/widgets/widget-notes.png" width="320"><br><sub><b>Notes / Todo</b></sub></td>
</tr>
<tr>
<td align="center"><img src="assets/preview/widgets/widget-ping.png" width="320"><br><sub><b>Ping / Latency</b></sub></td>
<td align="center"><img src="assets/preview/widgets/widget-now-playing.png" width="320"><br><sub><b>Now playing widget</b></sub></td>
</tr>
</table>

<sub>Draggable 1:1 on the desktop, snapped inside bar insets, and persisted across restarts.</sub>

### Optional Isolated App Themes

<table>
<tr>
<td align="center"><img src="assets/preview/themes/theme-kitty-fish.png" width="280"><br><sub><b>Kitty &amp; Fish prompt</b></sub></td>
<td align="center"><img src="assets/preview/themes/theme-spicetify.png" width="280"><br><sub><b>Spicetify (EvokerTUI)</b></sub></td>
<td align="center"><img src="assets/preview/themes/theme-vesktop.png" width="280"><br><sub><b>Vesktop (dynamic CSS)</b></sub></td>
</tr>
</table>

## Resource usage

Measured on CachyOS / Arch Linux (`x86_64`, Intel N100) with the `v0.2.2` release binary (`opt-level = 3`, `lto = "thin"`, `strip = "debuginfo"` to keep readable backtraces in `crash.log`).

| Metric | Value |
| --- | --- |
| Release binary | `9.5 MiB` |
| Live session (`smaps_rollup`: bars, wallpaper, tray, MPRIS) | `~20.6 MiB` PSS / `~29.9 MiB` RSS / `~10.1 MiB` Private Dirty |
| After opening & closing gallery (`~250` wallpapers, `±6` window + `malloc_trim`, 5 s post-close) | `~24.0 MiB` PSS / `~32.7 MiB` RSS / `~12.3 MiB` Private Dirty |
| Automated tests (`evoker` + `evoker-core`) | `281` passing (`236` + `45`) |
| Workspace modularity (CI gate) | `0` `.rs` files > 800 lines |

<table>
<tr>
<td align="center"><img src="assets/preview/metrics/btop-footprint.png" width="430"><br><sub><b>Live `evoker` memory in `btop`</b></sub></td>
<td align="center"><img src="assets/preview/metrics/post-reboot-metrics.png" width="430"><br><sub><b>Clean post-reboot metrics</b></sub></td>
</tr>
</table>

## Installation

<details>
<summary><b>Requirements &amp; distro packages</b></summary>

- **Build:** Rust (`edition = "2024"`), `pkg-config`, PAM headers, `libxkbcommon` headers, `libpulse` headers (optional, see below).
- **Required at runtime:** `niri` and `JetBrains Mono` (automatic fixed cross-distro fallback to `JetBrainsMonoNL`, Nerd Font, or `DejaVu Sans Mono` with zero global fontconfig scanning). `fish` is only needed for `install.fish` and the `niri-shell-switcher` adapter.
- **Optional (modules hide cleanly if missing):** `pipewire-pulse` / `wpctl` / `pactl`, `brightnessctl`, `networkmanager`, `bluez`, `power-profiles-daemon`, `upower`, `wf-recorder`, `ffmpeg` (auto-remux `.mkv` to `.mp4`), `swayidle`, `btop`, `python3` (app theming hooks).

| Distribution | Status | Build packages |
| --- | --- | --- |
| Arch Linux / CachyOS | Verified | `rust pkgconf pam libpulse libxkbcommon ttf-jetbrains-mono` |
| Gentoo | Compatible (POSIX `sh`) | `dev-lang/rust sys-libs/pam media-libs/libpulse x11-libs/libxkbcommon virtual/pkgconfig media-fonts/jetbrains-mono` |
| Fedora 41+ | Compatible | `rust cargo pkgconf-pkg-config pam-devel pulseaudio-libs-devel libxkbcommon-devel jetbrains-mono-fonts` |
| Debian / Ubuntu 24.04+ | Compatible | `rustc cargo pkg-config libpam0g-dev libpulse-dev libxkbcommon-dev fonts-jetbrains-mono` |
| openSUSE Tumbleweed | Compatible | `rust cargo pkgconf pam-devel libpulse-devel libxkbcommon-devel jetbrains-mono-fonts` |

Without PulseAudio: `cargo build --release -p evoker --no-default-features`.

</details>

### POSIX installer (no `fish` required)

Works on Arch/CachyOS, Gentoo, Fedora, Debian/Ubuntu, and Void. User-level, no `sudo`.

```sh
sh scripts/install.sh                     # build, prompt for optional app themes, install to ~/.local/bin/evoker
sh scripts/install.sh --skip-build        # install an already-built target/release/evoker
sh scripts/install.sh --prefix DIR        # custom prefix
sh scripts/install.sh --with-app-themes   # non-interactive opt-in for isolated app themes
sh scripts/install.sh --no-app-themes     # skip app theming hooks
sh scripts/install.sh --with-sddm         # also install & enable the Evoker SDDM login theme (prompts for sudo)
sh scripts/install.sh --uninstall         # restore app themes, remove binary & hooks, keep config.toml
```

### SDDM login theme (live Evoker palette sync)

100 % opaque TUI SDDM theme ([`sddm/evoker/`](sddm/README.md)) adapted directly from Evoker's native lockscreen (pure `QtQuick`, Qt6/Qt5 compatible). Installing sets `/usr/share/sddm/themes/evoker/theme.conf.user` writable by the installing user so Evoker's palette hook automatically keeps SDDM colors in sync with your active wallpaper without `sudo`.

<p align="center"><img src="sddm/evoker/preview.png" alt="Evoker SDDM" width="520"></p>

```sh
sh scripts/install-sddm.sh                  # install theme, enable via /etc/sddm.conf.d/10-evoker.conf, and sync palette
sh scripts/install-sddm.sh --enable-service # install and also enable sddm.service as default display manager (systemd)
sh scripts/install-sddm.sh --preview        # interactive preview (sddm-greeter-qt6 or qml6) with your active palette
sh scripts/install-sddm.sh --sync-only      # manually sync the active Evoker palette (no sudo)
sh scripts/install-sddm.sh --test           # run headless QtTest suite
sh scripts/install-sddm.sh --uninstall      # cleanly remove /etc/sddm.conf.d/10-evoker.conf and /usr/share/sddm/themes/evoker
```

### Fish installer

`./scripts/install.fish [--skip-build] [--no-switcher] [--with-app-themes | --no-app-themes]` and `./scripts/uninstall.fish [--purge-config] [--dry-run]` (manifest-tracked; also installs the `niri-shell-switcher` adapter if present).

**Configuration:** `~/.config/evoker/config.toml` ([template](config/config.example.toml)) and `~/.config/evoker/swayidle.conf` ([template](config/swayidle-evoker.example)).

## CLI / IPC

Control the running daemon with `evoker ctl <command>` (`status`, `reload`, `launcher`, `gallery`, `wallpaper set`, `quick`, `media`, `lyrics`, `settings`, `widget`, `rec`, `lock`, …). Keybind examples live in [`config/niri-binds.example.kdl`](config/niri-binds.example.kdl).

<details>
<summary><b>Full command reference</b></summary>

| Command | Description |
| --- | --- |
| `evoker --version` / `-V` | Print binary version |
| `evoker ctl status \| ping \| reload \| quit` | Daemon status JSON, health check, hot-reload config, clean shutdown |
| `evoker ctl launcher toggle [apps\|ascii\|clip]` | Toggle launcher on a specific tab (`launcher close` to dismiss) |
| `evoker ctl gallery toggle` | Toggle wallpaper gallery |
| `evoker ctl wallpaper set <path>` | Set wallpaper and refresh adaptive palette |
| `evoker ctl palette [auto\|dark\|light\|toggle\|refresh]` | Switch light/dark/auto scheme or refresh palette (`palette scheme status` queries current state) |
| `evoker ctl bar toggle [top\|bottom]` | Toggle top, bottom, or both bars |
| `evoker ctl quick toggle` | Toggle Quick Panel (`dnd`, `caffeine`, `wifi`, `bluetooth` also accept `on\|off\|toggle\|status`) |
| `evoker ctl calendar toggle` / `weather refresh` | Toggle calendar/weather popup or force weather refresh |
| `evoker ctl media [toggle\|play-pause\|next\|prev]` | Toggle Now Playing popup or control MPRIS playback (`lyrics toggle` for lyrics) |
| `evoker ctl audio toggle` / `metrics toggle` | Toggle Audio/Brightness or Metrics popup |
| `evoker ctl power toggle` / `power-profile toggle` | Toggle Power menu or cycle power profile |
| `evoker ctl cap [ui\|screen\|window]` | Take screenshot via Niri |
| `evoker ctl rec [toggle\|start\|stop\|status]` | Control `wf-recorder` screen recording |
| `evoker ctl lock` | Lock session via native `ext-session-lock-v1` + PAM |

</details>

## License

GPL-3.0-only. See [`LICENSE`](LICENSE).

---

## Credits & copyright

- **Wallpapers.** Screenshots and demo video show third-party wallpapers, some sourced from Wallhaven and Moe Walls and installed via [iNiR-Walls](https://github.com/snowarch/iNiR-Walls). Evoker Shell does not bundle or redistribute any wallpaper. All artwork belongs to its respective authors; open an issue if you are an author and want an image removed from the previews.
- **Music.** Demo video features *"Luminestorm"* by **まんぼう二等兵** ([OpenTracks](https://opentracks.com/bgm/detail/24170), royalty-free BGM).
- **Font.** [JetBrains Mono](https://www.jetbrains.com/lp/mono/) (SIL OFL 1.1), not bundled.
- **Name.** "Evoker" is a reference to *Persona 3*. Independent fan project, not affiliated with or endorsed by Atlus or SEGA.
- **Built with** [Niri](https://github.com/YaLTeR/niri), `smithay-client-toolkit`, `tiny-skia`, `cosmic-text`, `calloop`, and `zbus`.
