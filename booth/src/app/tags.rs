//! Every tag in the selected file, in the inspector, and editing them.
//!
//! The four fields at the top of the inspector are the collection's: what a
//! track is called here, written into the file only as the tagging setting
//! says. This is the other way round. It is the file's own tag block, every
//! entry in it as the format spells it (see `booth_cli::tag::every`), and an
//! edit here is an edit to the file — so nothing typed is written until it has
//! been laid out as a diff, every key that would change with what it was and
//! what it would become, and somebody has said yes to that.
//!
//! The record follows the file afterwards, for the fields it keeps: changing
//! a file's `TIT2` here and having the browser go on calling it by its old
//! title would leave two answers to what the track is called.

use super::*;

use booth_cli::tag::every::{self, Change, Entry, Value};

/// What has been typed into one file's tags, and what they were before.
#[derive(Clone, Debug)]
pub(super) struct TagEdit {
    pub id: u32,
    pub path: PathBuf,
    /// The tags as they were read when the edit began. Every change is a
    /// change from these, and the writer refuses one if the file no longer
    /// holds them.
    pub taken: Vec<Entry>,
    /// The tags as they would be: `taken` with what has been typed.
    pub rows: Vec<Entry>,
    /// The new tag being typed in, name and value.
    pub new_key: String,
    pub new_value: String,
    /// What is wrong with the name typed, after Add was pressed.
    pub problem: Option<String>,
    /// The confirm sheet is open.
    pub confirming: bool,
    /// The changes have gone to be written, and the answer is not back.
    pub writing: bool,
}

impl TagEdit {
    fn of(id: u32, path: &Path, entries: Vec<Entry>) -> Self {
        Self {
            id,
            path: path.to_path_buf(),
            rows: entries.clone(),
            taken: entries,
            new_key: String::new(),
            new_value: String::new(),
            problem: None,
            confirming: false,
            writing: false,
        }
    }

    /// What saving would write. A value emptied out is taken out rather than
    /// written as nothing, which no player shows any differently and which
    /// leaves an empty frame in the file for no reason.
    pub fn changes(&self) -> Vec<Change> {
        let after: Vec<Entry> = self
            .rows
            .iter()
            .filter(|row| row.as_text().is_none_or(|text| !text.trim().is_empty()))
            .cloned()
            .collect();
        every::changes(&self.taken, &after)
    }

    fn untouched(&self) -> bool {
        self.rows == self.taken && self.new_key.is_empty() && self.new_value.is_empty()
    }
}

/// How a key is shown: its plain name where it has one, and the format's own
/// spelling, which is what tells `TXXX:MOOD` from `COMM:eng:`.
fn caption(key: &str) -> String {
    match every::label(key) {
        Some(label) if !label.eq_ignore_ascii_case(key) => format!("{label} \u{b7} {key}"),
        _ => key.to_string(),
    }
}

/// A fingerprint cut to its two ends. Both, because the start is the
/// algorithm and length and is much the same from one track to the next.
fn short_fingerprint(text: &str) -> String {
    const HEAD: usize = 10;
    const TAIL: usize = 6;
    let count = text.chars().count();
    if count <= HEAD + TAIL {
        return text.to_string();
    }
    let head: String = text.chars().take(HEAD).collect();
    let tail: String = text.chars().skip(count - TAIL).collect();
    format!("{head}\u{2026}{tail}")
}

/// The order the tags are drawn in: the file's own, with any fingerprint
/// after everything a person might be looking for. Only the drawing is
/// reordered, so `rows` still compares with `taken` as the file has it.
fn shown_order(rows: &[Entry]) -> Vec<usize> {
    let mut order: Vec<usize> = (0..rows.len()).collect();
    order.sort_by_key(|&n| every::is_fingerprint(&rows[n].key));
    order
}

impl App {
    /// The file's tag block, under the inspector's facts about the file.
    pub(super) fn file_tags_section(&mut self, ui: &mut Ui, track: &Track) {
        ui.add_space(14.0);
        pane_label(ui, "Tags in the file");

        let kind = booth_cli::tag::tag_kind(&track.path);
        let writable = kind.is_some_and(|kind| kind.writable());

        // Kept while it is this file's, so a reading that arrives between two
        // keystrokes does not throw away the first one. An edit to another
        // file is let go of without writing it: writing to a file is only
        // ever done from the sheet that shows what will change.
        let mut edit =
            self.file_tags.take().filter(|edit| edit.id == track.id && edit.path == track.path);
        let reading = self.tag_reader.tags(&track.path);
        match (&reading, &edit) {
            (None, None) => {
                ui.label(RichText::new("reading\u{2026}").color(theme::dim()).size(theme::SMALL));
                return;
            }
            (Some(Err(problem)), _) => {
                ui.label(
                    RichText::new(format!("{} could not read them: {problem}", theme::WARN))
                        .color(theme::alert())
                        .size(theme::SMALL),
                );
                return;
            }
            // Retaken while nothing has been typed, so the panel shows what
            // the file says now — another program may have just retagged it.
            (Some(Ok(entries)), Some(held)) if held.untouched() && !held.writing => {
                if held.taken != *entries {
                    edit = Some(TagEdit::of(track.id, &track.path, entries.clone()));
                }
            }
            (Some(Ok(entries)), None) => {
                edit = Some(TagEdit::of(track.id, &track.path, entries.clone()));
            }
            _ => {}
        }
        let Some(mut edit) = edit else { return };

        if !writable {
            hint(
                ui,
                match kind {
                    Some(booth_cli::tag::TagKind::None) => {
                        "This kind of file has nowhere to keep tags."
                    }
                    _ => {
                        "Read, not written: no player opens this kind of file. Convert it to \
                         FLAC to edit its tags."
                    }
                },
            );
        }
        if edit.rows.is_empty() && writable {
            hint(ui, "The file has no tags yet. Add one below.");
        }

        let width = ui.available_width();
        let mut remove = None;
        for n in shown_order(&edit.rows) {
            let row = &mut edit.rows[n];
            let caption_text = caption(&row.key);
            let label =
                ui.label(RichText::new(&caption_text).font(theme::mono(9.5)).color(theme::dim()));
            match &mut row.value {
                // Not a box to type in: one holding the shortened text would
                // write the shortened text, and nobody corrects a
                // fingerprint by hand.
                Value::Text(text) if every::is_fingerprint(&row.key) => {
                    ui.horizontal(|ui| {
                        // Clicked rather than given a button of its own, which
                        // would not fit beside it at the panel's narrowest.
                        let short = RichText::new(short_fingerprint(text)).font(theme::mono(10.0));
                        if ui
                            .add(egui::Label::new(short).sense(egui::Sense::click()))
                            .on_hover_text("Shortened. Click to copy the whole fingerprint.")
                            .clicked()
                        {
                            ui.ctx().copy_text(text.clone());
                        }
                        if writable
                            && ui
                                .small_button("\u{d7}")
                                .on_hover_text(format!("Take {caption_text} out of the file"))
                                .clicked()
                        {
                            remove = Some(n);
                        }
                    });
                }
                Value::Text(text) if writable => {
                    ui.horizontal(|ui| {
                        let long = text.contains('\n') || text.len() > 120;
                        let field = match long {
                            true => egui::TextEdit::multiline(text).desired_rows(3),
                            false => egui::TextEdit::singleline(text),
                        };
                        ui.add(field.desired_width(width - 28.0).font(theme::sans(theme::SMALL)))
                            .labelled_by(label.id);
                        if ui
                            .small_button("\u{d7}")
                            .on_hover_text(format!("Take {caption_text} out of the file"))
                            .clicked()
                        {
                            remove = Some(n);
                        }
                    });
                }
                Value::Text(text) => {
                    ui.label(RichText::new(text.as_str()).size(theme::SMALL));
                }
                Value::Other(what) => {
                    ui.label(RichText::new(what.as_str()).color(theme::dim()).size(theme::SMALL))
                        .on_hover_text("Not text, so shown and not edited here.");
                }
            }
        }
        if let Some(n) = remove {
            edit.rows.remove(n);
        }

        if writable {
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                let key = ui.add(
                    egui::TextEdit::singleline(&mut edit.new_key)
                        .hint_text("name")
                        .desired_width(width * 0.35)
                        .font(theme::mono(10.0)),
                );
                let value = ui.add(
                    egui::TextEdit::singleline(&mut edit.new_value)
                        .hint_text("value")
                        .desired_width(width * 0.65 - 50.0)
                        .font(theme::sans(theme::SMALL)),
                );
                let entered = (key.lost_focus() || value.lost_focus())
                    && ui.input(|i| i.key_pressed(egui::Key::Enter));
                let ready = !edit.new_key.trim().is_empty() && !edit.new_value.trim().is_empty();
                if ui
                    .add_enabled(ready, egui::Button::new("Add"))
                    .on_hover_text(
                        "Add a tag. It is written into the file when you save, after you \
                         have seen what will change.",
                    )
                    .clicked()
                    || (entered && ready)
                {
                    let name = edit.new_key.trim().to_string();
                    match kind.map(|kind| every::check_key(kind, &name)) {
                        Some(Ok(())) => {
                            edit.rows.push(Entry::text(name, edit.new_value.trim()));
                            edit.new_key.clear();
                            edit.new_value.clear();
                            edit.problem = None;
                        }
                        Some(Err(problem)) => edit.problem = Some(problem),
                        None => edit.problem = Some("not a file whose tags can be written".into()),
                    }
                }
            });
            if let Some(problem) = &edit.problem {
                ui.label(RichText::new(problem).color(theme::amber()).size(theme::SMALL));
            }

            let changes = edit.changes();
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                let can = !changes.is_empty() && !edit.writing;
                if ui
                    .add_enabled(can, egui::Button::new("Save to the file\u{2026}"))
                    .on_hover_text("Shows every tag that would change before anything is written.")
                    .on_disabled_hover_text(match edit.writing {
                        true => "Being written.",
                        false => "Nothing has been changed yet.",
                    })
                    .clicked()
                {
                    edit.confirming = true;
                }
                if ui
                    .add_enabled(!edit.untouched() && !edit.writing, egui::Button::new("Revert"))
                    .on_hover_text("Put every tag back to what the file says.")
                    .on_disabled_hover_text("Nothing has been changed yet.")
                    .clicked()
                {
                    edit = TagEdit::of(track.id, &track.path, edit.taken.clone());
                }
                if edit.writing {
                    ui.label(
                        RichText::new("writing\u{2026}").color(theme::dim()).size(theme::SMALL),
                    );
                } else if !changes.is_empty() {
                    ui.label(
                        RichText::new(format!("{} unsaved", plural(changes.len(), "tag")))
                            .color(theme::amber())
                            .size(theme::SMALL),
                    );
                }
            });
        }
        self.file_tags = Some(edit);
    }

    /// What saving would write, laid out as a diff, and nothing written until
    /// the answer that writes it is pressed.
    pub(super) fn file_tags_sheet(&mut self, ctx: &egui::Context) {
        let Some(edit) = self.file_tags.as_ref().filter(|edit| edit.confirming) else { return };
        let changes = edit.changes();
        let name = edit.path.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let shown = |key: &str, values: &[String]| match every::is_fingerprint(key) {
            true => values.iter().map(|v| short_fingerprint(v)).collect::<Vec<_>>().join(" / "),
            false => values.join(" / "),
        };

        let mut keep =
            choice::Line::now("Leave the file as it is", "Write nothing.").path("file", &edit.path);
        let mut write = choice::Line::change(
            "Write these into the file",
            "Rewrites the file's tag block. The audio is not touched, and no other tag changes.",
        )
        .primary();
        for change in &changes {
            let key = caption(&change.key);
            keep = match change.was.is_empty() {
                true => keep.same(&key, "\u{2014}"),
                false => keep.same(&key, shown(&change.key, &change.was)),
            };
            write = match (change.was.is_empty(), change.now.is_empty()) {
                (true, _) => write.added(&key, shown(&change.key, &change.now)),
                (_, true) => write.added(&key, "taken out"),
                _ => write.diff(
                    &key,
                    &shown(&change.key, &change.was),
                    &shown(&change.key, &change.now),
                ),
            };
        }
        let lines = [keep, write];

        let mut open = true;
        let mut answer = None;
        choice::sheet(
            ctx,
            "file-tags",
            format!("Change {} in {name}", plural(changes.len(), "tag")),
        )
        .open(&mut open)
        .resizable(false)
        .default_width(600.0)
        .max_height(sheet_height(ctx))
        .frame(sheet_frame())
        .show(ctx, |ui| {
            hint(
                ui,
                "Other programs, and the players, read these from the file. Anything not \
                     listed here is left exactly as it is.",
            );
            ui.add_space(8.0);
            egui::ScrollArea::vertical().max_height(sheet_height(ctx) - 120.0).show(ui, |ui| {
                answer = choice::lines(ui, &lines);
            });
        });

        let Some(edit) = self.file_tags.as_mut() else { return };
        if !open || answer == Some(0) {
            edit.confirming = false;
            return;
        }
        if answer == Some(1) {
            edit.confirming = false;
            edit.writing = true;
            crate::info!(
                "writing {} into {}",
                changes.iter().map(|c| c.key.as_str()).collect::<Vec<_>>().join(", "),
                edit.path.display()
            );
            let job = Job::WriteTags { id: edit.id, path: edit.path.clone(), changes };
            self.start(job);
        }
    }

    /// A write from [`Self::file_tags_sheet`] came back.
    pub(super) fn file_tags_written(
        &mut self,
        id: u32,
        path: &Path,
        result: Result<Vec<(booth_cli::tag::Field, Option<String>)>, String>,
    ) {
        self.tag_reader.forget(path);
        self.probe.forget(path);
        let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let fields = match result {
            Ok(fields) => fields,
            Err(problem) => {
                crate::error!("writing the tags of {}: {problem}", path.display());
                self.note(format!("{name}: {problem}"), theme::alert());
                // What was typed is kept, so it can be looked at and tried
                // again once whatever stopped it is seen to.
                if let Some(edit) = self.file_tags.as_mut().filter(|edit| edit.path == path) {
                    edit.writing = false;
                }
                return;
            }
        };
        // Taken again from the file on the next frame.
        if self.file_tags.as_ref().is_some_and(|edit| edit.path == path) {
            self.file_tags = None;
        }
        self.note(format!("wrote the tags of {name}"), theme::go());

        let Some(track) = self.library.get_mut(id).filter(|track| track.path == path) else {
            return;
        };
        use booth_cli::tag::Field;
        for (field, value) in &fields {
            let value = value.clone().unwrap_or_default();
            match field {
                Field::Title => track.title = value,
                Field::Artist => track.artist = value,
                Field::Album => track.album = value,
                // A year where the file has a date: "1993-02-22" is 1993.
                Field::Date => track.year = value.get(..4).and_then(|year| year.parse().ok()),
                Field::Genre => track.genre = value,
                _ => {}
            }
        }
        if !fields.is_empty() {
            self.save();
            self.rebuild();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui_kittest::kittest::Queryable;
    use egui_kittest::Harness;

    /// A window inspecting a real FLAC with a label in its tags, which is a
    /// tag Booth keeps no field for.
    fn inspecting_a_labelled_flac(name: &str) -> (App, PathBuf) {
        use booth_cli::audio::encode::{write_file, Codec, EncodeOptions};
        let dir = std::env::temp_dir().join(format!("booth-tags-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("Creep.flac");
        let tone: Vec<f32> = (0..22_050).map(|i| (i as f32 * 0.05).sin() * 0.2).collect();
        let audio = booth_cli::audio::Audio::new(44_100, vec![tone.clone(), tone]).unwrap();
        write_file(&path, &audio, Codec::Flac, &EncodeOptions::default()).unwrap();
        let given = |key: &str, value: &str| Change {
            key: key.into(),
            was: vec![],
            now: vec![value.into()],
        };
        every::write(&path, &[given("TITLE", "Creep"), given("LABEL", "Parlophone")]).unwrap();

        let mut app = App::assemble(
            Library::new(),
            dir.join("library.json"),
            Config::default(),
            dir.join("config.json"),
            String::new(),
        );
        let id = app.library.add(&path);
        app.library.get_mut(id).unwrap().title = "Creep".into();
        app.rebuild();
        app.selected = Some(id);
        (app, path)
    }

    fn in_file(path: &Path, key: &str) -> Vec<String> {
        every::read(path)
            .unwrap()
            .into_iter()
            .filter(|e| e.key == key)
            .filter_map(|e| e.as_text().map(str::to_string))
            .collect()
    }

    fn label_in(path: &Path) -> Vec<String> {
        in_file(path, "LABEL")
    }

    #[test]
    fn the_inspector_shows_a_tag_booth_keeps_no_field_for() {
        let (app, _) = inspecting_a_labelled_flac("shows");
        let mut harness = Harness::builder()
            .with_size(egui::vec2(420.0, 1_400.0))
            .build_ui_state(|ui, app: &mut App| app.inspector(ui), app);
        harness.run();
        // A key that is its own plain name is shown once, and names its box.
        let field = harness.get_by_label("LABEL");
        assert_eq!(field.value().as_deref(), Some("Parlophone"));
    }

    #[test]
    fn a_fingerprint_is_shown_shortened_after_every_other_tag_and_kept_whole() {
        let (app, path) = inspecting_a_labelled_flac("fingerprint");
        let whole = format!("AQADtEmUaEkSRZEG{}Zz8yXw4k", "Qm3".repeat(900));
        let given =
            Change { key: "ACOUSTID_FINGERPRINT".into(), was: vec![], now: vec![whole.clone()] };
        every::write(&path, &[given]).unwrap();

        let mut harness = window(app);
        harness.run();
        let short = harness.get_by_label("AQADtEmUaE\u{2026}8yXw4k").rect();
        // The file lists its keys alphabetically, which puts this one first.
        for other in ["LABEL", "TITLE"] {
            let above = harness
                .get_all_by_label(other)
                .map(|node| node.rect().bottom())
                .fold(f32::MIN, f32::max);
            assert!(above <= short.top(), "{other} is drawn below the fingerprint");
        }
        let edit = harness.state().file_tags.as_ref().unwrap();
        assert!(edit.changes().is_empty(), "showing it shortened counted as an edit");
        assert_eq!(in_file(&path, "ACOUSTID_FINGERPRINT"), [whole]);
    }

    /// The inspector and the sheet it opens, drawn together as the window
    /// draws them.
    fn window(app: App) -> Harness<'static, App> {
        Harness::builder().with_size(egui::vec2(1_000.0, 1_400.0)).build_state(
            |ctx, app: &mut App| {
                egui::SidePanel::right("inspector")
                    .exact_width(400.0)
                    .show(ctx, |ui| app.inspector(ui));
                app.file_tags_sheet(ctx);
            },
            app,
        )
    }

    #[test]
    fn an_edited_tag_is_written_only_once_the_sheet_says_yes() {
        let (app, path) = inspecting_a_labelled_flac("writes");
        let mut harness = window(app);
        harness.run();

        // Typed into the box, the way a person would.
        harness.get_by_label("LABEL").click();
        harness.run();
        harness.get_by_label("LABEL").type_text(" Records");
        harness.run();
        harness.get_by_label("Save to the file\u{2026}").click();
        harness.run();
        assert_eq!(label_in(&path), ["Parlophone"], "saving wrote before the sheet was answered");

        let edit = harness.state().file_tags.as_ref().expect("the edit was dropped");
        assert!(edit.confirming, "Save did not open the sheet");
        assert_eq!(
            edit.changes(),
            [Change {
                key: "LABEL".into(),
                was: vec!["Parlophone".into()],
                now: vec!["Parlophone Records".into()],
            }]
        );

        harness.get_by_label("Write these into the file").click();
        harness.run();
        let started = std::time::Instant::now();
        while label_in(&path) != ["Parlophone Records"] && started.elapsed().as_secs() < 10 {
            harness.state_mut().collect();
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert_eq!(label_in(&path), ["Parlophone Records"]);
        assert_eq!(in_file(&path, "TITLE"), ["Creep"], "a tag nobody touched was changed");
    }

    #[test]
    fn leaving_the_file_as_it_is_writes_nothing_and_keeps_what_was_typed() {
        let (mut app, path) = inspecting_a_labelled_flac("leave");
        let id = app.selected.unwrap();
        let mut edit = TagEdit::of(id, &path, every::read(&path).unwrap());
        edit.rows.retain(|row| row.key != "LABEL");
        edit.confirming = true;
        app.file_tags = Some(edit);

        let mut harness = window(app);
        harness.run();
        harness.get_by_label("Leave the file as it is").click();
        harness.run();
        assert_eq!(label_in(&path), ["Parlophone"]);
        let edit = harness.state().file_tags.as_ref().unwrap();
        assert!(!edit.confirming);
        assert_eq!(edit.changes().len(), 1, "what was typed was thrown away");
    }

    #[test]
    fn the_record_follows_a_title_changed_in_the_file() {
        let (mut app, path) = inspecting_a_labelled_flac("follows");
        let id = app.selected.unwrap();
        app.file_tags_written(
            id,
            &path,
            Ok(vec![(booth_cli::tag::Field::Title, Some("Creep (Acoustic)".into()))]),
        );
        assert_eq!(app.library.get(id).unwrap().title, "Creep (Acoustic)");
    }
}
