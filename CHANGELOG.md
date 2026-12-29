# Changelog

Every release Booth has tagged, newest first.

Dates are the day the tagged commit was made, by the clock of the machine that
made it. Two of them disagree with the website's release list by a day, where
that page took the date in UTC instead; the tags are what this follows.

The first and third releases were tagged `0.01` and `0.03` and renamed to
`0.0.1` and `0.0.3`, which is the naming every other release uses and the naming
used here. Both old tags are still in the repository, pointing at the same two
commits as their new names.

## 0.3.0 — 29 December 2026

Missing tracks matched with the ones already in the collection, **Fix grid** back
inside the window, grids from a CDJ that start before the music does, memory
cues that keep their words, and a **Jump** button on each line of the lyrics.

**Missing tracks**

- Tracks from a USB stick are no longer listed as missing once the stick is out,
  if the collection has the same audio. Tracks imported from rekordbox had never
  been compared this way. Booth now reads their audio in the background, which
  may take a while the first time on a large collection.
- A track on a stick that is unplugged can't be read until it is plugged in again.
- **Missing tracks** looks through the collection as soon as it opens, before you
  search any folders. The same title and length is enough to be offered when one
  artist is blank or the two share a name.
- **Join to this one** makes a missing track and the one you already have a single
  track, where there used to be two tracks on one file. **Undo** separates them
  again, there or in **Duplicates**, even after a restart.
- Tracks are joined without asking only if you have set matches to be relinked
  automatically, the audio is identical, and they don't both have cues you set.
- Importing from a drive no longer copies in a track the collection already has,
  where the audio of both has been read.

**Grids and the track's buttons**

- **Fix grid**, the grid, key and loudness readings, and buttons such as
  **Re-analyse** and **Restore grid, cues or phrases…** were drawn below the
  bottom of the window in 0.2.9. They are back, and scroll where the window is
  too short for them all. The track list is about three rows shorter to make room.
- A CDJ-3000X can save a grid whose first beat is before the start of the track.
  Booth now leaves that beat out, and the next sync writes the grid back to the
  stick without it. This was found on a track that played off the beat with
  instant doubles; the mended grid hasn't been tried on two players yet.
- A track mended by a sync is no longer offered for mending again straight after.

**Lyrics and cues**

- Analysing a track that already has lyrics with times names its memory cues after
  the lines. It used to replace them with "Vocal 1" and "Vocal 2". Cues you set,
  and those from rekordbox, stay as they are.
- **Cue from lyrics** no longer passes over tracks this has already happened to,
  so one press names their cues again.
- Finding lyrics with times names the "Vocal 1" and "Vocal 2" memory cues already on
  a track, where a line starts within a bar of one. Only the name changes, and the
  earlier names can be put back.
- A voice that comes in on a single word is named for that word.
- Once **Cue from vocals** has listened to a track, each line in the **Lyrics**
  panel has a **Jump** button. It goes to where a cue for that line belongs, and
  pressing an empty cue button then sets it there.
- Long lines in the panel wrap, where they used to run off its edge.
- When **Cue from lyrics** finds lyrics with no times, it says that no cue could be
  set from them and that **Cue from vocals** can listen for the lines instead.

**The window**

- Booth opens at the size it was left, and maximized or full screen if it was left
  that way. Its position isn't kept. This hasn't been tried on a Mac yet.

## 0.2.9 — 26 December 2026

Changes made on a USB stick imported when it is plugged in, better files offered
for the tracks that have poor ones, duplicates you can listen to, and the
RoFormer stem separator inside the app.

**USB sticks**

- Plug in a stick this collection has synced, and what was changed there and not
  here is imported: the grid, hot cues, memory cues, phrases, title, artist,
  album, genre, key and rating. A line above the list says how many tracks, with
  **See changes…** and **Undo import**. Your music files aren't touched.
- It does this without asking first. To be asked, set **Settings ▸ Changes made
  on a drive** to **Ask me first**.
- Something changed in both places is asked about, and a sync leaves the stick's
  version alone until you answer.
- A sync now writes the collection's title, artist, album, year and rating, where
  it used to take the names from the file's tags and leave ratings out. The first
  sync with this version may list many tracks as changed because of it. Most need
  no audio prepared again.
- A track filed on the stick under another name is recognised by its sound.
- A file another program put on the stick is compared by its audio before a sync
  writes over it. A different song with the same title used to be overwritten.
- A grid slid by hand in Booth is now written to the stick as you left it.
- The summary beside **Sync** no longer covers **Playlists on this drive** and
  **Switch drive**. Where there isn't room for it all, the drive gets a line of
  its own.

**Better files and low quality**

- **Duplicates** opens with **Better files**: other copies of the same recording
  that sound better, or sound the same in less space, such as a FLAC for a WAV.
  Both can be played. Nothing changes until you press **Swap**, grids and cues
  move with the audio, and a swap can be undone, even after a restart.
- A swap leaves the old file where it is. Moving it to the trash is a separate
  button that says what you lose and asks first.
- Where the two files don't line up to the millisecond, the track's stems are
  dropped and have to be made again. Undoing the swap brings them back.
- **Low quality**, in the sidebar, lists tracks with a low bitrate or sample
  rate, and those that sound like less than they claim: "FLAC, sounds like 128
  kbps". A **Quality** column says why, and `quality:low` finds them in the search
  box.

**Duplicates**

- Every copy has a play button, its length, format and size. Rest the pointer on
  one to hear it and to see its tags, cues, playlists and the rest, with what
  differs from the copy being kept in amber.

**Stems**

- On Apple silicon with macOS 14, Booth.app carries what the **RoFormer** runs
  through, so it needs nothing installed. The download is about 70 MB bigger.
- `mlx-audio-separator` is found as well as `audio-separator`, and Settings has a
  **Program** field for one kept somewhere else.
- The voice is separated with a newer model, a 205 MB download where the old one
  was 639 MB. On three short test songs it did about as well.
- The app asks before it downloads the RoFormer's models, and no longer downloads
  demucs's model a second time.
- Programs installed with Homebrew are found when Booth is opened from the Finder.

**The list and the sidebar**

- A drive's copy of a track the collection already has on this computer is no
  longer listed beside it, or counted as missing when the drive is out.
  **Duplicates** still shows both.
- Tracks that were only ever streamed have a **Streamed** list of their own, and
  no longer count as missing.
- Playlist folders open and close with a click. They start closed, and stay as
  you left them. Hold a dragged track over a closed one to open it.

**Speed**

- Identify, lyrics lookups and tag writing each work on four tracks at once.
- An analysis running on its own uses every core, where it used half of them.
- Tags can be written to a track as soon as its analysis is finished, without
  waiting for the rest.

## 0.2.8 — 25 December 2026

A sync that keeps the playlists another computer put on a USB drive, earlier
grids, cues and phrases that can be put back, track lengths in the list, and
missing files in the sidebar.

**USB drives**

- Syncing a drive that another computer had written took every other playlist
  off the player, leaving the music there with nothing listing it. Playlists and
  tracks that this collection didn't put on the drive now stay, whether another
  copy of Booth or rekordbox did, and **Keep** on the sync sheet names them.
- To put back what an earlier sync took off, open **Sync** on the computer that
  put it there. **Put back** counts the tracks still on the drive that nothing
  lists, and **Write to drive** lists them again without copying them. Every
  computer that writes to the drive needs this version, because an older one
  still drops them.
- A playlist of the same name in the same folder becomes one: this collection's
  order, then the rest of what was in it.
- A playlist you renamed or deleted since the drive was last written stays on it
  the first time, because older versions didn't record which were theirs.
- **Take these off the drive** makes the drive only this collection's, for one
  write. The drive's databases are copied to `~/.cache/booth/drive-databases/`
  before that, and before a write that keeps things.
- A drive whose databases can't be read isn't written unless you tick **Write
  without keeping it**.
- `booth-cli add` no longer fails on some drives rekordbox wrote.

**Earlier grids, cues and phrases**

- Each time a track's grid, hot cues, memory cues or phrases change, the way
  they were is kept, up to 100 for each track. **Restore grid, cues or
  phrases…**, on the selected track and in its right-click menu, shows them and
  puts back the ones you tick. What a restore replaces is kept too.
- It starts with this version, so changes made before it can't be brought back.

**The list**

- A **Length** column, after Title, which sorts. Until a track is analysed the
  length is the one its file gives.
- Numbers keep their width when the window or a panel is resized, and the names
  share the rest. Where there is no room, whole columns drop out, Stems first,
  and come back when there is. The header's right-click menu marks them **(no
  room)**.
- A column can be dragged as wide as there is room for, and double-clicking its
  boundary fits it to what is in it.
- Number columns go back to their usual widths once, the first time this version
  opens.

**Missing files**

- **Missing**, in the sidebar's collection section, counts and lists the tracks
  whose file isn't where the collection says. It keeps itself up to date as
  drives come and go.
- Location shows a path from its beginning, in red where the file isn't there.
- A folder whose name only starts like your home folder's is no longer shortened
  to `~`.

## 0.2.7 — 24 December 2026

rekordbox's phrases read as rekordbox has them, a way to put your ruleset's hot
cues on a track that came with its own, and missing files found under any name.

**Phrases**

- Phrases imported from rekordbox's library on the computer were noise: most
  tracks got none, and the rest one to three at random. They are now read as
  they are, verses and choruses included, and there is a new **Verse** section.
- The wrong ones are dropped when Booth opens. **Import from rekordbox…** again
  to bring in the real ones. It fills only tracks with no phrases, so a track
  Booth has found its own phrases for keeps those.
- Names on the phrase strip have a solid band to themselves above the waveform,
  and a short block says **BRK** where **BREAK 16** doesn't fit.

**Hot cues**

- **Replace hot cues**, on the selected track, swaps all its hot cues for the
  ones your ruleset gives it, those from rekordbox and those you set included.
  Memory cues stay. **Put hot cues back** undoes it for the last track you did,
  until Booth is closed. Both are there only with a ruleset other than Booth's
  own.
- An analysis that kept cues in the way of your ruleset now says so.

**Missing files**

- A search now opens the files it walks and finds the track by its tags, size or
  audio, whatever the file is called. It takes longer for it, most of all on a
  USB drive. A file that is only online is never downloaded to look at it.
- Every file that could be the track is weighed and the best one offered, where
  it used to be the first.
- Where another file or another missing track fits nearly as well, the find says
  which, and is never relinked without asking, however sure it is.
- A file of another length is now a less sure find, unless its exact size or its
  audio says it is the same one.
- A converted file, such as an MP3 of a missing FLAC, scores far higher than it
  did, and is found by its name when it has no tags. It is never put above 92%,
  so relinking without asking at 95% leaves it for you.
- **Search this computer** no longer goes through a Mac's whole disk by way of
  `/Volumes`. Music kept outside Music, Downloads, the cloud folders and the
  library folder may have been found only that way; **Find missing files…** takes
  any folder.

## 0.2.6 — 24 December 2026

A volume level to normalize to, with the stems taken along; the loop that is
playing saved on a hot cue; a minimum for what is worth being asked about; and
missing files found by their length, by a size new tags would explain, and by
names spelt another way.

**Normalize volume**

- **Set loudness** is now **Normalize volume**, and Settings has a **Volume
  level** for it, from −9 to −24 LUFS. It is still off until you turn it on.
- The level starts at −18. **Re-encode** used to go to −14, so set it to −14 to
  keep what you had.
- A track's stems now go with it, all by one gain, so the balance between them
  is kept.
- Running it again at another level moves tracks that are already normalized,
  in the same files. The originals are never written to. A track re-encoded
  before this version gets one more new file the first time.
- Nothing is limited or compressed, so a track with high peaks may stay quieter
  than a loud level. Booth says how many did when the run ends.
- Normalizing a track no longer means analysing it again, and a track moved to
  another level is written again the next time its drive is.
- The new files are 24-bit FLAC, which take more room than before.

**Loops on the deck**

- Setting a hot cue while a loop is running saves the loop on it.
- While a hot loop plays, **4** and **8** halve and double the loop saved on the
  cue along with the one on the deck. There is no undo; the other button puts
  the length back. Resizing one of Booth's own loops makes it yours, so it
  stays when the track is cued again.

**To review**

- **Hide the N below …** on a group stops showing matches, genres and found
  lyrics less sure than you choose, and **Show finds** does the same for missing
  files. All four are in Settings under **Show for review**, and all start at
  showing everything.
- What is hidden is kept: the group says how many there are, and **Show them**
  brings them back. They are left out of the amber count and the **Next** line.
- Nothing is approved automatically below the minimum. Raising a minimum past an
  automatic approval raises the approval with it, and lowering it again doesn't
  bring the approval back down.

**Missing files**

- A file the same length as the missing track is now a surer find, and much
  surer where the title, artist or album agrees too. One of another length says
  so, and loses nothing for it.
- So is a file whose size differs only by what new tags or a cover would add,
  and one within 2% gains a little.
- An artist and title spelt another way, with a typo or an accent out, now
  count as a match, in the file's tags and in its name. A dub is still not taken
  for the vocal, nor Part 1 for Part 2.
- Finds score higher than they did. If you have missing files relinked without
  asking above a confidence, more of them will be.

**Tags**

- An AcoustID fingerprint in the inspector is one short line after every other
  tag, where it used to fill the panel. Click it to copy the whole of it.

## 0.2.5 — 23 December 2026

Hot loops that play as loops, hot cue rules that can be chosen or written in
plain English, cues you set kept when a track is cued again, tags brought up to
date from the list, a search that reads genre and remixer, and buttons that say
what they do.

**Hot cues**

- G and H are now two-bar loops, on every record: H on the last phrase and G on
  the one before it. Where the record ends on an outro, both move back a phrase.
  E and F share what E to H used to be filled with.
- Hot cue A goes on the start of a record only where its line sings the title
  and is sung nowhere else. A line sung again later has A on the later airing.
- **Settings** has a **Hot cues** section. Booth's own rules are the default;
  two others put one cue on each phrase, and **Add a ruleset…** takes rules in
  plain English, showing how it read them, any word it didn't understand, and
  where the buttons would go on the selected track. Choosing one moves no cues
  until a track is next cued or analysed. `booth-cli` and the batch window still
  cue by Booth's own.
- A cue you placed, moved, named, coloured or looped, one saved on a player and
  one brought from rekordbox now stay when a track is cued again. Cueing used to
  replace every cue on the track, with no undo, and so did finding its lyrics.
  Finding lyrics now changes no cues at all. **Redo all** on Analyse still
  starts a track over, and says so.
- Collections from before this don't say who placed a cue. Those from rekordbox
  and hot cues with no name are taken as yours; one of Booth's that you only
  dragged or renamed can still be replaced once.

**Loops on the deck**

- Pressing a hot cue that is a loop plays it as one, where it used to jump there
  and play on. **L**, or **↻** on the transport, leaves the loop and goes back
  into it.
- Right-click a hot cue to make it a loop of 1, 2, 4 or 8 bars, or to take the
  loop off.
- **4** and **8** on the transport start a loop of that many beats. In a loop, 4
  halves it and 8 doubles it. The running loop is shaded on the waveform.

**Tags**

- **Update tags…** on a row, a selection or a whole folder lays the file's tags
  beside the collection's wherever they differ, and each track can take the
  file's, write to the file, or be left. Nothing changes until **Apply**.
- A file retagged in another program is read again when its row comes onto the
  screen, and what changed in it is taken without asking. The first time a track
  is seen, only blanks are filled.

**Finding and adding**

- A bare word in the search bar now looks in the genre and the remixer as well
  as the artist, title and album, and `artist:`, `title:`, `album:`, `genre:`
  and `remixer:` look in one. The remixer is read from the file's tag, from
  rekordbox, or from a title such as "Opal (Batu Remix)".
- Quotes in a search hold words together, as its help always said they did.
- **Add music** has **Files…** beside **Folders…**, for single files.

**To review**

- Every question has a play button, and Space plays the open one.
- **Edit…** on a question takes a title, artist, album, year and genre typed by
  hand, where none of the answers is right.

**Buttons and menus**

- Each action has one name everywhere. **Quick cues** and **Precise cues** are
  now **Cue from lyrics** and **Cue from vocals**, **Stems** is **Make stems**,
  the three names for looking up words are **Find lyrics**, **My Settings** is
  **Player settings**, and **In here twice** is **Duplicates**.
- Removing tracks or deleting a playlist can be undone for 30 seconds, with the
  cues, tags and playlist places put back.
- Each batch button has a menu with **Only new** and **Redo all**, which used to
  need Shift. Shift still works.
- The **Next** line said tracks would not play on a CDJ when most only had a
  guessed tempo or no grid. It now says they need attention, and gives a number
  that won't play only where there is one.

**Command line**

- `booth-cli add` puts files on every rekordbox drive plugged in, or on the ones
  named with `--drive`, at the end of one playlist, and keeps everything already
  there. It has not been tried on a drive rekordbox wrote: use `--dry-run`
  first.

## 0.2.4 — 16 December 2026

The genre column filled in for tracks that came from rekordbox, names typed in
the inspector kept as the answer they are, a missing-file find coloured by how
sure it is again, and tests that hold the rules about renaming files and
writing tags in place.

**Genres**

- The list's **Genre** column was nearly always blank for a track brought in
  from rekordbox. The import now fills a blank genre from rekordbox's, and an
  analysis fills a blank genre from the file's own tag before weighing what it
  heard. A genre that came from rekordbox rather than the file or the model is
  asked about, in **To review**, instead of being replaced.
- **Check library** offers the file's genre for a track that has none, for
  tracks analysed before this, behind the footer's approval like everything
  else it reports.

**Names**

- An artist or title typed in the inspector now counts as an answer. Before,
  it still counted as a guess off the file name, so the next **Identify** that
  found no fingerprint put the file name back over it without asking, and a
  fingerprint at the threshold replaced it. Only the field that was changed is
  vouched for: typing a year leaves a guessed artist a guess.

**Missing files**

- In **Missing tracks**, a find is green again when the name and size both
  match and amber when only the name does, as it was before the sheet became a
  choice. The percentage stayed but the colour had been lost, and down a long
  list the colour is what tells the two apart.

**Files are changed only when asked**

- Booth renames a file only when a **Rename** question is answered yes in the
  review inbox or a row is ticked in the collection check, as before. A test
  now fails if a new way to rename a file appears anywhere in the source, and
  another does the same for writing tags into a file.
- Eight fixes from the last two releases could be undone without a test
  noticing, every one of them about what reaches the file or the screen. Each
  now has a test that fails without it, run on the settings a new Booth starts
  with.

## 0.2.3 — 13 December 2026

Background work on three queues of its own instead of one at a time, a window
that shows how fast Booth is on this computer and sets the worker counts from
it, every tag in a file shown and editable in the inspector, the library folder
no longer read as an artist, and a genre guess that says what it did.

**Background work**

- Quick work (lyrics, genre, tag lookups and writes, the iTunes Store, import,
  rekordbox, a shallow check), long work (analysis, conversion, searches for
  missing files, a deep check, transcription, sync) and stem separation each
  have workers of their own, so a lyrics lookup no longer waits behind an
  analysis of the whole collection, and nothing waits behind a stem render.
  Long work and stems run at a lower priority than the window.
- Two jobs that would write the same file, tags, ReplayGain, drive or stems
  take turns; the jobs behind them go ahead.
- The query bar names the oldest running job and counts the rest, and its
  list has a **Stop** for each.
- Opening **Find missing files** or **Missing tracks** no longer checks every
  track's file on the window's thread; the sheet fills in when the answer
  lands.

**Performance**

- **Performance…**, in Settings and in the list of running work, shows how
  fast Booth has been on this computer: frame times with nothing, quick work or
  long work running, which part of the window each frame went on, every frame
  over a tenth of a second with what was running, and for each kind of job how
  long it waited and ran. The quick and long worker counts can be changed
  there, and when the numbers argue for a different count it says so and why,
  with a button to apply it. Nothing changes without that press, and nothing is
  sent anywhere: the numbers are kept in `performance.json` beside the
  settings.

**Tags in the file**

- The inspector lists every tag the file holds, as its format names it (a
  Vorbis comment, an ID3 frame with its description, an MP4 atom), with a
  plain name beside the familiar ones. Text tags can be changed, taken out or
  added; pictures, ratings and private frames are shown and left alone.
- Nothing is written until a sheet has shown each tag that would change, old
  beside new, and **Write these into the file** is pressed. Only those tags
  are touched, the write is refused if the file has changed since it was read,
  an ID3 tag stays at the version it was, and the file is read back to check
  each tag took. The collection's title, artist, album, year and genre follow
  the file where the write changed them.

**Artists and genres**

- Untagged files kept directly in the library folder (`~/Music/Booth` unless
  it was moved) came out by an artist called "Booth", and a tag write could
  then put that in the file. A file's folders are now read as artist and title
  only below the library, below a folder an import was pointed at, or below a
  home folder or drive.
- A tag write that would give a file an artist taken from a folder above it
  waits in **To review**, saying why it is asking.
- **Check** reports tracks already filed under a folder name as their artist,
  as a question, and offers **Unname N tracks filed under a folder**. That
  changes the collection only, and marks them for a fresh fingerprint lookup.
- **Guess genre** fills a blank genre without asking, as before, but now lists
  it under **Applied** and counts it on the line after the job. A guess that
  would replace a genre waits in **To review** unless the genre threshold is
  set and the model was at least that sure, and one that agrees with the
  genre a track has is counted as already right. The job used to end on a bare
  "Hearing the genre finished" whatever it had done.

## 0.2.2 — 10 December 2026

A rekordbox library imported from the computer it is on, the tracks it has no
file for found or bought again, the cue rules written down as a numbered spec
the code follows, demucs's model fetched only after asking, and downloads in a
window of their own.

**Importing from rekordbox**

- Where rekordbox is installed, **Add music** becomes a menu with **Import from
  rekordbox…**: everything, the tracks alone, or a tick each for track info,
  beat grids, keys, cues and loops, phrases and playlists. Booth finds the
  library where rekordbox's agent wrote it down, then in the usual place;
  without one, the button is the plain button it was.
- Grids come across beat for beat from the analysis files beside `master.db`,
  so a grid bent by hand stays bent, and the phrases with them. What came from
  rekordbox is kept when Booth analyses the track for its waveform, loudness
  and energy; **Re-analyse** (shift) replaces it.
- Hot cues D to H land on D to H. rekordbox numbers them 5 to 9, skipping 4,
  and the import put D on E through G on H and dropped H — measured on a real
  rekordbox 7 library of 8,704 tracks, where no cue is numbered 4. Every memory
  cue comes across, where only the first did.
- Streaming and cloud entries — Beatport, TIDAL, SoundCloud, Apple Music,
  rekordbox's own cloud copies, 1,950 of that library's rows — are not added
  as missing files. They wait in **Missing tracks** with their cues, key,
  tempo, rating and playlists. The sampler's own sounds are left out.

**Missing tracks**

- **Add music → Missing tracks…** lists every track with no file on this
  computer, best rated and then most played first, and says what would bring
  each back: the drive to plug in (with how many tracks each would return), a
  USB drive rekordbox wrote, another computer's home folder, or a stream that
  never had a file.
- rekordbox cloud tracks come in from the file they were uploaded from where
  it is still there, and otherwise are found in the Dropbox or Google Drive
  folder on this computer by that file's name and size.
- **Search this computer** looks through Music, Downloads, the library folder,
  the Dropbox and Google Drive folders and every drive plugged in. The same name and size is a sure find, and they
  can all be taken at once; a name with the artist and title is a lead.
- The iTunes Store is asked about 25 at a time, matched by artist, title and
  length to within four seconds, with the price and a link to buy. Every row
  links to its search on Beatport, Bandcamp, Juno and Traxsource, and to
  Spotify and Apple Music for listening.
- **Find missing files**, in the bar along the bottom, looks in one folder and
  the folders inside it, and nowhere else, for the files of tracks that are not
  where the collection says. Before it looks it asks whether to relink only the
  missing files or to add any other music it finds there as well. It runs in
  the background, and a copy of a track already in the collection is not
  added again.
- Every file found for a missing track, by either search, comes with how sure
  Booth is that it is the one and why: the same name, the same size, the same
  audio (tags skipped, so a renamed or retagged copy still counts), tags that
  agree, the same folders. Nothing is relinked on its own unless **Relink
  without asking** is set, in Find missing files or Settings. Then the finds
  at or above it are used at once and written down with everything else done
  without asking, and the rest wait in **Missing tracks**. It starts off.
- **Missing tracks** lists the tracks with a find first, surest first, and
  keeps a tally of every file found since Booth started: how many are back in
  the collection and how sure the ones still waiting are. Every find is
  written to the log with everything it was weighed on: the found file's size,
  tags and audio hash beside what the collection knew about the track.

**Cues**

- How Booth places cues is now `docs/cue-rules.md`, numbered so a change can
  name the rule it changes, and the code follows it. Working it out settled
  sixteen places where the old rules could be read two ways.
- **Start** is a memory cue on the first downbeat, and **End** one where the
  sound stops — the last moment any of the waveform's three bands is louder
  than 30 dB under its own loudest — rather than the grid's last beat, which is
  wrong on a long tail or a run-out.
- A line has one button. E to H take the build, the instrumental stretch and
  the next most repeated line; the way in and the way out are markers. An empty
  A or C is filled by a build, then an instrumental stretch.
- Two commands cue from the words: **Quick Cues from Lyrics File**, at the
  times a lyric file gives, in about a second a track; and **Precise Cues from
  Words**, which times every line by when the recogniser hears it sung.

**Reviewing what lookups come back with**

- What a fingerprint, the genre model or a lyrics server is unsure of now waits
  in **To review**, in the Collection list, instead of opening a sheet over the
  window. Matches, genres, found words, tag writes and renames are one inbox,
  written beside the collection, so a long review can be left and picked up
  after a restart. Closing one of the old sheets threw its questions away.
- Each question says where a yes lands: the collection, the file's tags, a
  lyric file or the file's name. Return answers yes, K keeps what is there, L
  puts it off until after the rest.
- Matches, genres and found words show where their confidences sit, with
  **Accept the N at … or above**, and a threshold that answers new results
  without asking, set in Settings under **Answer without asking** or from the
  inbox. All three start off: a new install asks about every match, where it
  used to apply anything at 90% or above. A settings file that already has a
  threshold keeps it.
  Everything a threshold answers is listed with what it replaced.
- A **Next** line above the list names the most useful thing to do now, with
  its button. The running job's line on the query bar opens what is queued,
  any of which can be taken out, and a finished job says what it applied and
  left to review.

**Downloads**

- Booth asks before fetching demucs's model — 84 MB for standard quality, four
  files of 84 MB for high — saying how big, from where and to where, and
  fetches it itself rather than leaving demucs to do it unannounced.
- Every download shows its progress in a window of its own, beside the job
  queue rather than in it, so a separation's model no longer waits behind a
  1.6 GB recogniser download.

**Keeping up**

- With a collection the size of a real one, the window draws only the rows in
  view, so an idle frame at 8,700 tracks takes a few milliseconds where it took
  most of a fifth of a second.
- The collection is saved on a thread of its own, so an analysis no longer
  stalls the window once per track while `library.json` is written.
- Looking for player drives, and checking whether the files on screen are
  there, happen off the window's thread too, so a stick plugged in or a drive
  gone to sleep no longer freezes it every few seconds.

**Building it**

- The Pages workflow is on the Node 24 releases of its actions.

## 0.2.1 — 5 December 2026

Booth that works out of the box — the models fetched from inside it, whisper.cpp
and demucs carried in the app, an AcoustID key of its own — plus recording a
set, My Settings, a drive's history read back, and more formats converted.

The manifests stayed at 0.1.1 through this release, so a log or a User-Agent
from a 0.2.1 build says 0.1.1.

**Out of the box**

- Settings downloads the genre model (18 MB) and the recogniser's weights
  (large-v3-turbo, 1.6 GB, or base.en, 148 MB) from where their authors publish
  them, each checked against its published SHA-256, resuming where a cut-off
  download stopped. `booth-cli fetch genre|turbo|base` does the same.
- The recogniser and its model are found with nothing set, and Settings says
  which program and which weights will run.
- Booth.app carries whisper.cpp's `whisper-cli`, and on Apple silicon demucs
  with its own pinned Python and PyTorch, so stems need nothing installed.
- Booth carries its own AcoustID key; one in Settings or `ACOUSTID_API_KEY`
  still comes first.

**Recording a set**

- **REC** in the dock records the input chosen in Settings — a DJM's USB send
  is several pairs, so the pair is chosen — into a 24-bit WAV whose header is
  rewritten every two seconds, so a crash loses at most the last two. A set
  carries on into a second part before a WAV's 4 GB limit, and Booth says when
  the send was in the red or was all silence, which is what macOS gives an app
  refused the microphone.

**Drives**

- **My Settings**: all 46 player settings, grouped as rekordbox groups them,
  editable, taken from a stick, and written on sync only where a drive has none
  of its own. `booth-cli settings <drive>` prints what a drive sets.
- A CDJ-3000's history is read out of `export.pdb`, and a drive's history the
  moment it is plugged in; a night read again replaces its earlier reading, and
  a different night of the same name goes beside it.
- Ogg, Opus, WMA and audio above 96 kHz are converted and carried onto drives,
  keeping their tags.
- The READMEs name the CDJ-1500X among the players a drive has been played on.

**Cues and the words**

- D goes on the biggest drop in the part of the record its genre says.
- C is the second most repeated line, not the hook again, and a line that
  sings the title is the hook.
- A lyrics server that keeps failing is given up on for the run and a mirror
  asked instead; `Retry-After` is honoured; a refusal says why rather than
  blaming rate limits; and a 404 in a lookup's own address is no longer taken
  for the server answering 404.
- The name check's rows can be ticked and typed into, and names typed there
  skip the question tagging would ask.

**The library**

- A playlist opens in the order it was put together, shown as a column, and
  keeps a sort until its # is pressed again.
- The batch window is `booth-batch`, not `booth-gui`.

**Building it**

- The macOS app is built on macOS 15, signs nested code before the app's own
  executable, and compiles the bundled Python so nothing rewrites the sealed
  bundle; the workflow checks the seal before and after anything runs.
- `TODO.md` lists what the repository leaves for later.

## 0.1.1 — 29 October 2026

The tempo's octave taken from what kind of record it is, hot cues that mean the
same thing on every record, the words timed against the record rather than a
separated voice, and drive writes a failing stick cannot leave half done.

There is no 0.1.0. The manifests carried that number from just after 0.0.9 with
no tag behind it, and the release that follows 0.0.9 is this one.

**What kind of record it is**

- The genre, as one of the 400 styles Discogs files records under — Goa trance
  rather than progressive, tech house rather than hard house — heard by the
  Music Technology Group's Discogs-EffNet model, run in pure Rust. It is a
  switch in Settings, **Hear the genre of each track analysed**, off by default,
  and about thirteen seconds a five-minute track; it shows as a Genre column,
  a line in the inspector with the model's confidence, and the genre on the
  drive, and `booth-cli genre` asks it from the command line.
- The model is theirs, under CC BY-NC-SA 4.0, and is neither shipped nor
  downloaded: Booth looks for it in the setting, then `BOOTH_GENRE_MODEL`, then
  `~/.cache/booth/models/`. Its front end was checked against Essentia stage by
  stage: given Essentia's own 16 kHz audio the 400 activations agree to 0.0001,
  and from an MP3 through Booth's own decoder to 0.061, which is what Essentia's
  own resampling qualities differ by on the same file.
- A genre tag is somebody's answer, so the model's genre goes in the way a
  lookup's names do: a file with none takes it, one that agrees is left alone,
  and one that disagrees is asked about. What you choose there is kept, and
  later analyses leave it alone. **Guess genre** on a row's menu listens to one
  track for its genre and changes nothing else.

**Tempo, the grid and the one**

- The tempo's octave goes by the genre. Hip hop at 86 is counted at 86 and drum
  and bass at 172 at 172, and the tempo alone cannot tell them apart. With the
  genre switch on, the genre is heard before the beats are tracked, and each of
  the model's five surest styles votes for the octave nearest the range its
  genre is played at, as sure as the model was of it. The ranges are a table of
  76 club genres in twelve families, from R&B at 70–100 to frenchcore at
  190–220, each with the names it goes by (`genre_tempos.json`). A genre has no
  say where both octaves are more than a third of an octave from its range, and
  an octave is taken at 0.3 or more and ahead of any other.
- Where the model is off or not sure, the file's genre tag does the same, so a
  collection with no model still gets it. A genre felt at half is placed where
  it is written, as madmom and Essentia count it — dubstep and trap at 140 —
  which a listener agreed with on a second listen of three dubstep records.
  Halftime, which the table did not have, is its own genre at 80–90.
- The genre that placed a tempo is kept with the track, so measuring the grid
  again or analysing with the switch off keeps the octave; the logs say when a
  tempo was moved and from what. A tempo given by hand wins.
- The tempo is chosen by the metrical levels around a candidate, not the most
  periodic lag alone, which on a rhythm in threes over the four is a lag in
  threes: VogelAudio's Circuit Breaker read 86.67 where madmom and Essentia
  both have 130, and now reads 130.
- Measured against madmom and Essentia on 75 CC records, counting the 62
  tempos the two agree on or a listener has counted: Booth has 52 without the
  genre and 58 with it. Seven records read at double or half came right; one
  went wrong, a record a listener counts at 92 that the model hears as hardcore,
  which the table plays at 150–200.
- The beats go on the kick. They followed onsets over the whole spectrum, which
  a hat fills and a kick barely touches, and a record with a quiet hat on every
  off-beat had all 67 beats on the hat; on 25 CC records the beats sat half a
  beat off for over a quarter of the way on twelve.
- A record made at one tempo gets one straight grid, through its breakdowns
  too: 22 of the 25 now, 20 of them at a whole number of BPM to within a
  hundredth, where main straightened three. A record whose tempo moves is
  tracked as it was.
- The one is read from the backbeat and the harmony where the kick cannot tell
  — a kick on every beat hits all four alike, and on 8 of 18 records the winner
  led by 1 to 2 per cent. On eleven records with a sure reference every bar line
  is now right, where it was 16 per cent of them.

**Hot cues and the drops**

- A to D mean the same thing on every record, so a hand that has learnt a pad
  reaches for the same moment on the next: **A** the hook sung outside a drop,
  **B** the main break, **C** the hook sung in a drop at least eight bars from
  D, **D** the main drop. Each is left empty on a record that has none of it.
  E to H are the rest in time order, filled by what a set needs next: a way in,
  a way out, a build, an instrumental stretch of eight bars or more to lay
  another vocal over (`Instrumental · 20 bars`), and a second line the room
  sings.
- D is the first drop after the main break, not the loudest: a club record's
  drops are mastered about as hard as each other. B is the longest break, and of
  those within two bars of it the latest, and never one of two bars or less.
- No two hot cues sit within two bars of each other, because pressed, the
  earlier reaches the later before a hand finds the second button; the later
  becomes a marker and the button goes to whatever is next.
- A line the room sings has one button, at its best airing rather than its
  first, and a line inside a longer one ("praise you" in "I have to praise you
  like I should") gives its button to the longer.
- A word cue goes on the bar line before the line where the way in is clear,
  and never inside a word, and a line's start is found in the stem's breath
  before it rather than taken from a lyric timed against another pressing: on
  material with lyric times thrown off by up to 0.7 s, all 40 starts were found
  within 40 ms.
- The main drop and break are found by how much each bar plays — power and how
  far the low band climbs — rather than by the sections' names. With a kit
  rendered, the drum stem finds breaks the mix hides, such as a bassline plucked
  through a breakdown: eight bars of drums below a quarter of their range is a
  break.
- A loop a deck saved survives a stick being read back, and a rekordbox import
  keeps a cue's end; the waveform draws a loop's length along its flag.
- Each cue type is grabbed from its own third of the waveform, dragging a phrase
  boundary takes the section's memory cue with it, and a cue named for the
  words is renamed for the words it is dragged onto.

**The words**

- The recogniser reads the record itself, cut to where the vocal stem is
  singing, rather than the stem, whose separation scars it hears as syllables.
  On a spoken lyric over a synthetic band, eight lines: the stem put none
  within half a second, the whole record two, the record cut by the voice all
  eight.
- Words a lyrics server has only as text take their times from what the
  recogniser hears, lined up in order so a repeated hook's second airing cannot
  land before its first; each heard word now has its own time.
- After every change the words are written beside the track as `<name>.lrc`,
  the file every lyrics program looks for first. A lyric file Booth did not
  write is never written over.
- A lyric file is read for repeats the way a person wrote it: whole lines,
  then the pieces between punctuation, then runs of three words or more.
- The panels are **Lyrics**, **Cue Analysis** and **Lyric Frequencies**, each
  expandable; Cue Analysis opens with the buttons and what each is for, and
  **Copy** and **Copy with times** take the words out.
- The recogniser model worth having is large-v3-turbo; base.en is for trying
  the feature.

**Stems**

- A second separator, **RoFormer**, under **Separator** in Settings and
  `--backend roformer`: a band-split RoFormer for the voice, about three
  decibels cleaner than Hybrid Demucs, and demucs for the rest. It drives a
  locally installed `audio-separator` (Python 3.12 or 3.13, about 1 GB of
  weights), and wants a GPU or Apple Silicon: 29 minutes for 64 seconds on four
  CPU cores. Demucs stays the default.
- Stems fold away under their record, behind an arrow, with → and ← to open and
  close them.
- Long work no longer holds up the track in front of you: the deck's decode,
  a clicked row's picture and a re-measure run on a second worker, and the
  per-track buttons stay pressable and queue. A five-minute MP3 decoded in
  735 ms beside a demucs render, where it had waited about two minutes behind
  one.

**The drive**

- Every file written to a drive is landed whole — written beside its name,
  flushed and renamed — and read back off the device past the page cache, and
  the audio is compared with its source byte for byte. A drive that fails a
  write stops the export at the first failure, names the drive, and leaves both
  databases as the last write made them, so the stick still plays what it did.
- The machine is held awake while a write runs.
- A write that will not fit is refused before a byte is written, with both
  numbers; `--no-space-check` writes regardless. A file of 4 GiB or more is
  refused on a FAT32 stick before the write starts.
- `booth-cli audit <drive>`, and **What each player sees** on the sync sheet,
  read a drive and change nothing: where its two databases disagree, and for
  each generation of player the audio it cannot open and the analysis files
  it will not find. It works on drives other programs wrote.
- A write with no OneLibrary database removes a stale `exportLibrary.db` rather
  than leaving last week's for a CDJ-3000X to browse, and a write with one bad
  file keeps every good file's rows.
- A second write prepares only what changed: one track added to 400 in 0.52 s.
  The figures are on the site's Speed page, and `scripts/speed.sh` takes them
  on your own drive.

**Players and emulators**

- The three-band waveform has been seen drawn on a player from a drive this
  wrote.
- How to try a drive on a CDJ-2000NXS2's own firmware under QEMU, and on seven
  older players experimentally, with two ignored tests that boot a deck on a
  written drive. None of it has been run yet; it is not a hardware result.

**Fixed**

- The `._` files a Mac leaves beside every file on a FAT32 or exFAT drive no
  longer come in as a second, silent copy of every track. Imports and every
  command skip them, the window takes out any already in, and one in the
  library folder or on an external drive is deleted.
- A failed decode no longer leaves the deck loading for good.
- A lyric file with a run of lines stamped at one time no longer puts a cue on
  that time.
- The report under the cues no longer lists every marker as moved from Start.

**The project**

- Tempo measured against two trackers that are not Booth's, madmom and Essentia,
  kept in `scripts/reference/` and in ignored tests; seven records counted by
  ear, and three more agreed.
- A debug build writes `<file>.log` beside each track it analyses, with the
  numbers each decision was made on.
- Six bug reports against rekordbox and other writers turned into tests, which
  found three of the faults above.
- `scripts/make-bundle.sh` takes its version from the manifest when it is not
  given one.
- The website and the README brought up to 0.0.9 and then to this.

## 0.0.9 — 15 October 2026

A drive this writes plays on a CDJ-3000, and a track's loudness can be brought
to a level before it goes on one.

**The drive on a CDJ-3000**

Eight rounds against two players, each one a field a real export carries that
this did not, until a CDJ-3000 on firmware 3.22 browsed a drive and played
from it — from the slot and over Pro DJ Link — and a CDJ-3000X drew colour
waveforms, hot cues and phrases from the same stick. The account is
`docs/onelibrary-gist.md` §6; this is what changed on the drive.

- The legacy database, `export.pdb`, which the CDJ-3000 reads and the 3000X
  does not:
  - the one history row every real export carries, where the table was empty;
  - each data page described the way a real export describes it — the row
    count shifted down by three in the field this wrote a group count into,
    and the fixed tables in the page style of their own that real files give
    them;
  - a header page that points at its table's first data page, with the
    free-slot fill a real one has, where this wrote zeroes and a player had a
    header that led nowhere;
  - every table its own empty spare page, named in the file header's
    directory, where this named one page past the end of the file for all
    twenty tables — which is what had the whole database refused;
  - the browse menu's categories and sort orders, tables 17 and 18, written
    from the same definition as the OneLibrary `category` and `sort` tables
    where they were empty; a date, a bitrate and the id-like word real rows
    carry on every track row; the fill past the count on the tracks' and
    history's header pages; and sequence numbers 2 to 5 on the four fixed
    tables. With these the player saw the database and browsed it.
- The analysis files:
  - the `.2EX` in the order a real export uses, `PWV7` then `PWV6`, and the
    header word on `PWV4` that real files carry;
  - the word rekordbox puts after the column count of `PWAV` and `PWV2`, which
    this wrote with a nibble transposed;
  - an empty `PQT2` in the `.EXT` where rekordbox writes one;
  - the sixteen header bytes every real file carries; hot cues before memory
    cues; the three-band waveforms low, mid, high on the 0–127 scale a real
    file keeps — they were 0–255 and mid, high, low, and a CDJ-3000 hung
    loading every track — with the colour preview's six bytes related as real
    ones are and `PWVC` as the three band gains it is. With these the player
    loads and plays.
- A stem's three analysis files are looked at on every sync, not only its
  parent's, and a grid no player can draw — a file a deck had rewritten with
  beats before the start of the track — is written again without being asked.
  That was a CDJ-3000 crash four syncs had not cleared.
- `--no-onelibrary` on `booth-cli export`, for writing a drive with the legacy
  database alone when a player's trouble has to be pinned to one of the two.
- The window draws its three-band waveform from the drive's own encoding now,
  and redraws any picture cached in the old one.

**Loudness**

- A **Loudness** setting, off by default, with three answers: leave files as
  they are, write ReplayGain tags, or re-encode at the target. Booth had the
  levelling code and no way to ask for it.
- **re-encode** brings a file to -14 LUFS with a -1 dBTP ceiling and writes a
  new FLAC beside the original, carrying its tags across. The collection follows
  the new file and the old one stays where it was — the same shape a conversion
  takes, so a levelling that turns out wrong leaves behind the thing it was made
  from. This is the only one of the two a CDJ hears, because the level is then in
  the audio.
- **tags only** writes ReplayGain tags against the -18 LUFS reference and leaves
  the audio alone. No generation loss, nothing to undo, and no player AlphaTheta
  makes reads them. FLAC and MP3 only: a wav has no standard ReplayGain tag, and
  asked for one the levelling says so per file instead of writing something no
  reader would find.
- A **Level** button on a track and a **Level N** for everything showing,
  neither offered while the setting is off.
- A re-encoded track is measured again, because the loudness, the picture and
  the waveform all came off samples that have changed. A tagged track keeps all
  of it and takes only its new size, which is what the drive check compares
  against.

**The project**

- `CHANGELOG.md`, written from the tags.
- A note in `CLAUDE.md` on what a new tag needs: the three manifests and the
  changelog, neither of which happens on its own.
- rust-analyzer in the container a web session gets, as a second opinion
  beside clippy, which stays the gate.

## 0.0.8 — 7 October 2026

Correcting a beat grid by hand, and putting the words a track sings where they
can be read.

**The beat grid**

- The grid controls a player has had for twenty years: halve and double the
  tempo, nudge and shove the whole grid, slide it until a beat lands on the
  playhead, and say which beat is the one.
- The tempo shown where it can be typed over, with buttons for a tenth of a BPM
  either way — the unit a long mix drifts by.
- The readout says whether a track's tempo moves: `128.00 · dynamic · 512 beats`,
  or steady.
- **re-measure** listens again and takes the tempo and the beats, and nothing
  else — unlike re-analysing, which rewrites the cues, the phrases and the key.
- Beat marks: alt-click the waveform or press **mark**, then **fit** works a
  grid out from them. A plain tempo and downbeat wherever one explains the
  marks, and a grid that bends only where none does. Marks need not be next to
  each other or evenly spaced.
- **make steady** turns a grid kept beat by beat into a tempo and a downbeat.
- While the grid is being corrected the marks cross the waveform instead of
  ticking along the bottom of it, so a line is visibly on a kick or visibly
  beside it.
- A track start cue now lands on a bar line rather than on whatever beat was
  tracked first.

**The words**

- The whole lyric is shown in the inspector, each line with the moment it
  lands, and what cueing from the words decided is kept and shown under it —
  that account used to go to the log and nowhere else.
- Every line a track comes back to, scrolled, rather than the first four.
- A hot cue is read by the line it lands on: `Hot cue B — "hold me closer now"`.
- Right-clicking a cue button gives its name, its colour, and turning a hot cue
  into a memory cue or back.
- The lyrics lookup can be asked for a whole crate at once, and from the panel
  that shows the words.
- Phrases are numbered the way a player draws them instead of all being called
  two, and a section marker says how long the section runs.

**Drives and players**

- A **CDJ-1500X on firmware 1.10** mounts a drive this writes and plays from
  it, which makes two current players confirmed rather than one.
- A database row that would not fit a page is no longer written: a drive write
  failed on a 4049-byte row, three bytes inside the limit it was asked about
  and one past the real one.
- "Render stems again" renders them again.

**Fixed**

- Correcting a grid no longer throws away the zoom, and no longer re-decodes
  the whole file to redraw a picture the grid cannot change.
- Opening the grid controls no longer pushes the measurements line — and the
  only way to close them — off the bottom of the window.
- A grid anchored at the start of a track can be nudged earlier.
- The grid, the cue flags and the mapping from a click to a moment are drawn
  against the same view as the music.
- Naming or clearing one of several memory cues acts on that one. Every memory
  cue carries the same letter, so acting by letter acted on whichever sorted
  first — and clearing one cleared all of them.

**The project**

- A website at <https://jwilkins.github.io/booth/>.
- A written working agreement in `CLAUDE.md`: a branch per set of work, a pull
  request when the set is done, and the checks that run before it goes up.

## 0.0.7 — 4 October 2026

The words looked up rather than only listened for.

- A lyrics server is asked before anything expensive: taken outright where the
  evidence is strong, put up for a yes or no where it is plausible and not
  certain, and correctable by hand either way.
- A server saying a record is an instrumental saves the separation and the
  recogniser pass that would have ended in "nothing was sung".
- The recogniser's own doubt about its answer is kept and shown when it is
  poor.
- The repeats a recogniser never punctuated are found anyway.
- A track's words reach the player as its comment, hooks first — so what a long
  lyric loses to the row limit is its last verse and never the line that
  identifies the record.
- No database page is written with a row cut in half.

## 0.0.6 — 1 October 2026

Grids that hold, and the line the room sings.

- A record at one tempo is gridded at one tempo however untidily its beats were
  tracked, so eight beats from anywhere in it are eight beats from anywhere
  else. Scatter and drift are told apart by their shape rather than their size.
- What a track keeps saying is kept and shown: the lines it comes back to, how
  often each is sung, and where each one lands.
- Every verse marker carries the whole sung line, and says which line it is for.
- Shift asks for any kind of work a second time.
- A batch of separations says what it will cost before it spends it.
- Three tests stopped reading the machine they run on.

## 0.0.5 — 30 September 2026

Beat grids that hold still, and drives checked against the booth they are going
to.

- A metronomic track stopped alternating between two wrong tempos every beat.
- Lyric cues moved onto the stem rather than onto the recogniser's clock, which
  anchors its first segment at zero however long the intro runs.
- A drive is checked against the oldest player it has to work on, and anything
  that player could not open is carried as a 320 kbps MP3 while the library
  keeps its lossless file.

## 0.0.4 — 29 September 2026

Every marker named, and drives that behave.

- Cues placed from what is sung on a track, with the line a track keeps coming
  back to found first.
- Memory cues named, and each return of a line marked.
- A hot cue no longer hides under a memory cue, and a line is cued once rather
  than once for every time it comes round.
- Eleven colour schemes.
- A second drive can be added, reached and told apart from the first, and a
  drive stopped re-copying itself every five minutes.
- A grid that bends is kept, with its own downbeat.
- What the player changed is read back, and writing over it is asked about
  first.
- Tracks that will be slow to reach are called out at import.
- Every control says what it does, and a test fails on one that does not.

## 0.0.3 — 10 September 2026

The waveform made legible.

- Drawn against the track rather than against full scale, as an envelope rather
  than a comb, with the loudest band first so the kick is visible at all.
- The phrase strip became correctable by hand.
- Any section of the window can be sent to a window of its own.
- Switching between a track and its stems keeps your place.
- A track's stems go on the drive beside it, and survive a second write.

## 0.0.2 — 5 September 2026

One name each, and all three of them Booth's.

- The engine, the command and the app settled on the names they have now.
- What a file's own path says it is became a source of names for the records no
  database has heard of.
- Tagging asks first when a file is named nothing like its tags.
- A drive stopped being copied over and over.

## 0.0.1 — 4 September 2026

The first one: the point at which this was a program rather than a prototype.

- The one-window interface from the specification — query bar, collection,
  browser, prep editor, inspector and drive dock.
- Both on-drive databases written from one collection, with the analysis files
  every generation of player reads.
- **A CDJ-3000X reads a drive this writes.**
- Tempo, beat grid, key, phrases, cues and colour waveforms, all measured
  locally.
- Loudness normalisation and stem separation, with stems carried to the drive
  as tracks sorted under their parent.
- Tracks identified by sound through AcoustID and MusicBrainz.
- rekordbox's own encrypted libraries read, so a collection can be brought
  across.
- Duplicates found by hashing, with what each copy knows merged into the one
  kept.
- A copy of every drive written or plugged in, and the player's own history
  read back into playlists.
- The macOS app, the licence, and CI on every push.
