//! The Performance window: what [`crate::telemetry`] has measured, and the
//! worker counts it bears on.
//!
//! The counts change here and nowhere else, and only when somebody presses
//! something. A suggestion is a button with its reason beside it rather than
//! a change made on the reader's behalf, for the same reason a tag match
//! waits in the review inbox: the numbers can be wrong — a single evening of
//! one unusual job — and a person looking at them is the check.

use super::*;
use crate::telemetry::{self, Histogram, Load, Occupancy, Part, Workers};

/// How often the numbers are written while Booth runs, besides on closing.
///
/// Closing writes them anyway; this is for the run that ends in a crash or a
/// force-quit, which is the run whose numbers are most worth having.
const SAVE_EVERY: std::time::Duration = std::time::Duration::from_secs(10 * 60);

fn ms(value: Option<f64>) -> String {
    match value {
        Some(v) if v >= 1000.0 => format!("{:.1} s", v / 1000.0),
        Some(v) => format!("{v:.1} ms"),
        None => "—".into(),
    }
}

fn worst(h: &Histogram) -> Option<f64> {
    (h.count > 0).then_some(h.max_ms)
}

fn dim(ui: &mut Ui, text: impl Into<String>) {
    ui.label(RichText::new(text.into()).color(theme::dim()).size(theme::SMALL));
}

impl App {
    /// Fold this frame into the numbers: how long it took and what was
    /// running, and what the queues held since the last one.
    pub(super) fn measure(&mut self, lap: &telemetry::Lap) {
        let now = std::time::Instant::now();
        let mut held = [Occupancy::default(); 3];
        for (slot, queue) in Queue::BACKGROUND.into_iter().enumerate() {
            held[slot] = Occupancy {
                running: self.working.iter().filter(|w| w.runner.queue == queue).count(),
                waiting: self.queued.iter().filter(|job| job.queue() == queue).count(),
            };
        }
        let since = self.telemetry.queues(now, held, self.config.workers);
        if let Some(since) = since {
            for (slot, queue) in Queue::BACKGROUND.into_iter().enumerate() {
                let others = held[slot].running.saturating_sub(1) as f64;
                for work in self.working.iter_mut().filter(|w| w.runner.queue == queue) {
                    // Never more than it has been running: a job that began
                    // this frame was not in anybody's company before it.
                    let secs = since.min(work.started.elapsed().as_secs_f64());
                    work.company += secs * others;
                }
            }
        }

        let load = match () {
            _ if self
                .working
                .iter()
                .any(|w| matches!(w.runner.queue, Queue::Long | Queue::Stems)) =>
            {
                Load::Heavy
            }
            _ if !self.working.is_empty() || self.foreground.is_some() => Load::Light,
            _ => Load::Idle,
        };
        let working = &self.working;
        let foreground = self.foreground.as_ref().map(|runner| runner.name);
        self.telemetry.frame(lap, load, || {
            working
                .iter()
                .map(|w| w.runner.name.to_string())
                .chain(foreground.map(String::from))
                .collect()
        });

        if self.telemetry_saved.elapsed() >= SAVE_EVERY {
            self.telemetry_saved = std::time::Instant::now();
            if let Err(e) = self.telemetry.save() {
                crate::warn!("could not keep the performance numbers: {e:#}");
            }
        }
    }

    /// The button that opens the window, in Settings and the task list.
    pub(super) fn performance_button(&mut self, ui: &mut Ui) {
        if ui
            .small_button("Performance\u{2026}")
            .on_hover_text(
                "How fast Booth has been on this computer, and how many jobs it runs at once",
            )
            .clicked()
        {
            self.performance = true;
        }
    }

    /// Change the worker counts: saved, said in the log, and the numbers
    /// gathered under the old ones closed off so they are not pooled with
    /// the new.
    pub(super) fn set_workers(&mut self, workers: Workers) {
        let was = self.config.workers;
        if workers == was {
            return;
        }
        crate::info!(
            "workers: quick {} → {}, long {} → {}; jobs already running keep going",
            was.quick,
            workers.quick,
            was.long,
            workers.long
        );
        self.config.workers = workers;
        self.telemetry.workers_changed(workers);
        if let Err(e) = self.config.save(&self.config_path) {
            self.note(format!("could not save the settings: {e:#}"), theme::alert());
        }
        // A worker more may have something waiting for it now.
        self.pump();
    }

    pub(super) fn performance_window(&mut self, ctx: &egui::Context) {
        let mut open = true;
        let run = self.telemetry.pooled();
        let earlier = self.telemetry.pooled_runs();
        let suggestions = telemetry::suggest(&run);
        let mut workers = self.config.workers;
        let mut copy = false;

        choice::sheet(ctx, "performance", "Performance")
            .open(&mut open)
            .resizable(false)
            .default_width(620.0)
            .max_height(sheet_height(ctx))
            .frame(sheet_frame())
            .show(ctx, |ui| {
                egui::ScrollArea::vertical().show(ui, |ui| {
                    dim(
                        ui,
                        format!(
                            "Measured on this computer while Booth runs, and kept in {} — \
                             nothing is sent anywhere. {}",
                            telemetry::Telemetry::path().display(),
                            match earlier {
                                0 => "This run only, so far.".to_string(),
                                n => format!(
                                    "This run and {} before it with the same workers.",
                                    plural(n, "run")
                                ),
                            }
                        ),
                    );

                    ui.add_space(10.0);
                    pane_label(ui, "Workers");
                    dim(
                        ui,
                        "How many jobs of each kind run at once. A change applies to jobs that \
                         start after it; what is running carries on.",
                    );
                    ui.horizontal(|ui| {
                        ui.label("Quick");
                        ui.add(
                            egui::DragValue::new(&mut workers.quick).range(1..=Workers::MOST_QUICK),
                        );
                        ui.add_space(12.0);
                        ui.label("Long");
                        ui.add(
                            egui::DragValue::new(&mut workers.long).range(1..=Workers::MOST_LONG),
                        );
                        ui.add_space(12.0);
                        ui.label(RichText::new("Stems 1").color(theme::dim()))
                            .on_hover_text("One separation at a time is faster than two at once.");
                        if workers != Workers::default()
                            && ui
                                .small_button("Defaults")
                                .on_hover_text("Quick 3, long 2")
                                .clicked()
                        {
                            workers = Workers::default();
                        }
                    });
                    for suggestion in &suggestions {
                        ui.add_space(4.0);
                        ui.horizontal_wrapped(|ui| {
                            ui.label(
                                RichText::new(format!(
                                    "Suggested: {} workers {} → {}.",
                                    telemetry::queue_name(suggestion.queue),
                                    suggestion.from,
                                    suggestion.to
                                ))
                                .color(theme::text()),
                            );
                            if ui
                                .small_button("Apply")
                                .on_hover_text("Change it now. It can be changed back here.")
                                .clicked()
                            {
                                suggestion.apply(&mut workers);
                            }
                        });
                        dim(ui, &suggestion.because);
                    }
                    if suggestions.is_empty() {
                        dim(
                            ui,
                            "Nothing to suggest: either the numbers do not argue for a change, \
                             or there are not enough of them yet.",
                        );
                    }

                    ui.add_space(12.0);
                    pane_label(ui, "Frames");
                    dim(
                        ui,
                        "How long the window took to build a frame. Under 16 ms keeps up \
                         with a 60 Hz screen.",
                    );
                    egui::Grid::new("perf frames").striped(true).show(ui, |ui| {
                        for heading in ["", "frames", "median", "95th", "worst"] {
                            ui.label(RichText::new(heading).color(theme::dim()).size(theme::SMALL));
                        }
                        ui.end_row();
                        for (label, h) in [
                            ("nothing running", &run.frames_idle),
                            ("quick work only", &run.frames_light),
                            ("long work or stems", &run.frames_heavy),
                        ] {
                            ui.label(label);
                            ui.label(h.count.to_string());
                            ui.label(ms(h.percentile(0.5)));
                            ui.label(ms(h.percentile(0.95)));
                            ui.label(ms(worst(h)));
                            ui.end_row();
                        }
                    });
                    ui.add_space(6.0);
                    egui::Grid::new("perf parts").striped(true).show(ui, |ui| {
                        for heading in ["where a frame goes", "mean", "95th"] {
                            ui.label(RichText::new(heading).color(theme::dim()).size(theme::SMALL));
                        }
                        ui.end_row();
                        for part in Part::ALL {
                            let Some(h) = run.parts.get(&part) else { continue };
                            ui.label(part.label());
                            ui.label(ms(h.mean_ms()));
                            ui.label(ms(h.percentile(0.95)));
                            ui.end_row();
                        }
                    });
                    ui.add_space(6.0);
                    ui.label(format!(
                        "{} over {} ms",
                        plural(run.stall_count as usize, "stall"),
                        telemetry::STALL.as_millis()
                    ));
                    for stall in run.stalls.iter().rev().take(5) {
                        dim(
                            ui,
                            format!(
                                "{} — mostly the {} ({}), with {} running",
                                ms(Some(stall.took_ms)),
                                stall.worst.label(),
                                ms(Some(stall.worst_ms)),
                                if stall.running.is_empty() {
                                    "nothing".to_string()
                                } else {
                                    stall.running.join(", ")
                                }
                            ),
                        );
                    }

                    ui.add_space(12.0);
                    pane_label(ui, "Queues");
                    egui::Grid::new("perf queues").striped(true).show(ui, |ui| {
                        for heading in ["", "had work", "all busy, more waiting", "most waiting"] {
                            ui.label(RichText::new(heading).color(theme::dim()).size(theme::SMALL));
                        }
                        ui.end_row();
                        for queue in Queue::BACKGROUND {
                            let q = run
                                .queues
                                .get(telemetry::queue_name(queue))
                                .cloned()
                                .unwrap_or_default();
                            ui.label(telemetry::queue_name(queue));
                            ui.label(ms(Some(q.open_secs * 1000.0)));
                            ui.label(ms(Some(q.saturated_secs * 1000.0)));
                            ui.label(q.most_waiting.to_string());
                            ui.end_row();
                        }
                    });

                    ui.add_space(12.0);
                    pane_label(ui, "Jobs");
                    dim(
                        ui,
                        "Medians, and the slowest one in ten for waiting. A track alone and \
                         shared is how long a track took with the queue to itself and with \
                         another job in it.",
                    );
                    egui::Grid::new("perf jobs").striped(true).show(ui, |ui| {
                        for heading in [
                            "",
                            "queue",
                            "runs",
                            "waited",
                            "1 in 10 waited",
                            "ran",
                            "a track alone",
                            "shared",
                        ] {
                            ui.label(RichText::new(heading).color(theme::dim()).size(theme::SMALL));
                        }
                        ui.end_row();
                        for (name, job) in &run.jobs {
                            ui.label(name);
                            ui.label(&job.queue);
                            ui.label(match job.failed {
                                0 => job.ran.count.to_string(),
                                failed => format!("{} ({failed} failed)", job.ran.count),
                            });
                            ui.label(ms(job.waited.percentile(0.5)));
                            ui.label(ms(job.waited.percentile(0.9)));
                            ui.label(ms(job.ran.percentile(0.5)));
                            ui.label(ms(job.per_track_alone.percentile(0.5)));
                            ui.label(ms(job.per_track_shared.percentile(0.5)));
                            ui.end_row();
                        }
                    });

                    ui.add_space(12.0);
                    if ui
                        .button("Copy as text")
                        .on_hover_text(
                            "Everything above, for pasting into a message or a bug report",
                        )
                        .clicked()
                    {
                        copy = true;
                    }
                });
            });

        if copy {
            ctx.copy_text(run.report());
        }
        self.set_workers(workers);
        if !open {
            self.performance = false;
        }
    }
}
