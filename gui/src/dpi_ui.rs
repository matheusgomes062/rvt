//! The DPI page: the active stage's DPI at a glance, the stages, and the X/Y switch.
//! It is the model for every redesigned page: groups of rows
//! from `widgets`, a pending dot with its spoken note on each row that differs from the
//! mouse, every control disabled while the mouse cannot take edits. It edits the draft
//! only; nothing is sent until "Aplicar".

use crate::app::{App, Page};
use crate::draft::{self, DPI_MAX, DPI_MIN, DPI_STEP, MAX_STAGES};
use crate::i18n::S;
use crate::icons::Icon;
use crate::shot::PageState;
use crate::theme::{self, CONTROL_HEIGHT, ROW_PAD_X, Tokens};
use crate::widgets::{self as w, RowOpts, Scale};
use eframe::egui::{Align, Id, Layout, Rect, Stroke, Ui, Vec2, pos2, vec2};

/// Screenshot states of this page (`--state`).
pub const SHOT_STATES: &[PageState] = &[PageState {
    name: "dpi-xy",
    idle: true,
    setup: |s| {
        // Separate axes, with one stage that differs on Y.
        s.app.page = Page::Dpi;
        if let Some(d) = s.app.draft.as_mut() {
            d.set_separate_xy(true);
            d.set_dpi_y(1, 1600);
        }
        s.app.recompute_pending();
    },
}];

/// The summary card's height.
const SUMMARY_HEIGHT: f32 = 64.0;
/// One line of a stage row: a slider and its field (two of them with separate axes).
const STAGE_LINE: f32 = theme::ROW_MIN_HEIGHT;
/// The field to the remove button. The slider keeps the usual row gap before the
/// field, so a knob at the end of its track has room.
const FIELD_GAP: f32 = 6.0;
/// The "X" and "Y" before each slider with separate axes, and the gap after them.
const AXIS_W: f32 = 12.0;
const AXIS_GAP: f32 = 6.0;
/// The stage dots of the summary card.
const DOT: f32 = 8.0;
const DOT_GAP: f32 = 6.0;
/// The stroke of a stage dot that is not the active one.
const DOT_RING: f32 = 1.5;

/// Where the keyboard focus goes on the next pass, when adding or removing a stage
/// with the keyboard took away the control that had it.
#[derive(Clone, Copy, PartialEq)]
enum StageFocus {
    /// The stage's slider (the X one with separate axes).
    Slider(usize),
    /// The stage's remove button.
    Remove(usize),
}

fn stage_focus_id() -> Id {
    Id::NULL.with("dpi-stage-focus")
}

/// What one stage row is told and reports back.
struct StageRow<'a> {
    i: usize,
    /// The focus asked for on this pass, for whichever row it names.
    focus: Option<StageFocus>,
    remove: &'a mut Option<usize>,
    /// The remove button was pressed from the keyboard.
    remove_by_key: &'a mut bool,
    enabled: bool,
}

/// Where a stage row puts things, measured once per frame so every row lines up.
struct StageColumns {
    /// The label column (wide enough for "Estágio 7" and its pending dot).
    label_w: f32,
    /// The number field, wide enough for "30000" and the unit.
    field_w: f32,
}

impl StageColumns {
    fn measure(ui: &Ui, app: &App) -> StageColumns {
        let dot = 6.0 + theme::PENDING_DOT;
        let widest = (1..=MAX_STAGES).map(|n| w::text_width(ui, &app.fill(S::Stage, &[&n.to_string()]), theme::body())).fold(0.0, f32::max);
        let digits = w::text_width(ui, &DPI_MAX.to_string(), theme::body());
        let unit = w::text_width(ui, app.tr(S::DpiUnit), theme::body());
        StageColumns {
            label_w: (widest + dot).ceil().max(theme::STAGE_LABEL_W),
            // The field's own padding (10 each side) and the gap before the unit (4).
            field_w: (digits + unit + 24.0 + 4.0).ceil(),
        }
    }
}

impl App {
    pub fn page_dpi(&mut self, ui: &mut Ui, t: &Tokens) {
        let (Some(d), Some(_)) = (self.draft.clone(), self.profile.as_ref()) else { return };
        let enabled = self.editable();
        let mut new = d.clone();

        self.dpi_summary(ui, t, &d);
        ui.add_space(theme::GROUP_GAP);

        let n = d.stages.len();
        let cols = StageColumns::measure(ui, self);
        let focus = ui.data_mut(|m| m.remove_temp::<Option<StageFocus>>(stage_focus_id())).flatten();
        let mut add = false;
        let mut add_by_key = false;
        let mut remove = None;
        let mut remove_by_key = false;
        w::group(ui, t, Some(self.tr(S::StagesCard)), Some(self.tr(S::StagesHelp)), |ui, g| {
            let height = if d.separate_xy { 2.0 * STAGE_LINE - 4.0 } else { STAGE_LINE };
            // The separator under a stage starts at its label, after the circle.
            let label_x = ROW_PAD_X + theme::SELECTION_CIRCLE + theme::ROW_LEAD_GAP;
            for i in 0..n {
                let row = StageRow { i, focus, remove: &mut remove, remove_by_key: &mut remove_by_key, enabled };
                g.custom(ui, height, label_x, |ui, r| self.stage_row(ui, t, r, &cols, &d, &mut new, row));
            }
            // Disabled, not hidden, at the maximum: the footer says why. The plus sits
            // in the circles' column and the label on the stages' text edge.
            let resp = g.action_in_column(ui, self.tr(S::AddStage), Icon::Plus, theme::SELECTION_CIRCLE, enabled && n < MAX_STAGES);
            add = resp.clicked();
            // egui gives a button the focus only from the keyboard.
            add_by_key = add && resp.has_focus();
        });
        ui.add_space(theme::GROUP_GAP);

        // A view option, not a mouse setting: never marked as pending by itself.
        w::group(ui, t, Some(self.tr(S::AxesCard)), Some(self.tr(S::SeparateXYHelp)), |ui, g| {
            let mut on = new.separate_xy;
            g.switch(ui, self.tr(S::SeparateXY), &mut on, RowOpts::default(), enabled);
            if on != new.separate_xy {
                new.set_separate_xy(on);
            }
        });

        let mut focus_next = None;
        if let Some(i) = remove {
            new.remove_stage(i);
            // A middle stage's button stays (the next stage moves up under it); the last
            // stage's goes, and the focus goes up a row, not to the sidebar. With two
            // stages every button goes (one stage has none): the focus takes its slider.
            if remove_by_key && (i + 1 == n || n == 2) {
                focus_next = Some(if n > 2 { StageFocus::Remove(i - 1) } else { StageFocus::Slider(0) });
            }
        }
        if add {
            if let Some(p) = &self.profile {
                new.add_stage(p);
            }
            // At the maximum the button disables itself: the new stage takes the focus.
            if add_by_key && n + 1 >= MAX_STAGES {
                focus_next = Some(StageFocus::Slider(n));
            }
        }
        if focus_next.is_some() {
            ui.data_mut(|m| m.insert_temp(stage_focus_id(), focus_next));
        }
        self.commit_draft(d, new);
    }

    /// The card at the top: the active stage's DPI large with its unit, "Estágio 5 de
    /// 7", and a dot per stage with the active one filled.
    fn dpi_summary(&self, ui: &mut Ui, t: &Tokens, d: &draft::Draft) {
        let n = d.stages.len();
        let active = d.active.min(n.saturating_sub(1));
        let (x, y) = d.stages.get(active).copied().unwrap_or((0, 0));
        let figure = if d.separate_xy && x != y { format!("{x} × {y}") } else { x.to_string() };
        let stage = self.fill(S::StageOf, &[&(active + 1).to_string(), &n.to_string()]);
        w::card_group(ui, t, |ui, g| {
            g.custom(ui, SUMMARY_HEIGHT, ROW_PAD_X, |ui, r| {
                let inner = r.shrink2(vec2(ROW_PAD_X, 0.0));
                // The right column first: the figure gets what is left of the width.
                let gs = w::galley(ui, stage.as_str(), theme::footnote(), t.text_secondary, f32::INFINITY);
                let dots_w = n as f32 * DOT + n.saturating_sub(1) as f32 * DOT_GAP;
                let right_w = gs.size().x.max(dots_w);
                let col_h = gs.size().y + 8.0 + DOT;
                let top = (r.center().y - col_h / 2.0).round();
                let at = pos2(inner.right() - gs.size().x, top);
                let gs_size = gs.size();
                w::paint_label(ui, Rect::from_min_size(at, gs_size), gs, t.text_secondary, "dpi-stage-of");
                let cy = top + gs_size.y + 8.0 + DOT / 2.0;
                let mut cx = inner.right() - dots_w + DOT / 2.0;
                for i in 0..n {
                    let c = pos2(cx, cy);
                    // The active stage filled, the others rings: not by colour alone.
                    if i == active {
                        ui.painter().circle_filled(c, DOT / 2.0, t.accent_text);
                    } else {
                        ui.painter().circle_stroke(c, DOT / 2.0 - DOT_RING / 2.0, Stroke::new(DOT_RING, t.text_tertiary));
                    }
                    cx += DOT + DOT_GAP;
                }

                let room = (inner.width() - right_w - theme::ROW_GAP).max(1.0);
                let gf = w::galley_clamped(ui, &figure, theme::figure(), t.text_primary, room, 1);
                let gu = w::galley(ui, self.tr(S::DpiUnit), theme::headline(), t.text_secondary, f32::INFINITY);
                // The digits are cap height: centring the line box leaves them high.
                let fig_top = (r.center().y - gf.size().y / 2.0 + 2.0).round();
                let fig_at = pos2(inner.left(), fig_top);
                let base = fig_top + w::baseline(&gf);
                let unit_at = pos2(inner.left() + gf.size().x + 5.0, (base - w::baseline(&gu)).round());
                let spoken = self.fill(S::ActiveDpiA11y, &[&figure]);
                let fig_size = gf.size();
                w::paint_label_spoken(ui, Rect::from_min_size(fig_at, fig_size), gf, t.text_primary, "dpi-figure", &spoken);
                if unit_at.x + gu.size().x <= inner.right() - right_w {
                    ui.painter().galley(unit_at, gu, t.text_secondary);
                }
            });
        });
    }

    /// One stage: selection circle, "Estágio N" (with the pending dot), then a slider
    /// and a number field per axis, and the remove button when more than one is left.
    #[allow(clippy::too_many_arguments)]
    fn stage_row(&mut self, ui: &mut Ui, t: &Tokens, r: Rect, cols: &StageColumns, d: &draft::Draft, new: &mut draft::Draft, row: StageRow) {
        let StageRow { i, focus, remove, remove_by_key, enabled } = row;
        let n = d.stages.len();
        let no = (i + 1).to_string();
        let (x, y) = d.stages[i];
        let active = d.active == i;
        let inner = r.shrink2(vec2(ROW_PAD_X, 0.0));
        let cy = r.center().y;

        let circle = Rect::from_center_size(pos2(inner.left() + theme::SELECTION_CIRCLE / 2.0, cy), Vec2::splat(theme::SELECTION_CIRCLE));
        let make_active = self.fill(S::MakeActiveA11y, &[&no]);
        if w::place(ui, circle, Layout::left_to_right(Align::Center), |ui| w::selection_circle(ui, t, active, &make_active, enabled)).clicked() {
            new.active = i;
        }

        // Changed from what the mouse holds (value, or a stage the mouse does not have yet).
        let changed = self.profile.as_ref().is_some_and(|p| {
            i >= usize::from(p.stages_enabled)
                || (u32::from(p.dpi_x[i]), u32::from(p.dpi_y[i])) != if d.separate_xy { (x, y) } else { (x, x) }
                || (active != (usize::from(p.active_stage) == i))
        });
        let name = self.fill(S::Stage, &[&no]);
        let color = if enabled { t.text_primary } else { t.text_secondary };
        let label_x = circle.right() + theme::ROW_LEAD_GAP;
        let g = w::galley(ui, name.as_str(), theme::body(), color, cols.label_w);
        let at = Rect::from_min_size(pos2(label_x, (cy - g.size().y / 2.0).round()), g.size());
        let text_w = g.size().x;
        if changed {
            let spoken = format!("{name} ({})", self.tr(S::PendingNote));
            w::paint_label_spoken(ui, at, g, color, &format!("stage-{i}"), &spoken);
            w::pending_dot(ui, t, pos2(label_x + text_w + 6.0 + theme::PENDING_DOT / 2.0, at.center().y));
        } else {
            w::paint_label(ui, at, g, color, &format!("stage-{i}"));
        }

        // Measured from the right: the remove button (its room is kept when it is
        // absent, so the fields never move), the field, then the slider takes the rest.
        // Created left to right, so Tab meets them in that order.
        let button = Rect::from_min_size(pos2(inner.right() - theme::ICON_BUTTON, cy - theme::ICON_BUTTON / 2.0), Vec2::splat(theme::ICON_BUTTON));
        let field_right = button.left() - FIELD_GAP;
        let controls_left = label_x + cols.label_w + theme::ROW_GAP;

        let axes: Vec<(Option<&str>, u32, S)> = if d.separate_xy {
            vec![(Some("X"), x, S::DpiXA11y), (Some("Y"), y, S::DpiYA11y)]
        } else {
            vec![(None, x, S::DpiA11yStage)]
        };
        // One line in the middle of the row, or two that share it evenly.
        let lines = axes.len() as f32;
        for (k, (axis, value, a11y)) in axes.into_iter().enumerate() {
            let line_cy = cy + (k as f32 - (lines - 1.0) / 2.0) * (STAGE_LINE - 4.0);
            let mut left = controls_left;
            if let Some(a) = axis {
                let ga = w::galley(ui, a, theme::footnote_medium(), t.text_secondary, f32::INFINITY);
                let at = pos2(left, (line_cy - ga.size().y / 2.0).round());
                ui.painter().galley(at, ga, t.text_secondary);
                left += AXIS_W + AXIS_GAP;
            }
            let name = self.fill(a11y, &[&no]);
            let field = Rect::from_min_max(pos2(field_right - cols.field_w, line_cy - CONTROL_HEIGHT / 2.0), pos2(field_right, line_cy + CONTROL_HEIGHT / 2.0));
            let slider = Rect::from_min_max(pos2(left, field.top()), pos2((field.left() - theme::ROW_GAP).max(left + 1.0), field.bottom()));
            let mut changed_to = None;
            let mut v = value as i32;
            let scale = Scale::Log { min: DPI_MIN as i32, max: DPI_MAX as i32, step: DPI_STEP as i32 };
            let slid = w::place(ui, slider, Layout::left_to_right(Align::Center), |ui| w::slider(ui, t, &mut v, &scale, slider.width(), &name, enabled));
            if k == 0 && focus == Some(StageFocus::Slider(i)) {
                slid.request_focus();
            }
            if slid.changed() {
                changed_to = Some(v as u32);
            }
            let field_id = Id::NULL.with(("dpi-field", i, k));
            let mut buffer = self.edit_buffer.take();
            let before = buffer.clone();
            let typed = w::place(ui, field, Layout::left_to_right(Align::Center), |ui| {
                w::NumberField {
                    id: field_id,
                    value,
                    width: field.width(),
                    name: &name,
                    enabled,
                    unit: Some(self.tr(S::DpiUnit)),
                    step: DPI_STEP,
                    min: DPI_MIN,
                    max: DPI_MAX,
                }
                .show(ui, t, &mut buffer)
            });
            if let Some(typed) = typed {
                changed_to = Some(draft::snap_dpi(f64::from(typed)));
            }
            let took_over = matches!(&buffer, Some((id, _)) if *id == field_id);
            // The fields share one typing buffer. Taking it over from a field drawn
            // later (a click or Shift+Tab back) would drop the number typed there,
            // since that field no longer sees it: it counts first, as on leaving.
            if let (true, Some((other, text)), Some((ti, tk))) = (took_over, &before, self.edit_target) {
                if *other != field_id && *other == Id::NULL.with(("dpi-field", ti, tk)) {
                    if let Ok(typed) = text.trim().parse::<u32>() {
                        let v = draft::snap_dpi(f64::from(typed));
                        if tk == 0 {
                            new.set_dpi_x(ti, v);
                        } else {
                            new.set_dpi_y(ti, v);
                        }
                    }
                }
            }
            // The number being typed: the shell takes it into the draft on "Aplicar" or
            // a page change, before the field reports it.
            if took_over {
                self.edit_target = Some((i, k));
            }
            self.edit_buffer = buffer;
            if let Some(v) = changed_to {
                if k == 0 {
                    new.set_dpi_x(i, v);
                } else {
                    new.set_dpi_y(i, v);
                }
            }
        }
        // The last stage cannot go: no button at all, rather than a dead one.
        if n > 1 {
            let rm = self.fill(S::RemoveA11y, &[&no]);
            let resp = w::place(ui, button, Layout::left_to_right(Align::Center), |ui| w::icon_button_ex(ui, t, Icon::MinusCircle, &rm, &rm, true, enabled));
            if focus == Some(StageFocus::Remove(i)) {
                resp.request_focus();
            }
            if resp.clicked() {
                *remove = Some(i);
                *remove_by_key = resp.has_focus();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::i18n::Lang;
    use crate::shot::tests::{Harness, Role};

    /// Every stage keeps its controls and their spoken names: the circle (chosen on the
    /// active stage), the slider, the number field and the remove button; then "Adicionar
    /// estágio", disabled at the maximum, and the X/Y switch.
    #[test]
    fn every_stage_keeps_its_controls_and_names() {
        let mut h = Harness::new("dpi", "normal");
        let d = h.app.draft.clone().expect("a draft");
        assert_eq!(d.stages.len(), MAX_STAGES, "the fixture has every stage");
        let nodes = h.nodes();
        let has = |role: Role, name: &str| nodes.iter().find(|n| n.role == role && n.name == name).cloned();
        for i in 1..=d.stages.len() {
            let circle = has(Role::RadioButton, &format!("Usar o estágio {i} como ativo")).expect("circle");
            assert_eq!(circle.selected, Some(d.active + 1 == i), "stage {i}");
            assert!(has(Role::Slider, &format!("DPI do estágio {i}")).is_some(), "slider {i}");
            assert!(has(Role::TextInput, &format!("DPI do estágio {i}")).is_some(), "field {i}");
            assert!(has(Role::Button, &format!("Remover o estágio {i}")).is_some_and(|n| n.enabled), "remove {i}");
        }
        assert!(!has(Role::Button, "Adicionar estágio").expect("add").enabled, "no room for an eighth stage");
        assert_eq!(has(Role::Switch, "DPI separado para X e Y").expect("switch").selected, Some(false));
    }

    /// Remove, add and the circle change the draft, which the bar then offers to apply.
    #[test]
    fn remove_add_and_choose_go_through_the_draft() {
        let mut h = Harness::new("dpi", "normal");
        let rm = h.find(Role::Button, "Remover o estágio 7").expect("remove");
        h.click(&rm);
        assert_eq!(h.app.draft.as_ref().unwrap().stages.len(), 6);
        assert!(!h.app.pending().is_empty());
        let add = h.find(Role::Button, "Adicionar estágio").expect("add");
        assert!(add.enabled);
        h.click(&add);
        assert_eq!(h.app.draft.as_ref().unwrap().stages.len(), 7);
        let first = h.find(Role::RadioButton, "Usar o estágio 1 como ativo").expect("circle");
        h.click(&first);
        assert_eq!(h.app.draft.as_ref().unwrap().active, 0);
        // the changed stage says so
        assert!(h.find(Role::Label, "Estágio 1 (alteração pendente)").is_some());
    }

    /// Tab meets a stage's controls in the order they are on screen: circle, slider,
    /// field, remove.
    #[test]
    fn tab_goes_through_a_stage_left_to_right() {
        let mut h = Harness::new("dpi", "normal");
        h.tab_to("Usar o estágio 1 como ativo");
        let mut seen = Vec::new();
        for _ in 0..3 {
            h.key(eframe::egui::Key::Tab, eframe::egui::Modifiers::NONE);
            let id = h.focused().expect("focus").accesskit_id();
            let node = h.nodes().into_iter().find(|n| n.id == id).expect("a node");
            seen.push((node.role, node.name));
        }
        let name = "DPI do estágio 1".to_string();
        assert_eq!(seen, [(Role::Slider, name.clone()), (Role::TextInput, name), (Role::Button, "Remover o estágio 1".to_string())]);
    }

    /// A number typed in a field counts when the focus goes back to a field drawn
    /// before it, which takes over the shared typing buffer.
    #[test]
    fn a_typed_number_counts_when_an_earlier_field_takes_the_focus() {
        let mut h = Harness::new("dpi", "normal");
        assert_ne!(h.app.draft.as_ref().unwrap().stages[2].0, 1650, "the fixture differs");
        let third = Id::NULL.with(("dpi-field", 2usize, 0usize));
        h.ctx.memory_mut(|m| m.request_focus(third));
        h.step(vec![]);
        h.app.edit_buffer = Some((third, "1650".into()));
        h.step(vec![]);
        let first = Id::NULL.with(("dpi-field", 0usize, 0usize));
        h.ctx.memory_mut(|m| m.request_focus(first));
        h.step(vec![]);
        h.step(vec![]);
        assert_eq!(h.app.draft.as_ref().unwrap().stages[2].0, 1650, "the typed number is in the draft");
        assert_eq!(h.app.edit_target, Some((0, 0)), "the first field types now");
        assert!(!h.app.pending().is_empty());
    }

    /// Removing the last stage or adding the seventh from the keyboard leaves the focus
    /// in the list, not on the sidebar or nowhere.
    #[test]
    fn the_focus_stays_in_the_list_after_adding_or_removing_by_keyboard() {
        use eframe::egui::{Key, Modifiers};
        let mut h = Harness::new("dpi", "normal");
        h.tab_to("Remover o estágio 7");
        h.key(Key::Enter, Modifiers::NONE);
        assert_eq!(h.app.draft.as_ref().unwrap().stages.len(), 6);
        assert_eq!(h.focused_name().as_deref(), Some("Remover o estágio 6"));
        h.tab_to("Adicionar estágio");
        h.key(Key::Enter, Modifiers::NONE);
        assert_eq!(h.app.draft.as_ref().unwrap().stages.len(), 7);
        let id = h.focused().expect("a focus").accesskit_id();
        let node = h.nodes().into_iter().find(|n| n.id == id).expect("a node");
        assert_eq!((node.role, node.name.as_str()), (Role::Slider, "DPI do estágio 7"));
    }

    /// Of two stages, removing the first from the keyboard takes every remove button
    /// away: the focus goes to the stage that is left, not to the sidebar.
    #[test]
    fn removing_the_first_of_two_stages_keeps_the_focus_in_the_list() {
        use eframe::egui::{Key, Modifiers};
        let mut h = Harness::new("dpi", "normal");
        let d = h.app.draft.as_mut().unwrap();
        d.active = 0;
        while d.stages.len() > 2 {
            d.remove_stage(d.stages.len() - 1);
        }
        h.tab_to("Remover o estágio 1");
        h.key(Key::Enter, Modifiers::NONE);
        assert_eq!(h.app.draft.as_ref().unwrap().stages.len(), 1);
        let id = h.focused().expect("a focus").accesskit_id();
        let node = h.nodes().into_iter().find(|n| n.id == id).expect("a node");
        assert_eq!((node.role, node.name.as_str()), (Role::Slider, "DPI do estágio 1"));
    }

    /// The last stage cannot go: there is no remove button at all.
    #[test]
    fn one_stage_has_no_remove_button() {
        let mut h = Harness::new("dpi", "normal");
        let d = h.app.draft.as_mut().unwrap();
        d.active = 0;
        while d.stages.len() > 1 {
            d.remove_stage(d.stages.len() - 1);
        }
        let nodes = h.nodes();
        assert!(!nodes.iter().any(|n| n.name.starts_with("Remover o estágio")), "no remove button");
        assert!(nodes.iter().any(|n| n.role == Role::Button && n.name == "Adicionar estágio" && n.enabled));
    }

    /// With separate axes each stage has an X and a Y slider and field; the stage that
    /// differs from the mouse speaks its note.
    #[test]
    fn separate_axes_give_two_sliders_and_fields_per_stage() {
        let mut h = Harness::new("dpi", "dpi-xy");
        let nodes = h.nodes();
        for axis in ["X", "Y"] {
            for role in [Role::Slider, Role::TextInput] {
                let name = format!("DPI {axis} do estágio 2");
                assert!(nodes.iter().any(|n| n.role == role && n.name == name), "{role:?} {name}");
            }
        }
        assert!(nodes.iter().any(|n| n.role == Role::Label && n.name == "Estágio 2 (alteração pendente)"));
        assert!(nodes.iter().any(|n| n.role == Role::Label && n.name == "Estágio 1"));
    }

    /// Nothing can change while the mouse is being written.
    #[test]
    fn every_control_waits_while_saving() {
        let mut h = Harness::new("dpi", "applying");
        let nodes = h.nodes();
        for name in ["Usar o estágio 1 como ativo", "DPI do estágio 1", "Remover o estágio 1", "Adicionar estágio", "DPI separado para X e Y"] {
            // The control, not the row's label of the same name.
            let n = nodes.iter().find(|n| n.name == name && n.role != Role::Label).unwrap_or_else(|| panic!("{name}"));
            assert!(!n.enabled, "{name} is disabled");
        }
    }

    #[test]
    fn the_stage_columns_hold_the_longest_label_and_number() {
        let ctx = eframe::egui::Context::default();
        crate::fonts::install(&ctx);
        let mut app = App::new(Lang::Pt, crate::prefs::Prefs::default(), true, None);
        let input = eframe::egui::RawInput { max_texture_side: Some(8192), ..Default::default() };
        let mut out = ctx.run_ui(input, |ui| {
            for lang in [Lang::Pt, Lang::En] {
                app.lang = lang;
                let c = StageColumns::measure(ui, &app);
                let label = w::text_width(ui, &app.fill(S::Stage, &["7"]), theme::body());
                assert!(c.label_w >= label + 6.0 + theme::PENDING_DOT, "{lang:?}: the pending dot fits after stage 7");
                assert!(c.label_w >= theme::STAGE_LABEL_W);
                let need = w::text_width(ui, "30000", theme::body()) + w::text_width(ui, app.tr(S::DpiUnit), theme::body()) + 24.0;
                assert!(c.field_w >= need, "{lang:?}: 30000 and the unit fit in the field");
            }
        });
        out.textures_delta.clear();
    }
}
