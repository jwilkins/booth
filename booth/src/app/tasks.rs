//! The work going on in the background, as the query bar shows it.
//!
//! Long jobs have always run off the window's thread and been reported in one
//! line at the right of the bar. Two things were missing. What is queued
//! behind the running job could only be counted, not seen or taken back; and
//! when a job finished, the line simply went back to "9 showing", so whatever
//! the job had come back with — forty questions, a dozen matches applied — was
//! found later by accident. This adds a list of what is queued, each removable,
//! and a line after a job ends that says what it left and links to it.

use super::*;

/// How long the line about a finished job stays up.
///
/// Long enough to be read by somebody who looked away while it ran, short
/// enough that the bar is not still talking about the job before last.
const SAID_FOR: std::time::Duration = std::time::Duration::from_secs(45);

/// What a job left behind, said once it ends.
pub(super) struct Finished {
    pub name: &'static str,
    pub asked: usize,
    pub applied: usize,
    pub at: std::time::Instant,
}

impl Finished {
    pub(super) fn sentence(&self) -> String {
        let mut said = format!("{} finished", capitalised(self.name));
        let mut parts = Vec::new();
        if self.applied > 0 {
            parts.push(format!("{} applied", self.applied));
        }
        if self.asked > 0 {
            parts.push(format!("{} to review", self.asked));
        }
        if !parts.is_empty() {
            said.push_str(": ");
            said.push_str(&parts.join(", "));
        }
        said
    }
}

fn capitalised(name: &str) -> String {
    let mut chars = name.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => String::new(),
    }
}

impl App {
    /// Note where the inbox stood when a background job began, so what it
    /// added can be said when it ends.
    pub(super) fn job_began(&mut self) {
        self.began_with = (self.review_count(), self.applied.len());
    }

    pub(super) fn job_ended(&mut self, name: &'static str) {
        let (asked, applied) = self.began_with;
        self.finished = Some(Finished {
            name,
            asked: self.review_count().saturating_sub(asked),
            applied: self.applied.len().saturating_sub(applied),
            at: std::time::Instant::now(),
        });
    }

    /// The running job, as a button that opens the list of what is queued.
    pub(super) fn tasks_button(&mut self, ui: &mut Ui, text: String) {
        let waiting: Vec<&'static str> = self.queued.iter().map(Job::name).collect();
        let mut drop = None;
        ui.menu_button(RichText::new(text).font(theme::mono(11.5)).color(theme::amber()), |ui| {
            ui.set_min_width(260.0);
            ui.label(
                RichText::new("Booth stays usable while these run. Anything they find to ask about waits in To review.")
                    .color(theme::dim())
                    .size(theme::SMALL),
            );
            ui.add_space(4.0);
            if let Some(runner) = &self.runner {
                ui.label(RichText::new(format!("Now: {}", runner.name)).color(theme::text()));
            }
            if waiting.is_empty() {
                ui.label(RichText::new("Nothing waiting after it.").color(theme::dim()).size(theme::SMALL));
            }
            for (at, name) in waiting.iter().enumerate() {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(format!("Then: {name}")).color(theme::text()));
                    if ui
                        .small_button("Remove")
                        .on_hover_text("Takes it out of the queue. Nothing of it has started.")
                        .clicked()
                    {
                        drop = Some(at);
                    }
                });
            }
        })
        .response
        .on_hover_text("What is running and what is waiting");
        if let Some(at) = drop {
            if let Some(job) = self.queued.remove(at) {
                crate::info!("took {} out of the queue", job.name());
            }
        }
    }

    /// The line about the job that just ended, while it is still worth
    /// saying. Returns whether it drew anything.
    pub(super) fn finished_line(&mut self, ui: &mut Ui) -> bool {
        let Some(finished) = &self.finished else { return false };
        if finished.at.elapsed() > SAID_FOR {
            self.finished = None;
            return false;
        }
        let asked = finished.asked;
        let sentence = finished.sentence();
        // Kept repainting so the line goes when its time is up, rather than
        // whenever the mouse next moves.
        ui.ctx().request_repaint_after(std::time::Duration::from_secs(1));
        if asked > 0
            && !self.reviewing
            && ui
                .small_button("Review")
                .on_hover_text("Open To review, where what the job asked about is waiting")
                .clicked()
        {
            self.reviewing = true;
            self.finished = None;
        }
        ui.label(RichText::new(sentence).font(theme::mono(11.5)).color(theme::go()));
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn finished(asked: usize, applied: usize) -> String {
        Finished { name: "identifying", asked, applied, at: std::time::Instant::now() }.sentence()
    }

    #[test]
    fn a_finished_job_says_what_it_applied_and_what_it_left_to_review() {
        assert_eq!(finished(3, 6), "Identifying finished: 6 applied, 3 to review");
    }

    #[test]
    fn a_job_that_left_nothing_says_only_that_it_finished() {
        assert_eq!(finished(0, 0), "Identifying finished");
    }
}
