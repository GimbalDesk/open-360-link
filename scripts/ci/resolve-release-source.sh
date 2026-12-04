#!/usr/bin/env bash
set -euo pipefail

# The validation checkout fetches all tags and origin/master. A dispatch on
# master can use today's packaging workflow for an earlier, already tagged app.
head_sha=$(git rev-parse 'HEAD^{commit}')
source_sha=$head_sha
create_tag=false
ref="refs/tags/${TAG:?}"
if git show-ref --verify --quiet "$ref"; then
  source_sha=$(git rev-parse "${ref}^{commit}")
  if [[ "$GITHUB_REF" == "$ref" && "$source_sha" != "$head_sha" ]]; then
    echo "Tag $TAG no longer points to the commit that started this run." >&2
    exit 1
  fi
elif [[ "$GITHUB_EVENT_NAME" == workflow_dispatch && "$GITHUB_REF" == refs/heads/master ]]; then
  create_tag=true
else
  echo "Expected existing release tag $TAG." >&2
  exit 1
fi
if ! git merge-base --is-ancestor "$source_sha" refs/remotes/origin/master; then
  echo "Release source $source_sha must be on master." >&2
  exit 1
fi

printf 'source_sha=%s\ncreate_tag=%s\n' "$source_sha" "$create_tag" >> "$GITHUB_OUTPUT"
