//! The native window around the app: eframe's glue, the title bar's colours and the
//! remembered size. The window handle is only passed on to the core's call that
//! colours the title bar; nothing about it is stored or logged.

use crate::app::App;
use crate::theme::Tokens;
use eframe::egui::{self, Theme, Ui, ViewportInfo};
use raw_window_handle::HasWindowHandle;

/// Colour the title bar like the window, with the window's text colour, so the two
/// read as one surface (Windows 11; elsewhere nothing changes). egui keeps the light
/// or dark caption buttons in step with the theme by itself.
pub fn tint_title_bar(window: &impl HasWindowHandle, t: &Tokens) {
    #[cfg(windows)]
    if let Some(hwnd) = hwnd(window) {
        let rgb = |c: egui::Color32| [c.r(), c.g(), c.b()];
        rvt::hid_windows::set_caption_colors(hwnd, rgb(t.window), rgb(t.text_primary));
    }
    #[cfg(not(windows))]
    let _ = (window, t);
}

#[cfg(windows)]
fn hwnd(window: &impl HasWindowHandle) -> Option<isize> {
    use raw_window_handle::RawWindowHandle;
    match window.window_handle().ok()?.as_raw() {
        RawWindowHandle::Win32(h) => Some(h.hwnd.get()),
        _ => None,
    }
}

/// Settings of the egui context every window of rvt runs with. There is no zoom:
/// egui's Ctrl+= and Ctrl+- would scale the whole window (and the size kept in
/// `gui.txt` with it), and Ctrl+0, its reset, opens a page here.
pub fn configure(ctx: &egui::Context) {
    ctx.options_mut(|o| o.zoom_with_keyboard = false);
}

/// How long a new size must hold before it is written down: a drag of the window's
/// edge passes through many sizes, and only the last one matters.
const SETTLE: f64 = 1.0;

/// A size in whole points.
type Size = (u32, u32);

/// What the size keeper wants after a frame.
#[derive(Debug, PartialEq)]
pub enum SizeStep {
    Nothing,
    /// Look again in this many seconds: a new size is settling.
    Wake(f64),
    /// Write this size down now.
    Save(Size),
}

/// Follows the window's inner size and says when to write it to `gui.txt`: once a new
/// size has held for `SETTLE` seconds, and when the window closes. A maximised,
/// minimised or full-screen window has no size worth keeping: the last normal one is.
pub struct SizeKeeper {
    /// The size that needs no writing: what `gui.txt` holds, or the size the window
    /// opened with (a saved size that the monitor cut down stays in the file).
    saved: Option<Size>,
    /// The last normal size that held (at first, the size the window opened with).
    settled: Option<Size>,
    /// A new normal size and when it was first seen.
    candidate: Option<(Size, f64)>,
}

impl SizeKeeper {
    pub fn new(saved: Option<Size>) -> SizeKeeper {
        SizeKeeper { saved, settled: None, candidate: None }
    }

    /// One frame's look at the window. `size` is the inner size in points, `normal`
    /// whether the window is neither maximised, minimised nor full screen.
    pub fn observe(&mut self, size: Option<egui::Vec2>, normal: bool, now: f64) -> SizeStep {
        let size = size.filter(|s| s.x >= 1.0 && s.y >= 1.0).map(|s| (s.x.round() as u32, s.y.round() as u32));
        match (size, normal) {
            (Some(s), true) if self.settled.is_none() => {
                // Opening is not resizing: only what the user does is written.
                self.settled = Some(s);
                self.saved = Some(s);
            }
            (Some(s), true) if self.settled == Some(s) => self.candidate = None,
            (Some(s), true) => {
                if self.candidate.is_none_or(|(c, _)| c != s) {
                    self.candidate = Some((s, now));
                }
            }
            // On the way to maximised a frame can still say "normal" with the large
            // size: whatever was settling is dropped.
            _ => self.candidate = None,
        }
        let Some((s, since)) = self.candidate else { return SizeStep::Nothing };
        let left = SETTLE - (now - since);
        if left > 0.0 {
            return SizeStep::Wake(left);
        }
        self.candidate = None;
        self.settled = Some(s);
        self.take()
    }

    /// The window closes: the newest normal size, if it is not written yet.
    pub fn on_exit(&mut self) -> SizeStep {
        if let Some((s, _)) = self.candidate.take() {
            self.settled = Some(s);
        }
        self.take()
    }

    fn take(&mut self) -> SizeStep {
        match self.settled {
            Some(s) if self.saved != Some(s) => {
                self.saved = Some(s);
                SizeStep::Save(s)
            }
            _ => SizeStep::Nothing,
        }
    }
}

fn is_normal(v: &ViewportInfo) -> bool {
    v.maximized != Some(true) && v.minimized != Some(true) && v.fullscreen != Some(true)
}

/// eframe glue: one frame of the window, the title bar's colours and the size.
pub struct Window {
    pub app: App,
    size: SizeKeeper,
    /// The theme the title bar was last coloured for.
    tinted: Option<Theme>,
}

impl Window {
    pub fn new(app: App, tinted: Option<Theme>) -> Window {
        let size = SizeKeeper::new(app.prefs.size);
        Window { app, size, tinted }
    }
}

impl eframe::App for Window {
    fn ui(&mut self, ui: &mut Ui, frame: &mut eframe::Frame) {
        self.app.frame(ui);
        let ctx = ui.ctx().clone();
        // After the frame: a theme chosen in it recolours the title bar at once.
        let theme = ctx.theme();
        if self.tinted != Some(theme) {
            tint_title_bar(&*frame, Tokens::for_theme(theme));
            self.tinted = Some(theme);
        }
        // In the window's own points: egui reports them divided by its zoom.
        let zoom = ctx.zoom_factor();
        let (size, normal, now) = ctx.input(|i| (i.viewport().inner_rect.map(|r| r.size() * zoom), is_normal(i.viewport()), i.time));
        match self.size.observe(size, normal, now) {
            SizeStep::Nothing => {}
            SizeStep::Wake(secs) => ctx.request_repaint_after_secs(secs as f32),
            SizeStep::Save(s) => self.app.remember_size(s),
        }
    }

    /// Keep the size, let the worker finish and end with the window: nothing keeps
    /// running.
    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        if let SizeStep::Save(s) = self.size.on_exit() {
            self.app.remember_size(s);
        }
        self.app.shutdown();
    }

    fn clear_color(&self, visuals: &egui::Visuals) -> [f32; 4] {
        visuals.panel_fill.to_normalized_gamma_f32()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::vec2;

    #[test]
    fn a_new_size_is_saved_once_it_has_settled() {
        let mut k = SizeKeeper::new(Some((940, 640)));
        // The size the window opens with is no change.
        assert_eq!(k.observe(Some(vec2(940.0, 640.0)), true, 0.0), SizeStep::Nothing);
        // A drag passes through many sizes; nothing is written while it moves.
        assert_eq!(k.observe(Some(vec2(1000.0, 650.0)), true, 1.0), SizeStep::Wake(SETTLE));
        assert_eq!(k.observe(Some(vec2(1100.4, 700.2)), true, 1.5), SizeStep::Wake(SETTLE));
        assert_eq!(k.observe(Some(vec2(1100.4, 700.2)), true, 2.0), SizeStep::Wake(0.5));
        assert_eq!(k.observe(Some(vec2(1100.4, 700.2)), true, 2.5), SizeStep::Save((1100, 700)));
        // Written once: later frames at the same size write nothing.
        assert_eq!(k.observe(Some(vec2(1100.0, 700.0)), true, 9.0), SizeStep::Nothing);
        assert_eq!(k.on_exit(), SizeStep::Nothing);
    }

    #[test]
    fn the_maximised_size_is_never_kept() {
        let mut k = SizeKeeper::new(None);
        k.observe(Some(vec2(940.0, 640.0)), true, 0.0);
        k.observe(Some(vec2(1000.0, 700.0)), true, 1.0);
        assert_eq!(k.observe(Some(vec2(1000.0, 700.0)), true, 2.0), SizeStep::Save((1000, 700)));
        // One frame with the large size before the window says it is maximised.
        k.observe(Some(vec2(1920.0, 1040.0)), true, 3.0);
        for i in 0..5 {
            assert_eq!(k.observe(Some(vec2(1920.0, 1040.0)), false, 3.1 + f64::from(i)), SizeStep::Nothing);
        }
        assert_eq!(k.on_exit(), SizeStep::Nothing, "the last normal size is already saved");
        // Minimised: no size at all.
        assert_eq!(k.observe(None, false, 10.0), SizeStep::Nothing);
        assert_eq!(k.observe(Some(vec2(0.0, 0.0)), true, 11.0), SizeStep::Nothing);
    }

    #[test]
    fn closing_right_after_a_resize_keeps_it() {
        let mut k = SizeKeeper::new(Some((940, 640)));
        k.observe(Some(vec2(940.0, 640.0)), true, 0.0);
        k.observe(Some(vec2(1200.0, 800.0)), true, 1.0);
        assert_eq!(k.on_exit(), SizeStep::Save((1200, 800)));
        // Nothing resized: nothing written, not even on the first run.
        let mut k = SizeKeeper::new(None);
        k.observe(Some(vec2(940.0, 640.0)), true, 0.0);
        assert_eq!(k.on_exit(), SizeStep::Nothing);
    }
}
