#!/usr/bin/env bash
set -euo pipefail
work=$(mktemp -d)
export PATH="$PWD/.audit/usr/bin:$PATH"
export LD_LIBRARY_PATH="$PWD/.audit/usr/lib:${LD_LIBRARY_PATH:-}"
export XDG_DATA_HOME="$work/data" XDG_CONFIG_HOME="$work/config" XDG_SESSION_TYPE=x11 QT_QPA_PLATFORM=xcb
unset WAYLAND_DISPLAY DISPLAY
echo "Test data in $work"
ffmpeg -loglevel error -f lavfi -i testsrc2=size=1920x1080:rate=24 -t 8 -preset ultrafast -movflags faststart "$work/clip.mp4"
Xvfb -displayfd 1 -screen 0 1280x820x24 -nolisten tcp >"$work/display" &
server=$!
trap 'kill "$server" 2>/dev/null || true' EXIT
sleep 1
read -r display <"$work/display"
export DISPLAY=":$display"
python3 tests/nightly.py "$work/clip.mp4" &
fixture=$!
"${LUMENFIN_BIN:-target/debug/lumenfin}" &
app=$!
trap 'kill "$app" "$fixture" "$server" 2>/dev/null || true' EXIT
sleep 5
capture() { import -window root -resize 900 "$work/$1.jpg"; }
click() { xdotool mousemove "$1" "$2" click 1; sleep 0.6; }
capture home
# Open Addons (shortcut 5), click green "+ Add Addon", paste clipboard URL, press Enter
xdotool key 5
sleep 0.6
capture addons
click 930 110
xdotool key ctrl+v
sleep 0.2
xdotool key Return
sleep 1.2
capture installed
# Open Search (shortcut 0), search "matrix", open The Matrix Details (streams auto-load in right panel)
xdotool key 0
sleep 0.5
xdotool type matrix
xdotool key Return
sleep 3.5
capture search
click 115 265
sleep 3.0
capture details
# Click first stream row in right floating Streams panel -> starts embedded playback
click 1020 200
sleep 0.7
xdotool key space
sleep 0.5
capture playing
sleep 0.8
capture paused
# Click SeekBar at ~65% across the screen (y=746 on 1280x820)
xdotool mousemove 800 746 click 1
sleep 0.7
capture seek
cmp "$work/playing.jpg" "$work/paused.jpg"
if cmp -s "$work/paused.jpg" "$work/seek.jpg"; then echo "Seek did not change the frame" >&2; exit 1; fi
test -f "$work/clip.sub-loaded"
# Toggle live debug overlay (D) briefly to verify it renders without crashing
xdotool key d
sleep 0.4
capture debug
xdotool key q
sleep 1.0
python3 - "$XDG_DATA_HOME/lumenfin/profile.json" <<'PY'
import json,sys
with open(sys.argv[1]) as profile:
    entry=json.load(profile)["history"][0]
assert not entry["watched"] and 4.5<entry["position"]<6.8,entry["position"]
PY
# Resume from the same stream row on Details
click 1020 200
sleep 0.7
capture resume
if cmp -s "$work/seek.jpg" "$work/resume.jpg"; then echo "Playback did not resume" >&2; exit 1; fi
sleep 4.5
capture end
python3 - "$XDG_DATA_HOME/lumenfin/profile.json" <<'PY'
import json,sys
with open(sys.argv[1]) as profile:
    data=json.load(profile)
assert any(a["name"]=="AIOStreams Nightly" for a in data["addons"])
assert any(h["video_id"]=="tt0133093" and h["watched"] and h["duration"]>=7.9 for h in data["history"])
PY
echo "desktop.sh PASSED"
