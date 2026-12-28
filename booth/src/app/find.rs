//! Find missing files: one folder, searched for the files of tracks the
//! collection has lost track of.
//!
//! Missing tracks already searches the usual places — Music, Downloads, the
//! library folder, every drive. This is for when the person knows where the
//! files went: the drive the old library was copied to, the folder a rename
//! moved everything into. It looks there and among the tracks the collection
//! has, and nowhere else on the disk, so it is quick, and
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
//! The search runs in the background, and every find comes back with how sure
//! it is that it is the track's file ([`crate::missing::weigh`]). Unless a
//! threshold has been set, nothing is relinked on its own: every find waits in
//! Missing tracks with its confidence and the reasons for it. With one, the
//! finds at or above it are relinked and written down as done without asking,
//! like every other threshold in Booth, and the rest still wait.

use super::*;

/// Where the threshold starts when it is first ticked: about where the old
/// rule's sure finds (the same name and size) land, and over where a name with
/// the right words in it and nothing else can reach.
const RELINK_FIRST_CUT: f32 = 0.95;

/// What the find dialog has been told so far.
#[derive(Clone, Debug, Default)]
pub(super) struct FindSheet {
    /// The folder to look in, once one has been chosen.
    pub folder: Option<PathBuf>,
    /// The tracks with no file, once the disk has been asked: see
    /// [`App::look_for_files`]. What the search looks for, so the answer
    /// that was shown is the one acted on.
    pub queue: Option<Vec<crate::missing::Missing>>,
}

impl FindSheet {
    /// How many tracks have no file, once that is known.
    pub fn missing(&self) -> Option<usize> {
        self.queue.as_ref().map(Vec::len)
    }

    /// How many of those were only ever streamed. Looked for with the rest,
    /// because one may have been bought since.
    fn streamed(&self) -> usize {
        self.queue.iter().flatten().filter(|m| m.streamed()).count()
    }
}

impl App {
    /// The dock's button: opens the dialog, counting what is missing now.
    pub(super) fn find_missing_button(&mut self, ui: &mut Ui) {
        let name = RichText::new(theme::label_text("Missing files \u{25be}"))
            .size(theme::LABEL)
            .color(theme::dim())
            .strong();
        ui.menu_button(name, |ui| {
            if ui
                .button("Find missing files\u{2026}")
                .on_hover_text(
                    "Look in one folder, and the folders inside it, for the files of tracks \
                     whose file is not where the collection says.",
                )
                .clicked()
            {
                self.open_find();
                ui.close();
            }
            // Here rather than in the menu that adds music: it mends tracks
            // already in the collection.
            if ui
                .button("Missing tracks\u{2026}")
                .on_hover_text(
                    "Tracks with no file on this computer \u{2014} moved, deleted, or on a \
                     drive that is not plugged in \u{2014} most played first, with where to \
                     find each or buy it again.",
                )
                .clicked()
            {
                self.look_for_files(job::Looking::Missing);
                ui.close();
            }
            if self.streamed > 0
                && ui
                    .button("Streamed tracks\u{2026}")
                    .on_hover_text(
                        "Tracks that were only ever streamed, so there was never a file to \
                         lose, with where to buy each.",
                    )
                    .clicked()
            {
                self.look_for_files(job::Looking::Streamed);
                ui.close();
            }
        })
        .response
        .on_hover_text("Find files that have moved, or see which tracks have none.");
    }

    /// Open the dialog, and ask in the background which tracks have no file.
    ///
    /// That is a stat for every track, which used to happen here on the
    /// click: the window stood still for it, and for as long as a sleeping
    /// drive took to answer. The dialog opens at once and fills in the count
    /// when the answer lands, a quick job that does not wait behind whatever
    /// long work is running.
    pub(super) fn open_find(&mut self) {
        let folder = self.finding.take().and_then(|sheet| sheet.folder);
        self.finding = Some(FindSheet { folder, queue: None });
        self.look_for_files(job::Looking::Find);
    }

    /// The question: where to look, and whether to add what else is there.
    pub(super) fn find_sheet(&mut self, ctx: &egui::Context) {
        let Some(sheet) = self.finding.clone() else { return };
        let mut open = true;
        let mut answer = None;
        let mut choose = false;
        let tracks = self.library.tracks.iter().filter(|t| t.parent.is_none()).count();
        let counted = sheet.missing().is_some();
        let ready = sheet.folder.is_some() && counted;
        let up_to = match (sheet.missing(), self.config.relink_auto) {
            (None, _) => "counting the tracks with no file\u{2026}".to_string(),
            (Some(0), _) => "none: every track has its file".to_string(),
            (_, None) => "only those you say yes to".to_string(),
            (Some(n), Some(cut)) => {
                format!("finds {:.0}% sure or more, of up to {}", cut * 100.0, plural(n, "track"))
            }
        };
        let rest = match self.config.relink_auto {
            None => "Every find waits in Missing tracks with how sure it is and why.",
            Some(_) => "Finds under that wait in Missing tracks with how sure each is and why.",
        };
        let first = match sheet.folder {
            None => "Choose a folder to look in first.",
            Some(_) => "Still counting the tracks with no file.",
        };
        let lines = [
            choice::Line::now("Leave it", "Close this and look nowhere.")
                .same("tracks", plural(tracks, "track"))
                .same(
                    "with no file",
                    match (sheet.missing(), sheet.streamed()) {
                        (None, _) => "counting\u{2026}".to_string(),
                        (Some(n), 0) => n.to_string(),
                        (Some(n), streamed) => {
                            format!("{} missing, {streamed} only ever streamed", n - streamed)
                        }
                    },
                )
                .context("Nothing is looked at, and nothing changes."),
            choice::Line::change(
                "Only missing files",
                match ready {
                    true => "Look in the folder, in the background, for missing tracks' files.",
                    false => first,
                },
            )
            .added("relink", up_to.clone())
            .same("add", "nothing new")
            .context(rest)
            .enabled(ready),
            choice::Line::change(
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

        choice::sheet(ctx, "find-missing", "Find missing files")
            .open(&mut open)
            .resizable(false)
            .default_width(560.0)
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
                hint(
                    ui,
                    "That folder, every folder inside it, and the tracks already in the \
                     collection.",
                );
                ui.add_space(8.0);
                answer = choice::lines(ui, &lines);
                ui.add_space(8.0);
                if self.relink_threshold(ui) | self.relink_minimum(ui) {
                    if let Err(e) = self.config.save(&self.config_path) {
                        self.note(format!("could not save the settings: {e:#}"), theme::alert());
                    }
                }
            });

        if !open || answer == Some(0) {
            self.finding = None;
            return;
        }
        if choose {
            self.want_pick = Some(Picking::FindIn);
        }
        if let (Some(n), Some(folder), Some(queue)) = (answer, &sheet.folder, &sheet.queue) {
            self.start_find(folder.clone(), n == 2, queue.clone());
            self.finding = None;
            return;
        }
        self.finding = Some(sheet);
    }

    /// Queue the search of `folder` for `queue`, relinking only, or adding
    /// what else is there too when `others` is set.
    pub(super) fn start_find(
        &mut self,
        folder: PathBuf,
        others: bool,
        queue: Vec<crate::missing::Missing>,
    ) {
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
        self.match_missing(queue.clone());
        self.start(Job::FindMissingIn { queue, folder, known, others });
    }

    /// The tick and slider for relinking without asking, where the person is
    /// about to search: the same setting as the one in Settings. Returns
    /// whether it changed, for the caller to save.
    pub(super) fn relink_threshold(&mut self, ui: &mut Ui) -> bool {
        let mut on = self.config.relink_auto.is_some();
        let floor = self.config.relink_min.unwrap_or(0.5).max(0.5);
        let mut at = self.config.relink_auto.unwrap_or(RELINK_FIRST_CUT).max(floor);
        let mut changed = false;
        ui.horizontal(|ui| {
            changed |= ui
                .checkbox(&mut on, "Relink without asking when at least")
                .on_hover_text(
                    "A find this sure is used at once and written down as done without asking. \
                     Off, every find waits for you.",
                )
                .changed();
            changed |= ui
                .add_enabled(
                    on,
                    egui::Slider::new(&mut at, floor..=1.0)
                        .custom_formatter(|v, _| format!("{:.0}", v * 100.0))
                        .suffix("%")
                        .clamping(egui::SliderClamping::Always),
                )
                .on_hover_text("How sure a find has to be to be used without asking")
                .changed();
            ui.label(RichText::new("sure").color(theme::dim()));
        });
        if changed {
            self.config.relink_auto = on.then_some(at);
            self.review_cuts.remove(&crate::review::Kind::Relink);
        }
        changed
    }

    /// The slider for how sure a find has to be to be listed at all: the same
    /// setting as the one in Settings. Returns whether it changed, for the
    /// caller to save.
    pub(super) fn relink_minimum(&mut self, ui: &mut Ui) -> bool {
        self.minimum_slider(ui, crate::review::Kind::Relink, "Show finds")
    }

    /// How many finds are too unsure to be listed in Missing tracks.
    pub(super) fn hidden_finds(&self) -> usize {
        self.missing.as_ref().map_or(0, |sheet| {
            sheet
                .found
                .values()
                .filter(|c| !self.shows(crate::review::Kind::Relink, Some(c.confidence)))
                .count()
        })
    }

    /// Relink every find in Missing tracks at or above the threshold set for
    /// them, and write each down as done without asking. Returns how many.
    ///
    /// Not one that is in doubt between two files or two tracks, which is a
    /// question however sure it is ([`crate::missing::Doubt`]).
    ///
    /// With no threshold, the default, nothing: every find waits to be looked
    /// at, however sure.
    pub(super) fn relink_confident(&mut self) -> usize {
        let (Some(cut), Some(sheet)) = (self.config.relink_auto, &self.missing) else {
            return 0;
        };
        let take: Vec<(String, crate::missing::Candidate)> = sheet
            .found
            .iter()
            .filter(|(_, c)| c.confidence >= cut && c.doubt.is_none() && self.may_join(c))
            .map(|(was, c)| (was.clone(), c.clone()))
            .collect();
        if take.is_empty() {
            return 0;
        }
        let pairs: Vec<(String, PathBuf)> =
            take.iter().map(|(was, c)| (was.clone(), c.path.clone())).collect();
        self.settle_missing(&pairs);
        let mut relinked = 0;
        for (was, candidate) in take {
            let id = self.library.tracks.iter().find(|t| t.path == candidate.path).map(|t| t.id);
            if let Some(id) = id {
                let now = candidate.path.display().to_string();
                self.note_applied(id, crate::review::Kind::Relink, was, now, candidate.confidence);
                relinked += 1;
            }
        }
        relinked
    }

    /// Whether a find can be used without a person having looked at it, where
    /// using it joins two tracks: only where the sound is known to be the
    /// same, since names, tags and sizes never say that two tracks are one,
    /// and only where that would not choose between two sets of cues.
    fn may_join(&self, find: &crate::missing::Candidate) -> bool {
        find.owner.is_none() || (find.same_audio && !self.cues_clash(find))
    }

    /// Whether using a find joins two tracks that both have cues of somebody's.
    pub(super) fn cues_clash(&self, find: &crate::missing::Candidate) -> bool {
        let crate::missing::Gap::Track(gone) = find.gap else { return false };
        let ours = find.owner.and_then(|id| self.library.get(id));
        let gone = self.library.get(gone);
        ours.zip(gone).is_some_and(|(a, b)| crate::swap::cues_differ(a, b))
    }

    /// Weigh missing tracks against the collection's own, in the background.
    pub(super) fn match_missing(&mut self, queue: Vec<crate::missing::Missing>) {
        if queue.is_empty() || self.working_on(job::MATCHING) {
            return;
        }
        let owned = crate::missing::owned(&self.library);
        self.start(Job::MatchMissing { queue, owned });
    }

    /// What the collection has of the missing tracks.
    pub(super) fn matched(&mut self, finds: Vec<(String, crate::missing::Candidate)>) {
        // Shut since it was asked, or asked for by Find missing files, which
        // has no window of its own for finds.
        if finds.is_empty() {
            return;
        }
        if self.missing.is_none() {
            self.open_missing();
        }
        let found = finds.len();
        self.keep_finds(finds);
        let relinked = self.relink_confident();
        let mut said = format!("{} already in the collection", plural(found, "missing track"));
        if relinked > 0 {
            said.push_str(&format!(", {relinked} relinked without asking"));
        }
        self.note(said, theme::go());
    }

    /// Put finds beside those from earlier searches, each with the track that
    /// plays from its file, if one does.
    pub(super) fn keep_finds(&mut self, finds: Vec<(String, crate::missing::Candidate)>) {
        let owners: std::collections::HashMap<&Path, u32> = self
            .library
            .tracks
            .iter()
            .filter(|t| t.parent.is_none())
            .map(|t| (t.path.as_path(), t.id))
            .collect();
        let Some(sheet) = &mut self.missing else { return };
        for (was, mut candidate) in finds {
            candidate.owner = owners.get(candidate.path.as_path()).copied();
            self.find_tally.found.insert(was.clone());
            crate::missing::keep_find(&mut sheet.found, was, candidate);
        }
    }

    /// What a search of one folder came back with: every find put in Missing
    /// tracks, those over the threshold (if one is set) relinked from there,
    /// and the other music, where that was asked for, read in as an import.
    pub(super) fn found_in(
        &mut self,
        folder: &Path,
        finds: Vec<(String, crate::missing::Candidate)>,
        others: Vec<PathBuf>,
        looked_at: usize,
    ) {
        let found = finds.len();
        let was_open = self.missing.is_some();
        if found > 0 && !was_open {
            self.open_missing();
        }
        self.keep_finds(finds);
        let relinked = self.relink_confident();
        // Opened for these finds, so on the list that has them.
        let (missing, streamed) =
            self.missing.as_ref().map_or((0, 0), |sheet| sheet.finds_by_list());
        if let (false, Some(sheet)) = (was_open, &mut self.missing) {
            sheet.streamed = missing == 0 && streamed > 0;
        }
        let left = self.missing.as_ref().map_or(0, |sheet| sheet.found.len());
        // Opened for these finds and every one of them settled: nothing in it
        // is waiting, and a sheet that only says so is one more to close.
        if !was_open && left == 0 {
            self.missing = None;
        }
        let mut said = vec![format!("{found} found ({} so far)", self.find_tally.found.len())];
        if relinked > 0 {
            said.push(format!("{relinked} relinked without asking"));
        }
        // Hidden ones keep the sheet open, where it says how many there are:
        // a search that closed on finds it never mentioned would read as one
        // that found nothing.
        let hidden = self.hidden_finds();
        if left > hidden {
            let list = match (missing, streamed) {
                (_, 0) => "Missing tracks",
                (0, _) => "Streamed tracks",
                _ => "Missing tracks and Streamed tracks",
            };
            said.push(format!("{} to look at in {list}", left - hidden));
        }
        if hidden > 0 {
            said.push(format!("{hidden} too unsure to show"));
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
