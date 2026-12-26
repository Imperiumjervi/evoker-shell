**English** | [Español](README.es.md)

<div align="center">

<img src="design/banner-evoker-gh.jpeg" alt="Evoker Shell Banner" width="100%">

<br>

<img src="design/evoker-icon.jpeg" alt="Evoker Shell Icon" width="96">

# Evoker Shell

A lightweight, self-contained TUI-inspired Wayland desktop shell for [Niri](https://github.com/YaLTeR/niri), written in pure Rust.

![Rust](https://img.shields.io/badge/Rust-2024_edition-orange?style=flat-square)
![Wayland / Niri](https://img.shields.io/badge/Wayland-Niri-blue?style=flat-square)
![License: GPL-3.0](https://img.shields.io/badge/License-GPL--3.0-green?style=flat-square)
![Release](https://img.shields.io/badge/release-v0.3.0--rc-informational?style=flat-square)
![Binary](https://img.shields.io/badge/binary-8.2_MiB_(8.59_MB)-brightgreen?style=flat-square)

</div>

https://github.com/user-attachments/assets/5eeb9902-6eff-4f16-b3a7-c0166e4a7118

---

## Highlights

- **Everything in one `8.2 MiB` (`8.59 MB`) binary.** Native BGRA canvas (no `tiny-skia`, no `chrono`, no webview, no Electron, no QML): bars, launcher (`APPS` with Flatpak & `$XDG_DATA_DIRS`, `ASCII`, `CLIP`), wallpaper gallery with live preview, notifications, OSD, tray, quick panel, MPRIS + synced lyrics, calendar & weather, 11 draggable desktop widgets (including multi-provider `AI` and `Lyrics`), Niri monitor & keybind managers, screen recording, and a 7-tab Settings GUI.
- **Persistent multi-layout bars & Niri effects.** 8 layouts (`edge`, `floating`, `compact`, `top_only`, `bottom_only`, `left_rail`, `right_rail`, `custom`), `modern`/`classic` styles with automatic per-layout presets (`bars.layout_presets`), 11 configurable modules (including `pinned_apps`), opt-in real SHM opacity, and managed Niri blur (`[effects]` -> `niri-effects.kdl`).
- **Neon accent, WCAG AA palettes & 12-language UI.** Adaptive `auto`/`dark`/`light` palettes extracted from your wallpaper, `PaletteProfile::Neon`, custom `#RRGGBB` / curated neon accent overrides (`palette.accent`, WCAG AA enforced), `accent_border` across bars, widgets, and popups, and complete 12-language `i18n` (`auto` + 12 locales) with contextual help in Settings.
- **Smart live wallpapers.** Per-monitor Niri occlusion auto-pause (`wallpaper.live_pause_mode`: `never` / `maximized_or_fullscreen` / `any_window`), `SIGSTOP`/`SIGCONT` last-frame freeze with reader-side pacing (zero `-re` catch-up bursts), automatic pause on `power-saver`, low battery (`<= 20%`), DPMS/lock, or Wayland `ext-idle-notify-v1` inactivity with `1.5 s` resume hysteresis, plus a bounded one-time transcoded cache (`$XDG_CACHE_HOME/evoker/live-cache`).
- **Enhanced music experience.** Bounded `CoverArtLru` (`8` entries / `2 MiB`) renders album covers right inside the `Now Playing` widget and `evoker:media` popup without RAM spikes, paired with a new optional compact `Lyrics` desktop widget (`evoker:widget-lyrics`) driven by a single next-line timer.
- **Shareable Profiles / Saved Themes (Rices).** Save, switch, export (`.toml` or `.evoker-rice.tar.gz` with optional `--with-wallpaper`), and import visual rices via `evoker profile` or the `6:EFFECTS` tab in Settings. Sanitization is enforced by Rust types (`[ai]` `api_key`, `[weather]` coordinates, `[capture]`, `[lyrics]`, `[idle]`, `[system]`, and local paths are never exported and always preserved on apply); config, state, and profiles are written atomically with `0600` permissions (CWE-732).
- **Native lockscreen & isolated app themes.** Built-in `ext-session-lock-v1` + PAM auth (`pam_acct_mgmt` & `pam_faillock`), optional 11 isolated Rust-managed app themes (without touching `foot/inir-colors.ini` or iNiR/Noctalia), and clean shell switching via [niri-shell-switcher](https://github.com/Imperiumjervi/niri-shell-switcher).

## Quick start (build from `main`)

```sh
git clone https://github.com/Imperiumjervi/evoker-shell
cd evoker-shell
cargo build --release -p evoker
sh scripts/install.sh --skip-build
```

Or with Fish (`niri-shell-switcher` adapter included):

```fish
git clone https://github.com/Imperiumjervi/evoker-shell
cd evoker-shell
cargo build --release -p evoker
./scripts/install.fish --skip-build
```

Then add the keybinds from [`config/niri-binds.example.kdl`](config/niri-binds.example.kdl). See [Requirements](#installation) first.

## Profiles / Saved Themes (Rices)

Evoker separates **visual aesthetics** (font, animations, palette/accent/snapshot, bars & presets, `[effects]` opacity/blur, enabled desktop widgets) from **private machine state** (`[ai]` API keys, `[weather]` coordinates, local directories, `[idle]`, `[system]`).

```fish
evoker profile list
evoker profile save neon-glass --author "you" --desc "Floating neon bar + blur"
evoker profile apply neon-glass
evoker profile export neon-glass ./neon-glass.evoker-rice.tar.gz --with-wallpaper
evoker profile import ./neon-glass.evoker-rice.tar.gz --apply
evoker profile delete neon-glass
```

- **Zero secret leakage:** `RiceProfile` cannot serialize `api_key` or private sections; raw `config.toml` is never packaged.
- **Hardened archive import:** enforces strict slug validation (`[a-zA-Z0-9_-]`), size caps (`256 KiB` TOML / `32 MiB` archive), `tar --no-same-owner --no-same-permissions`, and blocks symlinks, special files, and path traversal before installing (`0600`).
- **Safe apply:** creates a private `0600` backup under `~/.config/evoker/backups/`, validates with `Config::validate()`, writes `config.toml` atomically (`0600`), syncs `niri-effects.kdl`, and live-reloads the running daemon.
- **GUI:** switch, apply live, or save the current setup directly from `evoker:settings` -> `6:EFFECTS`.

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
<td align="center"><img src="assets/preview/components/wallpaper-gallery.png" width="280"><br><sub><b>Wallpaper gallery &amp; live preview LRU</b></sub></td>
<td align="center"><img src="assets/preview/components/settings-gui.png" width="280"><br><sub><b>Settings GUI (7 tabs, 12 languages)</b></sub></td>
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
<td align="center"><img src="assets/preview/widgets/widget-now-playing.png" width="320"><br><sub><b>Now playing widget (with album cover)</b></sub></td>
</tr>
</table>

<sub>11 draggable desktop widgets (`pomodoro`, `notes`, `ping`, `now_playing`, `lyrics`, `clock`, `system`, `weather`, `calendar`, `clipboard`, `ai`), snapped inside bar insets and persisted across restarts.</sub>

### Optional Isolated App Themes

<table>
<tr>
<td align="center"><img src="assets/preview/themes/theme-kitty-fish.png" width="280"><br><sub><b>Kitty &amp; Fish prompt</b></sub></td>
<td align="center"><img src="assets/preview/themes/theme-spicetify.png" width="280"><br><sub><b>Spicetify (EvokerTUI)</b></sub></td>
<td align="center"><img src="assets/preview/themes/theme-vesktop.png" width="280"><br><sub><b>Vesktop (dynamic CSS)</b></sub></td>
</tr>
</table>

## Resource usage & benchmarks

Release build profile: `opt-level = "s"`, `lto = "fat"`, `strip = "symbols"`, `panic = "abort"`.

| Scenario / Metric | Measured value | Notes |
| --- | --- | --- |
| Release binary (`target/release/evoker`) | **`8.2 MiB` (`8.59 MB` / `8,592,640 B`)** | `< 10 MB` budget (down from `10.09 MB` after replacing `tiny-skia` and pruning `zbus/object-manager`) |
| Idle live session (`smaps_rollup`: bars, static wallpaper, tray, MPRIS) | `~20.6 MiB` PSS / `~29.9 MiB` RSS / `~10.1 MiB` Private Dirty | Measured on CachyOS `x86_64` (Intel N100); reproducible locally via `sh scripts/measure-rss.sh` |
| Post-gallery (`~250` wallpapers, live preview LRU `<= 32 MiB` + `malloc_trim`) | `~24.0 MiB` PSS / `~32.7 MiB` RSS / `~12.3 MiB` Private Dirty | Bounded to `5` entries / `32 MiB` max preview cache; released on close |
| Live wallpaper active vs frozen (`SIGSTOP`) | `0 %` CPU when occluded/power-saver/low-battery/idle | One-time transcoded cache + `1.5 s` resume hysteresis; VAAPI readback measured `+62%` CPU vs 2-thread SW (`0.709 s` vs `0.473 s` for 60 frames) so VAAPI stays off by default |
| Music widgets (`Now Playing` cover + `Lyrics`) | `<= 2 MiB` `CoverArtLru` (`8` entries) / `0` idle timers | Single one-shot timer scheduled strictly to next `.lrc` timestamp |
| CI quality & budget gates | `0` `.rs` files > 800 L · dual `clippy -D warnings` | Deterministic cache/buffer/hysteresis unit budget assertions run in CI; full `smaps_rollup` RSS/PSS requires a live Niri Wayland session (`sh scripts/measure-rss.sh`) |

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
- **Optional (modules hide cleanly if missing):** `pipewire-pulse` / `wpctl` / `pactl`, `brightnessctl`, `networkmanager`, `bluez`, `power-profiles-daemon`, `upower`, `wf-recorder`, `mpvpaper` (recommended GPU zero-copy backend for live wallpapers), `ffmpeg` (built-in live wallpaper fallback, video thumbnails & `.mkv` remux), `tar` (`.evoker-rice.tar.gz` bundles), `swayidle`, `btop`.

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

**Configuration:** `~/.config/evoker/config.toml` (`0600`, [template](config/config.example.toml)), `~/.config/evoker/profiles/*.toml` (`0600`), and `~/.config/evoker/swayidle.conf` ([template](config/swayidle-evoker.example)).

## CLI / IPC

Control the running daemon with `evoker ctl <command>`, manage saved rices with `evoker profile <subcommand>`, or run maintenance helpers (`evoker restart`, `evoker update`, `evoker fixer`). Keybind examples live in [`config/niri-binds.example.kdl`](config/niri-binds.example.kdl).

<details>
<summary><b>Full command reference</b></summary>

| Command | Description |
| --- | --- |
| `evoker --version` / `-V` | Print binary version |
| `evoker profile list\|save\|apply\|export\|import\|delete` | Manage, bundle (`.evoker-rice.tar.gz`), and safely import shareable visual profiles |
| `evoker restart [--force]` / `update [--check]` / `fixer [--json]` | Clean restart, verified GitHub Releases updater, and system diagnostics |
| `evoker ctl status \| ping \| reload \| quit` | Daemon status JSON, health check, hot-reload config, clean shutdown |
| `evoker ctl launcher toggle [apps\|ascii\|clip]` | Toggle launcher on a specific tab (`launcher close` to dismiss) |
| `evoker ctl gallery toggle` | Toggle wallpaper gallery (with live preview & LRU cache) |
| `evoker ctl wallpaper set <path>` | Set static or live wallpaper and refresh adaptive palette |
| `evoker ctl palette [auto\|dark\|light\|toggle\|refresh]` | Switch light/dark/auto scheme or refresh palette |
| `evoker ctl bar toggle [top\|bottom]` | Toggle top, bottom, or both bars |
| `evoker ctl settings toggle` | Toggle 7-tab Settings GUI |
| `evoker ctl widget toggle <kind>` | Toggle any of the 11 desktop widgets (`pomodoro`, `notes`, `ping`, `now_playing`, `lyrics`, `clock`, `system`, `weather`, `calendar`, `clipboard`, `ai`) |
| `evoker ctl quick toggle` | Toggle Quick Panel (`dnd`, `caffeine`, `wifi`, `bluetooth` accept `on\|off\|toggle\|status`) |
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
- **Built with** [Niri](https://github.com/YaLTeR/niri), `smithay-client-toolkit`, `cosmic-text`, `calloop`, and `zbus`.
