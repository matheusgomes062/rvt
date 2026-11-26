//! Pure: `set KEY=VALUE` parsing and planning, and restore planning.
//!
//! Parsing validates everything that can be checked without the device. Planning
//! takes the profile as read from the device and resolves what depends on it
//! (polling rate in effect, enabled stage count, active stage, corrections byte).

use crate::buttons::{self, Action, WheelDir};
use crate::error::Error;
use crate::macros::MacroState;
use crate::profile::{self, FieldWrite, Profile};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Setting {
    /// `button.NAME=ACTION`: the function of one of the ten buttons.
    Button { slot: usize, action: Action },
    Polling(u32),
    KeyScan(u32),
    /// Index into `profile::SENSOR_MODES`.
    SensorMode(u8),
    /// Active stage, 1-based.
    DpiStage(u8),
    DpiStages(u8),
    Dpi { stage: u8, x: u32, y: u32 },
    DpiList(Vec<u32>),
    /// Lift-off distance in mm, as typed.
    Lod(String),
    MotionSync(bool),
    AngleSnap(bool),
    Ripple(bool),
    Glass(bool),
    SensorAngle(i32),
    DebouncePress(u32),
    DebounceRelease(u32),
    Sleep(u32),
    /// True for maximum power.
    RfPower(bool),
    LowBatteryLight(bool),
}

impl Setting {
    /// The key as typed on the command line (`dpi.N` carries its stage).
    pub fn key(&self) -> String {
        match self {
            Setting::Button { slot, .. } => format!("button.{}", buttons::name_of_slot(*slot).unwrap_or("?")),
            Setting::Polling(_) => "polling".to_string(),
            Setting::KeyScan(_) => "key-scan".to_string(),
            Setting::SensorMode(_) => "sensor-mode".to_string(),
            Setting::DpiStage(_) => "dpi-stage".to_string(),
            Setting::DpiStages(_) => "dpi-stages".to_string(),
            Setting::Dpi { stage, .. } => format!("dpi.{stage}"),
            Setting::DpiList(_) => "dpi-list".to_string(),
            Setting::Lod(_) => "lod".to_string(),
            Setting::MotionSync(_) => "motion-sync".to_string(),
            Setting::AngleSnap(_) => "angle-snap".to_string(),
            Setting::Ripple(_) => "ripple".to_string(),
            Setting::Glass(_) => "glass".to_string(),
            Setting::SensorAngle(_) => "sensor-angle".to_string(),
            Setting::DebouncePress(_) => "debounce-press".to_string(),
            Setting::DebounceRelease(_) => "debounce-release".to_string(),
            Setting::Sleep(_) => "sleep".to_string(),
            Setting::RfPower(_) => "rf-power".to_string(),
            Setting::LowBatteryLight(_) => "low-battery-light".to_string(),
        }
    }
}

/// A key given twice in one command is contradictory input: each occurrence would
/// become its own device write. Reject it before the device is touched.
pub fn check_duplicates(settings: &[Setting]) -> Result<(), Error> {
    for (i, s) in settings.iter().enumerate() {
        let key = s.key();
        if settings[..i].iter().any(|earlier| earlier.key() == key) {
            return Err(invalid(format!("{key} is given more than once; give each setting once")));
        }
    }
    Ok(())
}

fn invalid(msg: impl Into<String>) -> Error {
    Error::Invalid(msg.into())
}

fn parse_num<T: std::str::FromStr>(key: &str, val: &str) -> Result<T, Error> {
    val.trim()
        .parse::<T>()
        .map_err(|_| invalid(format!("{key}: '{val}' is not a valid number")))
}

fn parse_onoff(key: &str, val: &str) -> Result<bool, Error> {
    match val.trim() {
        "on" => Ok(true),
        "off" => Ok(false),
        _ => Err(invalid(format!("{key}: '{val}' invalid, use on or off"))),
    }
}

/// Parse one `KEY=VALUE`. Value-only checks happen here, so a bad value is
/// reported before the device is touched.
pub fn parse_setting(arg: &str) -> Result<Setting, Error> {
    let Some((key, val)) = arg.split_once('=') else {
        return Err(invalid(format!("'{arg}' is not KEY=VALUE")));
    };
    let key = key.trim();
    let setting = match key {
        "polling" => Setting::Polling(parse_num(key, val)?),
        "key-scan" => Setting::KeyScan(parse_num(key, val)?),
        "sensor-mode" => Setting::SensorMode(profile::parse_sensor_mode(val)?),
        "dpi-stage" => Setting::DpiStage(parse_num(key, val)?),
        "dpi-stages" => Setting::DpiStages(parse_num(key, val)?),
        "dpi-list" => {
            let values = val
                .split(',')
                .map(|v| parse_num::<u32>(key, v))
                .collect::<Result<Vec<_>, _>>()?;
            Setting::DpiList(values)
        }
        "lod" => Setting::Lod(val.trim().to_string()),
        "motion-sync" => Setting::MotionSync(parse_onoff(key, val)?),
        "angle-snap" => Setting::AngleSnap(parse_onoff(key, val)?),
        "ripple" => Setting::Ripple(parse_onoff(key, val)?),
        "glass" => Setting::Glass(parse_onoff(key, val)?),
        "sensor-angle" => Setting::SensorAngle(parse_num(key, val)?),
        "debounce-press" => Setting::DebouncePress(parse_num(key, val)?),
        "debounce-release" => Setting::DebounceRelease(parse_num(key, val)?),
        "sleep" => Setting::Sleep(parse_num(key, val)?),
        "rf-power" => match val.trim() {
            "adaptive" => Setting::RfPower(false),
            "max" => Setting::RfPower(true),
            _ => return Err(invalid(format!("{key}: '{val}' invalid, use adaptive or max"))),
        },
        "low-battery-light" => Setting::LowBatteryLight(parse_onoff(key, val)?),
        k if k.starts_with("button.") => {
            let name = &k["button.".len()..];
            let slot = buttons::slot_of_name(name).ok_or_else(|| {
                invalid(format!(
                    "unknown button '{name}': use left, middle, right, dpi-up, dpi-down, forward, back, wheel-up, wheel-down or bottom"
                ))
            })?;
            Setting::Button { slot, action: buttons::parse_action(val)? }
        }
        k if k.starts_with("dpi.") => {
            let stage: u8 = parse_num(k, &k[4..])?;
            let parts: Vec<&str> = val.split(',').collect();
            let (x, y) = match parts.as_slice() {
                [v] => {
                    let v: u32 = parse_num(k, v)?;
                    (v, v)
                }
                [x, y] => (parse_num(k, x)?, parse_num(k, y)?),
                _ => return Err(invalid(format!("{k}: use V or X,Y"))),
            };
            Setting::Dpi { stage, x, y }
        }
        other => return Err(invalid(format!("unknown setting '{other}'"))),
    };
    validate_value(&setting)?;
    Ok(setting)
}

/// Checks that need no device state.
fn validate_value(s: &Setting) -> Result<(), Error> {
    match s {
        Setting::Button { slot, action } => action.encode(*slot).map(|_| ()),
        Setting::Polling(hz) => profile::encode_polling(*hz).map(|_| ()),
        Setting::KeyScan(hz) => profile::encode_key_scan(*hz).map(|_| ()),
        Setting::DpiStages(n) => profile::encode_dpi_stages(*n).map(|_| ()),
        Setting::Dpi { stage, x, y } => profile::encode_dpi(*stage, *x, *y).map(|_| ()),
        Setting::DpiList(v) => profile::encode_dpi_list(v).map(|_| ()),
        Setting::Lod(t) => profile::encode_lod(t).map(|_| ()),
        Setting::SensorAngle(d) => profile::encode_sensor_angle(*d).map(|_| ()),
        Setting::DebouncePress(ms) => profile::encode_debounce_press(*ms).map(|_| ()),
        Setting::DebounceRelease(ms) => profile::encode_debounce_release(*ms).map(|_| ()),
        Setting::Sleep(m) => profile::encode_sleep(*m).map(|_| ()),
        Setting::DpiStage(n) if *n < 1 || *n > profile::DPI_STAGES as u8 => Err(invalid(format!(
            "dpi-stage {n} invalid: use 1 to {}",
            profile::DPI_STAGES
        ))),
        _ => Ok(()),
    }
}

/// Polling first, then sensor mode, then the rest as given.
fn priority(s: &Setting) -> u8 {
    match s {
        Setting::Polling(_) => 0,
        Setting::SensorMode(_) => 1,
        _ => 2,
    }
}

/// Result of planning: writes in the order to send them, and notes for the user.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Plan {
    pub writes: Vec<FieldWrite>,
    pub notes: Vec<String>,
}

struct State {
    polling_index: Option<usize>,
    enabled: u8,
    active: u8,
    corrections: u8,
    buttons: [[u8; 4]; profile::BUTTON_SLOTS],
}

/// Turn settings into field writes, given the profile as it is on the device now.
/// A button that uses a macro cannot be planned without the mouse (the macro has to
/// exist): use `plan_with` for that.
pub fn plan(current: &Profile, settings: &[Setting]) -> Result<Plan, Error> {
    plan_with(current, settings, &mut |_| {
        Err(Error::Invalid("a macro button can only be planned with the macros read from the mouse".to_string()))
    })
}

/// `plan`, with `macro_state` to ask what state macro `n` (0..=11) is in. It is only
/// called for macros that a button of the profile would point at after the change.
pub fn plan_with(
    current: &Profile,
    settings: &[Setting],
    macro_state: &mut dyn FnMut(u8) -> Result<MacroState, Error>,
) -> Result<Plan, Error> {
    check_duplicates(settings)?;
    let mut ordered: Vec<&Setting> = settings.iter().collect();
    ordered.sort_by_key(|s| priority(s)); // stable: keeps the given order inside a class
    order_button_settings(&mut ordered);

    let mut st = State {
        polling_index: current.polling_index(),
        enabled: current.stages_enabled.clamp(1, profile::DPI_STAGES as u8),
        active: current.active_stage,
        corrections: current.corrections,
        buttons: current.buttons,
    };
    let mut plan = Plan::default();
    let mut any_button = false;

    for s in ordered {
        match s {
            Setting::Button { slot, action } => {
                let bytes = action.encode(*slot)?;
                st.buttons[*slot] = bytes;
                plan.writes.push(FieldWrite::new(4 * *slot as u16, bytes.to_vec()));
                any_button = true;
                if matches!(action, Action::WheelDir(WheelDir::Left | WheelDir::Right)) {
                    plan.notes.push(
                        "horizontal wheel functions are written as the vendor's tool does, but have not been tried on a mouse"
                            .to_string(),
                    );
                }
            }
            Setting::Polling(hz) => {
                plan.writes.push(profile::encode_polling(*hz)?);
                st.polling_index = profile::polling_index(*hz);
            }
            Setting::KeyScan(hz) => plan.writes.push(profile::encode_key_scan(*hz)?),
            Setting::SensorMode(mode) => {
                let Some(idx) = st.polling_index else {
                    return Err(invalid(
                        "sensor-mode: the polling rate stored in the profile is not a known one; set polling first",
                    ));
                };
                plan.writes.push(profile::encode_sensor_mode(idx, *mode)?);
            }
            Setting::DpiStage(n) => {
                plan.writes.push(profile::encode_active_stage(*n, st.enabled)?);
                st.active = n - 1;
            }
            Setting::DpiStages(n) => set_stage_count(&mut st, &mut plan, *n)?,
            Setting::Dpi { stage, x, y } => plan.writes.extend(profile::encode_dpi(*stage, *x, *y)?),
            Setting::DpiList(values) => {
                plan.writes.extend(profile::encode_dpi_list(values)?);
                set_stage_count(&mut st, &mut plan, values.len() as u8)?;
            }
            Setting::Lod(text) => plan.writes.push(profile::encode_lod(text)?),
            Setting::MotionSync(on) => plan.writes.push(profile::encode_motion_sync(*on)),
            Setting::AngleSnap(on) => {
                let w = profile::encode_corrections(st.corrections, Some(*on), None);
                st.corrections = w.bytes[0];
                plan.writes.push(w);
            }
            Setting::Ripple(on) => {
                let w = profile::encode_corrections(st.corrections, None, Some(*on));
                st.corrections = w.bytes[0];
                plan.writes.push(w);
            }
            Setting::Glass(on) => plan.writes.push(profile::encode_glass(*on)),
            Setting::SensorAngle(d) => plan.writes.push(profile::encode_sensor_angle(*d)?),
            Setting::DebouncePress(ms) => plan.writes.push(profile::encode_debounce_press(*ms)?),
            Setting::DebounceRelease(ms) => plan.writes.push(profile::encode_debounce_release(*ms)?),
            Setting::Sleep(m) => plan.writes.push(profile::encode_sleep(*m)?),
            Setting::RfPower(max) => plan.writes.push(profile::encode_radio_power(*max)),
            Setting::LowBatteryLight(on) => plan.writes.push(profile::encode_low_battery_light(*on)),
        }
    }
    if any_button {
        buttons::check_rules(&st.buttons, macro_state)?;
        check_left_click_steps(&current.buttons, &plan.writes)?;
    }
    Ok(plan)
}

/// The button settings keep the places they have among the other settings, but are put
/// in an order that never leaves the profile without a plain left click between two
/// writes: a button that becomes a left click is written before any button that stops
/// being one. If a later write failed, the firmware would save the state in between,
/// and the user would be left without a left click.
fn order_button_settings(ordered: &mut [&Setting]) {
    let positions: Vec<usize> = ordered
        .iter()
        .enumerate()
        .filter(|(_, s)| matches!(s, Setting::Button { .. }))
        .map(|(i, _)| i)
        .collect();
    let mut buttons_in_order: Vec<&Setting> = positions.iter().map(|&i| ordered[i]).collect();
    buttons_in_order.sort_by_key(|s| match s {
        Setting::Button { slot, action } => action.encode(*slot).map_or(1, buttons::left_click_order),
        _ => 1,
    });
    for (&at, setting) in positions.iter().zip(buttons_in_order) {
        ordered[at] = setting;
    }
}

/// Apply the button writes one at a time to a copy of the slots and require that a
/// plain left click that exists before the first write exists after every write.
pub fn check_left_click_steps(start: &[[u8; 4]; profile::BUTTON_SLOTS], writes: &[FieldWrite]) -> Result<(), Error> {
    let mut state = *start;
    let mut had = buttons::has_left_click(&state);
    for w in writes {
        let (offset, len) = (usize::from(w.offset), w.bytes.len());
        if len != 4 || offset % 4 != 0 || offset / 4 >= profile::BUTTON_SLOTS {
            continue;
        }
        state[offset / 4].copy_from_slice(&w.bytes);
        let now = buttons::has_left_click(&state);
        if had && !now {
            return Err(invalid(format!(
                "the write of button {} would leave the profile without a plain left click for a moment; nothing was sent",
                buttons::name_of_slot(offset / 4).unwrap_or("?")
            )));
        }
        had = now;
    }
    Ok(())
}

/// Change the enabled stage count to `count`, keeping the active stage inside it.
///
/// The device must never hold an active stage beyond the enabled count, not even
/// between two writes: if the second write failed, the firmware would save that
/// state. When shrinking, the active stage is moved first: the last enabled stage of
/// the new count is also valid under the old, larger count. When growing, the count
/// is written first so the moved stage is valid under the new count.
fn set_stage_count(st: &mut State, plan: &mut Plan, count: u8) -> Result<(), Error> {
    let count_write = profile::encode_dpi_stages(count)?;
    let shrinking = count < st.enabled;
    let needs_move = st.active >= count;
    if needs_move && shrinking {
        move_active_to_last(st, plan, count)?;
        plan.writes.push(count_write);
        st.enabled = count;
    } else {
        plan.writes.push(count_write);
        st.enabled = count;
        if needs_move {
            move_active_to_last(st, plan, count)?;
        }
    }
    Ok(())
}

/// Move the active stage to the last enabled stage (`count`, 1-based) and say so.
fn move_active_to_last(st: &mut State, plan: &mut Plan, count: u8) -> Result<(), Error> {
    plan.writes.push(profile::encode_active_stage(count, count)?);
    plan.notes.push(format!(
        "active DPI stage {} is beyond the {count} enabled stage(s); moved to stage {count}",
        st.active + 1
    ));
    st.active = count - 1;
    Ok(())
}

/// Settings found in a backup that differ from the device: one write per field.
/// Only settings are considered: never button slots, name or checksum.
pub fn plan_restore(current_block: &[u8], backup_block: &[u8]) -> Result<Plan, Error> {
    if current_block.len() != profile::SIZE || backup_block.len() != profile::SIZE {
        return Err(invalid("restore needs two 1024-byte profile blocks"));
    }
    let backup = Profile::decode(backup_block)?;
    if backup.active_stage >= backup.stages_enabled {
        return Err(invalid(format!(
            "backup is inconsistent: active DPI stage {} but only {} enabled",
            backup.active_stage + 1,
            backup.stages_enabled
        )));
    }
    let mut plan = Plan::default();
    for (offset, len) in profile::restore_fields() {
        let (a, b) = (usize::from(offset), usize::from(offset) + len);
        if current_block[a..b] != backup_block[a..b] {
            profile::validate_raw(offset, &backup_block[a..b])?;
            plan.writes.push(FieldWrite::new(offset, backup_block[a..b].to_vec()));
        }
    }
    // Never leave the active stage beyond the enabled count between two writes. The
    // backup's active stage is below its own count, so when the count shrinks it is
    // valid under the old count too and goes first. When the count grows, the count
    // goes first (the field list already has it that way).
    let current_enabled = Profile::decode(current_block)?.stages_enabled;
    if backup.stages_enabled < current_enabled {
        let stages = plan.writes.iter().position(|w| w.offset == profile::OFF_STAGES);
        let active = plan.writes.iter().position(|w| w.offset == profile::OFF_ACTIVE);
        if let (Some(s), Some(a)) = (stages, active) {
            if a > s {
                let w = plan.writes.remove(a);
                plan.writes.insert(s, w);
            }
        }
    }
    Ok(plan)
}

#[cfg(test)]
mod tests {
    use super::*;

    const FIXTURE: &[u8] = include_bytes!("../tests/fixtures/vt7max_profile0.bin");

    fn fixture() -> Profile {
        Profile::decode(FIXTURE).unwrap()
    }

    fn set(args: &[&str]) -> Result<Plan, Error> {
        let settings: Vec<Setting> = args
            .iter()
            .map(|a| parse_setting(a))
            .collect::<Result<_, _>>()?;
        plan(&fixture(), &settings)
    }

    #[test]
    fn parse_each_key() {
        assert_eq!(parse_setting("polling=1000").unwrap(), Setting::Polling(1000));
        assert_eq!(parse_setting("key-scan=2000").unwrap(), Setting::KeyScan(2000));
        assert_eq!(parse_setting("sensor-mode=frenzy").unwrap(), Setting::SensorMode(5));
        assert_eq!(parse_setting("dpi-stage=3").unwrap(), Setting::DpiStage(3));
        assert_eq!(parse_setting("dpi-stages=3").unwrap(), Setting::DpiStages(3));
        assert_eq!(
            parse_setting("dpi.2=800").unwrap(),
            Setting::Dpi { stage: 2, x: 800, y: 800 }
        );
        assert_eq!(
            parse_setting("dpi.7=800,1600").unwrap(),
            Setting::Dpi { stage: 7, x: 800, y: 1600 }
        );
        assert_eq!(
            parse_setting("dpi-list=400,800").unwrap(),
            Setting::DpiList(vec![400, 800])
        );
        assert_eq!(parse_setting("lod=1.2").unwrap(), Setting::Lod("1.2".into()));
        assert_eq!(parse_setting("motion-sync=off").unwrap(), Setting::MotionSync(false));
        assert_eq!(parse_setting("angle-snap=on").unwrap(), Setting::AngleSnap(true));
        assert_eq!(parse_setting("ripple=off").unwrap(), Setting::Ripple(false));
        assert_eq!(parse_setting("glass=on").unwrap(), Setting::Glass(true));
        assert_eq!(parse_setting("sensor-angle=-30").unwrap(), Setting::SensorAngle(-30));
        assert_eq!(parse_setting("debounce-press=2").unwrap(), Setting::DebouncePress(2));
        assert_eq!(parse_setting("debounce-release=32").unwrap(), Setting::DebounceRelease(32));
        assert_eq!(parse_setting("sleep=10").unwrap(), Setting::Sleep(10));
        assert_eq!(parse_setting("rf-power=max").unwrap(), Setting::RfPower(true));
        assert_eq!(parse_setting("rf-power=adaptive").unwrap(), Setting::RfPower(false));
        assert_eq!(parse_setting("low-battery-light=off").unwrap(), Setting::LowBatteryLight(false));
    }

    #[test]
    fn parse_rejects() {
        for bad in [
            "polling", "polling=abc", "polling=100", "key-scan=500", "dpi.0=800", "dpi.8=800",
            "dpi.1=425", "dpi.1=800,900,1000", "dpi-list=", "dpi-list=800,425", "lod=0.6",
            "lod=0.75", "lod=1.8", "motion-sync=maybe", "sensor-angle=31", "debounce-press=17",
            "debounce-release=33", "sleep=1", "sleep=121", "rf-power=high", "colour=red",
            "dpi-stages=0", "dpi-stages=8", "dpi-stage=0", "sensor-mode=turbo", "sleep=-5",
            "lod=26.3", "lod=27.0", "lod=27.3", "lod=30", "lod=51.9", "lod=99.9",
        ] {
            assert!(parse_setting(bad).is_err(), "{bad} should be rejected");
        }
    }

    #[test]
    fn polling_is_applied_before_sensor_mode() {
        // Given in the wrong order on purpose. At 1000 Hz (index 3) firepower (2) is allowed.
        let p = set(&["sensor-mode=firepower", "polling=1000"]).unwrap();
        assert_eq!(p.writes[0], profile::encode_polling(1000).unwrap());
        assert_eq!(p.writes[1], FieldWrite::new(profile::OFF_SENSOR_MODES + 3, vec![2]));
    }

    #[test]
    fn sensor_mode_uses_polling_in_effect() {
        // fixture runs at 8000 Hz: slot 6
        let p = set(&["sensor-mode=frenzy"]).unwrap();
        assert_eq!(p.writes, vec![FieldWrite::new(738, vec![5])]);
        // office is not offered at 8000 Hz
        assert!(set(&["sensor-mode=office"]).is_err());
        // but is after switching to 500 Hz
        let p = set(&["polling=500", "sensor-mode=office"]).unwrap();
        assert_eq!(p.writes[1], FieldWrite::new(734, vec![0]));
    }

    #[test]
    fn rest_keeps_given_order() {
        let p = set(&["sleep=10", "glass=on", "polling=500"]).unwrap();
        let offsets: Vec<u16> = p.writes.iter().map(|w| w.offset).collect();
        assert_eq!(offsets, vec![640, 706, 709]);
    }

    #[test]
    fn dpi_stage_checks_enabled_count() {
        assert!(set(&["dpi-stage=7"]).is_ok());
        let err = set(&["dpi-stages=3", "dpi-stage=4"]).unwrap_err();
        assert!(matches!(err, Error::Invalid(_)));
        let p = set(&["dpi-stages=5", "dpi-stage=5"]).unwrap();
        assert_eq!(p.writes[1], FieldWrite::new(664, vec![4]));
    }

    #[test]
    fn dpi_stages_moves_active_stage() {
        // fixture: active index 4 (stage 5). Shrinking to 3 stages pushes it to stage 3.
        let p = set(&["dpi-stages=3"]).unwrap();
        // shrinking: the active stage moves first, then the count
        assert_eq!(
            p.writes,
            vec![FieldWrite::new(664, vec![2]), FieldWrite::new(662, vec![2])]
        );
        assert_eq!(p.notes.len(), 1);
        assert!(p.notes[0].contains("moved to stage 3"));
        // no move when it still fits
        let p = set(&["dpi-stages=6"]).unwrap();
        assert_eq!(p.writes, vec![FieldWrite::new(662, vec![5])]);
        assert!(p.notes.is_empty());
    }

    #[test]
    fn dpi_list_sets_count() {
        let p = set(&["dpi-list=800,1600"]).unwrap();
        assert_eq!(p.writes[0].offset, 648);
        assert_eq!(p.writes[1].offset, 712);
        assert_eq!(p.writes[2], FieldWrite::new(664, vec![1]));
        assert_eq!(p.writes[3], FieldWrite::new(662, vec![1]));
        assert_eq!(p.notes.len(), 1);
        // single value: count 1, active moved to stage 1
        let p = set(&["dpi-list=800"]).unwrap();
        assert_eq!(p.writes[2], FieldWrite::new(664, vec![0]));
        assert_eq!(p.writes[3], FieldWrite::new(662, vec![0]));
    }

    /// Apply writes one at a time to a copy of the block and check, after every
    /// single write, that the active stage is inside the enabled count.
    fn assert_never_inconsistent(start: &[u8], writes: &[FieldWrite]) -> Vec<u8> {
        let mut block = start.to_vec();
        for w in writes {
            let a = usize::from(w.offset);
            block[a..a + w.bytes.len()].copy_from_slice(&w.bytes);
            let p = Profile::decode(&block).unwrap();
            assert!(
                p.active_stage < p.stages_enabled,
                "after writing {w:?}: active index {} with {} enabled",
                p.active_stage,
                p.stages_enabled
            );
        }
        block
    }

    #[test]
    fn stage_count_changes_never_leave_active_beyond_enabled() {
        // fixture: 7 enabled, active index 4
        for args in [
            &["dpi-stages=3"][..],
            &["dpi-stages=1"],
            &["dpi-stages=5"],
            &["dpi-list=800,1600"],
            &["dpi-list=800"],
            &["dpi-stages=2", "dpi-stage=1"],
        ] {
            let p = set(args).unwrap();
            assert_never_inconsistent(FIXTURE, &p.writes);
        }
        // growing from a small count keeps count first
        let mut small = FIXTURE.to_vec();
        small[662] = 2; // 3 enabled
        small[664] = 2; // active stage 3
        let current = Profile::decode(&small).unwrap();
        let p = plan(&current, &[parse_setting("dpi-stages=6").unwrap()]).unwrap();
        assert_eq!(p.writes, vec![FieldWrite::new(662, vec![5])]);
    }

    #[test]
    fn shrinking_moves_active_first_growing_from_inconsistent_writes_count_first() {
        // a profile that is already inconsistent: 3 enabled, active index 5
        let mut bad = FIXTURE.to_vec();
        bad[662] = 2;
        bad[664] = 5;
        let current = Profile::decode(&bad).unwrap();
        // growing to 7 makes index 5 valid: no move needed
        let p = plan(&current, &[parse_setting("dpi-stages=7").unwrap()]).unwrap();
        assert_eq!(p.writes, vec![FieldWrite::new(662, vec![6])]);
        // growing to 5 still leaves index 5 outside: count first, then the move
        let p = plan(&current, &[parse_setting("dpi-stages=5").unwrap()]).unwrap();
        assert_eq!(p.writes, vec![FieldWrite::new(662, vec![4]), FieldWrite::new(664, vec![4])]);
    }

    #[test]
    fn repeated_key_is_rejected() {
        for args in [
            &["polling=1000", "polling=2000"][..],
            &["sleep=10", "sleep=50"],
            &["dpi.2=800", "dpi.2=900"],
            &["glass=on", "glass=on"],
            &["dpi-list=400", "dpi-list=800"],
        ] {
            let settings: Vec<Setting> = args.iter().map(|a| parse_setting(a).unwrap()).collect();
            let err = check_duplicates(&settings).unwrap_err();
            assert_eq!(err.exit_code(), 1);
            assert!(err.to_string().contains("more than once"), "{err}");
            assert!(plan(&fixture(), &settings).is_err(), "plan must refuse too: {args:?}");
        }
        // different stages and different keys are fine
        let ok: Vec<Setting> = ["dpi.1=800", "dpi.2=900", "angle-snap=off", "ripple=off", "dpi-stage=2"]
            .iter()
            .map(|a| parse_setting(a).unwrap())
            .collect();
        assert!(check_duplicates(&ok).is_ok());
    }

    #[test]
    fn dpi_stage_writes_both_axes() {
        let p = set(&["dpi.3=1000,2000"]).unwrap();
        assert_eq!(p.writes[0], FieldWrite::new(652, vec![0xE8, 0x03]));
        assert_eq!(p.writes[1], FieldWrite::new(716, vec![0xD0, 0x07]));
    }

    #[test]
    fn corrections_keep_the_other_bit() {
        // fixture byte is 3 (both on)
        let p = set(&["angle-snap=off"]).unwrap();
        assert_eq!(p.writes, vec![FieldWrite::new(707, vec![2])]);
        let p = set(&["ripple=off"]).unwrap();
        assert_eq!(p.writes, vec![FieldWrite::new(707, vec![1])]);
        // both in one command build on each other
        let p = set(&["angle-snap=off", "ripple=off"]).unwrap();
        assert_eq!(p.writes[1], FieldWrite::new(707, vec![0]));
    }

    #[test]
    fn restore_plan_finds_differences_only() {
        let mut changed = FIXTURE.to_vec();
        changed[640] = 0x82; // polling 4000
        changed[650] = 0x84; // stage 2 X = 900
        changed[0] = 0x07; // a button slot: must be ignored
        changed[1004] = b'X'; // name: must be ignored
        let plan = plan_restore(FIXTURE, &changed).unwrap();
        let offsets: Vec<u16> = plan.writes.iter().map(|w| w.offset).collect();
        assert_eq!(offsets, vec![640, 650]);
        assert_eq!(plan.writes[1].bytes, vec![0x84, 0x03]);
        assert!(plan_restore(FIXTURE, FIXTURE).unwrap().writes.is_empty());
    }

    #[test]
    fn restore_shrinking_count_writes_active_first() {
        // backup: 3 enabled, active stage 2 (index 1); device: 7 enabled, active index 4
        let mut backup = FIXTURE.to_vec();
        backup[662] = 2;
        backup[664] = 1;
        let plan = plan_restore(FIXTURE, &backup).unwrap();
        let offsets: Vec<u16> = plan.writes.iter().map(|w| w.offset).collect();
        assert_eq!(offsets, vec![664, 662]);
        assert_never_inconsistent(FIXTURE, &plan.writes);
        // growing: count first (device 3 enabled, active index 1; backup 7 enabled, active index 6)
        let mut small = FIXTURE.to_vec();
        small[662] = 2;
        small[664] = 1;
        let mut big = FIXTURE.to_vec();
        big[664] = 6;
        let plan = plan_restore(&small, &big).unwrap();
        let offsets: Vec<u16> = plan.writes.iter().map(|w| w.offset).collect();
        assert_eq!(offsets, vec![662, 664]);
        assert_never_inconsistent(&small, &plan.writes);
    }

    #[test]
    fn restore_rejects_a_sensor_mode_the_set_path_rejects() {
        // slot 738 is the 8000 Hz slot: office (0) is not offered there
        let mut bad = FIXTURE.to_vec();
        bad[738] = 0;
        let err = plan_restore(FIXTURE, &bad).unwrap_err();
        assert!(err.to_string().contains("8000 Hz"), "{err}");
        assert!(set(&["sensor-mode=office"]).is_err());
        // a mode that is offered there is accepted
        let mut good = FIXTURE.to_vec();
        good[738] = 5;
        assert_eq!(plan_restore(FIXTURE, &good).unwrap().writes, vec![FieldWrite::new(738, vec![5])]);
    }

    // ---- buttons ----

    #[test]
    fn button_settings_parse_and_name_their_slot() {
        let s = parse_setting("button.left=left").unwrap();
        assert_eq!(s, Setting::Button { slot: 0, action: Action::Mouse(1) });
        assert_eq!(s.key(), "button.left");
        for (name, slot) in [
            ("left", 0), ("middle", 1), ("right", 2), ("dpi-up", 3), ("dpi-down", 4), ("forward", 5),
            ("back", 6), ("wheel-up", 9), ("wheel-down", 10), ("bottom", 13),
        ] {
            match parse_setting(&format!("button.{name}=disabled")).unwrap() {
                Setting::Button { slot: got, .. } => assert_eq!(got, slot, "{name}"),
                other => panic!("{other:?}"),
            }
        }
        assert_eq!(
            parse_setting("button.back=combo:ctrl+c").unwrap(),
            Setting::Button { slot: 6, action: Action::Combo { mods: 1, k1: 6, k2: 0 } }
        );
        for bad in [
            "button.thumb=left", "button.=left", "button.left=", "button.left=leftt", "button.back=wheel-up",
            "button.left=wheel-left", "button.forward=macro:13", "button.forward=key:nosuch", "button.left",
        ] {
            assert!(parse_setting(bad).is_err(), "{bad} should be rejected");
        }
    }

    #[test]
    fn button_plan_writes_the_four_bytes_of_the_slot() {
        let p = set(&["button.forward=key:a"]).unwrap();
        assert_eq!(p.writes, vec![FieldWrite::new(20, vec![0x00, 0x00, 0x04, 0x00])]);
        let p = set(&["button.bottom=media:volume-up", "button.back=combo:ctrl+c"]).unwrap();
        assert_eq!(p.writes[0], FieldWrite::new(52, vec![0x04, 0x00, 0x00, 0xE9]));
        assert_eq!(p.writes[1], FieldWrite::new(24, vec![0x02, 0x06, 0x01, 0x00]));
        let p = set(&["button.wheel-up=wheel-down", "button.wheel-down=wheel-up"]).unwrap();
        assert_eq!(p.writes[0], FieldWrite::new(36, vec![0x0B, 0xFF, 0x01, 0xFF]));
        assert_eq!(p.writes[1], FieldWrite::new(40, vec![0x0B, 0xFF, 0x01, 0xFF]));
        // default writes the explicit default of that slot
        let p = set(&["button.wheel-up=default", "button.bottom=default", "button.dpi-up=default"]).unwrap();
        assert_eq!(p.writes[0].bytes, vec![0x0B, 0xFF, 0x00, 0xFF]);
        assert_eq!(p.writes[1].bytes, vec![0x0A, 0x00, 0x00, 0x00]);
        assert_eq!(p.writes[2].bytes, vec![0x08, 0x00, 0x05, 0x00]);
        // all of it can be mixed with the ordinary settings, which come in their usual order
        let p = set(&["button.forward=disabled", "sleep=10", "polling=1000"]).unwrap();
        let offsets: Vec<u16> = p.writes.iter().map(|w| w.offset).collect();
        assert_eq!(offsets, vec![640, 20, 706]);
        // horizontal wheel carries a note
        let p = set(&["button.wheel-up=wheel-left"]).unwrap();
        assert_eq!(p.writes[0].bytes, vec![0x0C, 0xFF, 0x01, 0xFF]);
        assert_eq!(p.notes.len(), 1);
    }

    #[test]
    fn button_rules_are_checked_against_the_profile_after_the_change() {
        // the left button alone gives up its left click: refused
        let e = set(&["button.left=key:a"]).unwrap_err();
        assert!(e.to_string().contains("left click"), "{e}");
        // but another button takes it over in the same call: fine, in either order
        assert!(set(&["button.left=key:a", "button.forward=left"]).is_ok());
        assert!(set(&["button.forward=left", "button.left=key:a"]).is_ok());
        // taking away the left click that a remapped button carries
        let mut moved = FIXTURE.to_vec();
        moved[20..24].copy_from_slice(&[3, 0, 1, 0]); // forward = left
        moved[0..4].copy_from_slice(&[0, 0, 4, 0]); // left button = key a
        let cur = Profile::decode(&moved).unwrap();
        let st = |a: &str| vec![parse_setting(a).unwrap()];
        assert!(plan(&cur, &st("button.forward=forward")).is_err());
        assert!(plan(&cur, &st("button.left=left")).is_ok());
        // wheel rules
        assert!(set(&["button.wheel-up=key:a"]).is_err());
        assert!(set(&["button.wheel-down=disabled"]).is_err());
        assert!(set(&["button.wheel-down=macro:1"]).is_err());
        assert!(set(&["button.wheel-up=default"]).is_ok());
        // a profile that is fine but unrelated to the buttons is not held up by the rules
        let mut no_left = FIXTURE.to_vec();
        no_left[0..4].copy_from_slice(&[0, 0, 4, 0]);
        let cur = Profile::decode(&no_left).unwrap();
        assert!(plan(&cur, &st("sleep=10")).is_ok());
    }

    /// Apply the planned button writes one by one and require a plain left click after
    /// every single write (the factory profile has one).
    fn assert_left_click_after_every_write(start: &Profile, writes: &[FieldWrite]) {
        let mut state = start.buttons;
        assert!(buttons::has_left_click(&state));
        for w in writes {
            let off = usize::from(w.offset);
            if off < 64 {
                state[off / 4].copy_from_slice(&w.bytes);
                assert!(buttons::has_left_click(&state), "no left click after {w:?}");
            }
        }
    }

    #[test]
    fn a_handover_of_the_left_click_never_leaves_the_profile_without_one() {
        for args in [
            // a swap, in both typed orders
            &["button.left=right", "button.right=left"][..],
            &["button.right=left", "button.left=right"],
            // the left button gives it up, another takes it, in both typed orders
            &["button.left=key:a", "button.forward=left"],
            &["button.forward=left", "button.left=key:a"],
            // with unrelated settings in between
            &["button.left=key:a", "sleep=10", "button.back=left", "glass=on"],
        ] {
            let p = set(args).unwrap();
            assert_left_click_after_every_write(&fixture(), &p.writes);
            // and the plan's own check says the same
            assert!(check_left_click_steps(&fixture().buttons, &p.writes).is_ok());
        }
        // the gaining write comes first
        let p = set(&["button.left=key:a", "button.forward=left"]).unwrap();
        assert_eq!(p.writes[0], FieldWrite::new(20, vec![0x03, 0x00, 0x01, 0x00]));
        assert_eq!(p.writes[1], FieldWrite::new(0, vec![0x00, 0x00, 0x04, 0x00]));
        // other settings keep their places, the buttons theirs among them
        let p = set(&["button.left=key:a", "sleep=10", "button.back=left", "glass=on"]).unwrap();
        let offsets: Vec<u16> = p.writes.iter().map(|w| w.offset).collect();
        assert_eq!(offsets, vec![24, 706, 0, 709], "button, sleep, button, glass: buttons swap among their own places");
        // buttons that do not touch the left click keep the typed order
        let p = set(&["button.forward=disabled", "button.back=key:b", "button.middle=disabled"]).unwrap();
        let offsets: Vec<u16> = p.writes.iter().map(|w| w.offset).collect();
        assert_eq!(offsets, vec![20, 24, 4]);
    }

    #[test]
    fn the_step_check_catches_a_bad_order() {
        let bad = vec![
            FieldWrite::new(0, vec![0x03, 0x00, 0x02, 0x00]),
            FieldWrite::new(8, vec![0x03, 0x00, 0x01, 0x00]),
        ];
        let e = check_left_click_steps(&fixture().buttons, &bad).unwrap_err();
        assert!(e.to_string().contains("left click"), "{e}");
        let good: Vec<FieldWrite> = bad.into_iter().rev().collect();
        assert!(check_left_click_steps(&fixture().buttons, &good).is_ok());
        // a profile that has no left click to begin with is not held up
        let mut none = fixture().buttons;
        none[0] = [0, 0, 4, 0];
        assert!(check_left_click_steps(&none, &good).is_ok());
    }

    #[test]
    fn button_macro_needs_the_macro_to_exist_and_have_events() {
        let settings = vec![parse_setting("button.forward=macro:3").unwrap()];
        // the plain planner cannot know
        assert!(plan(&fixture(), &settings).is_err());
        let mut asked = Vec::new();
        let p = plan_with(&fixture(), &settings, &mut |i| {
            asked.push(i);
            Ok(MacroState::Ready)
        })
        .unwrap();
        assert_eq!(asked, vec![2]);
        assert_eq!(p.writes, vec![FieldWrite::new(20, vec![0x05, 0x00, 0x02, 0x00])]);
        for (state, word) in [(MacroState::Missing, "does not exist"), (MacroState::Empty, "no events")] {
            let e = plan_with(&fixture(), &settings, &mut |_| Ok(state)).unwrap_err();
            assert!(e.to_string().contains(word), "{e}");
        }
        // other settings never ask about macros
        let other = vec![parse_setting("sleep=10").unwrap()];
        assert!(plan_with(&fixture(), &other, &mut |_| panic!("no macro read needed")).is_ok());
    }

    #[test]
    fn button_given_twice_is_refused() {
        let s: Vec<Setting> = ["button.left=left", "button.left=right"].iter().map(|a| parse_setting(a).unwrap()).collect();
        let e = check_duplicates(&s).unwrap_err();
        assert!(e.to_string().contains("button.left is given more than once"), "{e}");
        let s: Vec<Setting> = ["button.left=left", "button.right=right"].iter().map(|a| parse_setting(a).unwrap()).collect();
        assert!(check_duplicates(&s).is_ok());
    }

    #[test]
    fn restore_rejects_bad_values() {
        let mut bad = FIXTURE.to_vec();
        bad[640] = 0x55;
        assert!(plan_restore(FIXTURE, &bad).is_err());
        let mut bad = FIXTURE.to_vec();
        bad[664] = 7; // active beyond enabled
        assert!(plan_restore(FIXTURE, &bad).is_err());
        assert!(plan_restore(FIXTURE, &FIXTURE[..10]).is_err());
    }
}
