# Booth

A DJ library that prepares tracks and writes the drives a Pioneer/AlphaTheta
player reads. It is the interface described in
[`docs/rekordbox-replacement-spec.md`](../docs/rekordbox-replacement-spec.md),
built on the analysis and export code in the `booth-cli` crate next to it.

```
cargo run -p booth
```

Anything named on the command line is imported at startup, and files can be
dropped onto the window.

**The `._` files macOS leaves on a stick are not music, and are left out.** A
Mac writes one beside every file it touches on a FAT32 or exFAT drive or a
network share, named after it — `._Sirens.flac` beside `Sirens.flac` — so a
folder imported off such a drive used to bring a second, silent copy of every
track. A file whose name starts with `._` and which opens with the AppleDouble
mark (`00 05 16 07`), or is under 64 KiB, is skipped at import, from a rekordbox
library and by the command line, and any already in the collection are taken
out when the window opens. One that gets past all of that is taken out when the
list is about to show it or an analysis is about to read it. Whenever one comes
out of the collection, the file is deleted too if it is in the library folder or
on a drive plugged in from outside — a stick is where a Mac leaves them — and is
left alone anywhere else, which is somebody's own folder. The file is asked again
before it goes, so a track the collection only judged by its name and noted size
is not deleted on that. The line at the bottom of the window says which, where
it was met, and whether it was deleted. A real track that happens to be named
`._…` is megabytes, and is kept.

On Linux the audio output needs ALSA's headers at build time
(`apt install libasound2-dev`, or `alsa-lib-devel`). macOS and Windows need
nothing extra. Without a working output device the window still opens and does
everything else; the transport says `no audio out` instead.

On macOS, `scripts/package-macos.sh` builds this window into `Booth.app` — a
universal binary with the `booth-cli` command-line tool alongside it in the same
bundle, and a disk image to install it from. See the packaging section of the
[top-level README](../README.md#the-macos-app).

## One window

There are no modes. The search bar is across the top, the collection down the
left, the browser in the middle with the prep editor beneath it rather than in
place of it, the inspector on the right, and the drive dock along the bottom
where the delta is always visible.

![Booth](../docs/booth.png)

Every button, box, switch, menu and field says what it does when the pointer
rests on it, and how long it has to rest is a setting — zero for somebody
learning the window, a second and a half for somebody who knows it. A test reads
the source and fails on a control that has nothing to say, so one added later
cannot quietly arrive without it. `⌘,` opens Settings, which is where the
hover delay and the colour scheme live: eleven schemes out of editors, plus this
program's own. The eight hot-cue colours are not among them — those are written
into the cues and go on the drive, so a player lights its buttons with them.

**Any of the five sections can go to a window of its own** — the collection,
the browser, the prep editor, the inspector, the drive dock. The **Windows** menu
on the search bar sends one out and brings it back; so does closing the window it
went to, so nothing can be shut out of existence. Which ones are out is
remembered between runs, because which screen the waveform lives on is exactly
the sort of thing that is annoying to set twice. The log has always had a
window of its own and is listed in the same menu.

The search bar stays in the main window whatever else leaves, and it still
filters a list that has gone to another screen: it is the browser, and the two
being in different windows does not change that.

**Drag a panel's edge** to resize it, and it stays there — the size is written
to the settings when the drag ends and is what the panel opens at next time.
Only a drag changes it: a panel is drawn at exactly the size it was given and
its contents are clipped to that, so a long path in the inspector or a long
playlist name in the collection no longer widens the panel it is in, and
squeezing the window does not overwrite what you dragged to.

**The collection panel scrolls.** Forty playlists are more than any panel is
tall; they used to run off the bottom of the screen, and once panels began
clipping to their own rectangles they stopped being drawn at all. Scrolling is
what turns being clipped into being reached. A track can be dragged onto a
playlist that had to be scrolled to, the same as onto one that was already
showing.

**A playlist folder opens and closes with a click.** Folders start closed, and
each one is left as you had it the next time Booth opens. A closed folder is lit
while the list is showing a playlist inside it. Hold a dragged track over a
closed folder for half a second and it opens until the drag is over, so a track
can be dropped on a playlist inside.

## To review, and what to do next

**Nothing a lookup is unsure of changes anything until you say so, and you say
so when you choose to.** A fingerprint that disagrees with a tagged name, a
genre that would replace one, words a lyrics server found that may be another
pressing's, tags about to go into a file named nothing like them, a copier's
file name that could go back: each waits in **To review**, in the Collection
list, with its count in amber. Choosing it puts the inbox where the track list
was, with the prep editor still underneath, so the track a question is about
can be played before it is answered.

![The To review inbox](../docs/booth-review.png)

These used to be five sheets that opened over the window whenever a job came
back, and closing one threw its questions away. The inbox is written beside
the collection (`review.json`), so it can be left halfway, closed with
Booth, and picked up the next day exactly where it was. **Later** moves a
question after the rest rather than dropping it. Up and down move between
questions, Return gives the answer in amber, K keeps what is there and L puts
it off.

**Space, or the play button on a question, plays its track**, so a match can be
heard before it is answered. Where none of the answers is right, **Edit…**
opens the title, artist, album, year and genre to be typed. Saving answers a
match, naming or genre question with what was typed, and a typed name reaches
the file only as **Write tags to files** says.

Every question says where a yes lands — the collection only, or the file's
tags, a lyric file beside it, or the file's name — because "will this touch my
files?" is the thing a careful person wants to know first.

**Confidence and thresholds.** Matches, genres and found words carry a number:
the fingerprint's score, the model's activation (which is not a probability:
0.3 can be the model fairly sure of a style it rarely hears), and the share of
lines already heard off the track that turn up in the found words. Each of
those groups shows where its numbers sit, a line to set, and **Accept the N at
… or above**, which answers yes to each exactly as a click would. The tick
under it, or **Automatic approval** in Settings, turns that line into a
threshold for new results. All three start with none, matches included: a
threshold is a yes given in advance, and it is yours to give. A threshold
never overrules a name or genre somebody typed or chose, and a file's tags are
only ever written as **Write tags to files** says. Everything a threshold answers
is listed under **Applied automatically**, with what it replaced.

**A minimum to be asked at all.** **Hide the N below …**, beside the accept
button, stops showing a group's unsure ones, and new ones as unsure; **Show for
review** in Settings has the same line for each kind, missing files included.
All four start at showing everything. What is under the line is hidden rather
than thrown away: it is still in `review.json`, the group says how many there
are, and **Show them** brings them back. Hidden questions are left out of the
amber count and the Next line. Found words for a track nothing has been heard
off have no number to judge, so they are always shown. Automatic approval never
goes below the minimum: what is too unsure to show is too unsure to do.

**The Next line** above the list names the one thing that would help most —
tracks that need attention, saying how many of them a CDJ will refuse, then
suggestions waiting, then tracks with no grid,
then what the drive is missing — with its button, and the step after it in
grey. It only points: each button does what the button it stands in for does.

**Work goes on in the background.** The running jobs' line on the search bar
opens everything running and queued, and anything can be stopped or, if not yet
started, taken out.
When a job ends the bar says what it applied and what it left to review, with a
button to the inbox.

## The search bar is the browser

Every filter is text, which means every filter can be saved, pasted, and read.
A saved search *is* a smart playlist — there is no second concept and no rule
editor.

| Query | Finds |
| --- | --- |
| `bpm:124-128` | a tempo range; `bpm:128` finds a 128.02 grid |
| `key:8A` | that key exactly |
| `key:~8A` | anything on the wheel that would mix with it |
| `tag:peak` | a tag |
| `added:<14d` | added in the last fortnight (`d`, `w`, `m`, `y`) |
| `played:never` | bought and never touched |
| `-played:30d` | not played in the last month |
| `missing:grid` | unanalysed, or no beat could be found |
| `missing:stems` | no stem kit rendered yet |
| `missing:key` `missing:cues` `missing:tags` | likewise |
| `in:drive:SANDISK` | what is actually on the stick (a prefix is enough) |
| `in:playlist:peak` | in a playlist; `in:peak` means the same |
| `format:mp3 bitrate:<256` | files that will not survive the booth |
| `energy:>3` | the loud end of a crate |
| `dupes:title+artist` | duplicate groups to merge |
| `peverelist` | a bare word searches artist, title, album, genre and remixer |
| `artist:peverelist` | only the artist; `title:` and `album:` likewise |
| `genre:"tech house"` | only the genre; quotes hold several words together |
| `remixer:batu` | the remixer tag, or `(Batu Remix)` in the title |

Terms are combined with and. A leading `-` excludes. A term that does not parse
matches **nothing** and is struck through in red, rather than being ignored —
an ignored typo silently widens a search and looks like it worked.

## Editing

**Names.** The inspector's title, artist, album and year are editable. What
reaches the file itself is a setting with three levels:

- **never** — the collection keeps the names to itself.
- **only where the file is blank** (the default) — a fingerprint lookup that
  names an untagged file writes those names in; nothing already there is
  touched.
- **always** — every edit and every match rewrites the file's tags.

The middle one is the default because filling in a blank is not the same act as
overwriting somebody's answer. A lookup that identifies an untagged file has
found out something true about it, and leaving that only in the collection means
the file stays anonymous to every other program that opens it — while replacing
an artist somebody typed by hand is exactly the thing worth being careful about.

The genre the model hears goes through the same door. A file with no genre tag
gets it written in, at the middle level and above; a file whose tag already says
another genre waits in **To review**, like a fingerprint that disagrees with
the file's own names, and the collection takes whichever side you choose — the
file is only rewritten when you choose the model's. The one exception is a tag
that says exactly what the model said last time: that is Booth's own earlier
answer, and a new hearing replaces it without asking.

The inspector's **Write these into the file** always overwrites, whatever the
setting says: pressing it is somebody saying "these ones, now". FLAC, MP3, AIFF
and M4A — a WAV has nowhere to put them, and says so rather than appearing to
work.

An `.m4a` carries iTunes-style atoms, and the freeform ones go under
MusicBrainz Picard's names, so anything else that reads them finds them where
it looks. A file that will not parse says which kind of not-parsing it is — a
renamed download, a truncated file, or a protected purchase — rather than
"cannot tell what kind of file this is".

**Tags.** Free-form, and the collection's own — they never reach the drive, so
tagging a track does not queue a 40 MB rewrite. A tag already in use is offered
as one click, and a new one that differs only in case joins the existing tag
rather than starting a second one that queries miss.

## Choosing rows

The arrow keys walk the list. **Hold shift** and they take everything they pass;
**shift-click** a row takes everything between it and where you started;
**⌘-click** (control on Linux and Windows) adds or removes one row on its own;
and **⌘A** takes everything the query has left showing — everything showing
rather than the whole collection, because narrowing to what you want and then
taking all of it is what the search bar is for.

A range grows from an anchor, which is the last row picked plainly, so holding
shift and pressing down four times takes five rows and coming back up again
gives one of them back rather than leaving it behind.

**One selected row is not a selection.** It is where the cursor happens to be,
so the batch buttons still read "Analyse 40" and act on everything showing.
Pick two or more and they narrow to those, and the label beside the playlist
field changes to say so. Stem companions come along with their parents rather
than being picked on their own: a stem is not a thing to analyse or put on a
drive by itself.

## Doing one track at a time

Every batch job has a single-track twin. The prep editor under the waveform has
**Analyse**, **Identify**, **Make stems**, **Cue from lyrics**, **Cue from
vocals** and **Find lyrics** for whatever is selected, and right-clicking any
row offers the first five plus play, **Guess genre**, copy-into-library, copy the
path, and remove.

**Removing can be undone.** A removed track's file stays where it is, but its
cues, grid, tags and places in playlists go with it, and none of those can be
measured again. So **Undo** stands over the list for half a minute after a
track is removed or a playlist deleted, and puts it back as it was. Only the
last removal is kept, and only while Booth is open.

A job that has already been done says so: the button reads **Re-analyse** rather
than **Analyse**, because the honest answer to "will this take twenty minutes"
is different for a first pass and a re-run. Re-analysing is the same code path
as analysing — there is no separate re-do, which is how the two would come to
disagree.

**Long work does not hold up the track in front of you, or the quick answers.**
The work is split into four queues by how long each piece of it takes, and they
run side by side:

- **The track in hand** — decoding it for the deck, drawing its waveform,
  measuring its stems' loudness, measuring its grid again. One worker, of its
  own, so a track can be auditioned, its cues moved and its grid corrected while
  a batch of stems renders. Measured here on four cores, with an analysis keeping
  every one of them busy, a five-minute record decoded in 0.9 s, the same as with
  nothing else running.
- **Quick work** — lyrics from a server, the genre, tags looked up or written,
  the iTunes Store, an import, a check that the files are there. Three workers,
  and always first: their threads keep their normal priority while every other
  queue's run at a lower one, so when both want every core the quick work gets
  them.
- **Long work** — analysis, conversion, levelling, words heard off a stem, a
  search for missing files, a sync, a drive copied. Two workers, so a sync does
  not wait all night for an analysis of the collection.
- **Stems** — separation, alone, one track at a time.

Each job also gets threads of its own to spread its tracks over. When every job
shared one set, a genre lookup started during an analysis of the collection
waited for the analysis to run out of tracks: measured on four cores, 1.8 s for
work that takes 13 ms with threads of its own.

Two jobs that would trip over each other do not run at once: tags are not
written into a file an analysis is reading, a drive is not read while it is being
written, a stem is not listened to while it is being rendered again. The one
that would wait does, and the work behind it in its queue goes ahead.

The search bar's line names the job that has been going longest and counts the
rest; it opens the list of everything running and waiting, each with its own
Stop or Remove. The per-track buttons — **Re-analyse**, **Make stems** and the
rest — stay pressable while work runs, and what they ask for waits its turn in
its queue. The one thing held back is a stem whose kit is being rendered at that
moment: it is not drawn or played until the kit lands, because its file is still
being written.

**How fast it has been here is measured, and the worker counts follow from
that.** Three quick workers and two long ones are reasoned defaults; the right
numbers depend on the machine. While Booth runs it times every frame (split by
the part of the window that took it, and by whether background work was
running), keeps the frames slow enough to notice with what was running at the
time, and for every job how long it waited for a worker, how long it ran, and
how long a track took with its queue to itself against shared. **Performance…**,
in Settings or the list of running work, shows all of it, lets the quick and
long counts be changed, and suggests a change with its reason when the numbers
argue for one — two long jobs at once finishing no sooner than one after the
other, say. A suggestion is a button; nothing changes until it is pressed. The
numbers stay on the computer, in `performance.json` beside the settings, and
**Copy as text** is the only way they leave it.

**The rules the hot cues are chosen by can be changed**, in Settings under Hot
cues. Booth's own are the default. Two others come with it, both one cue a
phrase, and any number can be written in plain English: "A on the main drop. H
is a 4 bar loop on the last phrase. Fill the rest with phrases, but skip the
intro." Under each, Booth says how it read it, which words it didn't
understand, and where the buttons would go on the selected track. Choosing one
moves no cues until a track is next cued or analysed, and cues from rekordbox or
set by hand stay even then. **Replace hot cues**, on the selected track, swaps
them for the ruleset's, and **Put hot cues back** undoes it. The whole of it is
section 13 of [`docs/cue-rules.md`](../docs/cue-rules.md).

**Each button on the batch strip has a ▾ beside it, with Only new and Redo
all.** The button itself does the tracks that need it, and says how many; *Redo
all* does everything showing, whatever it has been through. Holding shift is
the shortcut for the second, and turns the labels round to say so: Analyse
becomes Re-analyse, Make stems becomes Remake stems. The strip opens with what
it will act on, *All 9 shown* or *3 selected*. That is what to reach for when what one of them
produces has changed — a new waveform, a different grid, a better recogniser —
and every track in the collection is holding an answer from the old code.
Without it a track that has been through a job is simply not counted, and a
collection that has had everything done to it reads *All have stems*.

It used to be shift alone, which nothing on screen said until the pointer had
rested on a button.
The search bar still decides what the batch is, so narrowing the list narrows
the work — and so does picking tracks out, which is most of what a selection is
for. **Check files** offers *Size and tags* or *Every byte* instead: a check is
always done over, so there is nothing for it to skip.

Right-clicking does not move the selection, and the menu names the track it will
act on. A stem companion offers only play and copy-path: it is a file its parent
owns, and analysing it separately would put a second answer beside the one it
inherited.

## Playing

Double-click a row, or press **space**, to hear the selected track. Clicking the
waveform moves the playhead and takes playback with it; pressing a cue jumps
both. That is the point of having a deck at all — a cue placed by eye is a
guess, and the ear is what says whether it is on the beat.

**Switching between a track and its stems keeps your place.** Pick the acapella
while the track is playing and it comes in where the track had got to, still
running; go back to the original, or across to the drums, and the same. That is
what the comparison is for — is the vocal clean through the drop, is the groove
still there without it — and a comparison you have to re-cue by hand is not one
anybody makes twice. Paused, the playhead still moves across so pressing play
picks up there, without starting a sound nobody asked for. It works from the
arrow keys as well as the pointer, since an open kit's stems sit directly under
their parent in the list.

Between two different records nothing carries: the new one starts at its own
beginning rather than at wherever the last one's playhead happened to be.

One deck, and it audition only: no pitch, no sync, no mixing. The track is
decoded whole in the background so that seeking anywhere is instant, which is
what checking cues is made of. A file whose rate differs from the output
device's is resampled on the way out.

**Cues.** Click the waveform to put the playhead somewhere, then press an empty
cue button to place a cue there. A full button jumps the playhead to it;
shift-click clears it; dragging its line on the waveform moves it. Everything is
snapped on the way in — hot cues to the beat, the memory cue to the bar, because
starting a track mid-bar is a different mistake from starting it four
milliseconds early. A track with no grid can still be marked up: the cue is what
you are sure of.

**A hot cue can be a loop**, and its button reads `G↻`. Pressing it plays the
loop over and over, as a CDJ does, until **L** or the **↻** on the transport
leaves it; either one goes back in. A jump to somewhere outside the loop leaves
it too. Right-click a hot cue to make it a loop of 1, 2, 4 or 8 bars, counted on
the grid, or to take the loop off. It goes on the drive as a loop.

**4 and 8, on the transport, start a loop of that many beats** at the beat
nearest the deck. In a loop, 4 halves it and 8 doubles it, whichever button
started it. The loop that is running is shaded on the waveform. Starting one
needs a grid; halving and doubling do not.

**A hot cue set while a loop is running saves the loop**, from the loop's start
rather than the playhead. While a hot loop plays, 4 and 8 change the length
saved on its cue as well as the loop on the deck, and there is no undo: the
other button puts it back.

**A cue is taken hold of by the end it hangs from**: a hot cue from the top
third of the waveform, a memory cue from the bottom third, and in the middle
either, the hot cue first. The lines run nearly the full height, so a
section's marker and its button on the same bar are one line, and grabbing it
took the memory cue, which comes first in the list. **A cue named for the words is renamed
for where it lands**: dragged onto another line it is called by that line, and
dragged along its own it is called from the word it is now on — "closer now"
for a cue moved past "hold me" — which is what pressing it plays. A memory
cue keeps its verse number on the same line and takes the number a line
already has. Nothing keeps a time for every word, so which word is an
estimate: the line's words spread over the singing measured inside it, by how
long each is written. A cue named for the arrangement, "drop", or for nothing,
keeps its name, and so does one dragged to where nothing is sung.

**Resting on a block says what that section is and why.** Not all five at once
— a strip that explained every name would be a paragraph nobody reads, and the
question somebody actually has is "why is that bit a break". So it gives the
name, the bar count, the rule that produced it, and how the busyness those rules
are about is measured: onset strength with the bottom of the spectrum counted
twice, averaged over the section and placed in the track's own quietest-to-
loudest range. Everything is relative to the record, because one that never
takes its drums out still has a quietest part and that part is its breakdown.
The rules live beside the function that applies them, so an explanation cannot
outlive the rule; a section renamed by hand says it was named by hand rather
than quoting a rule nothing measured.

**The phrase strip is editable.** A detector working from onset strength gets a
good many boundaries right and some plainly wrong, and a wrong one is worth
less than none — it is a lie about where the drop is, on the strip a player
draws. So **drag a boundary** to move it, snapped to the bar like the memory
cue: a section that starts three beats into a bar is a section in the wrong
place however carefully it was dragged. The cues marking that section go with
it, the hot cue called `drop` and the memory cue called `Drop 1 · 32 bars`,
whose bar count is said again for its new length and for the section before;
a cue named for what is sung there stays with the singing, and Start, which the
bars are counted from, stays where it is. **Right-click a block** to rename it —
every name is offered, not just the ones the track already uses, because a menu
listing only what is there cannot correct anything — or to **split** it where
the pointer is, or **join** it to the one before. Splitting is how a boundary
the detector missed gets put in; joining is how one it invented is taken away.

Both halves of a split keep the name until one is given another: a split says
the boundary was missed, not that the name was wrong. A boundary cannot be
dragged over its neighbour, and a section too short to have two halves is not
split at all rather than split into a sliver.

**Each block says how long it runs for** — `BREAK 16`, `BUILD 8` — because a
DJ builds in eights and sixteens, and seeing that a breakdown is the usual
length is the difference between reading the strip and counting the bars. The
number is the count of red bar marks under the block, taken off the same grid
the picture draws rather than worked out again from the tempo: two answers to
one question come apart, and it showed as a section labelled sixteen with
fifteen marks under it. A boundary dragged into the middle
of a bar loses that bar rather than rounding up to it, which is what the marks
show too.

The strip scrolls as well as edits: away from a boundary, dragging moves the
view with the pointer, and what was under your finger stays under it. At full
width there is nowhere to scroll to, so nothing moves.

Cue times, names and the track's names all go through the drive delta, so an
edit shows as *changed* on the next sync — except a cue's name, which the player
never sees.

## Identifying tracks

Analysis also fingerprints each track and asks AcoustID and MusicBrainz what it
is, filling in names the file does not carry. AcoustID needs a key, and Booth
carries its own — an application's key, which names the program and not the
person, as MusicBrainz Picard carries its own — so it works with nothing set,
in the app and in a build from source alike. A key of your own, free from
[acoustid.org](https://acoustid.org/new-application), in Settings or as
`ACOUSTID_API_KEY`, comes first, and counts against your own allowance rather
than everybody's.

What happens to a match depends on how sure it is and on what the track already
claims:

- **No names of its own** — applied at or above the threshold, if you have set
  one, otherwise asked.
- **Named off its file name** — a file name is a guess, so a match at or above
  the threshold, if you have set one, replaces it.
- **Named from the file's own tags** — that is somebody's answer already, so a
  disagreement is always a question, at any confidence.
- **Agrees with what is there** — nothing to ask; the album and year get filled
  in if they were missing.
- **Below 50%** — never offered at all.

The threshold is under **Answer without asking** in Settings, and starts off:
being wrong here renames somebody's records without them noticing, so until you
set one every match is asked about. 90% is where the slider starts when you
tick it. Questions wait in **To review** showing
both sides and the score. Answering one changes the collection only — never a
file, unless you have turned on the tag write-back.

### What the path says

A file's own path is evidence, and usually good evidence.
`Peverelist/Tessellations/02 - Roll With The Punches.flac` names the artist,
the release, the track number and the title, in a layout that has been the same
since people started keeping music in folders. So it is read: at import, for
the fields the tags leave empty, and at identification, where it does two
things a fingerprint cannot.

- **AcoustID has never heard of it.** Which is the normal state of affairs for
  a white label, a promo, an edit, a bootleg — most of what is actually played.
  There is no match to weigh, and a strongly structured path is then the best
  evidence on the disk. It is taken, and the log says so.
- **AcoustID says something else.** A fingerprint is about the audio and a path
  is about what somebody filed it as, so a confident disagreement between them
  is a question rather than something to settle by rule — an edit filed under
  the original's name, or a fingerprint that landed on the wrong pressing. The
  question shows both answers and a **Use the path** button beside **Use this**.

A path is only acted on when it names both an artist and a title from
somewhere that means one. Folders that are a filing system rather than a name —
`Music`, `Downloads`, `FLAC`, `320`, `Various Artists`, `CD2` — are never taken
for an artist, a hyphen inside a word stays inside it (`Re-Up`, `Jean-Michel`),
a leading `02 - ` is a track number, and `(www.somewhere.com)` is trimmed off.
Nothing read off a path ever overwrites what the file's own tags say.

### Before writing tags into a file

Tagging is the one thing here that writes to your files, so it has a check of
its own: if a file's name has almost nothing in common with the names about to
go into it, the write is held back and put to you first. `track04.mp3` about to
become *Peverelist — Roll With The Punches* is the shape of a fingerprint that
found the wrong record, and forty of those is a bad afternoon. A file named
after the title alone passes — plenty are — and so does one whose name differs
only in case and punctuation.

Lookups are paced to what the two services ask for (three a second, and one a
second respectively). That pacing is theirs and is not adjustable: getting
somebody's address blocked would be real harm.

### Update tags

Files get retagged in other programs, and names get tidied up here. **Update
tags** reads the files again and lays the two beside each other wherever they
differ, with an answer to pick for each track: **Use the file's**, **Write to
the file**, or **Leave both**. Nothing changes on either side until **Apply**,
which says how many tracks and how many files it is about to change.

Right-click a row for **Update tags…**, which takes the
whole selection when the row is part of one, or for **Update tags in this
folder…**, which takes every track in the collection that is in that folder or
under it.

It covers the artist, title, album, remixer, year and genre. A blank on one
side never blanks the other. **All of them** has a button for each answer; the
one that writes to files leaves out any track whose names look wrong for its
file, which are marked in amber and picked one at a time.

### Files retagged while Booth was not looking

A track is also read back when its row comes onto the screen, and what the file
has changed since is taken without asking. The rest is not: a name typed in
Booth usually goes only into a file that had none, so a file that says something
else is often just a file that was never told. What each file said is kept with
its track, and only a tag that differs from *that* is news.

The first time a track is seen this way there is nothing to compare with, so
blanks are filled and nothing is replaced. **Update tags** shows the rest.
Every name taken is written to the log with what it was before.

## Keeping a local copy

A file played from a download folder, a network share or someone else's stick is
a file that can be gone on the night. So when music is reached for — imported,
analysed, separated — anything outside the library folder is **copied in by
default**.

A copy is a copy: the original is never moved or deleted. A file already in the
library is left alone, re-importing a folder does not double it, and a different
file that happens to share a name gets a suffix rather than overwriting
anything.

Settings (bottom left) has the three choices — copy, ask each time, or leave
everything where it is — along with the library folder itself, the stems folder,
and whether editing a name also rewrites the file. Tracks added before you
changed any of it can be brought in from there, or one at a time from the
inspector.

## What the columns mean

Artist, Title, Length, BPM, Key, Energy, Genre, Stems, Location. **Click a heading to
sort by it**; click again to reverse. Names start forwards, measurements start at the
loud end, and the choice is remembered between runs.

**A playlist opens in its own order.** A set is put together in an order, so in
a playlist a **#** column comes first, giving each track's place in it, and the
list is sorted by it whatever the collection is sorted by. Clicking another
heading sorts that playlist by it, and it stays so — opened again, or after a
restart — until its **#** is clicked, which puts it back in its own order. Each
playlist keeps its own, renaming one takes its sort with it, and the
collection's sort is left as it was. The collection has no order of its own, so
the **#** column is not laid out there.

The header stays put when the list is scrolled, and it is where the columns are
worked. **Drag a boundary between two headings** to resize the column on its
left. The room comes from the columns of names to its right (Artist, Title,
Genre, Location), nearest first, and the numbers in between slide along at the
width they had. **Double-click a boundary** to make the column as wide as the
longest thing in it. **Right-click the header** for which columns there are at
all: every column is listed whether it is showing or not, so one turned
off can be turned back on, and **Reset to default** puts the whole lot back.
The last column cannot be turned off — the menu to undo it lives on the header.

Widths and which columns are on are remembered between runs, alongside the sort
and the panel sizes. The list always fills the window: the numbers keep their
width, because half a tempo is a different tempo, and the names share what is
left in proportion. When that would cut the names too short to tell apart,
Stems is left out first, then Location, Genre, Energy, Length and Key, until the
list is wider. The right-click menu marks those **(no room)**, so one that is
waiting for space does not look like one you turned off. The Missing list always
keeps Location.

A length comes from the file's header until the track is analysed, which
measures it. A few files do not say, and show a dash until then.

A track with nothing in the column always sorts last, whichever way round — an
ungridded track is not slower than every other track, and reversing a sort must
not bury the ones still to be worked on. Keys sort around the wheel rather than
alphabetically, so 9A comes before 11B and the column is worth reading.

**Stems fold away under the track they came from.** A record with a rendered
kit has an arrow at the front of its line; the kit starts closed, and clicking
the arrow, or pressing → with the record selected, shows its stems indented
beneath it. Clicking the arrow does not select the record, so the deck stays on
whatever it was playing. ← closes the kit again, from the record or from any of
its stems; closed from a stem, the cursor goes to the record the way a click on
it would, so a deck that was playing the acapella plays the record from the
same moment rather than going on playing a line nobody can see. Every kit is
closed again when the window next opens: three more lines for every record with stems
is mostly stems, in a crate that has been through the separator.

Open, the stems stay under the track in every sort, and exist only when all
three stem files are on disk. **They play**:
double-click an acapella and you hear the vocal stem. An instrumental is the
melody and drum stems summed as it loads, because the separator writes parts and
never a mix of some of them — there is no single file to point at, and playing
one of the two would be an instrumental missing half of itself.

The Location column and the right-click **copy the file path** on a companion
name its stems rather than its parent's file: a row that names somebody else's
path is worse than one that names none.

## The energy meter

Five blocks, a rank rather than a measurement: what it has to do is sort a crate
so the tools are at one end and the peak-time records at the other. It is taken
from the onset density of the loudest fifteen seconds of the track — the peak,
because what decides where a record sits in a crate is how hard it goes at its
best, not how much of it is intro.

Measured off the frames rather than off the detected sections, so a track with
no grid still gets one: not knowing where the bars are is no reason to claim not
to know how busy it is. Everything above 16 kHz is left out, because it is the
first thing a lossy codec throws away and counting it would score the same
record lower as an MP3 than as a FLAC — a fact about the file, not the music.
An empty meter means nothing was measured, which is not the same as the quietest
possible record.

The five thresholds are a calibration table, and the raw figure is shown beside
the rank in the inspector (`3/5 · 0.072`) and logged for every analysis. If a
library comes out lopsided, that number is the evidence for moving them.

Location is the whole path, shortened at `~`. When the column is too narrow it
is trimmed at the **end**, so the drive or folder a file came from is the part
that survives; resting the pointer on the row shows all of it. A file that is
not there has its location in **red**, and **Missing** in the sidebar lists every
track like that.

## Colours

Eleven schemes, in Settings: this program's own, and ten of the ones people
already stare at all day in an editor — **gruvbox**, **solarized**,
**nord**, **dracula**, **monokai**, **tokyonight**, **catppuccin**,
**everforest**, **onedark** and **papercolor**. A DJ who has spent ten years in
gruvbox should not have to learn a second set of colours to read a waveform.

Each is given as the eleven numbers its own documentation publishes — a ground,
a raised ground, a rule, text, a dim, and six accents — and the roles this
window draws in are filled from those. Nothing is invented except where a
scheme genuinely has no colour for a role: dracula has no blue, so its purple
stands in, which is what its own interface does.

The names in the picker are written in each scheme's own accent, so the list is
a sample rather than eleven words. Every scheme is checked by a test for a
readable gap between its text and its ground, a dim that is dimmer than the text
but still visible, and a phrase name that can be read on every phrase block —
which matters because **papercolor** is light, and a fixed dark ink would be a
guess at what half those blocks say.

**Two things are deliberately not themed.** The eight **hot cue colours** are
written into the cues and go on the drive, so they are data: a player lights its
buttons with them, and repainting them would change somebody's stick and mark
every track as changed on the next sync. And the waveform's **red/green/blue
bands** are the convention every other program draws frequency in — a scheme
that recoloured them would be a picture that no longer means what every other
picture means.

## Where you are in a track

The transport reads `12.3 · -172`: bar 12, beat 3, with 172 bars left. Bars and
beats both count from one, the way a DJ counts out loud — `1.1 1.2 1.3 1.4 2.1`
— and it fits in the width a timecode would take. The elapsed half is a
position and the remaining half is a count, so they are deliberately written
differently: printing both as `12.3` would invite reading a remainder as a
place in the track. The clock is on the hover.

Settings switches the whole thing to beats. A track with no grid has no bars to
count in, so it shows the clock instead of inventing a position.

## Zooming the waveform

The wheel zooms about the pointer — what you were looking at stays where it is
rather than sliding off while you chase it. Shift, or a sideways wheel, pans.
The phrase strip underneath goes through the same zoom, so a block stays under
the music it names; grab it away from a boundary and drag to scroll the view.
**Show whole track** next to the waveform modes, or **esc**, goes back to the whole track.

It used to draw the whole track at every zoom and carry the window as a box
over itself, which made it a map but put the drop's block nowhere near the
drop as soon as you zoomed in. A strip that lines up with the picture is worth
more than a map of a track you can already see the whole of at full width.

While something is playing, the view follows the playhead — but only once the
playhead has actually left it. Recentring every frame would be a scrolling
waveform, which is a different instrument; what is wanted here is that the thing
you zoomed in on does not vanish while you listen to it.

Only a **running** playhead pulls the view, and never while the pointer is
down. A parked one is not going anywhere, and pulling the view back to it
anyway undid every scroll on the frame after it was made — which showed up as
a phrase strip that stuttered and never got more than a few points from
wherever the playhead was sitting.

The picture is cached at the scrolling resolution — 150 columns a second, the
same detail the player draws from — rather than as a fixed 1,200 columns for the
whole track. At a normal window it is the same picture either way, because a
pixel takes the peak of whatever it covers; the difference is that zooming in
has something to find. It costs about 135 kB a track, against 30 MB for its
stems. Zooming stops where the picture runs out: past about one stored column
per two pixels it would be stretching rather than revealing, and a staircase
drawn confidently invites placing a cue against an edge that is not there.

## How tall the waveform draws

The picture is scaled against the track's own loudest content before anything
is drawn, so it says how a record is put together rather than how hot it was
mastered. Without that a modern master is a solid block: the height curve ran
out of room near the top and a drop, a build and a breakdown all drew at full
height, which is a waveform with the arrangement taken out of it.

**The height is a weighted blend of the bands, not the peak of the signal** —
0.6 low, 0.3 mid, 0.1 high. A modern master is limited, and limiting is
precisely the business of making the peak the same from moment to moment:
measured column by column across one loud section of one, the peak has a
spread of 0.00. It is a straight line, and no scaling or curve-bending recovers
a shape from a straight line, which is why a loud track drew as a solid block
however its gain was worked out. Through the same section the mid band, the
high band and the overall RMS sit at 0.04 to 0.07; the low band is at 0.36. On
a limited record the kick is the one thing still moving, and it is what a
waveform is read for, so it leads.

The other two still carry the level, which is what stops this being a bass
meter: a breakdown that takes the drums out but keeps a loud pad draws at about
a third of full height rather than the tenth the low band alone would give it.
It looks thinner than a section with the drums in, which is the useful part —
a passage with no kick in it *should*.

Two scales, though, not one. How tall a column is drawn and what it is made of
do not live on the same scale — the blend sits below any single band — so one
gain cannot serve both: set from the blend it drives the band bytes past the
top of their range, and set from the bands it leaves the height using a third
of the display. The colours are ratios between bands and do not care either way.

**The scrolling waveform and the overviews are scaled separately**, because
they are two different measurements of the same track. A scrolling column is a
peak; an overview column is a second of audio averaged, and on anything with
transients in it that sits well below the peaks. One reference cannot serve
both: worked out on the averages and applied to the peaks it comes out about
twice too large, and every hit flattens against the top until the picture is a
solid block. That is what it did.

For the scrolling waveform the reference is the 99th percentile rather than the
maximum: a single freak column — one clap that clips on an otherwise quiet
record — would otherwise set it, and the whole picture would be drawn against a
moment nobody is looking for. Not the loudest twentieth, though. That was the
setting when the height was a raw peak, and on a limited master half the track
sits within a hair of the peak, so the 95th percentile falls *inside* the
loudest passage and draws its median at 29 of 31 with the kicks clipped off
above it. Measured on one, 0.99 doubles the movement visible inside a loud
section and drops that median to 23, which is where a kick has somewhere to go.

For the overviews it is the maximum, because a second of audio averaged is not
something a single clap can carry, so the outlier a percentile guards against
cannot arise there. One overview reference across all three of them, so the
strip under the deck and the small picture in a browse list agree.

A very quiet transfer is lifted, up to thirty decibels, which is more than any
real recording needs and short of what it takes to make a noise floor look like
music.

One gain for the whole track and every band in it: the height of a column says
how loud that moment is, and the ratios between the bands are what the colour
is made of, so scaling them apart would wreck both. The consequence to know is
that the picture no longer says anything about how loud one record is against
another — it is about the shape of the one you are looking at. The loudness
figures in the columns are what answers the other question.

The overview pictures — the strip under the deck on a player, and the small one
in a browse list — average a window of about a second, wider than the spacing
between their columns, so consecutive columns overlap. At twelve hundred
columns a whole track, one column is a third of a second, which is less than a
beat at any tempo anybody plays: windows that merely touch each other resolve
individual kick drums and draw a comb whose spacing is the sampling rather than
the music. A second spans a beat at every tempo, so what is left is how much is
going on, which is the arrangement and what an overview is for. A drop's edge
blurs across about three columns of twelve hundred, which is the price of the
rest and not visible.

The scrolling waveform is not summarised that way. Its columns are a
hundred-and-fiftieth of a second, a kick drum is several of them wide, and the
peak is the right measurement at that size — which is exactly why it needs a
reference of its own rather than the overview's.

The same measurement makes the pictures on the drive, so what is on screen
while prepping is what will be on the CDJ's screen.

**The grid marks the downbeat red and the other three beats white**, which is
what a player draws and therefore what a DJ reads without having to think about
it. One colour for all four made the one indistinguishable from the rest at a
glance, which is the one thing a beat grid exists to show.

### Why a grid holds up

A grid is only worth anything if two players reading it agree, and the one
thing that stops them is a tempo that will not hold still. Measured on a
metronomic 128 BPM click track, what used to go on a drive was a grid whose
beats sat 441 to 477 ms apart and whose tempo alternated between **126.05 and
129.03 BPM** — neither of them 128. A 174 BPM track came out at 172.41.

Three things were wrong, and all three were about reading a tempo off numbers
that arrive quantised.

**A grid was accepted as steady only if every beat sat on the fitted line.**
The line itself was right — 128.000 BPM, with half the beats within 2.6 ms of
it — but one mistracked beat in six hundred sat 30 ms off, which was past the
tolerance, so the whole track kept its tracked times. Now the question is
whether *most* beats are on the line: nine in ten within one analysis frame,
which is the resolution the beats arrive at. The outliers are then left out and
the line fitted again, so one bad beat cannot drag the tempo either. A record
that really does bend leaves the line by hundreds of milliseconds and still
keeps its own beats.

**The tempo at each beat came from the gap to the next one.** Beat times are
stored to the millisecond, so at 128 BPM the gaps alternate 468 and 469 and the
tempo alternates 128.21 and 127.93. It is now read off a line fitted through
the thirteen beats around it, which averages the quantisation away.

**A line fitted through a whole track can start before the track does**, and
that beat was clamped to zero — one beat off the grid at the one place every
player parks. Beats before the start are dropped now, and the downbeat moves
with them.

What goes on a drive today, for the same click tracks: one exact tempo (128.00,
127.30, 174.00), gaps that differ by a millisecond because that is the unit
they are stored in, and **no drift at all** over five minutes, where there used
to be 28 to 36 ms. A record that speeds up from 124 to 127 is still written
speeding up, beat for beat.

### On the kick, all the way through

Click tracks hide two faults that real records do not, and both put every bar
line in the wrong place.

**The beats went on the hats.** The tracker followed onsets summed across the
whole spectrum, where a hat's hiss fills a thousand bins and a kick a dozen.
With a kick on every beat and an open hat on every off-beat sixteen times
quieter, every beat landed on the hat. On 25 CC records from archive.org, more
than a quarter of the beats sat half a beat off on twelve, and on two
(Orquidea, Prova) all or nearly all of them. The beats are now placed by the
low band as well, which hears the kick and not the hat; the tempo is still
read from the whole spectrum, since how often the music pushes is the same
either way.

**The beats wandered in a breakdown.** With no kick to follow, the tracker
follows whatever is there — a bassline on the off-beat, a riff in threes — and
comes out a beat or half a beat from where it went in. Then the grid was not
straightened at all, because its beats no longer lay on a line: three of the
25 were. A record made in a sequencer is at one tempo whatever its breakdown
does, so now the whole record is folded onto one beat — every onset added into
its step of the beat, over a fine range of tempos, the sharpest fold winning —
and the grid is written from that, provided the beats heard on it pass the
same test for bowing that the tracker's always did. A record whose tempo
really moves still fails it, and keeps the tracker's beats as before.

On the same 25: 22 now have a straight grid on the kick, 20 of them at a whole
number of BPM to within a hundredth — 125.000, 124.000, 140.000 — which is
what a sequencer writes. Two have no steady beat for it to find and one, a
hard techno record whose kick is a rumble, folds but does not pass, and those
three are gridded as they were.

### How fast it goes

The tempo was the most periodic lag of the onsets, and on a record with a
rhythm in threes over the four that is a lag in threes. VogelAudio's bass stab
every beat and a half put it at 86.67 BPM where the record is at 130, and
Phobos's every three quarter-beats at 130.65 where it is at 98. Nothing later
looks further than a frame from that lag, so every bar line was off.

Under a real beat the half-beat repeats as well, and above it the half-bar and
the bar. A lag in threes has three quarter-beats and a bar and a half around
it, where a bar of four has little. So each candidate is now scored together
with those levels. The levels choose the grid, but not which octave of it: a
lag twice as long has the same levels bar one, and that question is left to
the lean towards 120 BPM, as before.

This was measured against two trackers that are not Booth's, madmom and
Essentia (see `scripts/reference`), on 41 CC records. Twenty-three of those
were picked for the genres where the octave is in question. The two agree on
35, and Booth now has the same tempo on 28 of them, up from 24. Six of the
seven it misses are the octave: hip hop read at double, drum and bass and
half-time records read at half. The seventh reads 120 as 80. The octave is a
convention as much as a measurement, which is what the `÷2` and `×2` below
are for, and where the genre model or the file's tag knows it, the genre:
see [The genre model](#the-genre-model).

### Which beat is the one

The downbeat was the beat of four the kick hit hardest, which is no answer at
all on a record with a kick on every beat: on eight of eighteen CC records the
winner led by 1 or 2 per cent, and every bar line, phrase and cue sat a beat or
three out on whichever it picked. On a four-on-the-floor record it is the rest
that differs between the beats of a bar, so the rest is read now:

- **The backbeat.** A clap or snare is on the 2 and the 4. Where one pair of
  alternate beats has clearly more onset between 1 and 5 kHz than the other —
  1.23 to 2.42 times, on the records with one, against at most 1.14 on those
  without — the 1 is on the other pair.
- **The harmony.** The bass note and the chord change on the 1. How far each
  moves across every beat is measured, and of the beats the backbeat left, the
  one where they move most is the harmony's choice.
- **The kick** still has its say, and where it is surer than the harmony it
  decides: a kick only on the 1 places the bar as it always did, and a broken
  beat like MALA's, whose kick leads by ten times, is read off its kick.

There is no rekordbox grid or listening behind these records yet, so the
reference is the arrangement itself: where each record adds and takes away its
parts, which a club record does on bar lines and mostly a whole phrase apart,
checked against its backbeat. On the eleven records where those agree, the kick
alone put the bar right on six and this puts it right on all eleven. On a
record where neither the backbeat nor the harmony says much it is still a
guess, and the analysis log says so; the fix controls below are for those.

### Correcting a grid by hand

A tracker is right about most records and wrong about a few, and the few are
not random. It reads hip hop at double, drum and bass and half-time records
at half (less often where the genre is known), and on a record where nothing
marks the bar — a kick on every beat, no
clap, a chord held for minutes — the one is a guess. None of that is fixed by
analysing again — the same audio gives the same answer — and all of it is a
press or two for somebody looking at the waveform.

**Fix grid**, beside the grid reading, opens the controls:

| | |
|---|---|
| `÷2` `×2` | Halve or double the tempo. 174 read as 348, or 140 read as 70. |
| **Move grid** ⏪ ◀ ▶ ⏩ | Slide the whole grid earlier or later — four milliseconds a nudge, forty a shove. |
| **Put beat at playhead** | Slide the grid until a beat lands on the playhead, keeping the tempo and which beat of the bar it is. |
| **Make this beat 1** | Call the beat nearest the playhead a downbeat. Moves no beat at all. |

The last two are two different corrections and they are deliberately separate.
Sliding the grid is for lines that are not on the kicks; setting the one is for
lines that are, under bars that start in the wrong place. Doing both at once is
how a grid that was nearly right comes out a beat off, so the buttons that need
a position are disabled until there is a playhead to act on rather than
guessing at the middle of the track.

**The cues are not moved.** A grid correction is a statement about the bar
lines, not about the moments: a fix for a tempo that quietly threw away the cue
set would be a fix nobody could afford to press. Re-cue from the words or the
arrangement afterwards if the moments moved too.

### What the collection keeps of a grid

An even grid is a tempo and a downbeat, and that is all the collection stores
for one: thousands of beat times saying what two numbers already say belong in
the analysis file on the drive, not in the library. The picture rebuilds the
rest, winding back to the head of the track in whole **bars** from the
downbeat. Winding back a beat at a time put beat one on whichever beat happened
to land nearest the top of the track, and the bar marks, the bar number in the
transport and the length on a phrase block then all counted from an offbeat:
right on a track that starts on the one, and three beats out on one that does
not.

**A grid that bends is kept beat for beat.** A live take, a disco record, or
one somebody bent by hand on a player is a grid no tempo can put back, and it
is usually the only copy of that work — rebuilding it from a tempo on the way
back out would hand the drive a flattened version of what the drive gave us.
Which it is gets decided on the way in, by asking whether an even grid through
the two ends misses any beat by more than five milliseconds. Five, because an
even grid rounded to whole milliseconds is already off by up to one (the
analyser here measures 0.85 ms across three minutes) and five is far below the
point where a beat sounds like it is somewhere else. A grid that speeds up and
comes back is caught by the bulge in the middle rather than passed for landing
in the right place.

**The drive gets every beat either way.** A CDJ reads beats, not tempos, so the
`PQTZ` section is always a full per-beat list with a bar position and a tempo
against each one — an even grid is written out beat by beat from its tempo, and
a bent one beat by beat from what was kept. No database column changes: the
OneLibrary `content` row carries `bpmx100` and points at the analysis file, and
the grid has always lived in the file.

**Where the one is has a field of its own.** Saying "the one is here" and
saying "start the track here" are two things a DJ does and rarely means the
other, so the grid's downbeat is no longer read off the memory cue. A
collection written before that field existed still phases off the cue, which is
where the phase used to come from.

Everything that crosses between a moment in the track and a place on the panel
goes through the zoom: the columns, the cue flags, the playhead, the grid, where
a click lands, and where a cue is grabbed. They did not all, and the ones that
did not were fine at full width and wrong by the width of the panel as soon as
you zoomed in — a cue drawn in one place and picked up in another, and a grid
that stayed put while the music moved out from under it.

**A stem row draws its own waveform.** An acapella is a different sound from the
record it came from, and a picture of the mix under the acapella's name is a
picture of something that is not playing. Everything else a stem row shows stays
the record's — the grid, the cues, the phrases, the key — because those are
properties of the record and a cue that did not line up with the one on the
track would be worse than no cue at all. The waveform is the one thing that
belongs to the file rather than to the record.

Analysing a record draws its stems with it, so a crate that has just been
prepared is prepared — waiting to click on each acapella in turn is not the same
thing. Rendering a kit does the same as soon as the stems exist.

A cached picture records what it is a picture of: the files it was drawn from,
and what they looked like. The cache is keyed by row, and without that note a
row whose audio changed underneath it goes on showing the old picture for ever
with nothing saying so. Two ways that happens — a kit rendered again, and the
bug this note was added for, where a stem row was drawn from its parent's mix
and the mix's picture was filed under the stem's name. A picture that cannot
vouch for itself is drawn again, which is what heals a library full of acapellas
showing the record. A file that cannot be reached is a different matter: nothing
can be said either way, and a row whose drive has been unplugged is better
showing the last picture of it than an empty strip that reads as silence.

## Colouring the waveform

**Red is the bass, green the mid-range, blue the treble** — the convention every
other DJ program draws waveforms in, and the one the EQ colour charts a DJ has
already learned are drawn from. It is not an arbitrary choice: with the three
bands on the three channels, a column made of two of them lands on the secondary
that names the pair.

| in the column | comes out |
| --- | --- |
| bass alone | red — baseline, intro, outro |
| bass + mid | yellow — melodic baseline, bridge |
| mid alone | green — vocals, melodies |
| mid + treble | cyan — vocals, verse |
| treble alone | blue — hi-hats, buildup |
| bass + treble | magenta — the beat |
| all three | white — the chorus |

Nothing cancels, because no two primaries sit opposite each other. That was the
fault this replaced: the palette was blue bass and amber mid, which *are*
opposite, so a column holding both — most music — cancelled to grey. A body with
a strong bass and a breakdown with none came out at hue 36.0 and hue 35.8, the
same colour for the two passages a DJ most needs to tell apart. The same two
columns now land 25 degrees apart, and a kick against a lead is a clean 120 —
the full distance between two primaries.

The same three numbers go into the analysis files, so the picture on screen and
the picture on the deck are the same picture. They had drifted apart, and the
comment claiming they had not was out of date by a release.

Brightness is deliberately left out of the colour. The height of the column is
already the loudness, and a colour that said it again would leave a quiet
breakdown too dark to read for the sake of repeating something the shape has
already shown.

The levels are also undone before they are mixed. They are stored bent by the
curve that makes heights readable, and it flattens the bands against each other
on the way — a column that is plainly a kick reads 0.95 low against 0.71 mid
through it. A colour is a set of proportions, so it has to be worked out on the
amplitudes the curve was applied to. And the sharpening that decides how much
the quieter bands may tint the mix went from three to two: at three the leading
band took so much of it that nothing could tint anything, and every column came
out the colour of whichever band led — the mid, nearly always.

Three modes, on the right of the cue row, remembered between runs:

- **bands** — low, mid and high stacked in their own colours, tallest first so
  the shorter ones land on top. Easiest for finding the kick, because the low
  band is drawn on its own.
- **colour** — one shape, hue added from the frequency content: bass red,
  mid-range green, treble blue, per the table above. What the player draws, so
  it is the one to prep against.
- **stems** — one shape, hue from which stem is loudest: vocals rose, melody
  teal, drums amber. Needs a rendered kit, and measures the stem files
  themselves — a band split can say where the bass is, and only a separation can
  say where the *voice* is. Without a kit it falls back to frequency rather than
  drawing nothing.

## Separator

Two choices in Settings, **demucs** by default:

- **demucs** — three stems from one program. **Booth.app carries it** on
  Apple silicon: demucs 4.1.0 with PyTorch 2.6.0 in a Python of its own, at
  `Booth.app/Contents/Resources/demucs`, so nothing needs installing. Its
  model is fetched once, **after asking**: see *The separators' models* below. Intel
  Macs are not carried: PyTorch stopped
  publishing Intel Mac builds after 2.2, and demucs 4.1.0 needs `sphn`, which
  publishes nothing for them. There, and in a build from source, it is
  `pipx install demucs` (with `pipx inject demucs numpy`, which it forgets to
  depend on), found on the path.
- **RoFormer** — `audio-separator`'s BS-RoFormer for the voice, and its demucs
  for the rest. The band-split RoFormers separate a voice about three decibels
  cleaner than the Demucs family, which is the difference between a stem that is
  quiet between the lines and one that is not — and the words are read against
  that quiet (see *Cues from the words*). About twice the work, and slow
  without a GPU or Apple Silicon. On Apple silicon with macOS 14 **Booth.app
  carries what it needs**: `mlx-audio-separator`, a port of `audio-separator` to
  Apple's MLX, in the same Python as demucs. Elsewhere either program will do
  and is found by either name — on the path, or where pipx, uv and Homebrew put
  things, which an app opened from the Finder does not have on its path:
  `pipx install --python python3.12 "audio-separator[cpu]"` — under Python 3.12
  or 3.13, not 3.14, which the beartype it pins predates — and ffmpeg, which it
  shells out to; or, on Apple silicon, `pipx install --python python3.12
  "mlx-audio-separator[convert]"`, which needs no ffmpeg. Installed somewhere
  else, or to use one of your own rather than Booth's, give its path in Settings
  with RoFormer chosen: the program, or a folder with it in. Settings says which
  one will run, and a path that leads nowhere is an error rather than a reason
  to run another. Its models
  are about 540 MB, fetched once, **after asking**, into
  `~/.cache/booth/models/audio-separator/booth/`: see *The separators' models* below.
  Measured on the test
  record, its vocal stem is silent — zero — wherever nobody sings, and the
  words read off the record cut by it came back line for line.

Changing the choice renders nothing again on its own:
a kit already on disk stays, and **Remake stems** is what asks for a new one. On the
command line it is `--backend demucs|roformer|dsp`.


### The separators' models

demucs needs its model's weights to separate anything, and would fetch them
itself on the first separation: 84 MB for `htdemucs`, which **standard**
uses, and four files of 84 MB for `htdemucs_ft`, which **high** uses, from
Meta's server. Nobody was asked, and demucs's own download bars arrived
through the separation's progress, which jumped about while they did.

So **Booth asks first.** The first separation on a machine without the
weights — from **Make stems**, **Cue from vocals**, or a playlist being cued — stops at a
sheet saying which model, how big, from where, and where it goes, and nothing
is fetched or separated until it is answered. *Download* fetches it and
starts the separations waiting on it once it is in; *Not now*, or Escape,
fetches nothing and separates nothing. Separations asked for while the sheet
is up, or while the model is coming down, wait with the first rather than
asking again.

Booth fetches the files itself, the way it fetches the recogniser's: carried
on from where an interrupted download stopped, and each checked against the
SHA-256 measured when the catalogue was written (demucs publishes only the
eight hex digits in each name, which every file starts with). They go where
demucs looks, `~/.cache/torch/hub/checkpoints` (or `$TORCH_HOME/hub/checkpoints`
where that is set), so a demucs that fetched them before is not asked about
again, and any other program on the machine that runs demucs finds them too.
demucs 4.1.0 looks on the Hugging Face hub before it looks there, and would
fetch the same model again from it, so once the files are in Booth runs it
with the hub switched off.
Where there is no demucs to run at all — an Intel Mac without one installed —
nothing is asked, and the separation says demucs is missing, as it always has.

**The voice's model is Resurrection, with one setting corrected.** The config
published beside it, which `audio-separator` and `mlx-audio-separator` both use,
has the wrong hop between spectra, and run that way it drops the low end of the
voice: about 4 to 6 dB worse on real songs than run with the right one. Booth
keeps its own copy of the config, and so a folder of its own.

**The RoFormer is asked about the same way.** It needs two models: 205 MB for
the voice, from audio-separator's own GitHub release, and the same
demucs weights for the rest. Booth fetches both into
`~/.cache/booth/models/audio-separator/booth/` and checks them, so its program
finds them there and fetches nothing but the line that names demucs's parts. demucs's weights are not fetched twice: ones already
there for demucs are used, and only the voice's model is asked about. The
voice's model is community-trained and comes without a stated licence, which
the sheet says, and which is a reason it is fetched from where its author put
it and not carried in the app.

Only the app asks. `booth-cli` and the batch window leave each separator to
fetch its own models the first time it runs.

### The Downloads window

**Every download comes down in a window of its own**, beside the main one:
the separators' models, the recogniser's weights, the genre model. It says how far
each has got, file by file where there are several, from where and into
where, and what follows when it is in; a download can be stopped from it,
keeping what has come down to carry on next time.

Nothing waits on it. A download is minutes to half an hour, and a sheet in
front of the library for that long would be a library that cannot be used, so
the window is separate and shutting it stops nothing. While anything is
coming down the bar at the top says **↓ downloading** and how far, and
pressing that opens the window again. Downloads run side by side, each on a
thread of its own and beside the job queue rather than in it, so neither an
analysis nor another download waits on one.

## Stem quality

Two choices in Settings, **high** by default:

- **high** — `htdemucs_ft` with two shifts. Four specialist models rather than
  one, each run twice more at small offsets and averaged: roughly eight times
  the work of demucs' own defaults, and noticeably cleaner.
- **standard** — `htdemucs`, no shifts. Demucs' own defaults.

A kit is rendered once and then played for years, so the slow one is the
default; the fast one is for a first pass over a whole library. On the command
line it is `--quality high|standard`, and `--demucs-model` / `--demucs-shifts`
still override whichever it picked. With the RoFormer separator the same choice
picks the demucs that splits the rest.

## Where stems go

**Beside the track** by default — `Sirens.flac` yields `Sirens-vocals.mp3` in
the same folder. A kit belongs to one record, so keeping it next to that record
means copying the folder takes the stems with it, every other tool sees them,
and there is no second place to remember to back up.

The alternative is one folder for all of them, which is the case for a library
on a small disk and stems on a big one. Both places are searched whichever is
set, so changing the setting never makes a rendered kit disappear — it is
minutes of work a track, and a preference must not look like a delete.

## Normalize volume

Off until Settings says otherwise, because both ways of doing it write files.
**Re-encode** makes a new FLAC beside the track, and beside each of its stems,
and the collection follows them; the originals are never written to. **Tags
only** leaves the audio alone and writes ReplayGain, which no CDJ reads.

**Volume level** is where tracks end up, from −9 to −24 LUFS and −18 until it is
moved. Run **Normalize volume** again at another level and the tracks already
normalized move to it, stems included, in the same files. Every track that moved
is written again the next time its drive is.

A track with high peaks may stay quieter than a loud level. The gain stops where
its peaks reach −1 dBTP, because Booth never limits or compresses music to win
the rest. How many did is said when the run ends, and the inspector shows what
each one measures.

A kit moves by one gain, so the balance between its stems is kept, and to where
the track ended up rather than by the track's own gain: the stems are measured
playing together, which is what puts right a kit cut before its track was first
normalized.

## Cues from the words

**Cue from lyrics** and **Cue from vocals**, on the batch strip and on a row,
set a track's hot cues
and markers from what is sung on it as well as from how loud it gets.

The rules they follow are written down, numbered, in
[docs/cue-rules.md](../docs/cue-rules.md). That file is the specification: where
it and the code disagree, the code is wrong, and a change to how cues are chosen
starts as a change to a rule there. What follows is why the rules are what they
are, and what was measured to settle them.

A cue placed by energy can only ever find the loud part. That is worth having —
the drop is where most mixes turn — but the moment a DJ actually reaches for is
usually the line the crowd sings, and a hook and the verse before it are the same
loudness, the same instruments and the same key. Nothing in a spectrum tells them
apart. The words do.

**There are two ways to get the words' times**, and the choice is seconds
against minutes a track:

- **Cue from lyrics** cues from the times a lyric file gives each
  line, as they are. Words the track already has written down and timed are
  used as they stand; otherwise the file beside the track is read, or a lyrics
  server is asked. Nothing is rendered and nothing is listened to, so a crate
  with lyric files is cued in the time a separation takes to start. A synced
  file's times were set against one release of the record, and are trusted
  anyway: checking them against this one is what the other button is for.
  Where no file is found, the track is cued from whatever words it has, and
  from its arrangement where it has none, and Booth says so.
- **Cue from vocals** times every line by when its words are heard
  sung. The lyric file is looked for the same way, the vocal stem is rendered
  where there is none, and the recogniser is run with a time for every word —
  every time, even where the words are already known, because when they are
  sung on *this* pressing is the one thing a lyric file cannot say. The
  file's words are kept, and each line starts where the first of its words
  that was heard starts.

Neither touches a cue you set: one placed, moved, named, coloured or looped by
hand, saved on a player, or brought from rekordbox stays as it is, and the new
ones go in round it. Finding lyrics on its own changes no cues at all.

Both then cue by the same rules; the only difference is where each line's time
comes from. Cue from vocals, once it has looked for a lyric file, is three steps, and
the third is where Cue from lyrics starts:

1. **Render the vocal stem**, if there is not one. A recogniser handed a club
   record whole transcribes the kick drum, and the stem is what says where on
   the record the singing is. This is the expensive step — minutes a track — and
   it is the same separation the **Make stems** button runs, so a track that already
   has a kit skips straight past it.
2. **Read the record where the stem is singing**, with whichever Whisper is
   installed. The stem is the voice, so where it is loud is where the singing
   is, and those stretches of the record — with a third of a second either side,
   so no line loses its first consonant — are what the recogniser hears, end to
   end, with a short silence between them. Not the stem itself: a separated
   voice carries the separator's scars, and a recogniser hears them as
   syllables. On the published benchmark of whole songs, Whisper read no better
   off separated vocals than off the mix (22.9 against 23.0 percent of words
   wrong), and cutting the mix where the vocals were loud is what brought it to
   20.4, the best open result against that benchmark. What comes back is timed
   lines, put back on the record's clock. This wants a stem that is quiet
   between the lines, which a separator's is and the built-in separator's is
   not — its bleed carries the kick — so with the built-in separator the whole
   record is read, which still measured better than reading its stem.
3. **Find what repeats.** Lines that say the same thing are grouped — loosely,
   because a recogniser writes the same sung phrase four slightly different ways
   and matching word-for-word would count a hook sung eight times as eight
   different lines. The group with the most separate airings is the hook.

**Words somebody wrote down are read as lines.** A lyric file — looked up, found
beside the track, or typed in — is a person's, worded the same each time a line
comes round and broken where the song breaks, so its repeats are found three
ways, each only where the one before found nothing:

- **Whole lines, word for word.** Matched loosely, as heard lines are, two
  different lines a few words apart come back as one: *Praise You*'s "I have to
  praise you" and "I have to praise you like I should" were one line sung
  twenty-six times, and *Like a Prayer*'s "just like a prayer, your voice can
  take me there" took in "your voice can take me there, just like a prayer".
  Whole lines repeated in eighteen of nineteen lyric files measured on LRCLIB.
- **The pieces between its punctuation.** The nineteenth was *Bohemian
  Rhapsody*, where no line comes round whole, but "any way the wind blows" does
  — once before a comma and once in brackets — and so does "nothing really
  matters".
- **Runs of words**, longest first and three words or more. Two words two lines
  have in common are grammar: on the files measured, "way the", "to me".

A piece or a run is cued where its line starts — a lyric file times lines, not
words, and a cue at the start of the line a phrase is in plays into it — and
the lines with none of them in are the lines sung once. Words a recogniser heard
are read as before, and so are words read before where they came from was
recorded.

**One cue per line, not one per airing.** A hook sung six times was six cues
saying the same thing — a player that could jump to one moment of the record,
with the drops and the breakdowns pushed out of the set entirely. Every line is
marked every time it is sung, and **a line has one button at most**: eight
buttons for a live remix want eight different places to go. Cues are valuable,
so a line on one button is never used for another. Where the main drop or the
main break plays into a line — an airing of it starting from a beat before the
button to two bars after — that button keeps its letter and says the line, and
the line's other airings are markers. It used to be that D gave way to the hook
three seconds after it and was left empty, and the hook took A as well: two
buttons, or one and a gap, for one place in the record. A, C and the line role
in E and F then take the lines in order of how often each comes round, skipping
the ones B and D have: see the letters below.

Around them go **where the singing starts** and **the start of every phrase** the
arrangement analysis found — intro, build, break, drop, outro.

**A to D mean the same on every record.** A hand that has learnt where the
drop is on one record reaches for the same pad on the next, so the first four
letters are kept for four things a DJ remixing live reaches for. B and D are
left empty on a record that has none of it rather than given to something else,
which would put the hand on the wrong moment. A and C, the two lines, are
filled from E and F's roles on a record without the lines for them — see below:

- **A, the hook**, sung outside a drop — the line the room sings, where the
  least is playing under it, so that it can be laid over another record. The
  hook is the line that comes round most, unless one that comes round sings
  the title: then that one is, however often another comes round, because a
  record is named after its hook far more often than after anything else in
  it. The title is matched without its mix, its version or who it features,
  as the line or inside it — "Praise You" in "I have to praise you like I
  should" — and the account under the cues says when it decided the hook.
  Where B or D already plays into the hook, A is the next most repeated line.
- **B, the main break**, the longest of the record's breaks, and of those
  about as long (within two bars), the latest: the breakdown the record builds
  to, where a second record has the most time to be laid over. Never a break
  of two bars or less, which is a fill; on a record with no other, B is left
  empty, and a break that short is a marker rather than any button.
- **C, the second line**, the next line the record repeats after A's that no
  other button has, on whichever of its airings places best: the second line
  the room sings, to lay over another record as the hook is. Ties go as they do
  for the hook, to the longer line and then the earlier. It used to be the hook
  again, sung in a drop, which put one line under two of the four.

**A or C with no line for it takes a build, then an instrumental stretch.** On
a record with no line left for A or C, the first two of E and F's roles that are
not lines stand in, A first: a build before a drop, then an instrumental
stretch of eight bars or more. Each fills one letter at most, so a record with
a build and no stretch has the build on A and C empty; a record with one line
that comes round has it on A and the build on C. A stand-in keeps its own name
and colour — A says "build", not a line — and gives way to any of the four
proper within two bars of it, because a build a bar before the main drop is
the drop's place. The intro and the outro never stand in. The other way was to
keep A and C empty, so that A was the hook or nothing on every record; that was
asked, and lost (docs/cue-rules.md 11.19).
- **D, the main drop**, the biggest: the drop that climbs furthest out of the
  stretch before it, of those that play harder than the record does on
  average, in the part of the record its genre puts the main drop in — before
  halfway for drum and bass and dubstep, after the first third for everything
  else. A record where nothing there does both has the first drop after its
  breakdown that is louder than its average, and one with no breakdown the drop
  with the most energy in it.

**A stays off the start of the record** unless its line sings the title and is
sung nowhere else. A line sung again later has A on the later airing.

**G and H are loops**, two bars long: H on the first two bars of the record's
last phrase, G on the phrase before it. Where the record ends on an outro, both
move back a phrase. A record with one phrase has H and leaves G empty.

E and F are the rest, in time order, filled by what a set needs next: a build
before a drop, to ride into it; an instrumental stretch of eight bars or more,
to lay another record's vocal over; and the next most repeated line no other
button has. A role nothing on the record fills is skipped, whatever buttons the
roles leave go to the rest by worth — a third drop before a second break, the
intro, the outro — and the lines sung once go last, spread over the record.
The way in and the way out, which used to be roles of their own, are in that
worth order now rather than ahead of it: with the main drop and break on B and
D, the intro and outro were the buttons least reached for. An instrumental,
with no hook, gives A and C to a build and a stretch where it has them, and E
and F to its other sections.

**The main drop and the main break are found by how much each bar plays**, not
by what the arrangement analysis called its sections. The arrangement can miss
a section — on one record whose chorus came back after its break it found an
intro, the break and an outro, and nothing where the chorus returned — and D on
every record cannot rest on a name that can be missing. So the bars are measured
again, off the three-band picture every track already has: how loud each bar is,
and how hard its low end hits, together. A drop is eight bars or more in the top
half of the record's own range, bridging a bar or two with the kick taken out; a
break is what lies between two drops, if it lasts as long, so the intro and the
outro are not breaks. The names then only say where a section starts: a drop
the energy finds within two bars of a section is that section, and one with no
section near it is cued where its first bar is.

Both halves of the measure are needed. A pad held through a breakdown is nearly
as loud as the drop either side — on a record made for the measurement, 3 dB
under, and in the picture, which scales each band on its own, louder — and
hi-hats on their own are nearly as busy as a drop, counted by onsets. What a
drop has that neither has is the kick. On that made record, sixteen bars of
hats, a drop, a pad breakdown, a louder drop with a lead and sixteen bars of
hats, this finds both drops, the one after the breakdown as D, and the
breakdown as B, where loudness alone read the breakdown as the drop and onsets
alone read the hats as drops too. The command line and the app read the same
picture, so they agree on D.

**D is the biggest drop, not the loudest.** A club record is mastered so that
its drops play about as hard as each other, and which one measures a hair
louder is not something the record decided. Read that way, of eighteen records
from archive.org, D landed on bar one of an intro with its drums already in, on
the drop before a 33-bar breakdown rather than the one after it (by 0.96
against 0.95), on a drop before the breakdown by 0.93 against 0.91, and on a
stretch whose drums were barely in. What the record does decide is where it
holds back, and how far the drop out of that climbs: D is the drop that plays
the most times harder than the eight bars before it. It has to climb at least
one and a half times to count. Of 31 records, the drops out of a stretch that
held back climbed 1.8 to 33 times, and the loud stretches of records that never
hold back, which still read as drops, 0.99 to 1.45.

It also has to play harder than the record does on average, intro and outro
and breaks and all. A climb is measured against whatever came before it, and a
stretch out of near-silence climbs a long way without being loud: a drop
softer than the record on the whole is not the part of it a set is built round.
Of the 31 records' drops, four were at or below their record's average, and
none of them was the biggest drop where it was looked for. The one that had
been D was on Get Free: an eight-bar stretch at 0.83 of the average straight
after the breakdown, which the drop after the breakdown was before this, with
33 bars at 1.17 coming in sixteen seconds later.

Not the first drop after the breakdown, which is what D was before. That is a
place in the arrangement rather than how hard a drop hits, and on the records
here it is often not the biggest: on one, the drop out of a 32-bar breakdown
climbs 2.35 times and the one out of an eight-bar break later, with the drums
taken out, 2.94. Measured against the whole breakdown rather than its last
eight bars, the first climbs less still.

Where nothing climbs far enough, D is still the drop after the breakdown — the
first after it that is louder than the record's average — and with no breakdown
the drop with the most energy, because a record that never holds back still has
its loud part. A breakdown is the main break when it is
quieter than every drop; one that is not — read with the drum stem, a stretch
with the drums out and the synths at full can be — is a dip between two loud
stretches, and the record is treated as having no breakdown.

**The genre says where the main drop falls.** Drum and bass and dubstep put
their drop after an intro of a phrase or more, and the drop after the breakdown
halfway through is the same drop again, often with less above it: for those, D
is the biggest drop before halfway, and of two within a tenth of each other the
earlier. House, techno, trance and the rest build to theirs, the intro's first
drop being the groove setting out: D is the biggest after the first third, and
of two as big the later. A trance breakdown takes the drums out and keeps the
melody, so for trance a drop the drums drop out before — the bars before it
keeping a third of its kick or less — is taken over a bigger one the kick
played through. The genre is the file's tag, or the one the genre model heard;
a record with neither is read as house and techno are. Breakbeat, which the
genre table files beside dubstep, is read as house: the two progressive breaks
records here are built that way.

**A record with stems is read with its drum stem too.** The kick is the half
of the measure a mix can fake: a bassline plucked through a breakdown rises in
the low band the way a kick does, and a breakdown of loud synths is as loud as
the drops round it, so either reads as part of one long drop. In the drum stem
nothing but the drums can sound like drums, so eight bars or more with them out,
between bars with them in, is a break whatever the mix is doing, and a drop the
mix found is cut where one runs through it. Only the breaks come from the stem:
which drop is D, and which break is B, is still the mix's to say, because the
drums of an intro and of two drops are often the same loop. A record whose drums
play in fewer than half its bars — they come in bursts, or there are hardly any
— has no groove for them to drop out of, and is read from the mix alone.

Measured on nine records. On a made one with a bassline rolling under its
break, the mix found one drop from bar 45 to 96 with D inside the break; with
the drum stem, the break at 48 and D at 64, where they were made. Of four club
records from archive.org, three came out exactly as the mix read them, and the
fourth gained a break where its drums leave a rolling bassline alone, with D
and B where they were. Of three more experimental ones, two had drums in too
few bars to be asked, and on the third the drum stem found a 24-bar breakdown
of synths that the mix had read as drop, and moved D from bar 58, inside it, to
97, where the drums come back. **Re-analyse**, or cue from the words either
way, after a kit is rendered for this to apply: a track's cues are not changed when its kit
lands.

**No two buttons closer than two bars.** Pressed, the earlier of two buttons
that close is at the later before a hand could reach for it, so a set with two
of them covers seven places with eight buttons. Between A to D and the rest, the
letter keeps its button; between two of A to D, A, then D, then B, then C; and
between two of the rest, the earlier — it plays into the later, and the later
does not play into it. The other is left a marker, and its button goes to
whatever is next in line, or stays empty if it was one of A to D: a hook sung a
bar before the main drop is A, and D is left empty rather than a bar from it.
Measured in the grid's own beats, so a track with no grid has no bars to
measure and the rule does not apply.

**A line inside another line has no button of its own.** "Praise you" and "I
have to praise you like I should" on two buttons is two buttons for one set of
words: pressed, the longer plays the shorter. So the longer keeps its button
and the shorter's goes to whatever is next in line, its airings staying
markers. Compared as words, not letters — "me" is not inside "home" — and only
between buttons the words put there: a drop a line landed on is a button for
the drop. Where the shorter is the hook, the longer line is the hook's button
from then on, so it is the one on A.

**The hook always has a button**: A, or B or D where one of them plays into it.
Against the hook, it is the other that goes, so a verse line or a drop a bar
before the hook is a marker and the hook is cued. Nor is the hook left off on a
record that opens on it, as a hot cue where the memory cue already is otherwise
would be.

**A track that repeats nothing still comes back cued.** A rap, a live take, a
record with one verse and no chorus has no hook and no refrains, and its lines
are what it has, so they fill the spare buttons — spread through the record's
running time rather than taken from the front, because four cues in the first
ninety seconds map a verse and not a track. Spread by time, not along the list
of them: a record whose one-off lines are all in its first verse came back with
three buttons on the first twenty seconds that way. What nothing was found for
stays empty: an empty button says "nothing here" and a made-up one says the
wrong thing in a booth.

Two moments that land on top of each other become one cue, and it keeps the
words: a drop that is also where a line falls says which line.

**Where a word cue goes.** A hot cue is pressed live, in time with another
deck, so it wants to be on the one; and it must never fall inside a word,
because a cue that clips its own first syllable is one nobody presses twice.
Those two pull against each other on a line that starts a beat and a half into
its bar, and they are settled in this order: on the bar line before the line,
where the line starts within half a beat of it and nothing is sung between the
two; on that bar line anyway, where the longer way in is clear of singing, so
that pressed on another deck's one the words arrive in phrase; on the beat
before the line, where that beat is not inside the line before; and failing all
three, on the line's own start, off the grid — but only where the stem measured
singing starting there. A line sung straight on from the one before, in one
unbroken stretch of singing, has a time that is a lyric file's or the
recogniser's estimate, and trusted to the millisecond an estimate a word or two
late cues the line a couple of words in. That line is cued on the beat before
its time instead: a beat early plays the tail of the line before and then the
whole line, where late loses the beginning, which is the thing being cued. An
airing whose start was measured is preferred to one whose start was estimated.
Markers stay on the beat before
the words they mark, because a marker is for reading the words where they are
sung. The half-beat was reasoned from one record and is there to be set from
the measurements above.

**Which airing gets the button.** A line the track comes back to used to be
cued where it first landed, whatever that first landing was like. The button
now goes to the airing that places best by the order above; between airings
that place alike, to the one on a phrase boundary, eight bars from the start of
its section or four; and between those, to the earliest. The first airing keeps
its marker. A chorus that starts on a pickup the first time round often starts
clean the fourth, and the fourth is the one worth a button.

The first two rungs count as one here. A line that comes in on beat three, cued
on the one before it with nothing sung between, is as good a button as a line
that comes in on the one: pressed on another deck's one, the words arrive where
the record put them. Ranking the line that starts on the bar line above it sent
the button to whichever airing happened to start nearest a bar line, which is a
property of the singer's phrasing rather than of the record, and passed over
the airing that opens the chorus.

**The room between the words.** The longest stretch with nothing sung — eight
bars or more between one line and the next, read off the stem — gets a button
at its bar line, or at the first four-bar boundary after the singing stops
where that still leaves the eight, so that a vocal laid over it from the button
lands in phrase. The intro and the outro are not it; they have cues of their
own. The marker says how long it is: `Instrumental · 20 bars`. Only a track
whose words have been read has one, because that is when the stem was measured.

Two things it will not do. **An ad-lib is not a hook**: a line needs at least two
words, because "yeah" is the most repeated thing in half the vocal stems ever
recorded and marks nothing. And **a recogniser stuck in a loop does not invent
one**: airings less than four seconds apart are one airing, which is true of a
chorus that sings its line twice over and true of Whisper emitting "thanks for
watching" forty times over a breakdown.

### Looking the words up

Before anything is listened to, the words are asked for: a lyric file beside
the track first, and then [lrclib.net](https://lrclib.net), which is free, needs
no key and times its lyrics line by line. For Cue from lyrics that is the whole
of it. For Cue from vocals, words that come back are what the recogniser times rather
than words it has to guess at, and a record marked as an instrumental saves a
separation and a recogniser pass. Most of a crate of white labels is not there,
and a miss costs a request and nothing else.

**A server that keeps failing is left alone for the rest of the batch.** Each
failed lookup has already been tried four times, waiting at least as long as
the server's `Retry-After` asked and up to a third longer at random; lrclib's
documentation says a client must, and that one that does not may be banned for
a while. After three failures in a row the batch stops asking that server: the
next one in the list is asked instead, and once none is left the rest of the
tracks go without, which the log says once rather than once a track. On 31
October 2026 lrclib.net turned away every lookup it had not cached for over ten
minutes, and a batch asking through that asked four times for every track. A
server asking to be left alone for more than a minute is not waited for: that
lookup fails, and counts towards the three.

**Other servers.** No other lyrics service is free, keyless and timed. The
libraries that fetch timed lyrics from NetEase, Megalobiz or Musixmatch do it by
scraping them, Musixmatch only with a user's token, and list in their own
READMEs the ones that have stopped working. What there is instead is
lrclib.net itself, twice over: its server is open source
([tranxuanthang/lrclib](https://github.com/tranxuanthang/lrclib), MIT), and its
whole database is published as one SQLite file at
[lrclib.net/db-dumps](https://lrclib.net/db-dumps), 45.9 GiB gzipped on 30
October 2026. Run on that, the server is a mirror that answers the lookup Booth
makes with lrclib.net's own code — the same path and parameters, the same shape
of answer, the same 404 for a track it does not have — so it goes in the list
like any other server:

1. Download the dump. It is one file; `curl -C - -O
   https://db-dumps.lrclib.net/<the name the page gives>` picks up where it left
   off if the connection drops. Unpack it with `gunzip`, which needs room for
   the unpacked file beside the packed one while it works.
2. Run lrclib's server on it. From a checkout of its repository, `podman build
   -t lrclib-oss -f Dockerfile .` (or `docker build`), then put the unpacked
   file in a folder as `db.sqlite3` and `podman run -d -v <that
   folder>:/data -p 3300:3300 lrclib-oss`. Or, with Rust installed, `cargo run
   --release -- serve --database <the file>`. It listens on port 3300, over
   plain HTTP.
3. List it in **Settings → Words**, before lrclib.net to ask the mirror first —
   `nas.local:3300, https://lrclib.net` — or after it, to ask the mirror only
   when lrclib.net fails. `BOOTH_LYRICS_SERVERS` takes the same list.

A miss is an answer, so the next server is asked only when one fails: a track
the mirror has never heard of is not asked of lrclib.net as well, which would
double the requests for every white label. The dump is a snapshot, so the
mirror first misses what has been added to lrclib.net since; lrclib.net first
misses nothing, and leaves the mirror for the days lrclib.net is busy.

### Where the words really were

Whisper's timing on a stem is not to be taken at face value, and it is wrong in
a specific way: **it anchors its first segment at zero however much silence
comes before the first word.** Measured on a file shaped like a stem — speech, a
long gap, more speech — the first phrase came back 4 seconds early and the
second within a tenth of a second. Varying the lead-in moved the first error
with it exactly: a second of silence, a second of error; six seconds, six.

A vocal stem is the worst possible input for that, because a stem *is* mostly
silence. The whole instrumental intro reads as nothing, the hook is usually
inside that first segment, and so the cue for the line the crowd sings landed
seconds before anybody sang it.

So the lines are put where the singing is. The stem is the voice, so where a
phrase begins is not something to take anybody's word for — it is the loudest
thing in the file. Each line moves back to the start of the phrase it lands
inside, or forward to the next one if it lands in a silence. On the measurement
above that puts both phrases within 4 ms of the truth, and the back-to-the-start
half is what stops a cue clipping its own first word.

Reading the record cut to where the stem is singing takes most of that error
away before it is made: the recogniser's zero is now a third of a second before
the first sung stretch rather than the start of the record. The lines are still
put where the singing is afterwards, by the same rule, against the same
measurement of the stem.

Words a lyrics server has only as text are the other way round: right, and
without times. Cue from vocals reads those for their times — the stem goes through the
recogniser, and what it heard lends its times to the written lines,
word by word, the way the karaoke tools make a timed lyric out of a database
entry and a transcript. The written words stay; the recogniser's are forgotten,
because on the published benchmarks a recogniser gets a third of sung words
wrong and a lyrics database gets them right, and when a line is sung is the one
thing the recogniser knows that nobody wrote down. Where the two agree about too
few words to say the heard times are these words' times, what was heard is
taken instead and the log says so. The same happens to lines typed in by hand
without times.

**Each heard word has a time of its own.** A recogniser's line is a segment, and
a segment can be half a minute of a verse: written lines timed by it used to
spread the segment's words evenly across it, which on a rap verse with pauses
in it is seconds from where they were sung. whisper.cpp times every token, and
those times are where the words start — on its own sample, behind six seconds
of silence and read through the cut, the first word came back at 6.32 s where
its sound starts at 6.33, and the words after the two long pauses at 9.32 and
14.19 where theirs start at 9.29 and 14.19. A written line now takes the time of
the first of its words that was heard. Read whole, without the cut, the same
words came back seconds early, the way the first segment does, so a stem read
whole lends its lines and not its words.

**A stretch of a lyric file stamped alike was never timed.** A file came back
from a server with seventeen lines at `[00:03.52]` across the first half-minute
and the hook among them, and the hook's button went to 3.5 s where it is sung
at 7. A line with the time of the line before is now a time it is sung and not
a place it lands, so nothing is cued there; Cue from vocals times such a stretch by ear
like words with no times at all.

The words are kept in the collection once they have been heard, so Cue from
lyrics cues the same track again instantly, with no stem render and no
recogniser. Cue from vocals listens again every time, because that is what it
is for. The memory cue the grid is anchored to is never moved, and of the rest
only the cues Booth placed are replaced.

The inspector shows the words in three panels, in the order they are read:
**Lyrics**, the words themselves with the time of each line; **Cue Analysis**,
what the cueing decided and why; and **Lyric Frequencies**, the lines the track
keeps coming back to, most often first. Each is a few lines tall, so that the
tags and the file under them stay where they were left whichever track is
selected, and the first two have **expand** at the right of the heading to open
them out to fifty lines, and **collapse** to put them back. A lyric is read top
to bottom, and reading one through a slot a few lines tall is reading it through
a letterbox.

Once the vocal has been listened to, by **Cue from vocals**, each line has a
**Jump** button. It goes to where a cue for that line belongs, which is the
place Cue from lyrics would choose: usually the bar line or the beat before the
first word. Press an empty cue button and the cue is set there. The time beside
it goes to the line itself. A line with no time of its own has its button greyed
out, and a lyric that was only looked up has none, because its times may be
another pressing's.

Beside **Find lyrics again**, **Copy lyrics** puts the words on the clipboard a line
to a line, and **Copy with times** puts them there as a lyric file holds them —
`[01:04.20]` and the line, the same lines Booth writes into the `.lrc` beside
the track — so that what is pasted into a tagger or a lyric editor is read as
timed words. Words a server had only as text have no times to copy, and the
second button is greyed out for them rather than copying a column of zeroes.

Cue Analysis opens with the buttons, one to a line, A first, and A to D
listed even when they are empty, with what they would have been for:

```
A:  hook         - 02:40.00 -  81/1 - “hold me closer now”
B:  —            - no break
C:  instrumental - 01:44.00 -  53/1
D:  drop         - 00:32.00 -  17/1
E:  vocal        - 00:20.00 -  11/1 - “walking through the city at night”
```

What each button is for, where it is on the clock, the bar and beat it is on —
counted from one, as the transport counts, and left out on a track with no grid
— and the line it plays into. That is the answer, and everything under it is
how it was arrived at, so it comes first: in the panel, and in the log a bug
report is pasted from. "Plays into" because a button goes on the one before
what it is for: a drop with a line coming in within a couple of seconds names
that line, where the line a lyric file says is being sung at that moment is the
one before, timed to run until the next begins.

Wherever the words came from, they are also written beside the track as
`<name>.lrc`, the file every player and tagger looks for first, with the artist,
the title and where the words came from in its header. It is written again
whenever the words change — placed against the stem, corrected by hand — so it
is never behind the collection. A lyric file Booth did not write is somebody's
answer: it is read, and never written over. Booth's own carries `[re:Booth]` so
that it can be told apart, and is passed over when a lyric file beside the track
is looked for — which is what makes **Find lyrics** ask a server rather
than hand back the last answer.

**Where the singing is** is kept with the words once a stem has been measured:
the stretches of the stem with a voice in them, to twenty milliseconds, split
wherever the voice stops for sixty milliseconds or more, so that the breath
between two lines of a verse is in it. The lines say where each starts and
nothing about the line before running on over the bar, and inside a verse what
they say is an estimate; both are questions a cue has to answer, because a cue
set inside a word clips it. So the account under the cues says, for every line the track
comes back to, where each airing lands in the bar in beats after the one —
`0.2` is just after it, `3.8` is a pickup to the next — marking the ones with
something sung between the one and them, and for every cue, which beat of the
bar it sits on and whether it falls inside a word. These are measurements
rather than rules, taken first so that the rules for where a cue goes can be
set from what records do. A collection whose words were placed before this
existed, or measured before the breaths were kept, takes the measurement the
next time Cue from vocals listens to those tracks.

**Where a line starts** is looked for rather than taken from its lyric. A lyric
timed against another pressing, or a recogniser's segment inside a verse, gives
a time that was seen a word or two late line after line, and every cue on it
came in mid-line. So before a line is cued, the breath nearest its time is
found in the stem: the longest silence of a hundred and fifty milliseconds or
more within a second and a half before it and three quarters of a second after,
and never past halfway to the lines either side, whose breaths those are. The
line is cued from where the singing after that breath starts, by the rules
below; **Cue Analysis** says where that was and where the lyric said, for every
line it moved. A line with no breath in reach — a verse delivered without one —
keeps its lyric time and is cued on the beat before it.

A cue's label is read on the waveform by resting on it: the marker has room
for a letter or a dot, and "Get down, I'm getting down" is the thing worth
reading. **Memory
cues hang from the bottom edge and hot cues from the top.** They are two
different things — eight buttons against as many markers as a track needs — and
once a track carried an arrangement's worth of memory cues, one row of identical
flags along the top was a row with the buttons lost in it.

### The memory cues, which are the map

A player holds eight hot cues and as many memory cues as a track needs, so every
moment worth marking gets one of the latter whether or not it earns one of the
former. They are named the way a DJ writes on the markers themselves: **Start**,
then each section numbered within its own kind and measured in bars —
`Build 1 · 16 bars`, `Drop 1 · 40 bars`, `Break 1 · 24 bars` — and **End**
where the sound stops. Numbering within the kind is the point; six markers all
reading "drop" say nothing that looking at the waveform does not.

**Start** is on the first downbeat, where a player parks when the track loads
and where the bars are counted from; a track that already has a memory cue
keeps it, because the grid is anchored to it. **End** is where the last of the
sound is, not the end of the file: the last moment any of the waveform's three
bands is within 30 dB of its own loudest, so trailing silence, run-out noise
and the picture's decay after a hard stop are left out. Measured on made
records, a hard stop at 10.000 s ended at 10.000 s, a fade that reached 30 dB
under at 11.0 s ended at 10.9 s, and noise 60 dB down after the music was not
sound. It is not moved onto the grid; a track with no waveform has End at the
end of the file.

The bars are there because **a player's own phrase strip cannot say them.** Its
labels come from ten fixed strings chosen by the phrase kind and three flag
bytes, with no text field in the format to put a number in, so a deck draws
`CHORUS 2` for a forty-bar drop and a sixteen-bar one alike. A memory cue's
comment is text and a player shows it, so that is where the length goes. A
forty-bar drop is the centre of the record and a sixteen-bar one is a passing
lift, and on a deck you are reading the marker rather than counting bars off the
waveform.

Every spoken or sung line is marked with its words every time it lands:
`Get down, I'm getting down`, and the same again where it comes back. A player
shows a memory cue's comment while the track is loaded, and a CDJ-3000X has
been seen to show the whole of a line that long, so the words are on the deck
in front of you. A verse number used to go in front of them, and was dropped:
it took room from the words and said nothing the waveform does not. Those
returns cost no button — they are marked as moments that can only ever be
memory cues, so they never take a slot from a drop and never lend their words
to a section they happen to land on — the hook's comeback after a verse's
worth of absence included, which is under a button only where B or D plays
into it.

### The recogniser

**Booth.app comes with whisper.cpp, and Settings fetches the weights.** Under
**Words** in Settings there is a button for each:

- **large-v3-turbo** (1.6 GB) is the one to cue from: on the published lyrics
  benchmarks the large Whisper models get about one sung word in three wrong,
  and the small ones far more.
- **base.en** (148 MB) is for trying the feature, in a tenth of the time to
  fetch.

Either comes from the whisper.cpp project's own repository on Hugging Face,
into `~/.cache/booth/models/`, and is checked against the SHA-256 it is
published with before it is used. It comes down in the Downloads window (see
*The Downloads window*) while everything else carries on. A download cut off
part way carries on from where it stopped the next time, and one can be
stopped at any point. The one
fetched becomes the model the words are read with; with the field left empty,
the better of those already fetched is. `booth-cli fetch turbo` and `booth-cli
fetch base` do the same from a terminal.

The bundled program is whisper.cpp built for macOS 13.3 and later, which is
what its Metal code is built for; Booth itself runs from 11.0. Settings says
under the fields which program and which weights the words will be read with.
To use something else, name it there:

- **Your own whisper.cpp** — `brew install whisper-cpp`, or a build of your
  own, and any ggml model file. Without a bundled one — on Linux, or a build
  from source — this is what is looked for, as `whisper-cli` on the path.
- **OpenAI's `whisper`** — `pipx install openai-whisper`. Name the program
  `whisper` and it is called the Python way; anything else is treated as
  whisper.cpp. It downloads its own weights the first time it runs, and shells
  out to ffmpeg, so it is only offline afterwards; the downloaded ggml models
  are not handed to it.

`BOOTH_WHISPER_BIN`, `BOOTH_WHISPER_MODEL` and `BOOTH_WHISPER_LANGUAGE` are used
when the corresponding setting is empty, so a different recogniser can be tried
without editing a file. Setting the **language** is worth doing: left to itself the
recogniser guesses it off the first few seconds, and the first few seconds of an
isolated vocal are usually a breath.

Whether there is a recogniser is checked **before** anything is rendered. A
separation that finishes and only then finds there is nothing to hand the stem to
has wasted the expensive half of the work. Nothing else in Booth needs any of
this — only the words do.

### The genre model

Booth can say what kind of record each track is — **Goa Trance**, **Tech
House**, **Hardstyle**: one of the 400 styles Discogs files records under — and
put it in the collection's Genre column and the player's genre field. It takes
a model to do it, which Booth does not ship and fetches on request: **Download
the genre model**, under **Genre** in Settings.

The model is **Discogs-EffNet**, from the Music Technology Group at Universitat
Pompeu Fabra: an EfficientNet trained on four million Discogs-tagged tracks
(Alonso-Jiménez, Serra and Bogdanov, *Music Representation Learning Based on
Editorial Metadata from Discogs*, ISMIR 2022), released under
[CC BY-NC-SA 4.0](https://creativecommons.org/licenses/by-nc-sa/4.0/). Booth is
free software, and it runs the model's ONNX export with a pure-Rust runtime, so
there is nothing else to install.

The button fetches it from the Music Technology Group's own server into
`~/.cache/booth/models/` — 18 MB, checked against its published SHA-256,
`a280825b334797cf677939db8cd5762c0392aedd0ca6415dbc1cd083f045e43c` — and
switches **Hear the genre of each track analysed** on, under the same heading,
because fetching it was the asking. `booth-cli fetch genre` puts it in the
same place. A file somewhere else can be named in the field, or in
`BOOTH_GENRE_MODEL`.

The switch starts off until then: the genre is heard as part of every
analysis, at about thirteen seconds a track on top, and a file that happens to
be on the disk should not be the same thing as asking for that. Settings says,
under the path, where the model would be read from, or that none was found.

From then on every track analysed gets a genre: in the Genre column, with the
model's confidence beside it in the inspector, and on the drive the next time
it is synced. Tracks analysed before the switch was on are not re-read on their
own — select them and **Analyse** again. The thirteen seconds are the pure-Rust
runtime's price for nothing to install, and a track under two seconds long is
too short for the model to hear at all. Switched off again, nothing is taken
away: a track keeps the genre it was heard to have, and an analysis without
the model does not erase it.

A file's own genre tag counts too. It is read in when the track is added and
shown as the file's — in the inspector without a number, since a tag is not a
measurement — and it goes on the drive like any other. When the model then
hears the track, what the tag says decides what happens, under the same
**Tags** setting as the names: a blank is filled in; a tag that already agrees
is left alone; a tag that says something else waits in **To review**, and the
collection and the file follow your answer. A tag that says exactly what the
model said on an earlier pass is Booth's own earlier answer, and is replaced
without asking.

**Your answer is kept.** Once you have chosen a track's genre there, an
analysis leaves it alone and asks nothing, whatever the model hears. It used to
ask every time: keeping the file's genre left a tag and a hearing that still
disagreed, which is the same question again. Leaving the question unanswered
is not an answer, and it stays in the inbox until it is given one.

**Guess genre**, on a row's right-click menu, is how a genre is heard again on
purpose: the model listens to that one track and nothing else is measured or
changed — twenty seconds or so for a five-minute record, whether or not
analyses are set to listen. A track with no genre takes what is heard. One whose genre the guess
agrees with keeps it, now with the model's confidence. One with a different
genre — its tag, or an answer you gave — waits in the same place, as
**Keep the genre it has** or **Use what was heard**, and that answer is kept in turn.

What it says is the model's opinion, not a measurement. It learned how Discogs
users file records, so it draws the distinctions that community draws
constantly — but whether it draws them as you would is something to check on a
crate you know before trusting the column, and a white label nobody has filed
anywhere is heard as whatever it most resembles. The confidence is the model's
activation for that style, 0 to 1, and not a share of anything: 0.3 is the
model being fairly sure of a style it rarely hears, not a thirty per cent
chance.

**It also says which octave the tempo is.** Hip hop at 86 is counted at 86 and
drum and bass at 172 at 172, though a record of either can repeat as strongly
at the other's tempo, and the tempo alone cannot tell them apart: they are as
far either side of the 120 the tracker leans towards. The genre can. So with
the switch on, the genre is heard before the beats are tracked, and the tempo
goes in the octave nearest the tempos that genre is played at.

Those come from a table of 76 club genres in twelve families, from R&B at 70
to 100 BPM to frenchcore at 190 to 220, each with the range its scene plays
at and the names it goes by (`proto/musicai/src/analysis/genre_tempos.json`).
A genre felt at half is placed where it is written, as madmom and Essentia
count it: dubstep and trap at 140, future bass at 150. Halftime, which the
table did not have, is its own genre from 80 to 90, the half of drum and bass
it is felt at. A style the model
hears, or a word in the file's tag, is found in the table by name or alias;
Discogs's hip hop styles are all hip hop, and trip hop is counted as hip hop
is. A few are left out on purpose: Miami bass and cloud rap, which are counted
either way, and Rock's Hardcore, which is not gabber.

Each genre among the five styles the model is surest of calls the octave
nearest its range, as sure as the model was of the style, and has no say where
both octaves are more than a third of an octave from it. The octave called with
0.3 or more between them is taken. On 75 CC records, of the 62 tempos madmom
and Essentia agree on or a listener has counted, this took Booth from 52 to 58.
Seven records read at double or half came right: hip hop, drum and bass, and
one the model hears as electro, among them a trip hop record both trackers
hear at 164 and a listener counts at 82. One went wrong: a record a listener
counts at 92, which the model hears as hardcore, and the table plays hardcore
from 150 to 200. Seven drum and bass records the two disagree on went from 83
to 90 up to 166 to 180, which is what madmom and the table say. It costs
nothing the switch does not cost already. The analysis log says when it happens, and the genre is
kept with the track: measuring the grid again, or analysing with the switch
off, keeps its octave. `÷2` and `×2` still correct either.

Without the model, or where it is not sure, a file's own genre tag does the
same, each genre it names counting as sure; a tag whose genres call different
octaves says nothing. On the same 75 records the tags alone would have taken
Booth from 52 to 57.

## Importing a rekordbox library

rekordbox keeps its library in `master.db`, a SQLCipher-encrypted SQLite file.
The key is the same on every installation — it is not derived from your machine
or your licence — and this build carries it, so importing a library is a matter
of pointing at the file. The Settings field and `REKORDBOX_KEY` are there for
the day AlphaTheta changes the key; the constant is `BUNDLED_KEY` in
`proto/musicai/src/rekordbox/mod.rs`, and blanking it builds a program that asks for one.

**Add music** is a menu: **Folders…**, **Files…** for single files without the
rest of their folder, and, where rekordbox is installed, **Import from
rekordbox…**. Booth looks for the library the way rekordbox does: the
`db-path` its agent writes in `rekordboxAgent/storage/options.json`, then
`~/Library/Pioneer/rekordbox/master.db` (or `%APPDATA%\Pioneer\rekordbox` on
Windows). Where there is none, the item is left out.
Settings → **Import a rekordbox library** does the same for a `master.db`
somewhere else.

The import offers three ways in:

- **Everything** — the tracks, with rekordbox's beat grids (beat for beat,
  read from the analysis files under `share/` beside `master.db`, so a grid
  bent by hand comes across bent), keys, memory cues, hot cues A to H and the
  loops saved on them, phrases, playlists and their folders, ratings, play
  counts and My Tags.
- **Tracks only** — the files, read and analysed here as if they had been
  added from a folder.
- **Advanced** — a tick for each of track info, beat grids, keys, cues and
  loops, phrases and playlists.

Streaming entries (Beatport, TIDAL, SoundCloud, Apple Music, rekordbox's own
cloud copies) have no file on this computer, so they wait in **Missing tracks**
with their cues, key, tempo, rating and playlists, and arrive with all of it
once a file is found or bought. The sampler's own sounds are left out. Hot cues I to P, rekordbox 7's second bank, stay behind
too, because a player has buttons for A to H.

What comes from rekordbox — grid, key, cues, phrases — is kept when Booth
analyses the track for its waveform, loudness and energy. **Re-analyse** (shift)
replaces it with Booth's own.
On the command line, `booth-cli rekordbox read <path>` lists what is in one
without changing anything.

**Nothing already here is overwritten.** Tracks are matched by file path —
the only thing the two libraries genuinely share — and what comes across is
what is *missing*: names on an untitled file, a grid where there is none, cues
where there are none. rekordbox's opinion of a file is not better for being
older, and where this program has measured something itself, that measurement
is the one the waveform was drawn from and the cues were placed against. Half
of each would be worse than either.

Some things have no equivalent and are taken whenever rekordbox has more of
them: play counts, because they are history this program was not around for;
My Tags, which become tags; and the star rating, which becomes a tag like `4★`
because there are no stars here and losing it entirely would be worse.

Importing the same library twice changes nothing the second time.

## Missing tracks

**Missing**, in the sidebar's collection section, lists the tracks whose file is
not where the collection says, in the ordinary list, with where each was in red.
It looks again about every half minute, sooner for the rows on screen, so a drive
unplugged or put back changes it without being asked. It never holds a record
that was only ever streamed, which is not a track in the collection yet; those
are in the window below, which is also where files are found.

**Missing files → Missing tracks…**, on the bar along the bottom, lists every track with no file on this
computer, best rated first and then most played, because a library with two
thousand holes in it is filled from the top. Each says where it was and so
what would bring it back:

- **On a drive that is not plugged in** (`/Volumes/NAME/…`): plug it in. The
  sheet counts how many tracks each absent drive would bring back.
- **On a USB drive rekordbox wrote** (`/Contents/…`): plug it in and search.
- **On another computer** (another person's home folder, or a Windows drive
  letter): copy the files over, or plug in a drive that has them, and search.
- **In rekordbox's cloud** (`/contents_…`): the file is in a rekordbox folder
  in Dropbox or Google Drive. A cloud upload whose original is still where it
  was uploaded from comes in from there at import and is never missing. For
  the rest, install the Dropbox or Google Drive app and search: their folders
  (`~/Library/CloudStorage`, `~/Dropbox`, `~/Google Drive`) are searched with
  the rest, matched by the original's name and size, and an online-only file
  is downloaded by the app as it is taken.
- **Only ever streamed**: there was never a file, so it has to be bought.

Opening the window compares each missing track with the tracks the collection
already has, without opening a file. One with the same audio, or the same names
and length, is offered with **Join to this one**, which makes the two a single
track and has an **Undo**, there and in **Duplicates**. Only the same audio is
ever joined without asking, and only where matches are set to be relinked
automatically.

**Search this computer** walks Music, Downloads, the library folder and every
drive plugged in. A file with the same name and size as the one that was read
is a sure find, and **Use the sure finds** takes them all at once; a file whose
name has the artist and the title is a lead, offered one at a time. Unless every
track is settled that way, the search opens the files it walks, and finds one
called something else by its tags, its size or its audio. The best of the files
that fit is offered, and where another fits nearly as well the find says so and
is never taken without asking. The artist
and title are matched in another spelling too, with a typo or an accent out,
but a dub is never taken for the vocal nor Part 1 for Part 2. A file as long as
the track, to within a second and a half, is a surer find, and so is one whose
size is out by no more than new tags or a cover would explain. One of another
length is less sure, unless its exact size or its audio says it is the same. One
in another format is never put above 92%, because the cues were set on other
audio.

**Show finds** sets how sure a find has to be to be listed. The rest are
counted on the line under it, and **Show them** lists them again.

**Look up in the iTunes Store** asks Apple's public Search API about the next
25 tracks not found, matched by artist, title and length to within four
seconds so the radio edit is not offered for the extended mix, and shows the
price. Every row also links to its search on Beatport, Bandcamp, Juno Download
and Traxsource. Spotify and Apple Music are linked for listening only: they
sell no files, so they cannot fill the hole. Nothing is bought from inside
Booth; **Choose file…** points the track at the file once you have it.

## OneLibrary, and what it would take

`exportLibrary.db` is what a CDJ-3000X reads instead of `export.pdb`. It is
SQLCipher too, and its key is fixed as well, so the encryption is not what
stands in the way — and neither, any more, is the schema. AlphaTheta has
published nothing, but other people have taken the format apart in public:
twenty-two tables, the DDL from a real export, the seed rows that draw the
player's browse screen, the analysis files, which player reads which database.
[`docs/onelibrary.md`](../docs/onelibrary.md) is that survey, with its sources
and with the claims — including some of this project's own — that turned out to
be wrong.

What is missing is evidence rather than knowledge. Hand-written drives have
been reported playing on a CDJ-3000X and on a CDJ-3000, by the projects that
wrote them; nobody has published a test of a OneLibrary-only drive on a
OneLibrary-only player, or checked whether the player used the grids and
waveforms it was given or quietly measured its own. And writing the file means
using a recovered key, which is a decision this project has not made.

So a sync writes one: the same track list and the same playlist tree as
`export.pdb`, from one source, so the two files on the drive cannot come apart.
The key it is encrypted with is fixed for every drive there is and this build
carries it, as it carries the one for rekordbox's own library — they are
different keys, and both are in `proto/musicai/src/rekordbox/mod.rs` with where they came
from. The sheet says which databases a drive will carry before it writes them.

**A CDJ-3000X and a CDJ-1500X have both played from one**, and a CDJ-3000
from the legacy database written beside it. Playlists, track list, key search,
colour and three-band waveforms, beat grid, hot cues and phrases all came up
off a drive this wrote, with no pause for the player to measure anything of its
own — so the analysis files are read, not recomputed. Getting the CDJ-3000 to
play took bringing the legacy database and the analysis files to what every
real export carries; the account is in `docs/onelibrary-gist.md`, §6.

## What a player will actually open

"A player" is not one thing, so the answer is one row per generation. Which of
them a drive is checked against is **the oldest player it has to work on**, in
Settings.

| | CDJ-3000X | CDJ-3000 | CDJ-2000NXS2 | CDJ-2000NXS |
| --- | --- | --- | --- | --- |
| Lossless | WAV, AIFF, FLAC, ALAC | same | same | WAV and AIFF only |
| Ceiling | 96 kHz | 96 kHz | 48 kHz | 48 kHz |
| exFAT | yes | yes | no | no |
| `exportLibrary.db` | read | — | — | — |
| Phrase bar, three-band waveform | drawn | drawn | — | — |

MP3 and AAC are 44.1–48 kHz everywhere. An `.m4a` is fine — it is an MP4
container holding AAC or ALAC, and every player here reads both.

Every generation's files go on the drive whatever the target is: `.DAT` is what
a 2009 player reads, `.EXT` adds the nexus 2 line's colour waveforms and named
cues, `.2EX` carries the CDJ-3000's three-band waveforms, and a player reads the
richest one it knows about and ignores the rest. Writing all of them costs a few
kilobytes a track and means one stick works everywhere.

What the target changes is **what the drive carries**. A track this player
cannot open, or one above its ceiling, is re-encoded on the way onto the stick:
a **320 kbps MP3** at the highest of MPEG-1's three rates the hardware and the
source share, preferring a whole-number ratio — 88.2 goes to 44.1, 96 to 48,
176.4 to 44.1 and 192 to 48. LAME does the resampling, and only ever for a copy
bound for a drive. **The library keeps its FLAC**, so the same collection writes
a lossless stick for a CDJ-3000 and an MP3 one for a nexus deck, and nobody has
to choose. The same goes for the formats no player opens at all — Ogg Vorbis,
Opus and WMA — which go on as MP3s for every player.

Because the write fixes it, a FLAC bound for an older booth is not something the
collection needs attention for. What is:

| | |
| --- | --- |
| Ogg Vorbis, Opus | offered a conversion to FLAC |
| WMA | offered a conversion to FLAC once ffmpeg is installed |
| a container nothing decodes | reported; re-encode it elsewhere |
| 32-bit float WAV | offered a conversion to 24-bit FLAC |
| above 96 kHz | offered a conversion to FLAC at 88.2 or 96 kHz |
| a protected purchase | reported; nothing here can convert one |

The formats and the rates go on a drive as MP3s anyway. They are asked about at
import because every drive would otherwise carry a fresh transcode of a lossy
file, or a 48 kHz MP3 of a 192 kHz master a CDJ-3000 could have played at 96 —
and a conversion done once fixes both. A float WAV and a protected file are not
reachable by re-encoding for a drive at all.

Import is the moment to ask, because it is the moment there is still time to do
something. The check before a write is the last chance to catch a file that
will not load, and by then the only answer is to leave it behind.

Converting writes a **FLAC beside the original** and points the collection at
it. The original is never touched, moved or deleted: a conversion that turns
out wrong should leave the thing it was made from behind. Names come across
with it, read from the Vorbis comments in an Ogg and through ffmpeg from a WMA.
The FLAC is 24-bit from a float WAV or a hi-res file, and 16-bit with dither
from a lossy one, whose decode has nothing below its own noise for more bits to
hold.

**Resampling** a file above 96 kHz goes through rubato, not the quick resampler
the speech and genre models are fed by. Halving a 192 kHz signal it keeps
everything to 40 kHz within 0.0001 dB and folds ultrasonic content back into the
band at −149 dB or below, measured on tones; the quick one manages −111 dB. A
176.4 kHz file goes to 88.2 and a 192 kHz one to 96, so the conversion is a
halving rather than an odd ratio.

**Opus** is decoded by rusty-opus, in Rust, because symphonia has no Opus
decoder: on a 30-second CC record it lands 83 dB from libopus's own decode,
closer than ffmpeg's built-in Opus decoder at 70 dB. **WMA** has no decoder in
Rust at all, so it goes through ffmpeg when one is installed — on `PATH`, in
Homebrew's two folders, or named by `BOOTH_FFMPEG` — and is reported with the
command to install it when not.

A **format nothing here decodes** is still not offered: an offer that would
fail is worse than no offer, because it costs the time to find out.

A protected file is not a broken file: it plays perfectly in whatever sold it.
It is encrypted, and the only way to a playable copy is to get an unprotected
one. It is flagged at import from the container's brand — including when it has
been renamed to `.m4a` — so it turns up when it is added rather than on the
night.

## The sync sheet

![The sync sheet](../docs/booth-sync.png)


**Which drive** is a menu in the dock, listing every one the collection knows
with the ones actually in a socket marked as such, and offering to add another
or forget the one in use. Forgetting takes a drive off that list and touches
nothing on the stick.

Adding used to be offered only while the list was empty, and switching only
while it held more than one, so setting up a first drive took away every way to
reach a second: one entry, no picker, no add button. A drive that is not there
now says *not plugged in* rather than sitting in the dock looking ready — a
remembered drive is a place and a history, not a stick, and the two read
identically until something asks.

**Send to the emulator** appears in that menu for an image drive. It puts the
image in a running [cdj3k-emu](https://github.com/nsaintot/cdj3k-emu)'s USB slot
over QEMU's machine protocol, on the port in Settings (4445, one port per
emulator instance). Nothing listening means the image is shown in a file manager
instead, and the log says which happened. Whether the firmware then mounts it is
the part this cannot promise: the emulator's own attach also nudges its guest,
and only the medium change is reachable from outside. That emulator is a
CDJ-3000; for the nexus 2 line and older there is a second one, which takes the
same image at start rather than over a socket — see *Trying it on an older
player* in the library README.

The delta in the dock is the difference between the drive's playlist and what
was last written to it, so a moved cue shows as *changed* rather than as a
re-add. Play counts and tags do not count as changes: they are not things the
player will see.

**List every change** opens the whole list of changes: one to a line, scrolled and
wrapped, colour-coded by what is happening to it — added, changed with the
reason, removed, or a stem going on beside its track. The four lines above it
answer "is this the write I meant"; this answers "which track is that", which is
the question a drive about to remove four tracks really raises. A track the
collection has since lost still gets a line saying so, because that is the one
worth seeing.

**What each player sees** reads the drive as it is now, without writing
anything, and says what each generation of player will browse on it. A CDJ-3000
and every player before it read `export.pdb`; a CDJ-3000X, XDJ-AZ or Opus Quad
reads `exportLibrary.db`; neither falls back to the other, so a stick can show a
playlist in one booth and not the next with no error on either deck — the
complaint the research log has seen on every run so far. So it says where the two
databases disagree ("“Peak” shows on the CDJ-3000 and older players but not on
the CDJ-3000X…", a playlist missing tracks on one side, tracks only one side can
find), and then, player by player, what will not work: audio listed and not on
the stick, a file it will not open (FLAC on a nexus, 96 kHz on a nexus 2), and
the analysis files it reads that are missing (a CDJ-3000 without the `.2EX` has
no three-band waveform). It reads drives other programs wrote as well as Booth's
— rekordbox's own exports are among what it was checked on — and repairs
neither: for a drive only this copy of Booth syncs, the next write rebuilds both
databases from one description, which is the repair. `booth-cli audit /Volumes/USB` is the same
from the terminal.

**Include stems** puts each track's vocals, drums and melody on the drive with
it. It is **on** by default: a kit exists because somebody asked for one, and
when carrying them was a choice that defaulted to no, made on a sheet most
people never open, rendered kits stayed on the laptop and the drive said nothing
about it. Turn it off for a smaller stick. They go in the same folder as the record they were cut from — filed under
its artist, not their own, which is what keeps them together when the stems are
wavs and have nowhere to keep a tag — and they follow it in the playlist, so
the browse list reads track, vocals, drums, melody and a companion is a turn of
the encoder away from the record it belongs to. Each one takes its parent's
grid, cues, key and phrases rather than being listened to alone: a vocal with
no drums under it would produce a grid of its own, and a hot cue that does not
line up with the one on the track is worse than no cue at all. Only tracks with
a whole kit rendered are affected. It is about three times the audio, and the
same again in analysis — a stem is a row on the player, with a waveform and a
grid of its own on the drive.

A drive is written once and then added to, so the second write is given only
what changed: the rest of the database is carried through from what the last
write recorded, rather than every track being decoded again. A stem is carried
on the same terms as the track it came from and never on its own — it takes the
parent's grid and cues, so a track whose prep changed is three stems whose
analysis is now wrong, and they go on again with it. Anything that cannot be
carried — a collection written before its rows were kept, a kit re-rendered to
another format, a write that failed — is simply prepared afresh, which costs a
decode and is always right. **Rewrite everything** drops the record entirely,
for a drive something else has been at. What something else put there stays then
too.

**A stick from another computer keeps what is on it.** Each computer's
collection knows only what it put on a stick itself. A sync used to make the
stick's databases from that alone, so one more playlist added from a second
computer took every other playlist off the player, with the music still there
and nothing listing it. Now the stick's own databases are read first. Playlists
and tracks this collection did not put there stay, whether another copy of Booth
or rekordbox did, and the **Keep** line names them. A playlist of the same name
in the same folder becomes one: this collection's order, then whatever else was
in it. What this collection did put there is still its own to change or take
off, except a track somebody else's playlist uses.

**Take these off the drive** gives the old behaviour for one write. Either way, the databases as they were are copied to
`~/.cache/booth/drive-databases/` first. A stick whose databases cannot be read
is not written at all unless **Write without keeping it** is ticked, and one where a different song has
the same artist folder and file name keeps the song it has.

**Put back** counts tracks this collection put on that the stick still holds
and no longer lists, which is what a sync from another computer used to leave.
Writing lists them again without copying anything.

The sheet lists what would happen, then the preflight — every check on it is a
state that looks fine in a file browser and fails in a booth: 32-bit float
WAVs, sample rates above 96 kHz, paths longer than a player will follow, formats
a player will not open, and whether the write will fit.

The verification that matters runs *after* the write, and belongs to the export
command: the database and every analysis file are read back off the drive by a
parser that shares no code with the writer. Until that passes, the drive is not
finished.

Each file is written beside its name, flushed to the stick and renamed into
place, so a write that dies partway leaves the file that was there rather than
half of a new one. Then it is read back off the stick itself — not out of the
computer's memory, which still holds what was just written and would pass a
failing stick every time — and the audio is compared byte for byte with the
file it came from. The machine is kept from sleeping while the write runs.

A drive that fails a write is named as the problem, not the music: unplugged,
full, made read-only, or an input/output error, which is the stick or its port.
The write stops there. The databases are not rewritten, so the drive still plays
exactly what its last good write put on it, and what this write had added sits
beside it under names no database points at. A file the collection names that is
not on the laptop any more is a different thing, and says so.

### What goes on the drive is what the collection says

The exporter listens to every file it prepares, because it has to — the waveform
is of the audio and nothing else can supply it. But it used to write *everything*
it heard, including the cues and the phrases, so a cue moved by hand was
faithfully marked as changed, faithfully rewritten, and faithfully replaced with
whatever the analyser thought that time. The edit went nowhere and nothing said
so.

Now the collection's cues, phrases, key and tempo are what get written, and the
measured ones are the fallback for a track that has none. Cue names and colours
go with them, which they never did before — so renaming a cue now counts as a
change the drive has not got. **The first sync after this upgrade reports every
track as changed**, once, because the drive genuinely does not have them.

### When the player has edited it too

Most of what a player changes has come in before a sync is opened — see
[what was changed on a stick comes back](#what-was-changed-on-a-stick-comes-back).
What follows is the last check before anything is written over.

A CDJ-3000X can move a cue, re-grid a track or rename a phrase on the deck, and
it writes that back to the stick. So a sync is not a copy — it is two sides that
may both have moved.

Opening the sync sheet reads the drive first: for each track it was written, the
analysis files beside it and the `hasModified`, `cueUpdateCount`,
`analysisDataUpdateCount` and `informationUpdateCount` columns in the OneLibrary
database. Two independent pieces of evidence, because neither is enough alone.
The counters are the field the format keeps for exactly this question — but what
a player writes into them is not documented and nobody has published a reading
of one, so a drive showing no change there has not said it was not edited. The
analysis files cannot argue: a deck that rewrote a track's cues rewrote the file
that holds them.

Three cases, and only one of them is a question:

- **Changed only here** — the sync writes it, as it always did.
- **Changed only on the drive** — nothing here changed, so nothing here is
  going to be written over it, and the sheet says nothing.
- **Changed in both places** — the sheet asks. Each track is listed with when
  each side was last edited, starting on whichever is the later, and there are
  buttons to take all of one side.

Keeping the drive's copy does two things. The track's analysis files on the
stick are left exactly as the deck left them — it is not prepared again, and its
row and its place in the playlists carry through untouched — and **what the deck
did is read back into the collection**, so the cues, their names and colours, the
phrases and the tempo become the ones Booth shows. A cue the deck saved as a loop
comes back a loop, with where it ends, and goes back onto the stick as one: the
collection used to keep only where a cue starts, so a loop read off a stick was
written back as a plain cue and the loop was gone. The waveform draws a loop's
length as a bar along the cue's edge, and resting on it says where it ends.
Keeping the drive's copy therefore means having it, not merely not losing it. The
decision is recorded, so a settled question is not asked again on every sync.

The one thing that does not come back is the grid itself, only the tempo it was
written at. A collection keeps a tempo and a downbeat rather than thousands of
beat times, so a grid a deck has bent cannot be held here without being
flattened — which is exactly why the track is not written again afterwards. The
files on the stick stay as they are, and what comes back here is what can be
shown beside them.

If a track's analysis files cannot be read — pulled mid-write, or rewritten into
something this cannot parse — the drive's copy is still protected by leaving it
alone, and the sheet says that is all that happened rather than passing over it.

A drive written by a build from before any of this existed has no record of what
it looked like, so its tracks are never treated as edited: no evidence is not
evidence of a change, and the alternative would make every older drive
unwritable.

## Player settings

**Player settings**, beside Settings in the dock, is the players' and the mixer's
settings rather than this program's: quantize, tempo range, auto cue, jog mode,
the language, the waveform colour, the crossfader curve, 46 in all, grouped as
rekordbox's preferences group them. They go on a drive as the four files
rekordbox puts there (`MYSETTING.DAT`, `MYSETTING2.DAT`, `DJMMYSETTING.DAT`,
`DEVSETTING.DAT`) and a player takes them with MY SETTINGS, then LOAD.

The collection has none until somebody sets one. A stick that carries settings
changes how a player behaves when they are loaded, and a DJ who never asked for
that should not find Quantize back on, so nothing goes on a drive until a
setting is changed here or a drive's are taken. **rekordbox's** starts a set
from rekordbox's defaults and **None** stops putting them on drives (the ones
already on a drive stay there).

**Take a drive's** uses the settings on a stick, a file at a time: the ones a
player saved there with SAVE, or rekordbox put there. A file that does not read
is left out and named, and the others are still taken.

A sync puts them on a drive **only where it has none of its own**. A file a
player saved there, or rekordbox did, is somebody's choice, and rekordbox does
not write over one either; third-party exporters that do are a pain point of
their own. The drive's record says which files Booth put there, so the set can
change and those files follow it. A file a player has saved over since is the
drive's own again. The sync sheet has a Settings line saying what happens to
each file. Where the drive has its own, **Put mine over the drive's own**
replaces them for that one write.

Each file is kept as its bytes, and only the bytes of the 46 settings are ever
changed. A file a player saved, or a newer rekordbox wrote, may hold a setting
nobody has named yet, and a file written back from fields would lose it.
`booth-cli settings /Volumes/USB` says what a drive's files set and names any
byte that differs where no setting is known.

What each byte means is rekordcrate's work, checked against the 74 files it
keeps from rekordbox 6.6.1 with one setting changed in each. Every value of
every setting Booth writes is read by rekordcrate as that setting and that
value. **No player has loaded a set Booth wrote yet**, and no file a CDJ-3000
saved has been looked at, so what a player does with a byte nobody has named is
not known.

## The collection against its files

A collection is a set of claims about files other programs can also move,
retag and delete. **Check files** reads them back and says where the two have come
apart: a file that is not where it should be, one that changed size, one
rewritten at the same length (which only a thorough check can see, since it
means reading every byte), a stem the kit lists and the disk has not got, and a
tag that answers something the collection answers differently.

Most of those are facts about the file, so the collection is simply out of date
and *Update 9 tracks from their files* brings it up to date in one go. Nothing there is
written back to a file.

One kind is not a fault, and is treated differently. **A file's own name is
evidence too**, and when it says something else entirely — the collection has
*Peverelist — Roll With The Punches*, the file is filed as
`Batu/Marius/01 - Marius.flac` — there are two answers and both might be right.
It could be a fingerprint that landed on the wrong record, a file somebody
renamed, or an edit filed under the original's name; only a person knows which —
and sometimes neither answer is quite it. So each one is a row of its own: both
answers, each with a **use** button that puts it in the boxes below, and the
boxes themselves — the artist, the title and the file name the track is to have,
all typed into freely. **Use Artist - Title** fills the file name in as
*Artist - Title*.

A row only changes anything once its **Change** box is ticked, and typing in it
ticks it; untick it and the track is left alone whatever the boxes say. Then
the button that counts them, *Rename and retag 2 files*, does what each says.
This is the one place the check writes to your files, because it is a row you
ticked and typed into: the file is renamed on disk, with any lyric file beside
it under the same name, the names go into the collection, and they go into the
file's own tags too wherever those say something else. A name a drive would not take is refused
before anything happens — `/ \ : * ? " < > |`, or a dot at the end — and so is
a file name that is taken, and a track left without an artist or a title; one
row like that and nothing changes at all, rather than half of what was asked
for. None of it is ever swept
up by *Take the files' word*, which is a button somebody pressed to mean
something else.

That comparison is only made when the path names both an artist and a title.
`Downloads/track04.flac` disagrees with everything and has nothing to offer in
place of it, and reporting that would be a complaint about somebody's filing
rather than a difference they can settle.

## The log

The dock shows the last line. **LOG** opens the whole thing in a window of its
own — a real one, so it can go on a second screen and stay open beside the
browser without taking anything from the collection. Filter by level, follow the
tail or park it, clear, or copy everything shown.

Every line starts with the date and time it happened, as ISO 8601 in UTC —
`2026-09-04T21:14:03Z`. A log is read next to things that have clocks of their
own: a file's modification time, yesterday's log, somebody saying their drive
stopped working about half nine. "412.008 seconds into some run" cannot be
lined up with any of those, and a stamp anything can parse means nobody has to
do the conversion in their head. The window keeps the run's own elapsed clock
beside it for the times you want to know how long something took.

Everything also goes to `booth.log` in the data directory, and the previous
run's is kept beside it as `booth.log.1` — the run worth reading is usually the
one that just ended badly. `BOOTH_LOG=warn` turns it down; `off` turns it off.
The default is everything, and everything means everything: which file was
imported and what its path was taken to mean, what each drive state came out
as and which file changed it, every track a check disagreed with, each session
read off a drive, and the machine and version at the top of every run.

Two things get written down in more detail than the rest, because they are the
two that take minutes and are hard to see into afterwards.

**A drive write** says where it is going and what it opened, and then, for each
file: what it decoded and how long that took, where on the drive it is going
and how much of the length a player will follow that uses, what its grid and
cues came out as — or, for a stem, whose grid it took — how many bytes were
copied and how long the copy took, and the analysis files written and read
straight back. Then the database: built, written, read back off the drive and
walked, in both formats, each timed. And a closing line with the whole run's
time and what ended up on the drive.

**A copy of a drive** says what the library had to match against, each of the
drive's own files as it is carried, each audio file as it is linked to the
library's copy and which file that was — or why it could not be linked, which
is usually a backup on another filesystem — and each one copied or noted
because the library has not got it. Then the time each phase took.

That is a few lines per file, so it sits at the log's most detailed level and
`BOOTH_LOG=info` turns it off without losing the results. In the command-line
tool the same detail is `-v`, on stderr, so redirecting the results still
captures only results.

**An analysis, in a debug build,** is explained in a file of its own beside the
track: `Sirens.flac.log` beside `Sirens.flac`, the whole name and `.log` after,
so a FLAC and an MP3 of the same record in one folder each keep theirs. It is
rewritten every time the track is analysed, and it holds the numbers each
decision was made on rather than only the decisions: the tempo and how sure the
tracker was; the downbeat, as what was heard at each of the four positions in
the bar — the kick, the clap, how far the bass and the chords move — with which
pair the backbeat ruled out, how far the kick and the harmony each led, which
of them decided, and the same eight bars at a time, with any stretch that
favours a different beat pointed out; the key; the arrangement's sections and the rules that named them;
every bar's energy, from the mix and from the drum stem where there is one, with
the drops and breaks found in it and which of them are D and B; and the cues.
A release build never writes it: a music folder is its owner's, and a file
beside every track in it is not something they asked for.

## How fast the disk will answer

Two paths that look alike in a collection can be seconds apart to open, and none
of it shows while a library is being built, because building one reads
everything once and slowly anyway. It shows on the night.

- A file macOS has **quarantined** is checked by Gatekeeper on every open.
  Anything downloaded arrives that way, and anything in **Downloads** keeps
  being re-flagged.
- A file inside **Dropbox, iCloud Drive, Google Drive, OneDrive or pCloud** may
  be a placeholder rather than a file, and the thing that finds out is the deck,
  two bars before the drop.

Both are reported when a track is imported and again by **Check files**, which already
has every path in hand. The quarantine flag is the half Booth can take off, and
"take the files' word" does: it calls `removexattr` rather than shelling out,
and a folder holding more than one flagged track is swept whole the way
`xattr -r -d com.apple.quarantine` would, so the folder stops handing the flag
to the next thing copied into it. The log prints the equivalent command.

Where somebody keeps their music is not Booth's to change, so the other half is
said once and left alone. A sync folder is matched on a whole path component,
which is why a record called *Dropbox EP* is a record.

## Settings

![Settings](../docs/booth-settings.png)

`⌘,` opens it, as in everything else on the machine. What is in it, roughly in
the order it appears: the library folder and what to do about music from
elsewhere; whether and how loud to normalize; stem quality and where kits go; the
rules the hot cues are chosen by; which generation of player the drives have to
work on; how long hover help waits; the colour scheme; how a track's
length reads; the AcoustID key and how sure a lookup has to be before it is
applied without asking; the rekordbox and OneLibrary keys; whether a copy is
kept of every drive; and what **REC** records from, and where it puts it.

## Where things are kept

`$XDG_DATA_HOME/booth` on Linux, `~/Library/Application Support/Booth` on macOS,
or wherever `BOOTH_DATA_DIR` points.

- `config.json` — the settings: library folder, what to do about music from
  elsewhere, and whether name edits reach the files. Kept out of the collection
  because copying a library between machines should not bring the first
  machine's idea of where its music lives.
- `library.json` — the collection. Written through a temporary file, so an
  interrupted save leaves the previous one intact. A file that will not parse is
  an error rather than a fresh start.
- `waveforms/` — one cached three-band picture per track, so arrow-keying down a
  crate moves the waveform instead of re-analysing each row. At 150 columns a
  second, so it can be zoomed into: about 135 kB for a five-minute track.
- `stems/` — rendered stem kits, when they are set to go in one folder rather
  than beside their tracks.
- `waveforms/*.stems` — per-stem loudness, for colouring by what is playing.
- `booth-drives/` — a copy of every drive written or plugged in.
- `booth.log`, `booth.log.1` — this run and the one before it.

The collection itself never writes audio or changes a tag — it describes what is
on disk, which is what makes it safe to rebuild from a rescan at any point. The
two things that do touch files, copying music in and writing tags, are jobs you
asked for, and neither ever moves or deletes an original.

## Copies of every drive

A stick is hours of work living on the cheapest thing in the booth. The audio
on it is replaceable; the cues, the grids, the playlist order and the history a
player wrote back after a gig are not, and they are a few files under
`PIONEER`.

So when a drive is written, or a prepared one is plugged in while this is
running, those files are copied into `booth-drives` beside the library —
databases, analysis, artwork, settings, the lot. The audio is **linked** to the
library's own copy rather than copied, so a 64 GB stick costs a few megabytes
and a directory entry per track. Each copy is a plain folder with a
`backup.json` saying what was found, so getting one back onto a stick is a copy
with no tool in the middle.

A drive is stored once per state: leaving it plugged in does nothing, writing
to it and plugging it in again stores the new state beside the old one.

What counts as a state is the drive's own files under `PIONEER` — their paths,
sizes and modification times — and deliberately *not* the breadcrumbs an
operating system leaves on a mounted volume. macOS writes `.DS_Store` and `._`
companions on a stick as soon as anything looks at one, and rewrites them
afterwards; counted as changes, they make a drive that is different every time
it is looked at, and a drive copied every time it is looked at. A drive that
changes on its own anyway is copied at most once every five minutes, and the
log says which file will not hold still. A drive this program writes is never
held back by that: a write is a real change and is stored at once.

A track counts as the library's if a file there has the same name and length,
which is true of everything on a drive this wrote. Where that fails the drive's
file is hashed the way the duplicate finder hashes one — the audio alone, tags
skipped — so somebody else's copy of a record you own is linked rather than
stored again, however they named it. Rendered stems count too: a companion row
is derived from its parent rather than stored, so nothing in the collection's
track list names `Punches-vocals.wav`, and without saying so every stem on every
drive would come back as music the library has not got.

**A row the collection has whose file the disk has lost is put back**, off the
drive, at the path the collection already gives it. That is the greyed-out
track, and it is the one repair that cannot be done afterwards: the names are in
the collection, the music is on the stick, and once the stick is gone neither
half answers for the other. It happens whichever of the three settings below is
chosen, because a row that cannot be played is broken rather than absent.

What is left is music the library genuinely has not got, and there are three
things Settings can do with it:

- **Copy it into the library** (the default) — the music lands under the
  library's own artist folders and joins the collection, where it can be
  analysed and played. A file already there is never written over, and a stem
  goes beside the record it was cut from rather than becoming a record.
- **Copy it into the backup** — the copy holds the music too and can be put
  back on a stick as it was, and the collection is left alone.
- **Note what was on it** — the databases and analysis are kept and the music
  is named in the manifest, not stored. Costs nothing, and the music is gone
  when the drive is.

The default is the expensive one deliberately. A library full of greyed-out rows
is a collection describing files nobody can find, and the copy that would have
answered for them was on a stick since lost, reformatted or taken to a gig by
somebody else. There is no recovering from that; every other outcome here is
measured in disk, which can be bought. Somebody who swaps sticks with strangers
all night has a real reason to change it, which is why it is still a setting.

Nothing is archived yet. A whole drive cannot be, since a zip holds contents
rather than links — but the copied half can: `PIONEER` could become one
`PIONEER.zip` with the links beside it, which is the next step once there are
enough of these to see what they cost. The log line after each one says how
much was carried, which is the number that decides it.

## What was changed on a stick comes back

Plug in a stick this collection has synced and it is read, off the window's
thread, for anything that has changed since: the grid, the hot cues, the memory
cues, the phrases, and the title, artist, album, genre, key and rating. What was
changed there and not here comes in. A line above the list says how many tracks,
with **See changes…** and **Undo import** beside it.

The stick is compared with itself rather than with the collection. The two
differ without anybody having touched either — a stick keeps a tempo to two
decimals and a phrase to the beat — so what each part of a track said is noted
when the two last agreed, and only a part that has moved since is looked at.

It is decided a part at a time. Hot cues set on a deck and a grid slid here are
two changes and both are kept. The same part changed in both places is a
question, and nothing is touched until it is answered. So is a stick written
before those notes were kept whose files have changed since: something did it and
nothing says what.

**Changes from drives…** in the drive menu lists what has come in, each with an
**Undo**, and what is waiting on an answer. Undo puts back only what came from
the stick and only where nobody has changed it since. The older grids, cues and
phrases are in the track's own history as well. The music files are never
written: a title from a stick changes the collection, not the tag.

A track is its audio. A sync puts the collection's title, artist, album, year
and rating on the stick, whatever the file's tags say, so a name that came in
stays in; where only those have changed it writes the databases and prepares
nothing again. A name changed in both places stays on the stick as it is until
it has been answered. A track the stick lists under another file name is looked
for by its sound, and found even as an MP3 of the FLAC that was put there. What
is different about that one is asked about, never taken, because whatever filed
it again wrote all of it afresh.

**Settings ▸ Changes made on a drive** is *Import when I plug it in*, or *Ask me
first*.

A grid that is not one steady tempo still comes back as a tempo and a downbeat,
because that is all a collection keeps. My Tags and track colours are not
brought in. A stick this collection has never written is left alone: there is
nothing to say what on it is a change.

## What was played comes back

A player writes a history to the stick it played from: every track it loaded,
in the order it loaded them, one session a night. It is the only thing on a
drive the collection cannot produce for itself, and it is the record of what was
actually played rather than what was prepared — so when a drive is copied, its
history is read back and becomes playlists.

They land in a folder named after the drive. A CDJ-3000X and every other newer
player writes its history into the OneLibrary database, with each session named
for the day it was played, and that day is the playlist's name. A CDJ-3000 and
every player before it writes into `export.pdb` instead, a numbered list each
time the stick is mounted — `HISTORY 001`, `HISTORY 002` — with no date
anywhere, so those are named for the day the player last wrote the file as well
as their number: `2026-10-31 HISTORY 001`.

Reading the same drive again replaces those playlists rather than making a
second set: a session that comes back as it was, or as it was with more on the
end, takes the place of the earlier reading. One that carries the same name but
is not the earlier list grown is another night, and is kept beside it with a
`(2)` on its name. A numbered session goes by its number rather than its whole
name, because a sync starts a drive's history over, so a CDJ-3000 calls the
first session after every sync `HISTORY 001`, and the day in the name moves
whenever a player writes the file again. A track the drive played that the
library does not have is left out and counted, rather than making a playlist
with holes in it that look like tracks.

A sync writes both databases with no history in them, so a drive's history
has to be read before anything is written to it. It is read the moment the drive
is plugged in, again whenever a player writes to it while it is in, and once
more just before a sync writes it — whether or not **Keep a copy of every
drive** is on, and whatever else is running.

One limit worth knowing. The folder is `History/<drive>` — the collection's
playlists have one level of folder, not two, so that is a name with a prefix
rather than a folder inside a folder.

## Recording a set

**REC**, in the dock beside **LOG**, records what an input hears into a WAV,
and pressing it again stops. While it runs it reads as the time recorded, in
red, with a meter beside it for each channel, which turns amber within 6 dB of
full scale and red at it. rekordbox now asks for its paid plan for this.

What it records from is in Settings, under **Recording**: the machine's
default input, or any other one plugged in, and which of its channels carry
the master. A DJM's USB send is several stereo pairs, and the master is on
whichever the mixer is set to send it on, so with more than two channels
there is a choice of pair. Set the mixer and Settings to the same one. An
interface's line in is usually 1–2. The input is kept by the identifier the
sound system gives it rather than by its name, so two of the same interface
are told apart; one that is not plugged in says so in Settings, and pressing
**REC** says so again rather than recording something else.

Sets go in `~/Music/Booth Recordings`, beside the library, unless Settings says
somewhere else. Each one is named for when it started, as every other name
Booth writes is, in UTC: `Set 2026-11-03 231403.wav`, so a set that runs past
midnight or a clock change still sorts where it began.

The file is 24-bit at whatever rate the input runs at, and it survives the
night going wrong:

- **A crash, a pulled cable or a flat battery** leaves a file that opens. The
  header is rewritten every two seconds, so what is lost is at most the last
  two.
- **A long set** carries on in a second file before the first reaches the
  4 GB a WAV can hold: `Set … (part 2).wav`. At 48 kHz that is nearly four
  hours a file.
- **The disk** is never waited on by the input. What the input sends is
  queued for a writer of its own, and if the disk stalls for longer than the
  queue holds, the time lost is counted and said when the set stops rather
  than heard as a stutter later.
- **The machine** is kept awake while it records, because a laptop that
  sleeps mid-set stops the recording.
- **Room on the disk** is worked out when it starts and logged as hours, with
  a warning if there is less than one.

When it stops, the log says how long the set was and where it went, and
whether any of it was at full scale: a send in the red is something to turn
down before the next set, and it cannot be heard until somebody listens back.

On a Mac the first press asks for the microphone, which is what macOS calls
any audio input. Say yes: without it the recording is silence, which macOS
does not count as an error. A set that comes back as nothing but zeros is said
to be, with where to allow it.

Recording has not been tried against a real mixer yet. It has been run from
Linux's `null` input, end to end, which shows the file side and the
dropping. Whether a DJM's send arrives at the length it was recorded for is
what `booth/tests/recording_live.rs` measures, run beside one:

```sh
BOOTH_RECORD_INPUT="DJM-900NXS2" BOOTH_RECORD_PAIR=3 \
    cargo test -p booth --test recording_live -- --ignored --nocapture
```

## What it does not do yet

- **Three players read a drive this writes from their own slots:** a CDJ-3000
  on firmware 3.22, from the legacy `export.pdb`, which is the only database it
  reads; and a CDJ-3000X on firmware 1.40 and a CDJ-1500X on firmware 1.10,
  AlphaTheta's newest, from `exportLibrary.db`. The CDJ-3000 plays over Pro DJ
  Link too, and the 1500X off one with the 3000X hosting it, cues and all,
  though it does not need to — it mounts the stick itself. Three models rather
  than one is worth having: what goes on the stick is not shaped to a single
  player's quirks.
- **Nothing older than a CDJ-3000 has been seen to open one.** A CDJ-3000 on
  firmware 2.05 rejected an earlier `export.pdb` outright, though it parsed
  under two independent parsers; what it took to get one played on 3.22 is in
  `docs/onelibrary-gist.md` §6, and which of those changes were necessary is
  not known. Every older deck reads the same legacy database, so that is the
  best evidence there is for them short of one. Choosing an
  older target in Settings changes what is *checked* and what the drive
  *carries*, which is real and useful, but it cannot make a database a player
  refuses acceptable to it. Everything a nexus deck reads is written; whether
  it loads has not been demonstrated. **Try a stick on the hardware before the
  night.**
- **Phrase data and the three-band waveform have both been seen on a
  player.** The phrases were drawn under the waveform on a CDJ-1500X with the
  section names and boundaries this program wrote, and the three-band waveform
  has been seen drawn from a drive this wrote since 0.0.9 brought its bytes to
  the scale and order real files use.
- The waveform colours are a judgement call rather than a match: what rekordbox
  puts in those three bits for given audio is not published, and ours has never
  been compared against a real export column by column.
- Stem colouring needs the kit rendered first, which is minutes a track.
- Cueing by the words needs a recogniser installed separately, and a stem kit
  rendered first — so the first track costs minutes twice over. What it hears is
  whatever Whisper hears: a heavily processed vocal, a language it was not told
  about, or a chopped-up sample comes back as noise, and a hook found in noise is
  a cue in the wrong place. The inspector shows how many lines were heard, what
  it decided the hook was, and where the words came from, so a bad reading can
  be seen to be one — and the words can be corrected by hand from there.
- Genre is a model's opinion, and an optional one: it is off until switched on
  in Settings, needs the Discogs-EffNet file installed separately, costs about
  thirteen seconds a track on top of the analysis, and files a record where
  Discogs users would have, which is not always where you would. Where it is
  sure of a genre it also picks the octave of the tempo, from a table of the
  tempos genres are played at, and it is as wrong there as it is about the
  genre, or as the table is about the record. A genre the
  file's own tag carries is read in and defended — a disagreement is asked
  about rather than settled. One can be typed in from a question in **To
  review**, and a typed one is asked about before a later hearing replaces it.
- Key detection is right about 37% of the time on a real library, and confuses
  a key with its relative major or minor about 18% of the time. It is shown with
  its confidence for that reason.
- Cues and grids are never written back to the source files — they live in the
  collection and on the drive. Names can be, on request.
- A grid a player bent cannot be held in the collection, only the tempo it was
  written at, because a collection keeps a tempo and a downbeat rather than
  every beat time. That is why a track whose drive copy is kept is not written
  again.
- What a CDJ-3000X actually writes into the OneLibrary edit counters after an
  edit on the deck has not been published by anyone, so the file timestamps are
  doing most of the work. A deck that edited a track without touching its
  analysis files would go unnoticed.
- The reader for those analysis files was written from the same understanding of
  the format as the writer, so the two agreeing says nothing about whether
  either matches rekordbox. What it is for is reading back a file this program
  wrote and a player has since edited, which it is tested on; the check against
  an independent parser is the round trip in `rekordbox_export`.
- One deck, and no pitch, sync or mixing — it is for auditioning, not
  performing. The spec asks for two decks eventually.
- Playback resamples linearly, which is right for auditioning and is not what
  anyone would master through.
- Cue colours are assigned by slot rather than chosen.
- WMA needs ffmpeg installed to be decoded at all; nothing in Rust decodes it.
- Two files with the same name by the same artist that both go on a drive as
  an MP3 — a `.ogg` and a `.flac` bound for a nexus deck, say — land on the same
  path, and the second write replaces the first.
