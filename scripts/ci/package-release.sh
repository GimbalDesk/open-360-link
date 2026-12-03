#!/usr/bin/env bash
set -euo pipefail
TARGET="${1:-$(rustc -vV | sed -n 's|host: ||p')}"
PACKAGE_ID=$(cargo pkgid --locked -p open-360-link-cli)
VERSION=${PACKAGE_ID##*[@#]}
REQUESTED=${2:-$VERSION}
if [[ "${REQUESTED#v}" != "$VERSION" ]]; then
  echo "Requested v${REQUESTED#v}, but Cargo.lock contains v$VERSION. Update and commit the workspace version and lockfile before packaging." >&2
  exit 1
fi

rustup target add "$TARGET"
cargo build --locked --release --workspace --target "$TARGET"

case "$TARGET" in
  x86_64-unknown-linux-gnu)   ASSET_SUFFIX="linux-x86_64"; EXT="tar.gz" ;;
  aarch64-unknown-linux-gnu)  ASSET_SUFFIX="linux-arm64";  EXT="tar.gz" ;;
  aarch64-apple-darwin)       ASSET_SUFFIX="macos-arm64";  EXT="tar.gz" ;;
  x86_64-apple-darwin)        ASSET_SUFFIX="macos-x86_64"; EXT="tar.gz" ;;
  x86_64-pc-windows-msvc|x86_64-pc-windows-gnu) ASSET_SUFFIX="windows-x86_64"; EXT="zip" ;;
  *)                          ASSET_SUFFIX="$TARGET";      EXT="tar.gz" ;;
esac

STAGE_NAME="open-360-link-v${VERSION}-${ASSET_SUFFIX}"
STAGE_DIR="dist/${STAGE_NAME}"
rm -rf "$STAGE_DIR"
mkdir -p "$STAGE_DIR"

if [ "$EXT" = "zip" ]; then
  cp "target/${TARGET}/release/open-360-link-gui.exe" "$STAGE_DIR/"
  cp "target/${TARGET}/release/open-360-link-ctl.exe" "$STAGE_DIR/"
  cp "target/${TARGET}/release/open-360-link-server.exe" "$STAGE_DIR/"
  cp README.md "$STAGE_DIR/"
  python3 scripts/ci/zip-release.py "$STAGE_DIR" "dist/${STAGE_NAME}.zip"
  echo "Packaged dist/${STAGE_NAME}.zip"
else
  cp "target/${TARGET}/release/open-360-link-gui" "$STAGE_DIR/"
  cp "target/${TARGET}/release/open-360-link-ctl" "$STAGE_DIR/"
  cp "target/${TARGET}/release/open-360-link-server" "$STAGE_DIR/"
  cp README.md "$STAGE_DIR/"
  cp -r assets "$STAGE_DIR/"
  tar -C dist -czf "dist/${STAGE_NAME}.tar.gz" "$STAGE_NAME"
  echo "Packaged dist/${STAGE_NAME}.tar.gz"
fi
rm -rf "$STAGE_DIR"

if [[ "$TARGET" == *-apple-darwin ]]; then
  python3 scripts/ci/build-macos-app.py --target "$TARGET" --output "dist/${STAGE_NAME}.dmg"
fi
