//! The About page: the app and its version, privacy, the mouse (while one is
//! connected), the files rvt keeps on this computer, and credits. It needs no mouse.

use crate::app::{App, Conn};
use crate::i18n::S;
use crate::icons::Icon;
use crate::prefs;
use crate::shot::PageState;
use crate::theme::{self, ROW_PAD_X, Tokens};
use crate::widgets::{self as w, RowOpts, Tile, TileContent, Tone};
use eframe::egui::text::{LayoutJob, TextFormat, TextWrapping};
use eframe::egui::{Key, Modifiers, Rect, Sense, Ui, Vec2, pos2, vec2};
use rvt::protocol;

/// Screenshot states of this page (`--state`).
pub const SHOT_STATES: &[PageState] = &[];

/// Names in the credits: the same in every language.
const PROTOCOL_SOURCE: &str = "pedro3z0/rapoo-software-linux";
const FONT_NAME: &str = "Inter";
const FONT_LICENSE: &str = "SIL OFL 1.1";

/// The app tile of the hero, like the device tile and the window icon.
const APP_TILE: f32 = 64.0;
/// The tile to the name, and the name to the version.
const HERO_GAP: f32 = 12.0;
const HERO_LINE_GAP: f32 = 2.0;
/// A file row: the path, the sub-label under it, and the space around them.
const FILE_SUB_GAP: f32 = 2.0;

impl App {
    pub fn page_about(&mut self, ui: &mut Ui, t: &Tokens) {
        self.about_keys(ui);
        self.about_hero(ui, t);
        ui.add_space(theme::GROUP_GAP);

        w::group(ui, t, Some(self.tr(S::PrivacyGroup)), Some(self.tr(S::Privacy)), |ui, g| {
            for (label, sub) in [(S::NoNetwork, S::NoNetworkSub), (S::NoLogin, S::NoLoginSub), (S::NoTelemetry, S::NoTelemetrySub)] {
                let lead = Tile::tone(t, TileContent::Icon(Icon::Success), Tone::Success, theme::TILE_MEDIUM);
                g.control(ui, self.tr(label), 0.0, RowOpts { sub: Some(self.tr(sub)), lead: Some(lead), ..Default::default() }, |_| ());
            }
        });
        ui.add_space(theme::GROUP_GAP);

        // The firmware left the sidebar header: it is read here, while a mouse answers.
        if let (Conn::Connected, Some(c)) = (&self.conn, &self.connection) {
            let firmware = protocol::format_version(u32::from(c.info.mouse_version));
            let (_, model) = self.device_name();
            w::group(ui, t, Some(self.tr(S::AboutMouseGroup)), None, |ui, g| {
                g.value(ui, self.tr(S::AboutModel), &model, RowOpts::default());
                g.value(ui, self.tr(S::AboutFirmware), &firmware, RowOpts::default());
            });
            ui.add_space(theme::GROUP_GAP);
        }

        w::group(ui, t, Some(self.tr(S::FilesCard)), Some(self.tr(S::FilesHelp)), |ui, g| {
            for (i, (path, what)) in [(crate::backup_ui::DISPLAY_FOLDER, S::FileBackups), (prefs::DISPLAY_PATH, S::FilePrefs)].into_iter().enumerate() {
                file_row(ui, t, g, i, path, self.tr(what));
            }
        });
        ui.add_space(theme::GROUP_GAP);

        let font = self.fill(S::CreditFont, &[FONT_LICENSE]);
        w::group(ui, t, Some(self.tr(S::CreditsCard)), None, |ui, g| {
            for (label, sub) in [(PROTOCOL_SOURCE, self.tr(S::Credits)), (FONT_NAME, font.as_str()), (self.tr(S::AppCard), self.tr(S::CreditRvt))] {
                g.control(ui, label, 0.0, RowOpts { sub: Some(sub), ..Default::default() }, |_| ());
            }
        });
    }

    /// This page has no control to take the focus and follow it down, and egui's scroll
    /// areas have no keys: Page Down and Page Up move the page by a screen, less one row
    /// that stays in view, and so do Space and Shift+Space while nothing has the focus
    /// (a focused button keeps its Space). Only when no sheet or field owns the keys.
    fn about_keys(&self, ui: &Ui) {
        if self.keys_taken(ui.ctx()) {
            return;
        }
        let free = ui.memory(|m| m.focused()).is_none();
        let steps = ui.input_mut(|i| {
            let mut n = i.count_and_consume_key(Modifiers::NONE, Key::PageDown) as f32;
            n -= i.count_and_consume_key(Modifiers::NONE, Key::PageUp) as f32;
            if free {
                // Shift+Space first: Space alone would match it too.
                n -= i.count_and_consume_key(Modifiers::SHIFT, Key::Space) as f32;
                n += i.count_and_consume_key(Modifiers::NONE, Key::Space) as f32;
            }
            n
        });
        if steps != 0.0 {
            let screen = (ui.clip_rect().height() - theme::ROW_MIN_HEIGHT).max(theme::ROW_MIN_HEIGHT);
            ui.scroll_with_delta(vec2(0.0, -steps * screen));
        }
    }

    /// The app tile, "rvt" and the version, centred under the page title.
    fn about_hero(&self, ui: &mut Ui, t: &Tokens) {
        let width = ui.available_width().max(1.0);
        let name = w::galley(ui, self.tr(S::AppCard), theme::large_title(), t.text_primary, width);
        let version = w::galley(ui, self.fill(S::Version, &[env!("CARGO_PKG_VERSION")]), theme::body(), t.text_secondary, width);
        let h = APP_TILE + HERO_GAP + name.size().y + HERO_LINE_GAP + version.size().y;
        let (rect, _) = ui.allocate_exact_size(vec2(width, h), Sense::hover());
        let cx = rect.center().x;
        let tile = Rect::from_center_size(pos2(cx, rect.top() + APP_TILE / 2.0), Vec2::splat(APP_TILE));
        w::paint_tile(ui.painter(), tile, &Tile::solid(t, TileContent::Icon(Icon::Mouse), t.accent, APP_TILE), None);
        let top = tile.bottom() + HERO_GAP;
        let at = Rect::from_min_size(pos2((cx - name.size().x / 2.0).round(), top), name.size());
        let below = top + name.size().y + HERO_LINE_GAP;
        w::paint_label(ui, at, name, t.text_primary, "about-name");
        let at = Rect::from_min_size(pos2((cx - version.size().x / 2.0).round(), below), version.size());
        w::paint_label(ui, at, version, t.text_secondary, "about-version");
    }
}

/// A file rvt keeps: its path in mono (it wraps anywhere when the card is narrow) and,
/// under it, what the file holds.
fn file_row(ui: &mut Ui, t: &Tokens, g: &mut w::Group, i: usize, path: &str, what: &str) {
    let text_w = (ui.available_width() - 2.0 * ROW_PAD_X).max(1.0);
    let mut job = LayoutJob::single_section(path.to_owned(), TextFormat::simple(theme::mono(), t.text_primary));
    job.wrap = TextWrapping { max_width: text_w, break_anywhere: true, ..Default::default() };
    let gp = ui.painter().layout_job(job);
    let gs = w::galley(ui, what, theme::footnote(), t.text_secondary, text_w);
    let text_h = gp.size().y + FILE_SUB_GAP + gs.size().y;
    let h = (text_h + 2.0 * theme::ROW_PAD_Y).max(theme::ROW_MIN_HEIGHT);
    g.custom(ui, h, ROW_PAD_X, |ui, r| {
        let top = (r.center().y - text_h / 2.0).round();
        let x = r.left() + ROW_PAD_X;
        let sub_top = top + gp.size().y + FILE_SUB_GAP;
        let at = Rect::from_min_size(pos2(x, top), gp.size());
        w::paint_label(ui, at, gp, t.text_primary, &format!("file-{i}"));
        let at = Rect::from_min_size(pos2(x, sub_top), gs.size());
        w::paint_label(ui, at, gs, t.text_secondary, &format!("file-{i}-sub"));
    });
}

#[cfg(test)]
mod tests {
    use crate::shot::tests::{Harness, Role};
    use eframe::egui::{Key, Modifiers};

    /// What the page always says, with or without a mouse.
    fn complete(h: &mut Harness) -> Vec<String> {
        let labels: Vec<String> = h.nodes().into_iter().filter(|n| n.role == Role::Label).map(|n| n.name).collect();
        for text in [
            "rvt",
            &format!("Versão {}", env!("CARGO_PKG_VERSION")),
            "Sem rede",
            "Sem login",
            "Sem telemetria",
            "O rvt só fala com o mouse, pelo USB. Ele também confere se o app A HUB está aberto, sem guardar nada.",
            r"%LOCALAPPDATA%\rvt\backups",
            r"%LOCALAPPDATA%\rvt\gui.txt",
            "Idioma, tema e tamanho da janela.",
            "Esta janela não salva arquivos em nenhum outro lugar.",
            "pedro3z0/rapoo-software-linux",
            "Primeiro a documentar o protocolo do mouse. Licença MIT.",
            "A fonte desta janela. Licença SIL OFL 1.1.",
            "Código aberto. Licença MIT.",
        ] {
            assert!(labels.iter().any(|l| l == text), "{text:?} is on the page");
        }
        labels
    }

    #[test]
    fn with_a_mouse_the_model_and_firmware_show() {
        let mut h = Harness::new("about", "normal");
        let labels = complete(&mut h);
        assert!(labels.iter().any(|l| l == "Modelo: Rapoo VT7 MAX"), "{labels:?}");
        assert!(labels.iter().any(|l| l.starts_with("Firmware: ")));
    }

    #[test]
    fn without_a_mouse_the_page_is_complete_and_has_no_mouse_group() {
        let mut h = Harness::new("about", "notfound");
        assert_eq!(h.app.page, crate::app::Page::About);
        let labels = complete(&mut h);
        assert!(!labels.iter().any(|l| l == "Mouse" || l.starts_with("Modelo") || l.starts_with("Firmware")), "{labels:?}");
    }

    /// Where the label `name` starts, from the top of the window.
    fn top_of(h: &mut Harness, name: &str) -> f64 {
        h.ctx.enable_accesskit();
        let out = h.step(vec![]);
        let update = out.platform_output.accesskit_update.expect("an accessibility update");
        let node = update.nodes.iter().find(|(_, n)| n.value().or(n.label()).as_deref() == Some(name)).expect(name);
        node.1.bounds().expect("bounds").y0
    }

    fn settle(h: &mut Harness) {
        for _ in 0..20 {
            h.step(vec![]);
        }
    }

    /// The page has no control to follow, so its keys scroll it: Page Down shows the
    /// credits below the fold, Page Up goes back, and Space scrolls while nothing has
    /// the focus.
    #[test]
    fn the_keyboard_scrolls_the_page() {
        let mut h = Harness::new("about", "normal");
        assert_eq!(h.focused(), None);
        let start = top_of(&mut h, "Créditos");
        assert!(start > f64::from(crate::theme::WINDOW_SIZE.y), "the credits start below the fold");
        h.key(Key::PageDown, Modifiers::NONE);
        settle(&mut h);
        let down = top_of(&mut h, "Créditos");
        assert!(down < start - 200.0, "{start} then {down}");
        h.key(Key::PageUp, Modifiers::NONE);
        settle(&mut h);
        assert!((top_of(&mut h, "Créditos") - start).abs() < 1.0);
        h.key(Key::Space, Modifiers::NONE);
        settle(&mut h);
        assert!(top_of(&mut h, "Créditos") < start - 200.0);
        h.key(Key::Space, Modifiers::SHIFT);
        settle(&mut h);
        assert!((top_of(&mut h, "Créditos") - start).abs() < 1.0);
    }

    /// The window never shows the user's own folder.
    #[test]
    fn no_real_folder_is_shown() {
        let mut h = Harness::new("about", "normal");
        let user = std::env::var("LOCALAPPDATA").unwrap_or_default();
        for n in h.nodes() {
            assert!(user.is_empty() || !n.name.contains(&user), "{}", n.name);
        }
    }
}
