# Changelog

All notable changes to Evoker Shell are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [0.4.0] - 2026-12-29

### Added
- **Standalone `evoker-walls` crate & binary (`3.54 MiB`, `0 %` daemon impact):**
  - Interactive TUI and headless CLI wallpaper browser/downloader (`crates/evoker-walls`).
  - SFW-by-default multi-source search across Wallhaven, Konachan, Safebooru, Danbooru, and the `ALL` aggregator.
  - Filters for category, resolution, sort order, and hex color (including *Match Evoker Palette*).
  - Custom collections, curated wallpaper packs, full-scale Kitty graphics `[ PREVIEW ]` (`ratatui-image 12`), and automatic Evoker palette reload on apply.
  - Opt-in `allow_nsfw` control in `0600` config (disabled by default; strictly SFW out of the box).
- **Settings `9: EXTRAS` modular manager:**
  - Install, reinstall, and remove optional integrations with manifests and pre-change backups (`evoker-walls`, `rmpc` + `on_song_change` hook, SDDM theme via `pkexec`, Spotify/Spicetify, `fastfetch`, `lazy.nvim`, and Apps TUI Bundle).
- **Unified TUI Chrome (`[tui]`):**
  - 8 frame styles, 5 title styles, panel gap, live mini-previews in `6: EFFECTS`, and TUI bar controls (appearance modes, 6 separators, meters, workspace styles, and `on_hover` visibility with hysteresis) unified across Settings, popups, widgets, overlays, modals, and themed apps.
- **Native Polkit TUI Agent (opt-in):**
  - `evoker polkit-agent` / `[system].polkit_agent = true` with native Wayland TUI prompt, `polkit-agent-helper.socket` support, in-memory password redaction, and a fixed-size non-reallocating buffer (`9.4 MiB` RSS / `3.3 MiB` PSS at idle).
- **Audio Visualizer (`cava`) & Instant Lyrics:**
  - Lazy Unicode `cava` visualizer in bars and the `[ MUSIC ]` widget (runs only while audio plays, with restart backoff).
  - Instant synced lyrics for `MPD` / `rmpc` via `on_song_change` hook.
- **Native TUI Greeter:**
  - Fullscreen Pac-Man / Snake / minimal greeter (`[greeter].enabled = true`), IPC (`evoker ctl greeter`), and live preview in `6: EFFECTS`.
- **Gaming Mode:**
  - `evoker ctl gaming [on|off|toggle|status]` toggling DND, hidden widgets, paused live wallpapers, and `performance` power profile (each configurable under `[gaming]`).
- **Desktop UX & Bar Modules:**
  - Script-driven `[[bars.custom_modules]]` (up to 16 modules, isolated `process_group`, 4 KB output limit).
  - Launcher calculator (`= <expr>`), anchored notification history popup (50 entries), mic volume/mute & input/output selectors, and `MIC` / `CAM` privacy chips.
  - Complete 12-language i18n coverage (`en`, `es`, `pt`, `fr`, `de`, `it`, `ru`, `pl`, `nl`, `tr`, `ja`, `zh`).
- **Branch & CI Workflow:**
  - Active CI gates on both `main` (stable releases/tags) and `pre` (staging/testing), plus public `AGENTS.md` and `docs/` contributor guides.

### Fixed
- **Wayland, Bars & Notifications:** Fixed `SensorStrip` protocol handling, opaque regions, TUI borders, popup anchoring, cold-start vs. live bar geometry on output dimension updates, `wl-copy` zombie reaping, and notification TUI header deduplication.
- **Media & MPRIS:** Prevented `mpvpaper` from hijacking MPRIS media state and filtered PulseAudio monitor sources.
- **Greeter & Extras:** Deduplicated `BAT` display in Greeter, fixed hit-testing in `9: EXTRAS`, and hardened SDDM `pkexec` invocation.
- **Keybinds & Restart:** Hardened keybinds editor, protected user Niri binds, and supported TTY restart.
- **Security & Dependencies:** Bumped `zbus` to address `RUSTSEC-2026-0724` and `RUSTSEC-2026-0740`, fixed `--no-default-features` clippy build, and enforced `<= 800` lines per `.rs` file (`0` allowlist exceptions).

## [0.3.1] - 2026-12-26

- Previous stable release with 8 bar layouts, free module zones, Rice Profiles, 11 opt-in reversible app themes, and `GHSA-f93p-68gg-g6w5` atomic `0600` config/state permissions.
