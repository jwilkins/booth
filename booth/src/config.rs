//! What the user has decided, as opposed to what the collection contains.
//!
//! Kept apart from the collection because it is a different kind of thing: the
//! collection describes music, and this describes how this machine should treat
//! it. Copying a library between machines should not bring the first machine's
//! idea of where its music folder is.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::library::{data_dir, BEATS_PER_BAR};

/// What to do about music on a drive that the library has no copy of.
///
/// Only music the library really has no copy of: a drive this program wrote
/// holds the library's own files, and a track or a stem it recognises is linked
/// rather than copied. What is left is another laptop's stick, or somebody
/// else's.
///
/// The default is to keep it, and the reason is the failure that prevents. A
/// library full of greyed-out rows is a collection that describes files nobody
/// can find, and the copy that would have answered for them was on a stick
/// since lost, reformatted, or taken to a gig by somebody else. There is no
/// recovering from it afterwards: the names are there and the music is not.
/// Every other outcome here is measured in disk, which can be bought.
///
/// It is still a setting, because a DJ who swaps sticks with strangers all
/// night will fill a library with records that are not theirs — which is a real
/// objection to the default rather than a reason not to have one.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum OnForeign {
    /// Copy it into the library and add it to the collection.
    #[default]
    Adopt,
    /// Copy it into the backup, so that copy is complete on its own.
    Keep,
    /// Name it in the manifest and store none of it.
    Ignore,
}

impl OnForeign {
    /// Offered in this order, so the one that is on reads first.
    pub const ALL: [OnForeign; 3] = [OnForeign::Adopt, OnForeign::Keep, OnForeign::Ignore];

    pub fn label(self) -> &'static str {
        match self {
            OnForeign::Adopt => "Copy it into the library",
            OnForeign::Keep => "Copy it into the backup",
            OnForeign::Ignore => "Note what was on it",
        }
    }

    pub fn blurb(self) -> &'static str {
        match self {
            OnForeign::Adopt => {
                "On by default. Anything on the drive the collection does not already have is \
                 copied into the library and added to it, where it can be analysed and played \
                 like anything else \u{2014} so a stick from another laptop fills in what this \
                 one is missing, and a library of greyed-out rows waiting on a stick nobody can \
                 find never happens. Costs whatever the drive holds that you do not."
            }
            OnForeign::Keep => {
                "The backup holds the music, so the drive can be put back as it was, and the \
                 collection is left alone. The same cost in disk, without somebody else's \
                 records in the browser."
            }
            OnForeign::Ignore => {
                "The drive's databases, cues and analysis are kept; its music is named in the \
                 manifest and not stored. Costs nothing, and the music is gone when the drive \
                 is."
            }
        }
    }
}

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum OnDriveChanges {
    /// Bring them in, and ask only where the same thing was changed here.
    #[default]
    Take,
    /// Ask about every one.
    Ask,
}

impl OnDriveChanges {
    pub const ALL: [OnDriveChanges; 2] = [OnDriveChanges::Take, OnDriveChanges::Ask];

    pub fn label(self) -> &'static str {
        match self {
            OnDriveChanges::Take => "Import when I plug it in",
            OnDriveChanges::Ask => "Ask me first",
        }
    }

    pub fn blurb(self) -> &'static str {
        match self {
            OnDriveChanges::Take => {
                "Grids, cues, phrases, names, keys and ratings changed on a player or another \
                 computer come into the collection. Each can be undone. You are asked only about \
                 what you changed here too."
            }
            OnDriveChanges::Ask => "A list of what changed, and nothing imported until you say.",
        }
    }
}

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum OnExternal {
    /// Copy it in, without asking.
    #[default]
    Copy,
    /// Ask, each time some are found.
    Ask,
    /// Leave it where it is, and refer to it there.
    Leave,
}

impl OnExternal {
    pub const ALL: [OnExternal; 3] = [OnExternal::Copy, OnExternal::Ask, OnExternal::Leave];

    pub fn label(self) -> &'static str {
        match self {
            OnExternal::Copy => "Copy into the library",
            OnExternal::Ask => "Ask me",
            OnExternal::Leave => "Leave it where it is",
        }
    }

    pub fn blurb(self) -> &'static str {
        match self {
            OnExternal::Copy => {
                "Anything added from outside is copied in, so the collection is \
                 self-contained and a drive can always be written."
            }
            OnExternal::Ask => "A list of what is outside, each time some turns up.",
            OnExternal::Leave => {
                "Nothing is copied. A file that moves or unmounts becomes a track that \
                 cannot be written."
            }
        }
    }
}

fn default_theme() -> String {
    crate::theme::SCHEMES[0].name.to_string()
}

fn default_emulator_port() -> u16 {
    booth_cli::emulator::DEFAULT_PORT
}

/// Long enough not to flash up while the pointer crosses the window on its way
/// somewhere, short enough that resting on a control counts as asking.
fn default_help_delay_ms() -> u32 {
    400
}

/// Whether a track's length reads as bars or as beats.
///
/// Bars by default, because that is the unit a set is built in: an intro is
/// eight bars, a phrase is sixteen, and a DJ counting beats is doing arithmetic
/// nobody asked for.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Length {
    #[default]
    Bars,
    Beats,
}

impl Length {
    pub const ALL: [Length; 2] = [Length::Bars, Length::Beats];

    pub fn label(self) -> &'static str {
        match self {
            Length::Bars => "bars",
            Length::Beats => "beats",
        }
    }

    /// How long a track is, in whichever unit this is.
    ///
    /// Four beats to the bar. Everything else here assumes 4/4, because the
    /// format the drive is written in does too — its beat numbers run 1 to 4 —
    /// so a library that counted 3/4 bars would be telling the truth about the
    /// music and lying about the drive.
    pub fn count(self, beats: usize) -> usize {
        match self {
            Length::Bars => beats / BEATS_PER_BAR,
            Length::Beats => beats,
        }
    }

    /// Where a beat falls, counted from the top of the track.
    ///
    /// `1.1 1.2 1.3 1.4 2.1` — the bar, then the beat within it, both counted
    /// from one. It is the way a DJ counts out loud, and it is four characters,
    /// which is what makes it worth having over a timecode.
    ///
    /// In beats it is just the beat number, because a bar-and-beat reading is
    /// the whole point of the other setting.
    pub fn position(self, beat: usize) -> String {
        match self {
            Length::Bars => {
                format!("{}.{}", beat / BEATS_PER_BAR + 1, beat % BEATS_PER_BAR + 1)
            }
            Length::Beats => format!("{}", beat + 1),
        }
    }

    /// The count and its unit, singular where it should be.
    pub fn describe(self, beats: usize) -> String {
        let count = self.count(beats);
        match (count, self) {
            (1, Length::Bars) => "1 bar".to_string(),
            (1, Length::Beats) => "1 beat".to_string(),
            (n, unit) => format!("{n} {}", unit.label()),
        }
    }
}

/// Which way the transport counts.
///
/// The two questions a DJ asks of a running track, and never both at once:
/// where am I, and how long have I got. A player puts them on one button for
/// that reason, and so does this.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Counting {
    /// Where you are: the bar you are in, and how long the track has been
    /// playing.
    #[default]
    Elapsed,
    /// What is left: bars to the end, and time to the end.
    Remaining,
}

impl Counting {
    pub fn flipped(self) -> Self {
        match self {
            Counting::Elapsed => Counting::Remaining,
            Counting::Remaining => Counting::Elapsed,
        }
    }

    /// The transport reading.
    ///
    /// Elapsed is a position and a clock; remaining is two counts, each with a
    /// minus in front of it. They are deliberately not written the same way: a
    /// position is one-based and a count is not, so printing both as `12.3`
    /// would invite reading a remainder as a place in the track.
    pub fn reading(
        self,
        length: Length,
        beat: usize,
        total_beats: usize,
        at_ms: u32,
        total_ms: u32,
    ) -> String {
        let played = beat.min(total_beats);
        match self {
            Counting::Elapsed => format!("{} · {}", length.position(played), clock(at_ms)),
            Counting::Remaining => format!(
                "-{} · -{}",
                length.count(total_beats.saturating_sub(played)),
                clock(total_ms.saturating_sub(at_ms.min(total_ms)))
            ),
        }
    }
}

/// Minutes and seconds, for a reading that changes while it is being read.
///
/// Not the hundredths [`crate::app`]'s `time_text` gives a cue position. A cue
/// is a place, and where it is to the hundredth is worth knowing; a transport
/// is a number that moves, and two digits flickering under the eye are two
/// digits nobody can read.
pub fn clock(ms: u32) -> String {
    let total = ms / 1000;
    format!("{}:{:02}", total / 60, total % 60)
}

/// Which program renders a stem kit.
///
/// Two of the engine's three: the built-in separator is not offered here,
/// because a kit whose voice bleeds into every stem is a kit nobody who has
/// seen the other kind would choose, and a window has no `--backend dsp` to
/// have been passed by a script that knows better.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Separator {
    /// `demucs`: three stems from one program, and the one most people have.
    #[default]
    Demucs,
    /// `audio-separator`'s BS-RoFormer for the voice and its demucs for the
    /// rest: the cleanest vocal stem there is, at twice the work.
    Roformer,
}

impl Config {
    /// The program named for the RoFormer, or `None` to have it looked for.
    pub fn separator_program(&self) -> Option<PathBuf> {
        let named = self.separator_program.trim();
        (!named.is_empty()).then(|| PathBuf::from(named))
    }
}

impl Separator {
    pub const ALL: [Separator; 2] = [Separator::Demucs, Separator::Roformer];

    pub fn to_cli(self) -> booth_cli::stems::Backend {
        match self {
            Separator::Demucs => booth_cli::stems::Backend::Demucs,
            Separator::Roformer => booth_cli::stems::Backend::Roformer,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Separator::Demucs => "demucs",
            Separator::Roformer => "RoFormer",
        }
    }

    pub fn blurb(self) -> &'static str {
        match self {
            Separator::Demucs => "demucs — four stems from one model",
            Separator::Roformer => {
                "audio-separator's BS-RoFormer for the voice, its demucs for the rest — the \
                 cleanest vocal stem, about twice the work, and slow without a GPU or Apple \
                 Silicon"
            }
        }
    }
}

/// How much work a separation is worth.
///
/// The command line owns the real definition — which model, how many shifts —
/// and this is the same two choices in a form that can be saved with the rest
/// of the settings. Keeping the mapping in one place is what stops the window
/// and the tool disagreeing about what "high" means.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Quality {
    #[default]
    High,
    Standard,
}

impl Quality {
    pub const ALL: [Quality; 2] = [Quality::High, Quality::Standard];

    pub fn to_cli(self) -> booth_cli::cli::StemQuality {
        match self {
            Quality::High => booth_cli::cli::StemQuality::High,
            Quality::Standard => booth_cli::cli::StemQuality::Standard,
        }
    }

    pub fn label(self) -> &'static str {
        self.to_cli().label()
    }

    pub fn blurb(self) -> &'static str {
        self.to_cli().blurb()
    }
}

/// Whether Booth levels a track's loudness, and how.
///
/// Off by default, and that is not timidity: both of the other two rewrite a
/// file somebody already has, and a library tool that quietly changes the
/// audio it was handed has taken a decision that is not its to take. Turning
/// it on is saying the level matters more than the bytes.
///
/// The level itself is [`Config::volume_level`], and is the same for both.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Normalize {
    /// Nothing is levelled. A file goes to a drive exactly as it arrived.
    #[default]
    Off,
    /// ReplayGain tags, with the audio untouched.
    ///
    /// No generation loss and nothing to undo — but no player AlphaTheta makes
    /// reads them, so this changes what other software does with the file and
    /// nothing at all about what comes out of a CDJ. Only FLAC and MP3 can
    /// carry the tag at all: asked for a wav, the levelling says so per file
    /// rather than writing something no reader would find.
    Tags,
    /// The samples themselves, re-encoded at the level.
    ///
    /// The only one of the two a player hears, because the level is then in
    /// the audio. The file this makes is a new file beside the old one and the
    /// collection follows it, the same way a conversion does: what was there
    /// before stays where it was.
    Reencode,
}

impl Normalize {
    pub fn label(self) -> &'static str {
        match self {
            Normalize::Off => "Off",
            Normalize::Tags => "Tags only",
            Normalize::Reencode => "Re-encode",
        }
    }

    pub fn blurb(self) -> &'static str {
        match self {
            Normalize::Off => "Files keep the level they came with",
            Normalize::Tags => {
                "ReplayGain tags on FLAC and MP3; the audio is untouched, and no CDJ reads them"
            }
            Normalize::Reencode => "New files at the volume level; what a player actually hears",
        }
    }

    pub const ALL: [Normalize; 3] = [Normalize::Off, Normalize::Tags, Normalize::Reencode];
}

/// The quietest and loudest a **Volume level** can be, in LUFS.
///
/// -9 is about where a loud club master sits, and -24 leaves room for the
/// peaks of almost anything, so past either end is a level no record is at.
pub const VOLUME_LEVELS: std::ops::RangeInclusive<f64> = -24.0..=-9.0;

/// ReplayGain's own reference, and low enough that most records reach it on
/// gain alone. A crate only plays at one level if everything in it can.
pub const DEFAULT_VOLUME_LEVEL: f64 = booth_cli::normalize::REPLAYGAIN_REFERENCE_LUFS;

fn default_volume_level() -> f64 {
    DEFAULT_VOLUME_LEVEL
}

/// A level as it is written on screen, with a minus sign rather than a hyphen.
pub fn level_text(lufs: f64) -> String {
    format!("\u{2212}{} LUFS", lufs.abs())
}

/// A level as somebody types one: `-12`, `12` and `−12 LUFS` are the same
/// answer, since no level here is above zero.
pub fn level_typed(text: &str) -> Option<f64> {
    let digits: String = text.chars().filter(|c| c.is_ascii_digit() || *c == '.').collect();
    digits.parse::<f64>().ok().map(|level| -level)
}

/// Where a rendered stem kit is kept.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum StemsIn {
    /// In the same folder as the track they came from.
    ///
    /// The default. A kit belongs to one record: keeping it beside that record
    /// means copying the folder takes the stems with it, every other tool sees
    /// them, and there is no second place to remember to back up. They are
    /// named after the track, so they sort next to it.
    #[default]
    Beside,
    /// All of them together in one folder, wherever `stems_path` points.
    ///
    /// For a library on a small disk with the stems on a big one, which is the
    /// case the folder was there for.
    Folder,
}

impl StemsIn {
    pub fn label(self) -> &'static str {
        match self {
            StemsIn::Beside => "Beside the track",
            StemsIn::Folder => "One folder",
        }
    }

    pub fn blurb(self) -> &'static str {
        match self {
            StemsIn::Beside => "Next to the file they came from, named after it",
            StemsIn::Folder => "All together, wherever the stems folder points",
        }
    }
}

/// Where stems are written, and everywhere they might already be.
///
/// Carried into the separation job as a value rather than as the whole config,
/// because the job runs on another thread and needs no more than this.
#[derive(Clone, Debug, PartialEq)]
pub struct StemsLocation {
    pub in_: StemsIn,
    pub folder: PathBuf,
}

impl StemsLocation {
    /// Where a track's stems go.
    pub fn for_source(&self, source: &Path) -> PathBuf {
        match self.in_ {
            StemsIn::Beside => source.parent().unwrap_or(Path::new(".")).to_path_buf(),
            StemsIn::Folder => self.folder.clone(),
        }
    }

    /// Everywhere a kit for this track might be, best first.
    ///
    /// Both, always. Changing the setting must not make rendered stems vanish,
    /// and a kit is minutes of work — finding one already on disk is worth a
    /// second `exists` call.
    pub fn search(&self, source: &Path) -> Vec<PathBuf> {
        let mut places = vec![self.for_source(source)];
        for other in [source.parent().unwrap_or(Path::new(".")).to_path_buf(), self.folder.clone()]
        {
            if !places.contains(&other) {
                places.push(other);
            }
        }
        places
    }
}

/// An `autotag_score` no match can reach: every one is asked about.
pub const ALWAYS_ASK: f64 = 1.01;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    /// Where audio copied into the collection is kept.
    pub library_path: PathBuf,
    /// Where rendered stem kits go, when they go in one folder.
    pub stems_path: PathBuf,
    /// Whether a kit sits beside its track or in that folder.
    pub stems_in: StemsIn,
    pub on_external: OnExternal,
    /// What to do when a stick comes back with its grids or cues changed.
    pub on_drive_changes: OnDriveChanges,
    /// Which column the browser is ordered by. A preference rather than part
    /// of the collection: it describes how this person likes to look at their
    /// music, not anything about the music.
    pub sort: crate::rows::Sort,
    /// The heading each playlist was sorted by, for a playlist that is not in
    /// its own order. A playlist sorted by artist stays so, opened again or
    /// after a restart, until its `#` is pressed; one with no entry here is in
    /// the order it was put together in. By name, as the sidebar knows them.
    #[serde(skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub playlist_sorts: std::collections::BTreeMap<String, crate::rows::Sort>,
    /// The playlist folders left open in the sidebar, by name. The open ones
    /// rather than the closed, so that a folder nobody has touched, a new one
    /// or one an import brought, starts closed.
    #[serde(skip_serializing_if = "std::collections::BTreeSet::is_empty")]
    pub open_folders: std::collections::BTreeSet<String>,
    /// Which columns the browser shows, and how wide each was left. Also a
    /// preference: it says how this person reads a list, not what is in it.
    #[serde(default)]
    pub columns: crate::rows::Layout,
    /// Which parts of the window are in windows of their own.
    ///
    /// A preference about this person's desk: which screen the waveform lives
    /// on is exactly the sort of thing that is annoying to set twice.
    #[serde(default)]
    pub popped: Vec<crate::app::Pane>,
    /// How the waveform is coloured.
    pub paint: crate::wave::Paint,
    /// Whether a track's length reads as bars or as beats.
    pub length: Length,
    /// Whether the transport shows where you are or what is left.
    #[serde(default)]
    pub counting: Counting,
    /// Which program renders a stem kit. See [`Separator`].
    #[serde(default)]
    pub separator: Separator,
    /// The audio-separator or mlx-audio-separator the RoFormer runs through,
    /// or a folder with one in it. Empty means the one Booth came with, then
    /// whichever is installed: see [`booth_cli::stems::roformer::find`].
    #[serde(default)]
    pub separator_program: String,
    /// How much work a separation is worth.
    pub stem_quality: Quality,
    /// Whether Booth levels a track's loudness, and how. See [`Normalize`].
    #[serde(default)]
    pub normalize: Normalize,
    /// The level **Normalize volume** brings tracks to, in LUFS. Within
    /// [`VOLUME_LEVELS`].
    #[serde(default = "default_volume_level")]
    pub volume_level: f64,
    /// Whether a batch of separations says what it will cost before it starts.
    ///
    /// On, because the expensive job is also the one asked for by accident:
    /// cueing from the words needs an isolated vocal, so a playlist with no
    /// stems rendered turns one menu click into hours of separation without
    /// the word "stems" appearing anywhere.
    #[serde(default = "yes")]
    pub warn_before_stems: bool,
    /// How long a separation takes here, in seconds of work per second of
    /// audio.
    ///
    /// Measured rather than set: the same track is minutes on a laptop's CPU
    /// and seconds on a GPU, so the only honest estimate is what this machine
    /// has just done. `None` means nothing has been timed here yet, and the
    /// warning says so rather than inventing a number.
    #[serde(default)]
    pub stem_pace: Option<f32>,
    /// Whether analysis also fingerprints a track and looks up what it is.
    pub identify: bool,
    /// AcoustID API key. Free from https://acoustid.org/new-application.
    ///
    /// Empty means no lookups; the window says so rather than failing quietly.
    /// `ACOUSTID_API_KEY` in the environment is used when this is empty, so a
    /// key never has to be written into a file to try the feature.
    pub acoustid_key: String,
    /// The confidence at or above which a match is written in without asking.
    ///
    /// Below it, and for anything that disagrees with the file's own tags, the
    /// match becomes a question instead.
    ///
    /// Above 1, as [`ALWAYS_ASK`] is and as a new settings file starts, no
    /// score is ever enough and every match waits in the review inbox.
    pub autotag_score: f64,
    /// The model activation at or above which a genre the model heard is
    /// taken over the one a track has, without asking. `None`, the default,
    /// asks every time.
    ///
    /// Only ever set from the review inbox or Settings, by somebody choosing
    /// to. Never over a genre a person chose, and the file's own tag is only
    /// written the way [`Config::write_tags`] says, which by default leaves a
    /// filled-in tag alone.
    #[serde(default)]
    pub genre_auto: Option<f32>,
    /// The share of heard lines that have to turn up in found words for them
    /// to be taken without asking. `None`, the default, asks every time.
    #[serde(default)]
    pub words_auto: Option<f32>,
    /// How sure a file found for a missing track has to be (see
    /// `missing::weigh`) for the track to be pointed at it without asking.
    /// `None`, the default, asks every time, in Missing tracks.
    #[serde(default)]
    pub relink_auto: Option<f32>,
    /// The confidence under which a match is not shown for review. `None`,
    /// the default for all four of these, shows everything.
    ///
    /// Hides and never drops: what is under it stays in the inbox's file, is
    /// counted where it would have been listed, and comes back when this is
    /// lowered. One for each kind because their numbers do not compare: a
    /// genre's 0.3 is a fair guess where a match's 30% is noise.
    #[serde(default)]
    pub match_min: Option<f32>,
    /// The model activation under which a genre is not shown for review.
    #[serde(default)]
    pub genre_min: Option<f32>,
    /// The share of heard lines under which found words are not shown for
    /// review. Words with nothing heard to compare them with have no share,
    /// and are always shown.
    #[serde(default)]
    pub words_min: Option<f32>,
    /// How sure a file found for a missing track has to be to be shown in
    /// Missing tracks.
    #[serde(default)]
    pub relink_min: Option<f32>,
    /// How much of what the collection knows reaches the files themselves.
    pub write_tags: WriteTags,
    /// The SQLCipher key rekordbox's own libraries are encrypted with.
    ///
    /// Empty means fall back to `REKORDBOX_KEY`, and then to whatever the
    /// build was compiled with. Kept here rather than in the collection for
    /// the same reason the library path is: it describes this machine.
    #[serde(default)]
    pub rekordbox_key: String,
    /// The key the OneLibrary database on a drive is encrypted with.
    ///
    /// A different key from the one above, for a different file, and the two
    /// are not interchangeable: that one opens rekordbox's library on this
    /// computer, this one writes the database the newer players read off a
    /// drive. Empty means fall back to `ONELIBRARY_KEY`, and then to writing
    /// no such database at all.
    #[serde(default)]
    pub onelibrary_key: String,
    /// Where copies of prepared drives go.
    ///
    /// A drive holds hours of work in the one place most likely to be dropped,
    /// left in a booth, or simply to stop working. What goes here is the part
    /// that cannot be made again — the databases, the analysis, the cues, the
    /// play history — with the audio linked rather than copied, so keeping
    /// every drive costs megabytes rather than gigabytes.
    #[serde(default = "default_backups_path")]
    pub backups_path: PathBuf,
    /// Which colour scheme the window draws in, by name.
    ///
    /// A name rather than an index, so a scheme added or reordered later does
    /// not silently repaint somebody's window into a different one.
    #[serde(default = "default_theme")]
    pub theme: String,
    /// How long the pointer has to rest on a control before its help appears,
    /// in milliseconds.
    ///
    /// A number rather than on/off, because the two complaints about hover help
    /// are opposite ones: it gets in the way, and it never comes. Zero shows it
    /// at once, which is what somebody learning the window wants; a second and
    /// a half is what somebody who knows it wants.
    #[serde(default = "default_help_delay_ms")]
    pub help_delay_ms: u32,
    /// The oldest player a drive written here has to work on.
    ///
    /// Everything a newer player wants is written whatever this says — the
    /// phrase section, the three-band waveforms, the second database — because
    /// an older player does not look for those files and writing them costs a
    /// few kilobytes a track. What this decides is what gets *checked*: the
    /// sample-rate ceiling and the format list are a generation's, and a
    /// library checked against a CDJ-3000 and carried to a booth full of NXS2s
    /// is a library that passed every check and will not load.
    #[serde(default)]
    pub oldest_player: booth_cli::compat::Player,
    /// Where a CDJ-3000 emulator is listening for machine-protocol calls.
    ///
    /// Its first instance is 4445 and each further one is a port along, so
    /// this is what to change when the emulator in front of you is a second
    /// one. Only used by "send to the emulator"; nothing connects on its own.
    #[serde(default = "default_emulator_port")]
    pub emulator_port: u16,
    /// Whether a drive is copied when it is written or plugged in.
    #[serde(default = "yes")]
    pub keep_drives: bool,
    /// Recording a set: which input, which of its channels, and where to.
    #[serde(default)]
    pub recording: Recording,
    /// What to do about music on a drive that the library has no copy of.
    #[serde(default)]
    /// Named for what it answers rather than for the old spelling, on purpose.
    ///
    /// The default used to be to store none of it, which is how a library comes
    /// to be full of rows nobody can play. Renaming the setting is what makes
    /// the new default reach a collection that already exists: a saved "store
    /// none of it" was almost always nobody having opened the setting, since
    /// that is what it said before anybody looked, and the two are
    /// indistinguishable on disk. Somebody who really wants it can set it again
    /// in one click, and a whole library cannot be un-lost in one.
    pub from_other_drives: OnForeign,
    /// How wide or tall each panel was left.
    #[serde(default)]
    pub panels: Panels,
    /// How big the main window was left.
    #[serde(default)]
    pub window: crate::window::Window,
    /// Where to find a speech recogniser, for reading the words off a vocal
    /// stem and cueing the hook.
    #[serde(default)]
    pub whisper: Whisper,
    /// Whether to say what kind of record each track is, and where the model
    /// that says it lives.
    #[serde(default)]
    pub genre: Genre,
    /// Which servers to look the words up on.
    #[serde(default)]
    pub lyrics: Lyrics,
    /// How many quick and long jobs may run at once. Set in the Performance
    /// window, from what was measured here; the defaults are reasoned, at
    /// [`crate::job::Queue::workers`].
    #[serde(default)]
    pub workers: crate::telemetry::Workers,
    /// What the hot cues are chosen by.
    #[serde(default)]
    pub cue_rules: CueRules,
}

/// A ruleset for the hot cues: its name, and the English it is read from.
///
/// The English is what is kept, not what it was read as, so that there is one
/// thing to show, to edit and to go by, and no second copy to disagree with it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct CueRuleset {
    pub name: String,
    pub text: String,
}

/// Which ruleset the hot cues are chosen by, and the ones somebody has written.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct CueRules {
    /// By name. Empty for Booth's own, and a name nothing has any more is
    /// Booth's own too.
    pub chosen: String,
    pub written: Vec<CueRuleset>,
}

impl CueRules {
    /// Every ruleset besides Booth's own, and whether it is one somebody wrote.
    pub fn all(&self) -> Vec<(CueRuleset, bool)> {
        let built_in = booth_cli::analysis::ruleset::BUILT_IN
            .iter()
            .map(|&(name, text)| (CueRuleset { name: name.into(), text: text.into() }, false));
        built_in.chain(self.written.iter().cloned().map(|set| (set, true))).collect()
    }

    /// The ruleset the hot cues are chosen by, or `None` for Booth's own.
    pub fn in_force(&self) -> Option<CueRuleset> {
        self.all().into_iter().map(|(set, _)| set).find(|set| set.name == self.chosen)
    }

    /// Whether `name` is a ruleset's already, other than the one called `was`.
    pub fn taken(&self, name: &str, was: Option<&str>) -> bool {
        let same = |other: &str| other.to_lowercase() == name.to_lowercase();
        same(booth_cli::analysis::ruleset::BOOTHS_OWN)
            || self.all().iter().any(|(set, _)| Some(set.name.as_str()) != was && same(&set.name))
    }

    /// Keep a ruleset, in the place of the one called `was` where there is one.
    /// Renaming the one in force leaves it in force.
    pub fn keep(&mut self, set: CueRuleset, was: Option<&str>) {
        match self.written.iter_mut().find(|have| Some(have.name.as_str()) == was) {
            Some(have) => {
                if self.chosen == have.name {
                    self.chosen = set.name.clone();
                }
                *have = set;
            }
            None => self.written.push(set),
        }
    }

    /// Forget a ruleset. Where it was the one in force, Booth's own are again.
    pub fn remove(&mut self, name: &str) {
        self.written.retain(|set| set.name != name);
        if self.chosen == name {
            self.chosen.clear();
        }
    }
}

/// What to run when nothing says otherwise: whisper.cpp's own binary name, as
/// `booth/README.md` tells you to install it.
const DEFAULT_WHISPER: &str = "whisper-cli";

/// Where the speech recogniser lives and what to ask it for.
///
/// Nothing here needs filling in. Booth.app carries whisper.cpp's program, and
/// Settings fetches its weights into the models cache, where they are found
/// when the model is left empty — see
/// [`booth_cli::transcribe::whisper::found_program`] and
/// [`booth_cli::transcribe::whisper::downloaded_model`]. The settings are for
/// pointing somewhere else: a bigger model, OpenAI's program, a build of one's
/// own.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Whisper {
    /// The program to run. `whisper-cli` is whisper.cpp's; `whisper` is
    /// OpenAI's Python one, and is called differently — which of the two it is
    /// is worked out from this name.
    ///
    /// Empty means fall back to `BOOTH_WHISPER_BIN`, then to the whisper.cpp
    /// Booth came with, then to `whisper-cli` on the path.
    pub program: String,
    /// The weights. A path to a `.bin` for whisper.cpp, which cannot run
    /// without one; a name like `small` or `turbo` for the Python program,
    /// which picks its own when this is empty.
    ///
    /// Empty means fall back to `BOOTH_WHISPER_MODEL`, and then, for
    /// whisper.cpp, to the best model fetched into the models cache.
    pub model: String,
    /// The language to transcribe as, e.g. `en`.
    ///
    /// Worth setting. Left to itself the recogniser guesses the language from
    /// the first few seconds, and the first few seconds of an isolated vocal
    /// are usually a breath.
    pub language: String,
}

impl Whisper {
    /// The settings first, then the environment, then the default — the same
    /// order the rekordbox key resolves in, and for the same reason: a feature
    /// should be triable without editing a file.
    ///
    /// The rule is separated from the environment read so that it can be
    /// tested. A test that reads the real environment passes or fails by what
    /// the machine happens to be carrying, which this repository's own
    /// session-start hook demonstrated the moment it was written: it exports
    /// `BOOTH_WHISPER_BIN`, and two tests that had been green for a week went
    /// red without a line of the code under test changing.
    fn chosen(stored: &str, from_env: Option<String>) -> Option<String> {
        let stored = stored.trim();
        if !stored.is_empty() {
            return Some(stored.to_string());
        }
        from_env.filter(|value| !value.trim().is_empty())
    }

    fn setting(stored: &str, variable: &str) -> Option<String> {
        Self::chosen(stored, std::env::var(variable).ok())
    }

    /// The same rule with the fallbacks on the end — the whisper.cpp Booth
    /// came with, then the one on the path — kept apart from the environment
    /// and the disk for the reason [`Self::chosen`] gives.
    fn program_from(stored: &str, from_env: Option<String>, found: Option<PathBuf>) -> String {
        Self::chosen(stored, from_env)
            .or_else(|| found.map(|path| path.display().to_string()))
            .unwrap_or_else(|| DEFAULT_WHISPER.to_string())
    }

    pub fn program(&self) -> String {
        Self::program_from(
            &self.program,
            std::env::var("BOOTH_WHISPER_BIN").ok(),
            booth_cli::transcribe::whisper::found_program(),
        )
    }

    /// The same rule for the weights, with the downloaded model on the end.
    ///
    /// Only for whisper.cpp. OpenAI's program takes a name like `turbo` and
    /// fetches its own, and handed a ggml file it would fail on it.
    fn model_from(
        stored: &str,
        from_env: Option<String>,
        cpp: bool,
        downloaded: impl FnOnce() -> Option<PathBuf>,
    ) -> Option<PathBuf> {
        Self::chosen(stored, from_env).map(PathBuf::from).or_else(|| match cpp {
            true => downloaded(),
            false => None,
        })
    }

    pub fn model(&self) -> Option<PathBuf> {
        let cpp = booth_cli::transcribe::whisper::Flavour::of(Path::new(&self.program()))
            == booth_cli::transcribe::whisper::Flavour::Cpp;
        Self::model_from(
            &self.model,
            std::env::var("BOOTH_WHISPER_MODEL").ok(),
            cpp,
            booth_cli::transcribe::whisper::downloaded_model,
        )
    }

    pub fn language(&self) -> Option<String> {
        Self::setting(&self.language, "BOOTH_WHISPER_LANGUAGE")
    }

    /// The form the engine takes, pointed at a scratch directory of its own.
    pub fn to_cli(&self, work_dir: PathBuf) -> booth_cli::transcribe::whisper::Config {
        booth_cli::transcribe::whisper::Config {
            program: self.program().into(),
            model: self.model(),
            language: self.language(),
            flavour: None,
            work_dir,
        }
    }

    /// Whether this is set up far enough to be worth starting.
    ///
    /// whisper.cpp needs a model file naming and will not run without one, so a
    /// library with no model set is told that before a stem is rendered rather
    /// than after.
    pub fn ready(&self) -> Result<(), String> {
        let program = self.program();
        let cpp = booth_cli::transcribe::whisper::Flavour::of(Path::new(&program))
            == booth_cli::transcribe::whisper::Flavour::Cpp;
        match cpp && self.model().is_none() {
            true => Err(format!(
                "{program} needs a model file. Download one under Words in Settings, or name \
                 one there or in BOOTH_WHISPER_MODEL."
            )),
            false => Ok(()),
        }
    }
}

/// Whether to say what kind of record each track is, and with what.
///
/// A switch, and one that starts off. Booth does not ship the model — it is
/// the Music Technology Group's, under a licence that is theirs to grant and
/// not this program's to assume — and fetches it from them only when asked,
/// which switches this on; and even with the file to hand, hearing a track
/// costs about thirteen seconds on top of its analysis. [`Whisper`] gets by without a switch because the words are asked
/// for by a button and cost nothing until then; the genre is heard as part of
/// every analysis, so a file that happens to be in the cache — this
/// repository's own hook puts one there — must not be the same thing as
/// wanting it. The README says what the model is.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Genre {
    /// Hear the genre of each track analysed. Off, the model is not looked
    /// for, and a track keeps whatever genre it already has.
    pub enabled: bool,
    /// The ONNX file. Empty means fall back to `BOOTH_GENRE_MODEL`, and then
    /// to `~/.cache/booth/models/discogs-effnet-bsdynamic-1.onnx` if it is
    /// there, which is where the repository's own hook puts it.
    pub model: String,
}

impl Genre {
    /// Where the model is, whether or not it is wanted: the setting first,
    /// then the environment, then the cache — see
    /// [`booth_cli::analysis::style::locate`]. Whether to load it is
    /// [`Self::enabled`], which the analysis asks first; this is kept apart
    /// so that Settings can show where a model would be read from before the
    /// switch is thrown.
    pub fn model(&self) -> Option<PathBuf> {
        booth_cli::analysis::style::locate(Some(Path::new(self.model.trim())))
    }
}

/// Where to look a track's words up before listening for them.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Lyrics {
    /// The servers to ask, in order, separated by commas or spaces: lrclib.net,
    /// or a mirror of it run from lrclib's own code and its database dump.
    /// Each lookup goes to the first one that is answering; a server that
    /// fails three lookups in a row is passed over for the rest of the batch.
    ///
    /// Empty means fall back to `BOOTH_LYRICS_SERVERS`, and then to lrclib.net
    /// alone. A list without lrclib.net in it never asks lrclib.net.
    pub servers: String,
}

impl Lyrics {
    /// The settings first, then the environment, then lrclib.net: the order
    /// [`Whisper::chosen`] gives, and kept apart from the environment for the
    /// reason it gives.
    fn servers_from(stored: &str, from_env: Option<String>) -> Vec<String> {
        let chosen = Whisper::chosen(stored, from_env)
            .map(|list| booth_cli::tag::lyrics::servers(&list))
            .unwrap_or_default();
        match chosen.is_empty() {
            true => vec![booth_cli::tag::lyrics::LRCLIB.to_string()],
            false => chosen,
        }
    }

    /// The servers a lookup asks, in order.
    pub fn servers(&self) -> Vec<String> {
        Self::servers_from(&self.servers, std::env::var("BOOTH_LYRICS_SERVERS").ok())
    }
}

/// The panel sizes, in points, as the window was last left.
///
/// A preference about this person's screen and how they like to work, which is
/// what this file is for — and the one thing about a window that is genuinely
/// annoying to set twice.
#[derive(Copy, Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Panels {
    pub collection: f32,
    pub inspector: f32,
    pub dock: f32,
}

impl Default for Panels {
    fn default() -> Self {
        Self { collection: 178.0, inspector: 210.0, dock: 44.0 }
    }
}

impl Panels {
    /// Whether `size` is far enough from what is stored to be worth writing.
    ///
    /// A drag arrives as a stream of sub-point changes, and a panel that
    /// rewrote the settings file on each of them would write a hundred times
    /// across one drag.
    pub fn differs(before: f32, after: f32) -> bool {
        (before - after).abs() >= 1.0
    }
}

/// When a name in the collection is also written into the file's tag block.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum WriteTags {
    /// Never. The collection is the only record.
    Never,
    /// Only where the file says nothing.
    ///
    /// The default, and the asymmetry is the point: filling in a blank is not
    /// the same act as overwriting somebody's answer. A fingerprint lookup that
    /// names an untagged file has found out something true about it, and
    /// leaving that only in the collection means the file stays anonymous to
    /// every other program that opens it.
    #[default]
    Fill,
    /// Every name change, including over a value already there.
    Always,
}

impl WriteTags {
    pub const ALL: [WriteTags; 3] = [WriteTags::Never, WriteTags::Fill, WriteTags::Always];

    pub fn label(self) -> &'static str {
        match self {
            WriteTags::Never => "Never",
            WriteTags::Fill => "Only fill blanks",
            WriteTags::Always => "Always",
        }
    }

    pub fn blurb(self) -> &'static str {
        match self {
            WriteTags::Never => "The collection keeps the names to itself",
            WriteTags::Fill => "A lookup fills in an untagged file; nothing is overwritten",
            WriteTags::Always => "Every edit and every match rewrites the file's tags",
        }
    }

    /// What to do about a field the file already has a value for, or `None`
    /// when the file should not be touched at all.
    pub fn on_existing(self) -> Option<booth_cli::tag::OnExisting> {
        match self {
            WriteTags::Never => None,
            WriteTags::Fill => Some(booth_cli::tag::OnExisting::Keep),
            WriteTags::Always => Some(booth_cli::tag::OnExisting::Overwrite),
        }
    }
}

/// What one timed separation makes of the pace so far.
///
/// A running average weighted towards the last few rather than a mean over
/// everything, so that moving a laptop onto its GPU, or off battery, shows up
/// within a handful of tracks instead of being averaged away over a library.
/// `None` out means the measurement said nothing usable and the stored pace
/// should stand.
fn folded(previous: Option<f32>, took_secs: f32, audio_secs: f32) -> Option<f32> {
    if !took_secs.is_finite() || !audio_secs.is_finite() || took_secs <= 0.0 || audio_secs <= 0.0 {
        return None;
    }
    let measured = took_secs / audio_secs;
    Some(match previous {
        Some(pace) if pace > 0.0 => pace * (1.0 - PACE_WEIGHT) + measured * PACE_WEIGHT,
        _ => measured,
    })
}

/// How much of the pace one fresh measurement is allowed to be.
const PACE_WEIGHT: f32 = 0.3;

impl Default for Config {
    fn default() -> Self {
        Self {
            library_path: default_library_path(),
            stems_path: data_dir().join("stems"),
            stems_in: StemsIn::default(),
            on_external: OnExternal::default(),
            on_drive_changes: OnDriveChanges::default(),
            sort: crate::rows::Sort::default(),
            playlist_sorts: std::collections::BTreeMap::new(),
            open_folders: std::collections::BTreeSet::new(),
            columns: crate::rows::Layout::default(),
            popped: Vec::new(),
            panels: Panels::default(),
            window: crate::window::Window::default(),
            paint: crate::wave::Paint::default(),
            length: Length::default(),
            counting: Counting::default(),
            separator: Separator::default(),
            separator_program: String::new(),
            stem_quality: Quality::default(),
            normalize: Normalize::default(),
            volume_level: DEFAULT_VOLUME_LEVEL,
            warn_before_stems: true,
            stem_pace: None,
            identify: true,
            acoustid_key: String::new(),
            // Off. Booth changes a library only when somebody has said yes,
            // and a threshold is a yes given in advance: it is for the person
            // to give, from the review inbox or Settings, not for the program
            // to have given on their behalf. Decided by Jonathan, 2026-12-08;
            // it used to be 0.9. A settings file that already says 0.9 keeps
            // it.
            autotag_score: ALWAYS_ASK,
            genre_auto: None,
            words_auto: None,
            relink_auto: None,
            match_min: None,
            genre_min: None,
            words_min: None,
            relink_min: None,
            write_tags: WriteTags::default(),
            rekordbox_key: String::new(),
            onelibrary_key: String::new(),
            backups_path: default_backups_path(),
            theme: default_theme(),
            emulator_port: booth_cli::emulator::DEFAULT_PORT,
            help_delay_ms: default_help_delay_ms(),
            oldest_player: booth_cli::compat::Player::default(),
            keep_drives: true,
            recording: Recording::default(),
            from_other_drives: OnForeign::default(),
            whisper: Whisper::default(),
            genre: Genre::default(),
            lyrics: Lyrics::default(),
            workers: crate::telemetry::Workers::default(),
            cue_rules: CueRules::default(),
        }
    }
}

/// Beside the library rather than under the data directory: these are copies
/// of somebody's work, and a person should be able to find them, look inside
/// one and copy it back onto a stick without this program's help.
fn default_backups_path() -> PathBuf {
    default_library_path()
        .parent()
        .map(|at| at.join("booth-drives"))
        .unwrap_or_else(|| data_dir().join("drives"))
}

/// What a set is recorded from, and where it goes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Recording {
    /// The input, as the sound system identifies it, or `None` for the
    /// machine's default input.
    ///
    /// The identifier rather than the name: on a Mac it is the device's UID,
    /// which outlives a rename and tells two of the same interface apart, and
    /// on Linux a name is a description several PCMs can share.
    pub device: Option<String>,
    /// What the input was called when it was chosen, to say which is missing
    /// when it is not plugged in.
    pub device_name: Option<String>,
    /// The first of the two channels recorded, counted from 0: 0 is 1–2.
    ///
    /// A mixer's USB send is several pairs, and the master is on whichever
    /// the mixer is set to send it on; an interface's line in is usually 1–2.
    pub first_channel: u16,
    /// Beside the library, in the music folder: a set is a recording somebody
    /// will want to find, listen back to and send on.
    pub folder: PathBuf,
}

impl Default for Recording {
    fn default() -> Self {
        Self {
            device: None,
            device_name: None,
            first_channel: 0,
            folder: default_library_path()
                .parent()
                .map(|music| music.join("Booth Recordings"))
                .unwrap_or_else(|| data_dir().join("recordings")),
        }
    }
}

/// Serde needs a function to call for a default that is not `false`.
fn yes() -> bool {
    true
}

/// Under the home directory's music folder, not under the data directory.
///
/// The data directory is for a few hundred kilobytes of collection; this is for
/// however many gigabytes of audio, somewhere a person would look for it.
fn default_library_path() -> PathBuf {
    let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("."));
    home.join("Music").join("Booth")
}

impl Config {
    /// The AcoustID key to use: the settings', the environment's, and then
    /// the one this build carries, if it carries one — see
    /// [`booth_cli::tag::acoustid::BUNDLED_KEY`].
    pub fn key(&self) -> Option<String> {
        let chosen = Whisper::chosen(&self.acoustid_key, std::env::var("ACOUSTID_API_KEY").ok());
        booth_cli::tag::acoustid::key(chosen.as_deref())
    }

    pub fn path() -> PathBuf {
        data_dir().join("config.json")
    }

    /// Fold one timed separation into what this machine is known to manage.
    pub fn record_stem_pace(&mut self, took_secs: f32, audio_secs: f32) {
        if let Some(pace) = folded(self.stem_pace, took_secs, audio_secs) {
            self.stem_pace = Some(pace);
        }
    }

    /// How long separating this much audio should take here, if anything has
    /// been timed here to say.
    pub fn stem_estimate(&self, audio_secs: f64) -> Option<std::time::Duration> {
        let pace = self.stem_pace.filter(|pace| *pace > 0.0)? as f64;
        Some(std::time::Duration::from_secs_f64((audio_secs * pace).max(0.0)))
    }

    /// Read the settings, or the defaults if there are none yet.
    ///
    /// Unlike the collection, a settings file that will not parse is not fatal:
    /// there is nothing in it that cannot be set again, and refusing to open
    /// the window over it would be worse than starting from the defaults.
    pub fn load(path: &Path) -> Self {
        let mut config: Self = std::fs::read_to_string(path)
            .ok()
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_default();
        // A settings file written before a column existed does not mention it,
        // and one edited by hand can say anything. Sorting that out here means
        // nothing downstream has to wonder whether the list it was handed
        // covers every column.
        config.columns.repair();
        config.window.repair();
        // The slider cannot leave the range, and a hand-edited file can.
        config.volume_level =
            config.volume_level.clamp(*VOLUME_LEVELS.start(), *VOLUME_LEVELS.end());
        config.approve_only_what_is_shown();
        // One window each. A hand-edited file naming the same section twice
        // would have it drawn twice in one frame under one window id, which is
        // a state egui has no good answer for.
        let mut seen = Vec::new();
        config.popped.retain(|pane| match seen.contains(pane) {
            true => false,
            false => {
                seen.push(*pane);
                true
            }
        });
        config
    }

    /// Raise any automatic approval that sits under its kind's minimum to it.
    ///
    /// Something too unsure to be shown to a person is too unsure to be done
    /// without telling them, and the two are set by separate sliders that
    /// could otherwise be left the wrong way round.
    pub fn approve_only_what_is_shown(&mut self) {
        if let Some(min) = self.match_min {
            self.autotag_score = self.autotag_score.max(f64::from(min));
        }
        for (auto, min) in [
            (&mut self.genre_auto, self.genre_min),
            (&mut self.words_auto, self.words_min),
            (&mut self.relink_auto, self.relink_min),
        ] {
            if let (Some(auto), Some(min)) = (auto, min) {
                *auto = auto.max(min);
            }
        }
    }

    pub fn save(&self, path: &Path) -> anyhow::Result<()> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(path, serde_json::to_vec_pretty(self)?)?;
        Ok(())
    }

    /// Whether a file is already inside the library folder.
    /// The rekordbox key from the settings, if one was put there.
    pub fn rekordbox_key(&self) -> Option<&str> {
        let key = self.rekordbox_key.trim();
        (!key.is_empty()).then_some(key)
    }

    /// The OneLibrary key from the settings, if one was put there.
    pub fn onelibrary_key(&self) -> Option<&str> {
        let key = self.onelibrary_key.trim();
        (!key.is_empty()).then_some(key)
    }

    /// Whether a drive written now would carry the database the newer players
    /// read.
    ///
    /// The settings first, then the environment — the same order the export
    /// itself resolves it in, so what the sync sheet promises and what the
    /// write does cannot come apart.
    pub fn writes_onelibrary(&self) -> bool {
        booth_cli::rekordbox::onelibrary_key(self.onelibrary_key()).is_some()
    }

    /// Where stems go and where to look for ones already rendered.
    pub fn stems_location(&self) -> StemsLocation {
        StemsLocation { in_: self.stems_in, folder: self.stems_path.clone() }
    }

    pub fn holds(&self, path: &Path) -> bool {
        // Compared after resolving both, so that a symlinked or relative path
        // into the library is recognised as being in it.
        let library = resolve(&self.library_path);
        resolve(path).starts_with(&library)
    }

    /// Where a file would go if it were copied in.
    ///
    /// One folder per artist, which is the layout the drive uses too, so a
    /// person browsing the library folder sees the same shape they will see on
    /// the stick.
    pub fn destination_for(&self, artist: &str, source: &Path) -> PathBuf {
        let name = source.file_name().unwrap_or_else(|| std::ffi::OsStr::new("track"));
        self.library_path.join(folder_name(artist)).join(name)
    }
}

/// Absolute and symlink-free where possible, and unchanged where not — a path
/// that does not exist yet cannot be canonicalised, and still has to compare.
fn resolve(path: &Path) -> PathBuf {
    path.canonicalize().unwrap_or_else(|_| match path.is_absolute() {
        true => path.to_path_buf(),
        false => std::env::current_dir().unwrap_or_default().join(path),
    })
}

/// A folder name a filesystem will accept, matching what the drive writer does
/// with the same artist.
fn folder_name(artist: &str) -> String {
    let cleaned: String = artist
        .chars()
        .map(|c| if c.is_control() || "/\\:*?\"<>|".contains(c) { '_' } else { c })
        .collect();
    let trimmed = cleaned.trim().trim_end_matches('.');
    if trimmed.is_empty() {
        "Unknown Artist".to_string()
    } else {
        trimmed.chars().take(60).collect()
    }
}

/// Copy a file into the library, and say where it landed.
///
/// Never overwrites. A file already there with the same contents is the answer
/// rather than a second copy — re-importing a folder should not double it — and
/// a *different* file with the same name gets a suffix, because two records
/// called `01 - Intro.mp3` are two different records.
pub fn copy_in(config: &Config, artist: &str, source: &Path) -> anyhow::Result<PathBuf> {
    let wanted = config.destination_for(artist, source);
    if let Some(parent) = wanted.parent() {
        std::fs::create_dir_all(parent)?;
    }

    let mut candidate = wanted.clone();
    let mut attempt = 1;
    while candidate.exists() {
        if same_file(&candidate, source)? {
            return Ok(candidate);
        }
        attempt += 1;
        candidate = numbered(&wanted, attempt);
    }

    // Copied via a temporary name in the same folder, so an interrupted copy
    // does not leave a half-written file that looks like a track.
    let partial = candidate.with_extension("booth-partial");
    std::fs::copy(source, &partial)?;
    std::fs::rename(&partial, &candidate)?;
    Ok(candidate)
}

/// `name.flac` becomes `name (2).flac`.
fn numbered(path: &Path, attempt: u32) -> PathBuf {
    let stem = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let extension = path.extension().map(|e| e.to_string_lossy().into_owned());
    let name = match extension {
        Some(extension) => format!("{stem} ({attempt}).{extension}"),
        None => format!("{stem} ({attempt})"),
    };
    path.with_file_name(name)
}

/// Whether two paths hold the same bytes.
///
/// The size is checked first, which settles almost every case without reading
/// anything; the contents are only compared when the sizes agree.
fn same_file(a: &Path, b: &Path) -> std::io::Result<bool> {
    let (left, right) = (std::fs::metadata(a)?, std::fs::metadata(b)?);
    if left.len() != right.len() {
        return Ok(false);
    }
    Ok(std::fs::read(a)? == std::fs::read(b)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_volume_level_is_remembered_starts_at_minus_18_and_stays_in_range() {
        let dir = std::env::temp_dir().join(format!("booth-volume-level-{}", std::process::id()));
        let path = dir.join("config.json");
        assert_eq!(Config::load(&path).volume_level, -18.0);

        Config { volume_level: -11.5, ..Config::default() }.save(&path).unwrap();
        assert_eq!(Config::load(&path).volume_level, -11.5);

        // A settings file from before there was a level, and one edited to a
        // level no slider would give.
        std::fs::write(&path, r#"{"normalize":"Reencode"}"#).unwrap();
        assert_eq!(Config::load(&path).volume_level, -18.0);
        std::fs::write(&path, r#"{"volume_level":3.0}"#).unwrap();
        assert_eq!(Config::load(&path).volume_level, -9.0);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_level_typed_with_or_without_its_minus_is_the_same_level() {
        for typed in ["-12", "12", "\u{2212}12 LUFS"] {
            assert_eq!(level_typed(typed), Some(-12.0), "{typed}");
        }
        assert_eq!(level_typed("loud"), None);
        assert_eq!(level_text(-12.5), "\u{2212}12.5 LUFS");
    }

    #[test]
    fn the_first_separation_timed_is_the_pace() {
        assert_eq!(folded(None, 120.0, 240.0), Some(0.5));
    }

    #[test]
    fn a_later_separation_moves_the_pace_towards_itself_without_replacing_it() {
        let pace = folded(Some(1.0), 120.0, 240.0).unwrap();
        assert!(pace > 0.5 && pace < 1.0, "one measurement took over: {pace}");
        assert!((pace - 0.85).abs() < 0.001, "{pace}");
    }

    #[test]
    fn a_measurement_of_nothing_leaves_the_pace_alone() {
        assert_eq!(folded(Some(2.0), 0.0, 240.0), None);
        assert_eq!(folded(Some(2.0), 120.0, 0.0), None);
        assert_eq!(folded(Some(2.0), f32::NAN, 240.0), None);
    }

    #[test]
    fn nothing_timed_yet_means_no_estimate_rather_than_a_guess() {
        let config = Config { stem_pace: None, ..Config::default() };
        assert_eq!(config.stem_estimate(600.0), None);
    }

    #[test]
    fn an_estimate_is_the_pace_over_the_audio() {
        let config = Config { stem_pace: Some(0.5), ..Config::default() };
        assert_eq!(config.stem_estimate(600.0), Some(std::time::Duration::from_secs(300)));
    }

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("booth-cfg-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn config_in(dir: &Path) -> Config {
        Config { library_path: dir.join("library"), ..Config::default() }
    }

    #[test]
    fn a_folder_left_open_is_kept_across_a_restart_and_the_rest_start_closed() {
        let dir = scratch("open-folders");
        let path = dir.join("settings.json");

        // A settings file from before folders closed names none of them.
        config_in(&dir).save(&path).unwrap();
        let written = std::fs::read_to_string(&path).unwrap();
        assert!(!written.contains("open_folders"), "{written}");
        assert!(Config::load(&path).open_folders.is_empty());

        let mut config = config_in(&dir);
        config.open_folders.insert("Nights".into());
        config.save(&path).unwrap();
        let open = Config::load(&path).open_folders;
        assert!(open.contains("Nights") && open.len() == 1);

        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_playlists_heading_is_kept_across_a_restart_and_none_writes_nothing() {
        let dir = scratch("playlist-sorts");
        let path = dir.join("settings.json");

        // A settings file with no playlist sorted says nothing about them, so
        // one written before they were kept reads the same as before.
        config_in(&dir).save(&path).unwrap();
        let written = std::fs::read_to_string(&path).unwrap();
        assert!(!written.contains("playlist_sorts"), "{written}");

        let mut config = config_in(&dir);
        let by_artist =
            crate::rows::Sort { column: crate::rows::Column::Artist, descending: false };
        config.playlist_sorts.insert("peak".into(), by_artist);
        config.save(&path).unwrap();
        assert_eq!(Config::load(&path).playlist_sorts.get("peak"), Some(&by_artist));

        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn the_default_is_to_take_a_copy() {
        // The whole point: a collection that is missing a file on the night is
        // worse than a collection that used some disk.
        assert_eq!(Config::default().on_external, OnExternal::Copy);
    }

    #[test]
    fn music_is_kept_where_a_person_would_look_for_it() {
        let config = Config::default();
        assert!(config.library_path.is_absolute());
        assert!(config.library_path.ends_with("Booth"));
        assert!(
            !config.library_path.starts_with(data_dir()),
            "gigabytes of audio do not belong in the data directory"
        );
    }

    #[test]
    fn a_key_comes_from_the_settings_or_the_environment_and_then_is_booths_own() {
        let mut config = Config::default();
        assert_eq!(config.acoustid_key, "");

        config.acoustid_key = "  typed-in  ".into();
        assert_eq!(config.key().as_deref(), Some("typed-in"), "trimmed, because it is pasted");

        // Blank means the environment gets a turn, so a key can be tried
        // without writing it into a file.
        config.acoustid_key = "   ".into();
        // SAFETY: single-threaded test, and the variable is read back at once.
        unsafe { std::env::set_var("ACOUSTID_API_KEY", "from-env") };
        assert_eq!(config.key().as_deref(), Some("from-env"));
        let booths = Some(booth_cli::tag::acoustid::BUNDLED_KEY.to_string());
        unsafe { std::env::set_var("ACOUSTID_API_KEY", "") };
        assert_eq!(config.key(), booths, "an empty variable is not a key");
        unsafe { std::env::remove_var("ACOUSTID_API_KEY") };
        assert_eq!(config.key(), booths);
    }

    #[test]
    fn out_of_the_box_no_match_is_written_in_without_asking() {
        // Being wrong here renames somebody's records without them noticing,
        // and a threshold is a yes given in advance, which is theirs to give.
        let config = Config::default();
        assert!(config.autotag_score > 1.0);
        assert!(config.identify, "a fingerprint is most of what fills a bare file in");
    }

    #[test]
    fn a_settings_file_that_approves_what_it_would_not_show_is_read_as_approving_less() {
        let dir = scratch("approve-hidden");
        let path = dir.join("config.json");
        std::fs::write(
            &path,
            r#"{"autotag_score": 0.6, "match_min": 0.8, "genre_auto": 0.5, "genre_min": 0.3,
                "relink_min": 0.7}"#,
        )
        .unwrap();
        let config = Config::load(&path);
        assert_eq!(config.autotag_score, f64::from(0.8_f32));
        assert_eq!(config.genre_auto, Some(0.5), "already over what is shown");
        assert_eq!(config.relink_auto, None, "a minimum turns no automation on");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_length_reads_in_bars_by_default() {
        // The unit a set is built in. Eight bars of intro is a thing a DJ
        // thinks; thirty-two beats of intro is arithmetic.
        assert_eq!(Config::default().length, Length::Bars);
        assert_eq!(Length::Bars.count(736), 184);
        assert_eq!(Length::Beats.count(736), 736);
    }

    #[test]
    fn a_part_bar_at_the_end_does_not_round_up_to_a_whole_one() {
        // 183 bars and three beats is 183 bars, not 184: a bar that is not
        // there is not a bar to cue into.
        assert_eq!(Length::Bars.count(735), 183);
        assert_eq!(Length::Bars.count(3), 0);
    }

    #[test]
    fn a_position_counts_the_way_a_dj_counts_out_loud() {
        // 1.1 1.2 1.3 1.4 2.1 — bars and beats both from one.
        let readings: Vec<String> = (0..5).map(|beat| Length::Bars.position(beat)).collect();
        assert_eq!(readings, vec!["1.1", "1.2", "1.3", "1.4", "2.1"]);
        // The top of the track is the first beat of the first bar, not zero.
        assert_eq!(Length::Bars.position(0), "1.1");
        assert_eq!(Length::Bars.position(63), "16.4");
        assert_eq!(Length::Bars.position(64), "17.1");
    }

    #[test]
    fn in_beats_a_position_is_just_the_beat_number() {
        assert_eq!(Length::Beats.position(0), "1");
        assert_eq!(Length::Beats.position(63), "64");
    }

    #[test]
    fn stems_are_rendered_by_demucs_unless_said_otherwise() {
        // The one most people have, and the one every earlier settings file
        // was written against: a file from before the choice existed must
        // mean what it meant.
        assert_eq!(Config::default().separator, Separator::Demucs);
        assert_eq!(Separator::Demucs.to_cli(), booth_cli::stems::Backend::Demucs);
        assert_eq!(Separator::Roformer.to_cli(), booth_cli::stems::Backend::Roformer);
        let older: Config = serde_json::from_str("{}").unwrap();
        assert_eq!(older.separator, Separator::Demucs);
    }

    #[test]
    fn stems_are_rendered_well_by_default() {
        // Rendered once, played for years: the slow one is the right default.
        assert_eq!(Config::default().stem_quality, Quality::High);
        assert_eq!(Quality::High.to_cli().model(), "htdemucs_ft");
        assert_eq!(Quality::High.to_cli().shifts(), 2);
        assert_eq!(Quality::Standard.to_cli().model(), "htdemucs");
        assert_eq!(Quality::Standard.to_cli().shifts(), 0);
    }

    #[test]
    fn one_of_something_is_not_ones() {
        assert_eq!(Length::Bars.describe(4), "1 bar");
        assert_eq!(Length::Beats.describe(1), "1 beat");
        assert_eq!(Length::Bars.describe(8), "2 bars");
        assert_eq!(Length::Beats.describe(0), "0 beats");
    }

    #[test]
    fn settings_survive_a_round_trip() {
        let dir = scratch("roundtrip");
        let path = dir.join("config.json");

        let mut config = config_in(&dir);
        config.on_external = OnExternal::Ask;
        config.write_tags = WriteTags::Always;
        config.acoustid_key = "abc123".into();
        config.autotag_score = 0.75;
        config.paint = crate::wave::Paint::Stems;
        config.length = Length::Beats;
        config.stem_quality = Quality::Standard;
        config.separator = Separator::Roformer;
        config.separator_program = "~/venvs/stems/bin/mlx-audio-separator".into();
        config.sort = crate::rows::Sort { column: crate::rows::Column::Bpm, descending: true };
        config
            .cue_rules
            .keep(CueRuleset { name: "Mine".into(), text: "A on the first drop".into() }, None);
        config.cue_rules.chosen = "Mine".into();
        config.save(&path).unwrap();

        assert_eq!(Config::load(&path), config);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_ruleset_renamed_stays_in_force_and_one_removed_hands_back_to_booths_own() {
        let set = |name: &str| CueRuleset { name: name.into(), text: "A on the hook".into() };
        let mut rules = CueRules::default();
        assert_eq!(rules.in_force(), None, "Booth's own until something else is chosen");
        rules.keep(set("Mine"), None);
        rules.chosen = "Mine".into();
        rules.keep(set("Ours"), Some("Mine"));
        assert_eq!(rules.in_force(), Some(set("Ours")));
        assert_eq!(rules.written.len(), 1);
        assert!(rules.taken("ours", None) && !rules.taken("Ours", Some("Ours")));
        assert!(rules.taken("phrases, in order", None), "nor may one take a built-in's name");
        rules.remove("Ours");
        assert_eq!(rules.in_force(), None);
        // A name nothing has, in a file edited by hand.
        rules.chosen = "Gone".into();
        assert_eq!(rules.in_force(), None);
    }

    #[test]
    fn a_broken_settings_file_is_not_fatal() {
        let dir = scratch("broken");
        let path = dir.join("config.json");
        std::fs::write(&path, b"{not json").unwrap();
        // Unlike the collection, there is nothing here that cannot be set
        // again, so the window opens on the defaults rather than not at all.
        assert_eq!(Config::load(&path), Config::default());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_missing_settings_file_is_the_defaults() {
        assert_eq!(Config::load(Path::new("/nowhere/config.json")), Config::default());
    }

    #[test]
    fn a_file_in_the_library_folder_is_not_external() {
        let dir = scratch("holds");
        let config = config_in(&dir);
        std::fs::create_dir_all(config.library_path.join("Batu")).unwrap();
        let inside = config.library_path.join("Batu").join("Marius.flac");
        std::fs::write(&inside, b"x").unwrap();

        assert!(config.holds(&inside));
        assert!(!config.holds(&dir.join("downloads").join("Marius.flac")));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_file_that_does_not_exist_yet_still_answers() {
        // Nothing has been created, so neither path can be canonicalised; the
        // comparison still has to work, because it decides whether to copy.
        let config = Config { library_path: PathBuf::from("/music/library"), ..Config::default() };
        assert!(config.holds(Path::new("/music/library/Batu/Marius.flac")));
        assert!(!config.holds(Path::new("/downloads/Marius.flac")));
    }

    #[test]
    fn the_library_is_laid_out_by_artist_the_way_the_drive_is() {
        let config = Config { library_path: PathBuf::from("/music"), ..Config::default() };
        let to = config.destination_for("Batu", Path::new("/downloads/Marius.flac"));
        assert_eq!(to, PathBuf::from("/music/Batu/Marius.flac"));
    }

    #[test]
    fn an_artist_name_a_filesystem_would_refuse_is_cleaned_up() {
        let config = Config { library_path: PathBuf::from("/music"), ..Config::default() };
        let to = config.destination_for("AC/DC", Path::new("/d/x.flac"));
        assert_eq!(to, PathBuf::from("/music/AC_DC/x.flac"));

        let to = config.destination_for("   ", Path::new("/d/x.flac"));
        assert_eq!(to, PathBuf::from("/music/Unknown Artist/x.flac"));
    }

    #[test]
    fn copying_in_puts_the_file_where_it_says_it_will() {
        let dir = scratch("copy");
        let config = config_in(&dir);
        let source = dir.join("downloads").join("Marius.flac");
        std::fs::create_dir_all(source.parent().unwrap()).unwrap();
        std::fs::write(&source, b"audio").unwrap();

        let landed = copy_in(&config, "Batu", &source).unwrap();
        assert_eq!(landed, config.library_path.join("Batu").join("Marius.flac"));
        assert_eq!(std::fs::read(&landed).unwrap(), b"audio");
        assert!(source.exists(), "the original must not be moved");
        assert!(config.holds(&landed));

        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn copying_the_same_file_twice_does_not_make_a_second_copy() {
        let dir = scratch("copy-twice");
        let config = config_in(&dir);
        let source = dir.join("Marius.flac");
        std::fs::write(&source, b"audio").unwrap();

        let first = copy_in(&config, "Batu", &source).unwrap();
        let second = copy_in(&config, "Batu", &source).unwrap();
        assert_eq!(first, second, "re-importing a folder should not double it");

        let files: Vec<_> = std::fs::read_dir(config.library_path.join("Batu")).unwrap().collect();
        assert_eq!(files.len(), 1);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_different_file_with_the_same_name_is_kept_separately() {
        let dir = scratch("collide");
        let config = config_in(&dir);
        let one = dir.join("a").join("01 - Intro.mp3");
        let two = dir.join("b").join("01 - Intro.mp3");
        for (path, bytes) in [(&one, b"first".as_slice()), (&two, b"second-and-longer".as_slice())]
        {
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, bytes).unwrap();
        }

        let first = copy_in(&config, "Various", &one).unwrap();
        let second = copy_in(&config, "Various", &two).unwrap();
        assert_ne!(first, second, "two different records were merged into one");
        assert!(second.to_string_lossy().contains("(2)"), "{}", second.display());
        // And neither was overwritten.
        assert_eq!(std::fs::read(&first).unwrap(), b"first");
        assert_eq!(std::fs::read(&second).unwrap(), b"second-and-longer");

        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_same_sized_but_different_file_is_still_a_different_file() {
        let dir = scratch("same-size");
        let config = config_in(&dir);
        let one = dir.join("a").join("x.mp3");
        let two = dir.join("b").join("x.mp3");
        for (path, bytes) in [(&one, b"AAAA".as_slice()), (&two, b"BBBB".as_slice())] {
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, bytes).unwrap();
        }

        let first = copy_in(&config, "X", &one).unwrap();
        let second = copy_in(&config, "X", &two).unwrap();
        assert_ne!(first, second, "size alone must not be taken for sameness");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn an_interrupted_copy_leaves_nothing_that_looks_like_a_track() {
        let dir = scratch("partial");
        let config = config_in(&dir);
        let source = dir.join("Marius.flac");
        std::fs::write(&source, b"audio").unwrap();
        copy_in(&config, "Batu", &source).unwrap();

        let leftovers: Vec<String> = std::fs::read_dir(config.library_path.join("Batu"))
            .unwrap()
            .filter_map(|e| e.ok())
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(leftovers, vec!["Marius.flac".to_string()], "{leftovers:?}");
        std::fs::remove_dir_all(&dir).unwrap();
    }
}

/// What the transport says, and which way round.
#[cfg(test)]
mod counting_the_track {
    use super::*;

    /// 128 beats — 32 bars — over four minutes, with the playhead a quarter
    /// of the way in.
    const BEATS: usize = 128;
    const TOTAL_MS: u32 = 240_000;
    const AT_MS: u32 = 60_000;
    const BEAT: usize = 32;

    #[test]
    fn where_you_are_is_the_bar_and_the_clock() {
        let reading = Counting::Elapsed.reading(Length::Bars, BEAT, BEATS, AT_MS, TOTAL_MS);
        assert_eq!(reading, "9.1 · 1:00");
    }

    #[test]
    fn what_is_left_is_two_counts_and_both_say_so() {
        // Bars to the end and time to the end, each with a minus in front.
        // A position is one-based and a count is not, so they are written
        // differently on purpose: "9.1" and "24" must not be read as the same
        // kind of number.
        let reading = Counting::Remaining.reading(Length::Bars, BEAT, BEATS, AT_MS, TOTAL_MS);
        assert_eq!(reading, "-24 · -3:00");
    }

    #[test]
    fn the_unit_is_still_whichever_one_the_settings_ask_for() {
        assert_eq!(
            Counting::Remaining.reading(Length::Beats, BEAT, BEATS, AT_MS, TOTAL_MS),
            "-96 · -3:00"
        );
        assert_eq!(
            Counting::Elapsed.reading(Length::Beats, BEAT, BEATS, AT_MS, TOTAL_MS),
            "33 · 1:00"
        );
    }

    #[test]
    fn a_playhead_past_the_end_reads_as_the_end_rather_than_as_a_negative() {
        // The deck can run a moment past the last beat, and a transport that
        // said "-1 bar" there would be saying something that is not true.
        let reading = Counting::Remaining.reading(Length::Bars, 999, BEATS, 999_999, TOTAL_MS);
        assert_eq!(reading, "-0 · -0:00");
    }

    #[test]
    fn one_press_turns_it_round_and_another_turns_it_back() {
        assert_eq!(Counting::Elapsed.flipped(), Counting::Remaining);
        assert_eq!(Counting::Remaining.flipped(), Counting::Elapsed);
        assert_eq!(Counting::default(), Counting::Elapsed, "where you are, until asked");
    }

    #[test]
    fn the_clock_stops_at_seconds() {
        // Hundredths belong on a cue position, which is a place worth knowing
        // exactly. A transport is a number that moves, and two digits
        // flickering under the eye are two digits nobody can read.
        assert_eq!(clock(0), "0:00");
        assert_eq!(clock(9_999), "0:09");
        assert_eq!(clock(61_500), "1:01");
        assert_eq!(clock(3_600_000), "60:00");
    }
}

#[cfg(test)]
mod whisper_settings {
    use super::*;

    #[test]
    fn the_python_recogniser_needs_no_model_file_and_the_cpp_one_does() {
        // OpenAI's downloads and picks its own weights from a name; whisper.cpp
        // has to be handed a file and will not start without one. Saying so
        // before a stem is rendered is the difference between a clear message
        // and minutes of work thrown away.
        let mut whisper = Whisper { program: "whisper".into(), ..Default::default() };
        assert!(whisper.ready().is_ok(), "{:?}", whisper.ready());

        whisper.program = "whisper-cli".into();
        whisper.model = "/models/ggml-base.en.bin".into();
        assert!(whisper.ready().is_ok(), "{:?}", whisper.ready());
    }

    #[test]
    fn a_setting_is_taken_as_written_apart_from_the_spaces() {
        // A stored setting is the answer whatever the environment says, so
        // this one can be asked of the real thing.
        let whisper = Whisper { program: "  /opt/whisper-cli  ".into(), ..Default::default() };
        assert_eq!(whisper.program(), "/opt/whisper-cli");
    }

    #[test]
    fn the_settings_come_first_then_the_environment_then_the_default() {
        // Asked of the rule rather than of the machine: the environment this
        // runs in is not the test's to arrange, and a session-start hook that
        // exports one of these must not be able to turn the suite red.
        let from_env = || Some("/from/the/environment".to_string());

        assert_eq!(Whisper::chosen(" /typed/in ", from_env()), Some("/typed/in".into()));
        assert_eq!(Whisper::chosen("", from_env()), Some("/from/the/environment".into()));
        assert_eq!(Whisper::chosen("   ", None), None);
        // An empty variable is an unset one. Passed through as `-l ""`,
        // whisper transcribes nothing at all.
        assert_eq!(Whisper::chosen("", Some("  ".into())), None);
    }

    #[test]
    fn the_lyrics_servers_come_from_the_settings_then_the_environment_then_lrclib() {
        let from_env = || Some("nas.local:3300 https://lrclib.net".to_string());
        assert_eq!(
            Lyrics::servers_from("http://mirror.example, ", from_env()),
            ["http://mirror.example"],
            "a list without lrclib.net in it does not ask it"
        );
        assert_eq!(
            Lyrics::servers_from("", from_env()),
            ["http://nas.local:3300", "https://lrclib.net"]
        );
        assert_eq!(Lyrics::servers_from("  ", None), ["https://lrclib.net"]);
        assert_eq!(Lyrics::servers_from(" , ", None), ["https://lrclib.net"], "nothing usable");
    }

    #[test]
    fn the_settings_reach_the_engine() {
        let whisper = Whisper {
            program: "whisper-cli".into(),
            model: "ggml-base.en.bin".into(),
            language: "en".into(),
        };
        let engine = whisper.to_cli(PathBuf::from("/tmp/words"));
        assert_eq!(engine.program, std::ffi::OsString::from("whisper-cli"));
        assert_eq!(engine.model, Some(PathBuf::from("ggml-base.en.bin")));
        assert_eq!(engine.language.as_deref(), Some("en"));
        assert_eq!(engine.work_dir, PathBuf::from("/tmp/words"));
    }

    #[test]
    fn with_nothing_set_anywhere_it_is_the_one_booth_came_with_and_then_the_one_on_the_path() {
        let bundled = || Some(PathBuf::from("/Applications/Booth.app/Contents/MacOS/whisper-cli"));
        assert_eq!(
            Whisper::program_from("", None, bundled()),
            "/Applications/Booth.app/Contents/MacOS/whisper-cli"
        );
        assert_eq!(Whisper::program_from("", None, None), "whisper-cli");
        // And a setting or the environment still beats both, which is the half
        // of this that would go unnoticed if the defaults were all asserted.
        assert_eq!(Whisper::program_from(" whisper ", None, bundled()), "whisper");
        assert_eq!(Whisper::program_from("", Some("/opt/w".into()), bundled()), "/opt/w");
    }

    #[test]
    fn a_downloaded_model_is_used_for_whisper_cpp_when_nothing_names_one() {
        let downloaded = || Some(PathBuf::from("/cache/ggml-large-v3-turbo.bin"));
        assert_eq!(
            Whisper::model_from("", None, true, downloaded),
            Some(PathBuf::from("/cache/ggml-large-v3-turbo.bin"))
        );
        assert_eq!(
            Whisper::model_from("/mine.bin", None, true, downloaded),
            Some(PathBuf::from("/mine.bin")),
            "a setting beats a download"
        );
        assert_eq!(
            Whisper::model_from("", None, false, downloaded),
            None,
            "OpenAI's whisper picks its own and cannot read a ggml file"
        );
    }
}

#[cfg(test)]
mod genre_settings {
    use super::*;

    #[test]
    fn the_genre_is_off_until_it_is_switched_on() {
        // The default, and what a settings file from before there was a switch
        // reads as: naming the model was never the same as asking for it, and
        // a file written by the hook into the cache even less so.
        assert!(!Genre::default().enabled);
        let old: Genre = serde_json::from_str(r#"{"model":"/models/discogs.onnx"}"#).unwrap();
        assert!(!old.enabled);
        assert_eq!(old.model, "/models/discogs.onnx");
    }

    #[test]
    fn the_switch_survives_a_round_trip() {
        let on = Genre { enabled: true, model: String::new() };
        let text = serde_json::to_string(&on).unwrap();
        assert_eq!(serde_json::from_str::<Genre>(&text).unwrap(), on);
    }

    #[test]
    fn where_the_model_is_does_not_depend_on_the_switch() {
        // Settings shows where a model would be read from before it is wanted,
        // so the lookup cannot be the thing that honours the switch. A named
        // file is reported whether or not it exists, for the reason
        // `style::locate` gives: a setting pointing at nothing should fail
        // loudly when it is loaded, not be skipped in silence.
        let named = "/nowhere/discogs-effnet-bsdynamic-1.onnx";
        let off = Genre { enabled: false, model: named.into() };
        let on = Genre { enabled: true, model: named.into() };
        assert_eq!(off.model(), Some(PathBuf::from(named)));
        assert_eq!(on.model(), Some(PathBuf::from(named)));
        assert_eq!(Genre { enabled: true, model: "  ".into() }.model(), {
            // Whatever the environment and the cache say, which is not this
            // test's to assert — only that the switch did not change it.
            Genre { enabled: false, model: String::new() }.model()
        });
    }
}
