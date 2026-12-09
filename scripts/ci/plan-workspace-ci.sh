#!/usr/bin/env bash
set -euo pipefail

version=$(python3 -c 'import tomllib; print(tomllib.load(open("Cargo.toml", "rb"))["workspace"]["package"]["version"])')
full=true
if [[ "$GITHUB_EVENT_NAME" == pull_request ]]; then
  # The depth-two checkout includes the PR merge commit's first parent,
  # which reflects the base used for the merge even if the event SHA is stale.
  if git diff --quiet HEAD^1 HEAD -- .github .python-version scripts/ci Cargo.toml Cargo.lock 'crates/*/Cargo.toml'; then
    full=false
  elif [[ $? != 1 ]]; then
    exit 1
  fi
fi
printf 'version=%s\nfull=%s\n' "$version" "$full" >> "$GITHUB_OUTPUT"
