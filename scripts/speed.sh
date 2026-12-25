#!/usr/bin/env sh
# Measure how long a drive takes to write, add to and read back, and put the
# numbers where the site reads them.
#
#   scripts/speed.sh                         # the host's temp dir, 25/100/400 tracks
#   scripts/speed.sh /Volumes/STICK          # a real stick, which is the number that counts
#   BOOTH_SPEED_SIZES=50,1000 scripts/speed.sh
#
# The measurement is the #[ignore]d test in proto/musicai/tests/speed.rs, run
# in release — a debug build is several times slower and the page says which it
# was, but a release number is the one worth publishing. The result lands in
# site/speed.json. Merge that file to main and the Pages workflow publishes it,
# until the Speed workflow next measures: the newest measurement is the one shown.
set -eu

# Named from where this was run, before the cd below moves away from it.
here="$PWD"

# A path handed to the test, made absolute. cargo runs a test from its own
# package's directory, proto/musicai, not from wherever it was started, so a
# relative path lands under that — where there is no site/ to write into.
# Every run of the Speed workflow until this failed on exactly that.
absolute() {
    case "$1" in
        /*) printf '%s\n' "$1" ;;
        *) printf '%s/%s\n' "$2" "$1" ;;
    esac
}

if [ "${1:-}" != "" ]; then
    export BOOTH_SPEED_DRIVE="$(absolute "$1" "$here")"
    export BOOTH_SPEED_MEDIUM="${BOOTH_SPEED_MEDIUM:-$(df -h "$1" 2>/dev/null | awk 'NR==2 {print $1}') mounted at $1}"
fi

cd "$(dirname "$0")/.."

# The default is the repository's site/, and a path someone set is read from
# where they ran this, as a path on a command line is.
case "${BOOTH_SPEED_OUT:-}" in
    "") BOOTH_SPEED_OUT="$PWD/site/speed.json" ;;
    *) BOOTH_SPEED_OUT="$(absolute "$BOOTH_SPEED_OUT" "$here")" ;;
esac
export BOOTH_SPEED_OUT

cargo test -p booth-cli --release --test speed -- --ignored measure --nocapture
echo "results in $BOOTH_SPEED_OUT"
