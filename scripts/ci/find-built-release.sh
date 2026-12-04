#!/usr/bin/env bash
set -euo pipefail

repo=GimbalDesk/open-360-link
run_id=
artifact_id=
if [[ "$GITHUB_REPOSITORY" == "$repo" && "$SOURCE_SHA" =~ ^[a-f0-9]{40}$ ]]; then
  run_id=$(gh run list --repo "$repo" --workflow test.yaml --branch master --event push \
    --status success --commit "$SOURCE_SHA" --limit 1 --json databaseId,headSha \
    --jq ".[] | select(.headSha == \"$SOURCE_SHA\") | .databaseId") || run_id=
  if [[ "$run_id" =~ ^[1-9][0-9]*$ ]]; then
    name="verified-release-v1-$SOURCE_SHA"
    artifact_id=$(gh api --method GET "repos/$repo/actions/runs/$run_id/artifacts" -f "name=$name" \
      --jq ".artifacts[] | select(.name == \"$name\" and .expired == false) | .id") || artifact_id=
  fi
fi

if [[ "$artifact_id" =~ ^[1-9][0-9]*$ ]]; then
  echo "Reusing verified artifact $artifact_id from run $run_id."
else
  echo 'No reusable release bundle found. Building the packages.'
  run_id=
  artifact_id=
fi
printf 'run_id=%s\nartifact_id=%s\n' "$run_id" "$artifact_id" >> "$GITHUB_OUTPUT"
