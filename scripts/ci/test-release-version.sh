#!/usr/bin/env bash
set -euo pipefail

output=$(mktemp)
trap 'rm -f "$output"' EXIT
export GITHUB_OUTPUT="$output" GITHUB_EVENT_NAME=workflow_dispatch GITHUB_REF=refs/heads/master
for version in 0.1.0 1.0.0 v1.0.0 12.30.405; do
  : > "$output"
  RAW_VER="$version" bash scripts/ci/validate-release-trigger.sh
  expected=${version#v}
  diff -u <(printf 'version=%s\ntag=v%s\n' "$expected" "$expected") "$output"
done
: > "$output"
GITHUB_REF=refs/tags/v1.0.0 RAW_VER=1.0.0 bash scripts/ci/validate-release-trigger.sh
diff -u <(printf 'version=1.0.0\ntag=v1.0.0\n') "$output"
for ref in refs/tags/v2.0.0 refs/heads/another-branch; do
  if GITHUB_REF="$ref" RAW_VER=1.0.0 bash scripts/ci/validate-release-trigger.sh 2>/dev/null; then
    echo "Unexpectedly accepted '$ref' for a 1.0.0 dispatch" >&2
    exit 1
  fi
done
: > "$output"
GITHUB_EVENT_NAME=push GITHUB_REF=refs/tags/v1.0.0 RAW_VER=9.9.9 bash scripts/ci/validate-release-trigger.sh
diff -u <(printf 'version=1.0.0\ntag=v1.0.0\n') "$output"
for ref in refs/heads/master refs/tags/1.0.0 refs/tags/v1.0.0-rc.1; do
  if GITHUB_EVENT_NAME=push GITHUB_REF="$ref" bash scripts/ci/validate-release-trigger.sh 2>/dev/null; then
    echo "Unexpectedly accepted '$ref' on push" >&2
    exit 1
  fi
done
if GITHUB_EVENT_NAME=release GITHUB_REF=refs/tags/v1.0.0 bash scripts/ci/validate-release-trigger.sh 2>/dev/null; then
  echo "Publishing a draft must not trigger another build" >&2
  exit 1
fi
for version in '' 1.0 01.0.0 1.00.0 1.0.01 1.0.0-rc.1 1.0.0+build; do
  if RAW_VER="$version" bash scripts/ci/validate-release-trigger.sh 2>/dev/null; then
    echo "Unexpectedly accepted '$version'" >&2
    exit 1
  fi
done
