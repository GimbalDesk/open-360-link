#!/usr/bin/env bash
set -euo pipefail

# Fetch with no target filter so the archive also covers dependencies of host
# build scripts and proc macros when the consumer is Windows or macOS.
export CARGO_HOME="${RUNNER_TEMP:?}/cargo-source-preparation"
export CARGO_REGISTRIES_CRATES_IO_PROTOCOL=sparse
cargo +stable fetch --locked

# The sparse index and the original .crate archives are portable. Cargo unpacks
# only the sources it needs on each builder and verifies their locked checksums.
COPYFILE_DISABLE=1 tar -C "$CARGO_HOME" -cf - registry/index registry/cache | gzip -1 > "$RUNNER_TEMP/cargo-sources.tar.gz"
