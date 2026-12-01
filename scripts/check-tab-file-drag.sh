#!/bin/bash
# Real drag: briefly borrows the pointer, never opens Finder or touches a user's documents.
set -euo pipefail
if [[ $# -lt 1 || $# -gt 3 || ! -x "$1" ]]; then
  echo "Uso: $0 <bundle.app/Contents/MacOS/amspace> [--secondary] [--reject|--cancel]" >&2
  exit 2
fi
binary="$1"; shift
for option in "$@"; do
  case "$option" in --secondary|--reject|--cancel) ;; *) echo "Opción desconocida: $option" >&2; exit 2;; esac
done
root="$(cd "$(dirname "$0")/.." && pwd)"
stage="$(mktemp -d "${TMPDIR:-/tmp}/amspace-file-drag.XXXXXX")"
trap 'rm -rf "$stage"' EXIT
printf '%s\n' 'AMSpace: archivo desechable de diagnóstico' > "$stage/payload.txt"
xcrun clang -fobjc-arc -Wall -Werror -framework AppKit "$root/scripts/file-drag-fixture.m" -o "$stage/fixture"
AMSPACE_FILE_DRAG_FIXTURE="$stage/fixture" "$binary" --check-tab-file-drag "$@"
