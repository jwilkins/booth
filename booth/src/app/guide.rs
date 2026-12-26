//! The line above the list that says what to do next.
//!
//! The batch row offers every step there is, each as one button among seven,
//! and leaves the order to whoever is looking at it. Somebody who has just
//! brought five hundred records across does not know that the thing standing
//! between them and a working drive is twelve files a CDJ will refuse, or that
//! the fingerprint lookup came back with forty questions. This says which one
//! thing would help most now, with the button for it, and what follows.
//!
//! It only points. Every button here does what the button it stands in for
//! does, through the same call, and nothing on this line changes anything on
//! its own.

use super::*;

/// One thing worth doing, most useful first.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Step {
    /// Tracks a player will not load or play.
    /// How many need attention, and how many of those a player will not open.
    Fix(usize, usize),
    /// Questions waiting in the inbox.
    Review(usize),
    /// Tracks with no grid, key or cues yet. `busy` when work is already
    /// running, which this step is then a report of rather than an offer.
    Analyse { tracks: usize, busy: bool },
    /// Tracks the drive is still missing.
    Sync { tracks: usize, drive: String },
}

/// What is worth doing, in the order it is worth doing it.
///
/// Broken first, because a track a CDJ refuses is the one failure that shows
/// up in the booth rather than at home. Then the questions, because a
/// yes or a no is a few seconds each and every one answered is a track named
/// right on the drive. Then analysis, which is long and goes on in the
/// background. Then the drive, last because it is what everything else was
/// for: writing it before the rest is writing tracks that are not ready.
pub(super) fn steps(
    attention: usize,
    unplayable: usize,
    waiting: usize,
    unprepared: usize,
    busy: bool,
    to_add: usize,
    drive: Option<&str>,
) -> Vec<Step> {
    let mut steps = Vec::new();
    if attention > 0 {
        steps.push(Step::Fix(attention, unplayable));
    }
    if waiting > 0 {
        steps.push(Step::Review(waiting));
    }
    if unprepared > 0 {
        steps.push(Step::Analyse { tracks: unprepared, busy });
    }
    if let (Some(drive), true) = (drive, to_add > 0) {
        steps.push(Step::Sync { tracks: to_add, drive: drive.to_string() });
    }
    steps
}

impl Step {
    /// The sentence for when this is the thing to do.
    fn sentence(&self) -> String {
        match self {
            // Most of what needs attention plays: a guessed tempo, no grid.
            // Only a file no player will open is said to not play.
            Step::Fix(n, unplayable) => {
                let need = if *n == 1 { "needs" } else { "need" };
                match unplayable {
                    0 => format!("{} {need} attention.", plural_tracks(*n)),
                    all if all == n => format!("{} will not play on a CDJ.", plural_tracks(*n)),
                    some => format!(
                        "{} {need} attention, and {some} will not play on a CDJ.",
                        plural_tracks(*n)
                    ),
                }
            }
            Step::Review(n) => format!(
                "{} {} waiting for a yes or a no.",
                plural(*n, "suggestion"),
                if *n == 1 { "is" } else { "are" }
            ),
            Step::Analyse { tracks, busy: false } => {
                format!("{} have no grid, key or cues yet.", plural_tracks(*tracks))
            }
            Step::Analyse { tracks, busy: true } => format!(
                "{} still to analyse. Booth is working on them in the background.",
                plural_tracks(*tracks)
            ),
            Step::Sync { tracks, drive } => {
                format!("{} not on {drive} yet.", plural_tracks(*tracks))
            }
        }
    }

    /// The same, short, for the "then" that follows.
    fn short(&self) -> String {
        match self {
            Step::Fix(n, _) => format!("fix {}", plural_tracks(*n)),
            Step::Review(n) => format!("review {}", plural(*n, "suggestion")),
            Step::Analyse { tracks, .. } => format!("analyse {}", plural_tracks(*tracks)),
            Step::Sync { tracks, drive } => format!("sync {} to {drive}", plural_tracks(*tracks)),
        }
    }

    /// What the button says, where there is one.
    fn button(&self) -> Option<&'static str> {
        match self {
            Step::Fix(..) => Some("Show them"),
            Step::Review(_) => Some("Review"),
            Step::Analyse { busy: false, .. } => Some("Analyse them"),
            Step::Analyse { busy: true, .. } => None,
            Step::Sync { .. } => Some("Open sync"),
        }
    }
}

fn plural_tracks(n: usize) -> String {
    plural(n, "track")
}

impl App {
    fn guide_steps(&self) -> Vec<Step> {
        let drive = self.library.drives.get(self.drive).map(|d| d.label.as_str());
        let mut steps = steps(
            self.own_tracks().filter(|t| t.needs_attention().is_some()).count(),
            self.own_tracks().filter(|t| t.incompatibility().is_some()).count(),
            self.review_count(),
            self.own_tracks().filter(|t| t.unprepared()).count(),
            self.analysing(),
            self.plan.add.len(),
            drive,
        );
        // Already looking at it, so pointing at it is noise.
        if self.reviewing {
            steps.retain(|step| !matches!(step, Step::Review(_)));
        }
        steps
    }

    /// Whether an analysis is running or waiting its turn.
    fn analysing(&self) -> bool {
        self.working.iter().any(|w| matches!(w.runner.name, "analysing"))
            || self.queued.iter().any(|job| matches!(job, Job::Analyze { .. }))
    }

    /// The line itself.
    pub(super) fn guide(&mut self, ui: &mut Ui) {
        let steps = self.guide_steps();
        let Some(first) = steps.first().cloned() else { return };
        ui.horizontal(|ui| {
            ui.label(RichText::new("Next").color(theme::amber()).strong());
            ui.label(RichText::new(first.sentence()).color(theme::text()));
            if let Some(label) = first.button() {
                if ui
                    .add(egui::Button::new(RichText::new(label).strong()))
                    .on_hover_text("Does what the same button elsewhere in the window does")
                    .clicked()
                {
                    self.take_step(&first);
                }
            }
            let then: Vec<String> = steps.iter().skip(1).take(2).map(Step::short).collect();
            if !then.is_empty() {
                ui.label(
                    RichText::new(format!("then {}", then.join(", then ")))
                        .color(theme::dim())
                        .size(theme::SMALL),
                );
            }
        });
        ui.add_space(2.0);
    }

    fn take_step(&mut self, step: &Step) {
        match step {
            Step::Fix(..) => {
                self.reviewing = false;
                self.view = View::Attention;
                self.rebuild();
            }
            Step::Review(_) => self.reviewing = true,
            Step::Analyse { .. } => {
                let ids: Vec<u32> =
                    self.own_tracks().filter(|t| !t.analyzed).map(|t| t.id).collect();
                self.reviewing = false;
                self.view = View::Unprepared;
                self.rebuild();
                self.analyze_tracks(&ids);
            }
            Step::Sync { .. } => {
                self.examine_drive();
                self.sheet = true;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_track_that_will_not_play_comes_before_everything_else() {
        let found = steps(2, 1, 5, 9, false, 9, Some("TRANSCEND"));
        assert_eq!(found[0], Step::Fix(2, 1));
        assert_eq!(found.len(), 4);
    }

    #[test]
    fn a_track_that_plays_is_not_said_to_be_one_that_will_not() {
        assert_eq!(Step::Fix(3, 0).sentence(), "3 tracks need attention.");
        assert_eq!(Step::Fix(1, 0).sentence(), "1 track needs attention.");
        assert_eq!(
            Step::Fix(3, 1).sentence(),
            "3 tracks need attention, and 1 will not play on a CDJ."
        );
        assert_eq!(Step::Fix(2, 2).sentence(), "2 tracks will not play on a CDJ.");
    }

    #[test]
    fn the_drive_comes_last_because_writing_it_early_writes_tracks_that_are_not_ready() {
        let found = steps(0, 0, 3, 4, false, 9, Some("TRANSCEND"));
        assert!(matches!(found.last(), Some(Step::Sync { tracks: 9, .. })));
    }

    #[test]
    fn with_no_drive_set_up_there_is_nothing_to_sync_to() {
        assert!(steps(0, 0, 0, 0, false, 9, None).is_empty());
    }

    #[test]
    fn analysis_already_running_is_reported_and_not_offered_again() {
        let found = steps(0, 0, 0, 4, true, 0, None);
        assert_eq!(found, [Step::Analyse { tracks: 4, busy: true }]);
        assert_eq!(found[0].button(), None);
    }

    #[test]
    fn a_collection_with_nothing_to_do_gets_no_line_at_all() {
        assert!(steps(0, 0, 0, 0, false, 0, Some("TRANSCEND")).is_empty());
    }
}
