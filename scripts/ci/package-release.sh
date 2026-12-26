#!/usr/bin/env bash
set -euo pipefail
HOST=$(rustc -vV | sed -n 's|host: ||p' | tr -d '\r')
TARGET="${1:-$HOST}"
PACKAGE_ID=$(cargo pkgid --locked -p open-360-link-cli)
VERSION=${PACKAGE_ID##*[@#]}
REQUESTED=${2:-$VERSION}
if [[ "${REQUESTED#v}" != "$VERSION" ]]; then
  echo "Requested v${REQUESTED#v}, but Cargo.lock contains v$VERSION. Update and commit the workspace version and lockfile before packaging." >&2
  exit 1
fi

rustup target add "$TARGET"
cargo build --locked --release --workspace --target "$TARGET"

python=python3
if [[ "$OSTYPE" == msys* ]]; then python=python; fi
target_dir=$(cargo metadata --locked --format-version 1 --no-deps | "$python" -c 'import json, pathlib, sys; sys.stdout.write(pathlib.Path(json.load(sys.stdin)["target_directory"]).as_posix())')
bin_dir="$target_dir/$TARGET/release"

case "$TARGET" in
  x86_64-unknown-linux-gnu)   ASSET_SUFFIX="linux-x86_64"; EXT="tar.gz" ;;
  aarch64-unknown-linux-gnu)  ASSET_SUFFIX="linux-arm64";  EXT="tar.gz" ;;
  aarch64-apple-darwin)       ASSET_SUFFIX="macos-arm64";  EXT="tar.gz" ;;
  x86_64-apple-darwin)        ASSET_SUFFIX="macos-x86_64"; EXT="tar.gz" ;;
  x86_64-pc-windows-msvc|x86_64-pc-windows-gnu) ASSET_SUFFIX="windows-x86_64"; EXT="zip" ;;
  *)                          ASSET_SUFFIX="$TARGET";      EXT="tar.gz" ;;
esac

STAGE_NAME="open-360-link-v${VERSION}-${ASSET_SUFFIX}"
stage=$(mktemp -d)
trap 'rm -rf "$stage"' EXIT
STAGE_DIR="$stage/$STAGE_NAME"
archive="dist/$STAGE_NAME.$EXT"
mkdir -p "$STAGE_DIR" "$stage/check" dist
exe=""
if [[ "$EXT" == zip ]]; then exe=.exe; fi
for tool in gui ctl server; do
  cp "$bin_dir/open-360-link-$tool$exe" "$STAGE_DIR/"
done
if [[ "$ASSET_SUFFIX" != macos-* ]]; then
  printf 'standalone\n' > "$STAGE_DIR/install-source"
fi
cp README.md "$STAGE_DIR/"
mkdir -p "$STAGE_DIR/docs/images"
cp docs/images/open-360-link.webp "$STAGE_DIR/docs/images/"
cp docs/{development,recording,shortcuts,vendor-controls,vendor-shortcuts,PROTOCOL}.md "$STAGE_DIR/docs/"

if [[ "$EXT" == zip ]]; then
  cp assets/fonts/Inter-LICENSE.txt "$STAGE_DIR/"
  "$python" scripts/ci/portable-package.py write "$STAGE_DIR" "$VERSION" "$ASSET_SUFFIX.$EXT"
  "$python" scripts/ci/zip-release.py "$STAGE_DIR" "$archive"
  "$python" -m zipfile -e "$archive" "$stage/check"
  cmp assets/fonts/Inter-LICENSE.txt "$stage/check/$STAGE_NAME/Inter-LICENSE.txt"
else
  mkdir -p "$STAGE_DIR/assets/fonts"
  cp assets/fonts/Inter-LICENSE.txt "$STAGE_DIR/assets/fonts/"
  if [[ "$ASSET_SUFFIX" == macos-* ]]; then
    cp assets/orbit-lens.icns "$STAGE_DIR/assets/"
  else
    cp assets/open-360-link.{desktop,svg} "$STAGE_DIR/assets/"
    "$python" scripts/ci/portable-package.py write "$STAGE_DIR" "$VERSION" "$ASSET_SUFFIX.$EXT"
  fi
  COPYFILE_DISABLE=1 tar -czf "$archive" -C "$stage" "$STAGE_NAME"
  tar -xzf "$archive" -C "$stage/check"
fi
unpacked="$stage/check/$STAGE_NAME"
if [[ "$ASSET_SUFFIX" != macos-* ]]; then
  cmp "$STAGE_DIR/install-source" "$unpacked/install-source"
  "$python" scripts/ci/portable-package.py check "$unpacked" "$VERSION" "$ASSET_SUFFIX.$EXT"
fi
cmp docs/images/open-360-link.webp "$unpacked/docs/images/open-360-link.webp"
for guide in development recording shortcuts vendor-controls vendor-shortcuts PROTOCOL; do
  cmp "docs/$guide.md" "$unpacked/docs/$guide.md"
done
for tool in gui ctl server; do
  cmp "$bin_dir/open-360-link-$tool$exe" "$unpacked/open-360-link-$tool$exe"
  if [[ "$ASSET_SUFFIX" == macos-* ]]; then
    lipo "$unpacked/open-360-link-$tool" -verify_arch "${ASSET_SUFFIX#macos-}"
  fi
done
if [[ "$TARGET" == "$HOST" ]]; then
  if [[ "$ASSET_SUFFIX" == linux-* || "$ASSET_SUFFIX" == windows-* ]]; then
    "$unpacked/open-360-link-gui$exe" --verify-portable-update "v$VERSION"
  fi
  for tool in ctl server; do
    version=$("$unpacked/open-360-link-$tool$exe" --version)
    if [[ "${version%$'\r'}" != "open-360-link-$tool $VERSION" ]]; then
      echo "Unexpected packaged version: $version" >&2
      exit 1
    fi
  done
  "$unpacked/open-360-link-ctl$exe" --mock link --json ptz get | "$python" -c 'import json, sys; sys.exit(0 if json.load(sys.stdin)["zoom"] == 100 else 1)'
fi
echo "Verified $archive"

if [[ "$TARGET" == *-apple-darwin ]]; then
  args=(--target "$TARGET" --output "dist/${STAGE_NAME}.dmg" --prebuilt "$unpacked/open-360-link-gui" "$VERSION")
  if [[ "${OPEN360_SPARKLE_ENABLED:-}" == true ]]; then
    archive_path=${OPEN360_SPARKLE_ARCHIVE:-}
    if [[ -z "$archive_path" ]]; then
      # sparkle_update.py checks the pinned digest before extracting anything.
      archive_path="$stage/Sparkle-2.11.1.tar.xz"
      curl -q --proto '=https' --fail --location --retry 2 --max-time 120 \
        -o "$archive_path" https://github.com/sparkle-project/Sparkle/releases/download/2.11.1/Sparkle-2.11.1.tar.xz
    fi
    args+=(--sparkle-archive "$archive_path" --sparkle-production)
  fi
  "$python" -B scripts/ci/build-macos-app.py "${args[@]}"
fi
