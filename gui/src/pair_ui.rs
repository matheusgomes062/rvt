//! The Receiver page and the pairing dialog. Pairing has not been tried on real
//! hardware; the dialog says so, needs the word typed, cannot be dismissed while
//! it runs, and every way out goes through the core's own recovery.

use crate::app::{App, Page};
use crate::i18n::{Lang, S};
use crate::icons::{self, Icon};
use crate::shot::{PageState, Setup};
use crate::theme::{self, Tokens};
use crate::widgets::{self as w, Kind, RowOpts, Tile, TileContent, Tone, Trailing};
use crate::worker::{Cmd, Ev, FailKind, Failure, Op, PairFail, ReceiverInfo};
use eframe::egui::text::LayoutJob;
use eframe::egui::{self, Align, Color32, CornerRadius, FontId, Frame, Id, Key, Layout, Margin, Rect, Sense, TextFormat, Ui, UiBuilder, Vec2, pos2, vec2};
use rvt::pairing::{PairStep, PairTiming, ReceiverState, Recovery};
use rvt::protocol::{self, Link};
use rvt::transport::hex;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::time::Duration;

/// Screenshot states of this page (`--state`): the page without a receiver, and the
/// pairing sheet at each step.
pub const SHOT_STATES: &[PageState] = &[
    PageState { name: "pair-confirm", idle: true, setup: |s| pairing_at(s, "pair-confirm") },
    PageState { name: "pair-running", idle: false, setup: |s| pairing_at(s, "pair-running") },
    PageState { name: "pair-success", idle: true, setup: |s| pairing_at(s, "pair-success") },
    PageState { name: "pair-failure", idle: true, setup: |s| pairing_at(s, "pair-failure") },
    PageState { name: "pair-exit-failed", idle: true, setup: |s| pairing_at(s, "pair-exit-failed") },
    PageState { name: "pair-ready", idle: true, setup: |s| pairing_at(s, "pair-ready") },
    PageState { name: "pair-checking", idle: false, setup: |s| pairing_at(s, "pair-checking") },
    PageState { name: "pair-check-failed", idle: true, setup: |s| pairing_at(s, "pair-check-failed") },
    PageState { name: "pair-exiting", idle: false, setup: |s| pairing_at(s, "pair-exiting") },
    PageState { name: "pair-exit-ok", idle: true, setup: |s| pairing_at(s, "pair-exit-ok") },
    PageState {
        name: "no-receiver",
        idle: true,
        setup: |s| {
            // The mouse on its cable and no receiver plugged in.
            s.app.page = Page::Receiver;
            if let Some(c) = s.app.connection.as_mut() {
                c.info.link = Link::Wired;
                c.info.receiver = None;
            }
            let state = Err(Failure { op: Op::Receiver, kind: FailKind::NotFound, message: "no receiver".into(), offset: None });
            s.app.receiver = Some(ReceiverInfo { link: Link::Wired, versions: None, work_mode: 0, state });
        },
    },
    PageState {
        name: "receiver-reading",
        idle: true,
        setup: |s| {
            s.app.page = Page::Receiver;
            s.app.receiver = None;
        },
    },
];

fn pairing_at(s: &mut Setup, state: &str) {
    s.app.page = Page::Receiver;
    s.app.open_pairing();
    s.worker.handle(Cmd::PairCheck);
    s.feed();
    let lang = s.lang;
    let Some(p) = s.app.pairing.as_mut() else { return };
    // The first step as it opens: the field empty, "Start" not yet enabled.
    if !matches!(state, "pair-confirm" | "pair-checking" | "pair-check-failed") {
        p.typed = PairModal::word(lang).into();
    }
    match state {
        "pair-running" => {
            p.start(-12.0);
            p.step = Some(PairStep::WaitingForMouse { offered: [0xE5, 0x6F, 0x21, 0x9A] });
        }
        "pair-success" => p.finish(Ok([0xE5, 0x6F, 0x21, 0x9A])),
        "pair-failure" => p.finish(Err(failed_pairing(false).0)),
        "pair-exit-failed" => {
            // "Leave pairing mode" was clicked and the exit failed too.
            let (fail, exited) = failed_pairing(true);
            p.finish(Err(fail));
            p.exit_result = exited;
        }
        "pair-checking" => p.check = None,
        "pair-check-failed" => {
            p.check = Some(Err(Failure { op: Op::Receiver, kind: FailKind::NotFound, message: "no receiver".into(), offset: None }));
        }
        "pair-exiting" => {
            p.finish(Err(failed_pairing(false).0));
            p.exiting = true;
        }
        "pair-exit-ok" => {
            p.finish(Err(failed_pairing(false).0));
            p.exited(Ok(()));
        }
        _ => {}
    }
}

/// Run a real pairing against the fake receiver that never pairs and cannot leave
/// pairing mode, so the failure shows the core's own words.
/// With `exit`, the core's exit is then run too (and fails the same way).
fn failed_pairing(exit: bool) -> (PairFail, Option<Result<(), PairFail>>) {
    let mut r = rvt::fake::FakeReceiver::new();
    r.pairing_ends_after = None;
    r.exit_works = false;
    let shared = crate::demo::SharedReceiver(Arc::new(std::sync::Mutex::new(r)));
    let (tx, rx) = std::sync::mpsc::channel();
    let mut w = crate::demo::worker_with_receiver(|_| {}, shared, Box::new(move |e| {
        let _ = tx.send(e);
    }));
    w.pair_timing = PairTiming {
        poll_interval: Duration::ZERO,
        max_polls: 3,
        poll_slack: Duration::from_secs(5),
        progress_every: Duration::from_secs(5),
        reconnect_wait: Duration::from_millis(10),
        reconnect_poll: Duration::ZERO,
        exit_checks: 2,
    };
    w.handle(Cmd::Pair { cancel: Arc::new(AtomicBool::new(false)) });
    if exit {
        w.handle(Cmd::PairExit);
    }
    let events: Vec<Ev> = rx.try_iter().collect();
    let fail = events
        .iter()
        .find_map(|e| match e {
            Ev::PairDone(Err(f)) => Some(f.clone()),
            _ => None,
        })
        .expect("the fake pairing fails");
    let exited = events.into_iter().find_map(|e| match e {
        Ev::PairExited(r) => Some(r),
        _ => None,
    });
    (fail, exited)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PairStage {
    /// The risk, the checks and the typed word.
    Confirm,
    Running,
    Done(Result<[u8; 4], PairFail>),
}

#[derive(Clone, Debug)]
pub struct PairModal {
    pub stage: PairStage,
    pub typed: String,
    /// The core's checks: `None` while they run.
    pub check: Option<Result<ReceiverState, Failure>>,
    pub step: Option<PairStep>,
    /// Input time when the pairing started, for the seconds counter.
    pub started: f64,
    /// Set to stop a running pairing the core's safe way.
    pub cancel: Arc<AtomicBool>,
    /// The recovery the core named was started (exit), and how it ended.
    pub exiting: bool,
    pub exit_result: Option<Result<(), PairFail>>,
    /// A number of its own for each attempt, so what the sheet keeps in egui's memory
    /// (the details disclosure) starts closed again with the next one.
    pub attempt: u32,
}

/// Counts the attempts (`PairModal::attempt`).
static ATTEMPTS: AtomicU32 = AtomicU32::new(0);

impl PairModal {
    pub fn new() -> PairModal {
        PairModal {
            stage: PairStage::Confirm,
            typed: String::new(),
            check: None,
            step: None,
            started: 0.0,
            cancel: Arc::new(AtomicBool::new(false)),
            exiting: false,
            exit_result: None,
            attempt: ATTEMPTS.fetch_add(1, Ordering::Relaxed),
        }
    }

    pub fn running(&self) -> bool {
        self.stage == PairStage::Running || self.exiting
    }

    /// The word the user has to type: "parear" in Portuguese, the core's "pair" in English.
    pub fn word(lang: Lang) -> &'static str {
        match lang {
            Lang::Pt => "parear",
            Lang::En => rvt::pairing::CONFIRM_WORD,
        }
    }

    /// Exactly the word, as the core takes it: case and surrounding spaces aside.
    pub fn word_ok(&self, lang: Lang) -> bool {
        self.typed.trim().to_lowercase() == Self::word(lang)
    }

    /// "Start" is enabled only with the checks passed and the word typed.
    pub fn can_start(&self, lang: Lang) -> bool {
        self.stage == PairStage::Confirm && matches!(self.check, Some(Ok(_))) && self.word_ok(lang)
    }

    /// The dialog can be closed except while the pairing or its recovery runs.
    pub fn can_close(&self) -> bool {
        !self.running()
    }

    pub fn start(&mut self, now: f64) {
        self.stage = PairStage::Running;
        self.started = now;
        self.step = None;
    }

    pub fn finish(&mut self, r: Result<[u8; 4], PairFail>) {
        self.stage = PairStage::Done(r);
    }

    pub fn exited(&mut self, r: Result<(), PairFail>) {
        self.exiting = false;
        self.exit_result = Some(r);
    }

    /// The recovery the core named for a failure. Once its exit was run, the exit's
    /// own report decides: in normal mode the next step is pairing again; an exit
    /// that failed names its own recovery (unplug the receiver).
    pub fn recovery(&self) -> Option<Recovery> {
        let PairStage::Done(Err(first)) = &self.stage else { return None };
        Some(match (&self.exit_result, first) {
            (Some(Ok(())), _) => Recovery::PairAgain,
            (Some(Err(PairFail::Stopped(p))), _) => p.recovery,
            (Some(Err(PairFail::Other(_))), _) => Recovery::Unplug,
            (None, PairFail::Stopped(p)) => p.recovery,
            (None, PairFail::Other(_)) => Recovery::PairAgain,
        })
    }

    /// The failure the dialog explains: the exit's, once it was run and failed.
    pub fn shown_failure(&self) -> Option<&PairFail> {
        match (&self.exit_result, &self.stage) {
            (Some(Err(f)), _) => Some(f),
            (_, PairStage::Done(Err(f))) => Some(f),
            _ => None,
        }
    }

    /// The seconds the core waits for the mouse at most: its polls times their interval.
    pub fn limit_secs() -> u64 {
        let t = rvt::pairing::PairTiming::VENDOR;
        (t.poll_interval * t.max_polls).as_secs()
    }

    /// Back to the first step, for another try.
    pub fn again(&mut self) {
        *self = PairModal::new();
    }

    /// Which step the sheet shows: when it changes, the step's default button takes
    /// the focus (`w::dialog_step`).
    fn step_key(&self) -> u64 {
        let stage = match &self.stage {
            PairStage::Confirm => 0,
            PairStage::Running => 1,
            PairStage::Done(Ok(_)) => 2,
            PairStage::Done(Err(_)) => 3,
        };
        stage * 4 + u64::from(self.exiting) * 2 + u64::from(self.exit_result.is_some())
    }
}

impl Default for PairModal {
    fn default() -> Self {
        PairModal::new()
    }
}

/// Why the checks before pairing failed, in words.
fn check_text(lang: Lang, f: &Failure) -> String {
    let m = &f.message;
    lang.tr(if f.kind == FailKind::NotFound {
        S::PairNoReceiver
    } else if m.contains("receivers are attached") {
        S::PairSeveralReceivers
    } else if m.contains("USB cable") {
        S::PairCableIn
    } else if m.contains("already in") {
        S::PairAlreadyPairing
    } else {
        S::PairCheckFailed
    })
    .into()
}

/// The sheet's title in each step: the task until it ends, then how it ended.
fn pair_title(lang: Lang, p: &PairModal) -> &'static str {
    lang.tr(match &p.stage {
        PairStage::Confirm | PairStage::Running => S::PairTitle,
        PairStage::Done(Ok(_)) => S::PairDoneTitle,
        PairStage::Done(Err(_)) => match p.recovery().unwrap_or(Recovery::PairAgain) {
            Recovery::Exit => S::PairStoppedTitle,
            Recovery::Unplug => S::PairStuckTitle,
            Recovery::PairAgain => S::PairUnfinishedTitle,
        },
    })
}

/// What stands beside the sheet's title.
enum Lead {
    /// The warning-tinted radio tile: pairing is a risk until it has ended.
    Risk,
    /// How it ended: a large success or error glyph.
    Status(Icon, Color32),
}

/// The title with its tile or status glyph at the left, both centred on one line and
/// the same size, so the title does not move when the pairing ends.
fn sheet_header(ui: &mut Ui, t: &Tokens, lead: Lead, title: &str) {
    let width = ui.available_width();
    let size = theme::DEVICE_TILE;
    let text_x = size + theme::ROW_GAP;
    let g = w::galley(ui, title, theme::sheet_title(), t.text_primary, (width - text_x).max(1.0));
    let (rect, _) = ui.allocate_exact_size(vec2(width, size.max(g.size().y)), Sense::hover());
    let c = pos2(rect.left() + size / 2.0, rect.center().y);
    match lead {
        Lead::Risk => {
            let tile = Tile::tone(t, TileContent::Icon(Icon::Radio), Tone::Warning, size);
            w::paint_tile(ui.painter(), Rect::from_center_size(c, Vec2::splat(size)), &tile, None);
        }
        Lead::Status(icon, color) => icons::paint(ui.painter(), c, size, icon, color),
    }
    let at = Rect::from_min_size(pos2(rect.left() + text_x, (rect.center().y - g.size().y / 2.0).round()), g.size());
    w::paint_label(ui, at, g, t.text_primary, "pair-title");
}

/// The risk of pairing: a warning notice whose first line is a semibold lead, so it is
/// the first and strongest text of the sheet.
fn risk_notice(ui: &mut Ui, t: &Tokens, lead: &str, body: &str) {
    Frame::new()
        .fill(t.tint_warning)
        .corner_radius(CornerRadius::same(theme::NOTICE_RADIUS))
        .inner_margin(Margin::symmetric(12, 10))
        .show(ui, |ui| {
            let width = ui.available_width();
            let text_x = theme::GLYPH + 10.0;
            let mut job = LayoutJob::default();
            job.append(lead, 0.0, TextFormat::simple(theme::body_semibold(), t.text_primary));
            job.append("\n", 0.0, TextFormat::simple(theme::body(), t.text_primary));
            job.append(body, 0.0, TextFormat::simple(theme::body(), t.text_primary));
            job.wrap.max_width = (width - text_x).max(1.0);
            let g = ui.painter().layout_job(job);
            let (rect, _) = ui.allocate_exact_size(vec2(width, g.size().y), Sense::hover());
            let first = g.rows.first().map_or(g.size().y, |r| r.size.y);
            icons::paint(ui.painter(), pos2(rect.left() + theme::GLYPH / 2.0, rect.top() + first / 2.0), theme::GLYPH, Icon::Warning, t.warning);
            let size = g.size();
            w::paint_label_spoken(ui, Rect::from_min_size(pos2(rect.left() + text_x, rect.top()), size), g, t.text_primary, "pair-risk", &format!("{lead}. {body}"));
        });
}

/// A paragraph with a glyph before its first line (the do-not-close warning, notes).
#[allow(clippy::too_many_arguments)]
fn glyph_text(ui: &mut Ui, icon: Icon, glyph_color: Color32, text: &str, font: FontId, color: Color32, salt: &str) {
    let width = ui.available_width();
    let glyph = if font.size < 14.0 { 14.0 } else { theme::GLYPH };
    let text_x = glyph + 8.0;
    let g = w::galley(ui, text, font, color, (width - text_x).max(1.0));
    let (rect, _) = ui.allocate_exact_size(vec2(width, g.size().y), Sense::hover());
    let first = g.rows.first().map_or(g.size().y, |r| r.size.y);
    icons::paint(ui.painter(), pos2(rect.left() + glyph / 2.0, rect.top() + first / 2.0), glyph, icon, glyph_color);
    let size = g.size();
    w::paint_label(ui, Rect::from_min_size(pos2(rect.left() + text_x, rect.top()), size), g, color, salt);
}

/// What leads a line of the inset list.
#[derive(Clone, Copy)]
enum Mark {
    Glyph(Icon, Color32),
    /// The checks are still running.
    Spinner,
    /// No mark, but the text keeps the marked lines' edge.
    Blank,
    None,
}

/// The small inset list of the sheet (the checks, an address): `fill`, the notice's
/// radius, lines of at least 28 px with hairlines between them from the text's edge.
struct Inset {
    first: bool,
}

const INSET_LINE: f32 = 28.0;
const INSET_PAD_X: f32 = 12.0;

impl Inset {
    fn show<R>(ui: &mut Ui, t: &Tokens, add: impl FnOnce(&mut Ui, &mut Inset) -> R) -> R {
        Frame::new()
            .fill(t.fill)
            .corner_radius(CornerRadius::same(theme::NOTICE_RADIUS))
            .inner_margin(Margin::symmetric(INSET_PAD_X as i8, 0))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.spacing_mut().item_spacing.y = 0.0;
                add(ui, &mut Inset { first: true })
            })
            .inner
    }

    /// One line: a mark, the text (wrapping), and a value in `mono` at the right.
    fn line(&mut self, ui: &mut Ui, t: &Tokens, mark: Mark, text: &str, value: Option<&str>, salt: &str) {
        let width = ui.available_width();
        let text_x = if matches!(mark, Mark::None) { 0.0 } else { theme::GLYPH + 8.0 };
        let value_g = value.map(|v| w::galley(ui, v, theme::mono(), t.text_primary, f32::INFINITY));
        let right_w = value_g.as_ref().map_or(0.0, |g| g.size().x + theme::ROW_GAP);
        let g = w::galley(ui, text, theme::body(), t.text_primary, (width - text_x - right_w).max(1.0));
        let h = (g.size().y + 8.0).max(INSET_LINE);
        let (rect, _) = ui.allocate_exact_size(vec2(width, h), Sense::hover());
        if !self.first {
            // Across the card's padding to its right edge, from the text's edge.
            ui.painter().hline(rect.left() + text_x..=rect.right() + INSET_PAD_X, rect.top() + 0.5, t.hairline());
        }
        self.first = false;
        let top = (rect.center().y - g.size().y / 2.0).round();
        let first = g.rows.first().map_or(g.size().y, |r| r.size.y);
        let mark_c = pos2(rect.left() + theme::GLYPH / 2.0, top + first / 2.0);
        match mark {
            Mark::Glyph(icon, color) => icons::paint(ui.painter(), mark_c, theme::GLYPH, icon, color),
            Mark::Spinner => {
                let r = Rect::from_center_size(mark_c, Vec2::splat(theme::SPINNER));
                w::place(ui, r, Layout::left_to_right(Align::Center), |ui| w::spinner(ui, t, theme::SPINNER, text));
            }
            Mark::Blank | Mark::None => {}
        }
        let size = g.size();
        w::paint_label(ui, Rect::from_min_size(pos2(rect.left() + text_x, top), size), g, t.text_primary, salt);
        if let Some(vg) = value_g {
            let at = pos2(rect.right() - vg.size().x, (rect.center().y - vg.size().y / 2.0).round());
            let vs = vg.size();
            w::paint_label_spoken(ui, Rect::from_min_size(at, vs), vg, t.text_primary, &format!("{salt}-value"), &format!("{text}: {}", value.unwrap_or_default()));
        }
    }
}

/// The seconds waited, large, with "s de 35 s" after them on the same baseline. Read
/// as one label: "12 s de 35 s".
fn countdown(ui: &mut Ui, t: &Tokens, lang: Lang, secs: u64, limit: u64) {
    let (secs, limit) = (secs.to_string(), limit.to_string());
    let gf = w::galley(ui, secs.as_str(), theme::figure(), t.text_primary, f32::INFINITY);
    let gr = w::galley(ui, lang.fill(S::PairSecondsRest, &[&limit]), theme::headline(), t.text_secondary, f32::INFINITY);
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), gf.size().y), Sense::hover());
    let base = rect.top() + w::baseline(&gf);
    let rest_at = pos2(rect.left() + gf.size().x + 6.0, (base - w::baseline(&gr)).round());
    let spoken = lang.fill(S::PairSeconds, &[&secs, &limit]);
    let fs = gf.size();
    w::paint_label_spoken(ui, Rect::from_min_size(rect.min, fs), gf, t.text_primary, "pair-seconds", &spoken);
    ui.painter().galley(rest_at, gr, t.text_secondary);
}

impl App {
    pub fn page_receiver(&mut self, ui: &mut Ui, t: &Tokens) {
        let enabled = self.editable();
        let lang = self.lang;
        let link = self.connection.as_ref().map(|c| c.info.link);
        let info = self.receiver.clone();
        // "Connected" only while a receiver can be there and none failed to answer.
        let found = link != Some(Link::Wired) && !info.as_ref().is_some_and(|i| i.state.is_err());
        let heading = lang.tr(if found { S::ReceiverCard } else { S::ReceiverStatusCard });
        // Not "Refresh": the sidebar has that one, and it reads the mouse.
        let header = w::section_header_with(ui, t, heading, Some((Icon::Refresh, lang.tr(S::ReceiverReadAgain), enabled)));
        let mut refresh = header.is_some_and(|r| r.clicked());
        let mut failure = None;
        w::card_group(ui, t, |ui, g| {
            let link_text = match link {
                Some(Link::Wireless) => lang.tr(S::LinkReceiver),
                Some(Link::Wired) => lang.tr(S::LinkCable),
                None => "—",
            };
            g.value(ui, lang.tr(S::ReceiverLink), link_text, RowOpts::default());
            let Some(i) = &info else {
                // The rows stay while they are read, so nothing moves when they arrive.
                for label in [S::ReceiverFirmware, S::ReceiverMode, S::ReceiverAddress] {
                    g.value(ui, lang.tr(label), lang.tr(S::Reading), RowOpts::default());
                }
                return;
            };
            match i.versions {
                Some(v) => {
                    let fw = lang.fill(S::ReceiverVersions, &[&protocol::format_version(u32::from(v.image0)), &protocol::format_version(u32::from(v.image1))]);
                    g.value(ui, lang.tr(S::ReceiverFirmware), &fw, RowOpts::default());
                }
                None => {
                    // When the receiver failed, the notice under the card says why.
                    let sub = i.state.is_ok().then(|| lang.tr(S::ReceiverNoVersionsWhy));
                    g.value(ui, lang.tr(S::ReceiverFirmware), lang.tr(S::ReceiverNoVersions), RowOpts { sub, ..Default::default() });
                }
            }
            let mode = |m: u8| match m {
                0 => lang.tr(S::ModeNormal).to_string(),
                1 => lang.tr(S::ModePairing).to_string(),
                n => lang.fill(S::ModeOther, &[&n.to_string()]),
            };
            match &i.state {
                Ok(s) => {
                    g.value(ui, lang.tr(S::ReceiverMode), &mode(s.mode), RowOpts::default());
                    g.value(ui, lang.tr(S::ReceiverAddress), &hex(&s.address), RowOpts { mono: true, ..Default::default() });
                }
                Err(f) => {
                    // No receiver answered: its mode is as unknown as its address.
                    g.value(ui, lang.tr(S::ReceiverMode), "—", RowOpts::default());
                    g.value(ui, lang.tr(S::ReceiverAddress), "—", RowOpts::default());
                    failure = Some(f.clone());
                }
            }
        });
        if let Some(f) = failure {
            // Why the receiver did not answer, in words, with the core's own under it.
            ui.add_space(12.0);
            // The notice's action checks again, as the header's button (and, like it,
            // not while something else runs).
            let again = enabled.then(|| lang.tr(S::PairCheckAgain));
            refresh |= w::notice(ui, t, Tone::Neutral, &check_text(lang, &f), again);
            ui.add_space(8.0);
            let r = ui.available_rect_before_wrap();
            let inset = Rect::from_min_max(pos2(r.left() + theme::ROW_PAD_X, r.top()), r.max);
            ui.scope_builder(UiBuilder::new().max_rect(inset).layout(Layout::top_down(Align::Min)), |ui| {
                w::tech_details(ui, t, "receiver-error", lang.tr(S::TechDetails), &f.message);
            });
        }
        if refresh {
            self.receiver = None;
            self.send(Cmd::ReceiverStatus);
        }
        ui.add_space(theme::GROUP_GAP);

        let open = w::group(ui, t, Some(lang.tr(S::PairGroup)), Some(lang.tr(S::PairCardBody)), |ui, g| {
            let pair = [Trailing::Button { text: lang.tr(S::PairOpen), a11y: lang.tr(S::PairOpen), kind: Kind::Neutral, enabled }];
            g.trailing(ui, lang.tr(S::PairCard), RowOpts::default(), &pair) == Some(0)
        });
        if open {
            self.open_pairing();
        }
    }

    pub fn open_pairing(&mut self) {
        self.pairing = Some(PairModal::new());
        self.send(Cmd::PairCheck);
    }

    pub fn pair_dialog(&mut self, ctx: &egui::Context, t: &Tokens) {
        let Some(mut p) = self.pairing.clone() else { return };
        let lang = self.lang;
        let now = ctx.input(|i| i.time);
        let mut close = false;
        let mut start = false;
        let mut recheck = false;
        let mut exit = false;
        let mut again = false;
        // Without the worker nothing can start or recover: say so instead.
        let alive = self.worker_alive();
        let title = pair_title(lang, &p);
        let demo = self.demo;
        w::dialog_step(ctx, "pairing", p.step_key());
        let resp = w::dialog(ctx, t, "pairing", title, theme::SHEET_PAIRING_WIDTH, |ui| {
            let lead = match &p.stage {
                PairStage::Confirm | PairStage::Running => Lead::Risk,
                PairStage::Done(Ok(_)) => Lead::Status(Icon::Success, t.success),
                PairStage::Done(Err(_)) => Lead::Status(Icon::Error, t.danger),
            };
            sheet_header(ui, t, lead, title);
            if !alive {
                w::notice(ui, t, Tone::Danger, lang.tr(S::PairWorkerGone), None);
            }
            // The simulated receiver is worth saying where the sheet talks about it.
            let demo_note = |ui: &mut Ui| {
                if demo {
                    glyph_text(ui, Icon::Info, t.text_secondary, lang.tr(S::PairDemo), theme::footnote(), t.text_secondary, "pair-demo");
                }
            };
            match p.stage.clone() {
                PairStage::Confirm => {
                    // The risk first, the strongest text of the sheet.
                    risk_notice(ui, t, lang.tr(S::PairRiskLead), lang.tr(S::PairRisk));
                    w::label(ui, lang.tr(S::PairRequirements), theme::body(), t.text_primary);
                    let mut failed = None;
                    Inset::show(ui, t, |ui, list| match &p.check {
                        None => {
                            let mark = if alive { Mark::Spinner } else { Mark::None };
                            list.line(ui, t, mark, lang.tr(S::PairChecking), None, "pair-checking");
                        }
                        Some(Ok(s)) => {
                            let ok = Mark::Glyph(Icon::Success, t.success);
                            list.line(ui, t, ok, lang.tr(S::PairCheckOneReceiver), None, "pair-check-one");
                            list.line(ui, t, ok, lang.tr(S::PairCheckNoCable), None, "pair-check-cable");
                            list.line(ui, t, ok, lang.tr(S::PairCheckNormalMode), None, "pair-check-mode");
                            list.line(ui, t, Mark::Blank, lang.tr(S::PairCurrentAddress), Some(&hex(&s.address)), "pair-address");
                        }
                        Some(Err(f)) => {
                            // The text takes the whole line; the button goes under the list.
                            let mark = Mark::Glyph(Icon::Error, t.danger);
                            list.line(ui, t, mark, &check_text(lang, f), None, "pair-check-failed");
                            failed = Some(f.message.clone());
                        }
                    });
                    if let Some(m) = failed {
                        // The disclosure stays under the line it explains.
                        w::tech_details(ui, t, &format!("pair-check-{}", p.attempt), lang.tr(S::TechDetails), &m);
                        recheck = w::button(ui, t, lang.tr(S::PairCheckAgain), Kind::Neutral, true).clicked();
                    }
                    let word = PairModal::word(lang);
                    let ask = lang.fill(S::PairTypeWord, &[word]);
                    w::label(ui, &ask, theme::body(), t.text_primary);
                    let width = ui.available_width();
                    // The hint never shows the word: an empty field must look empty.
                    let field = w::text_field(ui, t, Id::NULL.with("pair-word"), &mut p.typed, width, &ask, true, lang.tr(S::PairTypeHere));
                    // Enter never starts a pairing: the field keeps the focus instead.
                    let enter = field.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                    crate::profiles_ui::keep_focus_on_refused_enter(ui, field.id, enter);
                    demo_note(ui);
                    let can = p.can_start(lang) && alive;
                    // Cancel has the focus first; Enter never starts a pairing.
                    let buttons = [
                        w::SheetButton { text: lang.tr(S::Cancel), kind: Kind::Neutral, enabled: true },
                        w::SheetButton { text: lang.tr(S::PairStart), kind: Kind::Primary, enabled: can },
                    ];
                    match w::sheet_buttons(ui, t, &buttons, Some(0), false) {
                        Some(0) => close = true,
                        Some(_) => start = true,
                        None => {}
                    }
                }
                PairStage::Running => {
                    w::label(ui, lang.tr(S::PairNow), theme::body_semibold(), t.text_primary);
                    w::label(ui, lang.tr(S::PairNowBody), theme::body(), t.text_primary);
                    ui.add_space(4.0);
                    // Elapsed against the core's limit, so a stall is visible.
                    let limit = PairModal::limit_secs();
                    let secs = ((now - p.started).max(0.0) as u64).min(limit);
                    w::label(ui, lang.tr(S::PairWaitLabel), theme::footnote(), t.text_secondary);
                    countdown(ui, t, lang, secs, limit);
                    let width = ui.available_width();
                    let fraction = secs as f32 / (limit.max(1) as f32);
                    w::progress(ui, t, width, fraction, lang.tr(S::PairWaitLabel));
                    let step = match p.step {
                        None | Some(PairStep::Entering) => S::StepEntering,
                        Some(PairStep::WaitingForMouse { .. }) => S::StepWaiting,
                        Some(PairStep::ReceiverLost) => S::StepLost,
                        Some(PairStep::ReceiverBack) => S::StepBack,
                        Some(PairStep::Checking) => S::StepChecking,
                        Some(PairStep::Recovering) => S::StepRecovering,
                    };
                    w::label(ui, lang.tr(step), theme::footnote(), t.text_secondary);
                    // The offered address in mono, as on the other steps.
                    if let Some(PairStep::WaitingForMouse { offered }) = p.step {
                        Inset::show(ui, t, |ui, list| list.line(ui, t, Mark::None, lang.tr(S::PairNewAddress), Some(&hex(&offered)), "pair-offered"));
                    }
                    ui.add_space(4.0);
                    // The safety warning straight after the progress; the demo note last.
                    glyph_text(ui, Icon::Warning, t.warning, lang.tr(S::PairNoClose), theme::body(), t.text_primary, "pair-no-close");
                    if self.close_after_pair {
                        w::label(ui, lang.tr(S::PairClosing), theme::footnote(), t.text_secondary);
                    }
                    demo_note(ui);
                }
                PairStage::Done(Ok(addr)) => {
                    w::label(ui, lang.tr(S::PairDone), theme::body(), t.text_primary);
                    Inset::show(ui, t, |ui, list| list.line(ui, t, Mark::None, lang.tr(S::PairNewAddress), Some(&hex(&addr)), "pair-new-address"));
                    w::label(ui, lang.tr(S::PairDoneNote), theme::footnote(), t.text_secondary);
                    demo_note(ui);
                    let buttons = [w::SheetButton { text: lang.tr(S::Done), kind: Kind::Primary, enabled: true }];
                    if w::sheet_buttons(ui, t, &buttons, Some(0), false).is_some() {
                        close = true;
                    }
                }
                PairStage::Done(Err(_)) => {
                    // The recovery the core names now (after an exit, the exit's own),
                    // in Portuguese: what state the receiver is in and which button to press.
                    let rec = p.recovery().unwrap_or(Recovery::PairAgain);
                    let message = match rec {
                        Recovery::Exit => S::PairFailedExit,
                        Recovery::Unplug => S::PairFailedUnplug,
                        Recovery::PairAgain => S::PairFailedAgain,
                    };
                    if p.exiting {
                        Inset::show(ui, t, |ui, list| list.line(ui, t, Mark::Spinner, lang.tr(S::PairExiting), None, "pair-exiting"));
                    } else if matches!(p.exit_result, Some(Ok(()))) {
                        // The exit worked: the text that says so leads with a success glyph.
                        glyph_text(ui, Icon::Success, t.success, lang.tr(message), theme::body(), t.text_primary, "pair-exit-ok");
                    } else {
                        w::label(ui, lang.tr(message), theme::body(), t.text_primary);
                    }
                    w::label(ui, lang.tr(S::PairCableStillWorks), theme::footnote(), t.text_secondary);
                    // The core's English report, one block, closed until asked for.
                    let text = match p.shown_failure() {
                        Some(PairFail::Stopped(parts)) => format!("{}\nstate: {}", parts.why, parts.state),
                        Some(PairFail::Other(f)) => f.message.clone(),
                        None => String::new(),
                    };
                    w::tech_details(ui, t, &format!("pair-details-{}", p.attempt), lang.tr(S::TechDetails), &text);
                    let busy = p.exiting || !alive;
                    let recover = if rec == Recovery::Exit { S::PairExitButton } else { S::TryAgain };
                    let buttons = [
                        w::SheetButton { text: lang.tr(S::Close), kind: Kind::Neutral, enabled: !p.exiting },
                        w::SheetButton { text: lang.tr(recover), kind: Kind::Primary, enabled: !busy },
                    ];
                    // Close takes the focus when the result shows; Enter never starts anything.
                    match w::sheet_buttons(ui, t, &buttons, Some(0), false) {
                        Some(0) => close = true,
                        Some(_) if rec == Recovery::Exit => exit = true,
                        Some(_) => again = true,
                        None => {}
                    }
                }
            }
        });
        // Never closed by a click outside; Esc only when nothing runs.
        if resp.escape && p.can_close() && !matches!(p.stage, PairStage::Done(_)) {
            close = true;
        }
        // Nothing enters a running state that no worker would ever end.
        if start && p.can_start(lang) && alive {
            p.start(now);
            self.send(Cmd::Pair { cancel: p.cancel.clone() });
        }
        if recheck {
            p.check = None;
            self.send(Cmd::PairCheck);
        }
        if exit && alive {
            p.exiting = true;
            p.exit_result = None;
            self.send(Cmd::PairExit);
        }
        if again {
            p.again();
            self.send(Cmd::PairCheck);
        }
        if close && p.can_close() {
            self.pairing = None;
            self.receiver = None;
            if self.page == crate::app::Page::Receiver {
                self.send(Cmd::ReceiverStatus);
            }
            return;
        }
        self.pairing = Some(p);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rvt::pairing::FailureParts;

    fn ok_state() -> ReceiverState {
        ReceiverState { mode: 0, address: [1, 2, 3, 4], extra: [0; 4] }
    }

    #[test]
    fn start_is_disabled_until_the_exact_word_is_typed() {
        let mut p = PairModal::new();
        p.check = Some(Ok(ok_state()));
        for typed in ["", "p", "pare", "pareando", "pair", "parear!"] {
            p.typed = typed.into();
            assert!(!p.can_start(Lang::Pt), "{typed:?}");
        }
        p.typed = " Parear ".into();
        assert!(p.can_start(Lang::Pt));
        assert!(!p.can_start(Lang::En));
        p.typed = "pair".into();
        assert!(p.can_start(Lang::En));
        // the checks must have passed too
        p.check = None;
        assert!(!p.can_start(Lang::En));
    }

    #[test]
    fn running_cannot_be_closed_and_failure_offers_the_named_recovery() {
        let mut p = PairModal::new();
        assert!(p.can_close());
        p.start(1.0);
        assert!(p.running() && !p.can_close());
        let parts = FailureParts { why: "x".into(), state: "s".into(), recover: "r".into(), recovery: Recovery::Exit };
        p.finish(Err(PairFail::Stopped(parts)));
        assert!(p.can_close());
        assert_eq!(p.recovery(), Some(Recovery::Exit));
        // the recovery itself runs and cannot be closed either
        p.exiting = true;
        assert!(!p.can_close());
        p.exited(Ok(()));
        assert!(p.can_close());
        // out of pairing mode: the next step is pairing again
        assert_eq!(p.recovery(), Some(Recovery::PairAgain));
        p.again();
        assert_eq!(p.stage, PairStage::Confirm);
    }

    #[test]
    fn a_failed_exit_names_its_own_recovery() {
        let mut p = PairModal::new();
        p.start(1.0);
        let first = FailureParts { why: "x".into(), state: "s".into(), recover: "r".into(), recovery: Recovery::Exit };
        p.finish(Err(PairFail::Stopped(first)));
        p.exiting = true;
        let exit = FailureParts { why: "y".into(), state: "still pairing".into(), recover: "unplug".into(), recovery: Recovery::Unplug };
        p.exited(Err(PairFail::Stopped(exit)));
        // "Leave pairing mode" is not offered again: unplug, then "Try again"
        assert_eq!(p.recovery(), Some(Recovery::Unplug));
        match p.shown_failure() {
            Some(PairFail::Stopped(parts)) => assert_eq!(parts.state, "still pairing"),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn the_wait_has_the_core_limit() {
        assert_eq!(PairModal::limit_secs(), 35);
    }

    use crate::shot::tests::{Harness, Role};
    use eframe::egui::{Event, Key, Modifiers};

    fn enabled(h: &mut Harness, name: &str) -> Option<bool> {
        h.find(Role::Button, name).map(|b| b.enabled)
    }

    /// The pairing sheet's state, read back after the window drew it.
    fn modal(h: &Harness) -> &PairModal {
        h.app.pairing.as_ref().expect("the sheet is open")
    }

    /// "Iniciar pareamento" is enabled exactly when the checks passed and the word was
    /// typed in the field; Cancel always is. The focus starts on Cancel and Enter
    /// never starts a pairing.
    #[test]
    fn the_word_and_the_checks_gate_start() {
        let mut h = Harness::new("receiver", "pair-confirm");
        assert!(h.find(Role::Dialog, "Parear o mouse com o receptor").is_some());
        assert_eq!(h.focused_name().as_deref(), Some("Cancelar"));
        assert_eq!(enabled(&mut h, "Cancelar"), Some(true));
        assert_eq!(enabled(&mut h, "Iniciar pareamento"), Some(false));
        h.sent();
        h.tab_to("Para confirmar, digite “parear”:");
        h.step(vec![Event::Text("pare".into())]);
        assert_eq!(enabled(&mut h, "Iniciar pareamento"), Some(false), "a part of the word");
        h.step(vec![Event::Text("ar".into())]);
        assert!(modal(&h).word_ok(Lang::Pt));
        assert_eq!(enabled(&mut h, "Iniciar pareamento"), Some(true));
        // Enter in the field starts nothing, and the field keeps the focus.
        h.key(Key::Enter, Modifiers::NONE);
        assert_eq!(modal(&h).stage, PairStage::Confirm);
        assert!(!h.sent().iter().any(|c| matches!(c, Cmd::Pair { .. })));
        assert_eq!(h.focused_name().as_deref(), Some("Para confirmar, digite “parear”:"));
        // Checks running or failed: the word alone is not enough.
        h.app.pairing.as_mut().unwrap().check = None;
        assert_eq!(enabled(&mut h, "Iniciar pareamento"), Some(false));
        h.app.pairing.as_mut().unwrap().check = Some(Err(Failure { op: Op::Receiver, kind: FailKind::NotFound, message: "no receiver".into(), offset: None }));
        assert_eq!(enabled(&mut h, "Iniciar pareamento"), Some(false));
        assert_eq!(enabled(&mut h, "Conferir de novo"), Some(true));
        assert!(h.find(Role::DisclosureTriangle, "Detalhes técnicos (em inglês)").is_some_and(|n| n.expanded == Some(false)));
        let again = h.find(Role::Button, "Conferir de novo").expect("check again");
        h.click(&again);
        assert!(h.sent().iter().any(|c| matches!(c, Cmd::PairCheck)));
        assert_eq!(modal(&h).check, None);
    }

    /// With the word typed, "Iniciar pareamento" sends the pairing; Enter on the focused
    /// Cancel only cancels.
    #[test]
    fn start_sends_the_pairing_and_enter_cancels() {
        let mut h = Harness::new("receiver", "pair-ready");
        h.sent();
        h.key(Key::Enter, Modifiers::NONE);
        assert!(h.app.pairing.is_none(), "Enter answered Cancel");
        assert!(!h.sent().iter().any(|c| matches!(c, Cmd::Pair { .. })));

        let mut h = Harness::new("receiver", "pair-ready");
        h.sent();
        let start = h.find(Role::Button, "Iniciar pareamento").expect("start");
        assert!(start.enabled);
        h.click(&start);
        assert!(h.sent().iter().any(|c| matches!(c, Cmd::Pair { .. })));
        assert!(modal(&h).running());
    }

    /// The risk, the checks and the address are spoken.
    #[test]
    fn the_confirm_step_speaks_its_warning_and_checks() {
        let mut h = Harness::new("receiver", "pair-confirm");
        let nodes = h.nodes();
        let label = |text: &str| nodes.iter().any(|n| n.role == Role::Label && n.name.contains(text));
        let lang = Lang::Pt;
        assert!(label(lang.tr(S::PairRiskLead)) && label(lang.tr(S::PairRisk)), "the risk");
        for s in [S::PairRequirements, S::PairCheckOneReceiver, S::PairCheckNoCable, S::PairCheckNormalMode] {
            assert!(label(lang.tr(s)), "{}", lang.tr(s));
        }
        let Some(Ok(state)) = &modal(&h).check else { panic!("the checks passed") };
        assert!(label(&format!("{}: {}", lang.tr(S::PairCurrentAddress), hex(&state.address))), "the address");
    }

    /// While it runs there is no button and nothing closes the sheet: not Esc, not the
    /// modal's own rule. The countdown, the progress and the warning are spoken.
    #[test]
    fn a_running_pairing_cannot_be_closed() {
        let mut h = Harness::new("receiver", "pair-running");
        let nodes = h.nodes();
        assert!(!nodes.iter().any(|n| n.role == Role::Button && ["Cancelar", "Fechar", "Iniciar pareamento", "Concluir"].contains(&n.name.as_str())));
        assert!(nodes.iter().any(|n| n.role == Role::ProgressIndicator));
        assert!(nodes.iter().any(|n| n.role == Role::Label && n.name.ends_with(" s de 35 s")), "the countdown");
        assert!(nodes.iter().any(|n| n.role == Role::Label && n.name == Lang::Pt.tr(S::PairNoClose)));
        assert!(!modal(&h).can_close());
        h.key(Key::Escape, Modifiers::NONE);
        assert!(h.app.pairing.is_some(), "Esc does not close a running pairing");
    }

    /// A finished pairing: the title says how it ended, the recovery the core named is
    /// the one button besides Close, and the core's report is behind the disclosure.
    #[test]
    fn a_failure_names_its_recovery_and_hides_the_details() {
        let mut h = Harness::new("receiver", "pair-failure");
        assert!(h.find(Role::Dialog, "O pareamento parou").is_some());
        assert_eq!(enabled(&mut h, "Fechar"), Some(true));
        assert_eq!(enabled(&mut h, "Sair do modo de pareamento"), Some(true));
        assert_eq!(enabled(&mut h, "Tentar de novo"), None);
        let details = h.find(Role::DisclosureTriangle, "Detalhes técnicos (em inglês)").expect("details");
        assert_eq!(details.expanded, Some(false));
        // Esc leaves a finished sheet open, as before.
        h.key(Key::Escape, Modifiers::NONE);
        assert!(h.app.pairing.is_some());
        h.sent();
        let exit = h.find(Role::Button, "Sair do modo de pareamento").expect("exit");
        h.click(&exit);
        assert!(h.sent().iter().any(|c| matches!(c, Cmd::PairExit)));
        assert!(modal(&h).exiting && !modal(&h).can_close());
        // The exit runs: neither button takes input.
        assert_eq!(enabled(&mut h, "Fechar"), Some(false));
        assert_eq!(enabled(&mut h, "Sair do modo de pareamento"), Some(false));

        let mut h = Harness::new("receiver", "pair-exit-failed");
        assert!(h.find(Role::Dialog, "O receptor ficou em modo de pareamento").is_some());
        assert_eq!(enabled(&mut h, "Sair do modo de pareamento"), None);
        assert_eq!(enabled(&mut h, "Tentar de novo"), Some(true));
        h.sent();
        let again = h.find(Role::Button, "Tentar de novo").expect("again");
        h.click(&again);
        assert_eq!(modal(&h).stage, PairStage::Confirm);
        assert!(h.sent().iter().any(|c| matches!(c, Cmd::PairCheck)));

        let mut h = Harness::new("receiver", "pair-success");
        assert!(h.find(Role::Dialog, "Mouse pareado").is_some());
        assert!(h.nodes().iter().any(|n| n.role == Role::Label && n.name == "Novo endereço de rádio: E5 6F 21 9A"));
        let done = h.find(Role::Button, "Concluir").expect("done");
        h.click(&done);
        assert!(h.app.pairing.is_none());
    }

    /// Each new step gives its default button the focus: the result's own after a
    /// pairing started from the keyboard, Cancel after "Tentar de novo".
    #[test]
    fn each_step_takes_the_focus() {
        let mut h = Harness::new("receiver", "pair-ready");
        h.tab_to("Iniciar pareamento");
        h.key(Key::Space, Modifiers::NONE);
        assert!(modal(&h).running());
        h.app.pairing.as_mut().unwrap().finish(Ok([1, 2, 3, 4]));
        h.step(vec![]);
        assert_eq!(h.focused_name().as_deref(), Some("Concluir"));

        let mut h = Harness::new("receiver", "pair-exit-failed");
        h.tab_to("Tentar de novo");
        h.key(Key::Space, Modifiers::NONE);
        assert_eq!(modal(&h).stage, PairStage::Confirm);
        assert_eq!(h.focused_name().as_deref(), Some("Cancelar"));
    }

    /// The technical details start closed in every attempt, as the old sheet did.
    #[test]
    fn the_details_start_closed_in_each_attempt() {
        let mut h = Harness::new("receiver", "pair-exit-ok");
        let details = h.find(Role::DisclosureTriangle, "Detalhes técnicos (em inglês)").expect("details");
        h.click(&details);
        assert_eq!(h.find(Role::DisclosureTriangle, "Detalhes técnicos (em inglês)").and_then(|n| n.expanded), Some(true));
        let again = h.find(Role::Button, "Tentar de novo").expect("again");
        h.click(&again);
        assert_eq!(modal(&h).stage, PairStage::Confirm);
        h.app.pairing.as_mut().unwrap().finish(Err(failed_pairing(false).0));
        assert_eq!(h.find(Role::DisclosureTriangle, "Detalhes técnicos (em inglês)").and_then(|n| n.expanded), Some(false));
    }

    /// While it runs, the offered address is its own line, in the same words as on the
    /// result: "Novo endereço de rádio: …".
    #[test]
    fn the_running_step_names_the_offered_address() {
        let mut h = Harness::new("receiver", "pair-running");
        assert!(h.nodes().iter().any(|n| n.role == Role::Label && n.name == "Novo endereço de rádio: E5 6F 21 9A"));
    }

    /// A sheet that moves into or out of its inner scroll area (at a small window) gives
    /// its default the focus again only when the move lost it: a field keeps it.
    #[test]
    fn a_sheet_that_moves_keeps_the_focus_it_has() {
        let ctx = egui::Context::default();
        let t = *Tokens::for_theme(egui::Theme::Light);
        let field = Id::NULL.with("relaid-field");
        let mut text = String::new();
        let mut time = 0.0;
        let mut pass = |tall: bool, text: &mut String| {
            let input = egui::RawInput { screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(820.0, 560.0))), time: Some(time), ..Default::default() };
            time += 1.0 / 30.0;
            let mut out = ctx.run_ui(input, |ui| {
                w::dialog(ui.ctx(), &t, "relaid", "Sheet", theme::SHEET_FORM_WIDTH, |ui| {
                    ui.add_space(if tall { 600.0 } else { 100.0 });
                    w::text_field(ui, &t, field, text, 300.0, "Field", true, "");
                    w::sheet_buttons(ui, &t, &[w::SheetButton { text: "Cancel", kind: Kind::Neutral, enabled: true }], Some(0), false);
                });
            });
            out.textures_delta.clear();
        };
        for _ in 0..4 {
            pass(false, &mut text);
        }
        let cancel = ctx.memory(|m| m.focused()).expect("Cancel has the focus at opening");
        assert_ne!(cancel, field);
        // In the field, the move leaves the focus there.
        ctx.memory_mut(|m| m.request_focus(field));
        for tall in [false, false, true, true, true, true, false, false, false, false] {
            pass(tall, &mut text);
            assert_eq!(ctx.memory(|m| m.focused()), Some(field), "tall {tall}");
        }
        // On a button whose id the move changed, the focus comes back to the default.
        ctx.memory_mut(|m| m.surrender_focus(field));
        ctx.memory_mut(|m| m.request_focus(cancel));
        for _ in 0..2 {
            pass(false, &mut text);
        }
        for _ in 0..5 {
            pass(true, &mut text);
        }
        let now = ctx.memory(|m| m.focused());
        assert!(now.is_some() && now != Some(field), "{now:?}");
    }

    /// The Receiver page: the values are spoken, "Parear…" and the refresh button wait
    /// while something runs, and "Parear…" opens the sheet with its checks.
    #[test]
    fn the_receiver_page_opens_the_sheet() {
        let mut h = Harness::new("receiver", "normal");
        let nodes = h.nodes();
        assert!(nodes.iter().any(|n| n.role == Role::Label && n.name.starts_with("Endereço de rádio: ")));
        assert!(nodes.iter().any(|n| n.role == Role::Button && n.name == "Ler o receptor de novo" && n.enabled));
        h.sent();
        let pair = h.find(Role::Button, "Parear…").expect("pair");
        assert!(pair.enabled);
        h.click(&pair);
        assert!(h.app.pairing.is_some());
        assert!(h.sent().iter().any(|c| matches!(c, Cmd::PairCheck)));

        let mut h = Harness::new("receiver", "task");
        assert_eq!(enabled(&mut h, "Parear…"), Some(false));
        assert_eq!(enabled(&mut h, "Ler o receptor de novo"), Some(false));
    }

    /// Without a receiver the card is not called "connected", and the notice's own
    /// "Conferir de novo" reads the receiver again, as the header's button does.
    #[test]
    fn no_receiver_offers_to_check_again() {
        let mut h = Harness::new("receiver", "no-receiver");
        let nodes = h.nodes();
        assert!(nodes.iter().any(|n| n.role == Role::Label && n.name == "Estado do receptor"));
        assert!(!nodes.iter().any(|n| n.role == Role::Label && n.name == "Receptor conectado"));
        h.sent();
        let again = h.find(Role::Button, "Conferir de novo").expect("check again");
        h.click(&again);
        assert!(h.sent().iter().any(|c| matches!(c, Cmd::ReceiverStatus)));
        assert!(h.app.receiver.is_none(), "read again");
    }
}
