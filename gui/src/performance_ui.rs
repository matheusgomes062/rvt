//! The Performance page: polling and key-scan rates, and the sensor mode. A polling
//! change brings the mode the mouse keeps for that rate (`Draft::set_polling`); a mode
//! the chosen rate does not offer is shown, disabled, with the rates that offer it.

use crate::app::{App, Page};
use crate::i18n::S;
use crate::pages::mode_name;
use crate::shot::PageState;
use crate::theme::{self, Tokens};
use crate::widgets::{self as w, RowOpts};
use eframe::egui::Ui;
use rvt::profile;

/// Screenshot states of this page (`--state`).
pub const SHOT_STATES: &[PageState] = &[
    PageState {
        name: "perf-changed",
        idle: true,
        setup: |s| {
            // A slower polling rate (three modes unavailable) and a changed mode and scan rate.
            s.app.page = Page::Performance;
            if let (Some(d), Some(p)) = (s.app.draft.as_mut(), s.app.profile.as_ref()) {
                d.set_polling(500, p);
                d.sensor_mode = Some(if d.sensor_mode == Some(2) { 1 } else { 2 });
                d.key_scan_hz = Some(if d.key_scan_hz == Some(8000) { 1000 } else { 8000 });
            }
            s.app.recompute_pending();
        },
    },
    PageState {
        name: "perf-unknown-rate",
        idle: true,
        setup: |s| {
            // The mouse keeps a polling code the window does not know: no modes to
            // choose from, and nothing pending (the draft is read from that mouse).
            s.app.page = Page::Performance;
            if let Some(p) = s.app.profile.as_mut() {
                p.polling_code = (0..=u8::MAX).find(|c| !profile::POLLING.iter().any(|&(k, _)| k == *c)).unwrap_or(0);
                p.polling_hz = None;
            }
            s.app.draft = s.app.profile.as_ref().map(crate::draft::Draft::from_profile);
            s.app.recompute_pending();
        },
    },
];

impl App {
    pub fn page_performance(&mut self, ui: &mut Ui, t: &Tokens) {
        let Some(d) = self.draft.clone() else { return };
        let b = self.base().unwrap_or_else(|| d.clone());
        let enabled = self.editable();
        let note = self.tr(S::PendingNote);
        let pending = |changed: bool| RowOpts { pending: changed.then_some(note), ..Default::default() };

        let mut new_polling = None;
        let mut new_scan = None;
        w::group(ui, t, Some(self.tr(S::RatesCard)), Some(self.tr(S::PollingHelp)), |ui, g| {
            let opts: Vec<String> = profile::POLLING.iter().map(|&(_, hz)| hz.to_string()).collect();
            let sel = d.polling_hz.and_then(profile::polling_index);
            let value = self.polling_value(&d);
            let label = self.tr(S::Polling);
            // The segments are bare numbers: the screen reader hears them in hertz.
            let hz = self.tr(S::HzValue);
            new_polling = g.segmented(ui, "polling", label, &value, Some(hz), &opts, &vec![enabled; opts.len()], sel, pending(b.polling_hz != d.polling_hz));

            let opts: Vec<String> = profile::KEY_SCAN.iter().map(|&(_, hz)| hz.to_string()).collect();
            let sel = d.key_scan_hz.and_then(|hz| profile::KEY_SCAN.iter().position(|&(_, h)| h == hz));
            let label = self.tr(S::KeyScan);
            let cw = w::segmented_width(ui, &opts);
            let row = RowOpts { sub: Some(self.tr(S::KeyScanHelp)), disabled: !enabled, ..pending(b.key_scan_hz != d.key_scan_hz) };
            let en = vec![enabled; opts.len()];
            let names = w::SegmentNames { group: label, unit: Some(hz), unknown: None };
            new_scan = g.control(ui, label, cw, row, |ui| w::segmented(ui, t, "key-scan", &opts, &en, sel, names));
        });
        ui.add_space(theme::GROUP_GAP);

        let new_mode = self.sensor_modes(ui, t, &d, enabled);

        let mut new = d.clone();
        if let (Some(i), Some(p)) = (new_polling, self.profile.as_ref()) {
            new.set_polling(profile::POLLING[i].1, p);
        }
        if let Some(i) = new_scan {
            new.key_scan_hz = Some(profile::KEY_SCAN[i].1);
        }
        if let Some(m) = new_mode {
            new.sensor_mode = Some(m);
        }
        self.commit_draft(d, new);
    }

    /// The polling row's value: the rate the mouse reports, even one this window has no
    /// segment for; a code it does not know says so rather than leaving the value blank.
    fn polling_value(&self, d: &crate::draft::Draft) -> String {
        d.polling_hz.map_or_else(|| self.tr(S::PollingUnknownValue).to_string(), |hz| self.fill(S::HzValue, &[&hz.to_string()]))
    }

    /// The sensor modes for the polling rate in the draft, one selection row each.
    /// Returns the mode clicked.
    fn sensor_modes(&self, ui: &mut Ui, t: &Tokens, d: &crate::draft::Draft, enabled: bool) -> Option<u8> {
        let header = self.tr(S::SensorModeCard);
        let (Some(hz), Some(idx)) = (d.polling_hz, d.polling_hz.and_then(profile::polling_index)) else {
            // No rate to keep a mode for: the reason, and nothing to choose.
            w::section_header(ui, t, header);
            w::section_footer(ui, t, self.tr(S::SensorModeUnknownRate));
            return None;
        };
        // What the mouse keeps for this rate: a polling change alone brings that mode
        // and changes nothing here (the same rule as the list of changes).
        let stored = self.profile.as_ref().map(|p| p.sensor_modes[idx]);
        let allowed = profile::SENSOR_MODES_ALLOWED[idx];
        let footer = self.fill(S::SensorModeHelp, &[&hz.to_string()]);
        let mut clicked = None;
        w::group(ui, t, Some(header), Some(&footer), |ui, g| {
            for m in 0..profile::SENSOR_MODES.len() as u8 {
                let ok = allowed.contains(&m);
                let chosen = d.sensor_mode == Some(m);
                // The short range on screen; the screen reader hears what it means.
                let caption = (!ok).then(|| self.mode_rates(m, S::ModeAvailable));
                let spoken = (!ok).then(|| self.mode_rates(m, S::ModeAvailableSpoken));
                let opts = RowOpts {
                    pending: (chosen && stored.is_some_and(|s| s != m)).then_some(self.tr(S::PendingNote)),
                    disabled: !ok,
                    ..Default::default()
                };
                let name = mode_name(self.lang, m);
                if g.selection_with(ui, &name, caption.as_deref(), spoken.as_deref(), chosen, ok && enabled, opts).clicked() {
                    clicked = Some(m);
                }
            }
        });
        clicked
    }

    /// The polling rates that offer mode `m`, in `s` ("125 a 500 Hz").
    fn mode_rates(&self, m: u8, s: S) -> String {
        let rates: Vec<u32> = profile::SENSOR_MODES_ALLOWED
            .iter()
            .enumerate()
            .filter(|(_, a)| a.contains(&m))
            .map(|(i, _)| profile::POLLING[i].1)
            .collect();
        let lo = rates.first().copied().unwrap_or(0).to_string();
        let hi = rates.last().copied().unwrap_or(0).to_string();
        self.fill(s, &[&lo, &hi])
    }
}

#[cfg(test)]
mod tests {
    use crate::shot::tests::{Harness, Role};
    use crate::theme::{self, Tokens};
    use eframe::egui::{Key, Modifiers, Shape, Theme};
    use rvt::profile;

    /// Office at 1000 Hz, as the screen reader names it.
    const OFFICE: &str = "Office. Disponível de 125 a 500 Hz";

    /// The widths of the focus rings painted in one pass.
    fn rings(out: &eframe::egui::FullOutput) -> Vec<f32> {
        fn walk(s: &Shape, ring: eframe::egui::Color32, found: &mut Vec<f32>) {
            match s {
                Shape::Vec(v) => v.iter().for_each(|s| walk(s, ring, found)),
                Shape::Rect(r) if r.stroke.width == theme::FOCUS_WIDTH && r.stroke.color == ring => found.push(r.rect.width()),
                _ => {}
            }
        }
        let ring = Tokens::for_theme(Theme::Light).accent_text;
        let mut found = Vec::new();
        out.shapes.iter().for_each(|c| walk(&c.shape, ring, &mut found));
        found
    }

    /// A rate the mouse keeps but the window does not know is not a change: no dot, no
    /// pending setting, and no modes to choose from.
    #[test]
    fn an_unknown_rate_is_not_a_change() {
        let mut h = Harness::new("performance", "perf-unknown-rate");
        assert_eq!(h.app.draft.as_ref().unwrap().polling_hz, None);
        assert!(h.find(Role::Label, "Taxa de polling (alteração pendente)").is_none());
        assert!(h.app.pending().is_empty());
        assert!(h.find(Role::RadioButton, "Balanced").is_none());
        // The value says the rate is unknown instead of staying blank.
        let d = h.app.draft.clone().unwrap();
        assert_eq!(h.app.polling_value(&d), "Desconhecida");
    }

    /// With no rate chosen the focused track still shows the ring (round the whole
    /// track), and Right picks the first rate.
    #[test]
    fn a_track_with_no_choice_shows_its_focus() {
        let mut h = Harness::new("performance", "perf-unknown-rate");
        // The group says the rate is unknown rather than ending in ": ".
        h.tab_to("Taxa de polling: Desconhecida");
        let out = h.step(vec![]);
        assert!(rings(&out).iter().any(|&w| w > 300.0), "a ring round the track: {:?}", rings(&out));
        h.key(Key::ArrowRight, Modifiers::NONE);
        assert_eq!(h.app.draft.as_ref().unwrap().polling_hz, Some(profile::POLLING[0].1));
        // Once a rate is chosen the ring moves to its segment.
        let out = h.step(vec![]);
        assert!(!rings(&out).is_empty() && rings(&out).iter().all(|&w| w < 300.0), "{:?}", rings(&out));
    }

    /// The key-scan row names its unit, since its segments are bare numbers.
    #[test]
    fn the_key_scan_row_says_hertz() {
        let mut h = Harness::new("performance", "normal");
        assert!(h.find(Role::Label, "Leituras dos botões por segundo, em Hz.").is_some());
    }

    /// The rates keep their spoken names: a radio group per control, a radio button per
    /// rate, named "label: value" as before the redesign, now with the unit the screen
    /// shows ("8000 Hz"), since the segments are bare numbers.
    #[test]
    fn the_rates_keep_their_names() {
        let mut h = Harness::new("performance", "normal");
        let d = h.app.draft.clone().expect("a draft");
        let nodes = h.nodes();
        let has = |role: Role, name: &str| nodes.iter().any(|n| n.role == role && n.name == name);
        assert!(has(Role::RadioGroup, &format!("Taxa de polling: {} Hz", d.polling_hz.unwrap())));
        assert!(has(Role::RadioGroup, &format!("Taxa de varredura dos botões: {} Hz", d.key_scan_hz.unwrap())));
        for (_, hz) in profile::POLLING {
            assert!(has(Role::RadioButton, &format!("Taxa de polling: {hz} Hz")), "{hz}");
        }
        for (_, hz) in profile::KEY_SCAN {
            assert!(has(Role::RadioButton, &format!("Taxa de varredura dos botões: {hz} Hz")), "{hz}");
        }
    }

    /// A polling change goes through the draft, brings the mode the mouse keeps for the
    /// new rate, and its row says it has a pending change.
    #[test]
    fn a_polling_change_brings_the_stored_mode() {
        let mut h = Harness::new("performance", "normal");
        let p = h.app.profile.clone().expect("a profile");
        let to = if h.app.draft.as_ref().unwrap().polling_hz == Some(125) { 250 } else { 125 };
        let seg = h.find(Role::RadioButton, &format!("Taxa de polling: {to} Hz")).expect("segment");
        h.click(&seg);
        let d = h.app.draft.clone().unwrap();
        assert_eq!(d.polling_hz, Some(to));
        assert_eq!(d.sensor_mode, Some(p.sensor_modes[profile::polling_index(to).unwrap()]));
        assert!(h.find(Role::Label, "Taxa de polling (alteração pendente)").is_some());
        assert!(h.app.pending().iter().any(|s| matches!(s, rvt::settings::Setting::Polling(_))));
    }

    #[test]
    fn a_key_scan_change_is_pending() {
        let mut h = Harness::new("performance", "normal");
        let to = if h.app.draft.as_ref().unwrap().key_scan_hz == Some(2000) { 4000 } else { 2000 };
        let seg = h.find(Role::RadioButton, &format!("Taxa de varredura dos botões: {to} Hz")).expect("segment");
        h.click(&seg);
        assert_eq!(h.app.draft.as_ref().unwrap().key_scan_hz, Some(to));
        assert!(h.find(Role::Label, "Taxa de varredura dos botões (alteração pendente)").is_some());
        assert!(!h.app.pending().is_empty());
    }

    /// Each mode the rate does not offer is disabled and says which rates offer it; an
    /// offered one can be chosen, and its row then says it is pending.
    #[test]
    fn a_mode_the_rate_forbids_is_disabled_and_says_why() {
        let mut h = Harness::new("performance", "normal");
        let p = h.app.profile.clone().unwrap();
        let mut d = h.app.draft.clone().unwrap();
        d.set_polling(1000, &p);
        h.app.draft = Some(d);
        let nodes = h.nodes();
        // At 1000 Hz: Balanced to Frenzy; Office only from 125 to 500 Hz, said in words.
        let office = nodes.iter().find(|n| n.role == Role::RadioButton && n.name == OFFICE).expect("office");
        assert!(!office.enabled);
        for name in ["Balanced", "Firepower", "Hyper Core", "Competitive", "Frenzy"] {
            let n = nodes.iter().find(|n| n.role == Role::RadioButton && n.name == name).unwrap_or_else(|| panic!("{name}"));
            assert!(n.enabled, "{name}");
        }
        let stored = p.sensor_modes[profile::polling_index(1000).unwrap()];
        let other = [1u8, 2, 3, 4, 5].into_iter().find(|&m| m != stored).unwrap();
        let name = crate::pages::mode_name(crate::i18n::Lang::Pt, other);
        let row = h.find(Role::RadioButton, &name).expect("mode");
        h.click(&row);
        assert_eq!(h.app.draft.as_ref().unwrap().sensor_mode, Some(other));
        assert_eq!(h.find(Role::RadioButton, &name).and_then(|n| n.selected), Some(true));
        assert!(h.find(Role::Label, &format!("{name} (alteração pendente)")).is_some());
        assert!(h.app.pending().iter().any(|s| matches!(s, rvt::settings::Setting::SensorMode(_))));
        // A disabled mode cannot be chosen by a click either.
        let office = h.find(Role::RadioButton, OFFICE).unwrap();
        h.click(&office);
        assert_eq!(h.app.draft.as_ref().unwrap().sensor_mode, Some(other));
    }

    #[test]
    fn every_control_waits_while_saving() {
        let mut h = Harness::new("performance", "applying");
        let nodes = h.nodes();
        let controls: Vec<_> = nodes.iter().filter(|n| matches!(n.role, Role::RadioButton | Role::RadioGroup)).collect();
        assert!(controls.len() >= 7 + 4 + 6, "the rates and the modes are there");
        for n in controls {
            assert!(!n.enabled, "{} is disabled", n.name);
        }
    }
}
