#!/usr/bin/env bash
set -euo pipefail

ref="refs/tags/${TAG:?}"
if [[ "${CREATE_TAG:-false}" == true ]]; then
  if [[ "$GITHUB_EVENT_NAME" != workflow_dispatch || "$GITHUB_REF" != refs/heads/master ]]; then
    echo "Only a manual release from master can create a tag." >&2
    exit 1
  fi
  if git ls-remote --exit-code --refs origin "$ref" >/dev/null; then
    : # Keep an existing annotated or lightweight tag.
  elif [[ $? == 2 ]]; then
    git push origin "${SOURCE_SHA:?}:$ref"
  else
    exit 1
  fi
fi

git fetch --no-tags origin "$ref"
if [[ "$(git rev-parse 'FETCH_HEAD^{commit}')" != "${SOURCE_SHA:?}" ]]; then
  echo "Release tag $TAG does not point to the tested commit." >&2
  exit 1
fi
