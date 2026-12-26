#!/usr/bin/env bash
set -euo pipefail
work=$(mktemp -d)
main_root=$(git worktree list --porcelain 2>/dev/null | sed -n '1s/^worktree //p' || true)
extra_bin="$PWD/.audit/usr/bin"
extra_lib="$PWD/.audit/usr/lib"
if [[ -n "$main_root" && "$main_root" != "$PWD" ]]; then
  extra_bin="$extra_bin:$main_root/.audit/usr/bin"
  extra_lib="$extra_lib:$main_root/.audit/usr/lib"
fi
export PATH="$extra_bin:$PATH"
export LD_LIBRARY_PATH="$extra_lib:${LD_LIBRARY_PATH:-}"
export XDG_DATA_HOME="$work/data" XDG_CONFIG_HOME="$work/config" XDG_SESSION_TYPE=x11 QT_QPA_PLATFORM=xcb
unset WAYLAND_DISPLAY DISPLAY
echo "Test data in $work"
ffmpeg -loglevel error -f lavfi -i testsrc2=size=1920x1080:rate=24 -t 8 -g 24 -preset ultrafast -movflags faststart "$work/clip.mp4" &
clip_pid=$!
Xvfb -displayfd 1 -screen 0 1280x820x24 -nolisten tcp >"$work/display" &
server=$!
trap 'kill "$server" 2>/dev/null || true' EXIT
for _ in $(seq 1 100); do
  [[ -s "$work/display" ]] && break
  sleep 0.05
done
read -r display <"$work/display"
export DISPLAY=":$display"
python3 tests/nightly.py "$work/clip.mp4" &
fixture=$!
"${LUMENFIN_BIN:-target/debug/lumenfin}" &
app=$!
trap 'kill "$app" "$fixture" "$server" 2>/dev/null || true' EXIT
wait "$clip_pid"
wait_until() {
  local limit=$1
  shift
  local i
  for ((i = 0; i < limit; i++)); do
    if "$@"; then
      return 0
    fi
    sleep 0.05
  done
  return 1
}
profile_path="$XDG_DATA_HOME/lumenfin/profile.json"
profile_matches() {
  [[ -f "$profile_path" ]] && python3 - "$profile_path" "$1" <<'PY'
import json, sys
with open(sys.argv[1]) as fh:
    data = json.load(fh)
raise SystemExit(0 if eval(sys.argv[2], {"__builtins__": {"any": any}}, {"data": data}) else 1)
PY
}
wait_until 200 test -f "$work/clip.ready"
wait_until 200 bash -c 'wid=$(xdotool search --name "^Lumenfin" 2>/dev/null | head -n1) && [[ -n "$wid" ]]'
sleep 0.3
capture() { import -window root -resize 900 "$work/$1.jpg"; }
click() { xdotool mousemove "$1" "$2" click 1; sleep 0.25; }
open_addons_and_install_from_clipboard() {
  xdotool key 5
  sleep 0.25
  capture addons
  click 930 110
  xdotool key ctrl+v
  sleep 0.1
  xdotool key Return
  wait_until 160 profile_matches 'any(a.get("name") == "AIOStreams Nightly" for a in data.get("addons", []))'
  sleep 0.15
  capture installed
}
search_matrix_and_open_details() {
  xdotool key 0
  sleep 0.2
  capture search_empty
  xdotool type --delay 1 matrix
  xdotool key Return
  wait_until 200 bash -c 'import -window root -resize 900 "$1" && ! cmp -s "$2" "$1"' _ "$work/search.jpg" "$work/search_empty.jpg"
  sleep 0.35
  capture search
  click 115 265
  wait_until 200 test -f "$work/clip.streams-loaded"
  sleep 0.35
  capture details
}
play_first_stream_and_pause() {
  click 1020 200
  wait_until 200 test -f "$work/clip.sub-loaded"
  sleep 0.25
  xdotool key space
  sleep 0.25
  capture playing
  sleep 0.35
  capture paused
}
seek_playback_bar() {
  xdotool mousemove 800 746 click 1
  sleep 0.4
  capture seek
}
toggle_debug_overlay_and_stop_playback() {
  xdotool key d
  sleep 0.2
  capture debug
  xdotool key q
  wait_until 120 profile_matches 'any(h.get("video_id") == "tt0133093" for h in data.get("history", []))'
}
resume_first_stream() {
  click 200 467
  sleep 0.45
  capture resume
}
capture home
open_addons_and_install_from_clipboard
search_matrix_and_open_details
play_first_stream_and_pause
seek_playback_bar
cmp "$work/playing.jpg" "$work/paused.jpg"
if cmp -s "$work/paused.jpg" "$work/seek.jpg"; then echo "Seek did not change the frame" >&2; exit 1; fi
test -f "$work/clip.sub-loaded"
toggle_debug_overlay_and_stop_playback
python3 - "$profile_path" <<'PY'
import json,sys
with open(sys.argv[1]) as profile:
    entry=json.load(profile)["history"][0]
assert not entry["watched"] and 4.5<entry["position"]<6.8,entry["position"]
PY
resume_first_stream
if cmp -s "$work/seek.jpg" "$work/resume.jpg"; then echo "Playback did not resume" >&2; exit 1; fi
wait_until 200 profile_matches 'any(h.get("video_id") == "tt0133093" and h.get("watched") and h.get("duration", 0) >= 7.9 for h in data.get("history", []))'
capture end
python3 - "$profile_path" <<'PY'
import json,sys
with open(sys.argv[1]) as profile:
    data=json.load(profile)
assert any(a["name"]=="AIOStreams Nightly" for a in data["addons"])
assert any(h["video_id"]=="tt0133093" and h["watched"] and h["duration"]>=7.9 for h in data["history"])
PY
echo "desktop.sh PASSED"
