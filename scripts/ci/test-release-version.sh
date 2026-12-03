#!/usr/bin/env bash
set -euo pipefail

output=$(mktemp)
trap 'rm -f "$output"' EXIT
export GITHUB_OUTPUT="$output" GITHUB_EVENT_NAME=workflow_dispatch
for version in 0.1.0 1.0.0 v1.0.0 12.30.405; do
  : > "$output"
  RAW_VER="$version" bash scripts/ci/validate-release-trigger.sh
  expected=${version#v}
  diff -u <(printf 'version=%s\ntag=v%s\n' "$expected" "$expected") "$output"
done
for version in '' 1.0 01.0.0 1.00.0 1.0.01 1.0.0-rc.1 1.0.0+build; do
  if RAW_VER="$version" bash scripts/ci/validate-release-trigger.sh 2>/dev/null; then
    echo "Unexpectedly accepted '$version'" >&2
    exit 1
  fi
done
