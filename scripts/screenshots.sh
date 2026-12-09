#!/usr/bin/env bash
#
# Re-take the pictures in the READMEs.
#
# The window is photographed rather than described, so every change to it makes
# the pictures a little more wrong, and there is no way to tell by looking at a
# diff. This is the answer: one command, a fixed collection, and the same shots
# every time, so re-taking them is cheap enough to do whenever the window has
# moved.
#
#     scripts/screenshots.sh
#
# Needs an X server. On Linux `xvfb-run` supplies one and this uses it if it is
# there; on macOS the window opens for a frame and closes again.
set -euo pipefail

root="$(cd "$(dirname "$0")/.." && pwd)"
cd "$root"

out="${BOOTH_SHOTS:-docs}"
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT

echo "building with the layout-check hooks in"
cargo build --release -p booth --features screenshot
cargo build --release -p booth-batch --features screenshot
cargo run --release -q -p booth --example demo_library -- "$work" >/dev/null

booth="$root/target/release/booth"
# Whatever goes on the program's command line after the binary.
args=()
# The window writes its first frame and exits, so each shot is a whole run.
shot() {
    local name="$1"
    shift
    local runner=(env)
    if command -v xvfb-run >/dev/null; then
        runner=(xvfb-run -a -s "-screen 0 1600x1000x24" env)
    fi
    "${runner[@]}" \
        BOOTH_DATA_DIR="$work" \
        EFRAME_SCREENSHOT_TO="$out/$name.png" \
        LIBGL_ALWAYS_SOFTWARE=1 \
        "$@" \
        "$booth" ${args[@]+"${args[@]}"} >/dev/null 2>&1 || true
    if [ -s "$out/$name.png" ]; then
        echo "  $out/$name.png"
    else
        echo "  $name FAILED" >&2
        return 1
    fi
}

mkdir -p "$out"
echo "taking them into $out"
shot booth BOOTH_SELECT_FIRST=1
shot booth-sync BOOTH_OPEN_SYNC=1
shot booth-settings BOOTH_OPEN_SETTINGS=1
shot booth-review BOOTH_SELECT_FIRST=1 BOOTH_OPEN_SHEET=review

# The batch window is its own program and wants files rather than a collection.
# It only lists them on the Batch tab, so empty ones photograph the same as
# real audio and keep a few hundred megabytes out of the script.
batch_files=("$work/01 opener.wav" "$work/02 the quiet one.wav")
touch "${batch_files[@]}"
booth="$root/target/release/booth-batch"
args=("${batch_files[@]}")
shot batch-window BOOTH_GUI_TASK=Batch
echo "done"
