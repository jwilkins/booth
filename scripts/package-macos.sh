#!/usr/bin/env bash
#
# Build Booth.app and a disk image to install it from.
#
#   scripts/package-macos.sh [--target-dir DIR]
#
# Produces dist/Booth.app and dist/booth-<version>.dmg. The app is the library
# window; the `booth-cli` command-line tool rides along inside the same bundle.
#
# Signing is optional and controlled by the environment:
#
#   BOOTH_SIGN_IDENTITY   A Developer ID Application identity. Without it the
#                           app is ad-hoc signed, which is enough to run on the
#                           machine that built it and not enough for anyone
#                           else's.
#   BOOTH_NOTARY_PROFILE  A `notarytool` keychain profile. With it, the disk
#                           image is submitted for notarization and stapled, so
#                           that Gatekeeper opens it without argument.
#
# Neither is needed to get a working app on your own machine.

set -euo pipefail

REPO=$(cd "$(dirname "$0")/.." && pwd)
DIST=$REPO/dist
TARGETS=(aarch64-apple-darwin x86_64-apple-darwin)

if [ "$(uname -s)" != "Darwin" ]; then
	echo "this script builds a macOS app and has to run on macOS" >&2
	echo "(scripts/make-bundle.sh assembles the bundle anywhere, if that is what you want)" >&2
	exit 1
fi

VERSION=$(awk -F'"' '/^version = /{print $2; exit}' "$REPO/booth/Cargo.toml")

# A release names itself, and the disk image should agree with it: two releases
# both shipping `booth-0.1.0.dmg` are two files nobody can tell apart. The tag
# wins when there is one, with any leading `v` dropped.
#
# Only when it is digits and dots, optionally followed by a pre-release
# suffix such as `-nightly` or `-rc1`. The suffix names the disk image and
# make-bundle.sh leaves it out of CFBundleVersion, where macOS takes nothing
# but digits and dots. Anything else falls back to the manifest rather than
# shipping something that will not launch.
if [ -n "${BOOTH_VERSION:-}" ]; then
	tagged=${BOOTH_VERSION#v}
	if printf '%s' "$tagged" | grep -Eq '^[0-9]+(\.[0-9]+)*(-[0-9A-Za-z.]+)?$'; then
		VERSION=$tagged
	else
		echo "==> BOOTH_VERSION=$BOOTH_VERSION is not a version macOS accepts;" \
			"the bundle says $VERSION" >&2
	fi
fi

echo "==> building Booth $VERSION for ${TARGETS[*]}"
for target in "${TARGETS[@]}"; do
	# Missing targets are the usual first-run failure, and the fix is one
	# command, so say so rather than letting cargo's own error stand alone.
	if ! rustup target list --installed | grep -qx "$target"; then
		echo "missing target $target; run: rustup target add $target" >&2
		exit 1
	fi
	# `-p`, because the default build is Booth alone and the command-line
	# tool lives in another crate now.
	cargo build --release --target "$target" -p booth-cli --bin booth-cli
	cargo build --release --target "$target" -p booth --bin booth
done

# One binary that runs natively on both Apple silicon and Intel. Users should
# not have to know which one they have.
mkdir -p "$DIST/universal"
for binary in booth-cli booth; do
	inputs=()
	for target in "${TARGETS[@]}"; do
		inputs+=("$REPO/target/$target/release/$binary")
	done
	lipo -create -output "$DIST/universal/$binary" "${inputs[@]}"
	lipo -info "$DIST/universal/$binary"
done

# -- whisper.cpp, so cueing from the words needs nothing installed --------
#
# The program only: its weights are a hundred megabytes to a gigabyte and a
# half, and Settings fetches them on request. Pinned, so that every app is
# built from the same source; static, because a default build links four
# shared libraries from its own build folder (measured: `ldd` on one lists
# libwhisper, libggml, libggml-base and libggml-cpu, all under build/bin) and
# would not start once copied into a bundle; Metal, with its shaders embedded,
# as whisper.cpp's own build-xcframework.sh builds for macOS, and from the same
# macOS version that script names, 13.3, the oldest its Metal code is built
# for. Booth itself runs from 11.0; on 11 and 12 the words need a whisper.cpp
# of one's own, named in Settings.
#
# One architecture at a time and then lipo, as for Booth itself, and not one
# build for both: ggml chooses its CPU code by the one architecture it is
# told, and told "arm64;x86_64" it matches neither and builds the generic
# fallback for both (ggml/cmake/common.cmake, ggml_get_system_arch).
#
# Not fatal. A release without the recogniser is a release where the words
# want a Homebrew install, as every release before this was; a release without
# an app is no release at all.
WHISPER_CPP_TAG=v1.9.6
WHISPER_MACOS_MIN=13.3
WHISPER_SRC=$DIST/whisper.cpp

build_whisper() {
	rm -rf "$WHISPER_SRC"
	git clone --depth 1 --branch "$WHISPER_CPP_TAG" -q \
		https://github.com/ggml-org/whisper.cpp "$WHISPER_SRC" || return 1
	local built=()
	for target in "${TARGETS[@]}"; do
		local arch=${target%%-*}
		[ "$arch" = aarch64 ] && arch=arm64
		cmake -S "$WHISPER_SRC" -B "$WHISPER_SRC/build-$arch" \
			-DCMAKE_BUILD_TYPE=Release \
			-DCMAKE_OSX_ARCHITECTURES="$arch" \
			-DCMAKE_OSX_DEPLOYMENT_TARGET="$WHISPER_MACOS_MIN" \
			-DBUILD_SHARED_LIBS=OFF \
			-DGGML_NATIVE=OFF \
			-DGGML_METAL=ON \
			-DGGML_METAL_EMBED_LIBRARY=ON \
			-DGGML_OPENMP=OFF \
			-DWHISPER_BUILD_TESTS=OFF \
			-DWHISPER_BUILD_SERVER=OFF \
			-DWHISPER_BUILD_EXAMPLES=ON >/dev/null || return 1
		cmake --build "$WHISPER_SRC/build-$arch" --config Release --target whisper-cli \
			-j "$(sysctl -n hw.ncpu)" >/dev/null || return 1
		built+=("$WHISPER_SRC/build-$arch/bin/whisper-cli")
	done
	lipo -create -output "$DIST/universal/whisper-cli" "${built[@]}" || return 1
	lipo -info "$DIST/universal/whisper-cli"
	# Nothing of its own left to find at run time: only the system's
	# libraries and frameworks.
	if otool -L "$DIST/universal/whisper-cli" | grep -Eq 'libwhisper|libggml|@rpath'; then
		echo "whisper-cli still links its own libraries:" >&2
		otool -L "$DIST/universal/whisper-cli" >&2
		return 1
	fi
	"$DIST/universal/whisper-cli" --help >/dev/null 2>&1 || return 1
}

echo "==> building whisper.cpp $WHISPER_CPP_TAG"
if build_whisper; then
	export BOOTH_WHISPER_CLI=$DIST/universal/whisper-cli
	export BOOTH_WHISPER_LICENSE=$WHISPER_SRC/LICENSE
else
	# Annotated, so a release built without it says so on its summary page.
	echo "::warning::whisper.cpp $WHISPER_CPP_TAG did not build; this app has no recogniser"
	unset BOOTH_WHISPER_CLI BOOTH_WHISPER_LICENSE
fi

# -- the separators, so making stems needs nothing installed ----------------
#
# A Python with PyTorch, demucs and mlx-audio-separator, for Apple silicon: see
# scripts/bundle-demucs.sh for why not Intel, and for what is pinned. About
# 380 MB in the bundle and a hundred in the disk image, against a separation
# that otherwise starts with a Python install. Not fatal, for the reason the
# recogniser is not.
echo "==> building the separators"
if "$REPO/scripts/bundle-demucs.sh" "$DIST/demucs"; then
	export BOOTH_DEMUCS_DIR=$DIST/demucs
else
	echo "::warning::demucs and mlx-audio-separator did not build; this app has no separator of its own"
	unset BOOTH_DEMUCS_DIR
fi

echo "==> assembling the bundle"
APP=$("$REPO/scripts/make-bundle.sh" \
	"$DIST/universal/booth" \
	"$DIST/universal/booth-cli" \
	"$DIST" \
	"$VERSION")

echo "==> signing"
# Every binary in the bundle gets a signature of its own first. demucs's
# Python, its libraries and each of PyTorch's and numpy's extension modules are
# loose Mach-O files under Resources, and `codesign --deep` follows nested
# bundles and frameworks, not those: left alone they keep whatever their wheels
# came with, which notarization refuses, and which a re-signed app then seals
# as data rather than as code. Signed with the same identity as the app, they
# pass library validation without an entitlement to turn it off.
#
# Not the app's own executable, which the step after this signs. Handed
# Contents/MacOS/booth, codesign signs the whole bundle, and refuses while
# anything inside it is still unsigned: on the first runner to build this, it
# reached booth before whisper-cli and stopped there, with "code object is not
# signed at all, in subcomponent: Contents/MacOS/whisper-cli".
sign_nested() {
	local identity=$1
	shift
	find "$APP/Contents/MacOS" "$APP/Contents/Resources" -type f \
		\( -perm -u+x -o -name '*.so' -o -name '*.dylib' \) \
		! -path "$APP/Contents/MacOS/booth" -print0 |
		while IFS= read -r -d '' file; do
			if file -b "$file" | grep -q '^Mach-O'; then
				codesign --force "$@" --sign "$identity" "$file" >/dev/null
			fi
		done
}
if [ -n "${BOOTH_SIGN_IDENTITY:-}" ]; then
	sign_nested "$BOOTH_SIGN_IDENTITY" --options runtime --timestamp
	# The hardened runtime is what notarization requires. Nothing here loads
	# plugins or JIT-compiles; the one entitlement is the audio input, which
	# the hardened runtime otherwise refuses however the user answers the
	# microphone prompt, so a recorded set would be silence.
	codesign --force --deep --options runtime --timestamp \
		--entitlements "$REPO/packaging/macos/booth.entitlements" \
		--sign "$BOOTH_SIGN_IDENTITY" "$APP"
	codesign --verify --strict --verbose=2 "$APP"
else
	# Apple silicon refuses to run an unsigned binary at all, so even a local
	# build needs at least this.
	sign_nested -
	codesign --force --deep --sign - "$APP"
	echo "    ad-hoc signed: fine on this machine, not distributable"
fi

echo "==> building the disk image"
DMG=$DIST/booth-$VERSION.dmg
STAGE=$DIST/dmg
rm -rf "$STAGE" "$DMG"
mkdir -p "$STAGE"
cp -R "$APP" "$STAGE/"
# The drag-to-install gesture everyone already knows.
ln -s /Applications "$STAGE/Applications"

hdiutil create \
	-volname "Booth" \
	-srcfolder "$STAGE" \
	-ov \
	-format UDZO \
	"$DMG"
rm -rf "$STAGE"

if [ -n "${BOOTH_NOTARY_PROFILE:-}" ]; then
	echo "==> notarizing (this waits on Apple, and can take a few minutes)"
	xcrun notarytool submit "$DMG" --keychain-profile "$BOOTH_NOTARY_PROFILE" --wait
	# Stapling puts the ticket in the file, so the first launch works offline.
	xcrun stapler staple "$DMG"
	xcrun stapler validate "$DMG"
else
	echo "==> not notarized"
	echo "    Gatekeeper will refuse this on another Mac until it is."
	echo "    To open it anyway: right-click the app and choose Open."
fi

echo
echo "app: $APP"
echo "dmg: $DMG"
