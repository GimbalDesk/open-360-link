#!/usr/bin/env bash
set -euo pipefail

scripts=$(cd "$(dirname "$0")" && pwd)
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
# A manual retry on a newer master must stage the original tagged commit.
export GIT_CONFIG_GLOBAL=/dev/null GIT_CONFIG_NOSYSTEM=1
git init -q -b master "$tmp/repo"
cd "$tmp/repo"
git config user.name "Release test"
git config user.email "ci@example.invalid"
git remote add origin .
git commit -qm release --allow-empty
original=$(git rev-parse HEAD)
git tag -a v1.0.0 -m release
git commit -qm next --allow-empty
git update-ref refs/remotes/origin/master HEAD

export GITHUB_EVENT_NAME=workflow_dispatch GITHUB_REF=refs/heads/master GITHUB_OUTPUT="$tmp/trigger"
RAW_VER=1.0.0 bash "$scripts/validate-release-trigger.sh"
TAG=$(sed -n 's/^tag=//p' "$GITHUB_OUTPUT")
export TAG GITHUB_OUTPUT="$tmp/source"
bash "$scripts/resolve-release-source.sh"
diff -u <(printf 'source_sha=%s\ncreate_tag=false\n' "$original") "$GITHUB_OUTPUT"
SOURCE_SHA="$original" bash "$scripts/ensure-release-tag.sh"
if SOURCE_SHA=$(git rev-parse HEAD) bash "$scripts/ensure-release-tag.sh" 2>/dev/null; then
  echo "Accepted a tag pointing to a different commit" >&2
  exit 1
fi
