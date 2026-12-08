#!/usr/bin/env bash
set -euo pipefail

cd "$(dirname "$0")/../.."

target=wasm32-unknown-unknown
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

# Preserve target_features for wasm-bindgen; its output still strips debug symbols.
cargo build --locked --release --config 'profile.release.strip="none"' --target "$target" -p open-360-link-gui --bin open-360-link-gui
target_dir=$(cargo metadata --locked --format-version 1 --no-deps | python3 -c 'import json, sys; print(json.load(sys.stdin)["target_directory"])')

site=dist/pages
mkdir -p "$site/demo"
cp web/{index.html,site.css,site.js,demo-scene.jpg,demo-scene-night.jpg} assets/orbit-lens.svg "$site/"
touch "$site/.nojekyll"
"$bindgen" --target web --out-dir "$site/demo" --out-name demo --no-typescript \
    "$target_dir/$target/release/open-360-link-gui.wasm"
