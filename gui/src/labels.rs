//! Button functions, keys, media keys and macro events in the window's words. The
//! names of keys come from the core's table; only how they are shown is decided here.

use crate::i18n::{Lang, S};
use eframe::egui::Key;
use rvt::buttons::{self, Action, WheelDir};
use rvt::keys;
use rvt::macros::{self, PlayMode, What};

/// How a key is shown: its label on a keyboard ("A", "F5", "Enter"), else the core's name.
pub fn key_label(lang: Lang, usage: u8) -> String {
    let Some(name) = keys::key_name(usage) else {
        return format!("0x{usage:02X}");
    };
    let fixed = match name.as_str() {
        "enter" => "Enter",
        "escape" => "Esc",
        "backspace" => "Backspace",
        "tab" => "Tab",
        "space" => return lang.tr(S::KeySpace).into(),
        "capslock" => "Caps Lock",
        "printscreen" => "Print Screen",
        "scrolllock" => "Scroll Lock",
        "pause" => "Pause",
        "insert" => "Insert",
        "home" => "Home",
        "pageup" => "Page Up",
        "delete" => "Delete",
        "end" => "End",
        "pagedown" => "Page Down",
        "right" => "→",
        "left" => "←",
        "down" => "↓",
        "up" => "↑",
        "numlock" => "Num Lock",
        "application" => "Menu",
        "lctrl" => return lang.tr(S::KeyLCtrl).into(),
        "lshift" => return lang.tr(S::KeyLShift).into(),
        "lalt" => return lang.tr(S::KeyLAlt).into(),
        "lwin" => return lang.tr(S::KeyLWin).into(),
        "rctrl" => return lang.tr(S::KeyRCtrl).into(),
        "rshift" => return lang.tr(S::KeyRShift).into(),
        "ralt" => return lang.tr(S::KeyRAlt).into(),
        "rwin" => return lang.tr(S::KeyRWin).into(),
        "europe1" => return lang.tr(S::KeyIsoHash).into(),
        "europe2" => return lang.tr(S::KeyIsoBackslash).into(),
        "power" => return lang.tr(S::KeyPower).into(),
        "minus" => "-",
        "equal" => "=",
        "lbracket" => "[",
        "rbracket" => "]",
        "backslash" => "\\",
        "semicolon" => ";",
        "quote" => "'",
        "grave" => "`",
        "comma" => ",",
        "period" => ".",
        "slash" => "/",
        _ => "",
    };
    if !fixed.is_empty() {
        return fixed.to_string();
    }
    if let Some(n) = name.strip_prefix("kp") {
        let n = n.trim_start_matches('-');
        return lang.fill(S::KeyKeypad, &[&n.replace("divide", "/").replace("multiply", "*").replace("minus", "-").replace("plus", "+").replace("enter", "Enter").replace("period", ".").replace("equal", "=")]);
    }
    if name.len() == 1 || name.starts_with('f') {
        return name.to_uppercase();
    }
    name
}

/// The media keys the core knows, with their names in the window.
pub fn media_label(lang: Lang, usage: u16) -> String {
    let s = match keys::media_name(usage) {
        Some("play-pause") => S::MediaPlayPause,
        Some("next") => S::MediaNext,
        Some("previous") => S::MediaPrevious,
        Some("stop") => S::MediaStop,
        Some("mute") => S::MediaMute,
        Some("volume-up") => S::MediaVolumeUp,
        Some("volume-down") => S::MediaVolumeDown,
        Some("calculator") => S::MediaCalculator,
        Some("mail") => S::MediaMail,
        Some("media-player") => S::MediaPlayer,
        Some("my-computer") => S::MediaMyComputer,
        Some("browser-home") => S::MediaBrowserHome,
        Some("search") => S::MediaSearch,
        Some("browser-back") => S::MediaBrowserBack,
        Some("browser-forward") => S::MediaBrowserForward,
        Some("browser-stop") => S::MediaBrowserStop,
        Some("browser-refresh") => S::MediaBrowserRefresh,
        Some("browser-favorites") => S::MediaBrowserFavorites,
        _ => return lang.fill(S::MediaUnknown, &[&format!("{usage:#06X}")]),
    };
    lang.tr(s).into()
}

/// The modifiers of a combination, in the order Ctrl, Shift, Alt, Win (left or right).
pub fn modifier_labels(lang: Lang, mask: u8) -> Vec<String> {
    let mut out = Vec::new();
    for (bits, s) in [(0x11, S::ModCtrl), (0x22, S::ModShift), (0x44, S::ModAlt), (0x88, S::ModWin)] {
        if mask & bits != 0 {
            out.push(lang.tr(s).to_string());
        }
    }
    out
}

pub fn wheel_label(lang: Lang, d: WheelDir) -> String {
    lang.tr(match d {
        WheelDir::Up => S::WheelUp,
        WheelDir::Down => S::WheelDown,
        WheelDir::Left => S::WheelLeft,
        WheelDir::Right => S::WheelRight,
    })
    .into()
}

/// What a button does, in words. `macro_name` gives the name of a macro by index.
pub fn action_text(lang: Lang, slot: usize, a: Action, macro_name: &dyn Fn(u8) -> Option<String>) -> String {
    match a {
        Action::Mouse(buttons::MOUSE_LEFT) => lang.tr(S::FnLeft).into(),
        Action::Mouse(buttons::MOUSE_RIGHT) => lang.tr(S::FnRight).into(),
        Action::Mouse(buttons::MOUSE_MIDDLE) => lang.tr(S::FnMiddle).into(),
        Action::Mouse(buttons::MOUSE_BACK) => lang.tr(S::FnBack).into(),
        Action::Mouse(buttons::MOUSE_FORWARD) => lang.tr(S::FnForward).into(),
        Action::Mouse(m) => lang.fill(S::FnMouseMask, &[&format!("{m:02X}")]),
        Action::Key(k) => lang.fill(S::FnKey, &[&key_label(lang, k)]),
        Action::Combo { mods, k1, k2 } => {
            let mut parts = modifier_labels(lang, mods);
            parts.push(key_label(lang, k1));
            if k2 != 0 {
                parts.push(key_label(lang, k2));
            }
            lang.fill(S::FnCombo, &[&parts.join(" + ")])
        }
        Action::Keys(k) => {
            let parts: Vec<String> = k.iter().filter(|&&u| u != 0).map(|&u| key_label(lang, u)).collect();
            lang.fill(S::FnKeys, &[&parts.join(" + ")])
        }
        Action::Media(u) => lang.fill(S::FnMedia, &[&media_label(lang, u)]),
        Action::Macro(i) => match macro_name(i) {
            Some(n) => lang.fill(S::FnMacroNamed, &[&(u16::from(i) + 1).to_string(), &n]),
            None => lang.fill(S::FnMacro, &[&(u16::from(i) + 1).to_string()]),
        },
        Action::Disabled => lang.tr(S::FnDisabled).into(),
        Action::Dpi(5) => lang.tr(S::FnDpiUp).into(),
        Action::Dpi(6) => lang.tr(S::FnDpiDown).into(),
        Action::Dpi(3) => lang.tr(S::FnDpiCycleUp).into(),
        Action::Dpi(4) => lang.tr(S::FnDpiCycleDown).into(),
        Action::Dpi(f) => lang.fill(S::FnDpiOther, &[&f.to_string()]),
        Action::Special(1) => lang.tr(S::FnSniper).into(),
        Action::Special(2) => lang.tr(S::FnFire).into(),
        Action::Special(n) => lang.fill(S::FnSpecialOther, &[&n.to_string()]),
        Action::Device(0) => lang.tr(S::FnPolling).into(),
        Action::Device(2) => lang.tr(S::FnNextProfile).into(),
        Action::Device(3) => lang.tr(S::FnNextReceiver).into(),
        Action::Device(n) => lang.fill(S::FnDeviceOther, &[&n.to_string()]),
        Action::WheelDir(d) => wheel_label(lang, d),
        Action::Wheel { .. } => match a.wheel_dir(slot) {
            Some(d) => wheel_label(lang, d),
            None => lang.tr(S::FnUnknown).into(),
        },
        Action::Default => {
            // What the firmware does by default on this slot, when it is known.
            let factory = buttons::default_bytes(slot).map(Action::decode).filter(|f| *f != Action::Default);
            match factory {
                Some(f) => lang.fill(S::FnDefaultIs, &[&after_colon(lang, &action_text(lang, slot, f, macro_name))]),
                None => lang.tr(S::FnUnassigned).into(),
            }
        }
        Action::Unknown(_) => lang.tr(S::FnUnknown).into(),
    }
}

/// "troca da taxa" for "Troca da taxa" after a colon; an acronym ("DPI") stays.
pub fn lower_first(s: &str) -> String {
    let mut c = s.chars();
    match (c.next(), c.next()) {
        (Some(a), Some(b)) if a.is_uppercase() && !b.is_uppercase() => {
            let mut out: String = a.to_lowercase().collect();
            out.push_str(&s[a.len_utf8()..]);
            out
        }
        _ => s.to_string(),
    }
}

/// A function named after a colon: in lower case in Portuguese ("Padrão: voltar");
/// English keeps the capital the function has everywhere else ("Default: Back").
pub fn after_colon(lang: Lang, s: &str) -> String {
    if lang == Lang::En { s.to_string() } else { lower_first(s) }
}

/// A play mode in words.
pub fn play_mode_text(lang: Lang, m: PlayMode) -> String {
    match m {
        PlayMode::Repeat(1) => lang.tr(S::PlayOnce).into(),
        PlayMode::Repeat(n) => lang.fill(S::PlayRepeatN, &[&lang.int(u64::from(n))]),
        PlayMode::Toggle => lang.tr(S::PlayToggle).into(),
        PlayMode::WhileHeld => lang.tr(S::PlayHeld).into(),
    }
}

pub fn mouse_button_label(lang: Lang, b: u8) -> String {
    lang.tr(match b {
        0 => S::MouseLeft,
        1 => S::MouseRight,
        2 => S::MouseMiddle,
        3 => S::MouseBack,
        _ => S::MouseForward,
    })
    .into()
}

/// The "what" and "which" columns of one macro event.
pub fn event_text(lang: Lang, e: &macros::Event) -> (String, String) {
    match e.what {
        What::Key(k) => (lang.tr(if e.down { S::EvKeyDown } else { S::EvKeyUp }).into(), key_label(lang, k)),
        What::Button(b) => (lang.tr(if e.down { S::EvButtonDown } else { S::EvButtonUp }).into(), mouse_button_label(lang, b)),
        What::Wheel(d) => (
            lang.tr(S::EvWheel).into(),
            lang.tr(match d {
                WheelDir::Up => S::WheelShortUp,
                WheelDir::Down => S::WheelShortDown,
                WheelDir::Left => S::WheelShortLeft,
                WheelDir::Right => S::WheelShortRight,
            })
            .into(),
        ),
        What::Move { x, y } => (lang.tr(S::EvMove).into(), format!("{x}, {y}")),
        What::Pointer { x, y, .. } => (lang.tr(S::EvPointer).into(), format!("{x}, {y}")),
        What::Unknown(c) => (lang.tr(S::EvRaw).into(), format!("0x{c:02X}")),
    }
}

/// The HID usage of a key from the window's own key events. The physical key is
/// preferred: a usage names a position on the keyboard, not a letter.
pub fn usage_of_key(key: Key) -> Option<u8> {
    let name: &str = match key {
        Key::ArrowDown => "down",
        Key::ArrowLeft => "left",
        Key::ArrowRight => "right",
        Key::ArrowUp => "up",
        Key::Escape => "escape",
        Key::Tab => "tab",
        Key::Backspace => "backspace",
        Key::Enter => "enter",
        Key::Space => "space",
        Key::Insert => "insert",
        Key::Delete => "delete",
        Key::Home => "home",
        Key::End => "end",
        Key::PageUp => "pageup",
        Key::PageDown => "pagedown",
        Key::Comma => "comma",
        Key::Backslash => "backslash",
        Key::Slash => "slash",
        Key::OpenBracket => "lbracket",
        Key::CloseBracket => "rbracket",
        Key::Backtick => "grave",
        Key::Minus => "minus",
        Key::Period => "period",
        Key::Equals => "equal",
        Key::Semicolon => "semicolon",
        Key::Quote => "quote",
        Key::IntlBackslash => "europe2",
        Key::ShiftLeft => "lshift",
        Key::ShiftRight => "rshift",
        Key::ControlLeft => "lctrl",
        Key::ControlRight => "rctrl",
        Key::AltLeft => "lalt",
        Key::AltRight => "ralt",
        Key::SuperLeft => "lwin",
        Key::SuperRight => "rwin",
        Key::CapsLock => "capslock",
        Key::NumLock => "numlock",
        Key::ScrollLock => "scrolllock",
        Key::PrintScreen => "printscreen",
        Key::Pause => "pause",
        Key::Menu => "application",
        Key::Num0 => "0",
        Key::Num1 => "1",
        Key::Num2 => "2",
        Key::Num3 => "3",
        Key::Num4 => "4",
        Key::Num5 => "5",
        Key::Num6 => "6",
        Key::Num7 => "7",
        Key::Num8 => "8",
        Key::Num9 => "9",
        k => {
            let n = k.name();
            // Letters and F1..F24 share their names with the core's table.
            if n.len() == 1 && n.chars().all(|c| c.is_ascii_alphabetic()) {
                return keys::key_usage(&n.to_ascii_lowercase());
            }
            if let Some(num) = n.strip_prefix('F').and_then(|d| d.parse::<u8>().ok()) {
                if (1..=24).contains(&num) {
                    return keys::key_usage(&format!("f{num}"));
                }
            }
            return None;
        }
    };
    keys::key_usage(name)
}

/// Every key of the core's table except the modifiers, for the searchable list.
pub fn key_list() -> Vec<(String, u8)> {
    keys::all_keys().into_iter().filter(|(_, u)| !keys::is_modifier(*u)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_read_like_a_keyboard() {
        assert_eq!(key_label(Lang::Pt, 0x04), "A");
        assert_eq!(key_label(Lang::En, 0x3A), "F1");
        assert_eq!(key_label(Lang::Pt, 0x2C), "Espaço");
        assert_eq!(key_label(Lang::Pt, 0xE0), "Ctrl esquerdo");
        assert_eq!(key_label(Lang::En, 0x59), "Keypad 1");
        assert_eq!(usage_of_key(Key::A), Some(0x04));
        assert_eq!(usage_of_key(Key::F13), Some(0x68));
        assert_eq!(usage_of_key(Key::ControlLeft), Some(0xE0));
        assert_eq!(usage_of_key(Key::Num0), Some(0x27));
        assert!(key_list().iter().all(|(_, u)| !keys::is_modifier(*u)));
        // No key of the list shows the core's raw name (lowercase English).
        for lang in [Lang::Pt, Lang::En] {
            for (name, u) in keys::all_keys() {
                let label = key_label(lang, u);
                assert!(name.len() == 1 || label != name, "{name} has no label");
            }
        }
        assert_eq!(key_label(Lang::Pt, 0x66), "Ligar/desligar");
    }

    #[test]
    fn every_media_key_and_function_has_words() {
        for &(_, u) in keys::MEDIA {
            assert!(!media_label(Lang::Pt, u).contains("0x"), "{u:#x}");
        }
        let none = |_: u8| None;
        for slot in buttons::WRITABLE_SLOTS {
            let t = action_text(Lang::Pt, slot, Action::Default, &none);
            assert!(!t.is_empty());
        }
        assert_eq!(action_text(Lang::Pt, 0, Action::Combo { mods: 1, k1: 6, k2: 0 }, &none), "Combinação Ctrl + C");
        assert_eq!(action_text(Lang::En, 9, Action::decode([0x0B, 0xFF, 0, 0xFF]), &none), "Scroll up");
        assert_eq!(action_text(Lang::En, 13, Action::Default, &none), "Default: Change polling rate");
        assert_eq!(action_text(Lang::Pt, 13, Action::Default, &none), "Padrão: troca da taxa de polling");
        let named = |i: u8| (i == 0).then(|| "Copiar".to_string());
        assert_eq!(action_text(Lang::Pt, 1, Action::Macro(0), &named), "Macro 1 · Copiar");
    }
}
