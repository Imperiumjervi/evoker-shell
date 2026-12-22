#!/usr/bin/env fish
# Thin fish wrapper delegating to the canonical POSIX installer (scripts/install.sh).
set -l script_dir (dirname (status filename))
exec sh "$script_dir/install.sh" $argv
