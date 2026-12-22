#!/bin/sh
# POSIX uninstaller wrapper delegating to scripts/install.sh --uninstall
set -eu
SCRIPT_DIR=$(CDPATH='' cd -- "$(dirname -- "$0")" && pwd)
exec sh "$SCRIPT_DIR/install.sh" --uninstall "$@"
