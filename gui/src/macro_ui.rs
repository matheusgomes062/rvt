//! The Macros page: the macros the mouse holds as a list, and the editor of one of
//! them in a detail view on the same page. Saving and deleting are immediate
//! operations through the core; an edit stays on this page until it is saved or
//! discarded from the floating bar. Recording reads only this window's own input
//! events, and only inside the marked area.

use crate::app::{App, Conn, Dialog, LeaveTo, Page, Task};
use crate::i18n::{Lang, S};
use crate::icons::{self, Icon};
use crate::labels;
use crate::shot::{PageState, Setup};
use crate::theme::{self, CONTROL_HEIGHT, CONTROL_RADIUS, ROW_PAD_X, Tokens, motion};
use crate::widgets::{self as w, Kind, Look, RowOpts, Tile, TileContent, Tone};
use crate::worker::{Cmd, MacroOp, MacroPhase};
use eframe::egui::{
    self, Align, Color32, CornerRadius, EventFilter, Frame, Id, Layout, Rect, Role, ScrollArea, Sense, Stroke, StrokeKind, Ui, UiBuilder, Vec2,
    WidgetInfo, pos2, vec2,
};
use rvt::buttons::WheelDir;
use rvt::macro_dev::MacroEntry;
use rvt::macros::{self, Event, Macro, PlayMode, What};
use rvt::profile;

/// Screenshot states of this page (`--state`).
pub const SHOT_STATES: &[PageState] = &[
    PageState {
        name: "recorded",
        idle: true,
        setup: |s| {
            edit_recorded(s);
            s.app.shot_scroll = Some(RECORDED_SCROLL);
        },
    },
    PageState {
        name: "macro-saving",
        idle: false,
        setup: |s| {
            edit_recorded(s);
            s.app.task = Some(Task::Macro { op: MacroOp::Save, phase: MacroPhase::Verifying });
        },
    },
    PageState { name: "macro-unsaved", idle: true, setup: edit_recorded },
    // The page's first screen, as "normal" shows it.
    PageState { name: "macro-list", idle: true, setup: |s| s.app.page = Page::Macros },
    PageState {
        name: "macro-detail",
        idle: true,
        setup: |s| {
            s.app.page = Page::Macros;
            let list = s.app.macros.clone().unwrap_or_default();
            s.app.macro_ed.load(&list, 0);
            s.app.macro_ed.open = true;
        },
    },
    PageState {
        name: "macro-key",
        idle: true,
        setup: |s| {
            edit_recorded(s);
            s.app.macro_ed.key_pick = Some(0);
            s.app.macro_ed.key_listening = true;
        },
    },
    // The dot pulses while recording: not idle on purpose.
    PageState {
        name: "macro-recording",
        idle: false,
        setup: |s| {
            edit_recorded(s);
            let from = s.app.macro_ed.edit.as_ref().map_or(0, |m| m.events.len());
            s.app.macro_ed.recording = Some(Recording { last: Some(0.0), full: false, from });
        },
    },
    PageState {
        name: "macro-problem",
        idle: true,
        setup: |s| {
            edit_recorded(s);
            if let Some(m) = s.app.macro_ed.edit.as_mut() {
                m.name.clear();
            }
        },
    },
    PageState {
        name: "macro-new",
        idle: true,
        setup: |s| {
            s.app.page = Page::Macros;
            s.app.new_macro();
        },
    },
    PageState { name: "macro-full", idle: true, setup: all_used },
    // The list could not be read: said where it would be, with no spinner.
    PageState {
        name: "macro-read-failed",
        idle: true,
        setup: |s| {
            s.app.page = Page::Macros;
            s.app.macros = None;
            s.app.task_outcome = Some((Icon::Error, s.app.tr(S::ReadListFailed).into(), Some("macro list: no answer".into())));
        },
    },
    PageState {
        name: "macro-damaged",
        idle: true,
        setup: |s| {
            s.app.page = Page::Macros;
            let mut list = s.app.macros.clone().unwrap_or_default();
            if let Some(e) = list.get_mut(1) {
                let name = match e {
                    MacroEntry::Macro(m) => m.name.clone(),
                    _ => "Clique duplo".into(),
                };
                *e = MacroEntry::Damaged { name, why: DAMAGED_WHY.into() };
            }
            s.app.macro_ed.load(&list, 1);
            s.app.macro_ed.open = true;
            s.app.macros = Some(list);
        },
    },
];

/// Where "recorded" scrolls to: the events of the recording.
const RECORDED_SCROLL: f32 = 330.0;
/// The core's words for a position that cannot be read (screenshots).
const DAMAGED_WHY: &str = "event 3: unknown code 0x7F";

/// Macro 3 open with a recording in it that is not saved yet.
fn edit_recorded(s: &mut Setup) {
    s.app.page = Page::Macros;
    let list = s.app.macros.clone().unwrap_or_default();
    s.app.macro_ed.load(&list, 2);
    s.app.macro_ed.open = true;
    s.app.macro_ed.edit = Some(Macro {
        name: "Salvar e fechar".into(),
        mode: PlayMode::Repeat(1),
        events: vec![
            Event::key(0xE0, true, 84),
            Event::key(0x16, true, 112),
            Event::key(0x16, false, 61),
            Event::key(0xE0, false, 430),
            Event::button(0, true, 96),
            Event::button(0, false, 250),
            Event::wheel(WheelDir::Down, 35),
            Event::key(0x29, true, 0),
        ],
    });
}

/// Every position in use, one of them damaged: "Nova macro" has nowhere to go.
fn all_used(s: &mut Setup) {
    s.app.page = Page::Macros;
    let have: Vec<Macro> = s.app.macros.iter().flatten().filter_map(|e| if let MacroEntry::Macro(m) = e { Some(m.clone()) } else { None }).collect();
    let names = [
        "Copiar e colar", "Clique duplo", "Salvar e fechar", "Desfazer", "Captura", "Nova aba", "Fechar aba", "Mudo", "Recarregar", "Rolar", "Refazer",
        "Selecionar tudo",
    ];
    let list = names
        .iter()
        .take(macros::COUNT)
        .enumerate()
        .map(|(i, name)| {
            if i == 4 {
                return MacroEntry::Damaged { name: (*name).into(), why: DAMAGED_WHY.into() };
            }
            let mut m = have.get(i % have.len().max(1)).cloned().unwrap_or_else(|| Macro::empty(name));
            m.name = (*name).into();
            MacroEntry::Macro(m)
        })
        .collect();
    s.app.macros = Some(list);
}

/// A row of the events timeline.
const EVENT_ROW: f32 = theme::ROW_MIN_HEIGHT;
/// The widest "which" control (a key, a mouse button); the room left goes before the wait.
const WHICH_MAX: f32 = 200.0;
/// Between the controls of an event row, and between its icon buttons.
const EVENT_GAP: f32 = 8.0;
const ICON_GAP: f32 = 2.0;
/// The label of a pop-up button starts this far in: static text in its column too.
const MENU_TEXT_X: f32 = 12.0;
/// What a pop-up button adds to its widest label: padding, chevron and gap.
const MENU_EXTRA: f32 = 2.0 * 12.0 + 14.0 + 6.0;
/// Up and Down in a wait field.
const WAIT_STEP: u32 = 10;
/// The name field of the "Geral" group.
const NAME_W: f32 = 240.0;
/// The capture area and the room around it in its row.
const AREA_H: f32 = 88.0;
const AREA_INSET_Y: f32 = 12.0;
/// The name's byte count shows from this many bytes on.
pub(crate) const NAME_NEAR: usize = profile::NAME_LEN - 4;
/// One beat of the recording dot, in seconds.
const PULSE: f64 = 1.6;
/// The key list of the key sheet: six rows, fewer (never under three) when the
/// window is too short for the whole sheet, which counts this much besides the list.
const KEY_LIST_H: f32 = 264.0;
const KEY_LIST_MIN: f32 = 132.0;
const KEY_SHEET_REST: f32 = 340.0;
/// The glyph of a footer line.
const NOTE_GLYPH: f32 = 14.0;
/// The "Adicionar evento" menu.
const ADD_MENU_W: f32 = 200.0;
/// The back button sits this far left of the column, so its chevron lines up with
/// the title under it; then this gap to the title.
const BACK_X: f32 = -3.0;
const BACK_GAP: f32 = 2.0;
/// A control that cannot be used now, as the widgets dim one.
const DISABLED: f32 = 0.4;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct MacroEditor {
    /// 0-based position.
    pub selected: usize,
    /// What the mouse holds at the selected position (`None`: nothing).
    pub base: Option<Macro>,
    /// The working copy (`None`: nothing is being edited).
    pub edit: Option<Macro>,
    /// The position holds a name but a body that is not a macro: the core's reason.
    pub damaged: Option<String>,
    pub recording: Option<Recording>,
    /// The event whose key is being chosen in the key dialog.
    pub key_pick: Option<usize>,
    pub key_listening: bool,
    pub key_search: String,
    /// The key sheet's list is one tab stop: which row it is.
    key_rows: crate::picker::RowCursor,
    /// The number field being typed in.
    pub buffer: Option<(Id, String)>,
    /// A delete was refused: the buttons that use the macro, in words.
    pub refusal: Option<String>,
    /// The detail view of `selected` is open (otherwise the page shows the list).
    pub open: bool,
    loaded: bool,
    /// The control the keyboard focus goes to when it is drawn next, because the one
    /// that had it went away with its own action.
    refocus: Option<Refocus>,
    /// This pass drew the detail view's title. The list drawn under it (going back
    /// moves on in the middle of a pass) is laid out one title too low, with other
    /// ids: the row it focuses waits for the next pass.
    title_detail: bool,
    /// How far the list was scrolled when a macro was opened from it.
    list_offset: f32,
}

/// Where the keyboard focus lands after a keyboard action removed its control.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Refocus {
    /// The back button, after a macro was opened from the list.
    Back,
    /// The row of this position in the list, after going back.
    Row(usize),
    /// "Adicionar evento", after an event was added or the only one removed.
    Add,
    /// The remove button of this event, after the last event was removed.
    Remove(usize),
    /// "Gravar", after recording stopped.
    Record,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Recording {
    /// Input time of the last event taken, to measure the wait after it.
    pub last: Option<f64>,
    /// The body would pass the limit: recording stopped taking events.
    pub full: bool,
    /// How many events the macro had when recording started.
    pub from: usize,
}

impl MacroEditor {
    /// The edit differs from what the mouse holds.
    pub fn dirty(&self) -> bool {
        self.edit.is_some() && self.edit != self.base
    }

    /// Take the list just read. An unsaved edit is never replaced.
    pub fn sync(&mut self, list: &[MacroEntry]) {
        if self.dirty() && self.loaded {
            return;
        }
        // A refusal that just came in stays until the user moves on.
        let refusal = self.refusal.take();
        self.load(list, self.selected);
        self.refusal = refusal;
    }

    pub fn load(&mut self, list: &[MacroEntry], n: usize) {
        self.selected = n;
        self.loaded = true;
        self.recording = None;
        self.buffer = None;
        self.damaged = None;
        self.refusal = None;
        self.refocus = None;
        match list.get(n) {
            Some(MacroEntry::Macro(m)) => {
                self.base = Some(m.clone());
                self.edit = Some(m.clone());
            }
            Some(MacroEntry::Damaged { why, .. }) => {
                self.base = None;
                self.edit = None;
                self.damaged = Some(why.clone());
            }
            _ => {
                self.base = None;
                self.edit = None;
            }
        }
    }

    /// A save or delete went through.
    pub fn saved(&mut self, n: usize, op: MacroOp) {
        if n != self.selected {
            return;
        }
        match op {
            MacroOp::Save => self.base = self.edit.clone(),
            MacroOp::Delete => {
                self.base = None;
                self.edit = None;
            }
        }
        self.damaged = None;
    }

    pub fn stop_recording(&mut self) {
        self.recording = None;
    }

    /// The window lost the keyboard (Alt+Tab, a click elsewhere): stop recording, and
    /// drop the presses recorded since it started whose release went to another
    /// window, so the macro never leaves a key or button held down.
    pub fn focus_lost(&mut self) {
        self.key_listening = false;
        let Some(rec) = self.recording.take() else { return };
        let Some(m) = self.edit.as_mut() else { return };
        let mut i = m.events.len();
        while i > rec.from.min(m.events.len()) {
            i -= 1;
            let e = m.events[i];
            let held = e.down && matches!(e.what, What::Key(_) | What::Button(_));
            if held && !m.events[i + 1..].iter().any(|x| x.what == e.what && !x.down) {
                m.events.remove(i);
            }
        }
    }

    /// Append an event while recording, measuring the wait after the previous one.
    pub fn record(&mut self, e: Event, now: f64) {
        let Some(rec) = self.recording.as_mut() else { return };
        let Some(m) = self.edit.as_mut() else { return };
        // A release whose press came before the recording (the Enter that pressed
        // "Gravar", a key already held) would play as a stray key-up: left out.
        if !e.down && matches!(e.what, What::Key(_) | What::Button(_)) {
            let held = m.events[rec.from.min(m.events.len())..].iter().filter(|x| x.what == e.what).fold(0i32, |n, x| if x.down { n + 1 } else { n - 1 });
            if held <= 0 {
                return;
            }
        }
        if m.body_len() + e.size() > macros::MAX_BODY {
            rec.full = true;
            return;
        }
        if let (Some(last), Some(prev)) = (rec.last, m.events.last_mut()) {
            let ms = ((now - last) * 1000.0).round().clamp(0.0, f64::from(macros::MAX_WAIT));
            prev.wait_ms = ms as u16;
        }
        m.events.push(e);
        rec.last = Some(now);
    }
}

/// How a name stands against the core's rule: its byte count and, when it cannot be
/// written as it is, why.
pub fn name_check(lang: crate::i18n::Lang, name: &str) -> (usize, Option<String>, bool) {
    let bytes = name.trim_matches(' ').len();
    match profile::encode_name(name) {
        Ok(e) if e.cut => (bytes, Some(lang.fill(S::NameCut, &[&e.text])), true),
        Ok(_) => (bytes, None, true),
        Err(_) if name.trim_matches(' ').is_empty() => (bytes, Some(lang.tr(S::NameEmpty).into()), false),
        Err(_) => (bytes, Some(lang.tr(S::NameControl).into()), false),
    }
}

/// The mouse button of a pointer button, as the macro events number them.
fn button_index(b: egui::PointerButton) -> u8 {
    match b {
        egui::PointerButton::Primary => 0,
        egui::PointerButton::Secondary => 1,
        egui::PointerButton::Middle => 2,
        egui::PointerButton::Extra1 => 3,
        egui::PointerButton::Extra2 => 4,
    }
}

/// The wheel directions in the order the direction menu lists them.
const WHEEL_DIRS: [WheelDir; 4] = [WheelDir::Up, WheelDir::Down, WheelDir::Left, WheelDir::Right];

fn wheel_names(lang: Lang) -> Vec<String> {
    [S::WheelShortUp, S::WheelShortDown, S::WheelShortLeft, S::WheelShortRight].iter().map(|&s| lang.tr(s).to_string()).collect()
}

fn press_names(lang: Lang) -> Vec<String> {
    vec![lang.tr(S::EvPress).to_string(), lang.tr(S::EvRelease).to_string()]
}

/// The glyph of an event's tile.
fn event_icon(what: What) -> Icon {
    match what {
        What::Key(_) => Icon::Keyboard,
        What::Wheel(_) => Icon::Wheel,
        What::Button(_) | What::Move { .. } | What::Pointer { .. } => Icon::Mouse,
        _ => Icon::Ellipsis,
    }
}

/// Where an event row puts things, from the card's left edge, measured once per frame
/// so every row lines up.
struct EventColumns {
    which_x: f32,
    which_w: f32,
    what_x: f32,
    what_w: f32,
    wait_x: f32,
    wait_w: f32,
    icons_x: f32,
    icons_w: f32,
}

impl EventColumns {
    /// The separator under an event starts at its "which", after the tile.
    const LABEL_X: f32 = ROW_PAD_X + theme::TILE_SMALL + theme::ROW_LEAD_GAP;

    fn measure(ui: &Ui, lang: Lang, width: f32) -> EventColumns {
        // Every "what" menu as wide as the widest choice of any kind of event.
        let widest = press_names(lang).iter().chain(wheel_names(lang).iter()).map(|o| w::text_width(ui, o, theme::body_medium())).fold(0.0, f32::max);
        let what_w = (widest + MENU_EXTRA).max(theme::BUTTON_MIN_WIDTH).ceil();
        // The field's own padding (10 each side) and the gap before the unit (4).
        let wait_w = (w::text_width(ui, &macros::MAX_WAIT.to_string(), theme::body()) + w::text_width(ui, lang.tr(S::MsUnit), theme::body()) + 24.0 + 4.0).ceil();
        let icons_w = 3.0 * theme::ICON_BUTTON + 2.0 * ICON_GAP;
        let icons_x = width - ROW_PAD_X - icons_w;
        let wait_x = icons_x - EVENT_GAP - wait_w;
        let which_x = Self::LABEL_X;
        // The first frames can be tiny: never a negative or crossing width.
        let which_w = (wait_x - EVENT_GAP - what_w - EVENT_GAP - which_x).min(WHICH_MAX).max(1.0);
        let what_x = which_x + which_w + EVENT_GAP;
        EventColumns { which_x, which_w, what_x, what_w, wait_x, wait_w, icons_x, icons_w }
    }
}

impl App {
    /// Recording may run only on the Macros page of a connected mouse, with nothing
    /// open over it.
    pub fn recording_blocked(&self) -> bool {
        self.page != Page::Macros
            || self.conn != Conn::Connected
            || self.dialog.is_some()
            || self.picker.is_some()
            || self.macro_ed.key_pick.is_some()
            || self.pairing.is_some()
            || self.close_ask
    }

    /// Select another position, asking first when the edit has unsaved changes.
    pub fn select_macro(&mut self, n: usize) {
        if n == self.macro_ed.selected && self.macro_ed.loaded {
            return;
        }
        // Never record behind a dialog: its keys and clicks are not the macro's.
        self.macro_ed.stop_recording();
        if self.macro_ed.dirty() {
            self.dialog = Some(Dialog::LeaveMacro { to: LeaveTo::Macro(n) });
            return;
        }
        let list = self.macros.clone().unwrap_or_default();
        self.macro_ed.load(&list, n);
    }

    /// The detail view shows: a macro, or a position that cannot be read, is open.
    pub fn macro_detail(&self) -> bool {
        self.macro_ed.open && (self.macro_ed.edit.is_some() || self.macro_ed.damaged.is_some())
    }

    /// The first pass after the list arrives selects the first position; an open view
    /// whose macro went away (deleted, a new one discarded) goes back to the list.
    fn settle_macro_view(&mut self) {
        let Some(list) = &self.macros else { return };
        if !self.macro_ed.loaded {
            let list = list.clone();
            self.macro_ed.load(&list, 0);
        }
        if self.macro_ed.open && !self.macro_detail() {
            self.macro_ed.open = false;
        }
    }

    /// Open position `n` from the list; `by_key`: from the keyboard, which then goes on
    /// in the detail view at the back button.
    fn open_macro(&mut self, n: usize, by_key: bool) {
        self.select_macro(n);
        // An unsaved edit elsewhere asks first; the list stays until it is answered.
        if self.dialog.is_none() {
            self.macro_ed.open = true;
            self.macro_ed.refocus = by_key.then_some(Refocus::Back);
        }
    }

    /// "Nova macro": an empty macro in the first free position, opened.
    pub fn new_macro(&mut self) {
        let Some(n) = self.macros.as_ref().and_then(|l| l.iter().position(|e| matches!(e, MacroEntry::Empty))) else { return };
        self.select_macro(n);
        if self.dialog.is_some() {
            return;
        }
        self.macro_ed.edit = Some(Macro::empty(&self.fill(S::MacroDefaultName, &[&(n + 1).to_string()])));
        self.macro_ed.open = true;
    }

    /// The back button: to the list, asking first when the macro has unsaved changes,
    /// as leaving the page does. `by_key`: the keyboard goes on at the macro's row.
    fn back_to_list(&mut self, by_key: bool) {
        // The title is drawn before the fields: a number still being typed counts now,
        // or it would be lost with the view without a question.
        self.commit_macro_typed();
        self.macro_ed.buffer = None;
        // Never record behind a dialog: its keys and clicks are not the macro's.
        self.macro_ed.stop_recording();
        if self.macro_ed.dirty() {
            self.dialog = Some(Dialog::LeaveMacro { to: LeaveTo::List });
            return;
        }
        self.close_macro();
        self.macro_ed.refocus = by_key.then_some(Refocus::Row(self.macro_ed.selected));
    }

    /// Back to the list; the edit, if any, was saved or discarded.
    pub fn close_macro(&mut self) {
        self.macro_ed.open = false;
        self.macro_ed.buffer = None;
        self.macro_ed.recording = None;
        self.macro_ed.refusal = None;
        self.macro_ed.refocus = None;
    }

    /// The page's title block. The frame asks the page for it, so the detail view can
    /// show its own: a back button to the list above the macro's name.
    pub fn macros_title(&mut self, ui: &mut Ui, t: &Tokens) {
        self.settle_macro_view();
        self.follow_view(ui);
        self.macro_ed.title_detail = self.macro_detail();
        if !self.macro_detail() {
            self.default_title(ui, t);
            return;
        }
        let n = self.macro_ed.selected;
        let slot = self.fill(S::MacroN, &[&(n + 1).to_string()]);
        let name = match (&self.macro_ed.edit, self.macros.as_ref().and_then(|l| l.get(n))) {
            (Some(m), _) => m.name.clone(),
            (None, Some(MacroEntry::Damaged { name, .. })) => name.clone(),
            _ => String::new(),
        };
        if let Some(by_key) = self.back_button(ui, t) {
            self.back_to_list(by_key);
            self.follow_view(ui);
        }
        // Without a name (or with the position's own) the position stands in, once, over
        // what the list says of it: two lines either way, so typing the first letter of
        // a name never moves the page under the caret.
        if name.trim().is_empty() || name.trim() == slot {
            let summary = match &self.macro_ed.edit {
                Some(m) => macro_summary(self.lang, m),
                None => self.tr(S::MacroDamagedSub).to_string(),
            };
            w::title_block(ui, t, &slot, Some(&summary));
        } else {
            w::title_block(ui, t, &name, Some(&slot));
        }
    }

    /// The list and the detail view share the page's scroll area: a macro that opens
    /// starts at its top, and the list comes back where it was. Called with the page's
    /// column; a switch made on the page scrolls in the same pass, so no frame shows
    /// the new view at the old position (one made elsewhere, a sheet's, one pass later).
    fn follow_view(&self, ui: &Ui) {
        let view = self.macro_detail().then_some(self.macro_ed.selected);
        let id = Id::NULL.with("macro-view");
        let last = ui.ctx().data(|d| d.get_temp::<Option<usize>>(id));
        ui.ctx().data_mut(|d| d.insert_temp(id, view));
        // The page's first pass keeps its scroll position (a screenshot's, the last one).
        if last.is_none_or(|last| last == view) {
            return;
        }
        let target = if view.is_some() { 0.0 } else { self.macro_ed.list_offset };
        // A positive delta moves the content down.
        ui.scroll_with_delta_animation(vec2(0.0, page_offset(ui) - target), egui::style::ScrollAnimation::none());
    }

    /// "‹ Macros" above the title; returns Some when clicked, true when from the
    /// keyboard.
    fn back_button(&mut self, ui: &mut Ui, t: &Tokens) -> Option<bool> {
        let text = self.tr(S::MacrosTitle);
        let a11y = self.tr(S::BackToMacros);
        let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), CONTROL_HEIGHT), Sense::hover());
        let r = Rect::from_min_size(pos2(row.left() + BACK_X, row.top()), vec2(w::button_width(ui, text, Kind::Plain, Some(Icon::ChevronLeft)), CONTROL_HEIGHT));
        let resp = w::place(ui, r, Layout::left_to_right(Align::Center), |ui| w::button_icon(ui, t, Icon::ChevronLeft, text, a11y, Kind::Plain, true));
        if self.macro_ed.refocus == Some(Refocus::Back) {
            self.macro_ed.refocus = None;
            resp.request_focus();
        }
        ui.add_space(BACK_GAP);
        resp.clicked().then(|| resp.has_focus())
    }

    /// Save the macro being edited: the floating bar and Ctrl+S.
    pub fn save_macro(&mut self) {
        self.commit_macro_typed();
        if !self.macro_can_save() {
            return;
        }
        let Some(m) = self.macro_ed.edit.clone() else { return };
        let n = self.macro_ed.selected;
        self.macro_ed.recording = None;
        self.macro_ed.refusal = None;
        self.start_task(Task::Macro { op: MacroOp::Save, phase: MacroPhase::Writing }, Cmd::SaveMacro { n, m });
    }

    /// A number still being typed (a wait, the repeat count) counts: saving takes it,
    /// as its field would when it loses the focus.
    fn commit_macro_typed(&mut self) {
        let Some((id, text)) = self.macro_ed.buffer.clone() else { return };
        let n = self.macro_ed.selected;
        let Some(m) = self.macro_ed.edit.as_mut() else { return };
        apply_typed(m, n, id, &text);
    }

    /// The edit can be written now: it differs from the mouse, the core takes it, and
    /// nothing records or writes.
    pub fn macro_can_save(&self) -> bool {
        self.editable()
            && self.macro_ed.dirty()
            && self.macro_ed.recording.is_none()
            && self.macro_ed.edit.as_ref().is_some_and(|m| macro_problem(self.lang, m).is_none())
    }

    /// Back to what the mouse holds.
    pub fn discard_macro(&mut self) {
        self.macro_ed.edit = self.macro_ed.base.clone();
        self.macro_ed.buffer = None;
        self.macro_ed.recording = None;
    }

    pub fn page_macros(&mut self, ui: &mut Ui, t: &Tokens) {
        let Some(list) = self.macros.clone() else {
            // A read that failed says so where the list would be, and the spinner stops
            // (it would turn for ever); the bar's Atualizar reads again.
            let failed = matches!(&self.task_outcome, Some((Icon::Error, text, _)) if text.as_str() == self.tr(S::ReadListFailed));
            let text = self.tr(if failed { S::MacrosLoadFailed } else { S::MacrosLoading });
            // The list's own header stays, so the card does not jump when the list arrives.
            w::group(ui, t, Some(self.tr(S::MacrosOnMouse)), None, |ui, g| {
                g.custom(ui, theme::ROW_MIN_HEIGHT, ROW_PAD_X, |ui, r| {
                    let s = Rect::from_center_size(pos2(r.left() + ROW_PAD_X + theme::SPINNER / 2.0, r.center().y), Vec2::splat(theme::SPINNER));
                    if failed {
                        icons::paint(ui.painter(), s.center(), theme::GLYPH, Icon::Error, t.danger);
                    } else {
                        w::place(ui, s, Layout::left_to_right(Align::Center), |ui| w::spinner(ui, t, theme::SPINNER, text));
                    }
                    let color = if failed { t.text_primary } else { t.text_secondary };
                    let g = w::galley(ui, text, theme::body(), color, (r.right() - ROW_PAD_X - s.right() - 8.0).max(1.0));
                    let at = Rect::from_min_size(pos2(s.right() + 8.0, (r.center().y - g.size().y / 2.0).round()), g.size());
                    w::paint_label(ui, at, g, color, "macros-loading");
                });
            });
            return;
        };
        self.settle_macro_view();
        if self.macro_detail() {
            self.macro_detail_view(ui, t, &list);
        } else {
            self.macro_list(ui, t, &list);
        }
    }

    /// The list: one row per used position, then "Nova macro".
    fn macro_list(&mut self, ui: &mut Ui, t: &Tokens, list: &[MacroEntry]) {
        let lang = self.lang;
        let used = list.iter().filter(|e| !matches!(e, MacroEntry::Empty)).count();
        let free = list.iter().any(|e| matches!(e, MacroEntry::Empty));
        let max = lang.int(macros::MAX_BODY as u64);
        let footer = if free {
            lang.fill(S::MacrosUsed, &[&used.to_string(), &list.len().to_string(), &max])
        } else {
            lang.fill(S::MacrosFull, &[&list.len().to_string(), &max])
        };
        let enabled = self.editable();
        let mut open = None;
        let mut create = None;
        let settled = !self.macro_ed.title_detail;
        let focus = match self.macro_ed.refocus {
            Some(Refocus::Row(i)) if settled => Some(i),
            _ => None,
        };
        let offset = page_offset(ui);
        w::group(ui, t, Some(lang.tr(S::MacrosOnMouse)), Some(&footer), |ui, g| {
            for (i, e) in list.iter().enumerate() {
                let Some(resp) = macro_row(ui, t, g, lang, i, e) else { continue };
                if focus == Some(i) {
                    resp.request_focus();
                }
                if resp.clicked() {
                    open = Some((i, resp.has_focus()));
                }
            }
            // Disabled, not hidden, when every position is used: the footer says why. Its
            // label keeps the names' edge, its glyph the tiles' column.
            let resp = g.action_in_column(ui, lang.tr(S::NewMacro), Icon::Plus, theme::TILE_MEDIUM, enabled && free);
            if resp.clicked() {
                create = Some(resp.has_focus());
            }
        });
        if focus.is_some() {
            self.macro_ed.refocus = None;
        }
        if open.is_some() || create.is_some() {
            self.macro_ed.list_offset = offset;
        }
        if let Some((i, by_key)) = open {
            self.open_macro(i, by_key);
        } else if let Some(by_key) = create {
            self.new_macro();
            if by_key && self.macro_detail() {
                self.macro_ed.refocus = Some(Refocus::Back);
            }
        }
        self.follow_view(ui);
    }

    /// The editor of the open macro, or what can be done with a position that cannot
    /// be read.
    fn macro_detail_view(&mut self, ui: &mut Ui, t: &Tokens, list: &[MacroEntry]) {
        let n = self.macro_ed.selected;
        let enabled = self.editable();
        let exists = matches!(list.get(n), Some(MacroEntry::Macro(_) | MacroEntry::Damaged { .. }));
        if let Some(r) = self.macro_ed.refusal.clone() {
            w::notice(ui, t, Tone::Danger, &r, None);
            ui.add_space(theme::GROUP_GAP);
        }
        let Some(mut m) = self.macro_ed.edit.clone() else {
            let why = self.macro_ed.damaged.clone().unwrap_or_default();
            self.damaged_view(ui, t, n, &why, enabled);
            return;
        };
        let recording = self.macro_ed.recording.is_some();
        // A name the core refuses is said by its own note under "Geral"; any other
        // problem under the events.
        let problem = macro_problem(self.lang, &m);
        let body_problem = if name_check(self.lang, &m.name).2 { problem.as_deref() } else { None };
        self.general_group(ui, t, &mut m, enabled);
        ui.add_space(theme::GROUP_GAP);
        // While recording the rows only grow: no control takes a click or a key.
        self.events_group(ui, t, &mut m, enabled && !recording, body_problem);
        ui.add_space(theme::GROUP_GAP);
        let record = self.recording_group(ui, t, &mut m, enabled);
        let mut delete = false;
        if exists {
            ui.add_space(theme::GROUP_GAP);
            w::card_group(ui, t, |ui, g| {
                delete = g.action(ui, self.tr(S::DeleteMacroButton), None, true, enabled && !recording).clicked();
            });
        }
        match record {
            Some(true) if self.macro_ed.recording.is_none() => {
                self.macro_ed.recording = Some(Recording { last: None, full: false, from: m.events.len() });
            }
            Some(false) => self.macro_ed.recording = None,
            _ => {}
        }
        self.macro_ed.edit = Some(m);
        if delete {
            self.dialog = Some(Dialog::DeleteMacro { n });
        }
    }

    /// Name, playback and the repeat count, with what the name needs in the footer.
    fn general_group(&mut self, ui: &mut Ui, t: &Tokens, m: &mut Macro, enabled: bool) {
        let lang = self.lang;
        let n = self.macro_ed.selected;
        let (bytes, note, _) = name_check(lang, &m.name);
        w::section_header(ui, t, lang.tr(S::GeneralGroup));
        // The labels dim with their controls while the macro is checked or saved.
        let row = RowOpts { disabled: !enabled, ..Default::default() };
        w::card_group(ui, t, |ui, g| {
            let label = lang.tr(S::MacroName);
            let name_w = NAME_W.min(ui.available_width() - 2.0 * ROW_PAD_X - 120.0).max(1.0);
            let id = Id::NULL.with(("macro-name", n));
            // Never a name-like placeholder: an empty field must not look filled in.
            let hint = lang.tr(S::MacroNameHint);
            g.control(ui, label, name_w, row, |ui| w::text_field(ui, t, id, &mut m.name, name_w, label, enabled, hint));

            let opts = vec![lang.tr(S::PlayRepeat).to_string(), lang.tr(S::PlayToggleShort).to_string(), lang.tr(S::PlayHeldShort).to_string()];
            let sel = Some(match m.mode {
                PlayMode::Repeat(_) => 0,
                PlayMode::Toggle => 1,
                PlayMode::WhileHeld => 2,
            });
            let label = lang.tr(S::MacroPlay);
            let cw = w::segmented_width(ui, &opts);
            if let Some(i) = g.control(ui, label, cw, row, |ui| w::segmented(ui, t, "macro-play", &opts, &[enabled; 3], sel, label)) {
                m.mode = match i {
                    0 => PlayMode::Repeat(match m.mode {
                        PlayMode::Repeat(k) => k,
                        _ => 1,
                    }),
                    1 => PlayMode::Toggle,
                    _ => PlayMode::WhileHeld,
                };
            }

            if let PlayMode::Repeat(k) = m.mode {
                let label = lang.tr(S::RepeatTimes);
                let unit = lang.tr(if k == 1 { S::RepeatTimeUnit } else { S::RepeatTimesUnit });
                // Wide enough for the largest count and the longer unit, so the field
                // keeps its size whatever the count.
                let longer = [S::RepeatTimeUnit, S::RepeatTimesUnit].map(|s| w::text_width(ui, lang.tr(s), theme::body())).into_iter().fold(0.0, f32::max);
                let fw = (w::text_width(ui, &macros::MAX_REPEAT.to_string(), theme::body()) + longer + 24.0 + 4.0).ceil();
                let id = Id::NULL.with(("macro-repeat", n));
                let max = u32::from(macros::MAX_REPEAT);
                let typed = g.control(ui, label, fw, row, |ui| {
                    let field = w::NumberField { id, value: u32::from(k), width: fw, name: label, enabled, unit: Some(unit), step: 1, min: 1, max };
                    macro_number(ui, t, field, &mut self.macro_ed.buffer, m, n)
                });
                if let Some(v) = typed {
                    m.mode = PlayMode::Repeat(v.clamp(1, max) as u16);
                }
            }
        });
        let mut lines: Vec<(Option<(Icon, Color32)>, String, Color32)> = Vec::new();
        if let Some(note) = note {
            // A name the mouse shortens is a warning; one it cannot take is an error.
            let (icon, color) = if bytes == 0 || bytes <= profile::NAME_LEN { (Icon::Error, t.danger) } else { (Icon::Warning, t.warning) };
            lines.push((Some((icon, color)), note, color));
        }
        if bytes >= NAME_NEAR {
            lines.push((None, lang.fill(S::MacroNameBytes, &[&bytes.to_string(), &profile::NAME_LEN.to_string()]), t.text_secondary));
        }
        if m.mode == PlayMode::Toggle {
            lines.push((None, lang.tr(S::ToggleNote).to_string(), t.text_secondary));
        }
        footer_lines(ui, &lines, "macro-general");
    }

    /// The events as a timeline, "Adicionar evento" under them, the size in the footer.
    fn events_group(&mut self, ui: &mut Ui, t: &Tokens, m: &mut Macro, enabled: bool, problem: Option<&str>) {
        let lang = self.lang;
        w::section_header(ui, t, lang.tr(S::MacroEvents));
        let cols = EventColumns::measure(ui, lang, ui.available_width());
        let mut action: Option<(usize, i32)> = None; // (row, -1 up / 1 down / 0 remove)
        let mut add = None;
        w::card_group(ui, t, |ui, g| {
            if m.events.is_empty() {
                g.custom(ui, theme::ROW_MIN_HEIGHT, ROW_PAD_X, |ui, r| {
                    let g = w::galley(ui, lang.tr(S::MacroNoEvents), theme::body(), t.text_secondary, (r.width() - 2.0 * ROW_PAD_X).max(1.0));
                    let at = Rect::from_min_size(pos2(r.left() + ROW_PAD_X, (r.center().y - g.size().y / 2.0).round()), g.size());
                    w::paint_label(ui, at, g, t.text_secondary, "macro-no-events");
                });
            }
            // Every event as a row; a long recording makes the page longer.
            for i in 0..m.events.len() {
                g.custom(ui, EVENT_ROW, EventColumns::LABEL_X, |ui, r| self.event_row(ui, t, r, &cols, m, i, enabled, &mut action));
            }
            let focus = self.macro_ed.refocus == Some(Refocus::Add);
            if focus {
                self.macro_ed.refocus = None;
            }
            add = add_event_row(ui, t, g, lang, m, enabled, focus);
        });
        let len = m.body_len();
        let mut lines = vec![(None, lang.fill(S::MacroSize, &[&lang.int(len as u64), &lang.int(macros::MAX_BODY as u64)]), t.text_secondary)];
        if let Some(p) = problem {
            lines.push((Some((Icon::Error, t.danger)), p.to_string(), t.danger));
        }
        footer_lines(ui, &lines, "macro-events");
        match action {
            Some((i, -1)) => m.events.swap(i, i - 1),
            Some((i, 1)) => m.events.swap(i, i + 1),
            Some((i, _)) => {
                m.events.remove(i);
                self.macro_ed.buffer = None;
            }
            None => {}
        }
        // The rows the new events push down move the add row's id: the keyboard finds
        // it again in the next pass.
        if add.is_some_and(|(_, by_key)| by_key) {
            self.macro_ed.refocus = Some(Refocus::Add);
        }
        match add.map(|(k, _)| k) {
            Some(0) => {
                m.events.push(Event::key(0x04, true, 20));
                m.events.push(Event::key(0x04, false, 20));
            }
            Some(1) => {
                m.events.push(Event::button(0, true, 20));
                m.events.push(Event::button(0, false, 20));
            }
            Some(_) => m.events.push(Event::wheel(WheelDir::Down, 20)),
            None => {}
        }
    }

    /// One event: its kind as a tile, which key or button (a menu, or the key sheet),
    /// what happens (a menu), the wait after it, and move up, move down and remove.
    /// Created left to right, so Tab meets them in that order.
    #[allow(clippy::too_many_arguments)]
    fn event_row(&mut self, ui: &mut Ui, t: &Tokens, r: Rect, cols: &EventColumns, m: &mut Macro, i: usize, enabled: bool, action: &mut Option<(usize, i32)>) {
        let lang = self.lang;
        let n = m.events.len();
        let e = m.events[i];
        let no = (i + 1).to_string();
        let cy = r.center().y;
        let at = |x: f32, width: f32| Rect::from_min_size(pos2(r.left() + x, cy - CONTROL_HEIGHT / 2.0), vec2(width.max(1.0), CONTROL_HEIGHT));
        let tile = Rect::from_center_size(pos2(r.left() + ROW_PAD_X + theme::TILE_SMALL / 2.0, cy), Vec2::splat(theme::TILE_SMALL));
        w::paint_tile(ui.painter(), tile, &Tile::neutral(t, TileContent::Icon(event_icon(e.what)), theme::TILE_SMALL), None);
        let which = at(cols.which_x, cols.which_w);
        let what = at(cols.what_x, cols.what_w);
        let press = Some(usize::from(!e.down));
        let action_name = lang.fill(S::EvActionA11y, &[&no]);
        match e.what {
            What::Key(k) => {
                let label = labels::key_label(lang, k);
                let spoken = format!("{}: {label}", lang.fill(S::EventKeyTitle, &[&no]));
                if let Some(by_key) = key_button(ui, t, which, &label, &spoken, enabled) {
                    self.macro_ed.key_pick = Some(i);
                    // Opened from the keyboard, the sheet starts in its search: listening
                    // would take the very next key, Tab included, as the choice.
                    self.macro_ed.key_listening = !by_key;
                    self.macro_ed.key_search.clear();
                    self.macro_ed.key_rows = Default::default();
                }
                if let Some(c) = menu_at(ui, t, what, &format!("ev-action-{i}"), &press_names(lang), press, &action_name, enabled) {
                    m.events[i].down = c == 0;
                }
            }
            What::Button(b) => {
                let names: Vec<String> = (0..5).map(|k| labels::mouse_button_label(lang, k)).collect();
                let name = lang.fill(S::EvButtonA11y, &[&no]);
                if let Some(c) = menu_at(ui, t, which, &format!("ev-button-{i}"), &names, Some(usize::from(b.min(4))), &name, enabled) {
                    m.events[i].what = What::Button(c as u8);
                }
                if let Some(c) = menu_at(ui, t, what, &format!("ev-action-{i}"), &press_names(lang), press, &action_name, enabled) {
                    m.events[i].down = c == 0;
                }
            }
            What::Wheel(d) => {
                static_text(ui, t, which, lang.tr(S::EvWheel), &format!("ev-which-{i}"), enabled);
                let name = lang.fill(S::EvDirectionA11y, &[&no]);
                let chosen = WHEEL_DIRS.iter().position(|&x| x == d);
                if let Some(c) = menu_at(ui, t, what, &format!("ev-dir-{i}"), &wheel_names(lang), chosen, &name, enabled) {
                    m.events[i].what = What::Wheel(WHEEL_DIRS[c]);
                }
            }
            _ => {
                // Movements and codes this window cannot edit: shown as they are.
                let (kind, value) = labels::event_text(lang, &e);
                static_text(ui, t, which, &kind, &format!("ev-which-{i}"), enabled);
                static_text(ui, t, what, &value, &format!("ev-what-{i}"), enabled);
            }
        }
        let sel = self.macro_ed.selected;
        let id = Id::NULL.with(("macro-wait", sel, i));
        let name = lang.fill(S::EvWaitA11y, &[&no]);
        let max = u32::from(macros::MAX_WAIT);
        let typed = w::place(ui, at(cols.wait_x, cols.wait_w), Layout::left_to_right(Align::Center), |ui| {
            let field = w::NumberField { id, value: u32::from(e.wait_ms), width: cols.wait_w, name: &name, enabled, unit: Some(lang.tr(S::MsUnit)), step: WAIT_STEP, min: 0, max };
            macro_number(ui, t, field, &mut self.macro_ed.buffer, m, sel)
        });
        if let Some(v) = typed {
            m.events[i].wait_ms = v.min(max) as u16;
        }
        let focus_remove = self.macro_ed.refocus == Some(Refocus::Remove(i));
        if focus_remove {
            self.macro_ed.refocus = None;
        }
        let icons = Rect::from_min_size(pos2(r.left() + cols.icons_x, cy - theme::ICON_BUTTON / 2.0), vec2(cols.icons_w, theme::ICON_BUTTON));
        w::place(ui, icons, Layout::left_to_right(Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = ICON_GAP;
            if w::icon_button(ui, t, Icon::ArrowUp, &lang.fill(S::MoveUpA11y, &[&no]), enabled && i > 0).clicked() {
                *action = Some((i, -1));
            }
            if w::icon_button(ui, t, Icon::ArrowDown, &lang.fill(S::MoveDownA11y, &[&no]), enabled && i + 1 < n).clicked() {
                *action = Some((i, 1));
            }
            let rm = lang.fill(S::RemoveEventA11y, &[&no]);
            let resp = w::icon_button_ex(ui, t, Icon::MinusCircle, &rm, &rm, true, enabled);
            if focus_remove {
                resp.request_focus();
            }
            if resp.clicked() {
                *action = Some((i, 0));
                // The rows under it move up into its place and the focus with them;
                // the last row has none, so the keyboard goes on at the new last one.
                if resp.has_focus() && i + 1 == n {
                    self.macro_ed.refocus = Some(if i > 0 { Refocus::Remove(i - 1) } else { Refocus::Add });
                }
            }
        });
    }

    /// The record button (or, while recording, the notice with "Parar"), the capture
    /// area and the privacy note. Returns Some(true) to start recording, Some(false)
    /// to stop.
    fn recording_group(&mut self, ui: &mut Ui, t: &Tokens, m: &mut Macro, enabled: bool) -> Option<bool> {
        let lang = self.lang;
        // Anything over the page, or a mouse that went away, ends the recording: the
        // keys pressed in a dialog are not the macro's.
        if self.recording_blocked() {
            self.macro_ed.stop_recording();
        }
        let recording = self.macro_ed.recording.is_some();
        w::section_header(ui, t, lang.tr(S::RecordingGroup));
        let top = ui.cursor().top();
        let mut record = None;
        if recording {
            if recording_notice(ui, t, lang) {
                record = Some(false);
            }
            ui.add_space(theme::HEADER_GAP);
        }
        let focus = !recording && self.macro_ed.refocus == Some(Refocus::Record);
        if focus {
            self.macro_ed.refocus = None;
        }
        w::card_group(ui, t, |ui, g| {
            if !recording {
                let text = lang.tr(S::Record);
                let bw = w::button_width(ui, text, Kind::Neutral, Some(Icon::Record));
                g.custom(ui, theme::ROW_MIN_HEIGHT, ROW_PAD_X, |ui, r| {
                    let b = Rect::from_min_size(pos2(r.left() + ROW_PAD_X, (r.center().y - CONTROL_HEIGHT / 2.0).round()), vec2(bw, CONTROL_HEIGHT));
                    if w::place(ui, b, Layout::left_to_right(Align::Center), |ui| record_button(ui, t, text, enabled, focus)) {
                        record = Some(true);
                    }
                });
            }
            g.custom(ui, AREA_H + 2.0 * AREA_INSET_Y, ROW_PAD_X, |ui, r| self.record_area(ui, t, r.shrink2(vec2(ROW_PAD_X, AREA_INSET_Y)), m));
        });
        if record == Some(false) {
            self.macro_ed.refocus = Some(Refocus::Record);
        }
        let bottom = ui.cursor().top();
        w::section_footer(ui, t, lang.tr(S::RecordPrivacy));
        // When recording starts the notice and the capture area come into view: the
        // keys and clicks go there, and nothing covers it (the bar hides meanwhile).
        let shown = Id::NULL.with("macro-recording-shown");
        if recording {
            if ui.ctx().data(|d| d.get_temp::<bool>(shown)).is_none() {
                ui.scroll_to_rect(Rect::from_x_y_ranges(ui.max_rect().x_range(), top..=bottom), Some(Align::Center));
                ui.ctx().data_mut(|d| d.insert_temp(shown, true));
            }
        } else {
            ui.ctx().data_mut(|d| d.remove::<bool>(shown));
        }
        record
    }

    /// The marked area that takes key presses, releases and clicks while recording.
    fn record_area(&mut self, ui: &mut Ui, t: &Tokens, rect: Rect, m: &mut Macro) {
        let lang = self.lang;
        let recording = self.macro_ed.recording.is_some();
        // A Tab stop only while it holds the keyboard: idle, it has nothing to do.
        let resp = ui.interact(rect, Id::NULL.with("macro-record-area"), if recording { Sense::click() } else { Sense::hover() });
        let spoken = lang.tr(if recording { S::RecordAreaActive } else { S::RecordAreaIdle }).to_string();
        resp.widget_info(|| WidgetInfo::labeled(Role::Group, true, &spoken));
        // The accent ring says it listens (with the words, never colour alone).
        let stroke = if recording { Stroke::new(2.0, t.accent_text) } else { Stroke::new(1.0, t.fill_strong) };
        ui.painter().rect(rect, CornerRadius::same(CONTROL_RADIUS), t.fill, stroke, StrokeKind::Inside);
        let color = if recording { t.text_primary } else { t.text_secondary };
        let wrap = (rect.width() - 32.0).max(1.0);
        let main = w::galley_centred(ui, &spoken, theme::body(), color, wrap);
        let full = (recording && self.macro_ed.recording.as_ref().is_some_and(|r| r.full))
            .then(|| w::galley_centred(ui, lang.tr(S::RecordFull), theme::footnote(), t.text_primary, wrap));
        let h = main.size().y + full.as_ref().map_or(0.0, |g| 4.0 + g.size().y);
        let cx = rect.center().x;
        let mut y = (rect.center().y - h / 2.0).round();
        let main_h = main.size().y;
        // A centred galley's rows sit around its own x = 0.
        ui.painter().galley(pos2((cx - main.rect.center().x).round(), y), main, color);
        if let Some(g) = full {
            y += main_h + 4.0;
            ui.painter().galley(pos2((cx - g.rect.center().x).round(), y), g, t.text_primary);
        }
        if !recording {
            return;
        }
        // Hold the keyboard focus so Tab, Enter and the arrows are recorded, not acted on.
        resp.request_focus();
        ui.memory_mut(|mem| {
            mem.set_focus_lock_filter(resp.id, EventFilter { tab: true, horizontal_arrows: true, vertical_arrows: true, escape: false })
        });
        let (events, now) = ui.input(|i| (i.events.clone(), i.time));
        self.macro_ed.edit = Some(m.clone());
        for ev in events {
            match ev {
                egui::Event::Key { key: egui::Key::Escape, pressed: true, .. } => {
                    self.macro_ed.recording = None;
                    // The keyboard goes on where it started the recording.
                    self.macro_ed.refocus = Some(Refocus::Record);
                    break;
                }
                egui::Event::Key { key, physical_key, pressed, repeat: false, .. } => {
                    if let Some(u) = labels::usage_of_key(physical_key.unwrap_or(key)).or_else(|| labels::usage_of_key(key)) {
                        self.macro_ed.record(Event::key(u, pressed, 0), now);
                    }
                }
                egui::Event::PointerButton { pos, button, pressed, .. } if rect.contains(pos) => {
                    self.macro_ed.record(Event::button(button_index(button), pressed, 0), now);
                }
                egui::Event::MouseWheel { delta, .. } if ui.input(|i| i.pointer.hover_pos()).is_some_and(|p| rect.contains(p)) => {
                    if delta.y != 0.0 {
                        let d = if delta.y > 0.0 { WheelDir::Up } else { WheelDir::Down };
                        self.macro_ed.record(Event::wheel(d, 0), now);
                    }
                }
                _ => {}
            }
        }
        if let Some(e) = self.macro_ed.edit.clone() {
            *m = e;
        }
    }

    /// A position with a name but no readable macro: why, and what can be done.
    fn damaged_view(&mut self, ui: &mut Ui, t: &Tokens, n: usize, why: &str, enabled: bool) {
        let lang = self.lang;
        // A warning, as its badge in the list: nothing failed, it asks for a choice.
        w::notice(ui, t, Tone::Warning, lang.tr(S::MacroDamaged), None);
        ui.add_space(8.0);
        // The disclosure's chevron on the text edge, like a footer.
        let r = ui.available_rect_before_wrap();
        let inset = Rect::from_min_max(pos2(r.left() + ROW_PAD_X, r.top()), r.max);
        ui.scope_builder(UiBuilder::new().max_rect(inset).layout(Layout::top_down(Align::Min)), |ui| {
            ui.spacing_mut().item_spacing.y = 8.0;
            w::details(ui, t, "macro-damaged", lang.tr(S::TechDetails), why);
        });
        ui.add_space(theme::GROUP_GAP);
        let mut replace = false;
        let mut delete = false;
        w::card_group(ui, t, |ui, g| {
            replace = g.action(ui, lang.tr(S::MacroReplace), Some(Icon::Plus), false, enabled).clicked();
        });
        // In its own card, as in the detail view: its label has no glyph to line up with.
        ui.add_space(theme::GROUP_GAP);
        w::card_group(ui, t, |ui, g| {
            delete = g.action(ui, lang.tr(S::DeleteMacroButton), None, true, enabled).clicked();
        });
        if replace {
            self.macro_ed.edit = Some(Macro::empty(&lang.fill(S::MacroDefaultName, &[&(n + 1).to_string()])));
        } else if delete {
            self.dialog = Some(Dialog::DeleteMacro { n });
        }
    }

    /// The dialog that picks the key of one macro event: the search, the capture
    /// field, then the keys.
    pub fn macro_key_dialog(&mut self, ctx: &egui::Context, t: &Tokens) {
        let Some(i) = self.macro_ed.key_pick else { return };
        let lang = self.lang;
        let mut chosen = None;
        let mut close = false;
        let mut listening = self.macro_ed.key_listening;
        let mut search = self.macro_ed.key_search.clone();
        let mut rows = self.macro_ed.key_rows;
        let current = self.macro_ed.edit.as_ref().and_then(|m| m.events.get(i)).and_then(|e| if let What::Key(k) = e.what { Some(k) } else { None });
        let title = lang.fill(S::EventKeyTitle, &[&(i + 1).to_string()]);
        let resp = w::dialog(ctx, t, "macro-key", &title, theme::SHEET_FORM_WIDTH, |ui| {
            w::sheet_title(ui, t, &title);
            ui.add_space(4.0);
            let opening = w::sheet_opening(ui);
            // Built as the picker's keyboard pane: the same search, capture field, gaps
            // and list, so choosing a key looks the same in both sheets.
            ui.scope(|ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                // The fields end where the rows of the list below them end.
                let width = ui.available_width().max(1.0);
                let s = w::search_field(ui, t, Id::NULL.with("macro-key-search"), &mut search, width, lang.tr(S::KeySearch), lang.tr(S::KeySearchHint));
                if s.changed() {
                    // Another list: its tab stop is the event's key again, or the first.
                    rows = Default::default();
                }
                // Opened from the keyboard: not listening, the search has the focus.
                if opening && !listening {
                    s.request_focus();
                }
                // Clicking or focusing the search ends the listening, so the search and
                // the list can be used (spec 10.10); before the capture field asks for
                // the focus.
                if s.clicked() || s.has_focus() {
                    listening = false;
                }
                ui.add_space(12.0);
                let r = crate::picker::listen_box(ui, t, Id::NULL.with("macro-key-listen"), width, listening, lang.tr(S::ListenIdle), lang.tr(S::ListenActive));
                let started = r.clicked() && !listening;
                if started {
                    listening = true;
                }
                // The Enter or Space that opened the sheet or started the listening is
                // still in this pass's input: it is not the key being chosen.
                if listening && !started && !opening {
                    if let Some(u) = crate::picker::key_pressed(ui) {
                        chosen = Some(u);
                    }
                }
                ui.add_space(6.0);
                crate::picker::pane_footnote(ui, t, lang.tr(S::ListenPrivacy));
                ui.add_space(10.0);
                let items = crate::picker::key_items(lang, &search, rvt::keys::all_keys());
                let list_h = (ui.ctx().content_rect().height() - KEY_SHEET_REST).max(KEY_LIST_MIN).min(KEY_LIST_H);
                let picked = ScrollArea::vertical()
                    .max_height(list_h)
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                        ui.set_width(width);
                        // The event's own key in view when the sheet opens.
                        crate::picker::key_choices(ui, t, lang, &items, current, opening, &mut rows)
                    })
                    .inner;
                if picked.is_some() {
                    chosen = picked;
                }
            });
            let buttons = [w::SheetButton { text: lang.tr(S::Cancel), kind: Kind::Neutral, enabled: true }];
            if w::sheet_buttons(ui, t, &buttons, None, false).is_some() {
                close = true;
            }
        });
        self.macro_ed.key_listening = listening;
        self.macro_ed.key_search = search;
        self.macro_ed.key_rows = rows;
        if resp.escape || resp.outside {
            close = true;
        }
        if let Some(u) = chosen {
            if let Some(m) = self.macro_ed.edit.as_mut() {
                if let Some(e) = m.events.get_mut(i) {
                    e.what = What::Key(u);
                }
            }
            close = true;
        }
        if close {
            self.macro_ed.key_pick = None;
            self.macro_ed.key_listening = false;
        }
    }

    /// The bottom bar's words for a finished macro operation.
    pub fn macro_outcome(&self, op: MacroOp, n: usize, r: &Result<u32, crate::worker::MacroFail>) -> (Icon, String, Option<String>) {
        use crate::worker::{FailKind, MacroFail};
        let no = (n + 1).to_string();
        match r {
            Ok(attempt) => {
                let mut s = self.fill(if op == MacroOp::Save { S::MacroSaved } else { S::MacroDeleted }, &[&no]);
                if *attempt > 1 {
                    s.push(' ');
                    s.push_str(&self.fill(S::MacroSavedAttempt, &[&attempt.to_string()]));
                }
                (Icon::Check, s, None)
            }
            Err(MacroFail::InUse(users)) => {
                let list: Vec<String> = users
                    .iter()
                    .map(|u| {
                        let profile = (u16::from(u.profile) + 1).to_string();
                        let slot = crate::pages::slot_name(self.lang, u.slot);
                        // An unnamed profile gets no empty quotes.
                        if u.profile_name.trim().is_empty() {
                            self.fill(S::MacroUserNoName, &[&profile, &slot])
                        } else {
                            self.fill(S::MacroUser, &[&profile, &u.profile_name, &slot])
                        }
                    })
                    .collect();
                let s = self.fill(if op == MacroOp::Save { S::MacroInUseEmpty } else { S::MacroInUse }, &[&no, &list.join("; ")]);
                (Icon::Error, s, None)
            }
            Err(MacroFail::Other(f)) => {
                let s = match f.kind {
                    FailKind::Mismatch => S::MacroDidNotHold,
                    FailKind::Asleep => S::MacroAsleep,
                    FailKind::Invalid => S::MacroInvalid,
                    _ => S::MacroWriteFailed,
                };
                (Icon::Error, self.fill(s, &[&no]), Some(self.backup.generic(f.message.clone())))
            }
        }
    }
}

/// "6 eventos".
fn events_text(lang: Lang, m: &Macro) -> String {
    let n = m.events.len();
    if n == 1 { lang.tr(S::EventsOne).to_string() } else { lang.fill(S::EventsMany, &[&lang.int(n as u64)]) }
}

/// "6 eventos · Uma vez": a macro in a line, as its row in the list says it.
fn macro_summary(lang: Lang, m: &Macro) -> String {
    format!("{} · {}", events_text(lang, m), labels::play_mode_text(lang, m.mode))
}

/// One used position of the list: number tile, name, "6 eventos · Uma vez" (or what
/// is wrong, with the damaged badge), chevron; the whole row opens it. `None` for an
/// empty position, which has no row.
fn macro_row(ui: &mut Ui, t: &Tokens, g: &mut w::Group, lang: Lang, i: usize, e: &MacroEntry) -> Option<egui::Response> {
    let no = (i + 1).to_string();
    let (name, details) = match e {
        MacroEntry::Macro(m) => (m.name.clone(), Some((events_text(lang, m), labels::play_mode_text(lang, m.mode)))),
        MacroEntry::Damaged { name, .. } => (name.clone(), None),
        MacroEntry::Empty => return None,
    };
    let slot = lang.fill(S::MacroN, &[&no]);
    let name = if name.trim().is_empty() { slot.clone() } else { name };
    // Every used position is a two-line row, so the list keeps one rhythm.
    let sub = match &details {
        Some((ev, mode)) => format!("{ev} · {mode}"),
        None => lang.tr(S::MacroDamagedSub).to_string(),
    };
    let tile = Tile::neutral(t, TileContent::Text(&no), theme::TILE_MEDIUM);
    let resp = g.disclosure(ui, &name, "", RowOpts { lead: Some(tile), sub: Some(&sub), ..Default::default() });
    // One spoken name for the whole row: position, name, events, playback, damage.
    let spoken = match &details {
        Some((ev, mode)) => format!("{slot}: {name}, {ev}, {mode}"),
        None => format!("{slot}: {name}, {}", labels::lower_first(lang.tr(S::MacroDamagedShort))),
    };
    resp.widget_info(|| WidgetInfo::labeled(Role::Button, true, &spoken));
    if details.is_none() {
        // Before the chevron, where a value would be.
        let right = resp.rect.right() - ROW_PAD_X - 14.0 - 8.0;
        let r = Rect::from_min_max(pos2((right - 160.0).max(resp.rect.left()), resp.rect.top()), pos2(right, resp.rect.bottom()));
        w::place(ui, r, Layout::right_to_left(Align::Center), |ui| w::badge(ui, t, lang.tr(S::MacroDamagedShort), Tone::Warning));
    }
    Some(resp)
}

/// "Adicionar evento" as the last row of the timeline: it opens a menu of a key, a
/// click or a wheel step. A kind that would pass the size limit is disabled. `focus`:
/// the row takes the keyboard focus. Returns the index of the kind chosen, and whether
/// it was chosen with the keyboard.
fn add_event_row(ui: &mut Ui, t: &Tokens, g: &mut w::Group, lang: Lang, m: &Macro, enabled: bool, focus: bool) -> Option<(usize, bool)> {
    let room = |extra: usize| m.body_len() + extra <= macros::MAX_BODY;
    // A key and a click add a press and a release; a wheel step one event.
    let kinds = [(S::EvKindKey, 6), (S::EvKindClick, 6), (S::EvWheel, 10)];
    // Its label on the events' "which" column, its glyph in the tiles' column.
    let resp = g.action_in_column(ui, lang.tr(S::AddEvent), Icon::Plus, theme::TILE_SMALL, enabled && room(6));
    if focus {
        resp.request_focus();
    }
    let id = Id::NULL.with("macro-add-event");
    // A save or a recording that starts while the menu is open closes it: an event
    // added now would be marked saved without reaching the mouse.
    if !enabled {
        egui::Popup::close_id(ui.ctx(), id);
    }
    let was_open = egui::Popup::is_id_open(ui.ctx(), id);
    let mut picked = None;
    let mut by_key = false;
    egui::Popup::menu(&resp).id(id).frame(Frame::NONE).width(ADD_MENU_W).show(|ui| {
        w::popover_frame(ui, t, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            for (k, (s, size)) in kinds.iter().enumerate() {
                let ok = enabled && room(*size);
                let text = lang.tr(*s);
                let width = ui.available_width().max(ADD_MENU_W - 10.0);
                let (r, item) = ui.allocate_exact_size(vec2(width, theme::MENU_ROW_HEIGHT), if ok { Sense::click() } else { Sense::hover() });
                item.widget_info(|| WidgetInfo::labeled(Role::MenuItem, ok, text));
                let look = Look::of(ui, &item, ok);
                let mut p = ui.painter().clone();
                if !ok {
                    p.multiply_opacity(DISABLED);
                }
                w::paint_menu_row(&p, t, r, text, false, look);
                if item.clicked() {
                    picked = Some(k);
                    // Only the keyboard can activate the item that has focus.
                    by_key = item.has_focus();
                    ui.close();
                }
            }
        });
    });
    // Back to the row after Esc, as a pop-up menu does (after a choice, the caller
    // moves it in the next pass: the new rows push the row down).
    let escaped = was_open && !egui::Popup::is_id_open(ui.ctx(), id) && ui.input(|i| i.key_pressed(egui::Key::Escape));
    if escaped {
        resp.request_focus();
    }
    picked.map(|k| (k, by_key))
}

/// A pop-up menu filling `rect`, so the menus of the rows line up.
#[allow(clippy::too_many_arguments)]
fn menu_at(ui: &mut Ui, t: &Tokens, rect: Rect, salt: &str, options: &[String], selected: Option<usize>, name: &str, enabled: bool) -> Option<usize> {
    w::place(ui, rect, Layout::left_to_right(Align::Center), |ui| w::popup_menu_sized(ui, t, salt, options, selected, name, enabled, rect.width()))
}

/// The key of an event: it looks like the pop-up menus beside it, and opens the key
/// sheet. Returns Some when clicked, true when from the keyboard.
fn key_button(ui: &mut Ui, t: &Tokens, rect: Rect, text: &str, spoken: &str, enabled: bool) -> Option<bool> {
    w::place(ui, rect, Layout::left_to_right(Align::Center), |ui| {
        let (r, resp) = ui.allocate_exact_size(rect.size(), if enabled { Sense::click() } else { Sense::hover() });
        resp.widget_info(|| WidgetInfo::labeled(Role::Button, enabled, spoken));
        w::follow_focus(&resp);
        let look = Look::of(ui, &resp, enabled);
        let mut p = ui.painter().with_clip_rect(r.expand(theme::FOCUS_WIDTH + theme::FOCUS_GAP));
        if !enabled {
            p.multiply_opacity(DISABLED);
        }
        w::paint_menu_button(&p, t, r, text, look);
        resp.clicked().then(|| resp.has_focus())
    })
}

/// Text where a control would be, lined up with the labels of the menus, and dimmed
/// with them while the row takes no input.
fn static_text(ui: &mut Ui, t: &Tokens, rect: Rect, text: &str, salt: &str, enabled: bool) {
    let color = if enabled { t.text_primary } else { t.text_primary.gamma_multiply(DISABLED) };
    let g = w::galley_clamped(ui, text, theme::body(), color, (rect.width() - MENU_TEXT_X).max(1.0), 1);
    let at = Rect::from_min_size(pos2(rect.left() + MENU_TEXT_X, (rect.center().y - g.size().y / 2.0).round()), g.size());
    w::paint_label(ui, at, g, color, salt);
}

/// The record button: danger text and glyph on a danger tint. `focus`: it takes the
/// keyboard focus.
fn record_button(ui: &mut Ui, t: &Tokens, text: &str, enabled: bool, focus: bool) -> bool {
    let size = vec2(w::button_width(ui, text, Kind::Neutral, Some(Icon::Record)), CONTROL_HEIGHT);
    let (rect, resp) = ui.allocate_exact_size(size, if enabled { Sense::click() } else { Sense::hover() });
    if focus {
        resp.request_focus();
    }
    resp.widget_info(|| WidgetInfo::labeled(Role::Button, enabled, text));
    w::follow_focus(&resp);
    let look = Look::of(ui, &resp, enabled);
    let mut p = ui.painter().clone();
    if !enabled {
        p.multiply_opacity(DISABLED);
    }
    // The fills of a destructive plain button, whose danger text keeps 4.5:1 on them.
    p.rect_filled(rect, CornerRadius::same(CONTROL_RADIUS), look.fill(t.tint_hover(t.danger), t.tint_pressed(t.danger), t.tint_pressed(t.danger)));
    let g = p.layout_no_wrap(text.to_owned(), theme::body_medium(), t.danger);
    let left = (rect.center().x - (theme::GLYPH + 6.0 + g.size().x) / 2.0).round();
    icons::paint(&p, pos2(left + theme::GLYPH / 2.0, rect.center().y), theme::GLYPH, Icon::Record, t.danger);
    p.galley(pos2(left + theme::GLYPH + 6.0, (rect.center().y - g.size().y / 2.0 - 0.5).round()), g, t.danger);
    if look.focus {
        w::paint_focus_ring(&p, t, rect, f32::from(CONTROL_RADIUS));
    }
    resp.clicked()
}

/// The danger notice at the top of "Gravação" while recording: a pulsing dot, how to
/// stop, and a filled "Parar". Returns true when "Parar" was clicked.
fn recording_notice(ui: &mut Ui, t: &Tokens, lang: Lang) -> bool {
    const PAD: f32 = 12.0;
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), theme::NOTICE_HEIGHT), Sense::hover());
    ui.painter().rect_filled(rect, CornerRadius::same(theme::NOTICE_RADIUS), t.tint_danger);
    // The dot pulses only while recording; without animations it stays still.
    let pulse = if motion::reduced() {
        1.0
    } else {
        // About 30 fps is enough for a slow pulse; a full-rate repaint costs far more.
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(33));
        let phase = ui.input(|i| i.time) * std::f64::consts::TAU / PULSE;
        // Never below 0.6: at its faintest the glyph still keeps 3:1 on the tint.
        (0.8 + 0.2 * phase.cos()) as f32
    };
    let cy = rect.center().y;
    icons::paint(ui.painter(), pos2(rect.left() + PAD + theme::GLYPH / 2.0, cy), theme::GLYPH, Icon::Record, t.danger.gamma_multiply(pulse));
    let stop = lang.tr(S::RecordStopShort);
    let h = theme::CONTROL_HEIGHT_COMPACT;
    let bw = w::button_width(ui, stop, Kind::Destructive, None);
    let b = Rect::from_min_size(pos2(rect.right() - PAD - bw, (cy - h / 2.0).round()), vec2(bw, h));
    let tx = rect.left() + PAD + theme::GLYPH + 10.0;
    let g = w::galley_clamped(ui, lang.tr(S::RecordingNotice), theme::body(), t.text_primary, (b.left() - 8.0 - tx).max(1.0), 1);
    let at = Rect::from_min_size(pos2(tx, (cy - g.size().y / 2.0).round()), g.size());
    w::paint_label(ui, at, g, t.text_primary, "recording-notice");
    w::place(ui, b, Layout::left_to_right(Align::Center), |ui| {
        ui.spacing_mut().interact_size.y = h;
        w::button_a11y(ui, t, stop, lang.tr(S::RecordStop), Kind::Destructive, true).clicked()
    })
}

/// Lines under a card, on the text edge: an optional glyph, then the text in `color`.
fn footer_lines(ui: &mut Ui, lines: &[(Option<(Icon, Color32)>, String, Color32)], salt: &str) {
    for (k, (icon, text, color)) in lines.iter().enumerate() {
        ui.add_space(if k == 0 { theme::FOOTER_GAP } else { 4.0 });
        let lead = if icon.is_some() { NOTE_GLYPH + 6.0 } else { 0.0 };
        let width = ui.available_width();
        let g = w::galley(ui, text.as_str(), theme::footnote(), *color, (width - 2.0 * ROW_PAD_X - lead).max(1.0));
        let (rect, _) = ui.allocate_exact_size(vec2(width, g.size().y), Sense::hover());
        let x = rect.left() + ROW_PAD_X;
        if let Some((icon, c)) = icon {
            let first = g.rows.first().map_or(g.size().y, |r| r.size.y);
            icons::paint(ui.painter(), pos2(x + NOTE_GLYPH / 2.0, rect.top() + first / 2.0), NOTE_GLYPH, *icon, *c);
        }
        let at = Rect::from_min_size(pos2(x + lead, rect.top()), g.size());
        w::paint_label(ui, at, g, *color, &format!("{salt}-{k}"));
    }
}

/// How far the page is scrolled, from its column: the column starts `CONTENT_TOP`
/// under the top of the scrolled content.
fn page_offset(ui: &Ui) -> f32 {
    (ui.clip_rect().top() - (ui.max_rect().top() - theme::CONTENT_TOP)).max(0.0)
}

/// Put the number typed in field `id` (a wait, the repeat count) of macro `n` into `m`.
fn apply_typed(m: &mut Macro, n: usize, id: Id, text: &str) {
    let Ok(v) = text.trim().parse::<u32>() else { return };
    if id == Id::NULL.with(("macro-repeat", n)) {
        if let PlayMode::Repeat(_) = m.mode {
            m.mode = PlayMode::Repeat(v.clamp(1, u32::from(macros::MAX_REPEAT)) as u16);
        }
    } else if let Some(e) = (0..m.events.len()).position(|i| id == Id::NULL.with(("macro-wait", n, i))).and_then(|i| m.events.get_mut(i)) {
        e.wait_ms = v.min(u32::from(macros::MAX_WAIT)) as u16;
    }
}

/// A number field of the macro. The fields share one typing buffer: when this one
/// takes it over from another (a click or Tab to an earlier field), the number typed
/// there counts before it is replaced.
fn macro_number(ui: &mut Ui, t: &Tokens, field: w::NumberField, buffer: &mut Option<(Id, String)>, m: &mut Macro, n: usize) -> Option<u32> {
    let id = field.id;
    let before = buffer.clone();
    let typed = field.show(ui, t, buffer);
    if let Some((other, text)) = before {
        if other != id && buffer.as_ref().is_some_and(|(b, _)| *b == id) {
            apply_typed(m, n, other, &text);
        }
    }
    typed
}

/// Why a macro cannot be saved as it is, in words, or `None`.
pub fn macro_problem(lang: crate::i18n::Lang, m: &Macro) -> Option<String> {
    let (_, _, name_ok) = name_check(lang, &m.name);
    if !name_ok {
        return Some(lang.tr(S::MacroNameProblem).into());
    }
    if m.body_len() > macros::MAX_BODY {
        return Some(lang.fill(S::MacroTooBig, &[&lang.int(macros::MAX_BODY as u64)]));
    }
    m.validate().err().map(|_| lang.tr(S::MacroInvalidShort).into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::i18n::Lang;

    #[test]
    fn recording_measures_the_wait_after_each_event() {
        let mut ed = MacroEditor { edit: Some(Macro::empty("R")), recording: Some(Recording { last: None, full: false, from: 0 }), ..Default::default() };
        ed.record(Event::key(4, true, 0), 10.0);
        ed.record(Event::key(4, false, 0), 10.25);
        ed.record(Event::button(0, true, 0), 11.0);
        let m = ed.edit.clone().unwrap();
        assert_eq!(m.events.iter().map(|e| e.wait_ms).collect::<Vec<_>>(), vec![250, 750, 0]);
        // a long pause is capped at the limit
        ed.record(Event::button(0, false, 0), 100.0);
        assert_eq!(ed.edit.as_ref().unwrap().events[2].wait_ms, macros::MAX_WAIT);
        // not recording: nothing is taken
        ed.stop_recording();
        ed.record(Event::key(5, true, 0), 101.0);
        assert_eq!(ed.edit.as_ref().unwrap().events.len(), 4);
    }

    #[test]
    fn losing_the_focus_stops_recording_and_drops_presses_without_a_release() {
        // One event from before the recording: kept whatever it is.
        let mut m = Macro::empty("R");
        m.events.push(Event::key(0x05, true, 0));
        let mut ed = MacroEditor { edit: Some(m), recording: Some(Recording { last: None, full: false, from: 1 }), ..Default::default() };
        ed.key_listening = true;
        ed.record(Event::key(0x04, true, 0), 1.0);
        ed.record(Event::key(0x04, false, 0), 1.1);
        // Alt+Tab: Alt and Tab go down here, their releases go to another window.
        ed.record(Event::key(0xE2, true, 0), 1.2);
        ed.record(Event::key(0x2B, true, 0), 1.3);
        ed.focus_lost();
        assert!(ed.recording.is_none() && !ed.key_listening);
        let m = ed.edit.unwrap();
        let keys: Vec<(What, bool)> = m.events.iter().map(|e| (e.what, e.down)).collect();
        assert_eq!(keys, vec![(What::Key(0x05), true), (What::Key(0x04), true), (What::Key(0x04), false)]);
    }

    #[test]
    fn recording_stops_when_anything_covers_the_page() {
        let mut app = App::new(Lang::En, crate::prefs::Prefs::default(), true, None);
        app.page = Page::Macros;
        app.conn = Conn::Connected;
        assert!(!app.recording_blocked());
        app.dialog = Some(Dialog::LeaveMacro { to: LeaveTo::Macro(1) });
        assert!(app.recording_blocked());
        app.dialog = None;
        app.macro_ed.key_pick = Some(0);
        assert!(app.recording_blocked());
        app.macro_ed.key_pick = None;
        app.conn = Conn::Searching;
        assert!(app.recording_blocked());
        // asking to leave a dirty macro stops the recording before the dialog opens
        app.conn = Conn::Connected;
        app.macros = Some(vec![MacroEntry::Macro(Macro::empty("A")), MacroEntry::Empty]);
        app.macro_ed.load(app.macros.as_deref().unwrap(), 0);
        app.macro_ed.edit.as_mut().unwrap().name = "B".into();
        app.macro_ed.recording = Some(Recording { last: None, full: false, from: 0 });
        app.select_macro(1);
        assert!(matches!(app.dialog, Some(Dialog::LeaveMacro { .. })));
        assert!(app.macro_ed.recording.is_none());
        app.dialog = None;
        app.macro_ed.recording = Some(Recording { last: None, full: false, from: 0 });
        app.go_to(Page::Dpi);
        assert!(matches!(app.dialog, Some(Dialog::LeaveMacro { .. })));
        assert!(app.macro_ed.recording.is_none());
    }

    #[test]
    fn an_unsaved_edit_survives_a_list_refresh() {
        let list = vec![MacroEntry::Macro(Macro::empty("A")), MacroEntry::Empty];
        let mut ed = MacroEditor::default();
        ed.sync(&list);
        assert!(!ed.dirty());
        ed.edit.as_mut().unwrap().name = "B".into();
        assert!(ed.dirty());
        ed.sync(&list);
        assert_eq!(ed.edit.as_ref().unwrap().name, "B");
        ed.saved(0, MacroOp::Save);
        assert!(!ed.dirty());
        ed.load(&list, 1);
        assert_eq!(ed.edit, None);
    }

    /// The buttons that use a macro: the button's own name after the profile, never
    /// "botão Botão de baixo", and no empty quotes for an unnamed profile.
    #[test]
    fn a_macro_in_use_names_its_buttons() {
        use rvt::macro_dev::ButtonRef;
        let h = crate::shot::tests::Harness::new("macros", "normal");
        let users = vec![
            ButtonRef { profile: 0, profile_name: "Jogos".into(), slot: 0 },
            ButtonRef { profile: 1, profile_name: String::new(), slot: 5 },
        ];
        let (_, text, _) = h.app.macro_outcome(MacroOp::Delete, 2, &Err(crate::worker::MacroFail::InUse(users)));
        let left = crate::pages::slot_name(Lang::Pt, 0);
        let other = crate::pages::slot_name(Lang::Pt, 5);
        let list = format!("perfil 1 “Jogos” · {left}; perfil 2 · {other}");
        assert_eq!(text, Lang::Pt.fill(S::MacroInUse, &["3", &list]));
    }

    /// A macro failure can carry the real backups folder in the core's words: the
    /// details show the generic %LOCALAPPDATA% path, never the user's.
    #[test]
    fn a_failed_macro_hides_the_real_folder() {
        use crate::worker::{FailKind, Failure, MacroFail, Op};
        let mut h = crate::shot::tests::Harness::new("macros", "normal");
        let real = r"C:\Users\x\AppData\Local\rvt\backups";
        h.app.backup.backup_folder = Some(real.into());
        let f = Failure { op: Op::Macro, kind: FailKind::Io, message: format!(r"cannot write {real}\macro3.txt: denied"), offset: None };
        let (_, _, detail) = h.app.macro_outcome(MacroOp::Save, 2, &Err(MacroFail::Other(f)));
        let detail = detail.expect("the core's words");
        assert!(detail.contains(crate::backup_ui::DISPLAY_FOLDER), "{detail}");
        assert!(!detail.contains(r"Users\x"), "{detail}");
    }

    #[test]
    fn names_and_sizes() {
        assert_eq!(name_check(Lang::Pt, "Copiar").0, 6);
        assert!(name_check(Lang::Pt, "").1.is_some() && !name_check(Lang::Pt, "").2);
        let (b, note, ok) = name_check(Lang::Pt, "um nome bem comprido demais");
        assert!(b > 16 && ok && note.unwrap().contains("16 bytes"));
        let mut m = Macro::empty("x");
        assert_eq!(macro_problem(Lang::Pt, &m), None);
        m.events = vec![Event::key(4, true, 1); 1359];
        assert!(macro_problem(Lang::Pt, &m).unwrap().contains("4.080"));
    }

    use crate::shot::tests::{A11yNode, Harness, Role};
    use eframe::egui::{Key, Modifiers};

    fn events(h: &Harness) -> Vec<Event> {
        h.app.macro_ed.edit.as_ref().map(|m| m.events.clone()).unwrap_or_default()
    }

    fn node(h: &mut Harness, role: Role, name: &str) -> A11yNode {
        h.find(role, name).unwrap_or_else(|| panic!("no {role:?} {name:?}"))
    }

    /// Open a pop-up menu and pick the item named `item`.
    fn pick(h: &mut Harness, menu: &str, item: &str) {
        let m = node(h, Role::ComboBox, menu);
        h.click(&m);
        let i = node(h, Role::MenuItemRadio, item);
        h.click(&i);
    }

    /// The list shows every used position as one button with its whole spoken name,
    /// and opening one shows its editor.
    #[test]
    fn the_list_shows_every_used_position_and_opens_it() {
        let mut h = Harness::new("macros", "normal");
        assert!(!h.app.macro_detail(), "the list comes first");
        let one = node(&mut h, Role::Button, "Macro 1: Copiar e colar, 6 eventos, Uma vez");
        assert!(one.enabled);
        assert!(h.find(Role::Button, "Macro 2: Clique duplo, 4 eventos, Uma vez").is_some());
        assert!(!h.nodes().iter().any(|n| n.name.starts_with("Macro 3")), "empty positions are not listed");
        let two = node(&mut h, Role::Button, "Macro 2: Clique duplo, 4 eventos, Uma vez");
        h.click(&two);
        assert!(h.app.macro_detail() && h.app.macro_ed.selected == 1);
        assert!(!h.app.macro_ed.dirty(), "opening is not an edit");
        assert!(h.find(Role::TextInput, "Nome").is_some(), "the editor shows");
        // A damaged position says so, and opens what can be done with it.
        let mut h = Harness::new("macros", "macro-full");
        let damaged = node(&mut h, Role::Button, "Macro 5: Captura, danificada");
        h.click(&damaged);
        assert!(h.app.macro_detail() && h.app.macro_ed.damaged.is_some());
        assert!(h.find(Role::Button, "Substituir por uma nova").is_some_and(|n| n.enabled));
        assert!(h.find(Role::Button, "Apagar macro").is_some_and(|n| n.enabled));
    }

    /// "Nova macro" takes the first free position; with every position used it stays,
    /// disabled, and the footer says why.
    #[test]
    fn a_new_macro_takes_the_first_free_position() {
        let mut h = Harness::new("macros", "normal");
        let new = node(&mut h, Role::Button, "Nova macro");
        assert!(new.enabled);
        h.click(&new);
        assert!(h.app.macro_detail());
        assert_eq!(h.app.macro_ed.selected, 2);
        assert_eq!(h.app.macro_ed.edit.as_ref().map(|m| m.name.as_str()), Some("Macro 3"));
        assert!(h.app.macro_ed.dirty(), "a new macro is an unsaved edit");
        let mut h = Harness::new("macros", "macro-full");
        assert!(!node(&mut h, Role::Button, "Nova macro").enabled);
        assert!(h.nodes().iter().any(|n| n.role == Role::Label && n.name.starts_with("As 12 posições estão em uso")));
    }

    /// The back button asks first when the macro has unsaved changes, and not
    /// otherwise; Esc is not a way back.
    #[test]
    fn the_back_button_asks_only_with_unsaved_changes() {
        let mut h = Harness::new("macros", "macro-detail");
        h.key(Key::Escape, Modifiers::NONE);
        assert!(h.app.macro_detail(), "Esc does not leave the macro");
        let back = node(&mut h, Role::Button, "Voltar para Macros");
        h.click(&back);
        assert!(!h.app.macro_detail() && h.app.dialog.is_none());
        assert!(h.app.bar_state().is_none(), "the list with nothing unsaved: no bar");

        let mut h = Harness::new("macros", "macro-unsaved");
        let back = node(&mut h, Role::Button, "Voltar para Macros");
        h.click(&back);
        assert_eq!(h.app.dialog, Some(Dialog::LeaveMacro { to: LeaveTo::List }));
        assert!(h.app.macro_detail(), "the macro stays until the question is answered");
        // "Descartar alterações" goes back to the list with what the mouse holds.
        let discard = node(&mut h, Role::Button, "Descartar alterações");
        h.click(&discard);
        assert!(!h.app.macro_detail() && !h.app.macro_ed.dirty());
        assert!(h.app.bar_state().is_none());
    }

    /// Which key: the key sheet. What happens, which button, which direction: pop-up
    /// menus. Opening a menu changes nothing; only the item picked does.
    #[test]
    fn the_timeline_menus_edit_what_the_old_cells_edited() {
        let mut h = Harness::new("macros", "macro-unsaved");
        let before = events(&h);
        let menu = node(&mut h, Role::ComboBox, "Ação do evento 1: Pressionar");
        h.click(&menu);
        assert_eq!(events(&h), before, "opening a menu is not an edit");
        let release = node(&mut h, Role::MenuItemRadio, "Soltar");
        h.click(&release);
        assert!(!events(&h)[0].down);
        assert_eq!(events(&h)[0].what, What::Key(0xE0), "only the action changed");
        pick(&mut h, "Ação do evento 6: Soltar", "Pressionar");
        assert!(events(&h)[5].down);
        pick(&mut h, "Botão do evento 5: Esquerdo", "Direito");
        assert_eq!(events(&h)[4].what, What::Button(1));
        pick(&mut h, "Direção do evento 7: Para baixo", "Esquerda");
        assert_eq!(events(&h)[6].what, What::Wheel(WheelDir::Left));
        // The key opens the key sheet, listening; a key picked from the list is taken.
        let key = node(&mut h, Role::Button, "Tecla do evento 2: S");
        h.click(&key);
        assert_eq!(h.app.macro_ed.key_pick, Some(1));
        assert!(h.app.macro_ed.key_listening);
        let b = node(&mut h, Role::RadioButton, "B");
        h.click(&b);
        assert_eq!(h.app.macro_ed.key_pick, None);
        assert_eq!(events(&h)[1].what, What::Key(0x05));
        assert_eq!(events(&h).len(), before.len());
    }

    /// Move up, move down and remove act on their row; the ends cannot move further.
    #[test]
    fn moving_and_removing_events() {
        let mut h = Harness::new("macros", "macro-unsaved");
        let before = events(&h);
        assert!(!node(&mut h, Role::Button, "Subir o evento 1").enabled);
        assert!(!node(&mut h, Role::Button, "Descer o evento 8").enabled);
        let down = node(&mut h, Role::Button, "Descer o evento 1");
        h.click(&down);
        assert_eq!(events(&h)[..2], [before[1], before[0]]);
        let up = node(&mut h, Role::Button, "Subir o evento 2");
        h.click(&up);
        assert_eq!(events(&h), before);
        let rm = node(&mut h, Role::Button, "Remover o evento 8");
        h.click(&rm);
        assert_eq!(events(&h), before[..7]);
    }

    /// "Adicionar evento" adds a key (press and release), a click (press and release)
    /// or a wheel step, as the three old buttons did.
    #[test]
    fn adding_each_kind_of_event() {
        let mut h = Harness::new("macros", "macro-detail");
        let n = events(&h).len();
        for (kind, added) in [
            ("Tecla", vec![Event::key(0x04, true, 20), Event::key(0x04, false, 20)]),
            ("Clique", vec![Event::button(0, true, 20), Event::button(0, false, 20)]),
            ("Roda", vec![Event::wheel(WheelDir::Down, 20)]),
        ] {
            let add = node(&mut h, Role::Button, "Adicionar evento");
            h.click(&add);
            let item = node(&mut h, Role::MenuItem, kind);
            h.click(&item);
            let now = events(&h);
            assert_eq!(now[now.len() - added.len()..], added[..], "{kind}");
        }
        assert_eq!(events(&h).len(), n + 5);
    }

    /// The wait keeps its range, its arrows step by 10, and a number still being typed
    /// counts when the macro is saved from the bar.
    #[test]
    fn the_wait_field_steps_and_a_typed_number_counts_on_save() {
        let mut h = Harness::new("macros", "macro-unsaved");
        let id = Id::NULL.with(("macro-wait", 2usize, 0usize));
        h.ctx.memory_mut(|m| m.request_focus(id));
        h.step(vec![]);
        h.step(vec![]);
        h.key(Key::ArrowUp, Modifiers::NONE);
        assert_eq!(events(&h)[0].wait_ms, 94);
        h.app.macro_ed.buffer = Some((id, "99999".into()));
        h.step(vec![]);
        assert_eq!(events(&h)[0].wait_ms, 94, "typed, not taken yet");
        h.sent();
        let save = node(&mut h, Role::Button, "Salvar no mouse");
        h.click(&save);
        let saved = h.sent().into_iter().find_map(|c| if let Cmd::SaveMacro { m, .. } = c { Some(m) } else { None }).expect("saved");
        assert_eq!(saved.events[0].wait_ms, macros::MAX_WAIT, "the typed number, held to the limit");
    }

    /// Recording starts with "Gravar", takes this window's keys, and stops with Esc,
    /// with "Parar", when the window loses the keyboard and when a sheet opens.
    #[test]
    fn recording_starts_captures_and_stops() {
        let press = |key| eframe::egui::Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::NONE };
        let start = |h: &mut Harness| {
            let rec = node(h, Role::Button, "Gravar");
            h.click(&rec);
            assert!(h.app.macro_ed.recording.is_some(), "recording");
        };
        let mut h = Harness::new("macros", "macro-detail");
        let n = events(&h).len();
        start(&mut h);
        assert!(h.app.bar_state().is_none(), "nothing covers the capture area");
        h.step(vec![press(Key::A)]);
        assert_eq!(events(&h).len(), n + 1);
        assert_eq!(events(&h)[n].what, What::Key(0x04));
        h.key(Key::Escape, Modifiers::NONE);
        assert!(h.app.macro_ed.recording.is_none(), "Esc stops");
        assert_eq!(events(&h).len(), n + 1, "Esc is not recorded");

        start(&mut h);
        let stop = node(&mut h, Role::Button, "Parar gravação");
        h.click(&stop);
        assert!(h.app.macro_ed.recording.is_none(), "Parar stops");

        start(&mut h);
        h.step(vec![eframe::egui::Event::WindowFocused(false)]);
        assert!(h.app.macro_ed.recording.is_none(), "losing the keyboard stops");

        start(&mut h);
        h.app.dialog = Some(Dialog::DeleteMacro { n: 0 });
        h.step(vec![]);
        assert!(h.app.macro_ed.recording.is_none(), "a sheet stops it");
    }

    /// A macro that cannot be saved says why on the page, not only on the bar, and
    /// says it once.
    #[test]
    fn a_macro_that_cannot_be_saved_says_why() {
        let mut h = Harness::new("macros", "macro-problem");
        assert!(!h.app.macro_can_save());
        let why = macro_problem(Lang::Pt, h.app.macro_ed.edit.as_ref().unwrap()).unwrap();
        let note = Lang::Pt.tr(S::NameEmpty);
        let said = |h: &mut Harness, text: &str| h.nodes().into_iter().filter(|n| n.role == Role::Label && n.name == text).count();
        assert_eq!(said(&mut h, note), 1, "the name's own note under Geral");
        assert_eq!(said(&mut h, &why), 1, "the bar's words, not repeated on the page");
        h.app.macro_ed.recording = Some(Recording { last: None, full: false, from: 0 });
        assert_eq!(said(&mut h, note), 1, "still said while the bar hides");
    }

    /// The back button counts a number still being typed (the title is drawn before
    /// the field), so it asks before the number could be lost.
    #[test]
    fn going_back_counts_a_number_being_typed() {
        let mut h = Harness::new("macros", "macro-detail");
        let id = Id::NULL.with(("macro-wait", 0usize, 0usize));
        h.ctx.memory_mut(|m| m.request_focus(id));
        h.step(vec![]);
        h.app.macro_ed.buffer = Some((id, "777".into()));
        let back = node(&mut h, Role::Button, "Voltar para Macros");
        h.click(&back);
        assert_eq!(events(&h)[0].wait_ms, 777);
        assert_eq!(h.app.dialog, Some(Dialog::LeaveMacro { to: LeaveTo::List }));
        assert!(h.app.macro_detail());
    }

    /// A save that starts while a timeline menu is open closes it: nothing can be
    /// added or changed that the mouse would not get.
    #[test]
    fn menus_close_when_a_save_starts() {
        let ctrl_s = |h: &mut Harness| {
            h.key(Key::S, Modifiers::CTRL | Modifiers::COMMAND);
            assert!(h.app.task.is_some(), "the save runs");
        };
        let mut h = Harness::new("macros", "macro-unsaved");
        let add = node(&mut h, Role::Button, "Adicionar evento");
        h.click(&add);
        assert!(h.find(Role::MenuItem, "Tecla").is_some(), "the menu is open");
        ctrl_s(&mut h);
        assert!(h.find(Role::MenuItem, "Tecla").is_none(), "and closed by the save");

        let mut h = Harness::new("macros", "macro-unsaved");
        let menu = node(&mut h, Role::ComboBox, "Ação do evento 1: Pressionar");
        h.click(&menu);
        assert!(h.find(Role::MenuItemRadio, "Soltar").is_some());
        ctrl_s(&mut h);
        assert!(h.find(Role::MenuItemRadio, "Soltar").is_none());
        assert!(events(&h)[0].down, "nothing changed");
    }

    /// Where the screen reader is told a node starts, from the window's top, after the
    /// next pass.
    fn top_of(h: &mut Harness, prefix: &str) -> f64 {
        h.ctx.enable_accesskit();
        let out = h.step(vec![]);
        let update = out.platform_output.accesskit_update.expect("a tree");
        let (_, n) = update.nodes.iter().find(|(_, n)| n.label().is_some_and(|l| l.starts_with(prefix))).unwrap_or_else(|| panic!("no {prefix:?}"));
        n.bounds().expect("bounds").y0
    }

    /// A macro opened from a list scrolled down starts at its top; going back shows
    /// the list where it was.
    #[test]
    fn a_macro_opens_at_its_top_and_the_list_keeps_its_place() {
        let mut h = Harness::new("macros", "macro-full");
        h.app.shot_scroll = Some(200.0);
        for _ in 0..4 {
            h.step(vec![]);
        }
        let row = top_of(&mut h, "Macro 10:");
        let ten = h.nodes().into_iter().find(|n| n.role == Role::Button && n.name.starts_with("Macro 10:")).expect("macro 10");
        h.click(&ten);
        assert!(h.app.macro_detail() && h.app.macro_ed.selected == 9);
        let unscrolled = top_of(&mut Harness::new("macros", "macro-detail"), "Voltar para Macros");
        assert_eq!(top_of(&mut h, "Voltar para Macros"), unscrolled, "the view starts at its top");
        let back = node(&mut h, Role::Button, "Voltar para Macros");
        h.click(&back);
        assert!(!h.app.macro_detail());
        assert_eq!(top_of(&mut h, "Macro 10:"), row);
    }

    /// From the keyboard: Enter on a row opens the macro with the focus on the back
    /// button; going back puts it on the row of that macro.
    #[test]
    fn the_keyboard_keeps_its_place_between_list_and_macro() {
        let mut h = Harness::new("macros", "macro-list");
        h.tab_to("Macro 2: Clique duplo, 4 eventos, Uma vez");
        h.key(Key::Enter, Modifiers::NONE);
        h.step(vec![]);
        assert!(h.app.macro_detail());
        assert_eq!(h.focused_name().as_deref(), Some("Voltar para Macros"));
        h.key(Key::Enter, Modifiers::NONE);
        h.step(vec![]);
        assert!(!h.app.macro_detail());
        assert_eq!(h.focused_name().as_deref(), Some("Macro 2: Clique duplo, 4 eventos, Uma vez"));
    }

    /// Opened from the keyboard, the key sheet does not take the Enter that opened it
    /// as the key; it starts in its search, so Tab moves through the sheet.
    #[test]
    fn the_key_sheet_opened_from_the_keyboard_starts_in_its_search() {
        for key in [Key::Enter, Key::Space] {
            let mut h = Harness::new("macros", "macro-unsaved");
            let before = events(&h);
            h.tab_to("Tecla do evento 2: S");
            h.key(key, Modifiers::NONE);
            h.step(vec![]);
            assert_eq!(h.app.macro_ed.key_pick, Some(1), "{key:?}: the sheet stays open");
            assert!(!h.app.macro_ed.key_listening);
            assert_eq!(events(&h), before, "{key:?} is not taken as the key");
            assert_eq!(h.focused_name().as_deref(), Some("Buscar tecla"));
            h.tab_to("Clique aqui e pressione uma tecla");
            assert_eq!(h.app.macro_ed.key_pick, Some(1), "Tab moves on, it picks nothing");
            assert_eq!(events(&h), before);
            // Enter on the capture field starts listening, without taking that Enter.
            h.key(Key::Enter, Modifiers::NONE);
            assert!(h.app.macro_ed.key_listening && h.app.macro_ed.key_pick == Some(1));
            h.key(Key::B, Modifiers::NONE);
            assert_eq!(h.app.macro_ed.key_pick, None);
            assert_eq!(events(&h)[1].what, What::Key(0x05));
        }
    }

    /// Idle, the capture area is no Tab stop; when recording stops with Esc or
    /// "Parar", the keyboard is back on "Gravar".
    #[test]
    fn the_capture_area_holds_the_focus_only_while_recording() {
        let mut h = Harness::new("macros", "macro-detail");
        h.tab_to("Gravar");
        h.key(Key::Tab, Modifiers::NONE);
        assert_eq!(h.focused_name().as_deref(), Some("Apagar macro"), "the idle area is skipped");
        h.tab_to("Gravar");
        h.key(Key::Enter, Modifiers::NONE);
        assert!(h.app.macro_ed.recording.is_some());
        h.key(Key::Escape, Modifiers::NONE);
        h.step(vec![]);
        assert!(h.app.macro_ed.recording.is_none());
        assert_eq!(h.focused_name().as_deref(), Some("Gravar"));
        let rec = node(&mut h, Role::Button, "Gravar");
        h.click(&rec);
        let stop = node(&mut h, Role::Button, "Parar gravação");
        h.click(&stop);
        assert!(h.app.macro_ed.recording.is_none());
        assert_eq!(h.focused_name().as_deref(), Some("Gravar"));
    }

    /// Adding an event from the keyboard leaves the focus on "Adicionar evento";
    /// removing the last event puts it on the new last one's remove button.
    #[test]
    fn adding_and_removing_from_the_keyboard_keeps_the_focus() {
        let mut h = Harness::new("macros", "macro-detail");
        let n = events(&h).len();
        h.tab_to("Adicionar evento");
        h.key(Key::Enter, Modifiers::NONE);
        h.key(Key::ArrowDown, Modifiers::NONE);
        h.key(Key::Enter, Modifiers::NONE);
        h.step(vec![]);
        assert_eq!(events(&h).len(), n + 2);
        assert_eq!(h.focused_name().as_deref(), Some("Adicionar evento"));
        let last = format!("Remover o evento {}", n + 2);
        h.tab_to(&last);
        h.key(Key::Enter, Modifiers::NONE);
        h.step(vec![]);
        assert_eq!(events(&h).len(), n + 1);
        assert_eq!(h.focused_name(), Some(format!("Remover o evento {}", n + 1)));
    }

    /// While the macro is saved the General card's labels dim with their controls.
    #[test]
    fn the_general_labels_dim_while_saving() {
        use crate::theme::Tokens;
        use eframe::egui::Theme;
        let t = Tokens::for_theme(Theme::Light);
        for (state, want) in [("macro-detail", t.text_primary), ("macro-saving", t.text_tertiary)] {
            let mut h = Harness::new("macros", state);
            assert_eq!(h.text_colors(&["Nome", "Reprodução"]), vec![Some(want); 2], "{state}");
        }
    }

    /// A number typed in a wait counts when an earlier field takes the focus (the
    /// fields share one typing buffer).
    #[test]
    fn a_typed_wait_counts_when_an_earlier_field_takes_the_focus() {
        let mut h = Harness::new("macros", "macro-detail");
        let field = |i: usize| Id::NULL.with(("macro-wait", 0usize, i));
        h.ctx.memory_mut(|m| m.request_focus(field(3)));
        h.step(vec![]);
        h.step(vec![]);
        h.step(vec![eframe::egui::Event::Text("55".into())]);
        assert!(h.app.macro_ed.buffer.as_ref().is_some_and(|(id, _)| *id == field(3)), "typing in event 4");
        h.ctx.memory_mut(|m| m.request_focus(field(1)));
        h.step(vec![]);
        h.step(vec![]);
        assert_eq!(events(&h)[3].wait_ms, 3055, "the typed number counts");
    }

    /// A release whose press came before the recording is not recorded: the Enter
    /// that pressed "Gravar" leaves no stray key-up in the macro.
    #[test]
    fn a_release_without_its_press_is_not_recorded() {
        let mut ed = MacroEditor { edit: Some(Macro::empty("R")), recording: Some(Recording { last: None, full: false, from: 0 }), ..Default::default() };
        ed.record(Event::key(0x28, false, 0), 1.0);
        ed.record(Event::button(0, false, 0), 1.1);
        assert!(ed.edit.as_ref().unwrap().events.is_empty());
        ed.record(Event::key(0x04, true, 0), 1.2);
        ed.record(Event::key(0x04, false, 0), 1.3);
        ed.record(Event::key(0x04, false, 0), 1.4);
        assert_eq!(ed.edit.as_ref().unwrap().events.len(), 2, "one release per press");

        let mut h = Harness::new("macros", "macro-detail");
        let n = events(&h).len();
        h.tab_to("Gravar");
        h.key(Key::Enter, Modifiers::NONE);
        assert!(h.app.macro_ed.recording.is_some());
        assert_eq!(events(&h).len(), n);
    }

    /// In the key sheet, focusing the search ends the listening so the search and the
    /// list can be used.
    #[test]
    fn the_key_sheets_search_stops_the_listening() {
        let mut h = Harness::new("macros", "macro-key");
        assert!(h.app.macro_ed.key_listening);
        h.ctx.memory_mut(|m| m.request_focus(Id::NULL.with("macro-key-search")));
        h.step(vec![]);
        h.step(vec![]);
        assert!(!h.app.macro_ed.key_listening);
        h.step(vec![eframe::egui::Event::Text("ctrl".into())]);
        assert_eq!(h.app.macro_ed.key_pick, Some(0), "typing searches; it picks nothing");
        assert_eq!(h.app.macro_ed.key_search, "ctrl");
        let found: Vec<String> = h.nodes().into_iter().filter(|n| n.role == Role::RadioButton).map(|n| n.name).collect();
        assert!(found.iter().any(|n| n.starts_with("Ctrl esquerdo")), "the list shows what matches: {found:?}");
        assert!(!found.iter().any(|n| n == "B"), "and only that");
    }

    /// A list read that failed stops the spinner and says so where the list would be:
    /// the window goes idle instead of repainting for ever.
    #[test]
    fn a_failed_list_read_is_said_and_stops_the_spinner() {
        use crate::worker::{Ev, FailKind, Failure, Op};
        let mut h = Harness::new("macros", "normal");
        h.app.macros = None;
        h.app.on_event(Ev::Failed(Failure { op: Op::Macro, kind: FailKind::Io, message: "macro list: no answer".into(), offset: None }));
        for _ in 0..20 {
            h.step(vec![]);
        }
        assert!(h.find(Role::Label, Lang::Pt.tr(S::MacrosLoadFailed)).is_some());
        assert!(h.find(Role::Label, Lang::Pt.tr(S::MacrosLoading)).is_none());
        let out = h.step(vec![]);
        assert!(out.viewport_output.values().all(|v| v.repaint_delay == std::time::Duration::MAX), "no spinner left turning");
    }

    /// The key sheet's list is one Tab stop, as the picker's: from the search, Tab
    /// reaches the capture field, the event's key, then Cancelar; the arrows walk the
    /// rows and Enter takes the one with the focus.
    #[test]
    fn the_key_sheets_list_is_one_tab_stop() {
        let mut h = Harness::new("macros", "macro-unsaved");
        h.tab_to("Tecla do evento 2: S");
        h.key(Key::Enter, Modifiers::NONE);
        h.step(vec![]);
        assert_eq!(h.focused_name().as_deref(), Some("Buscar tecla"));
        let mut order = Vec::new();
        for _ in 0..3 {
            h.key(Key::Tab, Modifiers::NONE);
            order.push(h.focused_name().unwrap_or_default());
        }
        assert_eq!(order, ["Clique aqui e pressione uma tecla", "S", "Cancelar"]);
        h.tab_to("S");
        h.key(Key::ArrowDown, Modifiers::NONE);
        h.step(vec![]);
        assert_eq!(h.focused_name().as_deref(), Some("T"));
        assert_eq!(h.app.macro_ed.key_pick, Some(1), "an arrow only moves the focus");
        h.key(Key::Enter, Modifiers::NONE);
        assert_eq!(h.app.macro_ed.key_pick, None);
        assert_eq!(events(&h)[1].what, What::Key(0x17));
    }

    /// The title block keeps two lines while a name is typed into an empty field, so
    /// the field never moves under the caret.
    #[test]
    fn the_title_keeps_its_height_while_a_name_is_typed() {
        let mut h = Harness::new("macros", "macro-new");
        let top = |h: &mut Harness| top_of(h, "Nome");
        let before = top(&mut h);
        h.app.macro_ed.edit.as_mut().unwrap().name = "M".into();
        h.step(vec![]);
        assert_eq!(top(&mut h), before, "a first letter");
        h.app.macro_ed.edit.as_mut().unwrap().name.clear();
        h.step(vec![]);
        assert_eq!(top(&mut h), before, "an empty name");
        assert!(h.find(Role::Label, "0 eventos · Uma vez").is_some(), "the slot over what the list says of it");
    }

    /// Tab goes through a timeline row left to right: key, action, wait, up, down,
    /// remove.
    #[test]
    fn tab_goes_through_an_event_left_to_right() {
        let mut h = Harness::new("macros", "macro-unsaved");
        h.tab_to("Tecla do evento 2: S");
        let mut seen = Vec::new();
        for _ in 0..5 {
            h.key(Key::Tab, Modifiers::NONE);
            seen.push(h.focused_name().unwrap_or_default());
        }
        assert_eq!(seen, ["Ação do evento 2: Pressionar", "Espera depois do evento 2 (ms)", "Subir o evento 2", "Descer o evento 2", "Remover o evento 2"]);
    }
}
