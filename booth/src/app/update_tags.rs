//! **Update tags**: the collection beside its files, and settling where they
//! differ.
//!
//! Which of the two is out of date is not something Booth can know. A crate
//! retagged in another program wants the files' word taken; a crate tidied up
//! in Booth wants its names written out. So this reads the files, lays both
//! answers beside each other the way every other choice here is laid out, and
//! does nothing until one has been picked and Apply pressed.
//!
//! The quiet half is [`App::take_reread`]: a row coming onto the screen has
//! its file looked at, and what the file has changed since is taken. See
//! `said.rs` for why that is not the same as what the two disagree about.

use super::*;

use crate::said::{Field, Said};

/// How many tracks the sheet lays out at once. Every line is built on every
/// frame, and a folder can hold thousands.
const PAGE: usize = 40;

/// How long what files said may wait to be saved when nothing else changed.
/// Scrolling a collection for the first time learns something about every row,
/// and each save copies the whole collection on the painting thread.
const KEEP_WITHIN: std::time::Duration = std::time::Duration::from_secs(60);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Way {
    #[default]
    Leave,
    /// The collection takes what the file says.
    FromFile,
    /// The file is written with what the collection says.
    IntoFile,
}

/// One track whose file says something else.
pub(super) struct Differs {
    pub id: u32,
    pub said: Said,
    /// What the collection would take: field, what it has, what the file says.
    pub from_file: Vec<(Field, String, String)>,
    /// What would be written: field, what the file says, what the collection has.
    pub into_file: Vec<(Field, String, String)>,
    /// Why writing this one is worth a second look, which keeps it out of the
    /// button that answers every track at once.
    pub doubt: Option<String>,
    pub way: Way,
}

impl Differs {
    fn of(track: &Track, said: Said) -> Option<Self> {
        let from_file: Vec<_> = said
            .against(track)
            .into_iter()
            .map(|(field, file)| (field, field.of(track), file))
            .collect();
        let writable = booth_cli::tag::tag_kind(&track.path).is_some_and(|kind| kind.writable());
        let into_file: Vec<_> = Field::ALL
            .into_iter()
            // Nothing writes a remixer: the formats do not agree on where one goes.
            .filter(|field| writable && *field != Field::Remixer)
            .map(|field| (field, said.get(field).to_string(), field.of(track)))
            .filter(|(_, file, ours)| !ours.is_empty() && file != ours)
            .filter(|(field, _, ours)| {
                *field != Field::Artist || !crate::guess::is_misread_artist(&track.path, ours)
            })
            .collect();
        if from_file.is_empty() && into_file.is_empty() {
            return None;
        }

        // The same two doubts `App::write_tags` stops on.
        let names = into_file.iter().any(|(f, ..)| matches!(f, Field::Artist | Field::Title));
        let file_name = track.path.file_name().unwrap_or_default().to_string_lossy();
        let folder = (!track.from_tags)
            .then(|| crate::guess::folder_named(&track.path, &track.artist))
            .flatten();
        let doubt = match folder {
            _ if !names => None,
            Some(folder) => Some(format!(
                "the collection's artist was read off the folder \u{201c}{folder}\u{201d}"
            )),
            None if !crate::guess::resembles(&file_name, &track.artist, &track.title) => {
                Some("the file's own name says nothing like the collection's names".to_string())
            }
            None => None,
        };
        Some(Self { id: track.id, said, from_file, into_file, doubt, way: Way::Leave })
    }

    fn can(&self, way: Way) -> bool {
        match way {
            Way::Leave => true,
            Way::FromFile => !self.from_file.is_empty(),
            Way::IntoFile => !self.into_file.is_empty(),
        }
    }

    fn lines(&self) -> Vec<(Way, choice::Line)> {
        let shown = |value: &str| match value.is_empty() {
            true => "\u{2014}".to_string(),
            false => value.to_string(),
        };
        // Every field in question on the first line, once, as the collection
        // has it.
        let mut now = choice::Line::now("Leave both", "Change neither.");
        for field in Field::ALL {
            let ours = self
                .from_file
                .iter()
                .find(|(f, ..)| *f == field)
                .map(|(_, ours, _)| ours)
                .or(self.into_file.iter().find(|(f, ..)| *f == field).map(|(_, _, ours)| ours));
            if let Some(ours) = ours {
                now = now.same(field.name(), shown(ours));
            }
        }
        let mut lines = vec![(Way::Leave, now.context("what the collection says"))];
        let laid_out = |mut line: choice::Line, changes: &[(Field, String, String)]| {
            for (field, was, then) in changes {
                line = match was.is_empty() {
                    true => line.added(field.name(), then),
                    false => line.diff(field.name(), was, then),
                };
            }
            line
        };
        if self.can(Way::FromFile) {
            let line = choice::Line::change(
                "Use the file's",
                "The collection takes these. The file is not touched.",
            );
            lines.push((
                Way::FromFile,
                laid_out(line, &self.from_file).context("what the collection would then say"),
            ));
        }
        if self.can(Way::IntoFile) {
            let line = choice::Line::change(
                "Write to the file",
                "Writes these into the file's tags. Its audio and other tags are not touched.",
            );
            // What is written over is said as well: a word the file would lose
            // has nowhere to be lit on a line of what it would gain.
            let over: Vec<String> = self
                .into_file
                .iter()
                .map(|(field, file, _)| format!("{} {}", field.name(), shown(file)))
                .collect();
            let mut line = laid_out(line, &self.into_file)
                .context(format!("what the file would then say, in place of: {}", over.join(", ")));
            if let Some(doubt) = &self.doubt {
                line = line.context_in(doubt, theme::amber());
            }
            lines.push((Way::IntoFile, line));
        }
        for (way, line) in &mut lines {
            *line = line.clone().chosen(*way == self.way);
        }
        lines
    }
}

/// The sheet, from the files being read to an answer being applied.
pub(super) struct TagUpdate {
    /// Which reading this is, so that answers to one that was closed are not
    /// taken for answers to the next.
    pub run: u64,
    pub what: String,
    pub asked: usize,
    pub running: bool,
    pub differs: Vec<Differs>,
    pub unread: Vec<PathBuf>,
    pub page: usize,
}

impl App {
    /// Read these tracks' files and open the sheet on what differs.
    pub(super) fn update_tags(&mut self, ids: &[u32], what: String) {
        let ids = families(ids);
        let tracks: Vec<(u32, PathBuf)> = ids
            .iter()
            .filter_map(|id| self.library.get(*id))
            .map(|track| (track.id, track.path.clone()))
            .collect();
        if tracks.is_empty() {
            self.note("nothing to update", theme::dim());
            return;
        }
        self.tag_update_run += 1;
        let run = self.tag_update_run;
        self.tag_update = Some(TagUpdate {
            run,
            what,
            asked: tracks.len(),
            running: true,
            differs: Vec::new(),
            unread: Vec::new(),
            page: 0,
        });
        self.start(Job::ReadTags { run, tracks });
    }

    /// Every track kept in the folder this one is in, or under it.
    pub(super) fn update_folder_tags(&mut self, id: u32) {
        let Some(folder) =
            self.library.get(id).and_then(|track| track.path.parent()).map(Path::to_path_buf)
        else {
            return;
        };
        let ids: Vec<u32> = self
            .library
            .tracks
            .iter()
            .filter(|track| track.path.starts_with(&folder))
            .map(|track| track.id)
            .collect();
        self.update_tags(&ids, format!("in {}", home_tilde(&folder)));
    }

    /// One file read for the sheet.
    pub(super) fn tags_read(&mut self, run: u64, id: u32, path: PathBuf, said: Option<Said>) {
        let Some(sheet) = self.tag_update.as_mut().filter(|sheet| sheet.run == run) else { return };
        let Some(said) = said else {
            sheet.unread.push(path);
            return;
        };
        let Some(track) = self.library.get(id).filter(|track| track.path == path) else { return };
        sheet.differs.extend(Differs::of(track, said));
    }

    /// The reading of run `run` ended.
    pub(super) fn tags_all_read(&mut self, run: u64) {
        let Some(sheet) = self.tag_update.as_mut().filter(|sheet| sheet.run == run) else { return };
        sheet.running = false;
        // The answers come from several threads in whatever order the disk
        // gave them.
        sheet.differs.sort_by(|a, b| a.said.path.cmp(&b.said.path));
        sheet.unread.sort();
    }

    /// The sheet as a picture of it needs it: a file retagged elsewhere, a
    /// track tidied up here, and one worth a second look.
    #[cfg(feature = "screenshot")]
    pub(super) fn show_tag_update(&mut self) {
        let mut tracks: Vec<Track> = self.library.tracks.iter().take(3).cloned().collect();
        let mut differs = Vec::new();
        for (n, track) in tracks.iter_mut().enumerate() {
            let name = format!("{} - {}.flac", track.artist, track.title);
            track.path = track.path.with_file_name(name);
            track.from_tags = true;
            let mut said = Said {
                path: track.path.clone(),
                artist: track.artist.clone(),
                title: track.title.clone(),
                album: track.album.clone(),
                genre: track.genre.clone(),
                ..Default::default()
            };
            match n {
                0 => {
                    said.title.push_str(" (Remastered)");
                    said.genre = "Dubstep".into();
                }
                1 => said.album = String::new(),
                _ => track.path = track.path.with_file_name("audio_0042.flac"),
            }
            if n == 2 {
                said.path.clone_from(&track.path);
                said.artist = "Unknown".into();
            }
            differs.extend(Differs::of(track, said));
        }
        if let Some(first) = differs.first_mut() {
            first.way = Way::FromFile;
        }
        self.tag_update = Some(TagUpdate {
            run: 0,
            what: "selected".into(),
            asked: 9,
            running: false,
            differs,
            unread: Vec::new(),
            page: 0,
        });
    }

    pub(super) fn update_tags_sheet(&mut self, ctx: &egui::Context) {
        let Some(sheet) = &mut self.tag_update else { return };
        let mut open = true;
        let mut apply = false;
        choice::sheet(ctx, "update-tags", "Update tags")
            .open(&mut open)
            .resizable(true)
            .default_width(760.0)
            .default_height(520.0)
            .max_height(sheet_height(ctx))
            .frame(sheet_frame())
            .show(ctx, |ui| {
                let asked = plural(sheet.asked, "track");
                hint(
                    ui,
                    &match (sheet.running, sheet.differs.len()) {
                        (true, _) => format!("Reading the files of {asked} {}\u{2026}", sheet.what),
                        (false, 0) => format!("Read {asked} {}.", sheet.what),
                        (false, n) => format!(
                            "Read {asked} {}. {n} differ from the collection. Nothing changes \
                             until you press Apply.",
                            sheet.what
                        ),
                    },
                );
                if !sheet.unread.is_empty() {
                    let names: Vec<String> =
                        sheet.unread.iter().take(20).map(|path| home_tilde(path)).collect();
                    ui.label(
                        RichText::new(format!(
                            "{} could not be read",
                            plural(sheet.unread.len(), "file")
                        ))
                        .color(theme::alert())
                        .size(theme::SMALL),
                    )
                    .on_hover_text(names.join("\n"));
                }
                ui.add_space(8.0);
                if sheet.running {
                    return;
                }
                if sheet.differs.is_empty() {
                    if sheet.unread.len() < sheet.asked {
                        ui.label(
                            RichText::new("The collection and the files say the same.")
                                .color(theme::go()),
                        );
                    }
                    return;
                }

                ui.horizontal(|ui| {
                    ui.label(RichText::new("All of them:").color(theme::dim()).size(theme::SMALL));
                    let mut all = None;
                    if ui
                        .button("Use the files'")
                        .on_hover_text("Pick the file's answer for every track that has one.")
                        .clicked()
                    {
                        all = Some(Way::FromFile);
                    }
                    if ui
                        .button("Write to the files")
                        .on_hover_text(
                            "Pick writing the collection's names out, for every track except \
                             those marked as doubtful. Those are picked one at a time.",
                        )
                        .clicked()
                    {
                        all = Some(Way::IntoFile);
                    }
                    if ui.button("Leave").on_hover_text("Pick nothing.").clicked() {
                        all = Some(Way::Leave);
                    }
                    if let Some(way) = all {
                        for row in &mut sheet.differs {
                            let sure = way != Way::IntoFile || row.doubt.is_none();
                            row.way = if row.can(way) && sure { way } else { Way::Leave };
                        }
                    }
                    let pages = sheet.differs.len().div_ceil(PAGE);
                    if pages > 1 {
                        ui.separator();
                        if ui
                            .add_enabled(sheet.page > 0, egui::Button::new("\u{2190}"))
                            .on_hover_text("The tracks before these.")
                            .clicked()
                        {
                            sheet.page -= 1;
                        }
                        ui.label(format!("{} of {pages}", sheet.page + 1));
                        if ui
                            .add_enabled(sheet.page + 1 < pages, egui::Button::new("\u{2192}"))
                            .on_hover_text("The tracks after these.")
                            .clicked()
                        {
                            sheet.page += 1;
                        }
                    }
                });
                ui.add_space(6.0);

                let page = sheet.page;
                egui::ScrollArea::vertical()
                    .id_salt(("update-tags", page))
                    .max_height((ui.available_height() - FOOTER_HEIGHT).max(120.0))
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        for row in sheet.differs.iter_mut().skip(page * PAGE).take(PAGE) {
                            ui.push_id(row.id, |ui| {
                                ui.horizontal_wrapped(|ui| {
                                    path_label(ui, &row.said.path, theme::dim());
                                });
                                let (ways, lines): (Vec<_>, Vec<_>) =
                                    row.lines().into_iter().unzip();
                                if let Some(picked) = choice::lines(ui, &lines) {
                                    row.way = ways[picked];
                                }
                                ui.add_space(8.0);
                            });
                        }
                    });

                ui.separator();
                let count = |way| sheet.differs.iter().filter(|row| row.way == way).count();
                let (take, write) = (count(Way::FromFile), count(Way::IntoFile));
                let mut doing = Vec::new();
                if take > 0 {
                    doing.push(format!("update {} in the collection", plural(take, "track")));
                }
                if write > 0 {
                    doing.push(format!("write {}", plural(write, "file")));
                }
                let label = match doing.is_empty() {
                    true => "Apply".to_string(),
                    false => format!("Apply: {}", doing.join(", ")),
                };
                apply = ui
                    .add_enabled(
                        !doing.is_empty(),
                        egui::Button::new(RichText::new(label).strong()),
                    )
                    .on_hover_text("Do what is picked above, and nothing to the rest.")
                    .on_disabled_hover_text("Pick an answer for a track first.")
                    .clicked();
            });

        if apply {
            self.apply_tag_update();
        } else if !open {
            self.tag_update = None;
        }
    }

    fn apply_tag_update(&mut self) {
        let Some(sheet) = self.tag_update.take() else { return };
        let (mut taken, mut writing, mut moved_on) = (0usize, 0usize, 0usize);
        for row in sheet.differs.into_iter().filter(|row| row.way != Way::Leave) {
            // What was approved is what was on the sheet. A track renamed or
            // forgotten while it was open is not that any more.
            let still = self
                .library
                .get(row.id)
                .filter(|track| track.path == row.said.path)
                .and_then(|track| Differs::of(track, row.said.clone()))
                .is_some_and(|now| {
                    now.from_file == row.from_file && now.into_file == row.into_file
                });
            if !still {
                moved_on += 1;
                continue;
            }
            match row.way {
                Way::Leave => {}
                Way::FromFile => {
                    let news: Vec<(Field, String)> =
                        row.from_file.into_iter().map(|(field, _, file)| (field, file)).collect();
                    self.take_from_file(row.id, row.said, &news);
                    // Picked by somebody looking at both, so it is their
                    // answer and an analysis does not ask it again.
                    if news.iter().any(|(field, _)| *field == Field::Genre) {
                        if let Some(track) = self.library.get_mut(row.id) {
                            track.genre_chosen = true;
                        }
                    }
                    taken += 1;
                }
                Way::IntoFile => {
                    let Some(mut write) =
                        self.names_to_write(row.id, booth_cli::tag::OnExisting::Overwrite)
                    else {
                        continue;
                    };
                    // Only what was shown as changing. A year that agrees is
                    // left out, or "1993-02-22" would be written over as 1993.
                    let ours = |wanted: Field| {
                        row.into_file
                            .iter()
                            .find(|(field, ..)| *field == wanted)
                            .map(|(_, _, ours)| ours.clone())
                    };
                    write.artist = ours(Field::Artist).unwrap_or_default();
                    write.title = ours(Field::Title).unwrap_or_default();
                    write.album = ours(Field::Album).unwrap_or_default();
                    write.date = ours(Field::Year);
                    write.genre = ours(Field::Genre);
                    self.to_retag.retain(|waiting| waiting.id != row.id);
                    self.to_retag.push(write);
                    writing += 1;
                }
            }
        }
        let mut said = Vec::new();
        if taken > 0 {
            said.push(format!("{} updated from the files", plural(taken, "track")));
        }
        if writing > 0 {
            said.push(format!("writing {}", plural(writing, "file")));
        }
        if moved_on > 0 {
            said.push(format!("{} changed meanwhile and left alone", plural(moved_on, "track")));
        }
        self.note(said.join(", "), theme::text());
        if taken > 0 {
            self.pending_rebuild = true;
            self.pending_save = true;
        }
        self.flush_retags();
    }

    /// Put what a file says in its track, and remember that it said it.
    fn take_from_file(&mut self, id: u32, said: Said, news: &[(Field, String)]) {
        let Some(track) = self.library.get_mut(id) else { return };
        for (field, value) in news {
            crate::info!(
                "#{id} {} from its file: {:?} becomes {value:?}",
                field.name(),
                field.of(track)
            );
            field.take(track, value);
        }
        if news.iter().any(|(f, _)| matches!(f, Field::Artist | Field::Title)) && said.names_it() {
            track.from_tags = true;
        }
        // A question about a genre that has just been replaced quotes the old
        // one, and answering "keep it" would put that back.
        if news.iter().any(|(field, _)| *field == Field::Genre) {
            self.genre_questions.retain(|question| question.id != id);
        }
        track.file_said = Some(Box::new(said.kept_for(track)));
    }

    /// A file Booth has just written, as it reads now. Kept and not weighed:
    /// Booth's own writing is not news, and taking it as such would undo a
    /// name typed while the write was on its way.
    pub(super) fn wrote_file(&mut self, id: u32, said: Said) {
        if let Some(track) = self.library.get_mut(id).filter(|track| track.path == said.path) {
            track.file_said = Some(Box::new(said));
            self.learned.get_or_insert_with(std::time::Instant::now);
        }
    }

    /// Fold in what the files of the rows on screen turned out to say.
    pub(super) fn take_reread(&mut self) {
        let mut updated = Vec::new();
        for crate::said::Answer { id, path, said, secs } in self.watcher.answers() {
            // A fact about the file and not a name anybody typed, so nothing
            // below has to be weighed first. An analysis that got there before
            // it measured the audio, which is surer than a header.
            if let (Some(secs), Some(track)) = (secs, self.library.get_mut(id)) {
                if track.path == path && track.duration_secs <= 0.0 {
                    track.duration_secs = secs;
                    self.learned.get_or_insert_with(std::time::Instant::now);
                }
            }
            let Some(said) = said else { continue };
            // Read before, during or after Booth's own write to it, and there
            // is no telling which. It is asked again in a few seconds.
            if self.working.iter().any(|work| work.claims.writes.contains(&said.path)) {
                continue;
            }
            // Not under somebody typing: saving what they have would put the
            // other three names back to what they were when they began.
            if self.editing.as_ref().is_some_and(|edit| edit.id == id && !edit.untouched()) {
                continue;
            }
            let Some(track) = self.library.get(id).filter(|track| track.path == said.path) else {
                continue;
            };
            let news = said.news(track);
            if !news.is_empty() {
                updated.push(track.display_title());
            }
            self.take_from_file(id, said, &news);
            self.learned.get_or_insert_with(std::time::Instant::now);
        }
        if !updated.is_empty() {
            self.note(
                match updated.as_slice() {
                    [one] => format!("{one} updated from its file"),
                    many => format!("{} updated from their files", plural(many.len(), "track")),
                },
                theme::text(),
            );
            self.pending_rebuild = true;
            self.pending_save = true;
        }
        if self.pending_save || self.learned.is_some_and(|since| since.elapsed() > KEEP_WITHIN) {
            self.learned = None;
            self.save();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use booth_cli::tag::{read_metadata, write_tags, Metadata, OnExisting};
    use egui_kittest::kittest::Queryable;
    use egui_kittest::Harness;

    fn tagged(path: &Path, artist: &str, title: &str, genre: &str) {
        let metadata = Metadata {
            artist: Some(artist.into()),
            title: Some(title.into()),
            genre: Some(genre.into()),
            date: Some("1993-02-22".into()),
            ..Default::default()
        };
        write_tags(path, &metadata, OnExisting::Overwrite, None).unwrap();
    }

    /// A window over real FLACs, one in a folder under the other's, each in the
    /// collection as its file has it.
    fn two_folders(name: &str) -> (App, Vec<(u32, PathBuf)>) {
        use booth_cli::audio::encode::{write_file, Codec, EncodeOptions};
        let dir = std::env::temp_dir().join(format!("booth-update-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("crate/deeper")).unwrap();
        std::fs::create_dir_all(dir.join("elsewhere")).unwrap();
        let tone: Vec<f32> = (0..4_410).map(|i| (i as f32 * 0.05).sin() * 0.2).collect();
        let audio = booth_cli::audio::Audio::new(44_100, vec![tone.clone(), tone]).unwrap();
        let mut app = App::assemble(
            Library::new(),
            dir.join("library.json"),
            Config::default(),
            dir.join("config.json"),
            String::new(),
        );
        let mut tracks = Vec::new();
        for (at, artist, title) in [
            ("crate/Batu - Marrow.flac", "Batu", "Marrow"),
            ("crate/deeper/Lurka - Beacon.flac", "Lurka", "Beacon"),
            ("elsewhere/Hodge - Gremlin.flac", "Hodge", "Gremlin"),
        ] {
            let path = dir.join(at);
            write_file(&path, &audio, Codec::Flac, &EncodeOptions::default()).unwrap();
            tagged(&path, artist, title, "Techno");
            let id = app.library.add(&path);
            let mut record = job::read_record(id, &path, false);
            record.id = id;
            *app.library.get_mut(id).unwrap() = record;
            tracks.push((id, path));
        }
        app.rebuild();
        (app, tracks)
    }

    fn until(app: &mut App, done: impl Fn(&App) -> bool) {
        let started = std::time::Instant::now();
        while !done(app) {
            assert!(started.elapsed().as_secs() < 10, "it never happened");
            app.collect();
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    }

    fn read(app: &mut App) {
        until(app, |app| app.tag_update.as_ref().is_some_and(|sheet| !sheet.running));
    }

    fn differing(app: &App) -> Vec<u32> {
        app.tag_update.as_ref().unwrap().differs.iter().map(|row| row.id).collect()
    }

    fn genre(app: &App, id: u32) -> &str {
        &app.library.get(id).unwrap().genre
    }

    #[test]
    fn a_folder_is_everything_in_it_and_under_it_and_nothing_beside_it() {
        let (mut app, tracks) = two_folders("folder");
        for (_, path) in &tracks {
            tagged(path, "Someone", "Else", "Dubstep");
        }
        app.update_folder_tags(tracks[0].0);
        assert_eq!(app.tag_update.as_ref().unwrap().asked, 2);
        read(&mut app);
        assert_eq!(differing(&app), [tracks[0].0, tracks[1].0]);
    }

    #[test]
    fn the_row_menu_takes_the_whole_selection_or_the_folder() {
        for (item, asked) in
            [("Update tags of 3 tracks\u{2026}", 3), ("Update tags in this folder\u{2026}", 2)]
        {
            let (mut app, tracks) = two_folders("menu");
            app.marked = tracks.iter().map(|(id, _)| *id).collect();
            let mut harness = Harness::builder().with_size(egui::vec2(1_000.0, 800.0)).build_state(
                |ctx, app: &mut App| {
                    egui::CentralPanel::default().show(ctx, |ui| app.track_list(ui, false));
                    app.apply_pending(ctx);
                },
                app,
            );
            harness.run();
            harness.get_by_label("Batu \u{2014} Marrow").click_secondary();
            harness.run();
            harness.get_by_label(item).click();
            harness.run_steps(3);
            let sheet = harness.state().tag_update.as_ref().expect("no sheet opened");
            assert_eq!(sheet.asked, asked, "{item}");
        }
    }

    #[test]
    fn files_that_agree_with_the_collection_are_not_listed() {
        let (mut app, tracks) = two_folders("agree");
        app.update_tags(&tracks.iter().map(|(id, _)| *id).collect::<Vec<_>>(), "showing".into());
        read(&mut app);
        assert!(differing(&app).is_empty());
    }

    #[test]
    fn nothing_changes_on_either_side_until_an_answer_is_picked_and_applied() {
        let (mut app, tracks) = two_folders("asks");
        let (id, path) = tracks[0].clone();
        tagged(&path, "Batu", "Marrow", "Dubstep");
        app.update_tags(&[id], "you picked".into());
        read(&mut app);

        let mut harness = Harness::builder().with_size(egui::vec2(1_000.0, 800.0)).build_state(
            |ctx, app: &mut App| {
                app.update_tags_sheet(ctx);
                app.flush_requests();
            },
            app,
        );
        harness.run();
        harness.get_by_label("Use the file's").click();
        harness.run();
        assert_eq!(genre(harness.state(), id), "Techno", "picking an answer applied it");
        harness.get_by_label("Apply: update 1 track in the collection").click();
        harness.run();
        assert_eq!(genre(harness.state(), id), "Dubstep");
        assert!(harness.state().library.get(id).unwrap().genre_chosen);
        assert_eq!(read_metadata(&path).unwrap().genre.as_deref(), Some("Dubstep"));
        assert!(harness.state().tag_update.is_none(), "the sheet stayed open");
    }

    #[test]
    fn writing_to_the_file_writes_what_was_shown_and_leaves_a_date_that_agrees_whole() {
        let (mut app, tracks) = two_folders("writes");
        let (id, path) = tracks[0].clone();
        app.library.get_mut(id).unwrap().genre = "Broken Techno".into();
        app.update_tags(&[id], "you picked".into());
        read(&mut app);
        app.tag_update.as_mut().unwrap().differs[0].way = Way::IntoFile;
        app.apply_tag_update();
        until(&mut app, |app| app.working.is_empty() && app.queued.is_empty());
        let now = read_metadata(&path).unwrap();
        assert_eq!(now.genre.as_deref(), Some("Broken Techno"));
        assert_eq!(now.date.as_deref(), Some("1993-02-22"));
        assert_eq!(now.artist.as_deref(), Some("Batu"));
    }

    #[test]
    fn a_track_renamed_while_the_sheet_was_open_is_left_alone() {
        let (mut app, tracks) = two_folders("moved-on");
        let (id, path) = tracks[0].clone();
        tagged(&path, "Batu", "Marrow", "Dubstep");
        app.update_tags(&[id], "you picked".into());
        read(&mut app);
        app.tag_update.as_mut().unwrap().differs[0].way = Way::FromFile;
        app.library.get_mut(id).unwrap().genre = "Bass".into();
        app.apply_tag_update();
        assert_eq!(genre(&app, id), "Bass");
    }

    #[test]
    fn answers_to_a_sheet_that_was_closed_are_not_shown_on_the_next() {
        let (mut app, tracks) = two_folders("closed");
        for (_, path) in &tracks {
            tagged(path, "Someone", "Else", "Dubstep");
        }
        app.update_tags(&[tracks[0].0], "you picked".into());
        app.tag_update = None;
        app.update_tags(&[tracks[2].0], "you picked".into());
        until(&mut app, |app| app.working.is_empty() && app.queued.is_empty());
        assert_eq!(differing(&app), [tracks[2].0]);
    }

    #[test]
    fn a_doubtful_write_is_left_out_of_the_button_for_all_of_them() {
        let (app, tracks) = two_folders("doubt");
        let mut track = app.library.get(tracks[0].0).unwrap().clone();
        track.artist = "Nobody".into();
        track.title = "Nothing Alike".into();
        let row = Differs::of(&track, Said::read(&tracks[0].1).unwrap()).unwrap();
        assert!(row.doubt.is_some(), "a file called Batu - Marrow would be tagged as neither");
        track.artist = "Batu".into();
        track.title = "Marrow (Edit)".into();
        assert!(Differs::of(&track, row.said).unwrap().doubt.is_none());
    }

    /// Draw the list, as a row coming onto the screen, until the watcher has
    /// answered, with the file left alone long enough to be read.
    fn show_the_list(app: App, path: &Path, done: impl Fn(&App) -> bool) -> App {
        let long_ago = std::time::SystemTime::now() - std::time::Duration::from_secs(60);
        std::fs::File::options().write(true).open(path).unwrap().set_modified(long_ago).unwrap();
        let mut harness = Harness::builder().with_size(egui::vec2(1_000.0, 800.0)).build_state(
            |ctx, app: &mut App| {
                app.take_reread();
                egui::CentralPanel::default().show(ctx, |ui| app.track_list(ui, false));
                app.flush_requests();
            },
            app,
        );
        let started = std::time::Instant::now();
        while !done(harness.state()) {
            assert!(started.elapsed().as_secs() < 10, "the file was never looked at");
            harness.step();
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        harness.run_steps(2);
        std::mem::replace(
            harness.state_mut(),
            App::assemble(
                Library::new(),
                std::env::temp_dir().join("booth-update-spare.json"),
                Config::default(),
                std::env::temp_dir().join("booth-update-spare-config.json"),
                String::new(),
            ),
        )
    }

    #[test]
    fn a_track_retagged_elsewhere_is_up_to_date_once_the_list_shows_it() {
        let (mut app, tracks) = two_folders("shown");
        let (id, path) = tracks[0].clone();
        // Typed in Booth, and the file has gone on saying Batu throughout.
        app.library.get_mut(id).unwrap().artist = "Batu & Lurka".into();
        tagged(&path, "Batu", "Marrow", "Dubstep");
        let app = show_the_list(app, &path, |app| genre(app, id) == "Dubstep");
        assert_eq!(app.library.get(id).unwrap().artist, "Batu & Lurka");
        assert_eq!(read_metadata(&path).unwrap().artist.as_deref(), Some("Batu"));
    }

    #[test]
    fn a_name_typed_after_booth_wrote_an_earlier_one_is_not_put_back() {
        let (mut app, tracks) = two_folders("typed-twice");
        let (id, path) = tracks[0].clone();
        app.library.get_mut(id).unwrap().genre = "Bass".into();
        app.write_genre(id, OnExisting::Overwrite);
        app.flush_retags();
        until(&mut app, |app| app.working.is_empty() && app.queued.is_empty());
        assert_eq!(read_metadata(&path).unwrap().genre.as_deref(), Some("Bass"));
        // And changed again, only in the collection.
        app.library.get_mut(id).unwrap().genre = "Breaks".into();
        let stamp = crate::said::Stamp::of(&path).unwrap();
        let app = show_the_list(app, &path, |app| {
            app.library.get(id).unwrap().file_said.as_ref().unwrap().stamp != stamp
        });
        assert_eq!(genre(&app, id), "Breaks");
    }

    #[test]
    fn a_track_never_analysed_has_its_length_read_once_the_list_shows_it() {
        let (mut app, tracks) = two_folders("length");
        let (id, path) = tracks[0].clone();
        let long = booth_cli::audio::decode::header_secs(&path).unwrap();
        app.library.get_mut(id).unwrap().duration_secs = 0.0;
        app.library.get_mut(tracks[1].0).unwrap().duration_secs = 99.0;
        let app = show_the_list(app, &path, |app| app.library.get(id).unwrap().duration_secs > 0.0);
        assert_eq!(app.library.get(id).unwrap().duration_secs, long);
        assert_eq!(app.library.get(tracks[1].0).unwrap().duration_secs, 99.0, "one known was read");
    }
}
