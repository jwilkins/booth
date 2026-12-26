# Working on Booth

## What Booth is for

**Booth improves the quality of a collection. Always improving, never
degrading.** These are the owner's rules, and a change that breaks one is wrong
however well it works.

**Any copy is better than a missing file.** A missing track is replaced with
the best copy that can be found, even a YouTube rip, and flagged as low quality
so that a better one can take its place later.

**A track is its audio.** Its signature, meaning its length and the hash of the
audio, says which track it is. The file name, the tags and the file size are
details about it. Never decide that two files are the same track, or different
ones, from those alone.

**Details can change in Booth or on a stick, and both count.** Take changes
from either side. Where both have changed the same thing, ask.

**A format conversion is the same track.** The hash changes; the length stays
the same and so, very nearly, does the spectrum. One file may stand in for
another as long as no quality is lost: a FLAC for the WAV it was made from, or
a better MP3 for a FLAC that was made from a low-bitrate one. What counts is
the quality of the sound and not the format it is kept in.

**Booth makes things easier for the people who use it, not harder.** Take the
step for them where it is safe to, and ask only what they alone can answer.

**No change without an undo.** Anything Booth changes can be put back, and a
feature that changes something is not finished until its undo works.

**Nothing destructive without informed consent.** Where something cannot be put
back, say what will be lost before asking, in words that somebody who has never
seen the code would understand. Silence, a default or a setting chosen for
something else is not consent.

**The library is the owner's.** Never rename a file without permission, and
change the library only with approval: asked for at the time, or given by
choosing a setting that says what it does.

## A branch per set of work

**Start a new branch for each set of work, and open the pull request when that
set is complete.** Not a branch per session and not a pull request per commit:
one branch for the thing being asked for, however many commits that takes, and
one pull request when it is finished.

Why it is per set rather than per commit: a shared long-lived branch means
every push lands in whatever pull request happens to be open, and a merge that
arrives mid-set splits the work across two of them. That happened three times
in one morning — grid tools landing in a pull request about memory cues, a
start-cue fix missing the merge it was written for — and each time the fix was
a new pull request for commits that should never have been separated.

**Always open the pull request once the set is done.** Not when asked to. A
branch pushed without one is work nobody has been told about, and the default
is to propose it rather than to wait to be asked.

Merging is still the owner's call unless they say otherwise.

Before the pull request goes up, all three of these pass:

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
env -u BOOTH_WHISPER_MODEL -u BOOTH_WHISPER_BIN cargo test --workspace
```

The environment variables are unset deliberately. A developer's machine exports
`BOOTH_WHISPER_MODEL` from the session-start hook and CI does not, so a test
that reads it passes here and fails there — which has happened, for four pushes
running. See `config::Whisper::chosen`.

## When a tag turns up

A tag is not the whole of a release. Two things follow it, and neither happens
on its own, so do both as soon as a new tag is seen — in the commit the tag
points at where that is still possible, and immediately after where it is not.

**The crate versions.** All three manifests carry the same number and it should
be the tag's. The disk image is already right whatever they say: the macOS
workflow hands the tag to `scripts/package-macos.sh`, which prefers it over the
manifest. What is wrong without this is everything else the manifest feeds —
the line every run writes to the log, and the User-Agent `booth-cli` sends to
AcoustID and MusicBrainz. A bug report that opens `booth 0.1.0 starting` names
no release at all, and the version a service sees is the one it rate-limits by.

**The changelog.** The new release goes at the top of `CHANGELOG.md`, written
from what is between the two tags rather than from memory. A changelog that has
gone stale is worse than none, because whatever is newest in it reads as the
newest there is.

## What a pull request body says

What changed and **why it is right**, not a list of files. Where a decision
could have gone the other way, say what the other way was and why it lost.

End with what is worth a second opinion: the thresholds picked by reasoning
rather than measurement, the claim that rests on one observation, the thing
that will be wrong first. A body with nothing in that section is usually a body
that has not been read back properly.

## Measuring rather than reasoning

Where a service, a player or a file format can be asked directly, ask it, and
put the answer in the commit message or the doc comment. The live-service tests
in `proto/musicai/tests/live_services.rs` are `#[ignore]`d and run on purpose;
adding one is how a measurement gets kept.

Two faults in the lyrics lookup survived a full round of review and shipped,
because both were reasoned about and neither was tried against the real
service. One request would have caught either.

## Comments

Comments say **why**, not what. The reader can see what the code does.

Test names are sentences that state the claim the test makes.
