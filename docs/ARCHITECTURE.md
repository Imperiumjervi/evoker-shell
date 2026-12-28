# Architecture

Evoker Shell is a single native Rust daemon for [Niri](https://github.com/YaLTeR/niri). Everything is drawn by the CPU into BGRA `wl_shm` buffers attached to `layer-shell` surfaces: no QML, Electron, or webviews.

## Workspace split

```
crates/
  evoker-core/   pure logic, no Wayland: config, ipc types, palette, i18n, state, parsers
  evoker/        daemon + CLI: wayland/, modules/, sources/, render/, extras/, cli/
```

- **`evoker-core`** compiles and tests without a display. It owns `Config` (TOML parse, strict validation, atomic `0600` save), IPC command/response types (`ipc/`), palette extraction and WCAG contrast (`palette/`), the 12-language catalogs (`i18n/`), persisted state (`state.rs`), and parsers (`lrc`, `calendar`).
- **`evoker`** owns every side effect: Wayland protocols, D-Bus, PulseAudio, child processes, files outside config, networking.

## Data flow

```
sources/  ──►  wayland/  ──►  modules/  ──►  render/
(events)      (state+glue)    (UI/layout)    (pixels → wl_shm)
```

1. **`sources/`** are event producers: battery, network, Bluetooth, MPRIS, notifications, audio, privacy, `cava`, Niri IPC, custom bar modules, etc. They register on the `calloop` event loop (D-Bus signals, fds, slow timers) and never poll aggressively; idle CPU must be `0 %`.
2. **`wayland/`** holds the application state, protocol handling (`layer-shell`, session lock, idle notify, viewporter, data control), surface lifecycle (`overlay_slots`), output geometry, popup anchoring (`popup_anchor`), and glue that turns source events and IPC commands into dirty flags and redraws.
3. **`modules/`** are the UI units: bars (`bar_top`, `bar_bottom`, `bar_rail`), popups, launcher, settings tabs, gallery, lockscreen, greeter, Polkit dialog, widgets, themed apps. They compute layout, hit-testing, and draw into a canvas.
4. **`render/`** is the in-house canvas (`Pixmap`, premultiplied BGRA), text (`cosmic-text`), and TUI primitives.

Redraws are demand-driven: a surface is only repainted when marked dirty, and idle surfaces release their buffers.

## `[tui]` chrome

The `[tui]` config section (frame style, title style/alignment/case, panel gap) is rendered through shared TUI painting helpers so Settings, popups, widgets, overlays, the greeter, the Polkit dialog, and themed apps look consistent. Bar appearance (appearance mode, separators, meters, workspace style, visibility) lives in `[bars]`. Defaults preserve the classic thin-border look for configs without `[tui]`.

## Extras

`crates/evoker/src/extras/` implements the `9: EXTRAS` Settings tab: a manager for optional components (for example `rmpc` integration, SDDM theme, Spotify/Spicetify, fastfetch, lazy.nvim, the Apps TUI bundle). Each extra has a status, install/update/remove operations run off the Wayland thread, and files are written under Evoker-owned paths only.

## IPC

- Wire types live in `evoker-core/src/ipc/` (shared by both sides).
- The daemon listens on a Unix socket in the user runtime directory (`ipc_server.rs`, applied in `wayland/ipc.rs`); permissions are restricted to the current user.
- `evoker ctl <command>` (`ipc_client/`) parses CLI arguments and sends commands such as opening popups, toggling gaming mode, or querying notification history.

## Configuration and state

- `config.toml` (user-edited, strict `deny_unknown_fields` validation, template in `config/config.example.toml`).
- `state.toml` and other runtime state are separate from config and written atomically.
- Generated Niri snippets (effects, system overrides) are written to Evoker-owned files and never edit the user's `config.kdl`.

## Optional features

The `audio` Cargo feature (default on) gates the PulseAudio backend; the workspace must also build and pass clippy with `--no-default-features`.
