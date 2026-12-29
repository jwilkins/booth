//! How big the main window was left, so that it opens that way next time.
//!
//! Kept in Booth's own settings rather than by eframe's `persistence`, which
//! would bring a second settings file with it, and with that file every
//! scroll position, open header and panel size egui happens to remember, some
//! of which `config.rs` already keeps on purpose.

use eframe::egui::ViewportCommand;
use serde::{Deserialize, Serialize};

/// The size Booth opens at until it has been left at another.
pub const OPENING: [f32; 2] = [1240.0, 780.0];

/// The smallest the main window can be made.
pub const SMALLEST: [f32; 2] = [900.0, 560.0];

/// How long the window has to stay as it is before that is worth writing down,
/// in seconds.
///
/// Dragging an edge arrives as a stream of sizes, and maximizing as a new size
/// followed by word that the window is maximized. Waiting for both to stop
/// keeps the first from rewriting the settings on every frame, and the second
/// from being taken for somebody dragging the window that large.
const SETTLED_SECS: f64 = 0.5;

/// The main window, as it was last left.
#[derive(Copy, Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Window {
    /// The size it has when it is neither maximized nor full screen, which is
    /// the size it goes back to when it stops being either.
    pub width: f32,
    pub height: f32,
    pub maximized: bool,
    pub full_screen: bool,
}

impl Default for Window {
    fn default() -> Self {
        Self { width: OPENING[0], height: OPENING[1], maximized: false, full_screen: false }
    }
}

impl Window {
    /// Put right a size edited by hand to something no window can be.
    ///
    /// Only from below. How large is too large depends on the screen it opens
    /// on, and eframe holds the opening size to that.
    pub fn repair(&mut self) {
        self.width = self.width.max(SMALLEST[0]);
        self.height = self.height.max(SMALLEST[1]);
    }

    /// What to ask for when opening the window.
    pub fn viewport(&self) -> eframe::egui::ViewportBuilder {
        eframe::egui::ViewportBuilder::default()
            .with_inner_size([self.width, self.height])
            .with_min_inner_size(SMALLEST)
            .with_maximized(self.maximized)
            .with_fullscreen(self.full_screen)
    }

    /// The window as this frame found it, or `None` where that says nothing
    /// about how somebody wants it.
    pub fn seen(ctx: &eframe::egui::Context) -> Option<Self> {
        // egui's points shrink as its zoom grows (Cmd and +), and the zoom is
        // not kept between runs. A size in zoomed points would open smaller.
        let zoom = ctx.zoom_factor();
        ctx.input(|i| {
            let info = i.viewport();
            if info.minimized == Some(true) {
                return None;
            }
            // Not `inner_rect`: Wayland does not say where a window is, and
            // egui then leaves out how big it is as well.
            let size = i.viewport_rect().size() * zoom;
            Some(Self {
                width: size.x,
                height: size.y,
                // egui asks a Mac this only as the window opens, because asking
                // later can hang (emilk/egui#3494), so the answer goes stale. A
                // zoomed Mac window is kept as the size it is instead.
                maximized: !cfg!(target_os = "macos") && info.maximized == Some(true),
                full_screen: info.fullscreen == Some(true),
            })
        })
    }

    /// Whether these are the same but for the rounding between pixels and
    /// points.
    fn same(&self, other: &Self) -> bool {
        (self.width - other.width).abs() < 1.0
            && (self.height - other.height).abs() < 1.0
            && self.maximized == other.maximized
            && self.full_screen == other.full_screen
    }

    /// Take on how the window is now, keeping the size to go back to where the
    /// present one is only the size of the screen.
    fn take(&mut self, now: Self) {
        self.maximized = now.maximized;
        self.full_screen = now.full_screen;
        if !now.maximized && !now.full_screen {
            self.width = now.width;
            self.height = now.height;
        }
    }
}

/// Watches the window and says when it has been left some other way.
#[derive(Default)]
pub struct Watch {
    /// How it was when it last held still.
    settled: Option<Window>,
    /// How it has been since, and from when.
    moving: Option<(Window, f64)>,
    /// Frames drawn, up to the one `reopen` acts on.
    frames: u8,
}

impl Watch {
    /// What is still to be asked of a window that has just opened for it to be
    /// maximized or full screen as it was left.
    ///
    /// `Window::viewport` asks as the window is made, and on Linux that is not
    /// enough: eframe keeps the window hidden until its first frame is painted,
    /// and a window manager under X11 takes no notice of a hidden window asking
    /// to be maximized. Openbox opened it at its ordinary size. So it is asked
    /// again on the second frame, once, and only where it did not take.
    pub fn reopen(&mut self, now: Window, kept: Window) -> Vec<ViewportCommand> {
        self.frames = self.frames.saturating_add(1);
        if self.frames != 2 {
            return Vec::new();
        }
        let mut ask = Vec::new();
        if kept.maximized && !now.maximized {
            ask.push(ViewportCommand::Maximized(true));
        }
        if kept.full_screen && !now.full_screen {
            ask.push(ViewportCommand::Fullscreen(true));
        }
        ask
    }

    /// Whether the frame `reopen` acts on is still to come.
    pub fn opening(&self) -> bool {
        self.frames < 2
    }

    /// Look at the window on one frame. True when `kept` has changed and wants
    /// saving.
    ///
    /// The first size to hold still is not taken, because nobody chose it: a
    /// window left large on a studio monitor opens smaller on the laptop alone,
    /// and keeping that would lose the large size for when the monitor is back.
    pub fn look(&mut self, now: Window, at: f64, kept: &mut Window) -> bool {
        if self.settled.is_some_and(|settled| settled.same(&now)) {
            self.moving = None;
            return false;
        }
        match self.moving {
            Some((moving, since)) if moving.same(&now) => {
                if at - since < SETTLED_SECS {
                    return false;
                }
            }
            _ => {
                self.moving = Some((now, at));
                return false;
            }
        }
        self.settle(kept)
    }

    /// Stop waiting and take the window as it was last seen, for when Booth is
    /// quit straight after a resize.
    pub fn settle(&mut self, kept: &mut Window) -> bool {
        let Some((now, _)) = self.moving.take() else { return false };
        let opened = self.settled.replace(now).is_none();
        if opened {
            return false;
        }
        kept.take(now);
        true
    }

    /// How long until it is worth looking again, while the window is changing.
    ///
    /// Nothing else would draw a frame once the drag stops, and the size it
    /// stopped at would wait for the next time the mouse moved.
    pub fn look_again(&self) -> Option<std::time::Duration> {
        self.moving.map(|_| std::time::Duration::from_secs_f64(SETTLED_SECS))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sized(width: f32, height: f32) -> Window {
        Window { width, height, ..Window::default() }
    }

    /// A watch on a window that opened at `size` and has held still.
    fn opened(size: Window) -> (Watch, Window) {
        let (mut watch, mut kept) = (Watch::default(), size);
        assert!(!watch.look(size, 0.0, &mut kept));
        assert!(!watch.look(size, 1.0, &mut kept));
        (watch, kept)
    }

    #[test]
    fn a_resize_is_kept_once_it_stops_and_not_while_it_is_going() {
        let (mut watch, mut kept) = opened(Window::default());
        for step in 1..=20 {
            let now = sized(1240.0 + step as f32 * 10.0, 780.0);
            assert!(!watch.look(now, 2.0 + step as f64 * 0.1, &mut kept), "kept mid-drag");
        }
        assert_eq!(kept, Window::default());
        assert!(watch.look_again().is_some(), "nothing would draw the frame that keeps it");
        assert!(watch.look(sized(1440.0, 780.0), 5.0, &mut kept));
        assert_eq!(kept, sized(1440.0, 780.0));
        assert!(watch.look_again().is_none(), "it goes on drawing with nothing to wait for");
        assert!(!watch.look(sized(1440.0, 780.0), 6.0, &mut kept), "saved twice");
    }

    #[test]
    fn a_window_quit_straight_after_a_resize_keeps_the_new_size() {
        let (mut watch, mut kept) = opened(Window::default());
        watch.look(sized(1000.0, 700.0), 2.0, &mut kept);
        assert!(watch.settle(&mut kept));
        assert_eq!(kept, sized(1000.0, 700.0));
        assert!(!watch.settle(&mut kept), "nothing is left to keep");
    }

    #[test]
    fn a_smaller_screen_does_not_lose_the_size_left_on_a_larger_one() {
        let mut kept = sized(2400.0, 1300.0);
        let mut watch = Watch::default();
        for at in 0..5 {
            assert!(!watch.look(sized(1440.0, 850.0), at as f64, &mut kept));
        }
        assert_eq!(kept, sized(2400.0, 1300.0));
    }

    #[test]
    fn a_maximized_or_full_screen_window_keeps_the_size_it_goes_back_to() {
        for (maximized, full_screen) in [(true, false), (false, true)] {
            let (mut watch, mut kept) = opened(sized(1300.0, 800.0));
            let filled = Window { width: 2560.0, height: 1400.0, maximized, full_screen };
            // The size first and the word that it is maximized a frame later.
            watch.look(sized(2560.0, 1400.0), 2.0, &mut kept);
            watch.look(filled, 2.1, &mut kept);
            assert!(watch.look(filled, 3.0, &mut kept));
            assert_eq!(kept, Window { width: 1300.0, height: 800.0, maximized, full_screen });
        }
    }

    #[test]
    fn a_window_left_maximized_is_asked_again_once_it_is_on_the_screen() {
        let kept = Window { maximized: true, ..Window::default() };
        let mut watch = Watch::default();
        assert!(watch.reopen(Window::default(), kept).is_empty(), "asked while still hidden");
        assert!(watch.opening());
        assert_eq!(
            watch.reopen(Window::default(), kept),
            [ViewportCommand::Maximized(true)],
            "it opened at its ordinary size"
        );
        assert!(watch.reopen(Window::default(), kept).is_empty(), "it can never be made smaller");

        let mut watch = Watch::default();
        watch.reopen(kept, kept);
        assert!(watch.reopen(kept, kept).is_empty(), "asked for what it already has");
    }

    #[test]
    fn a_size_no_window_can_be_is_put_right() {
        let mut window = sized(-3.0, 20.0);
        window.repair();
        assert_eq!([window.width, window.height], SMALLEST);
    }

    #[test]
    fn a_zoomed_window_is_measured_in_the_points_it_will_open_in() {
        use eframe::egui;
        let ctx = egui::Context::default();
        ctx.set_zoom_factor(1.25);
        // A new zoom is taken up by the pass after the one it is set in.
        let _ = ctx.run(Default::default(), |_| {});
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1240.0 / 1.25, 780.0 / 1.25),
            )),
            ..Default::default()
        };
        let mut seen = None;
        let _ = ctx.run(input, |ctx| seen = Window::seen(ctx));
        assert!(seen.unwrap().same(&Window::default()), "{seen:?}");
    }
}
