#!/usr/bin/env bash
set -euo pipefail

cargo_home="${RUNNER_TEMP:?}/cargo-home"
mkdir -p "$cargo_home"
# Read from stdin so GNU tar does not treat a Windows drive letter as a host.
tar -C "$cargo_home" -xzf - < "$RUNNER_TEMP/cargo-source-download/cargo-sources.tar.gz"
printf 'CARGO_HOME=%s\nCARGO_NET_OFFLINE=true\n' "$cargo_home" >> "${GITHUB_ENV:?}"
