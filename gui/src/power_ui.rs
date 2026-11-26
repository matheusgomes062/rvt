//! The Power page: sleep, the low-battery light and the radio power.

use crate::app::{App, Page};
use crate::i18n::S;
use crate::shot::PageState;
use crate::theme::{self, Tokens};
use crate::widgets::{self as w, RowOpts, Scale};
use eframe::egui::Ui;
use rvt::profile;

/// Screenshot states of this page (`--state`).
pub const SHOT_STATES: &[PageState] = &[PageState {
    name: "power-changed",
    idle: true,
    setup: |s| {
        // Every row differs from the mouse.
        s.app.page = Page::Power;
        if let Some(d) = s.app.draft.as_mut() {
            d.sleep_min = if d.sleep_min == 30 { 60 } else { 30 };
            d.low_battery_light = !d.low_battery_light;
            d.rf_max = Some(d.rf_max != Some(true));
        }
        s.app.recompute_pending();
    },
}];

impl App {
    pub fn page_power(&mut self, ui: &mut Ui, t: &Tokens) {
        let Some(d) = self.draft.clone() else { return };
        let b = self.base().unwrap_or_else(|| d.clone());
        let enabled = self.editable();
        let note = self.tr(S::PendingNote);
        let pending = |changed: bool| RowOpts { pending: changed.then_some(note), ..Default::default() };
        let mut new = d.clone();

        w::group(ui, t, Some(self.tr(S::BatteryCard)), Some(self.tr(S::SleepHelp)), |ui, g| {
            let mut sleep = d.sleep_min as i32;
            let shown = self.fill(S::MinValue, &[&sleep.to_string()]);
            let scale = Scale::Linear { min: 2, max: 120, step: 1 };
            if g.slider(ui, self.tr(S::Sleep), &mut sleep, &scale, &shown, pending(b.sleep_min != d.sleep_min), enabled).changed() {
                new.sleep_min = sleep as u32;
            }
            let mut on = d.low_battery_light;
            let opts = RowOpts { sub: Some(self.tr(S::LowBatteryHelp)), ..pending(b.low_battery_light != d.low_battery_light) };
            g.switch(ui, self.tr(S::LowBattery), &mut on, opts, enabled);
            new.low_battery_light = on;
        });
        ui.add_space(theme::GROUP_GAP);

        // A value the window does not know is named first, then what the choices mean.
        let help = match (d.rf_max, self.profile.as_ref().map(|p| p.radio_power)) {
            (None, Some(profile::RadioPower::Unknown(v))) => format!("{} {}", self.fill(S::RfUnknown, &[&v.to_string()]), self.tr(S::RfPowerHelp)),
            _ => self.tr(S::RfPowerHelp).to_string(),
        };
        w::group(ui, t, Some(self.tr(S::RadioCard)), Some(&help), |ui, g| {
            let opts = vec![self.tr(S::Adaptive).to_string(), self.tr(S::Maximum).to_string()];
            let sel = d.rf_max.map(usize::from);
            let label = self.tr(S::RfPower);
            let cw = w::segmented_width(ui, &opts);
            let row = RowOpts { disabled: !enabled, ..pending(b.rf_max != d.rf_max) };
            if let Some(i) = g.control(ui, label, cw, row, |ui| w::segmented(ui, t, "rf", &opts, &[enabled, enabled], sel, label)) {
                new.rf_max = Some(i == 1);
            }
        });
        self.commit_draft(d, new);
    }
}

#[cfg(test)]
mod tests {
    use crate::shot::tests::{Harness, Role};
    use eframe::egui::{Key, Modifiers};

    #[test]
    fn every_control_keeps_its_name() {
        let mut h = Harness::new("power", "normal");
        let nodes = h.nodes();
        assert!(nodes.iter().any(|n| n.role == Role::Slider && n.name == "Repouso após" && n.enabled));
        assert!(nodes.iter().any(|n| n.role == Role::Switch && n.name == "Aviso de bateria fraca" && n.enabled));
        for name in ["Potência do rádio: Adaptativo", "Potência do rádio: Máximo"] {
            assert!(nodes.iter().any(|n| n.role == Role::RadioButton && n.name == name && n.enabled), "{name}");
        }
        let d = h.app.draft.clone().unwrap();
        assert!(nodes.iter().any(|n| n.role == Role::Label && n.name == format!("{} min", d.sleep_min)), "the unit in the value");
    }

    /// Each control goes through the draft, and its row then says it is pending.
    #[test]
    fn each_change_is_pending() {
        let mut h = Harness::new("power", "normal");
        let d = h.app.draft.clone().unwrap();
        let sw = h.find(Role::Switch, "Aviso de bateria fraca").unwrap();
        h.click(&sw);
        assert_eq!(h.app.draft.as_ref().unwrap().low_battery_light, !d.low_battery_light);
        assert!(h.find(Role::Label, "Aviso de bateria fraca (alteração pendente)").is_some());

        let to = if d.rf_max == Some(true) { "Potência do rádio: Adaptativo" } else { "Potência do rádio: Máximo" };
        let seg = h.find(Role::RadioButton, to).unwrap();
        h.click(&seg);
        assert_eq!(h.app.draft.as_ref().unwrap().rf_max, Some(d.rf_max != Some(true)));
        assert!(h.find(Role::Label, "Potência do rádio (alteração pendente)").is_some());

        h.tab_to("Repouso após");
        let key = if d.sleep_min < 120 { Key::ArrowRight } else { Key::ArrowLeft };
        h.key(key, Modifiers::NONE);
        assert_ne!(h.app.draft.as_ref().unwrap().sleep_min, d.sleep_min);
        assert!(h.find(Role::Label, "Repouso após (alteração pendente)").is_some());
        assert_eq!(h.app.pending().len(), 3);
    }

    #[test]
    fn every_control_waits_while_saving() {
        let mut h = Harness::new("power", "applying");
        let nodes = h.nodes();
        for name in ["Repouso após", "Aviso de bateria fraca", "Potência do rádio: Adaptativo", "Potência do rádio: Máximo"] {
            let n = nodes.iter().find(|n| n.name == name && n.role != Role::Label).unwrap_or_else(|| panic!("{name}"));
            assert!(!n.enabled, "{name}");
        }
    }

    /// While the mouse is busy every row label of the page dims the same way: the
    /// slider's, the switch's and the segmented control's.
    #[test]
    fn every_label_dims_alike_while_saving() {
        use crate::theme::Tokens;
        use eframe::egui::Theme;
        let t = Tokens::for_theme(Theme::Light);
        let labels = ["Repouso após", "Aviso de bateria fraca", "Potência do rádio"];
        for (state, want) in [("normal", t.text_primary), ("applying", t.text_tertiary)] {
            let mut h = Harness::new("power", state);
            assert_eq!(h.text_colors(&labels), vec![Some(want); 3], "{state}");
        }
    }
}
