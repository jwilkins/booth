# Cue rules

How Booth decides where a track's cues go.

This file is the specification. Where it and the code disagree, the code is
wrong. To change how cues are chosen, change a rule here and have the code
changed to match it, with a test that states the new rule. Every rule is
numbered so that a change can name the one it changes.

The numbers in the rules (two bars, half a second, eight bars) are collected at
the end, under [Numbers](#numbers), with the name each one has in the code.

Sections 6 to 9 are Booth's own ruleset for the hot cues, which is the default.
Another can be chosen in Settings, or written there: section 13. Everything
else here holds whichever is chosen.

## 1. Two ways to cue from the words

1.1 **Cue from lyrics** cues from words somebody wrote down, at the
times the file gives each line. It never renders stems and never runs the
recogniser, so it takes a second a track.

1. Where the track already has written words (from a lyric file, a lyrics
   server or typed in), those are used as they are, with the times they have:
   their file's, an earlier Precise pass's, or none. Words with no times place
   nothing, and Booth says so, and that Precise can time them.
2. Otherwise Booth looks for a lyric file: first one beside the track (the same
   name with `.lrc`, then `.txt`, and not one Booth wrote itself), then a
   lyrics server, asked by artist, title and length.
3. A lyric file with a time on each line is taken, and each line keeps the time
   the file gives it, even where the file was timed against another release of
   the record. Checking those times against this track's own audio is what
   Precise is for.
4. A lyric file with no times is taken as the track's words. Where the
   recogniser heard the track before, its line times are lent to the written
   lines. Where it didn't, those words place nothing, and Booth says so, and that
   Precise can time them.
5. Where no lyric file is found, the track is cued from whatever words it
   already has, and where it has none, from its arrangement alone. Booth says
   so, and that Precise can listen for the words.

1.2 **Cue from vocals** times every line by when its words are sung, as
the recogniser hears them.

1. Written words the track already has (1.1.1) are kept, timed or not. Where it
   has none, Booth looks for a lyric file the same way (1.1.2).
2. The vocal stem is rendered where there isn't one, and the recogniser is run
   over it with a time for every word. This happens every time, even where the
   track's words are already known.
3. Where there are written words, they are kept, and each line is timed by the
   recogniser's word times: a line starts when the first of its words that was
   heard is sung.
4. Where the recogniser agrees with too few of the file's words to time them
   (fewer than 3, or less than a third of them), what it heard is taken
   instead.
5. Where there are no written words and no lyric file was found, the
   recogniser's own words are taken.

Below, *Quick* is Cue from lyrics and *Precise* is Cue from vocals, which is
what they were called until 11.24.

1.3 Both then cue the same way, by the rest of these rules. The only difference
between them is where each line's time comes from.

1.4 A track that is an instrumental (its name says so, or a lyrics server or
the recogniser found no words on it) is cued from its arrangement alone.
Cue from vocals listens to it again only when asked to redo all, and then doesn't
ask a lyrics server first: what one says about it is already known.

1.5 The batch strip's **Cue from lyrics** button counts the tracks showing that
haven't been cued from their words by either command; **Cue from vocals** counts
the ones the recogniser hasn't been over. **Redo all**, or shift, counts every track
showing.

1.6 **Finding words is not cueing.** The buttons that only look for lyrics take
the words and leave every cue as it is, but for the names in 1.6.2. The track then counts as not cued from
its words (1.5), so Cue from lyrics offers it. *(asked: 11.23)*

1.6.1 **Analysing is cueing, and uses the words.** Where a track's lines
already have times, an analysis, the first or a later one, cues the track from
them as Cue from lyrics would. A track whose lines have times but whose markers
still read "Vocal 1", "Vocal 2" (2.3.4) counts as not cued from its words.

1.6.2 **Finding words names the voices Booth had only numbered.** Where a line
starts within a bar of a marker reading "Vocal 2", the marker takes the line's
words. It doesn't move, no other cue changes, and one somebody set or named
stays (1.7). A marker with no line that near keeps its number, and lines with
no times name nothing. *(asked: 11.25)*

1.7 **Somebody's own cues stay.** A cue placed, moved, named, coloured or
looped by hand, saved on a player, or brought from rekordbox is theirs, and
neither command moves, renames or replaces it, the first time or again.

1. A new button gives way where its letter is theirs, or where one of theirs
   is within half a second of it. It isn't given another letter.
2. A new marker gives way to a memory cue of theirs within half a second.
3. A first analysis, and Re-analyse on one track, keep them too.
   **Re-analyse** over a list, from *Redo all* or with shift, is the way to start a track over:
   it replaces them, and says so.

*(asked: 11.23)*

## 2. What a track gets

2.1 A memory cue called **Start** on the first downbeat. This is where a player
parks when the track loads, and where bars are counted from. A track that
already has a memory cue keeps it where it is, because the beat grid is
anchored to it.

2.2 A memory cue called **End** where the sound stops: the last moment any of
the waveform's three bands (low, mid, high) is louder than 30 dB under that
band's own loudest moment. Trailing silence, run-out noise and the decay of the
waveform after a hard stop are left out: a band that is only falling away from
what it last played isn't sound. It isn't moved onto the grid. A track with no
waveform has End at the end of the file.

2.3 A memory marker for every moment found (section 3):

1. Every section is numbered within its kind and says how many bars it runs:
   "Build 1 · 16 bars", "Drop 1 · 32 bars", "Break 1 · 16 bars",
   "Drop 2 · 32 bars". The kinds are Intro, Build, Break, Drop and Outro, and
   Verse on a track with rekordbox's phrases: its songs have them, and Booth's
   own analysis never finds one. rekordbox's Chorus is a Drop here, its Up a
   Build, and its Down and its Bridge a Break.
2. Every spoken or sung line is labelled with its words, every time it is sung:
   "Get down, I'm getting down".
3. The longest instrumental stretch (3.6) says how long it runs:
   "Instrumental · 12 bars".
4. A voice found in the mix where no words were read is "Vocal 1", "Vocal 2".

2.4 Up to eight hot cues, A to H (sections 6 to 9). A to F are points to jump
to; G and H are two-bar loops on the record's last two phrases (8.5). A moment
that doesn't get a button keeps its marker.

## 3. Where the moments come from

3.1 **Sections**, from the phrase analysis: intro, build, break, drop, outro.

3.2 **The main drop and the main break**, by section 5. Each is one of the
sections, or a new moment where the phrase analysis missed it.

3.3 **Every line of the words, every time it is sung** (section 4).

3.4 **Where the voice comes in.** With words, that's the first line, and it
keeps the line's words, even where that is a single word (4.1). Without words, it's measured from the mix: energy that
is centred in the stereo image and in the range a voice occupies, lasting at
least 1 s, with entries at least 8 s apart.

3.5 **The hook coming back** from its longest absence, where that absence is at
least 20 s. It's a marker, like every other time a line comes round.

3.6 **The longest instrumental stretch**: the longest gap between two sung
lines with nothing sung in it, where that's 8 bars or more. Only a track whose
singing has been measured off its vocal stem has one. The stretches before the
first line and after the last are the intro and the outro, and aren't counted.

## 4. Reading the words

4.1 A line needs at least two words. A line of one word ("yeah") is an ad-lib,
and gets no marker and no button.

4.2 Two airings of a line less than 4 s apart are one airing.

4.3 A line is **repeated** when it is sung at least twice.

4.4 How repeats are found depends on who wrote the words down:

1. Written words (a lyric file, a lyrics server, typed in) are matched as whole
   lines, word for word. Where no whole line comes round, the pieces between
   the punctuation of each line are tried. Where none of those comes round
   either, runs of 3 or more words, longest first.
2. Heard words (the recogniser's) are matched loosely, because the recogniser
   writes the same sung phrase several slightly different ways: two lines are
   the same line when three quarters of their words are shared.

4.5 The repeated lines are **ranked**:

1. A line that sings the title comes first, however often another line comes
   round. The title is matched without its mix, version or "feat." part, either
   as the whole line or inside it.
2. Then by how many times each is sung.
3. Ties go to the longer line, then to the earlier one.

4.6 **The hook** is the first line of that ranking.

## 5. The main drop and the main break

5.1 **What counts as a drop:** 8 or more bars in the top half of the record's
own range of loudness. A dip of a bar or two with the kick taken out doesn't
end it.

5.2 **What counts as a break:** the stretch between two drops, if it's at least
as long as the shorter of them. With a drum stem, 8 or more bars with the drums
out also counts, where the drums play in at least half the record's bars.

5.3 **The main drop** is the drop that climbs most against the 8 bars before
it, among those that:

1. climb at least 1.5 times;
2. are louder than the record's average;
3. fall where the record's genre puts its main drop. Drum and bass and dubstep
   put it before halfway, and of two drops within 10% of each other the earlier
   wins. Everything else puts it after the first third, and of two drops about
   as big the later wins. In trance, a drop the drums dropped out before beats
   a bigger one the kick played through.

5.4 If no drop qualifies, the main drop is the first drop after the main break
that is louder than average, and with no break, the drop with the most energy.

5.5 **The main break** is the longest break of more than 2 bars. Of breaks
within 2 bars of that length, the latest wins. A break only counts if it's
quieter than every drop.

5.6 A main drop or break that starts within 2 bars of a section's start is that
section, whatever the phrase analysis called it. Otherwise it's a new moment on
its first bar.

5.7 With no waveform to measure, the main drop is the first section called a
drop, and the main break is chosen by 5.5 from the sections called breaks.

5.8 A break of 2 bars or less is a marker only, never a button.

## 6. A to D mean the same thing on every record

6.1 **A, the hook button:** the highest-ranked line (4.5) that no other button
has (section 7). On most records that's the hook. Where B or D lands on the
hook, it's the next line down.

6.2 **B, the main break** (5.5).

6.3 **C:** the next line in the ranking, after A's, that no other button has.

6.4 **D, the main drop** (5.3).

6.5 B and D always go to the main break and the main drop. A line that lands on
one of them doesn't take its letter (section 7).

6.6 **A or C with no line for it** takes the first two of E to H's roles that
aren't lines (8.1), in their order, A first: a build before a drop, then an
instrumental stretch. Each role fills one letter at most, as it would in E to
H, so a record with a build and no stretch has the build on A and nothing on
C. A record with one repeated line has it on A, and C takes the build. The
intro and the outro never stand in, having stopped being roles (8.1). A moment
that stands in keeps its own name and colour: A says "Build", not a line.
*(asked: 11.19)*

6.7 B or D with nothing for it stays empty, and its button is never given to
something else, so that B is the break or nothing on every record.

## 7. One line, one cue

7.1 Cues are valuable: a line on one button is not used for another.

7.2 **B or D lands on a line** when one of a repeated line's airings, any of
them, starts between one beat before the button and two bars after it. Pressed,
the button plays into that line. Where airings of more than one line start in
that window, the button lands on the one that starts first. A line sung once
doesn't count here: it changes a button's words only by being the same moment
(9.1).

7.3 A line that B or D lands on belongs to that button. The button carries the
line's words, and none of the line's other airings gets a button; they are
markers.

7.4 A, C and the line role in E to H (8.1) take lines in ranking order,
skipping lines another button already has. Where D lands on the hook, A is the
next most repeated line, C the one after it, and the line role the one after
that.

7.5 Each line's button goes to one of its airings (10.4). Every other airing is
a marker.

7.6 A line inside another line that also has a button gets no button of its
own: the longer line keeps its button, because pressing it plays both. Where
the shorter line was A's, the longer line takes A.

## 8. E to H

8.1 E and F are filled in this order. A role the record has nothing for is
skipped, and with two buttons for three roles, the third is reached only where
one of the first two is missing.

1. **A build before a drop.**
2. **An instrumental stretch** of 8 bars or more (3.6).
3. **The next most repeated line**: the highest-ranked line that no other
   button has (7.4).

8.2 Any buttons left go to what's left, by worth:

hook 110 > drop 100 > first vocal entry 95 > intro 90 > break 70 > C's line 68
\> any other repeated line 65 > later vocal entries 60 > outro 55 = the hook
coming back 55 > build 50 > instrumental stretch 48

Ties go to the earlier moment.

8.3 Lines sung once come last. They're spread across the record's running time
rather than taken from its start.

8.4 E and F are lettered in time order.

8.5 **G and H are loops**, two bars long, on every record:

1. **H** loops the first two bars of the record's last phrase.
2. **G** loops the first two bars of the phrase before it.
3. A phrase is a section the phrase analysis found (3.1). A drop or a break
   the energy found inside one (5.6) isn't a phrase. A phrase known to run
   less than two bars is passed over, and the one before it counted instead.
4. Where the last phrase is an outro, it isn't counted: H loops the phrase
   before it, and G the one before that. *(asked: 11.22)*
5. G or H with no phrase for it stays empty, as B and D do (6.7).
6. A phrase with a loop on it gets no other button, unless it is one of A to D
   proper, which keep theirs as well.

*(asked: 11.20)*

## 9. When moments collide

9.1 **Two moments within half a second are one moment.** A section wins over
anything else, and keeps the other moment's words where that moment could have
had a button. A drop that lands on a line coming round again (other than B or
D, by 7.3) reads "Drop".

9.2 **No two buttons within 2 bars of each other.** Of the two:

1. one of A to D, G or H beats one of E or F, and A to D never give way to
   G or H, or G or H to them, since each is fixed by what it is for;
2. between two of A to D, the order is A, then D, then B, then C, and a build
   or stretch standing in on A or C (6.6) loses to any of the four proper, and
   to G or H;
3. between E and F, the earlier wins.

9.3 The loser becomes a marker. If the loser was one of A to D, its letter
stays empty. If it was E or F, its button goes to the next moment in
line, which is checked again.

9.4 Without a beat grid there are no bars to measure, so 9.2 doesn't apply, and
a track with no beats gets no cues at all.

9.5 A hot cue where Start already is would do what loading the track does, so
the moment there keeps its marker and doesn't take a button, unless it's one of
A to D.

## 10. Where a cue on a line goes

10.1 A line's moment starts where the vocal stem has its singing start, where
that's been measured, rather than at the time its words were given.

10.2 A button on a line goes to the first of these that works:

1. the bar line before the line, if the line starts within half a beat of it
   and nothing is sung in between;
2. that bar line anyway, if the longer lead-in is clear of singing;
3. the beat before the line, if that beat isn't inside the line before;
4. the line's own start, off the grid, but only where the stem measured singing
   starting there.

10.3 A marker on a line goes on the beat before its words.

10.4 **Which airing gets the line's button:**

1. For A: the airing that places best outside a drop. A line sung only in drops
   gets its first airing that is at least 2 bars from D.
2. For every other line: the airing that places best of all its airings.
3. Either way, an airing within 2 bars of B or D is passed over where the line
   has one that isn't, because 9.2 would take its button away.
4. "Places best" means the highest rung of 10.2, counting rungs 1 and 2 as
   equal, and an airing whose start was measured beats one whose start was
   estimated. Then one that falls on a phrase boundary, 8 bars from the start
   of its section, or 4. Then the earliest.
5. A goes on the track's start (2.1), or within 2 bars of it, only where its
   line sings the title (4.5.1) and is sung nowhere else. A line sung later
   too has A on a later airing. A line sung only at the start that doesn't
   sing the title gives up A and is a marker, and A goes to the next line down
   (7.4). *(asked: 11.21)*

10.5 Section moments land on a downbeat if one is within 2 beats, and otherwise
on the nearest beat. The instrumental stretch lands on its first bar line, or
on the first 4-bar boundary after the singing stops if that still leaves 8
bars.

## 11. Ambiguities, and how they were settled

Each of these could have gone another way. The ones marked *(asked)* were
settled by the owner; the rest were settled here, for the reason given, and
are worth changing if the reason is wrong.

11.1 *(asked)* **Should Booth read this file, or follow it?** It follows it.
The code is changed to match. A file the program read could only change
numbers, and most of these rules aren't numbers.

11.2 *(asked)* **Hyphen or middle dot in markers?** The middle dot:
"Build 1 · 16 bars".

11.3 *(asked)* **With a synced lyric file, should Booth still run the
recogniser to time each word?** It's a choice of two commands (section 1).

11.4 *(asked)* **Where is "the very end of the track"?** Where the sound stops.
How quiet counts as stopped (30 dB under the loudest moment) was settled here:
it is about as fine as the waveform can measure, and quiet enough that a fade
has finished for any purpose a DJ has.

11.5 **What does it mean for B or D to "point to" a line?** That the button
plays into it: one of the line's airings starts between a beat before the
button and two bars after it (7.2). Two bars because that's the distance at
which two buttons are one place (9.2). A beat before because a line sung from
a pickup starts just ahead of the bar.

11.6 **Which airings count?** All of them, including the ones that are only
markers. A drop where the hook comes back plays the hook, whichever airing the
hook's own button would have gone to.

11.7 **What happens to B or D when it lands on the hook?** It keeps its letter
and says the hook's words, and A moves to the next line (7.3). Before this
file, a main drop that the hook's button landed on became A, and D was left
empty. The new way keeps B and D meaning the same thing on every record.

11.8 **With "a way in" and "a way out" gone from E to H, do the intro and the
outro still get buttons?** Only by worth (8.2), where a button is left over.
Removing a role was read as "stop reserving a button for it", not as "never
cue it".

11.9 **"The next most repeated line" in ranking order or by count?** In the
ranking of 4.5, which puts a line that sings the title first. Skipping lines
already on a button.

11.10 **A line that lands on a section's start: which marker?** One marker,
the section's. A moment only has one marker. The line's words go on the
section's button, where it has one.

11.11 **Start and the first section in the same place?** One marker, "Start".
The section is still counted, so the next one of its kind is number 2.

11.12 **End within half a second of another marker?** End is written anyway,
and the other marker is left out.

11.13 **"Every spoken or sung line": one-word lines too?** No. A line of one
word is an ad-lib (4.1), and "yeah" marked forty times hides the lines.

11.14 **Quick on a track whose words were timed by an earlier Precise pass?**
It uses them, and doesn't re-read the file. Re-reading would replace word times
with line times. Quick never replaces a person's words with anything; it only
replaces the recogniser's. The same holds for written words with no times:
they are used, and placing nothing is said rather than fixed by fetching
other words over them.

11.17 **Precise on a track that already has written words but no lyric file
beside it?** Those words are kept and timed. "Where no lyric file was found,
the recogniser's own words are taken" was read as being about tracks with no
written words at all, because the other reading throws away typed-in words
every time Precise runs.

11.18 **What do the two buttons on the batch strip count?** Quick: tracks not
yet cued from their words. Precise: tracks the recogniser hasn't been over.
Either way a re-run is shift, as on every other button there.

11.15 **Quick where a vocal stem exists?** It still takes the file's times as
they are. It's the command that never listens; Precise is the one that
measures.

11.16 **When every line has a marker, where is "the voice comes in"?** On the
first line, with the line's words, and worth 95 for E to H where the first line
isn't one of the repeated lines that already have a place.

11.19 **"E–H (and A/C if empty) remove rules 1 & 2": what does "A/C if empty"
mean?** *(asked: "Fill empty A/C from build/stretch")* That A and C, where the
record has no line for them, are filled from E to H's roles, without the way in
and the way out (6.6). This was open as 12.1. The other reading, that A and C
stay empty so that A is the hook or nothing on every record, lost. Only the
non-line roles stand in, because the line role has nothing to give where A or
C has no line. A stand-in gives way to the four proper when two are within 2
bars (9.2), since a build a bar before the main drop is the drop's place.

11.20 *(asked: "make the H hotcue a loop hotcue … the first two bars of the
last phrase of the song. G should be the first 2 bars of the second last
phrase")* **What is a phrase, and what do E and F lose?** A phrase is a
section of the phrase analysis, the strip a player shows; a drop the energy
found inside one is a place, not a phrase, so it doesn't move H off the last.
G and H are held for the loops on every record, as B and D are for the break
and the drop, which leaves E to H's three roles two buttons. The other way,
G and H as loops only where the record has the phrases and points otherwise,
lost because a button that is a loop on one record and a jump on the next is
one that has to be read before it is pressed. A loop and one of A to D on the
same phrase are both kept, because one jumps and the other holds.

11.21 *(asked: "hot cue A ... should only be set to the beginning of the track
if it is the title and doesn't appear anywhere else")* **Where does A go when
its line opens the record?** On a later airing of the same line where there is
one, since the line is still the record's highest-ranked and only its button
moves. "The start" is Start, or anywhere within the 2 bars that make two
buttons one place (9.2). A first reading, that two of three hook signals
(title, sung most, comes back) let A stay on Start, was replaced by this one.

11.22 *(asked: "if the last phrase is named outro, set H hot loop to the
previous phrase and G hot loop to the one before that")* **Which outro?** Only
the last phrase, after a phrase under two bars is passed over (8.5.3): an
outro earlier in the record, or a second outro before the last, is a phrase
like any other. A one-bar tail after an outro leaves the outro last, and so
passed over too.

11.23 *(asked: "the cue thing should be fixed")* **What may cueing replace?**
Only what Booth placed. Before this, looking for lyrics re-cued the track, and
any cueing threw away every cue on it, with no undo. Asking each time was the
other way; it lost because a batch would ask a hundred times and the answer is
nearly always the same. A button of theirs less than two bars from a new one
doesn't move the new one (9.2), because theirs says nothing about what the
new one is for.

11.24 *(asked: "the proposed changes look good")* **What are the two commands
called?** Cue from lyrics and Cue from vocals, after what each one uses. Quick
and Precise said how fast and how careful, which is only a choice to somebody
who already knows what the two do.

11.25 *(asked: "Yes, rename them")* **Should finding lyrics touch a marker
called "Vocal 2"?** Its name only. 11.23 said finding lyrics leaves every cue
alone, which was about losing cues; a number Booth made up for want of words
is nothing to lose once it has the words.

## 12. Open questions

None at the moment. 12.1 was settled as 11.19.

## 13. Other rulesets

*(asked: "the user should be able to choose from several hot cue selection
algorithms. the existing one is the default. the settings page should explain
the rules for each and allow the user to add a ruleset in plain english")*

13.1 **A ruleset decides the hot cues and nothing else.** The memory cues of
section 2 are the same under all of them. Sections 3 to 5 still say what a
drop, a break, a line and a stretch are, and 10 where a cue on a line goes.
Sections 6 to 9 are Booth's own ruleset, and don't apply under another one.

13.2 **Choosing one moves nothing.** It is what the next analysis, Quick or
Precise goes by. Somebody's own cues stay under any of them (1.7): a button a
ruleset would put on a letter that is theirs, or on a moment that is, gives way.
**Replace hot cues**, on the selected track, is how to have the ruleset's instead:
it swaps every hot cue on that one track, somebody's own and rekordbox's
included, and **Put hot cues back** undoes it. An analysis that kept some says
so. A ruleset that finds nowhere to put a cue takes none away.

13.3 The ones that come with Booth, besides its own:

1. **Phrases, from both ends** *(asked)*: "Put one hot cue at the start of each
   song phrase, starting after any intro and ending before any outro. A should
   go to the first, H to the last, and work inwards from both sides. A and H
   are 2 bar loops." So A, B, C from the front and H, G, F from the back. With
   fewer than eight phrases the middle buttons are empty, and with more it is
   the phrases in the middle of the record that have none.
2. **Phrases, in order**: the same phrases from A on, with no loops. The ninth
   and later have none.

13.4 **A phrase** is what 8.5.3 says it is. **The intro and the outro**, where a
rule leaves them out, are the ones the record opens and ends on; one named in
the middle is a phrase like any other (11.22).

13.5 **A ruleset is kept as its English**, and read each time it is used. The
reading is a vocabulary in `analysis::ruleset`, on this computer, and not a
language model: a model takes looser English, but it needs a download or an
account, and can read one sentence two ways on two days.

13.6 **What isn't understood is said, and left out.** Settings shows each
ruleset as it was read, every word that wasn't, and where it would put the
buttons on the selected track. The rest of the ruleset still applies. One that
puts a cue nowhere can't be saved.

13.7 How the English is carried out:

1. Rules naming a button come first, in the order they are written. The others
   share out the buttons left.
2. "The drop" and "the break" are the main ones (section 5). "The hook" is its
   best airing (10.4). Any other single thing is the first of its kind.
3. A button whose place the record hasn't got stays empty, unless the rule has
   a second choice: "otherwise", "or", "if there isn't one".
4. Moments go on buttons earliest first, unless the rules say from both ends,
   or spread evenly.
5. One moment is one button, except that a jump and a loop may share one.
   Rule 9.2, two bars apart, is not applied: a ruleset that asks for two cues
   close together gets them.
6. A loop with no length given is two bars (`cues::LOOP_BARS`). One that would
   run past the last beat is a plain cue.
7. Vocals are the lines of the words, so a track with no words read has none.

## Numbers

| Rule | Number | In the code |
|---|---|---|
| 2.2 | 30 dB under the loudest | `analysis::energy::QUIET_DB` |
| 3.4 | a voice lasts 1 s; entries 8 s apart | `cues::MIN_VOCAL_SECONDS`, `cues::VOCAL_SPACING_SECONDS` |
| 3.5 | 20 s away | `transcribe::COMEBACK_MS` |
| 3.6 | 8 bars | `cues::INSTRUMENTAL_BARS` |
| 4.1 | 2 words | `transcribe::MIN_WORDS` |
| 4.2 | 4 s apart | `transcribe::APART_MS` |
| 4.3 | twice | `transcribe::MIN_TIMES` |
| 4.4 | runs of 3 words; three quarters shared | `transcribe::FEWEST_IN_A_RUN`, `transcribe::SAME` |
| 1.2.4 | 3 words, a third of them | `transcribe::reference::ENOUGH_WORDS`, `ENOUGH_HEARD` |
| 5.1 | 8 bars; a dip of 2 | `energy::RUN_BARS`, `energy::BRIDGE_BARS` |
| 5.5 | more than 2 bars; within 2 bars | `cues::SHORTEST_BREAK_BARS`, `energy::ALIKE_BARS` |
| 5.6 | within 2 bars of a section | `cues::SAME_START_BARS` |
| 7.2 | a beat before, two bars after | `cues::points_to` |
| 9.1 | half a second | `cues::TOGETHER_MS` |
| 9.2 | 2 bars | `cues::APART_BARS` |
| 8.5 | loops of 2 bars | `cues::LOOP_BARS` |
| 8.2 | the worths | `cues::Reason::priority` |
| 10.5 | 2 beats | `cues::SNAP_BEATS` |
