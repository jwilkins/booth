//! The list itself: one line per track, stem companions folded away under theirs.
//!
//! Drawn by hand rather than with a table widget because every column here has
//! a fixed job — the numbers are tabular and monospaced so a crate can be
//! scanned down rather than read across, and the energy meter is five blocks
//! rather than a number because it is a rank and should not look like a
//! measurement.

use std::path::PathBuf;

use eframe::egui::{self, Color32, Rect, Sense, Ui, Vec2};

use crate::library::Track;
use crate::theme;

/// A column, which is both something to draw and something to sort by.
#[derive(Copy, Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Column {
    /// Where the track comes in the playlist being shown. A set is an order,
    /// so in a playlist this is the column the list starts sorted by; it is
    /// laid out only there, because the collection has no order of its own.
    Order,
    Artist,
    Title,
    /// How long it plays for.
    Length,
    Bpm,
    Key,
    Energy,
    /// What kind of record it is, as the genre model heard it.
    Genre,
    Stems,
    /// How good its file is: what the format and bitrate say, or what it
    /// sounds like where that is worse.
    Quality,
    /// Where the file is.
    Location,
}

impl Column {
    pub const ALL: [Column; 11] = [
        Column::Order,
        Column::Artist,
        Column::Title,
        Column::Length,
        Column::Bpm,
        Column::Key,
        Column::Energy,
        Column::Genre,
        Column::Stems,
        Column::Quality,
        Column::Location,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Column::Order => "#",
            Column::Artist => "Artist",
            Column::Title => "Title",
            Column::Length => "Length",
            Column::Bpm => "BPM",
            Column::Key => "Key",
            Column::Energy => "Energy",
            Column::Genre => "Genre",
            Column::Stems => "Stems",
            Column::Quality => "Quality",
            Column::Location => "Location",
        }
    }

    /// Which way round the first click sorts.
    ///
    /// Names read forwards; a measurement is nearly always wanted loudest,
    /// fastest or longest first, because that is the end of a crate a set is built from.
    pub fn starts_descending(self) -> bool {
        matches!(self, Column::Length | Column::Bpm | Column::Energy)
    }

    /// What the column says it is for, in the menu that adds and removes them.
    fn about(self) -> &'static str {
        match self {
            Column::Order => "Where it comes in the playlist, shown in a playlist",
            Column::Artist => "Who made it",
            Column::Title => "What it is called",
            Column::Length => "How long it plays for",
            Column::Bpm => "Tempo, from the grid",
            Column::Key => "Camelot key",
            Column::Energy => "How hard it goes, as a rank",
            Column::Genre => "What kind of record it is, as the genre model heard it",
            Column::Stems => "Whether it has stems",
            Column::Quality => "How good its file is, by bitrate and by how it sounds",
            Column::Location => "The file it plays from",
        }
    }

    /// How wide the column is before anybody drags it, and what "reset to
    /// default" puts it back to.
    ///
    /// The narrow ones are as wide as their contents: a tempo is always
    /// six characters, a Camelot key two or three, and the energy column is
    /// wide enough for the letter-spaced word above the meter rather than for
    /// the meter. The three that hold names are wide because names are, and
    /// the genre sits between: Discogs's longest style names — "Progressive
    /// Breaks", "Italo-Disco" — are eighteen characters.
    pub fn default_width(self) -> f32 {
        match self {
            // The kit's arrow shares the first column, so this is the arrow's
            // strip and room for a three-figure position after it.
            Column::Order => 48.0,
            Column::Artist => 230.0,
            Column::Title => 360.0,
            Column::Length => 64.0,
            Column::Bpm => 58.0,
            Column::Key => 42.0,
            Column::Energy => 64.0,
            Column::Genre => 120.0,
            Column::Stems => 88.0,
            // "FLAC, sounds like 128 kbps", which is the most it has to say.
            Column::Quality => 176.0,
            Column::Location => 230.0,
        }
    }

    /// Whether the column gives and takes width as the list changes size.
    ///
    /// The ones that hold names do: a name cut short still says most of what
    /// it said. A tempo cut short is a different tempo, so the ones that hold
    /// a measurement keep the width they were left at.
    fn stretches(self) -> bool {
        matches!(self, Column::Artist | Column::Title | Column::Genre | Column::Location)
    }

    /// The least width a column is still worth reading at, for deciding whether
    /// there is room for it. `width` is what it was left at.
    ///
    /// For a name this is a fixed amount, whatever the column was dragged to,
    /// so that dragging one name's boundary never makes another column come or
    /// go under the pointer. About ten letters of an artist and fifteen of a
    /// title: picked by eye, off pictures of the narrowest window.
    fn readable(self, width: f32) -> f32 {
        match self {
            Column::Artist | Column::Location => 80.0,
            Column::Title => 110.0,
            Column::Genre => 50.0,
            _ => width,
        }
    }

    /// Whether the list has it before anybody asks for it.
    fn shown_at_first(self) -> bool {
        // It says the same of most of a good collection. The list of
        // low-quality files has it whatever is chosen.
        self != Column::Quality
    }
}

/// What a list too narrow for its columns does without, first to go first.
///
/// The artist, the title and the tempo stay whatever happens. The location
/// goes early because the little of it that fits says nothing, and the whole
/// of it is in the row's hover text.
const GIVES_WAY: [Column; 7] = [
    Column::Stems,
    Column::Location,
    Column::Quality,
    Column::Genre,
    Column::Energy,
    Column::Length,
    Column::Key,
];

/// The narrowest a column can be dragged.
///
/// Not zero: a column dragged shut is one whose handle has gone with it, and
/// the way to be rid of a column is to turn it off in the header's menu, where
/// it can be turned back on.
pub const MIN_WIDTH: f32 = 36.0;

/// How wide the strip is that a column boundary can be grabbed by.
const GRIP: f32 = 10.0;

/// One column as this person has it: how wide they left it, and whether they
/// want it at all.
#[derive(Copy, Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Slot {
    pub column: Column,
    pub width: f32,
    pub shown: bool,
}

/// Which columns the list shows, in the order they are drawn, and how wide
/// each was left.
///
/// A preference about how this person reads their collection, like the sort
/// and the panel sizes — kept in the settings rather than in the collection,
/// because it says nothing about the music.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Layout {
    pub columns: Vec<Slot>,
}

impl Default for Layout {
    fn default() -> Self {
        let columns = Column::ALL
            .iter()
            .map(|&column| Slot {
                column,
                width: column.default_width(),
                shown: column.shown_at_first(),
            })
            .collect();
        Self { columns }
    }
}

impl Layout {
    /// Make a layout read from the settings usable, whatever is in it.
    ///
    /// A file written by an older version knows nothing about a column added
    /// since, and one edited by hand can say anything. A missing column is
    /// added at its default rather than silently never appearing again; one
    /// listed twice is dropped; a width that is not a positive number is put
    /// back to the column's default; and a layout with nothing shown is put
    /// back to the default outright, because a list with no columns is a blank
    /// rectangle with no way out of it.
    ///
    /// A width merely narrower than a drag would allow is left alone: a window
    /// too narrow for the columns shows them scaled below that floor, and what
    /// it wrote down is what it was showing, not a mistake to be corrected on
    /// the way back in.
    pub fn repair(&mut self) {
        let mut seen = Vec::new();
        self.columns.retain(|slot| match seen.contains(&slot.column) {
            true => false,
            false => {
                seen.push(slot.column);
                true
            }
        });
        // A file from before there was a length was written when a list too
        // narrow for its columns squeezed all of them, and a drag wrote down
        // what was squeezed. Those are not widths anybody chose for a tempo,
        // and nothing would widen them again now that numbers keep theirs.
        if !seen.contains(&Column::Length) {
            for slot in self.columns.iter_mut().filter(|slot| !slot.column.stretches()) {
                slot.width = slot.column.default_width();
            }
        }
        for (at, column) in Column::ALL.into_iter().enumerate() {
            if !seen.contains(&column) {
                // Beside the column it was added next to, rather than at the
                // end, where it would come after the file's location.
                let before = &Column::ALL[..at];
                let after = self.columns.iter().rposition(|slot| before.contains(&slot.column));
                let slot =
                    Slot { column, width: column.default_width(), shown: column.shown_at_first() };
                self.columns.insert(after.map_or(0, |after| after + 1), slot);
            }
        }
        for slot in &mut self.columns {
            if !slot.width.is_finite() || slot.width <= 0.0 {
                slot.width = slot.column.default_width();
            }
        }
        if self.showing() == 0 {
            *self = Self::default();
        }
    }

    /// How many columns are on, not counting a playlist's order, which the
    /// collection does not lay out: a list left with only that one would be
    /// blank everywhere but in a playlist.
    fn showing(&self) -> usize {
        self.columns.iter().filter(|slot| slot.shown && slot.column != Column::Order).count()
    }

    /// Turn a column on or off, refusing to turn the last one off.
    pub fn toggle(&mut self, column: Column) {
        let showing = self.showing();
        for slot in &mut self.columns {
            if slot.column == column && !(slot.shown && showing == 1) {
                slot.shown = !slot.shown;
            }
        }
    }

    /// Write a width down as it is. The floor belongs to the drag, which
    /// refuses to go under it, and to [`Layout::repair`], which is reading
    /// something that may not have come from a drag at all — putting it here
    /// as well would mean a window too narrow to give every column its floor
    /// could not write down what it was actually showing.
    fn set(&mut self, column: Column, width: f32) {
        for slot in &mut self.columns {
            if slot.column == column {
                slot.width = width;
            }
        }
    }

    /// Move the boundary after the column at `at` by `by` points from where it
    /// was in `start`, counting only the columns that are showing. Says whether
    /// anything changed.
    ///
    /// The column on the left is the one being resized. What it gains comes
    /// from the columns of names to its right, nearest first, and what it loses
    /// goes to the nearest; the numbers in between slide along at the width
    /// they had. Taking it from the very next column was the obvious rule, and
    /// it meant that a title with a tempo beside it could grow by twenty-two
    /// points and then stuck. Only where there are no names to the right do
    /// the numbers give way.
    ///
    /// It stops at the narrowest a column can be rather than refusing, so a
    /// quick drag gets as far as a slow one.
    ///
    /// `start` is what was on screen when the drag began, and `by` the whole
    /// of the drag so far, so that pulling a boundary out and back again puts
    /// every column where it was. All of the widths are written, not only the
    /// ones that moved: what is on screen may be the settings stretched to
    /// fit, and only when the two are the same numbers does the boundary land
    /// under the pointer.
    pub fn drag_edge(&mut self, start: &Widths, at: usize, by: f32) -> bool {
        let mut shown = start.shown.clone();
        if at + 1 >= shown.len() {
            return false;
        }
        let spare = |width: f32| (width - MIN_WIDTH).max(0.0);
        let (left, right) = shown.split_at_mut(at + 1);
        let left = &mut left[at].1;
        let names = right.iter().any(|(column, _)| column.stretches());
        let mut others = right.iter_mut().filter(|(column, _)| !names || column.stretches());
        if by < 0.0 {
            let given = spare(*left).min(-by);
            *left -= given;
            if let Some((_, width)) = others.next() {
                *width += given;
            }
        } else {
            let mut wanted = by;
            for (_, width) in others {
                let taken = spare(*width).min(wanted);
                *width -= taken;
                *left += taken;
                wanted -= taken;
            }
        }
        let was = self.columns.clone();
        for (column, width) in shown.into_iter().chain(start.away.iter().copied()) {
            self.set(column, width);
        }
        self.columns != was
    }

    /// Lay the shown columns out across the width the list has.
    ///
    /// The list always fills the window. The columns of names share what the
    /// numbers leave, in the proportions they were left in, so a window made
    /// smaller and then larger again comes back to what it was. When that would
    /// leave the names too short to tell apart, the columns in [`GIVES_WAY`]
    /// are left out until there is room again, and the header's menu says so.
    /// Scrolling
    /// sideways would be the other answer, and it is the wrong one here — a
    /// header that can be scrolled off is a header that stops saying what a
    /// column is.
    pub fn widths(&self, total: f32) -> Widths {
        self.lay_out(total, false, None)
    }

    /// The same, for the list of missing files, which keeps the location
    /// however narrow it is: where they were is what that list is for.
    pub fn widths_in_missing(&self, total: f32) -> Widths {
        self.lay_out(total, false, Some(Column::Location))
    }

    /// The same, for the list of low-quality files, which has the column that
    /// says why whether or not the collection does.
    pub fn widths_in_low_quality(&self, total: f32) -> Widths {
        let mut layout = self.clone();
        for slot in &mut layout.columns {
            slot.shown |= slot.column == Column::Quality;
        }
        layout.lay_out(total, false, Some(Column::Quality))
    }

    /// The same, for a playlist: with its order, where that is turned on.
    pub fn widths_in_playlist(&self, total: f32) -> Widths {
        self.lay_out(total, true, None)
    }

    fn lay_out(&self, total: f32, in_playlist: bool, keep: Option<Column>) -> Widths {
        let mut shown: Vec<(Column, f32)> = self
            .columns
            .iter()
            .filter(|slot| slot.shown && (in_playlist || slot.column != Column::Order))
            .map(|s| (s.column, s.width))
            .collect();
        if shown.is_empty() {
            return Widths { shown, away: Vec::new() };
        }
        let mut away: Vec<(Column, f32)> = Vec::new();
        for column in GIVES_WAY.into_iter().filter(|column| Some(*column) != keep) {
            let wanted: f32 = shown.iter().map(|(column, width)| column.readable(*width)).sum();
            if wanted <= total || shown.len() == 1 {
                break;
            }
            if let Some(at) = shown.iter().position(|(which, _)| *which == column) {
                away.push(shown.remove(at));
            }
        }
        let names = |shown: &[(Column, f32)]| -> f32 {
            shown.iter().filter(|(column, _)| column.stretches()).map(|(_, width)| width).sum()
        };
        let before = names(&shown);
        if shown.iter().any(|(column, _)| column.stretches()) {
            share(&mut shown, total);
        }
        // Too narrow even with every name at its narrowest, or nothing showing
        // that stretches.
        let sum: f32 = shown.iter().map(|(_, width)| *width).sum();
        if sum > total && sum > 0.0 {
            let scale = (total / sum).max(0.0);
            for (_, width) in &mut shown {
                *width *= scale;
            }
        } else if let Some((_, width)) = shown.last_mut() {
            *width += total - sum;
        }
        // The ones left out are scaled with the rest, so that a drag, which
        // writes everything down, keeps them in proportion for when they are
        // back.
        if before > 0.0 {
            let scale = names(&shown) / before;
            for (_, width) in away.iter_mut().filter(|(column, _)| column.stretches()) {
                *width *= scale;
            }
        }
        Widths { shown, away }
    }
}

/// Give the columns of names what the others leave of `total`, in proportion
/// to the widths they came with and none of them under its narrowest.
fn share(shown: &mut [(Column, f32)], total: f32) {
    let numbers: f32 = shown.iter().filter(|(c, _)| !c.stretches()).map(|(_, w)| w).sum();
    let mut room = total - numbers;
    let mut left: Vec<&mut f32> =
        shown.iter_mut().filter(|(c, _)| c.stretches()).map(|(_, w)| w).collect();
    // Holding one at its narrowest leaves less for the rest, which can put
    // another there, so it goes round until nobody else is.
    loop {
        let scale = room / left.iter().map(|w| **w).sum::<f32>();
        let before = left.len();
        left.retain_mut(|width| {
            // One left narrower than a drag allows is not widened to it.
            let narrowest = MIN_WIDTH.min(**width);
            let held = **width * scale < narrowest;
            if held {
                **width = narrowest;
                room -= narrowest;
            }
            !held
        });
        if left.len() == before {
            left.into_iter().for_each(|width| *width *= scale);
            return;
        }
    }
}

/// Which column the list is ordered by, and which way.
#[derive(Copy, Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Sort {
    pub column: Column,
    pub descending: bool,
}

impl Default for Sort {
    fn default() -> Self {
        Self { column: Column::Artist, descending: false }
    }
}

impl Sort {
    /// What clicking a header does: the same column turns round, a different
    /// one starts however that column prefers to start.
    pub fn clicked(self, column: Column) -> Self {
        match self.column == column {
            true => Self { column, descending: !self.descending },
            false => Self { column, descending: column.starts_descending() },
        }
    }

    /// A playlist in the order it was put together in, which is how every
    /// playlist opens.
    pub fn in_playlist_order() -> Self {
        Self { column: Column::Order, descending: false }
    }

    /// The mark next to the column being sorted by.
    pub fn arrow(self) -> &'static str {
        match self.descending {
            true => "\u{25BE}",
            false => "\u{25B4}",
        }
    }
}

/// The shown columns and the width each gets this frame, in drawing order.
///
/// Worked out once and handed to both the header and the rows, so the two
/// cannot drift apart and leave a name over the wrong column.
#[derive(Clone, Debug)]
pub struct Widths {
    shown: Vec<(Column, f32)>,
    /// The columns that are turned on and that there is no room for.
    away: Vec<(Column, f32)>,
}

impl Widths {
    pub fn iter(&self) -> impl Iterator<Item = (Column, f32)> + '_ {
        self.shown.iter().copied()
    }

    /// How wide a column came out, or nothing if it is turned off.
    pub fn of(&self, column: Column) -> Option<f32> {
        self.shown.iter().find(|(which, _)| *which == column).map(|(_, width)| *width)
    }

    pub fn total(&self) -> f32 {
        self.shown.iter().map(|(_, width)| *width).sum()
    }
}

/// How tall one line is.
pub const ROW_HEIGHT: f32 = 19.0;
/// How far a stem companion is indented.
const INDENT: f32 = 14.0;
/// The strip at the front of the first column that holds a kit's arrow.
///
/// Kept on every line, not only on the ones with a kit, so the first column
/// starts at the same place down the whole list and a record with stems does
/// not stand out of it by its arrow's width.
const TWISTY: f32 = 16.0;

/// What the header was asked to do this frame.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct Head {
    /// The column whose name was clicked, to sort by.
    pub sorted: Option<Column>,
    /// A boundary was dragged. Arrives as a stream of sub-point changes, so
    /// what it wants is to be written once the drag is over.
    pub resized: bool,
    /// The boundary after this column was double-clicked: make it as wide as
    /// what is in it. The header does not know what that is.
    pub fit: Option<usize>,
    /// A column was added, removed or put back to its default from the menu.
    /// One click, one answer: worth writing down now.
    pub chosen: bool,
}

/// Draw the header, and let it be worked: click a name to sort, drag a
/// boundary to resize, right-click for which columns there are at all.
///
/// The layout is taken by reference and changed in place, because a drag and a
/// menu both act on it and threading either back out as a value would mean
/// naming every way a header can be touched twice.
pub fn header_row(ui: &mut Ui, layout: &mut Layout, widths: &Widths, sort: Sort) -> Head {
    let mut head = Head::default();
    // Exactly as wide as the columns it is drawing, which is what the rows
    // under it get: a header that ran on across the scroll bar's gutter would
    // put its rule and its hit areas a few points past where the row below
    // ends, and the last column's name would answer for a strip of nothing.
    let (rect, response) = ui.allocate_exact_size(Vec2::new(widths.total(), 18.0), Sense::click());

    // The boundaries first, so that the pointer belongs to whichever handle it
    // is over rather than to the column name behind it: a drag that sorted the
    // list halfway through would be a nasty surprise.
    let shown: Vec<(Column, f32)> = widths.iter().collect();
    let mut grips = Vec::new();
    // A right-click on a boundary is a right-click on the header.
    let mut anywhere = response.clone();
    let mut x = rect.left();
    for (at, (_, width)) in shown.iter().enumerate() {
        x += width;
        // Nothing after the last column: what is on its right is the edge of
        // the window, and there is no neighbour to take the width from.
        if at + 1 == shown.len() {
            break;
        }
        let grip = Rect::from_min_max(
            egui::pos2(x - GRIP / 2.0, rect.top()),
            egui::pos2(x + GRIP / 2.0, rect.bottom()),
        );
        let id = ui.id().with(("column-edge", at));
        let handle = ui.interact(grip, id, Sense::click_and_drag());
        if handle.hovered() || handle.dragged() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
        }
        if handle.drag_started() {
            ui.data_mut(|data| data.insert_temp(id, widths.clone()));
        }
        if handle.dragged() {
            // Measured from where the button went down rather than added up
            // frame by frame: a drag carried past where the column stops would
            // otherwise start back before the pointer had returned to it.
            let (from, now) = ui.input(|i| (i.pointer.press_origin(), i.pointer.latest_pos()));
            let start = ui.data(|data| data.get_temp::<Widths>(id));
            if let (Some(from), Some(now), Some(start)) = (from, now, start) {
                head.resized |= layout.drag_edge(&start, at, now.x - from.x);
            }
        }
        if handle.double_clicked() {
            head.fit = Some(at);
        }
        anywhere = anywhere.union(handle.clone());
        let handle =
            handle.on_hover_text("Drag to resize the column. Double-click to fit what is in it.");
        grips.push((grip, handle.hovered() || handle.dragged()));
    }
    let on_a_grip = grips.iter().any(|(_, lit)| *lit);

    let painter = ui.painter_at(rect);
    let pointer = response.hover_pos();
    let mut x = rect.left();

    for (at, (column, width)) in shown.iter().copied().enumerate() {
        // The whole column's width is the target, not just the word: a
        // ten-point label is a small thing to hit twice in a row.
        let area = Rect::from_min_size(egui::pos2(x, rect.top()), Vec2::new(width, rect.height()));
        let over = !on_a_grip && pointer.is_some_and(|at| area.contains(at));
        let on = sort.column == column;

        if over {
            painter.rect_filled(area, 0.0, theme::booth_2());
        }
        if over && response.clicked() {
            head.sorted = Some(column);
        }

        let color = if on { theme::amber() } else { theme::dim() };
        let text = match on {
            true => format!("{} {}", theme::label_text(column.name()), sort.arrow()),
            false => theme::label_text(column.name()),
        };
        // Over the first column's names rather than over the strip of arrows
        // in front of them.
        let lead = if at == 0 { TWISTY } else { 0.0 };
        // Cut at its own column, so that a narrow one's name does not run into
        // the next.
        painter.with_clip_rect(area.intersect(rect)).text(
            egui::pos2(x + lead, rect.center().y),
            egui::Align2::LEFT_CENTER,
            text,
            theme::sans(theme::LABEL),
            color,
        );
        x += width;
    }

    // Painted rather than built out of widgets, like the rows below it, so
    // this is the only thing that says the strip is there and that clicking it
    // does something — and it is what lets a test ask where the header is, to
    // check that scrolling the list has not carried it off.
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Other, true, "columns"));

    if pointer.is_some() && !on_a_grip {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    // Every boundary shows, faintly, because one that only appears under the
    // pointer is one nobody knows can be dragged. The one it is on lights up.
    for (grip, lit) in grips {
        let (inset, color) = if lit { (0.0, theme::amber()) } else { (4.0, theme::rule()) };
        // At the end of its column rather than on the first letter of the next.
        let x = grip.center().x - 4.0;
        painter.line_segment(
            [egui::pos2(x, grip.top() + inset), egui::pos2(x, grip.bottom() - inset)],
            egui::Stroke::new(1.0_f32, color),
        );
    }
    painter.line_segment(
        [egui::pos2(rect.left(), rect.bottom()), egui::pos2(rect.right(), rect.bottom())],
        egui::Stroke::new(1.0_f32, theme::rule()),
    );

    columns_menu(&anywhere, layout, widths, &mut head);
    head
}

/// The header's right-click menu: which columns there are, and a way back.
///
/// Every column is listed whether it is on or off, because a menu that only
/// lists what is showing is one you cannot use to get a column back.
fn columns_menu(response: &egui::Response, layout: &mut Layout, widths: &Widths, head: &mut Head) {
    response.context_menu(|ui| {
        ui.set_min_width(200.0);
        ui.label(egui::RichText::new("Columns").color(theme::dim()).size(theme::SMALL));
        ui.separator();
        let showing = layout.showing();
        let listed: Vec<Slot> = layout.columns.clone();
        for slot in listed {
            // The last one left cannot be turned off: a list with no columns
            // is a blank rectangle, and the menu to undo it is on a header
            // that no longer has anything in it.
            let last = slot.shown && showing == 1;
            let mut on = slot.shown;
            // Said here because this is where somebody looks for a column that
            // is not there, and a bare tick beside it would be a riddle.
            let no_room = widths.away.iter().any(|(column, _)| *column == slot.column);
            let name = match no_room {
                true => format!("{} (no room)", slot.column.name()),
                false => slot.column.name().to_string(),
            };
            let item =
                ui.add_enabled(!last, egui::Checkbox::new(&mut on, egui::RichText::new(name)));
            let item = match last {
                true => item.on_disabled_hover_text("The list needs one column"),
                false if no_room => {
                    item.on_hover_text("It comes back when the list is wide enough for it")
                }
                false => item.on_hover_text(slot.column.about()),
            };
            if item.changed() {
                layout.toggle(slot.column);
                head.chosen = true;
            }
        }
        ui.separator();
        if ui
            .button("Reset to default")
            .on_hover_text("Put the columns back to the ones this window opens with.")
            .clicked()
        {
            *layout = Layout::default();
            head.chosen = true;
            ui.close();
        }
    });
}

/// The rows being dragged, by id.
///
/// Ids rather than tracks, because what is dropped has to be looked up in the
/// collection as it is when it lands, not as it was when the drag started.
///
/// More than one when the row picked up was part of a selection: grabbing one
/// of thirty chosen rows and having it arrive alone would be a quiet way of
/// losing twenty-nine.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Dragged(pub Vec<u32>);

/// Something asked of one track from its own line.
///
/// Each of these already exists as a batch over everything showing. They are
/// the same operations on a selection of one, deliberately: a re-analysis is
/// not a different thing from a first analysis, and two code paths for it are
/// how they come to disagree.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Action {
    Play,
    /// Put it in the playlist at this index of [`Menu::playlists`].
    AddTo(usize),
    /// Put it in a playlist that does not exist yet.
    AddToNew,
    Analyze,
    /// Hear the genre again, and nothing else.
    GuessGenre,
    Identify,
    /// Lay the track, or the selection it is part of, beside its file's tags.
    UpdateTags,
    /// The same for everything in the folder it is in.
    UpdateFolderTags,
    Separate,
    /// Cue from the times a lyric file gives each line. docs/cue-rules.md 1.1.
    QuickCue,
    /// Cue from when each word is heard sung. docs/cue-rules.md 1.2.
    PreciseCue,
    /// Go back to a grid, cues or phrases the track had before.
    Restore,
    CopyIn,
    Reveal,
    /// Take it out of the playlist being shown, leaving it in the collection.
    RemoveFromPlaylist,
    Forget,
}

/// The names of the two ways to cue from the words, the same in every menu
/// that offers them.
///
/// They keep one name whatever the track has been through, because each is a
/// different way to cue rather than a step that has or has not been taken,
/// and somebody choosing between them should find the same words wherever
/// they look.
pub const QUICK_CUES: &str = "Cue from lyrics";
/// See [`QUICK_CUES`].
pub const PRECISE_CUES: &str = "Cue from vocals";
/// Opens a track's earlier grids, cues and phrases, under one name in both places too.
pub const RESTORE: &str = "Restore grid, cues or phrases\u{2026}";

impl Action {
    /// What the menu item says, given what the track already has.
    ///
    /// Re-doing something is named as re-doing it. An item that reads
    /// "Analyse" on a track that has already been analysed invites the reading
    /// that nothing will happen.
    pub fn label(self, track: &Track, menu: Menu<'_>) -> &'static str {
        match self {
            Action::Play if menu.playing => "Pause",
            Action::Play => "Play",
            Action::Analyze if track.analyzed => "Re-analyse",
            Action::Analyze => "Analyse",
            Action::GuessGenre => "Guess genre",
            Action::Identify if track.identified => "Identify again",
            Action::Identify => "Identify",
            Action::UpdateTags => "Update tags\u{2026}",
            Action::UpdateFolderTags => "Update tags in this folder\u{2026}",
            Action::Separate if !track.stems.is_empty() => "Remake stems",
            Action::Separate => "Make stems",
            Action::QuickCue => QUICK_CUES,
            Action::PreciseCue => PRECISE_CUES,
            Action::Restore => RESTORE,
            Action::AddTo(_) | Action::AddToNew => "Add to playlist",
            Action::CopyIn => "Copy into the library",
            Action::Reveal => "Copy the file path",
            Action::RemoveFromPlaylist => "Remove from this playlist",
            Action::Forget => "Remove from collection",
        }
    }

    /// What resting on the item says, which is what the label has no room for.
    ///
    /// The label is a verb and the help is the consequence, because the two
    /// items a mis-click costs most — taking a track out of a list and taking
    /// it out of the collection — read almost the same and are not the same.
    pub fn about(self) -> &'static str {
        match self {
            Action::Play => "Hear it on the deck.",
            Action::AddTo(_) | Action::AddToNew => "Put it at the end of a playlist.",
            Action::Analyze => {
                "Listen to it: tempo, grid, key, sections and a waveform. A minute or so a track."
            }
            Action::GuessGenre => {
                "Listen for the genre with the model, and ask before replacing the one it has."
            }
            Action::Identify => {
                "Fingerprint the audio and ask what it is. Nothing already filled in is overwritten."
            }
            Action::Separate => {
                "Split it into vocals, melody and drums. Minutes, and done once."
            }
            Action::QuickCue => {
                "Cue the hook, the drops and the lines from the times a lyric file gives them: \
                 one beside the track, or a lyrics server's. Seconds; nothing is rendered or \
                 listened to. Lyrics with no times need Cue from vocals. Replaces the cues \
                 Booth placed; cues you set stay."
            }
            Action::PreciseCue => {
                "Listen to the vocal stem for when every word is sung, keep a lyric file's words \
                 where there is one, and cue from that. Minutes; renders the stems first where \
                 there are none. Replaces the cues Booth placed; cues you set stay. An instrumental is listened \
                 to again only with shift held."
            }
            Action::Restore => {
                "Shows the grids, cues and phrases this track had before, to put any of \
                 them back."
            }
            Action::UpdateTags => {
                "Read the tags in the file again and show where it and the collection differ."
            }
            Action::UpdateFolderTags => {
                "The same for every track in the collection that is in this folder or under it."
            }
            Action::CopyIn => {
                "Copy the file into the library folder, so a drive being unplugged does not lose it."
            }
            Action::Reveal => "Put the file's path on the clipboard.",
            Action::RemoveFromPlaylist => {
                "Take it out of this playlist only. It stays in the collection."
            }
            Action::Forget => {
                "Take it, its cues and its tags out of Booth, and out of every playlist. The file stays \
                 where it is. Undo is offered over the list for a moment."
            }
        }
    }
}

/// What the pointer did to a row.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Hit {
    /// Selected it.
    Clicked,
    /// Asked to hear it.
    Opened,
    /// Picked something out of the right-click menu.
    Chose(Action),
    /// Clicked the arrow, to show or hide its stems.
    Folded,
}

/// Where a line sits in the tree.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Branch {
    /// A track with no stems to show.
    Leaf,
    /// A track whose stems are hidden under it.
    Closed,
    /// A track whose stems are showing under it.
    Open,
    /// One of those stems.
    Stem,
}

/// What the row and its menu need to know that the track does not say.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct Menu<'a> {
    /// Whether the file already sits under the library folder, which decides
    /// whether copying it in is offered at all.
    pub in_library: bool,
    /// Whether the file the row plays from is not there.
    pub gone: bool,
    /// Whether anything is playing this track now.
    pub playing: bool,
    /// Whether a playlist is what is being shown, which is the only place
    /// taking a track out of one means anything.
    pub in_playlist: bool,
    /// The playlists this track could be added to, in sidebar order.
    pub playlists: &'a [String],
    /// Everything a drag from this row should carry — this track alone, or the
    /// selection it is part of.
    pub dragging: &'a [u32],
}

/// Draw one line. Returns what the pointer did, if anything.
///
/// `position` is where the track comes in the playlist being shown, from zero,
/// or nothing outside a playlist and for a stem.
pub fn row(
    ui: &mut Ui,
    track: &Track,
    branch: Branch,
    position: Option<usize>,
    selected: bool,
    widths: &Widths,
    menu: Menu<'_>,
) -> Option<Hit> {
    let indented = branch == Branch::Stem;
    let (rect, response) = ui
        .allocate_exact_size(Vec2::new(ui.available_width(), ROW_HEIGHT), Sense::click_and_drag());
    let response = response.on_hover_text(match track.path.parent() {
        Some(_) => format!(
            "{}\ndouble-click to hear it, drag it onto a playlist, right-click for the rest",
            track.path.display()
        ),
        None => {
            "double-click to hear it, drag it onto a playlist, right-click for the rest".to_string()
        }
    });

    // The row is painted rather than built out of widgets, so this is the only
    // thing that says what it is. Without it the browser — the main thing in
    // the window — announces nothing at all, and nothing reading the window
    // through that tree can find a track by name.
    response.widget_info(|| {
        egui::WidgetInfo::labeled(
            egui::WidgetType::Button,
            true,
            format!("{} — {}", track.artist, track.display_title()),
        )
    });

    // Picking a row up.
    response.dnd_set_drag_payload(Dragged(menu.dragging.to_vec()));
    if response.dragged() {
        // What is being carried, at the pointer. Without it the drag is
        // invisible: the row stays where it is, and the only way to find out
        // whether anything was picked up is to let go somewhere and see.
        ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
        egui::Tooltip::always_open(
            ui.ctx().clone(),
            ui.layer_id(),
            egui::Id::new("dragging-a-row"),
            egui::PopupAnchor::Pointer,
        )
        .show(|ui| {
            let carrying = match menu.dragging.len() {
                0 | 1 => format!("↳ {}", track.display_title()),
                n => format!("↳ {n} tracks"),
            };
            ui.label(egui::RichText::new(carrying).color(theme::amber()).size(11.0));
        });
    }
    // The arrow is a target of its own, laid over the row after it so that a
    // click on it opens the kit rather than selecting the record: opening a
    // folder to look in it is not choosing the folder.
    let fold = matches!(branch, Branch::Closed | Branch::Open).then(|| {
        let open = branch == Branch::Open;
        let target = Rect::from_min_size(rect.left_top(), Vec2::new(TWISTY, ROW_HEIGHT));
        let fold = ui.interact(target, ui.id().with(("fold", track.id)), Sense::click());
        let what = if open { "Hide" } else { "Show" };
        fold.widget_info(|| {
            egui::WidgetInfo::labeled(
                egui::WidgetType::Button,
                true,
                format!("{what} the stems of {}", track.display_title()),
            )
        });
        let keys = if open { "←" } else { "→" };
        fold.on_hover_text(format!("{what} its stems ({keys})"))
    });
    let painter = ui.painter_at(rect);

    let hovered = response.hovered() || fold.as_ref().is_some_and(|fold| fold.hovered());
    if selected {
        painter.rect_filled(rect, 0.0, theme::amber().gamma_multiply(0.14));
    } else if hovered {
        painter.rect_filled(rect, 0.0, theme::booth_2());
    }
    if let Some(fold) = &fold {
        let color = if fold.hovered() { theme::amber() } else { theme::dim() };
        twisty(&painter, fold.rect.center(), branch == Branch::Open, color);
    }
    painter.line_segment(
        [egui::pos2(rect.left(), rect.bottom()), egui::pos2(rect.right(), rect.bottom())],
        egui::Stroke::new(1.0_f32, theme::rule().gamma_multiply(0.55)),
    );

    // A companion is dim, and the whole line is dim rather than only its name:
    // it is one thing that belongs under another, not a track with a long title.
    let ink = if indented { theme::dim() } else { theme::text() };
    let mut left = rect.left();

    // Whichever columns are on, in whatever width they were left at. The row
    // walks the same list the header drew, so a column turned off here is a
    // column with nothing under its name rather than a gap in the middle.
    for (at, (column, full)) in widths.iter().enumerate() {
        // The tree is drawn in whichever column comes first, since any of
        // them can be turned off: past the arrow's strip, and a step further
        // in for a stem.
        let lead = match (at, indented) {
            (0, false) => TWISTY,
            (0, true) => TWISTY + INDENT,
            _ => 0.0,
        };
        let (x, width) = (left + lead, full - lead);
        match column {
            Column::Order => {
                if let Some(at) = position {
                    text(&painter, rect, x, width, &(at + 1).to_string(), theme::dim(), true);
                }
            }
            Column::Artist if indented => {
                text(&painter, rect, x, width, &format!("↳ {}", track.artist), ink, false);
            }
            Column::Artist | Column::Title | Column::Genre => {
                text(&painter, rect, x, width, &written(column, track), ink, false);
            }
            Column::Length | Column::Bpm | Column::Key => {
                text(&painter, rect, x, width, &written(column, track), ink, true);
            }
            // A companion carries the parent's grid, so it does not repeat its
            // energy: a second meter for the same record is a second thing to
            // read for nothing.
            Column::Energy => {
                if !indented {
                    meter(&painter, rect, x, track.energy);
                }
            }
            Column::Stems => {
                if !track.stems.is_empty() || indented {
                    pill(
                        &painter,
                        rect,
                        x,
                        track.role.label(),
                        if indented { theme::dim() } else { theme::amber() },
                    );
                }
            }
            Column::Quality => {
                if !indented {
                    let color = match track.low_quality() {
                        Some(_) => theme::alert(),
                        None => theme::dim(),
                    };
                    text(&painter, rect, x, width, &written(column, track), color, false);
                }
            }
            // The whole path from its beginning, which is the part that says
            // which drive or folder it came from.
            Column::Location => {
                // A stream has no file to have lost, so it is not in red.
                let lost = menu.gone && !track.path.to_str().is_some_and(crate::missing::is_stream);
                let color = if lost { theme::alert() } else { theme::dim() };
                let mut job = egui::text::LayoutJob::simple_singleline(
                    location_of(track),
                    theme::mono(10.0),
                    color,
                );
                job.wrap = egui::text::TextWrapping::truncate_at_width(width - 8.0);
                let galley = painter.layout_job(job);
                let top = rect.center().y - galley.size().y / 2.0;
                painter.galley(egui::pos2(x, top), galley, color);
            }
        }
        left += full;
    }

    // A companion is a file the parent owns: there is nothing to analyse, look
    // up or separate about it separately, and doing any of those to it would
    // put a second answer beside the one it inherited.
    let chosen = if indented {
        context_menu(&response, track, menu, &[Action::Play, Action::Reveal])
    } else {
        let mut items = vec![
            Action::Play,
            Action::AddToNew,
            Action::Analyze,
            Action::GuessGenre,
            Action::Identify,
            Action::UpdateTags,
            Action::UpdateFolderTags,
            Action::Separate,
            Action::QuickCue,
            Action::PreciseCue,
            Action::Restore,
        ];
        if !menu.in_library {
            items.push(Action::CopyIn);
        }
        items.push(Action::Reveal);
        if menu.in_playlist {
            items.push(Action::RemoveFromPlaylist);
        }
        items.push(Action::Forget);
        context_menu(&response, track, menu, &items)
    };
    if let Some(action) = chosen {
        return Some(Hit::Chose(action));
    }
    if fold.is_some_and(|fold| fold.clicked()) {
        return Some(Hit::Folded);
    }

    // A double click is also a click, so the double is checked first: opening a
    // row selects it too, and reporting both would start playback and then
    // immediately be told to select something.
    match (response.double_clicked(), response.clicked()) {
        (true, _) => Some(Hit::Opened),
        (_, true) => Some(Hit::Clicked),
        _ => None,
    }
}

/// The right-click menu, with a rule before the two items that are not undoable
/// by clicking again.
fn context_menu(
    response: &egui::Response,
    track: &Track,
    menu: Menu<'_>,
    items: &[Action],
) -> Option<Action> {
    let mut chosen = None;
    response.context_menu(|ui| {
        ui.set_min_width(190.0);
        // The track it will act on, because a right-click does not select and
        // a menu with no subject is a menu you have to guess at.
        ui.label(egui::RichText::new(track.display_title()).color(theme::dim()).size(11.0));
        ui.separator();
        for &item in items {
            if matches!(item, Action::CopyIn | Action::RemoveFromPlaylist) {
                ui.separator();
            }
            // The one item that opens onto a list rather than doing something.
            if item == Action::AddToNew {
                ui.menu_button(egui::RichText::new("Add to playlist").color(theme::text()), |ui| {
                    for (at, name) in menu.playlists.iter().enumerate() {
                        if ui.button(name).on_hover_text(format!("Add them to {name}.")).clicked() {
                            chosen = Some(Action::AddTo(at));
                            ui.close();
                        }
                    }
                    if !menu.playlists.is_empty() {
                        ui.separator();
                    }
                    if ui
                        .button("New playlist\u{2026}")
                        .on_hover_text("Make a playlist and put them in it.")
                        .clicked()
                    {
                        chosen = Some(Action::AddToNew);
                        ui.close();
                    }
                })
                .response
                .on_hover_text("Put the selected tracks at the end of one of your playlists.");
                continue;
            }
            // Only the one that reaches past the playlist is coloured as a
            // warning: taking a track out of a list is a click away from being
            // undone, and losing it from the collection is not.
            // Said on the item, because the heading names only the row that
            // was clicked.
            let says = match (item, menu.dragging.len()) {
                (Action::UpdateTags, n) if n > 1 => format!("Update tags of {n} tracks\u{2026}"),
                _ => item.label(track, menu).to_string(),
            };
            let label = egui::RichText::new(says).color(if item == Action::Forget {
                theme::alert()
            } else {
                theme::text()
            });
            if ui.button(label).on_hover_text(item.about()).clicked() {
                chosen = Some(item);
                ui.close();
            }
        }
    });
    chosen
}

/// Order two tracks by a column.
///
/// A track with nothing in the column always sorts last, whichever way round
/// the sort is: an ungridded track is not slower than every other track, and
/// burying the ones still to be worked on under a reversed sort would hide
/// exactly the ones being looked for. Ties fall back to artist and title so
/// that the order is stable rather than whatever the collection happened to be
/// in.
pub fn compare(a: &Track, b: &Track, sort: Sort) -> std::cmp::Ordering {
    use std::cmp::Ordering;

    let missing = |track: &Track| match sort.column {
        // A position is the playlist's, not the track's: the list sorts by it
        // itself, and here it is a tie broken by the names.
        Column::Order => false,
        Column::Artist => track.artist.trim().is_empty(),
        Column::Title => track.title.trim().is_empty(),
        Column::Length => track.duration_secs <= 0.0,
        Column::Bpm => !track.has_grid || track.bpm <= 0.0,
        Column::Key => track.key.is_empty(),
        Column::Energy => track.energy == 0,
        Column::Genre => track.genre.is_empty(),
        Column::Stems => track.stems.is_empty(),
        Column::Quality => track.quality_rank() == 0,
        Column::Location => track.path.as_os_str().is_empty(),
    };
    match (missing(a), missing(b)) {
        (true, true) => return names(a, b),
        (true, false) => return Ordering::Greater,
        (false, true) => return Ordering::Less,
        (false, false) => {}
    }

    let order = match sort.column {
        Column::Order => Ordering::Equal,
        Column::Artist => text_of(&a.artist).cmp(&text_of(&b.artist)),
        Column::Title => text_of(&a.title).cmp(&text_of(&b.title)),
        Column::Length => a.duration_secs.total_cmp(&b.duration_secs),
        Column::Bpm => a.bpm.total_cmp(&b.bpm),
        // By the wheel's own order — 1A, 1B, 2A — rather than alphabetically,
        // which would put 10A between 1A and 2A and make the column useless for
        // the one thing it is read for.
        Column::Key => wheel(&a.key).cmp(&wheel(&b.key)),
        Column::Energy => a.energy.cmp(&b.energy),
        Column::Genre => text_of(&a.genre).cmp(&text_of(&b.genre)),
        Column::Stems => a.stems.is_complete().cmp(&b.stems.is_complete()),
        Column::Quality => a.quality_rank().cmp(&b.quality_rank()),
        Column::Location => a.path.cmp(&b.path),
    };
    let order = match sort.descending {
        true => order.reverse(),
        false => order,
    };
    order.then_with(|| names(a, b))
}

fn names(a: &Track, b: &Track) -> std::cmp::Ordering {
    text_of(&a.artist)
        .cmp(&text_of(&b.artist))
        .then_with(|| text_of(&a.title).cmp(&text_of(&b.title)))
}

/// Case-insensitively, because a crate sorted with the capitals first is not
/// sorted in any way a person means.
fn text_of(value: &str) -> String {
    value.to_lowercase()
}

/// A Camelot key as a number the wheel's order agrees with.
fn wheel(key: &str) -> u32 {
    let trimmed = key.trim();
    let Some(letter) = trimmed.chars().last() else { return u32::MAX };
    let number: u32 = trimmed[..trimmed.len() - letter.len_utf8()].parse().unwrap_or(u32::MAX / 4);
    let side = match letter.to_ascii_uppercase() {
        'A' => 0,
        'B' => 1,
        _ => 2,
    };
    number * 4 + side
}

/// The file a row plays from.
///
/// For a companion, the stem it is made of rather than its parent's file: a
/// row that names somebody else's path is worse than one that names none.
pub fn file_of(track: &Track) -> PathBuf {
    track.sources().into_iter().next().unwrap_or_else(|| track.path.clone())
}

/// Where a track's file is, folder and file name both.
///
/// Home is `~`, because most of a path under it is the same for every track and
/// says nothing. When the column is too narrow for the rest, it is the *end*
/// that goes: the start says which drive or whose folder a file came from,
/// which is what is wanted of one that is missing, and the title is in a
/// column of its own. The whole path is in the row's hover text.
pub fn location_of(track: &Track) -> String {
    let file = file_of(track);
    let home = std::env::var_os("HOME").filter(|home| !home.is_empty());
    // By folder and not by letter, so that `/Users/jo` does not turn
    // `/Users/jonas/Music` into `~nas/Music`.
    match home.as_ref().and_then(|home| file.strip_prefix(home).ok()) {
        Some(rest) => format!("~/{}", rest.display()),
        None => file.display().to_string(),
    }
}

/// What a column writes on a track's line, and nothing for the ones that draw
/// something or say where the track is.
fn written(column: Column, track: &Track) -> String {
    let or_dash = |has: bool, text: String| if has { text } else { "—".to_string() };
    match column {
        Column::Artist => track.artist.clone(),
        Column::Title => track.display_title(),
        Column::Length => or_dash(track.duration_secs > 0.0, track.duration_text()),
        Column::Bpm => or_dash(track.has_grid, format!("{:.2}", track.bpm)),
        Column::Key => or_dash(!track.key.is_empty(), track.key.clone()),
        Column::Genre => or_dash(!track.genre.is_empty(), track.genre.clone()),
        Column::Quality => track.quality_text(),
        Column::Order | Column::Energy | Column::Stems | Column::Location => String::new(),
    }
}

/// How wide a column has to be for the longest thing these tracks put in it.
///
/// Never narrower than its default for a column of numbers, which is what its
/// name and its contents need.
pub fn fitting<'a>(
    ui: &Ui,
    column: Column,
    first: bool,
    tracks: impl Iterator<Item = &'a Track>,
) -> f32 {
    if matches!(column, Column::Order | Column::Energy | Column::Stems | Column::Location) {
        return column.default_width();
    }
    // Only the ones with the most letters are measured. Letters differ in
    // width, so the widest is not always the longest, but it is among them,
    // and laying out a whole collection would hold the window up.
    let mut longest: Vec<String> = tracks.map(|track| written(column, track)).collect();
    longest.sort_by_cached_key(|text| std::cmp::Reverse(text.chars().count()));
    longest.truncate(50);
    let font = match column.stretches() {
        true => theme::sans(theme::BODY),
        false => theme::mono(theme::SMALL),
    };
    let widest = longest
        .into_iter()
        .map(|text| ui.painter().layout_no_wrap(text, font.clone(), theme::text()).size().x)
        .fold(0.0, f32::max);
    // The gap `text` leaves before the next column, and a point so that
    // rounding does not shave the last letter.
    let wide = widest + 9.0 + if first { TWISTY } else { 0.0 };
    match column.stretches() {
        true => wide.max(MIN_WIDTH),
        false => wide.max(column.default_width()),
    }
}

fn text(
    painter: &egui::Painter,
    rect: Rect,
    x: f32,
    width: f32,
    content: &str,
    color: Color32,
    numeric: bool,
) {
    let font = if numeric { theme::mono(theme::SMALL) } else { theme::sans(theme::BODY) };
    // Clipped rather than wrapped or shortened with an ellipsis: a row is one
    // line tall, and a truncation mark costs two characters of the name.
    let galley = painter.layout_no_wrap(content.to_string(), font, color);
    let clip =
        Rect::from_min_size(egui::pos2(x, rect.top()), Vec2::new(width - 8.0, rect.height()));
    painter.with_clip_rect(clip.intersect(rect)).galley(
        egui::pos2(x, rect.center().y - galley.size().y / 2.0),
        galley,
        color,
    );
}

/// Five blocks, filled to the track's energy.
fn meter(painter: &egui::Painter, rect: Rect, x: f32, energy: u8) {
    for step in 0..5u8 {
        let block = Rect::from_min_size(
            egui::pos2(x + step as f32 * 7.0, rect.center().y - 4.5),
            Vec2::new(5.0, 9.0),
        );
        let filled = step < energy;
        painter.rect_filled(block, 0.0, if filled { theme::amber() } else { theme::rule() });
    }
}

/// The arrow on a record with stems: pointing at the record while they are
/// hidden, and down at them while they show.
fn twisty(painter: &egui::Painter, center: egui::Pos2, open: bool, color: Color32) {
    let (r, h) = (4.0, 3.5);
    let points = match open {
        true => vec![
            center + Vec2::new(-r, -h / 2.0),
            center + Vec2::new(r, -h / 2.0),
            center + Vec2::new(0.0, h),
        ],
        false => vec![
            center + Vec2::new(-h / 2.0, -r),
            center + Vec2::new(h, 0.0),
            center + Vec2::new(-h / 2.0, r),
        ],
    };
    painter.add(egui::Shape::convex_polygon(points, color, egui::Stroke::NONE));
}

/// A bordered label, for what a row's stems are.
fn pill(painter: &egui::Painter, rect: Rect, x: f32, content: &str, color: Color32) {
    let galley = painter.layout_no_wrap(content.to_string(), theme::mono(10.0), color);
    let box_rect = Rect::from_min_size(
        egui::pos2(x, rect.center().y - galley.size().y / 2.0 - 1.0),
        galley.size() + Vec2::new(8.0, 2.0),
    );
    painter.rect_stroke(
        box_rect,
        2.0,
        egui::Stroke::new(1.0_f32, theme::rule()),
        egui::StrokeKind::Inside,
    );
    painter.galley(egui::pos2(x + 4.0, box_rect.top() + 1.0), galley, color);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::library::Role;
    use std::path::PathBuf;

    #[test]
    fn the_columns_fill_the_list_and_no_more() {
        // Whatever the window is, the header and the rows cover it exactly:
        // short of it leaves a strip of nothing on the right that the header
        // rule runs across anyway, and over it puts a column half off the
        // edge with no way to reach the rest of it.
        let layout = Layout::default();
        for total in [1400.0f32, 1072.0, 700.0] {
            let widths = layout.widths(total);
            assert!(
                (widths.total() - total).abs() < 0.01,
                "{total} wide came out {}",
                widths.total()
            );
            // Every one but a playlist's order, which the collection has none
            // of, and the quality, which is off until it is asked for.
            assert_eq!(widths.iter().count(), Column::ALL.len() - 2, "a column went missing");
        }
    }

    #[test]
    fn a_list_too_narrow_leaves_columns_out_rather_than_cutting_every_name_to_two_letters() {
        // 488 is the list at the narrowest the window goes, with the panels as
        // they open. With everything in it an artist had 36 points.
        let layout = Layout::default();
        let widths = layout.widths(488.0);
        let away: Vec<Column> = widths.away.iter().map(|(column, _)| *column).collect();
        assert_eq!(away, [Column::Stems, Column::Location]);
        assert!(widths.of(Column::Artist).unwrap() >= 80.0);
        assert!(widths.of(Column::Title).unwrap() >= 110.0);
        assert!((widths.total() - 488.0).abs() < 0.01);

        assert!(layout.widths_in_missing(488.0).of(Column::Location).is_some());

        // However narrow, there is a name and a tempo, and the list is filled.
        for total in [300.0, 120.0, 20.0] {
            let widths = layout.widths(total);
            for column in [Column::Artist, Column::Title, Column::Bpm] {
                assert!(widths.of(column).is_some_and(|width| width > 0.0));
            }
            assert!((widths.total() - total).abs() < 0.01);
        }
    }

    #[test]
    fn a_drag_while_a_column_is_left_out_keeps_it_in_proportion_for_later() {
        let mut layout = Layout::default();
        let small = layout.widths(488.0);
        layout.drag_edge(&small, 0, 0.0);
        let (again, was) = (layout.widths(1400.0), Layout::default().widths(1400.0));
        for (column, width) in was.iter() {
            assert!(near(again.of(column), Some(width)), "{} was {width}", column.name());
        }
    }

    #[test]
    fn the_list_of_low_quality_files_says_why_whatever_columns_are_on() {
        let layout = Layout::default();
        assert_eq!(layout.widths(1072.0).of(Column::Quality), None);
        for total in [1072.0, 488.0] {
            let widths = layout.widths_in_low_quality(total);
            assert!(widths.of(Column::Quality).is_some_and(|width| width >= 170.0), "{total}");
            assert!((widths.total() - total).abs() < 0.01);
        }
    }

    #[test]
    fn the_only_column_turned_on_is_never_left_out() {
        let mut layout = Layout::default();
        for slot in &mut layout.columns {
            slot.shown = slot.column == Column::Stems;
        }
        assert_eq!(layout.widths(40.0).of(Column::Stems), Some(40.0));
    }

    /// To a hundredth of a point: a width shared out and added up again need
    /// not be the same float.
    fn near(a: Option<f32>, b: Option<f32>) -> bool {
        a.zip(b).is_some_and(|(a, b)| (a - b).abs() < 0.01)
    }

    const NUMBERS: [Column; 5] =
        [Column::Length, Column::Bpm, Column::Key, Column::Energy, Column::Stems];

    #[test]
    fn numbers_keep_their_width_and_names_share_the_rest_in_proportion() {
        // 830 is what the window opens with. Every column used to be scaled
        // there, which cut a tempo to "128." while the location had room.
        let layout = Layout::default();
        for total in [650.0, 830.0, 2000.0] {
            let widths = layout.widths(total);
            for column in NUMBERS {
                let wide = widths.of(column);
                assert_eq!(wide, Some(column.default_width()), "{} at {total}", column.name());
            }
            let (artist, title) =
                (widths.of(Column::Artist).unwrap(), widths.of(Column::Title).unwrap());
            assert!((title / artist - 360.0 / 230.0).abs() < 0.01, "{artist} {title} at {total}");
        }
    }

    #[test]
    fn a_window_made_small_and_large_again_comes_back_to_what_it_was_even_after_a_drag() {
        let mut layout = Layout::default();
        let wide = layout.widths(1400.0);
        // A drag in the small window writes down what the small window shows.
        let small = layout.widths(700.0);
        assert!(layout.drag_edge(&small, 0, 1.0));
        let small = layout.widths(700.0);
        assert!(layout.drag_edge(&small, 0, -1.0));
        let again = layout.widths(1400.0);
        for (column, width) in wide.iter() {
            assert!(near(again.of(column), Some(width)), "{} was {width}", column.name());
        }
    }

    #[test]
    fn a_name_is_not_squeezed_under_its_narrowest_while_another_has_room() {
        let mut layout = Layout::default();
        layout.set(Column::Genre, 40.0);
        let widths = layout.widths(650.0);
        assert!(near(widths.of(Column::Genre), Some(MIN_WIDTH)));
        assert!((widths.total() - 650.0).abs() < 0.01);
    }

    #[test]
    fn with_no_names_showing_the_numbers_still_fill_the_list() {
        let mut layout = Layout::default();
        for column in Column::ALL.into_iter().filter(|column| column.stretches()) {
            layout.toggle(column);
        }
        for total in [40.0, 200.0, 1072.0] {
            assert!((layout.widths(total).total() - total).abs() < 0.01);
        }
    }

    #[test]
    fn a_column_turned_off_takes_its_width_with_it() {
        let mut layout = Layout::default();
        layout.toggle(Column::Location);
        let widths = layout.widths(1072.0);
        assert_eq!(widths.of(Column::Location), None, "a hidden column was still laid out");
        assert_eq!(widths.iter().count(), Column::ALL.len() - 3);
        assert!((widths.total() - 1072.0).abs() < 0.01, "the row stopped filling the window");

        // And comes back where it was, at the width it had.
        layout.toggle(Column::Location);
        assert_eq!(layout.widths(1072.0).iter().count(), Column::ALL.len() - 2);
    }

    #[test]
    fn a_playlists_order_is_laid_out_first_in_a_playlist_and_nowhere_else() {
        let layout = Layout::default();
        assert_eq!(layout.widths(1072.0).of(Column::Order), None);
        let in_playlist = layout.widths_in_playlist(1072.0);
        assert_eq!(in_playlist.iter().next().map(|(column, _)| column), Some(Column::Order));
        assert!((in_playlist.total() - 1072.0).abs() < 0.01, "the row stopped filling it");
    }

    #[test]
    fn a_layout_from_before_the_playlists_order_gets_it_at_the_front() {
        // What a settings file written before the column existed holds.
        let mut layout = Layout::default();
        layout.columns.retain(|slot| slot.column != Column::Order);
        layout.repair();
        assert_eq!(layout.columns.first().map(|slot| slot.column), Some(Column::Order));
        assert_eq!(layout.columns.len(), Column::ALL.len());
    }

    #[test]
    fn the_order_alone_does_not_count_as_a_column_left_on() {
        // In the collection it is not laid out, so with everything else off
        // the list would be blank there.
        let mut layout = Layout::default();
        for column in Column::ALL {
            if column != Column::Order {
                layout.toggle(column);
            }
        }
        assert!(layout.widths(1072.0).iter().count() >= 1, "the collection was left blank");
    }

    #[test]
    fn dragging_a_boundary_moves_width_from_one_column_to_its_neighbour() {
        // The pair keeps its total, so the columns to the right of the one
        // being dragged stay where they are — otherwise widening the artist
        // column would slide the whole row along under the pointer.
        let mut layout = Layout::default();
        let before = layout.widths(1072.0);
        let artist = before.of(Column::Artist).unwrap();
        let title = before.of(Column::Title).unwrap();

        assert!(layout.drag_edge(&before, 0, 40.0), "the drag did nothing");
        let after = layout.widths(1072.0);
        assert!(near(after.of(Column::Artist), Some(artist + 40.0)));
        assert!(near(after.of(Column::Title), Some(title - 40.0)));
        assert!(near(after.of(Column::Genre), before.of(Column::Genre)), "one beyond it moved");
        assert!((after.total() - 1072.0).abs() < 0.01, "the row stopped filling the window");
    }

    #[test]
    fn a_drag_in_a_window_too_narrow_for_the_columns_still_lands_where_it_is_pulled() {
        // The bug this is here for: with the columns scaled down to fit, a
        // width written straight into the settings gets scaled again on the
        // next frame, and the boundary walks the wrong way while the pointer
        // pulls it the right way. Pulled sixty points, it went eleven back.
        let mut layout = Layout::default();
        let narrow = 780.0;
        let before = layout.widths(narrow);
        let artist = before.of(Column::Artist).unwrap();
        assert!(before.total() < layout.columns.iter().map(|s| s.width).sum::<f32>());

        // To a hundredth of a point rather than exactly: the pull is scaled
        // into the stored width and back, and whether that round trip lands on
        // the same float depends on what the columns happen to add up to.
        // Eleven points back is the bug; a hundredth is a rounding.
        let landed = |widths: &Widths, wanted: f32| {
            let got = widths.of(Column::Artist).unwrap();
            assert!((got - wanted).abs() < 0.01, "the drag did not land: {got} for {wanted}");
        };
        assert!(layout.drag_edge(&before, 0, 30.0));
        let after = layout.widths(narrow);
        landed(&after, artist + 30.0);
        assert!((after.total() - narrow).abs() < 0.01, "the row stopped filling the window");

        // And the one after it, from where the first left off, because a drag
        // is a stream of these rather than one.
        assert!(layout.drag_edge(&after, 0, 30.0));
        landed(&layout.widths(narrow), artist + 60.0);
    }

    #[test]
    fn a_title_beside_a_number_grows_by_what_the_names_after_it_can_spare() {
        // The length is what is next to it, and giving up its own width was
        // all it could do: twenty-odd points, and then the boundary stuck.
        let mut layout = Layout::default();
        let start = layout.widths(1072.0);
        let spare = |column| start.of(column).unwrap() - MIN_WIDTH;
        let title = start.of(Column::Title).unwrap();

        // Past what the genre has, so the location gives the rest.
        let by = spare(Column::Genre) + 50.0;
        assert!(layout.drag_edge(&start, 1, by));
        let after = layout.widths(1072.0);
        assert!(near(after.of(Column::Title), Some(title + by)));
        assert!(near(after.of(Column::Genre), Some(MIN_WIDTH)));
        for column in NUMBERS {
            assert!(near(after.of(column), start.of(column)), "{} gave way", column.name());
        }

        // Further than there is room for gets as far as there is, rather than
        // being refused and leaving a quick drag short of a slow one.
        assert!(layout.drag_edge(&start, 1, 5000.0));
        let all = title + spare(Column::Genre) + spare(Column::Location);
        assert!(near(layout.widths(1072.0).of(Column::Title), Some(all)));

        // And back to where it was picked up puts every column back.
        layout.drag_edge(&start, 1, 0.0);
        for (column, width) in start.iter() {
            assert!(near(layout.widths(1072.0).of(column), Some(width)), "{}", column.name());
        }
    }

    #[test]
    fn a_column_dragged_shut_stops_at_its_narrowest() {
        let mut layout = Layout::default();
        let start = layout.widths(1072.0);
        assert!(layout.drag_edge(&start, 0, -5000.0));
        let after = layout.widths(1072.0);
        assert!(near(after.of(Column::Artist), Some(MIN_WIDTH)));
        assert!((after.total() - 1072.0).abs() < 0.01);
    }

    #[test]
    fn with_no_names_to_its_right_a_boundary_takes_from_the_numbers() {
        let mut layout = Layout::default();
        layout.toggle(Column::Genre);
        layout.toggle(Column::Location);
        let start = layout.widths(1072.0);
        assert!(layout.drag_edge(&start, 1, 10.0));
        let length = start.of(Column::Length).unwrap();
        assert!(near(layout.widths(1072.0).of(Column::Length), Some(length - 10.0)));
    }

    #[test]
    fn settings_from_before_there_was_a_length_get_it_after_the_title_and_whole_numbers() {
        let mut layout = Layout::default();
        layout.columns.retain(|slot| slot.column != Column::Length);
        layout.set(Column::Bpm, 39.5);
        layout.set(Column::Title, 250.0);
        layout.repair();
        let order: Vec<Column> = layout.columns.iter().map(|slot| slot.column).collect();
        assert_eq!(order, Column::ALL);
        let wide = |column| layout.columns.iter().find(|s| s.column == column).unwrap().width;
        assert_eq!(wide(Column::Bpm), Column::Bpm.default_width());
        assert_eq!(wide(Column::Title), 250.0, "a name's width is somebody's choice");

        // Once only: from then on a number's width is as it was dragged.
        layout.set(Column::Bpm, 90.0);
        layout.repair();
        assert_eq!(layout.widths(1072.0).of(Column::Bpm), Some(90.0));
    }

    #[test]
    fn lengths_sort_as_times_with_the_unknown_ones_last() {
        let timed = |id, title: &str, secs| {
            let mut track = track(id, "a", title, 128.0, "8A");
            track.duration_secs = secs;
            track
        };
        let tracks = vec![
            timed(1, "nine", 540.0),
            timed(2, "unknown", 0.0),
            timed(3, "ten", 605.0),
            timed(4, "two", 121.6),
        ];
        let sort = Sort::default().clicked(Column::Length);
        assert_eq!(order(tracks.clone(), sort), ["ten", "nine", "two", "unknown"]);
        let sort = sort.clicked(Column::Length);
        assert_eq!(order(tracks.clone(), sort), ["two", "nine", "ten", "unknown"]);
        let written: Vec<String> =
            tracks.iter().map(|track| written(Column::Length, track)).collect();
        assert_eq!(written, ["9:00", "—", "10:05", "2:02"]);
    }

    #[test]
    fn there_is_no_boundary_after_the_last_column() {
        // What is on its right is the edge of the window, and there is no
        // neighbour to take the width from.
        let mut layout = Layout::default();
        let widths = layout.widths(1072.0);
        assert!(!layout.drag_edge(&widths, Column::ALL.len() - 1, 20.0));
        assert!(!layout.drag_edge(&widths, 40, 20.0));
    }

    #[test]
    fn the_last_column_cannot_be_turned_off() {
        // The menu that turns them back on is on the header, and a header with
        // no columns in it has nothing to right-click.
        let mut layout = Layout::default();
        for column in Column::ALL {
            layout.toggle(column);
        }
        let left: Vec<Column> =
            layout.columns.iter().filter(|s| s.shown).map(|s| s.column).collect();
        assert_eq!(left.len(), 1, "the list was left with {} columns", left.len());
    }

    #[test]
    fn a_layout_from_an_older_settings_file_gains_what_it_never_had() {
        // The case this is really for: a column added to the program after
        // somebody last saved. Without repair it would never appear for them
        // again, and the menu would not list it either.
        let mut layout = Layout::default();
        layout.columns.retain(|slot| slot.column != Column::Stems);
        layout.columns.push(Slot { column: Column::Bpm, width: 0.0, shown: true });
        layout.repair();

        assert_eq!(layout.columns.len(), Column::ALL.len(), "a column was left out or doubled");
        assert!(layout.columns.iter().any(|slot| slot.column == Column::Stems));
        for slot in &layout.columns {
            assert!(slot.width > 0.0, "{} came back at {}", slot.column.name(), slot.width);
        }

        // And a layout with nothing shown goes back to the default rather than
        // drawing a blank rectangle with no menu on it.
        let mut empty = Layout::default();
        for slot in &mut empty.columns {
            slot.shown = false;
        }
        empty.repair();
        assert_eq!(empty, Layout::default());
    }

    fn track(id: u32, artist: &str, title: &str, bpm: f64, key: &str) -> Track {
        let mut track = Track::placeholder(id);
        track.artist = artist.into();
        track.title = title.into();
        track.bpm = bpm;
        track.has_grid = bpm > 0.0;
        track.key = key.into();
        track.energy = 3;
        track
    }

    fn order(mut tracks: Vec<Track>, sort: Sort) -> Vec<String> {
        tracks.sort_by(|a, b| compare(a, b, sort));
        tracks.into_iter().map(|t| t.title).collect()
    }

    #[test]
    fn clicking_a_column_sorts_by_it_and_clicking_again_turns_it_round() {
        let sort = Sort::default();
        assert_eq!(sort.column, Column::Artist);

        let by_title = sort.clicked(Column::Title);
        assert_eq!(by_title.column, Column::Title);
        assert!(!by_title.descending, "names read forwards first");

        assert!(by_title.clicked(Column::Title).descending, "the same column turns round");
        assert!(!by_title.clicked(Column::Title).clicked(Column::Title).descending);
    }

    #[test]
    fn a_measurement_starts_at_the_loud_end() {
        // A tempo or an energy is nearly always wanted highest first: that is
        // the end of a crate a set gets built from.
        assert!(Sort::default().clicked(Column::Bpm).descending);
        assert!(Sort::default().clicked(Column::Energy).descending);
        assert!(!Sort::default().clicked(Column::Location).descending);
    }

    #[test]
    fn text_sorts_without_the_capitals_first() {
        let tracks =
            vec![track(1, "batu", "lower", 128.0, "8A"), track(2, "Alpha", "upper", 128.0, "8A")];
        let sort = Sort { column: Column::Artist, descending: false };
        assert_eq!(order(tracks, sort), vec!["upper", "lower"]);
    }

    #[test]
    fn a_tempo_sorts_as_a_number_rather_than_as_text() {
        let tracks = vec![
            track(1, "a", "ninety", 90.0, "8A"),
            track(2, "b", "one-seventy", 170.0, "8A"),
            track(3, "c", "one-twenty-eight", 128.0, "8A"),
        ];
        let sort = Sort { column: Column::Bpm, descending: false };
        assert_eq!(order(tracks.clone(), sort), vec!["ninety", "one-twenty-eight", "one-seventy"]);

        let sort = Sort { column: Column::Bpm, descending: true };
        assert_eq!(order(tracks, sort), vec!["one-seventy", "one-twenty-eight", "ninety"]);
    }

    #[test]
    fn keys_sort_around_the_wheel_rather_than_alphabetically() {
        // Alphabetically, 10A falls between 1A and 2A, which makes the column
        // useless for the one thing it is read for.
        let tracks = vec![
            track(1, "a", "ten", 128.0, "10A"),
            track(2, "b", "one", 128.0, "1A"),
            track(3, "c", "two", 128.0, "2A"),
            track(4, "d", "one-b", 128.0, "1B"),
        ];
        let sort = Sort { column: Column::Key, descending: false };
        assert_eq!(order(tracks, sort), vec!["one", "one-b", "two", "ten"]);
    }

    #[test]
    fn a_track_with_nothing_in_the_column_sorts_last_either_way() {
        // Reversing a sort must not bury the tracks still to be worked on
        // under everything else — they are usually what is being looked for.
        let mut ungridded = track(3, "c", "no grid", 0.0, "");
        ungridded.has_grid = false;
        let tracks =
            vec![track(1, "a", "slow", 90.0, "8A"), track(2, "b", "fast", 170.0, "8A"), ungridded];

        for descending in [false, true] {
            let sort = Sort { column: Column::Bpm, descending };
            let listed = order(tracks.clone(), sort);
            assert_eq!(listed.last().unwrap(), "no grid", "descending: {descending}");
        }
    }

    #[test]
    fn a_missing_key_sorts_last_too() {
        let tracks = vec![
            track(1, "a", "keyed", 128.0, "8A"),
            track(2, "b", "no key", 128.0, ""),
            track(3, "c", "also keyed", 128.0, "2A"),
        ];
        for descending in [false, true] {
            let sort = Sort { column: Column::Key, descending };
            assert_eq!(order(tracks.clone(), sort).last().unwrap(), "no key");
        }
    }

    #[test]
    fn a_tie_falls_back_to_the_names_so_the_order_is_stable() {
        // Every tempo the same, so only the fallback decides — and it has to
        // decide the same way every time the list is rebuilt.
        let tracks = vec![
            track(1, "Zed", "z", 128.0, "8A"),
            track(2, "Alpha", "a", 128.0, "8A"),
            track(3, "Mid", "m", 128.0, "8A"),
        ];
        let sort = Sort { column: Column::Bpm, descending: false };
        assert_eq!(order(tracks.clone(), sort), vec!["a", "m", "z"]);
        assert_eq!(order(tracks, sort), vec!["a", "m", "z"], "twice the same");
    }

    #[test]
    fn sorting_by_location_groups_a_folder_together() {
        let mut one = track(1, "a", "first", 128.0, "8A");
        let mut two = track(2, "b", "second", 128.0, "8A");
        let mut three = track(3, "c", "third", 128.0, "8A");
        one.path = "/music/Batu/x.flac".into();
        two.path = "/downloads/y.flac".into();
        three.path = "/music/Batu/a.flac".into();

        let sort = Sort { column: Column::Location, descending: false };
        assert_eq!(order(vec![one, two, three], sort), vec!["second", "third", "first"]);
    }

    #[test]
    fn a_location_is_the_whole_path_shortened_at_home() {
        let mut track = Track::placeholder(1);
        let home = std::env::var("HOME").unwrap_or_default();
        if !home.is_empty() {
            track.path = PathBuf::from(format!("{home}/Music/Booth/Batu/Marius.flac"));
            assert_eq!(location_of(&track), "~/Music/Booth/Batu/Marius.flac");
        }

        track.path = "/mnt/usb/Batu/Marius.flac".into();
        assert_eq!(location_of(&track), "/mnt/usb/Batu/Marius.flac");

        // Somebody else's home that begins with the same letters is not ours.
        track.path = PathBuf::from(format!("{home}elsewhere/Marius.flac"));
        assert_eq!(location_of(&track), format!("{home}elsewhere/Marius.flac"));
    }

    #[test]
    fn a_location_always_names_the_file() {
        let mut track = Track::placeholder(1);
        track.path = "Marius.flac".into();
        assert_eq!(location_of(&track), "Marius.flac");

        // Two files in the same folder are two different locations, which is
        // the whole reason the file name is in there.
        let mut other = Track::placeholder(2);
        track.path = "/music/Batu/a.flac".into();
        other.path = "/music/Batu/b.flac".into();
        assert_ne!(location_of(&track), location_of(&other));
    }

    #[test]
    fn a_companion_row_is_labelled_as_one() {
        let mut track = Track::placeholder(1);
        track.title = "Marius".into();
        assert_eq!(track.display_title(), "Marius");
        assert_eq!(track.role.label(), "original");
        track.role = Role::Vocals;
        assert_eq!(track.display_title(), "Marius (vocals)");
        assert_eq!(track.role.label(), "vocals");
    }
}
