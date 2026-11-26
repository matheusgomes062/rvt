//! The window's components, painted from the theme tokens. Each interactive one is
//! focusable, shows a 2 px focus ring, has hover, pressed and disabled states, and
//! tells the accessibility tree its role, name and value.
//!
//! Painting is split from interaction where a component has states: `paint_*` draws
//! from a `Look`, and the interactive function measures, senses and then paints. The
//! gallery forces a `Look` (`force_look`) to show every state without input.

use crate::icons::{self, Icon};
use crate::theme::{self, CONTROL_HEIGHT, CONTROL_RADIUS, Elevation, Tokens, motion};
use eframe::egui::{
    self, Align, Align2, Color32, CornerRadius, EventFilter, FontId, Frame, Galley, Id, Key, Layout, Margin, Painter,
    Pos2, Rect, Response, Role, ScrollArea, Sense, Shape, Stroke, StrokeKind, Ui, UiBuilder, Vec2, WidgetInfo, pos2,
    text::{LayoutJob, TextFormat, TextWrapping},
    vec2,
};
use std::sync::Arc;
use std::time::Duration;

// ---------------------------------------------------------------------------
// Text

pub fn galley(ui: &Ui, text: impl Into<String>, font: FontId, color: Color32, wrap: f32) -> Arc<Galley> {
    ui.painter().layout(text.into(), font, color, wrap)
}

pub fn text_width(ui: &Ui, text: &str, font: FontId) -> f32 {
    galley(ui, text, font, Color32::PLACEHOLDER, f32::INFINITY).size().x
}

/// Text cut to `rows` lines of `width`, with an ellipsis. `Galley::elided` says
/// whether it was cut.
pub fn galley_clamped(ui: &Ui, text: &str, font: FontId, color: Color32, width: f32, rows: usize) -> Arc<Galley> {
    let mut job = LayoutJob::single_section(text.to_owned(), TextFormat::simple(font, color));
    job.wrap = TextWrapping { max_width: width, max_rows: rows, break_anywhere: false, overflow_character: Some('…') };
    ui.painter().layout_job(job)
}

/// Wrapped text with every line centred and the lines balanced, so a centred
/// paragraph never ends on a lone word. Two lines break between sentences when they
/// can (after a full stop, then a semicolon or colon), so a short phrase is not split;
/// otherwise the text is laid out at the narrowest width that keeps its line count.
/// The galley's text may then hold a line break: speak the caller's text, not it.
pub fn galley_centred(ui: &Ui, text: &str, font: FontId, color: Color32, width: f32) -> Arc<Galley> {
    let layout = |text: &str, w: f32| {
        let mut job = LayoutJob::single_section(text.to_owned(), TextFormat::simple(font.clone(), color));
        job.wrap = TextWrapping::wrap_at_width(w);
        job.halign = Align::Center;
        ui.painter().layout_job(job)
    };
    let g = layout(text, width);
    let rows = g.rows.len();
    if rows < 2 {
        return g;
    }
    if rows == 2 {
        let fits = |s: &str| text_width(ui, s, font.clone()) <= width;
        for marks in [&['.'][..], &[';', ':'][..]] {
            // The most even break after one of these marks with both halves on one line.
            let best = text
                .char_indices()
                .filter(|&(i, c)| marks.contains(&c) && text[i + 1..].starts_with(' '))
                .map(|(i, _)| (&text[..=i], text[i + 1..].trim_start()))
                .filter(|(a, b)| fits(a) && fits(b))
                .min_by_key(|(a, b)| a.len().abs_diff(b.len()));
            if let Some((a, b)) = best {
                return layout(&format!("{a}\n{b}"), width);
            }
        }
    }
    let layout = |w: f32| layout(text, w);
    let (mut lo, mut hi) = (width / 2.0, width);
    for _ in 0..8 {
        let mid = (lo + hi) / 2.0;
        if layout(mid).rows.len() == rows {
            hi = mid;
        } else {
            lo = mid;
        }
    }
    layout(hi.ceil())
}

/// Wrapped text that the screen reader can read.
pub fn label(ui: &mut Ui, text: &str, font: FontId, color: Color32) -> Response {
    ui.add(egui::Label::new(egui::RichText::new(text).font(font).color(color)).wrap())
}

/// Text painted in `rect` and announced as a label. Returns the label's id so a
/// control can be `labelled_by` it.
pub fn paint_label(ui: &mut Ui, rect: Rect, g: Arc<Galley>, color: Color32, salt: &str) -> Id {
    let text = g.text().to_string();
    paint_label_spoken(ui, rect, g, color, salt, &text)
}

/// Like `paint_label`, with a spoken text that says more than the visible one.
pub fn paint_label_spoken(ui: &mut Ui, rect: Rect, g: Arc<Galley>, color: Color32, salt: &str, spoken: &str) -> Id {
    let id = ui.scope_id().with(("label", salt));
    let text = spoken.to_string();
    ui.painter().galley(rect.min, g, color);
    let r = ui.interact(rect, id, Sense::hover());
    r.widget_info(|| WidgetInfo::labeled(Role::Label, true, &text));
    id
}

/// A child `Ui` in `rect` that does not move the parent's cursor.
pub fn place<R>(ui: &mut Ui, rect: Rect, layout: Layout, add: impl FnOnce(&mut Ui) -> R) -> R {
    let mut child = ui.new_child(UiBuilder::new().max_rect(rect).layout(layout));
    add(&mut child)
}

/// Where a galley sits to be centred on `center`: rounded to whole pixels, and a
/// half pixel up because Inter's line box has more room below the baseline.
fn centred(g: &Galley, center: Pos2) -> Pos2 {
    let p = center - g.size() / 2.0;
    pos2(p.x.round(), (p.y - 0.5).round())
}

/// `a` to `b` by `k` (premultiplied, so translucent colours mix correctly).
pub fn mix(a: Color32, b: Color32, k: f32) -> Color32 {
    let k = k.clamp(0.0, 1.0);
    let m = |x: u8, y: u8| (f32::from(x) + (f32::from(y) - f32::from(x)) * k).round() as u8;
    Color32::from_rgba_premultiplied(m(a.r(), b.r()), m(a.g(), b.g()), m(a.b(), b.b()), m(a.a(), b.a()))
}

// ---------------------------------------------------------------------------
// States

/// What a component looks like this frame: hover and press as 0..1 (animated),
/// keyboard focus, and whether it takes input.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Look {
    pub hover: f32,
    pub press: f32,
    pub focus: bool,
    pub enabled: bool,
}

impl Look {
    pub const REST: Look = Look { hover: 0.0, press: 0.0, focus: false, enabled: true };
    pub const HOVER: Look = Look { hover: 1.0, ..Look::REST };
    pub const PRESSED: Look = Look { hover: 1.0, press: 1.0, ..Look::REST };
    pub const FOCUSED: Look = Look { focus: true, ..Look::REST };
    pub const DISABLED: Look = Look { enabled: false, ..Look::REST };

    /// The look of a live widget, or the forced one while the gallery draws.
    pub fn of(ui: &Ui, resp: &Response, enabled: bool) -> Look {
        if let Some(f) = forced(ui) {
            return if enabled && f.enabled { f } else { Look::DISABLED };
        }
        follow_focus(resp);
        let ctx = ui.ctx();
        let hovered = enabled && resp.hovered();
        let pressed = enabled && resp.is_pointer_button_down_on();
        Look {
            hover: motion::animate(ctx, resp.id.with("look-hover"), hovered, motion::HOVER),
            press: motion::animate(ctx, resp.id.with("look-press"), pressed, motion::HOVER),
            focus: resp.has_focus(),
            enabled,
        }
    }

    /// The fill between `rest`, `hover` and `press` for this look.
    pub fn fill(&self, rest: Color32, hover: Color32, press: Color32) -> Color32 {
        if !self.enabled {
            return rest;
        }
        mix(mix(rest, hover, self.hover), press, self.press)
    }
}

fn forced_id() -> Id {
    Id::NULL.with("rvt-forced-look")
}

/// Draw every component that follows in this look (the gallery), until set to `None`.
pub fn force_look(ctx: &egui::Context, look: Option<Look>) {
    ctx.data_mut(|d| match look {
        Some(l) => {
            d.insert_temp(forced_id(), l);
        }
        None => d.remove::<Look>(forced_id()),
    });
}

fn forced(ui: &Ui) -> Option<Look> {
    ui.ctx().data(|d| d.get_temp::<Look>(forced_id()))
}

/// The opacity of a disabled component.
pub(crate) const DISABLED_OPACITY: f32 = 0.4;

/// Disabled components draw at 40 % opacity.
fn painter_for(ui: &Ui, look: &Look) -> Painter {
    let mut p = ui.painter().clone();
    if !look.enabled {
        p.multiply_opacity(DISABLED_OPACITY);
    }
    p
}

/// One colour of a disabled component at 40 %. Controls with a knob dim their parts
/// one by one: a translucent knob would show the track through it.
fn dim(c: Color32, enabled: bool) -> Color32 {
    if enabled { c } else { c.gamma_multiply(DISABLED_OPACITY) }
}

/// A knob (or the check on a chosen circle) of a disabled control: opaque, faded
/// towards the card, without its shadow.
fn disabled_knob(t: &Tokens, c: Color32) -> Color32 {
    mix(c, t.card, 0.6)
}

/// Keep the arrow keys a control uses: egui's focus-lock filter applies from the next
/// pass only, so an arrow pressed in the first pass after the control got focus would
/// also move focus away. Tab stays free.
pub(crate) fn hold_arrows(ui: &Ui, id: Id, horizontal: bool, vertical: bool) {
    ui.memory_mut(|m| m.set_focus_lock_filter(id, EventFilter { horizontal_arrows: horizontal, vertical_arrows: vertical, ..Default::default() }));
    let (used, tab) = ui.input(|i| {
        let h = i.key_pressed(Key::ArrowLeft) || i.key_pressed(Key::ArrowRight);
        let v = i.key_pressed(Key::ArrowUp) || i.key_pressed(Key::ArrowDown);
        ((horizontal && h) || (vertical && v), i.key_pressed(Key::Tab))
    });
    if used && !tab {
        ui.memory_mut(|m| m.move_focus(egui::FocusDirection::None));
    }
}

fn sense(enabled: bool) -> Sense {
    if enabled { Sense::click() } else { Sense::hover() }
}

/// The 2 px ring, 2 px outside the control, following its radius.
pub fn paint_focus_ring(p: &Painter, t: &Tokens, rect: Rect, radius: f32) {
    let gap = theme::FOCUS_GAP;
    p.rect_stroke(
        rect.expand(gap),
        CornerRadius::from(radius + gap),
        Stroke::new(theme::FOCUS_WIDTH, t.accent_text),
        StrokeKind::Outside,
    );
}

/// The ring inside the control's own edge: rows and segments, where outside would
/// overlap the neighbours.
pub fn paint_focus_ring_inside(p: &Painter, t: &Tokens, rect: Rect, radius: f32) {
    p.rect_stroke(rect, CornerRadius::from(radius), Stroke::new(theme::FOCUS_WIDTH, t.accent_text), StrokeKind::Inside);
}

/// Scroll a widget into view when it gains the keyboard focus: egui does not, and its
/// scroll areas have no keys of their own, so Tab would otherwise reach controls below
/// the fold with the ring out of sight. Call it also when the widget is out of view
/// (before any `is_rect_visible` check). egui does not focus on a click, so only the
/// keyboard and assistive technology move the page.
pub fn follow_focus(resp: &Response) {
    if resp.gained_focus() {
        let clear = bar_clearance(resp);
        if clear > 0.0 {
            // On the page with the floating bar showing: the view's last 84 px are
            // under the bar, so ask to scroll that far past the widget.
            let mut padded = resp.clone();
            padded.rect.max.y += clear;
            padded.scroll_to_me(None);
        } else {
            resp.scroll_to_me(None);
        }
    }
}

/// What the page's frame reported last pass: its layer, its view and how much of the
/// view's foot the floating bar covers.
fn bar_view_id() -> Id {
    Id::NULL.with("page-bar-view")
}

fn bar_extra_id() -> Id {
    Id::NULL.with("bar-extra-height")
}

/// The room the floating bar takes at the foot of the pane, margins included: taller
/// than `BAR_HEIGHT` while a long failure needs a third line (as of its last pass).
pub fn bar_room(ctx: &egui::Context) -> f32 {
    let extra = ctx.data(|d| d.get_temp::<f32>(bar_extra_id())).unwrap_or(0.0);
    theme::BAR_HEIGHT + extra + 2.0 * theme::BAR_MARGIN
}

/// The page frame tells `follow_focus` where the floating bar covers the view.
pub fn report_bar_view(ctx: &egui::Context, layer: egui::LayerId, view: Rect, covered: f32) {
    ctx.data_mut(|d| d.insert_temp(bar_view_id(), (layer, view, covered)));
}

/// The part of the page's view under the floating bar, when `resp` is a widget of
/// the page itself: in the page's column (not the sidebar), not on a sheet's layer.
/// A widget below the fold is out of the view, so only the columns are compared.
fn bar_clearance(resp: &Response) -> f32 {
    let seen = resp.ctx.data(|d| d.get_temp::<(egui::LayerId, Rect, f32)>(bar_view_id()));
    match seen {
        Some((layer, view, covered)) if layer == resp.layer_id && view.x_range().contains(resp.rect.center().x) => covered,
        _ => 0.0,
    }
}

pub fn focus_ring(ui: &Ui, t: &Tokens, rect: Rect, radius: f32, resp: &Response) {
    follow_focus(resp);
    if resp.has_focus() || forced(ui).is_some_and(|l| l.focus) {
        paint_focus_ring(ui.painter(), t, rect, radius);
    }
}

// ---------------------------------------------------------------------------
// Tooltip

/// Attach a tooltip (card, footnote, 0.5 s delay) to a response.
pub fn tooltip(resp: Response, t: &Tokens, text: &str) -> Response {
    let tokens = *t;
    resp.on_hover_ui(|ui| {
        ui.set_max_width(280.0);
        label(ui, text, theme::footnote(), tokens.text_primary);
        // egui's popup frame carries one shadow (the wide one, from the style). The
        // tight contact layer goes on a layer drawn just below the tooltips.
        let frame = ui.min_rect() + ui.spacing().menu_margin;
        let layer = egui::LayerId::new(egui::Order::Foreground, Id::NULL.with("rvt-tooltip-contact"));
        let mut p = ui.ctx().layer_painter(layer);
        p.multiply_opacity(ui.opacity());
        let [tight, _] = theme::shadows(&tokens, Elevation::Popover);
        p.add(tight.as_shape(frame, CornerRadius::same(theme::TOOLTIP_RADIUS)));
    })
}

/// A tooltip drawn statically below `anchor` (the gallery).
pub fn paint_tooltip(p: &Painter, t: &Tokens, at: Pos2, text: &str) -> Rect {
    let g = p.layout(text.to_owned(), theme::footnote(), t.text_primary, 280.0);
    let rect = Rect::from_min_size(at, g.size() + vec2(20.0, 12.0));
    let radius = CornerRadius::same(theme::TOOLTIP_RADIUS);
    theme::paint_shadow(p, t, rect, radius, Elevation::Popover);
    p.rect(rect, radius, t.card, t.edge(), StrokeKind::Inside);
    p.galley(rect.min + vec2(10.0, 6.0), g, t.text_primary);
    rect
}

// ---------------------------------------------------------------------------
// Buttons

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Accent fill, white semibold: the one action a screen is for.
    Primary,
    /// Grey fill: secondary actions next to a primary one, buttons in rows.
    Neutral,
    /// Accent text, no fill: light actions inside content.
    Plain,
    /// Danger text, no fill: destructive actions that ask first.
    DestructivePlain,
    /// Danger fill: only the confirming button of a destructive sheet.
    Destructive,
}

impl Kind {
    pub(crate) fn font(self) -> FontId {
        match self {
            Kind::Primary | Kind::Destructive => theme::body_semibold(),
            _ => theme::body_medium(),
        }
    }

    fn colors(self, t: &Tokens) -> (Color32, Color32, Color32, Color32) {
        match self {
            Kind::Primary => (t.accent, t.accent_hover, t.accent_pressed, t.on_accent),
            Kind::Neutral => (t.fill, t.fill_strong, t.neutral_pressed, t.text_primary),
            Kind::Plain => (Color32::TRANSPARENT, t.tint_hover(t.accent_text), t.tint_pressed(t.accent_text), t.accent_text),
            Kind::DestructivePlain => (Color32::TRANSPARENT, t.tint_hover(t.danger), t.tint_pressed(t.danger), t.danger),
            Kind::Destructive => (t.danger_fill, t.danger_fill_hover, t.danger_fill_pressed, t.on_accent),
        }
    }
}

/// The height buttons take here: 30 in rows, 34 inside `dialog_buttons` and the
/// floating bar (they raise `interact_size.y`), 26 inside a notice (it lowers it).
fn button_height(ui: &Ui) -> f32 {
    ui.spacing().interact_size.y.max(theme::CONTROL_HEIGHT_COMPACT)
}

pub fn button_width(ui: &Ui, text: &str, kind: Kind, icon: Option<Icon>) -> f32 {
    button_width_in(ui, text, kind.font(), icon)
}

fn button_width_in(ui: &Ui, text: &str, font: FontId, icon: Option<Icon>) -> f32 {
    let lead = if icon.is_some() { theme::GLYPH + 6.0 } else { 0.0 };
    (text_width(ui, text, font) + lead + 2.0 * theme::BUTTON_PAD_X).max(theme::BUTTON_MIN_WIDTH).ceil()
}

pub fn button(ui: &mut Ui, t: &Tokens, text: &str, kind: Kind, enabled: bool) -> Response {
    button_a11y(ui, t, text, text, kind, enabled)
}

/// A button whose spoken name says more than its visible text.
pub fn button_a11y(ui: &mut Ui, t: &Tokens, text: &str, a11y: &str, kind: Kind, enabled: bool) -> Response {
    button_full(ui, t, None, text, a11y, kind, enabled)
}

/// A button with a leading glyph ("‹ Macros", the record button).
pub fn button_icon(ui: &mut Ui, t: &Tokens, icon: Icon, text: &str, a11y: &str, kind: Kind, enabled: bool) -> Response {
    button_full(ui, t, Some(icon), text, a11y, kind, enabled)
}

fn button_full(ui: &mut Ui, t: &Tokens, icon: Option<Icon>, text: &str, a11y: &str, kind: Kind, enabled: bool) -> Response {
    button_colored(ui, t, icon, text, a11y, kind.font(), kind.colors(t), enabled)
}

/// A button with its label in `font`, painted in `colors` (rest, hover, press, text).
#[allow(clippy::too_many_arguments)]
fn button_colored(
    ui: &mut Ui,
    t: &Tokens,
    icon: Option<Icon>,
    text: &str,
    a11y: &str,
    font: FontId,
    colors: (Color32, Color32, Color32, Color32),
    enabled: bool,
) -> Response {
    let size = vec2(button_width_in(ui, text, font.clone(), icon), button_height(ui));
    let (rect, resp) = ui.allocate_exact_size(size, sense(enabled));
    let a11y = a11y.to_string();
    resp.widget_info(|| WidgetInfo::labeled(Role::Button, enabled, &a11y));
    follow_focus(&resp);
    if ui.is_rect_visible(rect) {
        let look = Look::of(ui, &resp, enabled);
        paint_button_colored(&painter_for(ui, &look), t, rect, text, icon, font, colors, look);
    }
    resp
}

/// A plain button at the start of a line whose label lines up with the text above
/// it: the padding before the label (and the hover fill) reaches into the margin.
pub fn button_flush(ui: &mut Ui, t: &Tokens, text: &str, kind: Kind, enabled: bool) -> Response {
    if !matches!(kind, Kind::Plain | Kind::DestructivePlain) {
        return button(ui, t, text, kind, enabled);
    }
    let width = button_width(ui, text, kind, None);
    let lead = ((width - text_width(ui, text, kind.font())) / 2.0).round();
    let h = button_height(ui);
    let (taken, room) = ui.allocate_exact_size(vec2(width - lead, h), Sense::hover());
    let rect = Rect::from_min_max(pos2(taken.left() - lead, taken.top()), taken.max);
    let resp = ui.interact(rect, room.id.with("flush"), sense(enabled));
    let a11y = text.to_string();
    resp.widget_info(|| WidgetInfo::labeled(Role::Button, enabled, &a11y));
    let look = Look::of(ui, &resp, enabled);
    paint_button(&painter_for(ui, &look), t, rect, text, None, kind, look);
    resp
}

pub fn paint_button(p: &Painter, t: &Tokens, rect: Rect, text: &str, icon: Option<Icon>, kind: Kind, look: Look) {
    paint_button_colored(p, t, rect, text, icon, kind.font(), kind.colors(t), look);
}

#[allow(clippy::too_many_arguments)]
fn paint_button_colored(
    p: &Painter,
    t: &Tokens,
    rect: Rect,
    text: &str,
    icon: Option<Icon>,
    font: FontId,
    (rest, hover, press, fg): (Color32, Color32, Color32, Color32),
    look: Look,
) {
    let radius = CornerRadius::same(CONTROL_RADIUS);
    p.rect_filled(rect, radius, look.fill(rest, hover, press));
    let g = p.layout_no_wrap(text.to_owned(), font, fg);
    match icon {
        None => p.galley(centred(&g, rect.center()), g, fg),
        Some(icon) => {
            let w = theme::GLYPH + 6.0 + g.size().x;
            let left = (rect.center().x - w / 2.0).round();
            icons::paint(p, pos2(left + theme::GLYPH / 2.0, rect.center().y), theme::GLYPH, icon, fg);
            let pos = centred(&g, pos2(left + theme::GLYPH + 6.0 + g.size().x / 2.0, rect.center().y));
            p.galley(pos, g, fg);
        }
    }
    if look.focus {
        paint_focus_ring(p, t, rect, f32::from(CONTROL_RADIUS));
    }
}

/// The 28 x 28 quiet button with a 16 px glyph. Its tooltip is the spoken name.
pub fn icon_button(ui: &mut Ui, t: &Tokens, icon: Icon, a11y: &str, enabled: bool) -> Response {
    icon_button_ex(ui, t, icon, a11y, a11y, false, enabled)
}

/// An icon button with its own tooltip text (a shortcut, say) and optionally a
/// danger glyph on hover (remove, delete).
pub fn icon_button_ex(
    ui: &mut Ui,
    t: &Tokens,
    icon: Icon,
    a11y: &str,
    tip: &str,
    danger: bool,
    enabled: bool,
) -> Response {
    let s = theme::ICON_BUTTON;
    let (rect, resp) = ui.allocate_exact_size(vec2(s, s), sense(enabled));
    let name = a11y.to_string();
    resp.widget_info(|| WidgetInfo::labeled(Role::Button, enabled, &name));
    follow_focus(&resp);
    if ui.is_rect_visible(rect) {
        let look = Look::of(ui, &resp, enabled);
        paint_icon_button(&painter_for(ui, &look), t, rect, icon, danger, look);
    }
    tooltip(resp, t, tip)
}

pub fn paint_icon_button(p: &Painter, t: &Tokens, rect: Rect, icon: Icon, danger: bool, look: Look) {
    let radius = CornerRadius::same(theme::ICON_BUTTON_RADIUS);
    p.rect_filled(rect, radius, look.fill(Color32::TRANSPARENT, t.row_hover, t.row_pressed));
    let on = if danger { t.danger } else { t.text_primary };
    let color = if look.enabled { mix(t.text_secondary, on, look.hover) } else { t.text_secondary };
    icons::paint(p, rect.center(), theme::GLYPH, icon, color);
    // Inside: icon buttons sit flush in groups (up, down, remove), and an outside ring
    // would run over the neighbour. The 6 px around the glyph leave room for it.
    if look.focus {
        paint_focus_ring_inside(p, t, rect, f32::from(theme::ICON_BUTTON_RADIUS));
    }
}

// ---------------------------------------------------------------------------
// Switch, selection circle

pub fn switch(ui: &mut Ui, t: &Tokens, on: &mut bool, name: &str, enabled: bool) -> Response {
    let (rect, mut resp) = ui.allocate_exact_size(theme::SWITCH_SIZE, sense(enabled));
    if enabled && resp.clicked() {
        *on = !*on;
        resp.mark_changed();
    }
    let value = *on;
    let name = name.to_string();
    resp.widget_info(|| WidgetInfo::selected(Role::Switch, enabled, value, &name));
    let pos = motion::animate(ui.ctx(), resp.id.with("switch"), value, motion::QUICK);
    follow_focus(&resp);
    if ui.is_rect_visible(rect) {
        let look = Look::of(ui, &resp, enabled);
        paint_switch(ui.painter(), t, rect, pos, look);
    }
    resp
}

/// `on` is the knob's position, 0 (off) to 1 (on). Disabled: the track at 40 %, the
/// knob opaque (see `dim`).
pub fn paint_switch(p: &Painter, t: &Tokens, rect: Rect, on: f32, look: Look) {
    let e = look.enabled;
    let track = Rect::from_center_size(rect.center(), theme::SWITCH_SIZE);
    let r = track.height() / 2.0;
    let off = look.fill(t.fill_strong, t.fill_strong.gamma_multiply(1.35), t.fill_strong.gamma_multiply(1.6));
    p.rect_filled(track, CornerRadius::from(r), dim(mix(off, t.green, on), e));
    // The off track's inner edge, fading out as it turns green.
    if on < 1.0 {
        let edge = dim(t.separator.gamma_multiply(1.0 - on), e);
        p.rect_stroke(track, CornerRadius::from(r), Stroke::new(1.0, edge), StrokeKind::Inside);
    }
    let kr = theme::SWITCH_KNOB / 2.0;
    let inset = (track.height() - theme::SWITCH_KNOB) / 2.0;
    let x = track.left() + inset + kr + on * (track.width() - 2.0 * (inset + kr));
    let knob = Rect::from_center_size(pos2(x, track.center().y), Vec2::splat(theme::SWITCH_KNOB));
    paint_knob(p, t, knob, e);
    if look.focus {
        paint_focus_ring(p, t, track, r);
    }
}

/// The white knob of a switch or slider: soft shadow and a 1 px rim; opaque and
/// shadowless when disabled.
fn paint_knob(p: &Painter, t: &Tokens, knob: Rect, enabled: bool) {
    let kr = knob.width() / 2.0;
    let fill = if enabled {
        theme::paint_shadow(p, t, knob, CornerRadius::from(kr), Elevation::Knob);
        t.knob
    } else {
        disabled_knob(t, t.knob)
    };
    p.circle_filled(knob.center(), kr, fill);
    p.circle_stroke(knob.center(), kr - 0.5, t.knob_edge());
}

/// The 20 px choice circle (DPI stages): a ring, or an accent disc with a white check.
pub fn selection_circle(ui: &mut Ui, t: &Tokens, chosen: bool, name: &str, enabled: bool) -> Response {
    let d = theme::SELECTION_CIRCLE;
    let (rect, _) = ui.allocate_exact_size(vec2(d, d), Sense::hover());
    // A 4 px larger hit area around the small circle.
    let resp = ui.interact(rect.expand(4.0), ui.next_auto_id().with("circle"), sense(enabled));
    let name = name.to_string();
    resp.widget_info(|| WidgetInfo::selected(Role::RadioButton, enabled, chosen, &name));
    follow_focus(&resp);
    if ui.is_rect_visible(rect) {
        let look = Look::of(ui, &resp, enabled);
        paint_selection_circle(ui.painter(), t, rect.center(), chosen, look);
    }
    resp
}

/// Disabled: the disc and ring at 40 %, the check opaque (like a knob).
pub fn paint_selection_circle(p: &Painter, t: &Tokens, c: Pos2, chosen: bool, look: Look) {
    let e = look.enabled;
    let r = theme::SELECTION_CIRCLE / 2.0;
    if chosen {
        let fill = look.fill(t.accent, t.accent_hover, t.accent_pressed);
        p.circle_filled(c, r, dim(fill, e));
        let check = if e { t.on_accent } else { disabled_knob(t, t.on_accent) };
        icons::paint(p, c, 13.0, Icon::Check, check);
    } else {
        let ring = mix(t.text_tertiary, t.text_secondary, look.hover);
        p.circle_filled(c, r, look.fill(Color32::TRANSPARENT, t.row_hover, t.row_pressed));
        p.circle_stroke(c, r - 0.75, Stroke::new(1.5, dim(ring, e)));
    }
    if look.focus {
        p.circle_stroke(c, r + theme::FOCUS_GAP + 1.0, Stroke::new(theme::FOCUS_WIDTH, t.accent_text));
    }
}

// ---------------------------------------------------------------------------
// Segmented control

fn segment_font(chosen: bool) -> FontId {
    if chosen { theme::semibold(13.0) } else { theme::regular(13.0) }
}

/// The width `segmented` takes: equal segments as wide as the widest label in
/// semibold, so no label grows when chosen.
pub fn segmented_width(ui: &Ui, options: &[String]) -> f32 {
    let w = options.iter().map(|o| text_width(ui, o, segment_font(true))).fold(0.0, f32::max);
    let seg = (w + 24.0).max(48.0).ceil();
    seg * options.len() as f32 + 4.0
}

/// One choice out of a few: a track with a raised thumb that slides to the chosen
/// segment. One tab stop (the track, a radio group named "group: choice", with the
/// ring round the chosen segment); Left and Right move the choice. Each segment is a
/// radio button for the screen reader. Returns the new index.
pub fn segmented<'a>(
    ui: &mut Ui,
    t: &Tokens,
    salt: &str,
    options: &[String],
    enabled: &[bool],
    selected: Option<usize>,
    names: impl Into<SegmentNames<'a>>,
) -> Option<usize> {
    let total = segmented_width(ui, options);
    segmented_sized(ui, t, salt, options, enabled, selected, names, total)
}

/// How a segmented control is spoken. A plain `&str` is the group's name alone.
#[derive(Clone, Copy, Debug)]
pub struct SegmentNames<'a> {
    pub group: &'a str,
    /// The unit of bare numbers, as a template ("{} Hz"): "Taxa de polling: 8000 Hz".
    pub unit: Option<&'a str>,
    /// What the group says when no segment is chosen (a value the window does not
    /// know); without it, the group's name alone.
    pub unknown: Option<&'a str>,
}

impl<'a> From<&'a str> for SegmentNames<'a> {
    fn from(group: &'a str) -> Self {
        SegmentNames { group, unit: None, unknown: None }
    }
}

impl SegmentNames<'_> {
    /// A segment's text as spoken, with the unit.
    fn choice(&self, text: &str) -> String {
        self.unit.map_or_else(|| text.to_string(), |u| u.replace("{}", text))
    }
}

/// `segmented` at a given width (a full-width control under a row's label).
#[allow(clippy::too_many_arguments)]
pub fn segmented_sized<'a>(
    ui: &mut Ui,
    t: &Tokens,
    salt: &str,
    options: &[String],
    enabled: &[bool],
    selected: Option<usize>,
    names: impl Into<SegmentNames<'a>>,
    width: f32,
) -> Option<usize> {
    let names = names.into();
    let group = names.group;
    let n = options.len().max(1);
    let (rect, _) = ui.allocate_exact_size(vec2(width, CONTROL_HEIGHT), Sense::hover());
    let base = ui.scope_id().with(("segmented", salt));
    let on = |i: usize| enabled.get(i).copied().unwrap_or(true);
    let any_on = (0..n).any(on);
    let seg_w = (rect.width() - 4.0) / n as f32;
    let seg_rect = |i: usize| Rect::from_min_size(pos2(rect.left() + 2.0 + seg_w * i as f32, rect.top() + 2.0), vec2(seg_w, rect.height() - 4.0));
    // The one tab stop is the track, under one id that never changes: focus does not
    // move between segments, so Left and Right only change the choice.
    let track = ui.interact(rect, base.with("track"), if any_on { Sense::click() } else { Sense::hover() });
    // Never a name that ends in ": " with nothing after it.
    let spoken = match (selected.and_then(|i| options.get(i)), names.unknown) {
        (Some(choice), _) => format!("{group}: {}", names.choice(choice)),
        (None, Some(unknown)) => format!("{group}: {unknown}"),
        (None, None) => group.to_string(),
    };
    track.widget_info(|| WidgetInfo::labeled(Role::RadioGroup, any_on, &spoken));
    follow_focus(&track);
    let mut picked = None;
    if track.has_focus() {
        hold_arrows(ui, track.id, true, false);
        let (left, right) = ui.input(|inp| (inp.key_pressed(Key::ArrowLeft), inp.key_pressed(Key::ArrowRight)));
        picked = match (selected, left, right) {
            (Some(i), _, true) => (i + 1..n).find(|&j| on(j)),
            (None, _, true) => (0..n).find(|&j| on(j)),
            (Some(i), true, false) => (0..i).rev().find(|&j| on(j)),
            _ => None,
        };
    }
    let mut looks = Vec::with_capacity(n);
    for (i, text) in options.iter().enumerate() {
        // Pointer and screen reader only: no segment is a tab stop.
        let resp = ui.interact(seg_rect(i), base.with(i), if on(i) { Sense::CLICK } else { Sense::hover() });
        let is_sel = selected == Some(i);
        let spoken = format!("{group}: {}", names.choice(text));
        resp.widget_info(|| WidgetInfo::selected(Role::RadioButton, on(i), is_sel, &spoken));
        if on(i) && resp.clicked() {
            picked = Some(i);
        }
        looks.push(Look { focus: false, ..Look::of(ui, &resp, on(i)) });
    }
    // The ring goes round the chosen segment while the track has focus.
    let focus = track.has_focus() || forced(ui).is_some_and(|l| l.focus && l.enabled);
    if let Some(l) = selected.and_then(|i| looks.get_mut(i)) {
        l.focus = focus;
    }
    let shown = selected.map(|s| motion::animate_value(ui.ctx(), base.with("thumb"), s as f32, motion::STANDARD));
    if ui.is_rect_visible(rect) {
        let labels: Vec<&str> = options.iter().map(String::as_str).collect();
        paint_segmented(ui.painter(), t, rect, &labels, selected, shown, &looks);
        // With no segment chosen (a value this window does not know) the ring goes
        // round the whole track, so the focus never goes unseen.
        if focus && !selected.is_some_and(|i| i < looks.len()) {
            paint_focus_ring(ui.painter(), t, rect, f32::from(CONTROL_RADIUS));
        }
    }
    picked
}

/// `thumb` is the thumb's position in segments (animated between indices). A control
/// with no segment enabled dims like a control with a knob: track at 40 %, the thumb
/// opaque so the current value stays readable, labels secondary (chosen) and tertiary.
/// A single unavailable segment has a tertiary label.
pub fn paint_segmented(p: &Painter, t: &Tokens, rect: Rect, labels: &[&str], chosen: Option<usize>, thumb: Option<f32>, looks: &[Look]) {
    let all_off = !looks.is_empty() && looks.iter().all(|l| !l.enabled);
    let mut track = p.clone();
    if all_off {
        track.multiply_opacity(DISABLED_OPACITY);
    }
    let n = labels.len().max(1);
    track.rect_filled(rect, CornerRadius::same(CONTROL_RADIUS), t.fill);
    let seg_w = (rect.width() - 4.0) / n as f32;
    let seg_rect = |x: f32| Rect::from_min_size(pos2(rect.left() + 2.0 + seg_w * x, rect.top() + 2.0), vec2(seg_w, rect.height() - 4.0));
    let radius = CornerRadius::same(theme::THUMB_RADIUS);
    // Hairlines between neighbours that are not next to the thumb.
    for i in 1..n {
        let near = thumb.is_some_and(|x| (i as f32 - x - 0.5).abs() < 1.0);
        if !near {
            let x = (rect.left() + 2.0 + seg_w * i as f32).round() + 0.5;
            track.vline(x, rect.center().y - 7.0..=rect.center().y + 7.0, Stroke::new(1.0, t.separator));
        }
    }
    for (i, l) in looks.iter().enumerate() {
        if chosen != Some(i) && l.enabled && l.hover > 0.0 {
            p.rect_filled(seg_rect(i as f32), radius, l.fill(Color32::TRANSPARENT, t.row_hover, t.row_pressed));
        }
    }
    if let Some(x) = thumb {
        let r = seg_rect(x);
        theme::paint_shadow(p, t, r, radius, Elevation::Knob);
        p.rect_filled(r, radius, t.thumb);
    }
    for (i, text) in labels.iter().enumerate() {
        let look = looks.get(i).copied().unwrap_or(Look::REST);
        let is_sel = chosen == Some(i);
        let color = match (look.enabled, all_off && is_sel) {
            (true, _) => t.text_primary,
            (false, true) => t.text_secondary,
            (false, false) => t.text_tertiary,
        };
        let g = p.layout_no_wrap((*text).to_owned(), segment_font(is_sel), color);
        p.galley(centred(&g, seg_rect(i as f32).center()), g, color);
        if look.focus {
            paint_focus_ring_inside(p, t, seg_rect(i as f32), f32::from(theme::THUMB_RADIUS));
        }
    }
}

// ---------------------------------------------------------------------------
// Slider

#[derive(Clone, Debug)]
pub enum Scale {
    Linear { min: i32, max: i32, step: i32 },
    /// Logarithmic feel, values snapped to `step`.
    Log { min: i32, max: i32, step: i32 },
    /// Only these values, evenly spaced.
    List(Vec<i32>),
}

impl Scale {
    pub fn to_t(&self, v: i32) -> f32 {
        match self {
            Scale::Linear { min, max, .. } => (v - min) as f32 / (max - min) as f32,
            Scale::Log { min, max, .. } => {
                ((v.max(*min) as f32 / *min as f32).ln() / (*max as f32 / *min as f32).ln()).clamp(0.0, 1.0)
            }
            Scale::List(vals) => {
                let i = vals.iter().position(|&x| x >= v).unwrap_or(vals.len() - 1);
                i as f32 / (vals.len() - 1).max(1) as f32
            }
        }
    }

    pub fn from_t(&self, t: f32) -> i32 {
        let t = t.clamp(0.0, 1.0);
        match self {
            Scale::Linear { min, max, step } => {
                let raw = *min as f32 + t * (max - min) as f32;
                snap(raw, *step).clamp(*min, *max)
            }
            Scale::Log { min, max, step } => {
                let raw = *min as f32 * (*max as f32 / *min as f32).powf(t);
                snap(raw, *step).clamp(*min, *max)
            }
            Scale::List(vals) => vals[(t * (vals.len() - 1) as f32).round() as usize],
        }
    }

    /// The value `steps` keyboard steps away.
    pub fn step(&self, v: i32, steps: i32) -> i32 {
        match self {
            Scale::Linear { min, max, step } | Scale::Log { min, max, step } => (v + steps * step).clamp(*min, *max),
            Scale::List(vals) => {
                let i = vals.iter().position(|&x| x >= v).unwrap_or(0) as i32;
                vals[(i + steps).clamp(0, vals.len() as i32 - 1) as usize]
            }
        }
    }

    pub fn ends(&self) -> (i32, i32) {
        match self {
            Scale::Linear { min, max, .. } | Scale::Log { min, max, .. } => (*min, *max),
            Scale::List(vals) => (vals[0], vals[vals.len() - 1]),
        }
    }
}

fn snap(raw: f32, step: i32) -> i32 {
    ((raw / step as f32).round() as i32) * step
}

/// A horizontal slider. Arrows move one step, Page Up and Page Down ten, Home and
/// End to the ends. Returns the response; `value` changes live while dragging.
pub fn slider(ui: &mut Ui, t: &Tokens, value: &mut i32, scale: &Scale, width: f32, name: &str, enabled: bool) -> Response {
    let sense = if enabled { Sense::click_and_drag() } else { Sense::hover() };
    let (rect, mut resp) = ui.allocate_exact_size(vec2(width, CONTROL_HEIGHT), sense);
    let kr = theme::SLIDER_KNOB / 2.0;
    let rail = Rect::from_min_max(pos2(rect.left() + kr, rect.center().y), pos2(rect.right() - kr, rect.center().y));
    let before = *value;
    if enabled {
        if let Some(p) = resp.interact_pointer_pos() {
            if resp.dragged() || resp.clicked() || resp.is_pointer_button_down_on() {
                let tt = (p.x - rail.left()) / rail.width();
                *value = scale.from_t(tt);
            }
        }
        if resp.has_focus() {
            // Every arrow steps the value, so none of them moves focus.
            hold_arrows(ui, resp.id, true, true);
            let (lo, hi) = scale.ends();
            let mut steps = 0i32;
            let mut jump = None;
            ui.input(|i| {
                steps += i.num_presses(Key::ArrowRight) as i32 + i.num_presses(Key::ArrowUp) as i32;
                steps -= i.num_presses(Key::ArrowLeft) as i32 + i.num_presses(Key::ArrowDown) as i32;
                steps += 10 * i.num_presses(Key::PageUp) as i32;
                steps -= 10 * i.num_presses(Key::PageDown) as i32;
                if i.key_pressed(Key::Home) {
                    jump = Some(lo);
                }
                if i.key_pressed(Key::End) {
                    jump = Some(hi);
                }
            });
            if let Some(j) = jump {
                *value = j;
            } else if steps != 0 {
                *value = scale.step(*value, steps);
            }
        }
        let a11y_steps = ui.input(|i| {
            use egui::accesskit::Action;
            i.num_accesskit_action_requests(resp.id, Action::Increment) as i32
                - i.num_accesskit_action_requests(resp.id, Action::Decrement) as i32
        });
        if a11y_steps != 0 {
            *value = scale.step(*value, a11y_steps);
        }
    }
    if *value != before {
        resp.mark_changed();
    }
    let v = *value;
    let name = name.to_string();
    resp.widget_info(|| WidgetInfo::slider(enabled, f64::from(v), &name));
    // The range, the step and the actions read above, as egui's own slider declares
    // them: without a range UIA reports 0 to 0.
    resp.ctx.accesskit_node_builder(resp.id, |b| {
        use egui::accesskit::Action;
        let (lo, hi) = scale.ends();
        b.set_min_numeric_value(f64::from(lo));
        b.set_max_numeric_value(f64::from(hi));
        if let Scale::Linear { step, .. } | Scale::Log { step, .. } = scale {
            b.set_numeric_value_step(f64::from(*step));
        }
        if enabled && v < hi {
            b.add_action(Action::Increment);
        }
        if enabled && v > lo {
            b.add_action(Action::Decrement);
        }
    });
    follow_focus(&resp);

    if ui.is_rect_visible(rect) {
        // A range around zero fills from zero, so the sign reads at a glance.
        let (lo, hi) = scale.ends();
        let from = if lo < 0 && hi > 0 { scale.to_t(0) } else { 0.0 };
        let look = Look::of(ui, &resp, enabled);
        paint_slider(ui.painter(), t, rect, scale.to_t(v), from, look);
    }
    resp
}

/// `at` and `from` are positions 0..1 along the track; the fill runs between them.
/// Disabled: track and fill at 40 %, the knob opaque (see `dim`).
pub fn paint_slider(p: &Painter, t: &Tokens, rect: Rect, at: f32, from: f32, look: Look) {
    let e = look.enabled;
    let kr = theme::SLIDER_KNOB / 2.0;
    let half = theme::SLIDER_TRACK / 2.0;
    let cy = rect.center().y.round();
    let (l, r) = (rect.left() + kr, rect.right() - kr);
    let track = Rect::from_min_max(pos2(l - half, cy - half), pos2(r + half, cy + half));
    let radius = CornerRadius::same(2);
    p.rect_filled(track, radius, dim(t.fill_strong, e));
    let x = l + at.clamp(0.0, 1.0) * (r - l);
    let x0 = l + from * (r - l);
    let fill = Rect::from_min_max(pos2(x0.min(x) - half, cy - half), pos2(x0.max(x) + half, cy + half));
    if (x - x0).abs() > 0.5 {
        p.rect_filled(fill, radius, dim(t.accent_text, e));
    }
    let knob = Rect::from_center_size(pos2(x, cy), Vec2::splat(theme::SLIDER_KNOB));
    paint_knob(p, t, knob, e);
    if look.focus {
        p.circle_stroke(knob.center(), kr + theme::FOCUS_GAP + 1.0, Stroke::new(theme::FOCUS_WIDTH, t.accent_text));
    }
}

// ---------------------------------------------------------------------------
// Text and number fields

fn paint_field(p: &Painter, t: &Tokens, rect: Rect) {
    p.rect_filled(rect, CornerRadius::same(CONTROL_RADIUS), t.fill);
}

/// A number field: `fill`, right-aligned digits, the unit inside at the right, Up and
/// Down step by `step` (0: no stepping). Keeps the typed text in `buffer` while it
/// has focus; returns a number when editing ends (focus leaves or Enter) or a step
/// was taken.
pub struct NumberField<'a> {
    pub id: Id,
    pub value: u32,
    pub width: f32,
    pub name: &'a str,
    pub enabled: bool,
    pub unit: Option<&'a str>,
    pub step: u32,
    pub min: u32,
    pub max: u32,
}

impl NumberField<'_> {
    pub fn show(self, ui: &mut Ui, t: &Tokens, buffer: &mut Option<(Id, String)>) -> Option<u32> {
        let Self { id, value, width, name, enabled, unit, step, min, max } = self;
        // A range derived from device data may come in reversed.
        let (min, max) = (min.min(max), min.max(max));
        let (rect, _) = ui.allocate_exact_size(vec2(width, CONTROL_HEIGHT), Sense::hover());
        let editing = matches!(buffer, Some((bid, _)) if *bid == id);
        let mut text = if editing { buffer.as_ref().map(|(_, s)| s.clone()).unwrap_or_default() } else { value.to_string() };
        let look = Look { enabled, ..Look::REST };
        let p = painter_for(ui, &look);
        paint_field(&p, t, rect);
        let unit_g = unit.map(|u| p.layout_no_wrap(u.to_owned(), theme::body(), t.text_secondary));
        let unit_w = unit_g.as_ref().map_or(0.0, |g| g.size().x + 4.0);
        if let Some(g) = unit_g {
            let pos = pos2(rect.right() - 10.0 - g.size().x, centred(&g, rect.center()).y);
            p.galley(pos, g, t.text_secondary);
        }
        let inner = Rect::from_min_max(pos2(rect.left() + 10.0, rect.top()), pos2(rect.right() - 10.0 - unit_w, rect.bottom()));
        let color = if enabled { t.text_primary } else { t.text_secondary };
        let out = place(ui, inner, Layout::left_to_right(Align::Center), |ui| {
            if !enabled {
                ui.multiply_opacity(0.4);
            }
            egui::TextEdit::singleline(&mut text)
                .id(id)
                .frame(Frame::NONE)
                .font(theme::body())
                .text_color(color)
                .align(Align2::RIGHT_CENTER)
                .desired_width(inner.width())
                .min_size(vec2(inner.width(), CONTROL_HEIGHT))
                .char_limit(6)
                .interactive(enabled)
                .show(ui)
        });
        // The unit is only painted: say it with the name ("Espera (ms)"), unless the
        // name already says it ("DPI do estágio 1").
        let spoken = match unit {
            Some(u) if !name.contains(u) => format!("{name} ({u})"),
            _ => name.to_string(),
        };
        let resp = (*out.response).clone().accessible_name(spoken);
        let focused = resp.has_focus();
        focus_ring(ui, t, rect, f32::from(CONTROL_RADIUS), &resp);

        if focused {
            text.retain(|c| c.is_ascii_digit());
            let mut stepped = None;
            if step > 0 {
                // Up and Down belong to the field (and Left and Right to its caret),
                // not to focus movement.
                hold_arrows(ui, id, true, true);
                let (up, down) = ui.input(|i| (i.num_presses(Key::ArrowUp) as i64, i.num_presses(Key::ArrowDown) as i64));
                if up != down {
                    let now = i64::from(text.parse::<u32>().unwrap_or(value));
                    let next = (now + (up - down) * i64::from(step)).clamp(i64::from(min), i64::from(max)) as u32;
                    text = next.to_string();
                    stepped = Some(next);
                }
            }
            *buffer = Some((id, text));
            stepped
        } else if editing {
            *buffer = None;
            text.trim().parse::<u32>().ok()
        } else {
            None
        }
    }
}

/// A single-line text field: `fill`, no border, the focus ring instead. Returns the
/// response of the text edit; `text` changes as the user types.
#[allow(clippy::too_many_arguments)]
pub fn text_field(ui: &mut Ui, t: &Tokens, id: Id, text: &mut String, width: f32, name: &str, enabled: bool, hint: &str) -> Response {
    let (rect, _) = ui.allocate_exact_size(vec2(width, CONTROL_HEIGHT), Sense::hover());
    let look = Look { enabled, ..Look::REST };
    paint_field(&painter_for(ui, &look), t, rect);
    let inner = rect.shrink2(vec2(10.0, 0.0));
    let color = if enabled { t.text_primary } else { t.text_secondary };
    let out = place(ui, inner, Layout::left_to_right(Align::Center), |ui| {
        if !enabled {
            ui.multiply_opacity(0.4);
        }
        egui::TextEdit::singleline(text)
            .id(id)
            .frame(Frame::NONE)
            .font(theme::body())
            .text_color(color)
            .hint_text(egui::RichText::new(hint).color(t.text_secondary))
            .align(Align2::LEFT_CENTER)
            .desired_width(inner.width())
            .min_size(vec2(inner.width(), CONTROL_HEIGHT))
            .char_limit(64)
            .interactive(enabled)
            .show(ui)
    });
    let resp = (*out.response).clone().accessible_name(name);
    focus_ring(ui, t, rect, f32::from(CONTROL_RADIUS), &resp);
    resp
}

/// The centre of a field's leading glyph, and where its text starts, from its left
/// edge: the key search and the key capture fields share both.
pub const FIELD_GLYPH_X: f32 = 10.0 + theme::GLYPH / 2.0;
pub const FIELD_TEXT_X: f32 = 10.0 + theme::GLYPH + 8.0;

/// A search field: a text field with the magnifier before its text, as a search field
/// is drawn on the Mac, so it never reads like a name field or the capture field.
pub fn search_field(ui: &mut Ui, t: &Tokens, id: Id, text: &mut String, width: f32, name: &str, hint: &str) -> Response {
    let (rect, _) = ui.allocate_exact_size(vec2(width, CONTROL_HEIGHT), Sense::hover());
    let p = ui.painter();
    p.rect_filled(rect, CornerRadius::same(CONTROL_RADIUS), t.fill);
    icons::paint(p, pos2(rect.left() + FIELD_GLYPH_X, rect.center().y), theme::GLYPH, Icon::Search, t.text_secondary);
    let left = rect.left() + FIELD_TEXT_X;
    let inner = Rect::from_min_max(pos2(left.min(rect.right()), rect.top()), pos2((rect.right() - 10.0).max(left), rect.bottom()));
    let out = place(ui, inner, Layout::left_to_right(Align::Center), |ui| {
        egui::TextEdit::singleline(text)
            .id(id)
            .frame(Frame::NONE)
            .font(theme::body())
            .text_color(t.text_primary)
            .hint_text(egui::RichText::new(hint).color(t.text_secondary))
            .align(Align2::LEFT_CENTER)
            .desired_width(inner.width().max(1.0))
            .min_size(vec2(inner.width().max(1.0), CONTROL_HEIGHT))
            .char_limit(64)
            .show(ui)
    });
    let resp = (*out.response).clone().accessible_name(name);
    focus_ring(ui, t, rect, f32::from(CONTROL_RADIUS), &resp);
    resp
}

// ---------------------------------------------------------------------------
// Sheets

/// What a sheet reports besides its content.
pub struct DialogResponse {
    /// Esc was pressed while this sheet was on top (and no menu was open in it).
    pub escape: bool,
    /// The dimmed window behind it was clicked.
    pub outside: bool,
}

/// A sheet over a scrim: the rest of the window takes no input while it is open. Its
/// top edge sits `SHEET_TOP` below the window top when it fits (so it does not jump
/// when its height changes), otherwise it is centred and scrolls inside. It fades in
/// and rises 8 px. The caller decides what Esc and a click outside do. `title` names
/// the sheet for the screen reader (the caller still draws it, with `sheet_title`).
pub fn dialog<R>(ctx: &egui::Context, t: &Tokens, id: &str, title: &str, width: f32, add: impl FnOnce(&mut Ui) -> R) -> DialogResponse {
    let mid = Id::NULL.with(("dialog", id));
    let a = motion::appear(ctx, mid.with("appear"), motion::STANDARD);
    let screen = ctx.content_rect();
    let pad = f32::from(theme::SHEET_PAD);
    let height_id = mid.with("height");
    let last_h = ctx.data(|d| d.get_temp::<f32>(height_id));
    let fits = last_h.is_none_or(|h| theme::SHEET_TOP + h + 16.0 <= screen.height());
    let area = egui::Modal::default_area(mid).fade_in(false).accessible_name(title);
    let area = if fits { area.anchor(Align2::CENTER_TOP, vec2(0.0, theme::SHEET_TOP)) } else { area };
    let max_body = (screen.height() - 32.0 - 2.0 * pad).max(120.0);
    // What `sheet_buttons` needs to know while the content is laid out. The top modal
    // is egui's from the last pass; with none, a sheet that just opened is on top.
    let layer = area.layer();
    let opening = appears_now(ctx, mid.with("seen"));
    // Moving into or out of the inner scroll area gives the content new ids, so the
    // focus given at opening can be lost (a tall sheet's first pass always fits, as its
    // height is not known yet). Give it again only if it was: within a few passes of
    // the move, while nothing has the focus. A field with its own id keeps it.
    let fits_id = mid.with("fits");
    let relaid_id = mid.with("relaid");
    let pass_nr = ctx.cumulative_pass_nr();
    if ctx.data(|d| d.get_temp::<bool>(fits_id)).is_some_and(|f| f != fits) {
        ctx.data_mut(|d| d.insert_temp(relaid_id, pass_nr));
    }
    ctx.data_mut(|d| d.insert_temp(fits_id, fits));
    let lost = ctx.data(|d| d.get_temp::<u64>(relaid_id)).is_some_and(|p| pass_nr <= p + 3) && ctx.memory(|m| m.focused()).is_none();
    if lost {
        ctx.data_mut(|d| d.remove::<u64>(relaid_id));
    }
    // A new step of the sheet (`dialog_step`) opens like the sheet itself.
    let step = ctx.data(|d| d.get_temp::<u64>(mid.with("step")));
    let stepped = step.is_some() && ctx.data(|d| d.get_temp::<u64>(mid.with("step-seen"))).is_some_and(|s| Some(s) != step);
    if let Some(s) = step {
        ctx.data_mut(|d| d.insert_temp(mid.with("step-seen"), s));
    }
    let pass = SheetPass { opening: opening || lost || stepped, on_top: ctx.memory(|m| m.top_modal_layer()).is_none_or(|l| l == layer) };
    ctx.data_mut(|d| d.insert_temp(sheet_pass_id(), pass));
    let resp = egui::Modal::new(mid)
        .area(area)
        .frame(Frame::NONE)
        .backdrop_color(t.scrim.gamma_multiply(a))
        .show(ctx, |ui| {
            ui.multiply_opacity(a);
            // The rise is visual only: moving the area itself would resize it each frame.
            let rise = egui::emath::TSTransform::from_translation(vec2(0.0, 8.0 * (1.0 - a)));
            ui.with_visual_transform(rise, |ui| sheet_body(ui, t, width, fits, max_body, add)).inner
        });
    ctx.data_mut(|d| {
        d.remove::<SheetPass>(sheet_pass_id());
        d.insert_temp(height_id, resp.inner);
    });
    let escape =
        resp.is_top_modal && !resp.any_popup_open && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Escape));
    DialogResponse { escape, outside: resp.backdrop_response.clicked() }
}

/// Name the step a sheet shows, before its `dialog` call: in the pass the step
/// changes, the sheet counts as opening, so the step's default button takes the focus
/// (the pairing sheet's stages, whose buttons come and go).
pub fn dialog_step(ctx: &egui::Context, id: &str, step: u64) {
    ctx.data_mut(|d| d.insert_temp(Id::NULL.with(("dialog", id)).with("step"), step));
}

/// The sheet's card with its layered shadow; returns its height. `width` is the outer
/// width (the SHEET_*_WIDTH constants), padding included.
fn sheet_body<R>(ui: &mut Ui, t: &Tokens, width: f32, fits: bool, max_body: f32, add: impl FnOnce(&mut Ui) -> R) -> f32 {
    let shadow = ui.painter().add(Shape::Noop);
    let radius = CornerRadius::same(theme::SHEET_RADIUS);
    let frame = Frame::new().fill(t.card).stroke(t.edge()).corner_radius(radius).inner_margin(Margin::same(theme::SHEET_PAD));
    let width = width - 2.0 * f32::from(theme::SHEET_PAD);
    let shown = frame.show(ui, |ui| {
        ui.set_width(width);
        ui.spacing_mut().item_spacing.y = 8.0;
        if fits {
            add(ui);
        } else {
            // Taller than the window: the sheet scrolls inside.
            ScrollArea::vertical().id_salt("sheet").max_height(max_body).auto_shrink([false, true]).show(ui, |ui| {
                ui.set_width(width);
                add(ui)
            });
        }
    });
    let rect = shown.response.rect;
    let shapes: Vec<Shape> = theme::shadows(t, Elevation::Sheet).iter().map(|s| s.as_shape(rect, radius).into()).collect();
    ui.painter().set(shadow, Shape::Vec(shapes));
    rect.height()
}

/// A sheet's title.
pub fn sheet_title(ui: &mut Ui, t: &Tokens, text: &str) -> Response {
    label(ui, text, theme::sheet_title(), t.text_primary)
}

/// The pass of the sheet whose content is being laid out.
#[derive(Clone, Copy)]
struct SheetPass {
    /// The sheet's first pass since it opened.
    opening: bool,
    /// It is the topmost sheet: keys like Enter are its own.
    on_top: bool,
}

fn sheet_pass_id() -> Id {
    Id::NULL.with("rvt-sheet-pass")
}

/// True in the first pass `id` is seen after a pass without it.
fn appears_now(ctx: &egui::Context, id: Id) -> bool {
    let pass = ctx.cumulative_pass_nr();
    let last = ctx.data(|d| d.get_temp::<u64>(id));
    ctx.data_mut(|d| d.insert_temp(id, pass));
    last.is_none_or(|p| p + 1 < pass)
}

/// Inside a sheet's content: this is the sheet's first pass, the moment to give a
/// field or a button the focus.
pub fn sheet_opening(ui: &Ui) -> bool {
    ui.ctx().data(|d| d.get_temp::<SheetPass>(sheet_pass_id())).is_some_and(|s| s.opening)
}

/// One button of `sheet_buttons`.
pub struct SheetButton<'a> {
    pub text: &'a str,
    pub kind: Kind,
    pub enabled: bool,
}

/// The buttons along the bottom of a sheet: right-aligned, 34 px tall, 8 apart, and
/// given left to right as they appear (Cancel first, the confirming button last), so
/// Tab follows the screen. `default` has the focus when the sheet opens: Cancel on
/// destructive sheets and the pairing sheet. With `enter`, Enter answers it wherever
/// the focus is, so Enter never confirms a destructive sheet (Space still presses the
/// focused button). Returns the button clicked.
pub fn sheet_buttons(ui: &mut Ui, t: &Tokens, buttons: &[SheetButton], default: Option<usize>, enter: bool) -> Option<usize> {
    let pass = ui.ctx().data(|d| d.get_temp::<SheetPass>(sheet_pass_id()));
    let mut clicked = None;
    // Taken before the buttons exist, so the focused one never sees it as well. Not in
    // the opening pass: the Enter that pressed the page's button is still in its input.
    if enter
        && default.is_some()
        && pass.is_some_and(|p| p.on_top && !p.opening)
        && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Enter))
    {
        clicked = default;
    }
    ui.add_space(12.0);
    let h = theme::CONTROL_HEIGHT_LARGE;
    let gap = theme::SHEET_BUTTON_GAP;
    let total: f32 = buttons.iter().map(|b| button_width(ui, b.text, b.kind, None)).sum::<f32>() + gap * buttons.len().saturating_sub(1) as f32;
    let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), h), Sense::hover());
    let r = Rect::from_min_max(pos2((row.right() - total).max(row.left()), row.top()), row.max);
    let opening = pass.is_some_and(|p| p.opening);
    place(ui, r, Layout::left_to_right(Align::Center), |ui| {
        ui.spacing_mut().item_spacing.x = gap;
        ui.spacing_mut().interact_size.y = h;
        for (i, b) in buttons.iter().enumerate() {
            let resp = button(ui, t, b.text, b.kind, b.enabled);
            if opening && default == Some(i) {
                resp.request_focus();
            }
            if resp.clicked() {
                clicked = Some(i);
            }
        }
    });
    clicked
}

/// The dot that marks something changed and not yet applied.
pub fn pending_dot(ui: &Ui, t: &Tokens, at: Pos2) {
    paint_pending_dot(ui.painter(), at, t.accent_text);
}

pub fn paint_pending_dot(p: &Painter, at: Pos2, color: Color32) {
    p.circle_filled(at, theme::PENDING_DOT / 2.0, color);
}

// ---------------------------------------------------------------------------
// Page title, groups and rows

/// The large title and its one-line description, then the gap to the first group.
/// Both start at the row text's edge, like the section headers and footers, so the
/// page reads as one column.
pub fn title_block(ui: &mut Ui, t: &Tokens, title: &str, description: Option<&str>) {
    let s = ui.spacing().item_spacing.y;
    ui.spacing_mut().item_spacing.y = 0.0;
    inset_line(ui, title, theme::large_title(), t.text_primary, "title-block");
    if let Some(d) = description {
        ui.add_space(theme::TITLE_DESCRIPTION_GAP);
        inset_line(ui, d, theme::body(), t.text_secondary, "title-description");
    }
    ui.add_space(theme::TITLE_GAP);
    ui.spacing_mut().item_spacing.y = s;
}

/// Text across the column, `ROW_PAD_X` in from both edges (read by AT).
fn inset_line(ui: &mut Ui, text: &str, font: FontId, color: Color32, salt: &str) {
    let width = ui.available_width();
    let g = galley(ui, text, font, color, (width - 2.0 * theme::ROW_PAD_X).max(1.0));
    let (rect, _) = ui.allocate_exact_size(vec2(width, g.size().y), Sense::hover());
    let r = Rect::from_min_size(pos2(rect.left() + theme::ROW_PAD_X, rect.top()), g.size());
    paint_label(ui, r, g, color, salt);
}

/// A section header above a card, aligned with the row text.
pub fn section_header(ui: &mut Ui, t: &Tokens, text: &str) {
    section_header_with(ui, t, text, None);
}

/// A section header with a trailing icon button (refresh the receiver, say).
/// Returns the button's response.
pub fn section_header_with(ui: &mut Ui, t: &Tokens, text: &str, action: Option<(Icon, &str, bool)>) -> Option<Response> {
    const TEXT_H: f32 = 18.0;
    let width = ui.available_width();
    let h = if action.is_some() { theme::ICON_BUTTON } else { TEXT_H };
    // The button overhangs into the gap above, so the text and the card below sit
    // where a plain header puts them.
    ui.add_space(-(h - TEXT_H) / 2.0);
    let (rect, _) = ui.allocate_exact_size(vec2(width, h), Sense::hover());
    let g = galley(ui, text, theme::section(), t.text_secondary, width - 2.0 * theme::ROW_PAD_X - 36.0);
    // Text and button share one centre line.
    let pos = pos2(rect.left() + theme::ROW_PAD_X, (rect.center().y - g.size().y / 2.0).round());
    paint_label(ui, Rect::from_min_size(pos, g.size()), g, t.text_secondary, text);
    let resp = action.map(|(icon, a11y, enabled)| {
        let r = Rect::from_center_size(
            pos2(rect.right() - theme::ROW_PAD_X + 6.0 - theme::ICON_BUTTON / 2.0, rect.center().y),
            Vec2::splat(theme::ICON_BUTTON),
        );
        place(ui, r, Layout::left_to_right(Align::Center), |ui| icon_button(ui, t, icon, a11y, enabled))
    });
    // The taller header keeps the text the usual 8 px above the card.
    ui.add_space(theme::HEADER_GAP - (h - TEXT_H) / 2.0);
    resp
}

/// The footnote under a card, aligned with the row text.
pub fn section_footer(ui: &mut Ui, t: &Tokens, text: &str) {
    ui.add_space(theme::FOOTER_GAP);
    footer_line(ui, t, text, theme::footnote(), false);
}

/// A footer that ends with a path in `mono` on a line of its own (where preferences or
/// backups are kept). The path wraps anywhere when it is longer than the column.
pub fn section_footer_path(ui: &mut Ui, t: &Tokens, text: &str, path: &str) {
    ui.add_space(theme::FOOTER_GAP);
    footer_line(ui, t, text, theme::footnote(), false);
    ui.add_space(2.0);
    footer_line(ui, t, path, theme::mono(), true);
}

fn footer_line(ui: &mut Ui, t: &Tokens, text: &str, font: FontId, anywhere: bool) {
    let width = (ui.available_width() - 2.0 * theme::ROW_PAD_X).max(1.0);
    let mut job = LayoutJob::single_section(text.to_owned(), TextFormat::simple(font, t.text_secondary));
    job.wrap = TextWrapping { max_width: width, break_anywhere: anywhere, ..Default::default() };
    let g = ui.painter().layout_job(job);
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), g.size().y), Sense::hover());
    let r = Rect::from_min_size(pos2(rect.left() + theme::ROW_PAD_X, rect.top()), g.size());
    paint_label(ui, r, g, t.text_secondary, &format!("footer-{text}"));
}

/// Header, card and footer; `add` fills the card with `Group` rows. Leave
/// `GROUP_GAP` between groups.
pub fn group<R>(ui: &mut Ui, t: &Tokens, header: Option<&str>, footer: Option<&str>, add: impl FnOnce(&mut Ui, &mut Group) -> R) -> R {
    let s = ui.spacing().item_spacing.y;
    ui.spacing_mut().item_spacing.y = 0.0;
    if let Some(h) = header {
        section_header(ui, t, h);
    }
    let r = card_group(ui, t, add);
    if let Some(f) = footer {
        section_footer(ui, t, f);
    }
    ui.spacing_mut().item_spacing.y = s;
    r
}

/// Just the card of a group, for headers with an action or custom footers.
pub fn card_group<R>(ui: &mut Ui, t: &Tokens, add: impl FnOnce(&mut Ui, &mut Group) -> R) -> R {
    let card = ui.painter().add(Shape::Noop);
    let width = ui.available_width();
    let mut g = Group { t: *t, rows: Vec::new(), label_x: None };
    let shown = ui.scope(|ui| {
        ui.set_width(width);
        ui.spacing_mut().item_spacing = Vec2::ZERO;
        add(ui, &mut g)
    });
    let rect = shown.response.rect;
    let radius = theme::CARD_RADIUS;
    ui.painter().set(card, Shape::rect_filled(rect, CornerRadius::same(radius), t.card));
    let last = g.rows.len().saturating_sub(1);
    for (i, row) in g.rows.iter().enumerate() {
        let (Some(idx), Some(look)) = (row.fill, row.look) else { continue };
        let top = if i == 0 { radius } else { 0 };
        let bottom = if i == last { radius } else { 0 };
        let corners = CornerRadius { nw: top, ne: top, sw: bottom, se: bottom };
        let fill = look.fill(Color32::TRANSPARENT, t.row_hover, t.row_pressed);
        ui.painter().set(idx, Shape::rect_filled(row.rect, corners, fill));
        if look.focus {
            let ring = Shape::rect_stroke(row.rect, corners, Stroke::new(theme::FOCUS_WIDTH, t.accent_text), StrokeKind::Inside);
            ui.painter().set(idx, Shape::Vec(vec![Shape::rect_filled(row.rect, corners, fill), ring]));
        }
    }
    shown.inner
}

/// A small rounded square with a glyph or a number: a row's leading element, the
/// sidebar tiles, the device tile.
#[derive(Clone, Copy, Debug)]
pub struct Tile<'a> {
    pub content: TileContent<'a>,
    pub fill: Color32,
    pub fg: Color32,
    pub size: f32,
}

#[derive(Clone, Copy, Debug)]
pub enum TileContent<'a> {
    Icon(Icon),
    Text(&'a str),
}

impl<'a> Tile<'a> {
    /// `fill` with a secondary glyph or number (macro slots, event kinds, profiles).
    pub fn neutral(t: &Tokens, content: TileContent<'a>, size: f32) -> Self {
        Tile { content, fill: t.fill, fg: t.text_secondary, size }
    }

    /// A white (`on_accent`) glyph or number on a solid colour.
    pub fn solid(t: &Tokens, content: TileContent<'a>, color: Color32, size: f32) -> Self {
        Tile { content, fill: color, fg: t.on_accent, size }
    }

    /// The glyph in a tone's colour on its tint (the pairing sheet's warning tile).
    pub fn tone(t: &Tokens, content: TileContent<'a>, tone: Tone, size: f32) -> Self {
        Tile { content, fill: tone.background(t), fg: tone.color(t), size }
    }
}

pub fn paint_tile(p: &Painter, rect: Rect, tile: &Tile, outline: Option<Stroke>) {
    let small = tile.size <= theme::SIDEBAR_TILE;
    let radius = if small { CornerRadius::same(theme::SIDEBAR_TILE_RADIUS) } else { CornerRadius::from((tile.size * 0.25).round()) };
    p.rect_filled(rect, radius, tile.fill);
    if let Some(s) = outline {
        p.rect_stroke(rect, radius, s, StrokeKind::Inside);
    }
    match tile.content {
        TileContent::Icon(icon) => {
            let glyph = if small { theme::SIDEBAR_GLYPH } else { (tile.size * 0.6).round() };
            icons::paint(p, rect.center(), glyph, icon, tile.fg);
        }
        TileContent::Text(text) => {
            let font = if tile.size <= 28.0 { theme::caption() } else { theme::semibold((tile.size * 0.42).round()) };
            // Numerals are cap height: centring the line box (room for descenders)
            // leaves them high, so they move down by about 6 % of the size.
            let drop = (font.size * 0.06).round();
            let g = p.layout_no_wrap(text.to_owned(), font, tile.fg);
            p.galley(centred(&g, rect.center()) + vec2(0.0, drop), g, tile.fg);
        }
    }
}

pub fn tile(ui: &mut Ui, tile: &Tile) -> Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(tile.size), Sense::hover());
    paint_tile(ui.painter(), rect, tile, None);
    resp
}

/// Options shared by the row kinds.
#[derive(Clone, Copy, Debug, Default)]
pub struct RowOpts<'a> {
    /// One short line under the label.
    pub sub: Option<&'a str>,
    pub lead: Option<Tile<'a>>,
    /// The row differs from the mouse: the dot after the label, and this spoken note.
    pub pending: Option<&'a str>,
    pub disabled: bool,
    /// A value in a colour other than secondary (a broken rule in `danger`).
    pub value_color: Option<Color32>,
    /// A glyph before the value.
    pub value_icon: Option<(Icon, Color32)>,
    /// The value in `mono` (addresses, ids).
    pub mono: bool,
}

/// One control at the right of a `Group::trailing` row.
#[derive(Clone, Copy, Debug)]
pub enum Trailing<'a> {
    Button { text: &'a str, a11y: &'a str, kind: Kind, enabled: bool },
    /// An icon button; its tooltip is the spoken name. `danger`: the glyph turns
    /// `danger` on hover (delete, remove).
    Icon { icon: Icon, a11y: &'a str, danger: bool, enabled: bool },
}

struct RowRecord {
    rect: Rect,
    /// Where a clickable row's hover fill goes, painted when the group knows which
    /// row is first and last.
    fill: Option<egui::layers::ShapeIdx>,
    look: Option<Look>,
}

/// The rows of one card: separators between them (none above the first or below
/// the last), and hover fills that follow the card's corners.
pub struct Group {
    t: Tokens,
    rows: Vec<RowRecord>,
    /// The previous row's label edge, where the next separator starts.
    label_x: Option<f32>,
}

impl Group {
    /// Reserve a row of `height`: separator above it, a fill slot if `sense` clicks.
    fn begin(&mut self, ui: &mut Ui, height: f32, label_x: f32, sense: Sense) -> (Rect, Response) {
        let width = ui.available_width();
        let top = ui.cursor().top();
        if let Some(x) = self.label_x {
            let left = ui.cursor().left() + x;
            ui.painter().hline(left..=ui.cursor().left() + width, top + 0.5, self.t.hairline());
        }
        let fill = sense.senses_click().then(|| ui.painter().add(Shape::Noop));
        let (rect, resp) = ui.allocate_exact_size(vec2(width, height.round()), sense);
        self.label_x = Some(label_x);
        self.rows.push(RowRecord { rect, fill, look: None });
        (rect, resp)
    }

    fn set_look(&mut self, look: Look) {
        if let Some(r) = self.rows.last_mut() {
            r.look = Some(look);
        }
    }

    fn lead_width(opts: &RowOpts) -> f32 {
        opts.lead.map_or(0.0, |l| l.size + theme::ROW_LEAD_GAP)
    }

    /// Paint the lead, the label (with the pending dot) and the sub-label; returns the
    /// label's left edge.
    fn paint_text(ui: &mut Ui, t: &Tokens, rect: Rect, label: &str, label_w: f32, opts: &RowOpts, color: Color32) {
        let x0 = rect.left() + theme::ROW_PAD_X;
        if let Some(tile) = &opts.lead {
            let r = Rect::from_center_size(pos2(x0 + tile.size / 2.0, rect.center().y), Vec2::splat(tile.size));
            paint_tile(ui.painter(), r, tile, None);
        }
        let x = x0 + Self::lead_width(opts);
        let dot_room = if opts.pending.is_some() { theme::PENDING_DOT + 6.0 } else { 0.0 };
        let g = galley(ui, label, theme::body(), color, (label_w - dot_room).max(40.0));
        let gs = opts.sub.map(|s| galley(ui, s, theme::footnote(), t.text_secondary, label_w));
        let text_h = g.size().y + gs.as_ref().map_or(0.0, |s| s.size().y + 1.0);
        let top = (rect.center().y - text_h / 2.0).round();
        let name_rect = Rect::from_min_size(pos2(x, top), g.size());
        let first = g.rows.first().map_or((g.size().x, g.size().y), |r| (r.size.x, r.size.y));
        let name_h = g.size().y;
        match opts.pending {
            Some(note) => {
                paint_label_spoken(ui, name_rect, g, color, label, &format!("{label} ({note})"));
                pending_dot(ui, t, pos2(x + first.0 + 6.0 + theme::PENDING_DOT / 2.0, top + first.1 / 2.0));
            }
            None => {
                paint_label(ui, name_rect, g, color, label);
            }
        }
        if let Some(gs) = gs {
            let r = Rect::from_min_size(pos2(x, top + name_h + 1.0), gs.size());
            paint_label(ui, r, gs, t.text_secondary, &format!("{label}-sub"));
        }
    }

    fn row_height(ui: &Ui, label: &str, label_w: f32, opts: &RowOpts) -> f32 {
        let lines = galley(ui, label, theme::body(), Color32::PLACEHOLDER, label_w).size().y
            + opts.sub.map_or(0.0, |s| galley(ui, s, theme::footnote(), Color32::PLACEHOLDER, label_w).size().y + 1.0);
        let pad = if opts.sub.is_some() { theme::ROW_PAD_Y } else { 12.0 };
        (lines + 2.0 * pad).max(theme::ROW_MIN_HEIGHT)
    }

    /// Paint a value at the right edge `right`, vertically centred; returns its width.
    fn paint_value(ui: &Ui, t: &Tokens, rect: Rect, right: f32, value: &str, max_w: f32, opts: &RowOpts) -> f32 {
        let font = if opts.mono { theme::mono() } else { theme::body() };
        let color = opts.value_color.unwrap_or(t.text_secondary);
        let g = galley_clamped(ui, value, font, color, max_w.max(24.0), 1);
        let w = g.size().x;
        let pos = pos2(right - w, centred(&g, rect.center()).y);
        ui.painter().galley(pos, g, color);
        let mut used = w;
        if let Some((icon, c)) = opts.value_icon {
            icons::paint(ui.painter(), pos2(right - w - 6.0 - theme::GLYPH / 2.0, rect.center().y), theme::GLYPH, icon, c);
            used += theme::GLYPH + 6.0;
        }
        used
    }

    /// Label and a secondary value.
    pub fn value(&mut self, ui: &mut Ui, label: &str, value: &str, opts: RowOpts) -> Response {
        let t = self.t;
        let width = ui.available_width();
        let inner = width - 2.0 * theme::ROW_PAD_X - Self::lead_width(&opts);
        let value_w = text_width(ui, value, if opts.mono { theme::mono() } else { theme::body() }).min(inner * 0.6);
        let label_w = (inner - value_w - theme::ROW_GAP).max(80.0);
        let h = Self::row_height(ui, label, label_w, &opts);
        let (rect, resp) = self.begin(ui, h, theme::ROW_PAD_X + Self::lead_width(&opts), Sense::hover());
        let spoken = format!("{label}: {value}");
        resp.widget_info(|| WidgetInfo::labeled(Role::Label, true, &spoken));
        Self::paint_text(ui, &t, rect, label, label_w, &opts, t.text_primary);
        Self::paint_value(ui, &t, rect, rect.right() - theme::ROW_PAD_X, value, inner - label_w - theme::ROW_GAP, &opts);
        resp
    }

    /// Label at the left, a control of `control_w` at the right.
    pub fn control<R>(&mut self, ui: &mut Ui, label: &str, control_w: f32, opts: RowOpts, add: impl FnOnce(&mut Ui) -> R) -> R {
        let t = self.t;
        let width = ui.available_width();
        let inner = width - 2.0 * theme::ROW_PAD_X - Self::lead_width(&opts);
        let label_w = (inner - control_w - theme::ROW_GAP).max(80.0);
        let h = Self::row_height(ui, label, label_w, &opts);
        let (rect, _) = self.begin(ui, h, theme::ROW_PAD_X + Self::lead_width(&opts), Sense::hover());
        let color = if opts.disabled { t.text_tertiary } else { t.text_primary };
        Self::paint_text(ui, &t, rect, label, label_w, &opts, color);
        let ctrl = Rect::from_min_max(pos2(rect.right() - theme::ROW_PAD_X - control_w, rect.top()), pos2(rect.right() - theme::ROW_PAD_X, rect.bottom()));
        place(ui, ctrl, Layout::right_to_left(Align::Center), add)
    }

    /// Label, value and chevron; the whole row is one button.
    pub fn disclosure(&mut self, ui: &mut Ui, label: &str, value: &str, opts: RowOpts) -> Response {
        let t = self.t;
        let enabled = !opts.disabled;
        let width = ui.available_width();
        let chevron = 14.0 + 8.0;
        let inner = width - 2.0 * theme::ROW_PAD_X - Self::lead_width(&opts) - chevron;
        let value_w = text_width(ui, value, theme::body()).min(inner * 0.55);
        let label_w = (inner - value_w - theme::ROW_GAP).max(80.0);
        let h = Self::row_height(ui, label, label_w, &opts);
        let (rect, resp) = self.begin(ui, h, theme::ROW_PAD_X + Self::lead_width(&opts), sense(enabled));
        let spoken = format!("{label}: {value}");
        resp.widget_info(|| WidgetInfo::labeled(Role::Button, enabled, &spoken));
        let look = Look::of(ui, &resp, enabled);
        self.set_look(look);
        let color = if enabled { t.text_primary } else { t.text_tertiary };
        Self::paint_text(ui, &t, rect, label, label_w, &opts, color);
        let right = rect.right() - theme::ROW_PAD_X;
        icons::paint(ui.painter(), pos2(right - 7.0, rect.center().y), 14.0, Icon::ChevronRight, t.text_tertiary);
        Self::paint_value(ui, &t, rect, right - chevron, value, inner - label_w - theme::ROW_GAP, &opts);
        resp
    }

    /// The label is the action, in accent text (danger when destructive), with an
    /// optional leading glyph.
    pub fn action(&mut self, ui: &mut Ui, label: &str, icon: Option<Icon>, destructive: bool, enabled: bool) -> Response {
        let t = self.t;
        let lead = if icon.is_some() { theme::GLYPH + 10.0 } else { 0.0 };
        let (rect, resp) = self.begin(ui, theme::ROW_MIN_HEIGHT, theme::ROW_PAD_X + lead, sense(enabled));
        let name = label.to_string();
        resp.widget_info(|| WidgetInfo::labeled(Role::Button, enabled, &name));
        let look = Look::of(ui, &resp, enabled);
        self.set_look(look);
        let p = painter_for(ui, &look);
        let color = if destructive { t.danger } else { t.accent_text };
        let x = rect.left() + theme::ROW_PAD_X;
        if let Some(icon) = icon {
            icons::paint(&p, pos2(x + theme::GLYPH / 2.0, rect.center().y), theme::GLYPH, icon, color);
        }
        let g = p.layout(label.to_owned(), theme::body(), color, rect.width() - 2.0 * theme::ROW_PAD_X - lead);
        p.galley(pos2(x + lead, centred(&g, rect.center()).y), g, color);
        resp
    }

    /// `action` under rows that lead with a tile `lead` wide ("Novo perfil" under the
    /// profiles): the glyph centred in the tile's column, the label on the rows' text
    /// edge, so the list keeps one left edge.
    pub fn action_in_column(&mut self, ui: &mut Ui, label: &str, icon: Icon, lead: f32, enabled: bool) -> Response {
        let t = self.t;
        let label_x = theme::ROW_PAD_X + lead + theme::ROW_LEAD_GAP;
        let (rect, resp) = self.begin(ui, theme::ROW_MIN_HEIGHT, label_x, sense(enabled));
        let name = label.to_string();
        resp.widget_info(|| WidgetInfo::labeled(Role::Button, enabled, &name));
        let look = Look::of(ui, &resp, enabled);
        self.set_look(look);
        let p = painter_for(ui, &look);
        let color = t.accent_text;
        icons::paint(&p, pos2(rect.left() + theme::ROW_PAD_X + lead / 2.0, rect.center().y), theme::GLYPH, icon, color);
        let g = p.layout(label.to_owned(), theme::body(), color, (rect.width() - label_x - theme::ROW_PAD_X).max(1.0));
        p.galley(pos2(rect.left() + label_x, centred(&g, rect.center()).y), g, color);
        resp
    }

    /// One choice of several: label, optional trailing caption, a checkmark when
    /// chosen. Role radio button.
    pub fn selection(&mut self, ui: &mut Ui, label: &str, caption: Option<&str>, chosen: bool, enabled: bool) -> Response {
        self.selection_with(ui, label, caption, None, chosen, enabled, RowOpts { disabled: !enabled, ..Default::default() })
    }

    /// `selection` with row options: `pending` (the dot and its spoken note after the
    /// label) and `disabled` (a choice that is unavailable; its label dims as when
    /// `enabled` is false). `spoken` replaces the caption in the spoken name when the
    /// short visible one needs words around it.
    #[allow(clippy::too_many_arguments)]
    pub fn selection_with(&mut self, ui: &mut Ui, label: &str, caption: Option<&str>, spoken: Option<&str>, chosen: bool, enabled: bool, opts: RowOpts) -> Response {
        let t = self.t;
        let width = ui.available_width();
        let check = theme::GLYPH + 8.0;
        let cap_w = caption.map_or(0.0, |c| text_width(ui, c, theme::footnote()) + theme::ROW_GAP);
        let label_w = (width - 2.0 * theme::ROW_PAD_X - check - cap_w).max(80.0);
        let h = Self::row_height(ui, label, label_w, &opts);
        let (rect, resp) = self.begin(ui, h, theme::ROW_PAD_X, sense(enabled));
        let spoken = match spoken.or(caption) {
            Some(c) => format!("{label}. {c}"),
            None => label.to_string(),
        };
        resp.widget_info(|| WidgetInfo::selected(Role::RadioButton, enabled, chosen, &spoken));
        let look = Look::of(ui, &resp, enabled);
        self.set_look(look);
        // An inert row reads tertiary, unavailable or waiting while the mouse is busy,
        // as every row label of the page does then (`control`).
        let color = if opts.disabled || !enabled { t.text_tertiary } else { t.text_primary };
        Self::paint_text(ui, &t, rect, label, label_w, &opts, color);
        let right = rect.right() - theme::ROW_PAD_X;
        if chosen {
            icons::paint(ui.painter(), pos2(right - theme::GLYPH / 2.0, rect.center().y), theme::GLYPH, Icon::Check, dim(t.accent_text, enabled));
        }
        if let Some(c) = caption {
            // The reason a choice is unavailable must stay readable: secondary, not tertiary.
            let g = galley(ui, c, theme::footnote(), t.text_secondary, f32::INFINITY);
            // Flush right, in the page's value column, unless the checkmark is there.
            let end = if chosen { right - check } else { right };
            let pos = pos2(end - g.size().x, centred(&g, rect.center()).y);
            ui.painter().galley(pos, g, t.text_secondary);
        }
        resp
    }

    /// A switch named by its label (and sub-label). Returns the switch's response.
    pub fn switch(&mut self, ui: &mut Ui, label: &str, on: &mut bool, opts: RowOpts, enabled: bool) -> Response {
        let t = self.t;
        // The label dims with the switch while it is inert, as a slider's does.
        let opts = RowOpts { disabled: opts.disabled || !enabled, ..opts };
        self.control(ui, label, theme::SWITCH_SIZE.x, opts, |ui| switch(ui, &t, on, label, enabled))
    }

    /// Label, a `ROW_SLIDER_W` slider named by the label, and `shown` (the value in
    /// words, "0,7 mm") right-aligned in `ROW_VALUE_W` after it. `value` changes live.
    #[allow(clippy::too_many_arguments)]
    pub fn slider(&mut self, ui: &mut Ui, label: &str, value: &mut i32, scale: &Scale, shown: &str, opts: RowOpts, enabled: bool) -> Response {
        let t = self.t;
        let width = theme::ROW_SLIDER_W + theme::ROW_GAP + theme::ROW_VALUE_W;
        // The label dims with the value and the knob while the slider is inert, as
        // every inert row's label does (`control`).
        let opts = RowOpts { disabled: opts.disabled || !enabled, ..opts };
        self.control(ui, label, width, opts, |ui| {
            // Right to left: the value first.
            let (r, _) = ui.allocate_exact_size(vec2(theme::ROW_VALUE_W, CONTROL_HEIGHT), Sense::hover());
            let color = if enabled { t.text_secondary } else { t.text_tertiary };
            let g = galley_clamped(ui, shown, theme::body(), color, theme::ROW_VALUE_W, 1);
            let at = Rect::from_min_size(pos2(r.right() - g.size().x, centred(&g, r.center()).y), g.size());
            paint_label(ui, at, g, color, &format!("{label}-value"));
            ui.add_space(theme::ROW_GAP);
            let resp = slider(ui, &t, value, scale, theme::ROW_SLIDER_W, label, enabled);
            // Spoken as shown, with its unit and decimal ("0,7 mm"), not the raw number.
            let shown = shown.to_string();
            resp.ctx.accesskit_node_builder(resp.id, |b| b.set_value(shown));
            resp
        })
    }

    /// Two lines: the label with `value` (the current choice in words) at the right,
    /// then a segmented control across the row (the polling rate's seven rates). The
    /// control is named by the label and spoken with `unit` ("{} Hz") and, with no
    /// segment chosen, with `value`. Returns the index chosen.
    #[allow(clippy::too_many_arguments)]
    pub fn segmented(
        &mut self,
        ui: &mut Ui,
        salt: &str,
        label: &str,
        value: &str,
        unit: Option<&str>,
        options: &[String],
        enabled: &[bool],
        selected: Option<usize>,
        opts: RowOpts,
    ) -> Option<usize> {
        let t = self.t;
        let (rect, _) = self.begin(ui, theme::SEGMENTED_ROW_HEIGHT, theme::ROW_PAD_X, Sense::hover());
        let inner = (rect.width() - 2.0 * theme::ROW_PAD_X).max(1.0);
        let value_w = text_width(ui, value, theme::body()).min(inner * 0.5);
        let label_w = (inner - value_w - theme::ROW_GAP).max(40.0);
        let line = Rect::from_min_size(rect.min, vec2(rect.width(), 40.0));
        // The label dims with the track while no segment can be chosen, as an inert
        // row's label does (`control`).
        let inert = opts.disabled || !(0..options.len()).any(|i| enabled.get(i).copied().unwrap_or(true));
        let color = if inert { t.text_tertiary } else { t.text_primary };
        Self::paint_text(ui, &t, line, label, label_w, &RowOpts { sub: None, lead: None, ..opts }, color);
        Self::paint_value(ui, &t, line, line.right() - theme::ROW_PAD_X, value, value_w, &opts);
        let ctrl = Rect::from_min_size(pos2(rect.left() + theme::ROW_PAD_X, line.bottom()), vec2(inner, CONTROL_HEIGHT));
        let names = SegmentNames { group: label, unit, unknown: Some(value) };
        place(ui, ctrl, Layout::left_to_right(Align::Center), |ui| segmented_sized(ui, &t, salt, options, enabled, selected, names, inner))
    }

    /// Label (and sub-label) with buttons and icon buttons at the right, laid out and
    /// reached by Tab from left to right: a backup's "Restaurar…", a profile's "Usar",
    /// rename and delete. Returns the index of the one clicked.
    pub fn trailing(&mut self, ui: &mut Ui, label: &str, opts: RowOpts, items: &[Trailing]) -> Option<usize> {
        let t = self.t;
        let widths: Vec<f32> = items
            .iter()
            .map(|it| match it {
                Trailing::Button { text, kind, .. } => button_width(ui, text, *kind, None),
                Trailing::Icon { .. } => theme::ICON_BUTTON,
            })
            .collect();
        // Icon buttons sit close together; a text button keeps its distance.
        let gap = |a: &Trailing, b: &Trailing| if matches!((a, b), (Trailing::Icon { .. }, Trailing::Icon { .. })) { 2.0 } else { 8.0 };
        let gaps: f32 = items.windows(2).map(|p| gap(&p[0], &p[1])).sum();
        let total = widths.iter().sum::<f32>() + gaps;
        let width = ui.available_width();
        let inner = width - 2.0 * theme::ROW_PAD_X - Self::lead_width(&opts);
        let label_w = (inner - total - theme::ROW_GAP).max(80.0);
        let h = Self::row_height(ui, label, label_w, &opts);
        let (rect, _) = self.begin(ui, h, theme::ROW_PAD_X + Self::lead_width(&opts), Sense::hover());
        let color = if opts.disabled { t.text_tertiary } else { t.text_primary };
        Self::paint_text(ui, &t, rect, label, label_w, &opts, color);
        let right = rect.right() - theme::ROW_PAD_X;
        let area = Rect::from_min_max(pos2(right - total, rect.top()), pos2(right, rect.bottom()));
        place(ui, area, Layout::left_to_right(Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            let mut clicked = None;
            for (i, it) in items.iter().enumerate() {
                if i > 0 {
                    ui.add_space(gap(&items[i - 1], it));
                }
                let r = match *it {
                    Trailing::Button { text, a11y, kind, enabled } => button_a11y(ui, &t, text, a11y, kind, enabled),
                    Trailing::Icon { icon, a11y, danger, enabled } => icon_button_ex(ui, &t, icon, a11y, a11y, danger, enabled),
                };
                if r.clicked() {
                    clicked = Some(i);
                }
            }
            clicked
        })
    }

    /// A row drawn by the caller in `rect` (DPI stages, macro events). `label_x` is
    /// where the next separator starts, from the card's left edge.
    pub fn custom<R>(&mut self, ui: &mut Ui, height: f32, label_x: f32, add: impl FnOnce(&mut Ui, Rect) -> R) -> R {
        let (rect, _) = self.begin(ui, height, label_x, Sense::hover());
        add(ui, rect)
    }
}

// ---------------------------------------------------------------------------
// Badges, key caps, status pills

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    Neutral,
    Accent,
    Success,
    Warning,
    Danger,
}

impl Tone {
    pub fn color(self, t: &Tokens) -> Color32 {
        match self {
            Tone::Neutral => t.text_secondary,
            Tone::Accent => t.accent_text,
            Tone::Success => t.success,
            Tone::Warning => t.warning,
            Tone::Danger => t.danger,
        }
    }

    pub fn icon(self) -> Icon {
        match self {
            Tone::Neutral | Tone::Accent => Icon::Info,
            Tone::Success => Icon::Success,
            Tone::Warning => Icon::Warning,
            Tone::Danger => Icon::Error,
        }
    }

    fn background(self, t: &Tokens) -> Color32 {
        match self {
            Tone::Neutral => t.fill,
            Tone::Accent => t.tint_info,
            Tone::Success => t.tint_success,
            Tone::Warning => t.tint_warning,
            Tone::Danger => t.tint_danger,
        }
    }
}

/// A capsule with a short word ("Demonstração", "Danificada").
pub fn badge(ui: &mut Ui, t: &Tokens, text: &str, tone: Tone) -> Response {
    let g = galley(ui, text, theme::caption(), tone.color(t), f32::INFINITY);
    let (rect, resp) = ui.allocate_exact_size(vec2(g.size().x + 16.0, theme::BADGE_HEIGHT), Sense::hover());
    let spoken = text.to_string();
    resp.widget_info(|| WidgetInfo::labeled(Role::Label, true, &spoken));
    paint_badge(ui.painter(), t, rect, g, tone);
    resp
}

fn paint_badge(p: &Painter, t: &Tokens, rect: Rect, g: Arc<Galley>, tone: Tone) {
    p.rect_filled(rect, CornerRadius::same(255), tone.background(t));
    p.galley(centred(&g, rect.center()), g, tone.color(t));
}

/// One key of a shortcut.
pub fn key_cap(ui: &mut Ui, t: &Tokens, text: &str) -> Response {
    let g = galley(ui, text, theme::caption(), t.text_primary, f32::INFINITY);
    let w = (g.size().x + 14.0).max(theme::KEYCAP_HEIGHT);
    let (rect, resp) = ui.allocate_exact_size(vec2(w, theme::KEYCAP_HEIGHT), Sense::hover());
    let p = ui.painter();
    p.rect_filled(rect, CornerRadius::same(theme::KEYCAP_RADIUS), t.fill);
    // A 1 px lower edge: the cue of a physical key, and it keeps the cap visible on
    // the window, where the fill alone is faint.
    let edge = rect.x_range().shrink(f32::from(theme::KEYCAP_RADIUS));
    p.hline(edge, rect.bottom() - 0.5, t.hairline());
    p.galley(centred(&g, rect.center()), g, t.text_primary);
    resp
}

/// A shortcut as key caps joined by plus signs ("Ctrl + S"), read as one label.
pub fn shortcut(ui: &mut Ui, t: &Tokens, keys: &[&str]) -> Response {
    let inner = ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        for (i, k) in keys.iter().enumerate() {
            if i > 0 {
                let g = galley(ui, "+", theme::footnote(), t.text_secondary, f32::INFINITY);
                let (r, _) = ui.allocate_exact_size(vec2(g.size().x, theme::KEYCAP_HEIGHT), Sense::hover());
                ui.painter().galley(centred(&g, r.center()), g, t.text_secondary);
            }
            key_cap(ui, t, k);
        }
    });
    let spoken = keys.join(" + ");
    let resp = ui.interact(inner.response.rect, ui.next_auto_id().with("shortcut"), Sense::hover());
    resp.widget_info(|| WidgetInfo::labeled(Role::Label, true, &spoken));
    resp
}

/// The battery glyph's colour: `success`, `warning` under 20 %, `danger` under 10 %
/// (the success green, not the switch green, so it reads on the light pill).
pub fn battery_color(t: &Tokens, percent: u8) -> Color32 {
    match percent {
        0..10 => t.danger,
        10..20 => t.warning,
        _ => t.success,
    }
}

/// A status pill of the device header: optional glyph, a short value.
pub fn status_pill(ui: &mut Ui, t: &Tokens, lead: Option<(Icon, Color32)>, text: &str, spoken: &str) -> Response {
    // 8 px each side: two pills fit under the 196 px device header.
    const PAD: f32 = 8.0;
    let g = galley(ui, text, theme::footnote_medium(), t.text_primary, f32::INFINITY);
    let lead_w = if lead.is_some() { theme::GLYPH + 3.0 } else { 0.0 };
    let size = vec2(g.size().x + 2.0 * PAD + lead_w, theme::PILL_HEIGHT);
    let (rect, resp) = ui.allocate_exact_size(size, Sense::hover());
    let spoken = spoken.to_string();
    resp.widget_info(|| WidgetInfo::labeled(Role::Label, true, &spoken));
    let p = ui.painter();
    p.rect_filled(rect, CornerRadius::same(255), t.fill);
    if let Some((icon, c)) = lead {
        icons::paint(p, pos2(rect.left() + PAD + theme::GLYPH / 2.0, rect.center().y), theme::GLYPH, icon, c);
    }
    let pos = pos2(rect.left() + PAD + lead_w, centred(&g, rect.center()).y);
    p.galley(pos, g, t.text_primary);
    resp
}

// ---------------------------------------------------------------------------
// Sidebar and source lists

/// A sidebar entry: coloured tile, label, pending dot. Role tab; `pending` is the
/// spoken note when its page has edits not yet applied. Only the selected row takes
/// the keyboard focus: the list is one tab stop, and the shell moves the selection
/// with the arrow keys.
pub fn sidebar_row(ui: &mut Ui, t: &Tokens, text: &str, icon: Icon, color: Color32, selected: bool, pending: Option<&str>) -> Response {
    let sense = if selected { Sense::click() } else { Sense::CLICK };
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), theme::SIDEBAR_ROW_HEIGHT), sense);
    let name = match pending {
        Some(note) => format!("{text} ({note})"),
        None => text.to_string(),
    };
    tab_info(&resp, selected, &name);
    let sel = motion::animate(ui.ctx(), resp.id.with("selected"), selected, motion::STANDARD);
    follow_focus(&resp);
    if ui.is_rect_visible(rect) {
        let look = Look::of(ui, &resp, true);
        paint_sidebar_row(ui.painter(), t, rect, text, icon, color, selected, sel, pending.is_some(), look);
    }
    resp
}

/// A tab and whether it is the chosen one. egui would report the choice as "toggled",
/// which Windows exposes as a toggle button; a tab's choice is "selected", the state a
/// screen reader announces for tabs.
pub fn tab_info(resp: &Response, selected: bool, name: &str) {
    resp.widget_info(|| WidgetInfo::labeled(Role::Tab, true, name));
    resp.ctx.accesskit_node_builder(resp.id, |b| b.set_selected(selected));
}

/// `sel` is the selection pill's opacity (animated); `selected` picks the label style.
#[allow(clippy::too_many_arguments)]
pub fn paint_sidebar_row(p: &Painter, t: &Tokens, rect: Rect, text: &str, icon: Icon, color: Color32, selected: bool, sel: f32, pending: bool, look: Look) {
    let radius = CornerRadius::same(theme::SIDEBAR_ROW_RADIUS);
    if !selected {
        p.rect_filled(rect, radius, look.fill(Color32::TRANSPARENT, t.row_hover, t.row_pressed));
    }
    if sel > 0.0 {
        let fill = if selected { look.fill(t.accent, t.accent, t.accent_pressed) } else { t.accent };
        p.rect_filled(rect, radius, fill.gamma_multiply(sel));
    }
    let x = rect.left() + 6.0;
    let s = theme::SIDEBAR_TILE;
    let tile_rect = Rect::from_min_size(pos2(x, (rect.center().y - s / 2.0).round()), Vec2::splat(s));
    let tile = Tile::solid(t, TileContent::Icon(icon), color, s);
    paint_tile(p, tile_rect, &tile, selected.then(|| t.tile_outline()));
    let fg = if selected { t.on_accent } else { t.text_primary };
    let font = if selected { theme::body_medium() } else { theme::body() };
    let right = rect.right() - if pending { 22.0 } else { 8.0 };
    let label_x = tile_rect.right() + theme::SIDEBAR_LABEL_GAP;
    let g = p.layout_no_wrap(text.to_owned(), font, fg);
    let pos = pos2(label_x, centred(&g, rect.center()).y);
    p.with_clip_rect(Rect::from_min_max(rect.min, pos2(right, rect.max.y))).galley(pos, g, fg);
    if pending {
        let c = if selected { t.on_accent } else { t.accent_text };
        paint_pending_dot(p, pos2(rect.right() - 12.0, rect.center().y), c);
    }
    if look.focus {
        let ring = if selected { t.on_accent } else { t.accent_text };
        p.rect_stroke(rect, radius, Stroke::new(theme::FOCUS_WIDTH, ring), StrokeKind::Inside);
    }
}

/// An entry of a source list (the picker's categories): an accent-tinted pill and an
/// accent semibold label when chosen, so it stays distinct from the grey hover of
/// another row. Role tab.
pub fn nav_item(ui: &mut Ui, t: &Tokens, text: &str, selected: bool, pending: Option<&str>) -> Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 32.0), Sense::click());
    let name = match pending {
        Some(note) => format!("{text} ({note})"),
        None => text.to_string(),
    };
    tab_info(&resp, selected, &name);
    follow_focus(&resp);
    if ui.is_rect_visible(rect) {
        let look = Look::of(ui, &resp, true);
        let p = ui.painter();
        let radius = CornerRadius::same(CONTROL_RADIUS);
        // The pressed accent tint: the contrast test holds accent_text to 4.5:1 on it.
        let fill = if selected { t.tint_pressed(t.accent_text) } else { look.fill(Color32::TRANSPARENT, t.row_hover, t.row_pressed) };
        p.rect_filled(rect, radius, fill);
        let (font, color) = if selected { (theme::body_semibold(), t.accent_text) } else { (theme::body(), t.text_primary) };
        let g = p.layout_no_wrap(text.to_owned(), font, color);
        p.galley(pos2(rect.left() + 10.0, centred(&g, rect.center()).y), g, color);
        if pending.is_some() {
            pending_dot(ui, t, pos2(rect.right() - 12.0, rect.center().y));
        }
        if look.focus {
            paint_focus_ring_inside(p, t, rect, f32::from(CONTROL_RADIUS));
        }
    }
    resp
}

// ---------------------------------------------------------------------------
// Notices, disclosure, state screens

/// A tinted notice: glyph in the tone's colour, text in primary, an optional plain
/// action at the right. Returns true when the action was clicked.
pub fn notice(ui: &mut Ui, t: &Tokens, tone: Tone, text: &str, action: Option<&str>) -> bool {
    notice_with(ui, t, tone, tone.icon(), text, action.map(|a| (a, Kind::Plain)))
}

/// A notice with its own glyph (the record dot) and an action of any kind (the
/// filled "Parar" while recording). The action is 26 px tall, so a one-line notice
/// is 40 px with or without it.
pub fn notice_with(ui: &mut Ui, t: &Tokens, tone: Tone, icon: Icon, text: &str, action: Option<(&str, Kind)>) -> bool {
    notice_named(ui, t, tone, icon, text, action, None)
}

/// `notice_with` whose action is spoken as `name` instead of its label, when the label
/// alone does not say what it acts on (several notices with the same action).
#[allow(clippy::too_many_arguments)]
pub fn notice_named(ui: &mut Ui, t: &Tokens, tone: Tone, icon: Icon, text: &str, action: Option<(&str, Kind)>, name: Option<&str>) -> bool {
    let mut clicked = false;
    let color = tone.color(t);
    let pad_y = if action.is_some() { (theme::NOTICE_HEIGHT - theme::CONTROL_HEIGHT_COMPACT) / 2.0 } else { 10.0 };
    // A plain action lightens (dark: darkens) the tint under it instead of adding an
    // accent tint, which would cost its text the 4.5:1. On a warning or danger tint an
    // accent label clashes, so it goes primary and semibold.
    let action = action.map(|(a, kind)| {
        let style = match (kind, tone) {
            (Kind::Plain, Tone::Warning | Tone::Danger) => (theme::body_semibold(), (Color32::TRANSPARENT, t.notice_hover, t.notice_pressed, t.text_primary)),
            (Kind::Plain, _) => (kind.font(), (Color32::TRANSPARENT, t.notice_hover, t.notice_pressed, t.accent_text)),
            _ => (kind.font(), kind.colors(t)),
        };
        (a, style)
    });
    Frame::new()
        .fill(tone.background(t))
        .corner_radius(CornerRadius::same(theme::NOTICE_RADIUS))
        .inner_margin(Margin::symmetric(12, pad_y as i8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().interact_size.y = theme::CONTROL_HEIGHT_COMPACT;
            let width = ui.available_width();
            let action_w = action.as_ref().map_or(0.0, |(a, (font, _))| button_width_in(ui, a, font.clone(), None) + 8.0);
            let text_w = width - theme::GLYPH - 10.0 - action_w;
            let g = galley(ui, text, theme::body(), t.text_primary, text_w);
            let h = g.size().y.max(theme::NOTICE_HEIGHT - 2.0 * pad_y);
            let (rect, _) = ui.allocate_exact_size(vec2(width, h), Sense::hover());
            let first = g.rows.first().map_or(g.size().y, |r| r.size.y);
            let ty = (rect.center().y - g.size().y / 2.0).round();
            icons::paint(ui.painter(), pos2(rect.left() + theme::GLYPH / 2.0, ty + first / 2.0), theme::GLYPH, icon, color);
            let tr = Rect::from_min_size(pos2(rect.left() + theme::GLYPH + 10.0, ty), g.size());
            paint_label(ui, tr, g, t.text_primary, text);
            if let Some((a, (font, colors))) = action {
                let r = Rect::from_min_max(pos2(rect.right() - action_w, rect.top()), rect.max);
                clicked = place(ui, r, Layout::right_to_left(Align::Center), |ui| {
                    button_colored(ui, t, None, a, name.unwrap_or(a), font, colors, true).clicked()
                });
            }
        });
    clicked
}

/// "Technical details": a disclosure, closed by default, that shows `body` in a
/// mono well (at most 160 px tall, scrolling). The chevron turns as it opens.
pub fn details(ui: &mut Ui, t: &Tokens, salt: &str, title: &str, body: &str) -> Response {
    let id = ui.scope_id().with(("details", salt));
    let open_id = id.with("open");
    let mut open = ui.ctx().data(|d| d.get_temp::<bool>(open_id)).unwrap_or(false);
    let g = galley(ui, title, theme::body_medium(), t.accent_text, f32::INFINITY);
    let size = vec2(g.size().x + theme::GLYPH + 6.0, CONTROL_HEIGHT);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    // The hover fill reaches 8 px into the margin, so the chevron keeps the column.
    let hit = rect.expand2(vec2(8.0, 0.0));
    let radius = f32::from(CONTROL_RADIUS);
    let resp = ui.interact(hit, id, Sense::click());
    follow_focus(&resp);
    if resp.clicked() {
        open = !open;
        ui.ctx().data_mut(|d| d.insert_temp(open_id, open));
    }
    let spoken = title.to_string();
    resp.widget_info(|| WidgetInfo::labeled(Role::DisclosureTriangle, true, &spoken));
    // Open or closed as expanded, the state Windows reads for a disclosure.
    resp.ctx.accesskit_node_builder(resp.id, |b| b.set_expanded(open));
    let turn = motion::animate(ui.ctx(), id.with("turn"), open, motion::QUICK);
    let look = Look::of(ui, &resp, true);
    // It often sits at a page's foot, where the floating bar covers the last 84 px of
    // the view: scroll it clear of the bar, not just into the view (after `Look::of`,
    // whose plain scroll would replace this one).
    let bar_room = bar_room(ui.ctx());
    if resp.gained_focus() {
        ui.scroll_to_rect(Rect::from_min_max(hit.min, pos2(hit.right(), hit.bottom() + bar_room)), None);
    }
    let p = ui.painter();
    p.rect_filled(hit, CornerRadius::same(CONTROL_RADIUS), look.fill(Color32::TRANSPARENT, t.tint_hover(t.accent_text), t.tint_pressed(t.accent_text)));
    let c = pos2(rect.left() + theme::GLYPH / 2.0, rect.center().y);
    icons::paint_rotated(p, c, 13.0, Icon::ChevronRight, t.accent_text, turn * std::f32::consts::FRAC_PI_2);
    p.galley(pos2(rect.left() + theme::GLYPH + 6.0, centred(&g, rect.center()).y), g, t.accent_text);
    if look.focus {
        paint_focus_ring(p, t, hit, radius);
    }
    if open {
        mono_well(ui, t, salt, body);
        // Just opened near the fold: bring the report into view, clear of the bar.
        if resp.clicked() {
            ui.scroll_to_rect(Rect::from_min_max(hit.min, pos2(hit.right(), ui.cursor().top() + bar_room)), None);
        }
    }
    resp
}

/// The core's English report, closed until asked for, on the text's edge with the
/// usual 8 px between the disclosure and its well.
pub fn tech_details(ui: &mut Ui, t: &Tokens, salt: &str, title: &str, body: &str) {
    ui.scope_builder(UiBuilder::new().layout(Layout::top_down(Align::Min)), |ui| {
        ui.spacing_mut().item_spacing.y = 8.0;
        details(ui, t, salt, title, body);
    });
}

/// The baseline of a galley's first line, from its top.
pub fn baseline(g: &Arc<Galley>) -> f32 {
    g.rows.first().and_then(|r| r.row.glyphs.first().map(|gl| r.pos.y + gl.pos.y)).unwrap_or(g.size().y)
}

/// Technical text in `mono` on a `fill` well, scrolling past 160 px.
pub fn mono_well(ui: &mut Ui, t: &Tokens, salt: &str, body: &str) {
    Frame::new().fill(t.fill).corner_radius(CornerRadius::same(CONTROL_RADIUS)).inner_margin(Margin::symmetric(12, 10)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ScrollArea::vertical().id_salt(("mono-well", salt)).max_height(theme::MONO_WELL_MAX_HEIGHT).auto_shrink([false, true]).show(ui, |ui| {
            label(ui, body, theme::mono(), t.text_primary);
        });
    });
}

/// What a state screen shows besides its glyph, title and paragraph.
#[derive(Clone, Copy, Default)]
pub struct StateExtras<'a> {
    /// One more footnote line ("your edits are kept").
    pub extra: Option<&'a str>,
    /// The neutral action under the text.
    pub action: Option<&'a str>,
    /// Technical details behind a closed disclosure: (title, body).
    pub details: Option<(&'a str, &'a str)>,
}

/// A centred state (searching, not found, asleep): a round tile with a glyph, a
/// title, a paragraph, an optional extra line, a neutral action and technical details
/// behind a disclosure. Returns true when the action was clicked. Opening the details
/// moves nothing above them.
pub fn state_screen(ui: &mut Ui, t: &Tokens, icon: Icon, title: &str, body: &str, x: StateExtras) -> bool {
    // The extra line is a footnote of its own: a clear step under the paragraph.
    const EXTRA_GAP: f32 = 10.0;
    let StateExtras { extra, action, details: tech } = x;
    let avail = ui.available_rect_before_wrap();
    let w = avail.width().min(theme::STATE_TEXT_WIDTH).max(0.0);
    let gt = galley_centred(ui, title, theme::sheet_title(), t.text_primary, w);
    let gb = galley_centred(ui, body, theme::body(), t.text_secondary, w);
    let ge = extra.map(|e| galley_centred(ui, e, theme::footnote(), t.text_secondary, w));
    let tile = theme::STATE_TILE;
    let button_h = if action.is_some() { 20.0 + CONTROL_HEIGHT } else { 0.0 };
    let details_h = if tech.is_some() { 12.0 + CONTROL_HEIGHT } else { 0.0 };
    let total = tile + 16.0 + gt.size().y + 6.0 + gb.size().y + ge.as_ref().map_or(0.0, |g| EXTRA_GAP + g.size().y) + button_h + details_h;
    let body_gap = if ge.is_some() { EXTRA_GAP } else { 8.0 };
    let mut y = (avail.center().y - total / 2.0).max(avail.top() + 24.0).round();
    let cx = avail.center().x;
    let p = ui.painter().clone();
    // State screens sit on the window; the opaque tile colour lets a slash cut its gap.
    let tile_fill = theme::over(t.fill, t.window);
    p.circle_filled(pos2(cx, y + tile / 2.0), tile / 2.0, tile_fill);
    icons::paint_knockout(&p, pos2(cx, y + tile / 2.0), theme::STATE_GLYPH, icon, t.text_secondary, tile_fill);
    y += tile + 16.0;
    let lines = [(gt, title, t.text_primary, 6.0, "state-title"), (gb, body, t.text_secondary, body_gap, "state-body")];
    for (g, text, color, gap, salt) in lines.into_iter().chain(ge.zip(extra).map(|(g, e)| (g, e, t.text_secondary, 8.0, "state-extra"))) {
        let h = g.size().y;
        // A centred galley's rows sit around its own x = 0.
        let pos = pos2((cx - g.rect.center().x).round(), y);
        let text = text.to_string();
        ui.painter().galley(pos, g, color);
        let r = ui.interact(Rect::from_center_size(pos2(cx, y + h / 2.0), vec2(w, h)), ui.scope_id().with(("label", salt)), Sense::hover());
        r.widget_info(|| WidgetInfo::labeled(Role::Label, true, &text));
        y += h + gap;
    }
    let mut clicked = false;
    if let Some(a) = action {
        y += 12.0;
        let bw = button_width(ui, a, Kind::Neutral, None);
        let r = Rect::from_min_size(pos2((cx - bw / 2.0).round(), y), vec2(bw, CONTROL_HEIGHT));
        clicked = place(ui, r, Layout::left_to_right(Align::Center), |ui| button(ui, t, a, Kind::Neutral, true).clicked());
        y += CONTROL_HEIGHT;
    }
    if let Some((title, body)) = tech {
        y += 12.0;
        // The disclosure is centred; the well it opens takes the text's width.
        let r = Rect::from_min_max(pos2((cx - w / 2.0).round(), y), pos2((cx + w / 2.0).round(), avail.bottom().max(y)));
        place(ui, r, Layout::top_down(Align::Center), |ui| {
            ui.spacing_mut().item_spacing.y = 8.0;
            details(ui, t, "state-details", title, body);
        });
    }
    clicked
}

// ---------------------------------------------------------------------------
// Progress

/// A 4 px determinate line for work with real steps. Role progress indicator.
pub fn progress(ui: &mut Ui, t: &Tokens, width: f32, fraction: f32, name: &str) {
    let (rect, resp) = ui.allocate_exact_size(vec2(width, theme::PROGRESS_HEIGHT), Sense::hover());
    let f = fraction.clamp(0.0, 1.0);
    let name = name.to_string();
    resp.widget_info(|| WidgetInfo { value: Some(f64::from(f)), ..WidgetInfo::labeled(Role::ProgressIndicator, true, &name) });
    fraction_range(&resp);
    let shown = motion::animate_value(ui.ctx(), resp.id.with("fraction"), f, motion::STANDARD);
    paint_progress(ui.painter(), t, rect, shown);
}

/// A vertical fade over `rect`: transparent at its top, `color` at its bottom (a list
/// cut by the edge of its view).
pub fn fade_to(rect: Rect, color: Color32) -> Shape {
    fade(rect, Color32::TRANSPARENT, color)
}

/// `fade_to` upside down: `color` at the top, transparent at the bottom (a list
/// scrolled up under a header).
pub fn fade_from(rect: Rect, color: Color32) -> Shape {
    fade(rect, color, Color32::TRANSPARENT)
}

fn fade(rect: Rect, top: Color32, bottom: Color32) -> Shape {
    let mut mesh = egui::Mesh::default();
    for (pos, c) in [(rect.left_top(), top), (rect.right_top(), top), (rect.right_bottom(), bottom), (rect.left_bottom(), bottom)] {
        mesh.colored_vertex(pos, c);
    }
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(0, 2, 3);
    Shape::mesh(mesh)
}

/// A progress node's value is a fraction: say so, or UIA reads the range as 0 to 0.
pub fn fraction_range(resp: &Response) {
    resp.ctx.accesskit_node_builder(resp.id, |b| {
        b.set_min_numeric_value(0.0);
        b.set_max_numeric_value(1.0);
    });
}

pub fn paint_progress(p: &Painter, t: &Tokens, rect: Rect, fraction: f32) {
    let radius = CornerRadius::from(rect.height() / 2.0);
    p.rect_filled(rect, radius, t.fill_strong);
    let w = rect.width() * fraction.clamp(0.0, 1.0);
    if w > 0.0 {
        p.rect_filled(Rect::from_min_size(rect.min, vec2(w.max(rect.height()), rect.height())), radius, t.accent_text);
    }
}

/// An 8-spoke spinner for work without steps. Role progress indicator. It steps
/// while drawn, so draw it only while the work runs.
pub fn spinner(ui: &mut Ui, t: &Tokens, size: f32, name: &str) -> Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(size), Sense::hover());
    let name = name.to_string();
    resp.widget_info(|| WidgetInfo::labeled(Role::ProgressIndicator, true, &name));
    let phase = spinner_phase(ui);
    paint_spinner(ui.painter(), t, rect.center(), size, phase);
    resp
}

/// The spinner's step (one spoke every 1/12 s), and the repaint for the next one.
fn spinner_phase(ui: &Ui) -> usize {
    ui.ctx().request_repaint_after(Duration::from_millis(83));
    (ui.input(|i| i.time) * 12.0) as usize % 8
}

pub fn paint_spinner(p: &Painter, t: &Tokens, center: Pos2, size: f32, phase: usize) {
    let r = size / 2.0;
    // ~1.8 px spokes at 16 px around a pixel-snapped centre (on a pixel centre when the
    // stroke is an odd number of pixels). Spokes from 0.42 r are long enough that pixel
    // snapping no longer shows, and still leave a clear hole.
    let w = (size / 9.0).max(1.5);
    let center = if (w.round() as i32) % 2 == 1 { center.floor() + vec2(0.5, 0.5) } else { center.round() };
    for k in 0..8 {
        let a = (k as f32) * std::f32::consts::TAU / 8.0 - std::f32::consts::FRAC_PI_2;
        let (s, c) = a.sin_cos();
        // The spoke at `phase` is darkest, the ones behind it fade.
        let age = (phase + 8 - k) % 8;
        let alpha = (1.0 - age as f32 * 0.11).max(0.22);
        let color = t.text_secondary.gamma_multiply(alpha);
        let (a0, a1) = (center + vec2(c, s) * r * 0.42, center + vec2(c, s) * (r - w / 2.0));
        p.line_segment([a0, a1], Stroke::new(w, color));
        // Round caps at both ends, as on the iOS indicator.
        p.circle_filled(a0, w / 2.0, color);
        p.circle_filled(a1, w / 2.0, color);
    }
}

// ---------------------------------------------------------------------------
// Pop-up menu

/// A neutral button showing the current value and an up-down chevron; it opens a
/// card popover with the choices (the chosen one checked). Esc and a click outside
/// close it. Returns the index picked.
#[allow(clippy::too_many_arguments)]
pub fn popup_menu(ui: &mut Ui, t: &Tokens, salt: &str, options: &[String], selected: Option<usize>, name: &str, enabled: bool) -> Option<usize> {
    popup_menu_sized(ui, t, salt, options, selected, name, enabled, 0.0)
}

/// A `popup_menu` at least `min_width` wide, so menus in a column line up (the macro
/// events).
#[allow(clippy::too_many_arguments)]
pub fn popup_menu_sized(
    ui: &mut Ui,
    t: &Tokens,
    salt: &str,
    options: &[String],
    selected: Option<usize>,
    name: &str,
    enabled: bool,
    min_width: f32,
) -> Option<usize> {
    let current = selected.and_then(|i| options.get(i)).map_or("", String::as_str);
    let widest = options.iter().map(|o| text_width(ui, o, theme::body_medium())).fold(0.0, f32::max);
    let width = (widest + 2.0 * 12.0 + 14.0 + 6.0).max(theme::BUTTON_MIN_WIDTH).max(min_width).ceil();
    let (rect, resp) = ui.allocate_exact_size(vec2(width, button_height(ui)), sense(enabled));
    let spoken = format!("{name}: {current}");
    resp.widget_info(|| WidgetInfo::labeled(Role::ComboBox, enabled, &spoken));
    let look = Look::of(ui, &resp, enabled);
    paint_menu_button(&painter_for(ui, &look), t, rect, current, look);
    let mut picked = None;
    let mut by_key = false;
    let popup_id = ui.scope_id().with(("menu", salt));
    // A menu left open when its button is disabled (a save started) takes no choice.
    if !enabled {
        egui::Popup::close_id(ui.ctx(), popup_id);
    }
    let was_open = egui::Popup::is_id_open(ui.ctx(), popup_id);
    // The popup's own frame takes one shadow: draw the card here, with both layers.
    egui::Popup::menu(&resp).id(popup_id).frame(Frame::NONE).width(width.max(160.0)).show(|ui| {
        popover_frame(ui, t, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            for (i, o) in options.iter().enumerate() {
                let w = ui.available_width().max(width - 10.0);
                let (r, item) = ui.allocate_exact_size(vec2(w, theme::MENU_ROW_HEIGHT), Sense::click());
                let chosen = selected == Some(i);
                item.widget_info(|| WidgetInfo::selected(Role::MenuItemRadio, true, chosen, o));
                let look = Look::of(ui, &item, true);
                paint_menu_row(ui.painter(), t, r, o, chosen, look);
                if item.clicked() {
                    picked = Some(i);
                    // Only the keyboard can activate the item that has focus.
                    by_key = item.has_focus();
                    ui.close();
                }
            }
        });
    });
    // Back to the button after a keyboard choice or Esc; otherwise the chosen item
    // vanishes with focus and the next Tab starts again at the top of the window.
    let escaped = was_open && !egui::Popup::is_id_open(ui.ctx(), popup_id) && ui.input(|i| i.key_pressed(Key::Escape));
    if by_key || escaped {
        resp.request_focus();
    }
    picked
}

/// A popover's card (menus): radius 10, dark-mode edge, and the two shadow layers
/// under it.
pub fn popover_frame<R>(ui: &mut Ui, t: &Tokens, add: impl FnOnce(&mut Ui) -> R) -> R {
    let shadow = ui.painter().add(Shape::Noop);
    let radius = CornerRadius::same(theme::POPOVER_RADIUS);
    let shown = Frame::new().fill(t.card).stroke(t.edge()).corner_radius(radius).inner_margin(Margin::same(5)).show(ui, add);
    let rect = shown.response.rect;
    let shapes: Vec<Shape> = theme::shadows(t, Elevation::Popover).iter().map(|s| s.as_shape(rect, radius).into()).collect();
    ui.painter().set(shadow, Shape::Vec(shapes));
    shown.inner
}

pub fn paint_menu_button(p: &Painter, t: &Tokens, rect: Rect, text: &str, look: Look) {
    let (rest, hover, press, fg) = Kind::Neutral.colors(t);
    p.rect_filled(rect, CornerRadius::same(CONTROL_RADIUS), look.fill(rest, hover, press));
    let g = p.layout_no_wrap(text.to_owned(), theme::body_medium(), fg);
    p.galley(pos2(rect.left() + 12.0, centred(&g, rect.center()).y), g, fg);
    icons::paint(p, pos2(rect.right() - 12.0 - 6.0, rect.center().y), 13.0, Icon::ChevronUpDown, t.text_secondary);
    if look.focus {
        paint_focus_ring(p, t, rect, f32::from(CONTROL_RADIUS));
    }
}

pub fn paint_menu_row(p: &Painter, t: &Tokens, rect: Rect, text: &str, chosen: bool, look: Look) {
    p.rect_filled(rect, CornerRadius::same(6), look.fill(Color32::TRANSPARENT, t.row_hover, t.row_pressed));
    if chosen {
        icons::paint(p, pos2(rect.left() + 13.0, rect.center().y), 14.0, Icon::Check, t.accent_text);
    }
    let g = p.layout_no_wrap(text.to_owned(), theme::body(), t.text_primary);
    p.galley(pos2(rect.left() + 28.0, centred(&g, rect.center()).y), g, t.text_primary);
    if look.focus {
        paint_focus_ring_inside(p, t, rect, 6.0);
    }
}

/// The open menu drawn statically (the gallery).
pub fn paint_menu(p: &Painter, t: &Tokens, at: Pos2, width: f32, options: &[&str], selected: Option<usize>, hovered: Option<usize>) -> Rect {
    let rect = Rect::from_min_size(at, vec2(width, options.len() as f32 * theme::MENU_ROW_HEIGHT + 10.0));
    let radius = CornerRadius::same(theme::POPOVER_RADIUS);
    theme::paint_shadow(p, t, rect, radius, Elevation::Popover);
    p.rect(rect, radius, t.card, t.edge(), StrokeKind::Inside);
    for (i, o) in options.iter().enumerate() {
        let r = Rect::from_min_size(rect.min + vec2(5.0, 5.0 + i as f32 * theme::MENU_ROW_HEIGHT), vec2(width - 10.0, theme::MENU_ROW_HEIGHT));
        let look = if hovered == Some(i) { Look::HOVER } else { Look::REST };
        paint_menu_row(p, t, r, o, selected == Some(i), look);
    }
    rect
}

// ---------------------------------------------------------------------------
// Floating bar

/// What leads the floating bar's text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BarLead {
    None,
    /// Edits wait to be applied.
    Pending,
    /// Work without steps (or before the first step).
    Spinner,
    Success,
    /// Done, but something needs a look (not confirmed, the mouse fell asleep).
    Warning,
    Error,
}

pub struct BarButton<'a> {
    pub text: &'a str,
    pub a11y: &'a str,
    /// A tooltip, for the shortcut ("Aplicar (Ctrl+S)").
    pub tip: Option<&'a str>,
    pub kind: Kind,
    pub enabled: bool,
}

pub struct Bar<'a> {
    pub lead: BarLead,
    pub text: &'a str,
    /// `danger` for a broken rule; otherwise primary.
    pub text_color: Option<Color32>,
    /// Left to right; the last one is the main action.
    pub buttons: &'a [BarButton<'a>],
    /// A 3 px line along the bottom edge, for work with real steps.
    pub progress: Option<f32>,
}

/// The bar that floats over the bottom of the content pane while there is something
/// to apply, a task runs or a result shows. Call it every frame, hidden or not:
/// `visible` fades it in (rising 12 px, also when it shows from the first frame) and
/// out, and while it fades out pass the last content. `column` is the content column:
/// the bar is centred on it, at least `BAR_MIN_WIDTH` and at most the column wide.
/// Draw it after the page so Tab reaches it last. Returns the clicked button.
pub fn floating_bar(ui: &mut Ui, t: &Tokens, id: Id, column: Rect, visible: bool, bar: &Bar) -> Option<usize> {
    let a = motion::animate_in(ui.ctx(), id.with("shown"), visible, motion::QUICK);
    if a <= 0.0 {
        return None;
    }
    let pad = theme::BAR_PAD;
    let buttons_w: f32 = bar.buttons.iter().map(|b| button_width(ui, b.text, b.kind, None) + 8.0).sum();
    // The dot is narrower than a glyph: its slot shrinks so both ends keep 16 px.
    let lead_w = if bar.lead == BarLead::None {
        0.0
    } else if bar.lead == BarLead::Pending {
        theme::PENDING_DOT + 10.0
    } else {
        theme::GLYPH + 10.0
    };
    let max_w = column.width().max(theme::BAR_MIN_WIDTH);
    let natural = text_width(ui, bar.text, theme::body());
    let width = (2.0 * pad + lead_w + natural + 16.0 + buttons_w).clamp(theme::BAR_MIN_WIDTH, max_w).round();
    let text_w = (width - 2.0 * pad - lead_w - buttons_w - 8.0).max(40.0);
    let color = bar.text_color.unwrap_or(t.text_primary);
    let mut g = galley_clamped(ui, bar.text, theme::body(), color, text_w, 2);
    // A failure ends with what to do about it: rather than cut that, the bar takes a
    // third line (a narrow window, a long field name).
    let mut h = theme::BAR_HEIGHT;
    if g.elided && matches!(bar.lead, BarLead::Error | BarLead::Warning) {
        let two = g.size().y;
        g = galley_clamped(ui, bar.text, theme::body(), color, text_w, 3);
        h += (g.size().y - two).max(0.0);
    }
    let extra = h - theme::BAR_HEIGHT;
    if ui.ctx().data(|d| d.get_temp::<f32>(bar_extra_id())).unwrap_or(0.0) != extra {
        ui.ctx().data_mut(|d| d.insert_temp(bar_extra_id(), extra));
        // The page lays out its foot from this: one more pass with the new height.
        ui.ctx().request_repaint();
    }
    let rise = theme::BAR_RISE * (1.0 - a);
    let rect = Rect::from_min_size(pos2((column.center().x - width / 2.0).round(), (column.bottom() - theme::BAR_MARGIN - h + rise).round()), vec2(width, h));

    let mut ui = ui.new_child(UiBuilder::new().max_rect(rect).layout(Layout::left_to_right(Align::Center)));
    ui.multiply_opacity(a);
    let radius = CornerRadius::same(theme::BAR_RADIUS);
    // Taking the bar's rect keeps clicks from reaching the rows under it (no tab stop).
    ui.interact(rect, id.with("body"), Sense::CLICK);
    let p = ui.painter().clone();
    theme::paint_shadow(&p, t, rect, radius, Elevation::Bar);
    p.rect(rect, radius, t.bar, t.edge(), StrokeKind::Inside);

    let cut = g.elided;
    // A bar that only reports (saved, working) centres what it says, as a HUD does;
    // the width stays, so the bar does not jump between states.
    let mut x = if bar.buttons.is_empty() { (rect.center().x - (lead_w + g.size().x) / 2.0).round().max(rect.left() + pad) } else { rect.left() + pad };
    let cy = rect.center().y;
    match bar.lead {
        BarLead::None => {}
        BarLead::Pending => paint_pending_dot(&p, pos2(x + theme::PENDING_DOT / 2.0, cy), t.accent_text),
        BarLead::Spinner => paint_spinner(&p, t, pos2(x + theme::GLYPH / 2.0, cy), theme::SPINNER, spinner_phase(&ui)),
        BarLead::Success => icons::paint(&p, pos2(x + theme::GLYPH / 2.0, cy), theme::GLYPH, Icon::Success, t.success),
        BarLead::Warning => icons::paint(&p, pos2(x + theme::GLYPH / 2.0, cy), theme::GLYPH, Icon::Warning, t.warning),
        BarLead::Error => icons::paint(&p, pos2(x + theme::GLYPH / 2.0, cy), theme::GLYPH, Icon::Error, t.danger),
    }
    x += lead_w;
    let tr = Rect::from_min_size(pos2(x, (cy - g.size().y / 2.0).round()), g.size());
    let text_id = paint_label(&mut ui, tr, g, color, "bar-text");
    // How an apply ended is announced where the focus is. Not the pending count (it
    // would speak on every edit) nor the steps of the work.
    if matches!(bar.lead, BarLead::Success | BarLead::Warning | BarLead::Error) {
        ui.ctx().accesskit_node_builder(text_id, |b| b.set_live(egui::accesskit::Live::Polite));
    }
    if cut {
        let full = bar.text.to_string();
        let r = ui.interact(tr, text_id.with("tip"), Sense::hover());
        r.widget_info(|| WidgetInfo::labeled(Role::Label, true, &full));
        tooltip(r, t, bar.text);
    }
    // Work in progress is announced as such, with its fraction when it has steps.
    if bar.lead == BarLead::Spinner {
        let name = bar.text.to_string();
        let value = bar.progress.map(f64::from);
        let r = ui.interact(rect, id.with("progress-role"), Sense::hover());
        r.widget_info(|| WidgetInfo { value, ..WidgetInfo::labeled(Role::ProgressIndicator, true, &name) });
        if value.is_some() {
            fraction_range(&r);
        }
    }
    if let Some(f) = bar.progress {
        // A track with its fill along the bottom edge, so the line reads as a part of
        // a whole; both start and end where the rounded corners do, inside the bar.
        let inset = f32::from(theme::BAR_RADIUS);
        let shown = motion::animate_value(ui.ctx(), id.with("progress"), f, motion::STANDARD).clamp(0.0, 1.0);
        let left = rect.left() + inset;
        let end = (rect.right() - inset).max(left);
        let top = rect.bottom() - theme::BAR_PROGRESS;
        p.rect_filled(Rect::from_min_max(pos2(left, top), pos2(end, rect.bottom())), CornerRadius::same(1), t.fill_strong);
        let right = left + (end - left) * shown;
        if right > left {
            p.rect_filled(Rect::from_min_max(pos2(left, top), pos2(right, rect.bottom())), CornerRadius::same(1), t.accent_text);
        }
    }
    let mut clicked = None;
    // Left to right, so Tab meets the buttons in reading order.
    let right = Rect::from_min_max(pos2(rect.right() - pad - buttons_w + 8.0, rect.top()), pos2(rect.right() - pad, rect.bottom()));
    place(&mut ui, right, Layout::left_to_right(Align::Center), |ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        ui.spacing_mut().interact_size.y = theme::CONTROL_HEIGHT_LARGE;
        for (i, b) in bar.buttons.iter().enumerate() {
            let mut r = button_a11y(ui, t, b.text, b.a11y, b.kind, b.enabled && visible);
            if let Some(tip) = b.tip {
                r = tooltip(r, t, tip);
            }
            if r.clicked() {
                clicked = Some(i);
            }
        }
    });
    clicked
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::{Event, Modifiers, RawInput};

    fn press(key: Key) -> Event {
        Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::NONE }
    }

    /// One pass with these key presses: a seven-segment control and a button to its
    /// right. Returns the focused id, the control's tab stop and the button.
    fn pass(ctx: &egui::Context, events: Vec<Event>, sel: &mut Option<usize>) -> (Option<Id>, Id, Id) {
        let mut ids = (Id::NULL, Id::NULL);
        let input = RawInput { events, screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(900.0, 300.0))), ..Default::default() };
        let mut out = ctx.run_ui(input, |ui| {
            let t = theme::LIGHT;
            let options: Vec<String> = ["125", "250", "500", "1000", "2000", "4000", "8000"].map(String::from).to_vec();
            ui.horizontal(|ui| {
                let track = ui.scope_id().with(("segmented", "rate")).with("track");
                if let Some(i) = segmented(ui, &t, "rate", &options, &[true; 7], *sel, "Taxa") {
                    *sel = Some(i);
                }
                let after = button(ui, &t, "Depois", Kind::Neutral, true);
                ids = (track, after.id);
            });
        });
        out.textures_delta.clear();
        (ctx.memory(|m| m.focused()), ids.0, ids.1)
    }

    /// Tab enters the segmented control, Left and Right change the choice and keep the
    /// focus (also in the first pass after it arrived, with a neighbour to the right),
    /// and Tab leaves it for the next control.
    #[test]
    fn segmented_arrows_move_the_choice_and_keep_focus() {
        let ctx = egui::Context::default();
        crate::fonts::install(&ctx);
        theme::apply(&ctx, &theme::LIGHT);
        let mut sel = Some(1);
        pass(&ctx, vec![], &mut sel);
        let (focus, track, _) = pass(&ctx, vec![press(Key::Tab)], &mut sel);
        assert_eq!(focus, Some(track));
        for (key, want) in [(Key::ArrowRight, 2), (Key::ArrowRight, 3), (Key::ArrowLeft, 2)] {
            let (focus, track, _) = pass(&ctx, vec![press(key)], &mut sel);
            assert_eq!(sel, Some(want), "{key:?}");
            assert_eq!(focus, Some(track), "{key:?} keeps the focus");
        }
        let (focus, _, after) = pass(&ctx, vec![press(Key::Tab)], &mut sel);
        assert_eq!(focus, Some(after), "Tab leaves the control");
        assert_eq!(sel, Some(2));
    }
}
