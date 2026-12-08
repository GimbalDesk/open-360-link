#!/usr/bin/env bash
set -euo pipefail

cd "$(dirname "$0")/../.."

target=wasm32-unknown-unknown
site=${1:-dist/pages}
bindgen_version=$(awk -F '"' '$2 == "wasm-bindgen" && $1 == "name = " { getline; print $2 }' Cargo.lock)
test -n "$bindgen_version"
if [[ $(wasm-bindgen --version 2>/dev/null || true) == "wasm-bindgen $bindgen_version" ]]; then
    bindgen=wasm-bindgen
else
    tools_dir="$PWD/target/pages-tools/$bindgen_version"
    bindgen="$tools_dir/bin/wasm-bindgen"
    if [[ ! -x "$bindgen" ]]; then
        cargo install --locked --version "=$bindgen_version" --root "$tools_dir" wasm-bindgen-cli
    fi
fi

# Preserve target_features for wasm-bindgen, which strips debug sections from its output.
cargo build --locked --release --config 'profile.release.strip="none"' --target "$target" -p open-360-link-gui --bin open-360-link-gui
target_dir=$(cargo metadata --locked --format-version 1 --no-deps | python3 -c 'import json, sys; print(json.load(sys.stdin)["target_directory"])')

mkdir -p "$site/demo"
"$bindgen" --target web --out-dir "$site/demo" --out-name controller --no-typescript --remove-name-section \
    "$target_dir/$target/release/open-360-link-gui.wasm"
