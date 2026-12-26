//! Command-line surface.

use std::path::PathBuf;

use clap::{Args, Parser, Subcommand};

use crate::audio::encode::Codec;
use crate::normalize::PeakPolicy;
use crate::stems::install::InstallPolicy;
use crate::stems::{Backend, Stem};
use crate::tag::OnExisting;

#[derive(Parser, Debug)]
#[command(
    name = "booth-cli",
    version,
    about = "Loudness-normalize, tag and stem-separate mp3, flac and wav files, locally",
    // With no subcommand the arguments below are the `run` pipeline's, so
    // `booth-cli ~/Music` does the lot. With one, they belong to it instead.
    args_conflicts_with_subcommands = true,
    subcommand_negates_reqs = true,
    max_term_width = 100
)]
pub struct Cli {
    #[command(subcommand)]
    pub command: Option<Command>,

    /// The pipeline's arguments, used when no subcommand is given.
    ///
    /// Not an `Option`: a required argument inside an optional group is a
    /// contradiction clap resolves by never filling the group in, which is
    /// exactly the bug it looks like. `subcommand_negates_reqs` is what makes
    /// the paths optional when a subcommand supplies its own.
    #[command(flatten)]
    pub run: RunArgs,

    /// Worker threads. Defaults to one per core.
    #[arg(long, short = 'j', global = true, value_name = "N")]
    pub jobs: Option<usize>,

    /// Say what each step is doing, on stderr.
    ///
    /// Which file went where, how long it took, and what was read back to
    /// check it. A drive write is several of these lines per file, so it is
    /// off unless asked for — and the run that wants them is the one that has
    /// already gone wrong.
    #[arg(long, short = 'v', global = true)]
    pub verbose: bool,
}

#[derive(Subcommand, Debug)]
pub enum Command {
    /// Report loudness and peak levels without changing anything.
    Analyze(AnalyzeArgs),
    /// Say what kind of record each file is, with the Discogs genre model.
    Genre(GenreArgs),
    /// Write the per-track analysis files a Pioneer/AlphaTheta player reads.
    Anlz(AnlzArgs),
    /// Build a whole USB drive a Pioneer/AlphaTheta player can browse.
    Export(ExportArgs),
    /// Add files to every rekordbox USB drive plugged in, keeping everything
    /// already on them.
    Add(AddArgs),
    /// Say what each generation of player will see on a drive, and where its
    /// two databases disagree. Reads; changes nothing.
    Audit(AuditArgs),
    /// Bring files to a consistent loudness.
    Normalize(NormalizeArgs),
    /// Normalize, tag and separate, in one pass. This is what running
    /// `booth-cli` with no subcommand does.
    Run(RunArgs),
    /// Split files into vocals, melody and drums.
    Stems(StemsArgs),
    /// Identify files by sound and write metadata tags from MusicBrainz.
    Tag(TagArgs),
    /// Read rekordbox's own encrypted libraries.
    #[command(subcommand)]
    Rekordbox(RekordboxCommand),
    /// Put a drive image into a CDJ-3000 emulator's USB slot.
    Emulator(EmulatorArgs),
    /// Say what a drive's My Settings files set the players and the mixer to,
    /// and anything in them nobody has named yet. Reads; changes nothing.
    Settings(SettingsArgs),
    /// Fetch the genre model, or a speech recogniser's weights, into the cache
    /// they are looked for in, `~/.cache/booth/models/`.
    Fetch(FetchArgs),
}

/// Where to send an image, and which emulator to send it to.
#[derive(Args, Debug, Clone)]
pub struct EmulatorArgs {
    /// The image to put in the slot.
    ///
    /// The one `export --image` writes. It is handed over by path and opened
    /// by the emulator, not by this program, so it has to be somewhere that
    /// process can reach.
    #[arg(long, value_name = "FILE")]
    pub image: PathBuf,

    /// Where the emulator is listening for machine-protocol calls.
    ///
    /// Its first instance is 4445 and each further one is a port along, so
    /// this is what to change when a second emulator is the one in front of
    /// you.
    #[arg(long, default_value_t = crate::emulator::DEFAULT_PORT, value_name = "PORT")]
    pub port: u16,

    /// The host it is listening on. Loopback, unless it is on another machine.
    #[arg(long, default_value = "127.0.0.1", value_name = "HOST")]
    pub host: String,

    /// Fail rather than falling back to showing the image in a file manager.
    ///
    /// For scripts, where opening a window on somebody's desktop is not a
    /// success and should not read as one.
    #[arg(long)]
    pub no_reveal: bool,
}

/// What to fetch.
#[derive(clap::Args, Debug)]
pub struct FetchArgs {
    #[arg(value_enum)]
    pub what: Fetchable,
}

/// The files `fetch` knows: where each comes from, its size and its digest
/// are in [`crate::fetch`].
#[derive(Copy, Clone, Debug, PartialEq, Eq, clap::ValueEnum)]
pub enum Fetchable {
    /// The genre model, Discogs-EffNet: 18 MB.
    Genre,
    /// whisper.cpp's large-v3-turbo weights, the ones to cue from: 1.6 GB.
    Turbo,
    /// whisper.cpp's base.en weights, to try the words with: 148 MB.
    Base,
}

impl Fetchable {
    pub fn download(self) -> &'static crate::fetch::Download {
        match self {
            Fetchable::Genre => &crate::fetch::GENRE_MODEL,
            Fetchable::Turbo => &crate::fetch::WHISPER_MODELS[0],
            Fetchable::Base => &crate::fetch::WHISPER_MODELS[1],
        }
    }
}

/// Which settings to read.
#[derive(clap::Args, Debug)]
pub struct SettingsArgs {
    /// A drive, its `PIONEER` folder, or one of `MYSETTING.DAT`,
    /// `MYSETTING2.DAT`, `DJMMYSETTING.DAT` and `DEVSETTING.DAT`.
    pub path: PathBuf,
}

/// Which drive to audit.
#[derive(clap::Args, Debug)]
pub struct AuditArgs {
    /// The mounted drive, or a folder laid out as one: the directory holding
    /// `PIONEER` and `Contents`.
    pub drive: PathBuf,

    /// The key for the drive's OneLibrary database. Every drive uses the same
    /// one and this build carries it; defaults to `ONELIBRARY_KEY`, then to
    /// the built-in one.
    #[arg(long, value_name = "KEY")]
    pub onelibrary_key: Option<String>,
}

#[derive(Subcommand, Debug)]
pub enum RekordboxCommand {
    /// List what is in a rekordbox library, without changing anything.
    ///
    /// Point it at `master.db` from a rekordbox installation, or at a mounted
    /// OneLibrary drive.
    Read(RekordboxArgs),
    /// Describe the tables of a database, for a format its vendor has not
    /// published.
    ///
    /// This is how the OneLibrary schema in `docs/onelibrary.md` gets checked
    /// against a drive. It reads; it does not write one.
    Schema(RekordboxArgs),
}

#[derive(clap::Args, Debug)]
pub struct RekordboxArgs {
    /// The `master.db`, the `exportLibrary.db`, or the drive holding one.
    pub path: PathBuf,

    /// The SQLCipher key. Defaults to `REKORDBOX_KEY`, then to whatever this
    /// build was compiled with.
    #[arg(long, value_name = "HEX")]
    pub key: Option<String>,
}

/// One step of the pipeline.
#[derive(Copy, Clone, Debug, PartialEq, Eq, clap::ValueEnum)]
pub enum Step {
    Normalize,
    Tag,
    Stems,
}

impl Step {
    /// In the order they run. Tagging comes before separation, so the stems
    /// inherit the tags that were just written rather than whatever was there
    /// before; normalizing comes first so that everything downstream sees the
    /// finished audio.
    pub const ALL: [Step; 3] = [Step::Normalize, Step::Tag, Step::Stems];

    pub fn name(self) -> &'static str {
        match self {
            Step::Normalize => "normalize",
            Step::Tag => "tag",
            Step::Stems => "stems",
        }
    }
}

#[derive(Args, Clone, Debug)]
pub struct RunArgs {
    #[command(flatten)]
    pub input: InputArgs,

    /// Which steps to run. They always run in the order normalize, tag, stems,
    /// whatever order they are listed in.
    #[arg(long, value_enum, value_delimiter = ',', default_values_t = Step::ALL)]
    pub steps: Vec<Step>,

    /// How to normalize. The default writes ReplayGain tags rather than new
    /// files, so the pipeline keeps working on one set of files instead of
    /// leaving a second copy of the library behind. With `reencode`, the later
    /// steps follow the newly written files.
    #[arg(long, value_enum, default_value_t = NormalizeMode::Replaygain)]
    pub mode: NormalizeMode,

    /// Target loudness in LUFS. Defaults to -14 when re-encoding and -18 for
    /// ReplayGain.
    #[arg(long, value_name = "LUFS", allow_negative_numbers = true)]
    pub target: Option<f64>,

    /// Also compute album gain, grouping files by the directory they sit in.
    #[arg(long)]
    pub album: bool,

    /// AcoustID API key. Without one the tag step is skipped, because every
    /// lookup would fail.
    #[arg(long, value_name = "KEY", env = "ACOUSTID_API_KEY", hide_env_values = true)]
    pub acoustid_key: Option<String>,

    /// Minimum AcoustID confidence, from 0 to 1, for a match to be trusted.
    #[arg(long, value_name = "SCORE", default_value_t = 0.8)]
    pub min_score: f64,

    /// Also fetch front cover art and embed it.
    #[arg(long)]
    pub cover_art: bool,

    /// Which separator to use.
    #[arg(long, value_enum, default_value_t = Backend::Demucs)]
    pub backend: Backend,

    /// Directory to write stems into.
    #[arg(long, value_name = "DIR", default_value = "stems")]
    pub stems_dir: PathBuf,

    /// What to do when demucs is not installed.
    #[arg(long, value_enum, default_value_t = InstallPolicy::Ask)]
    pub install_demucs: InstallPolicy,

    /// Overwrite files that already exist.
    #[arg(long)]
    pub force: bool,

    /// Report what every step would do, and write nothing.
    #[arg(long, short = 'n')]
    pub dry_run: bool,
}

impl RunArgs {
    /// The `normalize` arguments this run implies, starting from the defaults
    /// the command-line tool would apply.
    pub fn normalize_args(&self) -> NormalizeArgs {
        NormalizeArgs {
            input: self.input.clone(),
            mode: self.mode,
            target: self.target,
            album: self.album,
            force: self.force,
            dry_run: self.dry_run,
            ..NormalizeArgs::defaults()
        }
    }

    pub fn tag_args(&self) -> TagArgs {
        TagArgs {
            input: self.input.clone(),
            acoustid_key: self.acoustid_key.clone(),
            min_score: self.min_score,
            cover_art: self.cover_art,
            dry_run: self.dry_run,
            ..TagArgs::defaults()
        }
    }

    pub fn stems_args(&self) -> StemsArgs {
        let mut args = StemsArgs {
            input: self.input.clone(),
            backend: self.backend,
            out_dir: self.stems_dir.clone(),
            force: self.force,
            ..StemsArgs::defaults()
        };
        args.demucs.install_demucs = self.install_demucs;
        args
    }
}

/// Give an arguments struct a `defaults()` constructor, filled in by clap.
///
/// Defaults are then stated once, in the `#[arg]` attributes, and everything
/// else — the pipeline, the window — asks for them rather than restating them
/// and slowly drifting out of step.
macro_rules! defaults_from_clap {
    ($type:ident, $subcommand:literal, $variant:ident) => {
        impl $type {
            pub fn defaults() -> Self {
                // Every subcommand needs at least one input path; callers
                // replace this placeholder before anything runs.
                match Cli::parse_from(["booth-cli", $subcommand, "<none>"]).command {
                    Some(Command::$variant(args)) => args,
                    other => unreachable!("clap parsed {other:?} for {}", $subcommand),
                }
            }
        }
    };
}

defaults_from_clap!(AnalyzeArgs, "analyze", Analyze);
defaults_from_clap!(NormalizeArgs, "normalize", Normalize);
defaults_from_clap!(RunArgs, "run", Run);
defaults_from_clap!(StemsArgs, "stems", Stems);
defaults_from_clap!(TagArgs, "tag", Tag);

impl StemsArgs {
    /// The VBR quality to write mp3 stems at, or `None` for a constant bitrate.
    pub fn vbr(&self) -> Option<u8> {
        (!self.stem_cbr).then_some(self.stem_vbr)
    }

    /// The model to separate with: whatever was named, else what the chosen
    /// quality implies.
    pub fn model(&self) -> String {
        self.demucs.demucs_model.clone().unwrap_or_else(|| self.quality.model().to_string())
    }

    /// Likewise for the number of test-time shifts.
    pub fn shifts(&self) -> u32 {
        self.demucs.demucs_shifts.unwrap_or_else(|| self.quality.shifts())
    }

    /// The demucs the RoFormer backend splits the rest with: whatever was
    /// named, else the model the chosen quality implies, as `audio-separator`
    /// names it.
    pub fn rest_model(&self) -> String {
        self.roformer
            .roformer_rest_model
            .clone()
            .unwrap_or_else(|| format!("{}.yaml", self.quality.model()))
    }

    /// The separator and what it runs, for a log line.
    pub fn separator(&self) -> String {
        match self.backend {
            Backend::Dsp => "the built-in separator".to_string(),
            Backend::Demucs => format!("demucs {} shifts={}", self.model(), self.shifts()),
            Backend::Roformer => format!(
                "audio-separator: {} for the voice, {} shifts={} for the rest",
                self.roformer.roformer_model,
                self.rest_model(),
                self.shifts()
            ),
        }
    }
}

impl ExportArgs {
    /// The same trick as the macro, with one extra step.
    ///
    /// An export has to be told where it is going, and clap enforces that by
    /// requiring one of `--drive` and `--image`. So the defaults are parsed with
    /// a placeholder drive, which is then cleared again: there is no default
    /// destination, and a caller that has not chosen one has not chosen one.
    pub fn defaults() -> Self {
        match Cli::parse_from(["booth-cli", "export", "--drive", "<none>", "<none>"]).command {
            Some(Command::Export(mut args)) => {
                args.drive = None;
                args
            }
            other => unreachable!("clap parsed {other:?} for export"),
        }
    }
}

/// What to do with a file whose best match is below the confidence threshold.
#[derive(Copy, Clone, Debug, PartialEq, Eq, clap::ValueEnum)]
pub enum OnAmbiguous {
    /// Leave the file alone and report it as unmatched.
    Skip,
    /// Tag it with the best match anyway.
    Best,
}

#[derive(Args, Clone, Debug)]
pub struct TagArgs {
    #[command(flatten)]
    pub input: InputArgs,

    /// AcoustID API key. Free from https://acoustid.org/new-application.
    /// MusicBrainz itself needs no key.
    #[arg(long, value_name = "KEY", env = "ACOUSTID_API_KEY", hide_env_values = true)]
    pub acoustid_key: Option<String>,

    /// What to do with tags the file already has.
    #[arg(long, value_enum, default_value_t = OnExisting::Keep)]
    pub on_existing: OnExisting,

    /// Minimum AcoustID confidence, from 0 to 1, for a match to be trusted.
    #[arg(long, value_name = "SCORE", default_value_t = 0.8)]
    pub min_score: f64,

    /// What to do when no match reaches --min-score.
    #[arg(long, value_enum, default_value_t = OnAmbiguous::Skip)]
    pub on_ambiguous: OnAmbiguous,

    /// Also fetch front cover art from the Cover Art Archive and embed it.
    #[arg(long)]
    pub cover_art: bool,

    /// Largest cover image to accept, in bytes.
    #[arg(long, value_name = "BYTES", default_value_t = crate::tag::coverart::DEFAULT_MAX_BYTES)]
    pub max_cover_bytes: usize,

    /// Print each file's fingerprint and duration, then stop. Needs no API key
    /// and makes no network requests.
    #[arg(long)]
    pub print_fingerprint: bool,

    /// Look everything up and report what would change, but write nothing.
    #[arg(long, short = 'n')]
    pub dry_run: bool,

    /// Milliseconds between MusicBrainz requests. Their terms ask for at least
    /// 1000; going below that will get you rate limited and then blocked.
    #[arg(long, value_name = "MS", default_value_t = 1_100)]
    pub musicbrainz_interval: u64,
}

#[derive(Args, Clone, Debug)]
pub struct InputArgs {
    /// Files or directories to process.
    #[arg(value_name = "PATH", required = true)]
    pub inputs: Vec<PathBuf>,

    /// Descend into subdirectories.
    #[arg(long, short = 'r')]
    pub recursive: bool,
}

#[derive(Args, Clone, Debug)]
pub struct AnalyzeArgs {
    #[command(flatten)]
    pub input: InputArgs,

    /// Emit one JSON object per file instead of a table.
    #[arg(long)]
    pub json: bool,
}

/// Which files to hear, and which model to hear them with.
#[derive(Args, Clone, Debug)]
pub struct GenreArgs {
    #[command(flatten)]
    pub input: InputArgs,

    /// The model file, `discogs-effnet-bsdynamic-1.onnx`.
    ///
    /// Not shipped: it is the Music Technology Group's, under CC BY-NC-SA
    /// 4.0, and `booth-cli fetch genre` fetches it from them. When this is
    /// not given, `BOOTH_GENRE_MODEL` is read, and then
    /// `~/.cache/booth/models/` is looked in, which is where that puts it.
    #[arg(long, value_name = "FILE")]
    pub model: Option<PathBuf>,

    /// How many styles to print per file, surest first.
    #[arg(long, default_value_t = 3, value_name = "N")]
    pub top: usize,

    /// Emit one JSON object per file instead of a table.
    #[arg(long)]
    pub json: bool,

    /// Write the surest style into each file's genre tag.
    ///
    /// Through the same door as `tag`: a file with no genre gets it filled in,
    /// and `--on-existing` says what happens to one the file already carries
    /// — kept by default, because it is somebody's answer. A WAV has nowhere
    /// to put it and is left alone.
    #[arg(long)]
    pub tag: bool,

    /// What to do about a genre the file already has, when `--tag` is on.
    #[arg(long, value_enum, default_value_t = OnExisting::Keep)]
    pub on_existing: OnExisting,
}

#[derive(Args, Clone, Debug)]
pub struct AnlzArgs {
    #[command(flatten)]
    pub input: InputArgs,

    /// Where the files go. Defaults to alongside each input.
    #[arg(long, short = 'o', value_name = "DIR")]
    pub output: Option<PathBuf>,

    /// Override the detected tempo, in BPM.
    ///
    /// The beats are still tracked against the audio; this only says how far
    /// apart they are, which is what a detector gets wrong when it hears a
    /// track at half or double speed.
    #[arg(long, value_name = "BPM")]
    pub bpm: Option<f64>,

    /// The path at which the player will find the audio, if it is not going to
    /// be `/Contents/<filename>`.
    #[arg(long, value_name = "PATH")]
    pub on_drive_path: Option<String>,
}

#[derive(Args, Clone, Debug)]
pub struct ExportArgs {
    #[command(flatten)]
    pub input: InputArgs,

    /// The drive to write, e.g. `/Volumes/USB`. Created if it does not exist.
    #[arg(
        long,
        short = 'o',
        value_name = "DIR",
        conflicts_with = "image",
        required_unless_present = "image"
    )]
    pub drive: Option<PathBuf>,

    /// Write a disk image instead of a folder.
    ///
    /// A partitioned, FAT32-formatted `.img` — the thing a player actually
    /// reads. It can go straight onto a stick with `dd`, or into the USB slot
    /// of a CDJ-3000 emulator, which is the closest thing to a player that
    /// does not involve a player.
    #[arg(long, value_name = "FILE", conflicts_with = "drive", required_unless_present = "drive")]
    pub image: Option<PathBuf>,

    /// The volume label an image is formatted with.
    #[arg(long, value_name = "NAME", default_value = "REKORDBOX")]
    pub label: String,

    /// The oldest player this drive has to work on.
    ///
    /// Decides two things. What is checked — the formats and the sample-rate
    /// ceiling are a generation's, not "a player's". And what is re-encoded: a
    /// file this player cannot open, or one above its ceiling, goes on as an
    /// MP3 at the best rate and bitrate the hardware takes, because the
    /// alternative is a track that copies, browses and will not load.
    #[arg(long, value_name = "MODEL", value_enum, default_value_t = crate::compat::Player::default())]
    pub player: crate::compat::Player,

    /// Override the detected tempo, in BPM, for every file named.
    ///
    /// The beats are still tracked against the audio; this only says how far
    /// apart they are.
    #[arg(long, value_name = "BPM")]
    pub bpm: Option<f64>,

    /// Name of the playlist the exported tracks go into.
    ///
    /// Used when `playlists` is empty, which is the command line's case: one
    /// list of everything named, because there is nothing on a command line
    /// that says which file belongs to which playlist.
    #[arg(long, value_name = "NAME", default_value = "Booth")]
    pub playlist: String,

    /// The playlist tree to write, when the caller has one.
    ///
    /// Not a command-line option, for the same reason `companions` is not: it
    /// comes from a library that knows which track is in which list, and there
    /// is no way to say it on one line.
    #[arg(skip)]
    pub playlists: Vec<PlaylistSpec>,

    /// Report what would be written without touching the drive.
    #[arg(long)]
    pub dry_run: bool,

    /// Write into a folder that looks too small for what is going on it.
    ///
    /// An export counts every file named at its full size, and room for its
    /// analysis, and stops before writing anything when the drive has less
    /// free. A track replacing one already on the drive is counted as if it
    /// were new, so a nearly full drive can be refused a write that would have
    /// fitted, and this says to go on.
    #[arg(long)]
    pub no_space_check: bool,

    /// The key for the OneLibrary database the newer players read.
    ///
    /// Different from the one `rekordbox read` wants: that opens rekordbox's
    /// own library, this encrypts a drive. Every drive uses the same one and
    /// this build carries it, so there is nothing to pass here unless it has
    /// changed. Defaults to `ONELIBRARY_KEY`, then to the built-in one.
    #[arg(long, value_name = "KEY")]
    pub onelibrary_key: Option<String>,

    /// What to write in each track's `analysedBits` in the OneLibrary database.
    ///
    /// The one field on a content row that is both undetermined and known to
    /// change what a player does with the analysis files. Told a track is
    /// analysed, a CDJ does not re-measure it and shows nothing where an
    /// analysis it will not read would have gone — so a bit that is wrong is a
    /// picture that is missing rather than an error anybody sees.
    ///
    /// Defaults to 105, which is what a drive that played on a CDJ-3000
    /// carried. Settable because the only way to learn what a bit means is to
    /// try it on a deck. `BOOTH_ANALYSED_BITS` does the same for the window.
    #[arg(long, value_name = "N")]
    pub analysed_bits: Option<i64>,

    /// Write `export.pdb` alone and leave `exportLibrary.db` off the drive.
    ///
    /// Every player reads the first; the newer ones read the second instead
    /// when it is there, and a CDJ-3000 on firmware 3.22 says it does not read
    /// it at all. A drive carrying both says nothing about which of the two a
    /// player that hangs on it is choking on, and a drive carrying only the
    /// first does. For finding that out — not for a drive that has to play in
    /// an unknown booth, which needs both.
    #[arg(long)]
    pub no_onelibrary: bool,

    /// Files that are stems of another track, as (stem, parent) pairs.
    ///
    /// A stem is the same audio with parts removed, so it has the same tempo,
    /// the same downbeats and the same structure — and a hot cue set on the
    /// track has to land in the same place on its acapella, or the two cannot
    /// be played against each other. So a companion takes the parent's grid,
    /// cues, key and phrases rather than being analysed on its own, where a
    /// vocal with no drums in it would produce a grid of its own and a
    /// different one.
    ///
    /// Not a command-line option: it comes from a library that knows which file
    /// came from which, and there is no way to say it on one line.
    #[arg(skip)]
    pub companions: Vec<(PathBuf, PathBuf)>,
    /// Rows already on the drive that this run is not rewriting, each with the
    /// file it was made from.
    ///
    /// A drive is written once and then added to. Preparing a track means
    /// decoding it, so a second write is given only what changed — and a
    /// database built from only that describes a drive that no longer exists,
    /// with everything written before it gone from the player's browse. These
    /// carry through unchanged, so the database always describes the whole
    /// drive rather than the last thing done to it.
    ///
    /// Empty for a command-line export, where the files given are the drive.
    #[arg(skip)]
    pub already: Vec<(PathBuf, crate::export::pdb::Track)>,

    /// What the caller put on this drive last time, when anything else on it is
    /// to be kept. See [`crate::export::keep`].
    ///
    /// `None` makes the drive over: its databases describe this write and
    /// nothing else. That is what a command-line export is for, `add` being the
    /// command that keeps a drive. A caller that syncs a stick again and again
    /// passes its record, empty for a stick it has never written.
    #[arg(skip)]
    pub keep: Option<Vec<crate::export::keep::Put>>,

    /// What the caller already knows about these files, by path.
    ///
    /// The exporter measures every file it prepares and, left alone, writes
    /// what it measured. That is right for a command-line export, where the
    /// files given are all there is to go on, and wrong for a caller that has
    /// been keeping a collection: a cue moved by hand, a section renamed or a
    /// key corrected is an answer the audio cannot supply, and measuring over
    /// it discards the work silently. Anything named here is written in place
    /// of what was measured. See [`crate::export::Prep`].
    ///
    /// Keyed by the track's own path. A stem is looked up under its parent's,
    /// for the same reason it takes its parent's grid.
    ///
    /// Not a command-line option: there is no way to type a cue list.
    #[arg(skip)]
    pub prepared: Vec<(PathBuf, crate::export::Prep)>,

    /// Player and mixer settings files to put in the drive's `PIONEER` folder.
    ///
    /// Every one named is written, so whether a drive's own should be kept is
    /// decided before this is filled in: see
    /// [`crate::export::settings::step`]. Not a command-line option: a set of
    /// settings comes from a library that has been keeping one.
    #[arg(skip)]
    pub settings: Vec<crate::export::settings::File>,
}

/// What to add, and to which drives.
#[derive(Args, Clone, Debug)]
pub struct AddArgs {
    #[command(flatten)]
    pub input: InputArgs,

    /// The drive to add to, e.g. `/Volumes/USB`. Repeat for more than one.
    ///
    /// Without it, every mounted drive carrying a player's database is added
    /// to: on a Mac, every volume under `/Volumes` with a
    /// `PIONEER/rekordbox/export.pdb`. A drive named here has to carry one
    /// too, because adding to a drive that has none is `export`'s job.
    #[arg(long, short = 'o', value_name = "DIR")]
    pub drive: Vec<PathBuf>,

    /// The playlist the added tracks go at the end of. A top-level playlist of
    /// this name is added to when the drive has one, and made when it does
    /// not.
    #[arg(long, value_name = "NAME", default_value = "Booth")]
    pub playlist: String,

    /// The oldest player the drive has to work on. See `export --player`.
    #[arg(long, value_name = "MODEL", value_enum, default_value_t = crate::compat::Player::default())]
    pub player: crate::compat::Player,

    /// Override the detected tempo, in BPM, for every file named.
    #[arg(long, value_name = "BPM")]
    pub bpm: Option<f64>,

    /// Say which drives would be added to and what would go on, and write
    /// nothing.
    #[arg(long)]
    pub dry_run: bool,

    /// Write to a drive that looks too small for what is going on it.
    #[arg(long)]
    pub no_space_check: bool,

    /// The key for the drive's OneLibrary database. See `export
    /// --onelibrary-key`.
    #[arg(long, value_name = "KEY")]
    pub onelibrary_key: Option<String>,

    /// What new tracks say in `analysedBits` in the OneLibrary database. See
    /// `export --analysed-bits`.
    #[arg(long, value_name = "N")]
    pub analysed_bits: Option<i64>,
}

/// One playlist to write onto a drive, named by the files that belong to it.
///
/// Paths rather than ids: the ids a drive uses are handed out during the
/// export, as each file is prepared, so a caller has none to give. It does
/// know which files it asked for, and that is enough to match on afterwards.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PlaylistSpec {
    pub name: String,
    /// The folder it sits in on the player, or empty for the top level.
    pub folder: String,
    /// The tracks, in play order.
    pub tracks: Vec<PathBuf>,
}

/// How much work a separation is worth.
///
/// The two ends of a real trade: the fine-tuned model with test-time shifts is
/// roughly eight times the work of demucs' own defaults and separates
/// noticeably better. A stem is rendered once and then played for years, so the
/// default is the slow one — but a first pass over a whole library, or a laptop
/// with somewhere else to be, wants the other.
#[derive(Copy, Clone, Debug, PartialEq, Eq, clap::ValueEnum)]
pub enum StemQuality {
    /// `htdemucs_ft` with two shifts. Cleaner, and about eight times slower.
    High,
    /// `htdemucs` with no shifts — demucs' own defaults.
    Standard,
}

impl StemQuality {
    pub const ALL: [StemQuality; 2] = [StemQuality::High, StemQuality::Standard];

    pub fn model(self) -> &'static str {
        match self {
            StemQuality::High => "htdemucs_ft",
            StemQuality::Standard => "htdemucs",
        }
    }

    pub fn shifts(self) -> u32 {
        match self {
            StemQuality::High => 2,
            StemQuality::Standard => 0,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            StemQuality::High => "high",
            StemQuality::Standard => "standard",
        }
    }

    pub fn blurb(self) -> &'static str {
        match self {
            StemQuality::High => {
                "htdemucs_ft with two shifts — cleaner, and roughly eight times slower"
            }
            StemQuality::Standard => "htdemucs, no shifts — demucs' own defaults",
        }
    }
}

/// What a stem kit is written as.
///
/// Deliberately narrower than [`Codec`]: a wav stem is enormous for no benefit,
/// and "the same as the input" would give a wav track wav stems.
#[derive(Copy, Clone, Debug, PartialEq, Eq, clap::ValueEnum)]
pub enum StemFormat {
    /// Variable-bitrate by default. Roughly a fifth of the size of flac.
    Mp3,
    /// Lossless, for a kit that will be worked on further.
    Flac,
}

impl StemFormat {
    pub const ALL: [StemFormat; 2] = [StemFormat::Mp3, StemFormat::Flac];

    pub fn codec(self) -> Codec {
        match self {
            StemFormat::Mp3 => Codec::Mp3,
            StemFormat::Flac => Codec::Flac,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            StemFormat::Mp3 => "mp3",
            StemFormat::Flac => "flac",
        }
    }
}

/// Whether normalization rewrites the audio or only tags it.
#[derive(Copy, Clone, Debug, PartialEq, Eq, clap::ValueEnum)]
pub enum NormalizeMode {
    /// Decode, apply gain, and write a new file.
    Reencode,
    /// Leave the audio untouched and write ReplayGain 2.0 tags into the
    /// existing file.
    Replaygain,
}

#[derive(Args, Clone, Debug)]
pub struct NormalizeArgs {
    #[command(flatten)]
    pub input: InputArgs,

    /// How to apply the correction.
    #[arg(long, value_enum, default_value_t = NormalizeMode::Reencode)]
    pub mode: NormalizeMode,

    /// Target loudness in LUFS. Defaults to -14 when re-encoding (the usual
    /// streaming level) and -18 for ReplayGain (the level its spec defines).
    #[arg(long, value_name = "LUFS", allow_negative_numbers = true)]
    pub target: Option<f64>,

    /// Maximum permitted true peak, in dBTP. Re-encode mode only.
    #[arg(long, value_name = "DBTP", default_value_t = -1.0, allow_negative_numbers = true)]
    pub ceiling: f64,

    /// What to do when the loudness target would push peaks past the ceiling.
    #[arg(long, value_enum, default_value_t = PeakPolicy::Attenuate)]
    pub on_peak: PeakPolicy,

    /// Limiter look-ahead in milliseconds, for `--on-peak limit`.
    #[arg(long, value_name = "MS", default_value_t = crate::normalize::limiter::DEFAULT_LOOKAHEAD_MS)]
    pub lookahead: f64,

    /// Output format. Defaults to matching each input.
    #[arg(long, value_enum, value_name = "FORMAT")]
    pub format: Option<Codec>,

    /// Write outputs into this directory instead of beside the inputs.
    #[arg(long, short = 'o', value_name = "DIR")]
    pub out_dir: Option<PathBuf>,

    /// Suffix added to output file names.
    #[arg(long, default_value = "-normalized")]
    pub suffix: String,

    /// Bit depth for wav and flac output. Stems default to 24-bit: they are
    /// already-processed audio, and quantising them to 16-bit throws away
    /// headroom for no benefit at their file sizes.
    #[arg(long, value_name = "BITS", default_value_t = 24)]
    pub bit_depth: u16,

    /// Bitrate in kbps for mp3 output.
    #[arg(long, value_name = "KBPS", default_value_t = 192)]
    pub bitrate: u32,

    /// Skip the dither normally added when writing 16-bit output.
    #[arg(long)]
    pub no_dither: bool,

    /// Also compute album gain, grouping files by the directory they sit in.
    /// ReplayGain mode only.
    #[arg(long)]
    pub album: bool,

    /// Overwrite output files that already exist.
    #[arg(long)]
    pub force: bool,

    /// Measure and report, but write nothing.
    #[arg(long, short = 'n')]
    pub dry_run: bool,
}

impl NormalizeArgs {
    /// Resolve the target, which depends on the mode when not given.
    pub fn target_lufs(&self) -> f64 {
        self.target.unwrap_or(match self.mode {
            NormalizeMode::Reencode => crate::normalize::STREAMING_TARGET_LUFS,
            NormalizeMode::Replaygain => crate::normalize::REPLAYGAIN_REFERENCE_LUFS,
        })
    }
}

#[derive(Args, Clone, Debug)]
pub struct StemsArgs {
    #[command(flatten)]
    pub input: InputArgs,

    /// Which separator to use.
    #[arg(long, value_enum, default_value_t = Backend::Demucs)]
    pub backend: Backend,

    /// How much work to spend separating. See [`StemQuality`].
    #[arg(long, value_enum, default_value_t = StemQuality::High)]
    pub quality: StemQuality,

    /// Directory to write stems into, as <dir>/<track>-<stem>.<ext>.
    #[arg(long, short = 'o', value_name = "DIR", default_value = "stems")]
    pub out_dir: PathBuf,

    /// Output format for the stems.
    ///
    /// mp3 or flac, and mp3 by default: a stem kit is three more files per
    /// track, and a library of lossless ones is four times the disk for audio
    /// that is played under something else.
    #[arg(long, value_enum, value_name = "FORMAT", default_value_t = StemFormat::Mp3)]
    pub format: StemFormat,

    /// Variable-bitrate quality for mp3 stems, on LAME's `-V` scale: 0 is
    /// biggest and best, 9 smallest and worst. 2 is the usual "high quality"
    /// setting, averaging around 190 kbps.
    ///
    /// Pass `--stem-cbr` for a constant bitrate instead.
    #[arg(long, value_name = "0-9", default_value_t = 2)]
    pub stem_vbr: u8,

    /// Write stems at a constant bitrate — `--bitrate` — rather than VBR.
    #[arg(long)]
    pub stem_cbr: bool,

    /// Do not copy the source file's tags onto its stems.
    #[arg(long)]
    pub no_tags: bool,

    /// Only write these stems.
    #[arg(long, value_enum, value_delimiter = ',', default_values_t = Stem::ALL)]
    pub only: Vec<Stem>,

    /// Bit depth for wav and flac output. Stems default to 24-bit: they are
    /// already-processed audio, and quantising them to 16-bit throws away
    /// headroom for no benefit at their file sizes.
    #[arg(long, value_name = "BITS", default_value_t = 24)]
    pub bit_depth: u16,

    /// Bitrate in kbps for mp3 output.
    #[arg(long, value_name = "KBPS", default_value_t = 192)]
    pub bitrate: u32,

    /// Overwrite stems that already exist.
    #[arg(long)]
    pub force: bool,

    #[command(flatten)]
    pub dsp: DspArgs,

    #[command(flatten)]
    pub demucs: DemucsArgs,

    #[command(flatten)]
    pub roformer: RoformerArgs,
}

/// Tuning for the built-in separator. All of it has sensible defaults; these
/// exist for when a particular track fights them.
#[derive(Args, Clone, Debug)]
#[command(next_help_heading = "Built-in separator tuning")]
pub struct DspArgs {
    /// FFT size for the drum pass. Smaller sharpens transients, but too small
    /// stops resolving chords and leaks them into the drum stem.
    #[arg(long, value_name = "N", default_value_t = 4096)]
    pub drum_fft: usize,

    /// FFT size for the vocal pass. Larger separates pitch more finely.
    #[arg(long, value_name = "N", default_value_t = 8192)]
    pub voice_fft: usize,

    /// Drum pass: how long a sound must last to count as pitched.
    #[arg(long, value_name = "MS", default_value_t = 400.0)]
    pub drum_time: f64,

    /// Drum pass: how wide a sound must be to count as a transient.
    #[arg(long, value_name = "HZ", default_value_t = 400.0)]
    pub drum_bandwidth: f64,

    /// Vocal pass: how long a sound must last to count as steady.
    #[arg(long, value_name = "MS", default_value_t = 200.0)]
    pub voice_time: f64,

    /// Vocal pass: how far a sound must smear to count as a voice. Raising
    /// this pushes the lead back into the melody stem.
    #[arg(long, value_name = "HZ", default_value_t = 30.0)]
    pub voice_bandwidth: f64,

    /// Mask sharpness. 1 is gentle, 2 is the usual choice, higher is harder.
    #[arg(long, value_name = "P", default_value_t = 2.0)]
    pub mask_power: f32,

    /// How strongly stereo centring steers the vocal mask, 0 to 1.
    #[arg(long, value_name = "W", default_value_t = 0.5)]
    pub center_weight: f32,

    /// STFT overlap factor, 2 or 4. Use 2 to halve memory use on long files.
    #[arg(long, value_name = "N", default_value_t = 4)]
    pub overlap: usize,
}

impl From<&DspArgs> for crate::stems::dsp::Config {
    fn from(args: &DspArgs) -> Self {
        Self {
            drum_fft: args.drum_fft,
            voice_fft: args.voice_fft,
            drum_time_ms: args.drum_time,
            drum_freq_hz: args.drum_bandwidth,
            voice_time_ms: args.voice_time,
            voice_freq_hz: args.voice_bandwidth,
            mask_power: args.mask_power,
            center_weight: args.center_weight,
            overlap: args.overlap,
        }
    }
}

#[derive(Args, Clone, Debug)]
#[command(next_help_heading = "Demucs backend")]
pub struct DemucsArgs {
    /// The demucs executable to run.
    #[arg(long, value_name = "PATH", default_value = "demucs")]
    pub demucs_bin: PathBuf,

    /// Pretrained model name to pass to demucs.
    ///
    /// Overrides whatever `--quality` would have chosen. Left unset, `high`
    /// gives `htdemucs_ft` and `standard` gives `htdemucs`.
    #[arg(long, value_name = "NAME")]
    pub demucs_model: Option<String>,

    /// Torch device for demucs, e.g. cpu or cuda.
    #[arg(long, value_name = "DEVICE")]
    pub demucs_device: Option<String>,

    /// Test-time shifts: demucs separates the track this many extra times at
    /// small random offsets and averages the results, smoothing artefacts at a
    /// roughly linear cost in time.
    ///
    /// Overrides `--quality`. Left unset, `high` gives 2 and `standard` gives 0.
    #[arg(long, value_name = "N")]
    pub demucs_shifts: Option<u32>,

    /// Window overlap for demucs, 0.0 to just under 1.0. More overlap means
    /// fewer seams between windows and more compute. Demucs' default is 0.25.
    #[arg(long, value_name = "FRACTION", default_value_t = 0.25)]
    pub demucs_overlap: f32,

    /// What to do when demucs is not installed. `ask` offers to install it,
    /// but only on macOS and only when there is a terminal to answer on.
    #[arg(long, value_enum, default_value_t = InstallPolicy::Ask)]
    pub install_demucs: InstallPolicy,
}

#[derive(Args, Clone, Debug)]
#[command(next_help_heading = "RoFormer backend")]
pub struct RoformerArgs {
    /// The audio-separator or mlx-audio-separator to run, or a folder with
    /// one in it. Left unset, the one Booth.app carries, else whichever of
    /// the two is installed.
    #[arg(long, value_name = "PATH")]
    pub roformer_bin: Option<PathBuf>,

    /// The RoFormer model for the voice, by its file name as `audio-separator
    /// --list_models` gives it. The default is the BS-RoFormer the program
    /// itself defaults to.
    #[arg(long, value_name = "FILE", default_value = crate::stems::roformer::VOCAL_MODEL)]
    pub roformer_model: String,

    /// The demucs model audio-separator splits the rest with, likewise.
    ///
    /// Overrides whatever `--quality` would have chosen. Left unset, `high`
    /// gives `htdemucs_ft.yaml` and `standard` gives `htdemucs.yaml`.
    #[arg(long, value_name = "FILE")]
    pub roformer_rest_model: Option<String>,

    /// Where audio-separator keeps the weights it downloads. Left unset,
    /// `~/.cache/booth/models/audio-separator/`, beside the other models this
    /// program is pointed at; its own default is under /tmp.
    #[arg(long, value_name = "DIR")]
    pub roformer_models: Option<PathBuf>,
}
