//! Names of USB keyboard usages (usage page 0x07) and of common consumer-control
//! usages (usage page 0x0C). Pure.
//!
//! The tables are built from the public "HID Usage Tables" of the USB-IF. The
//! names are rvt's own: lower case, no spaces, so they can be typed on a command
//! line.

use crate::error::Error;

/// Modifier usages 0xE0..=0xE7 in the order of the HID modifier byte (bit 0 first).
pub const MODIFIERS: [(&str, u8); 8] = [
    ("lctrl", 0xE0),
    ("lshift", 0xE1),
    ("lalt", 0xE2),
    ("lwin", 0xE3),
    ("rctrl", 0xE4),
    ("rshift", 0xE5),
    ("ralt", 0xE6),
    ("rwin", 0xE7),
];

/// Extra spellings accepted when typing a key name. The left-hand modifier is meant.
const ALIASES: &[(&str, &str)] = &[
    ("ctrl", "lctrl"),
    ("control", "lctrl"),
    ("shift", "lshift"),
    ("alt", "lalt"),
    ("win", "lwin"),
    ("gui", "lwin"),
    ("super", "lwin"),
    ("esc", "escape"),
    ("return", "enter"),
    ("bksp", "backspace"),
    ("del", "delete"),
    ("ins", "insert"),
    ("pgup", "pageup"),
    ("pgdn", "pagedown"),
    ("pgdown", "pagedown"),
    ("spacebar", "space"),
    ("menu", "application"),
    ("caps", "capslock"),
    ("prtsc", "printscreen"),
];

/// Fixed names of the non-letter, non-digit, non-function keys, by usage.
const NAMED: &[(u8, &str)] = &[
    (0x28, "enter"),
    (0x29, "escape"),
    (0x2A, "backspace"),
    (0x2B, "tab"),
    (0x2C, "space"),
    (0x2D, "minus"),
    (0x2E, "equal"),
    (0x2F, "lbracket"),
    (0x30, "rbracket"),
    (0x31, "backslash"),
    (0x32, "europe1"),
    (0x33, "semicolon"),
    (0x34, "quote"),
    (0x35, "grave"),
    (0x36, "comma"),
    (0x37, "period"),
    (0x38, "slash"),
    (0x39, "capslock"),
    (0x46, "printscreen"),
    (0x47, "scrolllock"),
    (0x48, "pause"),
    (0x49, "insert"),
    (0x4A, "home"),
    (0x4B, "pageup"),
    (0x4C, "delete"),
    (0x4D, "end"),
    (0x4E, "pagedown"),
    (0x4F, "right"),
    (0x50, "left"),
    (0x51, "down"),
    (0x52, "up"),
    (0x53, "numlock"),
    (0x54, "kp-divide"),
    (0x55, "kp-multiply"),
    (0x56, "kp-minus"),
    (0x57, "kp-plus"),
    (0x58, "kp-enter"),
    (0x63, "kp-period"),
    (0x64, "europe2"),
    (0x65, "application"),
    (0x66, "power"),
    (0x67, "kp-equal"),
];

/// Name of a keyboard usage, if it is in the table.
pub fn key_name(usage: u8) -> Option<String> {
    match usage {
        0x04..=0x1D => Some(((b'a' + (usage - 0x04)) as char).to_string()),
        0x1E..=0x26 => Some(((b'1' + (usage - 0x1E)) as char).to_string()),
        0x27 => Some("0".to_string()),
        0x3A..=0x45 => Some(format!("f{}", usage - 0x3A + 1)),
        0x59..=0x61 => Some(format!("kp{}", usage - 0x59 + 1)),
        0x62 => Some("kp0".to_string()),
        0x68..=0x73 => Some(format!("f{}", usage - 0x68 + 13)),
        0xE0..=0xE7 => Some(MODIFIERS[usize::from(usage - 0xE0)].0.to_string()),
        u => NAMED.iter().find(|&&(x, _)| x == u).map(|&(_, n)| n.to_string()),
    }
}

/// Usage of a key name, or `None`. Case does not matter; aliases are accepted.
pub fn key_usage(name: &str) -> Option<u8> {
    let n = name.trim().to_ascii_lowercase();
    let n = ALIASES.iter().find(|&&(a, _)| a == n).map_or(n.as_str(), |&(_, real)| real);
    all_keys().into_iter().find(|(nm, _)| nm == n).map(|(_, u)| u)
}

/// Every keyboard name rvt accepts, with its usage, in usage order.
pub fn all_keys() -> Vec<(String, u8)> {
    (0u8..=255)
        .filter_map(|u| key_name(u).map(|n| (n, u)))
        .collect()
}

/// True for the eight modifier usages.
pub fn is_modifier(usage: u8) -> bool {
    (0xE0..=0xE7).contains(&usage)
}

/// Bit of the HID modifier byte of a modifier usage.
pub fn modifier_bit(usage: u8) -> Option<u8> {
    is_modifier(usage).then(|| 1u8 << (usage - 0xE0))
}

/// Names of the modifiers set in a modifier byte, left Ctrl first.
pub fn modifier_names(mask: u8) -> Vec<&'static str> {
    MODIFIERS
        .iter()
        .enumerate()
        .filter(|&(i, _)| mask & (1 << i) != 0)
        .map(|(_, &(n, _))| n)
        .collect()
}

/// Consumer-control usages (usage page 0x0C), as written in a media button
/// (`04 00 HH LL`, high byte first).
pub const MEDIA: &[(&str, u16)] = &[
    ("play-pause", 0x00CD),
    ("next", 0x00B5),
    ("previous", 0x00B6),
    ("stop", 0x00B7),
    ("mute", 0x00E2),
    ("volume-up", 0x00E9),
    ("volume-down", 0x00EA),
    ("calculator", 0x0192),
    ("mail", 0x018A),
    ("media-player", 0x0183),
    ("my-computer", 0x0194),
    ("browser-home", 0x0223),
    ("search", 0x0221),
    ("browser-back", 0x0224),
    ("browser-forward", 0x0225),
    ("browser-stop", 0x0226),
    ("browser-refresh", 0x0227),
    ("browser-favorites", 0x022A),
];

pub fn media_name(usage: u16) -> Option<&'static str> {
    MEDIA.iter().find(|&&(_, u)| u == usage).map(|&(n, _)| n)
}

pub fn media_usage(name: &str) -> Option<u16> {
    let n = name.trim().to_ascii_lowercase();
    MEDIA.iter().find(|&&(m, _)| m == n).map(|&(_, u)| u)
}

/// The text printed by `rvt keys`.
pub fn render_table() -> String {
    let mut s = String::new();
    s.push_str("Keyboard keys (key:NAME, combo:..., keys:...), usage page 0x07:\n");
    let mut line = String::from("  ");
    for (name, usage) in all_keys() {
        let item = format!("{name} ({usage:02X})");
        if line.len() + item.len() + 2 > 78 {
            s.push_str(line.trim_end());
            s.push('\n');
            line = String::from("  ");
        }
        line.push_str(&item);
        line.push_str("  ");
    }
    s.push_str(line.trim_end());
    s.push('\n');
    s.push_str("Modifiers also accepted as ctrl, shift, alt, win (the left-hand key).\n");
    s.push_str("Other spellings: esc, return, del, ins, pgup, pgdn, menu.\n\n");
    s.push_str("Media keys (media:NAME), consumer usage page 0x0C:\n");
    let mut line = String::from("  ");
    for &(name, usage) in MEDIA {
        let item = format!("{name} ({usage:04X})");
        if line.len() + item.len() + 2 > 78 {
            s.push_str(line.trim_end());
            s.push('\n');
            line = String::from("  ");
        }
        line.push_str(&item);
        line.push_str("  ");
    }
    s.push_str(line.trim_end());
    s.push('\n');
    s
}

/// A key name that must exist, with the list of choices in the error.
pub fn require_key(name: &str, what: &str) -> Result<u8, Error> {
    key_usage(name).ok_or_else(|| {
        Error::Invalid(format!("{what}: unknown key '{name}' (see 'rvt keys' for the names)"))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn letters_digits_and_function_keys() {
        assert_eq!(key_usage("a"), Some(0x04));
        assert_eq!(key_usage("Z"), Some(0x1D));
        assert_eq!(key_usage("1"), Some(0x1E));
        assert_eq!(key_usage("9"), Some(0x26));
        assert_eq!(key_usage("0"), Some(0x27));
        assert_eq!(key_usage("f1"), Some(0x3A));
        assert_eq!(key_usage("f12"), Some(0x45));
        assert_eq!(key_usage("f13"), Some(0x68));
        assert_eq!(key_usage("f24"), Some(0x73));
        assert_eq!(key_usage("f25"), None);
        assert_eq!(key_name(0x06).as_deref(), Some("c"));
    }

    #[test]
    fn navigation_punctuation_keypad() {
        assert_eq!(key_usage("enter"), Some(0x28));
        assert_eq!(key_usage("esc"), Some(0x29));
        assert_eq!(key_usage("space"), Some(0x2C));
        assert_eq!(key_usage("home"), Some(0x4A));
        assert_eq!(key_usage("pgdn"), Some(0x4E));
        assert_eq!(key_usage("up"), Some(0x52));
        assert_eq!(key_usage("comma"), Some(0x36));
        assert_eq!(key_usage("kp1"), Some(0x59));
        assert_eq!(key_usage("kp9"), Some(0x61));
        assert_eq!(key_usage("kp0"), Some(0x62));
        assert_eq!(key_usage("kp-enter"), Some(0x58));
    }

    #[test]
    fn the_eight_modifiers() {
        for (i, &(name, usage)) in MODIFIERS.iter().enumerate() {
            assert_eq!(usage, 0xE0 + i as u8);
            assert_eq!(key_usage(name), Some(usage));
            assert_eq!(modifier_bit(usage), Some(1 << i));
            assert!(is_modifier(usage));
        }
        assert_eq!(key_usage("ctrl"), Some(0xE0));
        assert_eq!(key_usage("shift"), Some(0xE1));
        assert_eq!(key_usage("win"), Some(0xE3));
        assert_eq!(modifier_names(0x05), vec!["lctrl", "lalt"]);
        assert_eq!(modifier_bit(0x04), None);
    }

    #[test]
    fn names_are_unique_and_round_trip() {
        let all = all_keys();
        for (name, usage) in &all {
            assert_eq!(key_usage(name), Some(*usage), "{name}");
            assert!(!name.contains('+') && !name.contains(' '), "{name}");
        }
        let mut names: Vec<&String> = all.iter().map(|(n, _)| n).collect();
        names.sort();
        names.dedup();
        assert_eq!(names.len(), all.len(), "a name is used twice");
    }

    #[test]
    fn media_table() {
        for (name, usage) in [
            ("play-pause", 0xCD),
            ("next", 0xB5),
            ("previous", 0xB6),
            ("stop", 0xB7),
            ("mute", 0xE2),
            ("volume-up", 0xE9),
            ("volume-down", 0xEA),
            ("calculator", 0x192),
            ("mail", 0x18A),
            ("media-player", 0x183),
            ("my-computer", 0x194),
            ("browser-home", 0x223),
            ("search", 0x221),
        ] {
            assert_eq!(media_usage(name), Some(usage), "{name}");
            assert_eq!(media_name(usage), Some(name));
        }
        assert_eq!(media_usage("nonsense"), None);
    }

    #[test]
    fn table_text_lists_everything() {
        let t = render_table();
        assert!(t.contains("f24 (73)") && t.contains("volume-up (00E9)") && t.contains("lwin (E3)"));
    }
}
