//! Button remapping, pure: the typed action of a button slot, its four bytes, the
//! command-line spelling, and the rules a profile must keep. See PROTOCOL.md 3.3.
//!
//! Macro numbers are 1..=12 for people (command line, output) and 0..=11 in the
//! slot byte, like the vendor's own.

use crate::error::Error;
use crate::keys;
use crate::macros::MacroState;
use crate::profile::BUTTON_SLOTS;

/// The ten slots of this mouse's buttons. Slots 7, 8, 11, 12 and 14 are never written.
pub const WRITABLE_SLOTS: [usize; 10] = [0, 1, 2, 3, 4, 5, 6, 9, 10, 13];

/// Slot numbers of the two wheel slots.
pub const WHEEL_UP_SLOT: usize = 9;
pub const WHEEL_DOWN_SLOT: usize = 10;

/// Command-line names of the ten buttons, with their slot.
pub const BUTTON_NAMES: [(&str, usize); 10] = [
    ("left", 0),
    ("middle", 1),
    ("right", 2),
    ("dpi-up", 3),
    ("dpi-down", 4),
    ("forward", 5),
    ("back", 6),
    ("wheel-up", 9),
    ("wheel-down", 10),
    ("bottom", 13),
];

pub fn is_writable_slot(slot: usize) -> bool {
    WRITABLE_SLOTS.contains(&slot)
}

pub fn is_wheel_slot(slot: usize) -> bool {
    slot == WHEEL_UP_SLOT || slot == WHEEL_DOWN_SLOT
}

pub fn slot_of_name(name: &str) -> Option<usize> {
    let n = name.trim().to_ascii_lowercase();
    BUTTON_NAMES.iter().find(|&&(b, _)| b == n).map(|&(_, s)| s)
}

pub fn name_of_slot(slot: usize) -> Option<&'static str> {
    BUTTON_NAMES.iter().find(|&&(_, s)| s == slot).map(|&(n, _)| n)
}

/// The explicit default the vendor writes for "restore default" (PROTOCOL.md 3.3).
pub fn default_bytes(slot: usize) -> Option<[u8; 4]> {
    Some(match slot {
        0 => [0x03, 0x00, 0x01, 0x00],
        1 => [0x03, 0x00, 0x04, 0x00],
        2 => [0x03, 0x00, 0x02, 0x00],
        3 => [0x08, 0x00, 0x05, 0x00],
        4 => [0x08, 0x00, 0x06, 0x00],
        5 => [0x03, 0x00, 0x10, 0x00],
        6 => [0x03, 0x00, 0x08, 0x00],
        9 | 10 => [0x0B, 0xFF, 0x00, 0xFF],
        13 => [0x0A, 0x00, 0x00, 0x00],
        _ => return None,
    })
}

/// Mouse button masks of the `03 00 MM 00` slot.
pub const MOUSE_LEFT: u8 = 0x01;
pub const MOUSE_RIGHT: u8 = 0x02;
pub const MOUSE_MIDDLE: u8 = 0x04;
pub const MOUSE_BACK: u8 = 0x08;
pub const MOUSE_FORWARD: u8 = 0x10;

/// What a wheel slot does, in terms of the scrolling it produces.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WheelDir {
    Up,
    Down,
    Left,
    Right,
}

impl WheelDir {
    pub fn horizontal(self) -> bool {
        matches!(self, WheelDir::Left | WheelDir::Right)
    }

    pub fn name(self) -> &'static str {
        match self {
            WheelDir::Up => "wheel-up",
            WheelDir::Down => "wheel-down",
            WheelDir::Left => "wheel-left",
            WheelDir::Right => "wheel-right",
        }
    }

    /// The direction a wheel slot produces when its flag byte is 0: slot 9 scrolls up
    /// (right sideways), slot 10 scrolls down (left sideways). Derived from the
    /// vendor's codec; the horizontal half has not been tried on a mouse.
    fn natural(slot: usize, horizontal: bool) -> WheelDir {
        match (slot == WHEEL_UP_SLOT, horizontal) {
            (true, false) => WheelDir::Up,
            (false, false) => WheelDir::Down,
            (true, true) => WheelDir::Right,
            (false, true) => WheelDir::Left,
        }
    }

    fn opposite(self) -> WheelDir {
        match self {
            WheelDir::Up => WheelDir::Down,
            WheelDir::Down => WheelDir::Up,
            WheelDir::Left => WheelDir::Right,
            WheelDir::Right => WheelDir::Left,
        }
    }
}

/// The function of one button slot.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    /// `00 00 KK 00`: a keyboard usage.
    Key(u8),
    /// `02 K1 MM K2`: modifier mask, up to two keys.
    Combo { mods: u8, k1: u8, k2: u8 },
    /// `0D K1 K2 K3`: up to three plain keys, unused ones 0.
    Keys([u8; 3]),
    /// `03 00 MM 00`: mouse button mask.
    Mouse(u8),
    /// `04 00 HH LL`: consumer-control usage.
    Media(u16),
    /// `05 00 II 00`: macro index 0..=11 (shown as number 1..=12).
    Macro(u8),
    /// `07 00 00 00`.
    Disabled,
    /// `08 00 NN 00`: 3 cycle up, 4 cycle down, 5 stage up, 6 stage down.
    Dpi(u8),
    /// `09 00 NN 00`: 1 sniper, 2 fire.
    Special(u8),
    /// `0A 00 NN 00`: 0 polling-rate switch, 2 next profile, 3 next receiver.
    Device(u8),
    /// A wheel function chosen by what it should scroll. Encoding needs the slot.
    WheelDir(WheelDir),
    /// `0B/0C FF DD FF` exactly as stored, when only the bytes are known.
    Wheel { horizontal: bool, flip: u8 },
    /// `FF FF FF FF` when read. Written as the explicit default of the slot.
    Default,
    /// Anything else, kept as read.
    Unknown([u8; 4]),
}

fn invalid(msg: impl Into<String>) -> Error {
    Error::Invalid(msg.into())
}

impl Action {
    /// The four bytes to write into `slot`.
    pub fn encode(&self, slot: usize) -> Result<[u8; 4], Error> {
        if !is_writable_slot(slot) {
            return Err(invalid(format!("slot {slot} is not a button of this mouse and is never written")));
        }
        let b = match *self {
            Action::Key(k) => [0x00, 0x00, k, 0x00],
            Action::Combo { mods, k1, k2 } => [0x02, k1, mods, k2],
            Action::Keys(k) => [0x0D, k[0], k[1], k[2]],
            Action::Mouse(m) => [0x03, 0x00, m, 0x00],
            Action::Media(u) => [0x04, 0x00, (u >> 8) as u8, u as u8],
            Action::Macro(i) => {
                if i > 11 {
                    return Err(invalid(format!("macro number {} invalid: use 1 to 12", u16::from(i) + 1)));
                }
                [0x05, 0x00, i, 0x00]
            }
            Action::Disabled => [0x07, 0x00, 0x00, 0x00],
            Action::Dpi(n) => [0x08, 0x00, n, 0x00],
            Action::Special(n) => [0x09, 0x00, n, 0x00],
            Action::Device(n) => [0x0A, 0x00, n, 0x00],
            Action::WheelDir(dir) => {
                if !is_wheel_slot(slot) {
                    return Err(invalid(format!(
                        "{} can only be given to the wheel buttons (wheel-up, wheel-down)",
                        dir.name()
                    )));
                }
                let horizontal = dir.horizontal();
                let flip = u8::from(WheelDir::natural(slot, horizontal) != dir);
                [if horizontal { 0x0C } else { 0x0B }, 0xFF, flip, 0xFF]
            }
            Action::Wheel { horizontal, flip } => [if horizontal { 0x0C } else { 0x0B }, 0xFF, flip, 0xFF],
            Action::Default => default_bytes(slot).ok_or_else(|| invalid("no default for this slot"))?,
            Action::Unknown(_) => return Err(invalid("an unrecognised slot value cannot be written")),
        };
        Ok(b)
    }

    /// What four slot bytes mean. Reading is lenient about the flag bytes of a mouse
    /// button and of a disabled slot, which the factory fills with `01` and `08`.
    pub fn decode(b: [u8; 4]) -> Action {
        match b {
            [0xFF, 0xFF, 0xFF, 0xFF] => Action::Default,
            [0x00, 0x00, k, 0x00] => Action::Key(k),
            [0x02, k1, mods, k2] => Action::Combo { mods, k1, k2 },
            [0x03, 0x00, m, _] => Action::Mouse(m),
            [0x04, 0x00, h, l] => Action::Media(u16::from_be_bytes([h, l])),
            [0x05, 0x00, i, 0x00] => Action::Macro(i),
            [0x07, _, _, _] => Action::Disabled,
            [0x08, 0x00, n, 0x00] => Action::Dpi(n),
            [0x09, 0x00, n, 0x00] => Action::Special(n),
            [0x0A, 0x00, n, 0x00] => Action::Device(n),
            [0x0B, 0xFF, d, 0xFF] => Action::Wheel { horizontal: false, flip: d },
            [0x0C, 0xFF, d, 0xFF] => Action::Wheel { horizontal: true, flip: d },
            [0x0D, a, b, c] => Action::Keys([a, b, c]),
            other => Action::Unknown(other),
        }
    }

    /// The wheel function a wheel slot has, from its bytes.
    pub fn wheel_dir(&self, slot: usize) -> Option<WheelDir> {
        match *self {
            Action::WheelDir(d) => Some(d),
            Action::Wheel { horizontal, flip } if is_wheel_slot(slot) => {
                let natural = WheelDir::natural(slot, horizontal);
                Some(if flip == 1 { natural.opposite() } else { natural })
            }
            _ => None,
        }
    }

    /// True for the two wheel functions, whatever the slot.
    pub fn is_wheel_function(&self) -> bool {
        matches!(self, Action::WheelDir(_) | Action::Wheel { .. })
    }

    /// The spelling `rvt set button.NAME=...` accepts, when there is one.
    pub fn to_cli(&self, slot: Option<usize>) -> Option<String> {
        Some(match *self {
            Action::Key(k) => format!("key:{}", keys::key_name(k)?),
            Action::Combo { mods, k1, k2 } => {
                let mut parts: Vec<String> = keys::modifier_names(mods).iter().map(|s| s.to_string()).collect();
                parts.push(keys::key_name(k1)?);
                if k2 != 0 {
                    parts.push(keys::key_name(k2)?);
                }
                format!("combo:{}", parts.join("+"))
            }
            Action::Keys(k) => {
                let names: Option<Vec<String>> = k.iter().filter(|&&u| u != 0).map(|&u| keys::key_name(u)).collect();
                format!("keys:{}", names?.join("+"))
            }
            Action::Mouse(m) => match m {
                MOUSE_LEFT => "left".into(),
                MOUSE_RIGHT => "right".into(),
                MOUSE_MIDDLE => "middle".into(),
                MOUSE_BACK => "back".into(),
                MOUSE_FORWARD => "forward".into(),
                _ => return None,
            },
            Action::Media(u) => format!("media:{}", keys::media_name(u)?),
            Action::Macro(i) => format!("macro:{}", u16::from(i) + 1),
            Action::Disabled => "disabled".into(),
            Action::Dpi(5) => "dpi-up".into(),
            Action::Dpi(6) => "dpi-down".into(),
            Action::Dpi(3) => "dpi-cycle-up".into(),
            Action::Dpi(4) => "dpi-cycle-down".into(),
            Action::Special(1) => "sniper".into(),
            Action::Special(2) => "fire".into(),
            Action::Device(0) => "polling-switch".into(),
            Action::Device(2) => "profile-next".into(),
            Action::Device(3) => "receiver-next".into(),
            Action::WheelDir(d) => d.name().into(),
            Action::Wheel { .. } => self.wheel_dir(slot?)?.name().into(),
            Action::Default => "default".into(),
            _ => return None,
        })
    }

    /// A readable name. `slot` lets a wheel function say what it scrolls.
    pub fn name(&self, slot: Option<usize>) -> String {
        match *self {
            Action::Key(k) => format!("key {}", key_label(k)),
            Action::Combo { mods, k1, k2 } => {
                let mut parts: Vec<String> = keys::modifier_names(mods).iter().map(|s| s.to_string()).collect();
                parts.push(key_label(k1));
                if k2 != 0 {
                    parts.push(key_label(k2));
                }
                format!("key combination {}", parts.join("+"))
            }
            Action::Keys(k) => {
                let parts: Vec<String> = k.iter().filter(|&&u| u != 0).map(|&u| key_label(u)).collect();
                if parts.is_empty() {
                    "several keys (none set)".to_string()
                } else {
                    format!("keys together {}", parts.join("+"))
                }
            }
            Action::Mouse(m) => match m {
                MOUSE_LEFT => "left click".into(),
                MOUSE_RIGHT => "right click".into(),
                MOUSE_MIDDLE => "middle click".into(),
                MOUSE_BACK => "back button".into(),
                MOUSE_FORWARD => "forward button".into(),
                m => format!("mouse buttons, mask {m:02X}"),
            },
            Action::Media(u) => match keys::media_name(u) {
                Some(n) => format!("media key {n}"),
                None => format!("media key, usage {u:#06X}"),
            },
            Action::Macro(i) => format!("macro {}", u16::from(i) + 1),
            Action::Disabled => "disabled".into(),
            Action::Dpi(3) => "DPI cycle up".into(),
            Action::Dpi(4) => "DPI cycle down".into(),
            Action::Dpi(5) => "DPI stage up".into(),
            Action::Dpi(6) => "DPI stage down".into(),
            Action::Dpi(n) => format!("DPI function {n}"),
            Action::Special(1) => "sniper".into(),
            Action::Special(2) => "fire".into(),
            Action::Special(n) => format!("special function {n}"),
            Action::Device(0) => "polling-rate switch".into(),
            Action::Device(2) => "next profile".into(),
            Action::Device(3) => "next receiver".into(),
            Action::Device(n) => format!("device function {n}"),
            Action::WheelDir(d) => scroll_text(d),
            Action::Wheel { horizontal, flip } => match slot.and_then(|s| self.wheel_dir(s)) {
                Some(d) => scroll_text(d),
                None => format!(
                    "{} wheel function ({})",
                    if horizontal { "horizontal" } else { "vertical" },
                    if flip == 1 { "reversed" } else { "own direction" }
                ),
            },
            Action::Default => "default (firmware default)".into(),
            Action::Unknown(_) => "unrecognised function".into(),
        }
    }
}

fn scroll_text(d: WheelDir) -> String {
    match d {
        WheelDir::Up => "scroll up",
        WheelDir::Down => "scroll down",
        WheelDir::Left => "scroll left",
        WheelDir::Right => "scroll right",
    }
    .to_string()
}

fn key_label(usage: u8) -> String {
    keys::key_name(usage).unwrap_or_else(|| format!("usage {usage:#04X}"))
}

/// What a slot holds, for output: the name, plus a note for the factory values of
/// slots this mouse does not use and for bytes that do not re-encode to themselves.
pub fn describe(slot: usize, bytes: [u8; 4]) -> String {
    let action = Action::decode(bytes);
    let mut text = action.name(Some(slot));
    match bytes {
        [0x07, 0x00, 0x08, 0x00] => text.push_str(" (factory value of a button this mouse does not have)"),
        [0x03, 0x00, 0x01, 0x01] => text.push_str(" (factory value of a button this mouse does not have)"),
        _ => {
            if let Action::Unknown(b) = action {
                text.push_str(&format!(" ({})", crate::transport::hex(&b)));
            }
        }
    }
    text
}

/// Parse the text after `button.NAME=`.
pub fn parse_action(text: &str) -> Result<Action, Error> {
    let t = text.trim();
    let lower = t.to_ascii_lowercase();
    let (head, arg) = match lower.split_once(':') {
        Some((h, a)) => (h, Some(a)),
        None => (lower.as_str(), None),
    };
    let no_arg = |a: Action| -> Result<Action, Error> {
        match arg {
            None => Ok(a),
            Some(_) => Err(invalid(format!("action '{t}': '{head}' takes no argument"))),
        }
    };
    let need = |what: &str| -> Result<&str, Error> {
        match arg {
            Some(a) if !a.is_empty() => Ok(a),
            _ => Err(invalid(format!("action '{t}': {head}: needs {what}, as in {head}:..."))),
        }
    };
    match head {
        "left" => no_arg(Action::Mouse(MOUSE_LEFT)),
        "right" => no_arg(Action::Mouse(MOUSE_RIGHT)),
        "middle" => no_arg(Action::Mouse(MOUSE_MIDDLE)),
        "back" => no_arg(Action::Mouse(MOUSE_BACK)),
        "forward" => no_arg(Action::Mouse(MOUSE_FORWARD)),
        "dpi-up" => no_arg(Action::Dpi(5)),
        "dpi-down" => no_arg(Action::Dpi(6)),
        "dpi-cycle-up" => no_arg(Action::Dpi(3)),
        "dpi-cycle-down" => no_arg(Action::Dpi(4)),
        "sniper" => no_arg(Action::Special(1)),
        "fire" => no_arg(Action::Special(2)),
        "polling-switch" => no_arg(Action::Device(0)),
        "profile-next" => no_arg(Action::Device(2)),
        "receiver-next" => no_arg(Action::Device(3)),
        "wheel-up" => no_arg(Action::WheelDir(WheelDir::Up)),
        "wheel-down" => no_arg(Action::WheelDir(WheelDir::Down)),
        "wheel-left" => no_arg(Action::WheelDir(WheelDir::Left)),
        "wheel-right" => no_arg(Action::WheelDir(WheelDir::Right)),
        "disabled" => no_arg(Action::Disabled),
        "default" => no_arg(Action::Default),
        "key" => {
            let name = need("a key name")?;
            Ok(Action::Key(keys::require_key(name, "key")?))
        }
        "media" => {
            let name = need("a media key name")?;
            keys::media_usage(name)
                .map(Action::Media)
                .ok_or_else(|| invalid(format!("media: unknown media key '{name}' (see 'rvt keys')")))
        }
        "macro" => {
            let n = need("a macro number 1 to 12")?.trim();
            // digits only: `str::parse` would also take a leading plus sign
            let v: u8 = Some(n)
                .filter(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
                .and_then(|n| n.parse().ok())
                .filter(|v| (1..=12).contains(v))
                .ok_or_else(|| invalid(format!("macro number '{n}' invalid: use 1 to 12")))?;
            Ok(Action::Macro(v - 1))
        }
        "combo" => {
            let spec = need("MOD+...+KEY")?;
            let mut mods = 0u8;
            let mut normal: Vec<u8> = Vec::new();
            for part in spec.split('+') {
                let u = keys::require_key(part, "combo")?;
                match keys::modifier_bit(u) {
                    Some(bit) => mods |= bit,
                    None => normal.push(u),
                }
            }
            if mods == 0 {
                return Err(invalid("combo: needs at least one modifier (ctrl, shift, alt, win, ...); for plain keys use keys:"));
            }
            if normal.is_empty() {
                return Err(invalid("combo: needs a key after the modifiers, as in combo:ctrl+c"));
            }
            if normal.len() > 2 {
                return Err(invalid("combo: at most two keys besides the modifiers"));
            }
            Ok(Action::Combo { mods, k1: normal[0], k2: normal.get(1).copied().unwrap_or(0) })
        }
        "keys" => {
            let spec = need("K1[+K2[+K3]]")?;
            let mut out = [0u8; 3];
            let parts: Vec<&str> = spec.split('+').collect();
            if parts.len() > 3 {
                return Err(invalid("keys: at most three keys"));
            }
            for (i, part) in parts.iter().enumerate() {
                let u = keys::require_key(part, "keys")?;
                if keys::is_modifier(u) {
                    return Err(invalid(format!("keys: '{part}' is a modifier; use combo: for modifiers")));
                }
                out[i] = u;
            }
            Ok(Action::Keys(out))
        }
        _ => Err(invalid(format!(
            "action '{t}' unknown: use left, right, middle, back, forward, key:NAME, combo:MOD+KEY, keys:K1+K2, \
             media:NAME, dpi-up, dpi-down, dpi-cycle-up, dpi-cycle-down, sniper, fire, polling-switch, \
             profile-next, receiver-next, macro:N, wheel-up, wheel-down, wheel-left, wheel-right, disabled or default"
        ))),
    }
}

// ---------------------------------------------------------------------------
// Rules

/// Whether these four bytes are a plain left click.
pub fn is_left_click(bytes: [u8; 4]) -> bool {
    matches!(Action::decode(bytes), Action::Mouse(MOUSE_LEFT))
}

/// Whether one of the ten writable slots is a plain left click.
pub fn has_left_click(slots: &[[u8; 4]; BUTTON_SLOTS]) -> bool {
    WRITABLE_SLOTS.iter().any(|&s| is_left_click(slots[s]))
}

/// Sort key that orders slot writes so the profile never lacks a plain left click
/// between two writes: every write that makes a slot a left click (key 0) goes before
/// any write that gives one up (key 1). Use it with a stable sort. Once all the writes
/// with key 0 are done, a left click exists if the final state has one, and it stays
/// while the others are written.
pub fn left_click_order(new_bytes: [u8; 4]) -> u8 {
    u8::from(!is_left_click(new_bytes))
}

/// Check the ten button slots of a profile as it would be after a change.
///
/// * at least one button stays a plain left click;
/// * wheel functions only on the two wheel slots, and those slots hold only wheel
///   functions (or the firmware default);
/// * a macro button points at a macro 1..=12 that exists and has events.
///
/// `macro_state` is asked for the state of every macro a button points at. All
/// problems are reported at once.
pub fn check_rules(
    after: &[[u8; 4]; BUTTON_SLOTS],
    macro_state: &mut dyn FnMut(u8) -> Result<MacroState, Error>,
) -> Result<(), Error> {
    let problems = rule_problems(after, macro_state)?;
    if problems.is_empty() {
        Ok(())
    } else {
        let texts: Vec<String> = problems.iter().map(RuleProblem::message).collect();
        Err(invalid(texts.join("; ")))
    }
}

/// One broken rule of `check_rules`, with the slot it concerns.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RuleProblem {
    /// No button is a plain left click.
    NoLeftClick,
    /// A wheel function on a slot that is not a wheel slot.
    WheelFunctionOffWheel(usize),
    /// A wheel slot holds something other than a wheel function or the default.
    WheelSlotNotWheel(usize),
    /// A macro number above 12 (0-based index given).
    MacroNumberInvalid(usize, u8),
    /// The macro (0-based index) does not exist.
    MacroMissing(usize, u8),
    /// The macro (0-based index) has no events.
    MacroEmpty(usize, u8),
}

impl RuleProblem {
    /// The slot the problem is about, when it is about one.
    pub fn slot(&self) -> Option<usize> {
        match *self {
            RuleProblem::NoLeftClick => None,
            RuleProblem::WheelFunctionOffWheel(s)
            | RuleProblem::WheelSlotNotWheel(s)
            | RuleProblem::MacroNumberInvalid(s, _)
            | RuleProblem::MacroMissing(s, _)
            | RuleProblem::MacroEmpty(s, _) => Some(s),
        }
    }

    /// The text `check_rules` reports for it.
    pub fn message(&self) -> String {
        let label = |slot: usize| name_of_slot(slot).unwrap_or("?");
        match *self {
            RuleProblem::NoLeftClick => "at least one button must stay a plain left click".to_string(),
            RuleProblem::WheelFunctionOffWheel(slot) => format!(
                "button {}: wheel functions only fit the wheel buttons (wheel-up, wheel-down)",
                label(slot)
            ),
            RuleProblem::WheelSlotNotWheel(slot) => {
                format!("button {}: the wheel buttons only take wheel functions or default", label(slot))
            }
            RuleProblem::MacroNumberInvalid(slot, i) => {
                format!("button {}: macro number {} invalid, use 1 to 12", label(slot), u16::from(i) + 1)
            }
            RuleProblem::MacroMissing(slot, i) => {
                format!("button {}: macro {} does not exist", label(slot), u16::from(i) + 1)
            }
            RuleProblem::MacroEmpty(slot, i) => {
                format!("button {}: macro {} has no events", label(slot), u16::from(i) + 1)
            }
        }
    }
}

/// The rules of `check_rules`, as a list: every broken rule, in the order
/// `check_rules` reports them. An error only when asking for a macro's state failed.
pub fn rule_problems(
    after: &[[u8; 4]; BUTTON_SLOTS],
    macro_state: &mut dyn FnMut(u8) -> Result<MacroState, Error>,
) -> Result<Vec<RuleProblem>, Error> {
    let mut problems: Vec<RuleProblem> = Vec::new();

    if !has_left_click(after) {
        problems.push(RuleProblem::NoLeftClick);
    }

    for &slot in &WRITABLE_SLOTS {
        let bytes = after[slot];
        let action = Action::decode(bytes);
        let wheel_fn = action.is_wheel_function();
        if wheel_fn && !is_wheel_slot(slot) {
            problems.push(RuleProblem::WheelFunctionOffWheel(slot));
        }
        if is_wheel_slot(slot) && !wheel_fn && action != Action::Default {
            problems.push(RuleProblem::WheelSlotNotWheel(slot));
        }
        if let Action::Macro(i) = action {
            if i > 11 {
                problems.push(RuleProblem::MacroNumberInvalid(slot, i));
            } else {
                match macro_state(i)? {
                    MacroState::Ready => {}
                    MacroState::Missing => problems.push(RuleProblem::MacroMissing(slot, i)),
                    MacroState::Empty => problems.push(RuleProblem::MacroEmpty(slot, i)),
                }
            }
        }
    }
    Ok(problems)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn no_macros(_: u8) -> Result<MacroState, Error> {
        Err(Error::Invalid("no macros expected".into()))
    }

    fn factory() -> [[u8; 4]; BUTTON_SLOTS] {
        let mut s = [[0xFF; 4]; BUTTON_SLOTS];
        for &slot in &WRITABLE_SLOTS {
            s[slot] = default_bytes(slot).unwrap();
        }
        s[9] = [0xFF; 4];
        s[10] = [0xFF; 4];
        s
    }

    #[test]
    fn the_table_of_3_3_in_both_directions() {
        let cases: &[(Action, [u8; 4])] = &[
            (Action::Key(0x04), [0x00, 0x00, 0x04, 0x00]),
            (Action::Combo { mods: 0x01, k1: 0x06, k2: 0 }, [0x02, 0x06, 0x01, 0x00]), // Copy
            (Action::Combo { mods: 0x03, k1: 0x04, k2: 0x05 }, [0x02, 0x04, 0x03, 0x05]),
            (Action::Mouse(MOUSE_LEFT), [0x03, 0x00, 0x01, 0x00]),
            (Action::Mouse(MOUSE_RIGHT), [0x03, 0x00, 0x02, 0x00]),
            (Action::Mouse(MOUSE_MIDDLE), [0x03, 0x00, 0x04, 0x00]),
            (Action::Mouse(MOUSE_BACK), [0x03, 0x00, 0x08, 0x00]),
            (Action::Mouse(MOUSE_FORWARD), [0x03, 0x00, 0x10, 0x00]),
            (Action::Media(0x00E9), [0x04, 0x00, 0x00, 0xE9]), // volume up
            (Action::Media(0x0192), [0x04, 0x00, 0x01, 0x92]), // calculator
            (Action::Macro(0), [0x05, 0x00, 0x00, 0x00]),
            (Action::Macro(11), [0x05, 0x00, 0x0B, 0x00]),
            (Action::Disabled, [0x07, 0x00, 0x00, 0x00]),
            (Action::Dpi(3), [0x08, 0x00, 0x03, 0x00]),
            (Action::Dpi(4), [0x08, 0x00, 0x04, 0x00]),
            (Action::Dpi(5), [0x08, 0x00, 0x05, 0x00]),
            (Action::Dpi(6), [0x08, 0x00, 0x06, 0x00]),
            (Action::Special(1), [0x09, 0x00, 0x01, 0x00]),
            (Action::Special(2), [0x09, 0x00, 0x02, 0x00]),
            (Action::Device(0), [0x0A, 0x00, 0x00, 0x00]),
            (Action::Device(2), [0x0A, 0x00, 0x02, 0x00]),
            (Action::Device(3), [0x0A, 0x00, 0x03, 0x00]),
            (Action::Keys([0x04, 0x05, 0x06]), [0x0D, 0x04, 0x05, 0x06]),
            (Action::Keys([0x04, 0, 0]), [0x0D, 0x04, 0x00, 0x00]),
        ];
        for &(action, bytes) in cases {
            assert_eq!(action.encode(0).unwrap(), bytes, "{action:?}");
            assert_eq!(Action::decode(bytes), action, "{bytes:02X?}");
        }
        // wheel slots: the table of the vendor codec
        let wheel: &[(WheelDir, usize, [u8; 4])] = &[
            (WheelDir::Up, 9, [0x0B, 0xFF, 0x00, 0xFF]),
            (WheelDir::Up, 10, [0x0B, 0xFF, 0x01, 0xFF]),
            (WheelDir::Down, 9, [0x0B, 0xFF, 0x01, 0xFF]),
            (WheelDir::Down, 10, [0x0B, 0xFF, 0x00, 0xFF]),
            (WheelDir::Left, 9, [0x0C, 0xFF, 0x01, 0xFF]),
            (WheelDir::Left, 10, [0x0C, 0xFF, 0x00, 0xFF]),
            (WheelDir::Right, 9, [0x0C, 0xFF, 0x00, 0xFF]),
            (WheelDir::Right, 10, [0x0C, 0xFF, 0x01, 0xFF]),
        ];
        for &(dir, slot, bytes) in wheel {
            assert_eq!(Action::WheelDir(dir).encode(slot).unwrap(), bytes, "{dir:?} on {slot}");
            assert_eq!(Action::decode(bytes).wheel_dir(slot), Some(dir), "{bytes:02X?} on {slot}");
        }
        assert_eq!(Action::decode([0xFF; 4]), Action::Default);
    }

    #[test]
    fn shortcut_examples() {
        assert_eq!(parse_action("combo:ctrl+c").unwrap().encode(0).unwrap(), [0x02, 0x06, 0x01, 0x00]);
        assert_eq!(parse_action("media:volume-up").unwrap().encode(0).unwrap(), [0x04, 0x00, 0x00, 0xE9]);
        // the other shortcut chips of the vendor
        assert_eq!(parse_action("combo:ctrl+v").unwrap().encode(0).unwrap(), [0x02, 0x19, 0x01, 0x00]);
        assert_eq!(parse_action("combo:ctrl+x").unwrap().encode(0).unwrap(), [0x02, 0x1B, 0x01, 0x00]);
        assert_eq!(parse_action("combo:ctrl+a").unwrap().encode(0).unwrap(), [0x02, 0x04, 0x01, 0x00]);
        assert_eq!(parse_action("combo:alt+f4").unwrap().encode(0).unwrap(), [0x02, 0x3D, 0x04, 0x00]);
        assert_eq!(parse_action("combo:win+d").unwrap().encode(0).unwrap(), [0x02, 0x07, 0x08, 0x00]);
        assert_eq!(parse_action("combo:ctrl+shift+a").unwrap().encode(0).unwrap(), [0x02, 0x04, 0x03, 0x00]);
        assert_eq!(parse_action("combo:ctrl+a+b").unwrap().encode(0).unwrap(), [0x02, 0x04, 0x01, 0x05]);
    }

    #[test]
    fn explicit_defaults_per_slot() {
        let want: &[(usize, [u8; 4])] = &[
            (0, [3, 0, 1, 0]),
            (1, [3, 0, 4, 0]),
            (2, [3, 0, 2, 0]),
            (3, [8, 0, 5, 0]),
            (4, [8, 0, 6, 0]),
            (5, [3, 0, 0x10, 0]),
            (6, [3, 0, 8, 0]),
            (9, [0x0B, 0xFF, 0, 0xFF]),
            (10, [0x0B, 0xFF, 0, 0xFF]),
            (13, [0x0A, 0, 0, 0]),
        ];
        for &(slot, bytes) in want {
            assert_eq!(Action::Default.encode(slot).unwrap(), bytes, "slot {slot}");
        }
        for slot in [7, 8, 11, 12, 14, 15] {
            assert!(Action::Default.encode(slot).is_err(), "slot {slot} is never written");
            assert!(Action::Key(4).encode(slot).is_err());
        }
    }

    #[test]
    fn factory_values_have_readable_names() {
        assert!(describe(7, [0x07, 0x00, 0x08, 0x00]).starts_with("disabled"));
        assert!(describe(7, [0x07, 0x00, 0x08, 0x00]).contains("factory"));
        assert!(describe(14, [0x03, 0x00, 0x01, 0x01]).starts_with("left click"));
        assert!(describe(14, [0x03, 0x00, 0x01, 0x01]).contains("factory"));
        assert!(describe(12, [0xFF; 4]).starts_with("default"));
        assert_eq!(describe(0, [3, 0, 1, 0]), "left click");
        assert_eq!(describe(3, [8, 0, 5, 0]), "DPI stage up");
        assert_eq!(describe(13, [0x0A, 0, 0, 0]), "polling-rate switch");
        assert_eq!(describe(9, [0x0B, 0xFF, 0, 0xFF]), "scroll up");
        assert_eq!(describe(10, [0x0B, 0xFF, 0, 0xFF]), "scroll down");
        assert_eq!(describe(1, [0x05, 0, 2, 0]), "macro 3");
        assert_eq!(describe(1, [0x02, 6, 1, 0]), "key combination lctrl+c");
        assert_eq!(describe(1, [0x04, 0, 0, 0xE9]), "media key volume-up");
        assert!(describe(1, [0x01, 2, 3, 4]).contains("01 02 03 04"));
    }

    #[test]
    fn command_line_spellings_round_trip() {
        for text in [
            "left", "right", "middle", "back", "forward", "key:a", "key:f13", "key:enter", "combo:lctrl+c",
            "combo:lctrl+lshift+a+b", "keys:a", "keys:a+b+c", "media:play-pause", "media:browser-home",
            "dpi-up", "dpi-down", "dpi-cycle-up", "dpi-cycle-down", "sniper", "fire", "polling-switch",
            "profile-next", "receiver-next", "macro:1", "macro:12", "wheel-up", "wheel-down", "wheel-left",
            "wheel-right", "disabled", "default",
        ] {
            let a = parse_action(text).unwrap_or_else(|e| panic!("{text}: {e}"));
            assert_eq!(a.to_cli(Some(9)).as_deref(), Some(text), "{text}");
        }
    }

    #[test]
    fn bad_actions_are_refused() {
        for bad in [
            "", "leftt", "left:1", "key", "key:", "key:nosuchkey", "media:x", "macro:0", "macro:13", "macro:x",
            "macro", "combo:c", "combo:ctrl", "combo:ctrl+a+b+c", "keys:", "keys:a+b+c+d", "keys:ctrl+a",
            "wheel-up:1", "default:1", "macro:+3", "macro:-3", "macro:3x", "macro: ", "macro:0x3",
        ] {
            assert!(parse_action(bad).is_err(), "{bad:?} should be refused");
        }
        assert_eq!(parse_action("macro:1").unwrap(), Action::Macro(0));
        assert_eq!(parse_action("MACRO:12").unwrap(), Action::Macro(11));
        // spaces around the number are trimmed, like the key names are
        assert_eq!(parse_action("macro: 3").unwrap(), Action::Macro(2));
        assert_eq!(parse_action("macro:3 ").unwrap(), Action::Macro(2));
        assert_eq!(parse_action("macro:03").unwrap(), Action::Macro(2));
        assert_eq!(parse_action("combo: ctrl + c").unwrap(), parse_action("combo:ctrl+c").unwrap());
    }

    #[test]
    fn the_left_click_helpers() {
        assert!(is_left_click([0x03, 0x00, 0x01, 0x00]));
        assert!(!is_left_click([0x03, 0x00, 0x02, 0x00]));
        assert!(has_left_click(&factory()));
        let mut s = factory();
        s[0] = [0x03, 0x00, 0x02, 0x00];
        assert!(!has_left_click(&s));
        // slot 7 and 14 are not writable: a left click there does not count
        s[7] = [0x03, 0x00, 0x01, 0x00];
        assert!(!has_left_click(&s));
        assert_eq!(left_click_order([0x03, 0x00, 0x01, 0x00]), 0);
        assert_eq!(left_click_order([0x03, 0x00, 0x02, 0x00]), 1);
    }

    #[test]
    fn writable_slots_are_exactly_the_ten() {
        assert_eq!(WRITABLE_SLOTS, [0, 1, 2, 3, 4, 5, 6, 9, 10, 13]);
        for s in 0..BUTTON_SLOTS {
            assert_eq!(is_writable_slot(s), [0, 1, 2, 3, 4, 5, 6, 9, 10, 13].contains(&s));
        }
        for &(name, slot) in &BUTTON_NAMES {
            assert_eq!(slot_of_name(name), Some(slot));
            assert_eq!(name_of_slot(slot), Some(name));
        }
        assert_eq!(slot_of_name("bottom"), Some(13));
        assert_eq!(slot_of_name("ghost"), None);
    }

    // ---- rules ----

    #[test]
    fn rule_keeps_one_left_click() {
        let mut s = factory();
        assert!(check_rules(&s, &mut no_macros).is_ok());
        // left button gets another function while nothing else is a left click
        s[0] = Action::Key(4).encode(0).unwrap();
        let e = check_rules(&s, &mut no_macros).unwrap_err();
        assert!(e.to_string().contains("left click"), "{e}");
        // another button carries the left click: fine
        s[5] = Action::Mouse(MOUSE_LEFT).encode(5).unwrap();
        assert!(check_rules(&s, &mut no_macros).is_ok());
        // and now taking it away again is refused
        s[5] = Action::Mouse(MOUSE_FORWARD).encode(5).unwrap();
        assert!(check_rules(&s, &mut no_macros).is_err());
        // a combined mask is not a plain left click
        s[0] = [3, 0, 0x03, 0];
        assert!(check_rules(&s, &mut no_macros).is_err());
    }

    #[test]
    fn rule_wheel_functions_only_on_wheel_slots() {
        let mut s = factory();
        s[5] = [0x0B, 0xFF, 0x00, 0xFF];
        let e = check_rules(&s, &mut no_macros).unwrap_err();
        assert!(e.to_string().contains("button forward") && e.to_string().contains("wheel"), "{e}");
        assert!(Action::WheelDir(WheelDir::Up).encode(5).is_err());
        assert!(Action::WheelDir(WheelDir::Left).encode(0).is_err());
        let mut s = factory();
        s[13] = [0x0C, 0xFF, 0x00, 0xFF];
        assert!(check_rules(&s, &mut no_macros).is_err());
    }

    #[test]
    fn rule_wheel_slots_take_only_wheel_functions_or_default() {
        for bad in [
            Action::Key(4).encode(9).unwrap(),
            Action::Mouse(MOUSE_LEFT).encode(9).unwrap(),
            Action::Disabled.encode(9).unwrap(),
            Action::Macro(0).encode(9).unwrap(),
            Action::Combo { mods: 1, k1: 6, k2: 0 }.encode(9).unwrap(),
        ] {
            let mut s = factory();
            s[10] = bad;
            let e = check_rules(&s, &mut |_| Ok(MacroState::Ready)).unwrap_err();
            assert!(e.to_string().contains("wheel"), "{bad:02X?}: {e}");
        }
        let mut s = factory();
        s[9] = Action::WheelDir(WheelDir::Down).encode(9).unwrap();
        s[10] = Action::WheelDir(WheelDir::Left).encode(10).unwrap();
        assert!(check_rules(&s, &mut no_macros).is_ok());
        s[9] = Action::Default.encode(9).unwrap();
        s[10] = [0xFF; 4];
        assert!(check_rules(&s, &mut no_macros).is_ok());
    }

    #[test]
    fn rule_macro_must_exist_and_have_events() {
        let mut s = factory();
        s[5] = Action::Macro(2).encode(5).unwrap();
        let mut asked = Vec::new();
        let mut state = MacroState::Ready;
        assert!(check_rules(&s, &mut |i| {
            asked.push(i);
            Ok(state)
        })
        .is_ok());
        assert_eq!(asked, vec![2]);
        state = MacroState::Missing;
        let e = check_rules(&s, &mut |_| Ok(state)).unwrap_err();
        assert!(e.to_string().contains("macro 3 does not exist"), "{e}");
        state = MacroState::Empty;
        let e = check_rules(&s, &mut |_| Ok(state)).unwrap_err();
        assert!(e.to_string().contains("macro 3 has no events"), "{e}");
        // an index above 11 in the slot is refused without asking the mouse
        s[5] = [0x05, 0x00, 12, 0x00];
        let e = check_rules(&s, &mut no_macros).unwrap_err();
        assert!(e.to_string().contains("1 to 12"), "{e}");
        assert!(Action::Macro(12).encode(5).is_err());
        // a failing read of the macros is an error of its own, not a rule problem
        s[5] = Action::Macro(0).encode(5).unwrap();
        let e = check_rules(&s, &mut |_| Err(Error::NoReply("x".into()))).unwrap_err();
        assert!(matches!(e, Error::NoReply(_)));
    }

    #[test]
    fn all_problems_are_reported_together() {
        let mut s = factory();
        s[0] = Action::Key(4).encode(0).unwrap();
        s[5] = [0x0B, 0xFF, 0, 0xFF];
        let e = check_rules(&s, &mut no_macros).unwrap_err().to_string();
        assert!(e.contains("left click") && e.contains("button forward"), "{e}");
    }
}
