//! Optional backend that drives a locally installed `audio-separator` for a
//! RoFormer vocal stem.
//!
//! The band-split RoFormers — BS-RoFormer (Lu and others, ICASSP 2024) and
//! Mel-Band RoFormer — separate a voice about three decibels cleaner than the
//! Demucs family: 10.8 to 11.6 dB of vocal SDR on MUSDB18-HQ against 8.0 for
//! Hybrid Demucs, by the Mel-Band paper's own table, with nothing but the
//! benchmark's training set. Three decibels is the difference between a stem
//! that is quiet between the lines and one that is not, which is what the
//! words detector in [`crate::transcribe::cut`] lives on, and it is audible on
//! an acapella row.
//!
//! The released RoFormer weights split two ways, the voice and everything else,
//! and this program wants three stems. So there are two passes, both through
//! `audio-separator` (the `python-audio-separator` package, MIT): the RoFormer
//! takes the record to a voice and an instrumental, and `audio-separator`'s
//! own demucs takes the instrumental to drums, bass and other, which fold into
//! drums and melody the way [`super::demucs`] folds them. The instrumental
//! rather than the record, so the voice the RoFormer took out cannot leak back
//! into the melody, and so the three stems add back up to the record.
//!
//! Two programs answer to that description, and either will do. The other is
//! `mlx-audio-separator`, a port of the same models to Apple's MLX which takes
//! the same options by the same names (read off its 0.1.20 command line: every
//! flag [`command`] passes is there and means the same). It needs no ffmpeg,
//! its author measures it at about twice the speed on Apple silicon, and it is
//! the one Booth.app carries. See [`find`] for which is run.
//!
//! Like the demucs backend, nothing here installs or downloads anything, and
//! the app asks before either program does: see [`Weights`].
//! `audio-separator` is Python with PyTorch behind it, installed as
//! `pipx install --python python3.12 "audio-separator[cpu]"` (`[gpu]` on an
//! NVIDIA card; the `[cpu]` extra is also the Apple Silicon one, where it
//! runs on the GPU through MPS; Python 3.12 or 3.13 because the beartype it
//! pins predates 3.14), it shells out to ffmpeg and will not start without
//! it, and
//! it fetches the weights it is asked for the first time it is asked, into the
//! directory [`Config::models_dir`] names. They are community-trained and come
//! without a stated licence, which is a reason to leave them where they are
//! rather than copy them anywhere.
//!
//! Two things it does that are worth knowing about. It works at 44.1 kHz
//! whatever it is given, resampling on the way in, so a record at another rate
//! gets its stems brought back to that rate here: a stem is compared with its
//! parent on a deck, and one at a different rate is a different file. And it
//! pulls anything over nine tenths of full scale down to that, the record on
//! the way in and each stem on the way out, before writing 16-bit audio; a
//! kit therefore comes back a shade under the record's level and never
//! clipped, and [`super::StemSet::fit_under`] has nothing left to do.
//!
//! # Measured here
//!
//! On the spoken lyric over a synthetic band that the words measurement is
//! made on — the only singing a container has — through this backend on four
//! CPU cores: the two passes took 29 minutes for 64 seconds of record, which
//! is why the GPU matters; the three stems summed back to the record with a
//! correlation of 0.997, a tenth of a decibel down; and the vocal stem was
//! −27 dBFS over the lines and digital silence — zero, not quiet — in the
//! intro, the break and the outro. The words detector found the eight spoken
//! stretches and nothing else, a quarter of the record, exactly as it does on
//! the voice before it was mixed, and the record cut by this stem read back
//! all eight lines within half a second of where they were spoken, at 19
//! percent of words wrong with `base.en`: the reading the ideal stem gave in
//! the words measurement, line for line, where the built-in separator's stem
//! gave two lines, neither in place. That was with viperx's epoch 317 for the
//! voice, the default at the time. The weights came to 640 MB for the
//! RoFormer and 340 MB for `htdemucs_ft`. The ignored test `roformer_backend`
//! is the measurement.
//!
//! And through the `mlx-audio-separator` 0.1.20 in Booth.app, on GitHub's
//! macOS 15 runner, a voice from `say` over a synthetic band: 11 seconds of
//! record in 33 seconds once the models were down, and a vocal stem that
//! correlates with the voice at 1.000 while the other two do not at all.
//! `scripts/check-separators.sh` is that measurement.

use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::OnceLock;

use anyhow::{anyhow, bail, Context, Result};

use crate::audio::decode::decode_file;
use crate::audio::resample::resample;
use crate::audio::Audio;
use crate::fetch::{self, Download};

use super::{demucs, install, StemSet};

/// The names the program is installed under, in the order they are looked for.
///
/// The MLX port first: it runs only on Apple silicon, so where it is
/// installed at all it is the faster of the two, and it needs no ffmpeg. What
/// that costs is somebody with both whose port was installed without its
/// `[convert]` extra: it stops at the first model, and [`diagnose`] says what
/// to install.
pub const PROGRAMS: [&str; 2] = ["mlx-audio-separator", "audio-separator"];

/// The oldest macOS the MLX in Booth.app runs on: its wheels are built for 14,
/// where demucs beside it runs from 11.
const MLX_MACOS_MIN: u32 = 14;

/// The RoFormer the voice is taken with when nothing says otherwise.
///
/// unwa's BS-RoFormer Resurrection, a third of the size of viperx's epoch 317
/// (205 MB for 639), which both programs default to and this did until 0.2.8.
///
/// Neither program runs it properly by itself. Its published config gives the
/// hop between spectra as 441 samples where the model was trained at 512, and
/// at 441 it drops the low end of the voice. Vocal SDR on the first three
/// audible test tracks of the MUSDB18 seven-second sample, audio-separator
/// 0.49.2, 26 December 2026:
///
/// | | epoch 317 | as published, 441 | at 512 |
/// |---|---|---|---|
/// | AM Contra, Heart Peripheral | 13.7 | 9.5 | 13.8 |
/// | Al James, Schoolboy Facination | 11.8 | 7.9 | 12.1 |
/// | Angels In Amplifiers, I'm Alright | 15.1 | 7.9 | 14.2 |
///
/// So asked for by this name it is run with [`RESURRECTION_CONFIG`], from
/// [`own_dir`].
pub const VOCAL_MODEL: &str = "bs_roformer_vocals_resurrection_unwa.ckpt";

/// The files Booth keeps [`VOCAL_MODEL`] under. Names of its own, because
/// audio-separator checks a file it knows the name of against a digest, and
/// would put the published config back over the corrected one.
pub const RESURRECTION: &str = "booth_bs_roformer_resurrection.ckpt";
const RESURRECTION_CONFIG: (&str, &str) =
    ("booth_bs_roformer_resurrection.yaml", include_str!("resurrection.yaml"));

/// The list of models the programs read, with the ones Booth asks for in it
/// and nothing else. Both fetch the full list from its author only when there
/// is no file of this name, and refuse a model that is not in it.
const CATALOGUE: (&str, &str) = ("download_checks.json", include_str!("separator_models.json"));

/// The folder under a models folder that Booth fills itself.
///
/// Apart from the rest, so that the short list there does not hide every other
/// model from somebody who names one with `--roformer-model`.
fn own_dir(models: &Path) -> PathBuf {
    models.join("booth")
}

/// The demucs the rest is split with, at the high quality setting.
pub const REST_MODEL: &str = "htdemucs_ft.yaml";

/// Where to find `audio-separator` and which weights to ask it for.
#[derive(Clone, Debug)]
pub struct Config {
    /// Command to run. Defaults to `audio-separator` on `PATH`.
    pub program: OsString,
    /// The RoFormer model file for the voice: a `.ckpt` or `.yaml` name from
    /// `audio-separator --list_models`.
    pub vocal_model: String,
    /// The demucs model for drums, bass and other, likewise.
    pub rest_model: String,
    /// Test-time shifts for the demucs pass. See [`super::demucs::Config`].
    pub shifts: u32,
    /// Where `audio-separator` keeps the weights it downloads. `None` is
    /// [`Config::default_models_dir`]; its own default is under `/tmp`, which
    /// is a gigabyte fetched again after every reboot.
    pub models_dir: Option<PathBuf>,
    /// Directory the passes write into. Callers pass a temporary directory.
    pub work_dir: PathBuf,
}

impl Config {
    pub fn new(work_dir: PathBuf) -> Self {
        Self {
            program: OsString::from("audio-separator"),
            vocal_model: VOCAL_MODEL.to_string(),
            rest_model: REST_MODEL.to_string(),
            shifts: 2,
            models_dir: None,
            work_dir,
        }
    }

    /// `~/.cache/booth/models/audio-separator/`, honouring `XDG_CACHE_HOME`:
    /// beside the other weights this program is pointed at, and a place that
    /// survives a reboot.
    pub fn default_models_dir() -> Option<PathBuf> {
        let cache = std::env::var_os("XDG_CACHE_HOME")
            .map(PathBuf::from)
            .filter(|path| !path.as_os_str().is_empty())
            .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".cache")))?;
        Some(cache.join("booth").join("models").join("audio-separator"))
    }

    /// Where the weights go: the directory named, else the default.
    pub fn models_dir(&self) -> Option<PathBuf> {
        self.models_dir.clone().or_else(Self::default_models_dir)
    }

    /// [`Self::rest_model`] by the name demucs has for it.
    fn demucs(&self) -> &str {
        self.rest_model.trim_end_matches(".yaml")
    }

    /// How many progress bars the demucs pass draws. See
    /// [`super::demucs::Config::passes`].
    fn rest_passes(&self) -> u32 {
        match self.rest_model.contains("_ft") {
            true => 4,
            false => 1,
        }
    }
}

/// Where the weights both passes need are kept, for finding out which are
/// missing before either program goes and gets them.
///
/// Both programs download whatever they do not find, without asking: 205 MB
/// for the voice, and demucs's own weights for the rest. So the app puts the
/// question first and fetches them itself, and the programs, finding a file
/// under the name they look for, fetch nothing but the two lines that name
/// demucs's parts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Weights {
    /// Where Booth has the program keep them: see [`own_dir`].
    pub models: PathBuf,
    /// Where torch keeps the weights demucs fetches: see
    /// [`fetch::torch_checkpoints_dir`].
    pub torch: Option<PathBuf>,
}

impl Weights {
    /// Where they are kept when nothing says otherwise.
    pub fn usual() -> Option<Self> {
        Some(Self::under(&Config::default_models_dir()?))
    }

    fn under(models: &Path) -> Self {
        Self { models: own_dir(models), torch: fetch::torch_checkpoints_dir() }
    }

    /// The other folders demucs's weights may be in already: torch's, and the
    /// one the programs kept them in themselves until 0.2.8.
    fn elsewhere(&self) -> impl Iterator<Item = &Path> {
        self.torch.as_deref().into_iter().chain(self.models.parent())
    }

    /// The files a separation still needs, with `demucs` for the rest, or
    /// `None` for a demucs this does not know.
    ///
    /// demucs's weights already somewhere else are not missing, because
    /// [`Self::share`] puts them where the program looks. And a file
    /// of the wrong length is missing: `mlx-audio-separator` writes a download
    /// straight to its final name, so one that was cut off looks finished to
    /// everything but its size.
    pub fn missing(&self, demucs: &str) -> Option<Vec<&'static Download>> {
        let rest = fetch::demucs_weights(demucs)?;
        let voice = [&fetch::ROFORMER_VOICE].into_iter().filter(|file| !whole(file, &self.models));
        let rest = rest.iter().filter(|file| {
            !whole(file, &self.models) && !self.elsewhere().any(|dir| whole(file, dir))
        });
        Some(voice.chain(rest).collect())
    }

    /// Put demucs's weights in both of the places they are looked for, from
    /// whichever has them.
    ///
    /// `audio-separator` reads them out of its models folder.
    /// `mlx-audio-separator` wants them there and then loads them through
    /// torch as well, to convert them the first time, so without this it
    /// downloads the same 340 MB twice. A link where the two folders share a
    /// disk, so that it is not kept twice either.
    ///
    /// A failure stops nothing: the program fetches what it does not find.
    fn share(&self, demucs: &str) {
        for file in fetch::demucs_weights(demucs).unwrap_or_default() {
            let all = || self.elsewhere().chain([self.models.as_path()]);
            let Some(from) = all().find(|dir| whole(file, dir)) else { continue };
            for to in [Some(self.models.as_path()), self.torch.as_deref()].into_iter().flatten() {
                if !whole(file, to) {
                    let _ = place(&from.join(file.file), &to.join(file.file));
                }
            }
        }
    }

    /// Put what the voice pass reads in place: the list, the corrected config,
    /// and the model where nothing has fetched it yet.
    ///
    /// The app has asked and fetched by the time this runs. The command line
    /// has not, and the program cannot do it, since the name is Booth's.
    fn ready_the_voice(&self) -> Result<()> {
        std::fs::create_dir_all(&self.models)
            .with_context(|| format!("creating {}", self.models.display()))?;
        for (name, text) in [CATALOGUE, RESURRECTION_CONFIG] {
            let path = self.models.join(name);
            if std::fs::read_to_string(&path).ok().as_deref() != Some(text) {
                std::fs::write(&path, text)
                    .with_context(|| format!("writing {}", path.display()))?;
            }
        }
        if !whole(&fetch::ROFORMER_VOICE, &self.models) {
            fetch::fetch(&fetch::ROFORMER_VOICE, &self.models, &mut |_, _| {}, &|| false)?;
        }
        Ok(())
    }
}

/// Whether a file is there, and as long as it should be.
fn whole(file: &Download, dir: &Path) -> bool {
    dir.join(file.file).metadata().is_ok_and(|meta| meta.is_file() && meta.len() == file.bytes)
}

/// Link `from` at `to`, or copy it where the two are on different disks. Made
/// under another name and moved, so that a copy cut short is never taken for
/// the file.
fn place(from: &Path, to: &Path) -> std::io::Result<()> {
    if let Some(dir) = to.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let mut part = to.as_os_str().to_owned();
    part.push(format!(".{}.placing", std::process::id()));
    let part = PathBuf::from(part);
    let _ = std::fs::remove_file(&part);
    std::fs::hard_link(from, &part).or_else(|_| std::fs::copy(from, &part).map(|_| ()))?;
    std::fs::rename(&part, to)
}

/// The separator Booth.app carries, where this is running out of the app on a
/// Mac that can run it.
///
/// Worked out once: it asks the system two questions by starting programs, and
/// Settings asks this on every frame it is open.
pub fn bundled() -> Option<PathBuf> {
    static FOUND: OnceLock<Option<PathBuf>> = OnceLock::new();
    FOUND
        .get_or_init(|| demucs::carried("mlx-audio-separator").filter(|_| macos_runs_mlx()))
        .clone()
}

fn macos_runs_mlx() -> bool {
    Command::new("sw_vers").arg("-productVersion").output().is_ok_and(|out| {
        major(&String::from_utf8_lossy(&out.stdout)).is_some_and(|major| major >= MLX_MACOS_MIN)
    })
}

/// The `14` of `14.6.1`.
fn major(version: &str) -> Option<u32> {
    version.trim().split('.').next()?.parse().ok()
}

/// The program to run: the one named, or failing a name the one Booth.app
/// carries, then whichever of [`PROGRAMS`] is installed.
///
/// A name that leads nowhere is an error rather than a reason to look further:
/// somebody who has pointed at one program should not get stems from another.
pub fn find(named: Option<&Path>) -> Result<PathBuf> {
    match named.filter(|named| !named.as_os_str().is_empty()) {
        Some(named) => named_program(&from_home(named)).ok_or_else(|| {
            anyhow!(
                "there is no program at {}. Correct the path under Stem separation engine in \
                 Settings, or --roformer-bin, or leave it empty to have it looked for.",
                named.display()
            )
        }),
        None => bundled()
            .or_else(|| PROGRAMS.iter().find_map(|name| install::locate(OsStr::new(name))))
            .ok_or_else(not_installed),
    }
}

/// A program somebody named: the file itself, a bare name on the path, or a
/// folder with either program in it, such as a virtual environment or its
/// `bin`.
fn named_program(named: &Path) -> Option<PathBuf> {
    if named.is_dir() {
        return [named.to_path_buf(), named.join("bin")]
            .iter()
            .flat_map(|dir| PROGRAMS.map(|name| dir.join(name)))
            .find(|path| path.is_file());
    }
    install::locate(named.as_os_str())
}

/// `~/x` as a shell would read it. A path typed into a window has had no shell
/// to do it.
fn from_home(path: &Path) -> PathBuf {
    match (path.strip_prefix("~"), std::env::var_os("HOME")) {
        (Ok(rest), Some(home)) => PathBuf::from(home).join(rest),
        _ => path.to_path_buf(),
    }
}

fn not_installed() -> anyhow::Error {
    anyhow!(
        "neither audio-separator nor mlx-audio-separator was found. Install one: \
         `pipx install --python python3.12 \"audio-separator[cpu]\"` (`[gpu]` on an NVIDIA \
         card), or on Apple silicon `pipx install --python python3.12 \
         \"mlx-audio-separator[convert]\"`. If it is installed somewhere else, give its path \
         under Stem separation engine in Settings, or with --roformer-bin. Or use demucs instead."
    )
}

/// The two runs of the program, and what each is for.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
enum Pass {
    /// The record to a voice and an instrumental.
    Voice,
    /// The instrumental to drums, bass and other.
    Rest,
}

impl Pass {
    fn model(self, config: &Config) -> &str {
        match self {
            Pass::Voice if config.vocal_model == VOCAL_MODEL => RESURRECTION,
            Pass::Voice => &config.vocal_model,
            Pass::Rest => &config.rest_model,
        }
    }

    /// Where the program keeps this pass's model: Booth's own folder for one
    /// Booth knows, and the models folder for any other.
    fn models_dir(self, config: &Config) -> Option<PathBuf> {
        let models = config.models_dir()?;
        let known = match self {
            Pass::Voice => config.vocal_model == VOCAL_MODEL,
            Pass::Rest => fetch::demucs_weights(config.demucs()).is_some(),
        };
        Some(if known { own_dir(&models) } else { models })
    }

    /// Where this pass writes, under the work directory.
    fn dir(self, config: &Config) -> PathBuf {
        config.work_dir.join(match self {
            Pass::Voice => "voice",
            Pass::Rest => "rest",
        })
    }

    /// The names the stems are asked to be written under, so they can be
    /// found without knowing how the program names files this week. Every
    /// stem any of its models emits is named, since a key for a stem a model
    /// does not produce costs nothing.
    fn output_names(self) -> &'static str {
        match self {
            Pass::Voice => {
                r#"{"Vocals": "vocals", "Instrumental": "instrumental", "Other": "other", "Drums": "drums"}"#
            }
            Pass::Rest => {
                r#"{"Vocals": "vocals", "Drums": "drums", "Bass": "bass", "Other": "other", "Guitar": "guitar", "Piano": "piano"}"#
            }
        }
    }

    /// The share of the whole run this pass is, for one progress figure
    /// across both: the RoFormer and a bag of four demucs models take about
    /// as long as each other.
    fn progress_range(self) -> (u8, u8) {
        match self {
            Pass::Voice => (0, 50),
            Pass::Rest => (50, 99),
        }
    }
}

/// Separate `input` by invoking `audio-separator` twice, reporting progress as
/// it goes.
///
/// Takes the path rather than decoded audio because the program reads files
/// itself. `on_progress` is called with a percentage, 0 to 99, as the work
/// goes on; it is minutes a track on a CPU.
pub fn separate(input: &Path, config: &Config, on_progress: &dyn Fn(u8)) -> Result<StemSet> {
    let input = input.canonicalize().with_context(|| format!("resolving {}", input.display()))?;
    // Decoded for its rate and its length, which the stems come back at. A
    // second or two, against the minutes the separation takes.
    let record = decode_file(&input).with_context(|| format!("reading {}", input.display()))?;

    for pass in [Pass::Voice, Pass::Rest] {
        let dir = pass.dir(config);
        std::fs::create_dir_all(&dir).with_context(|| format!("creating {}", dir.display()))?;
    }
    if let Some(models) = config.models_dir() {
        std::fs::create_dir_all(&models)
            .with_context(|| format!("creating {}", models.display()))?;
        // Before a model is fetched for a program that is not there to use it.
        if install::locate(&config.program).is_none() {
            return Err(missing(&config.program, std::io::ErrorKind::NotFound.into()));
        }
        let weights = Weights::under(&models);
        if config.vocal_model == VOCAL_MODEL {
            weights.ready_the_voice()?;
        }
        weights.share(config.demucs());
    }

    run(config, Pass::Voice, &input, on_progress)?;
    let voice_dir = Pass::Voice.dir(config);
    let vocals = read_stem(&voice_dir, "vocals", "Vocals")?;
    let instrumental = find_instrumental(&voice_dir)?;

    run(config, Pass::Rest, &instrumental, on_progress)?;
    let (drums, melody) = load_rest(&Pass::Rest.dir(config))?;

    Ok(StemSet {
        vocals: shaped_like(vocals, &record),
        melody: shaped_like(melody, &record),
        drums: shaped_like(drums, &record),
    })
}

/// The command for one pass, built where a test can read it back.
fn command(config: &Config, pass: Pass, input: &Path) -> Command {
    let mut command = Command::new(&config.program);
    command
        .arg(input)
        .arg("--model_filename")
        .arg(pass.model(config))
        .arg("--output_dir")
        .arg(pass.dir(config))
        // An intermediate, read straight back in: the cheapest thing to write
        // and to read.
        .arg("--output_format")
        .arg("WAV")
        .arg("--custom_output_names")
        .arg(pass.output_names());
    if let Some(models) = pass.models_dir(config) {
        command.arg("--model_file_dir").arg(models);
    }
    if pass == Pass::Rest {
        command.arg("--demucs_shifts").arg(config.shifts.to_string());
    }
    if let Some(path) = path_with_ffmpeg() {
        command.env("PATH", path);
    }
    command
}

/// The `PATH` to run the program with, where this one's has no ffmpeg on it
/// and there is one elsewhere.
///
/// audio-separator runs `ffmpeg` by its bare name and will not start without
/// it. Started from the Finder, Booth has launchd's `PATH`, so one installed
/// with Homebrew is invisible to it however the program itself was found.
fn path_with_ffmpeg() -> Option<OsString> {
    if install::find_executable("ffmpeg").is_some() {
        return None;
    }
    let dir = crate::audio::ffmpeg::find()?.parent()?.to_path_buf();
    let path = std::env::var_os("PATH").unwrap_or_default();
    std::env::join_paths(std::env::split_paths(&path).chain([dir])).ok()
}

fn run(config: &Config, pass: Pass, input: &Path, on_progress: &dyn Fn(u8)) -> Result<()> {
    let mut command = command(config, pass, input);
    // Piped for the reasons demucs' is: a window should not have the program
    // writing over its terminal, and a stream nothing reads is how a child
    // deadlocks. Its logging and its progress bars both go to stderr.
    command.stdout(Stdio::null()).stderr(Stdio::piped());

    let mut child = command.spawn().map_err(|e| missing(&config.program, e))?;
    let (from, to) = pass.progress_range();
    let passes = match pass {
        Pass::Voice => 1,
        Pass::Rest => config.rest_passes(),
    };
    let stderr = match child.stderr.take() {
        Some(stream) => super::demucs::read_progress(stream, passes, &|percent| {
            let span = (to - from) as f32;
            on_progress(from + (percent as f32 / 100.0 * span) as u8)
        }),
        None => String::new(),
    };
    let status = child.wait().map_err(|e| anyhow!("waiting for {:?}: {e}", config.program))?;
    if !status.success() {
        let last = stderr.trim().lines().last().unwrap_or("no output");
        match diagnose(&stderr, config) {
            Some(hint) => bail!("{} exited with {status}: {last}\n\n{hint}", name(config)),
            None => bail!("{} exited with {status}: {last}", name(config)),
        }
    }
    on_progress(to);
    Ok(())
}

/// What to say when the program could not be started.
fn missing(program: &OsString, e: std::io::Error) -> anyhow::Error {
    if e.kind() != std::io::ErrorKind::NotFound {
        return anyhow!("could not run {program:?}: {e}");
    }
    not_installed().context(format!("could not run {program:?}"))
}

/// What the program calls itself, for a message about it.
fn name(config: &Config) -> String {
    Path::new(&config.program).file_name().unwrap_or(&config.program).to_string_lossy().into_owned()
}

/// Recognise failures whose cause is not obvious from the traceback.
fn diagnose(stderr: &str, config: &Config) -> Option<String> {
    // mlx-audio-separator's own words, from its 0.1.20 source. Before the
    // general case below, because the traceback holds "No module named
    // 'torch'" as well, and that answer would install the other program.
    let cannot_convert = [
        "PyTorch is required to convert",
        "requires the [convert] extras",
        "PyTorch 2.6 or newer is required",
    ]
    .iter()
    .any(|sign| stderr.contains(sign));
    if cannot_convert {
        return Some(
            "mlx-audio-separator converts each model the first time it uses it, with a PyTorch \
             that a plain install leaves out. Install it with that included: \
             `uv tool install --force --python 3.12 \"mlx-audio-separator[convert]\"`, or \
             `pipx install --force --python python3.12 \"mlx-audio-separator[convert]\"`."
                .to_string(),
        );
    }
    // Measured, on a Mac whose pipx ran Python 3.14: the RoFormer code checks
    // its own types with beartype, audio-separator pins beartype below 0.19,
    // and that beartype predates 3.14, where `Callable | None` became a
    // different kind of object at run time. It dies instantiating the model.
    if stderr.contains("unsupported by @beartype") {
        return Some(
            "audio-separator's RoFormer code checks its own types with beartype, and the \
             beartype it pins predates Python 3.14, where `Callable | None` became a different \
             kind of object at run time. Install it under Python 3.12 or 3.13 instead: \
             `uv tool install --python 3.12 \"audio-separator[cpu]\"`, or \
             `pipx install --python python3.12 \"audio-separator[cpu]\"` (`pipx reinstall` with \
             the same flag if it is already there)."
                .to_string(),
        );
    }
    // Measured: a fresh install refuses to start without it, before any model
    // is looked at, with a traceback that ends in this line.
    if stderr.contains("No such file or directory: 'ffmpeg'") {
        return Some(
            "audio-separator shells out to ffmpeg and will not start without it. Install \
             ffmpeg — `brew install ffmpeg`, or your package manager's — and run this again."
                .to_string(),
        );
    }
    if stderr.contains("No module named 'torch'")
        || stderr.contains("No module named 'onnxruntime'")
    {
        return Some(
            "audio-separator is installed without the runtime behind it. The extra is not \
             optional: install it as `audio-separator[cpu]` or `audio-separator[gpu]`."
                .to_string(),
        );
    }
    if stderr.contains("out of memory") {
        return Some(
            "the model did not fit in the GPU's memory. A shorter --mdxc_segment_size is \
             audio-separator's own answer; running it on the CPU is the other."
                .to_string(),
        );
    }
    let could_not_fetch = ["Max retries exceeded", "HTTPSConnectionPool", "Failed to download"]
        .iter()
        .any(|sign| stderr.contains(sign));
    if could_not_fetch {
        let where_ = config
            .models_dir()
            .map(|dir| dir.display().to_string())
            .unwrap_or_else(|| "its model directory".to_string());
        return Some(format!(
            "audio-separator fetches a model the first time it is asked for it, and could not. \
             It needs the network once per model; the files go in {where_}, and stay."
        ));
    }
    None
}

/// Read a stem the program wrote: under the name it was asked to use, or
/// failing that under its own naming, `<input>_(<Stem>)_<model>.<ext>`.
fn find_stem(dir: &Path, asked: &str, tag: &str) -> Result<PathBuf> {
    for extension in ["wav", "flac"] {
        let path = dir.join(format!("{asked}.{extension}"));
        if path.is_file() {
            return Ok(path);
        }
    }
    let marker = format!("({})", tag.to_lowercase());
    let mut found: Vec<PathBuf> = std::fs::read_dir(dir)
        .with_context(|| format!("listing {}", dir.display()))?
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| {
            path.file_name().map(|name| name.to_string_lossy().to_lowercase()).is_some_and(|name| {
                name.contains(&marker) && (name.ends_with(".wav") || name.ends_with(".flac"))
            })
        })
        .collect();
    found.sort();
    found
        .into_iter()
        .next()
        .ok_or_else(|| anyhow!("audio-separator produced no {asked} stem in {}", dir.display()))
}

/// Everything but the voice, from the voice pass.
///
/// A model is free to call that what it likes, and they do: viperx's says
/// "Instrumental" and unwa's Resurrection says "other". But a model with a
/// stem for each instrument says "other" too, and means only what is left
/// after them, so it is taken for the band only where there are no drums
/// beside it.
fn find_instrumental(dir: &Path) -> Result<PathBuf> {
    find_stem(dir, "instrumental", "Instrumental").or_else(|missing| {
        match find_stem(dir, "drums", "Drums") {
            Ok(_) => Err(missing.context(
                "this model splits the band into instruments, and one that gives the voice and \
                 everything else is needed",
            )),
            Err(_) => find_stem(dir, "other", "Other").map_err(|_| missing),
        }
    })
}

fn read_stem(dir: &Path, asked: &str, tag: &str) -> Result<Audio> {
    decode_file(&find_stem(dir, asked, tag)?)
}

/// Fold what the demucs pass wrote into drums and melody.
///
/// Melody is other and bass, as in the demucs backend, plus whatever else a
/// six-stem model puts out, plus any voice demucs still heard in the
/// instrumental: that is a residue the RoFormer left in the band, and it
/// belongs with the band rather than nowhere.
fn load_rest(dir: &Path) -> Result<(Audio, Audio)> {
    let drums = read_stem(dir, "drums", "Drums")?;
    let mut melody = read_stem(dir, "other", "Other")?;
    for (asked, tag) in
        [("bass", "Bass"), ("guitar", "Guitar"), ("piano", "Piano"), ("vocals", "Vocals")]
    {
        if let Ok(part) = read_stem(dir, asked, tag) {
            melody.add_assign(&part).with_context(|| format!("folding {asked} into the melody"))?;
        }
    }
    Ok((drums, melody))
}

/// A stem at the record's rate and length.
///
/// The program works at 44.1 kHz whatever it is given and may be a few frames
/// out either way; the stems of a record have its rate and its length, so a
/// deck can compare them, and so the three line up with one another.
fn shaped_like(mut stem: Audio, record: &Audio) -> Audio {
    if stem.sample_rate != record.sample_rate {
        let planes = stem
            .planes
            .iter()
            .map(|plane| resample(plane, stem.sample_rate, record.sample_rate))
            .collect();
        stem = Audio { sample_rate: record.sample_rate, planes };
    }
    for plane in &mut stem.planes {
        plane.resize(record.frames(), 0.0);
    }
    stem
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args_of(command: &Command) -> Vec<String> {
        command.get_args().map(|arg| arg.to_string_lossy().into_owned()).collect()
    }

    fn after<'a>(args: &'a [String], flag: &str) -> Option<&'a str> {
        args.iter().position(|arg| arg == flag).and_then(|at| args.get(at + 1)).map(String::as_str)
    }

    #[test]
    fn a_model_somebody_names_is_run_from_the_programs_own_list_and_not_booths() {
        let mut config = Config::new(PathBuf::from("/work"));
        config.models_dir = Some(PathBuf::from("/models"));
        config.vocal_model = "vocals_mel_band_roformer.ckpt".into();
        config.rest_model = "hdemucs_mmi.yaml".into();
        for (pass, model) in
            [(Pass::Voice, "vocals_mel_band_roformer.ckpt"), (Pass::Rest, "hdemucs_mmi.yaml")]
        {
            let args = args_of(&command(&config, pass, Path::new("/song.flac")));
            assert_eq!(after(&args, "--model_filename"), Some(model));
            assert_eq!(after(&args, "--model_file_dir"), Some("/models"));
        }
    }

    #[test]
    fn the_list_the_programs_read_has_every_model_booth_asks_them_for() {
        let list: serde_json::Value = serde_json::from_str(CATALOGUE.1).unwrap();
        let voice = &list["roformer_download_list"];
        let voice = voice.as_object().unwrap().values().next().unwrap();
        assert_eq!(voice[RESURRECTION], RESURRECTION_CONFIG.0);
        for (model, files) in fetch::DEMUCS_WEIGHTS {
            let entry = &list["demucs_download_list"][format!("Demucs v4: {model}")];
            assert!(entry[format!("{model}.yaml")].is_string(), "{model}");
            for file in files {
                assert_eq!(entry[file.file], file.url);
            }
        }
    }

    #[test]
    fn resurrection_is_run_with_the_hop_it_was_trained_at() {
        // The published config says 441, and its own chunk says otherwise.
        let config = RESURRECTION_CONFIG.1;
        let number = |key: &str| -> u32 {
            let line = config.lines().find_map(|line| line.trim().strip_prefix(key)).unwrap();
            line.trim_start_matches(':').trim().parse().unwrap()
        };
        assert_eq!(number("stft_hop_length"), 512);
        assert_eq!(number("chunk_size"), number("stft_hop_length") * (number("dim_t") - 1));
    }

    /// Two empty folders, for the models and for torch's.
    fn weights(name: &str) -> Weights {
        let root = std::env::temp_dir().join(format!("booth-rofo-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let (models, torch) = (root.join("models"), root.join("torch"));
        std::fs::create_dir_all(&models).unwrap();
        std::fs::create_dir_all(&torch).unwrap();
        Weights { models, torch: Some(torch) }
    }

    /// A file of a given length and no bytes to speak of.
    fn sized(dir: &Path, file: &Download, bytes: u64) {
        std::fs::File::create(dir.join(file.file)).unwrap().set_len(bytes).unwrap();
    }

    #[test]
    fn a_model_cut_off_part_way_is_missing_though_its_name_is_there() {
        let weights = weights("cut");
        let voice = &fetch::ROFORMER_VOICE;
        let demucs = &fetch::demucs_weights("htdemucs").unwrap()[0];
        assert_eq!(weights.missing("htdemucs").unwrap(), [voice, demucs]);
        sized(&weights.models, voice, voice.bytes - 1);
        assert_eq!(weights.missing("htdemucs").unwrap(), [voice, demucs]);
        sized(&weights.models, voice, voice.bytes);
        assert_eq!(weights.missing("htdemucs").unwrap(), [demucs]);
        assert!(weights.missing("mdx_extra").is_none(), "one this knows nothing of");
    }

    #[test]
    fn demucs_s_weights_from_before_booth_had_a_folder_of_its_own_are_used() {
        let weights = weights("before");
        let file = &fetch::demucs_weights("htdemucs").unwrap()[0];
        sized(weights.models.parent().unwrap(), file, file.bytes);
        assert_eq!(weights.missing("htdemucs").unwrap(), [&fetch::ROFORMER_VOICE]);
        weights.share("htdemucs");
        assert!(whole(file, &weights.models) && whole(file, weights.torch.as_ref().unwrap()));
    }

    #[test]
    fn demucs_s_weights_in_either_folder_are_put_in_both_and_a_cut_off_one_in_neither() {
        let weights = weights("share");
        let torch = weights.torch.clone().unwrap();
        let files = fetch::demucs_weights("htdemucs_ft").unwrap();
        sized(&torch, &files[0], files[0].bytes);
        sized(&weights.models, &files[1], files[1].bytes);
        sized(&weights.models, &files[2], 10);
        weights.share("htdemucs_ft");
        for file in &files[..2] {
            assert!(whole(file, &weights.models) && whole(file, &torch), "{}", file.file);
        }
        assert!(!torch.join(files[2].file).exists(), "half a file was handed on");
        assert!(!torch.join(files[3].file).exists());
        let left = std::fs::read_dir(&torch).unwrap().count();
        assert_eq!(left, 2, "something was left half placed");
    }

    #[test]
    fn the_voice_pass_asks_the_roformer_for_the_voice_and_the_instrumental_by_name() {
        let mut config = Config::new(PathBuf::from("/work"));
        config.models_dir = Some(PathBuf::from("/models"));
        let args = args_of(&command(&config, Pass::Voice, Path::new("/music/song.flac")));

        assert_eq!(args[0], "/music/song.flac");
        assert_eq!(after(&args, "--model_filename"), Some(RESURRECTION));
        assert_eq!(after(&args, "--output_dir"), Some("/work/voice"));
        assert_eq!(after(&args, "--output_format"), Some("WAV"));
        assert_eq!(after(&args, "--model_file_dir"), Some("/models/booth"));
        let names = after(&args, "--custom_output_names").expect("the stems were not named");
        assert!(names.contains(r#""Vocals": "vocals""#), "{names}");
        assert!(names.contains(r#""Instrumental": "instrumental""#), "{names}");
        assert!(!args.contains(&"--demucs_shifts".to_string()), "no demucs in the voice pass");
    }

    #[test]
    fn the_rest_pass_runs_demucs_on_the_instrumental_with_the_shifts_asked_for() {
        let mut config = Config::new(PathBuf::from("/work"));
        config.shifts = 0;
        config.rest_model = "htdemucs.yaml".into();
        let args =
            args_of(&command(&config, Pass::Rest, Path::new("/work/voice/instrumental.wav")));

        assert_eq!(args[0], "/work/voice/instrumental.wav");
        assert_eq!(after(&args, "--model_filename"), Some("htdemucs.yaml"));
        assert_eq!(after(&args, "--output_dir"), Some("/work/rest"));
        assert_eq!(after(&args, "--demucs_shifts"), Some("0"));
        let names = after(&args, "--custom_output_names").unwrap();
        for stem in ["Drums", "Bass", "Other", "Guitar", "Piano", "Vocals"] {
            assert!(names.contains(&format!(r#""{stem}": "#)), "{stem} is not named in {names}");
        }
    }

    #[test]
    fn the_weights_live_beside_this_programs_other_models_unless_said_otherwise() {
        let config = Config::new(PathBuf::from("/work"));
        let dir = config.models_dir().expect("no home directory");
        assert!(dir.ends_with("booth/models/audio-separator"), "{}", dir.display());

        let mut named = Config::new(PathBuf::from("/work"));
        named.models_dir = Some(PathBuf::from("/elsewhere"));
        assert_eq!(named.models_dir(), Some(PathBuf::from("/elsewhere")));
    }

    #[test]
    fn a_fine_tuned_demucs_draws_four_bars_and_the_rest_draw_one() {
        let mut config = Config::new(PathBuf::from("/work"));
        assert_eq!(config.rest_passes(), 4, "{}", config.rest_model);
        config.rest_model = "htdemucs.yaml".into();
        assert_eq!(config.rest_passes(), 1);
    }

    /// Write a short mono wav, for tests that need a stem on disk.
    fn wav(path: &Path, samples: &[f32]) {
        let spec = hound::WavSpec {
            channels: 1,
            sample_rate: 44_100,
            bits_per_sample: 16,
            sample_format: hound::SampleFormat::Int,
        };
        let mut writer = hound::WavWriter::create(path, spec).unwrap();
        for sample in samples {
            writer.write_sample((sample * i16::MAX as f32) as i16).unwrap();
        }
        writer.finalize().unwrap();
    }

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("musicai-roformer-{name}"));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn a_stem_is_found_under_the_name_asked_for_or_under_the_programs_own() {
        let dir = scratch("naming");
        // The program honoured the names it was given.
        wav(&dir.join("vocals.wav"), &[0.1; 100]);
        assert_eq!(find_stem(&dir, "vocals", "Vocals").unwrap(), dir.join("vocals.wav"));
        // Or it did not, and wrote its own: `<input>_(<Stem>)_<model>.wav`.
        let own = dir.join("song_(Instrumental)_model_bs_roformer_ep_317_sdr_12.9755.wav");
        wav(&own, &[0.1; 100]);
        assert_eq!(find_stem(&dir, "instrumental", "Instrumental").unwrap(), own);
        // unwa's Resurrection calls the band "other".
        std::fs::remove_file(&own).unwrap();
        wav(&dir.join("other.wav"), &[0.1; 100]);
        assert_eq!(find_instrumental(&dir).unwrap(), dir.join("other.wav"));
        // So does a model of six stems, and there it is a part of the band.
        wav(&dir.join("drums.wav"), &[0.1; 100]);
        assert!(find_instrumental(&dir).is_err());
        std::fs::remove_file(dir.join("drums.wav")).unwrap();
        // And a stem that was never written is said to be missing.
        let err = find_stem(&dir, "drums", "Drums").unwrap_err();
        assert!(err.to_string().contains("no drums stem"), "{err}");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn the_rest_folds_into_drums_and_a_melody_of_everything_else() {
        let dir = scratch("folding");
        wav(&dir.join("drums.wav"), &[0.5; 10]);
        wav(&dir.join("other.wav"), &[0.1; 10]);
        wav(&dir.join("bass.wav"), &[0.2; 10]);
        wav(&dir.join("guitar.wav"), &[0.1; 10]);
        // A trace of voice demucs heard in the instrumental stays in the band.
        wav(&dir.join("vocals.wav"), &[0.05; 10]);

        let (drums, melody) = load_rest(&dir).unwrap();
        assert!((drums.planes[0][0] - 0.5).abs() < 0.001, "{}", drums.planes[0][0]);
        assert!((melody.planes[0][0] - 0.45).abs() < 0.001, "{}", melody.planes[0][0]);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_stem_comes_back_at_the_records_rate_and_length() {
        let record = Audio::new(48_000, vec![vec![0.0; 48_000]; 2]).unwrap();
        // What the program hands back: 44.1 kHz, a few frames short.
        let stem = Audio::new(44_100, vec![vec![0.25; 44_000]; 2]).unwrap();
        let shaped = shaped_like(stem, &record);
        assert_eq!(shaped.sample_rate, 48_000);
        assert_eq!(shaped.frames(), 48_000);
        assert_eq!(shaped.channels(), 2);
        // The audio came along: a steady level stays a steady level.
        assert!((shaped.planes[0][24_000] - 0.25).abs() < 0.01, "{}", shaped.planes[0][24_000]);
        // A stem already at the record's rate is only trimmed or padded.
        let long = Audio::new(48_000, vec![vec![0.5; 48_010]]).unwrap();
        assert_eq!(shaped_like(long, &record).frames(), 48_000);
    }

    #[test]
    fn a_missing_program_says_what_to_install_and_what_else_to_use() {
        let dir = scratch("missing");
        let input = dir.join("song.wav");
        wav(&input, &[0.1; 4_410]);
        let mut config = Config::new(dir.join("work"));
        config.program = OsString::from("definitely-not-a-real-audio-separator");
        config.models_dir = Some(dir.join("models"));

        let err = format!("{:#}", separate(&input, &config, &|_| {}).unwrap_err());
        assert!(err.contains("audio-separator[cpu]"), "{err}");
        assert!(err.contains("mlx-audio-separator[convert]"), "{err}");
        assert!(err.contains("use demucs instead"), "{err}");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// Something for [`find`] to find: a file, since that is all it asks for.
    fn program(path: &Path) -> PathBuf {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, "").unwrap();
        path.to_path_buf()
    }

    #[test]
    fn a_program_named_is_the_one_run_whatever_it_is_called() {
        let dir = scratch("named");
        let mine = program(&dir.join("my-separator"));
        assert_eq!(find(Some(&mine)).unwrap(), mine);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_folder_named_gives_whichever_of_the_two_programs_is_in_it() {
        let dir = scratch("folder");
        let original = program(&dir.join("venv/bin/audio-separator"));
        assert_eq!(find(Some(&dir.join("venv"))).unwrap(), original, "a virtual environment");
        assert_eq!(find(Some(&dir.join("venv/bin"))).unwrap(), original, "its bin");
        let mlx = program(&dir.join("venv/bin/mlx-audio-separator"));
        assert_eq!(find(Some(&dir.join("venv"))).unwrap(), mlx, "the MLX port first");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_name_that_leads_nowhere_is_said_rather_than_swapped_for_another_program() {
        let err = find(Some(Path::new("/nowhere/audio-separator"))).unwrap_err().to_string();
        assert!(err.contains("/nowhere/audio-separator"), "{err}");
        assert!(err.contains("Settings"), "{err}");
    }

    #[test]
    fn a_tilde_typed_into_a_window_is_the_home_folder() {
        let home = PathBuf::from(std::env::var_os("HOME").expect("no home directory"));
        assert_eq!(from_home(Path::new("~/bin/x")), home.join("bin/x"));
        assert_eq!(from_home(Path::new("/opt/x")), PathBuf::from("/opt/x"));
    }

    #[test]
    fn the_major_version_of_macos_is_read_off_what_sw_vers_prints() {
        assert_eq!(major("14.6.1\n"), Some(14));
        assert_eq!(major("26\n"), Some(26));
        assert_eq!(major(""), None);
    }

    #[test]
    fn an_mlx_program_without_its_converter_is_told_to_install_that_and_not_the_other_program() {
        // Its traceback carries the ordinary complaint about torch too, which
        // on its own means the other program without its runtime.
        let config = Config::new(PathBuf::from("/work"));
        let stderr = "ModuleNotFoundError: No module named 'torch'\n\
                      During handling of the above exception, another exception occurred:\n\
                      ImportError: PyTorch is required to convert checkpoint /m/x.ckpt to MLX format.";
        let hint = diagnose(stderr, &config).expect("the missing converter was not recognised");
        assert!(hint.contains("mlx-audio-separator[convert]"), "{hint}");
        assert!(!hint.contains("[cpu]"), "{hint}");
    }

    #[test]
    fn a_python_too_new_for_its_beartype_is_explained() {
        // What a Mac whose pipx ran Python 3.14 said, word for word: the model
        // never loads, and nothing in the message says which Python to use.
        let config = Config::new(PathBuf::from("/work"));
        let stderr = "RuntimeError: Failed to instantiate Roformer model: Method \
                      audio_separator.separator.uvr_lib_v5.roformer.bs_roformer.BSRoformer.__init__() \
                      parameter \"stft_window_fn\" type hint collections.abc.Callable | None either \
                      PEP-noncompliant or currently unsupported by @beartype.. This may be due to \
                      missing parameters or configuration validation failures.";
        let hint = diagnose(stderr, &config).expect("the beartype failure was not recognised");
        assert!(hint.contains("Python 3.12 or 3.13"), "{hint}");
        assert!(hint.contains("--python 3.12"), "{hint}");
    }

    #[test]
    fn a_missing_ffmpeg_is_explained() {
        // What a fresh install says, measured: it checks for ffmpeg before it
        // looks at a model, and dies on the check.
        let config = Config::new(PathBuf::from("/work"));
        let stderr = "    ffmpeg_version_output = subprocess.check_output([\"ffmpeg\", \"-version\"], text=True)\n\
                      FileNotFoundError: [Errno 2] No such file or directory: 'ffmpeg'\n";
        let hint = diagnose(stderr, &config).expect("ffmpeg was not recognised");
        assert!(hint.contains("brew install ffmpeg"), "{hint}");
    }

    #[test]
    fn a_runtime_that_is_missing_is_explained_and_so_is_a_fetch_that_failed() {
        let config = Config::new(PathBuf::from("/work"));
        let hint = diagnose("ModuleNotFoundError: No module named 'torch'", &config).unwrap();
        assert!(hint.contains("audio-separator[cpu]"), "{hint}");
        let hint = diagnose(
            "requests.exceptions.ConnectionError: HTTPSConnectionPool(host='huggingface.co')",
            &config,
        )
        .unwrap();
        assert!(hint.contains("once per model"), "{hint}");
        assert!(diagnose("RuntimeError: CUDA out of memory", &config).is_some());
        assert!(diagnose("ValueError: something else", &config).is_none());
    }

    #[test]
    fn progress_runs_from_the_voice_pass_into_the_rest_pass_without_going_back() {
        assert_eq!(Pass::Voice.progress_range(), (0, 50));
        assert_eq!(Pass::Rest.progress_range(), (50, 99));
    }
}
