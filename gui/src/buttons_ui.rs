//! The Buttons page: debounce and the function of each button. The functions are
//! chosen in the picker (`picker.rs`); a change joins the draft like any other edit.

use crate::app::{App, Page};
use crate::draft;
use crate::i18n::S;
use crate::icons::{self, Icon};
use crate::pages::{rule_text, slot_name};
use crate::picker::{Cat, MOD_CTRL, MOD_SHIFT};
use crate::shot::{PageState, Setup};
use crate::theme::{self, ROW_PAD_X, Tokens};
use crate::widgets::{self as w, Kind, Look, RowOpts, Scale, Tone};
use eframe::egui::{Align, Color32, CornerRadius, Id, Layout, Rect, Role, Sense, Stroke, StrokeKind, Ui, Vec2, WidgetInfo, pos2};
use rvt::buttons::{self, Action, RuleProblem};

/// Screenshot states of this page (`--state`).
pub const SHOT_STATES: &[PageState] = &[
    PageState { name: "picker", idle: true, setup: |s| open_picker(s, false) },
    PageState { name: "picker-keys", idle: true, setup: |s| open_picker(s, true) },
    PageState {
        name: "rule",
        idle: true,
        setup: |s| {
            s.app.page = Page::Buttons;
            if let Some(d) = s.app.draft.as_mut() {
                d.buttons[0] = Action::Key(0x04);
                d.buttons[10] = Action::Mouse(buttons::MOUSE_MIDDLE);
            }
            s.app.recompute_pending();
            // To the end: the broken rows, and the notices clear of the floating bar.
            s.app.shot_scroll = Some(10_000.0);
        },
    },
    PageState {
        name: "buttons-changed",
        idle: true,
        setup: |s| {
            // Two buttons off their default: the pending dots and the restore buttons.
            set_buttons(s, &[(5, Action::Key(0x3E)), (13, Action::Media(0xCD))]);
            s.app.shot_scroll = Some(300.0);
        },
    },
    PageState {
        name: "buttons-long",
        idle: true,
        setup: |s| {
            // Functions too long for the row: cut with an ellipsis.
            set_buttons(s, &[(3, Action::Keys([0x59, 0x5A, 0x5B])), (4, Action::Dpi(3)), (13, Action::Combo { mods: 0x0F, k1: 0x59, k2: 0x5A })]);
            s.app.shot_scroll = Some(300.0);
        },
    },
    PageState { name: "picker-mouse", idle: true, setup: |s| picker_on(s, 0, None) },
    PageState { name: "picker-wheel", idle: true, setup: |s| picker_on(s, 9, Some(Cat::Wheel)) },
    PageState {
        name: "picker-keyboard",
        idle: true,
        setup: |s| {
            set_buttons(s, &[(5, Action::Key(0x3E))]);
            picker_on(s, 5, None);
        },
    },
    PageState {
        name: "picker-search",
        idle: true,
        setup: |s| {
            picker_on(s, 5, Some(Cat::Keyboard));
            if let Some(p) = s.app.picker.as_mut() {
                p.search = "f1".into();
            }
        },
    },
    PageState {
        name: "picker-search-none",
        idle: true,
        setup: |s| {
            picker_on(s, 5, Some(Cat::Keyboard));
            if let Some(p) = s.app.picker.as_mut() {
                p.search = "zzz".into();
            }
        },
    },
    PageState { name: "picker-combo-empty", idle: true, setup: |s| picker_on(s, 5, Some(Cat::Combo)) },
    PageState {
        name: "picker-combo-listen",
        idle: true,
        setup: |s| {
            // Ctrl+Shift with one key, the second field waiting for a press.
            open_picker(s, false);
            if let Some(p) = s.app.picker.as_mut() {
                p.mods = MOD_CTRL | MOD_SHIFT;
                p.key_target = Some(1);
            }
        },
    },
    PageState { name: "picker-functions", idle: true, setup: |s| picker_on(s, 13, Some(Cat::Functions)) },
    PageState { name: "picker-macro", idle: true, setup: |s| picker_on(s, 13, Some(Cat::Macro)) },
];

/// The picker of the bottom button: a combination (Ctrl+V), or the keyboard
/// category listening for a key.
fn open_picker(s: &mut Setup, listening: bool) {
    s.app.page = Page::Buttons;
    s.app.open_picker(13);
    if let Some(p) = s.app.picker.as_mut() {
        if listening {
            p.cat = Cat::Keyboard;
            p.listening = true;
        } else {
            p.cat = Cat::Combo;
            p.mods = MOD_CTRL;
            p.keys = [0x16, 0, 0];
        }
    }
}

/// The Buttons page with these functions in the draft.
fn set_buttons(s: &mut Setup, set: &[(usize, Action)]) {
    s.app.page = Page::Buttons;
    if let Some(d) = s.app.draft.as_mut() {
        for &(slot, a) in set {
            d.buttons[slot] = a;
        }
    }
    s.app.recompute_pending();
}

/// The picker of `slot`, on its own category or on `cat`.
fn picker_on(s: &mut Setup, slot: usize, cat: Option<Cat>) {
    s.app.page = Page::Buttons;
    s.app.open_picker(slot);
    if let (Some(p), Some(c)) = (s.app.picker.as_mut(), cat) {
        p.cat = c;
    }
}

/// One row of "Funções dos botões", as the page computed it.
struct FunctionRow {
    slot: usize,
    name: String,
    func: String,
    changed: bool,
    errors: Vec<String>,
    at_default: bool,
    /// Some row shows a restore button, so every row keeps its room.
    restore_room: bool,
    first: bool,
    last: bool,
}

/// What a click in a function row asked for.
#[derive(Clone, Copy, PartialEq, Eq)]
enum RowClick {
    /// With the keyboard (the row had the focus) or not.
    Open(bool),
    Restore,
}

/// The chevron's size, and the gap before it.
const CHEVRON: f32 = 14.0;
const CHEVRON_GAP: f32 = 6.0;
/// From the value to the restore button's room.
const VALUE_GAP: f32 = 6.0;

impl App {
    pub fn page_buttons(&mut self, ui: &mut Ui, t: &Tokens) {
        let (Some(d), Some(p)) = (self.draft.clone(), self.profile.clone()) else { return };
        let enabled = self.editable();
        let b = self.base().unwrap_or_else(|| d.clone());
        let mut new = d.clone();
        let note = self.tr(S::PendingNote);

        let scale = Scale::List(draft::debounce_values());
        w::group(ui, t, Some(self.tr(S::DebounceCard)), Some(self.tr(S::DebounceHelp)), |ui, g| {
            let rows = [
                (S::DebouncePress, d.debounce_press, b.debounce_press, &mut new.debounce_press),
                (S::DebounceRelease, d.debounce_release, b.debounce_release, &mut new.debounce_release),
            ];
            for (label, now, mouse, out) in rows {
                let mut v = now as i32;
                let shown = self.fill(S::MsValue, &[&v.to_string()]);
                let opts = RowOpts { pending: (now != mouse).then_some(note), ..Default::default() };
                g.slider(ui, self.tr(label), &mut v, &scale, &shown, opts, enabled);
                if v != now as i32 {
                    *out = v as u32;
                }
            }
        });
        self.commit_draft(d, new);
        ui.add_space(theme::GROUP_GAP);

        let Some(d) = self.draft.clone() else { return };
        let problems = self.button_problems();
        // Where each broken rule shows: on its own row, and "no left click" on the
        // rows that gave the left click up.
        let lost_left: Vec<usize> = buttons::WRITABLE_SLOTS
            .iter()
            .copied()
            .filter(|&s| buttons::is_left_click(p.buttons[s]) && draft::button_change(&p, &d, s).is_some())
            .collect();
        let row_problems = |slot: usize| -> Vec<String> {
            problems
                .iter()
                .filter(|pr| match pr.slot() {
                    Some(s) => s == slot,
                    None => lost_left.contains(&slot) || (lost_left.is_empty() && slot == 0),
                })
                .map(|pr| rule_text(self.lang, pr))
                .collect()
        };
        // One label column for every row: the longest button name and its dot.
        let label_w = buttons::WRITABLE_SLOTS
            .iter()
            .map(|&s| w::text_width(ui, &slot_name(self.lang, s), theme::body()))
            .fold(0.0, f32::max)
            .ceil()
            + 6.0
            + theme::PENDING_DOT;
        let last = buttons::WRITABLE_SLOTS.len() - 1;
        let restore_room = buttons::WRITABLE_SLOTS.iter().any(|&s| !d.button_is_default(s));
        let mut open = None;
        let mut restore = Vec::new();
        w::section_header(ui, t, self.tr(S::SlotsCard));
        w::card_group(ui, t, |ui, g| {
            for (k, &slot) in buttons::WRITABLE_SLOTS.iter().enumerate() {
                let row = FunctionRow {
                    slot,
                    name: slot_name(self.lang, slot),
                    func: self.action_words(slot, d.buttons[slot]),
                    changed: draft::button_change(&p, &d, slot).is_some(),
                    errors: row_problems(slot),
                    at_default: d.button_is_default(slot),
                    restore_room,
                    first: k == 0,
                    last: k == last,
                };
                match g.custom(ui, theme::ROW_MIN_HEIGHT, ROW_PAD_X, |ui, r| self.function_row(ui, t, r, &row, label_w, enabled)) {
                    Some(RowClick::Open(by_key)) => open = Some((slot, by_key)),
                    Some(RowClick::Restore) => restore.push(slot),
                    None => {}
                }
            }
        });
        w::section_footer(ui, t, self.tr(S::SlotsHelp));

        // The broken rules in words, under the group; the floating bar already says
        // that they block "Aplicar". The same rule broken on two buttons is said once.
        let mut notices: Vec<(String, Vec<usize>)> = Vec::new();
        for pr in &problems {
            let text = rule_text(self.lang, pr);
            let slots = repair_slots(pr);
            match notices.iter_mut().find(|(t, _)| *t == text) {
                Some((_, s)) => s.extend(slots),
                None => notices.push((text, slots)),
            }
        }
        for (i, (text, slots)) in notices.iter().enumerate() {
            ui.add_space(if i == 0 { 12.0 } else { 8.0 });
            // Nothing can be repaired while the mouse cannot take edits. Under a sheet the
            // shell builds the page disabled: the action stays, and takes no input.
            let action = enabled.then(|| (self.tr(S::RestoreDefault), Kind::Plain));
            // Spoken with the buttons it restores: two notices never offer two
            // same-named actions.
            let names: Vec<String> = slots.iter().map(|&s| slot_name(self.lang, s)).collect();
            let spoken = match names.as_slice() {
                [one] => self.fill(S::RestoreDefaultA11y, &[one]),
                _ => {
                    let quoted: Vec<String> = names.iter().map(|n| format!("“{n}”")).collect();
                    self.fill(S::RestoreDefaultManyA11y, &[&quoted.join(", ")])
                }
            };
            if w::notice_named(ui, t, Tone::Danger, Icon::Error, text, action, Some(&spoken)) {
                restore.extend(slots);
            }
        }

        if let Some((slot, by_key)) = open {
            self.open_picker(slot);
            if by_key {
                self.picker_focus_list();
            }
        }
        if !restore.is_empty() {
            let mut nd = d.clone();
            for slot in restore {
                nd.buttons[slot] = Action::Default;
            }
            self.commit_draft(d, nd);
            self.recompute_pending();
        }
    }

    /// One button: its name (with the pending dot), what it does now (in `danger` with
    /// the error glyph when it breaks a rule, cut with an ellipsis when long), the
    /// restore button when it is not at its default, and the chevron. The whole row
    /// opens the picker. While the mouse cannot take edits it is drawn dimmed, as the
    /// sliders above it; under a sheet the shell's disabled page makes it inert without
    /// changing its look.
    fn function_row(&self, ui: &mut Ui, t: &Tokens, r: Rect, row: &FunctionRow, label_w: f32, enabled: bool) -> Option<RowClick> {
        let sense = if enabled { Sense::click() } else { Sense::hover() };
        let resp = ui.interact(r, Id::NULL.with(("button-function", row.slot)), sense);
        let mut spoken = format!("{}: {}", row.name, row.func);
        if row.changed {
            spoken.push_str(&format!(" ({})", self.tr(S::PendingNote)));
        }
        for e in &row.errors {
            spoken.push_str(&format!(". {e}"));
        }
        resp.widget_info(|| WidgetInfo::labeled(Role::Button, enabled, &spoken));
        let look = Look::of(ui, &resp, enabled);

        // The hover fill and the focus ring follow the card's corners on the first and
        // last row.
        let top = if row.first { theme::CARD_RADIUS } else { 0 };
        let bottom = if row.last { theme::CARD_RADIUS } else { 0 };
        let corners = CornerRadius { nw: top, ne: top, sw: bottom, se: bottom };
        let p = ui.painter().clone();
        p.rect_filled(r, corners, look.fill(Color32::TRANSPARENT, t.row_hover, t.row_pressed));
        if look.focus {
            p.rect_stroke(r, corners, Stroke::new(theme::FOCUS_WIDTH, t.accent_text), StrokeKind::Inside);
        }

        // Dimmed as `disclosure` and the sliders are while the mouse cannot take edits.
        let broken = !row.errors.is_empty();
        let (name_color, color, chevron) = match (enabled, broken) {
            (true, false) => (t.text_primary, t.text_secondary, t.text_tertiary),
            (true, true) => (t.text_primary, t.danger, t.text_tertiary),
            (false, false) => (t.text_tertiary, t.text_tertiary, t.text_tertiary.gamma_multiply(w::DISABLED_OPACITY)),
            (false, true) => (t.text_tertiary, t.danger.gamma_multiply(w::DISABLED_OPACITY), t.text_tertiary.gamma_multiply(w::DISABLED_OPACITY)),
        };
        let cy = r.center().y;
        let x = r.left() + ROW_PAD_X;
        let g = w::galley_clamped(ui, &row.name, theme::body(), name_color, label_w, 1);
        let name_w = g.size().x;
        p.galley(pos2(x, (cy - g.size().y / 2.0 - 0.5).round()), g, name_color);
        if row.changed {
            w::pending_dot(ui, t, pos2(x + name_w + 6.0 + theme::PENDING_DOT / 2.0, cy));
        }

        let right = r.right() - ROW_PAD_X;
        icons::paint(&p, pos2(right - CHEVRON / 2.0, cy), CHEVRON, Icon::ChevronRight, chevron);
        let button = Rect::from_center_size(pos2(right - CHEVRON - CHEVRON_GAP - theme::ICON_BUTTON / 2.0, cy), Vec2::splat(theme::ICON_BUTTON));
        // While any row shows a restore button its room is kept on every row, so the
        // values form one column; with every button at its default the values sit next
        // to the chevron, as a disclosure row's do.
        let value_right = if row.restore_room { button.left() - VALUE_GAP } else { right - CHEVRON - 8.0 };
        let value_left = x + label_w + theme::ROW_GAP;
        let glyph = if broken { theme::GLYPH + 6.0 } else { 0.0 };
        let gv = w::galley_clamped(ui, &row.func, theme::body(), color, (value_right - value_left - glyph).max(1.0), 1);
        let elided = gv.elided;
        let vx = value_right - gv.size().x;
        if broken {
            icons::paint(&p, pos2(vx - glyph + theme::GLYPH / 2.0, cy), theme::GLYPH, Icon::Error, color);
        }
        p.galley(pos2(vx, (cy - gv.size().y / 2.0 - 0.5).round()), gv, color);
        // A function cut short is there in full in the tooltip (and in the spoken name).
        let resp = if elided { w::tooltip(resp, t, &row.func) } else { resp };

        let mut click = resp.clicked().then(|| RowClick::Open(resp.has_focus()));
        if !row.at_default {
            let a11y = self.fill(S::RestoreDefaultA11y, &[&row.name]);
            if w::place(ui, button, Layout::left_to_right(Align::Center), |ui| w::icon_button(ui, t, Icon::Restore, &a11y, enabled)).clicked() {
                click = Some(RowClick::Restore);
            }
        }
        click
    }
}

/// The buttons whose default function repairs a broken rule: the button itself, or for
/// "no left click" the left button, whose default is the left click.
fn repair_slots(p: &RuleProblem) -> Vec<usize> {
    match p.slot() {
        Some(s) => vec![s],
        None => vec![0],
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::i18n::Lang;
    use crate::shot::tests::{Harness, Role};

    fn row_name(h: &Harness, slot: usize) -> String {
        let d = h.app.draft.as_ref().expect("a draft");
        format!("{}: {}", slot_name(Lang::Pt, slot), h.app.action_words(slot, d.buttons[slot]))
    }

    fn restore_name(slot: usize) -> String {
        Lang::Pt.fill(S::RestoreDefaultA11y, &[&slot_name(Lang::Pt, slot)])
    }

    /// The two debounce sliders keep their names, and every button has one row named
    /// "button: function" that opens the picker of that button.
    #[test]
    fn every_button_row_opens_its_picker() {
        let mut h = Harness::new("buttons", "normal");
        for s in [S::DebouncePress, S::DebounceRelease] {
            assert!(h.find(Role::Slider, Lang::Pt.tr(s)).is_some_and(|n| n.enabled), "{s:?}");
        }
        for slot in buttons::WRITABLE_SLOTS {
            let name = row_name(&h, slot);
            let row = h.find(Role::Button, &name).unwrap_or_else(|| panic!("{name}"));
            assert!(row.enabled, "{name}");
            h.click(&row);
            assert_eq!(h.app.picker.as_ref().map(|p| p.slot), Some(slot), "{name}");
            h.app.picker = None;
            h.step(vec![]);
        }
        // Everything at its default: no restore button anywhere.
        let prefix = Lang::Pt.tr(S::RestoreDefaultA11y).split("{}").next().unwrap_or_default();
        assert!(!prefix.is_empty());
        assert!(!h.nodes().iter().any(|n| n.name.starts_with(prefix)));
    }

    /// A button off its default has a restore button that puts the default back in
    /// the draft (and opens nothing); the row says it is pending.
    #[test]
    fn restore_puts_the_default_back() {
        let mut h = Harness::new("buttons", "buttons-changed");
        let note = Lang::Pt.tr(S::PendingNote);
        for slot in [5, 13] {
            assert!(!h.app.draft.as_ref().unwrap().button_is_default(slot));
            let row = format!("{} ({note})", row_name(&h, slot));
            assert!(h.find(Role::Button, &row).is_some(), "{row}");
        }
        let restore = h.find(Role::Button, &restore_name(5)).expect("restore");
        assert!(restore.enabled);
        h.click(&restore);
        assert!(h.app.picker.is_none(), "restoring opens nothing");
        assert_eq!(h.app.draft.as_ref().unwrap().buttons[5], Action::Default);
        assert!(h.find(Role::Button, &restore_name(5)).is_none(), "at its default: no restore button");
        assert!(h.find(Role::Button, &restore_name(13)).is_some(), "the other one keeps its own");
    }

    /// A broken rule: the row says it (value and spoken text), the rule in words sits
    /// under the card, and its "Restaurar padrão" repairs it. The bar blocks Aplicar.
    #[test]
    fn a_broken_rule_is_said_and_repaired() {
        let mut h = Harness::new("buttons", "rule");
        let problems = h.app.button_problems();
        assert_eq!(problems.len(), 2);
        let nodes = h.nodes();
        for p in &problems {
            let text = rule_text(Lang::Pt, p);
            assert!(nodes.iter().any(|n| n.role == Role::Label && n.name == text), "{text}");
            assert!(nodes.iter().any(|n| n.role == Role::Button && n.name.contains(&text) && n.name.contains(':')), "a row says {text}");
        }
        assert!(nodes.iter().any(|n| n.role == Role::Button && n.name.starts_with(Lang::Pt.tr(S::Apply)) && !n.enabled), "Aplicar is blocked");
        // Each notice's action names the button it restores ("no left click": the left
        // button), never just "Restaurar padrão"; the row's own restore button says the
        // same and does the same.
        assert!(!nodes.iter().any(|n| n.name == Lang::Pt.tr(S::RestoreDefault)));
        for slot in [0, 10] {
            let same: Vec<_> = nodes.iter().filter(|n| n.role == Role::Button && n.name == restore_name(slot)).collect();
            assert_eq!(same.len(), 2, "slot {slot}: the row's and the notice's");
        }
        for slot in [0, 10] {
            let fix = h.find(Role::Button, &restore_name(slot)).expect("a restore action");
            h.click(&fix);
        }
        assert!(h.app.button_problems().is_empty());
        assert!(h.find(Role::Button, &restore_name(0)).is_none(), "the notices went with the problems");
        assert_eq!(h.app.draft.as_ref().unwrap().buttons[0], Action::Default);
        assert_eq!(h.app.draft.as_ref().unwrap().buttons[10], Action::Default);
    }

    /// A sheet changes nothing on the page behind it: each broken rule keeps its
    /// "Restaurar padrão" and each row its restore button, all inert until it closes.
    #[test]
    fn the_page_behind_a_sheet_keeps_its_actions() {
        let mut h = Harness::new("buttons", "rule");
        h.app.open_picker(13);
        h.step(vec![]);
        for slot in [0, 10] {
            let same: Vec<_> = h.nodes().into_iter().filter(|n| n.role == Role::Button && n.name == restore_name(slot)).collect();
            assert_eq!(same.len(), 2, "slot {slot}: the row's and the notice's, still there");
            assert!(same.iter().all(|n| !n.enabled), "slot {slot}: inert under the sheet");
            h.click(&same[1]);
        }
        assert_eq!(h.app.button_problems().len(), 2, "nothing restored behind the sheet");
        assert_eq!(h.app.picker.as_ref().map(|p| p.slot), Some(13));
    }

    /// While the mouse is being written nothing on the page takes input, and a broken
    /// rule's notice offers no action.
    #[test]
    fn nothing_changes_while_saving() {
        let mut h = Harness::new("buttons", "applying");
        let nodes = h.nodes();
        for slot in buttons::WRITABLE_SLOTS {
            let name = row_name(&h, slot);
            let row = nodes.iter().find(|n| n.role == Role::Button && n.name.starts_with(&name)).unwrap_or_else(|| panic!("{name}"));
            assert!(!row.enabled, "{name}");
        }
        assert!(nodes.iter().filter(|n| n.role == Role::Slider).all(|n| !n.enabled));
    }
}
