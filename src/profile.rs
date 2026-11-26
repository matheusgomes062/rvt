//! Pure profile layer: memory map, decoding, validators and encoders.
//! See docs/PROTOCOL.md section 3. Offsets are relative to the profile base.

use crate::error::Error;

/// Absolute address of profile 0.
pub const BASE: u32 = 0x0600;
/// Distance between profiles.
pub const STRIDE: u32 = 0x0400;
/// Profile block size.
pub const SIZE: usize = 1024;
/// Number of profiles.
pub const COUNT: u8 = 8;
pub const BUTTON_SLOTS: usize = 16;
pub const DPI_STAGES: usize = 7;

pub const OFF_POLLING: u16 = 640;
pub const OFF_KEY_SCAN: u16 = 641;
pub const OFF_LOD: u16 = 644;
pub const OFF_MOTION_SYNC: u16 = 645;
pub const OFF_DPI_X: u16 = 648;
pub const OFF_STAGES: u16 = 662;
pub const OFF_ACTIVE: u16 = 664;
pub const OFF_DEBOUNCE_PRESS: u16 = 704;
pub const OFF_DEBOUNCE_RELEASE: u16 = 705;
pub const OFF_SLEEP: u16 = 706;
pub const OFF_CORRECTIONS: u16 = 707;
pub const OFF_ANGLE: u16 = 708;
pub const OFF_GLASS: u16 = 709;
pub const OFF_DPI_Y: u16 = 712;
pub const OFF_RADIO: u16 = 728;
pub const OFF_LOW_BATTERY: u16 = 729;
pub const OFF_SENSOR_MODES: u16 = 732;
pub const OFF_NAME: u16 = 1004;
pub const NAME_LEN: usize = 16;
pub const OFF_CHECKSUM: u16 = 1020;

/// Polling rate code and Hz, in the order 125..8000 Hz.
pub const POLLING: [(u8, u32); 7] = [
    (0x08, 125),
    (0x04, 250),
    (0x02, 500),
    (0x01, 1000),
    (0x84, 2000),
    (0x82, 4000),
    (0x81, 8000),
];

/// Key scan rate code and Hz.
pub const KEY_SCAN: [(u8, u32); 4] = [(3, 1000), (4, 2000), (5, 4000), (6, 8000)];

/// Sensor mode names, indexed by the stored value.
pub const SENSOR_MODES: [&str; 6] = [
    "office",
    "balanced",
    "firepower",
    "hypercore",
    "competitive",
    "frenzy",
];

/// Sensor modes the vendor software offers, per polling rate index (125..8000 Hz).
pub const SENSOR_MODES_ALLOWED: [&[u8]; 7] = [
    &[0, 1],
    &[0, 1],
    &[0, 1, 2],
    &[1, 2, 3, 4, 5],
    &[2, 3, 4, 5],
    &[3, 4, 5],
    &[3, 4, 5],
];

/// Writable settings ranges (offset, length). Besides these only the ten button
/// slots (exactly 4 bytes each, `is_button_slot_write`) go through the write
/// procedure; the name has its own procedures and the checksum is never written.
pub const WRITABLE: [(u16, u16); 17] = [
    (OFF_POLLING, 1),
    (OFF_KEY_SCAN, 1),
    (OFF_LOD, 1),
    (OFF_MOTION_SYNC, 1),
    (OFF_DPI_X, 14),
    (OFF_STAGES, 1),
    (OFF_ACTIVE, 1),
    (OFF_DEBOUNCE_PRESS, 1),
    (OFF_DEBOUNCE_RELEASE, 1),
    (OFF_SLEEP, 1),
    (OFF_CORRECTIONS, 1),
    (OFF_ANGLE, 1),
    (OFF_GLASS, 1),
    (OFF_DPI_Y, 14),
    (OFF_RADIO, 1),
    (OFF_LOW_BATTERY, 1),
    (OFF_SENSOR_MODES, 7),
];

/// Absolute address of profile `n` (0..=7).
pub const fn base(n: u8) -> u32 {
    BASE + STRIDE * n as u32
}

/// Absolute address of the checksum of profile `n`.
pub const fn checksum_addr(n: u8) -> u32 {
    base(n) + OFF_CHECKSUM as u32
}

/// Address of the one-byte "active profile" field (written as two equal bytes).
pub const ACTIVE_ADDR: u32 = 0x010C;
/// Address of the checksum of the second global block, which a switch changes.
pub const GLOBAL_CHECKSUM_ADDR: u32 = 0x017C;

/// Absolute address of the name of profile `n`.
pub const fn name_addr(n: u8) -> u32 {
    base(n) + OFF_NAME as u32
}

/// True for exactly 4 bytes at the start of one of the ten button slots.
pub fn is_button_slot_write(offset: u16, len: usize) -> bool {
    len == 4 && offset.is_multiple_of(4) && crate::buttons::is_writable_slot(usize::from(offset / 4))
}

/// True when `len` bytes at profile offset `offset` lie inside one writable settings
/// range, or are exactly one of the ten button slots.
pub fn is_writable(offset: u16, len: usize) -> bool {
    is_button_slot_write(offset, len)
        || (len > 0
            && WRITABLE.iter().any(|&(o, l)| {
                offset >= o && usize::from(offset) + len <= usize::from(o) + usize::from(l)
            }))
}

/// Same for an absolute address, in any of the eight profiles.
pub fn writable_abs(addr: u32, len: usize) -> bool {
    let end = BASE + u32::from(COUNT) * STRIDE;
    if addr < BASE || addr >= end {
        return false;
    }
    is_writable(((addr - BASE) % STRIDE) as u16, len)
}

/// Sum of the bytes before the checksum field.
pub fn checksum(block: &[u8]) -> u32 {
    block
        .iter()
        .take(usize::from(OFF_CHECKSUM))
        .fold(0u32, |s, &b| s.wrapping_add(u32::from(b)))
}

/// Wrapping sum of bytes, used for the expected checksum change.
pub fn byte_sum(bytes: &[u8]) -> u32 {
    bytes.iter().fold(0u32, |s, &b| s.wrapping_add(u32::from(b)))
}

fn bad<T>(msg: impl Into<String>) -> Result<T, Error> {
    Err(Error::Invalid(msg.into()))
}

/// A write to a field, offset relative to the profile base.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FieldWrite {
    pub offset: u16,
    pub bytes: Vec<u8>,
}

impl FieldWrite {
    pub fn new(offset: u16, bytes: Vec<u8>) -> FieldWrite {
        FieldWrite { offset, bytes }
    }

    pub fn abs_addr(&self, profile: u8) -> u32 {
        base(profile) + u32::from(self.offset)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RadioPower {
    Adaptive,
    Maximum,
    Unknown(u8),
}

impl RadioPower {
    pub fn name(self) -> String {
        match self {
            RadioPower::Adaptive => "adaptive".to_string(),
            RadioPower::Maximum => "max".to_string(),
            RadioPower::Unknown(v) => format!("unknown ({v})"),
        }
    }
}

/// Everything in a 1024-byte profile block.
#[derive(Clone, Debug)]
pub struct Profile {
    pub buttons: [[u8; 4]; BUTTON_SLOTS],
    pub polling_code: u8,
    pub polling_hz: Option<u32>,
    pub key_scan_code: u8,
    pub key_scan_hz: Option<u32>,
    /// 1-based index, 1..=11.
    pub lod_index: u8,
    pub motion_sync: bool,
    pub dpi_x: [u16; DPI_STAGES],
    pub dpi_y: [u16; DPI_STAGES],
    /// Stored value plus one.
    pub stages_enabled: u8,
    /// 0-based, as stored.
    pub active_stage: u8,
    pub debounce_press_ms: u8,
    pub debounce_release_ms: u8,
    pub sleep_minutes: u8,
    /// The whole corrections byte.
    pub corrections: u8,
    pub angle_snapping: bool,
    pub ripple: bool,
    pub sensor_angle: i8,
    pub glass: bool,
    pub radio_power: RadioPower,
    pub low_battery_light: bool,
    /// One byte per polling rate in the order 125..8000 Hz.
    pub sensor_modes: [u8; 7],
    pub name: String,
    pub stored_checksum: u32,
    pub computed_checksum: u32,
}

fn ix(o: u16) -> usize {
    usize::from(o)
}

fn u16_at(b: &[u8], o: usize) -> u16 {
    u16::from_le_bytes([b[o], b[o + 1]])
}

impl Profile {
    pub fn decode(block: &[u8]) -> Result<Profile, Error> {
        if block.len() != SIZE {
            return bad(format!("profile block is {} bytes, expected {SIZE}", block.len()));
        }
        let mut buttons = [[0u8; 4]; BUTTON_SLOTS];
        for (i, slot) in buttons.iter_mut().enumerate() {
            slot.copy_from_slice(&block[i * 4..i * 4 + 4]);
        }
        let mut dpi_x = [0u16; DPI_STAGES];
        let mut dpi_y = [0u16; DPI_STAGES];
        for i in 0..DPI_STAGES {
            dpi_x[i] = u16_at(block, ix(OFF_DPI_X) + 2 * i);
            dpi_y[i] = u16_at(block, ix(OFF_DPI_Y) + 2 * i);
        }
        let mut sensor_modes = [0u8; 7];
        sensor_modes.copy_from_slice(&block[ix(OFF_SENSOR_MODES)..ix(OFF_SENSOR_MODES) + 7]);
        let polling_code = block[ix(OFF_POLLING)];
        let key_scan_code = block[ix(OFF_KEY_SCAN)];
        let corrections = block[ix(OFF_CORRECTIONS)];
        let name_bytes = &block[ix(OFF_NAME)..ix(OFF_NAME) + NAME_LEN];
        let name: String = name_bytes
            .iter()
            .take_while(|&&b| b != 0x00 && b != 0xFF)
            .map(|&b| if (0x20..0x7F).contains(&b) { b as char } else { '?' })
            .collect();
        let c = ix(OFF_CHECKSUM);
        Ok(Profile {
            buttons,
            polling_code,
            polling_hz: polling_hz_from_code(polling_code),
            key_scan_code,
            key_scan_hz: key_scan_hz_from_code(key_scan_code),
            lod_index: block[ix(OFF_LOD)],
            motion_sync: block[ix(OFF_MOTION_SYNC)] != 0,
            dpi_x,
            dpi_y,
            stages_enabled: block[ix(OFF_STAGES)].saturating_add(1),
            active_stage: block[ix(OFF_ACTIVE)],
            debounce_press_ms: block[ix(OFF_DEBOUNCE_PRESS)],
            debounce_release_ms: block[ix(OFF_DEBOUNCE_RELEASE)],
            sleep_minutes: block[ix(OFF_SLEEP)],
            corrections,
            angle_snapping: corrections & 0x01 != 0,
            ripple: corrections & 0x02 != 0,
            sensor_angle: block[ix(OFF_ANGLE)] as i8,
            glass: block[ix(OFF_GLASS)] != 0,
            radio_power: match block[ix(OFF_RADIO)] {
                0 => RadioPower::Adaptive,
                1 => RadioPower::Maximum,
                v => RadioPower::Unknown(v),
            },
            low_battery_light: block[ix(OFF_LOW_BATTERY)] != 0,
            sensor_modes,
            name,
            stored_checksum: u32::from_le_bytes([block[c], block[c + 1], block[c + 2], block[c + 3]]),
            computed_checksum: checksum(block),
        })
    }

    pub fn checksum_ok(&self) -> bool {
        self.stored_checksum == self.computed_checksum
    }

    /// Lift-off distance in tenths of a millimetre (index 1 is 7).
    pub fn lod_tenths(&self) -> Option<u8> {
        lod_tenths(self.lod_index)
    }

    /// Index of the polling rate in effect in the 125..8000 Hz order.
    pub fn polling_index(&self) -> Option<usize> {
        POLLING.iter().position(|&(c, _)| c == self.polling_code)
    }

    /// Sensor mode stored for the polling rate in effect.
    pub fn sensor_mode_in_effect(&self) -> Option<u8> {
        self.polling_index().map(|i| self.sensor_modes[i])
    }

    pub fn button_description(&self, slot: usize) -> String {
        describe_button(self.buttons[slot])
    }
}

pub fn polling_hz_from_code(code: u8) -> Option<u32> {
    POLLING.iter().find(|&&(c, _)| c == code).map(|&(_, hz)| hz)
}

pub fn key_scan_hz_from_code(code: u8) -> Option<u32> {
    KEY_SCAN.iter().find(|&&(c, _)| c == code).map(|&(_, hz)| hz)
}

pub fn polling_index(hz: u32) -> Option<usize> {
    POLLING.iter().position(|&(_, h)| h == hz)
}

pub fn lod_tenths(index: u8) -> Option<u8> {
    (1..=11).contains(&index).then_some(index + 6)
}

pub fn format_tenths(t: u8) -> String {
    format!("{}.{}", t / 10, t % 10)
}

pub fn sensor_mode_name(mode: u8) -> String {
    SENSOR_MODES
        .get(usize::from(mode))
        .map(|s| s.to_string())
        .unwrap_or_else(|| format!("unknown ({mode})"))
}

/// Name of the button slot on the VT7 MAX (section 3.3), if known.
pub fn button_slot_name(slot: usize) -> Option<&'static str> {
    match slot {
        0 => Some("left"),
        1 => Some("middle"),
        2 => Some("right"),
        3 => Some("DPI up"),
        4 => Some("DPI down"),
        5 => Some("forward"),
        6 => Some("back"),
        9 => Some("wheel up"),
        10 => Some("wheel down"),
        13 => Some("bottom button"),
        _ => None,
    }
}

/// What a button slot does, decoded from the encodings listed in section 3.3.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ButtonAction {
    /// A mouse button, by mask: 01 left, 02 right, 04 middle, 08 back, 10 forward.
    Mouse(u8),
    /// A DPI function: 5 stage up, 6 stage down.
    Dpi(u8),
    /// The bottom button's default: switch the polling rate.
    PollingSwitch,
    /// `FF FF FF FF`: the firmware default.
    Unassigned,
    Unknown,
}

pub fn button_action(slot: [u8; 4]) -> ButtonAction {
    match slot {
        [0x03, 0x00, mask, 0x00] => ButtonAction::Mouse(mask),
        [0x08, 0x00, f, 0x00] => ButtonAction::Dpi(f),
        [0x0A, 0x00, 0x00, 0x00] => ButtonAction::PollingSwitch,
        [0xFF, 0xFF, 0xFF, 0xFF] => ButtonAction::Unassigned,
        _ => ButtonAction::Unknown,
    }
}

/// Human description of the button slot encodings listed in section 3.3.
pub fn describe_button(slot: [u8; 4]) -> String {
    match button_action(slot) {
        ButtonAction::Mouse(mask) => match mask {
            0x01 => "mouse button: left".to_string(),
            0x02 => "mouse button: right".to_string(),
            0x04 => "mouse button: middle".to_string(),
            0x08 => "mouse button: back".to_string(),
            0x10 => "mouse button: forward".to_string(),
            m => format!("mouse button: mask {m:02X}"),
        },
        ButtonAction::Dpi(5) => "DPI function 5: stage up".to_string(),
        ButtonAction::Dpi(6) => "DPI function 6: stage down".to_string(),
        ButtonAction::Dpi(f) => format!("DPI function {f}"),
        ButtonAction::PollingSwitch => "bottom button default: polling-rate switch".to_string(),
        ButtonAction::Unassigned => "unassigned (firmware default)".to_string(),
        ButtonAction::Unknown => "unknown encoding".to_string(),
    }
}

// ---------------------------------------------------------------------------
// Names (profiles and macros share the rules)

/// A name ready to be written: 16 bytes, zero padded.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EncodedName {
    pub bytes: [u8; NAME_LEN],
    /// The text those bytes hold.
    pub text: String,
    /// True when the given name was longer than 16 bytes and had to be cut.
    pub cut: bool,
}

/// Check and encode a name: 1 to 16 UTF-8 bytes, not starting with 00, 0A or FF. A
/// longer name is cut to the longest prefix of whole characters that fits, never
/// inside a character. Leading and trailing spaces are dropped.
pub fn encode_name(text: &str) -> Result<EncodedName, Error> {
    let t = text.trim_matches(' ');
    if t.is_empty() {
        return bad("a name needs at least one character");
    }
    if let Some(c) = t.chars().find(|c| c.is_control()) {
        return bad(format!(
            "a name cannot contain control characters (found U+{:04X}); it also cannot start with byte 00, 0A or FF",
            c as u32
        ));
    }
    let mut end = t.len().min(NAME_LEN);
    while !t.is_char_boundary(end) {
        end -= 1;
    }
    let cut = end < t.len();
    let kept = &t[..end];
    let mut bytes = [0u8; NAME_LEN];
    bytes[..end].copy_from_slice(kept.as_bytes());
    if matches!(bytes[0], 0x00 | 0x0A | 0xFF) {
        return bad("a name cannot start with byte 00, 0A or FF");
    }
    Ok(EncodedName { bytes, text: kept.to_string(), cut })
}

/// The text of 16 name bytes: up to the first 00 or FF, read as UTF-8 (damaged bytes
/// show as the replacement character).
pub fn decode_name(bytes: &[u8]) -> String {
    let end = bytes.iter().position(|&b| b == 0x00 || b == 0xFF).unwrap_or(bytes.len());
    String::from_utf8_lossy(&bytes[..end]).into_owned()
}

/// A profile exists when the first byte of its name is neither 00 nor FF.
pub fn name_exists(name: &[u8]) -> bool {
    !matches!(name.first(), None | Some(0x00) | Some(0xFF))
}

// ---------------------------------------------------------------------------
// Encoders

fn flag(offset: u16, on: bool) -> FieldWrite {
    FieldWrite::new(offset, vec![u8::from(on)])
}

pub fn encode_polling(hz: u32) -> Result<FieldWrite, Error> {
    match POLLING.iter().find(|&&(_, h)| h == hz) {
        Some(&(code, _)) => Ok(FieldWrite::new(OFF_POLLING, vec![code])),
        None => bad(format!("polling rate {hz} invalid: use 125, 250, 500, 1000, 2000, 4000 or 8000")),
    }
}

pub fn encode_key_scan(hz: u32) -> Result<FieldWrite, Error> {
    match KEY_SCAN.iter().find(|&&(_, h)| h == hz) {
        Some(&(code, _)) => Ok(FieldWrite::new(OFF_KEY_SCAN, vec![code])),
        None => bad(format!("key scan rate {hz} invalid: use 1000, 2000, 4000 or 8000")),
    }
}

/// Parse a sensor mode name. "hyper-core" and "hyper_core" are accepted for "hypercore".
pub fn parse_sensor_mode(text: &str) -> Result<u8, Error> {
    let t: String = text
        .trim()
        .to_ascii_lowercase()
        .chars()
        .filter(|c| !matches!(c, '-' | '_' | ' '))
        .collect();
    match SENSOR_MODES.iter().position(|&n| n == t) {
        Some(i) => Ok(i as u8),
        None => bad(format!(
            "sensor mode '{text}' unknown: use {}",
            SENSOR_MODES.join(", ")
        )),
    }
}

/// Sensor mode slot of the polling rate with index `polling_index` (125..8000 Hz order).
pub fn encode_sensor_mode(polling_index: usize, mode: u8) -> Result<FieldWrite, Error> {
    let Some(allowed) = SENSOR_MODES_ALLOWED.get(polling_index) else {
        return bad(format!("polling rate index {polling_index} out of range"));
    };
    if !allowed.contains(&mode) {
        let names: Vec<String> = allowed.iter().map(|&m| sensor_mode_name(m)).collect();
        return bad(format!(
            "sensor mode {} is not offered at {} Hz; use one of: {}",
            sensor_mode_name(mode),
            POLLING[polling_index].1,
            names.join(", ")
        ));
    }
    Ok(FieldWrite::new(OFF_SENSOR_MODES + polling_index as u16, vec![mode]))
}

/// Parse a lift-off distance in millimetres with at most one decimal: tenths 7..=17.
pub fn parse_lod_tenths(text: &str) -> Result<u8, Error> {
    // The arithmetic is done in u32 and range-checked before narrowing: two digits
    // before the point would overflow a u8 (26 * 10) and could wrap into range.
    let t = text.trim();
    let (int_part, frac_part) = match t.split_once('.') {
        Some((i, f)) => (i, f),
        None => (t, "0"),
    };
    let ok_digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    if !ok_digits(int_part) || !ok_digits(frac_part) || frac_part.len() != 1 || int_part.len() > 2 {
        return bad(format!("lift-off '{text}' invalid: use 0.7 to 1.7 in steps of 0.1"));
    }
    let tenths = int_part.parse::<u32>().unwrap_or(99) * 10 + frac_part.parse::<u32>().unwrap_or(0);
    if !(7..=17).contains(&tenths) {
        return bad(format!("lift-off {text} mm out of range: use 0.7 to 1.7 in steps of 0.1"));
    }
    Ok(tenths as u8)
}

/// Lift-off distance "0.7".."1.7" mm, stored as index 1..=11.
pub fn encode_lod(text: &str) -> Result<FieldWrite, Error> {
    let tenths = parse_lod_tenths(text)?;
    Ok(FieldWrite::new(OFF_LOD, vec![tenths - 6]))
}

pub fn encode_motion_sync(on: bool) -> FieldWrite {
    flag(OFF_MOTION_SYNC, on)
}

pub fn encode_glass(on: bool) -> FieldWrite {
    flag(OFF_GLASS, on)
}

pub fn encode_low_battery_light(on: bool) -> FieldWrite {
    flag(OFF_LOW_BATTERY, on)
}

/// `max` true is maximum power, false is adaptive.
pub fn encode_radio_power(max: bool) -> FieldWrite {
    flag(OFF_RADIO, max)
}

/// Angle snapping (bit 0) and ripple control (bit 1) share a byte. `current` is the
/// byte as read from the device; `None` leaves that bit as it is. Other bits are kept.
pub fn encode_corrections(current: u8, angle_snap: Option<bool>, ripple: Option<bool>) -> FieldWrite {
    let mut v = current;
    if let Some(on) = angle_snap {
        v = (v & !0x01) | u8::from(on);
    }
    if let Some(on) = ripple {
        v = (v & !0x02) | (u8::from(on) << 1);
    }
    FieldWrite::new(OFF_CORRECTIONS, vec![v])
}

pub fn validate_dpi(v: u32) -> Result<u16, Error> {
    if !(50..=30000).contains(&v) || !v.is_multiple_of(50) {
        return bad(format!("DPI {v} invalid: use 50 to 30000 in multiples of 50"));
    }
    Ok(v as u16)
}

/// DPI of stage `stage` (1..=7, as on the command line). Returns the X and the Y write.
pub fn encode_dpi(stage: u8, x: u32, y: u32) -> Result<Vec<FieldWrite>, Error> {
    if !(1..=DPI_STAGES as u8).contains(&stage) {
        return bad(format!("DPI stage {stage} invalid: use 1 to {DPI_STAGES}"));
    }
    let (x, y) = (validate_dpi(x)?, validate_dpi(y)?);
    let i = u16::from(stage - 1) * 2;
    Ok(vec![
        FieldWrite::new(OFF_DPI_X + i, x.to_le_bytes().to_vec()),
        FieldWrite::new(OFF_DPI_Y + i, y.to_le_bytes().to_vec()),
    ])
}

/// Stages 1..=k with the same value for X and Y. Returns the X list and the Y list write.
/// The enabled count is a separate field: see `encode_dpi_stages`.
pub fn encode_dpi_list(values: &[u32]) -> Result<Vec<FieldWrite>, Error> {
    if values.is_empty() || values.len() > DPI_STAGES {
        return bad(format!("DPI list needs 1 to {DPI_STAGES} values, got {}", values.len()));
    }
    let mut bytes = Vec::with_capacity(values.len() * 2);
    for &v in values {
        bytes.extend_from_slice(&validate_dpi(v)?.to_le_bytes());
    }
    Ok(vec![
        FieldWrite::new(OFF_DPI_X, bytes.clone()),
        FieldWrite::new(OFF_DPI_Y, bytes),
    ])
}

/// Enabled stage count 1..=7, stored minus one.
pub fn encode_dpi_stages(count: u8) -> Result<FieldWrite, Error> {
    if !(1..=DPI_STAGES as u8).contains(&count) {
        return bad(format!("DPI stage count {count} invalid: use 1 to {DPI_STAGES}"));
    }
    Ok(FieldWrite::new(OFF_STAGES, vec![count - 1]))
}

/// Active stage, 1-based, at most the enabled count; stored 0-based.
pub fn encode_active_stage(stage: u8, enabled: u8) -> Result<FieldWrite, Error> {
    if stage < 1 || stage > enabled {
        return bad(format!(
            "DPI stage {stage} invalid: {enabled} stage(s) enabled, use 1 to {enabled}"
        ));
    }
    Ok(FieldWrite::new(OFF_ACTIVE, vec![stage - 1]))
}

fn validate_debounce(what: &str, ms: u32) -> Result<u8, Error> {
    if ms > 32 {
        return bad(format!("debounce {what} {ms} ms invalid: use 0 to 32"));
    }
    if ms > 16 && !ms.is_multiple_of(2) {
        return bad(format!("debounce {what} {ms} ms invalid: above 16 only even values"));
    }
    Ok(ms as u8)
}

pub fn encode_debounce_press(ms: u32) -> Result<FieldWrite, Error> {
    Ok(FieldWrite::new(OFF_DEBOUNCE_PRESS, vec![validate_debounce("press", ms)?]))
}

pub fn encode_debounce_release(ms: u32) -> Result<FieldWrite, Error> {
    Ok(FieldWrite::new(OFF_DEBOUNCE_RELEASE, vec![validate_debounce("release", ms)?]))
}

/// Sleep timeout in minutes, 2..=120.
pub fn encode_sleep(minutes: u32) -> Result<FieldWrite, Error> {
    if !(2..=120).contains(&minutes) {
        return bad(format!("sleep {minutes} minutes invalid: use 2 to 120"));
    }
    Ok(FieldWrite::new(OFF_SLEEP, vec![minutes as u8]))
}

/// Sensor angle in degrees, -30..=30, stored as a signed byte.
pub fn encode_sensor_angle(degrees: i32) -> Result<FieldWrite, Error> {
    if !(-30..=30).contains(&degrees) {
        return bad(format!("sensor angle {degrees} invalid: use -30 to 30"));
    }
    Ok(FieldWrite::new(OFF_ANGLE, vec![(degrees as i8) as u8]))
}

// ---------------------------------------------------------------------------
// Restore support

/// The finest-grained settable fields (offset, length): what a restore compares
/// and writes. Every entry lies inside `WRITABLE`.
pub fn restore_fields() -> Vec<(u16, usize)> {
    let mut v: Vec<(u16, usize)> = [
        OFF_POLLING,
        OFF_KEY_SCAN,
        OFF_LOD,
        OFF_MOTION_SYNC,
        OFF_STAGES,
        OFF_ACTIVE,
        OFF_DEBOUNCE_PRESS,
        OFF_DEBOUNCE_RELEASE,
        OFF_SLEEP,
        OFF_CORRECTIONS,
        OFF_ANGLE,
        OFF_GLASS,
        OFF_RADIO,
        OFF_LOW_BATTERY,
    ]
    .iter()
    .map(|&o| (o, 1))
    .collect();
    for i in 0..DPI_STAGES as u16 {
        v.push((OFF_DPI_X + 2 * i, 2));
        v.push((OFF_DPI_Y + 2 * i, 2));
        v.push((OFF_SENSOR_MODES + i, 1));
    }
    v
}

/// Check raw field bytes (as found in a backup) against the same limits as the encoders.
pub fn validate_raw(offset: u16, bytes: &[u8]) -> Result<(), Error> {
    let b0 = bytes.first().copied().unwrap_or(0);
    let label = field_label(offset, bytes.len());
    let fail = |why: &str| bad(format!("{label}: stored value {} {why}", describe_field(offset, bytes)));
    match offset {
        OFF_POLLING if polling_hz_from_code(b0).is_none() => fail("is not a known polling rate"),
        OFF_KEY_SCAN if key_scan_hz_from_code(b0).is_none() => fail("is not a known key scan rate"),
        OFF_LOD if lod_tenths(b0).is_none() => fail("is out of range"),
        OFF_MOTION_SYNC | OFF_GLASS | OFF_LOW_BATTERY | OFF_RADIO if b0 > 1 => fail("is not 0 or 1"),
        OFF_STAGES | OFF_ACTIVE if b0 > 6 => fail("is out of range"),
        OFF_DEBOUNCE_PRESS | OFF_DEBOUNCE_RELEASE => {
            validate_debounce("value", u32::from(b0)).map(|_| ())
        }
        OFF_SLEEP => encode_sleep(u32::from(b0)).map(|_| ()),
        OFF_CORRECTIONS if b0 > 3 => fail("has unknown bits set"),
        OFF_ANGLE => encode_sensor_angle(i32::from(b0 as i8)).map(|_| ()),
        o if (OFF_DPI_X..OFF_DPI_X + 14).contains(&o) || (OFF_DPI_Y..OFF_DPI_Y + 14).contains(&o) => {
            for pair in bytes.chunks(2) {
                if pair.len() == 2 {
                    validate_dpi(u32::from(u16::from_le_bytes([pair[0], pair[1]])))?;
                }
            }
            Ok(())
        }
        o if (OFF_SENSOR_MODES..OFF_SENSOR_MODES + 7).contains(&o) => {
            // Same table as `set sensor-mode`: the modes the vendor software offers at that rate.
            let first = usize::from(o - OFF_SENSOR_MODES);
            for (k, &mode) in bytes.iter().enumerate() {
                let Some(allowed) = SENSOR_MODES_ALLOWED.get(first + k) else {
                    return fail("lies beyond the sensor mode slots");
                };
                if usize::from(mode) >= SENSOR_MODES.len() {
                    return fail("is not a known sensor mode");
                }
                if !allowed.contains(&mode) {
                    return bad(format!(
                        "{}: stored value {} is not offered by the vendor software at {} Hz",
                        field_label(o + k as u16, 1),
                        sensor_mode_name(mode),
                        POLLING[first + k].1
                    ));
                }
            }
            Ok(())
        }
        _ => Ok(()),
    }
}

// ---------------------------------------------------------------------------
// Names and descriptions, for output

/// Short name of a field, as used in messages. `len` is the length of the write.
pub fn field_label(offset: u16, len: usize) -> String {
    let stage_range = |base: u16, name: &str| {
        let first = (offset - base) / 2 + 1;
        let n = (len / 2).max(1) as u16;
        if n == 1 {
            format!("{name}[{first}]")
        } else {
            format!("{name}[{first}-{}]", first + n - 1)
        }
    };
    match offset {
        OFF_POLLING => "polling".to_string(),
        OFF_KEY_SCAN => "key-scan".to_string(),
        OFF_LOD => "lod".to_string(),
        OFF_MOTION_SYNC => "motion-sync".to_string(),
        OFF_STAGES => "dpi-stages".to_string(),
        OFF_ACTIVE => "dpi-stage".to_string(),
        OFF_DEBOUNCE_PRESS => "debounce-press".to_string(),
        OFF_DEBOUNCE_RELEASE => "debounce-release".to_string(),
        OFF_SLEEP => "sleep".to_string(),
        OFF_CORRECTIONS => "corrections (angle-snap, ripple)".to_string(),
        OFF_ANGLE => "sensor-angle".to_string(),
        OFF_GLASS => "glass".to_string(),
        OFF_RADIO => "rf-power".to_string(),
        OFF_LOW_BATTERY => "low-battery-light".to_string(),
        o if (OFF_DPI_X..OFF_DPI_X + 14).contains(&o) => stage_range(OFF_DPI_X, "dpi-x"),
        o if (OFF_DPI_Y..OFF_DPI_Y + 14).contains(&o) => stage_range(OFF_DPI_Y, "dpi-y"),
        o if (OFF_SENSOR_MODES..OFF_SENSOR_MODES + 7).contains(&o) => {
            let i = usize::from(o - OFF_SENSOR_MODES);
            if len > 1 {
                format!("sensor-mode[{}-{} Hz]", POLLING[i].1, POLLING[(i + len - 1).min(6)].1)
            } else {
                format!("sensor-mode[{} Hz]", POLLING[i].1)
            }
        }
        o if is_button_slot_write(o, len) => {
            let slot = usize::from(o / 4);
            format!("button {}", crate::buttons::name_of_slot(slot).unwrap_or("?"))
        }
        o => format!("offset {o}"),
    }
}

fn onoff(b: u8) -> &'static str {
    if b != 0 {
        "on"
    } else {
        "off"
    }
}

/// Human-readable value of the bytes of a field.
pub fn describe_field(offset: u16, bytes: &[u8]) -> String {
    let b0 = bytes.first().copied().unwrap_or(0);
    let hex = || {
        bytes
            .iter()
            .map(|b| format!("{b:02X}"))
            .collect::<Vec<_>>()
            .join(" ")
    };
    match offset {
        OFF_POLLING => polling_hz_from_code(b0)
            .map(|h| format!("{h} Hz"))
            .unwrap_or_else(|| format!("unknown (code {b0:#04x})")),
        OFF_KEY_SCAN => key_scan_hz_from_code(b0)
            .map(|h| format!("{h} Hz"))
            .unwrap_or_else(|| format!("unknown (code {b0})")),
        OFF_LOD => lod_tenths(b0)
            .map(|t| format!("{} mm", format_tenths(t)))
            .unwrap_or_else(|| format!("unknown (index {b0})")),
        OFF_MOTION_SYNC | OFF_GLASS | OFF_LOW_BATTERY => onoff(b0).to_string(),
        OFF_STAGES => format!("{} enabled", u16::from(b0) + 1),
        OFF_ACTIVE => format!("stage {}", u16::from(b0) + 1),
        OFF_DEBOUNCE_PRESS | OFF_DEBOUNCE_RELEASE => format!("{b0} ms"),
        OFF_SLEEP => format!("{b0} min"),
        OFF_CORRECTIONS => format!("angle-snap {}, ripple {}", onoff(b0 & 1), onoff(b0 & 2)),
        OFF_ANGLE => format!("{} deg", b0 as i8),
        OFF_RADIO => match b0 {
            0 => "adaptive".to_string(),
            1 => "max".to_string(),
            v => format!("unknown ({v})"),
        },
        o if (OFF_DPI_X..OFF_DPI_X + 14).contains(&o) || (OFF_DPI_Y..OFF_DPI_Y + 14).contains(&o) => bytes
            .chunks(2)
            .filter(|p| p.len() == 2)
            .map(|p| u16::from_le_bytes([p[0], p[1]]).to_string())
            .collect::<Vec<_>>()
            .join(","),
        o if (OFF_SENSOR_MODES..OFF_SENSOR_MODES + 7).contains(&o) => bytes
            .iter()
            .map(|&m| sensor_mode_name(m))
            .collect::<Vec<_>>()
            .join(","),
        o if is_button_slot_write(o, bytes.len()) => crate::buttons::describe(
            usize::from(o / 4),
            [bytes[0], bytes[1], bytes[2], bytes[3]],
        ),
        _ => hex(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FIXTURE: &[u8] = include_bytes!("../tests/fixtures/vt7max_profile0.bin");

    fn is_err<T>(r: Result<T, Error>) -> bool {
        matches!(r, Err(Error::Invalid(_)))
    }

    #[test]
    fn decode_fixture() {
        let p = Profile::decode(FIXTURE).unwrap();
        assert_eq!(p.polling_hz, Some(8000));
        assert_eq!(p.key_scan_hz, Some(1000));
        assert_eq!(p.lod_index, 1);
        assert_eq!(p.lod_tenths(), Some(7));
        assert!(p.motion_sync);
        let dpi = [400, 800, 1200, 1600, 3200, 6400, 30000];
        assert_eq!(p.dpi_x, dpi);
        assert_eq!(p.dpi_y, dpi);
        assert_eq!(p.stages_enabled, 7);
        assert_eq!(p.active_stage, 4);
        assert_eq!(p.debounce_press_ms, 2);
        assert_eq!(p.debounce_release_ms, 8);
        assert_eq!(p.sleep_minutes, 50);
        assert!(p.angle_snapping);
        assert!(p.ripple);
        assert_eq!(p.sensor_angle, 0);
        assert!(!p.glass);
        assert_eq!(p.radio_power, RadioPower::Adaptive);
        assert!(p.low_battery_light);
        assert_eq!(p.sensor_modes, [0, 0, 1, 2, 3, 3, 3]);
        assert_eq!(p.name, "CFG1");
        assert_eq!(p.stored_checksum, 0x0003_7C47);
        assert_eq!(p.computed_checksum, 0x0003_7C47);
        assert!(p.checksum_ok());
        assert_eq!(p.sensor_mode_in_effect(), Some(3));
    }

    #[test]
    fn decode_buttons() {
        let p = Profile::decode(FIXTURE).unwrap();
        assert_eq!(p.buttons[0], [3, 0, 1, 0]);
        assert_eq!(p.buttons[12], [0xFF; 4]);
        assert_eq!(p.buttons[13], [0x0A, 0, 0, 0]);
        assert_eq!(p.button_description(0), "mouse button: left");
        assert_eq!(p.button_description(3), "DPI function 5: stage up");
        assert_eq!(p.button_description(4), "DPI function 6: stage down");
        assert_eq!(p.button_description(12), "unassigned (firmware default)");
        assert!(p.button_description(13).contains("polling-rate"));
        assert_eq!(describe_button([3, 0, 0x10, 0]), "mouse button: forward");
        assert_eq!(describe_button([3, 0, 0x08, 0]), "mouse button: back");
        assert_eq!(describe_button([3, 0, 0x04, 0]), "mouse button: middle");
        assert_eq!(describe_button([3, 0, 0x02, 0]), "mouse button: right");
        assert_eq!(describe_button([1, 2, 3, 4]), "unknown encoding");
    }

    #[test]
    fn decode_rejects_wrong_size() {
        assert!(is_err(Profile::decode(&FIXTURE[..1000])));
    }

    #[test]
    fn memory_map() {
        assert_eq!(base(0), 0x600);
        assert_eq!(base(7), 0x600 + 7 * 0x400);
        assert_eq!(checksum_addr(0), 0x600 + 1020);
        assert_eq!(FIXTURE.len(), SIZE);
    }

    #[test]
    fn polling_encoder() {
        let codes = [(125, 0x08), (250, 0x04), (500, 0x02), (1000, 0x01), (2000, 0x84), (4000, 0x82), (8000, 0x81)];
        for (hz, code) in codes {
            assert_eq!(encode_polling(hz).unwrap(), FieldWrite::new(640, vec![code]));
        }
        assert!(is_err(encode_polling(100)));
        assert!(is_err(encode_polling(0)));
    }

    #[test]
    fn key_scan_encoder() {
        for (hz, code) in [(1000, 3), (2000, 4), (4000, 5), (8000, 6)] {
            assert_eq!(encode_key_scan(hz).unwrap(), FieldWrite::new(641, vec![code]));
        }
        assert!(is_err(encode_key_scan(500)));
    }

    #[test]
    fn sensor_mode_encoder() {
        // 8000 Hz is index 6: hypercore (3) allowed, office (0) not.
        assert_eq!(encode_sensor_mode(6, 3).unwrap(), FieldWrite::new(738, vec![3]));
        assert!(is_err(encode_sensor_mode(6, 0)));
        // 125 Hz is index 0.
        assert_eq!(encode_sensor_mode(0, 1).unwrap(), FieldWrite::new(732, vec![1]));
        assert!(is_err(encode_sensor_mode(0, 3)));
        // 1000 Hz: no office.
        assert!(is_err(encode_sensor_mode(3, 0)));
        assert!(encode_sensor_mode(3, 5).is_ok());
        // 2000 Hz: no balanced.
        assert!(is_err(encode_sensor_mode(4, 1)));
        // 500 Hz: up to firepower.
        assert!(encode_sensor_mode(2, 2).is_ok());
        assert!(is_err(encode_sensor_mode(2, 3)));
        assert_eq!(parse_sensor_mode("hypercore").unwrap(), 3);
        assert_eq!(parse_sensor_mode("Hyper-Core").unwrap(), 3);
        assert_eq!(parse_sensor_mode("frenzy").unwrap(), 5);
        assert!(is_err(parse_sensor_mode("turbo")));
    }

    #[test]
    fn lod_encoder() {
        assert_eq!(encode_lod("0.7").unwrap(), FieldWrite::new(644, vec![1]));
        assert_eq!(encode_lod("1.0").unwrap(), FieldWrite::new(644, vec![4]));
        assert_eq!(encode_lod("1").unwrap(), FieldWrite::new(644, vec![4]));
        assert_eq!(encode_lod("1.7").unwrap(), FieldWrite::new(644, vec![11]));
        assert!(is_err(encode_lod("0.6")));
        assert!(is_err(encode_lod("1.8")));
        assert!(is_err(encode_lod("0.75")));
        assert!(is_err(encode_lod("abc")));
        assert!(is_err(encode_lod("")));
        assert!(is_err(encode_lod("-1.0")));
    }

    #[test]
    fn lod_two_digit_integer_parts_never_wrap_into_range() {
        // 26 * 10 wraps to 4 in u8, 27 * 10 to 14, 52 * 10 to 8: all would land in 7..=17.
        for bad in [
            "26.3", "26.0", "27.0", "27.3", "30", "30.0", "51.9", "52.0", "52.9", "53.0", "99.9", "10.0", "17",
            "07.0",
        ] {
            assert!(is_err(encode_lod(bad)), "{bad} must be rejected");
        }
        assert_eq!(encode_lod("00.7").unwrap(), FieldWrite::new(644, vec![1]));
    }

    #[test]
    fn flag_encoders() {
        assert_eq!(encode_motion_sync(true), FieldWrite::new(645, vec![1]));
        assert_eq!(encode_motion_sync(false), FieldWrite::new(645, vec![0]));
        assert_eq!(encode_glass(true), FieldWrite::new(709, vec![1]));
        assert_eq!(encode_low_battery_light(false), FieldWrite::new(729, vec![0]));
        assert_eq!(encode_radio_power(false), FieldWrite::new(728, vec![0]));
        assert_eq!(encode_radio_power(true), FieldWrite::new(728, vec![1]));
    }

    #[test]
    fn corrections_share_a_byte() {
        // both on (3): turn snapping off keeps ripple
        assert_eq!(encode_corrections(3, Some(false), None).bytes, vec![2]);
        // turn ripple off keeps snapping
        assert_eq!(encode_corrections(3, None, Some(false)).bytes, vec![1]);
        assert_eq!(encode_corrections(0, Some(true), Some(true)).bytes, vec![3]);
        assert_eq!(encode_corrections(2, Some(true), None).bytes, vec![3]);
        // other bits survive
        assert_eq!(encode_corrections(0x84, None, Some(true)).bytes, vec![0x86]);
        assert_eq!(encode_corrections(3, Some(false), None).offset, 707);
    }

    #[test]
    fn dpi_validation() {
        assert_eq!(validate_dpi(50).unwrap(), 50);
        assert_eq!(validate_dpi(30000).unwrap(), 30000);
        assert!(is_err(validate_dpi(49)));
        assert!(is_err(validate_dpi(30050)));
        assert!(is_err(validate_dpi(425)));
        assert!(is_err(validate_dpi(0)));
    }

    #[test]
    fn dpi_encoders() {
        // stage 1 is stored at index 0; 800 = 0x0320
        let w = encode_dpi(1, 800, 1600).unwrap();
        assert_eq!(w[0], FieldWrite::new(648, vec![0x20, 0x03]));
        assert_eq!(w[1], FieldWrite::new(712, vec![0x40, 0x06]));
        // stage 7: 30000 = 0x7530 at 648 + 12
        let w = encode_dpi(7, 30000, 30000).unwrap();
        assert_eq!(w[0], FieldWrite::new(660, vec![0x30, 0x75]));
        assert_eq!(w[1], FieldWrite::new(724, vec![0x30, 0x75]));
        assert!(is_err(encode_dpi(0, 800, 800)));
        assert!(is_err(encode_dpi(8, 800, 800)));
        assert!(is_err(encode_dpi(1, 425, 800)));
        assert!(is_err(encode_dpi(1, 800, 49)));

        let l = encode_dpi_list(&[400, 800, 1200]).unwrap();
        assert_eq!(l[0], FieldWrite::new(648, vec![0x90, 0x01, 0x20, 0x03, 0xB0, 0x04]));
        assert_eq!(l[1].offset, 712);
        assert_eq!(l[0].bytes, l[1].bytes);
        assert!(is_err(encode_dpi_list(&[])));
        assert!(is_err(encode_dpi_list(&[800; 8])));
        assert!(is_err(encode_dpi_list(&[800, 425])));
        assert_eq!(encode_dpi_list(&[800; 7]).unwrap()[0].bytes.len(), 14);

        assert_eq!(encode_dpi_stages(7).unwrap(), FieldWrite::new(662, vec![6]));
        assert_eq!(encode_dpi_stages(1).unwrap(), FieldWrite::new(662, vec![0]));
        assert!(is_err(encode_dpi_stages(0)));
        assert!(is_err(encode_dpi_stages(8)));
    }

    #[test]
    fn active_stage_encoder() {
        assert_eq!(encode_active_stage(5, 7).unwrap(), FieldWrite::new(664, vec![4]));
        assert_eq!(encode_active_stage(1, 1).unwrap(), FieldWrite::new(664, vec![0]));
        assert!(is_err(encode_active_stage(8, 7)));
        assert!(is_err(encode_active_stage(4, 3)));
        assert!(is_err(encode_active_stage(0, 3)));
    }

    #[test]
    fn debounce_encoders() {
        assert_eq!(encode_debounce_press(0).unwrap(), FieldWrite::new(704, vec![0]));
        assert_eq!(encode_debounce_press(16).unwrap(), FieldWrite::new(704, vec![16]));
        assert_eq!(encode_debounce_release(32).unwrap(), FieldWrite::new(705, vec![32]));
        assert_eq!(encode_debounce_release(15).unwrap().bytes, vec![15]);
        assert_eq!(encode_debounce_press(18).unwrap().bytes, vec![18]);
        assert!(is_err(encode_debounce_press(17)));
        assert!(is_err(encode_debounce_press(33)));
        assert!(is_err(encode_debounce_release(31)));
        assert!(is_err(encode_debounce_release(100)));
    }

    #[test]
    fn sleep_encoder() {
        assert_eq!(encode_sleep(2).unwrap(), FieldWrite::new(706, vec![2]));
        assert_eq!(encode_sleep(120).unwrap(), FieldWrite::new(706, vec![120]));
        assert!(is_err(encode_sleep(1)));
        assert!(is_err(encode_sleep(121)));
        assert!(is_err(encode_sleep(0)));
    }

    #[test]
    fn angle_encoder() {
        assert_eq!(encode_sensor_angle(0).unwrap(), FieldWrite::new(708, vec![0]));
        assert_eq!(encode_sensor_angle(30).unwrap().bytes, vec![30]);
        assert_eq!(encode_sensor_angle(-30).unwrap().bytes, vec![0xE2]);
        assert_eq!(encode_sensor_angle(-1).unwrap().bytes, vec![0xFF]);
        assert!(is_err(encode_sensor_angle(31)));
        assert!(is_err(encode_sensor_angle(-31)));
    }

    #[test]
    fn allowlist() {
        assert!(is_writable(640, 1));
        assert!(is_writable(648, 14));
        assert!(is_writable(650, 2));
        assert!(!is_writable(648, 15));
        assert!(!is_writable(662, 2));
        // the ten button slots, exactly 4 bytes: yes
        for slot in [0u16, 1, 2, 3, 4, 5, 6, 9, 10, 13] {
            assert!(is_writable(slot * 4, 4), "slot {slot}");
        }
        // the others, partial writes and writes across slots: no
        for slot in [7u16, 8, 11, 12, 14, 15] {
            assert!(!is_writable(slot * 4, 4), "slot {slot}");
        }
        assert!(!is_writable(0, 3) && !is_writable(1, 4) && !is_writable(0, 8) && !is_writable(0, 2));
        assert!(!is_writable(1004, 4)); // name
        assert!(!is_writable(1020, 4)); // checksum
        assert!(!is_writable(640, 0));
        assert!(!is_writable(642, 1));
        assert!(writable_abs(base(0) + 640, 1));
        assert!(writable_abs(base(7) + 640, 1));
        assert!(writable_abs(base(0), 4));
        assert!(writable_abs(base(7) + 52, 4));
        assert!(!writable_abs(base(0) + 28, 4)); // slot 7
        assert!(!writable_abs(base(0) + 56, 4)); // slot 14
        assert!(!writable_abs(0x00FC, 4)); // identity block checksum
        assert!(!writable_abs(base(8) + 640, 1));
        assert!(!writable_abs(0x60, 1)); // radio protocol setting
        // everything the encoders and restore can produce is inside the allowlist
        for (o, l) in restore_fields() {
            assert!(is_writable(o, l), "{o}+{l}");
        }
    }

    #[test]
    fn name_rules() {
        let n = encode_name("Work").unwrap();
        assert_eq!(&n.bytes[..5], b"Work\0");
        assert!(!n.cut && n.text == "Work");
        assert_eq!(encode_name("  padded  ").unwrap().text, "padded");
        assert!(is_err(encode_name("")));
        assert!(is_err(encode_name("   ")));
        assert!(is_err(encode_name("\nabc")));
        assert!(is_err(encode_name("a\0b")));
        assert!(is_err(encode_name("tab\there")));
        // 16 bytes fit, 17 are cut
        let exact = encode_name("0123456789abcdef").unwrap();
        assert!(!exact.cut && exact.bytes == *b"0123456789abcdef");
        let long = encode_name("0123456789abcdefXYZ").unwrap();
        assert!(long.cut && long.text == "0123456789abcdef");
        // never inside a character: 'é' is 2 bytes, so 8 of them are 16 and a ninth is cut
        let e = encode_name("éééééééééé").unwrap();
        assert_eq!(e.text, "éééééééé");
        assert!(e.cut && e.bytes.iter().all(|&b| b != 0));
        // 15 ASCII bytes then a 2-byte character: the character does not fit
        let e = encode_name("abcdefghijklmnoé").unwrap();
        assert_eq!(e.text, "abcdefghijklmno");
        assert_eq!(e.bytes[15], 0);
        // 4-byte emoji at the border
        let e = encode_name("abcdefghijklm😀😀").unwrap();
        assert_eq!(e.text, "abcdefghijklm");
        assert!(std::str::from_utf8(&e.bytes[..13]).is_ok());
        // decoding
        assert_eq!(decode_name(b"Work\0\xFF\xFF"), "Work");
        assert_eq!(decode_name("café".as_bytes()), "café");
        assert!(name_exists(b"C") && !name_exists(&[0, 0xFF]) && !name_exists(&[0xFF, 0]));
        assert_eq!(name_addr(0), 0x09EC);
        assert_eq!(name_addr(1), 0x0DEC);
        assert_eq!(name_addr(7), 0x25EC);
    }

    #[test]
    fn encoder_outputs_are_all_allowed() {
        let mut all = vec![
            encode_polling(8000).unwrap(),
            encode_key_scan(1000).unwrap(),
            encode_sensor_mode(6, 3).unwrap(),
            encode_lod("0.7").unwrap(),
            encode_motion_sync(true),
            encode_glass(true),
            encode_low_battery_light(true),
            encode_radio_power(true),
            encode_corrections(0, Some(true), None),
            encode_dpi_stages(7).unwrap(),
            encode_active_stage(1, 7).unwrap(),
            encode_debounce_press(2).unwrap(),
            encode_debounce_release(2).unwrap(),
            encode_sleep(10).unwrap(),
            encode_sensor_angle(5).unwrap(),
        ];
        all.extend(encode_dpi(7, 800, 800).unwrap());
        all.extend(encode_dpi_list(&[800; 7]).unwrap());
        for w in all {
            assert!(is_writable(w.offset, w.bytes.len()), "{w:?}");
        }
    }

    #[test]
    fn raw_validation() {
        assert!(validate_raw(OFF_POLLING, &[0x81]).is_ok());
        assert!(validate_raw(OFF_POLLING, &[0x55]).is_err());
        assert!(validate_raw(OFF_LOD, &[12]).is_err());
        assert!(validate_raw(OFF_DPI_X, &[0x90, 0x01]).is_ok());
        assert!(validate_raw(OFF_DPI_X, &[0x91, 0x01]).is_err());
        assert!(validate_raw(OFF_SENSOR_MODES, &[6]).is_err());
        // the per-polling-rate table applies to restore as it does to `set sensor-mode`
        assert!(validate_raw(OFF_SENSOR_MODES + 6, &[0]).is_err()); // office at 8000 Hz
        assert!(validate_raw(OFF_SENSOR_MODES + 6, &[3]).is_ok());
        assert!(validate_raw(OFF_SENSOR_MODES, &[3]).is_err()); // hypercore at 125 Hz
        assert!(validate_raw(OFF_SENSOR_MODES, &[0]).is_ok());
        for (i, allowed) in SENSOR_MODES_ALLOWED.iter().enumerate() {
            for mode in 0..SENSOR_MODES.len() as u8 {
                assert_eq!(
                    validate_raw(OFF_SENSOR_MODES + i as u16, &[mode]).is_ok(),
                    encode_sensor_mode(i, mode).is_ok(),
                    "slot {i} mode {mode}: restore and set must agree"
                );
                assert_eq!(allowed.contains(&mode), encode_sensor_mode(i, mode).is_ok());
            }
        }
        assert!(validate_raw(OFF_ANGLE, &[0xE2]).is_ok());
        assert!(validate_raw(OFF_ANGLE, &[0x40]).is_err());
        assert!(validate_raw(OFF_CORRECTIONS, &[4]).is_err());
    }

    #[test]
    fn descriptions() {
        assert_eq!(describe_field(OFF_POLLING, &[0x81]), "8000 Hz");
        assert_eq!(describe_field(OFF_LOD, &[1]), "0.7 mm");
        assert_eq!(describe_field(OFF_DPI_X, &[0x90, 0x01, 0x20, 0x03]), "400,800");
        assert_eq!(describe_field(OFF_CORRECTIONS, &[2]), "angle-snap off, ripple on");
        assert_eq!(describe_field(OFF_ANGLE, &[0xFF]), "-1 deg");
        assert_eq!(field_label(OFF_DPI_X + 2, 2), "dpi-x[2]");
        assert_eq!(field_label(OFF_DPI_Y, 6), "dpi-y[1-3]");
        assert_eq!(field_label(OFF_SENSOR_MODES + 6, 1), "sensor-mode[8000 Hz]");
        assert_eq!(format_tenths(17), "1.7");
    }
}
