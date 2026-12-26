#!/usr/bin/env bash
#
# Assemble Booth.app from binaries that have already been built.
#
#   scripts/make-bundle.sh <booth-binary> <cli-binary> <output-dir> [version]
#
# With BOOTH_WHISPER_CLI and BOOTH_WHISPER_LICENSE set, whisper.cpp's program
# goes in beside the window and its licence in Resources/Licenses, which is
# what lets cueing from the words run with nothing installed: the window looks
# for `whisper-cli` next to itself before anywhere else.
#
# With BOOTH_DEMUCS_DIR set to what scripts/bundle-demucs.sh built, demucs —
# its launcher and its own Python — goes in at Resources/demucs, which is where
# the window and booth-cli look for it before anywhere else.
#
# This is only file copying and a plist substitution, so it runs anywhere. That
# is deliberate: the bundle layout is the part worth checking, and keeping it
# free of macOS-only tools means it can be checked without a Mac.
# package-macos.sh does the parts that genuinely need one.

set -euo pipefail

if [ "$#" -lt 3 ]; then
	echo "usage: $0 <booth-binary> <cli-binary> <output-dir> [version]" >&2
	exit 2
fi

REPO=$(cd "$(dirname "$0")/.." && pwd)

BOOTH_BIN=$1
CLI_BIN=$2
OUT_DIR=$3
# The manifest's when none is given, rather than a number written here that
# is right for one release and wrong for every one after it.
VERSION=${4:-$(awk -F'"' '/^version = /{print $2; exit}' "$REPO/booth/Cargo.toml")}

# CFBundleShortVersionString and CFBundleVersion take digits and dots and
# nothing else, so a pre-release such as 0.2.5-nightly goes in as 0.2.5. The
# suffix still names the disk image; it is only the bundle that cannot hold it.
# Checked before anything is copied, so a bad version leaves no half-built app.
BUNDLE_VERSION=${VERSION%%-*}
if ! printf '%s' "$BUNDLE_VERSION" | grep -Eq '^[0-9]+(\.[0-9]+)*$'; then
	echo "$VERSION has no version macOS accepts in front of its suffix" >&2
	exit 1
fi

RESOURCES=$REPO/packaging/macos
APP=$OUT_DIR/Booth.app

for binary in "$BOOTH_BIN" "$CLI_BIN"; do
	if [ ! -f "$binary" ]; then
		echo "no such binary: $binary" >&2
		exit 1
	fi
done

rm -rf "$APP"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"

# The library window is what launching the app runs. The command-line tool
# rides along in the same bundle so that one download gives you both, and so the
# two can never be different versions of each other.
install -m 755 "$BOOTH_BIN" "$APP/Contents/MacOS/booth"
install -m 755 "$CLI_BIN" "$APP/Contents/MacOS/booth-cli"

# The recogniser, where package-macos.sh managed to build it. Both or neither:
# whisper.cpp is MIT, and the licence goes wherever the program does.
WHISPER_CLI=${BOOTH_WHISPER_CLI:-}
WHISPER_LICENSE=${BOOTH_WHISPER_LICENSE:-}
if [ -n "$WHISPER_CLI" ] || [ -n "$WHISPER_LICENSE" ]; then
	if [ ! -f "$WHISPER_CLI" ] || [ ! -f "$WHISPER_LICENSE" ]; then
		echo "BOOTH_WHISPER_CLI and BOOTH_WHISPER_LICENSE go together, and both must exist" >&2
		exit 1
	fi
	install -m 755 "$WHISPER_CLI" "$APP/Contents/MacOS/whisper-cli"
	mkdir -p "$APP/Contents/Resources/Licenses"
	install -m 644 "$WHISPER_LICENSE" "$APP/Contents/Resources/Licenses/whisper.cpp.txt"
fi

# demucs, mlx-audio-separator and the Python they run in, where package-macos.sh managed to build them.
DEMUCS_DIR=${BOOTH_DEMUCS_DIR:-}
if [ -n "$DEMUCS_DIR" ]; then
	if [ ! -x "$DEMUCS_DIR/bin/demucs" ] || [ ! -x "$DEMUCS_DIR/bin/mlx-audio-separator" ] || [ ! -d "$DEMUCS_DIR/python" ]; then
		echo "BOOTH_DEMUCS_DIR has no bin/demucs, bin/mlx-audio-separator and python/ in it: $DEMUCS_DIR" >&2
		exit 1
	fi
	mkdir -p "$APP/Contents/Resources"
	cp -R "$DEMUCS_DIR" "$APP/Contents/Resources/demucs"
fi

install -m 644 "$RESOURCES/icon.icns" "$APP/Contents/Resources/icon.icns"

sed "s/__VERSION__/$BUNDLE_VERSION/g" "$RESOURCES/Info.plist" >"$APP/Contents/Info.plist"

# Ancient, and still what Finder looks at to decide a directory is an app.
printf 'APPL????' >"$APP/Contents/PkgInfo"

echo "$APP"
