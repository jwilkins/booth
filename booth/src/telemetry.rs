//! How fast Booth is on this machine, measured as it is used, so that the
//! numbers its speed depends on can be set from what happened rather than
//! from what seemed likely.
//!
//! Three of those numbers were picked by reasoning: three quick workers, two
//! long ones, and a long job's share of the cores. Whether they are right
//! depends on the machine and the collection — a laptop with four cores and a
//! studio machine with sixteen want different answers — and the only way to
//! know is to watch. This records, while Booth runs:
//!
//! - how long each frame took to build, split by the part of the window that
//!   took it, and whether background work was running at the time;
//! - each frame slow enough to feel (a stall), with what was running;
//! - for each kind of job, how long it waited for a worker and how long it
//!   ran, and how long a track took when it had its queue to itself against
//!   when it shared it;
//! - for each queue, how long it had work, how long every worker was busy
//!   with more waiting, and how many waited at most.
//!
//! Nothing leaves the machine. A run's numbers are kept in memory and written
//! to `performance.json` beside the settings when the window closes, so that
//! a suggestion can stand on more than one evening. Nothing changes on its own
//! either: [`suggest`] says what it would change and why, and the Performance
//! window applies it only when asked to.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use crate::job::Queue;

/// A frame that took this long is one somebody notices.
///
/// A tenth of a second is roughly where a click stops feeling like it landed
/// at once; under it, a slow frame is a dropped frame, which an idle browser
/// does not show. Picked by reasoning, not measured.
pub const STALL: Duration = Duration::from_millis(100);

/// How many runs `performance.json` keeps. Enough for a week of evenings;
/// few enough that a machine that has been upgraded stops being described by
/// the old one before long.
const RUNS_KEPT: usize = 20;

/// How many stalls a run keeps the details of. The count goes on past it.
const STALLS_KEPT: usize = 30;

/// Buckets per doubling. Four makes each bucket's upper edge at most a fifth
/// above anything in it, which is closer than any decision here needs.
const PER_DOUBLING: f64 = 4.0;

/// Enough buckets to reach past four hours, in milliseconds.
const BUCKETS: usize = 98;

/// Durations, counted into buckets of logarithmic width.
///
/// Buckets rather than every value so that a run of hours costs the same few
/// hundred bytes as a run of minutes, and so that two runs merge by adding.
/// A percentile is read off as the upper edge of the bucket it falls in,
/// never more than the largest value seen.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Histogram {
    #[serde(default)]
    counts: Vec<u64>,
    #[serde(default)]
    pub count: u64,
    #[serde(default)]
    pub total_ms: f64,
    #[serde(default)]
    pub max_ms: f64,
}

impl Histogram {
    fn bucket(ms: f64) -> usize {
        if ms < 1.0 {
            return 0;
        }
        ((ms.log2() * PER_DOUBLING).floor() as usize + 1).min(BUCKETS - 1)
    }

    fn upper(bucket: usize) -> f64 {
        2f64.powf(bucket as f64 / PER_DOUBLING)
    }

    pub fn add(&mut self, took: Duration) {
        self.add_ms(took.as_secs_f64() * 1000.0);
    }

    pub fn add_ms(&mut self, ms: f64) {
        if !ms.is_finite() || ms < 0.0 {
            return;
        }
        if self.counts.len() < BUCKETS {
            self.counts.resize(BUCKETS, 0);
        }
        self.counts[Self::bucket(ms)] += 1;
        self.count += 1;
        self.total_ms += ms;
        self.max_ms = self.max_ms.max(ms);
    }

    pub fn merge(&mut self, other: &Histogram) {
        if self.counts.len() < other.counts.len() {
            self.counts.resize(other.counts.len(), 0);
        }
        for (mine, theirs) in self.counts.iter_mut().zip(&other.counts) {
            *mine += theirs;
        }
        self.count += other.count;
        self.total_ms += other.total_ms;
        self.max_ms = self.max_ms.max(other.max_ms);
    }

    /// The duration `share` of the values are at or under, in milliseconds.
    pub fn percentile(&self, share: f64) -> Option<f64> {
        if self.count == 0 {
            return None;
        }
        let wanted = ((self.count as f64) * share.clamp(0.0, 1.0)).ceil().max(1.0) as u64;
        let mut seen = 0;
        for (bucket, n) in self.counts.iter().enumerate() {
            seen += n;
            if seen >= wanted {
                return Some(Self::upper(bucket).min(self.max_ms));
            }
        }
        Some(self.max_ms)
    }

    pub fn mean_ms(&self) -> Option<f64> {
        (self.count > 0).then_some(self.total_ms / self.count as f64)
    }
}

/// The parts of a frame that are timed apart, in the order they are built.
#[derive(Copy, Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum Part {
    /// Taking in what the workers sent, keys, drops, the drive scan's news.
    Collect,
    /// The query bar.
    Bar,
    /// The dock along the bottom.
    Dock,
    /// The collection sidebar.
    Collection,
    /// The inspector.
    Inspector,
    /// The browser and the deck.
    Centre,
    /// Sheets, popped-out windows, and what is applied after drawing.
    Rest,
}

impl Part {
    pub const ALL: [Part; 7] = [
        Part::Collect,
        Part::Bar,
        Part::Dock,
        Part::Collection,
        Part::Inspector,
        Part::Centre,
        Part::Rest,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Part::Collect => "taking in results",
            Part::Bar => "query bar",
            Part::Dock => "dock",
            Part::Collection => "collection",
            Part::Inspector => "inspector",
            Part::Centre => "browser and deck",
            Part::Rest => "sheets and the rest",
        }
    }
}

/// A frame being timed, part by part.
pub struct Lap {
    began: Instant,
    last: Instant,
    parts: Vec<(Part, Duration)>,
}

impl Lap {
    pub fn start() -> Self {
        let now = Instant::now();
        Self { began: now, last: now, parts: Vec::with_capacity(Part::ALL.len()) }
    }

    /// Everything since the last mark was this part.
    pub fn mark(&mut self, part: Part) {
        let now = Instant::now();
        self.parts.push((part, now - self.last));
        self.last = now;
    }

    pub fn total(&self) -> Duration {
        self.last - self.began
    }
}

/// What was running in the background during a frame.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Load {
    /// Nothing.
    Idle,
    /// Quick work only.
    Light,
    /// Long work or a separation, which is what could take the processor
    /// from the window.
    Heavy,
}

/// One frame slow enough to notice.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Stall {
    /// Seconds into the run.
    pub at_secs: f64,
    pub took_ms: f64,
    /// The part of the frame that took longest.
    pub worst: Part,
    pub worst_ms: f64,
    /// What was running, by name.
    pub running: Vec<String>,
}

/// One kind of job, as it went.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct JobStats {
    /// Which queue it went in, by name.
    pub queue: String,
    /// From being asked for to starting.
    pub waited: Histogram,
    /// From starting to finishing.
    pub ran: Histogram,
    /// A track's share of the run, when the job had its queue to itself for
    /// nearly all of it.
    pub per_track_alone: Histogram,
    /// A track's share of the run, when another job was in its queue for
    /// nearly all of it.
    pub per_track_shared: Histogram,
    #[serde(default)]
    pub failed: u64,
}

/// One queue, over the run.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct QueueStats {
    /// Seconds with anything running or waiting.
    pub open_secs: f64,
    /// Seconds of worker time spent running jobs, summed over the workers.
    pub busy_secs: f64,
    /// Seconds with every worker busy and something still waiting: the time
    /// one more worker would have had something to do.
    pub saturated_secs: f64,
    /// The most that were waiting at once.
    pub most_waiting: usize,
}

/// How many workers each queue was allowed.
///
/// Stems are not here: one separation at a time is not a guess but the point
/// of the queue (see [`Queue`]), and is not offered for changing.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Workers {
    pub quick: usize,
    pub long: usize,
}

impl Default for Workers {
    fn default() -> Self {
        Self { quick: Queue::Quick.workers(), long: Queue::Long.workers() }
    }
}

impl Workers {
    /// The most either may be set to. Quick work is mostly waiting on a
    /// server, which rate-limits whatever is asked of it; long work already
    /// spreads each job over the cores, so a fifth worker would only split
    /// them thinner.
    pub const MOST_QUICK: usize = 8;
    pub const MOST_LONG: usize = 4;

    /// How many of a queue's jobs may run at once.
    pub fn of(self, queue: Queue) -> usize {
        match queue {
            Queue::Quick => self.quick.clamp(1, Self::MOST_QUICK),
            Queue::Long => self.long.clamp(1, Self::MOST_LONG),
            Queue::Foreground | Queue::Stems => queue.workers(),
        }
    }

    /// How many threads each of a queue's jobs spreads its tracks over: the
    /// rule at [`Queue::threads`], with the long workers as set here. What a
    /// long job is really given is [`Self::share`], which is never less.
    pub fn threads(self, queue: Queue) -> usize {
        let cores = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4);
        match queue {
            Queue::Long => (cores / self.of(Queue::Long)).max(1),
            _ => cores,
        }
    }

    /// How many threads to start a job of `queue` with, when the heavy work
    /// already running has `used` and the job can use `width` at most.
    ///
    /// Long work used to get an even share for each worker whether or not
    /// another was running, so an analysis with nothing beside it ran on half
    /// the processor. It gets what is free now, and never less than the even
    /// share, so a second big job starting beside the first still gets going.
    /// The two together then run more threads than there are cores, half as
    /// many again at most with two workers; they are the threads that give
    /// way, and it ends when the first job does.
    pub fn share(self, queue: Queue, width: usize, used: usize) -> usize {
        let cores = self.threads(Queue::Quick);
        let most = match queue {
            Queue::Long => cores.saturating_sub(used).max(self.threads(queue)),
            _ => cores,
        };
        most.min(width).max(1)
    }
}

/// One run of the window, measured.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Run {
    /// When it began, in seconds since 1970.
    pub started: u64,
    /// Seconds it lasted.
    pub lasted_secs: f64,
    /// Booth's version, so a run is not compared with one from before a fix.
    pub version: String,
    pub cores: usize,
    /// What the workers were set to. Only runs with the same settings are
    /// pooled for a suggestion: two long workers' numbers say nothing about
    /// three.
    pub workers: Workers,
    pub frames_idle: Histogram,
    pub frames_light: Histogram,
    pub frames_heavy: Histogram,
    pub parts: BTreeMap<Part, Histogram>,
    pub stall_count: u64,
    pub stalls: Vec<Stall>,
    /// By the job's name.
    pub jobs: BTreeMap<String, JobStats>,
    /// By the queue's name.
    pub queues: BTreeMap<String, QueueStats>,
}

impl Run {
    pub fn frames(&self) -> Histogram {
        let mut all = self.frames_idle.clone();
        all.merge(&self.frames_light);
        all.merge(&self.frames_heavy);
        all
    }

    /// Add another run's numbers to this one's.
    pub fn merge(&mut self, other: &Run) {
        self.lasted_secs += other.lasted_secs;
        self.frames_idle.merge(&other.frames_idle);
        self.frames_light.merge(&other.frames_light);
        self.frames_heavy.merge(&other.frames_heavy);
        for (part, histogram) in &other.parts {
            self.parts.entry(*part).or_default().merge(histogram);
        }
        self.stall_count += other.stall_count;
        self.stalls.extend(other.stalls.iter().cloned());
        for (name, theirs) in &other.jobs {
            let mine = self.jobs.entry(name.clone()).or_default();
            mine.queue.clone_from(&theirs.queue);
            mine.waited.merge(&theirs.waited);
            mine.ran.merge(&theirs.ran);
            mine.per_track_alone.merge(&theirs.per_track_alone);
            mine.per_track_shared.merge(&theirs.per_track_shared);
            mine.failed += theirs.failed;
        }
        for (name, theirs) in &other.queues {
            let mine = self.queues.entry(name.clone()).or_default();
            mine.open_secs += theirs.open_secs;
            mine.busy_secs += theirs.busy_secs;
            mine.saturated_secs += theirs.saturated_secs;
            mine.most_waiting = mine.most_waiting.max(theirs.most_waiting);
        }
    }

    /// The jobs of one queue, pooled.
    pub fn queue_jobs(&self, queue: Queue) -> JobStats {
        let name = queue_name(queue);
        let mut pooled = JobStats { queue: name.to_string(), ..JobStats::default() };
        for stats in self.jobs.values().filter(|stats| stats.queue == name) {
            pooled.waited.merge(&stats.waited);
            pooled.ran.merge(&stats.ran);
            pooled.per_track_alone.merge(&stats.per_track_alone);
            pooled.per_track_shared.merge(&stats.per_track_shared);
            pooled.failed += stats.failed;
        }
        pooled
    }

    /// Everything as plain text, for pasting into a bug report or a message.
    pub fn report(&self) -> String {
        let mut out = String::new();
        let ms = |v: Option<f64>| v.map(|v| format!("{v:.1} ms")).unwrap_or_else(|| "—".into());
        out.push_str(&format!(
            "booth {} · {} cores · workers quick {} long {} · {:.0} min measured\n",
            self.version,
            self.cores,
            self.workers.quick,
            self.workers.long,
            self.lasted_secs / 60.0
        ));
        out.push_str("\nframes (median / 95th / worst)\n");
        for (label, h) in [
            ("nothing running", &self.frames_idle),
            ("quick work only", &self.frames_light),
            ("long work or stems", &self.frames_heavy),
        ] {
            out.push_str(&format!(
                "  {label:<20} {:>6} frames  {} / {} / {}\n",
                h.count,
                ms(h.percentile(0.5)),
                ms(h.percentile(0.95)),
                ms((h.count > 0).then_some(h.max_ms))
            ));
        }
        out.push_str("\nwhere a frame goes (mean / 95th)\n");
        for part in Part::ALL {
            if let Some(h) = self.parts.get(&part) {
                out.push_str(&format!(
                    "  {:<20} {} / {}\n",
                    part.label(),
                    ms(h.mean_ms()),
                    ms(h.percentile(0.95))
                ));
            }
        }
        out.push_str(&format!("\nstalls over {} ms: {}\n", STALL.as_millis(), self.stall_count));
        for stall in self.stalls.iter().rev().take(10) {
            out.push_str(&format!(
                "  {:.0} ms at {:.0}s, mostly {} ({:.0} ms), running: {}\n",
                stall.took_ms,
                stall.at_secs,
                stall.worst.label(),
                stall.worst_ms,
                if stall.running.is_empty() { "nothing".into() } else { stall.running.join(", ") }
            ));
        }
        out.push_str("\nqueues (had work / every worker busy, more waiting / most waiting)\n");
        for queue in Queue::BACKGROUND {
            if let Some(q) = self.queues.get(queue_name(queue)) {
                out.push_str(&format!(
                    "  {:<6} {:.0}s / {:.0}s / {}\n",
                    queue_name(queue),
                    q.open_secs,
                    q.saturated_secs,
                    q.most_waiting
                ));
            }
        }
        out.push_str("\njobs (count, waited median/90th, ran median, a track alone/shared)\n");
        let secs =
            |v: Option<f64>| v.map(|v| format!("{:.1}s", v / 1000.0)).unwrap_or_else(|| "—".into());
        for (name, job) in &self.jobs {
            out.push_str(&format!(
                "  {name:<22} {:<6} {:>4}  {} / {}  {}  {} / {}{}\n",
                job.queue,
                job.ran.count,
                secs(job.waited.percentile(0.5)),
                secs(job.waited.percentile(0.9)),
                secs(job.ran.percentile(0.5)),
                secs(job.per_track_alone.percentile(0.5)),
                secs(job.per_track_shared.percentile(0.5)),
                if job.failed > 0 { format!("  ({} failed)", job.failed) } else { String::new() }
            ));
        }
        out
    }
}

/// What a queue name is in the numbers. The same words the task list uses.
pub fn queue_name(queue: Queue) -> &'static str {
    match queue {
        Queue::Foreground => "foreground",
        Queue::Quick => "quick",
        Queue::Long => "long",
        Queue::Stems => "stems",
    }
}

/// A job that has ended, as the measurements want it.
pub struct Ended<'a> {
    pub name: &'a str,
    pub queue: Queue,
    pub waited: Duration,
    pub ran: Duration,
    pub tracks: usize,
    /// The average number of other jobs in its queue while it ran.
    pub company: f64,
    /// Its threads, over what an even share between the workers would have
    /// been. A track's time is multiplied by it, so that a job which had the
    /// whole processor because it was alone is not mistaken for one that a
    /// second job would have slowed down.
    pub spread: f64,
    pub failed: bool,
}

/// A queue at one moment: running, waiting.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct Occupancy {
    pub running: usize,
    pub waiting: usize,
}

/// The measurements of the run in progress, and the runs before it.
pub struct Telemetry {
    pub run: Run,
    began: Instant,
    /// What each background queue held at the last look, and when that was,
    /// so the time since can be credited to it.
    last: Option<(Instant, [Occupancy; 3])>,
    /// The runs before this one, oldest first.
    pub earlier: Vec<Run>,
    path: Option<PathBuf>,
}

impl Telemetry {
    /// Begin measuring, with the earlier runs read from `path` if there are
    /// any. `None` keeps everything in memory, which is what a test wants.
    pub fn start(path: Option<PathBuf>, workers: Workers) -> Self {
        let earlier = path.as_deref().map(read_runs).unwrap_or_default();
        let run = Run {
            started: std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_secs())
                .unwrap_or(0),
            version: env!("CARGO_PKG_VERSION").to_string(),
            cores: std::thread::available_parallelism().map(|n| n.get()).unwrap_or(0),
            workers,
            ..Run::default()
        };
        Self { run, began: Instant::now(), last: None, earlier, path }
    }

    /// Where the runs are kept on this machine.
    pub fn path() -> PathBuf {
        crate::library::data_dir().join("performance.json")
    }

    /// The workers changed. What was measured under the old settings is kept
    /// as a run of its own, so it is never pooled with the new ones.
    pub fn workers_changed(&mut self, workers: Workers) {
        if workers == self.run.workers {
            return;
        }
        let mut next = Telemetry::start(None, workers);
        next.earlier = std::mem::take(&mut self.earlier);
        next.path = self.path.take();
        next.last = self.last;
        let finished = std::mem::replace(self, next);
        self.keep(finished.finish());
    }

    fn finish(mut self) -> Run {
        self.run.lasted_secs = self.began.elapsed().as_secs_f64();
        self.run
    }

    fn keep(&mut self, run: Run) {
        // A run with nothing in it says nothing, and would push a real one
        // out of the file.
        if run.frames().count == 0 && run.jobs.is_empty() {
            return;
        }
        self.earlier.push(run);
        let excess = self.earlier.len().saturating_sub(RUNS_KEPT);
        self.earlier.drain(..excess);
    }

    pub fn frame(&mut self, lap: &Lap, load: Load, running: impl FnOnce() -> Vec<String>) {
        let took = lap.total();
        match load {
            Load::Idle => self.run.frames_idle.add(took),
            Load::Light => self.run.frames_light.add(took),
            Load::Heavy => self.run.frames_heavy.add(took),
        }
        for (part, spent) in &lap.parts {
            self.run.parts.entry(*part).or_default().add(*spent);
        }
        if took >= STALL {
            self.run.stall_count += 1;
            let (worst, worst_took) = lap
                .parts
                .iter()
                .max_by_key(|(_, spent)| *spent)
                .copied()
                .unwrap_or((Part::Rest, took));
            let stall = Stall {
                at_secs: self.began.elapsed().as_secs_f64(),
                took_ms: took.as_secs_f64() * 1000.0,
                worst,
                worst_ms: worst_took.as_secs_f64() * 1000.0,
                running: running(),
            };
            crate::debug!(
                "slow frame: {:.0} ms, {:.0} ms of it in the {}",
                stall.took_ms,
                stall.worst_ms,
                worst.label()
            );
            self.run.stalls.push(stall);
            let excess = self.run.stalls.len().saturating_sub(STALLS_KEPT);
            self.run.stalls.drain(..excess);
        }
    }

    /// What the background queues hold now, in [`Queue::BACKGROUND`]'s order.
    /// The time since the last look is credited to what they held then, and
    /// returned, in seconds; `None` the first time.
    pub fn queues(&mut self, now: Instant, held: [Occupancy; 3], workers: Workers) -> Option<f64> {
        let mut since = None;
        if let Some((then, was)) = self.last {
            let secs = now.saturating_duration_since(then).as_secs_f64();
            since = Some(secs);
            for (queue, was) in Queue::BACKGROUND.into_iter().zip(was) {
                if was.running == 0 && was.waiting == 0 {
                    continue;
                }
                let stats = self.run.queues.entry(queue_name(queue).to_string()).or_default();
                stats.open_secs += secs;
                stats.busy_secs += secs * was.running as f64;
                if was.waiting > 0 && was.running >= workers.of(queue) {
                    stats.saturated_secs += secs;
                }
            }
        }
        for (queue, now_held) in Queue::BACKGROUND.into_iter().zip(held) {
            if now_held.waiting > 0 {
                let stats = self.run.queues.entry(queue_name(queue).to_string()).or_default();
                stats.most_waiting = stats.most_waiting.max(now_held.waiting);
            }
        }
        self.last = Some((now, held));
        since
    }

    pub fn ended(&mut self, job: Ended) {
        let stats = self.run.jobs.entry(job.name.to_string()).or_default();
        stats.queue = queue_name(job.queue).to_string();
        stats.waited.add(job.waited);
        if job.failed {
            stats.failed += 1;
            return;
        }
        stats.ran.add(job.ran);
        // Only the clear cases. A job that shared its queue for half its run
        // is neither, and counting it as either would blur the comparison the
        // long workers' suggestion rests on.
        if job.tracks > 0 {
            let per_track = job.ran.mul_f64(job.spread) / job.tracks as u32;
            if job.company < 0.25 {
                stats.per_track_alone.add(per_track);
            } else if job.company >= 0.75 {
                stats.per_track_shared.add(per_track);
            }
        }
    }

    /// Write this run and the ones before it, keeping the newest.
    pub fn save(&self) -> anyhow::Result<()> {
        let Some(path) = &self.path else { return Ok(()) };
        let mut runs = self.earlier.clone();
        let mut now = self.run.clone();
        now.lasted_secs = self.began.elapsed().as_secs_f64();
        runs.push(now);
        let excess = runs.len().saturating_sub(RUNS_KEPT);
        runs.drain(..excess);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(path, serde_json::to_vec(&runs)?)?;
        Ok(())
    }

    /// This run and every earlier one made with the same workers, pooled.
    pub fn pooled(&self) -> Run {
        let mut pooled = self.run.clone();
        pooled.lasted_secs = self.began.elapsed().as_secs_f64();
        for run in self.earlier.iter().filter(|run| run.workers == self.run.workers) {
            pooled.merge(run);
        }
        pooled
    }

    /// How many earlier runs were pooled with this one.
    pub fn pooled_runs(&self) -> usize {
        self.earlier.iter().filter(|run| run.workers == self.run.workers).count()
    }
}

/// A file that will not parse is started over rather than refused: it holds
/// measurements, which come back with use, and nothing anybody chose.
fn read_runs(path: &Path) -> Vec<Run> {
    std::fs::read(path)
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default()
}

/// A change to the workers the numbers argue for.
#[derive(Clone, Debug, PartialEq)]
pub struct Suggestion {
    pub queue: Queue,
    pub from: usize,
    pub to: usize,
    pub because: String,
}

impl Suggestion {
    pub fn apply(&self, workers: &mut Workers) {
        match self.queue {
            Queue::Quick => workers.quick = self.to,
            Queue::Long => workers.long = self.to,
            Queue::Foreground | Queue::Stems => {}
        }
    }
}

/// The fewest of a thing worth drawing a conclusion from.
///
/// Every threshold below is picked by reasoning, not measured; they are the
/// first thing to revisit once there are real runs to look at.
const ENOUGH_JOBS: u64 = 10;
const ENOUGH_TRACKS: u64 = 5;
const ENOUGH_FRAMES: u64 = 300;

/// What the numbers argue for changing, if anything.
///
/// - **One more quick worker** when quick work spent a quarter of its time
///   with every worker busy and more waiting, and a job typically waited two
///   seconds or more. Quick work is what somebody is sitting there for.
/// - **One fewer long worker** when a track took nearly twice as long with
///   another long job running as without — two at once finishing no sooner
///   than one after the other — or when frames got markedly slower while
///   long work ran and the window had been fine without it.
/// - **One more long worker** when long work queued for a minute or more,
///   sharing barely slowed a track, and the window kept up while it ran.
pub fn suggest(run: &Run) -> Vec<Suggestion> {
    let mut said = Vec::new();
    let workers = run.workers;
    let busy_share = |queue: Queue| {
        run.queues
            .get(queue_name(queue))
            .filter(|q| q.open_secs > 0.0)
            .map(|q| q.saturated_secs / q.open_secs)
            .unwrap_or(0.0)
    };

    let quick = run.queue_jobs(Queue::Quick);
    let quick_wait = quick.waited.percentile(0.9).unwrap_or(0.0);
    if quick.waited.count >= ENOUGH_JOBS
        && busy_share(Queue::Quick) >= 0.25
        && quick_wait >= 2_000.0
        && workers.quick < Workers::MOST_QUICK
    {
        said.push(Suggestion {
            queue: Queue::Quick,
            from: workers.quick,
            to: workers.quick + 1,
            because: format!(
                "Quick work had every worker busy with more waiting for {:.0}% of the time it \
                 had work, and one job in ten waited {:.1}s or longer to start.",
                busy_share(Queue::Quick) * 100.0,
                quick_wait / 1000.0
            ),
        });
    }

    let long = run.queue_jobs(Queue::Long);
    let alone = long.per_track_alone.percentile(0.5);
    let shared = long.per_track_shared.percentile(0.5);
    let compared = (long.per_track_alone.count >= ENOUGH_TRACKS
        && long.per_track_shared.count >= ENOUGH_TRACKS)
        .then(|| shared.zip(alone))
        .flatten()
        .filter(|(_, alone)| *alone > 0.0)
        .map(|(shared, alone)| shared / alone);
    let idle_p95 = run.frames_idle.percentile(0.95);
    let heavy_p95 = run.frames_heavy.percentile(0.95);
    let frames_compared = (run.frames_idle.count >= ENOUGH_FRAMES
        && run.frames_heavy.count >= ENOUGH_FRAMES)
        .then(|| heavy_p95.zip(idle_p95))
        .flatten();
    let window_suffers =
        frames_compared.is_some_and(|(heavy, idle)| heavy >= 33.0 && heavy >= idle * 2.0);

    if workers.long > 1 {
        if let Some(slower) = compared.filter(|slower| *slower >= 1.8) {
            said.push(Suggestion {
                queue: Queue::Long,
                from: workers.long,
                to: workers.long - 1,
                because: format!(
                    "A track of long work took {slower:.1}× as long with another long job \
                     running as without, so two at once finished barely sooner than one after \
                     the other."
                ),
            });
            return said;
        }
        if let (true, Some((heavy, idle))) = (window_suffers, frames_compared) {
            said.push(Suggestion {
                queue: Queue::Long,
                from: workers.long,
                to: workers.long - 1,
                because: format!(
                    "While long work ran, one frame in twenty took {heavy:.0} ms or more, against \
                     {idle:.0} ms with nothing running."
                ),
            });
            return said;
        }
    }
    let long_wait = long.waited.percentile(0.9).unwrap_or(0.0);
    if long.waited.count >= ENOUGH_JOBS
        && busy_share(Queue::Long) >= 0.25
        && long_wait >= 60_000.0
        && compared.is_some_and(|slower| slower <= 1.3)
        && frames_compared.is_some()
        && !window_suffers
        && workers.long < Workers::MOST_LONG
    {
        said.push(Suggestion {
            queue: Queue::Long,
            from: workers.long,
            to: workers.long + 1,
            because: format!(
                "Long work queued for {:.0}s or longer one time in ten, sharing slowed a track \
                 by only {:.0}%, and the window kept up while it ran.",
                long_wait / 1000.0,
                (compared.unwrap_or(1.0) - 1.0) * 100.0
            ),
        });
    }
    said
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ms(n: u64) -> Duration {
        Duration::from_millis(n)
    }

    #[test]
    fn a_percentile_lands_within_a_fifth_above_the_true_value_and_never_past_the_largest() {
        let mut h = Histogram::default();
        for n in 1..=100 {
            h.add(ms(n));
        }
        let median = h.percentile(0.5).unwrap();
        assert!((50.0..=60.0).contains(&median), "median read as {median}");
        assert_eq!(h.percentile(1.0), Some(100.0));
        assert_eq!(Histogram::default().percentile(0.5), None);
    }

    #[test]
    fn two_histograms_merged_count_what_both_saw() {
        let (mut a, mut b) = (Histogram::default(), Histogram::default());
        a.add(ms(5));
        b.add(ms(500));
        b.add(ms(7));
        a.merge(&b);
        assert_eq!(a.count, 3);
        assert_eq!(a.max_ms, 500.0);
        assert!(a.percentile(0.5).unwrap() < 10.0);
    }

    #[test]
    fn a_histogram_survives_being_written_and_read_back() {
        let mut h = Histogram::default();
        h.add(ms(12));
        h.add(Duration::from_secs(3 * 3600));
        let back: Histogram = serde_json::from_str(&serde_json::to_string(&h).unwrap()).unwrap();
        assert_eq!(back, h);
    }

    #[test]
    fn a_slow_frame_is_kept_as_a_stall_with_the_part_that_took_longest() {
        let mut t = Telemetry::start(None, Workers::default());
        let mut lap = Lap::start();
        lap.parts = vec![(Part::Bar, ms(5)), (Part::Centre, ms(150))];
        lap.last = lap.began + ms(155);
        t.frame(&lap, Load::Heavy, || vec!["analysing".into()]);
        assert_eq!(t.run.stall_count, 1);
        assert_eq!(t.run.stalls[0].worst, Part::Centre);
        assert_eq!(t.run.stalls[0].running, vec!["analysing".to_string()]);
        assert_eq!(t.run.frames_heavy.count, 1);
    }

    #[test]
    fn a_queue_is_counted_saturated_only_while_every_worker_is_busy_and_more_wait() {
        let mut t = Telemetry::start(None, Workers { quick: 2, long: 2 });
        let now = Instant::now();
        let held = |running, waiting| {
            [Occupancy { running, waiting }, Occupancy::default(), Occupancy::default()]
        };
        t.queues(now, held(2, 3), t.run.workers);
        t.queues(now + Duration::from_secs(10), held(1, 0), t.run.workers);
        t.queues(now + Duration::from_secs(15), held(0, 0), t.run.workers);
        let quick = &t.run.queues["quick"];
        assert_eq!(quick.open_secs, 15.0);
        assert_eq!(quick.saturated_secs, 10.0);
        assert_eq!(quick.busy_secs, 25.0);
        assert_eq!(quick.most_waiting, 3);
    }

    fn long_job(t: &mut Telemetry, per_track_secs: u64, company: f64) {
        t.ended(Ended {
            name: "analysing",
            queue: Queue::Long,
            waited: Duration::ZERO,
            ran: Duration::from_secs(per_track_secs * 10),
            tracks: 10,
            company,
            spread: 1.0,
            failed: false,
        });
    }

    #[test]
    fn long_work_that_is_no_faster_two_at_a_time_is_suggested_one_fewer_worker() {
        let mut t = Telemetry::start(None, Workers { quick: 3, long: 2 });
        for _ in 0..5 {
            long_job(&mut t, 4, 0.0);
            long_job(&mut t, 8, 1.0);
        }
        let said = suggest(&t.pooled());
        assert_eq!(said.len(), 1, "{said:?}");
        assert_eq!((said[0].queue, said[0].from, said[0].to), (Queue::Long, 2, 1));
    }

    #[test]
    fn a_job_that_had_every_core_because_it_was_alone_is_not_proof_that_sharing_is_slow() {
        // The same work a core either way: alone it had twice the threads and
        // took half the time.
        let mut t = Telemetry::start(None, Workers { quick: 3, long: 2 });
        for _ in 0..5 {
            for (secs, company, spread) in [(40, 0.0, 2.0), (80, 1.0, 1.0)] {
                t.ended(Ended {
                    name: "analysing",
                    queue: Queue::Long,
                    waited: Duration::ZERO,
                    ran: Duration::from_secs(secs),
                    tracks: 10,
                    company,
                    spread,
                    failed: false,
                });
            }
        }
        assert!(suggest(&t.pooled()).is_empty(), "{:?}", suggest(&t.pooled()));
    }

    #[test]
    fn a_long_job_gets_the_cores_nothing_is_using_and_never_less_than_its_even_share() {
        let workers = Workers { quick: 3, long: 2 };
        let cores = workers.threads(Queue::Quick);
        let even = workers.threads(Queue::Long);
        assert_eq!(workers.share(Queue::Long, usize::MAX, 0), cores, "alone");
        assert_eq!(workers.share(Queue::Long, usize::MAX, cores), even, "beside a big one");
        assert_eq!(workers.share(Queue::Long, 1, 0), 1, "one track is one thread");
        assert_eq!(workers.share(Queue::Quick, usize::MAX, cores), cores);
    }

    #[test]
    fn a_job_that_shared_its_queue_for_half_its_run_counts_as_neither_alone_nor_shared() {
        let mut t = Telemetry::start(None, Workers::default());
        long_job(&mut t, 4, 0.5);
        let stats = &t.run.jobs["analysing"];
        assert_eq!(stats.ran.count, 1);
        assert_eq!(stats.per_track_alone.count + stats.per_track_shared.count, 0);
    }

    #[test]
    fn quick_work_kept_waiting_behind_busy_workers_is_suggested_one_more() {
        let mut t = Telemetry::start(None, Workers { quick: 3, long: 2 });
        t.run.queues.insert(
            "quick".into(),
            QueueStats {
                open_secs: 100.0,
                busy_secs: 300.0,
                saturated_secs: 50.0,
                most_waiting: 9,
            },
        );
        for _ in 0..ENOUGH_JOBS {
            t.ended(Ended {
                name: "looking up lyrics",
                queue: Queue::Quick,
                waited: Duration::from_secs(5),
                ran: Duration::from_secs(1),
                tracks: 1,
                company: 2.0,
                spread: 1.0,
                failed: false,
            });
        }
        let said = suggest(&t.pooled());
        assert_eq!(said.len(), 1, "{said:?}");
        assert_eq!((said[0].queue, said[0].to), (Queue::Quick, 4));
    }

    #[test]
    fn too_few_measurements_suggest_nothing() {
        let mut t = Telemetry::start(None, Workers::default());
        long_job(&mut t, 4, 0.0);
        long_job(&mut t, 40, 1.0);
        assert!(suggest(&t.pooled()).is_empty());
    }

    #[test]
    fn runs_made_with_other_workers_are_not_pooled() {
        let mut t = Telemetry::start(None, Workers { quick: 3, long: 2 });
        let mut other = Run { workers: Workers { quick: 3, long: 1 }, ..Run::default() };
        other.frames_idle.add(ms(10));
        let mut same = Run { workers: Workers { quick: 3, long: 2 }, ..Run::default() };
        same.frames_idle.add(ms(10));
        same.frames_idle.add(ms(10));
        t.earlier = vec![other, same];
        assert_eq!(t.pooled_runs(), 1);
        assert_eq!(t.pooled().frames_idle.count, 2);
    }

    #[test]
    fn changing_the_workers_closes_the_run_so_far_and_starts_a_new_one() {
        let mut t = Telemetry::start(None, Workers { quick: 3, long: 2 });
        t.run.frames_idle.add(ms(10));
        t.workers_changed(Workers { quick: 3, long: 1 });
        assert_eq!(t.earlier.len(), 1);
        assert_eq!(t.earlier[0].workers.long, 2);
        assert_eq!(t.run.workers.long, 1);
        assert_eq!(t.run.frames_idle.count, 0);
    }

    #[test]
    fn runs_are_written_beside_the_settings_and_read_back_on_the_next_start() {
        let dir = std::env::temp_dir().join(format!("booth-telemetry-{}", std::process::id()));
        let path = dir.join("performance.json");
        let mut t = Telemetry::start(Some(path.clone()), Workers::default());
        t.run.frames_idle.add(ms(10));
        t.save().unwrap();
        let next = Telemetry::start(Some(path), Workers::default());
        assert_eq!(next.earlier.len(), 1);
        assert_eq!(next.earlier[0].frames_idle.count, 1);
        let _ = std::fs::remove_dir_all(dir);
    }
}
