//! What a stick brought back changed: the line that says so, and the sheet
//! that lists it.
//!
//! What counts as a change, and which side it belongs to, is worked out in
//! [`crate::returned`]. This starts the look when a drive turns up, takes what
//! it found, and shows it.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use eframe::egui::{self, RichText, Ui};

use super::versions::words;
use super::{choice, hint, how_long_ago, job, plural, sheet_frame, sheet_height, App};
use crate::config::OnDriveChanges;
use crate::job::Job;
use crate::library::{now, Library, Track};
use crate::returned::{self, Ask, Looked, Named, News, Question, Taken};
use crate::theme;
use crate::versions::Version;

/// How many are drawn before **Show more**. Each is a few wrapped lines laid
/// out every frame, and a stick another computer rewrote can bring hundreds.
const AT_ONCE: usize = 40;

#[derive(Default)]
pub(super) struct Returned {
    /// Each mounted drive looked at, and its databases' stamp when it was. A
    /// drive that goes away is dropped, so that it is looked at when it comes
    /// back whatever its databases say: a player that only moved a cue need
    /// not have touched them.
    looked: HashMap<PathBuf, String>,
    questions: Vec<Question>,
    /// Oldest first, as on disk. Read when first wanted.
    log: Option<Vec<Taken>>,
    /// The file would not read. It is left alone rather than written over.
    unreadable: bool,
    said: Option<Said>,
    /// What [`App::names_asked`] had when the write now running began.
    pub(super) through_a_write: HashMap<u32, Vec<Asked>>,
    /// The sheet, and how many of what was taken it shows.
    sheet: Option<usize>,
}

/// A name or a rating changed on a drive, waiting on an answer.
pub(super) struct Asked {
    pub named: Named,
    /// As the last write left it.
    pub was: String,
    pub there: String,
}

/// The line over the list, until it is dismissed or acted on: a stick goes in
/// and somebody walks off to make tea.
struct Said {
    text: String,
    /// The look whose changes **Undo** takes back.
    took: Option<u64>,
}

impl Returned {
    pub(super) fn showing(&self) -> bool {
        self.sheet.is_some()
    }

    pub(super) fn open(&mut self) {
        self.sheet = Some(AT_ONCE);
    }

    pub(super) fn close(&mut self) -> bool {
        self.sheet.take().is_some()
    }

    /// Have a drive looked at again at the next chance, after a write to it.
    pub(super) fn look_again(&mut self, root: &Path) {
        self.looked.remove(root);
    }
}

fn name_of(track: &Track) -> String {
    match track.artist.trim() {
        "" => track.display_title(),
        artist => format!("{artist} \u{2014} {}", track.display_title()),
    }
}

/// Both sides of some news, value by value, each by its name.
fn compared(
    news: &News,
    now: &Version,
    then: &Version,
    names_now: impl Fn(Named) -> String,
) -> Vec<(&'static str, String, String)> {
    let blank = |text: String| if text.is_empty() { "none".to_string() } else { text };
    let names = news
        .names
        .iter()
        .map(|(named, then)| (named.label(), blank(names_now(*named)), blank(then.clone())));
    words(now, news.parts)
        .into_iter()
        .zip(words(then, news.parts))
        .map(|((name, now), (_, then))| (name, now, then))
        .chain(names)
        .collect()
}

fn pair(
    keep: choice::Line,
    change: choice::Line,
    values: &[(&'static str, String, String)],
) -> [choice::Line; 2] {
    let [mut keep, mut change] = [keep, change];
    for (name, now, then) in values {
        keep = keep.same(name, now.as_str());
        change = change.diff(name, now, then);
    }
    if !values.is_empty() && values.iter().all(|(_, now, then)| now == then) {
        change = change.context("Only colours, phrase ends or thousandths of a second differ.");
    }
    [keep.stacked(), change.stacked()]
}

impl App {
    /// Look at each drive that has just been plugged in, or that something
    /// has written to since the last look.
    pub(super) fn look_for_changes(&mut self, found: &[crate::watch::Found]) {
        self.returned.looked.retain(|root, _| found.iter().any(|f| f.root == *root));
        for crate::watch::Found { root, stamp, .. } in found {
            let stamp = stamp.clone().unwrap_or_default();
            if self.returned.looked.get(root) == Some(&stamp) || self.writing_under(root) {
                continue;
            }
            // Only a drive this collection has written: there is nothing to
            // compare any other with.
            let drive = self
                .library
                .drives
                .iter()
                .find(|d| !d.is_image && d.path == *root && !d.written.is_empty());
            let Some(drive) = drive.cloned() else { continue };
            self.returned.looked.insert(root.clone(), stamp);
            let key = self.config.onelibrary_key().map(str::to_string);
            let files = drive
                .written
                .iter()
                .filter_map(|w| Some((w.id, self.library.get(w.id)?.path.clone())))
                .collect();
            self.start(Job::DriveChanges(Box::new(Ask { drive, key, files })));
        }
    }

    /// The names and ratings a drive has that nobody has answered for yet, by
    /// track: what the drive's own record has, and what the drive says.
    pub(super) fn names_asked(&self, root: &Path) -> HashMap<u32, Vec<Asked>> {
        let asked = self.returned.questions.iter().filter(|q| q.root == root);
        asked
            .filter_map(|q| {
                let row = q.written.row.as_ref()?;
                let one = |(named, there): &(Named, String)| Asked {
                    named: *named,
                    was: named.written(row),
                    there: there.clone(),
                };
                Some((q.id, q.news.names.iter().map(one).collect::<Vec<_>>()))
            })
            .filter(|(_, names)| !names.is_empty())
            .collect()
    }

    /// Have the drive's record say what it did before the write about names
    /// still being asked about, so that the next look asks again.
    pub(super) fn keep_asking(&mut self) {
        let asked = std::mem::take(&mut self.returned.through_a_write);
        let Some(drive) = self.library.drives.get_mut(self.drive) else { return };
        for written in &mut drive.written {
            let (Some(names), Some(row)) = (asked.get(&written.id), &mut written.row) else {
                continue;
            };
            names.iter().for_each(|one| one.named.put_in_row(row, &one.was));
        }
    }

    /// Whether a job running or waiting writes this drive.
    fn writing_under(&self, root: &Path) -> bool {
        let writes = |claims: &job::Claims| claims.writes_under.iter().any(|dir| dir == root);
        self.working.iter().any(|work| writes(&work.claims))
            || self.queued.iter().any(|job| writes(&job.claims()))
    }

    /// Bring in what a stick has that is plainly the stick's, and ask about
    /// the rest.
    pub(super) fn take_what_changed(&mut self, looked: Looked) {
        let Looked { root, tracks } = looked;
        let asking = self.config.on_drive_changes == OnDriveChanges::Ask;
        let at = now();
        let mut taken = Vec::new();
        // Everything still open is found again by every look.
        self.returned.questions.retain(|q| q.root != root);

        let Library { tracks: collection, drives, .. } = &mut self.library;
        let Some(drive) = drives.iter_mut().find(|d| !d.is_image && d.path == root) else { return };
        for found in tracks {
            let id = found.was.id;
            // Synced or settled while it was being read, and so about a drive
            // that is not there any more. The write has it looked at again.
            if !drive.written.contains(&found.was) {
                continue;
            }
            let Some(track) = collection.iter_mut().find(|t| t.id == id) else { continue };
            let weighed = returned::weigh(track, &found);
            let (news, open) = returned::split(&weighed, asking);
            taken.extend(returned::take(track, drive, &found, &weighed.theirs, &news, &open, at));
            if !open.is_empty() {
                let Some(written) = drive.written.iter().find(|w| w.id == id).cloned() else {
                    continue;
                };
                self.returned.questions.push(Question {
                    root: root.clone(),
                    drive: drive.label.clone(),
                    id,
                    found,
                    theirs: weighed.theirs,
                    news: open,
                    written,
                });
            }
        }

        let label = drive.label.clone();
        let asked = self.returned.questions.iter().filter(|q| q.root == root).count();
        // Digests to keep even where nothing changed.
        self.save();
        if taken.is_empty() && asked == 0 {
            return;
        }
        let mut text = match taken.len() {
            0 => String::new(),
            n => format!("Imported changes to {} from {label}.", plural(n, "track")),
        };
        if asked > 0 {
            if !text.is_empty() {
                text.push(' ');
            }
            text.push_str(&match (asked, asking) {
                (_, true) => format!("{} changed on {label}.", plural(asked, "track")),
                (1, false) => "1 needs you to choose.".to_string(),
                (n, false) => format!("{n} need you to choose."),
            });
        }
        for one in &taken {
            crate::info!("#{} changed on {label}: {:?} {:?}", one.id, one.parts, one.names);
        }
        self.note(text.clone(), theme::text());
        self.returned.said = Some(Said { text, took: (!taken.is_empty()).then_some(at) });
        let ids: Vec<u32> = taken.iter().map(|one| one.id).collect();
        self.log_taken(taken);
        self.prep_replaced(&ids);
    }

    /// What was taken before, off disk the first time.
    fn taken(&mut self) -> &mut Vec<Taken> {
        if self.returned.log.is_none() {
            let read = returned::read(&returned::file(self.saver.path())).unwrap_or_else(|e| {
                self.returned.unreadable = true;
                self.note(format!("{e:#}"), theme::alert());
                Vec::new()
            });
            self.returned.log = Some(read);
        }
        self.returned.log.get_or_insert_default()
    }

    fn log_taken(&mut self, more: Vec<Taken>) {
        if more.is_empty() {
            return;
        }
        self.taken().extend(more);
        self.write_taken();
    }

    fn write_taken(&mut self) {
        let at = returned::file(self.saver.path());
        let unreadable = self.returned.unreadable;
        if let Some(log) = self.returned.log.as_mut().filter(|_| !unreadable) {
            if let Err(e) = returned::write(&at, log) {
                self.note(format!("{e:#}"), theme::alert());
            }
        }
    }

    /// Everything that shows a track's prep, told it was replaced.
    fn prep_replaced(&mut self, ids: &[u32]) {
        if self.replaced_cues.as_ref().is_some_and(|(of, ..)| ids.contains(of)) {
            self.replaced_cues = None;
        }
        if self.bpm_entry.0.is_some_and(|of| ids.contains(&of)) {
            self.bpm_entry = (None, String::new());
        }
        self.save();
        self.replan();
        self.rebuild();
    }

    /// Put back what some of what was taken replaced.
    pub(super) fn undo_taken(&mut self, which: impl Fn(&Taken) -> bool) {
        let mut ids = Vec::new();
        let mut kept = 0;
        let mut log = std::mem::take(self.taken());
        // Newest first, or two changes to one cue would undo to the middle.
        for one in log.iter().rev().filter(|one| which(one)) {
            let track = self.library.get_mut(one.id).filter(|t| t.added == one.added);
            let Some(track) = track else { continue };
            let news = one.undoable(track);
            kept += usize::from(news.parts != one.parts || news.names.len() != one.names.len());
            if news.is_empty() {
                continue;
            }
            returned::apply(track, &one.was, &news);
            ids.push(one.id);
            // The stick still has its own version, so it is owed this one.
            let drive = self.library.drives.iter_mut().find(|d| d.path == one.root);
            let written = drive.and_then(|d| d.written.iter_mut().find(|w| w.id == one.id));
            if let Some(written) = written {
                returned::owe_a_write(written);
            }
        }
        log.retain(|one| !which(one));
        *self.taken() = log;
        self.write_taken();
        self.returned.said = None;
        let mut text = format!("Undid changes to {}.", plural(ids.len(), "track"));
        if kept > 0 {
            text.push_str(&format!(
                " On {}, what you changed again since was left alone.",
                plural(kept, "track")
            ));
        }
        self.note(text, theme::text());
        self.prep_replaced(&ids);
    }

    /// Settle some of the questions one way.
    pub(super) fn answer_returned(&mut self, theirs: bool, which: impl Fn(&Question) -> bool) {
        let at = now();
        let (mut taken, mut ids) = (Vec::new(), Vec::new());
        let (answered, left) =
            std::mem::take(&mut self.returned.questions).into_iter().partition(|q| which(q));
        self.returned.questions = left;
        let answered: Vec<Question> = answered;
        let Library { tracks, drives, .. } = &mut self.library;
        for q in answered {
            let Some(track) = tracks.iter_mut().find(|t| t.id == q.id) else { continue };
            let Some(drive) = drives.iter_mut().find(|d| d.path == q.root) else { continue };
            let Some(place) = drive.written.iter().position(|w| *w == q.written) else { continue };
            match theirs {
                true => {
                    let none = News::default();
                    taken.extend(returned::take(
                        track, drive, &q.found, &q.theirs, &q.news, &none, at,
                    ));
                }
                false => returned::refuse(&mut drive.written[place], &q.found, track),
            }
            ids.push(q.id);
        }
        if self.returned.questions.is_empty() {
            self.returned.said = None;
        }
        self.log_taken(taken);
        self.prep_replaced(&ids);
    }

    /// Drop the questions a sync has settled since they were asked.
    fn drop_settled_questions(&mut self) {
        let drives = &self.library.drives;
        self.returned
            .questions
            .retain(|q| drives.iter().any(|d| d.path == q.root && d.written.contains(&q.written)));
    }

    /// What came back changed, over the list.
    pub(super) fn returned_line(&mut self, ui: &mut Ui) {
        let Some(said) = &self.returned.said else { return };
        let (mut undo, mut see, mut dismiss) = (None, false, false);
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new(&said.text).color(theme::text()));
            see = ui
                .button("See changes\u{2026}")
                .on_hover_text("Lists each change, with a way to undo it or choose a side.")
                .clicked();
            if let Some(took) = said.took {
                if ui
                    .button("Undo import")
                    .on_hover_text("Puts every one of these tracks back as it was here.")
                    .clicked()
                {
                    undo = Some(took);
                }
            }
            dismiss = ui
                .button("Dismiss")
                .on_hover_text(
                    "Hides this line. The changes stay listed under Switch drive, Changes from \
                     drives.",
                )
                .clicked();
        });
        ui.add_space(2.0);
        if see {
            self.returned.open();
        }
        if see || dismiss {
            self.returned.said = None;
        }
        if let Some(took) = undo {
            self.undo_taken(|one| one.at == took);
        }
    }

    pub(super) fn returned_sheet(&mut self, ctx: &egui::Context) {
        let Some(shown) = self.returned.sheet else { return };
        self.taken();
        self.drop_settled_questions();
        let mut open = true;
        let mut answer = None;
        choice::sheet(ctx, "returned", "Changes from drives")
            .open(&mut open)
            .resizable(true)
            .default_width(760.0)
            .default_height(520.0)
            .max_height(sheet_height(ctx))
            .frame(sheet_frame())
            .show(ctx, |ui| answer = self.returned_body(ui, shown));
        if !open {
            self.returned.sheet = None;
        }
        match answer {
            None => {}
            Some(Answer::More) => self.returned.sheet = Some(shown + AT_ONCE),
            Some(Answer::Side { theirs, of: None }) => self.answer_returned(theirs, |_| true),
            Some(Answer::Side { theirs, of: Some((root, id)) }) => {
                self.answer_returned(theirs, |q| q.id == id && q.root == root)
            }
            Some(Answer::Undo { at, id }) => self.undo_taken(|t| t.at == at && t.id == id),
        }
    }

    fn returned_body(&self, ui: &mut Ui, shown: usize) -> Option<Answer> {
        let questions = &self.returned.questions;
        let log = self.returned.log.as_deref().unwrap_or_default();
        let mut answer = None;
        if questions.is_empty() && log.is_empty() {
            hint(
                ui,
                "Nothing yet. When a drive you have synced is plugged in, Booth checks its grids, \
                 cues, phrases, names, keys and ratings, and what changed is listed here.",
            );
            return None;
        }
        egui::ScrollArea::vertical().auto_shrink([false, true]).show(ui, |ui| {
            if !questions.is_empty() {
                ui.label(RichText::new("Choose which to keep").strong().color(theme::amber()));
                ui.horizontal(|ui| {
                    for (theirs, label, hover) in [
                        (false, "Keep all mine", "Leaves the collection as it is."),
                        (true, "Take all the drive\u{2019}s", "Imports every one listed here."),
                    ] {
                        if ui.button(label).on_hover_text(hover).clicked() {
                            answer = Some(Answer::Side { theirs, of: None });
                        }
                    }
                });
                ui.add_space(6.0);
            }
            for (n, q) in questions.iter().take(shown).enumerate() {
                let Some(track) = self.library.get(q.id) else { continue };
                ui.label(RichText::new(name_of(track)).strong().color(theme::text()));
                let now = Version::of(track, None);
                let values = compared(&q.news, &now, &q.theirs, |named| named.here(track));
                let lines = pair(
                    choice::Line::now(
                        "Keep mine",
                        "Leaves the collection as it is. The next sync puts it on the drive.",
                    )
                    .context("in the collection"),
                    choice::Line::change(
                        "Take the drive\u{2019}s",
                        "Imports it. What is here now can be put back from this list.",
                    )
                    .context(format!(
                        "on {}, changed {}",
                        q.drive,
                        how_long_ago(q.found.stamp.at)
                    )),
                    &values,
                );
                ui.push_id(("question", n), |ui| {
                    if let Some(pressed) = choice::lines(ui, &lines) {
                        let of = Some((q.root.clone(), q.id));
                        answer = Some(Answer::Side { theirs: pressed == 1, of });
                    }
                });
                ui.add_space(8.0);
            }

            if !log.is_empty() {
                ui.label(RichText::new("Imported").strong().color(theme::text()));
                hint(
                    ui,
                    "Undo puts the track back as it was. The next sync puts that on the drive.",
                );
                ui.add_space(4.0);
            }
            for (n, one) in log.iter().rev().take(shown).enumerate() {
                let track = self.library.get(one.id).filter(|track| track.added == one.added);
                let Some(track) = track else { continue };
                ui.label(RichText::new(name_of(track)).strong().color(theme::text()));
                let news = News {
                    parts: one.parts,
                    names: one.names.iter().map(|(n, was, _)| (*n, was.clone())).collect(),
                };
                let values = compared(&news, &one.became, &one.was, |named| {
                    let became = one.names.iter().find(|(n, ..)| *n == named);
                    became.map(|(_, _, now)| now.clone()).unwrap_or_default()
                });
                let undoable = !one.undoable(track).is_empty();
                let undo = choice::Line::change("Undo", "Puts these back as they were.")
                    .enabled(undoable)
                    .context(match undoable {
                        true => "before",
                        false => "before. All of this has been changed again since.",
                    });
                let from = format!("from {}, {}", one.drive, how_long_ago(Some(one.at)));
                let lines = pair(choice::Line::now("", "").context(from), undo, &values);
                ui.push_id(("taken", n), |ui| {
                    if choice::lines(ui, &lines).is_some() {
                        answer = Some(Answer::Undo { at: one.at, id: one.id });
                    }
                });
                ui.add_space(8.0);
            }
            if questions.len().max(log.len()) > shown
                && ui.button("Show more").on_hover_text("Lists the next ones.").clicked()
            {
                answer = Some(Answer::More);
            }
        });
        answer
    }
}

#[cfg(feature = "screenshot")]
impl App {
    /// A stick back from a night, as if two tracks had been changed on it and
    /// one of them here as well.
    pub(super) fn show_returned(&mut self) {
        use crate::library::{Held, Stamp, Written};
        use crate::versions::Parts;
        let ids: Vec<u32> = self.library.tracks.iter().take(2).map(|t| t.id).collect();
        let [first, second] = ids[..] else { return };
        let grid_and_hot = Parts { grid: true, hot: true, ..Parts::NONE };
        let edited = |track: &Track| {
            let mut there = track.clone();
            crate::grid::nudge(&mut there, 12);
            if let Some(cue) = there.cues.iter_mut().rfind(|cue| cue.letter != 0) {
                cue.time_ms += 7_500;
            }
            there
        };
        let Some(track) = self.library.get_mut(first) else { return };
        let was = Version::of(track, None);
        *track = edited(track);
        Named::Rating.put(track, "4\u{2605}");
        let log = vec![Taken {
            at: now() - 40,
            drive: "SANDISK".into(),
            root: "/Volumes/SANDISK".into(),
            id: first,
            added: track.added,
            parts: grid_and_hot,
            was,
            became: Version::of(track, None),
            names: vec![(Named::Rating, String::new(), "4\u{2605}".into())],
        }];
        self.returned.log = Some(log);
        let Some(track) = self.library.get(second) else { return };
        let theirs = Version::of(&edited(track), None);
        let written = Written { id: second, ..Default::default() };
        let stamp = Stamp { at: Some(now() - 9 * 3_600), ..Default::default() };
        self.library.drives.push(crate::library::Drive {
            label: "SANDISK".into(),
            path: "/Volumes/SANDISK".into(),
            written: vec![written.clone()],
            ..Default::default()
        });
        let found = returned::Found {
            was: written.clone(),
            stamp,
            held: Held::default(),
            analysis: None,
            details: Vec::new(),
            moved: None,
        };
        self.returned.questions.push(Question {
            root: "/Volumes/SANDISK".into(),
            drive: "SANDISK".into(),
            id: second,
            found,
            theirs,
            news: News { parts: Parts { hot: true, ..Parts::NONE }, names: Vec::new() },
            written,
        });
        self.returned.said = Some(Said {
            text: "Imported changes to 1 track from SANDISK. 1 needs you to choose.".into(),
            took: Some(now()),
        });
        self.returned.open();
        self.rebuild();
    }
}

enum Answer {
    More,
    /// For one track, or for all of them.
    Side {
        theirs: bool,
        of: Option<(PathBuf, u32)>,
    },
    Undo {
        at: u64,
        id: u32,
    },
}

#[cfg(test)]
mod tests {
    //! Against a drive the window really writes, edited the way a player
    //! edits one: the analysis files rewritten in place, and the row in the
    //! newer database.

    use super::*;
    use crate::config::Config;
    use crate::library::{CueMark, Drive};
    use booth_cli::audio::encode::{write_file, Codec, EncodeOptions};
    use booth_cli::export::{anlz, waveform::WaveformData, BeatGrid, Cue};
    use booth_cli::rekordbox::anlz::{read_files, Analysis};
    use egui_kittest::kittest::Queryable;
    use egui_kittest::Harness;
    use std::time::{Duration, SystemTime};

    const KEY: &str = "a-key-that-is-not-the-real-one";

    struct Booth {
        app: App,
        dir: PathBuf,
        id: u32,
    }

    impl Drop for Booth {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }

    /// Twenty seconds of a kick at 120, which is enough for a grid.
    fn write_kicks(at: &Path, pitch: f32) {
        const RATE: usize = 44_100;
        let mut plane = vec![0.0f32; RATE * 20];
        for start in (RATE / 4..plane.len() - RATE / 4).step_by(RATE / 2) {
            for i in 0..RATE / 4 {
                let t = i as f32 / RATE as f32;
                plane[start + i] +=
                    0.7 * (-30.0 * t).exp() * (std::f32::consts::TAU * pitch * t).sin();
            }
        }
        let audio = booth_cli::audio::Audio::new(RATE as u32, vec![plane.clone(), plane]).unwrap();
        write_file(at, &audio, Codec::Flac, &EncodeOptions::default()).unwrap();
    }

    fn cue(letter: u8, time_ms: u32, label: &str) -> CueMark {
        CueMark {
            letter,
            time_ms,
            label: label.into(),
            color: crate::job::cue_color(letter),
            loop_end_ms: None,
            yours: true,
        }
    }

    impl Booth {
        /// A collection of one track, on a stick it has just written.
        fn synced(name: &str) -> Self {
            let dir =
                std::env::temp_dir().join(format!("booth-back-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(dir.join("USB")).unwrap();
            let mut library = Library::new();
            let id = Self::track(&mut library, &dir, "Marrow", 55.0);
            library.add_playlist("Sat", "").unwrap();
            library.playlists[0].tracks.push(id);
            library.drives.push(Drive {
                label: "SANDISK".into(),
                path: dir.join("USB"),
                playlists: vec!["Sat".into()],
                ..Default::default()
            });
            let mut booth = Self { app: Self::opened(library, &dir), dir, id };
            booth.sync();
            booth.plug_in();
            assert!(booth.app.returned.said.is_none(), "nothing has happened to it yet");
            booth
        }

        fn track(library: &mut Library, dir: &Path, title: &str, pitch: f32) -> u32 {
            let file = dir.join(format!("{title}.flac"));
            write_kicks(&file, pitch);
            let id = library.add(&file);
            let track = library.get_mut(id).unwrap();
            track.title = title.into();
            track.genre = "Dubstep".into();
            track.key = "8A".into();
            track.analyzed = true;
            track.has_grid = true;
            track.bpm = 120.0;
            track.duration_secs = 20.0;
            track.downbeat_ms = Some(250);
            track.cues = vec![cue(0, 250, "Start"), cue(1, 4_250, "Drop"), cue(2, 8_250, "Break")];
            id
        }

        fn opened(library: Library, dir: &Path) -> App {
            let config = Config {
                onelibrary_key: KEY.into(),
                keep_drives: false,
                write_tags: crate::config::WriteTags::Never,
                ..Config::default()
            };
            let at = dir.join("library.json");
            App::assemble(library, at, config, dir.join("config.json"), String::new())
        }

        fn wait(&mut self) {
            let until = std::time::Instant::now() + Duration::from_secs(60);
            while self.app.running() || !self.app.queued.is_empty() {
                assert!(std::time::Instant::now() < until, "a job never ended");
                self.app.collect();
                self.app.pump();
                std::thread::sleep(Duration::from_millis(5));
            }
        }

        fn sync(&mut self) {
            self.app.examine_drive();
            self.app.write_drive();
            self.wait();
        }

        /// Out of its socket and back in.
        fn plug_in(&mut self) {
            self.app.look_for_changes(&[]);
            let root = self.dir.join("USB");
            let stamp = crate::history::stamp(&root);
            self.app.look_for_changes(&[crate::watch::Found { root, stamp, listing: None }]);
            self.wait();
        }

        fn here(&self) -> &Track {
            self.app.library.get(self.id).unwrap()
        }

        fn files(&self) -> [PathBuf; 3] {
            let written = &self.app.library.drives[0].written;
            let written = written.iter().find(|w| w.id == self.id).unwrap();
            let names = crate::sync::analysis_files(&written.row.as_ref().unwrap().analyze_path);
            names.map(|name| self.dir.join("USB").join(name))
        }

        fn on_stick(&self) -> Analysis {
            let [dat, ext, _] = self.files().map(|at| std::fs::read(at).unwrap_or_default());
            read_files(&dat, Some(&ext)).unwrap()
        }

        /// Change a track on a player: its files are written again, later.
        fn on_the_deck(&self, change: impl FnOnce(&mut Analysis)) {
            let mut there = self.on_stick();
            change(&mut there);
            let files = anlz::Analysis {
                on_drive_path: &there.path,
                grid: &there.grid,
                cues: &there.cues,
                waveforms: &WaveformData::silent(20.0),
                structure: there.structure.as_ref(),
                vbr: None,
            };
            let [dat, ext, _] = self.files();
            std::fs::write(&dat, files.dat()).unwrap();
            std::fs::write(&ext, files.ext()).unwrap();
            self.shift_dates(3 * 3_600 + 17);
        }

        fn shift_dates(&self, secs: u64) {
            for at in self.files() {
                let file = std::fs::File::options().write(true).open(&at).unwrap();
                let was = file.metadata().unwrap().modified().unwrap();
                file.set_modified(was.max(SystemTime::UNIX_EPOCH) + Duration::from_secs(secs))
                    .unwrap();
            }
        }

        fn in_the_database(&self, sql: &str) {
            let at = booth_cli::rekordbox::onelibrary::find(&self.dir.join("USB")).unwrap();
            let db = rusqlite::Connection::open(at).unwrap();
            db.execute_batch(&format!("PRAGMA key = '{KEY}'; {sql}")).unwrap();
        }

        /// What the drive calls its one track, and its stars.
        fn listed(&self) -> (String, String, u32) {
            let at = booth_cli::rekordbox::onelibrary::find(&self.dir.join("USB")).unwrap();
            let db = rusqlite::Connection::open(at).unwrap();
            db.execute_batch(&format!("PRAGMA key = '{KEY}'")).unwrap();
            let sql = "SELECT title, coalesce((SELECT name FROM album WHERE album_id = \
                       content.album_id), ''), rating FROM content";
            db.query_row(sql, [], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?))).unwrap()
        }

        /// As a build before this one would have recorded the drive.
        fn forget_digests(&mut self) {
            for written in &mut self.app.library.drives[0].written {
                (written.held, written.mine) = (None, None);
            }
        }

        fn hot(&self) -> Vec<(u8, u32)> {
            hot(&self.here().cues)
        }

        fn sheet(self) -> Harness<'static, Booth> {
            Harness::builder()
                .with_size(egui::vec2(1_000.0, 900.0))
                .build_state(|ctx, booth: &mut Booth| booth.app.returned_sheet(ctx), self)
        }
    }

    fn hot(cues: &[CueMark]) -> Vec<(u8, u32)> {
        cues.iter().filter(|c| c.letter != 0).map(|c| (c.letter, c.time_ms)).collect()
    }

    fn move_hot(there: &mut Analysis, letter: u8, to: u32) {
        there.cues.iter_mut().find(|cue| cue.hot_cue == letter).unwrap().time_ms = to;
    }

    #[test]
    fn a_stick_nobody_touched_changes_nothing_even_from_another_time_zone() {
        let mut booth = Booth::synced("same");
        let before = booth.here().clone();
        let held = booth.app.library.drives[0].written[0].held;
        assert!(held.is_some_and(|held| held.details.is_some()), "it was read after the write");
        booth.plug_in();
        booth.shift_dates(8 * 3_600);
        booth.plug_in();
        assert_eq!(*booth.here(), before);
        assert!(booth.app.returned.said.is_none() && booth.app.returned.questions.is_empty());
        assert!(booth.app.plan.is_empty(), "{:?}", booth.app.plan);
    }

    #[test]
    fn what_a_player_and_another_computer_changed_comes_in_and_all_of_it_can_be_undone() {
        let mut booth = Booth::synced("all");
        let before = booth.here().clone();
        booth.on_the_deck(|there| {
            there.grid = BeatGrid::constant(124.0, 300, 20_000);
            move_hot(there, 1, 5_000);
            there.cues.push(Cue::hot(3, 12_000).looping(14_000).with_comment("Loop"));
            there.cues.iter_mut().find(|cue| !cue.is_hot()).unwrap().time_ms = 300;
        });
        booth.in_the_database(
            "UPDATE content SET rating = 4; UPDATE genre SET name = 'Techno'; \
             UPDATE content SET key_id = 21",
        );
        booth.plug_in();

        let track = booth.here();
        assert_eq!((track.bpm.round(), crate::grid::first_beat(track)), (124.0, 300));
        assert_eq!(booth.hot(), [(1, 5_000), (2, 8_250), (3, 12_000)]);
        assert_eq!(track.cues.iter().find(|c| c.letter == 3).unwrap().loop_end_ms, Some(14_000));
        assert_eq!(track.cues.iter().find(|c| c.letter == 0).unwrap().time_ms, 300);
        assert_eq!((track.genre.as_str(), track.key.as_str()), ("Techno", "1A"));
        assert_eq!(track.tags, ["4\u{2605}"]);
        assert!(booth.app.plan.is_empty(), "the stick has it already: {:?}", booth.app.plan);
        assert!(booth.app.returned.questions.is_empty());
        booth.plug_in();
        assert_eq!(booth.app.returned.log.as_ref().unwrap().len(), 1, "it came in once");

        // After a restart, with the stick out.
        booth.app.save_now();
        let library = Library::load(booth.app.library_path()).unwrap();
        booth.app = Booth::opened(library, &booth.dir.clone());
        booth.app.returned.open();
        let mut harness = std::mem::replace(&mut booth, Booth::nothing()).sheet();
        harness.run();
        harness.get_by_label("Undo").click();
        harness.run();
        let booth = harness.state_mut();
        let track = booth.here();
        let same =
            Version::of(track, None).same(&Version::of(&before, None), crate::versions::Parts::ALL);
        assert!(same, "{track:?}");
        assert_eq!(
            (&track.genre, &track.key, &track.tags),
            (&before.genre, &before.key, &before.tags)
        );

        // And the next sync puts it back on the stick, where it stays.
        booth.app.replan();
        assert_eq!(booth.app.plan.writes(), [booth.id]);
        booth.sync();
        let there = booth.on_stick();
        assert_eq!((there.bpm(), there.time_of(1)), (Some(120.0), Some(250)));
        assert_eq!(hot(&crate::job::cue_marks(&there.cues)), [(1, 4_250), (2, 8_250)]);
        booth.plug_in();
        assert!(booth.app.returned.said.is_none());
        assert_eq!(booth.here().bpm, 120.0);
    }

    #[test]
    fn a_grid_slid_on_a_player_survives_the_track_being_written_again() {
        let mut booth = Booth::synced("slid");
        booth.on_the_deck(|there| there.grid = BeatGrid::constant(120.0, 280, 20_000));
        booth.plug_in();
        assert_eq!(booth.here().downbeat_ms, Some(280));
        booth.app.library.get_mut(booth.id).unwrap().cues[1].time_ms = 6_250;
        booth.app.replan();
        booth.sync();
        assert_eq!(booth.on_stick().time_of(1), Some(280));
    }

    #[test]
    fn a_grid_a_player_started_before_the_track_does_is_kept_and_written_back_without_that_beat() {
        let mut booth = Booth::synced("early");
        let dat = booth.files()[0].clone();
        booth.on_the_deck(|there| {
            // Beat four of the bar before, at 300 ms before the start.
            there.grid = BeatGrid::constant(120.0, 200, 20_000);
            let mut early = there.grid.beats[3];
            early.time_ms = (-300i32) as u32;
            there.grid.beats.insert(0, early);
        });
        let early = |at: &Path| booth_cli::rekordbox::anlz::read(&std::fs::read(at).unwrap());
        assert_eq!(early(&dat).unwrap().early_beats, 1);
        booth.plug_in();

        let track = booth.here();
        assert_eq!((track.bpm, track.downbeat_ms), (120.0, Some(200)));
        assert!(track.beat_ms.is_empty(), "an even grid, whatever came before it");
        assert_eq!(booth.app.plan.writes(), [booth.id], "the stick still has the early beat");
        booth.sync();
        let there = early(&dat).unwrap();
        assert_eq!((there.early_beats, there.time_of(1)), (0, Some(200)));
        booth.plug_in();
        assert!(booth.app.plan.is_empty(), "and it is written once: {:?}", booth.app.plan);
        assert_eq!(booth.here().downbeat_ms, Some(200));
    }

    #[test]
    fn a_grid_changed_there_and_a_cue_changed_here_are_not_a_question() {
        let mut booth = Booth::synced("parts");
        booth.app.library.get_mut(booth.id).unwrap().cues[2].time_ms = 9_250;
        booth.on_the_deck(|there| there.grid = BeatGrid::constant(120.0, 290, 20_000));
        booth.plug_in();
        assert!(booth.app.returned.questions.is_empty());
        assert_eq!(booth.here().downbeat_ms, Some(290));
        assert_eq!(booth.hot(), [(1, 4_250), (2, 9_250)]);
        assert_eq!(booth.app.plan.writes(), [booth.id], "the stick is still owed the cue");
        booth.app.examine_drive();
        assert!(booth.app.clashes.is_empty(), "and the sync sheet has nothing to ask either");
    }

    /// Hot cue A moved in both places.
    fn clashing(name: &str) -> Booth {
        let mut booth = Booth::synced(name);
        booth.app.library.get_mut(booth.id).unwrap().cues[1].time_ms = 6_250;
        booth.on_the_deck(|there| move_hot(there, 1, 5_000));
        booth.plug_in();
        assert_eq!(booth.app.returned.questions.len(), 1);
        assert_eq!(booth.hot()[0], (1, 6_250), "nothing is taken over work done here");
        booth.plug_in();
        assert_eq!(booth.app.returned.questions.len(), 1, "asked once however often it is seen");
        booth.app.returned.open();
        booth
    }

    #[test]
    fn a_cue_moved_in_both_places_is_asked_about_and_the_drives_can_be_taken() {
        let mut harness = clashing("theirs").sheet();
        harness.run();
        harness.get_by_label("Take the drive\u{2019}s").click();
        harness.run();
        let booth = harness.state_mut();
        assert_eq!(booth.hot()[0], (1, 5_000));
        assert!(booth.app.returned.questions.is_empty());
        booth.plug_in();
        assert!(booth.app.returned.questions.is_empty(), "it was answered");
        // Mine is not lost by answering.
        booth.app.undo_taken(|_| true);
        assert_eq!(booth.hot()[0], (1, 6_250));
    }

    #[test]
    fn keeping_mine_leaves_the_collection_alone_and_puts_it_on_the_stick() {
        let mut harness = clashing("mine").sheet();
        harness.run();
        harness.get_by_label("Keep mine").click();
        harness.run();
        let booth = harness.state_mut();
        booth.plug_in();
        assert!(booth.app.returned.questions.is_empty(), "it was answered");
        booth.sync();
        assert_eq!(hot(&crate::job::cue_marks(&booth.on_stick().cues))[0], (1, 6_250));
        assert_eq!(booth.hot()[0], (1, 6_250));
    }

    #[test]
    fn a_sync_before_the_look_does_not_lose_what_the_player_did() {
        let mut booth = Booth::synced("raced");
        booth.on_the_deck(|there| move_hot(there, 1, 5_000));
        let other = Booth::track(&mut booth.app.library, &booth.dir.clone(), "Untold", 80.0);
        booth.app.library.playlists[0].tracks.push(other);
        booth.app.replan();
        booth.sync();
        booth.plug_in();
        assert_eq!(booth.hot()[0], (1, 5_000));
    }

    #[test]
    fn a_stick_written_by_an_older_booth_is_learnt_if_untouched_and_asked_about_if_not() {
        let mut booth = Booth::synced("older");
        booth.forget_digests();
        booth.shift_dates(3_600);
        booth.plug_in();
        assert!(booth.app.returned.questions.is_empty());
        assert!(booth.app.library.drives[0].written[0].held.is_some(), "ready for next time");

        booth.forget_digests();
        booth.on_the_deck(|there| move_hot(there, 1, 5_000));
        booth.plug_in();
        let asked = &booth.app.returned.questions;
        assert_eq!(asked.len(), 1);
        let parts = asked[0].news.parts;
        assert!(parts.hot && !parts.grid && !parts.memory, "{parts:?}");
        assert_eq!(booth.hot()[0], (1, 4_250));
    }

    #[test]
    fn asked_to_ask_first_nothing_comes_in_until_it_is_answered() {
        let mut booth = Booth::synced("ask");
        booth.app.config.on_drive_changes = OnDriveChanges::Ask;
        booth.on_the_deck(|there| move_hot(there, 1, 5_000));
        booth.in_the_database("UPDATE content SET rating = 3");
        booth.plug_in();
        assert_eq!(booth.hot()[0], (1, 4_250));
        assert!(booth.here().tags.is_empty());
        booth.app.answer_returned(true, |_| true);
        assert_eq!(booth.hot()[0], (1, 5_000));
        assert_eq!(booth.here().tags, ["3\u{2605}"]);
        assert!(booth.app.plan.is_empty());
    }

    #[test]
    fn a_name_taken_off_a_stick_is_still_on_it_after_the_track_is_written_again() {
        let mut booth = Booth::synced("name-stays");
        let file = booth.here().path.clone();
        booth.in_the_database("UPDATE content SET title = 'Night Drive', rating = 4");
        booth.plug_in();
        assert_eq!(booth.here().title, "Night Drive");
        let before = std::fs::read(&file).unwrap();

        let id = booth.id;
        booth.app.library.get_mut(id).unwrap().cues[1].time_ms = 5_250;
        booth.app.replan();
        assert_eq!(booth.app.plan.update.len(), 1);
        booth.sync();
        assert_eq!(booth.listed(), ("Night Drive".into(), String::new(), 4));
        assert_eq!(std::fs::read(&file).unwrap(), before, "the music was not to be touched");
        booth.plug_in();
        assert!(booth.app.plan.is_empty() && booth.app.returned.questions.is_empty());
    }

    #[test]
    fn a_new_album_and_rating_reach_the_stick_without_preparing_the_track_again() {
        let mut booth = Booth::synced("relabel");
        let analysis = std::fs::metadata(&booth.files()[0]).unwrap().modified().unwrap();
        let id = booth.id;
        let track = booth.app.library.get_mut(id).unwrap();
        track.album = "Livity".into();
        track.tags.push("3\u{2605}".into());
        booth.app.replan();
        assert!(booth.app.plan.update.is_empty());
        assert_eq!(booth.app.plan.relabel, [(id, "new album, rating".to_string())]);
        booth.sync();
        assert_eq!(booth.listed(), ("Marrow".into(), "Livity".into(), 3));
        assert_eq!(std::fs::metadata(&booth.files()[0]).unwrap().modified().unwrap(), analysis);
        booth.plug_in();
        assert!(booth.app.plan.is_empty(), "{:?}", booth.app.plan);
        assert!(booth.app.returned.said.is_none(), "its own names are not news");
    }

    #[test]
    fn a_name_changed_in_both_places_is_still_asked_about_after_a_sync() {
        let mut booth = Booth::synced("name-asked");
        booth.in_the_database("UPDATE content SET title = 'Theirs'");
        let id = booth.id;
        booth.app.library.get_mut(id).unwrap().title = "Mine".into();
        booth.plug_in();
        assert_eq!(booth.app.returned.questions.len(), 1);
        booth.app.replan();
        booth.sync();
        assert_eq!(booth.listed().0, "Theirs", "the write is not the answer");
        booth.plug_in();
        assert_eq!(booth.here().title, "Mine");
        assert_eq!(booth.app.returned.questions.len(), 1);
        booth.app.answer_returned(false, |_| true);
        booth.sync();
        assert_eq!(booth.listed().0, "Mine");
        booth.plug_in();
        assert!(booth.app.plan.is_empty() && booth.app.returned.questions.is_empty());
    }

    #[test]
    fn a_track_put_on_the_stick_again_as_an_mp3_is_the_same_track() {
        let mut booth = Booth::synced("converted");
        let usb = booth.dir.join("USB");
        let row = booth.app.library.drives[0].written[0].row.clone().unwrap();
        booth.on_the_deck(|there| move_hot(there, 1, 5_000));
        let was = usb.join(row.file_path.trim_start_matches('/'));
        let audio = booth_cli::audio::decode::decode_file(&was).unwrap();
        write_file(&usb.join("Contents/m.mp3"), &audio, Codec::Mp3, &EncodeOptions::default())
            .unwrap();
        std::fs::remove_file(was).unwrap();
        std::fs::remove_file(usb.join(booth_cli::volume::LEGACY_DATABASE)).unwrap();
        booth.in_the_database("UPDATE content SET path = '/Contents/m.mp3'");
        booth.plug_in();
        assert_eq!(booth.app.returned.questions.len(), 1);
        booth.app.answer_returned(true, |_| true);
        assert_eq!(booth.hot(), [(1, 5_000), (2, 8_250)]);
    }

    #[test]
    fn a_track_filed_and_tagged_differently_on_the_stick_is_known_by_its_sound() {
        let mut booth = Booth::synced("moved");
        let usb = booth.dir.join("USB");
        let row = booth.app.library.drives[0].written[0].row.clone().unwrap();
        booth.on_the_deck(|there| move_hot(there, 1, 5_000));
        // Another program's idea of where it goes, with tags of its own, and
        // a stranger beside it that is no longer and no shorter in name only.
        std::fs::create_dir_all(usb.join("Contents/Batu")).unwrap();
        let to = usb.join("Contents/Batu/01 Marrow.flac");
        let was = usb.join(row.file_path.trim_start_matches('/'));
        std::fs::copy(&was, &to).unwrap();
        std::fs::remove_file(was).unwrap();
        let long = std::fs::metadata(&to).unwrap().len();
        let tags = booth_cli::tag::Metadata {
            title: Some("Marrow (a much longer title than the one it had) ".repeat(200)),
            ..Default::default()
        };
        booth_cli::tag::write_tags(&to, &tags, booth_cli::tag::OnExisting::Overwrite, None)
            .unwrap();
        assert_ne!(std::fs::metadata(&to).unwrap().len(), long, "the size says nothing");
        std::fs::remove_file(usb.join(booth_cli::volume::LEGACY_DATABASE)).unwrap();
        booth.in_the_database("UPDATE content SET path = '/Contents/Batu/01 Marrow.flac'");

        booth.plug_in();
        assert_eq!(booth.hot(), [(1, 4_250), (2, 8_250)], "asked about, not taken");
        assert_eq!(booth.app.returned.questions.len(), 1);
        booth.app.answer_returned(true, |_| true);
        assert_eq!(booth.hot(), [(1, 5_000), (2, 8_250)]);
        let now = booth.app.library.drives[0].written[0].row.clone().unwrap();
        assert_eq!(now.file_path, "/Contents/Batu/01 Marrow.flac");
        booth.plug_in();
        assert!(booth.app.returned.questions.is_empty());
    }

    #[test]
    fn what_was_changed_again_since_is_not_undone() {
        let mut booth = Booth::synced("since");
        booth.on_the_deck(|there| {
            there.grid = BeatGrid::constant(120.0, 280, 20_000);
            move_hot(there, 1, 5_000);
        });
        booth.plug_in();
        booth.app.library.get_mut(booth.id).unwrap().cues[1].time_ms = 7_250;
        booth.app.undo_taken(|_| true);
        assert_eq!(booth.here().downbeat_ms, Some(250));
        assert_eq!(booth.hot()[0], (1, 7_250));
    }

    #[test]
    fn the_line_says_what_came_in_and_undoes_it() {
        let mut booth = Booth::synced("line");
        booth.on_the_deck(|there| move_hot(there, 1, 5_000));
        booth.plug_in();
        let mut harness = Harness::builder()
            .with_size(egui::vec2(900.0, 100.0))
            .build_ui_state(|ui, booth: &mut Booth| booth.app.returned_line(ui), booth);
        harness.run();
        harness.get_by_label("Imported changes to 1 track from SANDISK.");
        harness.get_by_label("Undo import").click();
        harness.run();
        assert_eq!(harness.state().hot()[0], (1, 4_250));
        assert!(harness.query_by_label("Undo import").is_none());
    }

    impl Booth {
        fn nothing() -> Self {
            let dir = std::env::temp_dir().join("booth-back-nothing");
            Self { app: Self::opened(Library::new(), &dir), dir, id: 0 }
        }
    }
}
