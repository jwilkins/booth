//! Which rules the hot cues are chosen by: Booth's own, one of the others that
//! come with it, or one written in plain English. Section 13 of
//! `docs/cue-rules.md`; the reading and the placing are
//! [`booth_cli::analysis::ruleset`]'s.
//!
//! Choosing a ruleset moves nothing. It is what the next cueing goes by, and a
//! track cued already keeps its cues until somebody cues it again, because a
//! radio button that rewrote every hot cue in a collection would be a very
//! small thing to click for what it did.

use super::*;
use crate::config::CueRuleset;
use crate::library::CueMark;
use booth_cli::analysis::ruleset::{self, Rules};

/// The button that gives a track the ruleset's hot cues in place of its own,
/// and the one that takes that back.
pub(super) const REPLACE_CUES: &str = "Replace hot cues";
pub(super) const PUT_CUES_BACK: &str = "Put hot cues back";

/// A ruleset being written, or changed.
#[derive(Default)]
pub(super) struct RulesetForm {
    /// The name it was saved under, where it has been.
    was: Option<String>,
    name: String,
    text: String,
    /// Asked to be removed, and waiting on a second press: the English in it
    /// is somebody's writing, and there is no undo in Settings.
    removing: bool,
}

/// What a ruleset does to the selected track, worked out when either changes
/// rather than every frame.
pub(super) struct RulesetPreview {
    /// The text, the track, and enough of the track to notice it was analysed,
    /// had its words read or was given a cue by hand while Settings was open.
    of: (String, u32, usize, usize, usize, Vec<CueMark>),
    said: String,
}

fn dim(ui: &mut Ui, text: impl Into<String>) {
    ui.label(RichText::new(text.into()).color(theme::dim()).size(theme::SMALL));
}

fn plain(ui: &mut Ui, text: impl Into<String>) {
    ui.label(RichText::new(text.into()).color(theme::text()).size(theme::SMALL));
}

/// What a ruleset was read as, a line a rule, then what wasn't understood.
fn reading(ui: &mut Ui, read: &ruleset::Reading) {
    for line in read.rules.said() {
        plain(ui, format!("\u{2022} {line}"));
    }
    for missed in &read.missed {
        let said = match missed.words == missed.within {
            true => format!("Not understood, and left out: \u{201c}{}\u{201d}", missed.words),
            false => format!(
                "Not understood, and left out: \u{201c}{}\u{201d} in \u{201c}{}\u{201d}",
                missed.words, missed.within
            ),
        };
        ui.label(RichText::new(said).color(theme::amber()).size(theme::SMALL));
    }
}

/// A track's cues under `rules`: the markers it would have anyway, and the
/// buttons they give it, round the ones in `before` that are somebody's own.
fn cues_under(
    rules: &Rules,
    work: &CueWork,
    before: &[CueMark],
    assembled: &[CueMark],
) -> Vec<CueMark> {
    let mut cues: Vec<CueMark> = assembled.iter().filter(|cue| cue.letter == 0).cloned().collect();
    cues.extend(job::cue_marks(&rules.place(work.start, &work.beats, &work.candidates)));
    crate::library::beside_yours(before, cues, work.start)
}

/// The account of a track's buttons under a ruleset, for the cue analysis:
/// the rules as they were read, then every button and where it went.
fn account(name: &str, rules: &Rules, cues: &[CueMark], grid: &[u32]) -> Vec<String> {
    use crate::library::BEATS_PER_BAR;
    let mut said = vec![format!("by the ruleset \u{201c}{name}\u{201d}")];
    for letter in 1..=8u8 {
        let Some(cue) = cues.iter().find(|cue| cue.letter == letter) else {
            said.push(format!(
                "{}:  \u{2014} nothing for it on this record",
                char::from(b'A' + letter - 1)
            ));
            continue;
        };
        let bar = beat_in(grid, cue.time_ms)
            .map(|beat| format!(" - {}/{}", beat / BEATS_PER_BAR + 1, beat % BEATS_PER_BAR + 1))
            .unwrap_or_default();
        said.push(format!(
            "{}:  {}{bar} - {}",
            cue.name(),
            crate::config::clock(cue.time_ms),
            if cue.yours { "yours" } else { cue.label.as_str() }
        ));
    }
    said.extend(rules.said().into_iter().map(|rule| format!("rule: {rule}")));
    said
}

impl App {
    /// `assembled`, Booth's own cues for a track, as the ruleset in force has
    /// them, and the account of it — or nothing where Booth's own rules are
    /// the ones in force.
    pub(super) fn by_the_ruleset(
        &self,
        work: &CueWork,
        before: &[CueMark],
        assembled: &[CueMark],
    ) -> Option<(Vec<CueMark>, Vec<String>)> {
        let chosen = self.config.cue_rules.in_force()?;
        let rules = ruleset::read(&chosen.text).rules;
        let cues = cues_under(&rules, work, before, assembled);
        let said = account(&chosen.name, &rules, &cues, &work.beats);
        Some((cues, said))
    }

    /// Finish the cues of a track just analysed, with what the analyser does
    /// not know: the track's words, and the ruleset in force.
    ///
    /// Where the words have times, the track is cued from them. The analyser
    /// hears that there is a voice and not what it says, so its markers read
    /// "Vocal 2", and analysing a track again put those in place of the lines.
    ///
    /// Otherwise only the ruleset's buttons, and with no account written: an
    /// account is how a track says it has been cued from its words, which this
    /// isn't, and Cue from lyrics would pass over every track that had one.
    pub(super) fn recue_analyzed(&mut self, id: u32, bands: &[u8]) {
        if self.library.get(id).is_some_and(timed) {
            let drums = self.library.get(id).and_then(drum_picture);
            self.auto_cue_from(id, Some(bands), drums.as_deref());
            return;
        }
        let Some(chosen) = self.config.cue_rules.in_force() else { return };
        let Some(track) = self.library.get(id) else { return };
        let rules = ruleset::read(&chosen.text).rules;
        let drums = drum_picture(track);
        let work = cue_work(track, Some(bands), drums.as_deref());
        let cues = cues_under(&rules, &work, &track.cues, &track.cues);
        if let Some(track) = self.library.get_mut(id) {
            track.cues = cues;
        }
    }

    /// Whether a ruleset is in force and this track has hot cues it goes round:
    /// rekordbox's, or set by hand. Rule 1.7 keeps them, which leaves a
    /// ruleset nothing to do on a track rekordbox cued, and no sign of why.
    pub(super) fn ruleset_gives_way(&self, track: &Track) -> bool {
        track.cues.iter().any(|cue| cue.letter != 0 && cue.yours)
            && self.config.cue_rules.in_force().is_some()
    }

    /// Say so, once an analysis has kept them.
    pub(super) fn say_the_ruleset_gave_way(&mut self, id: u32) {
        let Some(track) = self.library.get(id) else { return };
        if !self.ruleset_gives_way(track) {
            return;
        }
        let kept = track.cues.iter().filter(|cue| cue.letter != 0 && cue.yours).count();
        self.note(
            format!(
                "Kept {} from rekordbox or set by hand. {REPLACE_CUES} puts the ruleset's there.",
                plural(kept, "hot cue")
            ),
            theme::amber(),
        );
    }

    /// Put the ruleset's hot cues on a track in place of the ones it has,
    /// somebody's own included. Only ever on being asked to, and
    /// [`Self::put_cues_back`] undoes it.
    ///
    /// The memory cues stay: a ruleset has no say in them (rule 13.1).
    pub(super) fn replace_hot_cues(&mut self, id: u32) {
        let Some(track) = self.library.get(id) else { return };
        let Some(chosen) = self.config.cue_rules.in_force() else { return };
        let bands = crate::library::cached_waveform(id, &track.sources());
        let work = cue_work(track, bands.as_deref(), drum_picture(track).as_deref());
        let markers: Vec<CueMark> =
            track.cues.iter().filter(|cue| cue.letter == 0).cloned().collect();
        let cues = cues_under(&ruleset::read(&chosen.text).rules, &work, &markers, &markers);
        // Taking eight cues away to put none there is not what was asked for.
        if cues.iter().all(|cue| cue.letter == 0) {
            self.note(
                "The ruleset has nowhere to put a hot cue on this track, so its cues stay. \
                 Re-analyse finds its phrases.",
                theme::amber(),
            );
            return;
        }
        let Some(track) = self.library.get_mut(id) else { return };
        let had = (std::mem::replace(&mut track.cues, cues), track.from_rekordbox.cues);
        // Or the next analysis would keep these as rekordbox's.
        track.from_rekordbox.cues = false;
        self.replaced_cues = Some((id, had.0, had.1));
        self.prep_changed(id);
    }

    /// Undo [`Self::replace_hot_cues`], for the track it was last done to.
    pub(super) fn put_cues_back(&mut self) {
        let Some((id, cues, kept)) = self.replaced_cues.take() else { return };
        let Some(track) = self.library.get_mut(id) else { return };
        track.cues = cues;
        track.from_rekordbox.cues = kept;
        self.prep_changed(id);
    }

    /// Where a ruleset would put the buttons on the selected track.
    fn ruleset_preview(&mut self, text: &str) -> Option<String> {
        let track = self.library.get(self.selected?)?;
        let yours = track.cues.iter().filter(|cue| cue.yours).cloned().collect();
        let of = (
            text.to_string(),
            track.id,
            track.beats,
            track.phrases.len(),
            track.lyrics.len(),
            yours,
        );
        if let Some(have) = self.ruleset_previews.iter().find(|have| have.of == of) {
            return Some(have.said.clone());
        }
        let bands = crate::library::cached_waveform(track.id, &track.sources());
        let work = cue_work(track, bands.as_deref(), drum_picture(track).as_deref());
        let mut cues = cues_under(&ruleset::read(text).rules, &work, &track.cues, &[]);
        cues.retain(|cue| cue.letter != 0);
        cues.sort_by_key(|cue| cue.letter);
        let title = track.display_title();
        let said = match cues.is_empty() {
            true => format!("On {title}: no hot cues."),
            false => {
                let each: Vec<String> = cues
                    .iter()
                    .map(|cue| {
                        format!(
                            "{} {} {}",
                            cue.name(),
                            crate::config::clock(cue.time_ms),
                            cue.label
                        )
                    })
                    .collect();
                format!("On {title}: {}", each.join("  \u{b7}  "))
            }
        };
        // One for the ruleset in force and one for the one being written.
        if self.ruleset_previews.len() > 1 {
            self.ruleset_previews.remove(0);
        }
        self.ruleset_previews.push(RulesetPreview { of, said: said.clone() });
        Some(said)
    }

    /// The Hot cues section of Settings. Returns whether a setting changed.
    pub(super) fn ruleset_settings(&mut self, ui: &mut Ui) -> bool {
        let mut changed = false;
        dim(
            ui,
            "How the eight hot cues are chosen. Changing this moves nothing by itself: it is \
             what the next analysis, Cue from lyrics or Cue from vocals goes by, and those \
             replace the cues Booth placed. Cues you set stay. To go over tracks already cued, \
             pick Redo all beside Cue from lyrics. The memory cues are the same whichever is chosen.",
        );
        ui.add_space(4.0);

        let in_force = self.config.cue_rules.in_force().map(|chosen| chosen.name);
        let own = in_force.is_none();
        if ui
            .radio(own, ruleset::BOOTHS_OWN)
            .on_hover_text("Cue from what is sung and where the energy goes.")
            .clicked()
            && !own
        {
            self.config.cue_rules.chosen.clear();
            changed = true;
        }
        ui.indent("booth's own rules", |ui| {
            egui::CollapsingHeader::new(
                RichText::new("The rules").color(theme::dim()).size(theme::SMALL),
            )
            .id_salt("booth's own rules")
            .default_open(own)
            .show(ui, |ui| {
                for rule in ruleset::BOOTHS_OWN_RULES {
                    plain(ui, format!("\u{2022} {rule}"));
                }
            });
        });

        let mut edit = None;
        for (set, theirs) in self.config.cue_rules.all() {
            ui.add_space(4.0);
            let on = in_force.as_deref() == Some(set.name.as_str());
            ui.horizontal(|ui| {
                if ui
                    .radio(on, &set.name)
                    .on_hover_text("Choose the hot cues by this ruleset from now on.")
                    .clicked()
                    && !on
                {
                    self.config.cue_rules.chosen = set.name.clone();
                    changed = true;
                }
                if theirs
                    && ui
                        .small_button("Edit")
                        .on_hover_text("Change what this ruleset says, rename it or remove it.")
                        .clicked()
                {
                    edit = Some(set.clone());
                }
            });
            ui.indent(("ruleset", &set.name), |ui| {
                dim(ui, format!("\u{201c}{}\u{201d}", set.text.trim()));
                egui::CollapsingHeader::new(
                    RichText::new("How Booth reads it").color(theme::dim()).size(theme::SMALL),
                )
                .id_salt(("reading", &set.name))
                .default_open(on)
                .show(ui, |ui| reading(ui, &ruleset::read(&set.text)));
                if on {
                    if let Some(said) = self.ruleset_preview(&set.text) {
                        dim(ui, said);
                    }
                }
            });
        }
        if let Some(set) = edit {
            self.ruleset_form = Some(RulesetForm {
                was: Some(set.name.clone()),
                name: set.name,
                text: set.text,
                removing: false,
            });
        }

        ui.add_space(6.0);
        match self.ruleset_form.take() {
            Some(form) => changed |= self.ruleset_form(ui, form),
            None => {
                if ui
                    .button("Add a ruleset\u{2026}")
                    .on_hover_text("Write your own rules for the hot cues, in plain English.")
                    .clicked()
                {
                    self.ruleset_form = Some(RulesetForm::default());
                }
            }
        }
        changed
    }

    /// The boxes a ruleset is written in, with what Booth makes of it under
    /// them as it is typed. Puts the form back unless it is finished with.
    fn ruleset_form(&mut self, ui: &mut Ui, mut form: RulesetForm) -> bool {
        let mut changed = false;
        let mut keep = true;
        ui.add(
            egui::TextEdit::singleline(&mut form.name)
                .desired_width(ui.available_width())
                .hint_text("A name for it"),
        )
        .on_hover_text("What the ruleset is called in the list above.");
        ui.add(
            egui::TextEdit::multiline(&mut form.text)
                .desired_width(ui.available_width())
                .desired_rows(4)
                .hint_text(
                    "Put A on the main drop and B on the main break. C goes 8 bars before the \
                     second drop. H is a 4 bar loop on the last phrase. Fill the rest with \
                     phrases, but skip the intro.",
                ),
        )
        .on_hover_text("Where each hot cue goes, in plain English.");
        dim(
            ui,
            "Booth knows phrases, intros, builds, drops, breaks, outros, the hook, vocals and \
             the longest instrumental stretch; first, second, last, main, longest and each; so \
             many bars before or after; every so many bars; loops; and a second choice after \
             \u{201c}otherwise\u{201d}. It is read on this computer, and nothing is sent \
             anywhere.",
        );

        let name = form.name.trim().to_string();
        let read = ruleset::read(&form.text);
        let taken = self.config.cue_rules.taken(&name, form.was.as_deref());
        if !form.text.trim().is_empty() {
            ui.add_space(4.0);
            dim(ui, "How Booth reads it:");
            reading(ui, &read);
            if read.rules.is_empty() {
                ui.label(
                    RichText::new("Nothing here says where a hot cue goes yet.")
                        .color(theme::amber())
                        .size(theme::SMALL),
                );
            } else if let Some(said) = self.ruleset_preview(&form.text) {
                dim(ui, said);
            }
        }
        if taken {
            ui.label(
                RichText::new("There is a ruleset with that name already.")
                    .color(theme::amber())
                    .size(theme::SMALL),
            );
        }
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            let ready = !name.is_empty() && !taken && !read.rules.is_empty();
            if ui
                .add_enabled(ready, egui::Button::new("Save ruleset"))
                .on_hover_text("Keep it in the list, without changing which one is used.")
                .on_disabled_hover_text(
                    "It needs a name of its own, and at least one rule that says where a hot \
                     cue goes.",
                )
                .clicked()
            {
                let set = CueRuleset { name: name.clone(), text: form.text.trim().to_string() };
                self.config.cue_rules.keep(set, form.was.as_deref());
                changed = true;
                keep = false;
            }
            if ui.button("Cancel").on_hover_text("Leave the rulesets as they were.").clicked() {
                keep = false;
            }
            let Some(was) = form.was.clone() else { return };
            if !form.removing {
                form.removing = ui
                    .button("Remove\u{2026}")
                    .on_hover_text("Take this ruleset out of the list. Asks first.")
                    .clicked();
            } else if ui
                .button(
                    RichText::new(format!("Remove \u{201c}{was}\u{201d}")).color(theme::alert()),
                )
                .on_hover_text("Remove it for good. Cues it has set stay where they are.")
                .clicked()
            {
                self.config.cue_rules.remove(&was);
                changed = true;
                keep = false;
            }
        });
        if keep {
            self.ruleset_form = Some(form);
        }
        changed
    }
}
