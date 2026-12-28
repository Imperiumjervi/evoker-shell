# Development guide

## Prerequisites

Rust (Edition 2024, via `rustup`), `pkg-config`, and development packages for `pam`, `libpulse`, and `libxkbcommon`. See [`CONTRIBUTING.md`](../CONTRIBUTING.md) for per-distro names. `shellcheck` is needed only when touching scripts.

## Build and run

```sh
cargo build --workspace            # debug build
cargo build --release              # optimized binary: target/release/evoker
cargo build --no-default-features  # without the PulseAudio backend
```

## Validate (required before a PR)

```sh
python3 scripts/check-line-limits.py
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo clippy --workspace --no-default-features --all-targets -- -D warnings
cargo test --workspace
```

Unit tests live next to the code (`tests.rs` or `#[cfg(test)]` modules). Pure logic should be tested in `evoker-core`, where no display is needed. Themed-app scripts have `scripts/test-themed-apps.py`.

## Testing in Niri

1. Run a nested or real Niri session.
2. Start your build: `target/release/evoker` (stop any other running Evoker first).
3. Drive it with `evoker ctl ...` (open popups, Settings, gaming mode, etc.).
4. Check idle behavior: CPU should read `0 %` and `scripts/measure-rss.sh` (or `.fish`) reports memory.
5. Verify at `1366×768` and with at least one non-English language.

Use `config/config.example.toml` as a starting config. Avoid editing your real Niri `config.kdl` while testing.

## Adding a bar module

1. Add the variant to `BarModule` in `evoker-core/src/config/bars.rs` (serde `snake_case`) plus validation/defaults and tests.
2. Add its data source in `evoker/src/sources/` if it needs system state (event-driven, no hot polling).
3. Render it in the bar modules (`modules/bar_top`, `bar_bottom`, `bar_rail`, shared pieces in `bar_common.rs`) including hit-testing.
4. Expose it in the Bars Settings tab and add label strings to i18n.
5. Add tests; keep each file `<= 800` lines.

## Adding a popup

1. Create a module under `evoker/src/modules/` with layout, draw, and input handling; use the shared TUI painting helpers so `[tui]` chrome applies.
2. Register its surface in `wayland/` (see `overlay_slots.rs` so configure/close/scale/output-removal are handled centrally) and anchor it with `popup_anchor` when opened from the bar.
3. Add an IPC command in `evoker-core/src/ipc/` and the `evoker ctl` parser in `ipc_client/` if it should be openable externally.
4. Ensure it frees buffers and stops timers when closed.

## Adding an extra

1. Add an `ExtraId` and its status/operations in `evoker/src/extras/`.
2. Keep all writes inside Evoker-owned paths, make operations reversible, and run them off the Wayland thread.
3. Add the row and strings to the `9: EXTRAS` tab and cover the logic with tests.

## Adding an i18n key

1. Add a variant to `TextKey` (shell UI) or `SettingsKey` (Settings UI) in `evoker-core/src/i18n/`.
2. Provide the text for all 12 languages (`es`, `en`, `pt`, `fr`, `de`, `it`, `ru`, `pl`, `nl`, `tr`, `ja`, `zh`) in the catalog data files.
3. Use `tr(TextKey::...)` / `tr_settings(SettingsKey::...)` in the UI. The i18n tests fail if a language is missing.
4. Keep catalog files under the 800-line limit (new entries may require a new data file).

## Commits and PRs

Conventional Commits, small PRs against `main`, tests for behavior changes, and a note on how you tested UI changes in a live session. See [`AGENTS.md`](../AGENTS.md) for the anti-bloat policy.
