#!/usr/bin/env bash
# Put the newest speed measurement where the site reads it.
#
#   scripts/latest-speed.sh site/speed.json
#
# There are two places one can be: the file in the repository, which is how a
# measurement taken by hand against a real stick gets published, and the Speed
# workflow's last artifact. Whichever was measured later wins, so neither has
# to know about the other. With no artifact the file is left as it is.
#
# A failure to ask is a failure, not "no artifact": publishing old numbers
# without a word is how a page goes stale and nobody notices.
set -euo pipefail

file="$1"
repo="${GITHUB_REPOSITORY:-jwilkins/booth}"

# Only main's, and only this repository's own. A fork's pull request can upload
# an artifact of any name from a branch it has called main, and that must not
# reach the site.
id="$(gh api "repos/$repo/actions/artifacts?name=speed&per_page=100" --jq '
    [.artifacts[]
     | select(.expired | not)
     | select(.workflow_run.head_branch == "main")
     | select(.workflow_run.head_repository_id == .workflow_run.repository_id)]
    | sort_by(.created_at) | last | .id // empty')"

if [ -z "$id" ]; then
    echo "no measurement from the Speed workflow; publishing the one in the repository"
    exit 0
fi

scratch="$(mktemp -d)"
trap 'rm -rf "$scratch"' EXIT
gh api "repos/$repo/actions/artifacts/$id/zip" >"$scratch/speed.zip"
unzip -p "$scratch/speed.zip" speed.json >"$scratch/speed.json"

theirs="$(jq -er '.measured_at | numbers' "$scratch/speed.json")"
ours="$(jq -er '.measured_at | numbers' "$file")"
if [ "$theirs" -gt "$ours" ]; then
    cp "$scratch/speed.json" "$file"
    echo "publishing the Speed workflow's measurement (artifact $id)"
else
    echo "the measurement in the repository is newer; publishing that"
fi
