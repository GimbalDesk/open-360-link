#!/usr/bin/env bash
set -euo pipefail

prefix="open-360-link-v${1:?expected a release version}"
assets=(
  "$prefix-linux-arm64.tar.gz"
  "$prefix-linux-x86_64.tar.gz"
  "$prefix-macos-arm64.dmg"
  "$prefix-macos-arm64.tar.gz"
  "$prefix-macos-x86_64.dmg"
  "$prefix-macos-x86_64.tar.gz"
  "$prefix-windows-x86_64.zip"
)
if [[ "${2:-}" == --list ]]; then
  printf '%s\n' "${assets[@]}"
  exit 0
fi
for file in "${assets[@]}"; do
  if [[ ! -f "$file" || ! -s "$file" ]]; then
    echo "Missing or empty release asset: $file" >&2
    exit 1
  fi
done
if ! diff -u <(printf '%s\n' "${assets[@]}" | LC_ALL=C sort) <(find . -mindepth 1 -maxdepth 1 ! -name SHA256SUMS.txt -print | sed 's|^./||' | LC_ALL=C sort); then
  echo 'Unexpected files in the release downloads.' >&2
  exit 1
fi
if [[ "${2:-}" == --verify ]]; then
  diff -u SHA256SUMS.txt <(sha256sum -- "${assets[@]}")
else
  sha256sum -- "${assets[@]}" > SHA256SUMS.txt
  sha256sum -c SHA256SUMS.txt
fi
