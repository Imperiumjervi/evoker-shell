# Contributing to Evoker Shell

Thank you for your interest in contributing to Evoker Shell. This project prioritizes low resource usage, clean architecture, and stability on Wayland / Niri.

See also [`docs/README.md`](docs/README.md) (architecture and development guides) and [`AGENTS.md`](AGENTS.md) (rules for AI-assisted contributions).

## Development Setup

### Runtime and Build Dependencies
- Rust toolchain (Edition 2024 via `rustup`)
- `pkg-config`
- `pam` (`libpam0g-dev` on Debian/Ubuntu, `pam` on Arch)
- `libpulse` (`libpulse-dev` on Debian/Ubuntu, `libpulse` on Arch)
- `libxkbcommon` (`libxkbcommon-dev` on Debian/Ubuntu, `libxkbcommon` on Arch)
- `shellcheck` (for POSIX script validation)

### Build and Test Locally
```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo clippy --workspace --no-default-features -- -D warnings
cargo test --workspace
python3 scripts/check-line-limits.py
shellcheck scripts/install.sh scripts/install-sddm.sh
```

## Architecture and Code Standards

- **Workspace separation:** Keep pure logic (config, IPC wire types, palette math, parsers, state) in `evoker-core` and Wayland/system integration in `evoker`.
- **File size limit (800 lines):** Target <= 600 lines of production code per file and keep new `.rs` files at or below 800 total lines (including unit tests). Legacy files above 800 lines are tracked in `.github/line-limit-allowlist.txt` and must be removed from that list as they are refactored.
- **No mixed refactors:** Keep pure structural refactors in separate commits/PRs from behavioral changes or new features.
- **Unsafe code:** Avoid `unsafe` unless strictly necessary for FFI or OS bindings (such as PAM or `libc::malloc_trim`). Every `unsafe` block must include a concise `// SAFETY:` comment explaining the invariants upheld.
- **Shell scripts:** Keep installer scripts POSIX-compliant (`#!/usr/bin/env sh`, `set -eu`) and `shellcheck`-clean.

## Dependency Policy

Evoker Shell targets modest hardware (for example Intel N100 with 8 GB RAM) and fast builds. Before adding a new crate to `Cargo.toml`:

1. Verify that the standard library or an existing workspace crate cannot cover the need cleanly.
2. Disable unnecessary default features (`default-features = false`) and opt in only to what is used.
3. Explain the binary size, compile time, and memory impact in the PR description.
4. Ensure the crate passes `cargo audit` with no unaddressed advisories and uses a license compatible with `GPL-3.0-only`.
5. Heavy runtimes (Electron, WebView, QML for the core daemon) are out of scope.

## Commit and Pull Request Guidelines

- Follow Conventional Commits (`feat(...)`, `fix(...)`, `refactor(...)`, `docs(...)`, `chore(...)`).
- Branch model: `main` tracks stable releases and tags; `pre` is the staging/testing branch with active CI. Open small, focused PRs against `pre` (or `main` for hotfixes).
- Include unit tests for bug fixes and new core behavior.
- For UI, Wayland, or SDDM theme changes, describe how you tested them on a live session.
- All CI checks (`fmt`, `clippy`, `test`, line-limit gate, `shellcheck`, and security audit) must pass before merge.
