#!/usr/bin/env bash
#
# Separate a few seconds of sound with each separator a built Booth.app carries,
# and check that the voice came out in the vocal stem.
#
#   scripts/check-separators.sh <Booth.app>
#
# That the programs start is checked on every build. This is the rest of it:
# that booth-cli finds them inside the app with nothing on the path, that the
# models load in the PyTorch and MLX the bundle pins, and that what comes out is
# a separation. Asked for by hand (the macOS app workflow's `separate`), because
# it fetches about 300 MB of models from other people's servers.

set -euo pipefail

if [ "$#" -ne 1 ]; then
	echo "usage: $0 <Booth.app>" >&2
	exit 2
fi
APP=$(cd "$1" && pwd)
PYTHON=$APP/Contents/Resources/demucs/python/bin/python3
# Nothing here may write into the signed bundle.
export PYTHONDONTWRITEBYTECODE=1

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

say -o "$work/voice.aiff" "The lights go down and the crowd begins to sing. Nobody here is going home tonight."
afconvert -f WAVE -d LEI16@44100 -c 1 "$work/voice.aiff" "$work/voice.wav"

# The voice with three seconds of band alone on either side of it.
"$PYTHON" - "$work" <<'PY'
import sys, wave
import numpy as np

work, rate = sys.argv[1], 44100
with wave.open(f"{work}/voice.wav") as f:
    voice = np.frombuffer(f.readframes(f.getnframes()), "<i2") / 32768
assert np.abs(voice).max() > 0.05, "say wrote silence, so there is no voice to look for"
voice = np.pad(0.5 * voice / np.abs(voice).max(), 3 * rate)
t = np.arange(len(voice)) / rate
beat = t % 0.5
kick = np.sin(2 * np.pi * 55 * beat) * np.exp(-beat * 18)
hat = np.random.default_rng(1).normal(size=len(t)) * np.exp(-((t + 0.25) % 0.5) * 60)
chord = sum(np.sin(2 * np.pi * f * t) for f in (110, 220, 277.2, 329.6))
mix = voice + 0.2 * kick + 0.04 * hat + 0.04 * chord
mix = np.repeat((mix / np.abs(mix).max() * 0.8 * 32767).astype("<i2")[:, None], 2, axis=1)
with wave.open(f"{work}/record.wav", "wb") as f:
    f.setnchannels(2), f.setsampwidth(2), f.setframerate(rate), f.writeframes(mix.tobytes())
np.save(f"{work}/voice.npy", voice)
print(f"a record of {len(t) / rate:.0f} s")
PY

# demucs's weights, put where the app puts them once somebody has said yes.
weights=955717e8-8726e21a.th
torch=$HOME/.cache/torch/hub/checkpoints
mkdir -p "$torch"
[ -f "$torch/$weights" ] || curl -fsSL -o "$torch/$weights" \
	"https://dl.fbaipublicfiles.com/demucs/hybrid_transformer/$weights"

for backend in demucs roformer; do
	# The first run fetches and converts the models; the second is what a
	# separation costs from then on.
	for run in first second; do
		started=$SECONDS
		# launchd's path, which is all an app opened from the Finder has.
		env PATH=/usr/bin:/bin:/usr/sbin:/sbin "$APP/Contents/MacOS/booth-cli" stems \
			--backend "$backend" --quality standard --install-demucs never \
			--format flac --force --out-dir "$work/$backend" "$work/record.wav"
		echo "$backend, $run run: $((SECONDS - started)) s"
	done
	"$PYTHON" - "$work" "$backend" <<'PY'
import sys
import mlx_audio_io, numpy as np

work, backend = sys.argv[1:]
voice = np.load(f"{work}/voice.npy")
def stem(name):
    audio, _ = mlx_audio_io.load(f"{work}/{backend}/record-{name}.flac", layout="channels_first")
    return np.array(audio)[0]
def like(a, b):
    n = min(len(a), len(b))
    return float(a[:n] @ b[:n] / max(np.linalg.norm(a[:n]) * np.linalg.norm(b[:n]), 1e-9))
found = {name: like(stem(name), voice) for name in ("vocals", "melody", "drums")}
print(backend, "likeness to the voice:", {k: round(v, 3) for k, v in found.items()})
# 0.996 for demucs and 1.000 for viperx's RoFormer; 0.946 is what Resurrection
# gives when it is run with its published config, which has the wrong hop.
assert found["vocals"] > 0.98, "the voice is not all in the vocal stem"
assert max(found["melody"], found["drums"]) < 0.4, "the voice is in the other stems"
PY
done

# Neither may have fetched demucs's weights again. demucs 4.1.0 looks on the
# Hugging Face hub before it looks here, and mlx-audio-separator wants them in a
# folder of its own, which Booth links to this one.
if find "${HF_HOME:-$HOME/.cache/huggingface}" -iname '*htdemucs*' 2>/dev/null | grep -q .; then
	echo "demucs fetched its weights again, from the Hugging Face hub" >&2
	exit 1
fi
if ! [ "$torch/$weights" -ef "$HOME/.cache/booth/models/audio-separator/booth/$weights" ]; then
	ls -li "$torch" "$HOME/.cache/booth/models/audio-separator/booth" >&2
	echo "the RoFormer fetched demucs's weights again" >&2
	exit 1
fi
echo "demucs's weights were fetched once for both"
