# Changelog

All notable changes to Evoker Shell are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [0.4.1] - 2026-12-30

### Security & Hardening
- **Blocked RCE & command leakage in Rice Profiles (`evoker-core/src/config/profiles.rs`):**
  - `RiceProfile::from_config` now clears `bars.custom_modules` so user shell commands (`exec`, `on_click`, `on_right_click`) are never exported in shared profiles.
  - `RiceProfile::from_toml_str` and `apply_profile_to_config` strip and ignore any `bars.custom_modules` from imported profiles while preserving the local user's existing `custom_modules` intact.
  - Added regression unit tests covering both export sanitization and tampered TOML/struct profile application.
- **Hardened anti-SSRF & redirect validation in `evoker-walls` (`evoker-walls/src/http.rs`):**
  - Expanded blocked IP ranges to cover IPv4 private/reserved networks (`10.0.0.0/8`, `172.16.0.0/12`, `192.168.0.0/16`, `127.0.0.0/8`, `169.254.0.0/16`, `100.64.0.0/10`, `0.0.0.0/8`, multicast/reserved) and IPv6 (`::1`, `fc00::/7`, `fe80::/10`, and IPv4-mapped `::ffff:...`).
  - Disabled blind automatic redirects (`max_redirects(0)`) in `ureq` and added manual bounded redirect handling (up to 5 hops) that resolves relative `Location` headers and re-validates every hop against the `https://` + anti-SSRF guard.

### Fixed
- **Synchronized `evoker-walls` in `evoker update` (`evoker/src/cli/update.rs`):**
  - When `~/.local/bin/evoker-walls` is already installed and the downloaded release tarball includes `evoker-walls`, `evoker update` now validates and atomically updates both binaries (`0755`). If `evoker-walls` is not installed, it is not installed automatically.

### Documentation & Community
- Added GitHub Issue templates (`.github/ISSUE_TEMPLATE/bug_report.yml`, `feature_request.yml`, `config.yml`).
- Clarified in `README.md` and `README.es.md` that Evoker Shell is a TUI-styled native Wayland desktop shell (not running inside a terminal) built around a compact Rust core with opt-in extras, and added a transparent note on `evoker update`'s HTTPS `SHA256SUMS.txt` integrity check.

## [0.4.0] - 2026-12-29

### Added / Features
- **Unified TUI Chrome (`[tui]` & `[bars]`, inspired by ANSi / `iNiR` by `@snowarch`):**
  - 8 `frame_style` presets (`rounded`, `thin`, `thick`, `double`, `dashed`, `ascii`, `block`, `none`), 5 `title_style` modes (`inline`, `tab`, `brackets`, `inverted`, `plain`), `title_align` (`left`, `center`, `right`), `title_case` (`lower`, `upper`, `title`), and `panel_gap_ch` (`0..=4`) unified across Settings, popups, widgets, overlays, modals, and themed apps.
  - Live TUI Chrome mini-previews in `6: EFFECTS` and full TUI bar controls: 3 `appearance_mode` values (`edge`, `floating`, `islands`), 6 `separator_style` presets (`line`, `space`, `slash`, `dot`, `brackets`, `segments`), inline bar meters (`show_meters`, `meter_length_ch`), 3 `workspace_style` modes (`numbers`, `names`, `dots`), and dynamic `visibility` (`always`, `empty_workspace`, `on_hover` with pointer hysteresis).
- **Standalone `evoker-walls` crate & binary (`3.54 MiB`, `0 %` daemon impact):**
  - Interactive TUI and headless CLI wallpaper browser/downloader (`crates/evoker-walls`).
  - Strictly SFW-by-default multi-source search across Wallhaven, Konachan, Safebooru, Danbooru, and the `ALL` aggregator.
  - Filters for category, resolution, sort order, and hex color (including *Match Evoker Palette*), custom collections, curated packs, full-scale native Kitty graphics `[ PREVIEW ]` (`ratatui-image 12`), and automatic Evoker palette reload on apply.
  - Opt-in `allow_nsfw` flag in `0600` config (disabled by default; strictly SFW out of the box).
- **Settings `9: EXTRAS` modular manager:**
  - Install, reinstall, and remove optional integrations with manifests and pre-change backups (`evoker-walls`, `rmpc` + `on_song_change` hook, SDDM theme via `pkexec`, Spotify/Spicetify, `fastfetch`, `lazy.nvim`, and Apps TUI Bundle).
- **Native Polkit TUI Agent (opt-in):**
  - `evoker polkit-agent` / `[system].polkit_agent = true` with native Wayland TUI prompt, `polkit-agent-helper.socket` support, in-memory password redaction, and a fixed-size non-reallocating buffer (`9.4 MiB` RSS / `3.3 MiB` PSS at idle).
- **Audio Visualizer (`cava`) & Instant Lyrics:**
  - Lazy Unicode `cava` visualizer in bars and the `[ MUSIC ]` widget (runs only while audio plays, with restart backoff).
  - Instant synced lyrics for `MPD` / `rmpc` via the `on_song_change` hook.
- **Native TUI Greeter:**
  - Fullscreen Pac-Man / Snake / minimal greeter (`[greeter].enabled = true`), IPC (`evoker ctl greeter`), and live preview in `6: EFFECTS`.
- **Gaming Mode:**
  - `evoker ctl gaming [on|off|toggle|status]` toggling DND, hidden widgets, paused live wallpapers, and `performance` power profile (each individually configurable under `[gaming]`).
- **Desktop UX & Bar Modules:**
  - Script-driven `[[bars.custom_modules]]` (up to 16 modules, isolated `process_group`, 4 KB output cap).
  - Launcher calculator (`= <expr>`), anchored notification history popup (50 entries), mic volume/mute & input/output selectors, and `MIC` / `CAM` privacy chips.
  - Complete 12-language i18n coverage (`en`, `es`, `pt`, `fr`, `de`, `it`, `ru`, `pl`, `nl`, `tr`, `ja`, `zh`).

### Fixed
- **Wayland, Bars & Notifications (`#43`, `1dbab74`, `810dd6d`, `61a3b65`):**
  - Fixed `SensorStrip` protocol handling, opaque regions, TUI borders, edge bar border styling, and popup anchoring.
  - Unified cold-start and live bar geometry on output dimension updates, persisted active layout presets, and resized compact bars on output `logical_size` changes.
  - Reaped `wl-copy` zombie child processes and deduplicated notification TUI headers.
- **Runtime, Audio & Gaming Mode (`#40`, `4790f32`, `d4079b5`):**
  - Added restart backoff to `cava`, filtered PulseAudio monitor sources, isolated `[[bars.custom_modules]]` in a dedicated `process_group`, and fixed Gaming Mode state/restore edge cases.
  - Prevented `mpvpaper` from hijacking MPRIS media state and fixed the `--no-default-features` clippy build.
- **Polkit, `9: EXTRAS`, Greeter, Keybinds & i18n (`#41`, `4790f32`, `a623505`, `a975e50`):**
  - Fixed `9: EXTRAS` hit-testing, `rmpc` hook handling, Polkit protocol edge cases, and `polkit-agent-helper.socket` support.
  - Deduplicated `BAT` display in Greeter, localized launcher and notification strings, and aligned the `1–9` Settings tab hint across all 12 languages.
  - Hardened the keybinds editor, protected user Niri binds, and added TTY restart support.

### Security & Hardening
- Bumped `zbus` to `6.9.0` (`RUSTSEC-2026-0724`) and `6.11.0` (`RUSTSEC-2026-0740`).
- Hardened SDDM `pkexec` invocation (`extras/sddm.rs`) with static scripts and positional arguments, enforced a fixed-capacity non-reallocating redacted Polkit password buffer, and capped `[[bars.custom_modules]]` stdout to 4 KB with child process cleanup.
- Enforced `<= 800` lines per `.rs` file (`0` allowlist exceptions).

### Documentation & Extras
- Added public `AGENTS.md` and `docs/` contributor guides, synchronized `config/config.example.toml`, and refreshed `v0.4.0` TUI Chrome showcase screenshots.
- Enabled active CI gates on both `main` (stable releases/tags) and `pre` (staging/testing).
- Bundled `evoker-walls` inside `evoker-v0.4.0-linux-x86_64.tar.gz` alongside the standalone `evoker-walls-v0.4.0-linux-x86_64.tar.gz` archive.

## [0.3.1] - 2026-12-26

- Previous stable release with 8 bar layouts, free module zones, Rice Profiles, 11 opt-in reversible app themes, and `GHSA-f93p-68gg-g6w5` atomic `0600` config/state permissions.
