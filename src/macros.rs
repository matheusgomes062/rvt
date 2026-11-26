//! Macros, pure: the typed macro, its body bytes, and a plain text format.
//! See PROTOCOL.md section 6.
//!
//! Macro numbers are 1..=12 for people and 0..=11 in addresses and slot bytes.

use crate::buttons::WheelDir;
use crate::error::Error;
use crate::keys;
use crate::profile;

/// How many macros the mouse holds.
pub const COUNT: usize = 12;
/// Address of the body of macro 0, and the distance between bodies.
pub const BODY_BASE: u32 = 0x10000;
pub const BODY_STRIDE: u32 = 0x1000;
/// Room for one body in the mouse.
pub const BODY_SPACE: usize = 4096;
/// Largest body rvt writes, header included: 4096 rounded down to whole 24-byte chunks,
/// which is what the vendor's own interface allows.
pub const MAX_BODY: usize = 4080;
/// Address of the name of macro 0, and the name length.
pub const NAME_BASE: u32 = 0xFD00;
pub const NAME_LEN: usize = 16;
/// Largest write into a body.
pub const CHUNK: usize = 24;

pub const HEADER_LEN: usize = 4;
pub const LOOP_TOGGLE: u16 = 65534;
pub const LOOP_HELD: u16 = 65535;
pub const MAX_REPEAT: u16 = 65533;
pub const MAX_WAIT: u16 = 32767;
/// In toggle mode the vendor turns a wait of 0 into this.
pub const TOGGLE_MIN_WAIT: u16 = 20;
/// Wait used by the `tap` and `click` shortcuts when none is given.
pub const DEFAULT_HOLD: u16 = 20;

/// Address of the body of macro `n` (0..=11).
pub const fn body_addr(n: usize) -> u32 {
    BODY_BASE + BODY_STRIDE * n as u32
}

/// Address of the name of macro `n` (0..=11).
pub const fn name_addr(n: usize) -> u32 {
    NAME_BASE + (NAME_LEN * n) as u32
}

/// Whether a macro can be used by a button.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MacroState {
    /// No macro in this slot.
    Missing,
    /// A macro with no events.
    Empty,
    /// A macro with at least one event.
    Ready,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlayMode {
    /// Play this many times. 1..=65533 can be saved; 0 is only ever read.
    Repeat(u16),
    /// Each press of the button starts or stops the macro.
    Toggle,
    /// Plays while the button is held.
    WhileHeld,
}

impl PlayMode {
    pub fn from_loop(v: u16) -> PlayMode {
        match v {
            LOOP_TOGGLE => PlayMode::Toggle,
            LOOP_HELD => PlayMode::WhileHeld,
            n => PlayMode::Repeat(n),
        }
    }

    pub fn to_loop(self) -> u16 {
        match self {
            PlayMode::Repeat(n) => n,
            PlayMode::Toggle => LOOP_TOGGLE,
            PlayMode::WhileHeld => LOOP_HELD,
        }
    }

    /// The word of the text format and of `macro list`.
    pub fn text(self) -> String {
        match self {
            PlayMode::Repeat(n) => format!("repeat {n}"),
            PlayMode::Toggle => "toggle".to_string(),
            PlayMode::WhileHeld => "held".to_string(),
        }
    }
}

/// What an event does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum What {
    /// A keyboard usage (`code` below 0xF0, or 0xF5/0xF6/0xF9.. as `Unknown`).
    Key(u8),
    /// Mouse button 0 left, 1 right, 2 middle, 3 back, 4 forward (codes F0..F4).
    Button(u8),
    /// One wheel step, written as the 10-byte F8 event the vendor uses.
    Wheel(WheelDir),
    /// F7: a pointer movement, two signed 12-bit values.
    Move { x: i16, y: i16 },
    /// F8 in any form other than a plain wheel step.
    Pointer { buttons: u8, x: i16, y: i16, v: i8, h: i8 },
    /// A code the vendor neither writes nor reads (F5, F6, F9..FF), kept as read.
    Unknown(u8),
}

/// One event: what, whether it is a press (bit 0 of the header), and the wait after it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Event {
    pub what: What,
    /// For keys and buttons: pressed (true) or released. For the long events the bit
    /// is kept as read; the vendor writes 0.
    pub down: bool,
    /// Pause after the event, 0..=32767 ms.
    pub wait_ms: u16,
}

impl Event {
    pub fn key(code: u8, down: bool, wait_ms: u16) -> Event {
        Event { what: What::Key(code), down, wait_ms }
    }

    pub fn button(index: u8, down: bool, wait_ms: u16) -> Event {
        Event { what: What::Button(index), down, wait_ms }
    }

    pub fn wheel(dir: WheelDir, wait_ms: u16) -> Event {
        Event { what: What::Wheel(dir), down: false, wait_ms }
    }

    /// Bytes this event takes in the body.
    pub fn size(&self) -> usize {
        match self.what {
            What::Key(_) | What::Button(_) | What::Unknown(_) => 3,
            What::Move { .. } => 6,
            What::Wheel(_) | What::Pointer { .. } => 10,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Macro {
    pub name: String,
    pub mode: PlayMode,
    pub events: Vec<Event>,
}

fn invalid(msg: impl Into<String>) -> Error {
    Error::Invalid(msg.into())
}

pub const BUTTON_NAMES: [&str; 5] = ["left", "right", "middle", "back", "forward"];

impl Macro {
    pub fn empty(name: &str) -> Macro {
        Macro { name: name.to_string(), mode: PlayMode::Repeat(1), events: Vec::new() }
    }

    /// Size of the body in bytes, header included.
    pub fn body_len(&self) -> usize {
        HEADER_LEN + self.events.iter().map(Event::size).sum::<usize>()
    }

    /// Check everything the body encoding depends on (not the name).
    pub fn validate(&self) -> Result<(), Error> {
        if let PlayMode::Repeat(n) = self.mode {
            if !(1..=MAX_REPEAT).contains(&n) {
                return Err(invalid(format!("repeat {n} invalid: use 1 to {MAX_REPEAT}")));
            }
        }
        for (i, e) in self.events.iter().enumerate() {
            let at = format!("event {}", i + 1);
            if e.wait_ms > MAX_WAIT {
                return Err(invalid(format!("{at}: wait {} ms invalid: use 0 to {MAX_WAIT}", e.wait_ms)));
            }
            match e.what {
                What::Button(b) if b > 4 => return Err(invalid(format!("{at}: mouse button {b} invalid"))),
                What::Move { x, y } if !(-2048..=2047).contains(&x) || !(-2048..=2047).contains(&y) => {
                    return Err(invalid(format!("{at}: move {x} {y} invalid: use -2048 to 2047")));
                }
                What::Key(c) if (0xF0..=0xFF).contains(&c) => {
                    return Err(invalid(format!("{at}: key code {c:#04X} is not a keyboard usage")));
                }
                What::Unknown(c) if !matches!(c, 0xF5 | 0xF6 | 0xF9..=0xFF) => {
                    return Err(invalid(format!("{at}: code {c:#04X} is not an unknown code")));
                }
                _ => {}
            }
        }
        let len = self.body_len();
        if len > MAX_BODY {
            return Err(invalid(format!(
                "the macro is {len} bytes, the limit is {MAX_BODY} (header included; about {} key events)",
                (MAX_BODY - HEADER_LEN) / 3
            )));
        }
        Ok(())
    }

    /// The bytes of the body, header included. In toggle mode a wait of 0 becomes 20 ms.
    pub fn encode(&self) -> Result<Vec<u8>, Error> {
        self.validate()?;
        let len = self.body_len();
        let mut out = Vec::with_capacity(len);
        out.extend_from_slice(&(len as u16).to_le_bytes());
        out.extend_from_slice(&self.mode.to_loop().to_le_bytes());
        for e in &self.events {
            let wait = if self.mode == PlayMode::Toggle && e.wait_ms == 0 { TOGGLE_MIN_WAIT } else { e.wait_ms };
            let header = (wait << 1) | u16::from(e.down);
            out.extend_from_slice(&header.to_le_bytes());
            match e.what {
                What::Key(c) | What::Unknown(c) => out.push(c),
                What::Button(b) => out.push(0xF0 + b),
                What::Move { x, y } => {
                    out.push(0xF7);
                    out.push((((x >> 8) & 0x0F) as u8) << 4 | (((y >> 8) & 0x0F) as u8));
                    out.push(x as u8);
                    out.push(y as u8);
                }
                What::Wheel(dir) => {
                    let (v, h): (i8, i8) = match dir {
                        WheelDir::Up => (1, 0),
                        WheelDir::Down => (-1, 0),
                        WheelDir::Left => (0, 1),
                        WheelDir::Right => (0, -1),
                    };
                    push_pointer(&mut out, 0, 0, 0, v, h);
                }
                What::Pointer { buttons, x, y, v, h } => push_pointer(&mut out, buttons, x, y, v, h),
            }
        }
        debug_assert_eq!(out.len(), len);
        Ok(out)
    }

    /// Read a body as stored. `name` is kept as given. A body whose length field is
    /// 0 or above 4096 is "no macro" and is the caller's business, not decoded here.
    pub fn decode(name: &str, body: &[u8]) -> Result<Macro, Error> {
        if body.len() < HEADER_LEN {
            return Err(invalid("macro body shorter than its header"));
        }
        let len = usize::from(u16::from_le_bytes([body[0], body[1]]));
        if !(HEADER_LEN..=BODY_SPACE).contains(&len) {
            return Err(invalid(format!("macro body length {len} is outside 4..=4096")));
        }
        if body.len() < len {
            return Err(invalid(format!("macro body is {} bytes but its header says {len}", body.len())));
        }
        let mode = PlayMode::from_loop(u16::from_le_bytes([body[2], body[3]]));
        let mut events = Vec::new();
        let mut i = HEADER_LEN;
        while i < len {
            let left = len - i;
            if left < 3 {
                return Err(invalid(format!("macro body ends in the middle of an event at byte {i}")));
            }
            let h = u16::from_le_bytes([body[i], body[i + 1]]);
            let (wait_ms, down, code) = (h >> 1, h & 1 == 1, body[i + 2]);
            let need = match code {
                0xF7 => 6,
                0xF8 => 10,
                _ => 3,
            };
            if left < need {
                return Err(invalid(format!(
                    "macro body ends in the middle of a {need}-byte event at byte {i}"
                )));
            }
            let what = match code {
                0xF0..=0xF4 => What::Button(code - 0xF0),
                0xF7 => {
                    let hi = body[i + 3];
                    let x = sign12((u16::from(hi >> 4) << 8) | u16::from(body[i + 4]));
                    let y = sign12((u16::from(hi & 0x0F) << 8) | u16::from(body[i + 5]));
                    What::Move { x, y }
                }
                0xF8 => {
                    let buttons = body[i + 3];
                    let x = i16::from_le_bytes([body[i + 4], body[i + 5]]);
                    let y = i16::from_le_bytes([body[i + 6], body[i + 7]]);
                    let (v, hz) = (body[i + 8] as i8, body[i + 9] as i8);
                    match (buttons, x, y, v, hz) {
                        (0, 0, 0, 1, 0) => What::Wheel(WheelDir::Up),
                        (0, 0, 0, -1, 0) => What::Wheel(WheelDir::Down),
                        (0, 0, 0, 0, 1) => What::Wheel(WheelDir::Left),
                        (0, 0, 0, 0, -1) => What::Wheel(WheelDir::Right),
                        _ => What::Pointer { buttons, x, y, v, h: hz },
                    }
                }
                0xF5 | 0xF6 | 0xF9..=0xFF => What::Unknown(code),
                _ => What::Key(code),
            };
            events.push(Event { what, down, wait_ms });
            i += need;
        }
        Ok(Macro { name: name.to_string(), mode, events })
    }
}

fn push_pointer(out: &mut Vec<u8>, buttons: u8, x: i16, y: i16, v: i8, h: i8) {
    out.push(0xF8);
    out.push(buttons);
    out.extend_from_slice(&x.to_le_bytes());
    out.extend_from_slice(&y.to_le_bytes());
    out.push(v as u8);
    out.push(h as u8);
}

fn sign12(v: u16) -> i16 {
    if v & 0x800 != 0 {
        (v | 0xF000) as i16
    } else {
        v as i16
    }
}

/// Split a body into the writes of the save sequence: at most 24 bytes each, with
/// their addresses, in ascending order.
pub fn chunks(base: u32, body: &[u8]) -> Vec<(u32, &[u8])> {
    body.chunks(CHUNK)
        .enumerate()
        .map(|(i, c)| (base + (i * CHUNK) as u32, c))
        .collect()
}

// ---------------------------------------------------------------------------
// Names in the mouse

/// True when the 16 name bytes of a macro mean "there is a macro here".
pub fn name_exists(name: &[u8]) -> bool {
    !matches!(name.first(), None | Some(0x00) | Some(0x0A) | Some(0xFF))
}

/// The text of the name bytes: up to the first zero, UTF-8 (damaged bytes shown as
/// the replacement character).
pub fn decode_name(name: &[u8]) -> String {
    profile::decode_name(name)
}

// ---------------------------------------------------------------------------
// Text format

fn escape_name(s: &str) -> String {
    let mut o = String::new();
    for c in s.chars() {
        match c {
            '\\' => o.push_str("\\\\"),
            '\n' => o.push_str("\\n"),
            '\r' => o.push_str("\\r"),
            '\t' => o.push_str("\\t"),
            c => o.push(c),
        }
    }
    o
}

fn unescape_name(s: &str, line: usize) -> Result<String, Error> {
    let mut o = String::new();
    let mut it = s.chars();
    while let Some(c) = it.next() {
        if c != '\\' {
            o.push(c);
            continue;
        }
        match it.next() {
            Some('\\') => o.push('\\'),
            Some('n') => o.push('\n'),
            Some('r') => o.push('\r'),
            Some('t') => o.push('\t'),
            other => {
                return Err(invalid(format!("line {line}: bad escape \\{} in the name", other.unwrap_or(' '))));
            }
        }
    }
    Ok(o)
}

fn key_text(code: u8) -> String {
    keys::key_name(code).unwrap_or_else(|| format!("{code:#04x}"))
}

fn event_line(e: &Event) -> String {
    let wait = e.wait_ms;
    let flag = if e.down { " flag" } else { "" };
    match e.what {
        What::Key(c) => format!("{} {} {wait}", if e.down { "down" } else { "up" }, key_text(c)),
        What::Button(b) => format!(
            "{} {} {wait}",
            if e.down { "mousedown" } else { "mouseup" },
            BUTTON_NAMES[usize::from(b.min(4))]
        ),
        What::Unknown(c) => format!("{} {c:#04x} {wait}", if e.down { "rawdown" } else { "rawup" }),
        What::Wheel(d) => {
            let w = match d {
                WheelDir::Up => "up",
                WheelDir::Down => "down",
                WheelDir::Left => "left",
                WheelDir::Right => "right",
            };
            format!("wheel {w} {wait}{flag}")
        }
        What::Move { x, y } => format!("move {x} {y} {wait}{flag}"),
        What::Pointer { buttons, x, y, v, h } => format!("pointer {buttons:#04x} {x} {y} {v} {h} {wait}{flag}"),
    }
}

impl Macro {
    /// The text format. `Macro::from_text(&m.to_text())` gives back `m`.
    pub fn to_text(&self) -> String {
        let mut s = String::new();
        s.push_str("# rvt macro\n");
        s.push_str(&format!("name {}\n", escape_name(&self.name)));
        s.push_str(&format!("play {}\n", self.mode.text()));
        for e in &self.events {
            s.push_str(&event_line(e));
            s.push('\n');
        }
        s
    }

    /// Parse the text format. Only the syntax is checked here; `validate` and the
    /// name rules apply when the macro is saved.
    pub fn from_text(text: &str) -> Result<Macro, Error> {
        // Notepad and Windows PowerShell 5 write a byte order mark in front of UTF-8.
        let text = text.strip_prefix('\u{feff}').unwrap_or(text);
        let mut name: Option<String> = None;
        let mut mode: Option<PlayMode> = None;
        let mut events: Vec<Event> = Vec::new();
        for (idx, raw) in text.lines().enumerate() {
            let line_no = idx + 1;
            let raw = raw.trim_end_matches('\r');
            let trimmed = raw.trim_start();
            if trimmed.is_empty() || trimmed.starts_with('#') {
                continue;
            }
            let first_end = trimmed.find(char::is_whitespace).unwrap_or(trimmed.len());
            let keyword = trimmed[..first_end].to_ascii_lowercase();
            if keyword == "name" {
                if name.is_some() {
                    return Err(invalid(format!("line {line_no}: the name is given twice")));
                }
                let rest = trimmed[first_end..].strip_prefix(' ').unwrap_or(&trimmed[first_end..]);
                name = Some(unescape_name(rest, line_no)?);
                continue;
            }
            let code = match trimmed.find('#') {
                Some(p) => &trimmed[..p],
                None => trimmed,
            };
            let words: Vec<&str> = code.split_whitespace().collect();
            let args = &words[1..];
            let err = |msg: String| invalid(format!("line {line_no}: {msg}"));
            match keyword.as_str() {
                "play" => {
                    if mode.is_some() {
                        return Err(err("the play mode is given twice".into()));
                    }
                    mode = Some(match args {
                        ["toggle"] => PlayMode::Toggle,
                        ["held"] | ["hold"] => PlayMode::WhileHeld,
                        ["once"] => PlayMode::Repeat(1),
                        ["repeat", n] => {
                            let v: i64 = n.parse().map_err(|_| err(format!("repeat count '{n}' is not a number")))?;
                            PlayMode::Repeat(
                                u16::try_from(v)
                                    .map_err(|_| err(format!("repeat count {v} invalid: use 1 to {MAX_REPEAT}")))?,
                            )
                        }
                        _ => return Err(err("play needs: repeat N, once, toggle or held".into())),
                    });
                }
                "down" | "up" => {
                    let down = keyword == "down";
                    let (key, wait) = split_wait(args, 1, &err)?;
                    events.push(Event::key(parse_key(key[0], &err)?, down, wait));
                }
                "mousedown" | "mouseup" => {
                    let down = keyword == "mousedown";
                    let (b, wait) = split_wait(args, 1, &err)?;
                    events.push(Event::button(parse_button(b[0], &err)?, down, wait));
                }
                "rawdown" | "rawup" => {
                    let down = keyword == "rawdown";
                    let (b, wait) = split_wait(args, 1, &err)?;
                    let c = parse_num_u8(b[0], &err)?;
                    events.push(Event { what: What::Unknown(c), down, wait_ms: wait });
                }
                "tap" => {
                    let (key, hold, wait) = split_two_waits(args, &err)?;
                    let k = parse_key(key, &err)?;
                    events.push(Event::key(k, true, hold));
                    events.push(Event::key(k, false, wait));
                }
                "click" => {
                    let (b, hold, wait) = split_two_waits(args, &err)?;
                    let b = parse_button(b, &err)?;
                    events.push(Event::button(b, true, hold));
                    events.push(Event::button(b, false, wait));
                }
                "wheel" => {
                    let (rest, flag) = take_flag(args);
                    let (d, wait) = split_wait(rest, 1, &err)?;
                    let dir = match d[0].to_ascii_lowercase().as_str() {
                        "up" => WheelDir::Up,
                        "down" => WheelDir::Down,
                        "left" => WheelDir::Left,
                        "right" => WheelDir::Right,
                        other => return Err(err(format!("wheel needs up, down, left or right, not '{other}'"))),
                    };
                    events.push(Event { what: What::Wheel(dir), down: flag, wait_ms: wait });
                }
                "move" => {
                    let (rest, flag) = take_flag(args);
                    let (xy, wait) = split_wait(rest, 2, &err)?;
                    let x = parse_i16(xy[0], &err)?;
                    let y = parse_i16(xy[1], &err)?;
                    events.push(Event { what: What::Move { x, y }, down: flag, wait_ms: wait });
                }
                "pointer" => {
                    let (rest, flag) = take_flag(args);
                    let (a, wait) = split_wait(rest, 5, &err)?;
                    let buttons = parse_num_u8(a[0], &err)?;
                    let x = parse_i16(a[1], &err)?;
                    let y = parse_i16(a[2], &err)?;
                    let v = parse_i16(a[3], &err)?;
                    let h = parse_i16(a[4], &err)?;
                    let (v, h) = (
                        i8::try_from(v).map_err(|_| err(format!("wheel value {v} does not fit -128..127")))?,
                        i8::try_from(h).map_err(|_| err(format!("wheel value {h} does not fit -128..127")))?,
                    );
                    events.push(Event { what: What::Pointer { buttons, x, y, v, h }, down: flag, wait_ms: wait });
                }
                "wait" => {
                    let [n] = args else {
                        return Err(err("wait needs one number of milliseconds".into()));
                    };
                    let n = parse_wait(n, &err)?;
                    let Some(last) = events.last_mut() else {
                        return Err(err("wait comes after an event, there is none yet".into()));
                    };
                    let total = u32::from(last.wait_ms) + u32::from(n);
                    last.wait_ms = u16::try_from(total)
                        .ok()
                        .filter(|&t| t <= MAX_WAIT)
                        .ok_or_else(|| err(format!("the wait adds up to {total} ms, the limit is {MAX_WAIT}")))?;
                }
                other => return Err(err(format!("unknown line '{other}'"))),
            }
        }
        Ok(Macro {
            name: name.unwrap_or_default(),
            mode: mode.unwrap_or(PlayMode::Repeat(1)),
            events,
        })
    }
}

fn take_flag<'a>(args: &'a [&'a str]) -> (&'a [&'a str], bool) {
    match args.split_last() {
        Some((&"flag", rest)) => (rest, true),
        _ => (args, false),
    }
}

/// `n` required words and an optional wait.
fn split_wait<'a>(
    args: &'a [&'a str],
    n: usize,
    err: &dyn Fn(String) -> Error,
) -> Result<(&'a [&'a str], u16), Error> {
    if args.len() < n || args.len() > n + 1 {
        return Err(err(format!("expected {n} value(s) and an optional wait, got {}", args.len())));
    }
    let wait = match args.get(n) {
        Some(w) => parse_wait(w, err)?,
        None => 0,
    };
    Ok((&args[..n], wait))
}

/// `tap KEY [HOLD [WAIT]]`.
fn split_two_waits<'a>(args: &'a [&'a str], err: &dyn Fn(String) -> Error) -> Result<(&'a str, u16, u16), Error> {
    if args.is_empty() || args.len() > 3 {
        return Err(err("expected a key or button, then an optional hold and an optional wait".into()));
    }
    let hold = match args.get(1) {
        Some(w) => parse_wait(w, err)?,
        None => DEFAULT_HOLD,
    };
    let wait = match args.get(2) {
        Some(w) => parse_wait(w, err)?,
        None => 0,
    };
    Ok((args[0], hold, wait))
}

fn parse_wait(w: &str, err: &dyn Fn(String) -> Error) -> Result<u16, Error> {
    let n: u32 = w.parse().map_err(|_| err(format!("wait '{w}' is not a number of milliseconds")))?;
    u16::try_from(n)
        .ok()
        .filter(|&n| n <= MAX_WAIT)
        .ok_or_else(|| err(format!("wait {n} ms invalid: use 0 to {MAX_WAIT}")))
}

fn parse_num_u8(w: &str, err: &dyn Fn(String) -> Error) -> Result<u8, Error> {
    let parsed = match w.strip_prefix("0x").or_else(|| w.strip_prefix("0X")) {
        Some(h) => u8::from_str_radix(h, 16),
        None => w.parse::<u8>(),
    };
    parsed.map_err(|_| err(format!("'{w}' is not a number 0..255 (decimal or 0x..)")))
}

fn parse_i16(w: &str, err: &dyn Fn(String) -> Error) -> Result<i16, Error> {
    w.parse::<i16>().map_err(|_| err(format!("'{w}' is not a whole number")))
}

fn parse_key(w: &str, err: &dyn Fn(String) -> Error) -> Result<u8, Error> {
    if let Some(u) = keys::key_usage(w) {
        return Ok(u);
    }
    if w.starts_with("0x") || w.starts_with("0X") {
        return parse_num_u8(w, err);
    }
    Err(err(format!("unknown key '{w}' (see 'rvt keys')")))
}

fn parse_button(w: &str, err: &dyn Fn(String) -> Error) -> Result<u8, Error> {
    let lower = w.to_ascii_lowercase();
    BUTTON_NAMES
        .iter()
        .position(|&b| b == lower)
        .map(|p| p as u8)
        .ok_or_else(|| err(format!("unknown mouse button '{w}': use left, right, middle, back or forward")))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn press_a() -> Macro {
        Macro {
            name: "A".into(),
            mode: PlayMode::Repeat(1),
            events: vec![Event::key(0x04, true, 50), Event::key(0x04, false, 0)],
        }
    }

    #[test]
    fn the_example_of_6_1_in_both_directions() {
        let bytes = [0x0A, 0x00, 0x01, 0x00, 0x65, 0x00, 0x04, 0x00, 0x00, 0x04];
        assert_eq!(press_a().encode().unwrap(), bytes);
        assert_eq!(Macro::decode("A", &bytes).unwrap(), press_a());
    }

    #[test]
    fn empty_macro_body() {
        assert_eq!(Macro::empty("x").encode().unwrap(), [0x04, 0x00, 0x01, 0x00]);
        let m = Macro::decode("x", &[0x04, 0x00, 0x01, 0x00]).unwrap();
        assert!(m.events.is_empty());
        assert_eq!(m.mode, PlayMode::Repeat(1));
    }

    #[test]
    fn play_modes() {
        for (mode, l) in [
            (PlayMode::Repeat(1), 1u16),
            (PlayMode::Repeat(65533), 65533),
            (PlayMode::Toggle, 65534),
            (PlayMode::WhileHeld, 65535),
        ] {
            let m = Macro { name: "m".into(), mode, events: vec![Event::key(4, true, 5)] };
            let b = m.encode().unwrap();
            assert_eq!(u16::from_le_bytes([b[2], b[3]]), l);
            assert_eq!(Macro::decode("m", &b).unwrap().mode, mode);
        }
        // a loop of 0 can be read, and printed, but not saved
        let read = Macro::decode("m", &[4, 0, 0, 0]).unwrap();
        assert_eq!(read.mode, PlayMode::Repeat(0));
        assert!(read.encode().is_err());
    }

    #[test]
    fn mouse_button_and_wheel_events() {
        let m = Macro {
            name: "m".into(),
            mode: PlayMode::Repeat(2),
            events: vec![
                Event::button(0, true, 20),
                Event::button(0, false, 0),
                Event::button(4, true, 1),
                Event::wheel(WheelDir::Up, 5),
                Event::wheel(WheelDir::Down, 6),
                Event::wheel(WheelDir::Left, 7),
                Event::wheel(WheelDir::Right, 8),
            ],
        };
        let b = m.encode().unwrap();
        assert_eq!(&b[4..7], &[0x29, 0x00, 0xF0]); // left click down, 20 ms
        assert_eq!(&b[7..10], &[0x00, 0x00, 0xF0]);
        assert_eq!(&b[10..13], &[0x03, 0x00, 0xF4]); // forward down, 1 ms
        // vertical forward: ... F8 00 00 00 00 00 01 00
        assert_eq!(&b[13..23], &[0x0A, 0x00, 0xF8, 0, 0, 0, 0, 0, 0x01, 0x00]);
        // wheel down
        assert_eq!(&b[23..33], &[0x0C, 0x00, 0xF8, 0, 0, 0, 0, 0, 0xFF, 0x00]);
        // wheel left
        assert_eq!(&b[33..43], &[0x0E, 0x00, 0xF8, 0, 0, 0, 0, 0, 0x00, 0x01]);
        // horizontal right: ... F8 00 00 00 00 00 00 FF
        assert_eq!(&b[43..53], &[0x10, 0x00, 0xF8, 0, 0, 0, 0, 0, 0x00, 0xFF]);
        assert_eq!(b.len(), 53);
        assert_eq!(u16::from_le_bytes([b[0], b[1]]), 53);
        assert_eq!(Macro::decode("m", &b).unwrap(), m);
    }

    #[test]
    fn pointer_move_f7() {
        let at = |x, y| {
            let m = Macro {
                name: "m".into(),
                mode: PlayMode::Repeat(1),
                events: vec![Event { what: What::Move { x, y }, down: false, wait_ms: 0 }],
            };
            m.encode().unwrap()
        };
        assert_eq!(&at(100, -5)[4..], &[0x00, 0x00, 0xF7, 0x0F, 0x64, 0xFB]);
        assert_eq!(&at(-2048, 2047)[4..], &[0x00, 0x00, 0xF7, 0x87, 0x00, 0xFF]);
        for (x, y) in [(0, 0), (100, -5), (-2048, 2047), (2047, -2048), (-1, 1)] {
            let b = at(x, y);
            let m = Macro::decode("m", &b).unwrap();
            assert_eq!(m.events[0].what, What::Move { x, y });
        }
        let bad = Macro {
            name: "m".into(),
            mode: PlayMode::Repeat(1),
            events: vec![Event { what: What::Move { x: 2048, y: 0 }, down: false, wait_ms: 0 }],
        };
        assert!(bad.encode().is_err());
    }

    #[test]
    fn f8_is_decoded_fully() {
        // buttons, x, y and both wheels set: nothing may be lost
        let body = [
            14, 0, 1, 0, // length 14, once
            0x03, 0x00, 0xF8, 0x05, 0x34, 0x12, 0xCE, 0xFF, 0x02, 0xFE,
        ];
        let m = Macro::decode("m", &body).unwrap();
        assert_eq!(
            m.events[0],
            Event { what: What::Pointer { buttons: 5, x: 0x1234, y: -50, v: 2, h: -2 }, down: true, wait_ms: 1 }
        );
        assert_eq!(m.encode().unwrap(), body);
        // text round trip of it too
        assert_eq!(Macro::from_text(&m.to_text()).unwrap(), m);
    }

    #[test]
    fn unknown_codes_survive() {
        let body = [10, 0, 1, 0, 0x05, 0x00, 0xF5, 0x00, 0x00, 0xFF];
        let m = Macro::decode("m", &body).unwrap();
        assert_eq!(m.events[0].what, What::Unknown(0xF5));
        assert!(m.events[0].down);
        assert_eq!(m.events[1].what, What::Unknown(0xFF));
        assert_eq!(m.encode().unwrap(), body);
        assert_eq!(Macro::from_text(&m.to_text()).unwrap(), m);
    }

    #[test]
    fn toggle_turns_a_zero_wait_into_20_ms() {
        let mut m = press_a();
        m.mode = PlayMode::Toggle;
        let b = m.encode().unwrap();
        // first event: 50 ms stays, second: 0 becomes 20 -> (20 << 1) | 0 = 0x28
        assert_eq!(&b[4..10], &[0x65, 0x00, 0x04, 0x28, 0x00, 0x04]);
        // other modes keep 0
        m.mode = PlayMode::WhileHeld;
        assert_eq!(&m.encode().unwrap()[4..10], &[0x65, 0x00, 0x04, 0x00, 0x00, 0x04]);
    }

    #[test]
    fn limits() {
        let key = |w| Event::key(4, true, w);
        // wait 0..32767
        let mut m = Macro { name: "m".into(), mode: PlayMode::Repeat(1), events: vec![key(32767)] };
        assert!(m.encode().is_ok());
        m.events[0].wait_ms = 32768;
        assert!(m.encode().is_err());
        // body at most 4080 bytes, header included: 1358 key events
        let max_events = (MAX_BODY - HEADER_LEN) / 3;
        assert_eq!(max_events, 1358);
        let ok = Macro { name: "m".into(), mode: PlayMode::Repeat(1), events: vec![key(1); max_events] };
        let b = ok.encode().unwrap();
        assert_eq!(b.len(), 4 + 3 * 1358);
        assert!(b.len() <= MAX_BODY);
        let too_big = Macro { name: "m".into(), mode: PlayMode::Repeat(1), events: vec![key(1); max_events + 1] };
        assert!(too_big.encode().is_err());
        // exactly 4080 with a wheel event mixed in: 4 + 10 + 3 * 1355 = 4079
        let mut e = vec![key(1); 1355];
        e.push(Event::wheel(WheelDir::Up, 0));
        let m = Macro { name: "m".into(), mode: PlayMode::Repeat(1), events: e };
        assert_eq!(m.body_len(), 4079);
        assert!(m.encode().is_ok());
        // repeat 1..65533
        for (n, good) in [(0u16, false), (1, true), (65533, true)] {
            let m = Macro { name: "m".into(), mode: PlayMode::Repeat(n), events: vec![] };
            assert_eq!(m.encode().is_ok(), good, "repeat {n}");
        }
        // keys in the mouse-button range are not keys
        let m = Macro { name: "m".into(), mode: PlayMode::Repeat(1), events: vec![Event::key(0xF0, true, 0)] };
        assert!(m.encode().is_err());
    }

    #[test]
    fn damaged_bodies_are_errors() {
        assert!(Macro::decode("m", &[1, 0]).is_err());
        assert!(Macro::decode("m", &[0xFF, 0xFF, 0xFF, 0xFF]).is_err()); // factory: "no macro"
        assert!(Macro::decode("m", &[0, 0, 1, 0]).is_err());
        assert!(Macro::decode("m", &[0x01, 0x20, 1, 0]).is_err()); // 8193 > 4096
        assert!(Macro::decode("m", &[10, 0, 1, 0, 0x65, 0, 4]).is_err()); // shorter than its header says
        assert!(Macro::decode("m", &[6, 0, 1, 0, 0x65, 0]).is_err()); // half an event
        assert!(Macro::decode("m", &[8, 0, 1, 0, 0, 0, 0xF7, 0]).is_err()); // half an F7
    }

    #[test]
    fn chunking_a_100_byte_body() {
        let body: Vec<u8> = (0..100u8).collect();
        let c = chunks(body_addr(2), &body);
        let lens: Vec<usize> = c.iter().map(|(_, d)| d.len()).collect();
        assert_eq!(lens, vec![24, 24, 24, 24, 4]);
        let addrs: Vec<u32> = c.iter().map(|&(a, _)| a).collect();
        assert_eq!(addrs, vec![0x12000, 0x12018, 0x12030, 0x12048, 0x12060]);
        let joined: Vec<u8> = c.iter().flat_map(|(_, d)| d.iter().copied()).collect();
        assert_eq!(joined, body);
        assert_eq!(chunks(0x10000, &[0; 24]).len(), 1);
        assert_eq!(chunks(0x10000, &[0; 25]).len(), 2);
        assert_eq!(chunks(0x10000, &[0; 4080]).len(), 170);
    }

    #[test]
    fn addresses() {
        assert_eq!(body_addr(0), 0x10000);
        assert_eq!(body_addr(11), 0x1B000);
        assert_eq!(name_addr(0), 0xFD00);
        assert_eq!(name_addr(11), 0xFDB0);
    }

    #[test]
    fn name_existence() {
        let mut n = [0x20u8; 16];
        n[0] = 0x0A;
        assert!(!name_exists(&n), "factory");
        assert!(!name_exists(&[0u8; 16]), "deleted");
        assert!(!name_exists(&[0xFF; 16]));
        let mut ok = [0u8; 16];
        ok[..3].copy_from_slice(b"abc");
        assert!(name_exists(&ok));
        assert_eq!(decode_name(&ok), "abc");
    }

    // ---- text format ----

    #[test]
    fn text_round_trip_of_everything() {
        let m = Macro {
            name: "Café \\ tab\t line\nend".into(),
            mode: PlayMode::Repeat(7),
            events: vec![
                Event::key(0x04, true, 50),
                Event::key(0x04, false, 0),
                Event::key(0xE0, true, 3),
                Event::key(0x68, false, 32767),
                Event::key(0x00, true, 1),
                Event::button(2, true, 4),
                Event::button(2, false, 0),
                Event::wheel(WheelDir::Left, 9),
                Event { what: What::Wheel(WheelDir::Up), down: true, wait_ms: 1 },
                Event { what: What::Move { x: -7, y: 8 }, down: false, wait_ms: 2 },
                Event { what: What::Pointer { buttons: 3, x: 1, y: -1, v: 0, h: 0 }, down: false, wait_ms: 0 },
                Event { what: What::Unknown(0xF6), down: false, wait_ms: 0 },
            ],
        };
        let text = m.to_text();
        assert_eq!(Macro::from_text(&text).unwrap(), m, "{text}");
        for mode in [PlayMode::Toggle, PlayMode::WhileHeld, PlayMode::Repeat(0), PlayMode::Repeat(65533)] {
            let m2 = Macro { mode, ..m.clone() };
            assert_eq!(Macro::from_text(&m2.to_text()).unwrap(), m2);
        }
        // and a macro as read from a body prints and parses to the same macro
        let body = [0x0A, 0x00, 0x01, 0x00, 0x65, 0x00, 0x04, 0x00, 0x00, 0x04];
        let read = Macro::decode("Fast", &body).unwrap();
        assert_eq!(Macro::from_text(&read.to_text()).unwrap(), read);
        assert_eq!(Macro::from_text(&read.to_text()).unwrap().encode().unwrap(), body);
    }

    #[test]
    fn text_format_is_written_for_people() {
        let text = "\
# my first macro
name Hello
play repeat 3

down ctrl 0      # hold ctrl
tap c 30 10
up lctrl
click left
click right 5 100
wheel down 20
wait 5
";
        let m = Macro::from_text(text).unwrap();
        assert_eq!(m.name, "Hello");
        assert_eq!(m.mode, PlayMode::Repeat(3));
        assert_eq!(
            m.events,
            vec![
                Event::key(0xE0, true, 0),
                Event::key(0x06, true, 30),
                Event::key(0x06, false, 10),
                Event::key(0xE0, false, 0),
                Event::button(0, true, 20),
                Event::button(0, false, 0),
                Event::button(1, true, 5),
                Event::button(1, false, 100),
                Event::wheel(WheelDir::Down, 25),
            ]
        );
        assert!(m.validate().is_ok());
    }

    #[test]
    fn tap_and_click_expand_to_down_wait_up() {
        let m = Macro::from_text("tap a 50 7\nclick middle\n").unwrap();
        assert_eq!(
            m.events,
            vec![
                Event::key(0x04, true, 50),
                Event::key(0x04, false, 7),
                Event::button(2, true, DEFAULT_HOLD),
                Event::button(2, false, 0),
            ]
        );
        assert_eq!(m.mode, PlayMode::Repeat(1), "no play line means once");
        assert_eq!(m.name, "");
    }

    #[test]
    fn text_errors_name_the_line() {
        for (text, line) in [
            ("play\n", 1),
            ("name a\nname b\n", 2),
            ("play toggle\nplay held\n", 2),
            ("down\n", 1),
            ("down nosuchkey\n", 1),
            ("down a 1 2\n", 1),
            ("down a -1\n", 1),
            ("down a 32768\n", 1),
            ("\n\nmousedown thumb\n", 3),
            ("wheel sideways\n", 1),
            ("move 1\n", 1),
            ("move 99999 0\n", 1),
            ("pointer 1 2 3\n", 1),
            ("wait 5\n", 1),
            ("bogus a\n", 1),
            ("name a\\qb\n", 1),
            ("tap\n", 1),
            ("tap a 1 2 3\n", 1),
            ("play repeat x\n", 1),
            ("play repeat 70000\n", 1),
            ("play repeat -1\n", 1),
            ("down a 32767\nwait 1\n", 2),
        ] {
            let e = Macro::from_text(text).unwrap_err().to_string();
            assert!(e.starts_with(&format!("line {line}:")), "{text:?}: {e}");
        }
    }

    #[test]
    fn repeat_errors_tell_a_range_from_not_a_number() {
        let e = Macro::from_text("play repeat 70000\n").unwrap_err().to_string();
        assert!(e.contains("70000") && e.contains("1 to 65533") && !e.contains("not a number"), "{e}");
        let e = Macro::from_text("play repeat -1\n").unwrap_err().to_string();
        assert!(e.contains("-1") && e.contains("1 to 65533") && !e.contains("not a number"), "{e}");
        let e = Macro::from_text("play repeat abc\n").unwrap_err().to_string();
        assert!(e.contains("'abc' is not a number"), "{e}");
        // what a mouse can hold still reads and prints back the same
        for n in [0u16, 1, 65533, 65534, 65535] {
            let m = Macro { name: "R".into(), mode: PlayMode::Repeat(n), events: vec![Event::key(4, true, 1)] };
            assert_eq!(Macro::from_text(&m.to_text()).unwrap(), m, "repeat {n}");
        }
        // the limit is enforced when the macro is saved
        assert!(Macro::from_text("play repeat 65534\ntap a\n").unwrap().encode().is_err());
        assert!(Macro::from_text("play repeat 65533\ntap a\n").unwrap().encode().is_ok());
    }

    #[test]
    fn a_byte_order_mark_in_front_of_the_text_is_ignored() {
        let plain = "# fast\nname A\nplay once\ntap a\n";
        let with_bom = format!("\u{feff}{plain}");
        assert_eq!(Macro::from_text(&with_bom).unwrap(), Macro::from_text(plain).unwrap());
        // in front of a name line, a comment, a play line and an event line
        for first in ["name A", "# comment", "play toggle", "tap a", "play repeat 3"] {
            let text = format!("\u{feff}{first}\n");
            let parsed = Macro::from_text(&text);
            assert!(parsed.is_ok(), "{first}: {parsed:?}");
        }
        // only a leading one: a mark in the middle of a line is still an error
        assert!(Macro::from_text("name A\n\u{feff}tap a\n").is_err());
        // CRLF line ends together with the mark
        assert_eq!(Macro::from_text("\u{feff}name A\r\ntap a\r\n").unwrap().name, "A");
    }

    #[test]
    fn the_example_of_the_readme_parses_and_encodes() {
        let m = Macro::from_text("name Clique duplo\nplay repeat 1\nclick left 20 50\nclick left 20\n").unwrap();
        assert_eq!(m.events.len(), 4);
        assert_eq!(m.events[1], Event::button(0, false, 50));
        // 4 header bytes and four 3-byte events
        assert_eq!(m.encode().unwrap().len(), 16);
    }

    #[test]
    fn hex_codes_and_case_are_accepted() {
        let m = Macro::from_text("DOWN 0x04 5\nUp A\nMouseDown Left\n").unwrap();
        assert_eq!(m.events[0], Event::key(4, true, 5));
        assert_eq!(m.events[1], Event::key(4, false, 0));
        assert_eq!(m.events[2], Event::button(0, true, 0));
    }

    #[test]
    fn name_keeps_spaces_and_hash() {
        let m = Macro::from_text("name  two  # not a comment \nplay once\n").unwrap();
        assert_eq!(m.name, " two  # not a comment ");
        assert_eq!(Macro::from_text(&m.to_text()).unwrap().name, m.name);
    }
}
