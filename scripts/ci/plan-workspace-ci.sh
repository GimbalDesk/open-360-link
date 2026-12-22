#!/usr/bin/env bash
set -euo pipefail

# An explicit retry is scoped to the previous master build and an unchanged app.
# Any missing evidence (including an API error) keeps native ARM tests enabled.
retry_on_intel() {
  [[ "$GITHUB_EVENT_NAME" == push && "$GITHUB_REF" == refs/heads/master && "$GITHUB_RUN_ATTEMPT" == 1 ]] || return 1
  local job
  job=$(git log -1 --format='%(trailers:key=Intel-Fallback-For,valueonly)') || return 1
  [[ "$job" =~ ^[1-9][0-9]*$ && "$PREVIOUS_SHA" == "$(git rev-parse HEAD^1)" ]] || return 1
  git diff --quiet HEAD^1 HEAD -- . ':!AGENTS.md' ':!.github/workflows/test.yaml' ':!.github/workflows/build.yaml' \
    ':!scripts/ci/plan-workspace-ci.sh' ':!scripts/ci/test-workspace-plan.sh' || return 1

  gh api "repos/$GITHUB_REPOSITORY/actions/jobs/$job" | jq -e --arg sha "$PREVIOUS_SHA" '
    .workflow_name == "Camera-free workspace tests" and .head_sha == $sha and
    .head_branch == "master" and .conclusion == "cancelled" and
    (.labels == ["macos-26"] or .labels == ["macos-15"]) and
    .runner_id == 0 and .steps == []' >/dev/null || return 1
  gh api "repos/$GITHUB_REPOSITORY/check-runs/$job/annotations" | jq -e '
    any(.[]; .annotation_level == "failure" and
      (.message | startswith("The job was not acquired by Runner of type hosted")))' >/dev/null
}

version=$(python3 -c 'import tomllib; print(tomllib.load(open("Cargo.toml", "rb"))["workspace"]["package"]["version"])')
full=true
intel_fallback=false
if [[ "$GITHUB_EVENT_NAME" == pull_request ]]; then
  # The depth-two checkout includes the PR merge commit's first parent,
  # which reflects the base used for the merge even if the event SHA is stale.
  if git diff --quiet HEAD^1 HEAD -- .github .python-version scripts/ci Cargo.toml Cargo.lock 'crates/*/Cargo.toml'; then
    full=false
  elif [[ $? != 1 ]]; then
    exit 1
  fi
elif retry_on_intel; then
  intel_fallback=true
  echo '::warning::No Apple Silicon runner was assigned. Cross-compiling ARM tests on Intel for this retry. Run the tests on an ARM Mac separately.'
fi
printf 'version=%s\nfull=%s\nintel_fallback=%s\n' "$version" "$full" "$intel_fallback" >> "$GITHUB_OUTPUT"
