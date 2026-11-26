//! The Backup page: save a backup now, and compare and restore saved ones. Its state
//! (`BackupPage`) lives here; the window hands it what the worker reports.

use crate::app::{App, Page};
use crate::i18n::{Lang, S};
use crate::icons::{self, Icon};
use crate::pages::{days_from_civil, describe_diff, format_date};
use crate::shot::PageState;
use crate::theme::{self, CONTROL_HEIGHT, ROW_PAD_X, Tokens};
use crate::widgets::{self as w, Group, Kind, Tone};
use crate::worker::{BackupEntry, Cmd, Diff, RestorePlan};
use eframe::egui::{self, Align, Color32, CornerRadius, FontId, Frame, Galley, Key, Layout, Margin, Modifiers, Rect, Response, Sense, Ui, Vec2, pos2, vec2};
use std::sync::Arc;

/// Screenshot states of this page (`--state`).
pub const SHOT_STATES: &[PageState] = &[
    PageState {
        name: "backup-saving",
        // The spinner turns while the save runs.
        idle: false,
        setup: |s| {
            s.app.page = Page::Backup;
            s.app.backup.start_save();
        },
    },
    PageState {
        name: "backup-saved",
        idle: true,
        setup: |s| {
            s.app.page = Page::Backup;
            s.app.backup.start_save();
            // The fake mouse saves it: the list gains the new backup.
            s.worker.handle(Cmd::BackupNow);
            s.feed();
            // A fixed time, so the screenshot does not change with the clock.
            let at = local_unix(2026, 1, 14, 18, 40, s.app.backup.utc_offset_min);
            s.app.backup.saved_at = Some(at);
            if let Some(newest) = s.app.backup.backups.as_mut().and_then(|l| l.first_mut()) {
                newest.created = at;
            }
        },
    },
    PageState {
        name: "backup-save-failed",
        idle: true,
        setup: |s| {
            s.app.page = Page::Backup;
            s.app.backup.start_save();
            s.app.backup.on_saved(Err("Access is denied. (os error 5)".into()));
        },
    },
    PageState {
        name: "backup-disk",
        idle: true,
        setup: |s| {
            // Outside demo mode: the footer names the folder (generically).
            s.app.page = Page::Backup;
            s.app.backup.backup_folder = Some(String::new());
        },
    },
    PageState {
        name: "backup-empty",
        idle: true,
        setup: |s| {
            s.app.page = Page::Backup;
            s.app.backup.backups = Some(Vec::new());
        },
    },
    PageState {
        name: "backup-loading",
        // The spinner turns while the folder is read.
        idle: false,
        setup: |s| {
            s.app.page = Page::Backup;
            s.app.backup.backups = None;
        },
    },
    PageState {
        name: "backup-compare",
        idle: true,
        setup: |s| compare(s, "demo-1"),
    },
    PageState {
        name: "backup-nothing",
        idle: true,
        setup: |s| compare(s, "demo-2"),
    },
    PageState {
        name: "backup-blocked",
        idle: true,
        setup: |s| {
            crate::shot::preload_edits(s.app);
            compare(s, "demo-1");
        },
    },
    PageState {
        name: "backup-warnings",
        idle: true,
        setup: |s| {
            // The mouse changed after the comparison, and the backup is of another
            // profile: both warnings at once.
            compare(s, "demo-1");
            s.app.backup.restore_changed = true;
            if let Some(p) = s.app.backup.restore.as_mut() {
                p.backup_profile = 1;
            }
        },
    },
    PageState {
        name: "backup-read-failed",
        idle: true,
        setup: |s| {
            s.app.page = Page::Backup;
            s.app.backup.ask("demo-1");
            s.app.backup.on_plan(Err("backup file damaged: bad checksum".into()));
        },
    },
];

/// Compare a demo backup with the fake mouse, as a click on its "Restaurar…" does.
fn compare(s: &mut crate::shot::Setup, id: &str) {
    s.app.page = Page::Backup;
    s.app.backup.ask(id);
    s.worker.handle(Cmd::PlanRestore(id.into()));
    s.feed();
}

/// Unix seconds of a local date and time.
fn local_unix(y: i64, m: u32, d: u32, hh: i64, mm: i64, offset_min: i64) -> u64 {
    let secs = days_from_civil(y, m, d) * 86_400 + hh * 3600 + mm * 60 - offset_min * 60;
    u64::try_from(secs).unwrap_or(0)
}

/// "18:40": the local time of day.
fn clock(unix: u64, offset_min: i64) -> String {
    let secs = (unix as i64 + offset_min * 60).rem_euclid(86_400);
    format!("{:02}:{:02}", secs / 3600, (secs % 3600) / 60)
}

/// "Backup salvo às 18:40", with the singular for one o'clock.
fn saved_text(lang: Lang, at: u64, offset_min: i64) -> String {
    let time = clock(at, offset_min);
    lang.fill(if time.starts_with("01:") { S::BackupSavedAtOne } else { S::BackupSaved }, &[&time])
}

/// Each backup as the screen reader names it: its date and profile. Backups of one
/// profile in the same minute (an apply right after a manual save) add the seconds,
/// and a number when they share the second too.
fn spoken_names(lang: Lang, list: &[BackupEntry], offset_min: i64) -> Vec<String> {
    let minutes: Vec<String> = list.iter().map(|b| format_date(lang, b.created, offset_min)).collect();
    /// The backups of `i`'s profile with the same date as it, `i` included.
    fn twins<'a>(list: &'a [BackupEntry], dates: &'a [String], i: usize) -> impl Iterator<Item = usize> + 'a {
        (0..list.len()).filter(move |&j| dates[j] == dates[i] && list[j].profile == list[i].profile)
    }
    let dates: Vec<String> = (0..list.len())
        .map(|i| if twins(list, &minutes, i).count() > 1 { format!("{}:{:02}", minutes[i], list[i].created % 60) } else { minutes[i].clone() })
        .collect();
    (0..list.len())
        .map(|i| {
            let date = if twins(list, &dates, i).count() > 1 {
                format!("{} ({})", dates[i], twins(list, &dates, i).take_while(|&j| j <= i).count())
            } else {
                dates[i].clone()
            };
            lang.fill(S::BackupSpoken, &[&date, &(u16::from(list[i].profile) + 1).to_string()])
        })
        .collect()
}

/// Where backups are kept, as the window shows it: never the user's own folder.
pub(crate) const DISPLAY_FOLDER: &str = r"%LOCALAPPDATA%\rvt\backups";

/// Between a status line's glyph and its text.
const STATUS_GAP: f32 = 6.0;
/// The space between the comparison's columns, and the list's inner padding.
const COLUMN_GAP: f32 = 16.0;
const LIST_PAD: f32 = 12.0;
const LIST_HEAD: f32 = 28.0;
const LIST_ROW: f32 = 36.0;

/// The Backup page's state: the list, the last "save now" result and the restore
/// being compared. The window hands it what the worker reports.
#[derive(Default)]
pub struct BackupPage {
    pub backups: Option<Vec<BackupEntry>>,
    pub utc_offset_min: i64,
    pub backup_msg: Option<Result<String, String>>,
    /// When the last "save now" succeeded (unix seconds): its line shows the time.
    pub saved_at: Option<u64>,
    /// "Save now" was sent and the worker has not answered yet.
    pub saving: bool,
    pub restore: Option<RestorePlan>,
    pub restore_error: Option<String>,
    /// The mouse changed between the restore table and its confirmation.
    pub restore_changed: bool,
    /// Where backups are written (`None` in demo mode: they stay in memory). Only
    /// whether there is one is shown: the window names the folder generically.
    pub backup_folder: Option<String>,
    /// The backup compared last: a comparison that failed shows under its row.
    asked: Option<String>,
    /// A comparison arrived: scroll it into view once.
    reveal: bool,
    /// The keyboard asked for the comparison: its first button takes the focus.
    keyboard: bool,
    /// The row whose "Restaurar…" takes the focus back once its panel closed.
    focus_row: Option<String>,
    /// "Salvar backup" had the focus when it was pressed: it gets it back when enabled.
    focus_save: bool,
    /// The confirming button had the focus: "Cancelar" takes it while the restore runs.
    focus_cancel: bool,
}

impl BackupPage {
    pub fn new(backup_folder: Option<String>) -> BackupPage {
        BackupPage { backup_folder, ..BackupPage::default() }
    }

    /// The worker listed the backups.
    pub fn on_list(&mut self, list: Vec<BackupEntry>, utc_offset_min: i64) {
        self.backups = Some(list);
        self.utc_offset_min = utc_offset_min;
    }

    /// "Save backup now" was sent: the button waits for the answer.
    pub fn start_save(&mut self) {
        self.saving = true;
        self.backup_msg = None;
    }

    /// "Save backup now" ended: the file's path, or the core's reason.
    pub fn on_saved(&mut self, r: Result<String, String>) {
        self.saving = false;
        if r.is_ok() {
            self.saved_at = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).ok().map(|d| d.as_secs());
        }
        self.backup_msg = Some(r.map_err(|e| self.generic(e)));
    }

    /// The worker is gone: a save it was running will never answer.
    pub fn worker_gone(&mut self) {
        self.saving = false;
        self.focus_save = false;
    }

    /// The core's words with the backup folder named generically: its real path holds
    /// the user's name, which the window never shows.
    pub(crate) fn generic(&self, text: String) -> String {
        match self.backup_folder.as_deref() {
            Some(real) if !real.is_empty() => text.replace(real, DISPLAY_FOLDER),
            _ => text,
        }
    }

    /// A comparison with backup `id` was asked for: an old one no longer holds.
    pub fn ask(&mut self, id: &str) {
        self.restore = None;
        self.restore_error = None;
        self.restore_changed = false;
        self.asked = Some(id.to_string());
    }

    /// The comparison with the mouse, or the core's reason it could not be made.
    pub fn on_plan(&mut self, r: Result<RestorePlan, String>) {
        match r {
            Ok(p) => {
                self.restore_error = None;
                self.restore_changed = p.changed;
                self.restore = Some(p);
            }
            Err(e) => self.restore_error = Some(self.generic(e)),
        }
        self.reveal = true;
    }

    /// The mouse was written or switched profile: an open comparison no longer holds.
    pub fn close_plan(&mut self) {
        self.restore = None;
        self.restore_changed = false;
    }
}

/// What the comparison panel's buttons asked for; `keyboard`: the button had the focus.
enum PanelAction {
    /// Cancel or Close.
    Dismiss { keyboard: bool },
    /// Restore backup `id`, expecting exactly these differences.
    Confirm { id: String, expected: Vec<Diff>, keyboard: bool },
}

/// A row with a label, an optional status line and one button at the right. The
/// button's response comes back, so the focus can return to it.
struct ButtonRow<'a> {
    label: &'a str,
    sub: Option<Status<'a>>,
    button: &'a str,
    a11y: &'a str,
    kind: Kind,
    enabled: bool,
    /// Unique in the card: the labels' and the button's ids.
    salt: &'a str,
}

/// The line under a row's label: a glyph (or none) and text in a colour.
struct Status<'a> {
    text: &'a str,
    color: Color32,
    glyph: Option<Glyph>,
}

/// What leads a status line: a result's glyph, or the spinner while work runs.
#[derive(Clone, Copy)]
enum Glyph {
    Icon(Icon),
    Spinner,
}

impl App {
    pub fn page_backup(&mut self, ui: &mut Ui, t: &Tokens) {
        let enabled = self.editable();
        let pending = !self.pending().is_empty();
        // Esc closes the comparison, unless something else owns the keys: a sheet, a
        // text field or an open menu. The focus goes back to the row's button.
        if self.backup.restore.is_some()
            && !self.keys_taken(ui.ctx())
            && !egui::Popup::is_any_open(ui.ctx())
            && ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape))
        {
            self.backup.focus_row = self.backup.restore.as_ref().map(|p| p.id.clone());
            self.backup.close_plan();
        }
        self.save_group(ui, t, enabled);
        ui.add_space(theme::GROUP_GAP);
        let panel = self.saved_group(ui, t, enabled, pending);
        // A comparison (or its failure) that just arrived is scrolled into view once.
        if self.backup.reveal {
            if let Some(mut rect) = panel {
                // The floating bar covers the pane's foot: keep the buttons clear of it.
                if self.bar_state().is_some() {
                    rect.max.y += w::bar_room(ui.ctx());
                }
                ui.scroll_to_rect(rect, None);
            }
            self.backup.reveal = false;
            self.backup.keyboard = false;
        }
    }

    /// "Backup manual": one row with its button and the state of the last save, the
    /// automatic backups and the folder in the footer.
    fn save_group(&mut self, ui: &mut Ui, t: &Tokens, enabled: bool) {
        let saving = self.backup.saving;
        let saved = self.backup.saved_at.map(|at| saved_text(self.lang, at, self.backup.utc_offset_min));
        // The button keeps its words and width: the line under the label says what runs.
        let status = match &self.backup.backup_msg {
            _ if saving => Some(Status { text: self.tr(S::BackupSaving), color: t.text_secondary, glyph: Some(Glyph::Spinner) }),
            Some(Ok(_)) => saved.as_deref().map(|text| Status { text, color: t.success, glyph: Some(Glyph::Icon(Icon::Success)) }),
            Some(Err(_)) => Some(Status { text: self.tr(S::BackupSaveFailed), color: t.danger, glyph: Some(Glyph::Icon(Icon::Error)) }),
            None => None,
        };
        let failure = match &self.backup.backup_msg {
            Some(Err(e)) if !saving => Some(e.clone()),
            _ => None,
        };
        let button = self.tr(S::SaveNow);
        let row = ButtonRow {
            label: self.tr(S::SaveNowLabel),
            sub: status,
            button,
            a11y: button,
            kind: Kind::Neutral,
            enabled: enabled && !saving,
            salt: "backup-save",
        };
        w::section_header(ui, t, self.tr(S::SaveNowCard));
        let r = w::card_group(ui, t, |ui, g| {
            let r = button_row(ui, g, t, &row);
            if let Some(e) = &failure {
                // What to check, then the core's words behind the disclosure.
                inset_region(ui, t, 10, 7, |ui| {
                    w::label(ui, self.tr(S::BackupSaveFailedHint), theme::footnote(), t.text_secondary);
                    ui.add_space(2.0);
                    w::tech_details(ui, t, "backup-save", self.tr(S::TechDetails), e);
                });
            }
            r
        });
        if r.clicked() {
            self.backup.focus_save = r.has_focus();
            self.backup.start_save();
            self.send(Cmd::BackupNow);
        } else if self.backup.focus_save && row.enabled {
            // Disabled while saving, the button lost the focus: give it back.
            r.request_focus();
            self.backup.focus_save = false;
        }
        let auto = self.tr(S::BackupAuto);
        if self.backup.backup_folder.is_some() {
            // The folder's sentence starts a line of its own, right above the path.
            w::section_footer_path(ui, t, &format!("{auto}\n{}", self.tr(S::BackupFolder)), DISPLAY_FOLDER);
        } else {
            w::section_footer(ui, t, &format!("{auto} {}", self.tr(S::BackupMemory)));
        }
    }

    /// "Backups salvos": one row per backup, the comparison under the row it is for.
    /// Returns where the comparison or its failure was drawn.
    fn saved_group(&mut self, ui: &mut Ui, t: &Tokens, enabled: bool, pending: bool) -> Option<Rect> {
        w::section_header(ui, t, self.tr(S::SavedCard));
        let list = match &self.backup.backups {
            None => {
                w::card_group(ui, t, |ui, g| loading_row(ui, g, t, self.tr(S::BackupLoading)));
                return None;
            }
            Some(l) if l.is_empty() => {
                w::card_group(ui, t, |ui, g| message_row(ui, g, t, self.tr(S::BackupEmpty)));
                w::section_footer(ui, t, self.tr(S::BackupEmptyHint));
                return None;
            }
            Some(l) => l.clone(),
        };
        let names = spoken_names(self.lang, &list, self.backup.utc_offset_min);
        let busy = self.busy();
        let mut plan_for = None;
        let mut action = None;
        let mut panel = None;
        // The open comparison says itself why it cannot be confirmed yet.
        let mut blocked_shown = false;
        w::card_group(ui, t, |ui, g| {
            let asked_listed = list.iter().any(|b| self.backup.asked.as_ref() == Some(&b.id));
            for (b, name) in list.iter().zip(&names) {
                let date = format_date(self.lang, b.created, self.backup.utc_offset_min);
                let profile = (u16::from(b.profile) + 1).to_string();
                let sub = match &b.firmware {
                    Some(f) => self.fill(S::BackupEntry, &[&profile, f]),
                    None => self.fill(S::ProfileN, &[&profile]),
                };
                let open = self.backup.restore.as_ref().is_some_and(|p| p.id == b.id);
                let a11y = self.fill(S::RestoreA11y, &[name]);
                let row = ButtonRow {
                    label: &date,
                    sub: Some(Status { text: &sub, color: t.text_secondary, glyph: None }),
                    button: self.tr(S::Restore),
                    a11y: &a11y,
                    kind: Kind::Plain,
                    enabled: enabled && !pending && !open,
                    salt: &b.id,
                };
                let r = button_row(ui, g, t, &row);
                // The focus waits while the row's panel is open or its restore runs.
                if self.backup.focus_row.as_ref() == Some(&b.id) && !open && !busy {
                    if row.enabled {
                        r.request_focus();
                    }
                    self.backup.focus_row = None;
                }
                if r.clicked() {
                    plan_for = Some((b.id.clone(), r.has_focus()));
                }
                if open {
                    let (a, rect, blocked) = self.restore_panel(ui, t, name, pending);
                    action = a;
                    panel = Some(rect);
                    blocked_shown = blocked;
                } else if self.backup.asked.as_ref() == Some(&b.id) {
                    panel = self.read_failed(ui, t).or(panel);
                }
            }
            if !asked_listed {
                panel = self.read_failed(ui, t).or(panel);
            }
        });
        // While the edits are being saved, they are not waiting on the user.
        if pending && !blocked_shown && !busy {
            w::section_footer(ui, t, self.tr(S::RestoreBlocked));
        }
        // "Cancelar" took the focus this pass, if it was to.
        self.backup.focus_cancel = false;
        if let Some((id, keyboard)) = plan_for {
            self.backup.ask(&id);
            self.backup.keyboard = keyboard;
            self.send(Cmd::PlanRestore(id));
        }
        match action {
            Some(PanelAction::Dismiss { keyboard }) => {
                if keyboard {
                    self.backup.focus_row = self.backup.restore.as_ref().map(|p| p.id.clone());
                }
                self.backup.close_plan();
            }
            Some(PanelAction::Confirm { id, expected, keyboard }) => {
                // The table was planned for this profile; nothing is written on another.
                let profile = self.backup.restore.as_ref().map(|p| p.target_profile).or(self.active_profile());
                if let Some(profile) = profile {
                    if keyboard {
                        // The confirming button goes disabled: "Cancelar" holds the focus
                        // while it runs, a new comparison puts it there again, and the row
                        // gets it back once the panel closes.
                        self.backup.focus_cancel = true;
                        self.backup.keyboard = true;
                        self.backup.focus_row = Some(id.clone());
                    }
                    self.backup.restore_changed = false;
                    self.apply = crate::app::ApplyState::Running { total: 0, done: 0, backup: false, waiting: false };
                    self.send(Cmd::Restore { id, expected, profile });
                }
            }
            None => {}
        }
        panel
    }

    /// The comparison could not be made: a notice under the row, the core's words
    /// behind the disclosure. Returns where it was drawn.
    fn read_failed(&self, ui: &mut Ui, t: &Tokens) -> Option<Rect> {
        let e = self.backup.restore_error.as_ref()?;
        Some(inset_region(ui, t, 12, 10, |ui| {
            w::notice(ui, t, Tone::Danger, self.tr(S::RestoreReadFailed), None);
            ui.add_space(8.0);
            w::tech_details(ui, t, "restore-failed", self.tr(S::TechDetails), e);
        }))
    }

    /// The comparison under its row: what changes, the warnings, then Cancel and the
    /// confirming button at the right, as in a sheet. `name` is the backup's spoken
    /// name. Also returns whether the panel said why it cannot be confirmed.
    fn restore_panel(&self, ui: &mut Ui, t: &Tokens, name: &str, pending: bool) -> (Option<PanelAction>, Rect, bool) {
        let mut action = None;
        let Some(plan) = &self.backup.restore else { return (None, ui.cursor(), false) };
        let rows: Vec<(String, String, String)> = plan.diffs.iter().flat_map(|d| describe_diff(self.lang, d)).collect();
        if rows.is_empty() {
            let rect = inset_region(ui, t, 12, 12, |ui| {
                if self.backup.restore_changed {
                    w::notice(ui, t, Tone::Warning, self.tr(S::RestoreChanged), None);
                    ui.add_space(10.0);
                }
                action = self.nothing_line(ui, t);
            });
            return (action, rect, false);
        }
        // Confirming would drop unapplied edits: they must be applied or discarded first.
        let can = self.editable() && !pending;
        // While the edits are being saved, they are not waiting on the user.
        let blocked = pending && !self.busy();
        let rect = inset_region(ui, t, 14, 16, |ui| {
            // The row above shows the date; the spoken title names the backup in full.
            let title = w::galley(ui, self.tr(S::RestorePlanTitleShort), theme::body_semibold(), t.text_primary, ui.available_width().max(1.0));
            let (at, _) = ui.allocate_exact_size(title.size(), Sense::hover());
            w::paint_label_spoken(ui, at, title, t.text_primary, "restore-title", &self.fill(S::RestorePlanTitle, &[name]));
            ui.add_space(2.0);
            w::label(ui, self.tr(S::RestorePlanDesc), theme::footnote(), t.text_secondary);
            let mut notices = Vec::new();
            if self.backup.restore_changed {
                notices.push((Tone::Warning, self.tr(S::RestoreChanged).to_string()));
            }
            if plan.backup_profile != plan.target_profile {
                let a = (u16::from(plan.backup_profile) + 1).to_string();
                let b = (u16::from(plan.target_profile) + 1).to_string();
                notices.push((Tone::Warning, self.fill(S::RestoreOtherProfile, &[&a, &b])));
            }
            if blocked {
                notices.push((Tone::Neutral, self.tr(S::RestoreBlocked).to_string()));
            }
            for (tone, text) in &notices {
                ui.add_space(10.0);
                w::notice(ui, t, *tone, text, None);
            }
            ui.add_space(12.0);
            self.diff_list(ui, t, &rows);
            ui.add_space(16.0);
            let dismiss = self.tr(S::Cancel);
            let confirm = match rows.len() {
                1 => self.tr(S::RestoreOne).to_string(),
                n => self.fill(S::RestoreMany, &[&n.to_string()]),
            };
            let gap = theme::SHEET_BUTTON_GAP;
            let total = w::button_width(ui, dismiss, Kind::Neutral, None) + gap + w::button_width(ui, &confirm, Kind::Primary, None);
            let (line, _) = ui.allocate_exact_size(vec2(ui.available_width(), CONTROL_HEIGHT), Sense::hover());
            let at = Rect::from_min_max(pos2((line.right() - total).max(line.left()), line.top()), line.max);
            w::place(ui, at, Layout::left_to_right(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = gap;
                action = self.dismiss_button(ui, t, dismiss);
                let c = w::button(ui, t, &confirm, Kind::Primary, can);
                if c.clicked() {
                    action = Some(PanelAction::Confirm { id: plan.id.clone(), expected: plan.diffs.clone(), keyboard: c.has_focus() });
                }
            });
        });
        (action, rect, blocked)
    }

    /// Nothing to restore: one line that says so, with "Fechar" at its right.
    fn nothing_line(&self, ui: &mut Ui, t: &Tokens) -> Option<PanelAction> {
        let close = self.tr(S::Close);
        let width = ui.available_width();
        let button_w = w::button_width(ui, close, Kind::Neutral, None);
        let s = Status { text: self.tr(S::RestoreNothing), color: t.text_primary, glyph: Some(Glyph::Icon(Icon::Success)) };
        let text_w = (width - button_w - theme::ROW_GAP).max(1.0);
        let text_h = status_galley(ui, &s, theme::body(), text_w).size().y;
        let (line, _) = ui.allocate_exact_size(vec2(width, text_h.max(CONTROL_HEIGHT)), Sense::hover());
        let text_at = Rect::from_min_size(pos2(line.left(), (line.center().y - text_h / 2.0).round()), vec2(text_w, text_h));
        w::place(ui, text_at, Layout::top_down(Align::Min), |ui| status_line(ui, t, &s, t.success, theme::body(), "restore-nothing"));
        let at = Rect::from_min_max(pos2(line.right() - button_w, line.top()), line.max);
        w::place(ui, at, Layout::left_to_right(Align::Center), |ui| self.dismiss_button(ui, t, close))
    }

    /// "Cancelar" or "Fechar". It takes the focus when the keyboard opened the panel or
    /// confirmed it.
    fn dismiss_button(&self, ui: &mut Ui, t: &Tokens, text: &str) -> Option<PanelAction> {
        let d = w::button(ui, t, text, Kind::Neutral, true);
        if (self.backup.reveal && self.backup.keyboard) || self.backup.focus_cancel {
            d.request_focus();
        }
        d.clicked().then(|| PanelAction::Dismiss { keyboard: d.has_focus() })
    }

    /// The differences as an inset list: the setting, its value on the mouse now and
    /// in the backup. Values are right-aligned in their columns so units line up.
    fn diff_list(&self, ui: &mut Ui, t: &Tokens, rows: &[(String, String, String)]) {
        let head = [self.tr(S::ColSetting), self.tr(S::ColOnMouse), self.tr(S::ColInBackup)];
        let width = ui.available_width();
        let inner = (width - 2.0 * LIST_PAD).max(1.0);
        let column = |head: &str, value: fn(&(String, String, String)) -> &str| {
            let widest = rows.iter().map(|r| w::text_width(ui, value(r), theme::body())).fold(w::text_width(ui, head, theme::footnote()), f32::max);
            widest.min(inner * 0.3).ceil()
        };
        let old_w = column(head[1], |r| &r.1);
        let new_w = column(head[2], |r| &r.2);
        let name_w = (inner - old_w - new_w - 2.0 * COLUMN_GAP).max(1.0);
        let names: Vec<Arc<Galley>> = rows.iter().map(|r| w::galley(ui, r.0.as_str(), theme::body(), t.text_primary, name_w)).collect();
        let heights: Vec<f32> = names.iter().map(|g| (g.size().y + 16.0).max(LIST_ROW)).collect();
        let (rect, _) = ui.allocate_exact_size(vec2(width, LIST_HEAD + heights.iter().sum::<f32>()), Sense::hover());
        ui.painter().rect_filled(rect, CornerRadius::same(theme::CONTROL_RADIUS), t.fill);
        let x = rect.left() + LIST_PAD;
        let new_right = rect.right() - LIST_PAD;
        let old_right = new_right - new_w - COLUMN_GAP;
        // The heading is decoration: each row says all three in its spoken name.
        let p = ui.painter().clone();
        let head_y = rect.top() + LIST_HEAD / 2.0;
        for (i, text) in head.iter().enumerate() {
            let g = w::galley_clamped(ui, text, theme::footnote(), t.text_secondary, [name_w, old_w, new_w][i].max(1.0), 1);
            let left = [x, old_right - g.size().x, new_right - g.size().x][i];
            p.galley(pos2(left, top_for(&g, head_y)), g, t.text_secondary);
        }
        let mut y = rect.top() + LIST_HEAD;
        for (i, ((name, old, new), g)) in rows.iter().zip(names).enumerate() {
            p.hline(x..=rect.right(), y + 0.5, t.hairline());
            let cy = y + heights[i] / 2.0;
            let spoken = self.fill(S::RestoreDiffA11y, &[name, old, new]);
            let at = Rect::from_min_size(pos2(x, top_for(&g, cy)), g.size());
            w::paint_label_spoken(ui, at, g, t.text_primary, &format!("diff-{i}"), &spoken);
            for (text, right, col_w, color) in [(old, old_right, old_w, t.text_secondary), (new, new_right, new_w, t.text_primary)] {
                let g = w::galley_clamped(ui, text, theme::body(), color, col_w.max(1.0), 1);
                p.galley(pos2(right - g.size().x, top_for(&g, cy)), g, color);
            }
            y += heights[i];
        }
    }
}

/// Where a galley's top goes to centre it on `cy`: whole pixels, a half pixel up
/// (Inter's line box has more room below the baseline).
fn top_for(g: &Galley, cy: f32) -> f32 {
    (cy - g.size().y / 2.0 - 0.5).round()
}

/// A row of `Group` with a label, an optional status line under it and one button at
/// the right; the label column wraps before the button.
fn button_row(ui: &mut Ui, g: &mut Group, t: &Tokens, row: &ButtonRow) -> Response {
    let width = ui.available_width();
    let button_w = w::button_width(ui, row.button, row.kind, None);
    let text_w = (width - 2.0 * ROW_PAD_X - button_w - theme::ROW_GAP).max(40.0);
    let label = w::galley(ui, row.label, theme::body(), t.text_primary, text_w);
    let sub_h = row.sub.as_ref().map_or(0.0, |s| status_galley(ui, s, theme::footnote(), text_w).size().y + 1.0);
    let text_h = label.size().y + sub_h;
    let pad = if row.sub.is_some() { theme::ROW_PAD_Y } else { 12.0 };
    let height = (text_h + 2.0 * pad).max(theme::ROW_MIN_HEIGHT);
    g.custom(ui, height, ROW_PAD_X, |ui, rect| {
        let x = rect.left() + ROW_PAD_X;
        let top = (rect.center().y - text_h / 2.0).round();
        let label_h = label.size().y;
        w::paint_label(ui, Rect::from_min_size(pos2(x, top), label.size()), label, t.text_primary, &format!("{}-label", row.salt));
        if let Some(s) = &row.sub {
            let r = Rect::from_min_size(pos2(x, top + label_h + 1.0), vec2(text_w, sub_h));
            w::place(ui, r, Layout::top_down(Align::Min), |ui| status_line(ui, t, s, s.color, theme::footnote(), &format!("{}-sub", row.salt)));
        }
        // A plain button's text ends on the values' trailing edge; its padding (and
        // hover fill) reaches into the row's, as button_flush does on the leading side.
        let overhang = if matches!(row.kind, Kind::Plain) { ((button_w - w::text_width(ui, row.button, row.kind.font())) / 2.0).round() } else { 0.0 };
        let right = rect.right() - ROW_PAD_X + overhang;
        let at = Rect::from_min_max(pos2(right - button_w, rect.top()), pos2(right, rect.bottom()));
        ui.push_id(row.salt, |ui| w::place(ui, at, Layout::left_to_right(Align::Center), |ui| w::button_a11y(ui, t, row.button, row.a11y, row.kind, row.enabled)))
            .inner
    })
}

/// A status glyph two points larger than its text: 14 beside a footnote, 16 beside body.
fn status_glyph(font: &FontId) -> f32 {
    font.size + 2.0
}

/// The status text laid out beside its glyph.
fn status_galley(ui: &Ui, s: &Status, font: FontId, width: f32) -> Arc<Galley> {
    let lead = if s.glyph.is_some() { status_glyph(&font) + STATUS_GAP } else { 0.0 };
    w::galley(ui, s.text, font, s.color, (width - lead).max(1.0))
}

/// A glyph (in `glyph_color`) and its text, wrapped to the width at hand; the glyph
/// sits on the first line. The spinner is named by the text, as the work it shows.
fn status_line(ui: &mut Ui, t: &Tokens, s: &Status, glyph_color: Color32, font: FontId, salt: &str) {
    let width = ui.available_width();
    let size = status_glyph(&font);
    let g = status_galley(ui, s, font, width);
    let (rect, _) = ui.allocate_exact_size(vec2(width, g.size().y), Sense::hover());
    let mut x = rect.left();
    if let Some(glyph) = s.glyph {
        let first = g.rows.first().map_or(g.size().y, |r| r.size.y);
        let c = pos2(x + size / 2.0, rect.top() + first / 2.0);
        match glyph {
            Glyph::Icon(icon) => icons::paint(ui.painter(), c, size, icon, glyph_color),
            Glyph::Spinner => {
                w::place(ui, Rect::from_center_size(c, Vec2::splat(size)), Layout::left_to_right(Align::Center), |ui| w::spinner(ui, t, size, s.text));
            }
        }
        x += size + STATUS_GAP;
    }
    w::paint_label(ui, Rect::from_min_size(pos2(x, rect.top()), g.size()), g, s.color, salt);
}

/// The list while the folder is read: work without steps, so the spinner and then
/// what is read, as on Perfis.
fn loading_row(ui: &mut Ui, g: &mut Group, t: &Tokens, text: &str) {
    g.custom(ui, theme::ROW_MIN_HEIGHT, ROW_PAD_X, |ui, r| {
        let spin = Rect::from_center_size(pos2(r.left() + ROW_PAD_X + theme::SPINNER / 2.0, r.center().y), Vec2::splat(theme::SPINNER));
        w::place(ui, spin, Layout::left_to_right(Align::Center), |ui| w::spinner(ui, t, theme::SPINNER, text));
        let text_x = ROW_PAD_X + theme::SPINNER + 8.0;
        let gl = w::galley(ui, text, theme::body(), t.text_secondary, (r.width() - text_x - ROW_PAD_X).max(1.0));
        let at = Rect::from_min_size(pos2(r.left() + text_x, (r.center().y - gl.size().y / 2.0).round()), gl.size());
        w::paint_label(ui, at, gl, t.text_secondary, "backup-loading");
    });
}

/// One row of secondary text: why the list is empty.
fn message_row(ui: &mut Ui, g: &mut Group, t: &Tokens, text: &str) {
    let width = ui.available_width();
    let gl = w::galley(ui, text, theme::body(), t.text_secondary, (width - 2.0 * ROW_PAD_X).max(1.0));
    let height = (gl.size().y + 24.0).max(theme::ROW_MIN_HEIGHT);
    g.custom(ui, height, ROW_PAD_X, |ui, r| {
        let at = Rect::from_min_size(pos2(r.left() + ROW_PAD_X, (r.center().y - gl.size().y / 2.0).round()), gl.size());
        w::paint_label(ui, at, gl, t.text_secondary, "backup-message");
    });
}

/// Content under a row of the card, inside it: a separator from the row text's edge,
/// then `add` inset by the row padding. Returns its rect.
fn inset_region(ui: &mut Ui, t: &Tokens, top: i8, bottom: i8, add: impl FnOnce(&mut Ui)) -> Rect {
    let left = ui.cursor().left();
    let width = ui.available_width();
    let y = ui.cursor().top();
    ui.painter().hline(left + ROW_PAD_X..=left + width, y + 0.5, t.hairline());
    let pad = ROW_PAD_X as i8;
    let shown = Frame::new().inner_margin(Margin { left: pad, right: pad, top, bottom }).show(ui, |ui| {
        ui.set_width((width - 2.0 * ROW_PAD_X).max(1.0));
        ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
        add(ui);
    });
    shown.response.rect
}

#[cfg(test)]
mod tests {
    use super::{DISPLAY_FOLDER, clock, saved_text, spoken_names};
    use crate::app::Dialog;
    use crate::i18n::{Lang, S};
    use crate::pages::describe_diff;
    use crate::shot::tests::{Harness, Role};
    use crate::app::Conn;
    use crate::worker::{BackupEntry, Cmd, Diff, Ev, FailKind, Failure, Op, RestorePlan};
    use std::sync::mpsc::channel;
    use eframe::egui::{Key, Modifiers};

    /// The page in Portuguese with the demo's two backups listed.
    fn page() -> Harness {
        let h = Harness::new("backup", "normal");
        h.sent();
        h
    }

    /// "Restaurar…"'s spoken name on the row of backup `id`.
    fn restore_name(h: &Harness, id: &str) -> String {
        let list = h.app.backup.backups.as_ref().expect("the backups are listed");
        let i = list.iter().position(|b| b.id == id).expect("the backup is listed");
        Lang::Pt.fill(S::RestoreA11y, &[&spoken_names(Lang::Pt, list, h.app.backup.utc_offset_min)[i]])
    }

    /// The comparison the worker would send for `id`: two settings differ.
    fn plan(id: &str, target_profile: u8) -> RestorePlan {
        let diffs = vec![
            Diff { offset: rvt::profile::OFF_SLEEP, old: vec![50], new: vec![10] },
            Diff { offset: rvt::profile::OFF_POLLING, old: vec![0x80], new: vec![0x01] },
        ];
        RestorePlan { id: id.into(), backup_profile: 0, target_profile, diffs, changed: false }
    }

    /// Ask for the comparison of `id` with a click, and hand the window the worker's answer.
    fn open(h: &mut Harness, id: &str) {
        h.sent();
        let name = restore_name(h, id);
        let restore = h.find(Role::Button, &name).expect("the row's Restaurar…");
        h.click(&restore);
        assert!(matches!(h.sent().as_slice(), [Cmd::PlanRestore(x)] if x == id));
        h.app.on_event(Ev::RestorePlan(plan(id, 0)));
        h.step(vec![]);
    }

    /// "Salvar backup" sends one command and waits disabled, with a spinner and
    /// "Salvando backup…" under the label, then says when it saved: the time, not the path.
    #[test]
    fn save_now_waits_and_then_shows_the_time() {
        let mut h = page();
        let save = h.find(Role::Button, "Salvar backup").expect("the save button");
        assert!(save.enabled);
        h.click(&save);
        assert!(matches!(h.sent().as_slice(), [Cmd::BackupNow]));
        let waiting = h.find(Role::Button, "Salvar backup").expect("the button keeps its words");
        assert!(!waiting.enabled, "disabled while the save runs");
        assert!(h.find(Role::ProgressIndicator, Lang::Pt.tr(S::BackupSaving)).is_some(), "the spinner");
        assert!(h.find(Role::Label, Lang::Pt.tr(S::BackupSaving)).is_some(), "the status line");
        h.click(&waiting);
        assert!(h.sent().is_empty(), "a second click sends nothing");
        h.app.on_event(Ev::BackupSaved("demo-3".into()));
        let at = h.app.backup.saved_at.expect("the time of the save");
        let line = saved_text(Lang::Pt, at, h.app.backup.utc_offset_min);
        assert!(h.find(Role::Label, &line).is_some(), "{line}");
        assert!(!h.nodes().iter().any(|n| n.name.contains("demo-3")), "the file is not named");
        assert!(h.find(Role::Button, "Salvar backup").is_some_and(|b| b.enabled));
        assert!(h.find(Role::ProgressIndicator, Lang::Pt.tr(S::BackupSaving)).is_none(), "the spinner is gone");
    }

    /// One o'clock takes the singular: "à 01:05", and "às" at every other hour.
    #[test]
    fn the_saved_line_agrees_with_the_hour() {
        let at = |hh: u64, mm: u64| hh * 3600 + mm * 60;
        assert_eq!(saved_text(Lang::Pt, at(1, 5), 0), "Backup salvo à 01:05");
        assert_eq!(saved_text(Lang::Pt, at(0, 30), 0), "Backup salvo às 00:30");
        assert_eq!(saved_text(Lang::Pt, at(18, 40), 0), "Backup salvo às 18:40");
        assert_eq!(saved_text(Lang::En, at(1, 5), 0), "Backup saved at 01:05");
        assert_eq!(clock(at(1, 5), 0), "01:05");
    }

    /// The worker stopped while a save ran: once it is back, "Salvar backup" works again
    /// instead of waiting for an answer that never comes.
    #[test]
    fn a_stopped_worker_ends_the_save() {
        let mut h = page();
        let save = h.find(Role::Button, "Salvar backup").expect("the save button");
        h.click(&save);
        assert!(h.app.backup.saving);
        // A worker whose thread is gone: its event channel is closed.
        let (tx, _cmds) = channel();
        let (events, rx) = channel::<Ev>();
        drop(events);
        h.app.connect_worker(tx, rx);
        h.step(vec![]);
        assert!(matches!(h.app.conn, Conn::Stopped(_)));
        // "Tentar de novo" started a new one, and the mouse answered.
        let (tx, _cmds) = channel();
        let (_events, rx) = channel::<Ev>();
        h.app.connect_worker(tx, rx);
        h.app.conn = Conn::Connected;
        h.step(vec![]);
        assert!(h.find(Role::Button, "Salvar backup").is_some_and(|b| b.enabled));
        assert!(h.find(Role::ProgressIndicator, Lang::Pt.tr(S::BackupSaving)).is_none());
    }

    /// A failed save says so in today's words; the core's reason waits behind the
    /// disclosure, and the button works again.
    #[test]
    fn a_failed_save_shows_the_words_and_the_details() {
        let mut h = page();
        let save = h.find(Role::Button, "Salvar backup").expect("the save button");
        h.click(&save);
        let fail = Failure { op: Op::Backup, kind: FailKind::Io, message: "Access is denied. (os error 5)".into(), offset: None };
        h.app.on_event(Ev::Failed(fail));
        assert!(h.find(Role::Label, Lang::Pt.tr(S::BackupSaveFailed)).is_some());
        assert!(h.find(Role::Label, Lang::Pt.tr(S::BackupSaveFailedHint)).is_some());
        let details = h.find(Role::DisclosureTriangle, Lang::Pt.tr(S::TechDetails)).expect("the details");
        assert_eq!(details.expanded, Some(false));
        assert!(h.find(Role::Button, "Salvar backup").is_some_and(|b| b.enabled));
    }

    /// The keyboard keeps its place: Enter on "Salvar backup" saves, and the focus is
    /// back on the button when the save ends.
    #[test]
    fn the_focus_returns_to_the_save_button() {
        let mut h = page();
        h.tab_to("Salvar backup");
        h.key(Key::Enter, Modifiers::NONE);
        assert!(matches!(h.sent().as_slice(), [Cmd::BackupNow]));
        h.app.on_event(Ev::BackupSaved("demo-3".into()));
        h.step(vec![]);
        h.step(vec![]);
        assert_eq!(h.focused_name().as_deref(), Some("Salvar backup"));
    }

    /// Each backup's "Restaurar…" names the backup by its date; with pending edits
    /// every one is disabled and the footer says why.
    #[test]
    fn each_row_names_its_backup() {
        let mut h = page();
        for id in ["demo-1", "demo-2"] {
            let name = restore_name(&h, id);
            assert!(h.find(Role::Button, &name).is_some_and(|b| b.enabled), "{name}");
        }
        crate::shot::preload_edits(&mut h.app);
        let name = restore_name(&h, "demo-1");
        assert!(h.find(Role::Button, &name).is_some_and(|b| !b.enabled));
        assert!(h.find(Role::Label, Lang::Pt.tr(S::RestoreBlocked)).is_some());
    }

    /// While the edits are being saved to the mouse, the footer does not ask to apply
    /// or discard them.
    #[test]
    fn saving_the_edits_does_not_ask_to_apply_them() {
        let mut h = Harness::new("backup", "applying");
        assert!(h.app.busy() && !h.app.pending().is_empty(), "edits being saved");
        assert!(h.find(Role::Label, Lang::Pt.tr(S::RestoreBlocked)).is_none());
    }

    /// The comparison lists each setting with both values, and "Restaurar 2
    /// configurações" sends the old command with the table it showed, for the profile
    /// it was planned on.
    #[test]
    fn the_comparison_confirms_through_the_old_command() {
        let mut h = page();
        let name = restore_name(&h, "demo-1");
        let restore = h.find(Role::Button, &name).expect("Restaurar…");
        h.click(&restore);
        h.sent();
        // Planned on profile 3: that is where it is written, whatever the window thinks.
        h.app.on_event(Ev::RestorePlan(plan("demo-1", 2)));
        let p = plan("demo-1", 2);
        for d in &p.diffs {
            for (field, old, new) in describe_diff(Lang::Pt, d) {
                let spoken = Lang::Pt.fill(S::RestoreDiffA11y, &[&field, &old, &new]);
                assert!(h.find(Role::Label, &spoken).is_some(), "{spoken}");
            }
        }
        assert!(h.find(Role::Button, &name).is_some_and(|b| !b.enabled), "the open row's button waits");
        let confirm = h.find(Role::Button, &Lang::Pt.fill(S::RestoreMany, &["2"])).expect("the confirming button");
        h.click(&confirm);
        assert!(matches!(h.sent().as_slice(), [Cmd::Restore { id, expected, profile: 2 }] if id == "demo-1" && *expected == p.diffs));
        assert!(h.app.busy());
    }

    /// Nothing to change: the panel says so and offers only "Fechar".
    #[test]
    fn nothing_to_restore_offers_only_close() {
        let mut h = page();
        let name = restore_name(&h, "demo-2");
        let restore = h.find(Role::Button, &name).expect("Restaurar…");
        h.click(&restore);
        h.app.on_event(Ev::RestorePlan(RestorePlan { id: "demo-2".into(), backup_profile: 0, target_profile: 0, diffs: Vec::new(), changed: false }));
        assert!(h.find(Role::Label, Lang::Pt.tr(S::RestoreNothing)).is_some());
        assert!(h.find(Role::Label, Lang::Pt.tr(S::RestorePlanTitleShort)).is_none(), "no title: there is nothing to restore");
        assert!(h.find(Role::Button, "Cancelar").is_none());
        let close = h.find(Role::Button, "Fechar").expect("Fechar");
        h.click(&close);
        assert!(h.app.backup.restore.is_none());
    }

    /// Cancel closes the comparison; so does Esc, and the focus then goes back to the
    /// row's "Restaurar…".
    #[test]
    fn cancel_and_esc_close_the_comparison() {
        let mut h = page();
        open(&mut h, "demo-1");
        let cancel = h.find(Role::Button, "Cancelar").expect("Cancelar");
        h.click(&cancel);
        assert!(h.app.backup.restore.is_none());
        open(&mut h, "demo-1");
        h.key(Key::Escape, Modifiers::NONE);
        assert!(h.app.backup.restore.is_none(), "Esc closes it");
        h.step(vec![]);
        assert_eq!(h.focused_name(), Some(restore_name(&h, "demo-1")));
    }

    /// Opened from the keyboard, the comparison takes the focus on "Cancelar"; Esc
    /// brings it back to the row.
    #[test]
    fn the_keyboard_goes_into_the_comparison_and_back() {
        let mut h = page();
        let name = restore_name(&h, "demo-1");
        h.tab_to(&name);
        h.key(Key::Enter, Modifiers::NONE);
        assert!(matches!(h.sent().as_slice(), [Cmd::PlanRestore(x)] if x == "demo-1"));
        h.app.on_event(Ev::RestorePlan(plan("demo-1", 0)));
        h.step(vec![]);
        h.step(vec![]);
        assert_eq!(h.focused_name().as_deref(), Some("Cancelar"));
        h.key(Key::Escape, Modifiers::NONE);
        h.step(vec![]);
        assert_eq!(h.focused_name(), Some(name));
    }

    /// Esc belongs to a sheet while one is open: the comparison stays.
    #[test]
    fn esc_leaves_the_comparison_while_a_sheet_is_open() {
        let mut h = page();
        open(&mut h, "demo-1");
        h.app.dialog = Some(Dialog::DeleteMacro { n: 0 });
        h.step(vec![]);
        h.key(Key::Escape, Modifiers::NONE);
        assert!(h.app.backup.restore.is_some());
    }

    /// The comparison closes when the mouse is written or switches profile, as before.
    #[test]
    fn writes_and_profile_switches_close_the_comparison() {
        let mut h = page();
        open(&mut h, "demo-1");
        h.app.on_event(Ev::Applied { commit: rvt::device::CommitOutcome::Skipped, written: 0 });
        assert!(h.app.backup.restore.is_none());
        open(&mut h, "demo-1");
        let block = h.app.connection.as_ref().map(|c| c.block.clone()).unwrap_or_default();
        h.app.on_event(Ev::Profile { profile_no: 1, block });
        assert!(h.app.backup.restore.is_none());
    }

    /// A comparison that failed says so under its row, with the details.
    #[test]
    fn a_failed_comparison_shows_under_its_row() {
        let mut h = page();
        let name = restore_name(&h, "demo-1");
        let restore = h.find(Role::Button, &name).expect("Restaurar…");
        h.click(&restore);
        let fail = Failure { op: Op::PlanRestore, kind: FailKind::Invalid, message: "bad checksum".into(), offset: None };
        h.app.on_event(Ev::Failed(fail));
        assert!(h.find(Role::Label, Lang::Pt.tr(S::RestoreReadFailed)).is_some());
        assert!(h.find(Role::DisclosureTriangle, Lang::Pt.tr(S::TechDetails)).is_some());
        assert!(h.find(Role::Button, &name).is_some_and(|b| b.enabled), "Restaurar… tries again");
    }

    /// The panel's visible title leaves the date to its row; its spoken title names the
    /// backup. With pending edits the reason shows once, inside the panel.
    #[test]
    fn the_panel_names_its_backup_and_says_once_why_it_waits() {
        let mut h = page();
        open(&mut h, "demo-1");
        let list = h.app.backup.backups.clone().expect("listed");
        let i = list.iter().position(|b| b.id == "demo-1").expect("demo-1");
        let title = Lang::Pt.fill(S::RestorePlanTitle, &[&spoken_names(Lang::Pt, &list, h.app.backup.utc_offset_min)[i]]);
        assert!(h.find(Role::Label, &title).is_some(), "{title}");
        crate::shot::preload_edits(&mut h.app);
        let blocked = Lang::Pt.tr(S::RestoreBlocked);
        assert_eq!(h.nodes().iter().filter(|n| n.name == blocked).count(), 1);
        h.key(Key::Escape, Modifiers::NONE);
        assert!(h.app.backup.restore.is_none());
        assert_eq!(h.nodes().iter().filter(|n| n.name == blocked).count(), 1, "the footer says it once the panel closed");
    }

    /// While the edits are being saved, the open panel does not ask to apply them
    /// either; its confirming button still waits.
    #[test]
    fn the_open_panel_does_not_ask_to_apply_edits_being_saved() {
        let mut h = page();
        open(&mut h, "demo-1");
        crate::shot::preload_edits(&mut h.app);
        h.app.apply = crate::app::ApplyState::Running { total: 0, done: 0, backup: false, waiting: false };
        h.step(vec![]);
        let blocked = Lang::Pt.tr(S::RestoreBlocked);
        assert_eq!(h.nodes().iter().filter(|n| n.name == blocked).count(), 0);
        let n = h.app.backup.restore.as_ref().expect("the panel stays open").diffs.iter().flat_map(|d| describe_diff(Lang::Pt, d)).count();
        let confirm = if n == 1 { Lang::Pt.tr(S::RestoreOne).to_string() } else { Lang::Pt.fill(S::RestoreMany, &[&n.to_string()]) };
        assert!(h.find(Role::Button, &confirm).is_some_and(|b| !b.enabled), "{confirm}");
    }

    /// No backups: one short row, and the footer says where they come from.
    #[test]
    fn the_empty_list_explains_itself_in_the_footer() {
        let mut h = page();
        h.app.on_event(Ev::Backups { list: Vec::new(), utc_offset_min: 0 });
        assert!(h.find(Role::Label, Lang::Pt.tr(S::BackupEmpty)).is_some());
        assert!(h.find(Role::Label, Lang::Pt.tr(S::BackupEmptyHint)).is_some());
    }

    /// Backups that share a minute get different spoken names: by profile, then by the
    /// seconds, then by a number.
    #[test]
    fn same_minute_backups_have_distinct_names() {
        let entry = |id: &str, created: u64, profile: u8| BackupEntry { id: id.into(), created, profile, firmware: None };
        let t0 = 1_700_000_000;
        let list = vec![entry("a", t0, 0), entry("b", t0 + 10, 1), entry("c", t0 + 10, 0), entry("d", t0 + 10, 0), entry("e", t0 + 3600, 0)];
        let names = spoken_names(Lang::Pt, &list, 0);
        assert_eq!(names[0], "14/11/2023 22:13:20, perfil 1");
        assert_eq!(names[1], "14/11/2023 22:13, perfil 2");
        assert_eq!(names[2], "14/11/2023 22:13:30 (1), perfil 1");
        assert_eq!(names[3], "14/11/2023 22:13:30 (2), perfil 1");
        assert_eq!(names[4], "14/11/2023 23:13, perfil 1");
        let mut h = page();
        h.app.on_event(Ev::Backups { list: list.clone(), utc_offset_min: 0 });
        let buttons: Vec<String> = h.nodes().into_iter().filter(|n| n.role == Role::Button && n.name.starts_with("Restaurar o backup")).map(|n| n.name).collect();
        assert_eq!(buttons.len(), list.len());
        for n in &buttons {
            assert_eq!(buttons.iter().filter(|m| *m == n).count(), 1, "{n}");
        }
    }

    /// The core names files by their real path, which holds the user's name: the window
    /// shows the generic folder instead, for a failed save and a failed comparison.
    #[test]
    fn errors_never_show_the_real_folder() {
        let real = r"C:\Users\alice\AppData\Local\rvt\backups";
        let mut h = page();
        h.app.backup.backup_folder = Some(real.into());
        let save = h.find(Role::Button, "Salvar backup").expect("the save button");
        h.click(&save);
        let message = format!(r"cannot write backup {real}\profile1-1.txt: Access is denied. (os error 5)");
        h.app.on_event(Ev::Failed(Failure { op: Op::Backup, kind: FailKind::Io, message, offset: None }));
        let name = restore_name(&h, "demo-1");
        let restore = h.find(Role::Button, &name).expect("Restaurar…");
        h.click(&restore);
        let message = format!(r"cannot read backup {real}\profile1-0.txt: bad checksum");
        h.app.on_event(Ev::Failed(Failure { op: Op::PlanRestore, kind: FailKind::Invalid, message, offset: None }));
        h.step(vec![]);
        // Open both disclosures.
        for _ in 0..2 {
            let closed = h.nodes().into_iter().find(|n| n.role == Role::DisclosureTriangle && n.expanded == Some(false)).expect("a closed disclosure");
            h.click(&closed);
        }
        let nodes = h.nodes();
        assert!(!nodes.iter().any(|n| n.name.contains("alice")), "the user's folder is shown");
        let shown = nodes.iter().filter(|n| n.name.contains(DISPLAY_FOLDER) && n.name.contains("profile1-")).count();
        assert_eq!(shown, 2, "both reasons name the folder generically");
    }

    /// Confirmed from the keyboard, the restore keeps the focus: on "Cancelar" while it
    /// runs and when the mouse changed, then on the row once the panel closes.
    #[test]
    fn the_keyboard_keeps_its_place_through_a_restore() {
        let mut h = page();
        let name = restore_name(&h, "demo-1");
        open(&mut h, "demo-1");
        let confirm = Lang::Pt.fill(S::RestoreMany, &["2"]);
        h.tab_to(&confirm);
        h.key(Key::Enter, Modifiers::NONE);
        assert!(matches!(h.sent().as_slice(), [Cmd::Restore { .. }]));
        h.step(vec![]);
        assert_eq!(h.focused_name().as_deref(), Some("Cancelar"), "while the restore runs");
        // The mouse changed: nothing was written, a new comparison came back.
        h.app.on_event(Ev::RestorePlan(RestorePlan { changed: true, ..plan("demo-1", 0) }));
        h.step(vec![]);
        h.step(vec![]);
        assert!(h.find(Role::Label, Lang::Pt.tr(S::RestoreChanged)).is_some());
        assert_eq!(h.focused_name().as_deref(), Some("Cancelar"), "after the new comparison");
        h.tab_to(&confirm);
        h.key(Key::Enter, Modifiers::NONE);
        assert!(matches!(h.sent().as_slice(), [Cmd::Restore { .. }]));
        h.app.on_event(Ev::Applied { commit: rvt::device::CommitOutcome::Skipped, written: 2 });
        h.step(vec![]);
        h.step(vec![]);
        assert!(h.app.backup.restore.is_none());
        assert_eq!(h.focused_name(), Some(name), "back on the row");
    }

    /// Writing files says "salvar" too: "gravar" is only for recording a macro.
    #[test]
    fn backups_are_saved_not_recorded() {
        for k in [S::BackupAuto, S::BackupEmpty, S::BackupEmptyHint, S::BackupSaveFailed, S::BackupSaveFailedHint, S::RestoreChanged, S::FileBackups] {
            assert!(!k.pt().to_lowercase().contains("grav"), "{k:?}: {}", k.pt());
        }
    }
}