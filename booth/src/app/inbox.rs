//! The review inbox, as the window draws it and answers it.
//!
//! What is kept and how it is written down is [`crate::review`]. This is the
//! pane that replaces the five sheets that used to open over the window, one
//! per kind of question, whenever a job came back with something to ask.
//!
//! The answering itself is not new. Every button here pushes the same
//! [`Pending`] the old sheets pushed, or calls the same method, so a match is
//! taken exactly as it was taken before. What changed is when the person is
//! asked: when they choose to look, not when the job happens to finish.

use super::*;
use crate::review::{self, Entry, Kind, Saved};

/// The cut a bulk accept starts at, for a kind with no threshold set.
///
/// High, because the first thing a slider is used for is seeing how many it
/// would take, and starting low would offer to take most of a batch before
/// anyone had looked at it.
const FIRST_CUT: f32 = 0.9;

/// One of the answers a question can be given from the inbox.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub(super) enum Reply {
    /// The change the question proposes.
    Yes,
    /// Leave things as they are.
    No,
    /// For a match only: take the names the file's path gives instead.
    Path,
    /// For found words only: take them, then open them for correcting.
    Edit,
}

/// Names and a genre being typed over one question, in place of any of the
/// answers it offers.
///
/// Every answer a question gives is somebody else's guess: the fingerprint's,
/// the model's, the path's. When none of them is right the person knows what
/// is, and sending them to the inspector to type it leaves the question behind
/// to be answered again, over what they typed.
pub(super) struct ReviewEdit {
    pub kind: Kind,
    /// The four names, as the inspector edits them, so saving is the
    /// inspector's own save.
    pub names: Edit,
    pub genre: String,
    /// The genre when the fields were filled in, to tell typing from the
    /// record changing underneath.
    pub genre_taken: String,
}

impl ReviewEdit {
    fn of(kind: Kind, track: &Track) -> Self {
        Self {
            kind,
            names: Edit::of(track),
            genre: track.genre.clone(),
            genre_taken: track.genre.clone(),
        }
    }

    fn differs_from(&self, track: &Track) -> bool {
        self.names.differs_from(track) || self.genre.trim() != track.genre
    }
}

/// Whether what is typed over a question answers it.
///
/// A match and a naming question are about the names, and a genre question
/// about the genre, so typing them is the answer: the question is closed as
/// kept, and what is kept is what was typed. Words and a rename are about
/// something else, the lyrics and the file's name, and stay to be answered.
fn typing_answers(kind: Kind) -> bool {
    matches!(kind, Kind::Match | Kind::Naming | Kind::Genre)
}

impl App {
    /// Read the inbox from beside the collection, dropping anything about a
    /// track the collection no longer has.
    pub(super) fn load_review(&mut self) {
        let (saved, said) = Saved::load(&self.review_path);
        if let Some(said) = said {
            crate::warn!("{said}");
            self.status = said;
        }
        let known = |id: &u32| self.library.get(*id).is_some();
        self.questions = saved.matches.into_iter().filter(|q| known(&q.id)).collect();
        self.genre_questions = saved.genres.into_iter().filter(|q| known(&q.id)).collect();
        self.wondering = saved
            .words
            .iter()
            .filter(|w| known(&w.id))
            .map(|w| Wondering { id: w.id, found: w.found(), cueing: w.cueing })
            .collect();
        self.unlike = saved.namings.iter().filter(|r| known(&r.id)).map(|r| r.retag()).collect();
        self.later = saved.later.into_iter().filter(|(_, id)| known(id)).collect();
        self.applied = saved.applied;
        self.answered = saved.answered;
        self.review_signature = self.review_signature_now();
        let waiting = self.review_count();
        if waiting > 0 {
            crate::info!("{} waiting from last time", plural(waiting, "question"));
        }
    }

    /// The inbox as it would be written down.
    fn review_saved(&self) -> Saved {
        Saved {
            matches: self.questions.clone(),
            genres: self.genre_questions.clone(),
            words: self
                .wondering
                .iter()
                .map(|w| review::SavedWords::from_found(w.id, &w.found, w.cueing))
                .collect(),
            namings: self.unlike.iter().map(review::SavedRetag::from_retag).collect(),
            later: self.later.clone(),
            applied: self.applied.clone(),
            answered: self.answered,
        }
    }

    /// A cheap fingerprint of what the inbox holds, so it is written when it
    /// changes rather than on every frame.
    fn review_signature_now(&self) -> u64 {
        use std::hash::{Hash, Hasher};
        let mut hash = std::collections::hash_map::DefaultHasher::new();
        for id in self.questions.iter().map(|q| q.id) {
            (0u8, id).hash(&mut hash);
        }
        for id in self.genre_questions.iter().map(|q| q.id) {
            (1u8, id).hash(&mut hash);
        }
        for id in self.wondering.iter().map(|w| w.id) {
            (2u8, id).hash(&mut hash);
        }
        for id in self.unlike.iter().map(|r| r.id) {
            (3u8, id).hash(&mut hash);
        }
        self.later.hash(&mut hash);
        self.applied.len().hash(&mut hash);
        self.applied.last().map(|a| (a.at, a.id)).hash(&mut hash);
        self.answered.hash(&mut hash);
        hash.finish()
    }

    /// Write the inbox if anything in it has changed since it was last
    /// written.
    pub(super) fn save_review_if_changed(&mut self) {
        let now = self.review_signature_now();
        if now == self.review_signature {
            return;
        }
        self.save_review();
        self.review_signature = now;
    }

    pub(super) fn save_review(&mut self) {
        if let Err(e) = self.review_saved().save(&self.review_path) {
            self.note(format!("could not save the review inbox: {e:#}"), theme::alert());
        }
    }

    /// Everything waiting that is sure enough to show, in the order the inbox
    /// lists it.
    pub(super) fn review_entries(&self) -> Vec<Entry> {
        let mut entries = self.every_entry();
        entries.retain(|entry| self.shows(entry.kind, entry.confidence));
        review::order(&mut entries, &self.later);
        entries
    }

    /// Everything waiting, shown or not, in no particular order.
    fn every_entry(&self) -> Vec<Entry> {
        let mut entries: Vec<Entry> = Vec::new();
        entries.extend(self.questions.iter().map(|q| Entry {
            kind: Kind::Match,
            id: q.id,
            confidence: Some(q.candidate.score as f32),
        }));
        entries.extend(self.genre_questions.iter().map(|q| Entry {
            kind: Kind::Genre,
            id: q.id,
            confidence: Some(q.confidence),
        }));
        entries.extend(self.wondering.iter().map(|w| Entry {
            kind: Kind::Words,
            id: w.id,
            confidence: self.words_agree(w.id, &w.found),
        }));
        entries.extend(self.unlike.iter().map(|r| Entry {
            kind: Kind::Naming,
            id: r.id,
            confidence: None,
        }));
        entries.extend(self.renames.iter().map(|(id, _)| Entry {
            kind: Kind::Rename,
            id: *id,
            confidence: None,
        }));
        entries
    }

    /// How many questions the inbox shows. What a minimum hides is not
    /// counted: the number is of things wanting an answer, and hiding one is
    /// saying it does not.
    pub(super) fn review_count(&self) -> usize {
        self.waiting_in_all() - self.hidden_count()
    }

    fn waiting_in_all(&self) -> usize {
        self.questions.len()
            + self.genre_questions.len()
            + self.wondering.len()
            + self.unlike.len()
            + self.renames.len()
    }

    /// How many questions are under the minimum for their kind.
    pub(super) fn hidden_count(&self) -> usize {
        Kind::ALL.into_iter().map(|kind| self.hidden_of(kind)).sum()
    }

    /// How many of one kind are under its minimum. Asked on every frame, so
    /// with no minimum nothing is looked at.
    fn hidden_of(&self, kind: Kind) -> usize {
        if self.minimum(kind).is_none() {
            return 0;
        }
        let under = |confidence: Option<f32>| !self.shows(kind, confidence);
        match kind {
            Kind::Match => {
                self.questions.iter().filter(|q| under(Some(q.candidate.score as f32))).count()
            }
            Kind::Genre => {
                self.genre_questions.iter().filter(|q| under(Some(q.confidence))).count()
            }
            Kind::Words => {
                self.wondering.iter().filter(|w| under(self.words_agree(w.id, &w.found))).count()
            }
            // Finds are kept, and counted, in Missing tracks.
            Kind::Naming | Kind::Rename | Kind::Relink => 0,
        }
    }

    /// The confidence a kind has to have to be shown for review, if one is
    /// set.
    pub(super) fn minimum(&self, kind: Kind) -> Option<f32> {
        match kind {
            Kind::Match => self.config.match_min,
            Kind::Genre => self.config.genre_min,
            Kind::Words => self.config.words_min,
            Kind::Relink => self.config.relink_min,
            Kind::Naming | Kind::Rename => None,
        }
    }

    /// Whether something this sure is shown for review.
    ///
    /// No confidence at all is shown whatever the minimum: nothing was there
    /// to measure it by, which is not the same as measuring badly.
    pub(super) fn shows(&self, kind: Kind, confidence: Option<f32>) -> bool {
        match (self.minimum(kind), confidence) {
            (Some(min), Some(confidence)) => confidence >= min,
            _ => true,
        }
    }

    /// Set or clear a kind's minimum, without saving.
    ///
    /// To a hundredth, which is what is shown: a slider left at 0.7532 would
    /// say 75% and hide a 75% match.
    pub(super) fn put_minimum(&mut self, kind: Kind, min: Option<f32>) {
        let min = min.map(hundredth).filter(|min| *min > 0.0);
        match kind {
            Kind::Match => self.config.match_min = min,
            Kind::Genre => self.config.genre_min = min,
            Kind::Words => self.config.words_min = min,
            Kind::Relink => self.config.relink_min = min,
            Kind::Naming | Kind::Rename => return,
        }
        self.config.approve_only_what_is_shown();
    }

    /// Set or clear a kind's minimum, and keep it.
    pub(super) fn set_minimum(&mut self, kind: Kind, min: Option<f32>) {
        self.put_minimum(kind, min);
        if let Err(e) = self.config.save(&self.config_path) {
            self.note(format!("could not save the settings: {e:#}"), theme::alert());
        }
    }

    /// How much of what was heard off a track turns up in words found for it:
    /// the confidence a lyrics question is shown and sorted with.
    ///
    /// `None` where nothing has been heard to compare with, which is not the
    /// same as nothing agreeing and is not treated as a low score.
    pub(super) fn words_agree(
        &self,
        id: u32,
        found: &booth_cli::tag::lyrics::Found,
    ) -> Option<f32> {
        use std::hash::{Hash, Hasher};
        let track = self.library.get(id)?;
        // Kept, because it is every line against every line and the count
        // beside To review asks on every frame. Known by what was heard, which
        // an edit or a transcription changes; a found lyric never changes.
        let mut hash = std::collections::hash_map::DefaultHasher::new();
        track.lyrics.len().hash(&mut hash);
        for line in &track.lyrics {
            line.text.hash(&mut hash);
        }
        (&found.artist, &found.title, found.plain.len(), found.synced.lines.len()).hash(&mut hash);
        found.duration_secs.to_bits().hash(&mut hash);
        let key = hash.finish();
        if let Some((_, share)) = self.words_agreed.borrow().get(&id).filter(|(k, _)| *k == key) {
            return *share;
        }
        let share = booth_cli::tag::lyrics::how_much_agrees(
            found,
            &crate::library::transcript(&track.lyrics),
        );
        self.words_agreed.borrow_mut().insert(id, (key, share));
        share
    }

    /// The threshold set for a kind, if one is: what lets an answer through
    /// without asking. Matches have always had one; the others start unset.
    pub(super) fn automation(&self, kind: Kind) -> Option<f32> {
        match kind {
            Kind::Match => Some(self.config.autotag_score as f32),
            Kind::Genre => self.config.genre_auto,
            Kind::Words => self.config.words_auto,
            Kind::Relink => self.config.relink_auto,
            Kind::Naming | Kind::Rename => None,
        }
    }

    fn set_automation(&mut self, kind: Kind, threshold: Option<f32>) {
        match kind {
            // Matches have no "off": the threshold is how sure a match has to
            // be to fill in a track with no names, and turning it off would be
            // a different feature. Unticking puts it out of reach instead.
            Kind::Match => {
                self.config.autotag_score =
                    threshold.map(f64::from).unwrap_or(crate::config::ALWAYS_ASK)
            }
            Kind::Genre => self.config.genre_auto = threshold,
            Kind::Words => self.config.words_auto = threshold,
            Kind::Relink => self.config.relink_auto = threshold,
            Kind::Naming | Kind::Rename => return,
        }
        self.config.approve_only_what_is_shown();
        if let Err(e) = self.config.save(&self.config_path) {
            self.note(format!("could not save the settings: {e:#}"), theme::alert());
        }
    }

    /// Note that a threshold answered something on its own.
    pub(super) fn note_applied(
        &mut self,
        id: u32,
        kind: Kind,
        was: String,
        now: String,
        confidence: f32,
    ) {
        let threshold = self.automation(kind).unwrap_or(0.0);
        crate::info!(
            "#{id} {}: {was:?} became {now:?} without asking, at {confidence:.2} (threshold {threshold:.2})",
            kind.singular()
        );
        let mut saved = Saved { applied: std::mem::take(&mut self.applied), ..Default::default() };
        saved.note_applied(review::Applied {
            at: review::now(),
            id,
            kind,
            was,
            now,
            confidence,
            threshold,
        });
        self.applied = saved.applied;
    }

    /// Answer one question.
    pub(super) fn reply(&mut self, kind: Kind, id: u32, reply: Reply) {
        self.later.retain(|&(k, i)| !(k == kind && i == id));
        let mut saved = Saved { answered: self.answered, ..Default::default() };
        saved.count_answer(review::today());
        self.answered = saved.answered;
        match kind {
            Kind::Match => {
                let answer = match reply {
                    Reply::Yes | Reply::Edit => crate::identify::Answer::Fingerprint,
                    Reply::No => crate::identify::Answer::Mine,
                    Reply::Path => crate::identify::Answer::Path,
                };
                self.pending.push(Pending::AnswerMatch { id, answer });
            }
            Kind::Genre => {
                let answer = match reply {
                    Reply::Yes | Reply::Edit | Reply::Path => crate::identify::GenreAnswer::Heard,
                    Reply::No => crate::identify::GenreAnswer::File,
                };
                self.pending.push(Pending::AnswerGenre { id, answer });
            }
            Kind::Words => {
                let Some(at) = self.wondering.iter().position(|w| w.id == id) else { return };
                let wondering = self.wondering.remove(at);
                match reply {
                    Reply::No => crate::info!("#{id}: the found words were not this record"),
                    Reply::Yes | Reply::Path => self.pending.push(Pending::TakeFoundWords {
                        id,
                        found: Box::new(wondering.found),
                        cueing: wondering.cueing,
                    }),
                    Reply::Edit => {
                        self.pending.push(Pending::TakeFoundWords {
                            id,
                            found: Box::new(wondering.found),
                            cueing: wondering.cueing,
                        });
                        self.pending.push(Pending::EditWords(id));
                    }
                }
            }
            Kind::Naming => {
                let write = matches!(reply, Reply::Yes | Reply::Edit | Reply::Path);
                self.pending.push(Pending::AnswerNaming { id, write });
            }
            // Answered in Missing tracks, so never in the inbox to be replied to.
            Kind::Relink => {}
            Kind::Rename => {
                let Some(at) = self.renames.iter().position(|(i, _)| *i == id) else { return };
                let offer = self.renames.remove(at);
                if matches!(reply, Reply::Yes | Reply::Edit | Reply::Path) {
                    self.rename_files(&[offer]);
                }
            }
        }
    }

    /// Put a question after the rest.
    fn put_off(&mut self, kind: Kind, id: u32) {
        self.later.retain(|&(k, i)| !(k == kind && i == id));
        self.later.push((kind, id));
    }

    /// Show a question's track in the inspector and under the waveform, so
    /// it can be listened to before it is answered.
    fn focus_review(&mut self, entry: Entry) {
        self.review_focus = Some((entry.kind, entry.id));
        if self.selected != Some(entry.id) {
            self.pending.push(Pending::Select(entry.id));
        }
    }

    /// The keys the inbox answers to, while it is showing and nothing is
    /// being typed: up and down to move, return for yes, K to keep what is
    /// there, L for later, space to play the track.
    pub(super) fn review_keys(&mut self, i: &mut egui::InputState) {
        let entries = self.review_entries();
        if entries.is_empty() {
            return;
        }
        let at = self
            .review_focus
            .and_then(|(k, id)| entries.iter().position(|e| e.kind == k && e.id == id))
            .unwrap_or(0);
        let entry = entries[at];
        if i.key_pressed(egui::Key::ArrowDown) {
            self.focus_review(entries[(at + 1).min(entries.len() - 1)]);
        }
        if i.key_pressed(egui::Key::ArrowUp) {
            self.focus_review(entries[at.saturating_sub(1)]);
        }
        let mut answered = false;
        if i.consume_key(egui::Modifiers::NONE, egui::Key::Enter) {
            self.reply(entry.kind, entry.id, Reply::Yes);
            answered = true;
        }
        if i.consume_key(egui::Modifiers::NONE, egui::Key::K) {
            self.reply(entry.kind, entry.id, Reply::No);
            answered = true;
        }
        if i.consume_key(egui::Modifiers::NONE, egui::Key::L) {
            self.put_off(entry.kind, entry.id);
            answered = true;
        }
        // Space is play everywhere else in Booth, and a question about what a
        // track is called is often answered by hearing it.
        if i.consume_key(egui::Modifiers::NONE, egui::Key::Space) {
            self.pending.push(Pending::TogglePlayback(entry.id));
        }
        // Onto the next one, which is where the one just answered was: a long
        // review is a run of single key presses, not a key and a click each.
        if answered {
            let next =
                entries.get(at + 1).or_else(|| at.checked_sub(1).and_then(|p| entries.get(p)));
            match next {
                Some(next) => self.focus_review(*next),
                None => self.review_focus = None,
            }
        }
    }

    /// The inbox, in place of the track list.
    pub(super) fn review_pane(&mut self, ui: &mut Ui) {
        let entries = self.review_entries();
        let today = review::today();
        let answered = match self.answered.0 == today {
            true => self.answered.1,
            false => 0,
        };

        ui.horizontal(|ui| {
            ui.label(
                RichText::new("To review").font(theme::sans(theme::HEADING)).color(theme::text()),
            );
            ui.add_space(8.0);
            let mut said = format!("{} waiting", entries.len());
            let hidden = self.hidden_count();
            if hidden > 0 {
                said.push_str(&format!(", {hidden} hidden"));
            }
            if answered > 0 {
                said.push_str(&format!(", {answered} answered today"));
            }
            ui.label(RichText::new(said).color(theme::dim()).size(theme::SMALL));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui
                    .button("Back to the list")
                    .on_hover_text("Shows the tracks again. Every question stays here.")
                    .clicked()
                {
                    self.reviewing = false;
                }
            });
        });
        ui.label(
            RichText::new(
                "Nothing here changes until you answer it. Close Booth whenever you like: \
                 what is left is still here next time.",
            )
            .color(theme::dim())
            .size(theme::SMALL),
        );
        ui.add_space(6.0);

        if entries.is_empty() {
            for kind in Kind::ALL {
                self.hidden_line(ui, kind);
            }
            ui.add_space(24.0);
            ui.vertical_centered(|ui| {
                ui.label(RichText::new("Nothing is waiting for you.").color(theme::text()));
                ui.add_space(4.0);
                ui.label(
                    RichText::new(
                        "When Identify, a genre guess or a lyrics lookup finds something it is \
                         not sure of, it waits here for a yes or a no.",
                    )
                    .color(theme::dim())
                    .size(theme::SMALL),
                );
            });
            self.applied_list(ui);
            return;
        }

        let focus = self
            .review_focus
            .filter(|(k, id)| entries.iter().any(|e| e.kind == *k && e.id == *id))
            .or_else(|| entries.first().map(|e| (e.kind, e.id)));
        self.review_focus = focus;

        egui::ScrollArea::vertical().id_salt("review").auto_shrink([false, false]).show(ui, |ui| {
            for kind in Kind::ALL {
                let group: Vec<Entry> =
                    entries.iter().copied().filter(|e| e.kind == kind).collect();
                if group.is_empty() {
                    self.hidden_line(ui, kind);
                    continue;
                }
                self.review_group_head(ui, kind, &group);
                for entry in &group {
                    let open = focus == Some((entry.kind, entry.id));
                    self.review_row(ui, *entry, open);
                }
                ui.add_space(10.0);
            }
            self.applied_list(ui);
        });
    }

    /// A kind's heading: how many, and for a kind with a confidence, where
    /// they sit and how many a bulk accept would take.
    fn review_group_head(&mut self, ui: &mut Ui, kind: Kind, group: &[Entry]) {
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.label(RichText::new(kind.plural()).color(theme::text()).strong());
            ui.label(
                RichText::new(group.len().to_string())
                    .font(theme::mono(theme::SMALL))
                    .color(theme::dim()),
            );
            ui.label(
                RichText::new(format!("changes {}", kind.lands().describe()))
                    .color(theme::dim())
                    .size(theme::SMALL),
            );
        });

        let scores: Vec<f32> = group.iter().filter_map(|e| e.confidence).collect();
        if kind.scored() && !scores.is_empty() {
            // "Always ask" is a threshold past 1, which is no place to start:
            // everything would sit below it, one click from hidden.
            let first = self.automation(kind).filter(|t| *t <= 1.0).unwrap_or(FIRST_CUT);
            let mut cut = *self.review_cuts.entry(kind).or_insert(first);
            ui.horizontal(|ui| {
                confidence_strip(ui, &review::histogram(scores.iter().copied()), cut);
                ui.add(
                    egui::Slider::new(&mut cut, 0.0..=1.0)
                        .show_value(false)
                        .clamping(egui::SliderClamping::Always),
                )
                .on_hover_text("Where a bulk accept starts. Moving it changes nothing by itself.");
                ui.label(
                    RichText::new(confidence_text(kind, cut))
                        .font(theme::mono(theme::SMALL))
                        .color(theme::text()),
                );
                let taking = review::at_or_above(scores.iter().copied(), cut);
                let label =
                    format!("Accept the {taking} at {} or above", confidence_text(kind, cut));
                if ui
                    .add_enabled(taking > 0, egui::Button::new(label))
                    .on_hover_text(
                        "Answers yes to each of them, exactly as if each had been clicked.",
                    )
                    .clicked()
                {
                    for entry in group.iter().filter(|e| e.confidence.is_some_and(|c| c >= cut)) {
                        self.reply(entry.kind, entry.id, Reply::Yes);
                    }
                }
                let least = hundredth(cut);
                let hiding = scores.iter().filter(|score| **score < least).count();
                if ui
                    .add_enabled(
                        hiding > 0,
                        egui::Button::new(format!(
                            "Hide the {hiding} below {}",
                            confidence_text(kind, least)
                        )),
                    )
                    .on_hover_text(
                        "Stops showing these, and new ones as unsure. Nothing is answered or \
                         thrown away, and Show them brings them back. Automatic approval never \
                         goes below this.",
                    )
                    .on_disabled_hover_text("Nothing here is below the slider.")
                    .clicked()
                {
                    self.set_minimum(kind, Some(least));
                }
            });
            self.review_cuts.insert(kind, cut);

            let set = self.automation(kind).filter(|t| *t <= 1.0);
            let mut on = set.is_some();
            let about = match set {
                Some(t) => format!(
                    "From now on, apply {} at {} or above without asking",
                    kind.plural().to_lowercase(),
                    confidence_text(kind, t)
                ),
                None => format!(
                    "From now on, apply {} at {} or above without asking",
                    kind.plural().to_lowercase(),
                    confidence_text(kind, cut)
                ),
            };
            if ui
                .checkbox(&mut on, RichText::new(about).size(theme::SMALL).color(theme::dim()))
                .on_hover_text(
                    "Only for new results. Never over anything you typed or chose, and the file \
                     itself is only written as Settings says. Everything applied this way is \
                     listed at the bottom of this pane.",
                )
                .changed()
            {
                self.set_automation(kind, on.then_some(cut));
            }
            if kind == Kind::Genre {
                ui.label(
                    RichText::new(
                        "A genre's number is the model's activation, not a chance: 0.3 can be the \
                         model fairly sure of a style it rarely hears.",
                    )
                    .color(theme::dim())
                    .size(theme::SMALL),
                );
            }
        } else if !kind.scored() {
            ui.label(
                RichText::new("No confidence to go on, so each one is yours to decide.")
                    .color(theme::dim())
                    .size(theme::SMALL),
            );
        }
        self.hidden_line(ui, kind);
        ui.add_space(2.0);
    }

    /// How many of a kind its minimum is hiding, with the way to see them.
    ///
    /// Said wherever they would have been listed, a kind with nothing else to
    /// show included: a lookup whose results are all out of sight should not
    /// read as a lookup that found nothing.
    fn hidden_line(&mut self, ui: &mut Ui, kind: Kind) {
        let hidden = self.hidden_of(kind);
        if self.hidden_note(ui, kind, hidden) {
            self.set_minimum(kind, None);
        }
    }

    /// The line itself, for the inbox and for Missing tracks. Says whether
    /// **Show them** was pressed.
    pub(super) fn hidden_note(&self, ui: &mut Ui, kind: Kind, hidden: usize) -> bool {
        let Some(min) = self.minimum(kind).filter(|_| hidden > 0) else { return false };
        let mut show = false;
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(format!(
                    "{}: {hidden} below {} hidden.",
                    kind.plural(),
                    confidence_text(kind, min)
                ))
                .color(theme::dim())
                .size(theme::SMALL),
            );
            show = ui
                .button("Show them")
                .on_hover_text("Shows everything here again, however unsure.")
                .clicked();
        });
        show
    }

    /// One question: a line when closed, and when open, how the track is now
    /// over each answer that would change it.
    fn review_row(&mut self, ui: &mut Ui, entry: Entry, open: bool) {
        let later = self.later.iter().any(|&(k, id)| k == entry.kind && id == entry.id);
        let cut = self.review_cuts.get(&entry.kind).copied().unwrap_or(FIRST_CUT);
        let summary = self.review_summary(entry);

        let frame = egui::Frame::new()
            .inner_margin(egui::Margin::symmetric(8, 5))
            .corner_radius(4.0)
            .fill(if open { theme::booth_2() } else { Color32::TRANSPARENT });
        let mut answer: Option<Reply> = None;
        let mut put_off = false;
        let mut play = false;
        let mut edit = false;
        let response = frame
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    play = self.review_play_button(ui, entry.id);
                    let (score, colour) = match entry.confidence {
                        Some(c) => (
                            confidence_text(entry.kind, c),
                            if c >= cut { theme::go() } else { theme::amber() },
                        ),
                        None => ("\u{2014}".to_string(), theme::dim()),
                    };
                    ui.add_sized(
                        [44.0, 16.0],
                        egui::Label::new(
                            RichText::new(score).font(theme::mono(theme::SMALL)).color(colour),
                        ),
                    );
                    ui.label(RichText::new(summary).color(if later {
                        theme::dim()
                    } else {
                        theme::text()
                    }));
                    if later {
                        ui.label(RichText::new("later").color(theme::dim()).size(theme::SMALL));
                    }
                });
                if !open {
                    return;
                }
                ui.add_space(4.0);
                if self
                    .review_edit
                    .as_ref()
                    .is_some_and(|edit| edit.kind == entry.kind && edit.names.id == entry.id)
                {
                    self.review_editor(ui, entry);
                    return;
                }
                let (lines, replies) = self.review_lines(entry);
                if let Some(n) = choice::lines(ui, &lines) {
                    answer = Some(replies[n]);
                }
                ui.add_space(2.0);
                ui.horizontal(|ui| {
                    ui.add_space(18.0);
                    if ui
                        .button("Later")
                        .on_hover_text("L. Moves it after the rest; nothing is lost.")
                        .clicked()
                    {
                        put_off = true;
                    }
                    if ui
                        .button("Edit\u{2026}")
                        .on_hover_text(
                            "None of these? Type the names and genre yourself. Nothing changes \
                             until you save.",
                        )
                        .clicked()
                    {
                        edit = true;
                    }
                });
            })
            .response;
        if let Some(reply) = answer {
            self.reply(entry.kind, entry.id, reply);
        }
        if put_off {
            self.put_off(entry.kind, entry.id);
        }
        if edit {
            if let Some(track) = self.library.get(entry.id) {
                self.review_edit = Some(ReviewEdit::of(entry.kind, track));
            }
        }
        if play {
            self.focus_review(entry);
            self.pending.push(Pending::TogglePlayback(entry.id));
        } else if !open && response.interact(egui::Sense::click()).clicked() {
            self.focus_review(entry);
        }
    }

    /// Play or pause a question's track, from its row. Says whether it was
    /// pressed.
    ///
    /// On every row rather than only the open one: hearing a track is how a
    /// DJ knows what it is, and that is the question most of these ask.
    fn review_play_button(&self, ui: &mut Ui, id: u32) -> bool {
        let playing = self
            .player
            .as_ref()
            .is_some_and(|player| player.loaded() == Some(id) && player.is_playing());
        let waiting = self.loading.is_some_and(|(loading, _)| loading == id);
        let label = match (playing, waiting) {
            (_, true) => theme::SPINNER,
            (true, _) => "\u{23F8}",
            (false, _) => "\u{25B6}",
        };
        let button =
            egui::Button::new(RichText::new(label).font(theme::mono(10.0)).color(match playing {
                true => theme::booth(),
                false => theme::text(),
            }))
            .fill(if playing { theme::go() } else { theme::booth_2() })
            .min_size(egui::vec2(22.0, 16.0));
        let response = ui.add_enabled(self.player.is_some(), button);
        let response = match &self.player_problem {
            Some(problem) => response.on_disabled_hover_text(format!("No audio out: {problem}")),
            None => response.on_disabled_hover_text("No audio out."),
        };
        response
            .on_hover_text(match playing {
                true => "Pause. Space.",
                false => "Hear this track. Space.",
            })
            .clicked()
    }

    /// The fields typed over a question, in place of its answers.
    fn review_editor(&mut self, ui: &mut Ui, entry: Entry) {
        let Some(track) = self.library.get(entry.id).cloned() else {
            self.review_edit = None;
            return;
        };
        let Some(edit) = self.review_edit.as_mut() else { return };
        // Taken again while nothing has been typed, as the inspector does, so
        // a lookup landing meanwhile is shown rather than hidden behind a copy.
        if edit.names.untouched() && edit.genre == edit.genre_taken {
            *edit = ReviewEdit::of(entry.kind, &track);
        }

        let mut save = false;
        let mut cancel = false;
        egui::Grid::new(("review-edit", entry.id)).num_columns(2).spacing([8.0, 4.0]).show(
            ui,
            |ui| {
                let width = (ui.available_width() - 80.0).clamp(160.0, 420.0);
                let field = |ui: &mut Ui, label: &str, value: &mut String| {
                    let caption =
                        ui.label(RichText::new(label).color(theme::dim()).size(theme::SMALL));
                    ui.add(
                        egui::TextEdit::singleline(value)
                            .desired_width(width)
                            .font(theme::sans(theme::BODY)),
                    )
                    .labelled_by(caption.id);
                    ui.end_row();
                };
                field(ui, "Title", &mut edit.names.names.title);
                field(ui, "Artist", &mut edit.names.names.artist);
                field(ui, "Album", &mut edit.names.names.album);
                field(ui, "Year", &mut edit.names.names.year);
                field(ui, "Genre", &mut edit.genre);
            },
        );
        let changed = edit.differs_from(&track);
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.add_space(18.0);
            if ui
                .add_enabled(changed, egui::Button::new("Save"))
                .on_hover_text(match typing_answers(entry.kind) {
                    true => "Use these instead of any of the answers, and close the question.",
                    false => "Use these names. The question stays, to be answered on its own.",
                })
                .on_disabled_hover_text("Nothing has been changed yet.")
                .clicked()
            {
                save = true;
            }
            if ui.button("Cancel").on_hover_text("Back to the answers. Nothing is kept.").clicked()
            {
                cancel = true;
            }
        });
        let lands = match self.config.write_tags {
            crate::config::WriteTags::Never => "Saving changes the collection, not the file.",
            crate::config::WriteTags::Fill => {
                "Saving changes the collection, and writes into the file where it has nothing."
            }
            crate::config::WriteTags::Always => {
                "Saving changes the collection and the file's tags."
            }
        };
        ui.horizontal(|ui| {
            ui.add_space(18.0);
            ui.label(RichText::new(lands).color(theme::dim()).size(theme::SMALL));
        });

        if cancel {
            self.review_edit = None;
        }
        if save {
            let Some(edit) = self.review_edit.take() else { return };
            if typing_answers(entry.kind) {
                self.reply(entry.kind, entry.id, Reply::No);
            }
            self.pending.push(Pending::TypedInReview(Box::new(edit)));
        }
    }

    /// Put what was typed over a question into the collection.
    pub(super) fn apply_review_edit(&mut self, edit: ReviewEdit) {
        let id = edit.names.id;
        let genre = edit.genre.trim().to_string();
        // Against what the field started as, not what the track has now:
        // keeping the file's genre has just been answered, and a genre field
        // nobody touched would otherwise put the old one back over it.
        let typed_genre = genre != edit.genre_taken.trim();
        crate::info!("#{id}: names typed over a {} question", edit.kind.singular());
        // The names go through the inspector's own save, so they are marked
        // as somebody's answer and written to the file exactly as there.
        self.apply_edit(edit.names);
        let Some(track) = self.library.get_mut(id) else { return };
        if !typed_genre || genre == track.genre {
            return;
        }
        // Typed, so chosen, with no confidence: it is nobody's guess.
        track.genre = genre;
        track.genre_confidence = 0.0;
        track.genre_chosen = true;
        if let Some(on_existing) = self.config.write_tags.on_existing() {
            self.write_genre(id, on_existing);
        }
    }

    /// What a question says, in the one line it has when it is closed.
    fn review_summary(&self, entry: Entry) -> String {
        let named = |id: u32| {
            self.library
                .get(id)
                .map(|t| match t.artist.trim().is_empty() {
                    true => t.display_title(),
                    false => format!("{} \u{2014} {}", t.artist, t.display_title()),
                })
                .unwrap_or_default()
        };
        match entry.kind {
            Kind::Match => self
                .questions
                .iter()
                .find(|q| q.id == entry.id)
                .map(|q| q.candidate.describe())
                .unwrap_or_default(),
            Kind::Genre => self
                .genre_questions
                .iter()
                .find(|q| q.id == entry.id)
                .map(|q| format!("{} \u{2014} heard {}", named(q.id), q.heard))
                .unwrap_or_default(),
            Kind::Words => format!("{} \u{2014} words found", named(entry.id)),
            Kind::Naming => self
                .unlike
                .iter()
                .find(|r| r.id == entry.id)
                .map(|r| {
                    let file = r.path.file_name().unwrap_or_default().to_string_lossy().to_string();
                    format!("{} \u{2014} {} into {file}", r.artist, r.title)
                })
                .unwrap_or_default(),
            Kind::Rename => {
                let Some((id, plain)) = self.renames.iter().find(|(id, _)| *id == entry.id) else {
                    return String::new();
                };
                let from = self.library.get(*id).map(|t| t.path.clone()).unwrap_or_default();
                let name =
                    |p: &Path| p.file_name().unwrap_or_default().to_string_lossy().to_string();
                format!("{} \u{2192} {}", name(&from), name(plain))
            }
            // Asked about in Missing tracks, never listed here.
            Kind::Relink => String::new(),
        }
    }

    /// An open question as lines to choose from: the track as it is, then
    /// each answer that would change it, and the reply each line gives.
    ///
    /// The values are the track's own fields where it has them, so that a
    /// match differing only in its album lights the album and nothing else —
    /// the thing that decides whether a match is right is usually one word.
    fn review_lines(&self, entry: Entry) -> (Vec<choice::Line>, Vec<Reply>) {
        let track = self.library.get(entry.id);
        let field = |f: fn(&Track) -> &String| track.map(|t| f(t).clone()).unwrap_or_default();
        let (artist, title, album) =
            (field(|t| &t.artist), field(|t| &t.title), field(|t| &t.album));
        match entry.kind {
            Kind::Match => {
                let Some(q) = self.questions.iter().find(|q| q.id == entry.id) else {
                    return Default::default();
                };
                let found = &q.candidate;
                let mut lines = vec![
                    choice::Line::now("Keep mine", "K. Leaves the track as it is.")
                        .same("artist", &artist)
                        .same("title", &title)
                        .same("album", &album)
                        .context(format!("As it is now, from {}.", q.source)),
                    choice::Line::change(
                        "Use this",
                        "Return. Names the track as the fingerprint found it.",
                    )
                    .diff("artist", &artist, &found.artist)
                    .diff("title", &title, &found.title)
                    .diff("album", &album, &found.album)
                    .context(format!(
                        "What the fingerprint found, {} sure.",
                        confidence_text(Kind::Match, found.score as f32)
                    ))
                    .primary(),
                ];
                let mut replies = vec![Reply::No, Reply::Yes];
                if let Some(path) = &q.from_path {
                    lines.push(
                        choice::Line::change(
                            "Use the path",
                            "Names the track as the folders and file name do.",
                        )
                        .diff("artist", &artist, &path.artist)
                        .diff("title", &title, &path.title)
                        .diff("album", &album, &path.album)
                        .context("What the file's path says."),
                    );
                    replies.push(Reply::Path);
                }
                (lines, replies)
            }
            Kind::Genre => {
                let Some(q) = self.genre_questions.iter().find(|q| q.id == entry.id) else {
                    return Default::default();
                };
                let has = if q.guessed { "What it has now." } else { "What the file's tag says." };
                // A blank genre said as "none" rather than as nothing, which
                // drew a line with a label and no value after it.
                let keep = match q.file_says.trim().is_empty() {
                    true => {
                        choice::Line::now("Leave it blank", "K. The track stays without a genre.")
                            .same("genre", "none")
                    }
                    false => {
                        choice::Line::now("Keep the genre it has", "K. The genre stays as it is.")
                            .same("genre", &q.file_says)
                    }
                };
                (
                    vec![
                        keep.context(has),
                        choice::Line::change(
                            "Use what was heard",
                            "Return. The genre becomes the style the model heard.",
                        )
                        .diff("genre", &q.file_says, &q.heard)
                        .context(format!(
                            "What the model heard, at {}.",
                            confidence_text(Kind::Genre, q.confidence)
                        ))
                        .primary(),
                    ],
                    vec![Reply::No, Reply::Yes],
                )
            }
            Kind::Words => {
                let Some(w) = self.wondering.iter().find(|w| w.id == entry.id) else {
                    return Default::default();
                };
                let found = &w.found;
                let lines: Vec<&str> = match found.synced.lines.is_empty() {
                    true => found.plain.iter().map(String::as_str).collect(),
                    false => found.synced.lines.iter().map(|l| l.text.as_str()).collect(),
                };
                let mut take = choice::Line::change(
                    "Use these lyrics",
                    match w.cueing {
                        true => {
                            "Return. The track takes these lyrics and is cued from them. Cues \
                             you set stay."
                        }
                        false => {
                            "Return. The track takes these lyrics. Its cues don't move; ones \
                             named \"Vocal 2\" get their words."
                        }
                    },
                )
                .diff("artist", &artist, &found.artist)
                .diff("title", &title, &found.title)
                .added("words", plural(lines.len(), "line"))
                .context(format!(
                    "From a lyrics server, for a record {} long.",
                    time_text((found.duration_secs * 1000.0) as u32)
                ));
                if let Some(track) = track {
                    let apart = found.apart_from(track.duration_secs);
                    if apart >= 10.0 {
                        take = take.context(format!(
                            "That is {} from this track, so it may be another pressing.",
                            roughly(apart)
                        ));
                    }
                }
                take = take.context(match entry.confidence {
                    Some(share) => format!(
                        "{:.0}% of the lines heard off this track turn up in them.",
                        share * 100.0
                    ),
                    None => "Nothing has been heard off this track to compare them with.".into(),
                });
                for line in lines.iter().take(4) {
                    take = take.context(format!("  {line}"));
                }
                if lines.len() > 4 {
                    take = take.context(format!("  and {} more", plural(lines.len() - 4, "line")));
                }
                (
                    vec![
                        choice::Line::now(
                            "Keep my lyrics",
                            "K. The track's lyrics stay as they are.",
                        )
                        .same("artist", &artist)
                        .same("title", &title)
                        .context("As it is now."),
                        take.primary(),
                        choice::Line::change(
                            "Edit\u{2026}",
                            "Takes them, then opens the words for correcting by hand.",
                        )
                        .added("words", "these, corrected by hand"),
                    ],
                    vec![Reply::No, Reply::Yes, Reply::Edit],
                )
            }
            Kind::Naming => {
                let Some(r) = self.unlike.iter().find(|r| r.id == entry.id) else {
                    return Default::default();
                };
                let file = r.path.file_name().unwrap_or_default().to_string_lossy().to_string();
                // Held for one of two reasons, and the row says which: the
                // advice is different. A folder name is checked by looking at
                // where the file is; a wrong fingerprint by listening.
                let why = match crate::guess::folder_named(&r.path, &r.artist) {
                    Some(folder) => format!(
                        "The artist was read off the folder \u{201c}{folder}\u{201d} the file \
                         is in, not out of its tags. Check that the folder is the artist's \
                         before it is written."
                    ),
                    None => "The file is named nothing like these tags, which is usually a \
                             fingerprint that found the wrong record."
                        .to_string(),
                };
                (
                    vec![
                        choice::Line::now("Leave the file", "K. The file's tags are not written.")
                            .same("file", &file)
                            .context(&why),
                        choice::Line::change(
                            "Write the tags",
                            "Return. Writes these into the file.",
                        )
                        .same("file", &file)
                        .added("artist", &r.artist)
                        .added("title", &r.title)
                        .primary(),
                    ],
                    vec![Reply::No, Reply::Yes],
                )
            }
            Kind::Rename => {
                let Some((_, plain)) = self.renames.iter().find(|(id, _)| *id == entry.id) else {
                    return Default::default();
                };
                let from = track.map(|t| t.path.clone()).unwrap_or_default();
                (
                    vec![
                        choice::Line::now("Leave the name", "K. The file keeps its name.")
                            .path("file", &from)
                            .context("A copier added to this name to keep it apart from another."),
                        choice::Line::change("Rename the file", "Return. Renames it on disk.")
                            .path_diff("file", &from, plain)
                            .context(
                                "The file it was copied from has gone, so the plain name is free \
                                 again.",
                            )
                            .primary(),
                    ],
                    vec![Reply::No, Reply::Yes],
                )
            }
            Kind::Relink => Default::default(),
        }
    }

    /// What thresholds answered on their own, newest first.
    fn applied_list(&mut self, ui: &mut Ui) {
        if self.applied.is_empty() {
            return;
        }
        ui.add_space(14.0);
        egui::CollapsingHeader::new(
            RichText::new(format!("Applied automatically ({})", self.applied.len()))
                .color(theme::text()),
        )
        .id_salt("applied")
        .show(ui, |ui| {
            ui.label(
                RichText::new(
                    "Answered by a threshold you set. What each track had before is kept here so \
                     it can be put back.",
                )
                .color(theme::dim())
                .size(theme::SMALL),
            );
            for applied in self.applied.iter().rev().take(200) {
                ui.horizontal_wrapped(|ui| {
                    ui.add_sized(
                        [44.0, 16.0],
                        egui::Label::new(
                            RichText::new(confidence_text(applied.kind, applied.confidence))
                                .font(theme::mono(theme::SMALL))
                                .color(theme::go()),
                        ),
                    );
                    ui.label(
                        RichText::new(applied.kind.singular())
                            .color(theme::dim())
                            .size(theme::SMALL),
                    );
                    let was = match applied.was.trim() {
                        "" => "nothing".to_string(),
                        was => format!("\u{201c}{was}\u{201d}"),
                    };
                    ui.label(
                        RichText::new(format!("{was} became \u{201c}{}\u{201d}", applied.now))
                            .color(theme::text())
                            .size(theme::SMALL),
                    );
                });
            }
        });
    }
}

/// A confidence as a kind shows it: a percentage for a match or for words,
/// the model's own number for a genre, which is an activation and reads as a
/// percentage it is not.
pub(super) fn confidence_text(kind: Kind, confidence: f32) -> String {
    match kind {
        Kind::Genre => format!("{confidence:.2}"),
        _ => format!("{:.0}%", confidence * 100.0),
    }
}

/// To the hundredth a confidence is shown to.
fn hundredth(confidence: f32) -> f32 {
    (confidence * 100.0).round() / 100.0
}

/// Ten bars, one per tenth, with the cut drawn across them: where a batch's
/// confidences sit, and how much of it a bulk accept takes.
fn confidence_strip(ui: &mut Ui, buckets: &[usize; 10], cut: f32) {
    let (rect, response) = ui.allocate_exact_size(egui::vec2(90.0, 18.0), egui::Sense::hover());
    let painter = ui.painter_at(rect);
    let tallest = buckets.iter().copied().max().unwrap_or(0).max(1) as f32;
    let width = rect.width() / 10.0;
    for (at, count) in buckets.iter().enumerate() {
        if *count == 0 {
            continue;
        }
        let height = (rect.height() - 2.0) * (*count as f32 / tallest);
        let left = rect.left() + width * at as f32;
        let bar = egui::Rect::from_min_max(
            egui::pos2(left + 1.0, rect.bottom() - height.max(2.0)),
            egui::pos2(left + width - 1.0, rect.bottom()),
        );
        let taken = (at as f32 + 1.0) / 10.0 > cut;
        painter.rect_filled(bar, 1.0, if taken { theme::go() } else { theme::dim() });
    }
    let x = rect.left() + rect.width() * cut.clamp(0.0, 1.0);
    painter.line_segment(
        [egui::pos2(x, rect.top()), egui::pos2(x, rect.bottom())],
        (1.5, theme::amber()),
    );
    response.on_hover_text(format!(
        "{} waiting, by confidence. Green is what a bulk accept at this cut would take.",
        buckets.iter().sum::<usize>()
    ));
}

impl App {
    /// A tick and a slider for each kind that can be answered without asking,
    /// for Settings. Returns whether anything changed, for the caller to save.
    pub(super) fn threshold_settings(&mut self, ui: &mut Ui) -> bool {
        let mut changed = false;
        for kind in Kind::ALL.into_iter().filter(|k| k.scored()) {
            let set = self.automation(kind).filter(|t| *t <= 1.0);
            let mut on = set.is_some();
            let floor = match kind {
                // Below the floor a match is not even asked about.
                Kind::Match => crate::identify::FLOOR as f32,
                _ => 0.0,
            }
            // Nor is anything approved that would not be shown.
            .max(self.minimum(kind).unwrap_or(0.0));
            let mut at = set.unwrap_or(FIRST_CUT).max(floor);
            ui.horizontal(|ui| {
                let tick = ui.checkbox(&mut on, kind.plural()).on_hover_text(
                    "Answer these without asking when they are at least this sure. New \
                     results only.",
                );
                let slider = ui
                    .add_enabled(
                        on,
                        egui::Slider::new(&mut at, floor..=1.0)
                            .show_value(false)
                            .clamping(egui::SliderClamping::Always),
                    )
                    .on_hover_text("How sure one has to be to be answered for you");
                ui.label(
                    RichText::new(match on {
                        true => format!("at {} or above", confidence_text(kind, at)),
                        false => "always ask".to_string(),
                    })
                    .font(theme::mono(theme::SMALL))
                    .color(if on { theme::text() } else { theme::dim() }),
                );
                if tick.changed() || slider.changed() {
                    let threshold = on.then_some(at);
                    match kind {
                        Kind::Match => {
                            self.config.autotag_score =
                                threshold.map(f64::from).unwrap_or(crate::config::ALWAYS_ASK)
                        }
                        Kind::Genre => self.config.genre_auto = threshold,
                        Kind::Words => self.config.words_auto = threshold,
                        Kind::Relink => self.config.relink_auto = threshold,
                        Kind::Naming | Kind::Rename => {}
                    }
                    self.review_cuts.remove(&kind);
                    changed = true;
                }
            });
        }
        changed
    }

    /// A slider for each kind that has a confidence, for how sure one has to
    /// be to be shown for review at all. Returns whether anything changed,
    /// for the caller to save.
    pub(super) fn minimum_settings(&mut self, ui: &mut Ui) -> bool {
        let mut changed = false;
        for kind in Kind::ALL.into_iter().filter(|k| k.scored()) {
            changed |= self.minimum_slider(ui, kind, kind.plural());
        }
        changed
    }

    /// One kind's minimum, all the way left being none. Returns whether it
    /// moved, for the caller to save.
    pub(super) fn minimum_slider(&mut self, ui: &mut Ui, kind: Kind, name: &str) -> bool {
        // Below the floor a match is never offered, so a minimum down there
        // would say it was hiding what was never going to be shown.
        let floor = match kind {
            Kind::Match => crate::identify::FLOOR as f32,
            _ => 0.0,
        };
        let mut min = self.minimum(kind).unwrap_or(floor).max(floor);
        let mut moved = false;
        ui.horizontal(|ui| {
            let caption = ui.label(name);
            moved = ui
                .add(
                    egui::Slider::new(&mut min, floor..=1.0)
                        .show_value(false)
                        .clamping(egui::SliderClamping::Always),
                )
                .labelled_by(caption.id)
                .on_hover_text(
                    "How sure one has to be to be shown for review. What is under it is hidden, \
                     not thrown away.",
                )
                .changed();
            let set = hundredth(min) > floor;
            ui.label(
                RichText::new(match set {
                    true => format!("at {} or above", confidence_text(kind, min)),
                    false => "show all".to_string(),
                })
                .font(theme::mono(theme::SMALL))
                .color(if set { theme::text() } else { theme::dim() }),
            );
            if moved {
                self.put_minimum(kind, set.then_some(min));
                self.review_cuts.remove(&kind);
            }
        });
        moved
    }

    /// The inbox with room kept for the prep editor under it, the way the
    /// track list keeps it, so moving between the two does not move the
    /// waveform.
    pub(super) fn review_list(&mut self, ui: &mut Ui) {
        // The space added below, and the line the caller draws after it.
        let gap = 10.0 + 2.0 * ui.spacing().item_spacing.y;
        let height = (ui.available_height() - gap - self.prep_height).max(160.0);
        ui.allocate_ui(egui::vec2(ui.available_width(), height), |ui| {
            ui.set_min_height(height);
            self.review_pane(ui);
        });
        ui.add_space(4.0);
    }

    /// **To review** in the Collection list.
    ///
    /// Always there, with its count: a feature reached only when it has
    /// something in it is a feature nobody finds out about until the day it
    /// matters. The count is amber when it is not zero, because amber is what
    /// this window uses for "this wants you".
    pub(super) fn review_row_in_sidebar(&mut self, ui: &mut Ui) {
        let waiting = self.review_count();
        ui.horizontal(|ui| {
            let colour = if self.reviewing { theme::amber() } else { theme::text() };
            if ui
                .add(
                    egui::Label::new(RichText::new("To review").color(colour))
                        .sense(egui::Sense::click()),
                )
                .on_hover_text(
                    "Suggestions waiting for a yes or a no. Nothing changes until you answer.",
                )
                .clicked()
            {
                self.reviewing = true;
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let colour = if waiting > 0 { theme::amber() } else { theme::dim() };
                ui.label(
                    RichText::new(waiting.to_string())
                        .font(theme::mono(theme::SMALL))
                        .color(colour),
                );
            });
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui_kittest::kittest::Queryable;
    use egui_kittest::Harness;

    /// A window over a scratch collection, with tags never written, so no
    /// test here can reach a file it did not make.
    fn window(name: &str) -> App {
        let dir = std::env::temp_dir().join(format!("booth-inbox-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mut config = Config::default();
        config.write_tags = crate::config::WriteTags::Never;
        App::assemble(
            Library::new(),
            dir.join("library.json"),
            config,
            dir.join("config.json"),
            String::new(),
        )
    }

    fn track(app: &mut App, name: &str) -> u32 {
        app.library.add(Path::new(&format!("/music/{name}.flac")))
    }

    fn ask_match(app: &mut App, id: u32, score: f64) {
        app.questions.push(crate::identify::Question {
            id,
            current: "track01".into(),
            source: "the file name".into(),
            candidate: crate::identify::Match {
                score,
                artist: "Batu".into(),
                title: format!("Marrow {id}"),
                ..Default::default()
            },
            from_path: None,
        });
    }

    fn reopened(app: &App) -> App {
        let library = app.library.clone();
        App::assemble(
            library,
            app.library_path().to_path_buf(),
            app.config.clone(),
            app.config_path.clone(),
            String::new(),
        )
    }

    #[test]
    fn questions_left_unanswered_are_still_there_after_booth_is_closed_and_opened() {
        let mut app = window("restart");
        let (a, b) = (track(&mut app, "a"), track(&mut app, "b"));
        ask_match(&mut app, a, 0.8);
        app.hear_genre(b, "Dub Techno", 0.4, "Techno");
        app.put_off(Kind::Match, a);
        app.save_review_if_changed();

        let again = reopened(&app);
        assert_eq!(again.questions.len(), 1);
        assert_eq!(again.genre_questions.len(), 1);
        assert_eq!(again.later, vec![(Kind::Match, a)]);
    }

    #[test]
    fn a_question_about_a_track_the_collection_no_longer_has_is_not_brought_back() {
        let mut app = window("forgotten");
        let a = track(&mut app, "a");
        ask_match(&mut app, a, 0.8);
        app.save_review_if_changed();
        app.library.tracks.clear();
        assert!(reopened(&app).questions.is_empty());
    }

    #[test]
    fn leaving_the_inbox_with_escape_answers_nothing() {
        let mut app = window("escape");
        let a = track(&mut app, "a");
        ask_match(&mut app, a, 0.8);
        app.reviewing = true;
        assert!(app.close_top_sheet());
        assert!(!app.reviewing);
        assert_eq!(app.questions.len(), 1, "leaving should not have dropped the question");
    }

    #[test]
    fn a_bulk_accept_answers_yes_to_exactly_the_ones_at_or_above_the_cut() {
        let mut app = window("bulk");
        let ids: Vec<u32> = ["a", "b", "c"].iter().map(|n| track(&mut app, n)).collect();
        for (id, score) in ids.iter().zip([0.95, 0.9, 0.7]) {
            ask_match(&mut app, *id, score);
        }
        app.reviewing = true;
        app.review_cuts.insert(Kind::Match, 0.9);
        let mut harness = Harness::builder()
            .with_size(egui::vec2(1000.0, 700.0))
            .build_ui_state(|ui, app: &mut App| app.review_pane(ui), app);
        harness.run();
        harness.get_by_label_contains("Accept the 2 at 90% or above").click();
        harness.run();
        let answered: Vec<u32> = harness
            .state()
            .pending
            .iter()
            .filter_map(|p| match p {
                Pending::AnswerMatch { id, answer: crate::identify::Answer::Fingerprint } => {
                    Some(*id)
                }
                _ => None,
            })
            .collect();
        assert_eq!(answered, ids[..2]);
    }

    #[test]
    fn a_question_under_the_minimum_is_hidden_counted_and_brought_back_by_show_them() {
        let mut app = window("minimum");
        let (a, b) = (track(&mut app, "a"), track(&mut app, "b"));
        ask_match(&mut app, a, 0.8);
        ask_match(&mut app, b, 0.55);
        app.reviewing = true;
        app.review_cuts.insert(Kind::Match, 0.7);
        let mut harness = Harness::builder()
            .with_size(egui::vec2(1000.0, 700.0))
            .build_ui_state(|ui, app: &mut App| app.review_pane(ui), app);
        harness.run();
        harness.get_by_label("Hide the 1 below 70%").click();
        harness.run();
        harness.run();
        harness.get_by_label("Matches: 1 below 70% hidden.");
        let app = harness.state();
        assert_eq!(app.review_entries().iter().map(|e| e.id).collect::<Vec<_>>(), [a]);
        assert_eq!((app.review_count(), app.hidden_count()), (1, 1));
        assert_eq!(Config::load(&app.config_path).match_min, Some(0.7), "kept for next time");
        assert_eq!(app.review_saved().matches.len(), 2, "hidden, and still written down");

        harness.get_by_label("Show them").click();
        harness.run();
        assert_eq!(harness.state().review_count(), 2);
    }

    #[test]
    fn out_of_the_box_the_slider_for_matches_starts_below_certain_and_hides_nothing() {
        let mut app = window("first-cut");
        let (a, b) = (track(&mut app, "a"), track(&mut app, "b"));
        ask_match(&mut app, a, 0.95);
        ask_match(&mut app, b, 0.55);
        let mut harness = Harness::builder()
            .with_size(egui::vec2(1000.0, 700.0))
            .build_ui_state(|ui, app: &mut App| app.review_pane(ui), app);
        harness.run();
        harness.get_by_label("Hide the 1 below 90%");
        harness.get_by_label("Accept the 1 at 90% or above");
        assert_eq!(harness.state().review_count(), 2);
    }

    #[test]
    fn with_everything_hidden_the_inbox_says_so_rather_than_only_that_nothing_waits() {
        let mut app = window("all-hidden");
        let a = track(&mut app, "a");
        ask_match(&mut app, a, 0.55);
        app.config.match_min = Some(0.9);
        let mut harness = Harness::builder()
            .with_size(egui::vec2(1000.0, 700.0))
            .build_ui_state(|ui, app: &mut App| app.review_pane(ui), app);
        harness.run();
        harness.get_by_label("Matches: 1 below 90% hidden.");
    }

    #[test]
    fn words_with_nothing_heard_to_compare_them_with_are_shown_whatever_the_minimum() {
        let mut app = window("words-minimum");
        let (unheard, unlike) = (track(&mut app, "a"), track(&mut app, "b"));
        app.library.get_mut(unlike).unwrap().lyrics = vec![crate::library::Lyric {
            start_ms: 0,
            end_ms: 1000,
            text: "a different song altogether".into(),
        }];
        for id in [unheard, unlike] {
            let found = booth_cli::tag::lyrics::Found {
                synced: Default::default(),
                plain: vec!["walking through the city at night".into()],
                instrumental: false,
                artist: "Batu".into(),
                title: "Marrow".into(),
                duration_secs: 300.0,
            };
            app.wondering.push(Wondering { id, found, cueing: false });
        }
        app.config.words_min = Some(0.5);
        assert_eq!(app.review_entries().iter().map(|e| e.id).collect::<Vec<_>>(), [unheard]);

        // And hearing it again is noticed, where a kept number would not be.
        app.library.get_mut(unlike).unwrap().lyrics[0].text =
            "walking through the city at night".into();
        assert_eq!(app.review_count(), 2);
    }

    #[test]
    fn a_hidden_question_gives_way_to_a_surer_answer_about_the_same_track() {
        let mut app = window("hidden-gives-way");
        let a = track(&mut app, "a");
        app.config.genre_min = Some(0.4);
        app.hear_genre(a, "House", 0.2, "Techno");
        assert_eq!((app.review_count(), app.hidden_count()), (0, 1));
        app.hear_genre(a, "Dub Techno", 0.6, "Techno");
        assert_eq!((app.review_count(), app.hidden_count()), (1, 0));
        assert_eq!(app.genre_questions[0].heard, "Dub Techno");

        app.config.match_min = Some(0.7);
        ask_match(&mut app, a, 0.55);
        certain(&mut app, a);
        assert_eq!(app.questions.iter().map(|q| q.candidate.score).collect::<Vec<_>>(), [1.0]);
    }

    #[test]
    fn raising_the_minimum_raises_an_approval_below_it_and_turns_none_on() {
        let mut app = window("minimum-approval");
        app.config.genre_auto = Some(0.3);
        app.set_minimum(Kind::Genre, Some(0.5));
        app.set_minimum(Kind::Words, Some(0.5));
        assert_eq!(app.config.genre_auto, Some(0.5));
        assert_eq!(app.config.words_auto, None);
        app.set_automation(Kind::Genre, Some(0.2));
        assert_eq!(app.config.genre_auto, Some(0.5), "approved without being fit to show");
    }

    /// A file in the window's own scratch folder, called `name`, and a track
    /// for it.
    fn file(app: &mut App, name: &str) -> (u32, PathBuf) {
        let path = app.library_path().with_file_name(name);
        std::fs::write(&path, b"the music").unwrap();
        (app.library.add(&path), path)
    }

    #[test]
    fn a_rename_can_never_be_given_a_threshold_so_nothing_answers_it_but_a_person() {
        let mut app = window("rename-threshold");
        let (id, _) = file(&mut app, "track_04 (1).flac");
        app.renames.push((id, app.library_path().with_file_name("track_04.flac")));

        app.set_automation(Kind::Rename, Some(0.0));
        assert_eq!(app.automation(Kind::Rename), None, "a rename took a threshold");

        // And with no confidence, a bulk accept at any cut takes none of them.
        let confidences: Vec<f32> = app
            .review_entries()
            .iter()
            .filter(|e| e.kind == Kind::Rename)
            .filter_map(|e| e.confidence)
            .collect();
        assert_eq!(review::at_or_above(confidences, 0.0), 0, "a bulk accept would rename");
    }

    #[test]
    fn a_rename_offered_in_the_inbox_leaves_the_file_alone_until_it_is_answered_yes() {
        let mut app = window("rename-asked");
        let (kept, numbered) = file(&mut app, "track_04 (1).flac");
        let (refused, other) = file(&mut app, "track_05 (1).flac");
        let plain = |p: &Path| crate::library::name_without_copy_number(p).unwrap();
        app.renames.push((kept, plain(&numbered)));
        app.renames.push((refused, plain(&other)));
        // Waiting is not an answer, and neither is the inbox being drawn.
        app.reviewing = true;
        let mut harness = Harness::builder()
            .with_size(egui::vec2(1000.0, 700.0))
            .build_ui_state(|ui, app: &mut App| app.review_pane(ui), app);
        harness.run();
        let app = harness.state_mut();
        assert!(numbered.exists() && other.exists(), "a file was renamed before being asked");

        app.reply(Kind::Rename, refused, Reply::No);
        assert!(other.exists(), "a rename answered no was done anyway");
        assert!(!plain(&other).exists());

        app.reply(Kind::Rename, kept, Reply::Yes);
        assert!(plain(&numbered).exists(), "a rename answered yes was not done");
        assert!(!numbered.exists());
    }

    #[test]
    fn return_answers_the_open_question_and_opens_the_next() {
        let mut app = window("keys");
        let (a, b) = (track(&mut app, "a"), track(&mut app, "b"));
        ask_match(&mut app, a, 0.95);
        ask_match(&mut app, b, 0.7);
        app.reviewing = true;
        let mut harness = Harness::builder().with_size(egui::vec2(1000.0, 700.0)).build_state(
            |ctx, app: &mut App| {
                ctx.input_mut(|i| app.review_keys(i));
                egui::CentralPanel::default().show(ctx, |ui| app.review_pane(ui));
            },
            app,
        );
        harness.run();
        harness.key_press(egui::Key::Enter);
        harness.run();
        assert!(matches!(
            harness.state().pending.first(),
            Some(Pending::AnswerMatch { id, answer: crate::identify::Answer::Fingerprint }) if *id == a
        ));
        assert_eq!(harness.state().review_focus, Some((Kind::Match, b)));
    }

    #[test]
    fn a_match_that_differs_only_in_its_album_lights_the_album_and_nothing_else() {
        let mut app = window("album-only");
        let id = track(&mut app, "a");
        {
            let t = app.library.get_mut(id).unwrap();
            t.artist = "Batu".into();
            t.title = "Marrow".into();
            t.album = "Opal".into();
        }
        app.questions.push(crate::identify::Question {
            id,
            current: "Batu \u{2014} Marrow".into(),
            source: "the file's tags".into(),
            candidate: crate::identify::Match {
                score: 0.8,
                artist: "Batu".into(),
                title: "Marrow".into(),
                album: "Opal Remixes".into(),
                ..Default::default()
            },
            from_path: None,
        });
        let entry = app.review_entries()[0];
        let (lines, replies) = app.review_lines(entry);
        assert_eq!(replies, [Reply::No, Reply::Yes], "how it is first, then the change");
        assert!(lines[0].lit().is_empty(), "the first line proposes nothing");
        assert_eq!(lines[1].lit(), ["Remixes"]);
    }

    #[test]
    fn later_moves_a_question_after_the_rest_without_dropping_it() {
        let mut app = window("later");
        let (a, b) = (track(&mut app, "a"), track(&mut app, "b"));
        ask_match(&mut app, a, 0.95);
        ask_match(&mut app, b, 0.7);
        app.put_off(Kind::Match, a);
        let order: Vec<u32> = app.review_entries().iter().map(|e| e.id).collect();
        assert_eq!(order, [b, a]);
        assert_eq!(app.review_count(), 2);
    }

    #[test]
    fn without_a_threshold_a_genre_that_would_replace_a_tag_is_asked_about() {
        let mut app = window("genre-ask");
        let a = track(&mut app, "a");
        app.hear_genre(a, "Dub Techno", 0.9, "Techno");
        assert_eq!(app.genre_questions.len(), 1);
        assert!(app.applied.is_empty());
    }

    #[test]
    fn a_genre_threshold_applies_a_sure_hearing_notes_it_and_does_not_call_it_chosen() {
        let mut app = window("genre-auto");
        app.config.genre_auto = Some(0.5);
        let (sure, unsure) = (track(&mut app, "a"), track(&mut app, "b"));
        app.hear_genre(sure, "Dub Techno", 0.6, "Techno");
        app.hear_genre(unsure, "Dub Techno", 0.3, "Techno");

        let taken = app.library.get(sure).unwrap();
        assert_eq!(taken.genre, "Dub Techno");
        assert!(!taken.genre_chosen, "nobody chose it, so a later answer may still replace it");
        assert_eq!(app.applied.len(), 1);
        assert_eq!(
            (app.applied[0].was.as_str(), app.applied[0].now.as_str()),
            ("Techno", "Dub Techno")
        );
        assert_eq!(app.genre_questions.iter().map(|q| q.id).collect::<Vec<_>>(), [unsure]);
    }

    #[test]
    fn a_threshold_never_overrules_a_genre_somebody_chose() {
        let mut app = window("genre-chosen");
        app.config.genre_auto = Some(0.1);
        let a = track(&mut app, "a");
        let chosen = app.library.get_mut(a).unwrap();
        chosen.genre = "Techno".into();
        chosen.genre_chosen = true;
        app.hear_genre(a, "Dub Techno", 0.99, "Techno");
        assert_eq!(app.library.get(a).unwrap().genre, "Techno");
        assert!(app.applied.is_empty());
    }

    #[test]
    fn a_match_applied_by_the_threshold_is_listed_with_what_the_track_had() {
        let mut app = window("match-auto");
        app.config.autotag_score = 0.9;
        let a = track(&mut app, "a");
        app.consider(
            a,
            crate::identify::Match {
                score: 0.97,
                artist: "Batu".into(),
                title: "Marrow".into(),
                recording_mbid: "x".into(),
                ..Default::default()
            },
        );
        assert_eq!(app.applied.len(), 1, "{:?}", app.questions);
        assert_eq!(app.applied[0].kind, Kind::Match);
    }

    #[test]
    fn settings_turns_a_genre_threshold_on_at_the_cut_shown_and_off_again() {
        let mut harness = Harness::new_ui_state(
            |ui, app: &mut App| {
                app.threshold_settings(ui);
            },
            window("settings"),
        );
        harness.run();
        harness.get_by_label("Genres").click();
        harness.run();
        assert_eq!(harness.state().config.genre_auto, Some(FIRST_CUT));
        harness.get_by_label("Genres").click();
        harness.run();
        assert_eq!(harness.state().config.genre_auto, None);
    }

    /// A match as sure as AcoustID gets, for a track with no names: the case
    /// a threshold would take.
    fn certain(app: &mut App, id: u32) {
        app.consider(
            id,
            crate::identify::Match {
                score: 1.0,
                artist: "Batu".into(),
                title: "Marrow".into(),
                recording_mbid: "x".into(),
                ..Default::default()
            },
        );
    }

    #[test]
    fn out_of_the_box_even_a_certain_match_waits_to_be_asked_about() {
        let mut app = window("match-default");
        let a = track(&mut app, "a");
        certain(&mut app, a);
        assert!(app.applied.is_empty());
        assert_eq!(app.questions.len(), 1);
        assert_eq!(app.library.get(a).unwrap().artist, "");
    }

    #[test]
    fn ticking_matches_in_settings_applies_them_and_unticking_asks_again() {
        let mut harness = Harness::new_ui_state(
            |ui, app: &mut App| {
                app.threshold_settings(ui);
            },
            window("settings-matches"),
        );
        harness.run();
        harness.get_by_label("Matches").click();
        harness.run();
        assert_eq!(harness.state().config.autotag_score, f64::from(FIRST_CUT));
        let app = harness.state_mut();
        let a = track(app, "a");
        certain(app, a);
        assert_eq!(app.applied.len(), 1);

        harness.get_by_label("Matches").click();
        harness.run();
        let app = harness.state_mut();
        let b = track(app, "b");
        certain(app, b);
        assert_eq!(app.applied.len(), 1, "unticked, a match should be asked about");
        assert_eq!(app.questions.iter().map(|q| q.id).collect::<Vec<_>>(), [b]);
    }

    #[test]
    fn the_sidebar_offers_the_inbox_with_its_count_even_when_it_is_empty() {
        let mut harness =
            Harness::new_ui_state(|ui, app: &mut App| app.sidebar(ui), window("sidebar"));
        harness.run();
        harness.get_by_label("To review").click();
        harness.run();
        assert!(harness.state().reviewing);
    }

    fn inbox(app: App) -> Harness<'static, App> {
        let mut harness = Harness::builder().with_size(egui::vec2(1000.0, 700.0)).build_state(
            |ctx, app: &mut App| {
                ctx.input_mut(|i| app.review_keys(i));
                egui::CentralPanel::default().show(ctx, |ui| app.review_pane(ui));
            },
            app,
        );
        harness.run();
        harness
    }

    #[test]
    fn space_in_the_inbox_plays_the_track_the_open_question_is_about() {
        let mut app = window("space");
        let (a, b) = (track(&mut app, "a"), track(&mut app, "b"));
        ask_match(&mut app, a, 0.95);
        ask_match(&mut app, b, 0.7);
        app.reviewing = true;
        app.review_focus = Some((Kind::Match, b));
        let mut harness = inbox(app);
        harness.key_press(egui::Key::Space);
        harness.run();
        let app = harness.state();
        assert!(matches!(app.pending.as_slice(), [Pending::TogglePlayback(id)] if *id == b));
        assert_eq!(app.questions.len(), 2, "playing a track should answer nothing");
    }

    #[test]
    fn every_question_has_a_play_button_and_without_audio_out_it_cannot_be_pressed() {
        let mut app = window("play-buttons");
        let (a, b) = (track(&mut app, "a"), track(&mut app, "b"));
        ask_match(&mut app, a, 0.95);
        app.hear_genre(b, "Dub Techno", 0.4, "Techno");
        app.reviewing = true;
        let harness = inbox(app);
        use egui_kittest::kittest::NodeT;
        let buttons: Vec<_> = harness.query_all_by_label("\u{25B6}").collect();
        assert_eq!(buttons.len(), 2, "one per question, closed or open");
        assert!(harness.state().player.is_none(), "the tests run with no audio device");
        assert!(buttons.iter().all(|b| b.accesskit_node().is_disabled()));
    }

    /// Opens the editor over the open question, has the fields say what
    /// `typing` makes them, and saves.
    fn type_over(harness: &mut Harness<'static, App>, typing: impl FnOnce(&mut ReviewEdit)) {
        harness.get_by_label("Edit\u{2026}").click();
        harness.run();
        typing(harness.state_mut().review_edit.as_mut().expect("the editor did not open"));
        harness.run();
        harness.get_by_label("Save").click();
        harness.run();
        harness.state_mut().apply_pending(&egui::Context::default());
        harness.run();
    }

    #[test]
    fn names_typed_over_a_match_are_kept_and_the_match_is_not_asked_again() {
        let mut app = window("typed-match");
        let a = track(&mut app, "a");
        ask_match(&mut app, a, 0.8);
        app.reviewing = true;
        let mut harness = inbox(app);
        type_over(&mut harness, |edit| {
            edit.names.names.artist = "Objekt".into();
            edit.names.names.title = "Ganzfeld".into();
        });
        let app = harness.state();
        assert!(app.questions.is_empty(), "typing the names should have answered the match");
        let track = app.library.get(a).unwrap();
        assert_eq!((track.artist.as_str(), track.title.as_str()), ("Objekt", "Ganzfeld"));
        assert!(track.from_tags, "typed names are somebody's answer, not a guess");
    }

    #[test]
    fn a_genre_typed_over_a_genre_question_is_the_chosen_genre() {
        let mut app = window("typed-genre");
        let a = track(&mut app, "a");
        app.hear_genre(a, "Dub Techno", 0.4, "Techno");
        app.reviewing = true;
        let mut harness = inbox(app);
        type_over(&mut harness, |edit| edit.genre = "Electro".into());
        let app = harness.state();
        assert!(app.genre_questions.is_empty());
        let track = app.library.get(a).unwrap();
        assert_eq!((track.genre.as_str(), track.genre_chosen), ("Electro", true));
        assert_eq!(track.genre_confidence, 0.0, "a typed genre is nobody's guess");
    }

    #[test]
    fn a_genre_question_answered_by_typing_only_names_keeps_the_files_genre() {
        let mut app = window("typed-names-over-genre");
        let a = track(&mut app, "a");
        app.hear_genre(a, "Dub Techno", 0.4, "Techno");
        app.reviewing = true;
        let mut harness = inbox(app);
        type_over(&mut harness, |edit| edit.names.names.title = "Ganzfeld".into());
        let app = harness.state();
        assert!(app.genre_questions.is_empty());
        let track = app.library.get(a).unwrap();
        assert_eq!(track.title, "Ganzfeld");
        assert_eq!(track.genre, "Techno", "keeping should take the file's, as K does");
    }

    #[test]
    fn cancelling_the_editor_changes_nothing_and_leaves_the_question() {
        let mut app = window("typed-cancel");
        let a = track(&mut app, "a");
        ask_match(&mut app, a, 0.8);
        app.reviewing = true;
        let title = app.library.get(a).unwrap().title.clone();
        let mut harness = inbox(app);
        harness.get_by_label("Edit\u{2026}").click();
        harness.run();
        harness.state_mut().review_edit.as_mut().unwrap().names.names.title = "Nope".into();
        harness.run();
        harness.get_by_label("Cancel").click();
        harness.run();
        let app = harness.state();
        assert!(app.review_edit.is_none());
        assert!(app.pending.is_empty());
        assert_eq!(app.questions.len(), 1);
        assert_eq!(app.library.get(a).unwrap().title, title);
    }
}
