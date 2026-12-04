#!/usr/bin/env bash
set -euo pipefail

scripts=$(cd "$(dirname "$0")" && pwd)
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
export GIT_CONFIG_GLOBAL=/dev/null GIT_CONFIG_NOSYSTEM=1
git init -q --bare "$tmp/origin"
git init -q -b master "$tmp/work"
cd "$tmp/work"
git config user.name "Release test"
git config user.email "release@example.invalid"
git remote add origin "$tmp/origin"
mkdir cli
printf '[package]\nname = "cli"\n' > cli/Cargo.toml

commit_version() {
  printf '[workspace]\nmembers = ["cli"]\n[workspace.package]\nversion = "%s"\n' "$1" > Cargo.toml
  printf '[[package]]\nname = "cli"\nversion = "%s"\n' "$1" > Cargo.lock
  git add .
  git commit -qm "$1"
}
expect_source() {
  : > "$GITHUB_OUTPUT"
  bash "$scripts/resolve-release-source.sh"
  diff -u <(printf 'source_sha=%s\ncreate_tag=%s\n' "$1" "$2") "$GITHUB_OUTPUT"
}
expect_failure() {
  if "$@" >/dev/null 2>&1; then
    echo "Unexpected success: $*" >&2
    exit 1
  fi
}

commit_version 1.0.0
original=$(git rev-parse HEAD)
git tag -a v1.0.0 -m v1.0.0
commit_version 1.0.1
latest=$(git rev-parse HEAD)
git push -qu origin master --tags

# Retry an annotated tag from a newer master with a different workspace version.
export GITHUB_OUTPUT="$tmp/out" GITHUB_EVENT_NAME=workflow_dispatch GITHUB_REF=refs/heads/master TAG=v1.0.0
expect_source "$original" false
SOURCE_SHA="$original" RELEASE_VERSION=1.0.0 python3 "$scripts/check-release-version.py"
expect_failure env SOURCE_SHA="$latest" RELEASE_VERSION=1.0.0 python3 "$scripts/check-release-version.py"
SOURCE_SHA="$original" CREATE_TAG=false bash "$scripts/ensure-release-tag.sh"
expect_failure env SOURCE_SHA="$latest" CREATE_TAG=true bash "$scripts/ensure-release-tag.sh"
test "$(git --git-dir="$tmp/origin" rev-parse 'refs/tags/v1.0.0^{commit}')" = "$original"

# New manual versions may create the tested tag. Retries reuse it.
export TAG=v1.0.1
expect_source "$latest" true
expect_failure env SOURCE_SHA="$latest" CREATE_TAG=false bash "$scripts/ensure-release-tag.sh"
SOURCE_SHA="$latest" CREATE_TAG=true bash "$scripts/ensure-release-tag.sh"
git fetch -q origin --tags
expect_source "$latest" false
GITHUB_EVENT_NAME=push GITHUB_REF=refs/tags/v1.0.1 expect_source "$latest" false

# An unmerged tag or one that moved since the event can never become release source.
export TAG=v1.0.0
expect_failure env GITHUB_EVENT_NAME=push GITHUB_REF=refs/tags/v1.0.0 bash "$scripts/resolve-release-source.sh"
git switch -qc feature
commit_version 2.0.0
git tag v2.0.0
export TAG=v2.0.0
expect_failure bash "$scripts/resolve-release-source.sh"
