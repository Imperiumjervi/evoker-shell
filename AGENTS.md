# AGENTS.md — Guide for AI-assisted contributions

This file is for anyone contributing to Evoker Shell with an AI coding agent (Claude Code, Codex, Antigravity, Cursor, etc.). Humans should also read [`CONTRIBUTING.md`](CONTRIBUTING.md); the full docs index is [`docs/README.md`](docs/README.md).

## Workspace architecture

| Crate | Role |
| --- | --- |
| `crates/evoker-core` | Pure, Wayland-free logic: `Config` (TOML load/validate/save), IPC wire types, palette math, i18n catalogs, parsers, persisted state. Must build and test without any display. |
| `crates/evoker` | The daemon and CLI: Wayland/`layer-shell` surfaces rendered into `wl_shm` buffers, D-Bus/system integrations (`sources/`), UI (`modules/`), IPC server (`ipc_server.rs`), `evoker ctl`/`profile`/`update` CLI. |

Rule of thumb: if it needs `wayland-client`, `zbus`, `libpulse`, or a process/file side effect, it belongs in `evoker`. If it is data, validation, or a pure function, it belongs in `evoker-core`. See [`docs/ARCHITECTURE.md`](docs/ARCHITECTURE.md).

## Non-negotiable rules

1. **`0 %` CPU at idle.** No busy loops and no aggressive polling. Prefer event sources (`calloop`, D-Bus signals, Wayland events). Any timer must be justified, as slow as possible, and stopped when its UI is closed.
2. **Hard limit of `<= 800` lines per `.rs` file** (tests included). Split by responsibility. Enforced by `scripts/check-line-limits.py`.
3. **TUI design must be legible at `1366×768`.** Popups, modals, and Settings tabs must fit and stay readable on that resolution at scale `1`.
4. **No heavy crates without justification.** Disable default features, explain binary size / compile time / RAM impact in the PR. No Electron, WebView, or QML in the core daemon.
5. **12 languages.** Every user-visible string goes through `evoker-core/src/i18n/` (`TextKey` / `SettingsKey`) and must be provided for `es`, `en`, `pt`, `fr`, `de`, `it`, `ru`, `pl`, `nl`, `tr`, `ja`, `zh`. Never hard-code UI text.
6. **Opt-in by default for anything invasive** (external processes, app theming, Polkit agent, visualizer). Features must degrade gracefully when a protocol, binary, or D-Bus service is missing.
7. **Security hygiene:** secrets and config files are written atomically with `0600`; no plaintext secrets in logs; every `unsafe` block carries a `// SAFETY:` comment.

## Mandatory validation before opening a PR

Run all of these from the repo root; all must pass:

```sh
python3 scripts/check-line-limits.py
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo clippy --workspace --no-default-features --all-targets -- -D warnings
cargo test --workspace
```

If you touch installer scripts, also run `shellcheck` on them (see `CONTRIBUTING.md`).

## Anti-bloat policy

**Accepted:**
- Bug fixes with a regression test.
- Features that are small, opt-in, configurable via `config.toml`, covered by tests, and consistent with the TUI look.
- Performance, memory, and binary-size reductions with measurements.
- Refactors that split files or deepen modules, in their own PR with no behavior change.
- Translation and accessibility (contrast, legibility) improvements.

**Rejected:**
- Large dependencies, runtimes, or frameworks for something the standard library or an existing crate can do.
- Always-on background work, telemetry, or network access that is not explicitly opt-in.
- Speculative abstractions, config knobs nobody asked for, and dead code kept "just in case".
- Mixed PRs that combine refactors with new behavior.
- UI that only works at high resolutions, or strings missing from any of the 12 languages.
- Changes that edit the user's Niri `config.kdl` or other apps' configs without an explicit, reversible, opt-in flow.

## Working conventions for agents

- Keep diffs minimal; do not rewrite files you are not changing.
- Follow Conventional Commits (`feat(...)`, `fix(...)`, `docs(...)`, ...) and keep PRs small, against `main`.
- Add or update unit tests next to the code you change.
- Do not commit generated artifacts, local notes, or personal paths.
- When unsure about scope, open an issue first.
