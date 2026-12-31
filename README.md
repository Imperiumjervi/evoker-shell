<p align="center">
  <img src="assets/branding/hero-evoker-bw.png" alt="Evoker Shell — Native Rust Wayland TUI Desktop Shell for Niri" width="100%">
</p>

<h1 align="center">Evoker Shell</h1>

<p align="center">
  <strong>A lightweight, self-contained, TUI-styled Wayland desktop shell for <a href="https://github.com/YaLTeR/niri">Niri</a> — written in pure Rust with adaptive WCAG AA palettes.</strong>
</p>

<p align="center">
  <a href="https://github.com/Imperiumjervi/evoker-shell/releases/tag/v0.4.1"><img src="https://img.shields.io/badge/release-v0.4.1-F2F2F2?style=flat-square&labelColor=0A0A0A" alt="Release v0.4.1"></a>
  <img src="https://img.shields.io/badge/Rust-1.85%2B-D0D0D0?style=flat-square&labelColor=0A0A0A" alt="Rust 1.85+">
  <img src="https://img.shields.io/badge/evoker-9.17%20MiB-D0D0D0?style=flat-square&labelColor=0A0A0A" alt="evoker 9.17 MiB">
  <img src="https://img.shields.io/badge/evoker--walls-3.54%20MiB-D0D0D0?style=flat-square&labelColor=0A0A0A" alt="evoker-walls 3.54 MiB">
  <img src="https://img.shields.io/badge/tests-516%20passing-D0D0D0?style=flat-square&labelColor=0A0A0A" alt="516 tests passing">
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-GPL--3.0--only-8A8A8A?style=flat-square&labelColor=0A0A0A" alt="License GPL-3.0-only"></a>
</p>

<p align="center">
  <strong>English</strong> · <a href="README.es.md">Español</a> · <a href="https://github.com/Imperiumjervi/evoker-shell/releases/tag/v0.4.1">Download v0.4.1</a> · <a href="CHANGELOG.md">Changelog</a> · <a href="docs/README.md">Docs</a> · <a href="config/config.example.toml">Config Reference</a>
</p>

<!-- DEMO_VIDEO_SLOT: Insert demo video here when recorded -->

---

## What's Included

Evoker Shell renders directly to Wayland BGRA `wl_shm` surfaces—no Electron, no QML, no webviews in the core daemon. *(The optional SDDM login theme in `scripts/install-sddm.sh` is a separate QtQuick theme outside the desktop shell.)*

- **Bars & Unified TUI Chrome:** 8 bar layouts (`edge`, `floating`, `compact`, `top_only`, `bottom_only`, `left_rail`, `right_rail`, `custom`), `classic`/`modern` styles, free `left`/`center`/`right` module zones with per-layout presets, `edge`/`floating`/`islands` appearance, 6 separators (`segments`, `brackets`, `line`, `slash`, `dot`, `space`), inline meters, `numbers`/`names`/`dots` workspaces, `on_hover` visibility, unified `[tui]` chrome (8 `frame_style`, 5 `title_style`, `title_align`, `title_case`, `panel_gap_ch`), and isolated `[[bars.custom_modules]]` (`process_group`, 4 KiB cap).
- **Wallpapers, Adaptive Palettes & Rice Profiles:** native interactive gallery (`ALL / IMAGES / GIFS / LIVE / ★ FAV`), WCAG AA palette extraction (`dark`, `light`, `vivid`, `wide`, `neon`, `monochrome`), shareable Rice Profiles (`8: PROFILES` / `evoker profile`, stripping API keys and private paths), and standalone **`evoker-walls`** (`3.54 MiB`, `0 %` daemon impact)—a Rust TUI/CLI multi-source browser (**100 % SFW by default** across Wallhaven, Konachan, Safebooru, Danbooru & `ALL`) with color/resolution filters, collections, curated packs, and native Kitty preview. *(An opt-in `allow_nsfw` flag exists in the `0600` config under user responsibility; off by default.)*
- **Widgets, Launcher & Panels:** 11 draggable desktop widgets, lazy Unicode `cava` visualizer (`0 %` CPU when silent), instant synced `MPD`/`rmpc` `.lrc` lyrics, Launcher (`APPS` / `ASCII` / `CLIP` + inline calculator `= <expr>`), Quick Panel (Wi-Fi, Bluetooth, DND, Caffeine, Night Light, Power Profiles), anchored notification history, screen capture/recording, `MIC`/`CAM` privacy chips, monitor & keybind managers, and 12 built-in languages (`en`, `es`, `pt`, `fr`, `de`, `it`, `ru`, `pl`, `nl`, `tr`, `ja`, `zh`).
- **Lockscreen, Greeter, Gaming Mode & Polkit:** native PAM session lockscreen, fullscreen TUI Greeter (Pac-Man / Snake / minimal), `evoker ctl gaming` (DND, hidden widgets, paused live wallpaper, `performance` profile), and an opt-in native Polkit TUI agent (`evoker polkit-agent` with in-memory password redaction).
- **Reversible App Themes & `9: EXTRAS`:** 11 opt-in app integrations with strict multi-shell isolation (`evoker ctl apps`, one-time backups, automatic `suspend`/`resume`) and the `9: EXTRAS` modular manager with manifests and pre-change backups (`rmpc`, SDDM theme, Spicetify, `fastfetch`, `lazy.nvim`, Apps TUI Bundle, `evoker-walls`).

---

## Visual Showcase

<p align="center">
  <img src="assets/preview/desktop-hero.png" alt="Evoker Shell TUI desktop with adaptive palette, bars, music widget with Unicode cava visualizer, and synced lyrics" width="100%">
  <br><sub><strong>Desktop Hero</strong> — adaptive palette, top/bottom TUI bars, <code>[ MUSIC ]</code> with lazy Unicode <code>cava</code> visualizer, and synced <code>[ LYRICS ]</code></sub>
</p>

### Animated Previews

<p align="center">
  <img src="assets/preview/bar-layouts.gif" alt="Cycle of Evoker Shell bar layouts: edge, floating, islands, compact, left_rail, and top_only" width="100%">
  <br><sub><strong>Bar Layouts &amp; Styles</strong> — <code>edge</code>, <code>floating</code> + <code>segments</code>, <code>islands</code> + <code>dots</code>, <code>compact</code> classic, <code>left_rail</code>, and <code>top_only</code></sub>
</p>

<table>
  <tr>
    <td width="50%">
      <img src="assets/preview/tui-chrome.gif" alt="Cycle of unified [tui] chrome presets across frames, title styles, panel gaps, and bar meters">
      <p align="center"><sub><strong>Unified TUI Chrome</strong> — <code>rounded</code>/<code>tab</code>, <code>double</code>/<code>brackets</code>, <code>thick</code>/<code>inverted</code>, <code>dashed</code>/<code>inline</code> &amp; <code>ascii</code>/<code>plain</code></sub></p>
    </td>
    <td width="50%">
      <img src="assets/preview/adaptive-palettes.gif" alt="Adaptive WCAG AA palettes cycling across ZZZ crimson, HSR sapphire, HSR amber, light mode, and monochrome">
      <p align="center"><sub><strong>Adaptive Palettes</strong> — automatic WCAG AA extraction across crimson, sapphire, warm amber, light mode &amp; monochrome</sub></p>
    </td>
  </tr>
</table>

### Settings (9 Tabs) & Modular Extras

<table>
  <tr>
    <td width="33.3%">
      <img src="assets/preview/settings-general.png" alt="Settings 1: GENERAL with 9 sidebar tabs">
      <p align="center"><sub><strong><code>1: GENERAL</code></strong> — wallpaper, palette, font &amp; 12 languages</sub></p>
    </td>
    <td width="33.3%">
      <img src="assets/preview/settings-chrome.png" alt="Settings 6: EFFECTS live TUI Chrome selector">
      <p align="center"><sub><strong><code>6: EFFECTS</code></strong> — live <code>[tui]</code> frame &amp; title mini-previews</sub></p>
    </td>
    <td width="33.3%">
      <img src="assets/preview/settings-extras.png" alt="Settings 9: EXTRAS modular manager">
      <p align="center"><sub><strong><code>9: EXTRAS</code></strong> — install/remove optional modules with backups</sub></p>
    </td>
  </tr>
</table>

### Wallpaper Gallery & `evoker-walls`

<table>
  <tr>
    <td width="50%">
      <img src="assets/preview/gallery.png" alt="Native Evoker wallpaper gallery with media filters and favorites">
      <p align="center"><sub><strong>Native Gallery</strong> — <code>ALL / IMAGES / GIFS / LIVE / ★ FAV</code> carousel</sub></p>
    </td>
    <td width="50%">
      <img src="assets/preview/evoker-walls.png" alt="evoker-walls standalone TUI in Kitty with SFW search and image preview">
      <p align="center"><sub><strong><code>evoker-walls</code> TUI</strong> — standalone SFW search &amp; native Kitty <code>[ PREVIEW ]</code></sub></p>
    </td>
  </tr>
</table>

### Launcher, Greeter & Gaming Mode

<table>
  <tr>
    <td width="33.3%">
      <img src="assets/preview/launcher.png" alt="Evoker Launcher with APPS, ASCII, CLIP tabs and inline calculator">
      <p align="center"><sub><strong>Launcher</strong> — <code>APPS / ASCII / CLIP</code> + <code>= CALC</code></sub></p>
    </td>
    <td width="33.3%">
      <img src="assets/preview/greeter.png" alt="Native fullscreen TUI Greeter with maze intro and live system info">
      <p align="center"><sub><strong>Native TUI Greeter</strong> — maze intro &amp; live system info</sub></p>
    </td>
    <td width="33.3%">
      <img src="assets/preview/gaming-mode.png" alt="Gaming Mode active with DND, hidden widgets, and performance profile OSD">
      <p align="center"><sub><strong>Gaming Mode</strong> — <code>[ GAME ]</code> + <code>[ DND ]</code> + <code>[ PRF ]</code> OSD</sub></p>
    </td>
  </tr>
</table>

### Reversible App Themes & SDDM

Every integration in **`[ THEMED APPS ]`** (`evoker ctl apps`) is **off by default** and enforces strict **multi-shell isolation**: Evoker themes apply only while Evoker is running and toggled `[ON]`, keeping one-time backups in `~/.local/state/evoker/backups/apps/` and auto-restoring on exit or shell switch (`evoker apps suspend` / `resume`).

<table>
  <tr>
    <td width="50%">
      <img src="assets/preview/apps-modal.png" alt="Evoker THEMED APPS modal with live toggles">
      <p align="center"><sub><strong><code>[ THEMED APPS ]</code> Modal</strong> — live <code>[ON]</code>/<code>[OFF]</code> toggles &amp; reversible backups</sub></p>
    </td>
    <td width="50%">
      <img src="assets/preview/app-sddm.jpg" alt="Evoker SDDM TUI login theme by LTAR">
      <p align="center"><sub><strong>SDDM TUI Theme</strong> (<code>scripts/install-sddm.sh</code>) — authored by <strong>LTAR</strong></sub></p>
    </td>
  </tr>
</table>

<p align="center">
  <img src="assets/preview/app-rmpc.jpg" alt="rmpc double-border layout with album art, synced lyrics, 7 tabs, and Braille cava" width="100%">
  <br><sub><strong><code>rmpc</code> Custom TUI</strong> — double-border layout, synced lyrics, 7 tabs &amp; Braille <code>cava</code> (editable via <code>~/.config/evoker/rmpc/user.json</code>)</sub>
</p>

<table>
  <tr>
    <td width="50%">
      <img src="assets/preview/app-terminal-suite.jpg" alt="Kitty with non-destructive Fastfetch and btop">
      <p align="center"><sub><strong>Kitty, Fastfetch &amp; btop</strong> — non-destructive palette sync &amp; sharp <code>r = 0</code> btop</sub></p>
    </td>
    <td width="50%">
      <img src="assets/preview/app-nvim-yazi.jpg" alt="Neovim evoker edition and isolated Yazi">
      <p align="center"><sub><strong>Neovim &amp; Yazi</strong> — live <code>SIGUSR1</code> switching &amp; isolated Yazi config</sub></p>
    </td>
  </tr>
  <tr>
    <td width="50%">
      <img src="assets/preview/app-vesktop.jpg" alt="Vesktop Discord with Evoker TUI theme">
      <p align="center"><sub><strong>Vesktop (Discord)</strong> — zero-blur TUI CSS with automatic restore</sub></p>
    </td>
    <td width="50%">
      <img src="assets/preview/app-spicetify.jpg" alt="Spotify Spicetify with EvokerTUI theme">
      <p align="center"><sub><strong>Spicetify (Spotify)</strong> — <code>EvokerTUI</code> synced to <code>palette.json</code></sub></p>
    </td>
  </tr>
</table>

---

## Installation

### 1. Stable Release (`v0.4.1` — Recommended)

The release archive includes both **`evoker`** and **`evoker-walls`**. Download and verify its SHA-256 checksum (`fish`):

```fish
set -l tag v0.4.1
set -l base "https://github.com/Imperiumjervi/evoker-shell/releases/download/$tag"
mkdir -p /tmp/evoker-install; and cd /tmp/evoker-install
curl -fsSLO "$base/evoker-$tag-linux-x86_64.tar.gz"
curl -fsSLO "$base/SHA256SUMS.txt"
sha256sum -c --ignore-missing SHA256SUMS.txt
tar -xzf "evoker-$tag-linux-x86_64.tar.gz"
install -Dm755 "evoker-$tag-linux-x86_64/evoker" "$HOME/.local/bin/evoker"
install -Dm755 "evoker-$tag-linux-x86_64/evoker-walls" "$HOME/.local/bin/evoker-walls"
evoker --version; and evoker-walls --version
```

> **Updates (`evoker update`):** currently verifies downloaded archives against `SHA256SUMS.txt` over HTTPS; cryptographic signatures and build attestations are on the roadmap.

### 2. Build from Source & Uninstall

`main` tracks stable releases (`v0.4.1`); `pre` is the CI-gated staging branch.

```fish
git clone https://github.com/Imperiumjervi/evoker-shell.git
cd evoker-shell
git checkout v0.4.1   # or `git checkout pre` for staging builds
sh scripts/install.sh --install-deps --setup-niri
```

To uninstall cleanly at user level, first click **`DISABLE ALL`** inside `evoker ctl apps` to restore any backed-up app configs, then run `fish scripts/uninstall.fish` (add `--purge-config` to also remove `~/.config/evoker/`) or `sh scripts/uninstall.sh`.

<details>
<summary><strong>Compatibility, Wayland Protocols &amp; Optional Dependencies</strong></summary>

- **Distros:** hardware-tested on Arch Linux / CachyOS (`pacman`); `scripts/install.sh --install-deps` also supports Gentoo (`emerge`), Fedora (`dnf`), Debian/Ubuntu (`apt-get`), and Void Linux (`xbps-install`).
- **Rust MSRV:** `1.85.0` (`edition = "2024"`).
- **Build dependencies:** `pkg-config`/`pkgconf`, `libpam`, `libwayland`, `libxkbcommon`, and `libpulse` headers (optional with `--no-default-features`).
- **Runtime requirements:** `niri` (`NIRI_SOCKET`), `libpam` (`/etc/pam.d/evoker` or fallback `/etc/pam.d/login`), session + system D-Bus, and a monospace font (`JetBrains Mono` recommended).
- **Wayland protocols:**
  - *Required:* `wl_compositor`, `wl_shm`, `wl_output`, `wl_seat`, `wl_data_device_manager`, `zwlr_layer_shell_v1`.
  - *Optional (graceful degradation):* `ext_session_lock_manager_v1` (PAM lock), `zwlr_gamma_control_manager_v1` (Night Light), `wp_fractional_scale_manager_v1` + `wp_viewporter`, `ext_data_control_manager_v1` / `zwlr_data_control_manager_v1` (clipboard), `zwp_relative_pointer_manager_v1` (widget drag), `ext_idle_notifier_v1` (60 s live-wallpaper idle pause).
- **Optional runtime tools:** `pipewire-pulse`/`libpulse` (volume), `brightnessctl` (backlight), `mpvpaper` (GPU live-wallpaper backend, preferred over `ffmpeg`), `ffmpeg` (built-in live wallpapers/posters/remux), `cava` (lazy audio visualizer), `wf-recorder` + `pactl` (screen recording), `swayidle` (idle timers), `power-profiles-daemon` (`PWR`/`BAL`/`PRF`), `tar` / `sha256sum` (profiles & updater).

</details>

<details>
<summary><strong>11 Opt-in App Themes (Managed Paths &amp; Restore Behavior)</strong></summary>

All disabled by default; one-time backups live in `~/.local/state/evoker/backups/apps/`. Click **`DISABLE ALL`** in `evoker ctl apps` before uninstalling.

| # | App | Managed Files | Restore Behavior |
|---|---|---|---|
| 1 | **Fastfetch** | `~/.config/evoker/fastfetch/{config.jsonc,user.json}`, `~/.local/bin/evoker-fastfetch` | Removes marker, wrapper & generated config (preserves `user.json` & global config) |
| 2 | **Neovim / LazyVim** | `~/.local/state/evoker/apps/nvim` + `SIGUSR1` live reload (`colors/evoker.lua` + `lua/plugins/evoker.lua` with backup) | Removes marker, sends `SIGUSR1` (reverts live to `neutral`), restores backup |
| 3 | **rmpc** | `~/.config/evoker/rmpc/{config.ron,user.json,themes/evoker.ron}`, `~/.local/bin/evoker-rmpc` | Removes marker, isolated config/theme & wrapper (preserves `user.json`) |
| 4 | **Lazygit** | `~/.config/evoker/lazygit/config.yml`, `~/.local/bin/evoker-lazygit` | Removes marker, isolated config & wrapper |
| 5 | **Yazi** | `~/.config/evoker/yazi/theme.toml` (+ user config symlinks), `~/.local/bin/evoker-yazi` | Removes marker, symlinks, isolated theme & wrapper (never edits `~/.config/yazi/theme.toml`) |
| 6 | **btop** | `~/.config/btop/themes/evoker.theme`, patches `btop.conf` + `USR2` reload | Restores `btop.conf` backup, deletes theme, sends `USR2` |
| 7 | **Terminals & Fish** | `~/.local/state/evoker/themes/{terminals,fish}/`, `evoker-kitty`, `evoker-theme.fish`, backed-up `foot`/`kitty`/`alacritty` | Auto-restores backups on `suspend` or `[OFF]` + `USR1` reload |
| 8 | **GTK 3 & 4** | `~/.config/gtk-3.0/gtk.css`, `~/.config/gtk-4.0/gtk.css` | Auto-restores `gtk3.css` / `gtk4.css` backups on `suspend` or `[OFF]` |
| 9 | **Vesktop / Spicetify** | `vesktop/themes/evoker-dynamic.theme.css`, `vesktop/settings/settings.json`; `spicetify/Themes/EvokerTUI/{color.ini,user.css}` | Auto-restores Vesktop & Spicetify backups on `suspend` or `[OFF]` |
| 10 | **Obsidian** | `~/.config/evoker/obsidian/evoker-theme.css` + `<vault>/.obsidian/snippets/evoker-theme.css` | Removes snippet and unregisters from `appearance.json` |
| 11 | **Browsers** | Gecko (`userChrome.css`, `userContent.css`, marked `user.js` block) & Chromium/Brave Manifest V3 + Flatpak `gtk.css` | Removes CSS/markers and restores Flatpak GTK backups |

</details>

---

## Performance (`v0.4.1`)

Measured on physical hardware: **CachyOS** (`Linux 7.4.0-6-cachyos`) · **Intel(R) N100** (4 cores) · **`niri 26.12`** on `eDP-1` (`1366×768@60.004Hz`, scale `1.0`) · **`rustc 1.101.0`** (`opt-level = "s"`, `lto = "fat"`, `codegen-units = 1`, `strip = "symbols"`, `panic = "abort"`).

| State / Benchmark | Measured Result (`v0.4.1`) | How to Reproduce |
|---|---|---|
| **`evoker` release binary** | **`9.17 MiB`** (`9.61 MB` / `9,612,640 B`) | `cargo build --release -p evoker` |
| **`evoker-walls` release binary** | **`3.54 MiB`** (`3.71 MB` / `3,713,432 B`, standalone) | `cargo build --release -p evoker-walls` |
| **Idle 60 s (`evoker daemon`, minimal)** | **`24.0 MiB` RSS / `10.7 MiB` PSS** (`0 kB` steady delta, `20` voluntary ctx switches) | `sh scripts/measure-rss.sh` |
| **Active session (4 widgets: `MUSIC`, `LYRICS`, `CLOCK`, `SYSTEM`)** | **`32.7 MiB` RSS / `20.5 MiB` PSS** stabilized (`55.5` / `39.3 MiB` brief cold start) | `evoker restart` + `/proc/<pid>/smaps_rollup` |
| **Gallery peak → post-gallery (10 s)** | **`48.5 → 31.8 MiB` RSS** (`34.2 → 18.4 MiB` PSS) | `sh scripts/measure-rss.sh` |
| **Polkit agent (`evoker polkit-agent`, idle)** | **`9.8 MiB` RSS / `3.7 MiB` PSS** | `/proc/<pid>/smaps_rollup` |
| **`evoker-walls` standalone SFW search (12 results)** | **`7.3 MiB` peak RSS / `4.4 MiB` peak PSS** (**`0 %` / `0 kB`** daemon impact) | `evoker-walls search anime --limit 12 --json` |
| **Gaming Mode & `cava` visualizer** | `cava` not spawned when silent (**`0 %` CPU**); Gaming Mode trims daemon to **`30.6 MiB` RSS / `19.1 MiB` PSS** | `evoker ctl gaming on` + `pgrep cava` |
| **Live wallpaper — `builtin` (`ffmpeg`, `15 fps`, `75 %`)** | Active: `evoker` **`7.8 %` CPU / `35.7 MiB` RSS** (`23.0` PSS) + `ffmpeg` **`15.4 %` CPU / `88.9 MiB` RSS** (`67.7` PSS) · **Smart Pause (`SIGSTOP`)**: **`0.0 %` CPU** | `1366×768` H.264 clip + `evoker ctl gaming on` |
| **Live wallpaper — `mpvpaper` (`hwdec=auto-safe`, default `auto`)** | Active: `evoker` **`0.6 %` CPU / `32.2 MiB` RSS** (`20.0` PSS) + separate `mpvpaper` **`8.2 %` CPU / `137.3 MiB` RSS** (`82.2` PSS) · **Smart Pause (IPC)**: **`0.25 %` CPU** | `live_backend = "mpvpaper"` + `evoker ctl gaming on` |
| **Test suite & file-size gate** | **`516` tests passing** (`406` `evoker` · `92` `evoker-core` · `18` `evoker-walls`), **`<= 800` lines/`.rs`** (`0` exceptions) | `cargo test --workspace && python3 scripts/check-line-limits.py` |

> **Live wallpaper tradeoff:** `mpvpaper` cuts combined CPU usage (`~9 %` vs `~23 %`) in exchange for higher combined RAM (`~170 MiB` vs `~125 MiB` RSS) compared to built-in `ffmpeg`.
>
> **Smart Pause** freezes live playback automatically when a monitor is occluded (`maximized_or_fullscreen` or `any_window`), Gaming Mode is active, the session locks, DPMS turns off, user is idle for `60 s`, or battery drops to `<= 20 %`.

---

## Privacy, Credits & License

<details>
<summary><strong>Network Access &amp; Privacy (Zero Telemetry, Strict HTTPS-Only)</strong></summary>

Evoker sends **zero telemetry** and enforces **HTTPS-only** requests (`ureq` + `rustls`, rejecting `http://`). Every network call is strictly on-demand:

| Module | Endpoint | Data Sent | How to Disable |
|---|---|---|---|
| **`evoker-walls`** (standalone) | Wallhaven, Konachan, Safebooru, Danbooru (`https://`) | User search query, SFW filters & image downloads only when manually invoked | Standalone binary; never runs in background |
| **AI Widget (`ai`)** | OpenAI, Gemini, Anthropic, or custom `https://` `[ai].base_url` | `system_prompt`, up to 8 recent turns, model, `max_tokens`, API key | Omit `"ai"` from `[widgets].enabled` (default `[]`) |
| **Weather** | `https://api.open-meteo.com/v1/forecast` | `latitude`, `longitude` (4 decimals); 0 requests if `(0.0, 0.0)` | `[weather].enabled = false` |
| **Lyrics** | `https://lrclib.net/api/get` & `/api/search` | Cleaned MPRIS track metadata (only on local `.lrc` & cache miss) | `[lyrics].lrclib = false` or `[lyrics].enabled = false` |
| **MPRIS Covers** | Remote `https://` `mpris:artUrl` | HTTPS GET for remote album art (`file://` stays offline) | Only if player emits remote `https://` art |
| **Ping Widget (`ping`)** | ICMP echo to `[widgets].ping_host` (default `1.1.1.1`) | ICMP echo while widget is visible | Omit `"ping"` from `[widgets].enabled` (default `[]`) |
| **Self-updater** | GitHub Releases API + `SHA256SUMS.txt` | HTTPS GET only when manually running `evoker update` | Never runs automatically |
| **Launcher Web Search** | `https://duckduckgo.com/?q=<query>` | Opens query in default browser only on explicit web search | Do not trigger web search |

</details>

- **Inspiration & Ecosystem:** TUI chrome and visual refinements were inspired by **ANSi** ([`iNiR`](https://github.com/snowarch/iNiR) by `@snowarch`), incorporated with Snow's permission—mutual inspiration coming full circle. Thanks also to [`snowarch/inir-hub`](https://github.com/snowarch/inir-hub) for workflow inspiration and the configurable `rmpc` reference design. Multi-shell switching is supported via [`config/niri-shell-switcher-evoker.fish`](config/niri-shell-switcher-evoker.fish).
- **Wayland References:** Also inspired by **Noctalia**, **DankMaterialShell**, **Caelestia**, and **Morgan** for Wayland desktop utilities (privacy chips, launcher calculator, custom bar modules, gaming mode, audio visualizer, and Polkit agent).
- **Contributions & Security:** **LTAR** (author of the Evoker SDDM TUI login theme in `sddm/evoker/` and Wayland/runtime/audio/`9: EXTRAS`/Polkit fixes `#40`, `#41`, `#43`) and **[@amdelulu](https://github.com/amdelulu)** (responsible disclosure of `GHSA-f93p-68gg-g6w5`, atomic `0600` permissions).
- **Wallpapers & Artwork:** Wallpapers and album covers shown in previews are **not bundled or redistributed** with Evoker Shell. Preview wallpapers used in screenshots and GIFs (including Wallhaven IDs `1ql7k3`, `rqw1kq`, and `lyr5wp` — *ZZZ* / *HSR* — fetched via `evoker-walls` across **Wallhaven** / **Konachan** / **Safebooru**, alongside [`snowarch/iNiR-Walls`](https://github.com/snowarch/iNiR-Walls) from **Wallhaven** / **MoeWalls**) were sourced strictly SFW; all artwork belongs to its respective authors and will be credited or removed upon request.
- **Typography & Name:** JetBrains Mono (SIL OFL 1.1, not bundled). "Evoker" references *Persona 3*—an independent fan project, not affiliated with or endorsed by Atlus or SEGA.
- **License:** [GNU General Public License v3.0 only (`GPL-3.0-only`)](LICENSE).
