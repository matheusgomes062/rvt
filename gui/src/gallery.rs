//! `--page gallery --state SHEET`: the design system on screenshot-only sheets, each
//! about 940 x 1000. Not reachable from the window. Interactive components are drawn
//! through their real functions with a forced `Look`, so every state shows at once.

use crate::i18n::{Lang, S};
use crate::icons::{self, Icon};
use crate::theme::{self, Tokens, tile};
use crate::widgets::{self as w, Bar, BarButton, BarLead, Group, Kind, Look, RowOpts, Scale, Tile, TileContent, Tone, Trailing};
use eframe::egui::{self, Align, Color32, Id, Layout, Rect, Sense, Ui, UiBuilder, Vec2, pos2, vec2};

pub const SIZE: (usize, usize) = (940, 1000);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sheet {
    Type,
    Colors,
    Icons,
    Controls,
    Rows,
    Recipes,
    Feedback,
    Bar,
    Shell,
    Sheet,
    Popovers,
}

impl Sheet {
    pub const NAMES: [&'static str; 11] =
        ["type", "colors", "icons", "controls", "rows", "recipes", "feedback", "bar", "shell", "sheet", "popovers"];
    const ALL: [Sheet; 11] = [
        Sheet::Type,
        Sheet::Colors,
        Sheet::Icons,
        Sheet::Controls,
        Sheet::Rows,
        Sheet::Recipes,
        Sheet::Feedback,
        Sheet::Bar,
        Sheet::Shell,
        Sheet::Sheet,
        Sheet::Popovers,
    ];

    /// The sheet named by `--state`; the default state shows the first one.
    pub fn from_name(name: &str) -> Option<Sheet> {
        if name == "normal" {
            return Some(Sheet::Type);
        }
        Self::NAMES.iter().position(|n| *n == name).map(|i| Self::ALL[i])
    }
}

pub fn draw(ui: &mut Ui, sheet: Sheet, lang: Lang) {
    let t = *Tokens::for_theme(ui.ctx().theme());
    let full = ui.max_rect();
    ui.painter().rect_filled(full, 0.0, t.window);
    let pt = lang == Lang::Pt;
    let inner = full.shrink2(vec2(theme::CONTENT_MARGIN, theme::CONTENT_TOP));
    w::place(ui, inner, Layout::top_down(Align::Min), |ui| match sheet {
        Sheet::Type => type_sheet(ui, &t),
        Sheet::Colors => colors_sheet(ui, &t),
        Sheet::Icons => icons_sheet(ui, &t),
        Sheet::Controls => controls_sheet(ui, &t),
        Sheet::Rows => rows_sheet(ui, &t),
        Sheet::Recipes => recipes_sheet(ui, &t),
        Sheet::Feedback => feedback_sheet(ui, &t),
        Sheet::Bar => bar_sheet(ui, &t, pt),
        Sheet::Shell | Sheet::Sheet | Sheet::Popovers => {}
    });
    match sheet {
        Sheet::Shell => shell_sheet(ui, &t, full),
        Sheet::Sheet => {
            shell_sheet(ui, &t, full);
            sheet_sheet(ui.ctx(), &t);
        }
        Sheet::Popovers => popovers_sheet(ui, &t, full),
        _ => {}
    }
}

fn caption(ui: &mut Ui, t: &Tokens, text: &str) {
    w::label(ui, text, theme::section(), t.text_secondary);
}


/// A child of `size` at the cursor, laid out left to right, centred vertically.
fn cell<R>(ui: &mut Ui, salt: impl std::hash::Hash + std::fmt::Debug, size: Vec2, add: impl FnOnce(&mut Ui) -> R) -> R {
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let mut child = ui.new_child(UiBuilder::new().id_salt(salt).max_rect(rect).layout(Layout::left_to_right(Align::Center)));
    add(&mut child)
}

fn hex(c: Color32) -> String {
    if c.a() == 255 {
        format!("#{:02X}{:02X}{:02X}", c.r(), c.g(), c.b())
    } else {
        let u = c.to_srgba_unmultiplied();
        format!("{},{},{} {:.0}%", u[0], u[1], u[2], f32::from(u[3]) / 2.55)
    }
}

// ---------------------------------------------------------------------------

fn type_sheet(ui: &mut Ui, t: &Tokens) {
    w::title_block(ui, t, "Tipografia", Some("Inter 4, variável; cada peso é uma família. Nada abaixo de 11 px."));
    let roles: [(&str, &str, egui::FontId, &str); 11] = [
        ("large_title", "28 · display 700", theme::large_title(), "Desempenho"),
        ("figure", "40 · display 700", theme::figure(), "3200 DPI"),
        ("sheet_title", "17 · 600", theme::sheet_title(), "Apagar o perfil 2?"),
        ("headline", "15 · 600", theme::headline(), "Rapoo VT7 MAX"),
        ("body", "14 · 400", theme::body(), "Taxa de sondagem · 8000 Hz · 0,7 mm"),
        ("body_medium", "14 · 500", theme::body_medium(), "Descartar · Salvar backup"),
        ("body_semibold", "14 · 600", theme::body_semibold(), "Aplicar 3 alterações"),
        ("section", "13 · 600", theme::section(), "Funções dos botões"),
        ("footnote", "12 · 400", theme::footnote(), "Taxas altas reduzem a latência e gastam mais bateria."),
        ("caption", "11 · 500", theme::caption(), "Danificada · Ctrl · 12"),
        ("mono", "12.5 · mono", theme::mono(), "E5:6F:21:9A · %LOCALAPPDATA%\\rvt\\gui.txt"),
    ];
    w::card_group(ui, t, |ui, g| {
        for (name, spec, font, sample) in roles {
            let h = (font.size * 1.2 + 10.0).max(36.0);
            g.custom(ui, h, theme::ROW_PAD_X, |ui, r| {
                let p = ui.painter();
                p.text(pos2(r.left() + 16.0, r.center().y - 7.0), egui::Align2::LEFT_CENTER, name, theme::footnote_medium(), t.text_primary);
                p.text(pos2(r.left() + 16.0, r.center().y + 8.0), egui::Align2::LEFT_CENTER, spec, theme::footnote(), t.text_secondary);
                p.text(pos2(r.left() + 170.0, r.center().y), egui::Align2::LEFT_CENTER, sample, font, t.text_primary);
            });
        }
    });
    ui.add_space(theme::GROUP_GAP);
    w::section_header(ui, t, "Testes do Inter: corpo, nota, mono, sobre o cartão e sobre a janela");
    let tests = ["0x24AE", "1920x1080", "18:40", "->", "1 → 2", "−30° · 0,7 mm", "“Perfil 1” — ação…", "Ctrl + S", "Ç ã õ é ê í ú"];
    let col = (ui.available_width() - 16.0) / 4.0;
    // The card holds the first three columns with all four corners; the fourth column
    // sits on the window beside it.
    ui.scope(|ui| {
        ui.set_max_width(3.0 * col);
        w::card_group(ui, t, |ui, g| {
            for s in tests {
                g.custom(ui, 28.0, theme::ROW_PAD_X, |ui, r| {
                    let p = ui.painter();
                    let y = r.center().y;
                    p.text(pos2(r.left() + 16.0, y), egui::Align2::LEFT_CENTER, s, theme::body(), t.text_primary);
                    p.text(pos2(r.left() + 16.0 + col, y), egui::Align2::LEFT_CENTER, s, theme::footnote(), t.text_secondary);
                    p.text(pos2(r.left() + 16.0 + 2.0 * col, y), egui::Align2::LEFT_CENTER, s, theme::mono(), t.text_primary);
                    p.text(pos2(r.left() + 16.0 + 3.0 * col, y), egui::Align2::LEFT_CENTER, s, theme::body(), t.text_primary);
                });
            }
        });
    });
    ui.add_space(theme::GROUP_GAP);
    w::section_header(ui, t, "Peso a 12 e 14 px: primário e secundário");
    w::card_group(ui, t, |ui, g| {
        g.custom(ui, 64.0, theme::ROW_PAD_X, |ui, r| {
            let p = ui.painter();
            let line = "Sensor, botões e macros sem login e sem rede.";
            p.text(pos2(r.left() + 16.0, r.top() + 18.0), egui::Align2::LEFT_CENTER, line, theme::body(), t.text_primary);
            p.text(pos2(r.left() + 440.0, r.top() + 18.0), egui::Align2::LEFT_CENTER, line, theme::body(), t.text_secondary);
            p.text(pos2(r.left() + 16.0, r.top() + 44.0), egui::Align2::LEFT_CENTER, line, theme::footnote(), t.text_primary);
            p.text(pos2(r.left() + 440.0, r.top() + 44.0), egui::Align2::LEFT_CENTER, line, theme::footnote(), t.text_secondary);
        });
    });
}

fn colors_sheet(ui: &mut Ui, t: &Tokens) {
    w::title_block(ui, t, "Cores", Some("Cada cor sobre a janela (esquerda) e sobre o cartão (direita)."));
    let tokens: [(&str, Color32); 29] = [
        ("window", t.window),
        ("card", t.card),
        ("bar", t.bar),
        ("row_hover", t.row_hover),
        ("row_pressed", t.row_pressed),
        ("fill", t.fill),
        ("fill_strong", t.fill_strong),
        ("neutral_pressed", t.neutral_pressed),
        ("separator", t.separator),
        ("text_primary", t.text_primary),
        ("text_secondary", t.text_secondary),
        ("text_tertiary", t.text_tertiary),
        ("accent", t.accent),
        ("accent_hover", t.accent_hover),
        ("accent_pressed", t.accent_pressed),
        ("accent_text", t.accent_text),
        ("on_accent", t.on_accent),
        ("green", t.green),
        ("success", t.success),
        ("warning", t.warning),
        ("danger", t.danger),
        ("danger_fill", t.danger_fill),
        ("danger_fill_hover", t.danger_fill_hover),
        ("danger_fill_pressed", t.danger_fill_pressed),
        ("thumb", t.thumb),
        ("knob", t.knob),
        ("scrim", t.scrim),
        ("shadow", t.shadow),
        ("tint_warning", t.tint_warning),
    ];
    let col_w = (ui.available_width() - 16.0) / 2.0;
    for pair in tokens.chunks(2) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 16.0;
            for (name, c) in pair {
                cell(ui, name, vec2(col_w, 40.0), |ui| {
                    let (r, _) = ui.allocate_exact_size(vec2(96.0, 36.0), Sense::hover());
                    let (l, rr) = r.split_left_right_at_fraction(0.5);
                    let p = ui.painter();
                    p.rect_filled(l, egui::CornerRadius { nw: 8, sw: 8, ne: 0, se: 0 }, t.window);
                    p.rect_filled(rr, egui::CornerRadius { ne: 8, se: 8, nw: 0, sw: 0 }, t.card);
                    p.rect_filled(l.shrink(7.0), 4.0, *c);
                    p.rect_filled(rr.shrink(7.0), 4.0, *c);
                    p.rect_stroke(r, 8.0, t.hairline(), egui::StrokeKind::Inside);
                    ui.add_space(12.0);
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 0.0;
                        w::label(ui, name, theme::body_medium(), t.text_primary);
                        w::label(ui, &hex(*c), theme::mono(), t.text_secondary);
                    });
                });
            }
        });
    }
    ui.add_space(12.0);
    caption(ui, t, "Ícones da barra lateral");
    ui.add_space(6.0);
    let pages = [Icon::Target, Icon::Gauge, Icon::Sensor, Icon::Mouse, Icon::Macro, Icon::Battery(70), Icon::Layers, Icon::Backup, Icon::Radio, Icon::Gear, Icon::Info];
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 12.0;
        for (icon, color) in pages.into_iter().zip(tile::ALL) {
            w::tile(ui, &Tile::solid(t, TileContent::Icon(icon), color, theme::SIDEBAR_TILE));
        }
    });
}

fn icons_sheet(ui: &mut Ui, t: &Tokens) {
    w::title_block(ui, t, "Ícones", Some("24 e 16 px em texto primário; 15 px nos blocos da barra lateral."));
    let cols = 8;
    let cw = ui.available_width() / cols as f32;
    for row in Icon::ALL.chunks(cols) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            for icon in row {
                cell(ui, format!("{icon:?}"), vec2(cw, 64.0), |ui| {
                    let r = ui.max_rect();
                    let p = ui.painter();
                    icons::paint(p, pos2(r.left() + 22.0, r.top() + 22.0), 24.0, *icon, t.text_primary);
                    icons::paint(p, pos2(r.left() + 58.0, r.top() + 22.0), 16.0, *icon, t.text_primary);
                    let name = format!("{icon:?}").replace("(60)", "");
                    p.text(pos2(r.left() + 10.0, r.top() + 48.0), egui::Align2::LEFT_CENTER, name, theme::caption(), t.text_secondary);
                });
            }
        });
    }
    ui.add_space(8.0);
    caption(ui, t, "Em blocos: barra lateral 24/15, linha 28, dispositivo 36, estado 64");
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 10.0;
        for (i, icon) in Icon::ALL.iter().take(16).enumerate() {
            w::tile(ui, &Tile::solid(t, TileContent::Icon(*icon), tile::ALL[i % tile::ALL.len()], theme::SIDEBAR_TILE));
        }
    });
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 10.0;
        for icon in [Icon::Keyboard, Icon::Mouse, Icon::Wheel, Icon::Record, Icon::Stop] {
            w::tile(ui, &Tile::neutral(t, TileContent::Icon(icon), theme::TILE_MEDIUM));
        }
        for n in ["1", "2", "12"] {
            w::tile(ui, &Tile::neutral(t, TileContent::Text(n), theme::TILE_MEDIUM));
        }
        w::tile(ui, &Tile::solid(t, TileContent::Text("3"), t.accent, theme::TILE_MEDIUM));
        w::tile(ui, &Tile::solid(t, TileContent::Icon(Icon::Mouse), t.accent, theme::DEVICE_TILE));
        w::tile(ui, &Tile::tone(t, TileContent::Icon(Icon::Radio), Tone::Warning, theme::DEVICE_TILE));
        let (r, _) = ui.allocate_exact_size(Vec2::splat(theme::STATE_TILE), Sense::hover());
        let fill = theme::over(t.fill, t.window);
        ui.painter().circle_filled(r.center(), theme::STATE_TILE / 2.0, fill);
        icons::paint_knockout(ui.painter(), r.center(), theme::STATE_GLYPH, Icon::MouseSlash, t.text_secondary, fill);
    });
    ui.add_space(10.0);
    caption(ui, t, "Ampliado: 40 px");
    let cols = 13;
    let cw = ui.available_width() / cols as f32;
    for row in Icon::ALL.chunks(cols) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            for icon in row {
                cell(ui, ("big", format!("{icon:?}")), vec2(cw, 54.0), |ui| {
                    ui.add_space(((cw - 40.0) / 2.0).floor());
                    icons::show(ui, 40.0, *icon, t.text_primary);
                });
            }
        });
    }
}

const STATES: [(&str, Look); 5] =
    [("Repouso", Look::REST), ("Sobre", Look::HOVER), ("Pressionado", Look::PRESSED), ("Foco", Look::FOCUSED), ("Desativado", Look::DISABLED)];

/// One control in every state, in columns.
fn states_row(ui: &mut Ui, t: &Tokens, name: &str, height: f32, mut add: impl FnMut(&mut Ui, usize)) {
    let label_w = 150.0;
    let col = (ui.available_width() - label_w) / STATES.len() as f32;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        cell(ui, (name, "label"), vec2(label_w, height), |ui| {
            w::label(ui, name, theme::footnote_medium(), t.text_secondary);
        });
        for (i, (_, look)) in STATES.iter().enumerate() {
            w::force_look(ui.ctx(), Some(*look));
            cell(ui, (name, i), vec2(col, height), |ui| {
                ui.add_space(6.0);
                add(ui, i);
            });
            w::force_look(ui.ctx(), None);
        }
    });
}

fn controls_sheet(ui: &mut Ui, t: &Tokens) {
    w::title_block(ui, t, "Controles", None);
    let col = (ui.available_width() - 150.0) / STATES.len() as f32;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        ui.add_space(150.0);
        for (name, _) in STATES {
            cell(ui, name, vec2(col, 20.0), |ui| {
                ui.add_space(6.0);
                w::label(ui, name, theme::section(), t.text_secondary);
            });
        }
    });
    ui.spacing_mut().item_spacing.y = 4.0;
    for (name, text, kind) in [
        ("Primário", "Aplicar", Kind::Primary),
        ("Neutro", "Descartar", Kind::Neutral),
        ("Simples", "Restaurar", Kind::Plain),
        ("Destrutivo simples", "Apagar", Kind::DestructivePlain),
        ("Destrutivo", "Apagar", Kind::Destructive),
    ] {
        states_row(ui, t, name, 40.0, |ui, _| {
            w::button(ui, t, text, kind, true);
        });
    }
    states_row(ui, t, "Grande (folha, barra)", 42.0, |ui, _| {
        ui.spacing_mut().interact_size.y = theme::CONTROL_HEIGHT_LARGE;
        w::button(ui, t, "Salvar", Kind::Primary, true);
    });
    states_row(ui, t, "Com ícone", 40.0, |ui, _| {
        w::button_icon(ui, t, Icon::ChevronLeft, "Macros", "Macros", Kind::Plain, true);
    });
    states_row(ui, t, "Botão de ícone", 36.0, |ui, _| {
        w::icon_button(ui, t, Icon::Refresh, "Atualizar", true);
        w::icon_button_ex(ui, t, Icon::Trash, "Apagar", "Apagar", true, true);
        w::icon_button(ui, t, Icon::Pencil, "Renomear", true);
    });
    states_row(ui, t, "Interruptor", 36.0, |ui, i| {
        let mut off = false;
        let mut on = true;
        w::switch(ui, t, &mut off, &format!("off {i}"), true);
        ui.add_space(10.0);
        w::switch(ui, t, &mut on, &format!("on {i}"), true);
    });
    states_row(ui, t, "Círculo de escolha", 32.0, |ui, i| {
        w::selection_circle(ui, t, false, &format!("a {i}"), true);
        ui.add_space(10.0);
        w::selection_circle(ui, t, true, &format!("b {i}"), true);
    });
    states_row(ui, t, "Controle deslizante", 36.0, |ui, i| {
        let mut v = 1600;
        w::slider(ui, t, &mut v, &Scale::Linear { min: 0, max: 3200, step: 50 }, col - 20.0, &format!("s {i}"), true);
    });
    states_row(ui, t, "Com sinal", 36.0, |ui, i| {
        let mut v = -12;
        w::slider(ui, t, &mut v, &Scale::Linear { min: -30, max: 30, step: 1 }, col - 20.0, &format!("a {i}"), true);
    });
    states_row(ui, t, "Segmentado", 36.0, |ui, i| {
        let opts = ["1x".to_string(), "2x".to_string(), "4x".to_string()];
        w::segmented_sized(ui, t, &format!("seg {i}"), &opts, &[true, true, i != 4], Some(1), "grupo", col - 20.0);
    });
    states_row(ui, t, "Menu", 36.0, |ui, i| {
        let opts = ["Adaptativo".to_string(), "Máximo".to_string()];
        w::popup_menu(ui, t, &format!("menu {i}"), &opts, Some(0), "Rádio", true);
    });
    states_row(ui, t, "Campo de texto", 36.0, |ui, i| {
        let mut s = if i == 1 { "Jogos".to_string() } else { String::new() };
        w::text_field(ui, t, Id::NULL.with(("g-text", i)), &mut s, col - 20.0, "Nome", true, "Nome do perfil");
    });
    states_row(ui, t, "Campo numérico", 36.0, |ui, i| {
        let mut buf = None;
        w::NumberField { id: Id::NULL.with(("g-num", i)), value: 3200, width: 96.0, name: "DPI", enabled: true, unit: Some("DPI"), step: 50, min: 50, max: 30000 }
            .show(ui, t, &mut buf);
    });
    states_row(ui, t, "Lista lateral", 36.0, |ui, i| {
        ui.vertical(|ui| {
            ui.set_width(col - 20.0);
            w::nav_item(ui, t, "Teclado", i == 0, None);
        });
    });
    states_row(ui, t, "Detalhes", 36.0, |ui, i| {
        // A short title, so the hover fill stays inside its column.
        w::details(ui, t, &format!("d {i}"), "Detalhes", "");
    });
}

fn rows_sheet(ui: &mut Ui, t: &Tokens) {
    w::title_block(ui, t, "Linhas e grupos", Some("Cabeçalho, cartão e rodapé; separadores a partir do texto."));
    let col = (ui.available_width() - theme::GROUP_GAP) / 2.0;
    let top = ui.cursor().min;
    let left = Rect::from_min_size(top, vec2(col, 900.0));
    let right = Rect::from_min_size(top + vec2(col + theme::GROUP_GAP, 0.0), vec2(col, 900.0));
    w::place(ui, left, Layout::top_down(Align::Min), |ui| {
        // As on a page (the layout recipe): the gaps come from the components.
        ui.spacing_mut().item_spacing.y = 0.0;
        w::section_header_with(ui, t, "Receptor conectado", Some((Icon::Refresh, "Ler o receptor de novo", true)));
        w::card_group(ui, t, |ui, g| {
            g.value(ui, "Conexão", "Receptor 2,4 GHz", RowOpts::default());
            g.value(ui, "Firmware", "1.45", RowOpts::default());
            g.value(ui, "Endereço de rádio", "E5:6F:21:9A", RowOpts { mono: true, ..Default::default() });
            g.value(ui, "Taxa de sondagem", "4000 Hz", RowOpts { pending: Some("alterado"), ..Default::default() });
        });
        w::section_footer(ui, t, "Valores lidos agora do receptor.");
        ui.add_space(theme::GROUP_GAP);
        w::group(ui, t, Some("Correções"), Some("Rodapé: a explicação longa sai da linha e vem para cá."), |ui, g| {
            let mut a = true;
            let mut b = false;
            g.control(ui, "Sincronizar movimento", theme::SWITCH_SIZE.x, RowOpts::default(), |ui| w::switch(ui, t, &mut a, "a", true));
            g.control(ui, "Ajuste de ângulo", theme::SWITCH_SIZE.x, RowOpts { sub: Some("Endireita linhas quase retas."), ..Default::default() }, |ui| {
                w::switch(ui, t, &mut b, "b", true)
            });
            g.control(ui, "Distância de levantamento", 200.0 + 64.0, RowOpts::default(), |ui| {
                w::label(ui, "0,7 mm", theme::body(), t.text_secondary);
                ui.add_space(8.0);
                let mut v = 7;
                w::slider(ui, t, &mut v, &Scale::Linear { min: 7, max: 17, step: 1 }, 180.0, "lod", true);
            });
            let opts = ["Adaptativo".to_string(), "Máximo".to_string()];
            let width = w::segmented_width(ui, &opts);
            g.control(ui, "Potência do rádio", width, RowOpts::default(), |ui| {
                w::segmented(ui, t, "radio", &opts, &[true, true], Some(0), "Rádio");
            });
            g.control(ui, "Backup manual", 140.0, RowOpts::default(), |ui| w::button(ui, t, "Salvar backup", Kind::Neutral, true));
        });
        ui.add_space(theme::GROUP_GAP);
        w::group(ui, t, Some("Estágios"), Some("50 a 30000 DPI, passo de 50."), |ui, g| {
            for (i, (dpi, chosen)) in [(800u32, false), (3200, true)].into_iter().enumerate() {
                stage_row(ui, t, g, ("rows", i), i + 1, dpi, chosen);
            }
            g.action(ui, "Adicionar estágio", Some(Icon::Plus), false, true);
        });
    });
    w::place(ui, right, Layout::top_down(Align::Min), |ui| {
        w::group(ui, t, Some("Funções dos botões"), Some("O primeiro e o último mostram o realce que segue os cantos."), |ui, g| {
            let lead = |i: &'static str| Some(Tile::neutral(t, TileContent::Text(i), theme::TILE_SMALL));
            w::force_look(ui.ctx(), Some(Look::HOVER));
            g.disclosure(ui, "Botão esquerdo", "Clique esquerdo", RowOpts { lead: lead("1"), ..Default::default() });
            w::force_look(ui.ctx(), None);
            g.disclosure(ui, "Botão direito", "Clique direito", RowOpts { lead: lead("2"), ..Default::default() });
            g.disclosure(
                ui,
                "Botão do meio",
                "Tecla A",
                RowOpts { lead: lead("3"), value_color: Some(t.danger), value_icon: Some((Icon::Error, t.danger)), ..Default::default() },
            );
            w::force_look(ui.ctx(), Some(Look::PRESSED));
            g.disclosure(ui, "Avançar", "Avançar", RowOpts { lead: lead("4"), ..Default::default() });
            w::force_look(ui.ctx(), None);
        });
        ui.add_space(theme::GROUP_GAP);
        w::group(ui, t, Some("Modo do sensor"), None, |ui, g| {
            g.selection(ui, "Desempenho", None, true, true);
            w::force_look(ui.ctx(), Some(Look::FOCUSED));
            g.selection(ui, "Competição", None, false, true);
            w::force_look(ui.ctx(), None);
            g.selection(ui, "Escritório", Some("125 a 500 Hz"), false, false);
        });
        ui.add_space(theme::GROUP_GAP);
        w::group(ui, t, Some("Macros no mouse"), Some("3 de 12 posições usadas."), |ui, g| {
            g.disclosure(
                ui,
                "Salvar e fechar",
                "",
                RowOpts { lead: Some(Tile::neutral(t, TileContent::Text("1"), theme::TILE_MEDIUM)), sub: Some("6 eventos · Uma vez"), ..Default::default() },
            );
            g.custom(ui, theme::ROW_MIN_HEIGHT, theme::ROW_PAD_X + theme::TILE_MEDIUM + theme::ROW_LEAD_GAP, |ui, r| {
                let tr = Rect::from_center_size(pos2(r.left() + 16.0 + 14.0, r.center().y), Vec2::splat(theme::TILE_MEDIUM));
                w::paint_tile(ui.painter(), tr, &Tile::neutral(t, TileContent::Text("2"), theme::TILE_MEDIUM), None);
                ui.painter().text(pos2(tr.right() + 12.0, r.center().y), egui::Align2::LEFT_CENTER, "Macro 2", theme::body(), t.text_primary);
                let br = Rect::from_min_max(pos2(r.right() - 140.0, r.top()), pos2(r.right() - 16.0, r.bottom()));
                w::place(ui, br, Layout::right_to_left(Align::Center), |ui| w::badge(ui, t, "Danificada", Tone::Warning));
            });
            g.action(ui, "Nova macro", Some(Icon::Plus), false, true);
            g.action(ui, "Apagar macro", None, true, true);
            g.action(ui, "Novo perfil", Some(Icon::Plus), false, false);
        });
    });
}

/// The row compositions the pages repeat (`Group::switch`, `slider`, `segmented`,
/// `trailing`, `section_footer_path`), so each page uses these instead of its own.
fn recipes_sheet(ui: &mut Ui, t: &Tokens) {
    w::title_block(ui, t, "Receitas de linhas", Some("As linhas que várias páginas repetem: Sensor, Desempenho, Energia, Botões, Backup, Perfis."));
    let col = (ui.available_width() - theme::GROUP_GAP) / 2.0;
    let top = ui.cursor().min;
    let left = Rect::from_min_size(top, vec2(col, 900.0));
    let right = Rect::from_min_size(top + vec2(col + theme::GROUP_GAP, 0.0), vec2(col, 900.0));
    let pending = RowOpts { pending: Some("alteração pendente"), ..Default::default() };
    w::place(ui, left, Layout::top_down(Align::Min), |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        w::group(ui, t, Some("g.slider: rótulo · controle 200 · valor 64"), Some("Sensor, Debounce, Repouso. O valor à direita, alinhado."), |ui, g| {
            let mut lod = 7;
            g.slider(ui, "Distância de levantamento", &mut lod, &Scale::Linear { min: 7, max: 17, step: 1 }, "0,7 mm", RowOpts::default(), true);
            let mut angle = -5;
            g.slider(ui, "Ângulo do sensor", &mut angle, &Scale::Linear { min: -30, max: 30, step: 1 }, "-5°", pending, true);
            let mut sleep = 10;
            g.slider(ui, "Repouso", &mut sleep, &Scale::Linear { min: 2, max: 120, step: 1 }, "10 min", RowOpts::default(), false);
        });
        ui.add_space(theme::GROUP_GAP);
        w::group(ui, t, Some("g.switch"), Some("Uma linha de explicação no máximo; o resto no rodapé."), |ui, g| {
            let (mut a, mut b, mut c) = (true, false, true);
            g.switch(ui, "Sincronizar movimento", &mut a, RowOpts::default(), true);
            g.switch(ui, "Ajuste de ângulo", &mut b, RowOpts { sub: Some("Endireita linhas quase retas."), ..pending }, true);
            g.switch(ui, "Luz de bateria fraca", &mut c, RowOpts::default(), false);
        });
        ui.add_space(theme::GROUP_GAP);
        w::group(ui, t, Some("g.segmented: duas linhas"), Some("A taxa de sondagem: sete opções na largura toda."), |ui, g| {
            let rates: Vec<String> = ["125", "250", "500", "1000", "2000", "4000", "8000"].iter().map(|s| s.to_string()).collect();
            g.segmented(ui, "r-poll", "Taxa de sondagem", "4000 Hz", Some("{} Hz"), &rates, &[true; 7], Some(5), pending);
            let scan: Vec<String> = ["1000", "8000"].iter().map(|s| s.to_string()).collect();
            let width = w::segmented_width(ui, &scan);
            g.control(ui, "Varredura das teclas", width, RowOpts::default(), |ui| w::segmented(ui, t, "r-scan", &scan, &[true, true], Some(0), "Varredura"));
        });
    });
    w::place(ui, right, Layout::top_down(Align::Min), |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        w::section_header(ui, t, "g.trailing: botão à direita");
        w::card_group(ui, t, |ui, g| {
            let save = [Trailing::Button { text: "Salvar backup", a11y: "Salvar backup", kind: Kind::Neutral, enabled: true }];
            g.trailing(ui, "Backup manual", RowOpts::default(), &save);
            for (date, enabled) in [("14/01/2026 18:40", true), ("12/01/2026 09:12", false)] {
                let restore = [Trailing::Button { text: "Restaurar…", a11y: "Restaurar o backup", kind: Kind::Plain, enabled }];
                g.trailing(ui, date, RowOpts { sub: Some("Perfil 1 · firmware 1.45"), ..Default::default() }, &restore);
            }
        });
        w::section_footer_path(ui, t, "Um backup automático é salvo antes de cada alteração, em:", r"%LOCALAPPDATA%\rvt\backups");
        ui.add_space(theme::GROUP_GAP);
        w::group(ui, t, Some("g.trailing com ícones"), Some("2 de 8 perfis. Estas ações valem na hora."), |ui, g| {
            let accent = Tile::solid(t, TileContent::Text("1"), t.accent, theme::TILE_SMALL);
            g.value(ui, "Padrão", "Em uso", RowOpts { lead: Some(accent), value_icon: Some((Icon::Check, t.accent_text)), ..Default::default() });
            let items = [
                Trailing::Button { text: "Usar", a11y: "Usar o perfil 2", kind: Kind::Plain, enabled: true },
                Trailing::Icon { icon: Icon::Pencil, a11y: "Renomear o perfil 2", danger: false, enabled: true },
                Trailing::Icon { icon: Icon::Trash, a11y: "Apagar o perfil 2", danger: true, enabled: true },
            ];
            g.trailing(ui, "Trabalho", RowOpts { lead: Some(Tile::neutral(t, TileContent::Text("2"), theme::TILE_SMALL)), ..Default::default() }, &items);
            g.action(ui, "Novo perfil", Some(Icon::Plus), false, true);
        });
    });
}

/// A DPI stage as a custom row: circle, label, slider, field and a remove button.
fn stage_row(ui: &mut Ui, t: &Tokens, g: &mut Group, salt: (&str, usize), n: usize, dpi: u32, chosen: bool) {
    let label_x = theme::ROW_PAD_X + theme::SELECTION_CIRCLE + theme::ROW_LEAD_GAP;
    g.custom(ui, theme::ROW_MIN_HEIGHT, label_x, |ui, r| {
        let inner = r.shrink2(vec2(theme::ROW_PAD_X, 0.0));
        w::place(ui, inner, Layout::left_to_right(Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            w::selection_circle(ui, t, chosen, &format!("stage {n}"), true);
            ui.add_space(theme::ROW_LEAD_GAP);
            // A fixed label column, so every stage's slider starts at the same x.
            let (label, _) = ui.allocate_exact_size(vec2(theme::STAGE_LABEL_W, theme::ROW_MIN_HEIGHT), Sense::hover());
            w::place(ui, label, Layout::left_to_right(Align::Center), |ui| w::label(ui, &format!("Estágio {n}"), theme::body(), t.text_primary));
            ui.add_space(12.0);
            let mut v = dpi as i32;
            const FIELD: f32 = 86.0;
            let sw = inner.width() - theme::SELECTION_CIRCLE - theme::ROW_LEAD_GAP - theme::STAGE_LABEL_W - 12.0 - 6.0 - FIELD - 6.0 - theme::ICON_BUTTON;
            w::slider(ui, t, &mut v, &Scale::Log { min: 50, max: 30000, step: 50 }, sw, "dpi", true);
            ui.add_space(6.0);
            let mut buf = None;
            w::NumberField { id: Id::NULL.with(("g-stage", salt)), value: dpi, width: FIELD, name: "DPI", enabled: true, unit: None, step: 50, min: 50, max: 30000 }
                .show(ui, t, &mut buf);
            ui.add_space(6.0);
            w::icon_button_ex(ui, t, Icon::MinusCircle, "Remover", "Remover", true, true);
        });
    });
}

fn feedback_sheet(ui: &mut Ui, t: &Tokens) {
    w::title_block(ui, t, "Avisos e estados", None);
    ui.spacing_mut().item_spacing.y = 10.0;
    w::notice(ui, t, Tone::Warning, "O aplicativo da Rapoo está aberto. Feche-o antes de alterar o mouse.", None);
    w::notice(ui, t, Tone::Danger, "Os botões esquerdo e direito precisam de um clique.", Some("Restaurar padrão"));
    w::notice(ui, t, Tone::Accent, "Não testado em hardware real.", None);
    w::notice(ui, t, Tone::Success, "Backup salvo às 18:40.", None);
    w::notice_with(ui, t, Tone::Danger, Icon::Record, "Gravando… Esc para parar", Some(("Parar", Kind::Destructive)));
    w::notice(ui, t, Tone::Neutral, "Demonstração: nenhum mouse real é alterado.", None);
    ui.add_space(4.0);
    caption(ui, t, "Selos, teclas e pílulas");
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        for (s, tone) in [("Neutro", Tone::Neutral), ("Em uso", Tone::Accent), ("Salvo", Tone::Success), ("Demonstração", Tone::Warning), ("Danificada", Tone::Danger)] {
            w::badge(ui, t, s, tone);
        }
        ui.add_space(16.0);
        w::shortcut(ui, t, &["Ctrl", "S"]);
        ui.add_space(8.0);
        w::shortcut(ui, t, &["F5"]);
        ui.add_space(8.0);
        w::key_cap(ui, t, "Esc");
    });
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        for pct in [59, 15, 6] {
            battery_pill(ui, t, pct);
        }
        w::status_pill(ui, t, None, "3200 DPI", "3200 DPI");
    });
    ui.add_space(4.0);
    caption(ui, t, "Progresso e indicador de atividade");
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 16.0;
        for f in [0.0, 0.4, 1.0] {
            cell(ui, ("p", (f * 10.0) as i32), vec2(180.0, 24.0), |ui| w::progress(ui, t, 180.0, f, "Progresso"));
        }
        for phase in 0..4 {
            let (r, _) = ui.allocate_exact_size(Vec2::splat(theme::SPINNER), Sense::hover());
            w::paint_spinner(ui.painter(), t, r.center(), theme::SPINNER, phase * 2);
        }
        w::spinner(ui, t, 24.0, "Trabalhando");
    });
    ui.add_space(4.0);
    caption(ui, t, "Detalhes técnicos: fechado e aberto");
    w::details(ui, t, "closed", "Detalhes técnicos", "never shown");
    let open_id = ui.scope_id().with(("details", "open")).with("open");
    ui.ctx().data_mut(|d| d.insert_temp(open_id, true));
    w::details(
        ui,
        t,
        "open",
        "Detalhes técnicos",
        "pairing: the receiver did not report a new mouse within 35 s\nexit: SetFeature 0x22 failed (os error 31)\naddress E5:6F:21:9A, firmware 0x0145",
    );
}

/// The battery pill with the window's own strings, so the sheets match it.
fn battery_pill(ui: &mut Ui, t: &Tokens, pct: u8) {
    let n = pct.to_string();
    let (text, spoken) = (Lang::Pt.fill(S::BatteryChip, &[&n]), Lang::Pt.fill(S::BatteryA11y, &[&n]));
    w::status_pill(ui, t, Some((Icon::Battery(pct), w::battery_color(t, pct))), &text, &spoken);
}

fn bar_sheet(ui: &mut Ui, t: &Tokens, pt: bool) {
    w::title_block(ui, t, "Barra flutuante", Some("Aparece só quando há algo a aplicar, um trabalho ou um resultado."));
    let apply = if pt { "Aplicar" } else { "Apply" };
    let states: [(&str, Bar); 7] = [
        ("pending", Bar {
            lead: BarLead::Pending,
            text: "3 alterações pendentes",
            text_color: None,
            buttons: &[BarButton { text: "Descartar", a11y: "Descartar", tip: None, kind: Kind::Neutral, enabled: true }, BarButton { text: apply, a11y: "Aplicar 3 alterações", tip: None, kind: Kind::Primary, enabled: true }],
            progress: None,
        }),
        ("rule", Bar {
            lead: BarLead::Error,
            text: "Os botões esquerdo e direito precisam de um clique.",
            text_color: Some(t.danger),
            buttons: &[BarButton { text: "Descartar", a11y: "Descartar", tip: None, kind: Kind::Neutral, enabled: true }, BarButton { text: apply, a11y: "Aplicar", tip: None, kind: Kind::Primary, enabled: false }],
            progress: None,
        }),
        ("applying", Bar { lead: BarLead::Spinner, text: "Salvando no mouse: 2 de 5", text_color: None, buttons: &[], progress: Some(0.4) }),
        ("task", Bar { lead: BarLead::Spinner, text: "Criando o perfil 3…", text_color: None, buttons: &[], progress: None }),
        ("saved", Bar { lead: BarLead::Success, text: "Salvo no mouse", text_color: None, buttons: &[], progress: None }),
        ("failure", Bar {
            lead: BarLead::Error,
            text: "O mouse não confirmou a taxa de sondagem e o modo do sensor. As outras alterações continuam pendentes e podem ser aplicadas de novo depois que o mouse responder.",
            text_color: None,
            buttons: &[BarButton { text: "Descartar", a11y: "Descartar", tip: None, kind: Kind::Neutral, enabled: true }, BarButton { text: "Tentar de novo", a11y: "Tentar de novo", tip: None, kind: Kind::Primary, enabled: true }],
            progress: None,
        }),
        ("macro", Bar {
            lead: BarLead::Pending,
            text: "Macro 3 com alterações não salvas",
            text_color: None,
            buttons: &[BarButton { text: "Descartar", a11y: "Descartar", tip: None, kind: Kind::Neutral, enabled: true }, BarButton { text: "Salvar no mouse", a11y: "Salvar no mouse", tip: None, kind: Kind::Primary, enabled: true }],
            progress: None,
        }),
    ];
    for (name, bar) in states {
        let (pane, _) = ui.allocate_exact_size(vec2(ui.available_width(), 104.0), Sense::hover());
        ui.painter().rect_filled(pane.shrink2(vec2(0.0, 4.0)), 12.0, t.fill);
        ui.painter().text(pane.left_top() + vec2(14.0, 18.0), egui::Align2::LEFT_CENTER, name, theme::footnote_medium(), t.text_secondary);
        let column = Rect::from_min_max(pos2(pane.left() + 40.0, pane.top()), pos2(pane.right() - 40.0, pane.bottom() - 4.0));
        if name == "macro" {
            w::force_look(ui.ctx(), Some(Look::FOCUSED));
        }
        w::floating_bar(ui, t, Id::NULL.with(("g-bar", name)), column, true, &bar);
        w::force_look(ui.ctx(), None);
    }
}

/// A sidebar and a page built from the layout recipe, as the shell will be.
fn shell_sheet(ui: &mut Ui, t: &Tokens, full: Rect) {
    let side = Rect::from_min_size(full.min, vec2(theme::SIDEBAR_WIDTH, full.height()));
    ui.painter().vline(side.right() - 0.5, side.y_range(), t.hairline());
    w::place(ui, side.shrink2(vec2(theme::SIDEBAR_INSET, 16.0)), Layout::top_down(Align::Min), |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        // Device header.
        let (hr, _) = ui.allocate_exact_size(vec2(ui.available_width(), 58.0), Sense::hover());
        let tile_r = Rect::from_min_size(hr.min + vec2(4.0, 0.0), Vec2::splat(theme::DEVICE_TILE));
        w::paint_tile(ui.painter(), tile_r, &Tile::solid(t, TileContent::Icon(Icon::Mouse), t.accent, theme::DEVICE_TILE), None);
        let x = tile_r.right() + 10.0;
        let p = ui.painter();
        p.text(pos2(x, hr.top() + 8.0), egui::Align2::LEFT_CENTER, "VT7 MAX", theme::headline(), t.text_primary);
        p.text(pos2(x, hr.top() + 27.0), egui::Align2::LEFT_CENTER, "Perfil 1 · CFG1", theme::footnote(), t.text_secondary);
        p.text(pos2(x, hr.top() + 43.0), egui::Align2::LEFT_CENTER, "Receptor 2,4 GHz", theme::footnote(), t.text_secondary);
        let rb = Rect::from_min_size(pos2(hr.right() - theme::ICON_BUTTON, hr.top() - 4.0), Vec2::splat(theme::ICON_BUTTON));
        w::place(ui, rb, Layout::left_to_right(Align::Center), |ui| w::icon_button_ex(ui, t, Icon::Refresh, "Atualizar", "Atualizar (F5)", false, true));
        // The pills run under the whole header from the tile's edge, and wrap to a
        // second line rather than run under the sidebar's divider.
        let top = ui.cursor().top();
        let pills = Rect::from_min_max(pos2(tile_r.left(), top), pos2(hr.right(), side.bottom()));
        ui.scope_builder(UiBuilder::new().max_rect(pills).layout(Layout::left_to_right(Align::Min).with_main_wrap(true)), |ui| {
            ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
            battery_pill(ui, t, 59);
            w::status_pill(ui, t, None, "3200 DPI", "3200 DPI");
        });
        ui.add_space(22.0);
        let groups: [&[(&str, Icon, Color32)]; 3] = [
            &[
                ("DPI", Icon::Target, tile::DPI),
                ("Desempenho", Icon::Gauge, tile::PERFORMANCE),
                ("Sensor", Icon::Sensor, tile::SENSOR),
                ("Botões", Icon::Mouse, tile::BUTTONS),
                ("Macros", Icon::Macro, tile::MACROS),
                ("Energia", Icon::Battery(70), tile::POWER),
            ],
            &[("Perfis", Icon::Layers, tile::PROFILES), ("Backup", Icon::Backup, tile::BACKUP), ("Receptor", Icon::Radio, tile::RECEIVER)],
            &[("Preferências", Icon::Gear, tile::PREFERENCES), ("Sobre", Icon::Info, tile::ABOUT)],
        ];
        for (gi, rows) in groups.iter().enumerate() {
            if gi > 0 {
                ui.add_space(theme::SIDEBAR_GROUP_GAP);
            }
            for (name, icon, color) in rows.iter() {
                let selected = *name == "DPI";
                let pending = matches!(*name, "DPI" | "Energia").then_some("alterações pendentes");
                let look = match *name {
                    "Sensor" => Some(Look::HOVER),
                    "Perfis" => Some(Look::FOCUSED),
                    _ => None,
                };
                w::force_look(ui.ctx(), look);
                w::sidebar_row(ui, t, name, *icon, *color, selected, pending);
                w::force_look(ui.ctx(), None);
                ui.add_space(theme::SIDEBAR_ROW_GAP);
            }
        }
        ui.add_space(theme::SIDEBAR_GROUP_GAP);
        ui.horizontal(|ui| {
            ui.add_space(6.0);
            w::badge(ui, t, "Demonstração", Tone::Warning);
        });
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.add_space(6.0);
            ui.vertical(|ui| {
                ui.set_width(theme::SIDEBAR_WIDTH - 2.0 * theme::SIDEBAR_INSET - 12.0);
                w::label(ui, "Nenhum mouse real é alterado.", theme::footnote(), t.text_secondary);
            });
        });
    });
    // The content column: margins, maximum width, centred.
    let pane = Rect::from_min_max(pos2(side.right(), full.top()), full.max);
    let width = (pane.width() - 2.0 * theme::CONTENT_MARGIN).min(theme::CONTENT_MAX_WIDTH);
    let column = Rect::from_min_max(
        pos2((pane.center().x - width / 2.0).round(), pane.top() + theme::CONTENT_TOP),
        pos2((pane.center().x + width / 2.0).round(), pane.bottom() - theme::CONTENT_BOTTOM),
    );
    w::place(ui, column, Layout::top_down(Align::Min), |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        w::title_block(ui, t, "DPI", Some("A sensibilidade do mouse em cada estágio."));
        w::group(ui, t, Some("Estágios"), Some("50 a 30000 DPI, passo de 50. Até 7 estágios."), |ui, g| {
            for (i, (dpi, chosen)) in [(400u32, false), (800, false), (1600, false), (3200, true)].into_iter().enumerate() {
                stage_row(ui, t, g, ("shell", i), i + 1, dpi, chosen);
            }
            g.action(ui, "Adicionar estágio", Some(Icon::Plus), false, true);
        });
        ui.add_space(theme::GROUP_GAP);
        w::group(ui, t, Some("Eixos"), None, |ui, g| {
            let mut on = false;
            g.control(ui, "X e Y separados", theme::SWITCH_SIZE.x, RowOpts::default(), |ui| w::switch(ui, t, &mut on, "xy", true));
        });
    });
    let bar_column = Rect::from_min_max(pos2(column.left(), pane.top()), pos2(column.right(), pane.bottom()));
    let bar = Bar {
        lead: BarLead::Pending,
        text: "3 alterações pendentes",
        text_color: None,
        buttons: &[BarButton { text: "Descartar", a11y: "Descartar", tip: None, kind: Kind::Neutral, enabled: true }, BarButton { text: "Aplicar", a11y: "Aplicar 3 alterações", tip: None, kind: Kind::Primary, enabled: true }],
        progress: None,
    };
    w::floating_bar(ui, t, Id::NULL.with("g-shell-bar"), bar_column, true, &bar);
}

fn sheet_sheet(ctx: &egui::Context, t: &Tokens) {
    let mut name = "Jogos".to_string();
    w::dialog(ctx, t, "gallery", "Apagar o perfil 2?", theme::SHEET_FORM_WIDTH, |ui| {
        w::sheet_title(ui, t, "Apagar o perfil 2?");
        w::label(ui, "O perfil “Jogos” e as funções dos botões dele são apagados do mouse. Isso não pode ser desfeito.", theme::body(), t.text_primary);
        w::label(ui, "Um backup é salvo antes.", theme::footnote(), t.text_secondary);
        ui.add_space(4.0);
        w::text_field(ui, t, Id::NULL.with("g-sheet-field"), &mut name, ui.available_width(), "Nome", true, "Nome");
        // As it opens: Cancel first and focused, the destructive button on the right.
        ui.add_space(12.0);
        let h = theme::CONTROL_HEIGHT_LARGE;
        let gap = theme::SHEET_BUTTON_GAP;
        let total = w::button_width(ui, "Cancelar", Kind::Neutral, None) + gap + w::button_width(ui, "Apagar perfil", Kind::Destructive, None);
        let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), h), Sense::hover());
        w::place(ui, Rect::from_min_max(pos2(row.right() - total, row.top()), row.max), Layout::left_to_right(Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = gap;
            ui.spacing_mut().interact_size.y = h;
            w::force_look(ui.ctx(), Some(Look::FOCUSED));
            w::button(ui, t, "Cancelar", Kind::Neutral, true);
            w::force_look(ui.ctx(), None);
            w::button(ui, t, "Apagar perfil", Kind::Destructive, true);
        });
    });
}

fn popovers_sheet(ui: &mut Ui, t: &Tokens, full: Rect) {
    let inner = full.shrink2(vec2(theme::CONTENT_MARGIN, theme::CONTENT_TOP));
    w::place(ui, inner, Layout::top_down(Align::Min), |ui| {
        w::title_block(ui, t, "Dicas, menus e telas de estado", None);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 12.0;
            w::force_look(ui.ctx(), Some(Look::HOVER));
            let r = w::icon_button(ui, t, Icon::Refresh, "Atualizar", true);
            w::force_look(ui.ctx(), None);
            w::paint_tooltip(ui.painter(), t, r.rect.left_bottom() + vec2(0.0, 8.0), "Ler o mouse de novo (F5)");
            ui.add_space(220.0);
            let opts = ["125 Hz".to_string(), "500 Hz".to_string(), "1000 Hz".to_string(), "4000 Hz".to_string(), "8000 Hz".to_string()];
            w::force_look(ui.ctx(), Some(Look::PRESSED));
            let before = ui.cursor().min;
            w::popup_menu(ui, t, "rate", &opts, Some(3), "Taxa", true);
            w::force_look(ui.ctx(), None);
            let names: Vec<&str> = opts.iter().map(String::as_str).collect();
            w::paint_menu(ui.painter(), t, before + vec2(0.0, 36.0), 180.0, &names, Some(3), Some(1));
        });
        ui.add_space(200.0);
        let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 420.0), Sense::hover());
        let (a, b) = row.split_left_right_at_fraction(0.5);
        for (r, icon, title, body, extra, action) in [
            (a.shrink(6.0), Icon::MouseSlash, "Nenhum mouse encontrado", "Conecte o receptor ou o cabo USB. A janela procura de novo a cada 3 segundos.", None, Some("Procurar de novo")),
            (b.shrink(6.0), Icon::Search, "Procurando o mouse…", "Isso leva poucos segundos.", Some("3 alterações pendentes são mantidas."), None),
        ] {
            ui.painter().rect_stroke(r, 12.0, t.hairline(), egui::StrokeKind::Inside);
            w::place(ui, r, Layout::top_down(Align::Min), |ui| {
                w::state_screen(ui, t, icon, title, body, w::StateExtras { extra, action, details: None });
            });
        }
    });
}
