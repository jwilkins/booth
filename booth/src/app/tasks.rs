//! The work going on in the background, as the query bar shows it.
//!
//! Long jobs have always run off the window's thread and been reported in one
//! line at the right of the bar. Two things were missing. What is queued
//! behind the running job could only be counted, not seen or taken back; and
//! when a job finished, the line simply went back to "9 showing", so whatever
//! the job had come back with — forty questions, a dozen matches applied — was
//! found later by accident. This adds a list of what is queued, each removable,
//! and a line after a job ends that says what it left and links to it.
//!
//! Since the work was split into queues (see [`Queue`]) several jobs run at
//! once. The bar headlines the one that has been going longest, says how many
//! more are running and waiting, and the list beneath it has every one, each
//! stoppable or removable on its own.

use super::*;

/// How long the line about a finished job stays up.
///
/// Long enough to be read by somebody who looked away while it ran, short
/// enough that the bar is not still talking about the job before last.
const SAID_FOR: std::time::Duration = std::time::Duration::from_secs(45);

/// A background job a worker has in hand.
pub(super) struct Working {
    pub runner: Runner,
    /// What it reads and writes, which a job waiting to start is held to.
    pub claims: job::Claims,
    /// How many threads it was started with.
    pub threads: usize,
    /// Those over an even share: see [`crate::telemetry::Ended::spread`].
    pub spread: f64,
    /// Whether it was started on cores the long workers left idle, rather
    /// than by one of them: see [`Job::fits`].
    pub extra: bool,
    pub started: std::time::Instant,
    /// How long it waited for a worker, for the performance numbers.
    pub waited: std::time::Duration,
    /// Seconds of other jobs in its queue while it ran, summed: divided by
    /// the time it ran, how many it shared its queue with on average. See
    /// [`crate::telemetry::Ended::company`].
    pub company: f64,
    /// Files done of files in all.
    pub progress: (usize, usize),
    /// How far into the file in hand, for work slow enough that finishing it
    /// is not soon enough to report.
    pub step: Option<u8>,
    /// The inbox's count, the automatic answers' count and the count of
    /// things found already right when it began, so what it added can be
    /// said when it ends.
    ///
    /// With other jobs running beside it, what they added in the meantime is
    /// counted as well. Said as it is rather than attributed answer by answer,
    /// which would mean every update carrying the job it came from for a line
    /// that is up for forty-five seconds.
    pub began_with: Tallies,
    /// The tracks it is rendering stems for, when it is a separation.
    pub separating: Vec<u32>,
    /// Whether it is a check of the collection, whose report is sorted when
    /// it ends.
    pub verifies: bool,
    /// Which opening of **Update tags** it is reading files for, if it is.
    pub reads_tags: Option<u64>,
}

impl Working {
    /// What it is doing, as far as it has got, for the bar and the list.
    pub(super) fn line(&self) -> String {
        let (done, total) = self.progress;
        let mut text = match total > 0 {
            true => format!("{} {done}/{total}", self.runner.name),
            false => self.runner.name.to_string(),
        };
        // Minutes a track means the count alone sits still long enough to
        // look stuck, so how far into the one in hand goes beside it.
        if let Some(percent) = self.step {
            text.push_str(&format!(" · {percent}%"));
        }
        text
    }
}

/// What a queue is called where the list says which a job is in.
pub(super) fn queue_name(queue: Queue) -> &'static str {
    crate::telemetry::queue_name(queue)
}

/// The counts a job is measured by, taken as it starts and as it ends.
#[derive(Copy, Clone, Debug, Default)]
pub(super) struct Tallies {
    pub asked: usize,
    pub hidden: usize,
    pub applied: usize,
    pub confirmed: usize,
}

/// What a job left behind, said once it ends.
pub(super) struct Finished {
    pub name: &'static str,
    pub asked: usize,
    /// Asked about, and under the minimum somebody set for being shown.
    pub hidden: usize,
    pub applied: usize,
    /// Checked and found already right: nothing to apply or ask, but not
    /// nothing done.
    pub confirmed: usize,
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
        if self.hidden > 0 {
            parts.push(format!("{} too unsure to show", self.hidden));
        }
        if self.confirmed > 0 {
            parts.push(format!("{} already right", self.confirmed));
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
    pub(super) fn tallies(&self) -> Tallies {
        Tallies {
            asked: self.review_count(),
            hidden: self.hidden_count(),
            applied: self.applied.len(),
            confirmed: self.confirmed,
        }
    }

    pub(super) fn job_ended(&mut self, name: &'static str, began_with: Tallies) {
        let now = self.tallies();
        self.finished = Some(Finished {
            name,
            asked: now.asked.saturating_sub(began_with.asked),
            hidden: now.hidden.saturating_sub(began_with.hidden),
            applied: now.applied.saturating_sub(began_with.applied),
            confirmed: now.confirmed.saturating_sub(began_with.confirmed),
            at: std::time::Instant::now(),
        });
    }

    /// The bar's line for the background work, right-aligned: the job that
    /// has been going longest, how many more are running, how many wait.
    pub(super) fn working_line(&self) -> Option<String> {
        let first = self.working.first()?;
        let mut text = format!("{} {}", theme::SPINNER, first.line());
        if self.working.len() > 1 {
            text.push_str(&format!(" · {} more running", self.working.len() - 1));
        }
        // Work asked for meanwhile is queued rather than refused, so the
        // queue is worth seeing the length of.
        if !self.queued.is_empty() {
            text.push_str(&format!(" · {} waiting", self.queued.len()));
        }
        Some(text)
    }

    /// Stop everything running. What is waiting stays, as it always has: it
    /// starts as the workers come free, and has its own Remove.
    pub(super) fn stop_working(&self) {
        for work in &self.working {
            work.runner.cancel();
        }
    }

    /// The running jobs, as a button that opens the list of every one and of
    /// what is queued.
    pub(super) fn tasks_button(&mut self, ui: &mut Ui, text: String) {
        let waiting: Vec<(&'static str, Queue)> =
            self.queued.iter().map(|job| (job.name(), job.queue())).collect();
        let mut drop = None;
        let mut open_performance = false;
        ui.menu_button(RichText::new(text).font(theme::mono(11.5)).color(theme::amber()), |ui| {
            ui.set_min_width(300.0);
            ui.label(
                RichText::new(
                    "Booth stays usable while these run. Quick work has workers of its own and \
                     goes first, so it never waits behind an analysis or a stem render. \
                     Anything they find to ask about waits in To review.",
                )
                .color(theme::dim())
                .size(theme::SMALL),
            );
            ui.add_space(4.0);
            for work in &self.working {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(format!("Now: {}", work.line())).color(theme::text()));
                    ui.label(
                        RichText::new(queue_name(work.runner.queue))
                            .color(theme::dim())
                            .size(theme::SMALL),
                    );
                    if ui
                        .small_button("Stop")
                        .on_hover_text("Stops this one. What it has finished stays.")
                        .clicked()
                    {
                        work.runner.cancel();
                    }
                });
            }
            if waiting.is_empty() {
                ui.label(RichText::new("Nothing waiting.").color(theme::dim()).size(theme::SMALL));
            }
            for (at, (name, queue)) in waiting.iter().enumerate() {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(format!("Then: {name}")).color(theme::text()));
                    ui.label(
                        RichText::new(queue_name(*queue)).color(theme::dim()).size(theme::SMALL),
                    );
                    if ui
                        .small_button("Remove")
                        .on_hover_text("Takes it out of the queue. Nothing of it has started.")
                        .clicked()
                    {
                        drop = Some(at);
                    }
                });
            }
            ui.add_space(4.0);
            open_performance |= ui
                .small_button("Performance\u{2026}")
                .on_hover_text(
                    "How long these have been waiting and running, and how many run at once",
                )
                .clicked();
        })
        .response
        .on_hover_text("What is running and what is waiting");
        if open_performance {
            self.performance = true;
        }
        if let Some(at) = drop {
            if let Some((job, _)) = self.take_queued(at) {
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
        said(asked, applied, 0)
    }

    fn said(asked: usize, applied: usize, confirmed: usize) -> String {
        Finished {
            name: "identifying",
            asked,
            hidden: 0,
            applied,
            confirmed,
            at: std::time::Instant::now(),
        }
        .sentence()
    }

    #[test]
    fn a_job_that_found_things_already_right_says_so_rather_than_only_finished() {
        assert_eq!(said(1, 0, 2), "Identifying finished: 1 to review, 2 already right");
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
