#!/usr/bin/env bash
set -euo pipefail

backend=${1:?Specify pulseaudio or pipewire}
shift
if [[ "$backend" == pipewire ]]; then
  # WirePlumber needs a session bus, separate from the desktop or runner session.
  exec dbus-run-session -- bash "$0" pipewire-session "$@"
fi

export XDG_RUNTIME_DIR
XDG_RUNTIME_DIR=$(mktemp -d)
export PULSE_SERVER="unix:$XDG_RUNTIME_DIR/pulse/native"
pids=()
cleanup() {
  status=$?
  if (( status != 0 )); then
    cat "$XDG_RUNTIME_DIR"/*.log >&2 || true
  fi
  if (( ${#pids[@]} )); then
    kill "${pids[@]}" 2>/dev/null || true
    wait "${pids[@]}" 2>/dev/null || true
  fi
  rm -rf "$XDG_RUNTIME_DIR"
}
trap cleanup EXIT

wait_for_pipewire_metadata() {
  local pattern=$1 event
  while IFS= read -r event; do
    if [[ "$event" =~ $pattern ]]; then
      return 0
    fi
  done
  printf 'PipeWire metadata watcher ended while waiting for %s\n' "$pattern" >&2
  return 1
}

set_pipewire_default_source() (
  # Register before setting the default so we see the update even if it is immediate.
  exec {metadata_fd}< <(exec timeout 10 pw-metadata --monitor --name default 0 default.audio.source)
  metadata_pid=$!
  trap 'kill "$metadata_pid" 2>/dev/null || true; wait "$metadata_pid" 2>/dev/null || true' EXIT

  wait_for_pipewire_metadata '^Found "default" metadata ' <&"$metadata_fd"
  pactl set-default-source open360_default
  wait_for_pipewire_metadata '^update: .*"open360_default"' <&"$metadata_fd"
)

case "$backend" in
  pulseaudio)
    mkdir -p "$XDG_RUNTIME_DIR/pulse"
    pulseaudio -n --daemonize=no --use-pid-file=no --exit-idle-time=-1 \
      -L "module-native-protocol-unix socket=$XDG_RUNTIME_DIR/pulse/native" > "$XDG_RUNTIME_DIR/pulse.log" 2>&1 &
    pids+=("$!")
    ;;
  pipewire-session)
    pipewire > "$XDG_RUNTIME_DIR/pipewire.log" 2>&1 &
    pids+=("$!")
    # WirePlumber exits if it wins the startup race against the private daemon.
    for (( attempt = 0; attempt < 50; attempt++ )); do
      if pw-cli info 0 >/dev/null 2>&1; then
        break
      fi
      sleep 0.1
    done
    if (( attempt == 50 )); then
      printf 'The test PipeWire server did not start.\n' >&2
      exit 1
    fi
    wireplumber > "$XDG_RUNTIME_DIR/wireplumber.log" 2>&1 &
    pids+=("$!")
    pipewire-pulse > "$XDG_RUNTIME_DIR/pipewire-pulse.log" 2>&1 &
    pids+=("$!")
    ;;
  *) printf 'Unsupported audio backend: %s\n' "$backend" >&2; exit 1 ;;
esac

for (( attempt = 0; attempt < 50; attempt++ )); do
  if pactl info >/dev/null 2>&1; then
    break
  fi
  sleep 0.1
done
pactl info
for input in default manual; do
  if [[ "$backend" == pulseaudio ]]; then
    # A direct source avoids stalls when the sink monitor is reopened.
    pactl load-module module-null-source "source_name=open360_$input" \
      format=s16le rate=48000 channels=1 channel_map=mono max_latency_msec=20
  else
    pactl load-module module-null-sink "sink_name=open360_${input}_sink"
    pactl load-module module-remap-source "master=open360_${input}_sink.monitor" "source_name=open360_$input"
  fi
done
if [[ "$backend" == pipewire-session ]]; then
  set_pipewire_default_source
else
  pactl set-default-source open360_default
fi
cargo test --locked "$@" -p open-360-link-gui linux_microphone_captures_the_selected_pulse_input -- --ignored --nocapture
