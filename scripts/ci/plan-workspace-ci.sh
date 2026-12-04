#!/usr/bin/env bash
set -euo pipefail

version=$(python3 -c 'import tomllib; print(tomllib.load(open("Cargo.toml", "rb"))["workspace"]["package"]["version"])')
full=true
if [[ "$GITHUB_EVENT_NAME" == pull_request ]]; then
  # The CI checkout is the synthetic merge commit. Its base parent is the
  # state before this PR, even if the feature branch has fallen behind master.
  if git diff --quiet "${BASE_SHA:?}" HEAD -- .github .python-version scripts/ci Cargo.toml Cargo.lock 'crates/*/Cargo.toml'; then
    full=false
  elif [[ $? != 1 ]]; then
    exit 1
  fi
fi
printf 'version=%s\nfull=%s\n' "$version" "$full" >> "$GITHUB_OUTPUT"
