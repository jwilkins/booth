#!/usr/bin/env bash
#
# Build the separators that Booth.app carries: a Python of its own with PyTorch,
# demucs and mlx-audio-separator in it, so that separating stems needs nothing
# installed, whichever of the two Settings asks for.
#
#   scripts/bundle-demucs.sh <output-dir>
#
# Leaves two launchers, <output-dir>/bin/demucs and
# <output-dir>/bin/mlx-audio-separator, and <output-dir>/python, the
# interpreter with everything installed into it. package-macos.sh hands the
# directory to make-bundle.sh, which puts it at Contents/Resources/demucs, and
# the window and booth-cli look there before anywhere else (see
# `booth_cli::stems::demucs::bundled` and `booth_cli::stems::roformer::bundled`).
#
# mlx-audio-separator rather than audio-separator, which it is a port of: it
# reads the same models by the same names through the same options, it runs on
# the GPU through Apple's MLX, and it needs no ffmpeg, which audio-separator
# will not start without and which this app does not carry. One Python for both,
# because each needs PyTorch and a second copy is 200 MB. It wants macOS 14,
# where demucs runs from 11; on an older one the window looks for an installed
# audio-separator instead.
#
# Apple silicon only, and on an Apple silicon Mac only, because it installs and
# then runs what it built. Intel Macs are left out for two reasons, either of
# which would be enough: PyTorch stopped publishing Intel Mac builds after 2.2
# (and demucs pins 2.2 there), and demucs 4.1.0 imports `sphn`, which publishes
# wheels for Apple silicon, Linux on Intel and Windows, and not for Intel Macs.
# On an Intel Mac the window falls back to a demucs on the path, as before.
#
# Everything is pinned and checked: the Python is python-build-standalone's,
# against the digest that release publishes, and every package is installed
# from packaging/macos/demucs-arm64.txt with --require-hashes.
#
# The model weights are not in here. demucs fetches them from Meta's server the
# first time a model is used, into ~/.cache/torch, and checks each against the
# hash in its file name: 80 MB for htdemucs, four times that for htdemucs_ft.
# mlx-audio-separator uses those same files, and fetches the RoFormer's, 205 MB,
# into the directory Booth names.

set -euo pipefail

if [ "$#" -ne 1 ]; then
	echo "usage: $0 <output-dir>" >&2
	exit 2
fi
if [ "$(uname -sm)" != "Darwin arm64" ]; then
	echo "this builds and runs an Apple silicon Python, so it needs an Apple silicon Mac" >&2
	exit 1
fi

REPO=$(cd "$(dirname "$0")/.." && pwd)
OUT=$1
LOCK=$REPO/packaging/macos/demucs-arm64.txt

# python-build-standalone 20260718, CPython 3.12.13, the stripped install-only
# build: a relocatable interpreter with nothing to build. The digest is the one
# that release's SHA256SUMS gives, which the file downloaded on 4 December 2026
# matched.
PBS_TAG=20260718
PY_VERSION=3.12.13
PY_ARCHIVE=cpython-$PY_VERSION+$PBS_TAG-aarch64-apple-darwin-install_only_stripped.tar.gz
PY_SHA256=9a1e9e06175c10efd8378b904b07fa21bd791ab3345d7cdffeb4a76c9ff55903

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

echo "==> fetching Python $PY_VERSION"
curl -fsSL --retry 3 --retry-delay 2 -o "$work/python.tar.gz" \
	"https://github.com/astral-sh/python-build-standalone/releases/download/$PBS_TAG/${PY_ARCHIVE//+/%2B}"
echo "$PY_SHA256  $work/python.tar.gz" | shasum -a 256 -c - >/dev/null

rm -rf "$OUT"
mkdir -p "$OUT/bin"
tar -xzf "$work/python.tar.gz" -C "$OUT"
PYTHON=$OUT/python/bin/python3
SITE=$OUT/python/lib/python3.12/site-packages

echo "==> installing demucs, mlx-audio-separator and PyTorch"
# The platforms are said, in order of preference, rather than left to be this
# machine's. Some packages publish a wheel per macOS version, pip takes the
# newest the machine building can run, and the app then needs that version too:
# numpy has one for 11 and one for 14, and MLX one for 14, 15 and 26. So the
# one for 11 wherever there is one, and otherwise the one for 14. pip only
# takes --platform together with --target.
"$PYTHON" -m pip install --quiet --disable-pip-version-check --no-warn-script-location \
	--platform macosx_11_0_arm64 --platform macosx_14_0_arm64 --target "$SITE" \
	--no-deps --only-binary :all: --require-hashes --no-compile -r "$LOCK"

echo "==> leaving out what separating never touches"
# PyTorch's C++ headers are for compiling extensions against it: 52 MB.
# MLX's likewise, and the console scripts --target leaves behind, which name
# an interpreter by the path it had on this machine.
rm -rf "$SITE/torch/include" "$SITE/mlx/include" "$SITE/bin"
# Test suites, the Tk toolkit and IDLE, and the installers, which have done
# their work.
find "$SITE" -type d -name tests -prune -exec rm -rf {} +
rm -rf "$OUT/python/lib/python3.12/test" \
	"$OUT/python/lib/python3.12/idlelib" \
	"$OUT/python/lib/python3.12/tkinter" \
	"$OUT/python/lib/python3.12/turtledemo" \
	"$OUT/python/lib/python3.12/ensurepip" \
	"$OUT/python/lib/python3.12/lib-dynload/_tkinter"*.so \
	"$OUT"/python/lib/tcl* "$OUT"/python/lib/tk* "$OUT"/python/lib/itcl* \
	"$SITE"/pip "$SITE"/pip-*.dist-info

echo "==> compiling it once, here"
# Python writes its byte code beside the source the first time a module is
# imported. Inside a signed app that write would change the bundle and break
# its seal, so it is all written now and the launcher forbids writing more.
#
# Unchecked-hash, not the default timestamp: a timestamped .pyc is stale as
# soon as its source's modification time changes, and make-bundle.sh's copy
# into the app changes every one. Python then recompiles all of PyTorch at
# every launch, and writes the result into the signed bundle wherever it is
# allowed to. That broke the seal in the macOS workflow's own check
# (run 47575685460). Unchecked means the .pyc is used without looking at the
# source, which in a sealed bundle cannot change anyway.
#
# -f because compileall leaves alone a .pyc it thinks is current, whatever mode
# it was asked for, and the archive ships three timestamped ones: encodings,
# which every start of the interpreter imports.
"$PYTHON" -m compileall -q -f -j 0 --invalidation-mode unchecked-hash "$OUT/python/lib" >/dev/null

launcher() {
	local name=$1 run=$2
	cat >"$OUT/bin/$name" <<LAUNCHER
#!/bin/sh
# $name, as Booth carries it: its own Python, and nothing of the machine's.
here=\$(cd "\$(dirname "\$0")/.." && pwd)
if [ "\$(sysctl -n hw.optional.arm64 2>/dev/null)" != "1" ]; then
	echo "Booth's own $name needs Apple silicon. On an Intel Mac, install demucs or audio-separator with pipx." >&2
	exit 1
fi
unset PYTHONPATH PYTHONHOME
export PYTHONNOUSERSITE=1 PYTHONDONTWRITEBYTECODE=1
exec "\$here/python/bin/python3" -m $run "\$@"
LAUNCHER
	chmod 755 "$OUT/bin/$name"
}
launcher demucs demucs
launcher mlx-audio-separator mlx_audio_separator.utils.cli

echo "==> checking it runs"
"$OUT/bin/demucs" --help >/dev/null
"$OUT/bin/mlx-audio-separator" --help >/dev/null
"$PYTHON" -c "import mlx.core, mlx_audio_io, mlx_spectro, mlx_audio_separator.core"
"$PYTHON" -c "import torch, demucs.api; print('torch', torch.__version__, '- mps', torch.backends.mps.is_available())"
du -sh "$OUT"
