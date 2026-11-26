//! The settings the user is editing, and their conversion into the core's
//! `Setting` values by comparison with the profile last read from the mouse.
//! Nothing here talks to the mouse.

use rvt::buttons::{self, Action, RuleProblem, WRITABLE_SLOTS};
use rvt::macros::MacroState;
use rvt::profile::{self, Profile, RadioPower};
use rvt::settings::Setting;

pub const DPI_MIN: u32 = 50;
pub const DPI_MAX: u32 = 30000;
pub const DPI_STEP: u32 = 50;
pub const MAX_STAGES: usize = profile::DPI_STAGES;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Draft {
    pub polling_hz: Option<u32>,
    pub key_scan_hz: Option<u32>,
    /// Sensor mode for the polling rate in `polling_hz`.
    pub sensor_mode: Option<u8>,
    /// Enabled stages, X and Y.
    pub stages: Vec<(u32, u32)>,
    /// Active stage, 0-based.
    pub active: usize,
    pub separate_xy: bool,
    pub lod_tenths: Option<u8>,
    pub motion_sync: bool,
    pub angle_snap: bool,
    pub ripple: bool,
    pub glass: bool,
    pub sensor_angle: i32,
    pub debounce_press: u32,
    pub debounce_release: u32,
    pub sleep_min: u32,
    pub low_battery_light: bool,
    /// `None` when the mouse holds an unknown value and the user has not chosen.
    pub rf_max: Option<bool>,
    /// The function of each of the 16 button slots; only the ten writable ones change.
    pub buttons: [Action; profile::BUTTON_SLOTS],
}

fn valid_dpi(v: u32) -> bool {
    (DPI_MIN..=DPI_MAX).contains(&v) && v.is_multiple_of(DPI_STEP)
}

/// Round to the nearest valid DPI.
pub fn snap_dpi(v: f64) -> u32 {
    let v = (v / f64::from(DPI_STEP)).round() * f64::from(DPI_STEP);
    (v.max(0.0) as u32).clamp(DPI_MIN, DPI_MAX)
}

fn enabled_count(p: &Profile) -> usize {
    usize::from(p.stages_enabled).clamp(1, MAX_STAGES)
}

impl Draft {
    pub fn from_profile(p: &Profile) -> Draft {
        let n = enabled_count(p);
        let stages: Vec<(u32, u32)> = (0..n).map(|i| (u32::from(p.dpi_x[i]), u32::from(p.dpi_y[i]))).collect();
        Draft {
            polling_hz: p.polling_hz,
            key_scan_hz: p.key_scan_hz,
            sensor_mode: p.sensor_mode_in_effect(),
            separate_xy: stages.iter().any(|&(x, y)| x != y),
            active: usize::from(p.active_stage).min(n - 1),
            stages,
            lod_tenths: p.lod_tenths(),
            motion_sync: p.motion_sync,
            angle_snap: p.angle_snapping,
            ripple: p.ripple,
            glass: p.glass,
            sensor_angle: i32::from(p.sensor_angle),
            debounce_press: u32::from(p.debounce_press_ms),
            debounce_release: u32::from(p.debounce_release_ms),
            sleep_min: u32::from(p.sleep_minutes),
            low_battery_light: p.low_battery_light,
            rf_max: match p.radio_power {
                RadioPower::Adaptive => Some(false),
                RadioPower::Maximum => Some(true),
                RadioPower::Unknown(_) => None,
            },
            buttons: p.buttons.map(Action::decode),
        }
    }

    /// Whether slot `slot` would hold its factory function.
    pub fn button_is_default(&self, slot: usize) -> bool {
        is_default(slot, self.buttons[slot])
    }

    /// Change the polling rate. The sensor mode shown becomes the one the mouse
    /// stores for the new rate.
    pub fn set_polling(&mut self, hz: u32, p: &Profile) {
        self.polling_hz = Some(hz);
        self.sensor_mode = profile::polling_index(hz).map(|i| p.sensor_modes[i]);
    }

    /// Add a stage at the end. It takes the value the mouse keeps in that slot when
    /// that value is valid, so re-adding a removed stage writes nothing.
    pub fn add_stage(&mut self, p: &Profile) {
        let i = self.stages.len();
        if i >= MAX_STAGES {
            return;
        }
        let stored = (u32::from(p.dpi_x[i]), u32::from(p.dpi_y[i]));
        let value = if valid_dpi(stored.0) && valid_dpi(stored.1) && (self.separate_xy || stored.0 == stored.1) {
            stored
        } else {
            let (lx, ly) = self.stages.last().copied().unwrap_or((800, 800));
            (snap_dpi(f64::from(lx) * 2.0), snap_dpi(f64::from(ly) * 2.0))
        };
        self.stages.push(value);
    }

    /// Remove stage `i` (0-based). Later stages move up; the active stage follows its
    /// own stage, or the one that takes its place.
    pub fn remove_stage(&mut self, i: usize) {
        if self.stages.len() <= 1 || i >= self.stages.len() {
            return;
        }
        self.stages.remove(i);
        if self.active > i {
            self.active -= 1;
        }
        self.active = self.active.min(self.stages.len() - 1);
    }

    pub fn set_separate_xy(&mut self, on: bool) {
        self.separate_xy = on;
        if !on {
            for s in &mut self.stages {
                s.1 = s.0;
            }
        }
    }

    /// Set X (and Y too unless the axes are separate).
    pub fn set_dpi_x(&mut self, i: usize, v: u32) {
        if let Some(s) = self.stages.get_mut(i) {
            s.0 = v;
            if !self.separate_xy {
                s.1 = v;
            }
        }
    }

    pub fn set_dpi_y(&mut self, i: usize, v: u32) {
        if let Some(s) = self.stages.get_mut(i) {
            s.1 = v;
        }
    }
}

/// The settings that turn `p` into `d`, in a stable order. Empty when nothing changed.
pub fn to_settings(p: &Profile, d: &Draft) -> Vec<Setting> {
    let mut out = Vec::new();
    if let Some(hz) = d.polling_hz {
        if Some(hz) != p.polling_hz {
            out.push(Setting::Polling(hz));
        }
    }
    if let Some(hz) = d.key_scan_hz {
        if Some(hz) != p.key_scan_hz {
            out.push(Setting::KeyScan(hz));
        }
    }
    // The mode is stored per polling rate: compare with the slot of the draft's rate.
    if let (Some(mode), Some(i)) = (d.sensor_mode, d.polling_hz.and_then(profile::polling_index)) {
        if mode != p.sensor_modes[i] {
            out.push(Setting::SensorMode(mode));
        }
    }

    let n = d.stages.len();
    if n != usize::from(p.stages_enabled) {
        out.push(Setting::DpiStages(n as u8));
    }
    for (i, &(x, y)) in d.stages.iter().enumerate() {
        let y = if d.separate_xy { y } else { x };
        if (x, y) != (u32::from(p.dpi_x[i]), u32::from(p.dpi_y[i])) {
            out.push(Setting::Dpi { stage: i as u8 + 1, x, y });
        }
    }
    // Never name a stage the draft does not have, whatever moved the index.
    let active = d.active.min(n.saturating_sub(1));
    let active_changed = active != usize::from(p.active_stage);
    // A shrinking count moves an out-of-range active stage by itself; say where it goes.
    if active_changed || usize::from(p.active_stage) >= n {
        out.push(Setting::DpiStage(active as u8 + 1));
    }

    if let Some(t) = d.lod_tenths {
        if Some(t) != p.lod_tenths() {
            out.push(Setting::Lod(profile::format_tenths(t)));
        }
    }
    if d.motion_sync != p.motion_sync {
        out.push(Setting::MotionSync(d.motion_sync));
    }
    if d.angle_snap != p.angle_snapping {
        out.push(Setting::AngleSnap(d.angle_snap));
    }
    if d.ripple != p.ripple {
        out.push(Setting::Ripple(d.ripple));
    }
    if d.glass != p.glass {
        out.push(Setting::Glass(d.glass));
    }
    if d.sensor_angle != i32::from(p.sensor_angle) {
        out.push(Setting::SensorAngle(d.sensor_angle));
    }
    if d.debounce_press != u32::from(p.debounce_press_ms) {
        out.push(Setting::DebouncePress(d.debounce_press));
    }
    if d.debounce_release != u32::from(p.debounce_release_ms) {
        out.push(Setting::DebounceRelease(d.debounce_release));
    }
    if d.sleep_min != u32::from(p.sleep_minutes) {
        out.push(Setting::Sleep(d.sleep_min));
    }
    let stored_rf = match p.radio_power {
        RadioPower::Adaptive => Some(false),
        RadioPower::Maximum => Some(true),
        RadioPower::Unknown(_) => None,
    };
    if let Some(max) = d.rf_max {
        if Some(max) != stored_rf {
            out.push(Setting::RfPower(max));
        }
    }
    if d.low_battery_light != p.low_battery_light {
        out.push(Setting::LowBatteryLight(d.low_battery_light));
    }
    for &slot in &WRITABLE_SLOTS {
        if let Some(action) = button_change(p, d, slot) {
            out.push(Setting::Button { slot, action });
        }
    }
    out
}

/// The new function of `slot`, when the draft changes what the mouse holds there.
pub fn button_change(p: &Profile, d: &Draft, slot: usize) -> Option<Action> {
    let a = d.buttons[slot];
    if a == Action::decode(p.buttons[slot]) {
        return None;
    }
    // Another spelling of the same bytes (the default of a slot, a wheel direction)
    // writes nothing.
    match a.encode(slot) {
        Ok(b) if b == p.buttons[slot] => None,
        _ => Some(a),
    }
}

/// Whether `a` is the factory function of `slot`.
pub fn is_default(slot: usize, a: Action) -> bool {
    a == Action::Default || (a.encode(slot).ok().is_some() && a.encode(slot).ok() == buttons::default_bytes(slot))
}

/// The ten slots as they would be after the draft is applied.
pub fn buttons_after(p: &Profile, d: &Draft) -> [[u8; 4]; profile::BUTTON_SLOTS] {
    let mut after = p.buttons;
    for &slot in &WRITABLE_SLOTS {
        if let Some(a) = button_change(p, d, slot) {
            if let Ok(b) = a.encode(slot) {
                after[slot] = b;
            }
        }
    }
    after
}

/// The broken button rules of the profile as it would be after the draft, with the
/// core's rule function. `macro_state` answers from the macros last read; with none
/// read yet every macro counts as ready (the write re-checks against the mouse).
pub fn button_problems(p: &Profile, d: &Draft, macros: Option<&[MacroState]>) -> Vec<RuleProblem> {
    let after = buttons_after(p, d);
    // Only the rules the draft could break count: what the mouse already holds is not
    // the user's doing, and a problem there would block every unrelated edit.
    let touched = WRITABLE_SLOTS.iter().any(|&s| button_change(p, d, s).is_some());
    if !touched {
        return Vec::new();
    }
    let mut state = |i: u8| -> Result<MacroState, rvt::error::Error> {
        Ok(macros.and_then(|m| m.get(usize::from(i)).copied()).unwrap_or(MacroState::Ready))
    };
    buttons::rule_problems(&after, &mut state).unwrap_or_default()
}

/// Debounce values the mouse accepts: 0 to 16, then even values to 32.
pub fn debounce_values() -> Vec<i32> {
    (0..=16).chain((18..=32).step_by(2)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use rvt::profile::FieldWrite;
    use rvt::settings;

    const FIXTURE: &[u8] = include_bytes!("../../tests/fixtures/vt7max_profile0.bin");

    fn fixture() -> Profile {
        Profile::decode(FIXTURE).unwrap()
    }

    /// Apply a plan to a copy of the block, as the mouse would.
    fn apply(block: &[u8], writes: &[FieldWrite]) -> Profile {
        let mut b = block.to_vec();
        for w in writes {
            let a = usize::from(w.offset);
            b[a..a + w.bytes.len()].copy_from_slice(&w.bytes);
        }
        Profile::decode(&b).unwrap()
    }

    /// Settings, planned and applied, must reproduce the draft exactly.
    fn round_trip(p: &Profile, d: &Draft) -> Vec<Setting> {
        let s = to_settings(p, d);
        let plan = settings::plan(p, &s).unwrap();
        let after = apply(FIXTURE, &plan.writes);
        let mut again = Draft::from_profile(&after);
        again.separate_xy = d.separate_xy;
        assert_eq!(&again, d, "draft after applying {s:?}");
        assert!(to_settings(&after, d).is_empty(), "nothing left to change");
        s
    }

    #[test]
    fn unchanged_draft_gives_nothing() {
        let p = fixture();
        let d = Draft::from_profile(&p);
        assert!(to_settings(&p, &d).is_empty());
        assert!(!d.separate_xy, "fixture has equal X and Y");
        assert_eq!(d.stages.len(), 7);
        assert_eq!(d.active, 4);
    }

    #[test]
    fn adding_and_removing_stages() {
        let p = fixture();
        // remove stage 2 (800): later stages move up, active (stage 5, 3200) follows to stage 4
        let mut d = Draft::from_profile(&p);
        d.remove_stage(1);
        assert_eq!(d.active, 3);
        assert_eq!(d.stages[3], (3200, 3200));
        let s = round_trip(&p, &d);
        assert!(s.contains(&Setting::DpiStages(6)));
        assert!(s.contains(&Setting::Dpi { stage: 2, x: 1200, y: 1200 }));
        assert!(s.contains(&Setting::DpiStage(4)));
        assert!(!s.iter().any(|x| matches!(x, Setting::Dpi { stage: 7, .. })), "stage 7 is no longer enabled");

        // remove the last two, then add one back: it takes the stored value, so only the count changes
        let mut d = Draft::from_profile(&p);
        d.remove_stage(6);
        d.remove_stage(5);
        d.add_stage(&p);
        assert_eq!(d.stages.len(), 6);
        assert_eq!(d.stages[5], (6400, 6400));
        assert_eq!(round_trip(&p, &d), vec![Setting::DpiStages(6)]);

        // removing the active stage when it is the last one keeps the active stage valid
        let mut d = Draft::from_profile(&p);
        d.active = 6;
        d.remove_stage(6);
        assert_eq!(d.active, 5);
        round_trip(&p, &d);

        // never fewer than one, never more than seven
        let mut d = Draft::from_profile(&p);
        for _ in 0..10 {
            d.remove_stage(0);
        }
        assert_eq!(d.stages.len(), 1);
        round_trip(&p, &d);
        let mut d = Draft::from_profile(&p);
        d.add_stage(&p);
        assert_eq!(d.stages.len(), 7);
    }

    #[test]
    fn growing_from_a_small_count() {
        let mut small = FIXTURE.to_vec();
        small[662] = 1; // 2 stages
        small[664] = 0;
        let p = Profile::decode(&small).unwrap();
        let mut d = Draft::from_profile(&p);
        d.add_stage(&p);
        d.active = 2;
        let s = to_settings(&p, &d);
        assert_eq!(s, vec![Setting::DpiStages(3), Setting::DpiStage(3)]);
        let plan = settings::plan(&p, &s).unwrap();
        let after = apply(&small, &plan.writes);
        assert_eq!((after.stages_enabled, after.active_stage), (3, 2));
    }

    #[test]
    fn changing_only_x_or_only_y() {
        let p = fixture();
        let mut d = Draft::from_profile(&p);
        d.set_separate_xy(true);
        d.set_dpi_x(2, 1500);
        assert_eq!(round_trip(&p, &d), vec![Setting::Dpi { stage: 3, x: 1500, y: 1200 }]);

        let mut d = Draft::from_profile(&p);
        d.set_separate_xy(true);
        d.set_dpi_y(0, 450);
        assert_eq!(round_trip(&p, &d), vec![Setting::Dpi { stage: 1, x: 400, y: 450 }]);

        // linked axes: changing X changes Y too
        let mut d = Draft::from_profile(&p);
        d.set_dpi_x(0, 500);
        assert_eq!(d.stages[0], (500, 500));
        assert_eq!(to_settings(&p, &d), vec![Setting::Dpi { stage: 1, x: 500, y: 500 }]);
    }

    #[test]
    fn turning_separate_axes_off_makes_y_follow_x() {
        let mut block = FIXTURE.to_vec();
        block[714] = 0xE8; // stage 2 Y = 1000
        block[715] = 0x03;
        let p = Profile::decode(&block).unwrap();
        let mut d = Draft::from_profile(&p);
        assert!(d.separate_xy, "on by default when some stage differs");
        assert!(to_settings(&p, &d).is_empty());
        d.set_separate_xy(false);
        assert_eq!(to_settings(&p, &d), vec![Setting::Dpi { stage: 2, x: 800, y: 800 }]);
    }

    #[test]
    fn angle_snap_and_ripple_share_one_byte() {
        let p = fixture(); // corrections byte 3: both on
        let mut d = Draft::from_profile(&p);
        d.angle_snap = false;
        let s = round_trip(&p, &d);
        assert_eq!(s, vec![Setting::AngleSnap(false)]);
        assert_eq!(settings::plan(&p, &s).unwrap().writes, vec![FieldWrite::new(707, vec![2])]);

        d.ripple = false;
        let s = round_trip(&p, &d);
        assert_eq!(s, vec![Setting::AngleSnap(false), Setting::Ripple(false)]);
        // the second write builds on the first: the byte ends at 0, not 1
        let writes = settings::plan(&p, &s).unwrap().writes;
        assert_eq!(writes.last().unwrap(), &FieldWrite::new(707, vec![0]));
    }

    #[test]
    fn sensor_mode_follows_a_polling_change() {
        let p = fixture(); // 8000 Hz, modes per rate [0, 0, 1, 2, 3, 3, 3]
        let mut d = Draft::from_profile(&p);
        assert_eq!(d.sensor_mode, Some(3));
        d.set_polling(500, &p);
        assert_eq!(d.sensor_mode, Some(1), "the mode the mouse stores for 500 Hz");
        assert_eq!(round_trip(&p, &d), vec![Setting::Polling(500)]);

        // choosing a mode at the new rate writes that rate's slot, after the polling write
        d.sensor_mode = Some(2);
        let s = round_trip(&p, &d);
        assert_eq!(s, vec![Setting::Polling(500), Setting::SensorMode(2)]);
        let writes = settings::plan(&p, &s).unwrap().writes;
        assert_eq!(writes, vec![FieldWrite::new(640, vec![0x02]), FieldWrite::new(734, vec![2])]);

        // back to 8000 Hz: the mode shown is the stored one again and nothing is pending
        d.set_polling(8000, &p);
        assert_eq!(d.sensor_mode, Some(3));
        assert!(to_settings(&p, &d).is_empty());
    }

    #[test]
    fn every_other_field() {
        let p = fixture();
        let mut d = Draft::from_profile(&p);
        d.key_scan_hz = Some(4000);
        d.lod_tenths = Some(12);
        d.motion_sync = false;
        d.glass = true;
        d.sensor_angle = -12;
        d.debounce_press = 20;
        d.debounce_release = 0;
        d.sleep_min = 10;
        d.rf_max = Some(true);
        d.low_battery_light = false;
        let s = round_trip(&p, &d);
        assert_eq!(s.len(), 10);
        assert!(s.contains(&Setting::Lod("1.2".into())));
        assert!(s.contains(&Setting::SensorAngle(-12)));
        assert!(s.contains(&Setting::RfPower(true)));
        settings::check_duplicates(&s).unwrap();
    }

    #[test]
    fn button_edits_become_button_settings() {
        let p = fixture();
        let mut d = Draft::from_profile(&p);
        // the bottom button to Ctrl+C, the forward button to a key
        d.buttons[13] = Action::Combo { mods: 1, k1: 0x06, k2: 0 };
        d.buttons[5] = Action::Key(0x04);
        let s = to_settings(&p, &d);
        assert_eq!(
            s,
            vec![
                Setting::Button { slot: 5, action: Action::Key(0x04) },
                Setting::Button { slot: 13, action: Action::Combo { mods: 1, k1: 0x06, k2: 0 } },
            ]
        );
        let plan = settings::plan(&p, &s).unwrap();
        let after = apply(FIXTURE, &plan.writes);
        assert_eq!(after.buttons[13], [0x02, 0x06, 0x01, 0x00]);
        assert_eq!(after.buttons[5], [0x00, 0x00, 0x04, 0x00]);
        assert!(to_settings(&after, &d).is_empty(), "nothing left to change");
        assert!(button_problems(&p, &d, None).is_empty());
    }

    #[test]
    fn another_spelling_of_the_same_bytes_writes_nothing() {
        let p = fixture();
        let mut d = Draft::from_profile(&p);
        // "default" on a slot that holds its factory value, and the wheel's own direction
        d.buttons[0] = Action::Default;
        d.buttons[9] = Action::WheelDir(rvt::buttons::WheelDir::Up);
        let natural = Action::WheelDir(rvt::buttons::WheelDir::Up).encode(9).unwrap();
        let s = to_settings(&p, &d);
        assert!(!s.iter().any(|x| matches!(x, Setting::Button { slot: 0, .. })), "{s:?}");
        assert_eq!(s.iter().any(|x| matches!(x, Setting::Button { slot: 9, .. })), p.buttons[9] != natural);
        assert!(d.button_is_default(0));
    }

    #[test]
    fn the_rules_are_checked_on_the_profile_after_every_edit() {
        let p = fixture();
        let mut d = Draft::from_profile(&p);
        // giving the left click away breaks the rule...
        d.buttons[0] = Action::Key(0x04);
        assert_eq!(button_problems(&p, &d, None), vec![RuleProblem::NoLeftClick]);
        // ...and the core refuses the same settings
        assert!(settings::plan(&p, &to_settings(&p, &d)).is_err());
        // another button taking the left click over mends it, whatever the order
        d.buttons[6] = Action::Mouse(rvt::buttons::MOUSE_LEFT);
        assert!(button_problems(&p, &d, None).is_empty());
        let s = to_settings(&p, &d);
        let plan = settings::plan(&p, &s).unwrap();
        settings::check_left_click_steps(&p.buttons, &plan.writes).unwrap();
        // a wheel button given a click is named with its slot
        d.buttons[10] = Action::Mouse(rvt::buttons::MOUSE_MIDDLE);
        assert_eq!(button_problems(&p, &d, None), vec![RuleProblem::WheelSlotNotWheel(10)]);
        d.buttons[10] = Action::Default;
        // a macro the mouse does not have, or one without events
        d.buttons[13] = Action::Macro(2);
        let mut states = vec![MacroState::Missing; 12];
        assert_eq!(button_problems(&p, &d, Some(&states)), vec![RuleProblem::MacroMissing(13, 2)]);
        states[2] = MacroState::Empty;
        assert_eq!(button_problems(&p, &d, Some(&states)), vec![RuleProblem::MacroEmpty(13, 2)]);
        states[2] = MacroState::Ready;
        assert!(button_problems(&p, &d, Some(&states)).is_empty());
        // what the mouse already holds is not the draft's doing
        let untouched = Draft::from_profile(&p);
        assert!(button_problems(&p, &untouched, Some(&[MacroState::Missing; 12])).is_empty());
    }

    #[test]
    fn helpers() {
        assert_eq!(snap_dpi(424.0), 400);
        assert_eq!(snap_dpi(426.0), 450);
        assert_eq!(snap_dpi(10.0), 50);
        assert_eq!(snap_dpi(99999.0), 30000);
        let v = debounce_values();
        assert_eq!(v.len(), 25);
        assert!(v.contains(&16) && !v.contains(&17) && v.contains(&18) && v.contains(&32));
    }
}
