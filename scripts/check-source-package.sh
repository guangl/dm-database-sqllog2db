#!/usr/bin/env bash
# Verify the files selected by Cargo without replacing the Git driver with
# the unrelated package of the same name on crates.io.
set -euo pipefail
cd "$(dirname "$0")/.."
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
cargo package --locked --list > "$tmp/files"
while IFS= read -r file; do
  case "$file" in
    .cargo_vcs_info.json|Cargo.toml.orig) continue ;;
  esac
  mkdir -p "$tmp/source/$(dirname "$file")"
  cp -- "$file" "$tmp/source/$file"
done < "$tmp/files"
CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$PWD/target}" cargo build --locked --manifest-path "$tmp/source/Cargo.toml"
