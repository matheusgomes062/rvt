//! The button function picker: a sheet with the categories as a source list at the
//! left and the chosen category's pane at the right. Keyboard keys are read only from
//! this window's own key events, and only while the picker is listening.

use crate::app::App;
use crate::i18n::{Lang, S};
use crate::icons::{self, Icon};
use crate::labels;
use crate::pages::slot_name;
use crate::theme::{self, CONTROL_HEIGHT, CONTROL_RADIUS, Tokens};
use crate::widgets::{self as w, Kind, Look};
use eframe::egui::{
    self, Align, Color32, CornerRadius, EventFilter, Id, Key, Layout, Rect, Response, Role, ScrollArea, Sense, Ui, UiBuilder, WidgetInfo,
    pos2, vec2,
};
use rvt::buttons::{self, Action, WheelDir};
use rvt::keys;
use rvt::macro_dev::MacroEntry;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cat {
    Mouse,
    Wheel,
    Keyboard,
    Combo,
    Media,
    Dpi,
    Functions,
    Macro,
    Disabled,
    Default,
}

impl Cat {
    fn label(self) -> S {
        match self {
            Cat::Mouse => S::CatMouse,
            Cat::Wheel => S::CatWheel,
            Cat::Keyboard => S::CatKeyboard,
            Cat::Combo => S::CatCombo,
            Cat::Media => S::CatMedia,
            Cat::Dpi => S::CatDpi,
            Cat::Functions => S::CatFunctions,
            Cat::Macro => S::CatMacro,
            Cat::Disabled => S::CatDisabled,
            Cat::Default => S::CatDefault,
        }
    }
}

/// The modifier bits of the picker's toggles: the left-hand keys of the HID byte.
pub const MOD_CTRL: u8 = 0x01;
pub const MOD_SHIFT: u8 = 0x02;
pub const MOD_ALT: u8 = 0x04;
pub const MOD_WIN: u8 = 0x08;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Picker {
    pub slot: usize,
    pub cat: Cat,
    /// The keyboard category is waiting for a key press.
    pub listening: bool,
    pub search: String,
    /// The combination being built.
    pub mods: u8,
    pub keys: [u8; 3],
    /// Which key of the combination is waiting for a press.
    pub key_target: Option<usize>,
    /// The keyboard category just opened: its search field takes the focus once.
    focus_search: bool,
    /// The arrow keys moved the category: the keyboard follows it to its row.
    focus_list: bool,
    /// The pane just opened: scroll its current function into view once.
    reveal: bool,
    /// The pane's list is one tab stop: which row it is.
    rows: RowCursor,
}

/// The one row of a choice list that takes the keyboard focus. The arrows move it;
/// Space and Enter choose the focused row.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct RowCursor {
    /// Set by the arrows; none: the chosen row, else the first that can be chosen.
    at: Option<usize>,
    /// The arrows moved it: the row takes the focus when it is drawn next.
    focus: bool,
}

pub fn categories(slot: usize) -> Vec<Cat> {
    let mut v = vec![Cat::Mouse];
    if buttons::is_wheel_slot(slot) {
        v.push(Cat::Wheel);
    }
    v.extend([Cat::Keyboard, Cat::Combo, Cat::Media, Cat::Dpi, Cat::Functions, Cat::Macro, Cat::Disabled, Cat::Default]);
    v
}

impl Picker {
    /// Open on the category of what the button does now.
    pub fn new(slot: usize, current: Action) -> Picker {
        let mut p = Picker {
            slot,
            cat: Cat::Mouse,
            listening: false,
            search: String::new(),
            mods: 0,
            keys: [0; 3],
            key_target: None,
            focus_search: false,
            focus_list: false,
            reveal: true,
            rows: RowCursor::default(),
        };
        p.cat = match current {
            Action::Mouse(_) => Cat::Mouse,
            Action::WheelDir(_) | Action::Wheel { .. } if buttons::is_wheel_slot(slot) => Cat::Wheel,
            Action::Key(_) => Cat::Keyboard,
            Action::Combo { mods, k1, k2 } => {
                // Both hands' modifiers map onto the four toggles.
                p.mods = (mods | (mods >> 4)) & 0x0F;
                p.keys = [k1, k2, 0];
                Cat::Combo
            }
            Action::Keys(k) => {
                p.keys = k;
                Cat::Combo
            }
            Action::Media(_) => Cat::Media,
            Action::Dpi(_) => Cat::Dpi,
            Action::Special(_) | Action::Device(_) => Cat::Functions,
            Action::Macro(_) => Cat::Macro,
            Action::Disabled => Cat::Disabled,
            Action::Default => Cat::Default,
            _ => Cat::Mouse,
        };
        p.focus_search = p.cat == Cat::Keyboard;
        p
    }

    /// How many keys the combination may hold: two beside modifiers, else three.
    pub fn max_keys(&self) -> usize {
        if self.mods != 0 { 2 } else { 3 }
    }

    /// The combination as an action, once it has a key.
    pub fn combo_action(&self) -> Option<Action> {
        let ks: Vec<u8> = self.keys.iter().copied().filter(|&k| k != 0).take(self.max_keys()).collect();
        if ks.is_empty() {
            return None;
        }
        Some(if self.mods != 0 {
            Action::Combo { mods: self.mods, k1: ks[0], k2: ks.get(1).copied().unwrap_or(0) }
        } else {
            let mut k = [0u8; 3];
            k[..ks.len()].copy_from_slice(&ks);
            Action::Keys(k)
        })
    }

    /// Take a key pressed in this window while listening. Modifiers become toggles in
    /// a combination; in the keyboard category they are keys like any other.
    pub fn take_key(&mut self, usage: u8) -> Option<Action> {
        if self.listening {
            self.listening = false;
            return Some(Action::Key(usage));
        }
        if let Some(i) = self.key_target.take() {
            if let Some(bit) = keys::modifier_bit(usage) {
                self.mods |= (bit | (bit >> 4)) & 0x0F;
                self.key_target = Some(i);
            } else if i < 3 {
                self.keys[i] = usage;
                // keep the keys packed from the left
                let mut ks: Vec<u8> = self.keys.iter().copied().filter(|&k| k != 0).collect();
                ks.dedup();
                self.keys = [0; 3];
                for (j, k) in ks.into_iter().take(3).enumerate() {
                    self.keys[j] = k;
                }
            }
        }
        None
    }

    /// Show another category: whatever was listening stops, its pane scrolls to the
    /// current function, and the keyboard category's search takes the focus unless the
    /// arrow keys are moving through the list (the focus stays there).
    fn show(&mut self, cat: Cat, by_keys: bool) {
        self.cat = cat;
        self.listening = false;
        self.key_target = None;
        self.reveal = true;
        self.rows = RowCursor::default();
        self.focus_list = by_keys;
        self.focus_search = !by_keys && cat == Cat::Keyboard;
    }
}

/// The key pressed this frame (not a repeat), from the window's own events.
pub fn key_pressed(ui: &Ui) -> Option<u8> {
    ui.input(|i| {
        i.events.iter().find_map(|e| match e {
            egui::Event::Key { key, physical_key, pressed: true, repeat: false, .. } if *key != egui::Key::Escape => {
                labels::usage_of_key(physical_key.unwrap_or(*key)).or_else(|| labels::usage_of_key(*key))
            }
            _ => None,
        })
    })
}

/// A compact capture field that takes the keyboard focus while it listens, so Tab,
/// Enter and the arrows reach it instead of moving focus or pressing a button. The
/// accent ring shows while it listens (or has the keyboard focus).
pub fn listen_box(ui: &mut Ui, t: &Tokens, id: Id, width: f32, listening: bool, idle: &str, active: &str) -> Response {
    capture_field(ui, t, id, width, listening, idle, active, false)
}

/// `listen_box`, whose idle text is a chosen key (`filled`) rather than a prompt: it
/// reads in primary, so a set key never looks like a placeholder.
#[allow(clippy::too_many_arguments)]
fn capture_field(ui: &mut Ui, t: &Tokens, id: Id, width: f32, listening: bool, idle: &str, active: &str, filled: bool) -> Response {
    // One widget only: the allocation senses nothing, or it would be a second,
    // nameless tab stop.
    let (rect, _) = ui.allocate_exact_size(vec2(width, CONTROL_HEIGHT), Sense::hover());
    let resp = ui.interact(rect, id, Sense::click());
    let text = if listening { active } else { idle };
    let spoken = text.to_string();
    resp.widget_info(|| WidgetInfo::labeled(Role::Button, true, &spoken));
    if listening {
        resp.request_focus();
        ui.memory_mut(|m| {
            m.set_focus_lock_filter(resp.id, EventFilter { tab: true, horizontal_arrows: true, vertical_arrows: true, escape: false })
        });
    }
    let look = Look::of(ui, &resp, true);
    let p = ui.painter();
    let radius = f32::from(CONTROL_RADIUS);
    let fill = if listening { t.fill } else { look.fill(t.fill, t.fill_strong, t.neutral_pressed) };
    p.rect_filled(rect, CornerRadius::same(CONTROL_RADIUS), fill);
    // A prompt is secondary on the resting fill only: on the hover and pressed fills
    // secondary falls under 4.5:1 in dark mode, so the text turns primary there.
    let quiet = !listening && !filled && look.hover == 0.0 && look.press == 0.0;
    let glyph = if listening { t.accent_text } else { t.text_secondary };
    let color = if quiet { t.text_secondary } else { t.text_primary };
    icons::paint(p, pos2(rect.left() + w::FIELD_GLYPH_X, rect.center().y), theme::GLYPH, Icon::Keyboard, glyph);
    let text_x = rect.left() + w::FIELD_TEXT_X;
    let g = w::galley_clamped(ui, text, theme::body(), color, (rect.right() - 10.0 - text_x).max(1.0), 1);
    p.galley(pos2(text_x, text_top(&g, rect)), g, color);
    if listening || look.focus {
        w::paint_focus_ring(p, t, rect, radius);
    }
    resp
}

/// The source list's width.
const LIST_W: f32 = 148.0;
/// A category row of the source list, and the gap between rows.
const LIST_ROW: f32 = 32.0;
const LIST_GAP: f32 = 2.0;
/// From the list to the pane divider, and from the divider to the pane.
const PANE_GAP: f32 = 12.0;
/// A choice in the pane; one with a second line grows to fit it.
const CHOICE_ROW: f32 = 36.0;
/// The text inside a choice's hover fill.
const CHOICE_PAD: f32 = 10.0;
/// What the sheet needs besides its two panes: padding, title, the "Agora" line, the
/// gaps and the footer: 156 on the screenshots, with room for rounding, or the sheet
/// would leave its usual top by a fraction. A longer "Agora" line only moves the sheet
/// to the centre, where it scrolls if it must.
const CHROME: f32 = 160.0;
const BODY_MIN: f32 = 220.0;
const BODY_MAX: f32 = 360.0;
/// The shortcut preview at the top of the combination pane.
const PREVIEW_H: f32 = 60.0;
/// Its key caps: taller than `w::key_cap`, with room each side of the label and of
/// every "+".
const PREVIEW_CAP_H: f32 = 28.0;
const PREVIEW_CAP_PAD: f32 = 10.0;
const PREVIEW_CAP_RADIUS: u8 = 6;
const PREVIEW_PLUS_GAP: f32 = 6.0;
/// The modifier chips: capsules with room for a check before the label.
const CHIP_PAD: f32 = 12.0;
const CHIP_CHECK: f32 = 12.0;

/// The top of a one-line galley centred in `rect`, rounded, half a pixel up because
/// Inter's line box has more room below the baseline.
fn text_top(g: &egui::Galley, rect: Rect) -> f32 {
    (rect.center().y - g.size().y / 2.0 - 0.5).round()
}

/// One choice of a pane.
pub(crate) struct Item {
    action: Action,
    label: String,
    /// A short caption at the right (a key's name in the core).
    trailing: Option<String>,
    /// A second line: what it does, or why it cannot be chosen.
    note: Option<&'static str>,
    spoken: String,
    enabled: bool,
}

impl Item {
    fn new(action: Action, label: impl Into<String>, note: Option<&'static str>, enabled: bool) -> Item {
        let label = label.into();
        let spoken = match note {
            Some(n) => format!("{label}. {n}"),
            None => label.clone(),
        };
        Item { action, label, trailing: None, note, spoken, enabled }
    }
}

/// A source-list row: one tab stop for the whole list (only the chosen row takes the
/// focus; the arrows move the choice), a `fill` pill and a semibold label when chosen.
fn source_row(ui: &mut Ui, t: &Tokens, text: &str, selected: bool) -> Response {
    let sense = if selected { Sense::click() } else { Sense::CLICK };
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width().max(1.0), LIST_ROW), sense);
    w::tab_info(&resp, selected, text);
    let look = Look::of(ui, &resp, true);
    if ui.is_rect_visible(rect) {
        let p = ui.painter();
        let radius = CornerRadius::same(CONTROL_RADIUS);
        let fill = if selected { look.fill(t.fill, t.fill, t.fill_strong) } else { look.fill(Color32::TRANSPARENT, t.row_hover, t.row_pressed) };
        p.rect_filled(rect, radius, fill);
        // Chosen is also told by the weight, not by the fill alone.
        let font = if selected { theme::body_semibold() } else { theme::body() };
        let g = w::galley_clamped(ui, text, font, t.text_primary, (rect.width() - 2.0 * CHOICE_PAD).max(1.0), 1);
        p.galley(pos2(rect.left() + CHOICE_PAD, text_top(&g, rect)), g, t.text_primary);
        if look.focus {
            w::paint_focus_ring_inside(p, t, rect, f32::from(CONTROL_RADIUS));
        }
    }
    resp
}

/// Up and Down (Home and End) on the focused category: the row to choose. The list
/// keeps the arrows, so they never also move the focus.
fn list_key(ui: &Ui, id: Id, at: usize, n: usize) -> Option<usize> {
    w::hold_arrows(ui, id, false, true);
    let last = n.saturating_sub(1);
    ui.input(|i| {
        if i.key_pressed(Key::ArrowUp) {
            Some(at.saturating_sub(1))
        } else if i.key_pressed(Key::ArrowDown) {
            Some((at + 1).min(last))
        } else if i.key_pressed(Key::Home) {
            Some(0)
        } else if i.key_pressed(Key::End) {
            Some(last)
        } else {
            None
        }
    })
}

/// A choice: label, optional second line and trailing caption, the checkmark when it
/// is the button's function now. Role radio button. A hairline above every row but
/// the first, from the text's edge. Only the list's `stop` row takes the focus.
fn choice(ui: &mut Ui, t: &Tokens, it: &Item, chosen: bool, first: bool, stop: bool) -> Response {
    let width = ui.available_width().max(1.0);
    let check = theme::GLYPH + 8.0;
    let trailing = it.trailing.as_ref().map(|s| w::galley(ui, s.as_str(), theme::footnote(), t.text_secondary, f32::INFINITY));
    let trail_w = trailing.as_ref().map_or(0.0, |g| g.size().x + theme::ROW_GAP);
    let text_w = (width - 2.0 * CHOICE_PAD - check - trail_w).max(40.0);
    let color = if it.enabled { t.text_primary } else { t.text_tertiary };
    let g = w::galley(ui, it.label.as_str(), theme::body(), color, text_w);
    let gn = it.note.map(|n| w::galley(ui, n, theme::footnote(), t.text_secondary, text_w));
    let text_h = g.size().y + gn.as_ref().map_or(0.0, |n| n.size().y + 1.0);
    let h = if gn.is_some() { text_h + 2.0 * theme::ROW_PAD_Y } else { CHOICE_ROW }.max(CHOICE_ROW).round();
    let top = ui.cursor().top();
    if !first {
        let left = ui.cursor().left();
        ui.painter().hline(left + CHOICE_PAD..=left + width, top + 0.5, t.hairline());
    }
    let sense = match (it.enabled, stop) {
        (true, true) => Sense::click(),
        (true, false) => Sense::CLICK,
        (false, _) => Sense::hover(),
    };
    let (rect, resp) = ui.allocate_exact_size(vec2(width, h), sense);
    let spoken = it.spoken.clone();
    resp.widget_info(|| WidgetInfo::selected(Role::RadioButton, it.enabled, chosen, &spoken));
    let look = Look::of(ui, &resp, it.enabled);
    if ui.is_rect_visible(rect) {
        let p = ui.painter();
        let radius = CornerRadius::same(CONTROL_RADIUS);
        p.rect_filled(rect, radius, look.fill(Color32::TRANSPARENT, t.row_hover, t.row_pressed));
        let x = rect.left() + CHOICE_PAD;
        let ty = (rect.center().y - text_h / 2.0).round();
        let gh = g.size().y;
        p.galley(pos2(x, ty), g, color);
        if let Some(gn) = gn {
            p.galley(pos2(x, ty + gh + 1.0), gn, t.text_secondary);
        }
        let right = rect.right() - CHOICE_PAD;
        if chosen {
            let c = if it.enabled { t.accent_text } else { t.text_tertiary };
            icons::paint(p, pos2(right - theme::GLYPH / 2.0, rect.center().y), theme::GLYPH, Icon::Check, c);
        }
        if let Some(gt) = trailing {
            let at = pos2(right - check - gt.size().x, text_top(&gt, rect));
            p.galley(at, gt, t.text_secondary);
        }
        if look.focus {
            w::paint_focus_ring_inside(p, t, rect, f32::from(CONTROL_RADIUS));
        }
    }
    resp
}

/// The width every modifier chip takes: the widest label in semibold with its check.
fn chip_width(ui: &Ui, texts: &[&str]) -> f32 {
    let w = texts.iter().map(|s| w::text_width(ui, s, theme::body_semibold())).fold(0.0, f32::max);
    (w + CHIP_CHECK + 4.0 + 2.0 * CHIP_PAD).ceil()
}

/// A modifier toggle. On: accent capsule, a check and a white semibold label; off: a
/// `fill` capsule. Role check box, so its state is spoken as on or off.
fn chip(ui: &mut Ui, t: &Tokens, text: &str, on: bool, width: f32) -> Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(width, CONTROL_HEIGHT), Sense::click());
    let name = text.to_string();
    resp.widget_info(|| WidgetInfo::selected(Role::CheckBox, true, on, &name));
    let look = Look::of(ui, &resp, true);
    let p = ui.painter();
    let radius = CONTROL_HEIGHT / 2.0;
    let (fill, fg, font) = if on {
        (look.fill(t.accent, t.accent_hover, t.accent_pressed), t.on_accent, theme::body_semibold())
    } else {
        (look.fill(t.fill, t.fill_strong, t.neutral_pressed), t.text_primary, theme::body_medium())
    };
    p.rect_filled(rect, CornerRadius::from(radius), fill);
    let g = p.layout_no_wrap(text.to_owned(), font, fg);
    let lead = if on { CHIP_CHECK + 4.0 } else { 0.0 };
    let left = (rect.center().x - (lead + g.size().x) / 2.0).round();
    if on {
        icons::paint(p, pos2(left + CHIP_CHECK / 2.0, rect.center().y), CHIP_CHECK, Icon::Check, fg);
    }
    p.galley(pos2(left + lead, text_top(&g, rect)), g, fg);
    if look.focus {
        w::paint_focus_ring(p, t, rect, radius);
    }
    resp
}

impl App {
    pub fn open_picker(&mut self, slot: usize) {
        let current = self.draft.as_ref().map_or(Action::Default, |d| d.buttons[slot]);
        self.picker = Some(Picker::new(slot, current));
    }

    /// The picker was opened from the keyboard: its chosen category takes the focus,
    /// so the sheet is announced and Tab starts inside it. The keyboard category gives
    /// it to its search field instead; a sheet opened with the mouse stays ring-less.
    pub fn picker_focus_list(&mut self) {
        if let Some(p) = self.picker.as_mut() {
            p.focus_list = p.cat != Cat::Keyboard;
        }
    }

    fn macro_name_of(&self, i: u8) -> Option<String> {
        match self.macros.as_ref()?.get(usize::from(i))? {
            MacroEntry::Macro(m) => Some(m.name.clone()),
            MacroEntry::Damaged { name, .. } => Some(name.clone()),
            MacroEntry::Empty => None,
        }
    }

    pub fn action_words(&self, slot: usize, a: Action) -> String {
        labels::action_text(self.lang, slot, a, &|i| self.macro_name_of(i))
    }

    pub fn picker_dialog(&mut self, ctx: &egui::Context, t: &Tokens) {
        let Some(mut p) = self.picker.clone() else { return };
        let lang = self.lang;
        let current = self.draft.as_ref().map_or(Action::Default, |d| d.buttons[p.slot]);
        let mut chosen: Option<Action> = None;
        let mut cancel = false;
        let title = self.fill(S::PickerTitle, &[&slot_name(lang, p.slot)]);
        // After the colon in lower case in Portuguese: "Agora: troca da taxa de polling". The default
        // names its factory function in brackets, not as a second "Padrão:".
        let factory = buttons::default_bytes(p.slot).map(Action::decode).filter(|f| *f != Action::Default);
        let now = match (current, factory) {
            (Action::Default, Some(f)) => self.fill(S::PickerNowDefault, &[&labels::after_colon(lang, &self.action_words(p.slot, f))]),
            _ => self.fill(S::PickerNow, &[&labels::after_colon(lang, &self.action_words(p.slot, current))]),
        };
        // The panes take the window's height down to the minimum window. The source list
        // stays whole even where that moves the sheet from its usual top to the centre
        // (a wheel button at the minimum size).
        let screen_h = ctx.content_rect().height();
        let list_h = categories(p.slot).len() as f32 * (LIST_ROW + LIST_GAP) - LIST_GAP;
        let at_top = screen_h - theme::SHEET_TOP - 16.0 - CHROME;
        let centred = screen_h - 32.0 - CHROME;
        let body_h = at_top.max(list_h).min(centred).min(BODY_MAX).max(BODY_MIN);
        let resp = w::dialog(ctx, t, "picker", &title, theme::SHEET_PICKER_WIDTH, |ui| {
            w::sheet_title(ui, t, &title);
            w::label(ui, &now, theme::body(), t.text_secondary);
            ui.add_space(4.0);
            let width = ui.available_width().max(1.0);
            let (body, _) = ui.allocate_exact_size(vec2(width, body_h), Sense::hover());
            let list = Rect::from_min_size(body.min, vec2(LIST_W, body_h));
            ui.painter().vline(list.right() + PANE_GAP + 0.5, body.y_range(), t.hairline());
            let pane = Rect::from_min_max(pos2((list.right() + 2.0 * PANE_GAP + 1.0).min(body.right()), body.top()), body.max);
            w::place(ui, list, Layout::top_down(Align::Min), |ui| self.picker_categories(ui, t, &mut p));
            if let Some(a) = w::place(ui, pane, Layout::top_down(Align::Min), |ui| self.picker_pane(ui, t, &mut p, current)) {
                chosen = Some(a);
            }
            // Cancel alone, at the trailing edge, in every category: the combination's
            // own button is in its pane, so the footer never changes.
            let cancel_b = w::SheetButton { text: lang.tr(S::Cancel), kind: Kind::Neutral, enabled: true };
            if w::sheet_buttons(ui, t, &[cancel_b], None, false).is_some() {
                cancel = true;
            }
        });
        if resp.escape || resp.outside {
            cancel = true;
        }
        if cancel {
            self.picker = None;
            return;
        }
        if let Some(a) = chosen {
            if let Some(d) = self.draft.as_mut() {
                d.buttons[p.slot] = a;
            }
            self.picker = None;
            if !self.busy() {
                self.apply = crate::app::ApplyState::Idle;
            }
            self.recompute_pending();
            return;
        }
        self.picker = Some(p);
    }

    /// The source list of categories.
    fn picker_categories(&self, ui: &mut Ui, t: &Tokens, p: &mut Picker) {
        let cats = categories(p.slot);
        let mut to: Option<(Cat, bool)> = None;
        ScrollArea::vertical().id_salt("picker-categories").auto_shrink([false, false]).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = LIST_GAP;
            for (i, &c) in cats.iter().enumerate() {
                let selected = p.cat == c;
                let r = source_row(ui, t, self.lang.tr(c.label()), selected);
                if r.clicked() {
                    to = Some((c, false));
                }
                if selected {
                    if p.reveal {
                        // A list cut short by a short window still shows its choice.
                        r.scroll_to_me(None);
                    }
                    if p.focus_list {
                        r.request_focus();
                        p.focus_list = false;
                    }
                    if r.has_focus() {
                        if let Some(j) = list_key(ui, r.id, i, cats.len()).filter(|&j| j != i) {
                            to = Some((cats[j], true));
                        }
                    }
                }
            }
        });
        if let Some((c, by_keys)) = to {
            p.show(c, by_keys);
            if by_keys {
                // The new row may be drawn already: it takes the focus next pass.
                ui.ctx().request_repaint();
            }
        }
    }

    /// The pane of the chosen category. Returns the function chosen in it.
    fn picker_pane(&self, ui: &mut Ui, t: &Tokens, p: &mut Picker, current: Action) -> Option<Action> {
        ui.spacing_mut().item_spacing.y = 0.0;
        let chosen = match p.cat {
            Cat::Keyboard => self.keyboard_pane(ui, t, p, current),
            Cat::Combo => {
                ScrollArea::vertical()
                    .id_salt(("picker-choices", Cat::Combo as u8))
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = 0.0;
                        self.combo_pane(ui, t, p)
                    })
                    .inner
            }
            _ => {
                let items = self.picker_items(p);
                let slot = p.slot;
                let reveal = p.reveal;
                let empty = (p.cat == Cat::Macro && items.is_empty()).then(|| self.tr(S::PickerNoMacros));
                // The sideways scroll's caveat holds for two rows: said once, under them.
                let footnote = (p.cat == Cat::Wheel).then(|| self.tr(S::WheelSidewaysNote));
                let rows = &mut p.rows;
                ScrollArea::vertical()
                    .id_salt(("picker-choices", p.cat as u8))
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = 0.0;
                        if let Some(text) = empty {
                            pane_note(ui, t, text);
                        }
                        let chosen = choice_rows(ui, t, &items, slot, current, reveal, rows);
                        if let Some(text) = footnote {
                            ui.add_space(8.0);
                            pane_footnote(ui, t, text);
                        }
                        chosen
                    })
                    .inner
            }
        };
        p.reveal = false;
        chosen
    }

    /// The choices of every category but the keyboard and the combination: the same
    /// functions, notes and limits as ever.
    fn picker_items(&self, p: &Picker) -> Vec<Item> {
        let lang = self.lang;
        match p.cat {
            Cat::Mouse => [
                (buttons::MOUSE_LEFT, S::FnLeft),
                (buttons::MOUSE_RIGHT, S::FnRight),
                (buttons::MOUSE_MIDDLE, S::FnMiddle),
                (buttons::MOUSE_BACK, S::FnBack),
                (buttons::MOUSE_FORWARD, S::FnForward),
            ]
            .into_iter()
            .map(|(m, s)| Item::new(Action::Mouse(m), lang.tr(s), None, true))
            .collect(),
            Cat::Wheel => [WheelDir::Up, WheelDir::Down, WheelDir::Left, WheelDir::Right]
                .into_iter()
                .map(|d| {
                    let mut it = Item::new(Action::WheelDir(d), labels::wheel_label(lang, d), None, true);
                    // Shown once in the pane's footnote; each sideways row still says it.
                    if d.horizontal() {
                        it.spoken = format!("{}. {}", it.label, lang.tr(S::WheelSidewaysNote));
                    }
                    it
                })
                .collect(),
            Cat::Media => keys::MEDIA.iter().map(|&(_, u)| Item::new(Action::Media(u), labels::media_label(lang, u), None, true)).collect(),
            Cat::Dpi => [(5, S::FnDpiUp), (6, S::FnDpiDown), (3, S::FnDpiCycleUp), (4, S::FnDpiCycleDown)]
                .into_iter()
                .map(|(n, s)| Item::new(Action::Dpi(n), lang.tr(s), None, true))
                .collect(),
            Cat::Functions => vec![
                Item::new(Action::Special(1), lang.tr(S::FnSniper), Some(lang.tr(S::FnSniperNote)), true),
                Item::new(Action::Special(2), lang.tr(S::FnFire), Some(lang.tr(S::FnFireNote)), true),
                Item::new(Action::Device(0), lang.tr(S::FnPolling), None, true),
                Item::new(Action::Device(2), lang.tr(S::FnNextProfile), None, true),
                Item::new(Action::Device(3), lang.tr(S::FnNextReceiver), None, true),
            ],
            Cat::Macro => {
                let list = self.macros.clone().unwrap_or_default();
                list.iter()
                    .enumerate()
                    .filter_map(|(i, e)| match e {
                        MacroEntry::Macro(m) => {
                            let text = lang.fill(S::FnMacroNamed, &[&(i + 1).to_string(), &m.name]);
                            // A macro without events cannot be played: shown, with the reason.
                            let ok = !m.events.is_empty();
                            let note = (!ok).then(|| lang.tr(S::MacroNoEventsNote));
                            Some(Item::new(Action::Macro(i as u8), text, note, ok))
                        }
                        _ => None,
                    })
                    .collect()
            }
            Cat::Disabled => vec![Item::new(Action::Disabled, lang.tr(S::FnDisabled), Some(lang.tr(S::FnDisabledNote)), true)],
            Cat::Default => vec![Item::new(Action::Default, self.action_words(p.slot, Action::Default), Some(lang.tr(S::FnDefaultNote)), true)],
            Cat::Keyboard | Cat::Combo => Vec::new(),
        }
    }

    /// The keyboard category: the search first, then the capture field, then the keys.
    fn keyboard_pane(&self, ui: &mut Ui, t: &Tokens, p: &mut Picker, current: Action) -> Option<Action> {
        let lang = self.lang;
        // The fields end where the rows of the list below them end.
        let width = ui.available_width().max(1.0);
        let mut chosen = None;
        let search = w::search_field(ui, t, Id::NULL.with(("picker", "key-search")), &mut p.search, width, lang.tr(S::KeySearch), lang.tr(S::KeySearchHint));
        if search.changed() {
            // Another list: its tab stop is the chosen key again, or the first.
            p.rows = RowCursor::default();
        }
        if p.focus_search {
            // Once, when the category opens; never while a key is being listened for.
            if !p.listening {
                search.request_focus();
            }
            p.focus_search = false;
        }
        // Typing a search must never choose a key: the field and the listening
        // exclude each other.
        if search.has_focus() || search.clicked() {
            p.listening = false;
        }
        ui.add_space(12.0);
        // Only a field that was listening before this pass takes a key: Enter or Space
        // that starts the listening from the keyboard is a key event of this same pass.
        let was_listening = p.listening;
        let r = listen_box(ui, t, Id::NULL.with(("picker", "listen")), width, p.listening, lang.tr(S::ListenIdle), lang.tr(S::ListenActive));
        if r.clicked() {
            p.listening = true;
            // Before the search field is drawn again, or it would stop the listening.
            r.request_focus();
        }
        if was_listening && p.listening {
            if let Some(u) = key_pressed(ui) {
                chosen = p.take_key(u);
            }
        }
        ui.add_space(6.0);
        pane_footnote(ui, t, lang.tr(S::ListenPrivacy));
        ui.add_space(10.0);
        let items = key_items(lang, &p.search, labels::key_list());
        let slot = p.slot;
        let reveal = p.reveal;
        let rows = &mut p.rows;
        let picked = ScrollArea::vertical()
            .id_salt(("picker-choices", Cat::Keyboard as u8))
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                if items.is_empty() {
                    pane_note(ui, t, lang.tr(S::KeySearchNone));
                }
                choice_rows(ui, t, &items, slot, current, reveal, rows)
            })
            .inner;
        chosen.or(picked)
    }

    /// The combination category: the shortcut as key caps, the modifier chips, a capture
    /// field per key, "Limpar teclas" with "Usar esta combinação" across from it, and the
    /// limits. Returns the combination when it is used.
    fn combo_pane(&self, ui: &mut Ui, t: &Tokens, p: &mut Picker) -> Option<Action> {
        let lang = self.lang;
        let width = ui.available_width().max(1.0);
        self.combo_preview(ui, t, p, width);
        ui.add_space(12.0);
        let mods = [(MOD_CTRL, S::ModCtrl), (MOD_SHIFT, S::ModShift), (MOD_ALT, S::ModAlt), (MOD_WIN, S::ModWin)];
        let texts: Vec<&str> = mods.iter().map(|&(_, s)| lang.tr(s)).collect();
        let cw = chip_width(ui, &texts);
        let (row, _) = ui.allocate_exact_size(vec2(width, CONTROL_HEIGHT), Sense::hover());
        w::place(ui, row, Layout::left_to_right(Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            for (&(bit, _), text) in mods.iter().zip(&texts) {
                if chip(ui, t, text, p.mods & bit != 0, cw).clicked() {
                    p.mods ^= bit;
                    // A key field the modifier hid stops listening, or it would come
                    // back listening when the modifier goes off.
                    if p.key_target.is_some_and(|i| i >= p.max_keys()) {
                        p.key_target = None;
                    }
                }
            }
        });
        ui.add_space(16.0);
        for i in 0..p.max_keys() {
            if i > 0 {
                ui.add_space(8.0);
            }
            let k = p.keys[i];
            let listening = p.key_target == Some(i);
            let n = (i + 1).to_string();
            let idle = if k == 0 { lang.fill(S::ComboKeyEmpty, &[&n]) } else { lang.fill(S::ComboKey, &[&n, &labels::key_label(lang, k)]) };
            let r = capture_field(ui, t, Id::NULL.with(("picker", "combo-key", i)), width, listening, &idle, lang.tr(S::ListenActive), k != 0);
            if r.clicked() {
                p.key_target = Some(i);
                p.listening = false;
                r.request_focus();
            }
            if listening {
                if let Some(u) = key_pressed(ui) {
                    p.take_key(u);
                }
            }
        }
        ui.add_space(12.0);
        // Both disabled rather than gone with no key, so nothing below them moves.
        let any = p.keys.iter().any(|&k| k != 0);
        let combo = p.combo_action();
        let (row, _) = ui.allocate_exact_size(vec2(width, CONTROL_HEIGHT), Sense::hover());
        let cleared = w::place(ui, row, Layout::left_to_right(Align::Center), |ui| {
            ui.add_space(CHOICE_PAD);
            w::button_flush(ui, t, lang.tr(S::ComboClear), Kind::Plain, any).clicked()
        });
        // The primary on the fields' right edge, made after "Limpar teclas" so Tab
        // meets them as they read.
        let use_w = w::button_width(ui, lang.tr(S::UseCombo), Kind::Primary, None);
        let at = Rect::from_min_max(pos2((row.right() - use_w).max(row.left()), row.top()), row.max);
        let used = w::place(ui, at, Layout::left_to_right(Align::Center), |ui| w::button(ui, t, lang.tr(S::UseCombo), Kind::Primary, combo.is_some()).clicked());
        if cleared {
            p.keys = [0; 3];
            p.key_target = None;
        }
        ui.add_space(12.0);
        if p.mods != 0 && p.keys[2] != 0 {
            pane_footnote(ui, t, lang.tr(S::ComboThirdDropped));
            ui.add_space(6.0);
        }
        pane_footnote(ui, t, lang.tr(S::ComboHelp));
        ui.add_space(8.0);
        combo.filter(|_| used)
    }

    /// The shortcut being built, as key caps joined by "+", or in words.
    fn combo_preview(&self, ui: &mut Ui, t: &Tokens, p: &Picker, width: f32) {
        let lang = self.lang;
        let (rect, _) = ui.allocate_exact_size(vec2(width, PREVIEW_H), Sense::hover());
        // A `fill` well: the caps' own fill over it reads darker than over `window`.
        ui.painter().rect_filled(rect, CornerRadius::same(theme::NOTICE_RADIUS), t.fill);
        let mut caps = labels::modifier_labels(lang, p.mods);
        caps.extend(p.keys.iter().copied().filter(|&k| k != 0).take(p.max_keys()).map(|k| labels::key_label(lang, k)));
        let words = match p.combo_action() {
            Some(a) => self.action_words(p.slot, a),
            None => lang.tr(S::ComboNeedsKey).to_string(),
        };
        // Larger caps than `w::key_cap`: the preview is what the pane is about.
        let plus = w::text_width(ui, "+", theme::body()) + 2.0 * PREVIEW_PLUS_GAP;
        let cap = |s: &str| (w::text_width(ui, s, theme::body_medium()) + 2.0 * PREVIEW_CAP_PAD).max(PREVIEW_CAP_H).ceil();
        let caps_w = caps.iter().map(|s| cap(s)).sum::<f32>() + plus * caps.len().saturating_sub(1) as f32;
        let room = (width - 24.0).max(1.0);
        // The caps alone when they fit: words under them would say the same twice.
        // Without a key, or too wide, the words take their place.
        let show_caps = !caps.is_empty() && caps_w <= room;
        if show_caps {
            let p = ui.painter().clone();
            let top = (rect.center().y - PREVIEW_CAP_H / 2.0).round();
            let mut x = (rect.center().x - caps_w / 2.0).round();
            for (i, s) in caps.iter().enumerate() {
                if i > 0 {
                    let g = w::galley(ui, "+", theme::body(), t.text_secondary, f32::INFINITY);
                    let slot = Rect::from_min_size(pos2(x, top), vec2(plus, PREVIEW_CAP_H));
                    p.galley(pos2((slot.center().x - g.size().x / 2.0).round(), text_top(&g, slot)), g, t.text_secondary);
                    x += plus;
                }
                let r = Rect::from_min_size(pos2(x, top), vec2(cap(s), PREVIEW_CAP_H));
                p.rect_filled(r, CornerRadius::same(PREVIEW_CAP_RADIUS), t.fill_strong);
                // The 1 px lower edge of a physical key, as `w::key_cap` draws it.
                p.hline(r.x_range().shrink(f32::from(PREVIEW_CAP_RADIUS)), r.bottom() - 0.5, t.hairline());
                let g = w::galley(ui, s.as_str(), theme::body_medium(), t.text_primary, f32::INFINITY);
                p.galley(pos2((r.center().x - g.size().x / 2.0).round(), text_top(&g, r)), g, t.text_primary);
                x += r.width();
            }
        } else {
            let gw = w::galley_centred(ui, &words, theme::footnote(), t.text_secondary, room);
            // A centred galley's rows sit around its own x = 0.
            let at = pos2((rect.center().x - gw.rect.center().x).round(), (rect.center().y - gw.size().y / 2.0).round());
            ui.painter().galley(at, gw, t.text_secondary);
        }
        // What it does is always spoken, caps or words.
        let r = ui.interact(rect, Id::NULL.with(("picker", "combo-words")), Sense::hover());
        r.widget_info(|| WidgetInfo::labeled(Role::Label, true, &words));
    }
}

/// The rows of a pane's list. Returns the function clicked; with `reveal`, the current
/// one scrolls into view. The list is one tab stop (`rows`) that Up, Down, Home and End
/// move over the rows that can be chosen, so Tab leaves a list of 112 keys at once.
fn choice_rows(ui: &mut Ui, t: &Tokens, items: &[Item], slot: usize, current: Action, reveal: bool, rows: &mut RowCursor) -> Option<Action> {
    let live: Vec<usize> = items.iter().enumerate().filter(|(_, it)| it.enabled).map(|(i, _)| i).collect();
    let on = live.iter().copied().find(|&i| same_action(slot, items[i].action, current));
    let stop = rows.at.filter(|i| live.contains(i)).or(on).or(live.first().copied());
    let mut chosen = None;
    let mut moved = None;
    for (i, it) in items.iter().enumerate() {
        let is_on = same_action(slot, it.action, current);
        let r = choice(ui, t, it, is_on, i == 0, stop == Some(i));
        if is_on && reveal {
            r.scroll_to_me(Some(Align::Center));
        }
        if stop == Some(i) {
            if rows.focus {
                r.request_focus();
                rows.focus = false;
            }
            if r.has_focus() {
                let at = live.iter().position(|&j| j == i).unwrap_or(0);
                if let Some(k) = list_key(ui, r.id, at, live.len()).filter(|&k| k != at) {
                    moved = Some(live[k]);
                }
            }
        }
        if r.clicked() {
            chosen = Some(it.action);
        }
    }
    if let Some(j) = moved {
        rows.at = Some(j);
        rows.focus = true;
        // The new row may be drawn already: it takes the focus next pass.
        ui.ctx().request_repaint();
    }
    chosen
}

/// Of `keys` (the core's name, the usage), those whose name in either language holds
/// the search, in the core's order.
pub(crate) fn key_items(lang: Lang, search: &str, keys: Vec<(String, u8)>) -> Vec<Item> {
    let q = search.trim().to_lowercase();
    keys.into_iter()
        .filter_map(|(name, u)| {
            let label = labels::key_label(lang, u);
            if !q.is_empty() && !name.contains(&q) && !label.to_lowercase().contains(&q) {
                return None;
            }
            let same = label.to_lowercase() == name;
            let spoken = if same { label.clone() } else { format!("{label}  ·  {name}") };
            Some(Item { action: Action::Key(u), label, trailing: (!same).then_some(name), note: None, spoken, enabled: true })
        })
        .collect()
}

/// The keys of a search as the keyboard pane lists them, or why there are none: the
/// macro key sheet's list. One tab stop (`rows`) the arrows walk; with `reveal`, the
/// current key scrolls into view. Returns the key chosen.
pub(crate) fn key_choices(ui: &mut Ui, t: &Tokens, lang: Lang, items: &[Item], current: Option<u8>, reveal: bool, rows: &mut RowCursor) -> Option<u8> {
    if items.is_empty() {
        pane_note(ui, t, lang.tr(S::KeySearchNone));
    }
    // The left button takes any key, so a row is the current one exactly when its key is.
    let current = current.map_or(Action::Disabled, Action::Key);
    match choice_rows(ui, t, items, 0, current, reveal, rows) {
        Some(Action::Key(u)) => Some(u),
        _ => None,
    }
}

/// A short paragraph in a pane where a list has nothing to show.
fn pane_note(ui: &mut Ui, t: &Tokens, text: &str) {
    ui.add_space(8.0);
    inset(ui, |ui| w::label(ui, text, theme::body(), t.text_secondary));
}

/// A footnote in a pane, on the same text edge as the rows.
pub(crate) fn pane_footnote(ui: &mut Ui, t: &Tokens, text: &str) {
    inset(ui, |ui| w::label(ui, text, theme::footnote(), t.text_secondary));
}

/// `add` with the rows' text edge as its left edge.
fn inset<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    let r = ui.available_rect_before_wrap();
    let r = Rect::from_min_max(pos2((r.left() + CHOICE_PAD).min(r.right()), r.top()), r.max);
    ui.scope_builder(UiBuilder::new().max_rect(r).layout(Layout::top_down(Align::Min)), add).inner
}

/// Whether two functions write the same bytes into `slot`.
pub fn same_action(slot: usize, a: Action, b: Action) -> bool {
    a == b || matches!((a.encode(slot), b.encode(slot)), (Ok(x), Ok(y)) if x == y)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn combinations_follow_the_core_limits() {
        let mut p = Picker::new(0, Action::Default);
        assert_eq!(p.cat, Cat::Default);
        assert_eq!(p.combo_action(), None);
        p.key_target = Some(0);
        p.take_key(0x06); // c
        assert_eq!(p.combo_action(), Some(Action::Keys([0x06, 0, 0])));
        p.mods = MOD_CTRL;
        assert_eq!(p.combo_action(), Some(Action::Combo { mods: 1, k1: 0x06, k2: 0 }));
        assert_eq!(p.combo_action().unwrap().encode(0).unwrap(), [0x02, 0x06, 0x01, 0x00]);
        // a modifier pressed while a key box listens becomes a toggle
        p.key_target = Some(1);
        p.take_key(0xE1);
        assert_eq!(p.mods, MOD_CTRL | MOD_SHIFT);
        p.take_key(0x07);
        p.key_target = Some(2);
        p.take_key(0x08);
        // with a modifier only two keys count
        assert_eq!(p.combo_action(), Some(Action::Combo { mods: 3, k1: 0x06, k2: 0x07 }));
        p.mods = 0;
        assert_eq!(p.combo_action(), Some(Action::Keys([0x06, 0x07, 0x08])));
        // the keyboard category takes the first key and is done
        let mut p = Picker::new(5, Action::Key(4));
        assert_eq!(p.cat, Cat::Keyboard);
        p.listening = true;
        assert_eq!(p.take_key(0x29), Some(Action::Key(0x29)));
        assert!(!p.listening);
    }

    #[test]
    fn wheel_only_on_the_wheel_buttons() {
        assert!(categories(9).contains(&Cat::Wheel));
        assert!(categories(10).contains(&Cat::Wheel));
        assert!(!categories(0).contains(&Cat::Wheel));
        assert!(same_action(9, Action::WheelDir(WheelDir::Up), Action::decode([0x0B, 0xFF, 0, 0xFF])));
        assert!(!same_action(10, Action::WheelDir(WheelDir::Up), Action::decode([0x0B, 0xFF, 0, 0xFF])));
    }

    use crate::i18n::Lang;
    use crate::shot::tests::{A11yNode, Harness, Role};
    use eframe::egui::{Event, Modifiers, PointerButton, accesskit};

    /// The Buttons page with the picker of `slot` open and settled.
    fn picker_of(slot: usize) -> Harness {
        let mut h = Harness::new("buttons", "normal");
        h.app.open_picker(slot);
        for _ in 0..10 {
            h.step(vec![]);
        }
        h
    }

    /// The last node with this role and name: the sheet's, drawn after the window
    /// (the sidebar has a "DPI" tab too).
    fn last(h: &mut Harness, role: Role, name: &str) -> A11yNode {
        h.nodes().into_iter().filter(|n| n.role == role && n.name == name).last().unwrap_or_else(|| panic!("{role:?} {name:?}"))
    }

    /// Click a category in the source list.
    fn category(h: &mut Harness, cat: Cat) {
        let name = Lang::Pt.tr(cat.label());
        let tab = last(h, Role::Tab, name);
        h.click(&tab);
        assert_eq!(h.app.picker.as_ref().map(|p| p.cat), Some(cat));
    }

    /// The choices the pane shows: every radio button (the page has none).
    fn choices(h: &mut Harness) -> Vec<(String, bool)> {
        h.nodes().into_iter().filter(|n| n.role == Role::RadioButton).map(|n| (n.name, n.enabled)).collect()
    }

    /// Where the widget with this role and name is on screen.
    fn bounds(h: &mut Harness, role: Role, name: &str) -> accesskit::Rect {
        h.ctx.enable_accesskit();
        let out = h.step(vec![]);
        let update = out.platform_output.accesskit_update.expect("an accesskit update");
        update.nodes.into_iter().find(|(_, n)| n.role() == role && n.label() == Some(name)).and_then(|(_, n)| n.bounds()).expect("bounds")
    }

    /// A mouse click at `at`.
    fn pointer_click(h: &mut Harness, at: egui::Pos2) {
        h.step(vec![Event::PointerMoved(at)]);
        let press = |pressed| Event::PointerButton { pos: at, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
        h.step(vec![press(true)]);
        h.step(vec![press(false)]);
        h.step(vec![]);
    }

    fn key(h: &mut Harness, key: egui::Key) {
        h.key(key, Modifiers::NONE);
    }

    fn current(h: &Harness, slot: usize) -> Action {
        h.app.draft.as_ref().expect("a draft").buttons[slot]
    }

    /// Every category lists the functions the old picker listed, with the same notes and
    /// limits: the wheel only on the wheel buttons, a macro without events disabled.
    #[test]
    fn every_category_keeps_its_choices() {
        let pt = Lang::Pt;
        let with = |label: &str, note: &str| format!("{label}. {note}");
        for slot in [13, 9] {
            let mut h = picker_of(slot);
            let tabs: Vec<String> = h.nodes().into_iter().filter(|n| n.role == Role::Tab).map(|n| n.name).collect();
            for c in categories(slot) {
                assert!(tabs.iter().any(|t| t == pt.tr(c.label())), "slot {slot}: {c:?}");
            }
            assert_eq!(tabs.iter().any(|t| t == pt.tr(S::CatWheel)), buttons::is_wheel_slot(slot));
            for c in categories(slot) {
                category(&mut h, c);
                let mut got = choices(&mut h);
                let mut want: Vec<(String, bool)> = match c {
                    Cat::Mouse => [S::FnLeft, S::FnRight, S::FnMiddle, S::FnBack, S::FnForward].map(|s| (pt.tr(s).to_string(), true)).to_vec(),
                    Cat::Wheel => [WheelDir::Up, WheelDir::Down, WheelDir::Left, WheelDir::Right]
                        .map(|d| {
                            let l = labels::wheel_label(pt, d);
                            (if d.horizontal() { with(&l, pt.tr(S::WheelSidewaysNote)) } else { l }, true)
                        })
                        .to_vec(),
                    Cat::Media => keys::MEDIA.iter().map(|&(_, u)| (labels::media_label(pt, u), true)).collect(),
                    Cat::Dpi => [S::FnDpiUp, S::FnDpiDown, S::FnDpiCycleUp, S::FnDpiCycleDown].map(|s| (pt.tr(s).to_string(), true)).to_vec(),
                    Cat::Functions => vec![
                        (with(pt.tr(S::FnSniper), pt.tr(S::FnSniperNote)), true),
                        (with(pt.tr(S::FnFire), pt.tr(S::FnFireNote)), true),
                        (pt.tr(S::FnPolling).to_string(), true),
                        (pt.tr(S::FnNextProfile).to_string(), true),
                        (pt.tr(S::FnNextReceiver).to_string(), true),
                    ],
                    Cat::Macro => h
                        .app
                        .macros
                        .clone()
                        .unwrap_or_default()
                        .iter()
                        .enumerate()
                        .filter_map(|(i, e)| match e {
                            MacroEntry::Macro(m) => {
                                let text = pt.fill(S::FnMacroNamed, &[&(i + 1).to_string(), &m.name]);
                                let ok = !m.events.is_empty();
                                Some((if ok { text } else { with(&text, pt.tr(S::MacroNoEventsNote)) }, ok))
                            }
                            _ => None,
                        })
                        .collect(),
                    Cat::Disabled => vec![(with(pt.tr(S::FnDisabled), pt.tr(S::FnDisabledNote)), true)],
                    Cat::Default => vec![(with(&h.app.action_words(slot, Action::Default), pt.tr(S::FnDefaultNote)), true)],
                    Cat::Keyboard => labels::key_list()
                        .into_iter()
                        .map(|(name, u)| {
                            let label = labels::key_label(pt, u);
                            (if label.to_lowercase() == name { label } else { format!("{label}  ·  {name}") }, true)
                        })
                        .collect(),
                    // Built from toggles and capture fields, not chosen from a list.
                    Cat::Combo => Vec::new(),
                };
                // The tree's order is not the screen's.
                got.sort();
                want.sort();
                assert_eq!(got, want, "slot {slot}: {c:?}");
                if c == Cat::Combo {
                    for m in [S::ModCtrl, S::ModShift, S::ModAlt, S::ModWin] {
                        assert!(h.find(Role::CheckBox, pt.tr(m)).is_some(), "{m:?}");
                    }
                }
            }
        }
    }

    /// A choice in a list goes into the draft at once and closes the sheet; the current
    /// function has the checkmark.
    #[test]
    fn a_choice_commits_at_once() {
        let mut h = picker_of(13);
        category(&mut h, Cat::Mouse);
        assert!(choices(&mut h).iter().all(|(_, on)| *on));
        let middle = h.find(Role::RadioButton, Lang::Pt.tr(S::FnMiddle)).expect("middle click");
        assert_eq!(middle.selected, Some(false));
        h.click(&middle);
        assert!(h.app.picker.is_none(), "closed");
        assert_eq!(current(&h, 13), Action::Mouse(buttons::MOUSE_MIDDLE));
        assert!(!h.app.pending().is_empty(), "the bar offers to apply it");
        // Opened again, the new function is the chosen one.
        h.app.open_picker(13);
        let middle = h.find(Role::RadioButton, Lang::Pt.tr(S::FnMiddle)).expect("middle click");
        assert_eq!(middle.selected, Some(true));
    }

    /// A key pressed while the keyboard category listens is the function, at once.
    #[test]
    fn a_key_heard_commits_at_once() {
        let mut h = picker_of(13);
        category(&mut h, Cat::Keyboard);
        let listen = last(&mut h, Role::Button, Lang::Pt.tr(S::ListenIdle));
        h.click(&listen);
        assert!(h.app.picker.as_ref().is_some_and(|p| p.listening));
        assert!(h.find(Role::Button, Lang::Pt.tr(S::ListenActive)).is_some(), "it says it listens");
        key(&mut h, egui::Key::F);
        assert!(h.app.picker.is_none());
        assert_eq!(current(&h, 13), Action::Key(0x09));
    }

    /// The combination waits for its button: toggles and keys change nothing until
    /// "Usar esta combinação", which needs a key.
    #[test]
    fn a_combination_waits_for_its_button() {
        let mut h = picker_of(13);
        let before = current(&h, 13);
        category(&mut h, Cat::Combo);
        let use_it = Lang::Pt.tr(S::UseCombo);
        assert!(!last(&mut h, Role::Button, use_it).enabled, "no key yet");
        let ctrl = last(&mut h, Role::CheckBox, "Ctrl");
        h.click(&ctrl);
        let key1 = last(&mut h, Role::Button, &Lang::Pt.fill(S::ComboKeyEmpty, &["1"]));
        h.click(&key1);
        key(&mut h, egui::Key::S);
        assert!(h.app.picker.is_some(), "still open");
        assert_eq!(current(&h, 13), before, "nothing chosen yet");
        let words = Lang::Pt.fill(S::ComboKey, &["1", &labels::key_label(Lang::Pt, 0x16)]);
        assert!(h.find(Role::Button, &words).is_some(), "the field says its key");
        let clear = last(&mut h, Role::Button, Lang::Pt.tr(S::ComboClear));
        assert!(clear.enabled);
        let use_b = last(&mut h, Role::Button, use_it);
        assert!(use_b.enabled);
        h.click(&use_b);
        assert!(h.app.picker.is_none());
        assert_eq!(current(&h, 13), Action::Combo { mods: MOD_CTRL, k1: 0x16, k2: 0 });
    }

    /// The modifier chips are toggles that say whether they are on.
    #[test]
    fn modifier_chips_toggle_and_say_on_or_off() {
        let mut h = picker_of(13);
        category(&mut h, Cat::Combo);
        for (bit, s) in [(MOD_CTRL, S::ModCtrl), (MOD_SHIFT, S::ModShift), (MOD_ALT, S::ModAlt), (MOD_WIN, S::ModWin)] {
            let name = Lang::Pt.tr(s);
            let chip = last(&mut h, Role::CheckBox, name);
            assert_eq!(chip.selected, Some(false), "{name}");
            h.click(&chip);
            assert_eq!(last(&mut h, Role::CheckBox, name).selected, Some(true), "{name}");
            assert_ne!(h.app.picker.as_ref().unwrap().mods & bit, 0);
            let chip = last(&mut h, Role::CheckBox, name);
            h.click(&chip);
            assert_eq!(last(&mut h, Role::CheckBox, name).selected, Some(false), "{name}");
        }
        // "Limpar teclas" is there but has nothing to clear.
        assert!(!last(&mut h, Role::Button, Lang::Pt.tr(S::ComboClear)).enabled);
    }

    /// The search keeps the keys whose name holds it, and says so when none does.
    #[test]
    fn the_search_filters_the_keys() {
        let mut h = Harness::new("buttons", "picker-search");
        let keys: Vec<String> = choices(&mut h).into_iter().map(|(n, _)| n).collect();
        assert!(!keys.is_empty());
        assert!(keys.iter().all(|k| k.to_lowercase().contains("f1")), "{keys:?}");
        assert!(keys.iter().any(|k| k == "F1"));
        let mut h = Harness::new("buttons", "picker-search-none");
        assert!(choices(&mut h).is_empty());
        assert!(h.find(Role::Label, Lang::Pt.tr(S::KeySearchNone)).is_some());
    }

    /// The keyboard category puts the focus in its search once, so typing searches at
    /// once; it never takes the focus back, and typing there never chooses a key.
    #[test]
    fn the_keyboard_category_focuses_its_search_once() {
        let search = Lang::Pt.tr(S::KeySearch);
        // Opened on a key: the search has the focus.
        let mut h = Harness::new("buttons", "normal");
        h.app.draft.as_mut().unwrap().buttons[5] = Action::Key(0x3E);
        h.app.open_picker(5);
        h.step(vec![]);
        assert_eq!(h.focused_name().as_deref(), Some(search));
        h.step(vec![Event::Text("f1".into())]);
        assert_eq!(h.app.picker.as_ref().unwrap().search, "f1");
        assert!(h.app.picker.is_some(), "typing chose nothing");
        // Tab moves on, and the search does not take the focus back.
        key(&mut h, egui::Key::Tab);
        for _ in 0..5 {
            h.step(vec![]);
        }
        assert_ne!(h.focused_name().as_deref(), Some(search));
        // Chosen with the mouse: the search again; through the list with the arrows,
        // the focus stays on the list.
        let mut h = picker_of(13);
        category(&mut h, Cat::Keyboard);
        assert_eq!(h.focused_name().as_deref(), Some(search));
        category(&mut h, Cat::Media);
        h.tab_to(Lang::Pt.tr(S::CatMedia));
        key(&mut h, egui::Key::ArrowUp);
        key(&mut h, egui::Key::ArrowUp);
        h.step(vec![]);
        assert_eq!(h.app.picker.as_ref().unwrap().cat, Cat::Keyboard);
        assert_eq!(h.focused_name().as_deref(), Some(Lang::Pt.tr(S::CatKeyboard)));
        // While a key is being listened for, the search never takes the focus.
        let mut h = picker_of(13);
        let p = h.app.picker.as_mut().unwrap();
        p.show(Cat::Keyboard, false);
        p.listening = true;
        for _ in 0..3 {
            h.step(vec![]);
        }
        assert_eq!(h.focused_name().as_deref(), Some(Lang::Pt.tr(S::ListenActive)));
        assert!(h.app.picker.as_ref().unwrap().listening);
    }

    /// Clicking or focusing the search stops the listening, so the search and the list
    /// can be used.
    #[test]
    fn the_search_stops_the_listening() {
        let mut h = Harness::new("buttons", "picker-keys");
        assert!(h.app.picker.as_ref().unwrap().listening);
        let r = bounds(&mut h, Role::TextInput, Lang::Pt.tr(S::KeySearch));
        pointer_click(&mut h, egui::pos2(((r.x0 + r.x1) / 2.0) as f32, ((r.y0 + r.y1) / 2.0) as f32));
        assert!(!h.app.picker.as_ref().unwrap().listening, "a click on the search");
        assert_eq!(h.focused_name().as_deref(), Some(Lang::Pt.tr(S::KeySearch)));
        let mut h = Harness::new("buttons", "picker-keys");
        h.ctx.memory_mut(|m| m.request_focus(egui::Id::NULL.with(("picker", "key-search"))));
        h.step(vec![]);
        h.step(vec![]);
        assert!(!h.app.picker.as_ref().unwrap().listening, "the focus in the search");
        h.step(vec![Event::Text("a".into())]);
        assert!(h.app.picker.is_some(), "typing searches, it does not choose");
    }

    /// Listening ends when the window loses the keyboard, and the shell's shortcuts stay
    /// off while the sheet is open.
    #[test]
    fn listening_stops_with_the_window_focus() {
        let mut h = Harness::new("buttons", "picker-keys");
        h.step(vec![Event::WindowFocused(false)]);
        assert!(!h.app.picker.as_ref().unwrap().listening);
        key(&mut h, egui::Key::F);
        assert!(h.app.picker.is_some(), "a key after that chooses nothing");
        let mut h = Harness::new("buttons", "picker-keys");
        h.key(egui::Key::Num1, Modifiers::COMMAND);
        assert_eq!(h.app.page, crate::app::Page::Buttons, "no page change behind the sheet");
    }

    /// Cancel stays where it is in every category, with or without the primary button.
    #[test]
    fn cancel_never_moves() {
        let mut h = picker_of(9);
        let cancel = Lang::Pt.tr(S::Cancel);
        let at = bounds(&mut h, Role::Button, cancel);
        for c in categories(9) {
            category(&mut h, c);
            assert_eq!(bounds(&mut h, Role::Button, cancel), at, "{c:?}");
        }
    }

    /// Enter or Space on the capture field starts the listening and is not itself the
    /// key heard: the next key is.
    #[test]
    fn the_key_that_starts_listening_is_not_taken() {
        for start in [egui::Key::Enter, egui::Key::Space] {
            let mut h = picker_of(13);
            category(&mut h, Cat::Keyboard);
            h.tab_to(Lang::Pt.tr(S::ListenIdle));
            key(&mut h, start);
            assert!(h.app.picker.as_ref().is_some_and(|p| p.listening), "{start:?}: open and listening");
            key(&mut h, egui::Key::F);
            assert!(h.app.picker.is_none(), "{start:?}");
            assert_eq!(current(&h, 13), Action::Key(0x09), "{start:?}");
        }
        // The same in a combination's key field.
        let mut h = picker_of(13);
        category(&mut h, Cat::Combo);
        h.tab_to(&Lang::Pt.fill(S::ComboKeyEmpty, &["1"]));
        key(&mut h, egui::Key::Enter);
        let p = h.app.picker.as_ref().unwrap();
        assert_eq!((p.key_target, p.keys), (Some(0), [0; 3]), "listening, no key yet");
    }

    /// Every capture field is one tab stop with a name, and a choice list is one tab
    /// stop whose rows the arrows walk: Tab leaves the 112 keys at once.
    #[test]
    fn lists_and_fields_are_one_tab_stop_each() {
        let pt = Lang::Pt;
        let mut h = Harness::new("buttons", "normal");
        h.app.draft.as_mut().unwrap().buttons[5] = Action::Key(0x3E);
        h.app.open_picker(5);
        h.step(vec![]);
        assert_eq!(h.focused_name().as_deref(), Some(pt.tr(S::KeySearch)));
        let mut order = Vec::new();
        for _ in 0..4 {
            key(&mut h, egui::Key::Tab);
            order.push(h.focused_name().unwrap_or_default());
        }
        let f5 = labels::key_label(pt, 0x3E);
        assert_eq!(order[0], pt.tr(S::ListenIdle));
        assert!(order[1].starts_with(&f5), "the chosen key is the list's stop: {order:?}");
        assert_eq!(order[2], pt.tr(S::Cancel), "{order:?}");
        // The arrows walk the list; Enter chooses the row with the focus.
        h.tab_to(&order[1]);
        key(&mut h, egui::Key::ArrowDown);
        h.step(vec![]);
        let f6 = labels::key_label(pt, 0x3F);
        assert!(h.focused_name().is_some_and(|n| n.starts_with(&f6)), "{:?}", h.focused_name());
        assert!(h.app.picker.is_some(), "an arrow only moves the focus");
        key(&mut h, egui::Key::Enter);
        assert!(h.app.picker.is_none());
        assert_eq!(current(&h, 5), Action::Key(0x3F));
        // The combination: every key field has its name, no nameless stop between.
        let mut h = picker_of(13);
        category(&mut h, Cat::Combo);
        h.tab_to(pt.tr(S::ModWin));
        for i in 1..=3 {
            key(&mut h, egui::Key::Tab);
            assert_eq!(h.focused_name(), Some(pt.fill(S::ComboKeyEmpty, &[&i.to_string()])));
        }
    }

    /// A modifier that hides the listening key field also ends its listening, so the
    /// field never comes back listening on its own.
    #[test]
    fn a_hidden_key_field_stops_listening() {
        let mut h = picker_of(13);
        category(&mut h, Cat::Combo);
        let key3 = last(&mut h, Role::Button, &Lang::Pt.fill(S::ComboKeyEmpty, &["3"]));
        h.click(&key3);
        assert_eq!(h.app.picker.as_ref().unwrap().key_target, Some(2));
        let ctrl = last(&mut h, Role::CheckBox, "Ctrl");
        h.click(&ctrl);
        assert_eq!(h.app.picker.as_ref().unwrap().key_target, None);
        let ctrl = last(&mut h, Role::CheckBox, "Ctrl");
        h.click(&ctrl);
        assert!(h.find(Role::Button, Lang::Pt.tr(S::ListenActive)).is_none(), "nothing listens");
    }

    /// Under the sheet the page's rows take nothing, from a screen reader either.
    #[test]
    fn the_page_under_the_sheet_takes_no_input() {
        let mut h = Harness::new("buttons", "buttons-changed");
        h.app.open_picker(13);
        h.step(vec![]);
        let left = format!("{}: {}", slot_name(Lang::Pt, 0), h.app.action_words(0, current(&h, 0)));
        let row = h.nodes().into_iter().find(|n| n.role == Role::Button && n.name.starts_with(&left)).expect("the left button's row");
        assert!(!row.enabled);
        h.click(&row);
        assert_eq!(h.app.picker.as_ref().map(|p| p.slot), Some(13), "the open picker stays");
        let restore = h.find(Role::Button, &Lang::Pt.fill(S::RestoreDefaultA11y, &[&slot_name(Lang::Pt, 5)])).expect("restore");
        assert!(!restore.enabled);
        h.click(&restore);
        assert_eq!(current(&h, 5), Action::Key(0x3E), "nothing restored behind the sheet");
    }

    /// The header names the default's own function once, and the sideways caveat of the
    /// wheel is one footnote, still spoken on its rows.
    #[test]
    fn the_wheel_sheet_says_its_default_and_caveat_once() {
        let pt = Lang::Pt;
        let mut h = picker_of(9);
        let factory = buttons::default_bytes(9).map(Action::decode).expect("a factory function");
        let now = pt.fill(S::PickerNowDefault, &[&labels::lower_first(&h.app.action_words(9, factory))]);
        assert!(h.find(Role::Label, &now).is_some(), "{now}");
        category(&mut h, Cat::Wheel);
        let note = pt.tr(S::WheelSidewaysNote);
        assert_eq!(h.nodes().iter().filter(|n| n.role == Role::Label && n.name == note).count(), 1);
    }

    /// Opened from the keyboard, the sheet puts the focus on its chosen category, so it
    /// is announced and Tab starts inside it; opened with the mouse, nothing has a ring.
    #[test]
    fn a_picker_opened_from_the_keyboard_has_the_focus() {
        for start in [egui::Key::Enter, egui::Key::Space] {
            let mut h = Harness::new("buttons", "normal");
            let row = format!("{}: {}", slot_name(Lang::Pt, 1), h.app.action_words(1, current(&h, 1)));
            h.tab_to(&row);
            key(&mut h, start);
            for _ in 0..4 {
                h.step(vec![]);
            }
            assert_eq!(h.app.picker.as_ref().map(|p| p.cat), Some(Cat::Mouse), "{start:?}");
            assert_eq!(h.focused_name().as_deref(), Some(Lang::Pt.tr(S::CatMouse)), "{start:?}");
            key(&mut h, egui::Key::Escape);
            for _ in 0..4 {
                h.step(vec![]);
            }
            assert!(h.app.picker.is_none());
            assert_eq!(h.focused_name(), Some(row.clone()), "{start:?}: back on the row");
        }
        let mut h = Harness::new("buttons", "normal");
        let row = format!("{}: {}", slot_name(Lang::Pt, 1), h.app.action_words(1, current(&h, 1)));
        let at = bounds(&mut h, Role::Button, &row);
        pointer_click(&mut h, egui::pos2(((at.x0 + at.x1) / 2.0) as f32, ((at.y0 + at.y1) / 2.0) as f32));
        for _ in 0..4 {
            h.step(vec![]);
        }
        assert!(h.app.picker.is_some(), "opened by the mouse");
        assert_eq!(h.focused(), None, "no ring after a click");
    }

    /// Esc, Cancel and a click on the dimmed window close the sheet and change nothing,
    /// even while a key is being listened for.
    #[test]
    fn esc_cancel_and_the_backdrop_change_nothing() {
        let mut h = Harness::new("buttons", "picker-keys");
        let before = current(&h, 13);
        key(&mut h, egui::Key::Escape);
        assert!(h.app.picker.is_none(), "Esc");
        assert_eq!(current(&h, 13), before);
        let mut h = picker_of(13);
        let cancel = last(&mut h, Role::Button, Lang::Pt.tr(S::Cancel));
        h.click(&cancel);
        assert!(h.app.picker.is_none(), "Cancel");
        let mut h = picker_of(13);
        pointer_click(&mut h, egui::pos2(100.0, 600.0));
        assert!(h.app.picker.is_none(), "the backdrop");
        assert_eq!(current(&h, 13), before);
    }
}
