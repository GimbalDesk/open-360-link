#!/usr/bin/env bash
set -e

VER="${RAW_VER#v}"
if ! [[ "$VER" =~ ^0\.[0-9]+\.[0-9]+$ ]]; then
  echo "Error: Version must be 0.x.y (got '$RAW_VER')." >&2
  exit 1
fi
echo "version=${VER}" >> "$GITHUB_OUTPUT"
echo "tag=v${VER}" >> "$GITHUB_OUTPUT"
