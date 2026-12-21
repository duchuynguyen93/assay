#!/bin/bash
# Run the app under an already running X display (use xvfb-run), wait, and save a screenshot of the
# whole screen. Usage: xvfb-run -a -s "-screen 0 1440x900x24" scripts/ci/screenshot-linux.sh OUT.png APP [ARGS...]
# GPUI draws through Vulkan; on a CI box that is Mesa lavapipe (package mesa-vulkan-drivers).
set -uo pipefail
out=$1
shift
unset WAYLAND_DISPLAY
if command -v openbox >/dev/null; then
  openbox &
  sleep 1
fi
"$@" &
pid=$!
sleep 12
if kill -0 "$pid" 2>/dev/null; then
  import -window root "$out"
  status=$?
  # A window that never drew leaves only a few flat colours.
  colours=$(identify -format '%k' "$out")
  echo "$out: $colours colours"
  if [ "$colours" -lt 1000 ]; then
    echo "the window did not draw" >&2
    status=1
  fi
else
  echo "app exited early" >&2
  status=1
fi
kill "$pid" 2>/dev/null
wait "$pid" 2>/dev/null
exit "$status"
