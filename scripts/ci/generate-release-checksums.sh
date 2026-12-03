#!/usr/bin/env bash
set -e

sha256sum -- * > SHA256SUMS.txt
cat SHA256SUMS.txt
