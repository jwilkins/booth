//! Find missing files: one folder, searched for the files of tracks the
//! collection has lost track of.
//!
//! Missing tracks already searches the usual places — Music, Downloads, the
//! library folder, every drive. This is for when the person knows where the
//! files went: the drive the old library was copied to, the folder a rename
//! moved everything into. It looks there and nowhere else, so it is quick, and
//! a folder of unrelated music elsewhere on the computer cannot be mistaken
//! for the answer.
//!
//! Before anything is searched it asks one question, laid out like the other
//! choices in Booth: what the collection is now on the top line, with the
//! answer that leaves it so, then each option on a line of its own with what it
//! would change marked like an added line in a diff. Neither option is picked
//! in advance: one relinks records the collection already has, the other adds
//! records it never had, and that is the person's call each time.
//!
//! The search runs in the background. Only a find with the same name and size
//! as the file that was read is relinked, which [`crate::missing::match_up`]
//! takes as the same file. A find on the name alone goes to Missing tracks,
//! where each is looked at before it is used.

use super::*;

/// What the find dialog has been told so far.
#[derive(Clone, Debug, Default)]
pub(super) struct FindSheet {
    /// The folder to look in, once one has been chosen.
    pub folder: Option<PathBuf>,
    /// How many tracks have no file, counted when the dialog opened.
    pub missing: usize,
}

impl App {
    /// The dock's button: opens the dialog, counting what is missing now.
    pub(super) fn find_missing_button(&mut self, ui: &mut Ui) {
        if ui
            .add(
                egui::Button::new(
                    RichText::new(theme::label_text("Find missing files"))
                        .size(theme::LABEL)
                        .color(theme::dim())
                        .strong(),
                )
                .fill(theme::booth()),
            )
            .on_hover_text(
                "Look in one folder, and the folders inside it, for the files of tracks whose \
                 file is not where the collection says.",
            )
            .clicked()
        {
            self.open_find();
        }
    }

    /// Open the dialog. Asks the disk about every track, as Missing tracks
    /// does, so it happens on the click and not every frame.
    pub(super) fn open_find(&mut self) {
        let here = crate::missing::Here::now();
        let queue = crate::missing::queue(&self.library, &here, |path| path.exists());
        let folder = self.finding.take().and_then(|sheet| sheet.folder);
        self.finding = Some(FindSheet { folder, missing: queue.len() });
    }

    /// The question: where to look, and whether to add what else is there.
    pub(super) fn find_sheet(&mut self, ctx: &egui::Context) {
        let Some(sheet) = self.finding.clone() else { return };
        let mut open = true;
        let mut answer = None;
        let mut choose = false;
        let tracks = self.library.tracks.iter().filter(|t| t.parent.is_none()).count();
        let ready = sheet.folder.is_some();
        let up_to = match sheet.missing {
            0 => "none: every track has its file".to_string(),
            n => format!("up to {}", plural(n, "track")),
        };
        let first = "Choose a folder to look in first.";
        let lines = [
            Choice::now("Leave it", "Close this and look nowhere.")
                .same("tracks", plural(tracks, "track"))
                .same("with no file", sheet.missing.to_string())
                .context("Nothing is looked at, and nothing changes."),
            Choice::change(
                "Only missing files",
                match ready {
                    true => "Look in the folder, in the background, for missing tracks' files.",
                    false => first,
                },
            )
            .added("relink", up_to.clone())
            .same("add", "nothing new")
            .context(
                "Only a file with the same name and size as the one that was read is used. A \
                 file with the right name and another size waits in Missing tracks for you.",
            )
            .enabled(ready),
            Choice::change(
                "Missing files and any other music",
                match ready {
                    true => "Look in the folder, in the background, and add what else is there.",
                    false => first,
                },
            )
            .added("relink", up_to)
            .added("add", "every other audio file there that the collection does not have")
            .context("A copy of a track the collection already has is not added a second time.")
            .enabled(ready),
        ];

        // Movable: a starting place and no anchor, keyed by an id of its own
        // so that dragging it is remembered whatever the title says.
        egui::Window::new("Find missing files")
            .id(egui::Id::new(("sheet", "find-missing")))
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .movable(true)
            .constrain(true)
            .default_width(560.0)
            .pivot(egui::Align2::CENTER_CENTER)
            .default_pos(ctx.content_rect().center())
            .frame(sheet_frame())
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Look in").color(theme::dim()));
                    match &sheet.folder {
                        Some(folder) => ui.label(
                            RichText::new(folder.display().to_string()).font(theme::mono(10.5)),
                        ),
                        None => ui.label(RichText::new("no folder chosen").color(theme::amber())),
                    };
                    if ui
                        .button("Choose\u{2026}")
                        .on_hover_text("Pick the folder to look in.")
                        .clicked()
                    {
                        choose = true;
                    }
                });
                hint(ui, "That folder and every folder inside it, and nowhere else.");
                ui.add_space(8.0);
                answer = choice_lines(ui, &lines);
            });

        if !open || answer == Some(0) {
            self.finding = None;
            return;
        }
        if choose {
            self.want_pick = Some(Picking::FindIn);
        }
        if let (Some(n), Some(folder)) = (answer, sheet.folder.clone()) {
            self.finding = None;
            self.start_find(folder, n == 2);
            return;
        }
        self.finding = Some(sheet);
    }

    /// Queue the search of `folder`, relinking only, or adding what else is
    /// there too when `others` is set.
    pub(super) fn start_find(&mut self, folder: PathBuf, others: bool) {
        let here = crate::missing::Here::now();
        let queue = crate::missing::queue(&self.library, &here, |path| path.exists());
        if queue.is_empty() && !others {
            self.note("every track has its file, so there is nothing to find", theme::go());
            return;
        }
        let known = match others {
            true => crate::missing::known(&self.library),
            false => Vec::new(),
        };
        crate::info!(
            "finding {} in {}{}",
            plural(queue.len(), "missing track"),
            folder.display(),
            if others { ", and adding other music" } else { "" }
        );
        self.note(format!("looking in {} for missing files", folder.display()), theme::dim());
        self.start(Job::FindMissingIn { queue, folder, known, others });
    }

    /// What a search of one folder came back with: the sure finds relinked,
    /// the leads put in front of the person in Missing tracks, and the other
    /// music, where that was asked for, read in as an import.
    pub(super) fn found_in(
        &mut self,
        folder: &Path,
        finds: Vec<(String, crate::missing::Candidate)>,
        others: Vec<PathBuf>,
        looked_at: usize,
    ) {
        let (sure, leads): (Vec<_>, Vec<_>) = finds.into_iter().partition(|(_, c)| c.sure);
        let relink: Vec<(String, PathBuf)> =
            sure.iter().map(|(was, c)| (was.clone(), c.path.clone())).collect();
        if !relink.is_empty() {
            self.settle_missing(&relink);
        }
        if !leads.is_empty() {
            if self.missing.is_none() {
                self.open_missing();
            }
            if let Some(sheet) = &mut self.missing {
                for (was, candidate) in leads.iter().cloned() {
                    sheet.found.insert(was, candidate);
                }
            }
        }
        let mut said = vec![format!("{} relinked", relink.len())];
        if !leads.is_empty() {
            said.push(format!("{} to look at in Missing tracks", leads.len()));
        }
        if !others.is_empty() {
            said.push(format!("{} being added", plural(others.len(), "other file")));
        }
        self.note(
            format!(
                "looked through {} in {}: {}",
                plural(looked_at, "audio file"),
                folder.display(),
                said.join(", ")
            ),
            theme::go(),
        );
        if !others.is_empty() {
            self.import(others);
        }
    }
}

/// One line of a choice, drawn the way Booth's other choices are: the first
/// line is how things are, with `=` in its gutter and the answer that changes
/// nothing; each line under it is an answer that changes something, with `+`
/// in its gutter and what it changes picked out in the colour of an added line
/// in a diff.
///
/// Local to this sheet because the shared one is not on main yet; it has the
/// same shape (`now`, `change`, `same`, `added`, `context`) so that moving
/// over is a rename.
#[derive(Clone, Debug)]
pub(super) struct Choice {
    now: bool,
    answer: String,
    hover: String,
    parts: Vec<(String, String, bool)>,
    context: Vec<String>,
    enabled: bool,
}

impl Choice {
    fn new(now: bool, answer: &str, hover: &str) -> Self {
        Self {
            now,
            answer: answer.to_string(),
            hover: hover.to_string(),
            parts: Vec::new(),
            context: Vec::new(),
            enabled: true,
        }
    }

    pub fn now(answer: &str, hover: &str) -> Self {
        Self::new(true, answer, hover)
    }

    pub fn change(answer: &str, hover: &str) -> Self {
        Self::new(false, answer, hover)
    }

    /// A value the answer leaves as it is.
    pub fn same(mut self, name: &str, value: impl Into<String>) -> Self {
        self.parts.push((name.to_string(), value.into(), false));
        self
    }

    /// A value the answer brings about.
    pub fn added(mut self, name: &str, value: impl Into<String>) -> Self {
        self.parts.push((name.to_string(), value.into(), true));
        self
    }

    pub fn context(mut self, text: &str) -> Self {
        self.context.push(text.to_string());
        self
    }

    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }
}

/// Draw the lines one under another and say which answer was pressed.
fn choice_lines(ui: &mut Ui, lines: &[Choice]) -> Option<usize> {
    // Every answer the same width, so the values start at one edge and run
    // down the sheet the way a diff does.
    let width = lines
        .iter()
        .map(|line| {
            egui::WidgetText::from(RichText::new(&line.answer))
                .into_galley(
                    ui,
                    Some(egui::TextWrapMode::Extend),
                    f32::INFINITY,
                    egui::TextStyle::Button,
                )
                .size()
                .x
        })
        .fold(0.0_f32, f32::max)
        + ui.spacing().button_padding.x * 2.0;
    let mut pressed = None;
    for (n, line) in lines.iter().enumerate() {
        let added = theme::go().gamma_multiply(0.16);
        let frame = egui::Frame::new()
            .inner_margin(egui::Margin::symmetric(6, 3))
            .corner_radius(3.0)
            .fill(if line.now { Color32::TRANSPARENT } else { added });
        frame.show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_top(|ui| {
                let (gutter, colour) = match line.now {
                    true => ("=", theme::dim()),
                    false => ("+", theme::go()),
                };
                ui.add_sized(
                    [12.0, 18.0],
                    egui::Label::new(RichText::new(gutter).font(theme::mono(12.0)).color(colour)),
                );
                let button =
                    egui::Button::new(RichText::new(&line.answer)).min_size(egui::vec2(width, 0.0));
                if ui
                    .add_enabled(line.enabled, button)
                    .on_hover_text(&line.hover)
                    .on_disabled_hover_text(&line.hover)
                    .clicked()
                {
                    pressed = Some(n);
                }
                ui.vertical(|ui| {
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing.x = 0.0;
                        for (at, (name, value, changed)) in line.parts.iter().enumerate() {
                            if at > 0 {
                                ui.label("   ");
                            }
                            ui.label(
                                RichText::new(format!("{}\u{a0} ", name.replace(' ', "\u{a0}")))
                                    .size(theme::SMALL)
                                    .color(theme::dim()),
                            );
                            let text = RichText::new(value);
                            ui.label(match (line.now, changed) {
                                (true, _) => text.color(theme::text()),
                                (false, false) => text.color(theme::dim()),
                                (false, true) => text.color(theme::go()).background_color(added),
                            });
                        }
                    });
                    for context in &line.context {
                        ui.label(RichText::new(context).size(theme::SMALL).color(theme::dim()));
                    }
                });
            });
        });
    }
    pressed
}
