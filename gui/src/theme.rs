//! The design system's foundations: colour tokens for both themes, the type roles,
//! the metrics, motion and shadows, and the egui style built from them. Page code
//! uses these only; no raw colour lives anywhere else.

use eframe::egui::{
    self, Color32, CornerRadius, FontFamily, FontId, Id, Margin, Painter, Rect, Shadow, Stroke, TextStyle, Theme,
    Vec2,
};
use eframe::epaint::FontColorTransferFunction;
use std::sync::atomic::{AtomicBool, Ordering};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tokens {
    pub dark: bool,
    /// Title bar, sidebar and content background: one colour.
    pub window: Color32,
    /// Grouped cards, sheets, popovers, tooltips.
    pub card: Color32,
    /// The floating bar: the card colour, one step lighter in dark mode so it lifts
    /// off the cards it floats over.
    pub bar: Color32,
    /// Hover and press of clickable rows, sidebar rows and icon buttons.
    pub row_hover: Color32,
    pub row_pressed: Color32,
    /// Text fields, segmented track, neutral buttons, key caps, small tiles.
    pub fill: Color32,
    /// Hover of `fill`, slider track, switch-off track, scroll handle.
    pub fill_strong: Color32,
    /// A pressed neutral button: one step past `fill_strong`, no further in dark mode
    /// than `text_primary` keeps 7:1 on it (on the card and the floating bar).
    pub neutral_pressed: Color32,
    /// Hairlines inside cards and the pane divider.
    pub separator: Color32,
    pub text_primary: Color32,
    /// Values, section headers, footers, sub-labels, placeholders.
    pub text_secondary: Color32,
    /// Chevrons, decorative glyphs and disabled text only: never text a user needs.
    pub text_tertiary: Color32,
    /// Fills that carry white text: primary button, selected sidebar row, chosen circle.
    pub accent: Color32,
    pub accent_hover: Color32,
    pub accent_pressed: Color32,
    /// Accent-coloured text and glyphs, slider fill, focus ring, checkmarks, pending dots.
    pub accent_text: Color32,
    pub on_accent: Color32,
    /// Switch-on track and decorative status dots.
    pub green: Color32,
    pub success: Color32,
    pub warning: Color32,
    pub danger: Color32,
    /// The confirming button of a destructive sheet, white text.
    pub danger_fill: Color32,
    pub danger_fill_hover: Color32,
    pub danger_fill_pressed: Color32,
    /// The raised segment of a segmented control.
    pub thumb: Color32,
    /// Switch and slider knobs.
    pub knob: Color32,
    /// Behind sheets.
    pub scrim: Color32,
    /// The colour of elevation shadows; `shadows` splits it into two layers.
    pub shadow: Color32,
    /// Notice and badge backgrounds: the vivid system colour of each tone at 12 to
    /// 18 % (the text colours are too dark to tint with).
    pub tint_info: Color32,
    pub tint_success: Color32,
    pub tint_warning: Color32,
    pub tint_danger: Color32,
    /// Hover and press of a plain button inside a notice: lighter in light mode and
    /// darker in dark mode, so its text gains contrast over the tint (an accent tint
    /// on top of the notice tint would drop it below 4.5:1).
    pub notice_hover: Color32,
    pub notice_pressed: Color32,
}

const fn rgb(hex: u32) -> Color32 {
    Color32::from_rgb((hex >> 16) as u8, (hex >> 8) as u8, hex as u8)
}

/// `rgba(r, g, b, a)` as egui stores it (premultiplied).
const fn rgba(r: u8, g: u8, b: u8, a: f32) -> Color32 {
    let k = (a * 255.0 + 0.5) as u16;
    Color32::from_rgba_premultiplied(premul(r, k), premul(g, k), premul(b, k), k as u8)
}

const fn premul(c: u8, k: u16) -> u8 {
    ((c as u16 * k + 127) / 255) as u8
}

const fn black(a: f32) -> Color32 {
    rgba(0, 0, 0, a)
}

const fn white(a: f32) -> Color32 {
    rgba(255, 255, 255, a)
}

pub const LIGHT: Tokens = Tokens {
    dark: false,
    window: rgb(0xF2F2F7),
    card: rgb(0xFFFFFF),
    bar: rgb(0xFFFFFF),
    row_hover: black(0.04),
    row_pressed: black(0.08),
    fill: rgba(118, 118, 128, 0.12),
    fill_strong: rgba(120, 120, 128, 0.20),
    neutral_pressed: rgba(120, 120, 128, 0.32),
    separator: black(0.10),
    text_primary: rgb(0x1D1D1F),
    text_secondary: rgb(0x636366),
    text_tertiary: rgb(0x8E8E93),
    // Spec #0071E3 is 2.97:1 against the dark card; one step lighter passes 3:1 there
    // and keeps 4.5:1 for white text. Same value in both themes.
    accent: rgb(0x0073E6),
    accent_hover: rgb(0x0068D1),
    accent_pressed: rgb(0x005FC0),
    // Spec #0066CC is 4.1:1 on its own pressed tint over the window; darkened.
    accent_text: rgb(0x005DC3),
    on_accent: rgb(0xFFFFFF),
    green: rgb(0x34C759),
    // Spec #187A49 is 4.49:1 on a pressed row; one step darker.
    success: rgb(0x177948),
    warning: rgb(0x9A5700),
    // Spec #D70015 is 4.2:1 on its own pressed tint; darkened (danger_fill keeps it).
    danger: rgb(0xCC000A),
    danger_fill: rgb(0xD70015),
    danger_fill_hover: rgb(0xBF0013),
    danger_fill_pressed: rgb(0xA80011),
    thumb: rgb(0xFFFFFF),
    knob: rgb(0xFFFFFF),
    scrim: black(0.30),
    shadow: black(0.18),
    tint_info: rgba(0, 122, 255, 0.12),
    tint_success: rgba(52, 199, 89, 0.14),
    tint_warning: rgba(255, 149, 0, 0.14),
    tint_danger: rgba(255, 59, 48, 0.12),
    notice_hover: white(0.45),
    notice_pressed: white(0.65),
};

pub const DARK: Tokens = Tokens {
    dark: true,
    window: rgb(0x1C1C1E),
    card: rgb(0x2C2C2E),
    bar: rgb(0x3A3A3C),
    row_hover: white(0.05),
    row_pressed: white(0.09),
    fill: rgba(118, 118, 128, 0.24),
    fill_strong: rgba(120, 120, 128, 0.36),
    // 1.6 x fill_strong (as in light) gives text_primary 6.5:1 on the card and 5.9:1
    // on the floating bar; this is the last step that keeps 7:1 on the bar.
    neutral_pressed: rgba(120, 120, 128, 0.40),
    separator: white(0.10),
    text_primary: rgb(0xF5F5F7),
    text_secondary: rgb(0xAEAEB2),
    text_tertiary: rgb(0x8E8E93),
    accent: rgb(0x0073E6),
    accent_hover: rgb(0x0068D1),
    accent_pressed: rgb(0x005FC0),
    // Spec #4DA3FF is 4.0:1 on a pressed row; lightened.
    accent_text: rgb(0x59AFFF),
    on_accent: rgb(0xFFFFFF),
    green: rgb(0x30D158),
    success: rgb(0x30D158),
    warning: rgb(0xFFB340),
    // Spec #FF6961 is 4.0:1 on the floating bar and 3.7:1 on a pressed row; lightened
    // to the first shade that passes both.
    danger: rgb(0xFF877F),
    danger_fill: rgb(0xD70015),
    danger_fill_hover: rgb(0xBF0013),
    danger_fill_pressed: rgb(0xA80011),
    // Spec #636366 gives the chosen label 5.5:1; darkened to the first shade with 7:1.
    thumb: rgb(0x535356),
    knob: rgb(0xFFFFFF),
    scrim: black(0.50),
    shadow: black(0.50),
    tint_info: rgba(10, 132, 255, 0.18),
    // 16 % left a plain notice action (accent_text) at 4.4:1 over the card.
    tint_success: rgba(48, 209, 88, 0.14),
    tint_warning: rgba(255, 159, 10, 0.14),
    tint_danger: rgba(255, 69, 58, 0.18),
    notice_hover: black(0.18),
    notice_pressed: black(0.30),
};

/// Sidebar icon tiles: a white glyph on a solid tile in both themes. Decoration next
/// to a text label, so exempt from the contrast rules.
pub mod tile {
    use super::rgb;
    use eframe::egui::Color32;
    pub const DPI: Color32 = rgb(0xFF3B30);
    pub const PERFORMANCE: Color32 = rgb(0xFF9500);
    pub const SENSOR: Color32 = rgb(0xAF52DE);
    pub const BUTTONS: Color32 = rgb(0x5856D6);
    pub const MACROS: Color32 = rgb(0xFF2D55);
    pub const POWER: Color32 = rgb(0x34C759);
    pub const PROFILES: Color32 = rgb(0x30B0C7);
    pub const BACKUP: Color32 = rgb(0x32ADE6);
    pub const RECEIVER: Color32 = rgb(0x007AFF);
    pub const PREFERENCES: Color32 = rgb(0x8E8E93);
    pub const ABOUT: Color32 = rgb(0x8E8E93);
    pub const ALL: [Color32; 11] =
        [DPI, PERFORMANCE, SENSOR, BUTTONS, MACROS, POWER, PROFILES, BACKUP, RECEIVER, PREFERENCES, ABOUT];
}

impl Tokens {
    pub fn for_theme(theme: Theme) -> &'static Tokens {
        match theme {
            Theme::Dark => &DARK,
            Theme::Light => &LIGHT,
        }
    }

    pub fn hairline(&self) -> Stroke {
        Stroke::new(1.0, self.separator)
    }


    /// The hover fill of plain buttons: their text colour at 10 %.
    pub fn tint_hover(&self, color: Color32) -> Color32 {
        color.gamma_multiply(0.10)
    }

    pub fn tint_pressed(&self, color: Color32) -> Color32 {
        color.gamma_multiply(0.14)
    }

    /// The 1 px edge of a sheet or popover: dark mode only, where the shadow alone
    /// does not separate a dark card from the dimmed window.
    pub fn edge(&self) -> Stroke {
        if self.dark { Stroke::new(1.0, white(0.08)) } else { Stroke::NONE }
    }

    /// The 1 px rim of a knob, so a white knob reads on a white card.
    pub fn knob_edge(&self) -> Stroke {
        Stroke::new(1.0, black(0.08))
    }

    /// The outline a sidebar tile gains on the selected (accent) row.
    pub fn tile_outline(&self) -> Stroke {
        Stroke::new(1.0, white(0.35))
    }
}

// ---------------------------------------------------------------------------
// Type: families (registered by `fonts`) and roles

pub const FAMILY_MEDIUM: &str = "inter-500";
pub const FAMILY_SEMIBOLD: &str = "inter-600";
/// Bold at the display optical size, for the two large roles.
pub const FAMILY_DISPLAY: &str = "inter-display-700";

/// Weights exist only as families (a `FontId` has no weight).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Weight {
    Regular,
    Medium,
    Semibold,
    Display,
}

pub fn font(size: f32, weight: Weight) -> FontId {
    let family = match weight {
        Weight::Regular => FontFamily::Proportional,
        Weight::Medium => FontFamily::Name(FAMILY_MEDIUM.into()),
        Weight::Semibold => FontFamily::Name(FAMILY_SEMIBOLD.into()),
        Weight::Display => FontFamily::Name(FAMILY_DISPLAY.into()),
    };
    FontId::new(size, family)
}

pub fn regular(size: f32) -> FontId {
    font(size, Weight::Regular)
}
pub fn medium(size: f32) -> FontId {
    font(size, Weight::Medium)
}
pub fn semibold(size: f32) -> FontId {
    font(size, Weight::Semibold)
}

/// Page title.
pub fn large_title() -> FontId {
    font(28.0, Weight::Display)
}
/// The big active-DPI number, the pairing countdown.
pub fn figure() -> FontId {
    font(40.0, Weight::Display)
}
/// Sheet, alert and state-screen titles.
pub fn sheet_title() -> FontId {
    semibold(17.0)
}
/// The device name.
pub fn headline() -> FontId {
    semibold(15.0)
}
/// Row labels, values, paragraphs.
pub fn body() -> FontId {
    regular(14.0)
}
/// Neutral and plain buttons, the selected sidebar row.
pub fn body_medium() -> FontId {
    medium(14.0)
}
/// Primary buttons, the chosen segment.
pub fn body_semibold() -> FontId {
    semibold(14.0)
}
/// Section headers.
pub fn section() -> FontId {
    semibold(13.0)
}
/// Section footers, row sub-labels, captions. Explanatory text is never smaller.
pub fn footnote() -> FontId {
    regular(12.0)
}
/// The status pills' text.
pub fn footnote_medium() -> FontId {
    medium(12.0)
}
/// Badges, key caps, the number inside a small tile. Nothing is smaller.
pub fn caption() -> FontId {
    medium(11.0)
}
/// Hex, radio address, file paths, the core's English details.
pub fn mono() -> FontId {
    FontId::monospace(12.5)
}

// ---------------------------------------------------------------------------
// Metrics (points, on a 4 px grid)

pub const WINDOW_SIZE: Vec2 = Vec2::new(940.0, 640.0);
pub const WINDOW_MIN_SIZE: Vec2 = Vec2::new(820.0, 560.0);

pub const SIDEBAR_WIDTH: f32 = 216.0;
pub const CONTENT_MARGIN: f32 = 24.0;
pub const CONTENT_MAX_WIDTH: f32 = 720.0;
pub const CONTENT_TOP: f32 = 20.0;
pub const CONTENT_BOTTOM: f32 = 24.0;
/// Title block to the first group.
pub const TITLE_GAP: f32 = 20.0;
/// Large title to its one-line description.
pub const TITLE_DESCRIPTION_GAP: f32 = 4.0;
pub const GROUP_GAP: f32 = 24.0;
/// Section header to card.
pub const HEADER_GAP: f32 = 8.0;
/// Card to footer.
pub const FOOTER_GAP: f32 = 6.0;

pub const CARD_RADIUS: u8 = 12;
pub const ROW_MIN_HEIGHT: f32 = 44.0;
pub const ROW_PAD_X: f32 = 16.0;
/// Vertical padding of rows with a sub-label.
pub const ROW_PAD_Y: f32 = 10.0;
/// Minimum gap between a row's label and its control or value.
pub const ROW_GAP: f32 = 12.0;
/// Leading tile or circle to the label.
pub const ROW_LEAD_GAP: f32 = 12.0;

/// Buttons in rows, text and number fields, segmented controls.
pub const CONTROL_HEIGHT: f32 = 30.0;
/// Buttons in sheets and the floating bar.
pub const CONTROL_HEIGHT_LARGE: f32 = 34.0;
/// The action button inside a notice, so a notice with one is as tall as one without.
pub const CONTROL_HEIGHT_COMPACT: f32 = 26.0;
pub const CONTROL_RADIUS: u8 = 8;
pub const THUMB_RADIUS: u8 = 6;
pub const BUTTON_PAD_X: f32 = 14.0;
pub const BUTTON_MIN_WIDTH: f32 = 64.0;
pub const SWITCH_SIZE: Vec2 = Vec2::new(42.0, 26.0);
pub const SWITCH_KNOB: f32 = 22.0;
pub const SLIDER_TRACK: f32 = 4.0;
pub const SLIDER_KNOB: f32 = 20.0;
pub const ICON_BUTTON: f32 = 28.0;
pub const ICON_BUTTON_RADIUS: u8 = 6;
/// The glyph inside icon buttons, notices and rows.
pub const GLYPH: f32 = 16.0;
pub const SELECTION_CIRCLE: f32 = 20.0;
pub const PENDING_DOT: f32 = 6.0;
/// The narrowest label column of a DPI stage row ("Estágio 7"), so every stage's
/// slider starts at the same x (Inter's digits are proportional).
pub const STAGE_LABEL_W: f32 = 72.0;
/// A slider row (`Group::slider`): the slider, and its value right-aligned after it.
pub const ROW_SLIDER_W: f32 = 200.0;
pub const ROW_VALUE_W: f32 = 64.0;
/// A row with a segmented control across its width under the label (`Group::segmented`).
pub const SEGMENTED_ROW_HEIGHT: f32 = 84.0;

pub const SIDEBAR_ROW_HEIGHT: f32 = 34.0;
pub const SIDEBAR_ROW_RADIUS: u8 = 8;
pub const SIDEBAR_INSET: f32 = 10.0;
pub const SIDEBAR_TILE: f32 = 24.0;
pub const SIDEBAR_TILE_RADIUS: u8 = 6;
pub const SIDEBAR_GLYPH: f32 = 15.0;
pub const SIDEBAR_LABEL_GAP: f32 = 10.0;
pub const SIDEBAR_ROW_GAP: f32 = 2.0;
pub const SIDEBAR_GROUP_GAP: f32 = 14.0;

pub const SHEET_RADIUS: u8 = 14;
pub const SHEET_PAD: i8 = 22;
pub const SHEET_ALERT_WIDTH: f32 = 420.0;
pub const SHEET_FORM_WIDTH: f32 = 460.0;
pub const SHEET_PAIRING_WIDTH: f32 = 500.0;
pub const SHEET_PICKER_WIDTH: f32 = 600.0;
/// The sheet's top edge below the window top, when it fits.
pub const SHEET_TOP: f32 = 64.0;
pub const SHEET_BUTTON_GAP: f32 = 8.0;
pub const POPOVER_RADIUS: u8 = 10;
pub const MENU_ROW_HEIGHT: f32 = 30.0;
pub const TOOLTIP_RADIUS: u8 = 6;
pub const NOTICE_RADIUS: u8 = 10;
/// A one-line notice, with or without an action.
pub const NOTICE_HEIGHT: f32 = 40.0;

pub const FOCUS_WIDTH: f32 = 2.0;
/// The ring sits this far outside the control (inside for rows and segments).
pub const FOCUS_GAP: f32 = 2.0;

pub const BAR_HEIGHT: f32 = 52.0;
pub const BAR_RADIUS: u8 = 14;
pub const BAR_PAD: f32 = 16.0;
/// Bar to the bottom edge of the content pane.
pub const BAR_MARGIN: f32 = 16.0;
pub const BAR_MIN_WIDTH: f32 = 420.0;
/// How far the bar rises as it fades in.
pub const BAR_RISE: f32 = 12.0;
pub const BAR_PROGRESS: f32 = 3.0;

pub const PILL_HEIGHT: f32 = 24.0;
pub const BADGE_HEIGHT: f32 = 20.0;
pub const KEYCAP_HEIGHT: f32 = 22.0;
pub const KEYCAP_RADIUS: u8 = 5;
pub const TILE_SMALL: f32 = 24.0;
pub const TILE_MEDIUM: f32 = 28.0;
pub const DEVICE_TILE: f32 = 36.0;
pub const STATE_TILE: f32 = 64.0;
pub const STATE_GLYPH: f32 = 30.0;
pub const STATE_TEXT_WIDTH: f32 = 380.0;
pub const PROGRESS_HEIGHT: f32 = 4.0;
pub const SPINNER: f32 = 16.0;
pub const MONO_WELL_MAX_HEIGHT: f32 = 160.0;

// ---------------------------------------------------------------------------
// Motion: short and functional, cubic ease-out, always through egui's `animate_*`
// helpers so a window at rest repaints zero times.

pub mod motion {
    use super::*;

    /// Hover and pressed fills.
    pub const HOVER: f32 = 0.08;
    /// Switch knob, disclosure chevron, the floating bar.
    pub const QUICK: f32 = 0.15;
    /// Segmented thumb, sidebar selection, sheets, the page change, the progress line.
    pub const STANDARD: f32 = 0.18;
    /// How long a success message ("Salvo no mouse") stays before it fades. Not an
    /// animation: it holds under reduced motion too.
    pub const HOLD: f32 = 2.5;

    static REDUCED: AtomicBool = AtomicBool::new(false);

    /// Windows has animation effects off: every duration becomes zero. Set once at
    /// start, before `theme::apply`.
    pub fn set_reduced(reduced: bool) {
        REDUCED.store(reduced, Ordering::Relaxed);
    }

    pub fn reduced() -> bool {
        REDUCED.load(Ordering::Relaxed)
    }

    /// The duration to animate with: zero under reduced motion.
    pub fn duration(secs: f32) -> f32 {
        duration_for(secs, reduced())
    }

    /// `duration` for a given setting (tests use it without touching the global flag).
    pub fn duration_for(secs: f32, reduced: bool) -> f32 {
        if reduced { 0.0 } else { secs }
    }

    pub fn ease(t: f32) -> f32 {
        egui::emath::easing::cubic_out(t)
    }

    /// 0..1 towards `on`, eased. Requests repaints only while in flight.
    pub fn animate(ctx: &egui::Context, id: Id, on: bool, secs: f32) -> f32 {
        ctx.animate_bool_with_time_and_easing(id, on, duration(secs), ease)
    }

    #[derive(Clone, Copy)]
    struct Tween {
        from: f32,
        to: f32,
        epoch: u64,
    }

    /// An eased tween of any value towards `target` (the first call returns it at
    /// once). A new target starts from where the old tween is now.
    pub fn animate_value(ctx: &egui::Context, id: Id, target: f32, secs: f32) -> f32 {
        let secs = duration(secs);
        let progress = |epoch: u64| ctx.animate_value_with_time(id.with(epoch), 1.0, secs);
        let Some(mut tw) = ctx.data(|d| d.get_temp::<Tween>(id)) else {
            ctx.data_mut(|d| d.insert_temp(id, Tween { from: target, to: target, epoch: 0 }));
            return target;
        };
        if tw.to != target {
            let shown = tw.from + (tw.to - tw.from) * ease(progress(tw.epoch));
            tw = Tween { from: shown, to: target, epoch: tw.epoch + 1 };
            ctx.data_mut(|d| d.insert_temp(id, tw));
            // A fresh id starts at 0, then runs to 1.
            ctx.animate_value_with_time(id.with(tw.epoch), 0.0, secs);
        }
        tw.from + (tw.to - tw.from) * ease(progress(tw.epoch))
    }

    /// Like `animate`, but the first call starts from off, so something that is shown
    /// from its first pass still fades in (egui returns the target on first sight).
    pub fn animate_in(ctx: &egui::Context, id: Id, on: bool, secs: f32) -> f32 {
        let seen = id.with("seen");
        if ctx.data(|d| d.get_temp::<bool>(seen)).is_none() {
            ctx.data_mut(|d| d.insert_temp(seen, true));
            ctx.animate_bool_with_time(id, false, 0.0);
        }
        animate(ctx, id, on, secs)
    }

    /// 0..1 since `id` started being drawn: a fade-in for things that appear (sheets,
    /// the floating bar, a new page). Something not drawn in the previous pass counts
    /// as appearing again.
    pub fn appear(ctx: &egui::Context, id: Id, secs: f32) -> f32 {
        #[derive(Clone, Copy)]
        struct Seen {
            pass: u64,
            epoch: u64,
        }
        let pass = ctx.cumulative_pass_nr();
        let seen = ctx.data(|d| d.get_temp::<Seen>(id));
        let fresh = seen.is_none_or(|s| s.pass + 1 < pass);
        let epoch = match seen {
            Some(s) if fresh => s.epoch + 1,
            Some(s) => s.epoch,
            None => 0,
        };
        ctx.data_mut(|d| d.insert_temp(id, Seen { pass, epoch }));
        // A fresh id per appearance, set to 0 first so the fade runs from the start.
        let anim = id.with(("appear", epoch));
        if fresh {
            ctx.animate_bool_with_time(anim, false, 0.0);
        }
        animate(ctx, anim, true, secs)
    }
}

// ---------------------------------------------------------------------------
// Shadows: two layers, a tight contact shadow and a wide soft one, from `t.shadow`.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Elevation {
    /// Switch and slider knobs, the segmented thumb.
    Knob,
    /// Popovers, menus, tooltips.
    Popover,
    /// The floating bar.
    Bar,
    /// Sheets.
    Sheet,
}

pub fn shadows(t: &Tokens, e: Elevation) -> [Shadow; 2] {
    let a = f32::from(t.shadow.a()) / 255.0;
    let layer = |offset: i8, blur: u8, share: f32| Shadow {
        offset: [0, offset],
        blur,
        spread: 0,
        color: Color32::from_black_alpha((a * share * 255.0).round() as u8),
    };
    match e {
        // A visible contact shadow: a white knob on a light track separates by it.
        Elevation::Knob => [layer(1, 1, 0.55), layer(3, 8, 0.65)],
        Elevation::Popover => [layer(1, 3, 0.35), layer(6, 20, 0.55)],
        Elevation::Bar => [layer(1, 3, 0.35), layer(8, 28, 0.6)],
        Elevation::Sheet => [layer(2, 6, 0.4), layer(16, 44, 0.7)],
    }
}

/// Paint the layered shadow of a rounded rect; paint the opaque body over it.
pub fn paint_shadow(p: &Painter, t: &Tokens, rect: Rect, radius: impl Into<CornerRadius>, e: Elevation) {
    let radius = radius.into();
    for s in shadows(t, e) {
        p.add(s.as_shape(rect, radius));
    }
}


// ---------------------------------------------------------------------------
// The egui style

/// The egui style for the given tokens: scroll bars, text fields, selection,
/// popups and tooltips pick their look from here.
pub fn apply(ctx: &egui::Context, t: &Tokens) {
    let theme = if t.dark { Theme::Dark } else { Theme::Light };
    ctx.style_mut_of(theme, |style| {
        style.text_styles = [
            (TextStyle::Small, footnote()),
            (TextStyle::Body, body()),
            (TextStyle::Button, body_medium()),
            (TextStyle::Heading, sheet_title()),
            (TextStyle::Monospace, mono()),
        ]
        .into();
        style.spacing.item_spacing = Vec2::new(8.0, 8.0);
        style.spacing.button_padding = Vec2::new(BUTTON_PAD_X, 6.0);
        style.spacing.interact_size = Vec2::new(ICON_BUTTON, CONTROL_HEIGHT);
        style.spacing.window_margin = Margin::same(SHEET_PAD);
        // Tooltips use the menu frame.
        style.spacing.menu_margin = Margin::symmetric(10, 6);
        style.spacing.tooltip_width = 320.0;

        let scroll = &mut style.spacing.scroll;
        scroll.floating = true;
        scroll.bar_width = 6.0;
        scroll.floating_width = 6.0;
        scroll.floating_allocated_width = 0.0;
        scroll.handle_min_length = 24.0;
        scroll.bar_inner_margin = 3.0;
        scroll.bar_outer_margin = 3.0;
        scroll.foreground_color = false;
        scroll.dormant_background_opacity = 0.0;
        scroll.active_background_opacity = 0.0;
        scroll.interact_background_opacity = 0.0;
        scroll.dormant_handle_opacity = 0.0;
        scroll.active_handle_opacity = 1.0;
        scroll.interact_handle_opacity = 1.0;
        // No gradient over the scrolled content: the scroll bar shows that it goes on.
        scroll.fade = egui::style::ScrollFadeStyle { strength: 0.0, size: 0.0 };

        // Built-in fades (popups, tooltips, scroll bars) follow the motion setting.
        style.animation_time = motion::duration(motion::STANDARD);
        style.interaction.selectable_labels = false; // no copy, no clipboard
        style.interaction.tooltip_delay = 0.5;

        let v = &mut style.visuals;
        v.dark_mode = t.dark;
        v.override_text_color = None;
        v.panel_fill = t.window;
        v.window_fill = t.card;
        v.window_stroke = t.edge();
        v.window_corner_radius = CornerRadius::same(SHEET_RADIUS);
        v.menu_corner_radius = CornerRadius::same(TOOLTIP_RADIUS);
        let [_, wide] = shadows(t, Elevation::Popover);
        v.window_shadow = wide;
        v.popup_shadow = wide;
        v.extreme_bg_color = t.window;
        // Our fields paint their own fill.
        v.text_edit_bg_color = Some(Color32::TRANSPARENT);
        v.faint_bg_color = t.fill;
        v.code_bg_color = t.fill;
        v.hyperlink_color = t.accent_text;
        v.warn_fg_color = t.warning;
        v.error_fg_color = t.danger;
        v.selection.bg_fill = t.accent_text.gamma_multiply(0.30);
        v.selection.stroke = Stroke::new(1.0, t.text_primary);
        v.text_cursor.stroke = Stroke::new(2.0, t.accent_text);
        v.text_cursor.blink = false; // a blinking caret would repaint forever
        v.weak_text_color = Some(t.text_secondary);
        // Dark text on a light background renders thin and light text on dark renders
        // heavy; these curves give both themes a similar weight (judged on screenshots).
        v.text_options.color_transfer_function = if t.dark {
            FontColorTransferFunction::Gamma(0.85)
        } else {
            FontColorTransferFunction::Gamma(0.7)
        };

        // The scroll handle takes its colour and radius from these.
        let w = &mut v.widgets;
        for (wv, bg) in [
            (&mut w.noninteractive, t.card),
            (&mut w.inactive, t.fill_strong),
            (&mut w.hovered, t.fill_strong),
            (&mut w.active, t.fill_strong),
            (&mut w.open, t.fill_strong),
        ] {
            wv.bg_fill = bg;
            wv.weak_bg_fill = bg;
            wv.bg_stroke = Stroke::NONE;
            wv.fg_stroke = Stroke::new(1.0, t.text_primary);
            wv.corner_radius = CornerRadius::same(3);
            wv.expansion = 0.0;
        }
        w.noninteractive.fg_stroke = Stroke::new(1.0, t.text_secondary);
    });
}

// ---------------------------------------------------------------------------
// WCAG contrast

#[cfg(test)]
fn channel(c: u8) -> f64 {
    let c = f64::from(c) / 255.0;
    if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
}

/// Relative luminance of an opaque colour.
#[cfg(test)]
pub fn luminance(c: Color32) -> f64 {
    0.2126 * channel(c.r()) + 0.7152 * channel(c.g()) + 0.0722 * channel(c.b())
}

/// `fg` drawn over the opaque `bg` (premultiplied alpha, as egui stores it): the
/// contrast tests, and the opaque colour a knockout stroke must match.
pub fn over(fg: Color32, bg: Color32) -> Color32 {
    let a = u16::from(fg.a());
    let mix = |f: u8, b: u8| (u16::from(f) + u16::from(b) * (255 - a) / 255).min(255) as u8;
    Color32::from_rgb(mix(fg.r(), bg.r()), mix(fg.g(), bg.g()), mix(fg.b(), bg.b()))
}

#[cfg(test)]
pub fn contrast(fg: Color32, bg: Color32) -> f64 {
    let (a, b) = (luminance(over(fg, bg)), luminance(bg));
    let (hi, lo) = if a > b { (a, b) } else { (b, a) };
    (hi + 0.05) / (lo + 0.05)
}

/// Each tone's glyph and text colour with its tint.
#[cfg(test)]
fn tones(t: &Tokens) -> [(&'static str, Color32, Color32); 4] {
    [
        ("accent_text", t.accent_text, t.tint_info),
        ("success", t.success, t.tint_success),
        ("warning", t.warning, t.tint_warning),
        ("danger", t.danger, t.tint_danger),
    ]
}

/// The opaque backgrounds of the window, by name.
#[cfg(test)]
struct Backgrounds {
    window: Color32,
    card: Color32,
    bar: Color32,
    row_hover: Color32,
    row_pressed: Color32,
    sidebar_hover: Color32,
    field: Color32,
    field_on_window: Color32,
    field_on_bar: Color32,
    neutral_hover: Color32,
    neutral_hover_on_bar: Color32,
    neutral_pressed: Color32,
    neutral_pressed_on_bar: Color32,
    neutral_pressed_on_window: Color32,
}

#[cfg(test)]
impl Backgrounds {
    fn of(t: &Tokens) -> Self {
        Backgrounds {
            window: t.window,
            card: t.card,
            bar: t.bar,
            row_hover: over(t.row_hover, t.card),
            row_pressed: over(t.row_pressed, t.card),
            sidebar_hover: over(t.row_hover, t.window),
            field: over(t.fill, t.card),
            field_on_window: over(t.fill, t.window),
            field_on_bar: over(t.fill, t.bar),
            neutral_hover: over(t.fill_strong, t.card),
            neutral_hover_on_bar: over(t.fill_strong, t.bar),
            neutral_pressed: over(t.neutral_pressed, t.card),
            neutral_pressed_on_bar: over(t.neutral_pressed, t.bar),
            neutral_pressed_on_window: over(t.neutral_pressed, t.window),
        }
    }
}

/// Text and glyphs with the ratio they need, on every background each one is really
/// drawn on.
///
/// Policy (spec section 2):
/// - Text and glyphs that carry meaning: 4.5:1. `text_primary`: 7:1. White on
///   `accent`, its hover and pressed shades and on `danger_fill*`: 4.5:1.
/// - Focus ring, slider fill, checkmark, pending dot, selection pill and the glyph of a
///   notice against their background: 3:1 (`component_pairs`).
/// - Apple-style control chrome (switch tracks, the raised segment thumb, card edges,
///   sidebar tiles) follows the iOS look and is exempt from 3:1. In exchange a state
///   is never shown by colour alone: a switch also moves its knob, the chosen segment
///   is also semibold and raised, a chosen item also has a checkmark. This replaces
///   the old "switch knob off" and "selected segment outline" pairs; the old border
///   tests went with the borders.
/// - `text_tertiary` is never used for text a user needs to read, so it is not listed.
#[cfg(test)]
pub fn text_pairs(t: &Tokens) -> Vec<(String, Color32, Color32, f64)> {
    let b = Backgrounds::of(t);
    let mut v = Vec::new();
    let mut on = |what: &str, c: Color32, bgs: &[(&str, Color32)], need: f64| {
        for (n, bg) in bgs {
            v.push((format!("{what} on {n}"), c, *bg, need));
        }
    };
    // Primary text: everywhere, including inside neutral buttons and fields.
    on(
        "text_primary",
        t.text_primary,
        &[
            ("window", b.window),
            ("card", b.card),
            ("bar", b.bar),
            ("row_hover", b.row_hover),
            ("row_pressed", b.row_pressed),
            ("sidebar hover", b.sidebar_hover),
            ("field", b.field),
            ("field on window", b.field_on_window),
            ("neutral on bar", b.field_on_bar),
            ("neutral hover", b.neutral_hover),
            ("neutral hover on bar", b.neutral_hover_on_bar),
            ("neutral pressed", b.neutral_pressed),
            ("neutral pressed on bar", b.neutral_pressed_on_bar),
            ("neutral pressed on window", b.neutral_pressed_on_window),
            ("thumb", t.thumb),
        ],
        7.0,
    );
    // Values, headers, footers, units and placeholders in fields, small tiles.
    on(
        "text_secondary",
        t.text_secondary,
        &[
            ("window", b.window),
            ("card", b.card),
            ("bar", b.bar),
            ("row_hover", b.row_hover),
            ("row_pressed", b.row_pressed),
            ("field", b.field),
            ("field on window", b.field_on_window),
        ],
        4.5,
    );
    // Plain buttons, action rows, disclosure titles; on their hover and press tints.
    let accent_plain = [
        ("window", b.window),
        ("card", b.card),
        ("row_hover", b.row_hover),
        ("row_pressed", b.row_pressed),
        ("its hover over card", over(t.tint_hover(t.accent_text), b.card)),
        ("its press over card", over(t.tint_pressed(t.accent_text), b.card)),
        ("its hover over window", over(t.tint_hover(t.accent_text), b.window)),
        ("its press over window", over(t.tint_pressed(t.accent_text), b.window)),
        ("its badge tint", over(t.tint_info, b.card)),
    ];
    on("accent_text", t.accent_text, &accent_plain, 4.5);
    // Destructive rows and plain buttons (on cards), broken-rule words in the bar.
    let danger = [
        ("window", b.window),
        ("card", b.card),
        ("bar", b.bar),
        ("row_hover", b.row_hover),
        ("row_pressed", b.row_pressed),
        ("its hover over card", over(t.tint_hover(t.danger), b.card)),
        ("its press over card", over(t.tint_pressed(t.danger), b.card)),
        ("its badge tint", over(t.tint_danger, b.card)),
    ];
    on("danger", t.danger, &danger, 4.5);
    on("success", t.success, &[("window", b.window), ("card", b.card), ("bar", b.bar), ("its badge tint", over(t.tint_success, b.card))], 4.5);
    // The demo badge sits on the window, other badges on cards.
    on(
        "warning",
        t.warning,
        &[("window", b.window), ("card", b.card), ("its badge tint", over(t.tint_warning, b.card)), ("its badge tint over window", over(t.tint_warning, b.window))],
        4.5,
    );
    // Notices (on the window on pages, on the card in sheets): primary text on each
    // tint, and a plain action (accent_text) at rest, hovered and pressed. Badge text
    // on the tints is listed with each tone above.
    for (name, _, tint) in tones(t) {
        for (n, base) in [("window", b.window), ("card", b.card)] {
            let bg = over(tint, base);
            on(&format!("text_primary on the {name} tint over {n}"), t.text_primary, &[("rest", bg)], 7.0);
            on(
                &format!("notice action on the {name} tint over {n}"),
                t.accent_text,
                &[("rest", bg), ("hover", over(t.notice_hover, bg)), ("pressed", over(t.notice_pressed, bg))],
                4.5,
            );
        }
    }
    for (name, bg) in [
        ("accent", t.accent),
        ("accent_hover", t.accent_hover),
        ("accent_pressed", t.accent_pressed),
        ("danger_fill", t.danger_fill),
        ("danger_fill_hover", t.danger_fill_hover),
        ("danger_fill_pressed", t.danger_fill_pressed),
    ] {
        v.push((format!("on_accent on {name}"), t.on_accent, bg, 4.5));
    }
    v
}

/// Non-text marks that carry meaning: 3:1 against what they are drawn on.
#[cfg(test)]
pub fn component_pairs(t: &Tokens) -> Vec<(String, Color32, Color32, f64)> {
    let b = Backgrounds::of(t);
    let mut v = Vec::new();
    for (n, bg) in [("window", b.window), ("card", b.card), ("bar", b.bar), ("field", b.field), ("row_hover", b.row_hover)] {
        v.push((format!("focus ring on {n}"), t.accent_text, bg, 3.0));
    }
    for (n, bg) in [("window", b.window), ("card", b.card), ("bar", b.bar), ("row_hover", b.row_hover), ("row_pressed", b.row_pressed)] {
        v.push((format!("checkmark and pending dot on {n}"), t.accent_text, bg, 3.0));
    }
    v.push(("slider fill on card".into(), t.accent_text, b.card, 3.0));
    v.push(("pending dot on the selected sidebar row".into(), t.on_accent, t.accent, 3.0));
    v.push(("selection pill on window".into(), t.accent, b.window, 3.0));
    v.push(("chosen selection circle on card".into(), t.accent, b.card, 3.0));
    // The battery glyph's three tiers (`widgets::battery_color`) on the status pill.
    for p in [5, 15, 80] {
        v.push((format!("battery glyph at {p} % on the status pill"), crate::widgets::battery_color(t, p), over(t.fill, b.window), 3.0));
    }
    for (name, c, tint) in tones(t) {
        for (n, bg) in [("window", b.window), ("card", b.card)] {
            v.push((format!("{name} notice glyph on its tint over {n}"), c, over(tint, bg), 3.0));
        }
    }
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_ratios() {
        assert!((contrast(Color32::BLACK, Color32::WHITE) - 21.0).abs() < 0.01);
        assert!((contrast(Color32::WHITE, Color32::WHITE) - 1.0).abs() < 0.001);
        // composited alpha: black at 50 % over white is mid grey
        let grey = over(Color32::from_black_alpha(128), Color32::WHITE);
        assert!((i32::from(grey.r()) - 127).abs() <= 1);
        // the const rgba helper matches egui's own premultiplication
        let c = rgba(118, 118, 128, 0.24);
        let e = Color32::from_rgba_unmultiplied(118, 118, 128, 61);
        assert_eq!(c.a(), e.a());
        assert!((i32::from(c.r()) - i32::from(e.r())).abs() <= 1);
    }

    #[test]
    fn every_token_pair_in_use_passes_wcag() {
        let mut failures = Vec::new();
        for (name, t) in [("dark", &DARK), ("light", &LIGHT)] {
            for (what, fg, back, need) in text_pairs(t).into_iter().chain(component_pairs(t)) {
                let c = contrast(fg, back);
                if c < need {
                    failures.push(format!("{name}: {what} is {c:.2}, needs {need}"));
                }
            }
        }
        assert!(failures.is_empty(), "{}", failures.join("\n"));
    }

    #[test]
    fn reduced_motion_zeroes_every_duration() {
        // Not through the global flag: other tests animate in parallel.
        for d in [motion::HOVER, motion::QUICK, motion::STANDARD] {
            assert_eq!(motion::duration_for(d, true), 0.0);
            assert_eq!(motion::duration_for(d, false), d);
        }
    }

    #[test]
    fn shadows_are_layered_and_soft() {
        for t in [&DARK, &LIGHT] {
            for e in [Elevation::Knob, Elevation::Popover, Elevation::Bar, Elevation::Sheet] {
                let [tight, wide] = shadows(t, e);
                assert!(tight.blur < wide.blur && tight.offset[1] < wide.offset[1]);
                assert!(tight.color.a() > 0 && wide.color.a() > 0);
            }
        }
    }
}
