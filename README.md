# Booth

A DJ library that prepares tracks and writes the USB drives a Pioneer / AlphaTheta player reads —
without rekordbox anywhere in the process.

A **CDJ-3000X**, a **CDJ-1500X** and a **CDJ-3000 on firmware 3.22** all browse and play a drive
this writes, with nothing rekordbox has touched on it: playlists, track list, key search, colour
and three-band waveforms, beat grid, hot cues and phrases on a loaded track, from the slot and
over Pro DJ Link. That covers both on-drive database formats — the legacy one every player since
2009 reads, and the newer one every player sold since 2023 needs, which no other free tool had
been seen to write.

```sh
cargo run --release          # the library window
```

![Booth: the browser, the waveform and the drive dock](docs/booth.png)

Everything runs on your machine. Nothing is uploaded, there is no account, and the one thing that
needs the network — asking AcoustID and MusicBrainz what a recording is — is a feature you turn on
with a free key.

## What it does

- **Holds a collection.** Import files or a whole rekordbox library, browse them in one window, edit
  tags in place, find duplicates by the sound rather than the name and have them share one file,
  swap a file for a better one of the same recording, flag files that are low quality or only look
  like good ones, and check the collection against the files it describes.
- **Listens to every track.** Tempo, beat grid, key, phrases, cue points and the colour waveforms
  a player draws, all measured locally. No analysis step on the player, no waiting in the booth.
  A record at one tempo is gridded at one tempo, on its kick — eight beats from anywhere in it are
  eight beats from anywhere else — and one that really moves is gridded moving. Measured against
  madmom and Essentia on 75 CC records, it has the tempo they agree on, or a listener counted,
  on 58 of 62.
- **Says what kind of record it is.** One of the 400 styles Discogs files records under — Goa
  trance rather than progressive, tech house rather than hard house — heard by the Music Technology
  Group's Discogs-EffNet model, run locally in pure Rust. The model is theirs and optional: point
  Booth at the file, switch it on, and every track analysed from then on carries a genre, in the
  collection and on the drive. The genre also says which octave the tempo is in — hip hop at 86,
  drum and bass at 172 — from a table of 76 club genres and the tempos they are played at, and a
  file's own genre tag does the same without the model.
- **Levels them.** EBU R128 loudness normalisation, by re-encoding or by ReplayGain tags with the
  audio left untouched.
- **Names them.** Acoustic fingerprinting through AcoustID and MusicBrainz, and — for the white
  labels and promos no database has heard of — what the file's own path says it is.
- **Splits them.** Vocals, melody and drums as separate stems, rendered ahead of time, with demucs
  or, for a cleaner voice, a RoFormer.
- **Reads the words.** The record, cut to where its vocal stem sings, goes through a speech
  recogniser, and what comes back is read for repetition: the line the room sings becomes a cue,
  every time it comes round becomes a marker that says which line it is, the whole of it is in the
  panel and in an `.lrc` beside the track — so months later you know which record this is from
  the thing you actually remember about it.
- **Cues the same way on every record.** Hot cue A is the hook, B the main break, C the second line
  the room sings and D the main drop, so a hand that has learnt a pad reaches for the same moment
  on the next record. E and F are what a set needs next, and G and H are two-bar loops on the last
  two phrases. The rules can be changed in Settings, or written there in plain English, and a cue
  you set yourself stays when the track is cued again.
- **Keeps what a track had before.** Each time a track's grid, hot cues, memory cues or phrases
  change, the way they were is kept, and any of the four can be put back from **Restore grid, cues
  or phrases…**.
- **Writes drives a player will open.** Both on-drive databases from one collection, so they
  cannot disagree about what is on the stick, with everything read back and checked afterwards.
  Every generation's analysis files go on — `.DAT`, `.EXT` and `.2EX` — so one stick works from
  a 2009 deck to a CDJ-3000X. Every file is landed whole and read back off the device past the
  cache, the audio compared byte for byte, and a write that will not fit is refused before it
  starts.
- **Checks the drive against the booth it is going to.** You say the oldest player it has to
  work on; the checks use that generation's rules, and anything it cannot open — a FLAC on a
  nexus deck, a 96 kHz file on an NXS2 — is re-encoded to a 320 kbps MP3 on the way onto the
  stick. Your library keeps its lossless copy. `booth-cli audit` says what each generation will see
  on any stick, whoever wrote it. (The files for older players are all written, but
  only current players have been seen to play a drive from here — a CDJ-3000X, a CDJ-1500X on
  firmware 1.10 and a CDJ-3000 on firmware 3.22; see
  [what it does not do yet](booth/README.md#what-it-does-not-do-yet).)
- **Brings home what changed on the stick.** Plug it back in and grids, hot cues, memory cues,
  phrases, names, keys and ratings changed on a deck or another computer are imported, with an
  undo. Something changed in both places is asked about. (Not yet tried against a real player's
  edits.)
- **Keeps a copy of every drive.** Databases and analysis copied, audio hard-linked, so a backup
  of a 64 GB stick costs megabytes. What a player recorded having played comes back as playlists.
  Music on the stick the collection does not have is copied in, and a track the collection
  names but the disk has lost is put back — because the stick that could fix it will not be
  there for ever.
- **Records the set.** Whatever the mixer's USB send or an interface's input hears, into a
  24-bit WAV that still opens after a crash or a pulled cable, carried on in a second file
  before a WAV runs out of room, with a meter, the machine kept awake and a warning if the
  master was in the red. No plan to pay for. Not yet tried against a real mixer; see
  [recording a set](booth/README.md#recording-a-set).
- **Adds a track in seconds, not hours.** A second write carries every row the drive already has
  and prepares only what changed, so adding one track to a full stick costs one track. rekordbox's
  Sync rewrites the whole stick; its users report hours. Booth's figures are measured by the test
  suite and published, dated, on the [speed page](https://jwilkins.github.io/booth/speed.html) —
  and `scripts/speed.sh /Volumes/STICK` takes them on your own drive. `booth-cli add` puts files
  on every rekordbox drive plugged in, from the terminal, and keeps what is already there.
- **Says what will be slow before the night does.** A quarantined file, one still sitting in
  Downloads, or one inside Dropbox or iCloud is seconds to open rather than milliseconds. Booth
  says so at import and takes the quarantine flag off when you ask.

Every button, box and switch says what it does when the pointer rests on it, and how long it
waits is a setting. `⌘,` opens Settings, which is also where the colour scheme lives — eleven of
them, out of editors and one of this program's own.

[`booth/README.md`](booth/README.md) is the whole of it, screen by screen.

| | |
|---|---|
| ![The sync sheet](docs/booth-sync.png) | ![Settings](docs/booth-settings.png) |
| Writing a drive: what goes on, what the target player will take, and what the drive is formatted as. | Settings, including which generation of player the drives have to work on. |

## The parts

| | |
|---|---|
| [`booth/`](booth/README.md) | The library window. This is the program, and what `cargo build` builds. |
| [`proto/musicai/`](proto/musicai/README.md) | `booth-cli`: the engine — analysis, loudness, stems, tagging, the drive writer — and the command of the same name around it. It came first, which is all `proto/` and the directory's old name mean. |
| [`batch/`](batch) | `booth-batch`, the older batch window: pick files, pick a task, run it. |
| [`docs/`](docs) | The [spec](docs/rekordbox-replacement-spec.md) this is built to, and [what is known](docs/onelibrary.md) about the format the newer players read. |
| [`CHANGELOG.md`](CHANGELOG.md) | Every release, newest first, from the tags. |

```sh
cargo build --release              # Booth
cargo build --release -p booth-cli  # the command-line tool
cargo build --release --workspace  # all of it
```

## The macOS app

`scripts/package-macos.sh` builds **Booth.app**: the library window, universal for Apple silicon
and Intel, with the `booth-cli` command-line tool inside the same bundle so one download is both.

### The batch window

There is a second, older window — `booth-batch` — which is the command-line tool's jobs one at a
time. Pick a task along the top, drop files on the left, set the options in the middle, press the
button. Results appear in the log at the bottom as they arrive, and a long job can be stopped
without leaving a half-written file behind.

It opens on **Batch**, which is the pipeline: tick the steps you want and press Run all. Each step
uses the settings on its own tab, so there is one place to configure anything and no second copy of
every control. The step being run is shown next to the progress bar as the run moves through them.

Stems default to `~/Music/musicai-stems` rather than the command line's relative `stems`, because
an app launched from the Finder has no useful working directory.

It is not in the bundle: run it with `cargo run -p booth-batch`.

![The batch window, on the Batch tab](docs/batch-window.png)

### Building it

```sh
scripts/package-macos.sh
# dist/Booth.app and dist/booth-0.3.0.dmg
```

It builds each binary twice and `lipo`s the pairs together, so the result runs natively on either
architecture. That needs both targets installed:

```sh
rustup target add aarch64-apple-darwin x86_64-apple-darwin
```

The bundle carries **both** binaries — the app you launch and the `booth-cli` command-line tool, at
`Booth.app/Contents/MacOS/booth-cli`. One download gives you both, and they can never be different
versions of each other. Symlink it onto your `PATH` if you want it there:

```sh
ln -s /Applications/Booth.app/Contents/MacOS/booth-cli /usr/local/bin/booth-cli
```

It also carries whisper.cpp's `whisper-cli`, so that cueing a track from its words needs nothing
installed: the script builds a pinned release of it once per architecture, static and with Metal,
and puts it beside the app with its licence in `Resources/Licenses`. That build needs `cmake`,
which GitHub's macOS runners have. If it fails the app is still built, without the recogniser, and
the workflow says so as a warning. The recogniser's weights are not in the bundle — they are a
hundred megabytes to a gigabyte and a half — and Settings fetches them.

On Apple silicon it carries both separators too, so stems need nothing installed either:
`scripts/bundle-demucs.sh` puts python-build-standalone's Python 3.12 in `Resources/demucs` with
demucs 4.1.0, mlx-audio-separator 0.1.20 and PyTorch 2.6.0 installed into it from
`packaging/macos/demucs-arm64.txt`, every file checked against its hash. demucs runs from macOS 11
and mlx-audio-separator, which is what the RoFormer runs through, from 14. It needs an Apple silicon
Mac to build, since it runs what it builds, and adds about 670 MB to the app and 170 MB to the disk
image. Intel Macs are not carried — PyTorch stopped publishing Intel Mac builds after 2.2 — and fall
back to a demucs or audio-separator of their own. Every binary inside it is signed on its own before
the app is, since `codesign --deep` does not look in `Resources`. Like the recogniser, a failed build
warns and leaves it out. Run the workflow by hand with **separate** ticked and it also separates a
few seconds with each, which fetches a gigabyte of models.

To run either window without packaging anything:

```sh
cargo run -p booth --release        # the library
cargo run -p booth-batch --release  # the batch tool
```

Files named on the command line are imported by Booth at startup, and start out selected in the
batch window. That is also how Finder's *Open With* hands over a selection.

### Signing

Without a Developer ID the app is ad-hoc signed: it runs on the machine that built it, and
Gatekeeper stops it anywhere else until you right-click and choose *Open*. With one, set the
environment and the script does the rest:

```sh
BOOTH_SIGN_IDENTITY="Developer ID Application: Your Name (TEAMID)" \
BOOTH_NOTARY_PROFILE=my-notary-profile \
    scripts/package-macos.sh
```

`.github/workflows/macos-app.yml` builds the same thing on a macOS runner and puts the disk image
on the release, three ways in: a release published from GitHub's own web interface, a tag pushed
from a shell (`v1.0` and `1.0` both count), or by hand from the Actions tab, where naming a tag
attaches the build to a release that is already out. That last one is the only way to fix a
release after the fact, since a tag that already exists is never pushed again.

The disk image and the bundle take their version from the tag rather than from `Cargo.toml`, so
two releases are two files you can tell apart. A suffix such as `-rc1` or `-nightly` names the disk
image and is left out of the bundle, where macOS takes nothing but digits and dots. A tag that is
not a version at all falls back to the manifest rather than building something that will not launch.

### What the batch window is, and is not

It is a front end, not a second implementation. Every option is the command-line tool's own
argument struct, filled in with the defaults clap would apply, and pressing the button calls the
same function the CLI calls. A default cannot drift between the two, and an option added to the
CLI without a control in the window is a compile error rather than a silent difference. The
command line that matches what you have set up is printed in the log when a job starts, so you can
run it once in the window and then copy the line into a script.

## The pictures

`scripts/screenshots.sh` re-takes every screenshot in these READMEs: it builds the window with
its layout-check hooks in, fills a scratch collection from
[`booth/examples/demo_library.rs`](booth/examples/demo_library.rs), and photographs the same
five screens. The collection is fixed, so two runs give two comparable pictures, and none of
it is anybody's music.

Worth doing whenever the window has moved — more than about 5% of the code changed since the
last time is a good sign it has.

## Tests

```sh
cargo test --workspace
```

`--workspace`, because a plain `cargo test` runs only Booth's own — the same reason a plain
`cargo build` builds only Booth. Everything is offline: what would talk to AcoustID or
MusicBrainz is `#[ignore]`d and run on purpose. `.github/workflows/ci.yml` runs the suite,
clippy with warnings as errors, and a format check on every pull request.

Two sets of tests are about drives in the field rather than drives in the abstract.
`proto/musicai/tests/field_reports.rs` turns bug reports against rekordbox and against other
tools that write these drives — a stale OneLibrary left beside a fresh legacy database, ratings
on the wrong scale, a playlist missing the tracks that failed — into claims about a drive this
writes. `proto/musicai/tests/speed.rs` times a drive being written, added to and read back; its
always-on half makes the structural claim by counting what a second write copies, and its
`#[ignore]`d half is the measurement `scripts/speed.sh` publishes to `site/speed.json`.

Each crate's README says what its own tests cover. The short version: the drive writer's output is
read back by [`rekordcrate`](https://github.com/Holzhaus/rekordcrate), a separate implementation
by other people, so a misunderstanding of the format cannot be symmetrical and invisible; and the
window is driven through its own accessibility tree, so its tests click real buttons.

## What this is not

It does not stream, it does not sync to a cloud, and it will not play out to a club by itself —
the deck in the window is for listening to what you are preparing. It is not affiliated with
AlphaTheta or Pioneer DJ, and the on-drive formats it writes were worked out from public research
and a lot of hexdumps, which [`docs/onelibrary.md`](docs/onelibrary.md) records in full, including
the parts that turned out to be wrong.

## License

The [Booth Public Source License](LICENSE): free to download, run and modify for personal,
educational and internal use, and free to redistribute through non-commercial and open-source
channels. Putting it inside a proprietary commercial product needs a separate licence from the
copyright holder. It is not an OSI-approved licence, so GitHub shows it as "Other".
