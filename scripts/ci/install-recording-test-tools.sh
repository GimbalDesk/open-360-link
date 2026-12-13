#!/usr/bin/env bash
set -euo pipefail

case "${RUNNER_OS:?}" in
  Linux)
    sudo apt-get install -y ffmpeg pulseaudio pulseaudio-utils
    ;;
  macOS)
    if [[ $(uname -m) == arm64 ]]; then
      HOMEBREW_NO_AUTO_UPDATE=1 brew install ffmpeg
    else
      # Homebrew no longer provides Intel FFmpeg bottles. Use a versioned GPL build.
      bin=$(mktemp -d "${RUNNER_TEMP:?}/recording-tools.XXXXXX")
      base=https://github.com/eugeneware/ffmpeg-static/releases/download/b6.1.1
      while read -r tool checksum; do
        curl --fail --silent --show-error --location --retry 3 --retry-all-errors --retry-delay 10 \
          --max-time 120 "$base/$tool-darwin-x64.gz" -o "$bin/$tool.gz"
        printf '%s  %s\n' "$checksum" "$bin/$tool.gz" | shasum -a 256 -c -
        gzip -dc "$bin/$tool.gz" > "$bin/$tool"
        chmod +x "$bin/$tool"
      done <<'CHECKSUMS'
ffmpeg 929b375c1182d956c51f7ac25e0b2b0411fb01f6f407aa15c9758efeb4242106
ffprobe d4da574d6e2e197bd259b47d69cf262df9e312af24ad960444f6d806d3d4c186
CHECKSUMS
      printf '%s\n' "$bin" >> "${GITHUB_PATH:?}"
    fi
    ;;
  Windows)
    choco install ffmpeg --yes --no-progress
    ;;
  *) printf 'Unsupported test runner: %s\n' "$RUNNER_OS" >&2; exit 1 ;;
esac
