//! The window's only settings file, `%LOCALAPPDATA%\rvt\gui.txt`: language, theme
//! and the window's size, as `key=value` lines. Also the read-only lookups of the
//! Windows UI language, time zone and animation setting, through the core's Windows
//! module (this crate has no unsafe code).

use crate::i18n::Lang;
use crate::theme;
use eframe::egui::{Vec2, vec2};
use std::path::PathBuf;

/// The largest inner size kept, in points: far above any monitor, so only damaged
/// values are cut. eframe fits the window to the monitor when it opens.
const SIZE_MAX: f32 = 16_384.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ThemePref {
    System,
    Light,
    Dark,
}

impl ThemePref {
    fn code(self) -> &'static str {
        match self {
            ThemePref::System => "system",
            ThemePref::Light => "light",
            ThemePref::Dark => "dark",
        }
    }

    fn from_code(code: &str) -> Option<ThemePref> {
        match code.trim() {
            "system" => Some(ThemePref::System),
            "light" => Some(ThemePref::Light),
            "dark" => Some(ThemePref::Dark),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Prefs {
    /// `None`: not chosen yet, follow Windows.
    pub lang: Option<Lang>,
    pub theme: ThemePref,
    /// The window's last inner size when it was neither maximised nor minimised, in
    /// whole points. `None`: never saved (or damaged), the default size.
    pub size: Option<(u32, u32)>,
}

impl Default for Prefs {
    fn default() -> Self {
        Prefs { lang: None, theme: ThemePref::System, size: None }
    }
}

impl Prefs {
    /// The inner size to open the window with: the saved one, at least the minimum.
    pub fn window_size(&self) -> Vec2 {
        match self.size {
            Some((w, h)) => clamp_size(vec2(w as f32, h as f32)),
            None => theme::WINDOW_SIZE,
        }
    }
}

/// A size within the window's minimum and a sane maximum.
pub fn clamp_size(size: Vec2) -> Vec2 {
    let lo = theme::WINDOW_MIN_SIZE;
    vec2(size.x.max(lo.x).min(SIZE_MAX), size.y.max(lo.y).min(SIZE_MAX))
}

/// "940x640" (whole points); anything else is damaged.
fn size_from(v: &str) -> Option<(u32, u32)> {
    let (w, h) = v.trim().split_once('x')?;
    let (w, h) = (w.trim().parse::<u32>().ok()?, h.trim().parse::<u32>().ok()?);
    (w > 0 && h > 0).then_some((w, h))
}

pub fn parse(text: &str) -> Prefs {
    let mut p = Prefs::default();
    for line in text.lines() {
        let Some((k, v)) = line.split_once('=') else { continue };
        match k.trim() {
            "lang" => p.lang = Lang::from_code(v),
            "theme" => p.theme = ThemePref::from_code(v).unwrap_or(ThemePref::System),
            "size" => p.size = size_from(v),
            _ => {}
        }
    }
    p
}

pub fn render(p: &Prefs) -> String {
    let mut s = String::new();
    if let Some(l) = p.lang {
        s.push_str(&format!("lang={}\n", l.code()));
    }
    s.push_str(&format!("theme={}\n", p.theme.code()));
    if let Some((w, h)) = p.size {
        s.push_str(&format!("size={w}x{h}\n"));
    }
    s
}

/// Where the file is, as the window shows it: the variable, not the user's own folder.
pub const DISPLAY_PATH: &str = r"%LOCALAPPDATA%\rvt\gui.txt";

/// `%LOCALAPPDATA%\rvt\gui.txt`.
pub fn path() -> Option<PathBuf> {
    match std::env::var_os("LOCALAPPDATA") {
        Some(base) if !base.is_empty() => Some(PathBuf::from(base).join("rvt").join("gui.txt")),
        _ => None,
    }
}

pub fn load() -> Prefs {
    path()
        .and_then(|p| std::fs::read_to_string(p).ok())
        .map(|t| parse(&t))
        .unwrap_or_default()
}

pub fn save(p: &Prefs) -> Result<(), String> {
    let path = path().ok_or_else(|| "LOCALAPPDATA is not set".to_string())?;
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    std::fs::write(&path, render(p)).map_err(|e| e.to_string())
}

// ---------------------------------------------------------------------------
// Windows lookups (read-only calls in the core's Windows module: no registry access,
// no child process)

/// Language from the environment, else the Windows display language, else English.
pub fn detect_lang() -> Lang {
    for var in ["LC_ALL", "LC_MESSAGES", "LANG"] {
        if let Some(l) = std::env::var(var).ok().as_deref().and_then(Lang::from_code) {
            return l;
        }
    }
    lang_from_langid(ui_language_id())
}

#[cfg(windows)]
fn ui_language_id() -> Option<u16> {
    Some(rvt::hid_windows::ui_language_id())
}

#[cfg(not(windows))]
fn ui_language_id() -> Option<u16> {
    None
}

/// Portuguese for any Portuguese LANGID (primary language 0x16), else English.
pub fn lang_from_langid(id: Option<u16>) -> Lang {
    const LANG_PORTUGUESE: u16 = 0x16;
    match id {
        Some(id) if id & 0x3FF == LANG_PORTUGUESE => Lang::Pt,
        _ => Lang::En,
    }
}

/// Minutes to add to UTC to get local time (0 when Windows cannot say).
#[cfg(windows)]
pub fn utc_offset_minutes() -> i64 {
    rvt::hid_windows::utc_offset_minutes().unwrap_or(0)
}

#[cfg(not(windows))]
pub fn utc_offset_minutes() -> i64 {
    0
}

/// False when Windows has its animation effects turned off.
#[cfg(windows)]
pub fn animations_enabled() -> bool {
    rvt::hid_windows::animations_enabled()
}

#[cfg(not(windows))]
pub fn animations_enabled() -> bool {
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip() {
        let p = Prefs { lang: Some(Lang::Pt), theme: ThemePref::Dark, size: Some((1100, 720)) };
        assert_eq!(parse(&render(&p)), p);
        let p = Prefs { lang: None, theme: ThemePref::Light, size: None };
        assert_eq!(parse(&render(&p)), p);
        assert_eq!(parse("garbage\ntheme=neon\n"), Prefs::default());
        // a file from before the size was kept
        assert_eq!(parse("lang=en\ntheme=dark\n").size, None);
    }

    #[test]
    fn a_damaged_size_falls_back_to_the_default() {
        for bad in ["size=", "size=940", "size=x640", "size=940x", "size=-940x640", "size=0x640", "size=1e3x640", "size=940×640", "size=99999999999x640"] {
            let p = parse(bad);
            assert_eq!(p.size, None, "{bad}");
            assert_eq!(p.window_size(), theme::WINDOW_SIZE, "{bad}");
        }
        assert_eq!(parse("size= 1024 x 700 ").size, Some((1024, 700)));
    }

    #[test]
    fn the_saved_size_is_clamped_to_the_minimum_and_a_sane_maximum() {
        let size = |w, h| Prefs { size: Some((w, h)), ..Prefs::default() }.window_size();
        assert_eq!(size(1024, 700), vec2(1024.0, 700.0));
        assert_eq!(size(300, 200), theme::WINDOW_MIN_SIZE);
        assert_eq!(size(500, 900), vec2(theme::WINDOW_MIN_SIZE.x, 900.0));
        assert_eq!(size(4_000_000, 700), vec2(SIZE_MAX, 700.0));
        assert_eq!(clamp_size(vec2(0.0, 0.0)), theme::WINDOW_MIN_SIZE);
    }

    #[test]
    fn language_ids() {
        assert_eq!(lang_from_langid(Some(0x0416)), Lang::Pt); // pt-BR
        assert_eq!(lang_from_langid(Some(0x0816)), Lang::Pt); // pt-PT
        assert_eq!(lang_from_langid(Some(0x0409)), Lang::En);
        assert_eq!(lang_from_langid(Some(0x0407)), Lang::En); // German: English
        assert_eq!(lang_from_langid(None), Lang::En);
    }
}
