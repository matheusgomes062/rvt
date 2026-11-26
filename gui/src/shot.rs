//! `--demo --screenshot FILE.png`: render one state at 940 x 640 (or `--size`), scale 1
//! (or `--scale`), to a PNG.
//! No window is created: egui runs headless and `render` rasterises its output, so
//! nothing takes focus or covers the screen. The worker runs synchronously against
//! the fake mouse, through the same code paths as the window.
//!
//! The shell's states live here; a page module lists its own (`SHOT_STATES`), so page
//! work never has to touch this file.

use crate::app::{App, ApplyState, Conn, Page};
use crate::i18n::Lang;
use crate::prefs::{Prefs, ThemePref};
use crate::render::{Canvas, Textures};
use crate::theme::{self, Tokens};
use crate::worker::{Cmd, Ev, FailKind, Failure, Op, Worker};
use crate::{
    about_ui, backup_ui, buttons_ui, demo, dpi_ui, fonts, gallery, macro_ui, pair_ui, performance_ui, power_ui, preferences_ui,
    profiles_ui, sensor_ui,
};
use eframe::egui::{self, Pos2, RawInput, Rect, Theme, ViewportId, vec2};
use std::path::PathBuf;
use std::sync::mpsc;
use std::time::Duration;

/// What to draw: a page of the window, or a sheet of the design-system gallery
/// (screenshot only, not reachable from the window).
pub enum Target {
    Page(Page),
    Gallery(gallery::Sheet),
}

pub struct ShotArgs {
    pub out: PathBuf,
    pub target: Target,
    pub theme: Theme,
    pub lang: Lang,
    pub state: String,
    /// Width and height in points (the window's inner size).
    pub size: (usize, usize),
    /// After rendering: keep only this rectangle (x, y, w, h, in pixels) ...
    pub crop: Option<[usize; 4]>,
    /// ... and enlarge it this many times, pixel for pixel, to inspect details.
    pub zoom: usize,
    /// Pixels per point, as at a Windows display scaling of 125 % (1.25) or 150 %.
    pub scale: f32,
}

/// The default size: the window's default inner size.
pub const SIZE: (usize, usize) = (theme::WINDOW_SIZE.x as usize, theme::WINDOW_SIZE.y as usize);

/// Parse `WxH`.
pub fn size_from(s: &str) -> Option<(usize, usize)> {
    let (w, h) = s.split_once('x')?;
    let (w, h) = (w.parse().ok()?, h.parse().ok()?);
    (w >= 64 && h >= 64 && w <= 4096 && h <= 4096).then_some((w, h))
}

/// Parse `X,Y,W,H`.
pub fn crop_from(s: &str) -> Option<[usize; 4]> {
    let v: Vec<usize> = s.split(',').map(|p| p.trim().parse().ok()).collect::<Option<_>>()?;
    let r: [usize; 4] = v.try_into().ok()?;
    (r[2] > 0 && r[3] > 0).then_some(r)
}

/// A screenshot state that belongs to a page module.
pub struct PageState {
    pub name: &'static str,
    /// The idle test renders it. False for a state that animates on purpose while it
    /// lasts (a spinner, the pairing's seconds). Only the idle test reads it.
    #[cfg_attr(not(test), allow(dead_code))]
    pub idle: bool,
    /// Runs after the window connected to the fake mouse and read its lists.
    pub setup: fn(&mut Setup),
}

/// What a state's setup can reach: the window, the fake mouse's worker (it runs each
/// command synchronously) and the screenshot's language.
pub struct Setup<'a> {
    pub app: &'a mut App,
    pub worker: &'a mut Worker,
    pub lang: Lang,
    rx: &'a mpsc::Receiver<Ev>,
}

impl Setup<'_> {
    /// Hand what the worker reported to the window.
    pub fn feed(&mut self) {
        for e in self.rx.try_iter() {
            self.app.on_event(e);
        }
    }
}

/// Every page module's own states, in sidebar order (`pair_ui` holds the Receiver page
/// and the pairing sheet). Each page module has its list, empty or not, so adding a
/// state never touches this file.
const PAGE_STATES: [&[PageState]; 11] = [
    dpi_ui::SHOT_STATES,
    performance_ui::SHOT_STATES,
    sensor_ui::SHOT_STATES,
    buttons_ui::SHOT_STATES,
    macro_ui::SHOT_STATES,
    power_ui::SHOT_STATES,
    profiles_ui::SHOT_STATES,
    backup_ui::SHOT_STATES,
    pair_ui::SHOT_STATES,
    preferences_ui::SHOT_STATES,
    about_ui::SHOT_STATES,
];

/// The shell's states, on any page: (name, idle).
const SHELL_STATES: [(&str, bool); 16] = [
    ("normal", true),
    ("pending", true),
    ("applying", false),
    ("saved", true),
    ("mismatch", true),
    ("scrolled", true),
    ("close-confirm", true),
    ("searching", true),
    ("notfound", true),
    ("notfound-pending", true),
    ("several", true),
    ("asleep", true),
    ("failed", true),
    ("stopped", true),
    ("vendor-failed", true),
    ("task", false),
];

fn page_state(name: &str) -> Option<&'static PageState> {
    PAGE_STATES.iter().flat_map(|l| l.iter()).find(|s| s.name == name)
}

/// A state `--state` accepts.
pub fn state_known(name: &str) -> bool {
    SHELL_STATES.iter().any(|(n, _)| *n == name) || page_state(name).is_some()
}

/// Every state's name, for the error message.
pub fn state_names() -> Vec<&'static str> {
    SHELL_STATES.iter().map(|(n, _)| *n).chain(PAGE_STATES.iter().flat_map(|l| l.iter()).map(|s| s.name)).collect()
}

pub fn page_from(name: &str) -> Option<Page> {
    Some(match name {
        "dpi" => Page::Dpi,
        "performance" => Page::Performance,
        "sensor" => Page::Sensor,
        "buttons" => Page::Buttons,
        "macros" => Page::Macros,
        "power" => Page::Power,
        "profiles" => Page::Profiles,
        "backup" => Page::Backup,
        "receiver" => Page::Receiver,
        "preferences" => Page::Preferences,
        "about" => Page::About,
        _ => return None,
    })
}

/// A few edits that touch several pages, so "pending" shows on any of them.
pub fn preload_edits(app: &mut App) {
    let (Some(d), Some(p)) = (app.draft.as_mut(), app.profile.as_ref()) else { return };
    d.set_dpi_x(1, 1000);
    d.set_polling(4000, p);
    d.sleep_min = 10;
    app.recompute_pending();
}

fn context(theme_: Theme) -> egui::Context {
    let ctx = egui::Context::default();
    fonts::install(&ctx);
    crate::window::configure(&ctx);
    theme::apply(&ctx, &theme::DARK);
    theme::apply(&ctx, &theme::LIGHT);
    ctx.set_theme(theme_);
    ctx
}

pub fn run(a: &ShotArgs) -> Result<(), String> {
    let ctx = context(a.theme);
    match &a.target {
        Target::Page(page) => {
            let (mut app, _channels) = prepare(a.lang, a.theme, *page, &a.state);
            render(&ctx, a, |ui| app.draw(ui))
        }
        Target::Gallery(sheet) => {
            let sheet = *sheet;
            render(&ctx, a, |ui| gallery::draw(ui, sheet, a.lang))
        }
    }
}

/// The window's two channel ends that nobody reads: kept alive while it draws.
type Channels = (mpsc::Receiver<Cmd>, mpsc::Sender<Ev>);

/// A failure as the worker reports it when it cannot reach the mouse.
fn connect_failed(app: &mut App, kind: FailKind, message: &str) {
    app.on_event(Ev::Failed(Failure { op: Op::Connect, kind, message: message.into(), offset: None }));
}

/// The window in the state `state` names, filled by the fake mouse.
fn prepare(lang: Lang, theme_: Theme, page: Page, state: &str) -> (App, Channels) {
    let prefs = Prefs { lang: Some(lang), theme: if theme_ == Theme::Dark { ThemePref::Dark } else { ThemePref::Light }, size: None };
    let mut app = App::new(lang, prefs, true, None);
    app.save_prefs = false;
    app.page = page;
    // The worker runs synchronously below; the window still needs a live channel to
    // show its controls as they are with a worker. What it sends is dropped.
    let (cmd_tx, cmd_rx) = mpsc::channel();
    let (ev_tx, ev_rx) = mpsc::channel();
    app.connect_worker(cmd_tx, ev_rx);

    let (tx, rx) = mpsc::channel();
    let asleep = state == "asleep";
    let mismatch = state == "mismatch";
    let mut worker = demo::worker(
        move |f| {
            if asleep {
                f.asleep = Some(u32::MAX);
            }
            if mismatch {
                f.ignore_writes = true;
            }
        },
        Box::new(move |e| {
            let _ = tx.send(e);
        }),
    );
    worker.commit_interval = Some(Duration::from_millis(1));
    worker.pauses = Some(rvt::device::Pauses::NONE);
    worker.utc_offset_lookup = crate::prefs::utc_offset_minutes;
    let mut s = Setup { app: &mut app, worker: &mut worker, lang, rx: &rx };

    // States without a mouse never connect.
    if !matches!(state, "notfound" | "searching" | "several" | "failed" | "stopped" | "vendor-failed") {
        s.worker.handle(Cmd::Connect);
        if !asleep {
            s.worker.poll_status(Duration::ZERO);
            s.worker.handle(Cmd::ListBackups);
            s.worker.handle(Cmd::ListProfiles);
            s.worker.handle(Cmd::ListMacros);
            s.worker.handle(Cmd::ReceiverStatus);
        }
        s.feed();
    }
    match state {
        "notfound" => connect_failed(s.app, FailKind::NotFound, ""),
        "several" => connect_failed(s.app, FailKind::Several, ""),
        "failed" => connect_failed(s.app, FailKind::Io, "HID read failed: the device is not connected (os error 1167)"),
        "stopped" => s.app.conn = Conn::Stopped("the worker thread stopped".into()),
        // The worker found the vendor app while no mouse answered.
        "vendor-failed" => {
            connect_failed(s.app, FailKind::Io, "HID read failed: the device is not connected (os error 1167)");
            s.app.vendor_app = true;
        }
        "notfound-pending" => {
            preload_edits(s.app);
            connect_failed(s.app, FailKind::NotFound, "");
        }
        "scrolled" => s.app.shot_scroll = Some(300.0),
        "pending" => preload_edits(s.app),
        "close-confirm" => {
            preload_edits(s.app);
            s.app.close_ask = true;
        }
        "applying" => {
            preload_edits(s.app);
            let total = s.app.pending().len() + 1;
            s.app.apply = ApplyState::Running { total, done: 2, backup: true, waiting: false };
        }
        "task" => s.app.task = Some(crate::app::Task::Profile(crate::worker::ProfileOp::Create)),
        "saved" | "mismatch" => {
            preload_edits(s.app);
            s.app.apply_now(); // no channel here: run the same command on the worker directly
            let profile = s.app.active_profile().unwrap_or(0);
            let settings = s.app.pending().to_vec();
            s.worker.handle(Cmd::Apply { profile, settings });
            s.feed();
        }
        other => {
            if let Some(p) = page_state(other) {
                (p.setup)(&mut s);
            }
        }
    }
    (app, (cmd_rx, ev_tx))
}

/// Frame `i` of a headless run: no input but the passing time, 1/30 s per frame.
fn pass(ctx: &egui::Context, size: (usize, usize), scale: f32, i: u32, draw: &mut impl FnMut(&mut egui::Ui)) -> egui::FullOutput {
    ctx.run_ui(raw_input(size, scale, f64::from(i) / 30.0), draw)
}

fn raw_input((w, h): (usize, usize), scale: f32, time: f64) -> RawInput {
    let mut input = RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(w as f32, h as f32))),
        time: Some(time),
        predicted_dt: 1.0 / 30.0,
        max_texture_side: Some(8192),
        focused: true,
        ..Default::default()
    };
    input.viewports.entry(ViewportId::ROOT).or_default().native_pixels_per_point = Some(scale);
    input
}

fn asks_no_repaint(output: &egui::FullOutput) -> bool {
    output.viewport_output.get(&ViewportId::ROOT).is_none_or(|v| v.repaint_delay == Duration::MAX)
}

/// Frames 1/30 s apart until nothing animates any more (a spinner never settles, so
/// at most two seconds), then the last one is rasterised.
fn render(ctx: &egui::Context, a: &ShotArgs, mut draw: impl FnMut(&mut egui::Ui)) -> Result<(), String> {
    let (w, h) = a.size;
    let mut textures = Textures::default();
    let mut last = None;
    for i in 0..60 {
        let mut output = pass(ctx, a.size, a.scale, i, &mut draw);
        textures.update(&output.textures_delta);
        output.textures_delta.clear();
        let settled = asks_no_repaint(&output);
        last = Some(output);
        // The first passes lay out text and fill the font atlas.
        if i >= 3 && settled {
            break;
        }
    }
    let output = last.ok_or("no frame")?;
    let prims = ctx.tessellate(output.shapes, output.pixels_per_point);
    let t: &Tokens = Tokens::for_theme(ctx.theme());
    let px = |points: usize| (points as f32 * a.scale).round() as usize;
    let mut canvas = Canvas::new(px(w), px(h), t.window);
    canvas.draw(&prims, &textures, output.pixels_per_point);
    if let Some(r) = a.crop {
        canvas = canvas.crop(r);
    }
    if a.zoom > 1 {
        canvas = canvas.zoom(a.zoom);
    }
    canvas.write_png(&a.out)
}

/// Tests of the shell, and the headless harness page modules test their pages with.
#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::app::{BarAction, Dialog, LeaveTo};
    use crate::i18n::S;
    use crate::widgets::BarLead;
    use eframe::egui::{Event, Id, Key, Modifiers, ViewportCommand, ViewportEvent, accesskit};
    pub(crate) use eframe::egui::accesskit::Role;

    /// An idle window repaints zero times: with no input, every page and state settles
    /// within 0.4 s (the longest animation is 0.18 s) and from then on egui asks for no
    /// repaint in any pass (spec section 7). The saved message first waits out its
    /// hold, with one scheduled repaint at its end.
    #[test]
    fn an_idle_window_asks_for_no_repaint() {
        const SETTLE: f64 = 0.4;
        let pages = ["dpi", "performance", "sensor", "buttons", "macros", "power", "profiles", "backup", "receiver", "preferences", "about"];
        let mut cases: Vec<(&str, &str)> = pages.iter().flat_map(|p| ["normal", "pending"].map(|s| (*p, s))).collect();
        // The pages that need no mouse, without one.
        cases.extend([("preferences", "notfound"), ("about", "notfound")]);
        cases.extend(SHELL_STATES.iter().filter(|(n, idle)| *idle && !matches!(*n, "normal" | "pending")).map(|(n, _)| ("dpi", *n)));
        cases.extend(PAGE_STATES.iter().flat_map(|l| l.iter()).filter(|s| s.idle).map(|s| ("dpi", s.name)));
        for (name, state) in cases {
            let page = page_from(name).expect("a page");
            let settled = if state == "saved" { f64::from(theme::motion::HOLD) + SETTLE } else { SETTLE };
            let first = (settled * 30.0).ceil() as u32;
            for th in [Theme::Light, Theme::Dark] {
                let ctx = context(th);
                let (mut app, _channels) = prepare(Lang::Pt, th, page, state);
                for i in 0..first + 30 {
                    let mut out = pass(&ctx, SIZE, 1.0, i, &mut |ui| app.draw(ui));
                    out.textures_delta.clear();
                    assert!(i < first || asks_no_repaint(&out), "{name} {state} ({th:?}) asks for a repaint in pass {i}");
                }
            }
        }
    }

    /// The real window driven headless with synthetic input, one pass at a time.
    pub(crate) struct Harness {
        pub(crate) ctx: egui::Context,
        pub(crate) app: App,
        channels: Channels,
        time: f64,
    }

    impl Harness {
        pub(crate) fn new(page: &str, state: &str) -> Harness {
            let ctx = context(Theme::Light);
            let (app, channels) = prepare(Lang::Pt, Theme::Light, page_from(page).expect("a page"), state);
            let mut h = Harness { ctx, app, channels, time: 0.0 };
            // Let the first passes lay out and the fades settle.
            for _ in 0..12 {
                h.step(vec![]);
            }
            h
        }

        fn run(&mut self, input: RawInput) -> egui::FullOutput {
            let app = &mut self.app;
            let mut out = self.ctx.run_ui(input, |ui| app.frame(ui));
            out.textures_delta.clear();
            self.time += 1.0 / 30.0;
            out
        }

        pub(crate) fn step(&mut self, events: Vec<Event>) -> egui::FullOutput {
            let mut input = raw_input(SIZE, 1.0, self.time);
            input.events = events;
            self.run(input)
        }

        pub(crate) fn key(&mut self, key: Key, modifiers: Modifiers) -> egui::FullOutput {
            let out = self.step(vec![Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers }]);
            self.step(vec![Event::Key { key, physical_key: None, pressed: false, repeat: false, modifiers }]);
            out
        }

        /// The window's close button.
        fn close(&mut self) -> Vec<ViewportCommand> {
            let mut input = raw_input(SIZE, 1.0, self.time);
            input.viewports.entry(ViewportId::ROOT).or_default().events.push(ViewportEvent::Close);
            let out = self.run(input);
            out.viewport_output.get(&ViewportId::ROOT).map(|v| v.commands.clone()).unwrap_or_default()
        }

        pub(crate) fn focused(&self) -> Option<Id> {
            self.ctx.memory(|m| m.focused())
        }

        /// The name the screen reader gives the focused widget.
        pub(crate) fn focused_name(&mut self) -> Option<String> {
            let id = self.focused()?.accesskit_id();
            self.nodes().into_iter().find(|n| n.id == id).map(|n| n.name)
        }

        /// Tab until the widget named `name` has the focus.
        pub(crate) fn tab_to(&mut self, name: &str) {
            for _ in 0..80 {
                self.key(Key::Tab, Modifiers::NONE);
                if self.focused_name().as_deref() == Some(name) {
                    return;
                }
            }
            panic!("Tab never reached {name:?}");
        }

        /// The colour each of `texts` is painted in, in one pass (from its galley).
        pub(crate) fn text_colors(&mut self, texts: &[&str]) -> Vec<Option<egui::Color32>> {
            fn walk(s: &egui::Shape, text: &str) -> Option<egui::Color32> {
                match s {
                    egui::Shape::Vec(v) => v.iter().find_map(|s| walk(s, text)),
                    egui::Shape::Text(t) if t.galley.text() == text => t.galley.job.sections.first().map(|s| s.format.color),
                    _ => None,
                }
            }
            let out = self.step(vec![]);
            texts.iter().map(|text| out.shapes.iter().find_map(|c| walk(&c.shape, text))).collect()
        }

        /// Where the focused widget is: the sidebar, the page or the floating bar.
        fn region(&self) -> Option<&'static str> {
            let r = self.ctx.read_response(self.focused()?)?.rect;
            let screen = theme::WINDOW_SIZE.y;
            Some(if r.right() <= theme::SIDEBAR_WIDTH {
                "sidebar"
            } else if r.top() >= screen - theme::BAR_MARGIN - theme::BAR_HEIGHT {
                "bar"
            } else {
                "page"
            })
        }

        /// The commands the window sent to the worker since the last call.
        pub(crate) fn sent(&self) -> Vec<Cmd> {
            self.channels.0.try_iter().collect()
        }

        /// What a screen reader is told about the window after one more pass: every
        /// node's role, name, whether it takes input and whether it is chosen or on.
        pub(crate) fn nodes(&mut self) -> Vec<A11yNode> {
            self.ctx.enable_accesskit();
            let out = self.step(vec![]);
            let Some(update) = out.platform_output.accesskit_update else { return Vec::new() };
            update
                .nodes
                .into_iter()
                .map(|(id, n)| A11yNode {
                    id,
                    role: n.role(),
                    // A label's text is its value; every other node has a name.
                    name: n.label().or(n.value()).unwrap_or_default().to_string(),
                    enabled: !n.is_disabled(),
                    selected: n.toggled().map(|t| t == accesskit::Toggled::True),
                    tab_selected: n.is_selected(),
                    expanded: n.is_expanded(),
                })
                .collect()
        }

        /// The node with this role and name, if the window shows one.
        pub(crate) fn find(&mut self, role: Role, name: &str) -> Option<A11yNode> {
            self.nodes().into_iter().find(|n| n.role == role && n.name == name)
        }

        /// Click a node the way a screen reader does (the same path as a mouse click).
        pub(crate) fn click(&mut self, node: &A11yNode) {
            let request = accesskit::ActionRequest { action: accesskit::Action::Click, target_node: node.id, target_tree: accesskit::TreeId::ROOT, data: None };
            self.step(vec![Event::AccessKitActionRequest(request)]);
            self.step(vec![]);
        }
    }

    /// One node of the accessibility tree (`Harness::nodes`).
    #[derive(Clone, Debug)]
    pub(crate) struct A11yNode {
        pub(crate) id: accesskit::NodeId,
        pub(crate) role: Role,
        pub(crate) name: String,
        pub(crate) enabled: bool,
        /// Chosen (a radio button) or on (a switch); `None` for nodes without a state.
        pub(crate) selected: Option<bool>,
        /// The chosen tab: selected, as UIA reads it (not toggled).
        pub(crate) tab_selected: Option<bool>,
        /// Open or closed (a disclosure).
        pub(crate) expanded: Option<bool>,
    }

    fn ctrl() -> Modifiers {
        Modifiers::COMMAND
    }

    /// A page shorter than the window lets go of a screenshot's forced scroll, so it
    /// draws from the top instead of an empty pane.
    #[test]
    fn a_short_page_drops_the_forced_scroll() {
        let h = Harness::new("macros", "scrolled");
        assert!(h.app.shot_scroll.is_none());
    }

    /// Tab goes through the sidebar (the refresh button, then the page list as one
    /// stop), then the page, then the floating bar, and never back.
    #[test]
    fn tab_order_follows_the_screen() {
        let mut h = Harness::new("dpi", "pending");
        let mut seen: Vec<&str> = Vec::new();
        let mut first = None;
        for _ in 0..120 {
            h.key(Key::Tab, Modifiers::NONE);
            let id = h.focused().expect("something has focus");
            if first == Some(id) {
                break;
            }
            first.get_or_insert(id);
            let region = h.region().expect("the focused widget was drawn");
            if seen.last() != Some(&region) {
                seen.push(region);
            }
        }
        assert_eq!(seen, ["sidebar", "page", "bar"]);
        // The sidebar takes two stops: the refresh button and the page list.
        let mut h = Harness::new("dpi", "pending");
        h.key(Key::Tab, Modifiers::NONE);
        h.key(Key::Tab, Modifiers::NONE);
        assert_eq!(h.region(), Some("sidebar"));
        h.key(Key::Tab, Modifiers::NONE);
        assert_eq!(h.region(), Some("page"));
    }

    /// In the page list Up and Down move between pages (Home and End to the ends), and
    /// the focus stays on the list.
    #[test]
    fn arrows_move_through_the_page_list() {
        let mut h = Harness::new("dpi", "normal");
        h.key(Key::Tab, Modifiers::NONE);
        h.key(Key::Tab, Modifiers::NONE);
        assert_eq!(h.region(), Some("sidebar"));
        for (key, want) in [
            (Key::ArrowDown, Page::Performance),
            (Key::ArrowDown, Page::Sensor),
            (Key::ArrowUp, Page::Performance),
            (Key::End, Page::About),
            (Key::ArrowDown, Page::About),
            (Key::Home, Page::Dpi),
            (Key::ArrowUp, Page::Dpi),
        ] {
            h.key(key, Modifiers::NONE);
            h.step(vec![]);
            assert_eq!(h.app.page, want, "{key:?}");
            assert_eq!(h.region(), Some("sidebar"), "{key:?} keeps the focus in the list");
        }
        // Tab leaves the list for the page.
        h.key(Key::Tab, Modifiers::NONE);
        assert_eq!(h.region(), Some("page"));
    }

    /// Ctrl+1 … Ctrl+9 and Ctrl+0 open the pages in sidebar order, F5 refreshes and
    /// Ctrl+S applies.
    #[test]
    fn shortcuts_open_pages_refresh_and_apply() {
        let mut h = Harness::new("dpi", "pending");
        for (key, page) in [(Key::Num2, Page::Performance), (Key::Num9, Page::Receiver), (Key::Num0, Page::Preferences), (Key::Num1, Page::Dpi)] {
            h.key(key, ctrl());
            assert_eq!(h.app.page, page, "{key:?}");
        }
        h.sent();
        h.key(Key::F5, Modifiers::NONE);
        assert!(h.sent().iter().any(|c| matches!(c, Cmd::Refresh)), "F5 reads the mouse again");
        h.key(Key::S, ctrl());
        assert!(h.sent().iter().any(|c| matches!(c, Cmd::Apply { .. })), "Ctrl+S applies");
        assert!(h.app.busy());
    }

    /// Ctrl+S on the Macros page with unsaved macro edits saves the macro; a page
    /// change from there still asks first.
    #[test]
    fn ctrl_s_saves_the_open_macro_and_ctrl_digit_takes_the_guarded_path() {
        let mut h = Harness::new("macros", "macro-unsaved");
        assert!(h.app.macro_ed.dirty());
        h.key(Key::Num1, ctrl());
        assert_eq!(h.app.page, Page::Macros);
        assert_eq!(h.app.dialog, Some(Dialog::LeaveMacro { to: LeaveTo::Page(Page::Dpi) }));
        h.app.dialog = None;
        h.sent();
        h.key(Key::S, ctrl());
        assert!(h.sent().iter().any(|c| matches!(c, Cmd::SaveMacro { .. })), "Ctrl+S saves the macro");
    }

    /// No shortcut acts while a sheet is open, a text field has focus, a key is being
    /// listened for or a macro is being recorded.
    #[test]
    fn shortcuts_wait_while_something_else_has_the_keys() {
        let blockers: [(&str, fn(&mut Harness)); 4] = [
            ("sheet", |h| h.app.dialog = Some(Dialog::DeleteMacro { n: 0 })),
            ("text field", |h| {
                let id = Id::NULL.with(("macro-name", h.app.macro_ed.selected));
                h.ctx.memory_mut(|m| m.request_focus(id));
                h.step(vec![]);
                assert!(h.ctx.text_edit_focused(), "the macro's name field has focus");
            }),
            ("key listening", |h| h.app.macro_ed.key_listening = true),
            ("recording", |h| h.app.macro_ed.recording = Some(macro_ui::Recording { last: None, full: false, from: 0 })),
        ];
        for (what, block) in blockers {
            let mut h = Harness::new("macros", "macro-unsaved");
            block(&mut h);
            h.step(vec![]);
            h.sent();
            for (key, m) in [(Key::Num1, ctrl()), (Key::Num0, ctrl()), (Key::F5, Modifiers::NONE), (Key::S, ctrl())] {
                h.key(key, m);
                assert_eq!(h.app.page, Page::Macros, "{what}: {key:?} changed the page");
                assert!(h.sent().is_empty(), "{what}: {key:?} sent a command");
            }
        }
    }

    /// Closing with unsaved edits asks first; Esc and Enter keep the window, the
    /// destructive button closes it. With nothing pending it closes at once.
    #[test]
    fn closing_with_unsaved_edits_asks_first() {
        let mut h = Harness::new("dpi", "pending");
        assert!(h.close().contains(&ViewportCommand::CancelClose));
        assert!(h.app.close_ask);
        h.step(vec![]);
        h.key(Key::Escape, Modifiers::NONE);
        assert!(!h.app.close_ask, "Esc cancels");
        assert!(h.close().contains(&ViewportCommand::CancelClose));
        h.step(vec![]);
        // Cancel has the focus; Enter answers it and never confirms.
        let out = h.key(Key::Enter, Modifiers::NONE);
        assert!(!h.app.close_ask, "Enter cancels");
        assert!(!out.viewport_output[&ViewportId::ROOT].commands.contains(&ViewportCommand::Close));
        assert!(!h.app.pending().is_empty(), "nothing was lost");
        // Tab goes left to right, as on screen: from Cancel to the destructive button,
        // which Space presses.
        assert!(h.close().contains(&ViewportCommand::CancelClose));
        h.step(vec![]);
        assert_eq!(h.focused_name().as_deref(), Some("Cancelar"));
        h.key(Key::Tab, Modifiers::NONE);
        assert_eq!(h.focused_name().as_deref(), Some("Fechar sem aplicar"));
        let out = h.key(Key::Space, Modifiers::NONE);
        assert!(out.viewport_output[&ViewportId::ROOT].commands.contains(&ViewportCommand::Close));
        assert!(!h.close().contains(&ViewportCommand::CancelClose), "the confirmed close goes through");
        // Nothing pending: no question.
        let mut h = Harness::new("dpi", "normal");
        assert!(h.close().is_empty());
        assert!(!h.app.close_ask);
    }

    /// The floating bar in each situation: what leads it, and which actions it offers.
    #[test]
    fn the_floating_bar_says_what_is_going_on() {
        let bar = |page: &str, state: &str, tweak: fn(&mut App)| {
            let (mut app, _c) = prepare(Lang::Pt, Theme::Light, page_from(page).expect("a page"), state);
            tweak(&mut app);
            app.recompute_pending();
            app.bar_state().map(|b| (b.lead, b.actions.iter().map(|(a, on)| (*a, *on)).collect::<Vec<_>>(), b.progress.is_some()))
        };
        let none: fn(&mut App) = |_| {};
        assert_eq!(bar("dpi", "normal", none), None, "in sync: hidden");
        assert_eq!(bar("dpi", "pending", none), Some((BarLead::Pending, vec![(BarAction::Discard, true), (BarAction::Apply, true)], false)));
        assert_eq!(bar("buttons", "rule", none), Some((BarLead::Error, vec![(BarAction::Discard, true), (BarAction::Apply, false)], false)));
        assert_eq!(bar("dpi", "applying", none), Some((BarLead::Spinner, vec![], true)));
        assert_eq!(bar("dpi", "task", none), Some((BarLead::Spinner, vec![], false)), "work without steps: the spinner alone");
        assert_eq!(bar("dpi", "saved", none), Some((BarLead::Success, vec![], false)));
        assert_eq!(bar("dpi", "mismatch", none), Some((BarLead::Error, vec![(BarAction::Discard, true), (BarAction::Apply, true)], false)));
        assert_eq!(bar("dpi", "normal", |a| a.apply = ApplyState::NotConfirmed), Some((BarLead::Warning, vec![(BarAction::Refresh, true)], false)));
        assert_eq!(
            bar("macros", "macro-unsaved", none),
            Some((BarLead::Pending, vec![(BarAction::DiscardMacro, true), (BarAction::SaveMacro, true)], false))
        );
        assert_eq!(bar("macros", "macro-unsaved", |a| a.macro_ed.recording = Some(macro_ui::Recording { last: None, full: false, from: 0 })), None, "hidden while recording");
        assert_eq!(bar("dpi", "notfound-pending", none), None, "no mouse: the state screen says it");
    }

    /// "Salvo no mouse" stays for its hold, then fades, and the window is idle again.
    #[test]
    fn the_saved_message_fades_after_its_hold() {
        let mut h = Harness::new("dpi", "saved");
        assert!(h.app.bar_visible(), "shown after the save");
        while h.time < f64::from(theme::motion::HOLD) - 0.2 {
            h.step(vec![]);
        }
        assert!(h.app.bar_visible(), "still held");
        let mut idle = false;
        while h.time < f64::from(theme::motion::HOLD) + 1.0 {
            idle = asks_no_repaint(&h.step(vec![]));
        }
        assert!(!h.app.bar_visible(), "gone after the hold");
        assert!(idle, "and nothing repaints any more");
    }

    fn recording() -> Option<macro_ui::Recording> {
        Some(macro_ui::Recording { last: None, full: false, from: 0 })
    }

    fn events(h: &Harness) -> usize {
        h.app.macro_ed.edit.as_ref().map_or(0, |m| m.events.len())
    }

    fn press(key: Key) -> Event {
        Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::NONE }
    }

    /// The close sheet ends a recording and every key being listened for: the keys and
    /// clicks that answer it are never the macro's, and recording cannot start again
    /// behind it.
    #[test]
    fn the_close_sheet_stops_recording_and_key_listening() {
        let mut h = Harness::new("macros", "macro-unsaved");
        h.app.macro_ed.recording = recording();
        h.app.macro_ed.key_listening = true;
        h.step(vec![]);
        assert!(h.close().contains(&ViewportCommand::CancelClose));
        assert!(h.app.macro_ed.recording.is_none() && !h.app.macro_ed.key_listening);
        let before = events(&h);
        assert!(h.app.recording_blocked());
        h.step(vec![press(Key::A)]);
        h.key(Key::Enter, Modifiers::NONE);
        assert_eq!(events(&h), before, "nothing typed at the sheet was recorded");
        assert!(!h.app.close_ask, "Enter answered the sheet");
    }

    /// A mouse that goes away ends the recording; it does not pick up again by itself
    /// when the mouse answers.
    #[test]
    fn a_lost_mouse_ends_the_recording() {
        let mut h = Harness::new("macros", "macro-unsaved");
        h.app.macro_ed.recording = recording();
        h.app.macro_ed.key_listening = true;
        h.app.on_event(Ev::Failed(Failure { op: Op::Connect, kind: FailKind::Asleep, message: String::new(), offset: None }));
        assert!(h.app.macro_ed.recording.is_none() && !h.app.macro_ed.key_listening);
        h.step(vec![]);
        h.sent();
        h.key(Key::F5, Modifiers::NONE);
        assert!(h.sent().iter().any(|c| matches!(c, Cmd::Connect)), "F5 works on the state screen");
    }

    /// A DPI number still being typed when the window's X is clicked counts as an edit:
    /// the sheet asks, and the number is kept as a pending edit.
    #[test]
    fn a_number_being_typed_is_asked_about_on_close() {
        let mut h = Harness::new("dpi", "normal");
        let id = Id::NULL.with(("dpi-field", 0usize, 0usize));
        h.ctx.memory_mut(|m| m.request_focus(id));
        h.step(vec![]);
        h.app.edit_buffer = Some((id, "1650".into()));
        h.step(vec![]);
        assert!(h.app.pending().is_empty(), "typed, not yet in the draft");
        assert!(h.close().contains(&ViewportCommand::CancelClose));
        assert!(h.app.close_ask);
        assert!(!h.app.pending().is_empty(), "the typed number is a pending edit now");
    }

    /// When the edits go while the sheet is open (the mouse switched profile, a typed
    /// macro number matched the mouse), nothing is lost: the window closes as asked.
    #[test]
    fn the_close_sheet_closes_when_its_edits_are_gone() {
        let mut h = Harness::new("dpi", "pending");
        assert!(h.close().contains(&ViewportCommand::CancelClose));
        h.app.discard();
        let out = h.step(vec![]);
        assert!(out.viewport_output[&ViewportId::ROOT].commands.contains(&ViewportCommand::Close));
        assert!(!h.app.close_ask);
        // A macro number being typed is asked about; when it changed nothing, the
        // window closes in the same frame (the new close then goes through).
        let mut h = Harness::new("macros", "normal");
        h.app.macro_ed.buffer = Some((Id::NULL.with("no-such-field"), "5".into()));
        let cmds = h.close();
        assert!(cmds.contains(&ViewportCommand::CancelClose) && cmds.contains(&ViewportCommand::Close));
        assert!(!h.close().contains(&ViewportCommand::CancelClose));
    }

    /// "Salvo no mouse" and a profile operation's success are said once: an edit made
    /// and taken back later shows no bar, not the old success again.
    #[test]
    fn a_success_is_said_once() {
        let mut h = Harness::new("dpi", "saved");
        while h.time < f64::from(theme::motion::HOLD) + 0.5 {
            h.step(vec![]);
        }
        preload_edits(&mut h.app);
        h.step(vec![]);
        h.app.discard();
        h.step(vec![]);
        assert!(h.app.bar_state().is_none(), "no second Salvo no mouse");
        // A rename that succeeded while edits were pending is not replayed after a discard.
        let mut h = Harness::new("dpi", "pending");
        h.app.task_outcome = Some((crate::icons::Icon::Check, "Perfil renomeado".into(), None));
        h.step(vec![]);
        h.app.discard();
        h.step(vec![]);
        assert!(h.app.bar_state().is_none());
    }

    /// The window has no zoom of its own: Ctrl+- and Ctrl+= change nothing, and Ctrl+0
    /// stays the Preferences shortcut.
    #[test]
    fn the_keyboard_does_not_zoom() {
        let mut h = Harness::new("dpi", "normal");
        for key in [Key::Minus, Key::Equals, Key::Plus] {
            h.key(key, ctrl());
            assert_eq!(h.ctx.zoom_factor(), 1.0, "{key:?}");
        }
        h.key(Key::Num0, ctrl());
        assert_eq!(h.app.page, Page::Preferences);
    }

    /// AltGr (Ctrl+Alt on Windows), Alt and Shift on top of a shortcut never fire it.
    #[test]
    fn altgr_and_extra_modifiers_fire_no_shortcut() {
        let mut h = Harness::new("dpi", "pending");
        h.sent();
        let altgr = Modifiers { alt: true, ctrl: true, command: true, ..Modifiers::NONE };
        let ctrl_shift = Modifiers { shift: true, ctrl: true, command: true, ..Modifiers::NONE };
        for (key, m) in [(Key::Num2, altgr), (Key::S, altgr), (Key::F5, Modifiers::ALT), (Key::Num2, ctrl_shift), (Key::S, ctrl_shift)] {
            h.key(key, m);
            assert_eq!(h.app.page, Page::Dpi, "{key:?} {m:?}");
            assert!(h.sent().is_empty(), "{key:?} {m:?} sent a command");
        }
        assert!(!h.app.busy());
    }

    /// The pending settings are named in the macro bar, which otherwise hides them.
    #[test]
    fn the_macro_bar_names_pending_settings() {
        let (mut app, _c) = prepare(Lang::Pt, Theme::Light, Page::Macros, "macro-unsaved");
        preload_edits(&mut app);
        let n = app.pending().len();
        let bar = app.bar_state().expect("the macro bar");
        assert_eq!(bar.actions.iter().map(|(a, _)| *a).collect::<Vec<_>>(), [BarAction::DiscardMacro, BarAction::SaveMacro]);
        assert!(bar.text.ends_with(&format!("\n{n} alterações pendentes")), "{}", bar.text);
    }

    /// The sidebar's pages are tabs with the current one selected (not toggled, which
    /// Windows reads as a toggle button); a disclosure says whether it is open.
    #[test]
    fn tabs_say_selected_and_disclosures_expanded() {
        let mut h = Harness::new("dpi", "normal");
        let nodes = h.nodes();
        let tab = |name: &str| nodes.iter().find(|n| n.role == Role::Tab && n.name == name).cloned().expect(name);
        assert_eq!((tab("DPI").tab_selected, tab("DPI").selected), (Some(true), None));
        assert_eq!(tab("Sensor").tab_selected, Some(false));
        let mut h = Harness::new("dpi", "failed");
        let d = h.find(Role::DisclosureTriangle, "Detalhes técnicos (em inglês)").expect("details");
        assert_eq!((d.expanded, d.selected), (Some(false), None));
        h.click(&d);
        assert_eq!(h.find(Role::DisclosureTriangle, "Detalhes técnicos (em inglês)").and_then(|n| n.expanded), Some(true));
    }

    /// A sheet is named by its title.
    #[test]
    fn a_sheet_is_named_by_its_title() {
        let mut h = Harness::new("dpi", "close-confirm");
        assert!(h.find(Role::Dialog, "Fechar sem aplicar?").is_some());
    }

    /// A control that takes the focus below the fold is scrolled into view.
    #[test]
    fn tab_scrolls_the_focused_control_into_view() {
        let mut h = Harness::new("dpi", "normal");
        h.tab_to("DPI separado para X e Y");
        for _ in 0..15 {
            h.step(vec![]);
        }
        let r = h.ctx.read_response(h.focused().expect("focus")).expect("drawn").rect;
        assert!(r.bottom() <= theme::WINDOW_SIZE.y && r.top() >= 0.0, "{r:?} is on screen");
    }

    /// With the floating bar showing, Tab never leaves the focused control of the page
    /// under the bar: the view scrolls until it is clear of it.
    #[test]
    fn tab_keeps_the_focused_control_clear_of_the_bar() {
        let mut h = Harness::new("macros", "macro-unsaved");
        let limit = theme::WINDOW_SIZE.y - theme::BAR_MARGIN - theme::BAR_HEIGHT;
        let mut checked = 0;
        for _ in 0..60 {
            h.key(Key::Tab, Modifiers::NONE);
            for _ in 0..30 {
                h.step(vec![]);
            }
            if h.region() == Some("page") {
                let r = h.ctx.read_response(h.focused().expect("a focus")).expect("its response").rect;
                assert!(r.bottom() <= limit + 1.0, "{:?} sits under the bar ({} > {limit})", h.focused_name(), r.bottom());
                checked += 1;
            }
        }
        assert!(checked > 10, "only {checked} page controls were reached");
    }

    /// The focus goes back where it was when a sheet closes; a bar button that goes
    /// away with its action leaves it on the selected page in the sidebar.
    #[test]
    fn the_focus_comes_back_after_a_sheet_and_the_bar() {
        let mut h = Harness::new("dpi", "pending");
        h.tab_to("Usar o estágio 1 como ativo");
        assert!(h.close().contains(&ViewportCommand::CancelClose));
        h.step(vec![]);
        assert_eq!(h.focused_name().as_deref(), Some("Cancelar"));
        h.key(Key::Escape, Modifiers::NONE);
        h.step(vec![]);
        assert_eq!(h.focused_name().as_deref(), Some("Usar o estágio 1 como ativo"));
        let n = h.app.pending().len();
        h.tab_to(&format!("Aplicar {n} alterações"));
        h.key(Key::Enter, Modifiers::NONE);
        assert!(h.app.busy());
        for _ in 0..4 {
            h.step(vec![]);
        }
        assert!(h.focused_name().is_some_and(|n| n.starts_with("DPI")), "the selected page has the focus");
    }

    /// Destructive sheets open with the focus on their cancel button, and Enter answers
    /// it; the name sheets confirm with Enter in the field.
    #[test]
    fn sheets_start_on_cancel_and_name_sheets_confirm_with_enter() {
        let mut h = Harness::new("macros", "macro-unsaved");
        h.key(Key::Num1, ctrl());
        assert!(matches!(h.app.dialog, Some(Dialog::LeaveMacro { .. })));
        h.step(vec![]);
        assert_eq!(h.focused_name().as_deref(), Some("Continuar editando"));
        h.key(Key::Enter, Modifiers::NONE);
        assert_eq!(h.app.dialog, None);
        assert!(h.app.macro_ed.dirty(), "Enter kept the edits");
        assert_eq!(h.app.page, Page::Macros);

        let mut h = Harness::new("profiles", "delete");
        assert_eq!(h.focused_name().as_deref(), Some("Cancelar"));
        h.sent();
        h.key(Key::Enter, Modifiers::NONE);
        assert_eq!(h.app.dialog, None);
        assert!(h.sent().is_empty(), "Enter never deletes");

        let mut h = Harness::new("profiles", "create");
        h.sent();
        h.key(Key::Enter, Modifiers::NONE);
        assert_eq!(h.app.dialog, None);
        assert!(h.sent().iter().any(|c| matches!(c, Cmd::CreateProfile { .. })), "Enter in the name field creates");
    }

    /// Enter on a page button that opens a destructive sheet opens it: the Enter that
    /// pressed the button does not also answer the sheet in its first pass.
    #[test]
    fn enter_on_a_button_opens_its_sheet() {
        let cases: [(&str, &str, &str, fn(&Option<Dialog>) -> bool, &str); 4] = [
            ("profiles", "normal", "Apagar o perfil 2 “Trabalho”", |d| matches!(d, Some(Dialog::DeleteProfile { .. })), "Cancelar"),
            ("profiles", "pending", "Usar o perfil 2 “Trabalho”", |d| matches!(d, Some(Dialog::SwitchPending { .. })), "Cancelar"),
            ("macros", "macro-unsaved", "Voltar para Macros", |d| matches!(d, Some(Dialog::LeaveMacro { .. })), "Continuar editando"),
            ("macros", "macro-detail", "Apagar macro", |d| matches!(d, Some(Dialog::DeleteMacro { .. })), "Cancelar"),
        ];
        for (page, state, button, opened, cancel) in cases {
            let mut h = Harness::new(page, state);
            h.tab_to(button);
            h.key(Key::Enter, Modifiers::NONE);
            h.step(vec![]);
            assert!(opened(&h.app.dialog), "{button}: the sheet is open ({:?})", h.app.dialog);
            assert_eq!(h.focused_name().as_deref(), Some(cancel), "{button}");
        }
    }

    /// A close held for a running task still asks about the edits it leaves behind.
    #[test]
    fn a_held_close_still_asks_about_pending_edits() {
        let mut h = Harness::new("dpi", "pending");
        h.app.task = Some(crate::app::Task::Profile(crate::worker::ProfileOp::Create));
        assert!(h.close().contains(&ViewportCommand::CancelClose));
        assert!(h.app.close_after_write && !h.app.close_ask);
        h.app.task = None;
        let out = h.step(vec![]);
        assert!(!out.viewport_output[&ViewportId::ROOT].commands.contains(&ViewportCommand::Close), "not closed");
        assert!(h.app.close_ask, "the sheet asks");
        assert!(!h.app.pending().is_empty());
    }

    /// A menu open on the page closes when a sheet opens over it: one Esc then closes
    /// the sheet, and the menu is not left behind.
    #[test]
    fn a_sheet_opening_closes_the_menu_under_it() {
        let mut h = Harness::new("macros", "macro-unsaved");
        let combo = h.nodes().into_iter().find(|n| n.role == Role::ComboBox && n.enabled).expect("a menu button");
        h.click(&combo);
        assert!(egui::Popup::is_any_open(&h.ctx), "the menu is open");
        assert!(h.close().contains(&ViewportCommand::CancelClose));
        h.step(vec![]);
        assert!(h.app.close_ask);
        assert!(!egui::Popup::is_any_open(&h.ctx), "the menu closed with the sheet's opening");
        h.key(Key::Escape, Modifiers::NONE);
        assert!(!h.app.close_ask, "one Esc closes the sheet");
    }

    /// The vendor-app warning shows above a state screen too.
    #[test]
    fn the_vendor_warning_shows_without_a_mouse() {
        let mut h = Harness::new("dpi", "failed");
        h.app.vendor_app = true;
        assert!(h.find(Role::Label, Lang::Pt.tr(S::BannerVendor)).is_some());
        assert!(h.find(Role::Label, Lang::Pt.tr(S::FailedTitle)).is_some(), "with the state screen");
    }

    /// Preferences and About without a mouse offer the state screen's action.
    #[test]
    fn the_pages_without_a_mouse_offer_a_way_back() {
        let mut h = Harness::new("preferences", "notfound-pending");
        let text = format!("{} {}", Lang::Pt.tr(S::NoMouseBar), Lang::Pt.fill(S::PendingKeptMany, &[&h.app.pending().len().to_string()]));
        assert!(h.find(Role::Label, &text).is_some(), "the state and the kept edits");
        let action = h.find(Role::Button, Lang::Pt.tr(S::SearchAgain)).expect("the action");
        h.sent();
        h.click(&action);
        assert!(h.sent().iter().any(|c| matches!(c, Cmd::Connect)), "it looks for the mouse");
        let mut h = Harness::new("about", "failed");
        assert!(h.find(Role::Button, Lang::Pt.tr(S::TryAgain)).is_some());
        let mut h = Harness::new("about", "normal");
        assert!(h.find(Role::Button, Lang::Pt.tr(S::TryAgain)).is_none() && h.find(Role::Button, Lang::Pt.tr(S::SearchAgain)).is_none());
    }

    /// The notice says what the state's own screen says: a mouse that is plugged in but
    /// does not answer (or two of them) is never asked to be connected.
    #[test]
    fn the_notice_without_a_mouse_names_the_state() {
        for (state, body) in [("several", S::SeveralBody), ("failed", S::FailedBody), ("stopped", S::WorkerStopped), ("asleep", S::NoMouseBarAsleep)] {
            let mut h = Harness::new("about", state);
            assert!(h.find(Role::Label, Lang::Pt.tr(body)).is_some(), "{state}");
            assert!(h.find(Role::Label, Lang::Pt.tr(S::NoMouseBar)).is_none(), "{state}");
        }
    }

    /// A demo writes no preferences file.
    #[test]
    fn a_demo_leaves_no_preferences_behind() {
        assert!(!App::new(Lang::Pt, Prefs::default(), true, None).save_prefs);
        assert!(App::new(Lang::Pt, Prefs::default(), false, None).save_prefs);
    }

    /// The core's words never show the real backups folder or a device path.
    #[test]
    fn technical_details_name_no_real_folder_or_device() {
        let real = r"C:\Users\x\AppData\Local\rvt\backups";
        let message = format!(r"cannot open \\?\hid#vid_24ae&pid_4616#7&1a2b#{{4d1e55b2}}: Access is denied; backup in {real}\profile1-1.bin");
        let clean = |s: &str| !s.contains(real) && !s.contains(r"\\?\") && !s.contains("vid_24ae");
        let mut h = Harness::new("dpi", "normal");
        h.app.backup = crate::backup_ui::BackupPage::new(Some(real.into()));
        h.app.on_event(Ev::ProfileDone(Err((crate::worker::ProfileOp::Create, Failure { op: Op::Profile, kind: FailKind::Io, message: message.clone(), offset: None }))));
        let outcome = h.app.task_outcome.clone().expect("an outcome");
        assert!(clean(&outcome.1) && outcome.2.as_deref().is_some_and(clean), "{outcome:?}");
        h.app.on_event(Ev::Failed(Failure { op: Op::Connect, kind: FailKind::Io, message, offset: None }));
        match &h.app.conn {
            Conn::Failed(m) => assert!(clean(m) && m.contains("<device>: Access is denied"), "{m}"),
            c => panic!("{c:?}"),
        }
    }

    /// The pairing report and the receiver's state, shown behind "Detalhes técnicos",
    /// are scrubbed like every other failure.
    #[test]
    fn pairing_and_receiver_details_name_no_device() {
        use crate::worker::{PairFail, ReceiverInfo};
        use rvt::pairing::{FailureParts, Recovery};
        let path = r"\\?\hid#vid_24ae&pid_1416#7&1a2b#{x}:";
        let clean = |s: &str| !s.contains(r"\\?\") && !s.contains("vid_24ae");
        let h = Harness::new("receiver", "normal");
        let parts = FailureParts {
            why: format!("A1 84 failed: cannot open {path} denied"),
            state: format!("last read: cannot open {path} denied"),
            recover: format!("replug {path} now"),
            recovery: Recovery::Unplug,
        };
        for ev in [Ev::PairDone(Err(PairFail::Stopped(parts.clone()))), Ev::PairExited(Err(PairFail::Stopped(parts.clone())))] {
            match h.app.scrubbed(ev) {
                Ev::PairDone(Err(PairFail::Stopped(p))) | Ev::PairExited(Err(PairFail::Stopped(p))) => {
                    assert!(clean(&p.why) && clean(&p.state) && clean(&p.recover), "{p:?}");
                    assert!(p.why.contains("<device>: denied"), "{}", p.why);
                }
                other => panic!("{other:?}"),
            }
        }
        let mut h = h;
        let failure = Failure { op: Op::Receiver, kind: FailKind::Io, message: format!("cannot open {path} denied"), offset: None };
        h.app.on_event(Ev::Receiver(ReceiverInfo { link: rvt::protocol::Link::Wireless, versions: None, work_mode: 0, state: Err(failure) }));
        match h.app.receiver.as_ref().map(|r| &r.state) {
            Some(Err(f)) => assert!(clean(&f.message), "{}", f.message),
            other => panic!("{other:?}"),
        }
    }

    /// A pass of `app` at `size`, with what a screen reader is told.
    fn tree_at(app: &mut App, ctx: &egui::Context, size: (usize, usize), passes: u32) -> accesskit::TreeUpdate {
        ctx.enable_accesskit();
        let mut last = None;
        for i in 0..passes {
            let mut out = pass(ctx, size, 1.0, i, &mut |ui| app.draw(ui));
            out.textures_delta.clear();
            last = out.platform_output.accesskit_update;
        }
        last.expect("an accessibility update")
    }

    /// At the minimum size the demo note cuts the page list: the selected page's row
    /// is scrolled into view.
    #[test]
    fn the_selected_page_is_in_view_in_a_short_window() {
        let size = (820, 560);
        let ctx = context(Theme::Dark);
        let (mut app, _c) = prepare(Lang::Pt, Theme::Dark, Page::About, "normal");
        let tree = tree_at(&mut app, &ctx, size, 20);
        let (_, tab) = tree.nodes.iter().find(|(_, n)| n.role() == Role::Tab && n.label() == Some("Sobre")).expect("the Sobre tab");
        let r = tab.bounds().expect("bounds");
        let note = tree.nodes.iter().find(|(_, n)| n.value() == Some(Lang::Pt.tr(S::DemoNote))).and_then(|(_, n)| n.bounds()).expect("the demo note");
        assert!(r.y1 <= note.y0 - theme::BADGE_HEIGHT as f64, "{r:?} above the note at {note:?}");
    }

    /// A long failure at the minimum width takes a third line rather than losing its
    /// instruction, and the page keeps room for the taller bar.
    #[test]
    fn a_long_failure_grows_the_bar() {
        let normal = theme::BAR_HEIGHT + 2.0 * theme::BAR_MARGIN;
        for lang in [Lang::Pt, Lang::En] {
            let ctx = context(Theme::Dark);
            let (mut app, _c) = prepare(lang, Theme::Dark, Page::Dpi, "mismatch");
            tree_at(&mut app, &ctx, (820, 560), 12);
            assert!(crate::widgets::bar_room(&ctx) > normal, "{lang:?}: three lines");
            let ctx = context(Theme::Dark);
            let (mut app, _c) = prepare(lang, Theme::Dark, Page::Dpi, "pending");
            tree_at(&mut app, &ctx, (820, 560), 12);
            assert_eq!(crate::widgets::bar_room(&ctx), normal, "{lang:?}: pending keeps one height");
        }
    }

    /// A slider says its range and its value as shown, with the unit; the result of
    /// an apply is a live region.
    #[test]
    fn sliders_say_their_range_and_results_are_announced() {
        let ctx = context(Theme::Light);
        let (mut app, _c) = prepare(Lang::Pt, Theme::Light, Page::Sensor, "normal");
        let tree = tree_at(&mut app, &ctx, SIZE, 8);
        let (_, s) = tree.nodes.iter().find(|(_, n)| n.role() == Role::Slider && n.label() == Some("Distância de levantamento")).expect("the slider");
        assert!(s.min_numeric_value().is_some() && s.max_numeric_value().is_some());
        assert!(s.value().is_some_and(|v| v.ends_with(" mm")), "{:?}", s.value());
        assert!(s.supports_action(accesskit::Action::Increment) || s.supports_action(accesskit::Action::Decrement));
        let ctx = context(Theme::Light);
        let (mut app, _c) = prepare(Lang::Pt, Theme::Light, Page::Dpi, "saved");
        let tree = tree_at(&mut app, &ctx, SIZE, 8);
        let saved = tree.nodes.iter().find(|(_, n)| n.value() == Some(Lang::Pt.tr(S::Saved))).map(|(_, n)| n.live());
        assert_eq!(saved, Some(Some(accesskit::Live::Polite)));
    }
}
