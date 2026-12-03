#!/usr/bin/env bash
set -euo pipefail

case "$GITHUB_EVENT_NAME" in
  pull_request)
    package=$(cargo pkgid --locked -p open-360-link-cli)
    RAW_VER=${package##*[@#]}
    ;;
  push|release)
    if [[ "$GITHUB_REF" != refs/tags/v* ]]; then
      echo "Choose a version tag such as v1.0.0 (got '$GITHUB_REF')." >&2
      exit 1
    fi
    RAW_VER=${GITHUB_REF#refs/tags/}
    ;;
  workflow_dispatch)
    if [[ "$GITHUB_REF" != refs/heads/master && "$GITHUB_REF" != "refs/tags/v${RAW_VER#v}" ]]; then
      echo "Select master or the tag matching the requested release version." >&2
      exit 1
    fi
    ;;
  *) echo "Unsupported release event: $GITHUB_EVENT_NAME" >&2; exit 1 ;;
esac

VER="${RAW_VER#v}"
number='(0|[1-9][0-9]*)'
if ! [[ "$VER" =~ ^$number\.$number\.$number$ ]]; then
  echo "Expected a stable version such as 1.0.0 (got '$RAW_VER')." >&2
  exit 1
fi
echo "version=${VER}" >> "$GITHUB_OUTPUT"
echo "tag=v${VER}" >> "$GITHUB_OUTPUT"
