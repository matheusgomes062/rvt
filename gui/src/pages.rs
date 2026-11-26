//! What the pages share: the draft helpers and the names and values of settings in
//! words. Each page lives in its own `*_ui.rs` module and edits the draft only;
//! nothing is sent until "Aplicar".

use crate::app::App;
use crate::draft;
use crate::i18n::{Lang, S};
use crate::worker::Diff;
use rvt::buttons::RuleProblem;
use rvt::profile;

impl App {
    /// The draft as the mouse holds it now, to mark what the user changed.
    pub(crate) fn base(&self) -> Option<draft::Draft> {
        self.profile.as_ref().map(draft::Draft::from_profile)
    }

    pub(crate) fn commit_draft(&mut self, before: draft::Draft, after: draft::Draft) {
        if after != before {
            self.draft = Some(after);
            if !matches!(self.apply, crate::app::ApplyState::Running { .. }) {
                self.apply = crate::app::ApplyState::Idle;
            }
        }
    }
}

pub fn mode_name(lang: Lang, m: u8) -> String {
    let s = match m {
        0 => S::ModeOffice,
        1 => S::ModeBalanced,
        2 => S::ModeFirepower,
        3 => S::ModeHypercore,
        4 => S::ModeCompetitive,
        5 => S::ModeFrenzy,
        _ => return lang.fill(S::ModeUnknown, &[&m.to_string()]),
    };
    lang.tr(s).to_string()
}

/// The slot's physical button, translated from the core's name for it.
pub fn slot_name(lang: Lang, slot: usize) -> String {
    let s = match profile::button_slot_name(slot) {
        Some("left") => S::SlotLeft,
        Some("middle") => S::SlotMiddle,
        Some("right") => S::SlotRight,
        Some("DPI up") => S::SlotDpiUp,
        Some("DPI down") => S::SlotDpiDown,
        Some("forward") => S::SlotForward,
        Some("back") => S::SlotBack,
        Some("wheel up") => S::SlotWheelUp,
        Some("wheel down") => S::SlotWheelDown,
        Some("bottom button") => S::SlotBottom,
        Some(other) => return other.to_string(),
        None => S::SlotNone,
    };
    lang.tr(s).to_string()
}

/// A broken button rule, in words.
pub fn rule_text(lang: Lang, p: &RuleProblem) -> String {
    match *p {
        RuleProblem::NoLeftClick => lang.tr(S::RuleLeftClick).into(),
        RuleProblem::WheelFunctionOffWheel(_) => lang.tr(S::RuleWheelOff).into(),
        RuleProblem::WheelSlotNotWheel(_) => lang.tr(S::RuleWheelOnly).into(),
        RuleProblem::MacroNumberInvalid(_, i) => lang.fill(S::RuleMacroNumber, &[&(u16::from(i) + 1).to_string()]),
        RuleProblem::MacroMissing(_, i) => lang.fill(S::RuleMacroMissing, &[&(u16::from(i) + 1).to_string()]),
        RuleProblem::MacroEmpty(_, i) => lang.fill(S::RuleMacroEmpty, &[&(u16::from(i) + 1).to_string()]),
    }
}

fn on_off(lang: Lang, b: u8) -> String {
    lang.tr(if b != 0 { S::On } else { S::Off }).into()
}

/// Name, value on the mouse and value in the backup of one restore difference: one
/// row per setting. The byte shared by angle snapping and ripple control gives a
/// row for each half that differs.
pub fn describe_diff(lang: Lang, d: &Diff) -> Vec<(String, String, String)> {
    let o = d.offset;
    if o == profile::OFF_CORRECTIONS {
        let (old, new) = (d.old.first().copied().unwrap_or(0), d.new.first().copied().unwrap_or(0));
        return [(1u8, S::AngleSnap), (2u8, S::Ripple)]
            .into_iter()
            .filter(|&(bit, _)| old & bit != new & bit)
            .map(|(bit, name)| (lang.tr(name).to_string(), on_off(lang, old & bit), on_off(lang, new & bit)))
            .collect();
    }
    vec![(field_name(lang, o), show_value(lang, o, &d.old), show_value(lang, o, &d.new))]
}

/// The name of the setting stored at profile offset `o`.
pub fn field_name(lang: Lang, o: u16) -> String {
    use profile::*;
    match o {
        OFF_POLLING => lang.tr(S::Polling).into(),
        OFF_KEY_SCAN => lang.tr(S::KeyScan).into(),
        OFF_LOD => lang.tr(S::Lod).into(),
        OFF_MOTION_SYNC => lang.tr(S::MotionSync).into(),
        OFF_STAGES => lang.tr(S::FieldStages).into(),
        OFF_ACTIVE => lang.tr(S::FieldActive).into(),
        OFF_DEBOUNCE_PRESS => lang.tr(S::FieldDebouncePress).into(),
        OFF_DEBOUNCE_RELEASE => lang.tr(S::FieldDebounceRelease).into(),
        OFF_SLEEP => lang.tr(S::FieldSleep).into(),
        OFF_CORRECTIONS => format!("{} / {}", lang.tr(S::AngleSnap), lang.tr(S::Ripple)),
        OFF_ANGLE => lang.tr(S::SensorAngle).into(),
        OFF_GLASS => lang.tr(S::Glass).into(),
        OFF_RADIO => lang.tr(S::RfPower).into(),
        OFF_LOW_BATTERY => lang.tr(S::LowBattery).into(),
        x if (OFF_DPI_X..OFF_DPI_X + 14).contains(&x) => lang.fill(S::DpiXA11y, &[&((x - OFF_DPI_X) / 2 + 1).to_string()]),
        x if (OFF_DPI_Y..OFF_DPI_Y + 14).contains(&x) => lang.fill(S::DpiYA11y, &[&((x - OFF_DPI_Y) / 2 + 1).to_string()]),
        x if (OFF_SENSOR_MODES..OFF_SENSOR_MODES + 7).contains(&x) => {
            lang.fill(S::FieldSensorMode, &[&POLLING[usize::from(x - OFF_SENSOR_MODES)].1.to_string()])
        }
        x => lang.fill(S::FieldUnknown, &[&x.to_string()]),
    }
}

/// A stored value of the setting at offset `o`, as the window shows it.
fn show_value(lang: Lang, o: u16, b: &[u8]) -> String {
    use profile::*;
    let b0 = b.first().copied().unwrap_or(0);
    {
        match o {
            OFF_POLLING => polling_hz_from_code(b0).map_or_else(|| format!("{b0:#04x}"), |h| lang.fill(S::HzValue, &[&h.to_string()])),
            OFF_KEY_SCAN => key_scan_hz_from_code(b0).map_or_else(|| b0.to_string(), |h| lang.fill(S::HzValue, &[&h.to_string()])),
            OFF_LOD => lod_tenths(b0).map_or_else(|| b0.to_string(), |t| lang.fill(S::LodValue, &[&lang.tenths(i32::from(t))])),
            OFF_MOTION_SYNC | OFF_GLASS | OFF_LOW_BATTERY => on_off(lang, b0),
            OFF_STAGES if b0 == 0 => lang.tr(S::StagesOne).to_string(),
            OFF_STAGES => lang.fill(S::StagesValue, &[&(u16::from(b0) + 1).to_string()]),
            OFF_ACTIVE => lang.fill(S::Stage, &[&(u16::from(b0) + 1).to_string()]),
            OFF_DEBOUNCE_PRESS | OFF_DEBOUNCE_RELEASE => lang.fill(S::MsValue, &[&b0.to_string()]),
            OFF_SLEEP => lang.fill(S::MinValue, &[&b0.to_string()]),
            OFF_ANGLE => lang.fill(S::AngleValue, &[&(b0 as i8).to_string()]),
            OFF_RADIO => match b0 {
                0 => lang.tr(S::Adaptive).into(),
                1 => lang.tr(S::Maximum).into(),
                v => v.to_string(),
            },
            x if (OFF_SENSOR_MODES..OFF_SENSOR_MODES + 7).contains(&x) => mode_name(lang, b0),
            _ if b.len() == 2 => u16::from_le_bytes([b[0], b[1]]).to_string(),
            _ => b0.to_string(),
        }
    }
}

/// Days since 1970-01-01 to (year, month, day), proleptic Gregorian.
fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if m <= 2 { y + 1 } else { y }, m, d)
}

pub fn days_from_civil(y: i64, m: u32, d: u32) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y.rem_euclid(400);
    let mp = i64::from((m + 9) % 12);
    let doy = (153 * mp + 2) / 5 + i64::from(d) - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// "25/12/2026 09:30" in Portuguese, "2026-12-25 09:30" in English, local time.
pub fn format_date(lang: Lang, unix: u64, offset_min: i64) -> String {
    let secs = unix as i64 + offset_min * 60;
    let (y, m, d) = civil_from_days(secs.div_euclid(86_400));
    let sod = secs.rem_euclid(86_400);
    let (hh, mm) = (sod / 3600, (sod % 3600) / 60);
    match lang {
        Lang::Pt => format!("{d:02}/{m:02}/{y} {hh:02}:{mm:02}"),
        Lang::En => format!("{y}-{m:02}-{d:02} {hh:02}:{mm:02}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates() {
        assert_eq!(format_date(Lang::Pt, 1_700_000_000, 0), "14/11/2023 22:13");
        assert_eq!(format_date(Lang::En, 1_700_000_000, -180), "2023-11-14 19:13");
        assert_eq!(days_from_civil(1970, 1, 1), 0);
        assert_eq!(civil_from_days(days_from_civil(2026, 11, 25)), (2026, 11, 25));
    }

    fn lang_none() -> String {
        Lang::En.tr(S::SlotNone).to_string()
    }

    #[test]
    fn every_core_slot_name_is_translated() {
        for slot in 0..profile::BUTTON_SLOTS {
            if let Some(core) = profile::button_slot_name(slot) {
                // a known name never falls through to the core's English text
                assert_ne!(slot_name(Lang::Pt, slot), core, "slot {slot} untranslated");
                assert_ne!(slot_name(Lang::En, slot), lang_none(), "slot {slot}");
            } else {
                assert_eq!(slot_name(Lang::Pt, slot), "Sem botão conhecido");
            }
        }
    }

    #[test]
    fn diffs_read_naturally() {
        let row = |a: &str, b: &str, c: &str| (a.to_string(), b.to_string(), c.to_string());
        let d = Diff { offset: profile::OFF_LOD, old: vec![1], new: vec![6] };
        assert_eq!(describe_diff(Lang::Pt, &d), vec![row("Distância de levantamento", "0,7 mm", "1,2 mm")]);
        let d = Diff { offset: profile::OFF_DPI_X + 2, old: vec![0x20, 0x03], new: vec![0xE8, 0x03] };
        assert_eq!(describe_diff(Lang::En, &d), vec![row("Stage 2 X DPI", "800", "1000")]);
        let d = Diff { offset: profile::OFF_SENSOR_MODES + 6, old: vec![3], new: vec![5] };
        assert_eq!(describe_diff(Lang::En, &d)[0].0, "Sensor mode at 8000 Hz");
        // the shared corrections byte: one row per half that differs, each named
        let d = Diff { offset: profile::OFF_CORRECTIONS, old: vec![3], new: vec![1] };
        assert_eq!(describe_diff(Lang::Pt, &d), vec![row("Controle de ondulação", "Ligado", "Desligado")]);
        let d = Diff { offset: profile::OFF_CORRECTIONS, old: vec![0], new: vec![3] };
        assert_eq!(describe_diff(Lang::En, &d).len(), 2);
        assert_eq!(field_name(Lang::Pt, profile::OFF_SLEEP), "Repouso");
    }
}
