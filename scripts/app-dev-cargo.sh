#!/bin/sh
# Tauri dev runner. Rebuild the companion CLI before each desktop rebuild.
set -eu

cargo=${TEAROOM_DEV_CARGO:-cargo}
case "${1:-}" in
    build|run)
        root=$(CDPATH='' cd -- "$(dirname -- "$0")/.." && pwd)
        "$cargo" build --locked --manifest-path "$root/Cargo.toml" --bin tearoom
        ;;
esac
exec "$cargo" "$@"
