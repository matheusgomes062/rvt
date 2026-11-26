//! The Preferences page: the window's language and theme, and where they are kept. It
//! needs no mouse, so it stays reachable in every connection state.

use crate::app::App;
use crate::i18n::{Lang, S};
use crate::prefs::{self, ThemePref};
use crate::shot::PageState;
use crate::theme::{self, Tokens};
use crate::widgets::{self as w, RowOpts, Tone};
use eframe::egui::{Align, Layout, Rect, Ui, UiBuilder, ViewportCommand, pos2};

/// Screenshot states of this page (`--state`).
pub const SHOT_STATES: &[PageState] = &[PageState {
    name: "prefs-error",
    idle: true,
    setup: |s| {
        s.app.page = crate::app::Page::Preferences;
        s.app.prefs_error = Some("Access is denied. (os error 5)".into());
    },
}];

const THEMES: [ThemePref; 3] = [ThemePref::System, ThemePref::Light, ThemePref::Dark];

impl App {
    pub fn page_preferences(&mut self, ui: &mut Ui, t: &Tokens) {
        let mut lang = None;
        let mut theme_choice = None;
        w::section_header(ui, t, self.tr(S::AppearanceGroup));
        w::card_group(ui, t, |ui, g| {
            // Each language in its own words, so it can be found from the other one.
            let opts = vec!["Português".to_string(), "English".to_string()];
            let sel = Some(if self.lang == Lang::Pt { 0 } else { 1 });
            let label = self.tr(S::Language);
            let cw = w::segmented_width(ui, &opts);
            lang = g.control(ui, label, cw, RowOpts::default(), |ui| w::segmented(ui, t, "lang", &opts, &[true, true], sel, label));
            let opts = vec![self.tr(S::ThemeSystem).to_string(), self.tr(S::ThemeLight).to_string(), self.tr(S::ThemeDark).to_string()];
            let sel = THEMES.iter().position(|&p| p == self.prefs.theme);
            let label = self.tr(S::Theme);
            let cw = w::segmented_width(ui, &opts);
            theme_choice = g.control(ui, label, cw, RowOpts::default(), |ui| w::segmented(ui, t, "theme", &opts, &[true; 3], sel, label));
        });
        w::section_footer_path(ui, t, self.tr(S::PrefsWhere), prefs::DISPLAY_PATH);
        if let Some(e) = &self.prefs_error {
            // Close under the footer it is about; the disclosure's chevron on the text
            // edge of the column, like the footer above it.
            ui.add_space(12.0);
            w::notice(ui, t, Tone::Danger, self.tr(S::PrefsSaveFailed), None);
            ui.add_space(8.0);
            let r = ui.available_rect_before_wrap();
            let inset = Rect::from_min_max(pos2(r.left() + theme::ROW_PAD_X, r.top()), r.max);
            ui.scope_builder(UiBuilder::new().max_rect(inset).layout(Layout::top_down(Align::Min)), |ui| {
                ui.spacing_mut().item_spacing.y = 8.0;
                w::details(ui, t, "prefs-error", self.tr(S::TechDetails), e);
            });
        }
        if let Some(i) = lang {
            self.set_lang(if i == 0 { Lang::Pt } else { Lang::En });
            ui.ctx().send_viewport_cmd(ViewportCommand::Title(self.tr(S::WindowTitle).into()));
        }
        if let Some(i) = theme_choice {
            self.set_theme(ui.ctx(), THEMES[i]);
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::app::Page;
    use crate::i18n::Lang;
    use crate::shot::tests::{Harness, Role};
    use eframe::egui::Theme;

    /// Without a mouse the page is there, and its two controls work: the theme changes
    /// at once (the window recolours its title bar from the same theme), the language too.
    #[test]
    fn language_and_theme_change_without_a_mouse() {
        let mut h = Harness::new("preferences", "notfound");
        assert_eq!(h.app.page, Page::Preferences);
        assert!(h.find(Role::RadioGroup, "Idioma: Português").is_some());
        let dark = h.find(Role::RadioButton, "Tema: Escuro").expect("the dark segment");
        h.click(&dark);
        assert_eq!(h.app.prefs.theme, crate::prefs::ThemePref::Dark);
        assert_eq!(h.ctx.theme(), Theme::Dark);
        let english = h.find(Role::RadioButton, "Idioma: English").expect("the English segment");
        h.click(&english);
        assert_eq!(h.app.lang, Lang::En);
        assert!(h.find(Role::RadioGroup, "Theme: Dark").is_some());
    }
}
