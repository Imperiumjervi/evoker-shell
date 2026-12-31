<p align="center">
  <img src="assets/branding/hero-evoker-bw.png" alt="Evoker Shell — Native Rust Wayland TUI Desktop Shell for Niri" width="100%">
</p>

<h1 align="center">Evoker Shell</h1>

<p align="center">
  <strong>A TUI-styled native Rust Wayland desktop shell for <a href="https://github.com/YaLTeR/niri">Niri</a> — runs directly on Wayland (not inside a terminal), built around a compact Rust core (~19 MiB idle) with opt-in extras.</strong>
</p>

<p align="center">
  <a href="https://github.com/Imperiumjervi/evoker-shell/releases/tag/v0.4.1"><img src="https://img.shields.io/badge/release-v0.4.1-F2F2F2?style=flat-square&labelColor=0A0A0A" alt="Release v0.4.1"></a>
  <img src="https://img.shields.io/badge/evoker-9.15%20MiB-D0D0D0?style=flat-square&labelColor=0A0A0A" alt="evoker 9.15 MiB">
  <img src="https://img.shields.io/badge/evoker--walls-3.54%20MiB-D0D0D0?style=flat-square&labelColor=0A0A0A" alt="evoker-walls 3.54 MiB">
  <img src="https://img.shields.io/badge/tests-516%20passing-D0D0D0?style=flat-square&labelColor=0A0A0A" alt="516 tests passing">
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-GPL--3.0--only-8A8A8A?style=flat-square&labelColor=0A0A0A" alt="License GPL-3.0-only"></a>
</p>

<p align="center">
  <strong>English</strong> · <a href="README.es.md">Español</a> · <a href="https://github.com/Imperiumjervi/evoker-shell/releases/tag/v0.4.1">Download v0.4.1</a> · <a href="CHANGELOG.md">Changelog</a> · <a href="docs/README.md">Docs</a> · <a href="AGENTS.md">AGENTS.md</a> · <a href="config/config.example.toml">Config Reference</a>
</p>

https://github.com/user-attachments/assets/1c8a80bc-e7f4-4a51-9b01-ef1eace3cac4

---

## Highlights

- **Pure Rust core desktop shell (no QML, no Electron, no webviews):** the entire Wayland shell renders directly to BGRA shared-memory surfaces in a single `9.15 MiB` (`9.59 MB`) binary, with `<= 800` lines per `.rs` file (`0` allowlist exceptions). *(Note: the optional SDDM login screen theme in `scripts/install-sddm.sh` is a separate QtQuick theme outside the desktop shell.)*
- **8 Bar Layouts & Free Module Zones:** switch between `edge`, `floating`, `compact`, `top_only`, `bottom_only`, `left_rail`, `right_rail`, and `custom` in `classic` or `modern` styles, placing any of the 11 bar modules freely across `left` / `center` / `right` (or `top` / `center` / `bottom` on side rails), with per-layout presets saved automatically.
- **Adaptive WCAG AA Palettes & Rice Profiles:** extracts dark, light, vivid, wide, neon, or monochrome palettes from your wallpaper with guaranteed contrast. Save, switch, and share visual setups from `8: PROFILES` or `evoker profile` (`.toml` / `.evoker-rice.tar.gz`) without ever exporting API keys or personal paths.
- **Complete Desktop Suite in One Daemon:** interactive wallpaper gallery (`ALL / IMAGES / GIFS / LIVE / ★ FAV`), app/ASCII/clipboard launcher, Quick Panel (Wi-Fi, Bluetooth, DND, Caffeine, Night Light, Power Profiles), OSD popups, calendar + weather, MPRIS media + synced `.lrc` lyrics, PAM lockscreen, screen capture/recording, monitor & keybind managers, and 11 draggable desktop widgets.
- **12 Built-in Languages:** automatic locale detection across `en`, `es`, `pt`, `fr`, `de`, `it`, `ru`, `pl`, `nl`, `tr`, `ja`, and `zh`.
- **11 Reversible Opt-in App Themes:** sync Evoker's live palette with Fastfetch, Neovim/LazyVim, rmpc, Lazygit, Yazi, btop, Foot/Kitty/Alacritty, GTK 3/4, Vesktop/Spicetify, Obsidian, and Gecko/Chromium/Brave browsers—all off by default with automatic one-time backups.

### What's New in `v0.4.0`

- **Unified TUI Chrome (`[tui]` & `[bars]`, inspired by ANSi):** 8 `frame_style` presets (`rounded`, `thin`, `thick`, `double`, `dashed`, `ascii`, `block`, `none`), 5 `title_style` modes (`inline`, `tab`, `brackets`, `inverted`, `plain`), `title_align`, `title_case`, and `panel_gap_ch` (`0..=4`) with live mini-previews in `6: EFFECTS`, plus TUI bar controls (`edge`/`floating`/`islands`, 6 separators including `segments`, inline meters, `numbers`/`names`/`dots` workspaces, and `on_hover` hysteresis) unified across Settings, popups, widgets, overlays, and themed apps.
- **Standalone `evoker-walls` (`3.54 MiB`, `0 %` daemon impact):** dedicated Rust TUI & headless CLI wallpaper browser (`crates/evoker-walls`). Ships **100 % SFW by default** across Wallhaven, Konachan, Safebooru, Danbooru, and the `ALL` aggregator, with category, resolution, and hex color filters (including *Match Evoker Palette*), custom collections, curated packs, native Kitty graphics `[ PREVIEW ]` (`ratatui-image 12`), and automatic Evoker palette reload on apply. *(An opt-in `allow_nsfw` flag exists in the `0600` config under user responsibility; off by default.)*
- **`9: EXTRAS` modular manager:** install, reinstall, and remove optional components from Settings with manifests and pre-change backups — `evoker-walls`, `rmpc` + `on_song_change`, SDDM theme (`pkexec`-hardened), Spotify/Spicetify, `fastfetch`, `lazy.nvim`, and Apps TUI Bundle.
- **Native Polkit TUI agent (opt-in):** `evoker polkit-agent` / `[system].polkit_agent = true` with in-memory password redaction, fixed-size non-reallocating buffer, and `polkit-agent-helper.socket` support (`9.4 MiB` RSS / `3.3 MiB` PSS idle).
- **Unicode `cava` visualizer & instant `MPD`/`rmpc` lyrics:** lazy audio visualizer in bars and `[ MUSIC ]` (only runs while audio plays, with restart backoff), instant synced lyrics via `on_song_change`, and `mpvpaper` MPRIS anti-hijack protection.
- **Native TUI Greeter & Gaming Mode:** fullscreen Pac-Man / Snake / minimal greeter (`[greeter].enabled = true`, `BAT` deduplication fix, smooth intro) and `evoker ctl gaming [on|off|toggle|status]` (DND, hidden widgets, paused live wallpaper, `performance` profile).
- **Fixes, Hardening & 12-language i18n since `v0.3.1`:** `zbus` bumped for `RUSTSEC-2026-0724` & `RUSTSEC-2026-0740`, `SensorStrip`/opaque-region/anchoring/cold-start bar geometry fixes, `wl-copy` zombie reaping, PulseAudio monitor filtering, `[[bars.custom_modules]]` isolated in a `process_group` (4 KB output cap), hardened SDDM `pkexec` & keybinds editor, TTY restart support, launcher calculator (`= <expr>`), anchored notification history, `MIC`/`CAM` privacy chips, and full 12-language coverage.

---

## Visual Showcase

### New in `v0.4.0` (`1366×768`)

<p align="center">
  <img src="assets/preview/v0.4/tui-effects-selector.png" alt="Settings 6: EFFECTS live TUI Chrome selector with 8 frame styles and 5 title styles over Honkai: Star Rail wallpaper" width="100%">
  <br><sub><strong>Settings <code>6: EFFECTS</code> — Live TUI Chrome Selector</strong> — 8 <code>frame_style</code> &amp; 5 <code>title_style</code> live mini-previews, <code>panel_gap_ch = 1</code>, <code>double</code> + <code>brackets</code> chrome &amp; floating <code>segments</code> bar over a sapphire Honkai: Star Rail palette</sub>
</p>

<table>
  <tr>
    <td width="50%">
      <img src="assets/preview/v0.4/tui-chrome-double-zzz.png" alt="TUI Chrome double frame with inverted titles, floating segments bar, and widgets over Zenless Zone Zero crimson wallpaper">
      <p align="center"><sub><strong>TUI Chrome · <code>double</code> + <code>inverted</code> + <code>segments</code></strong> — crimson Zenless Zone Zero adaptive palette with <code>[ MUSIC ]</code>, <code>[ CLOCK ]</code>, <code>[ SYSTEM ]</code> &amp; bar meters</sub></p>
    </td>
    <td width="50%">
      <img src="assets/preview/v0.4/tui-chrome-rounded-hsr.png" alt="TUI Chrome rounded frame with centered tab titles, islands bar, workspace dots, and Launcher over Honkai: Star Rail warm amber wallpaper">
      <p align="center"><sub><strong>TUI Chrome · <code>rounded</code> + <code>tab</code> (center) + <code>islands</code></strong> — warm Honkai: Star Rail palette unifying <code>dots</code> workspaces, widgets &amp; Launcher popup</sub></p>
    </td>
  </tr>
</table>

<p align="center">
  <img src="assets/preview/v0.4/desktop-tui-v04.png" alt="Evoker Shell v0.4.0 TUI desktop with adaptive palette, cava music widget, and synced lyrics" width="100%">
  <br><sub><strong>TUI Chrome + Adaptive Palette + <code>cava</code> + Synced Lyrics</strong> — live <code>MPD</code> music widget with Unicode visualizer and dynamic theme</sub>
</p>

<table>
  <tr>
    <td width="50%">
      <img src="assets/preview/v0.4/settings-9-extras.png" alt="Settings 9: EXTRAS modular manager">
      <p align="center"><sub><strong>Settings <code>9: EXTRAS</code></strong> — modular manager with backups (<code>rmpc</code>, SDDM, Spicetify, <code>fastfetch</code>, <code>lazy.nvim</code>, <code>evoker-walls</code>)</sub></p>
    </td>
    <td width="50%">
      <img src="assets/preview/v0.4/evoker-walls-tui.png" alt="evoker-walls standalone TUI in Kitty with SFW search and native image preview">
      <p align="center"><sub><strong><code>evoker-walls</code> TUI in Kitty</strong> — SFW multi-source search, filters &amp; native Kitty <code>[ PREVIEW ]</code> (<code>ratatui-image 12</code>)</sub></p>
    </td>
  </tr>
  <tr>
    <td width="50%">
      <img src="assets/preview/v0.4/greeter-v04.png" alt="Native TUI Greeter v0.4.0">
      <p align="center"><sub><strong>Native TUI Greeter (<code>v0.4.0</code>)</strong> — Pac-Man/Snake maze intro with live system status</sub></p>
    </td>
    <td width="50%">
      <img src="assets/preview/v0.4/gaming-mode.png" alt="Gaming Mode active with DND, hidden widgets, and performance profile OSD">
      <p align="center"><sub><strong>Gaming Mode</strong> — <code>[ GAME ]</code> + <code>[ DND ]</code> + <code>[ PRF ]</code>, hidden widgets &amp; Performance OSD</sub></p>
    </td>
  </tr>
</table>

### Bar Layouts & Styles (Monochrome)

<table>
  <tr>
    <td width="50%">
      <img src="assets/preview/v0.3/bw/bar-floating.jpg" alt="Floating modern bar">
      <p align="center"><sub><strong>Floating · Modern</strong></sub></p>
    </td>
    <td width="50%">
      <img src="assets/preview/v0.3/bw/bar-edge.jpg" alt="Edge modern bar">
      <p align="center"><sub><strong>Edge · Modern</strong></sub></p>
    </td>
  </tr>
  <tr>
    <td width="50%">
      <img src="assets/preview/v0.3/bw/bar-left-rail.jpg" alt="Left rail vertical bar">
      <p align="center"><sub><strong>Left Rail · Compact Vertical</strong></sub></p>
    </td>
    <td width="50%">
      <img src="assets/preview/v0.3/bw/bar-compact.jpg" alt="Compact classic bar">
      <p align="center"><sub><strong>Compact · Classic Boxed</strong></sub></p>
    </td>
  </tr>
</table>

### Settings v0.3, Free Zones & Profiles

<table>
  <tr>
    <td width="33.3%">
      <img src="assets/preview/v0.3/bw/settings-1-general.jpg" alt="Settings 1: GENERAL">
      <p align="center"><sub><strong>1: GENERAL</strong> (Sidebar: tabs 1–8 in v0.3, 1–9 in v0.4.0)</sub></p>
    </td>
    <td width="33.3%">
      <img src="assets/preview/v0.3/bw/settings-2-bars.jpg" alt="Settings 2: BARS">
      <p align="center"><sub><strong>2: BARS</strong> (Free Zones & Presets)</sub></p>
    </td>
    <td width="33.3%">
      <img src="assets/preview/v0.3/bw/settings-8-profiles.jpg" alt="Settings 8: PROFILES">
      <p align="center"><sub><strong>8: PROFILES</strong> (Save / Export / Apply)</sub></p>
    </td>
  </tr>
</table>

### Gallery & Desktop Widgets

<table>
  <tr>
    <td width="50%">
      <img src="assets/preview/v0.3/bw/gallery-filters.jpg" alt="Wallpaper gallery with filters and favorites">
      <p align="center"><sub><strong>Wallpaper Gallery</strong> (<code>ALL / IMAGES / GIFS / LIVE / ★ FAV</code>)</sub></p>
    </td>
    <td width="50%">
      <img src="assets/preview/v0.3/bw/widgets-music-lyrics.jpg" alt="Desktop widgets Music and Lyrics">
      <p align="center"><sub><strong>Desktop Widgets</strong> (<code>[ MUSIC ]</code> 48×48 + synced <code>[ LYRICS ]</code>)</sub></p>
    </td>
  </tr>
</table>

### Launcher, Power Menu & Live Footprint

<table>
  <tr>
    <td width="50%">
      <img src="assets/preview/v0.3/bw/launcher-apps.jpg" alt="Launcher APPS tab">
      <p align="center"><sub><strong>Launcher · APPS</strong></sub></p>
    </td>
    <td width="50%">
      <img src="assets/preview/v0.3/bw/launcher-clip.jpg" alt="Launcher ASCII tab">
      <p align="center"><sub><strong>Launcher · ASCII / CLIP</strong></sub></p>
    </td>
  </tr>
  <tr>
    <td width="50%">
      <img src="assets/preview/v0.3/bw/power-menu.jpg" alt="Power and session menu">
      <p align="center"><sub><strong>Power & Session Menu</strong></sub></p>
    </td>
    <td width="50%">
      <img src="assets/preview/v0.3/bw/metrics-btop-v03.jpg" alt="btop showing evoker idle memory">
      <p align="center"><sub><strong>Live Footprint (<code>btop</code>)</strong> — clean idle right after startup (<code>23M</code> alongside Niri)</sub></p>
    </td>
  </tr>
</table>

### Adaptive Palettes (Auto Color Extraction)

<table>
  <tr>
    <td width="50%">
      <img src="assets/preview/v0.3/palettes/palette-1.jpg" alt="Adaptive palette blue dark">
      <p align="center"><sub><strong>Electric Blue · Dark Vivid</strong></sub></p>
    </td>
    <td width="50%">
      <img src="assets/preview/v0.3/palettes/palette-2.jpg" alt="Adaptive palette crimson dark">
      <p align="center"><sub><strong>Crimson Red · Dark Vivid</strong></sub></p>
    </td>
  </tr>
  <tr>
    <td width="50%">
      <img src="assets/preview/v0.3/palettes/palette-3.jpg" alt="Adaptive palette cyan emerald dark">
      <p align="center"><sub><strong>Sky Cyan & Emerald · Dark Vivid</strong></sub></p>
    </td>
    <td width="50%">
      <img src="assets/preview/v0.3/palettes/palette-4.jpg" alt="Adaptive palette warm amber light mode">
      <p align="center"><sub><strong>Warm Amber · Light Mode</strong></sub></p>
    </td>
  </tr>
</table>

### Opt-in App Themes & SDDM

Every app integration is toggled live from **`[ THEMED APPS ]`** (`evoker ctl apps`) and follows a strict **multi-shell isolation rule**: an app uses Evoker's theme **only while Evoker Shell is running AND its toggle is `[ON]`**. CLI/TUI themes live in isolated Evoker paths (`~/.config/evoker/`, `~/.local/state/evoker/themes/`), while shared GUI/terminal configs keep one-time backups in `~/.local/state/evoker/backups/apps/` and automatically restore on exit or shell switch (`evoker apps suspend` / `resume`)—preserving 100 % of your `iNiR` or other shell setup whenever Evoker is off.

<table>
  <tr>
    <td width="50%">
      <img src="assets/preview/v0.3/apps/themed-apps-modal.jpg" alt="Evoker THEMED APPS modal">
      <p align="center"><sub><strong><code>[ THEMED APPS ]</code> Modal</strong> — live <code>[ON]</code>/<code>[OFF]</code> toggles &amp; reversible backups</sub></p>
    </td>
    <td width="50%">
      <img src="assets/preview/v0.3/apps/sddm-evoker.jpg" alt="Evoker SDDM TUI login theme by LTAR">
      <p align="center"><sub><strong>SDDM TUI Theme</strong> (<code>scripts/install-sddm.sh</code>) — authored by <strong>LTAR</strong></sub></p>
    </td>
  </tr>
</table>

<p align="center">
  <img src="assets/preview/v0.3/apps/rmpc-custom.jpg" alt="rmpc double-border layout with album art, synced lyrics, 7 tabs, and Braille cava" width="100%">
  <br><sub><strong><code>rmpc</code> Custom TUI</strong> — double-border layout (cover art, metadata, synced lyrics, 7 tabs, dotted progress bar, Braille <code>cava</code>), fully editable via <code>~/.config/evoker/rmpc/user.json</code> (<code>layout</code>, <code>borders</code>, <code>progress</code>, <code>cava</code>, <code>selection</code>)</sub>
</p>

<table>
  <tr>
    <td width="50%">
      <img src="assets/preview/v0.3/apps/kitty-fastfetch-btop.jpg" alt="Kitty with non-destructive Fastfetch and btop">
      <p align="center"><sub><strong>Terminal Suite · Kitty, Fastfetch &amp; btop</strong> — non-destructive internal Fastfetch colors + sharp <code>r = 0</code> btop</sub></p>
    </td>
    <td width="50%">
      <img src="assets/preview/v0.3/apps/nvim-yazi.jpg" alt="Neovim evoker edition and isolated Yazi">
      <p align="center"><sub><strong>Terminal Suite · Neovim &amp; Yazi</strong> — live <code>SIGUSR1</code> theme switching + isolated Yazi preserving user keymaps</sub></p>
    </td>
  </tr>
  <tr>
    <td width="50%">
      <img src="assets/preview/v0.3/apps/vesktop-themed.jpg" alt="Vesktop Discord with Evoker TUI theme">
      <p align="center"><sub><strong>Desktop Apps · Vesktop (Discord)</strong> — lightweight zero-blur TUI CSS with automatic restore</sub></p>
    </td>
    <td width="50%">
      <img src="assets/preview/v0.3/apps/spicetify-themed.jpg" alt="Spotify Spicetify with EvokerTUI theme">
      <p align="center"><sub><strong>Desktop Apps · Spicetify (Spotify)</strong> — <code>EvokerTUI</code> synced with <code>palette.json</code> &amp; auto-restored on shell switch</sub></p>
    </td>
  </tr>
</table>

---

## Engineering & Performance

- **Measured hardware & environment:**
  - **OS / Kernel:** `CachyOS` (`Linux 7.4.0-6-cachyos`)
  - **CPU:** `Intel(R) N100` (4 cores)
  - **Compositor / Display:** `niri 26.04 (v26.04-modified)` · 1 output `eDP-1` (`1366×768@60.004Hz`, scale `1.0`)
  - **Toolchain:** `rustc 1.101.0` (`opt-level = "s"`, `lto = "fat"`, `codegen-units = 1`, `strip = "symbols"`, `panic = "abort"`)
  - **Active modules during [`scripts/measure-rss.sh`](scripts/measure-rss.sh):** nested Niri session with default `edge` + `classic` bars (`workspaces`, `apps`, `clock`, `battery`, `tray`, `power_profile`, `power`, `launcher`, `metrics`, `volume`), `metrics_mode = "off"`, `widgets.enabled = []`, 100 % opacity (no blur).

| Metric | Measured Result (`Intel N100`, `v0.4.0`) | How to Reproduce |
|---|---|---|
| **`evoker` release binary** | **`9.15 MiB`** (`9.59 MB` / `9,590,120 B`) | `cargo build --release -p evoker` |
| **`evoker-walls` release binary** | **`3.54 MiB`** (`3.71 MB` / `3,709,008 B`, standalone — `0 %` daemon impact) | `cargo build --release -p evoker-walls` |
| **Idle 60 s (`evoker daemon`, minimal)** | **`19.0 MiB` RSS / `11.9 MiB` PSS** (`0 kB` steady delta, no widgets) | `sh scripts/measure-rss.sh` |
| **Live session (`evoker daemon`, widgets on)** | **`~29.7 MiB` RSS** on cold start with active `MUSIC`/`LYRICS` widgets | `evoker restart` + `/proc/<pid>/status` |
| **Idle (`evoker polkit-agent`)** | **`9.4 MiB` RSS / `3.3 MiB` PSS** | `/proc/<pid>/smaps_rollup` |
| **Gallery peak / post-gallery (10 s)** | **`38.7 MiB` → `27.7 MiB` RSS** (`29.9` → `20.1 MiB` PSS) | `sh scripts/measure-rss.sh` |
| **Test suite & file-size gate** | **`512` tests passing** (`405` `evoker` · `90` `evoker-core` · `17` `evoker-walls`), `<= 800` lines/file (`0` exceptions) | `cargo test --workspace && python3 scripts/check-line-limits.py` |

> **CI vs. hardware benchmarks:** GitHub Actions CI enforces internal memory-budget invariants via deterministic unit tests and validates [`scripts/measure-rss.sh`](scripts/measure-rss.sh) with `sh -n` and `shellcheck`. Real-world RSS/PSS figures above are measured on physical hardware in a live Niri session.

### Live Wallpapers: Active Playback vs. Smart Pause

- **Active playback (measured 10 s sample on `Intel N100`, `assets/preview/v0.3/demo-v0.3.mp4` `1366×768` H.264, `live_fps = 15`, `live_scale_pct = 75`, `live_backend = "builtin"`):**
  - `evoker` daemon: **`1.1 %` CPU**, **`70.9 MiB` RSS** (includes the active double SHM frame ring).
  - `ffmpeg` child process (1-thread decode pipeline): **`18.1–24.7 %` CPU** (avg **`21.3 %`**), **`107.9–110.4 MiB` RSS**.
  - Optional `mpvpaper` backend: preferred automatically when `mpvpaper` is in `PATH` (`live_backend = "auto"`), delegating playback to a **separate `mpvpaper` process outside `evoker`'s RSS**. *(Not installed on the test machine, so no `mpvpaper` figures are claimed here.)*
- **Paused behavior (`SIGSTOP`):** freezes the decoder child process to **`0 %` CPU** whenever a monitor is occluded (`live_pause_mode = "maximized_or_fullscreen"` or `"any_window"`), the session is locked, DPMS turns off, user is idle for `60 s`, or battery drops to `<= 20 %`.

---

## Installation

### 1. Stable Release (`v0.4.1` — Recommended)

Download the prebuilt archive and verify its SHA-256 checksum (`fish`):

```fish
set -l tag v0.4.1
set -l base "https://github.com/Imperiumjervi/evoker-shell/releases/download/$tag"
mkdir -p /tmp/evoker-install; and cd /tmp/evoker-install
curl -fsSLO "$base/evoker-$tag-linux-x86_64.tar.gz"
curl -fsSLO "$base/SHA256SUMS.txt"
sha256sum -c --ignore-missing SHA256SUMS.txt
tar -xzf "evoker-$tag-linux-x86_64.tar.gz"
install -Dm755 "evoker-$tag-linux-x86_64/evoker" "$HOME/.local/bin/evoker"
evoker --version
```

> **Tip:** `evoker-v0.4.1-linux-x86_64.tar.gz` already bundles `evoker-walls` alongside `evoker` (you can also install `evoker-walls` standalone from `evoker-walls-v0.4.1-linux-x86_64.tar.gz` or via Settings `9: EXTRAS`).
> **Integrity note:** `evoker update` currently verifies download integrity against `SHA256SUMS.txt` over HTTPS; cryptographic signature verification / build attestations are planned for a future release.

### 2. Build from Source & Branch Model

> **Branch workflow:** `main` tracks stable releases and tags (`v0.4.1`, etc.); `pre` is the staging/testing branch with full CI gates active before cutting a release.

```fish
git clone https://github.com/Imperiumjervi/evoker-shell.git
cd evoker-shell
git checkout v0.4.1   # or `git checkout pre` to test upcoming changes
sh scripts/install.sh --install-deps --setup-niri
```

To uninstall cleanly at user level:
- First disable any active opt-in themed apps via `evoker ctl apps` → **`DISABLE ALL`** so backed-up configs are restored.
- Then run `fish scripts/uninstall.fish` (add `--purge-config` to also remove `~/.config/evoker/`) or `sh scripts/uninstall.sh`.

---

## Compatibility, App Themes & Privacy

<details>
<summary><strong>Compatibility & Requirements (Distros, Rust MSRV, PAM, Wayland Protocols & Dependencies)</strong></summary>

- **Distros:**
  - **Tested on hardware:** Arch Linux / CachyOS (`pacman`).
  - **Supported by `scripts/install.sh --install-deps`:** Arch/CachyOS (`pacman`), Gentoo (`emerge`), Fedora (`dnf`), Debian/Ubuntu (`apt-get`), and **Void Linux** (`xbps-install`).
- **Rust MSRV:** `1.85.0` (required by `edition = "2024"`).
- **Build dependencies:** `pkg-config`/`pkgconf`, `libpam` headers, `libwayland` & `libxkbcommon` headers, and `libpulse` headers (optional if built with `--no-default-features`).
- **Runtime requirements:** `niri` compositor (`NIRI_SOCKET`), `libpam` (`/etc/pam.d/evoker` or automatic fallback to `/etc/pam.d/login`), D-Bus (session + system), and a monospace font (`JetBrains Mono` recommended).
- **Wayland protocols consumed:**
  - *Required:* `wl_compositor`, `wl_shm`, `wl_output`, `wl_seat`, `wl_data_device_manager`, `zwlr_layer_shell_v1`.
  - *Optional (graceful degradation):* `ext_session_lock_manager_v1` (PAM lockscreen), `zwlr_gamma_control_manager_v1` (native Night Light), `wp_fractional_scale_manager_v1` + `wp_viewporter`, `ext_data_control_manager_v1` / `zwlr_data_control_manager_v1` (clipboard history), `zwp_relative_pointer_manager_v1` (smooth widget drag), `ext_idle_notifier_v1` (60 s idle live-wallpaper freeze).
- **Optional dependencies & degradation:**
  - `pipewire-pulse` / `libpulse`: volume control (`VOL --` if unavailable).
  - `brightnessctl`: backlight adjustment (sysfs reading works without it; hidden if no backlight hardware).
  - `mpvpaper`: optional GPU live-wallpaper backend (falls back to `ffmpeg`).
  - `ffmpeg`: built-in live wallpapers, posters, and `.mp4` remux (static wallpapers unaffected).
  - `wf-recorder` + `pactl`: screen recording & system audio monitor capture.
  - `swayidle`: idle lock / DPMS / suspend timers (manual `evoker ctl lock` still works).
  - `power-profiles-daemon`: power profile switcher (`PWR`/`BAL`/`PRF`).
  - `tar` / `sha256sum`: `.evoker-rice.tar.gz` profile archives & `evoker update`.

</details>

<details>
<summary><strong>11 Opt-in App Themes (Pure Rust, Reversible Backups)</strong></summary>

Managed from `evoker ctl apps` (all disabled by default). One-time backups are stored in `~/.local/state/evoker/backups/apps/`. **Before uninstalling Evoker, click `DISABLE ALL` in `evoker ctl apps` to restore every modified config.**

| # | App | Files Managed | Restore Behavior |
|---|---|---|---|
| 1 | **Fastfetch** | `~/.config/evoker/fastfetch/{config.jsonc,user.json}`, `~/.local/bin/evoker-fastfetch` (non-destructively adapts colors of existing `~/.config/fastfetch/config.jsonc`) | Removes marker, wrapper & `config.jsonc` (preserves `user.json` and global config) |
| 2 | **Neovim / LazyVim** | `~/.local/state/evoker/apps/nvim` + `SIGUSR1` live reload (preserves modular `lua/config/theme.lua`; installs `colors/evoker.lua` + `lua/plugins/evoker.lua` with backup otherwise) | Removes marker, sends `SIGUSR1` (reverts live to `neutral`), restores backup if applicable |
| 3 | **rmpc** | `~/.config/evoker/rmpc/{config.ron,user.json,themes/evoker.ron}`, `~/.local/bin/evoker-rmpc` | Removes marker, isolated config/theme & wrapper (preserves `user.json`) |
| 4 | **Lazygit** | `~/.config/evoker/lazygit/config.yml`, `~/.local/bin/evoker-lazygit` | Removes marker, isolated config & wrapper |
| 5 | **Yazi** | `~/.config/evoker/yazi/theme.toml` (+ symlinks to user `yazi.toml`/`keymap.toml`/`init.lua`/`plugins`), `~/.local/bin/evoker-yazi` | Removes marker, symlinks, isolated theme & wrapper (never touches `~/.config/yazi/theme.toml`) |
| 6 | **btop** | `~/.config/btop/themes/evoker.theme`, patches `btop.conf` + `USR2` reload | Restores `btop.conf` backup, deletes theme, sends `USR2` |
| 7 | **Terminals & Fish** | Isolated themes in `~/.local/state/evoker/themes/{terminals,fish}/`, `evoker-kitty`, `evoker-theme.fish`, plus live backed-up `foot`/`kitty`/`alacritty` | Auto-restores backups on `suspend` or `[OFF]` + `USR1` reload |
| 8 | **GTK 3 & 4** | `~/.config/gtk-3.0/gtk.css`, `~/.config/gtk-4.0/gtk.css` | Auto-restores `gtk3.css` / `gtk4.css` backups on `suspend` or `[OFF]` |
| 9 | **Vesktop / Spicetify** | `vesktop/themes/evoker-dynamic.theme.css`, `vesktop/settings/settings.json`; `spicetify/Themes/EvokerTUI/{color.ini,user.css}` + `spicetify-prev.txt` | Auto-restores Vesktop & Spicetify backups on `suspend` or `[OFF]` |
| 10 | **Obsidian** | `~/.config/evoker/obsidian/evoker-theme.css` + `<vault>/.obsidian/snippets/evoker-theme.css` + `enabledCssSnippets` | Removes snippet and unregisters from `appearance.json` |
| 11 | **Browsers** | Gecko (`userChrome.css`, `userContent.css`, `user.js` marked block) & Chromium/Brave Manifest V3 (`~/.config/evoker/browser-theme/manifest.json` + Flatpak `gtk.css`) | Removes CSS/markers and restores Flatpak GTK backups |

</details>

<details>
<summary><strong>Privacy & Network Access (Strict HTTPS, Zero Telemetry)</strong></summary>

Evoker sends **zero telemetry** and uses strict **HTTPS-only** requests (`ureq` + `rustls`, rejecting `http://`). Every network call is strictly on-demand:

| Module | Endpoint | Data Sent | How to Disable in `config.toml` |
|---|---|---|---|
| **AI Widget** (`ai`) | OpenAI (`api.openai.com`), Gemini (`generativelanguage.googleapis.com`), Anthropic (`api.anthropic.com`), or custom `https://` `[ai].base_url` | `system_prompt`, up to 8 recent turns, model, `max_tokens`, API key (`[ai].api_key` → `EVOKER_AI_API_KEY` → `OPENAI_API_KEY` / `GEMINI_API_KEY` / `ANTHROPIC_API_KEY`) | Omit `"ai"` from `[widgets].enabled` (default `[]`) |
| **Weather** | `https://api.open-meteo.com/v1/forecast` | `latitude`, `longitude` (4 decimals) only; 0 requests if `(0.0, 0.0)` | `[weather].enabled = false` |
| **Lyrics** | `https://lrclib.net/api/get` & `/api/search` | Cleaned MPRIS `artist_name`, `track_name`, `album_name`, `duration` (only if no local `.lrc` or cache hit) | `[lyrics].lrclib = false` or `[lyrics].enabled = false` |
| **MPRIS Covers** | Remote `https://` `mpris:artUrl` | Standard HTTPS GET for album art (local `file://` art stays offline) | Only triggered by players emitting remote `https://` art URLs |
| **Ping Widget** (`ping`) | ICMP echo to `[widgets].ping_host` (default `1.1.1.1`) | Standard ICMP echo while widget is visible | Omit `"ping"` from `[widgets].enabled` (default `[]`) |
| **Self-updater** | GitHub Releases API + `SHA256SUMS.txt` | Standard HTTPS GET **only** when running `evoker update` manually (verifies `SHA256SUMS.txt` over HTTPS; cryptographic signatures/attestations planned) | Never runs automatically |
| **Launcher Web Search** | `https://duckduckgo.com/?q=<query>` | Opens query in your default browser only on explicit web search | Do not trigger web search |

</details>

---

## Credits & Media Notice

- **Inspiration & Ecosystem:** Several TUI chrome and visual refinements in `v0.4.0` were inspired by **ANSi** ([`iNiR`](https://github.com/snowarch/iNiR) by `@snowarch`), incorporated with Snow's permission — mutual inspiration coming full circle. Thanks also to [`snowarch/inir-hub`](https://github.com/snowarch/inir-hub) for workflow/aesthetic inspiration and the reference design for the customizable `rmpc` component. Multi-shell switching is supported via [`config/niri-shell-switcher-evoker.fish`](config/niri-shell-switcher-evoker.fish).
- **Wayland Shell References:** Also inspired by **Noctalia**, **DankMaterialShell**, **Caelestia**, and **Morgan** for Wayland desktop utilities (privacy indicators, launcher calculator, custom bar modules, gaming mode, audio visualizer, and Polkit authentication agent).
- **Contributions & Security:**
  - **LTAR** — author of the Evoker SDDM TUI login theme (`sddm/evoker/`) and contributor of Wayland, runtime, audio, `9: EXTRAS`, and Polkit fixes in `v0.4.0` (`#40`, `#41`, `#43`).
  - **[@amdelulu](https://github.com/amdelulu)** — responsible disclosure of `GHSA-f93p-68gg-g6w5` (CWE-732, atomic `0600` permissions for `config.toml`, state, and profiles).
- **Wallpapers & Artwork in Previews:** Wallpapers and album covers shown in screenshots and demo videos are **not bundled or redistributed** with Evoker Shell. Preview wallpapers were obtained via `evoker-walls` (**Wallhaven** / **Konachan** / **Safebooru**, strictly SFW) alongside [`snowarch/iNiR-Walls`](https://github.com/snowarch/iNiR-Walls) (originally sourced from **Wallhaven** and **MoeWalls**). All artwork belongs to its respective authors and will be credited or removed from previews upon request.
- **Font:** JetBrains Mono (SIL OFL 1.1), not bundled.
- **Name:** "Evoker" is a reference to *Persona 3*. Independent fan project, not affiliated with or endorsed by Atlus or SEGA.

---

## License

Licensed under the [GNU General Public License v3.0 only (`GPL-3.0-only`)](LICENSE).
