#!/usr/bin/env bash
set -euo pipefail

if [[ "${GITHUB_EVENT_NAME:-}" == pull_request ]]; then
  package=$(cargo pkgid --locked -p open-360-link-cli)
  RAW_VER=${package##*[@#]}
fi

VER="${RAW_VER#v}"
number='(0|[1-9][0-9]*)'
if ! [[ "$VER" =~ ^$number\.$number\.$number$ ]]; then
  echo "Expected a stable version such as 1.0.0 (got '$RAW_VER')." >&2
  exit 1
fi
echo "version=${VER}" >> "$GITHUB_OUTPUT"
echo "tag=v${VER}" >> "$GITHUB_OUTPUT"
