//! Hearing the copies in the duplicates sheet, and what is known about each.
//!
//! Which of three paths to keep is a hard question to answer from the paths.
//! So a copy can be heard, by its button or by resting the pointer on it, and
//! resting there also shows what the file is and what the collection knows
//! about it, with whatever differs from the copy being kept picked out.

use std::time::{Duration, Instant};

use eframe::egui::{self, RichText, Ui};

use super::{how_long_ago, plural, App};
use crate::library::{Library, Track};
use crate::{sync, theme};

/// How long the pointer has to stay on a copy before it is played.
///
/// A track is decoded whole before it sounds, and the way to any row is across
/// the others: without a wait, crossing the list would decode every file on
/// the way and play a scrap of each.
const REST: Duration = Duration::from_millis(350);

/// What asked for the copy being heard.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum By {
    /// The pointer being on it, so it stops when the pointer leaves.
    Pointer,
    /// Its button, so it goes on until the button is pressed again.
    Button,
}

/// What the deck is to do about it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Act {
    /// From the top: the pointer is asking what this is.
    Start(u32),
    /// From wherever it was paused, where it was.
    Resume(u32),
    Stop(u32),
}

/// Which copy is being heard, and which the pointer is resting on.
#[derive(Debug, Default)]
pub(super) struct Hearing {
    on: Option<(u32, By)>,
    /// The copy under the pointer, and since when. The time is taken once it
    /// has been acted on, so that pausing a copy, or one reaching its end,
    /// does not start it again under a pointer that has not moved.
    resting: Option<(u32, Option<Instant>)>,
}

impl Hearing {
    /// The pointer is over this copy, or none. `sounding` is whether the copy
    /// being heard still is, or is on its way.
    fn pointer(&mut self, over: Option<u32>, sounding: bool, now: Instant) -> Vec<Act> {
        if !sounding {
            self.on = None;
        }
        if over != self.resting.map(|(id, _)| id) {
            self.resting = over.map(|id| (id, Some(now)));
        }
        let mut acts = Vec::new();
        if let Some((id, By::Pointer)) = self.on {
            if over != Some(id) {
                self.on = None;
                acts.push(Act::Stop(id));
            }
        }
        if let (None, Some((id, Some(since)))) = (self.on, self.resting) {
            if now.duration_since(since) >= REST {
                self.resting = Some((id, None));
                self.on = Some((id, By::Pointer));
                acts.push(Act::Start(id));
            }
        }
        acts
    }

    /// The copy's button was pressed.
    ///
    /// One the pointer started is kept on rather than paused. The way to the
    /// button is across the row, so by the time it is pressed the copy is
    /// often already playing, and somebody pressing play has not asked for
    /// silence.
    fn press(&mut self, id: u32) -> Option<Act> {
        self.resting = Some((id, None));
        match self.on {
            Some((on, By::Button)) if on == id => {
                self.on = None;
                Some(Act::Stop(id))
            }
            Some((on, By::Pointer)) if on == id => {
                self.on = Some((id, By::Button));
                None
            }
            _ => {
                self.on = Some((id, By::Button));
                Some(Act::Resume(id))
            }
        }
    }

    fn held(&self, id: u32) -> bool {
        self.on == Some((id, By::Button))
    }

    /// Until when nothing changes unless the pointer moves.
    fn due(&self, now: Instant) -> Option<Duration> {
        let since = self.resting?.1?;
        self.on.is_none().then(|| REST.saturating_sub(now.duration_since(since)))
    }
}

impl App {
    /// Play, pause and stop the copies as the sheet asked for this frame.
    pub(super) fn hear_copies(
        &mut self,
        ctx: &egui::Context,
        over: Option<u32>,
        pressed: Option<u32>,
    ) {
        if self.player.is_none() {
            return;
        }
        let now = Instant::now();
        let mut acts = Vec::new();
        let sounding = self.hearing.on.is_some_and(|(id, _)| self.sounding(id));
        acts.extend(self.hearing.pointer(over, sounding, now));
        if let Some(id) = pressed {
            acts.extend(self.hearing.press(id));
        }
        for act in acts {
            match act {
                Act::Start(id) => self.play_copy(id, true),
                Act::Resume(id) => self.play_copy(id, false),
                Act::Stop(id) => self.stop_copy(id),
            }
        }
        if let Some(wait) = self.hearing.due(now) {
            ctx.request_repaint_after(wait);
        } else if self.hearing.on.is_some() {
            // So that a button goes back to play when its copy ends.
            ctx.request_repaint_after(Duration::from_millis(250));
        }
    }

    /// The sheet has gone, and the buttons that would stop a copy with it.
    pub(super) fn stop_hearing_copies(&mut self) {
        if let Some((id, _)) = std::mem::take(&mut self.hearing).on {
            self.stop_copy(id);
        }
    }

    /// Whether this copy is playing, or will as soon as it is decoded.
    fn sounding(&self, id: u32) -> bool {
        match self.loading {
            Some((loading, play)) => loading == id && play,
            None => self.player.as_ref().is_some_and(|p| p.loaded() == Some(id) && p.is_playing()),
        }
    }

    fn play_copy(&mut self, id: u32, by_pointer: bool) {
        // Moving the pointer over a file must not be what downloads it, and a
        // file that has gone is for the button to complain about: said on the
        // way past, it would be a line in the log for every row crossed.
        if by_pointer {
            let Some(track) = self.library.get(id) else { return };
            if !track.path.exists() || crate::missing::only_online(&track.path) {
                return;
            }
        }
        // On its way already, from the pointer having been here a moment ago.
        if let Some((loading, play)) = &mut self.loading {
            if *loading == id {
                *play = true;
                return;
            }
        }
        let loaded = self.player.as_ref().and_then(|player| player.loaded()) == Some(id);
        let from = (by_pointer && loaded).then_some(0.0);
        // Never copied into the library folder on the way, whatever the policy
        // for playing a track is: this is the sheet for having fewer copies.
        self.audition_from(id, from, false);
        if self.loading.is_some_and(|(loading, _)| loading == id) {
            self.from_the_top = Some(id);
        }
    }

    fn stop_copy(&mut self, id: u32) {
        // Still decoded where that has started, so that coming back to it is
        // immediate, but not played when it lands.
        if let Some((loading, play)) = &mut self.loading {
            if *loading == id {
                *play = false;
            }
        }
        // Only its own: the deck may have been given something else since.
        if let Some(player) = self.player.as_ref().filter(|p| p.loaded() == Some(id)) {
            player.pause();
        }
    }

    /// A copy's play button.
    pub(super) fn copy_play_button(&self, ui: &mut Ui, id: u32) -> egui::Response {
        let playing = self.sounding(id) && self.loading.is_none();
        let held = self.hearing.held(id);
        let waiting = self.loading.is_some_and(|(loading, play)| loading == id && play);
        let label = match (waiting, held && playing) {
            (true, _) => theme::SPINNER,
            (_, true) => "\u{23F8}",
            _ => "\u{25B6}",
        };
        let button =
            egui::Button::new(RichText::new(label).font(theme::mono(10.0)).color(match playing {
                true => theme::booth(),
                false => theme::text(),
            }))
            .fill(if playing { theme::go() } else { theme::booth_2() })
            .min_size(egui::vec2(26.0, 16.0));
        let response = ui.add_enabled(self.player.is_some(), button);
        let response = match &self.player_problem {
            Some(problem) => response.on_disabled_hover_text(format!("No audio out: {problem}")),
            None => response.on_disabled_hover_text("No audio out."),
        };
        response.on_hover_text(match (held, playing) {
            (true, _) => "Pause.",
            (false, true) => "Keep playing when the pointer moves away.",
            (false, false) => "Hear this copy. Resting the pointer on it does too.",
        })
    }
}

/// How long a copy plays for: its own length, or another copy's where nothing
/// has measured this one. They are grouped by having the same audio in them.
pub(super) fn length_of(track: &Track, group: &[u32], library: &Library) -> Option<String> {
    if track.duration_secs > 0.0 {
        return Some(track.duration_text());
    }
    group
        .iter()
        .filter_map(|id| library.get(*id))
        .find(|other| other.duration_secs > 0.0)
        .map(|other| other.duration_text())
}

/// The line under a copy's path: how long it plays, what it is and how big.
pub(super) fn file_line(track: &Track, length: Option<&str>) -> String {
    let mut parts = vec![length.unwrap_or("length not read yet").to_string()];
    if !track.format.is_empty() {
        parts.push(track.format.to_uppercase());
    }
    if track.bytes > 0 {
        parts.push(sync::bytes(track.bytes));
    }
    parts.join(" \u{00B7} ")
}

/// What is worth knowing about a copy when choosing between them: what it is
/// called, how good a file it is, and what would be missed if it went.
///
/// Every line is there whichever copy it is, so that two of them can be read
/// against each other; one with nothing to say says none.
fn details(track: &Track, library: &Library) -> Vec<(&'static str, String)> {
    let or_none = |text: String| if text.trim().is_empty() { "none".to_string() } else { text };
    let joined = |parts: Vec<String>| or_none(parts.join(" \u{00B7} "));

    let mut release = vec![track.album.clone()];
    release.extend(track.year.map(|year| year.to_string()));
    release.retain(|part| !part.trim().is_empty());

    let mut file = Vec::new();
    if !track.format.is_empty() {
        file.push(track.format.to_uppercase());
    }
    if track.bitrate_kbps > 0 {
        file.push(format!("{} kbps", track.bitrate_kbps));
    }
    if track.sample_rate > 0 {
        file.push(format!("{} kHz", track.sample_rate as f64 / 1000.0));
    }
    if track.bytes > 0 {
        file.push(sync::bytes(track.bytes));
    }

    let mut music = Vec::new();
    if track.bpm > 0.0 {
        music.push(format!("{:.1} BPM", track.bpm));
    }
    if !track.key.is_empty() {
        music.push(track.key.clone());
    }
    if track.energy > 0 {
        music.push(format!("energy {}/5", track.energy));
    }

    let hot = track.cues.iter().filter(|cue| cue.letter != 0).count();
    let memory = track.cues.len() - hot;
    let mut cues = Vec::new();
    if hot > 0 {
        cues.push(plural(hot, "hot cue"));
    }
    if memory > 0 {
        cues.push(plural(memory, "memory cue"));
    }

    let playlists: Vec<String> = library
        .playlists
        .iter()
        .filter(|list| list.tracks.contains(&track.id))
        .map(|list| list.name.clone())
        .collect();
    let plays = match (track.play_count, track.last_played) {
        (0, None) => "never".to_string(),
        (0, at) => how_long_ago(at),
        (count, None) => plural(count as usize, "time"),
        (count, at) => format!("{}, last {}", plural(count as usize, "time"), how_long_ago(at)),
    };

    let mut lines = vec![
        ("artist", or_none(track.artist.clone())),
        ("title", or_none(track.display_title())),
        ("album", joined(release)),
        ("genre", or_none(track.genre.clone())),
        ("file", joined(file)),
        ("music", joined(music)),
    ];
    if let Some(lufs) = track.loudness_lufs {
        lines.push(("loudness", format!("{lufs:.1} LUFS")));
    }
    lines.extend([
        ("cues", joined(cues)),
        ("playlists", or_none(playlists.join(", "))),
        ("played", plays),
        ("added", how_long_ago(Some(track.added))),
    ]);
    if !track.stems.is_empty() {
        lines.push(("stems", "made".to_string()));
    }
    lines
}

/// The pop-up over a copy. `kept` is the copy it would be folded into, where
/// this is not that one.
pub(super) fn details_popup(
    ui: &mut Ui,
    track: &Track,
    length: Option<&str>,
    kept: Option<&Track>,
    library: &Library,
) {
    let theirs = kept.map(|kept| details(kept, library));
    let mut differs = false;
    egui::Grid::new(("copy-details", track.id)).num_columns(2).spacing([10.0, 3.0]).show(
        ui,
        |ui| {
            let line = |ui: &mut Ui, name: &str, value: &str, lit: bool| {
                ui.label(RichText::new(name).size(theme::SMALL).color(theme::dim()));
                ui.label(RichText::new(value).size(theme::SMALL).color(match lit {
                    true => theme::amber(),
                    false => theme::text(),
                }));
                ui.end_row();
            };
            // The same whichever copy it is, so never one of the differences.
            line(ui, "length", length.unwrap_or("not read yet"), false);
            for (name, value) in details(track, library) {
                let lit = theirs.as_ref().is_some_and(|theirs| {
                    !theirs.iter().any(|(other, said)| *other == name && *said == value)
                });
                differs |= lit;
                line(ui, name, &value, lit);
            }
        },
    );
    if differs {
        ui.add_space(4.0);
        ui.label(
            RichText::new("In colour: not the same as the copy being kept.")
                .size(theme::SMALL)
                .color(theme::dim()),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(start: Instant, ms: u64) -> Instant {
        start + Duration::from_millis(ms)
    }

    #[test]
    fn a_copy_plays_once_the_pointer_has_rested_on_it_and_stops_when_it_leaves() {
        let (mut hearing, t) = (Hearing::default(), Instant::now());
        assert_eq!(hearing.pointer(Some(1), false, t), []);
        assert_eq!(hearing.pointer(Some(1), false, at(t, 100)), []);
        assert_eq!(hearing.pointer(Some(1), false, at(t, 400)), [Act::Start(1)]);
        assert_eq!(hearing.pointer(Some(1), true, at(t, 900)), []);
        assert_eq!(hearing.pointer(None, true, at(t, 950)), [Act::Stop(1)]);
    }

    #[test]
    fn crossing_the_copies_on_the_way_to_another_plays_none_of_them() {
        let (mut hearing, t) = (Hearing::default(), Instant::now());
        for step in 0..20 {
            let over = Some(step as u32);
            assert_eq!(hearing.pointer(over, false, at(t, step * 100)), []);
        }
    }

    #[test]
    fn pressing_play_on_a_copy_the_pointer_started_keeps_it_playing() {
        let (mut hearing, t) = (Hearing::default(), Instant::now());
        hearing.pointer(Some(1), false, t);
        hearing.pointer(Some(1), false, at(t, 400));
        assert_eq!(hearing.press(1), None, "it was playing already");
        assert_eq!(hearing.pointer(None, true, at(t, 500)), [], "it stopped with the pointer");
        // And resting on another copy does not take the deck from it.
        hearing.pointer(Some(2), true, at(t, 600));
        assert_eq!(hearing.pointer(Some(2), true, at(t, 1600)), []);
    }

    #[test]
    fn a_copy_paused_by_its_button_stays_paused_under_a_pointer_that_has_not_moved() {
        let (mut hearing, t) = (Hearing::default(), Instant::now());
        hearing.pointer(Some(1), false, t);
        assert_eq!(hearing.press(1), Some(Act::Resume(1)));
        assert_eq!(hearing.press(1), Some(Act::Stop(1)));
        assert_eq!(hearing.pointer(Some(1), false, at(t, 5_000)), []);
        // Leaving and coming back is asking again.
        hearing.pointer(None, false, at(t, 5_100));
        hearing.pointer(Some(1), false, at(t, 5_200));
        assert_eq!(hearing.pointer(Some(1), false, at(t, 5_600)), [Act::Start(1)]);
    }

    #[test]
    fn a_copy_that_reaches_its_end_is_not_started_again_by_the_same_rest() {
        let (mut hearing, t) = (Hearing::default(), Instant::now());
        hearing.pointer(Some(1), false, t);
        hearing.pointer(Some(1), false, at(t, 400));
        assert_eq!(hearing.pointer(Some(1), false, at(t, 9_000)), []);
        assert_eq!(hearing.press(1), Some(Act::Resume(1)), "its button should still play it");
    }

    #[test]
    fn a_copy_nobody_has_measured_is_as_long_as_the_others_with_the_same_audio() {
        let mut library = Library::new();
        let a = library.add(std::path::Path::new("/a.flac"));
        let b = library.add(std::path::Path::new("/b.flac"));
        let group = [a, b];
        assert_eq!(length_of(library.get(a).unwrap(), &group, &library), None);
        library.get_mut(b).unwrap().duration_secs = 402.0;
        let length = length_of(library.get(a).unwrap(), &group, &library);
        assert_eq!(length.as_deref(), Some("6:42"));
    }
}
