//! One way of asking somebody to choose.
//!
//! Every place that waits on a person to pick used to lay its answers out its
//! own way: radios beside each other in one sheet, a paragraph and a row of
//! buttons under it in the next, a `stored → file` arrow in a third. Each was
//! readable on its own, and together they meant learning the layout again
//! every time a different question came up.
//!
//! This draws all of them the way a diff is drawn. The first line is how
//! things are now, with whatever is worth knowing beside it, and its button is
//! the answer that changes nothing. Every line under it is one answer that
//! would change something, written out as what things would then be, with
//! exactly the parts that differ picked out in colour. Reading down the lines
//! is reading what each answer would do before it is done, which is the
//! promise Booth makes about the library: nothing changes until somebody has
//! seen what will.
//!
//! The sheets these sit in can be dragged out of the way, because the thing a
//! question is about is usually on the screen underneath it.

use super::*;

/// A sheet that waits on somebody: centred to start with, then wherever it is
/// dragged.
///
/// The id is given rather than taken from the title, because several titles
/// carry a count ("3 tracks outside the library") and egui keys a window's
/// position by its id. Keyed by title, answering one of three would throw the
/// sheet back to the middle of the screen as the title became "2 tracks".
pub(super) fn sheet<'a>(
    ctx: &egui::Context,
    id: &str,
    title: impl Into<egui::WidgetText>,
) -> egui::Window<'a> {
    egui::Window::new(title)
        .id(egui::Id::new(("sheet", id)))
        .collapsible(false)
        .movable(true)
        .constrain(true)
        .pivot(egui::Align2::CENTER_CENTER)
        .default_pos(ctx.content_rect().center())
}

/// What a line is, which is what its gutter says: `=` for how things are,
/// `+` for an answer that changes them, as a diff marks its lines.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Mark {
    /// How things are. Its answer changes nothing.
    Now,
    /// An answer that changes something.
    Change,
}

/// A piece of a value, and whether it is what the answer changes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Span {
    pub text: String,
    pub changed: bool,
}

/// One named value on a line: `genre  Deep House`.
#[derive(Clone, Debug)]
pub(super) struct Part {
    name: String,
    spans: Vec<Span>,
    mono: bool,
}

/// One line of a choice.
#[derive(Clone, Debug)]
pub(super) struct Line {
    mark: Mark,
    answer: String,
    hover: String,
    parts: Vec<Part>,
    /// Each with its colour: dim unless the line has a reason to say more.
    context: Vec<(String, Color32)>,
    chosen: Option<bool>,
    enabled: bool,
    primary: bool,
    stacked: bool,
}

impl Line {
    fn new(mark: Mark, answer: impl Into<String>, hover: impl Into<String>) -> Self {
        Self {
            mark,
            answer: answer.into(),
            hover: hover.into(),
            parts: Vec::new(),
            context: Vec::new(),
            chosen: None,
            enabled: true,
            primary: false,
            stacked: false,
        }
    }

    /// The first line: things as they are, and the answer that leaves them so.
    pub fn now(answer: impl Into<String>, hover: impl Into<String>) -> Self {
        Self::new(Mark::Now, answer, hover)
    }

    /// An answer that would change something.
    pub fn change(answer: impl Into<String>, hover: impl Into<String>) -> Self {
        Self::new(Mark::Change, answer, hover)
    }

    /// A value as it is. On a change line, a value the answer leaves alone.
    pub fn same(mut self, name: &str, value: impl Into<String>) -> Self {
        self.parts.push(Part {
            name: name.to_string(),
            spans: vec![Span { text: value.into(), changed: false }],
            mono: false,
        });
        self
    }

    /// A value this answer would set, highlighted word by word where it
    /// differs from what is there now.
    pub fn diff(mut self, name: &str, was: &str, now: &str) -> Self {
        self.parts.push(Part { name: name.to_string(), spans: word_diff(was, now), mono: false });
        self
    }

    /// A value that is all new: nothing like it is there now.
    pub fn added(mut self, name: &str, value: impl Into<String>) -> Self {
        self.parts.push(Part {
            name: name.to_string(),
            spans: vec![Span { text: value.into(), changed: true }],
            mono: false,
        });
        self
    }

    /// A path, in the typeface paths are shown in everywhere else.
    pub fn path(mut self, name: &str, path: &Path) -> Self {
        self.parts.push(Part {
            name: name.to_string(),
            spans: vec![Span { text: home_tilde(path), changed: false }],
            mono: true,
        });
        self
    }

    /// Where a file would be, its differing folders and name picked out
    /// against where it is.
    pub fn path_diff(mut self, name: &str, was: &Path, now: &Path) -> Self {
        self.parts.push(Part {
            name: name.to_string(),
            spans: word_diff(&home_tilde(was), &home_tilde(now)),
            mono: true,
        });
        self
    }

    /// A dim line under the values: the reason, the cost, the source.
    pub fn context(mut self, text: impl Into<String>) -> Self {
        self.context.push((text.into(), theme::dim()));
        self
    }

    /// A context line in a colour of its own, for the one thing on the line
    /// that a glance should catch, as how sure a find is.
    pub fn context_in(mut self, text: impl Into<String>, colour: Color32) -> Self {
        self.context.push((text.into(), colour));
        self
    }

    /// The colour of each context line, for a test to ask about.
    #[cfg(test)]
    pub fn context_colours(&self) -> Vec<Color32> {
        self.context.iter().map(|(_, colour)| *colour).collect()
    }

    /// For a choice that is ticked now and acted on later, as the sync
    /// sheet's clashes are: whether this line is the one picked.
    pub fn chosen(mut self, chosen: bool) -> Self {
        self.chosen = Some(chosen);
        self
    }

    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    /// Each value on a row of its own, for values long enough to wrap: run
    /// together, where one ends and the next begins has to be hunted for.
    pub fn stacked(mut self) -> Self {
        self.stacked = true;
        self
    }

    /// The words this line lights, for a test to ask about.
    #[cfg(test)]
    pub fn lit(&self) -> Vec<String> {
        self.parts
            .iter()
            .flat_map(|p| p.spans.iter())
            .filter(|s| s.changed)
            .map(|s| s.text.clone())
            .collect()
    }

    /// The answer Return gives, filled as the main button is everywhere else.
    pub fn primary(mut self) -> Self {
        self.primary = true;
        self
    }
}

/// Draw the lines, one under the other, and say which answer was pressed.
pub(super) fn lines(ui: &mut Ui, lines: &[Line]) -> Option<usize> {
    // Every answer the same width, so the values start at one edge and the
    // eye can run down them the way it runs down a diff.
    let answered = lines.iter().filter(|line| !line.answer.is_empty());
    let width = answered
        .clone()
        .map(|line| {
            egui::WidgetText::from(RichText::new(&line.answer).strong())
                .into_galley(
                    ui,
                    Some(egui::TextWrapMode::Extend),
                    f32::INFINITY,
                    egui::TextStyle::Button,
                )
                .size()
                .x
        })
        .fold(0.0_f32, f32::max)
        + match answered.count() {
            0 => 0.0,
            _ => ui.spacing().button_padding.x * 2.0,
        };

    let mut pressed = None;
    for (n, line) in lines.iter().enumerate() {
        if draw(ui, line, width) {
            pressed = Some(n);
        }
    }
    pressed
}

fn draw(ui: &mut Ui, line: &Line, width: f32) -> bool {
    let chosen = line.chosen == Some(true);
    let frame = egui::Frame::new()
        .inner_margin(egui::Margin::symmetric(6, 3))
        .corner_radius(3.0)
        .fill(match (chosen, line.mark) {
            (true, _) => theme::booth_2(),
            (false, Mark::Now) => Color32::TRANSPARENT,
            (false, Mark::Change) => tint(theme::go()),
        })
        .stroke(match chosen {
            true => egui::Stroke::new(1.0_f32, theme::amber()),
            false => egui::Stroke::NONE,
        });
    let mut clicked = false;
    frame.show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal_top(|ui| {
            let (gutter, colour) = match line.mark {
                Mark::Now => ("=", theme::dim()),
                Mark::Change => ("+", theme::go()),
            };
            ui.add_sized(
                [12.0, 18.0],
                egui::Label::new(RichText::new(gutter).font(theme::mono(12.0)).color(colour)),
            );

            // A line with no answer of its own is one the sheet acts on all at
            // once, from its footer; it still lines up with the rest.
            if line.answer.is_empty() {
                ui.add_space(width);
            } else {
                clicked = answer(ui, line, width);
            }

            ui.vertical(|ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing.x = 0.0;
                    for (n, part) in line.parts.iter().enumerate() {
                        match (n, line.stacked) {
                            (0, _) => {}
                            (_, true) => ui.end_row(),
                            (_, false) => {
                                ui.label("   ");
                            }
                        }
                        if !part.name.is_empty() {
                            // Non-breaking, so a name of two words ("from now
                            // on") is never split across the wrap.
                            ui.label(
                                RichText::new(format!(
                                    "{}\u{a0} ",
                                    part.name.replace(' ', "\u{a0}")
                                ))
                                .size(theme::SMALL)
                                .color(theme::dim()),
                            );
                        }
                        for span in &part.spans {
                            ui.label(styled(span, part.mono, line.mark));
                        }
                    }
                });
                for (context, colour) in &line.context {
                    ui.label(RichText::new(context).size(theme::SMALL).color(*colour));
                }
            });
        });
    });
    clicked
}

/// The button that gives a line's answer.
fn answer(ui: &mut Ui, line: &Line, width: f32) -> bool {
    let text = RichText::new(&line.answer);
    let button = match (line.chosen, line.primary) {
        (Some(on), _) => egui::Button::selectable(on, text),
        (None, true) => egui::Button::new(text.color(theme::booth()).strong()).fill(theme::amber()),
        (None, false) => egui::Button::new(text),
    };
    ui.add_enabled(line.enabled, button.min_size(egui::vec2(width, 0.0)))
        .on_hover_text(&line.hover)
        .on_disabled_hover_text(&line.hover)
        .clicked()
}

/// How a piece of a value is written on a line of this kind.
///
/// On the first line everything is plain: it is how things are, and nothing
/// on it is being proposed. Under it, what an answer leaves alone is dimmed so
/// that what it changes is what the eye lands on.
fn styled(span: &Span, mono: bool, mark: Mark) -> RichText {
    let text = RichText::new(&span.text);
    let text = match mono {
        true => text.font(theme::mono(10.5)),
        false => text,
    };
    match (mark, span.changed) {
        (Mark::Now, _) => text.color(theme::text()),
        (_, false) => text.color(theme::dim()),
        (Mark::Change, true) => text.color(theme::go()).background_color(tint(theme::go())),
    }
}

/// A colour faint enough to put text on.
fn tint(colour: Color32) -> Color32 {
    colour.gamma_multiply(0.16)
}

/// The text a choice would set, split into what matches the text there now
/// and what does not.
///
/// By word, because that is what a person compares: "Original Mix" against
/// "Extended Mix" should light up one word, not the whole title and not the
/// letters "Ext" and "end". Punctuation and slashes are words of their own so
/// that, in a path, only the folder or the name that differs is lit.
///
/// The longest run the two have in common is kept as matching, which is what
/// a diff does. Past a few hundred words that costs more than it tells, and
/// the whole value is called changed.
pub(super) fn word_diff(was: &str, now: &str) -> Vec<Span> {
    if was == now {
        return vec![Span { text: now.to_string(), changed: false }];
    }
    let old = words(was);
    let new = words(now);
    if old.is_empty() || new.is_empty() || old.len() * new.len() > 250_000 {
        return vec![Span { text: now.to_string(), changed: true }];
    }

    // Longest common subsequence, filled from the end so it can be walked
    // forwards.
    let mut common = vec![vec![0u16; new.len() + 1]; old.len() + 1];
    for i in (0..old.len()).rev() {
        for j in (0..new.len()).rev() {
            common[i][j] = match old[i] == new[j] {
                true => common[i + 1][j + 1] + 1,
                false => common[i + 1][j].max(common[i][j + 1]),
            };
        }
    }
    let mut kept = vec![false; new.len()];
    let (mut i, mut j) = (0, 0);
    while i < old.len() && j < new.len() {
        if old[i] == new[j] {
            kept[j] = true;
            i += 1;
            j += 1;
        } else if common[i + 1][j] >= common[i][j + 1] {
            i += 1;
        } else {
            j += 1;
        }
    }

    // A space between two changed words is part of the change, or "Extended
    // Club Mix" against "Original Mix" lights up as two islands with a gap.
    for n in 1..new.len().saturating_sub(1) {
        if kept[n] && new[n].trim().is_empty() && !kept[n - 1] && !kept[n + 1] {
            kept[n] = false;
        }
    }

    // And a space at either end of a change is not part of it: lit, it reads
    // as a word that was added.
    for n in 0..new.len() {
        if !kept[n] && new[n].trim().is_empty() {
            let edge = n == 0 || n + 1 == new.len() || kept[n - 1] || kept[n + 1];
            if edge {
                kept[n] = true;
            }
        }
    }

    let mut spans: Vec<Span> = Vec::new();
    for (word, kept) in new.iter().zip(kept) {
        match spans.last_mut() {
            Some(last) if last.changed == !kept => last.text.push_str(word),
            _ => spans.push(Span { text: word.to_string(), changed: !kept }),
        }
    }
    spans
}

/// Runs of letters and digits, runs of spaces, and every other character on
/// its own.
fn words(text: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut start = 0;
    let mut chars = text.char_indices().peekable();
    while let Some((at, ch)) = chars.next() {
        let class = |c: char| match c {
            c if c.is_alphanumeric() => 0,
            c if c.is_whitespace() => 1,
            _ => 2,
        };
        let here = class(ch);
        let next = chars.peek().map(|&(_, c)| class(c));
        if here == 2 || next != Some(here) {
            let end = at + ch.len_utf8();
            out.push(&text[start..end]);
            start = end;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lit(spans: &[Span]) -> Vec<&str> {
        spans.iter().filter(|s| s.changed).map(|s| s.text.as_str()).collect()
    }

    #[test]
    fn only_the_word_that_differs_is_lit() {
        let spans = word_diff("Marrow (Original Mix)", "Marrow (Extended Mix)");
        assert_eq!(lit(&spans), ["Extended"]);
        let joined: String = spans.iter().map(|s| s.text.as_str()).collect();
        assert_eq!(joined, "Marrow (Extended Mix)", "nothing is dropped or doubled");
    }

    #[test]
    fn the_same_value_lights_nothing() {
        assert!(lit(&word_diff("Deep House", "Deep House")).is_empty());
    }

    #[test]
    fn a_value_where_there_was_none_is_lit_whole() {
        assert_eq!(lit(&word_diff("", "Dub Techno")), ["Dub Techno"]);
    }

    #[test]
    fn two_changed_words_light_as_one_run_with_the_space_between() {
        assert_eq!(lit(&word_diff("Original Mix", "Extended Club Mix")), ["Extended Club"]);
    }

    #[test]
    fn in_a_path_only_the_folder_that_differs_is_lit() {
        let spans = word_diff("/Volumes/stick/music/Sirens.flac", "/Users/dj/Music/Sirens.flac");
        let lit = lit(&spans);
        assert!(!lit.iter().any(|s| s.contains("Sirens")), "the name is the same: {lit:?}");
        assert!(lit.iter().any(|s| s.contains("Users")), "{lit:?}");
    }

    #[test]
    fn the_answer_on_the_first_line_is_the_one_that_changes_nothing() {
        use egui_kittest::kittest::Queryable;
        use egui_kittest::Harness;

        let mut pressed = None;
        {
            let mut harness = Harness::new_ui(|ui| {
                let shown = [
                    Line::now("Keep mine", "").same("genre", "House"),
                    Line::change("Use this", "").diff("genre", "House", "Deep House"),
                ];
                if let Some(n) = lines(ui, &shown) {
                    pressed = Some(n);
                }
            });
            harness.run();
            harness.get_by_label("Use this").click();
            harness.run();
        }
        assert_eq!(pressed, Some(1));
    }

    #[test]
    fn a_sheet_can_be_dragged_somewhere_else_and_stays_there() {
        use egui_kittest::kittest::Queryable;
        use egui_kittest::Harness;

        let mut harness = Harness::builder().with_size(egui::vec2(800.0, 600.0)).build(|ctx| {
            sheet(ctx, "drag", "A question").show(ctx, |ui| {
                ui.label("body");
            });
        });
        harness.run();
        let before = harness.get_by_label("body").rect().center();
        let title = harness.get_by_label("A question").rect().center();
        // Stepped rather than run: a window being dragged asks to be redrawn
        // every frame, which is what run() is there to complain about.
        harness.drag_at(title);
        harness.step();
        harness.hover_at(title + egui::vec2(-200.0, -150.0));
        harness.step();
        harness.drop_at(title + egui::vec2(-200.0, -150.0));
        for _ in 0..4 {
            harness.step();
        }
        let after = harness.get_by_label("body").rect().center();
        assert!(
            (after - before).length() > 100.0,
            "the sheet should have moved with the drag: {before:?} to {after:?}"
        );
    }
}
