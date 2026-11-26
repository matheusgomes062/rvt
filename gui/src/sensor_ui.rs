//! The Sensor page: lift-off distance, sensor angle and the motion corrections.

use crate::app::{App, Page};
use crate::i18n::S;
use crate::shot::PageState;
use crate::theme::{self, Tokens};
use crate::widgets::{self as w, RowOpts, Scale};
use eframe::egui::Ui;

/// Screenshot states of this page (`--state`).
pub const SHOT_STATES: &[PageState] = &[PageState {
    name: "sensor-changed",
    idle: true,
    setup: |s| {
        // One slider and one switch differ from the mouse.
        s.app.page = Page::Sensor;
        if let Some(d) = s.app.draft.as_mut() {
            d.sensor_angle = if d.sensor_angle == -5 { 5 } else { -5 };
            d.ripple = !d.ripple;
        }
        s.app.recompute_pending();
    },
}];

impl App {
    pub fn page_sensor(&mut self, ui: &mut Ui, t: &Tokens) {
        let Some(d) = self.draft.clone() else { return };
        let b = self.base().unwrap_or_else(|| d.clone());
        let enabled = self.editable();
        let lang = self.lang;
        let note = self.tr(S::PendingNote);
        let pending = |changed: bool| RowOpts { pending: changed.then_some(note), ..Default::default() };
        let mut new = d.clone();

        w::group(ui, t, Some(self.tr(S::TrackingCard)), Some(self.tr(S::TrackingHelp)), |ui, g| {
            let mut lod = i32::from(d.lod_tenths.unwrap_or(7));
            let shown = lang.fill(S::LodValue, &[&lang.tenths(lod)]);
            let scale = Scale::Linear { min: 7, max: 17, step: 1 };
            if g.slider(ui, self.tr(S::Lod), &mut lod, &scale, &shown, pending(b.lod_tenths != d.lod_tenths), enabled).changed() {
                new.lod_tenths = Some(lod as u8);
            }
            let mut angle = d.sensor_angle;
            let shown = lang.fill(S::AngleValue, &[&angle.to_string()]);
            let scale = Scale::Linear { min: -30, max: 30, step: 1 };
            if g.slider(ui, self.tr(S::SensorAngle), &mut angle, &scale, &shown, pending(b.sensor_angle != d.sensor_angle), enabled).changed() {
                new.sensor_angle = angle;
            }
        });
        ui.add_space(theme::GROUP_GAP);

        w::group(ui, t, Some(self.tr(S::CorrectionsCard)), Some(self.tr(S::CorrectionsHelp)), |ui, g| {
            let rows: [(S, S, bool, bool, fn(&mut crate::draft::Draft, bool)); 4] = [
                (S::MotionSync, S::MotionSyncHelp, d.motion_sync, b.motion_sync, |n, v| n.motion_sync = v),
                (S::AngleSnap, S::AngleSnapHelp, d.angle_snap, b.angle_snap, |n, v| n.angle_snap = v),
                (S::Ripple, S::RippleHelp, d.ripple, b.ripple, |n, v| n.ripple = v),
                (S::Glass, S::GlassHelp, d.glass, b.glass, |n, v| n.glass = v),
            ];
            for (label, sub, value, mouse, set) in rows {
                let mut on = value;
                let opts = RowOpts { sub: Some(self.tr(sub)), ..pending(value != mouse) };
                g.switch(ui, self.tr(label), &mut on, opts, enabled);
                if on != value {
                    set(&mut new, on);
                }
            }
        });
        self.commit_draft(d, new);
    }
}

#[cfg(test)]
mod tests {
    use crate::shot::tests::{Harness, Role};
    use eframe::egui::{Key, Modifiers};

    const SWITCHES: [&str; 4] = ["Sincronia de movimento", "Correção de ângulo", "Controle de ondulação", "Modo vidro"];

    #[test]
    fn every_control_keeps_its_name() {
        let mut h = Harness::new("sensor", "normal");
        let d = h.app.draft.clone().unwrap();
        let nodes = h.nodes();
        for name in ["Distância de levantamento", "Ângulo do sensor"] {
            assert!(nodes.iter().any(|n| n.role == Role::Slider && n.name == name && n.enabled), "{name}");
        }
        for (name, on) in SWITCHES.iter().zip([d.motion_sync, d.angle_snap, d.ripple, d.glass]) {
            let n = nodes.iter().find(|n| n.role == Role::Switch && n.name == *name).unwrap_or_else(|| panic!("{name}"));
            assert_eq!(n.selected, Some(on), "{name}");
        }
        // The value with its unit, decimal comma in Portuguese.
        assert!(nodes.iter().any(|n| n.role == Role::Label && n.name == format!("{} mm", crate::i18n::Lang::Pt.tenths(i32::from(d.lod_tenths.unwrap_or(7))))));
    }

    /// Each switch goes through the draft and its row then says it is pending.
    #[test]
    fn the_switches_go_through_the_draft() {
        let mut h = Harness::new("sensor", "normal");
        for name in SWITCHES {
            let sw = h.find(Role::Switch, name).expect("switch");
            h.click(&sw);
            assert_eq!(h.find(Role::Switch, name).unwrap().selected, sw.selected.map(|on| !on), "{name}");
            assert!(h.find(Role::Label, &format!("{name} (alteração pendente)")).is_some(), "{name}");
        }
        assert_eq!(h.app.pending().len(), 4);
    }

    /// The sliders keep their keyboard steps: one arrow, one step.
    #[test]
    fn the_sliders_step_with_the_arrows() {
        let mut h = Harness::new("sensor", "normal");
        let d = h.app.draft.clone().unwrap();
        h.tab_to("Ângulo do sensor");
        h.key(Key::ArrowRight, Modifiers::NONE);
        assert_eq!(h.app.draft.as_ref().unwrap().sensor_angle, d.sensor_angle + 1);
        assert!(h.find(Role::Label, "Ângulo do sensor (alteração pendente)").is_some());
        h.tab_to("Distância de levantamento");
        h.key(Key::ArrowLeft, Modifiers::NONE);
        h.key(Key::ArrowRight, Modifiers::NONE);
        h.key(Key::ArrowRight, Modifiers::NONE);
        // 0,7 to 1,7 mm: the arrows stop at the ends.
        let lod = d.lod_tenths.unwrap_or(7);
        let expected = (lod.saturating_sub(1).max(7) + 2).min(17);
        assert_eq!(h.app.draft.as_ref().unwrap().lod_tenths, Some(expected));
    }

    #[test]
    fn every_control_waits_while_saving() {
        let mut h = Harness::new("sensor", "applying");
        let nodes = h.nodes();
        for name in ["Distância de levantamento", "Ângulo do sensor"].into_iter().chain(SWITCHES) {
            let n = nodes.iter().find(|n| n.name == name && n.role != Role::Label).unwrap_or_else(|| panic!("{name}"));
            assert!(!n.enabled, "{name}");
        }
    }
}
