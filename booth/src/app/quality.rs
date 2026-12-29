//! How good the collection's files are, on the screen: the line over the list
//! of low-quality ones, and the better files offered in the duplicates sheet.
//!
//! What counts as low, what is worth swapping for what, and what a swap does
//! are in [`booth_cli::quality`] and [`crate::swap`].

use std::collections::HashSet;
use std::path::PathBuf;

use eframe::egui::{self, RichText, Ui};

use super::{duplicates, path_label, plural, App};
use crate::job::{self, Job};
use crate::library::{Role, Track};
use crate::swap::{self, Done, Offer, Why};
use crate::{sync, theme};

/// The swaps on offer and the ones made.
#[derive(Default)]
pub(super) struct Swaps {
    /// `None` until they have been looked for.
    offers: Option<Vec<Offer>>,
    /// The files whose offers have been unticked.
    skipped: HashSet<PathBuf>,
    /// Every swap made, oldest first. Read the first time it is wanted.
    done: Option<Vec<Done>>,
    /// The ones that can be taken back, and the ones whose old file can go to
    /// the trash, both by place in `done`. Kept because finding out asks the
    /// disk, and the sheet is drawn sixty times a second.
    undoable: Vec<usize>,
    left_behind: Vec<usize>,
    /// Whether the old files are about to go to the trash, and what that costs
    /// is being said.
    trash_asked: bool,
}

/// What was pressed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Act {
    Listen,
    Swap,
    Undo(usize),
    UndoAll,
    /// Say what trashing the old files costs, and ask.
    AskTrash,
    KeepOld,
    Trash,
}

/// How many rows are drawn of either list. The buttons act on all of them.
const SHOWN: usize = 200;

impl App {
    /// The tracks whose sound nobody has judged, and their files. Not one that
    /// is missing or was only ever streamed, which cannot be, or bought with a
    /// lock on it.
    pub(super) fn unheard(&self) -> impl Iterator<Item = &Track> {
        self.own_tracks().filter(|track| {
            track.role == Role::Track
                && track.quality().is_none()
                && !track.protected
                && !self.gone_tracks.contains(&track.id)
                && !track.path.to_str().is_some_and(crate::missing::is_stream)
        })
    }

    pub(super) fn working_on(&self, name: &str) -> bool {
        self.working.iter().any(|work| work.runner.name == name)
            || self.queued.iter().any(|job| job.name() == name)
    }

    /// Listen to every file that has not been.
    pub(super) fn listen_for_quality(&mut self) {
        let waiting: Vec<_> = self.unheard().map(|t| (t.id, t.path.clone())).collect();
        if !waiting.is_empty() && !self.working_on(job::LISTENING) {
            self.start(Job::Listen(waiting));
        }
    }

    /// What listening to one file found.
    pub(super) fn take_heard(&mut self, id: u32, path: &std::path::Path, heard: swap::Heard) {
        let Some(track) = self.library.get_mut(id).filter(|track| track.path == path) else {
            return;
        };
        // The hash of the file as it is now, which is what the collection's
        // own is meant to be.
        if track.audio_hash != heard.audio_hash {
            track.audio_hash.clone_from(&heard.audio_hash);
            track.file_hash.clear();
        }
        track.bitrate_kbps = heard.quality.kbps;
        track.heard = Some(Box::new(heard));
    }

    /// Look for better files among what has been listened to.
    pub(super) fn look_for_swaps(&mut self) {
        self.refresh_swaps();
        if self.working_on(job::FINDING_SWAPS) {
            return;
        }
        let copies = swap::copies(&self.library, &self.config.library_path);
        match copies.len() {
            0 | 1 => self.swaps.offers = Some(Vec::new()),
            _ => self.start(Job::FindSwaps(copies)),
        }
    }

    pub(super) fn take_offers(&mut self, offers: Vec<Offer>) {
        crate::info!("{} could be swapped for a better one", swap::files(offers.len()));
        self.swaps.offers = Some(offers);
    }

    /// How many better files are on offer, for the sidebar.
    pub(super) fn offered(&self) -> usize {
        self.swaps.offers.as_ref().map_or(0, Vec::len)
    }

    /// Whether there are swaps to take back.
    pub(super) fn any_swaps(&mut self) -> bool {
        !self.read_swaps().is_empty()
    }

    /// Whether this file is one a swap left behind, so not a stray.
    pub(super) fn left_by_a_swap(&mut self, path: &std::path::Path) -> bool {
        self.read_swaps().iter().any(|done| {
            // A linked copy's two names are one file the collection has, by
            // whichever of them its track goes.
            done.from.path == path || (done.why == Why::Linked && done.to.path == path)
        })
    }

    fn read_swaps(&mut self) -> &mut Vec<Done> {
        if self.swaps.done.is_none() {
            let done = swap::read(&swap::file(self.saver.path())).unwrap_or_else(|e| {
                self.note(format!("Could not read the swaps made: {e:#}"), theme::alert());
                Vec::new()
            });
            self.swaps.done = Some(done);
        }
        self.swaps.done.as_mut().expect("just read")
    }

    fn write_swaps(&mut self) -> bool {
        let at = swap::file(self.saver.path());
        let written = swap::write(&at, self.read_swaps());
        if let Err(e) = &written {
            self.note(format!("Could not save the swaps made: {e:#}"), theme::alert());
        }
        written.is_ok()
    }

    /// Write these down, or say that it could not be done and leave them out.
    pub(super) fn keep_swaps(&mut self, made: &[Done]) -> bool {
        let had = self.read_swaps().clone();
        self.read_swaps().extend(made.iter().cloned());
        let kept = self.write_swaps();
        if !kept {
            *self.read_swaps() = had;
        }
        kept
    }

    /// Which swaps can be taken back and which have left a file behind.
    fn refresh_swaps(&mut self) {
        self.read_swaps();
        let done = self.swaps.done.as_deref().unwrap_or_default();
        self.swaps.undoable = (0..done.len())
            .filter(|n| {
                let done = &done[*n];
                match done.why {
                    Why::Missing => done.stands(&self.library),
                    Why::Linked => swap::can_undo(&self.library, done).is_ok(),
                    _ => done.stands(&self.library) && done.from.path.exists(),
                }
            })
            .collect();
        let left = swap::left_behind(&self.library, done);
        self.swaps.left_behind = (0..done.len())
            .filter(|n| left.iter().any(|one| std::ptr::eq(*one, &done[*n])))
            .collect();
    }

    /// Do what was pressed in the sheet.
    pub(super) fn act_on_swaps(&mut self, act: Act) {
        // Anything else pressed changes what was being asked about.
        self.swaps.trash_asked = act == Act::AskTrash;
        match act {
            Act::AskTrash | Act::KeepOld => return,
            Act::Listen => return self.listen_for_quality(),
            Act::Swap => self.make_swaps(),
            Act::Undo(n) => {
                let one = self.read_swaps().get(n).cloned();
                return self.put_back(one.into_iter().collect());
            }
            // The last first: a file swapped twice goes back the way it came.
            Act::UndoAll => {
                let all = self.swaps.undoable.clone();
                let done = self.read_swaps();
                let all = all.iter().rev().filter_map(|n| done.get(*n).cloned()).collect();
                return self.put_back(all);
            }
            Act::Trash => self.trash_left_behind(),
        }
        self.after_swaps();
    }

    /// What everything else has to know once swaps are made or unmade.
    pub(super) fn after_swaps(&mut self) {
        self.replan();
        self.rebuild();
        self.save();
        self.look_for_swaps();
    }

    fn make_swaps(&mut self) {
        let offers: Vec<Offer> = self
            .swaps
            .offers
            .take()
            .unwrap_or_default()
            .into_iter()
            .filter(|offer| !self.swaps.skipped.contains(&offer.from.1))
            .collect();
        let before = self.library.clone();
        let mut made = Vec::new();
        for offer in &offers {
            // The track the file was under may be the one an earlier swap of
            // this same press let go: the file is what was agreed to.
            let mut offer = offer.clone();
            if let Some(track) = self.library.tracks.iter().find(|t| t.path == offer.to.1) {
                offer.to.0 = track.id;
            }
            match swap::swap(&mut self.library, &self.config.library_path, &offer) {
                Ok(done) => made.push(done),
                Err(e) => self.note(format!("Not swapped: {e:#}"), theme::amber()),
            }
        }
        if made.is_empty() {
            return;
        }
        // What it takes to undo them is written before the collection is. If
        // it cannot be, they are not made.
        if !self.keep_swaps(&made) {
            self.library = before;
            return;
        }
        for done in &made {
            crate::info!(
                "#{} plays from {} instead of {} ({:?}, {:+.1} ms)",
                done.kept,
                done.to.path.display(),
                done.from.path.display(),
                done.why,
                done.later_ms
            );
            self.redraw_after_swap(done, &done.from.path, &done.to.path);
        }
        self.note(
            format!("Swapped {}. The old files are still there.", swap::files(made.len())),
            theme::go(),
        );
        // The better file may be in somebody's download folder, which is the
        // same as having imported it from there.
        let kept: Vec<u32> = made.iter().map(|done| done.kept).collect();
        self.ensure_local(&kept);
    }

    /// Write down the missing tracks just joined to others, so that they can be
    /// taken apart again. `false` where that could not be saved, and then they
    /// are not to be joined.
    pub(super) fn keep_joined(&mut self, made: &[Done]) -> bool {
        if !self.keep_swaps(made) {
            return false;
        }
        for done in made {
            crate::info!(
                "#{} was missing from {} and is joined to the track at {}, as #{}",
                done.from.id,
                done.from.path.display(),
                done.to.path.display(),
                done.kept
            );
            self.redraw_after_swap(done, &done.from.path, &done.to.path);
        }
        self.refresh_swaps();
        true
    }

    /// Take apart again the missing tracks joined by the last press.
    pub(super) fn unjoin(&mut self, joined: &[Done]) {
        self.refresh_swaps();
        let all = self.swaps.done.as_deref().unwrap_or_default();
        // The last first, as with every swap.
        let which: Vec<Done> = all.iter().rev().filter(|d| joined.contains(d)).cloned().collect();
        self.undo_swaps(&which);
        self.refresh_swaps();
        self.replan();
        self.rebuild();
        self.save();
    }

    /// Keep a track's picture where the sound is the same, and have it drawn
    /// again where it is not.
    fn redraw_after_swap(&mut self, done: &Done, was: &std::path::Path, is: &std::path::Path) {
        use crate::library::{cache_waveform, cached_waveform, forget_waveform};
        let id = done.kept;
        // Joined to it, so the file it plays never changed.
        if done.why == Why::Missing && id == done.to.id {
            self.marked.remove(&done.from.id);
            if self.selected == Some(done.from.id) {
                self.selected = Some(id);
                self.waveform = None;
                self.envelopes = None;
            }
            return;
        }
        let same = done.why == Why::Smaller
            || (!done.to.audio_hash.is_empty() && done.from.audio_hash == done.to.audio_hash);
        match cached_waveform(id, &[was.to_path_buf()]).filter(|_| same) {
            Some(bands) => {
                let _ = cache_waveform(id, &[is.to_path_buf()], &bands);
            }
            None => forget_waveform(id),
        }
        self.remeasured.remove(&id);
        let gone = if id == done.from.id { done.to.id } else { done.from.id };
        self.marked.remove(&gone);
        if self.selected == Some(id) || self.selected == Some(gone) {
            self.selected = Some(id);
            self.waveform = None;
            self.envelopes = None;
        }
    }

    pub(super) fn undo_swaps(&mut self, which: &[Done]) {
        let mut undone: Vec<&Done> = Vec::new();
        for one in which {
            match swap::undo(&mut self.library, one) {
                Ok(()) => {
                    match one.why {
                        Why::Linked => self.redraw_linked(one),
                        _ => self.redraw_after_swap(one, &one.to.path, &one.from.path),
                    }
                    // Asked for back, so not to be swapped again by the next
                    // press of the button.
                    self.swaps.skipped.insert(one.from.path.clone());
                    undone.push(one);
                }
                Err(e) => self.was_not_put_back(&one.from, &format!("{e:#}")),
            }
        }
        if undone.is_empty() {
            return;
        }
        self.read_swaps().retain(|done| !undone.contains(&done));
        self.write_swaps();
        self.note(format!("Put back {}.", swap::files(undone.len())), theme::text());
    }

    /// The old files, to the trash. Asked of the disk and the collection again
    /// first: this is the one step of a swap that touches somebody's music.
    fn trash_left_behind(&mut self) {
        self.refresh_swaps();
        let (mut gone, mut freed) = (0, 0);
        for n in self.swaps.left_behind.clone() {
            let from = self.read_swaps()[n].from.path.clone();
            let bytes = std::fs::metadata(&from).map_or(0, |meta| meta.len());
            match trash::delete(&from) {
                Ok(()) => {
                    crate::info!("trashed {}", from.display());
                    self.read_swaps()[n].trashed = true;
                    gone += 1;
                    freed += bytes;
                }
                Err(e) => {
                    crate::warn!("could not trash {}: {e}", from.display());
                    self.note(
                        format!("{} would not go to the trash", from.display()),
                        theme::alert(),
                    );
                }
            }
        }
        if gone > 0 {
            self.write_swaps();
            self.note(
                format!("{} to the trash, {} freed", swap::files(gone), sync::bytes(freed)),
                theme::text(),
            );
        }
    }

    /// Over the list of low-quality files: that some have only been judged by
    /// their bitrate, and the button to listen to them.
    pub(super) fn quality_line(&mut self, ui: &mut Ui) {
        if self.view != super::View::LowQuality || self.reviewing {
            return;
        }
        let unheard = self.unheard().count();
        if unheard == 0 {
            return;
        }
        let mut listen = false;
        ui.horizontal_wrapped(|ui| {
            listen = self.listen_offer(ui, unheard);
        });
        ui.add_space(2.0);
        if listen {
            self.listen_for_quality();
        }
    }

    fn listen_offer(&self, ui: &mut Ui, unheard: usize) -> bool {
        if self.working_on(job::LISTENING) {
            ui.label(
                RichText::new("Listening to how good each file is\u{2026}").color(theme::dim()),
            );
            return false;
        }
        ui.label(
            RichText::new(format!(
                "{} {} not been listened to yet, so only a low bitrate shows.",
                plural(unheard, "track"),
                if unheard == 1 { "has" } else { "have" },
            ))
            .color(theme::text()),
        );
        ui.button("Check their sound")
            .on_hover_text(
                "Finds files that sound worse than they say, such as a FLAC made from an MP3. \
                 Takes a second or so a track in the background. Stop it any time: it goes on \
                 from there.",
            )
            .clicked()
    }

    /// The top of the duplicates sheet: better files on offer, and the swaps
    /// made. Returns what was pressed; `over` and `pressed` are the copy under
    /// the pointer and the one whose play button was.
    pub(super) fn swaps_section(
        &self,
        ui: &mut Ui,
        toggled: &mut Vec<PathBuf>,
        over: &mut Option<u32>,
        pressed: &mut Option<u32>,
    ) -> Option<Act> {
        let mut act = None;
        let unheard = self.unheard().count();
        let offers = self.swaps.offers.as_deref().unwrap_or_default();
        if unheard > 0 {
            ui.horizontal_wrapped(|ui| {
                if self.working_on(job::LISTENING) {
                    self.listen_offer(ui, unheard);
                    return;
                }
                ui.label(
                    RichText::new(format!(
                        "{} {} to be listened to before better files can be found for {}.",
                        plural(unheard, "track"),
                        if unheard == 1 { "has" } else { "have" },
                        if unheard == 1 { "it" } else { "them" },
                    ))
                    .size(theme::SMALL)
                    .color(theme::amber()),
                );
                if ui
                    .button("Check their sound")
                    .on_hover_text(
                        "Takes a second or so a track in the background. Stop it any time: it \
                         goes on from there.",
                    )
                    .clicked()
                {
                    act = Some(Act::Listen);
                }
            });
            ui.add_space(6.0);
        }
        // Half the sheet at most, so that the copies under it are not pushed
        // out of sight.
        let room = (ui.available_height() * 0.45).max(120.0);
        if !offers.is_empty() {
            let taken = offers.iter().filter(|o| !self.swaps.skipped.contains(&o.from.1));
            let taken: Vec<&Offer> = taken.collect();
            ui.label(
                RichText::new(format!("Better files for {}", plural(offers.len(), "track")))
                    .color(theme::text())
                    .size(theme::BODY),
            );
            ui.label(
                RichText::new(
                    "The same recording in another file that is smaller with nothing lost, or \
                     sounds better. The track keeps its names, cues and playlists, and no file \
                     is moved or deleted.",
                )
                .color(theme::dim())
                .size(theme::SMALL),
            );
            ui.add_space(4.0);
            egui::ScrollArea::vertical()
                .id_salt("swaps-offered")
                .max_height(room - 40.0)
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    for offer in offers.iter().take(SHOWN) {
                        self.offer_row(ui, offer, toggled, over, pressed);
                    }
                    if offers.len() > SHOWN {
                        ui.label(
                            RichText::new(format!("and {} more", offers.len() - SHOWN))
                                .size(theme::SMALL)
                                .color(theme::dim()),
                        );
                    }
                });
            ui.add_space(4.0);
            if ui
                .add_enabled(
                    !taken.is_empty(),
                    egui::Button::new(
                        RichText::new(format!("Swap {}", swap::files(taken.len())))
                            .color(theme::booth())
                            .strong(),
                    )
                    .fill(theme::go()),
                )
                .on_hover_text("Plays each ticked track from the better file. Can be undone.")
                .clicked()
            {
                act = Some(Act::Swap);
            }
            ui.add_space(8.0);
        }
        if let Some(pressed) = self.swapped(ui) {
            act = Some(pressed);
        }
        act
    }

    fn offer_row(
        &self,
        ui: &mut Ui,
        offer: &Offer,
        toggled: &mut Vec<PathBuf>,
        over: &mut Option<u32>,
        pressed: &mut Option<u32>,
    ) {
        let (Some(from), Some(to)) = (self.library.get(offer.from.0), self.library.get(offer.to.0))
        else {
            return;
        };
        ui.push_id(("swap", from.id), |ui| {
            ui.horizontal_top(|ui| {
                let mut on = !self.swaps.skipped.contains(&offer.from.1);
                if ui.checkbox(&mut on, "").on_hover_text("Swap this one").changed() {
                    toggled.push(offer.from.1.clone());
                }
                ui.vertical(|ui| {
                    ui.horizontal_wrapped(|ui| {
                        let known = if to.artist.is_empty() { from } else { to };
                        let known = if from.artist.is_empty() { known } else { from };
                        let name = match known.artist.trim() {
                            "" => known.display_title(),
                            artist => format!("{artist} \u{2014} {}", known.display_title()),
                        };
                        ui.label(RichText::new(name).color(theme::text()));
                        ui.label(
                            RichText::new(swap::describe(offer, from, to))
                                .size(theme::SMALL)
                                .color(theme::go()),
                        );
                    });
                    for (what, track, color) in
                        [("now", from, theme::dim()), ("instead", to, theme::go())]
                    {
                        ui.horizontal_top(|ui| {
                            let play = self.copy_play_button(ui, track.id);
                            if play.clicked() {
                                *pressed = Some(track.id);
                            }
                            if play.contains_pointer() {
                                *over = Some(track.id);
                            }
                            ui.vertical(|ui| {
                                path_label(ui, &track.path, color);
                                let length =
                                    (track.duration_secs > 0.0).then(|| track.duration_text());
                                let mut line = format!(
                                    "{what}  {}",
                                    duplicates::file_line(track, length.as_deref())
                                );
                                if let Some(note) = track.quality_note() {
                                    line = format!("{line} \u{b7} {note}");
                                }
                                ui.label(
                                    RichText::new(line)
                                        .font(theme::mono(10.0))
                                        .color(theme::text()),
                                );
                            });
                        });
                    }
                    if offer.laid.is_some_and(|l| l.later_ms.abs() >= 1.0) && !from.stems.is_empty()
                    {
                        ui.label(
                            RichText::new(
                                "Its stems were cut from the old file and will need making again.",
                            )
                            .size(theme::SMALL)
                            .color(theme::amber()),
                        );
                    }
                });
            });
            ui.add_space(4.0);
        });
    }

    /// The swaps made: each with its undo, and the old files together.
    fn swapped(&self, ui: &mut Ui) -> Option<Act> {
        let done = self.swaps.done.as_deref().unwrap_or_default();
        if self.swaps.undoable.is_empty() {
            return None;
        }
        let mut act = None;
        let linked = self
            .swaps
            .undoable
            .iter()
            .filter(|n| done.get(**n).is_some_and(|one| one.why == Why::Linked))
            .count();
        let swapped = self.swaps.undoable.len() - linked;
        let mut said = Vec::new();
        if swapped > 0 {
            said.push(format!("Swapped {}", swap::files(swapped)));
        }
        if linked > 0 {
            said.push(format!("Replaced {} with links", plural(linked, "copy")));
        }
        egui::CollapsingHeader::new(said.join(" \u{00B7} ")).id_salt("swapped").show(ui, |ui| {
            egui::ScrollArea::vertical()
                .id_salt("swaps-made")
                .max_height(140.0)
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    for n in self.swaps.undoable.iter().rev().take(SHOWN) {
                        let Some(one) = done.get(*n) else { continue };
                        ui.horizontal_wrapped(|ui| {
                            if ui
                                .small_button("Undo")
                                .on_hover_text(match one.why {
                                    Why::Missing => {
                                        "Makes them two tracks again, one of them missing."
                                    }
                                    Why::Linked => {
                                        "Makes this a file of its own again, with the tags \
                                             it had, and a track of its own."
                                    }
                                    _ => "Plays it from the old file again.",
                                })
                                .clicked()
                            {
                                act = Some(Act::Undo(*n));
                            }
                            let title = self.library.get(one.kept).map(Track::display_title);
                            ui.label(title.unwrap_or_default());
                            ui.label(
                                RichText::new(match one.why {
                                    Why::Missing => format!(
                                        "joined with the one missing from {}",
                                        one.from.path.display()
                                    ),
                                    Why::Linked => {
                                        format!("link at {}", one.from.path.display())
                                    }
                                    _ => format!(
                                        "{} instead of {}",
                                        one.to.quality_text(),
                                        one.from.quality_text()
                                    ),
                                })
                                .size(theme::SMALL)
                                .color(theme::dim()),
                            );
                        });
                    }
                });
        });
        let left = &self.swaps.left_behind;
        let bytes: u64 = left.iter().filter_map(|n| done.get(*n)).map(|d| d.from.bytes).sum();
        let old = format!("{} ({})", plural(left.len(), "old file"), sync::bytes(bytes));
        ui.horizontal_wrapped(|ui| {
            if ui
                .small_button(if linked > 0 { "Undo all" } else { "Undo all swaps" })
                .on_hover_text(match linked {
                    0 => "Plays every one of them from its old file again.",
                    _ => {
                        "Plays every swapped track from its old file again, and makes every \
                         link a file of its own again, which takes up the room it freed."
                    }
                })
                .clicked()
            {
                act = Some(Act::UndoAll);
            }
            if !left.is_empty()
                && !self.swaps.trash_asked
                && ui
                    .small_button(format!("Move {old} to the trash\u{2026}"))
                    .on_hover_text("Says what that means for undoing a swap, and asks.")
                    .clicked()
            {
                act = Some(Act::AskTrash);
            }
        });
        if !left.is_empty() && self.swaps.trash_asked {
            let one = left.len() == 1;
            ui.label(
                RichText::new(format!(
                    "Move {old} to the trash? No track in Booth plays {it} now, but another \
                     program, such as rekordbox, may. {swaps} can be undone after this only by \
                     putting {it} back from the trash first, and not at all once the trash is \
                     emptied.",
                    it = if one { "it" } else { "them" },
                    swaps = if one { "Its swap" } else { "Their swaps" },
                ))
                .color(theme::text()),
            );
            ui.horizontal_wrapped(|ui| {
                if ui.button("Keep").on_hover_text("Leaves the old files where they are.").clicked()
                {
                    act = Some(Act::KeepOld);
                }
                let trash = RichText::new("Move to the trash").color(theme::alert());
                if ui.button(trash).on_hover_text("Moves the old files to the trash now.").clicked()
                {
                    act = Some(Act::Trash);
                }
            });
        }
        ui.add_space(8.0);
        act
    }

    /// Tick or untick an offer.
    pub(super) fn toggle_offer(&mut self, from: PathBuf) {
        if !self.swaps.skipped.remove(&from) {
            self.swaps.skipped.insert(from);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::View;
    use crate::config::Config;
    use crate::library::Library;
    use booth_cli::audio::encode::{write_file, Codec, EncodeOptions};
    use egui_kittest::kittest::Queryable;
    use egui_kittest::Harness;

    struct Window {
        app: Option<App>,
        dir: PathBuf,
    }

    impl Drop for Window {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }

    /// A tagged WAV and a bare FLAC of the same three seconds, both listened
    /// to, and nothing looked for yet.
    fn window(name: &str) -> (Window, u32, u32) {
        let dir = std::env::temp_dir().join(format!("booth-better-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        // Told apart by name, so that tests running together do not share a
        // summary half-written.
        let pitch = 0.02 + name.len() as f32 * 0.001;
        let plane: Vec<f32> = (0..44_100 * 3).map(|i| (i as f32 * pitch).sin() * 0.4).collect();
        let audio = booth_cli::audio::Audio::new(44_100, vec![plane.clone(), plane]).unwrap();
        let config = Config { library_path: dir.clone(), ..Config::default() };
        let (library, settings) = (dir.join("library.json"), dir.join("config.json"));
        let mut app = App::assemble(Library::new(), library, config, settings, String::new());
        let mut ids = [0, 0];
        for (id, file) in ids.iter_mut().zip(["a.wav", "a.flac"]) {
            let at = dir.join(file);
            let codec = Codec::from_path(&at).unwrap();
            write_file(&at, &audio, codec, &EncodeOptions::default()).unwrap();
            *id = app.library.add(&at);
            *app.library.get_mut(*id).unwrap() = job::read_record(*id, &at, true);
            let heard =
                swap::hear(&at, &booth_cli::audio::decode::decode_file(&at).unwrap()).unwrap();
            app.take_heard(*id, &at, heard);
        }
        let wav = app.library.get_mut(ids[0]).unwrap();
        (wav.artist, wav.title) = ("Batu".into(), "Reez".into());
        (Window { app: Some(app), dir }, ids[0], ids[1])
    }

    /// Wait for whatever was started to come back.
    fn settle(app: &mut App) {
        for _ in 0..1_000 {
            app.collect();
            app.pump();
            if app.working.is_empty() && app.queued.is_empty() {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        panic!("still working");
    }

    #[test]
    fn the_smaller_file_is_offered_swapped_on_a_press_and_put_back_on_another() {
        let (mut window, wav, flac) = window("press");
        let mut app = window.app.take().unwrap();
        app.look_for_swaps();
        settle(&mut app);
        assert_eq!(app.offered(), 1);
        app.duplicates = Some(super::super::Dupes::default());
        let mut harness = Harness::builder().with_size(egui::vec2(1000.0, 800.0)).build_ui_state(
            |ui, app: &mut App| {
                let ctx = ui.ctx().clone();
                app.duplicates_sheet(&ctx);
            },
            app,
        );
        harness.run();
        assert!(harness.query_by_label_contains("the same sound to the last bit").is_some());
        harness.get_by_label("Swap 1 file").click();
        harness.run();
        let app = harness.state_mut();
        settle(app);
        assert!(app.library.get(flac).is_none(), "the bare track is still there");
        let track = app.library.get(wav).unwrap();
        assert_eq!(
            (track.path.as_path(), track.title.as_str()),
            (&*window.dir.join("a.flac"), "Reez")
        );
        assert!(window.dir.join("a.wav").exists(), "the old file went without being asked about");
        assert!(app.left_by_a_swap(&window.dir.join("a.wav")));

        harness.run();
        harness.get_by_label_contains("Move 1 old file").click();
        harness.run();
        harness.run();
        // Said on the sheet, not in a hover, and nothing gone yet.
        assert!(harness.query_by_label_contains("not at all once the trash is emptied").is_some());
        assert!(window.dir.join("a.wav").exists());
        harness.get_by_label("Keep").click();
        harness.run();
        harness.run();
        assert!(harness.query_by_label("Move to the trash").is_none());
        assert!(window.dir.join("a.wav").exists());
        harness.get_by_label("Undo all swaps").click();
        harness.run();
        let app = harness.state_mut();
        settle(app);
        assert_eq!(app.library.get(wav).unwrap().path, window.dir.join("a.wav"));
        assert_eq!(app.library.get(flac).unwrap().path, window.dir.join("a.flac"));
        assert!(!app.any_swaps());
        // Offered again, but not ticked: it was just refused.
        harness.run();
        assert_eq!(harness.state().offered(), 1);
        assert!(harness.query_by_label("Swap 0 files").is_some());
    }

    #[test]
    fn swaps_that_cannot_be_written_down_are_not_made() {
        let (mut window, wav, flac) = window("unwritable");
        let mut app = window.app.take().unwrap();
        app.look_for_swaps();
        settle(&mut app);
        // A folder where the file goes.
        std::fs::create_dir(window.dir.join("swaps.json")).unwrap();
        app.swaps.done = Some(Vec::new());
        app.make_swaps();
        assert!(app.library.get(wav).is_some() && app.library.get(flac).is_some());
        assert!(!app.any_swaps());
    }

    #[test]
    fn low_quality_files_are_counted_listed_and_offered_a_listen() {
        let (mut window, _, flac) = window("low");
        let mut app = window.app.take().unwrap();
        let poor = app.library.add(&window.dir.join("poor.mp3"));
        let track = app.library.get_mut(poor).unwrap();
        (track.format, track.bitrate_kbps) = ("mp3".into(), 128);
        // A stream, which has no file to judge or to listen to.
        let stream = app.library.add(std::path::Path::new("tidal:tracks:7"));
        let track = app.library.get_mut(stream).unwrap();
        (track.format, track.bitrate_kbps) = ("aac".into(), 96);
        // One that says it is fine and does not sound it.
        let heard = app.library.get_mut(flac).unwrap().heard.as_mut().unwrap();
        heard.quality.cutoff_hz = Some(16_750);
        app.view = View::LowQuality;
        app.rebuild();
        let mut listed: Vec<u32> = app.rows.iter().map(|row| row.id).collect();
        listed.sort_unstable();
        assert_eq!(listed, [flac, poor]);
        let mut harness = Harness::new_ui_state(
            |ui, app: &mut App| {
                app.quality_line(ui);
                app.sidebar(ui);
            },
            app,
        );
        harness.run();
        assert!(harness.query_by_label("Low quality").is_some());
        assert!(harness.query_by_label_contains("1 track has not been listened to").is_some());
        assert!(harness.query_by_label("Check their sound").is_some());
    }
}
