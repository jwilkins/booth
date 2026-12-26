//! Going back to an earlier grid, set of cues or set of phrases.
//!
//! The versions themselves are kept by [`crate::versions`]. This is the sheet
//! that lists them: how the track is now on the first line, and under it each
//! state it has been in, with what putting it back would change picked out.

use eframe::egui::{self, RichText, Ui};

use super::{choice, hint, how_long_ago, sheet_frame, sheet_height, time_text, App};
use crate::library::{CueMark, Phrase, Track};
use crate::theme;
use crate::versions::{self, Parts, Version};

/// The sheet, open on one track.
pub(super) struct VersionsSheet {
    id: u32,
    parts: Parts,
    /// What was on disk, or why it would not read, and the save it was read
    /// after: another save may have added to it.
    read: Option<(u64, Result<Vec<Version>, String>)>,
}

/// A moment to the thousandth, which is what a grid is moved by.
fn exact(ms: u32) -> String {
    format!("{}:{:02}.{:03}", ms / 60_000, ms / 1_000 % 60, ms % 1_000)
}

fn grid_words(version: &Version) -> String {
    if !version.has_grid {
        return "none".into();
    }
    let first = exact(version.first_beat_ms);
    match version.beat_ms.is_empty() {
        true => format!("{:.2} BPM, beat 1 at {first}", version.bpm),
        false => format!("{:.2} BPM, tempo varies, beat 1 at {first}", version.bpm),
    }
}

fn cue_words(cues: &[&CueMark]) -> String {
    if cues.is_empty() {
        return "none".into();
    }
    let said: Vec<String> = cues
        .iter()
        .map(|cue| {
            // A memory cue's bullet would be a bullet between bullets.
            let mut said = match cue.letter {
                0 => time_text(cue.time_ms),
                _ => format!("{} {}", cue.name(), time_text(cue.time_ms)),
            };
            if let Some(end) = cue.loop_end_ms {
                said.push_str(&format!("\u{2013}{} loop", time_text(end)));
            }
            if !cue.label.trim().is_empty() {
                said.push_str(&format!(" {}", cue.label.trim()));
            }
            said
        })
        .collect();
    said.join("  \u{b7}  ")
}

fn phrase_words(phrases: &[Phrase]) -> String {
    if phrases.is_empty() {
        return "none".into();
    }
    let said: Vec<String> =
        phrases.iter().map(|p| format!("{} {}", time_text(p.start_ms), p.kind)).collect();
    said.join("  \u{b7}  ")
}

/// The wanted parts of a version, each by the name its tick has.
pub(super) fn words(version: &Version, parts: Parts) -> Vec<(&'static str, String)> {
    [
        (parts.grid, "grid", grid_words(version)),
        (parts.hot, "hot cues", cue_words(&version.hot_cues())),
        (parts.memory, "memory cues", cue_words(&version.memory_cues())),
        (parts.phrases, "phrases", phrase_words(&version.phrases)),
    ]
    .into_iter()
    .filter(|(wanted, ..)| *wanted)
    .map(|(_, name, said)| (name, said))
    .collect()
}

/// The sheet's lines: now, then each version there is to go back to.
fn lines(current: &Version, offered: &[&Version], parts: Parts) -> Vec<choice::Line> {
    let now = words(current, parts);
    let mut lines = vec![now
        .iter()
        .fold(
            choice::Line::now("Keep as it is", "Closes this and changes nothing."),
            |line, (name, said)| line.same(name, said.as_str()),
        )
        .context("now")
        .stacked()];
    lines.extend(offered.iter().map(|version| {
        let then = words(version, parts);
        let alike = then == now;
        let line = then.iter().zip(&now).fold(
            choice::Line::change(
                "Restore",
                "Puts back what is ticked above, as it was then. What is there now joins this \
                 list, so you can come back to it.",
            ),
            |line, ((name, then), (_, now))| line.diff(name, now, then),
        );
        let line = match version.at {
            Some(at) => line.context(how_long_ago(Some(at))),
            None => line.context("before Booth kept a history"),
        }
        .stacked();
        match alike {
            true => {
                line.context("Only cue colours, phrase ends or thousandths of a second differ.")
            }
            false => line,
        }
    }));
    lines
}

impl App {
    pub(super) fn open_versions(&mut self, id: u32) {
        // A stem's grid, cues and phrases are its track's.
        let id = crate::library::family(id);
        if self.library.get(id).is_some() {
            self.versions = Some(VersionsSheet { id, parts: Parts::ALL, read: None });
        }
    }

    /// Put parts of an earlier version back on a track.
    pub(super) fn restore_version(&mut self, id: u32, version: &Version, parts: Parts) {
        let Some(track) = self.library.get_mut(id) else { return };
        version.put_back(track, parts);
        let title = track.display_title();
        let what: Vec<&str> = [
            (parts.grid, "grid"),
            (parts.hot, "hot cues"),
            (parts.memory, "memory cues"),
            (parts.phrases, "phrases"),
        ]
        .into_iter()
        .filter_map(|(wanted, name)| wanted.then_some(name))
        .collect();
        let what = what.join(", ");
        crate::info!("#{id} {what} restored from {:?}", version.at);
        self.note(format!("Restored earlier {what} on {title}."), theme::go());
        // What **Put hot cues back** would put back is not what went last.
        if (parts.hot || parts.memory)
            && self.replaced_cues.as_ref().is_some_and(|(of, ..)| *of == id)
        {
            self.replaced_cues = None;
        }
        // So the tempo box stops showing the tempo that was replaced.
        if self.bpm_entry.0 == Some(id) {
            self.bpm_entry = (None, String::new());
        }
        self.prep_changed(id);
        self.save();
        self.rebuild();
    }

    pub(super) fn versions_sheet(&mut self, ctx: &egui::Context) {
        let Some(mut sheet) = self.versions.take() else { return };
        let Some(track) = self.library.get(sheet.id) else { return };
        let saves = self.saver.written();
        if sheet.read.as_ref().is_none_or(|(after, _)| *after != saves) {
            let folder = versions::folder(self.saver.path());
            let read = versions::read(&folder, track).map_err(|e| format!("{e:#}"));
            sheet.read = Some((saves, read));
        }

        let mut open = true;
        let mut answer = None;
        choice::sheet(ctx, "versions", "Earlier grids, cues and phrases")
            .open(&mut open)
            .resizable(true)
            .default_width(760.0)
            .default_height(480.0)
            .max_height(sheet_height(ctx))
            .frame(sheet_frame())
            .show(ctx, |ui| answer = body(ui, track, &mut sheet));
        let keep = matches!(answer, Some(Answer::Keep));
        if let Some(Answer::Restore(version)) = answer {
            self.restore_version(sheet.id, &version, sheet.parts);
        }
        if open && !keep {
            self.versions = Some(sheet);
        }
    }
}

enum Answer {
    Keep,
    Restore(Box<Version>),
}

fn body(ui: &mut Ui, track: &Track, sheet: &mut VersionsSheet) -> Option<Answer> {
    ui.label(RichText::new(track.display_title()).strong().color(theme::text()));
    hint(
        ui,
        "Booth keeps a version each time this track's grid, cues or phrases change. Restoring one is a \
         change too, so nothing here is lost by trying it.",
    );
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        ui.label(RichText::new("Restore:").color(theme::dim()).size(theme::SMALL));
        ui.checkbox(&mut sheet.parts.grid, "Grid")
            .on_hover_text("The tempo and where the beats fall.");
        ui.checkbox(&mut sheet.parts.hot, "Hot cues")
            .on_hover_text("The cues on the A to H buttons, loops included.");
        ui.checkbox(&mut sheet.parts.memory, "Memory cues")
            .on_hover_text("The unlettered cues, the start marker among them.");
        ui.checkbox(&mut sheet.parts.phrases, "Phrases")
            .on_hover_text("The sections on the phrase strip.");
    });
    ui.add_space(6.0);

    let versions = match &sheet.read {
        Some((_, Ok(versions))) => versions,
        Some((_, Err(why))) => {
            ui.label(RichText::new(why).color(theme::alert()));
            return None;
        }
        None => return None,
    };
    if !sheet.parts.any() {
        hint(ui, "Tick what to restore.");
        return None;
    }
    let current = Version::of(track, None);
    let offered = versions::offered(versions, &current, sheet.parts);
    let mut pressed = None;
    egui::ScrollArea::vertical().auto_shrink([false, true]).show(ui, |ui| {
        pressed = choice::lines(ui, &lines(&current, &offered, sheet.parts));
        if offered.is_empty() {
            ui.add_space(6.0);
            hint(ui, "Nothing earlier to go back to. The next change will add to this list.");
        }
    });
    match pressed? {
        0 => Some(Answer::Keep),
        n => offered.get(n - 1).map(|version| Answer::Restore(Box::new((*version).clone()))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;
    use crate::library::Library;
    use egui_kittest::kittest::Queryable;
    use egui_kittest::Harness;
    use std::path::Path;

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

    /// A window over a scratch collection of one track, as opened with it.
    fn opened(name: &str) -> (App, u32) {
        let dir =
            std::env::temp_dir().join(format!("booth-versions-ui-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mut library = Library::new();
        let id = library.add(Path::new("/music/marrow.flac"));
        let track = library.get_mut(id).unwrap();
        track.title = "Marrow".into();
        track.analyzed = true;
        track.has_grid = true;
        track.bpm = 128.0;
        track.duration_secs = 300.0;
        track.beats = 640;
        track.downbeat_ms = Some(400);
        track.cues = vec![cue(0, 400, "Start"), cue(1, 30_400, "Drop"), cue(2, 60_400, "Break")];
        let mut config = Config::default();
        config.write_tags = crate::config::WriteTags::Never;
        let app = App::assemble(
            library,
            dir.join("library.json"),
            config,
            dir.join("config.json"),
            String::new(),
        );
        (app, id)
    }

    fn sheet_over(app: App) -> Harness<'static, App> {
        Harness::builder()
            .with_size(egui::vec2(1_000.0, 800.0))
            .build_state(|ctx, app: &mut App| app.versions_sheet(ctx), app)
    }

    fn letters(app: &App, id: u32) -> Vec<u8> {
        app.library.get(id).unwrap().cues.iter().map(|cue| cue.letter).collect()
    }

    #[test]
    fn a_cue_taken_off_by_mistake_comes_back_and_the_mistake_can_be_gone_back_to() {
        let (mut app, id) = opened("round");
        app.library.get_mut(id).unwrap().cues.remove(1);
        app.save_now();
        app.open_versions(id);

        let mut harness = sheet_over(app);
        harness.run();
        harness.get_by_label("Restore").click();
        harness.run();
        assert_eq!(letters(harness.state(), id), [0, 1, 2]);
        assert!(harness.state().save_wanted, "a restore is kept like any other change");

        harness.state_mut().save_now();
        harness.run();
        harness.get_by_label("Restore").click();
        harness.run();
        assert_eq!(letters(harness.state(), id), [0, 2], "it was a version of its own");
    }

    #[test]
    fn what_is_not_ticked_stays_as_it_is() {
        let (mut app, id) = opened("ticks");
        app.fix_grid(id, super::super::GridFix::Double, None);
        app.library.get_mut(id).unwrap().cues.retain(|cue| cue.letter == 0);
        app.save_now();
        app.open_versions(id);

        let mut harness = sheet_over(app);
        harness.run();
        harness.get_by_label("Grid").click();
        harness.run();
        harness.get_by_label("Restore").click();
        harness.run();
        assert_eq!(letters(harness.state(), id), [0, 1, 2]);
        assert_eq!(harness.state().library.get(id).unwrap().bpm, 256.0);
    }

    #[test]
    fn an_analysis_that_replaces_everything_can_be_taken_back_after_a_restart() {
        let (mut app, id) = opened("analysis");
        let before = app.library.get(id).unwrap().clone();
        let analysed = crate::job::Analyzed {
            id,
            bpm: 64.0,
            has_grid: true,
            beats: 320,
            cues: vec![cue(0, 900, "Start")],
            duration_secs: 300.0,
            ..Default::default()
        };
        let track = app.library.get_mut(id).unwrap();
        track.starting_over = true;
        super::super::take_analysis(track, &analysed);
        app.save_now();

        let path = app.library_path().to_path_buf();
        let config = path.with_file_name("config.json");
        drop(app);
        let library = Library::load(&path).unwrap();
        let mut app = App::assemble(library, path, Config::default(), config, String::new());
        app.open_versions(id);
        let mut harness = sheet_over(app);
        harness.run();
        harness.get_by_label("Restore").click();
        harness.run();
        let track = harness.state().library.get(id).unwrap();
        assert_eq!((track.bpm, track.downbeat_ms, &track.cues), (128.0, Some(400), &before.cues));
    }

    #[test]
    fn a_track_that_never_changed_says_there_is_nothing_to_go_back_to() {
        let (mut app, id) = opened("nothing");
        app.open_versions(id);
        let mut harness = sheet_over(app);
        harness.run();
        assert!(harness.query_by_label("Restore").is_none());
        harness.get_by_label("Keep as it is").click();
        harness.run();
        assert!(harness.state().versions.is_none());
    }

    #[test]
    fn a_restored_line_lights_only_what_it_would_change() {
        let (app, id) = opened("lit");
        let track = app.library.get(id).unwrap();
        let then = Version::of(track, Some(1));
        let mut now = then.clone();
        now.cues[1].time_ms = 31_400;
        let lines = lines(&now, &[&then], Parts::ALL);
        assert_eq!(lines[1].lit(), ["30"]);
    }

    #[test]
    fn the_track_panel_opens_the_sheet() {
        let (mut app, id) = opened("panel");
        app.selected = Some(id);
        app.waveform = Some((id, vec![0; 300]));
        let mut harness = Harness::builder()
            .with_size(egui::vec2(900.0, 1_600.0))
            .build_ui_state(|ui, app: &mut App| app.prep(ui), app);
        harness.run();
        harness.get_by_label(crate::rows::RESTORE).click();
        harness.run();
        assert!(harness
            .state()
            .pending
            .iter()
            .any(|want| matches!(want, super::super::Pending::OpenVersions(of) if *of == id)));
    }
}
