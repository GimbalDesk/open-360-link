#!/usr/bin/env bash
set -euo pipefail
VER="${1:?Usage: mise run trigger-release 0.x.y}"
ORIGIN=$(git remote get-url origin)
case "$ORIGIN" in
  https://github.com/*|ssh://git@github.com/*) REPO=${ORIGIN#*github.com/} ;;
  git@github.com:*) REPO=${ORIGIN#git@github.com:} ;;
  *) echo "Expected origin to point to a GitHub repository." >&2; exit 1 ;;
esac
REPO=${REPO%.git}
gh workflow run release.yaml --repo "$REPO" --ref master -f version="${VER#v}"
echo "Triggered $REPO release workflow on master for v${VER#v}"
