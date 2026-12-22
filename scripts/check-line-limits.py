#!/usr/bin/env python3
"""Fail CI if any non-allowlisted Rust source file exceeds MAX_LINES."""

from pathlib import Path
import sys

MAX_LINES = 800
ALLOWLIST_PATH = Path(".github/line-limit-allowlist.txt")
ROOT = Path("crates")


def load_allowlist() -> set[str]:
    if not ALLOWLIST_PATH.exists():
        return set()
    entries: set[str] = set()
    for raw in ALLOWLIST_PATH.read_text(encoding="utf-8").splitlines():
        line = raw.strip()
        if line and not line.startswith("#"):
            entries.add(line)
    return entries


def main() -> int:
    allowlist = load_allowlist()
    violations: list[tuple[int, str]] = []
    seen_allowlisted: set[str] = set()

    for path in sorted(ROOT.rglob("*.rs")):
        rel = path.as_posix()
        lines = len(path.read_text(encoding="utf-8").splitlines())
        if rel in allowlist:
            seen_allowlisted.add(rel)
            if lines <= MAX_LINES:
                print(f"[info] {rel} ({lines} lines) is now <= {MAX_LINES}; you can remove it from {ALLOWLIST_PATH}")
            continue
        if lines > MAX_LINES:
            violations.append((lines, rel))

    missing = sorted(allowlist - seen_allowlisted)
    for rel in missing:
        print(f"[info] {rel} no longer exists; remove it from {ALLOWLIST_PATH}")

    if violations:
        print(f"ERROR: Rust files exceeding {MAX_LINES} lines (not in {ALLOWLIST_PATH}):", file=sys.stderr)
        for lines, rel in sorted(violations, reverse=True):
            print(f"  {lines:5d}  {rel}", file=sys.stderr)
        return 1

    print(f"OK: all non-allowlisted .rs files are <= {MAX_LINES} lines ({len(seen_allowlisted)} legacy exceptions tracked).")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
