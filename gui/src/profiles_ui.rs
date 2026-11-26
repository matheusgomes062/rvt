//! The Profiles page and the small sheets: switch with pending edits, create,
//! rename, delete, delete a macro, leave an unsaved macro. Every operation goes
//! through the core's profile and macro functions in the worker.

use crate::app::{App, Page, Task};
use crate::i18n::{Lang, S};
use crate::icons::{self, Icon};
use crate::macro_ui::{NAME_NEAR, name_check};
use crate::shot::{PageState, Setup};
use crate::theme::{self, Tokens};
use crate::widgets::{self as w, Group, Kind, Tile, TileContent, Tone};
use crate::worker::{Cmd, Ev, FailKind, Failure, MacroOp, MacroPhase, Op, ProfileDone, ProfileOp};
use eframe::egui::accesskit::Live;
use eframe::egui::{self, Align, Id, Key, Layout, Rect, Sense, Ui, UiBuilder, Vec2, pos2, vec2};
use rvt::buttons::Action;
use rvt::macro_dev::MacroEntry;
use rvt::profile;
use rvt::profiles::ProfileEntry;

/// A small confirmation or input dialog.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Dialog {
    /// Switch to `target`, but the draft holds edits: apply or discard them first.
    SwitchPending { target: u8 },
    CreateProfile { n: u8, name: String, copy: bool },
    RenameProfile { n: u8, name: String },
    DeleteProfile { n: u8 },
    DeleteMacro { n: usize },
    /// The macro being edited has unsaved changes and the user wants to go elsewhere.
    LeaveMacro { to: LeaveTo },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LeaveTo {
    Page(Page),
    Macro(usize),
    /// Back from the macro's detail view to the list of macros.
    List,
}

/// Screenshot states of this page (`--state`).
pub const SHOT_STATES: &[PageState] = &[
    PageState {
        name: "create",
        idle: true,
        setup: |s| {
            s.app.page = Page::Profiles;
            s.app.dialog = Some(Dialog::CreateProfile { n: 2, name: "Jogos".into(), copy: true });
        },
    },
    PageState {
        name: "delete",
        idle: true,
        setup: |s| {
            s.app.page = Page::Profiles;
            s.app.dialog = Some(Dialog::DeleteProfile { n: 1 });
        },
    },
    PageState {
        name: "rename",
        idle: true,
        setup: |s| {
            s.app.page = Page::Profiles;
            let name = s.app.profile_name(1).unwrap_or_default();
            s.app.dialog = Some(Dialog::RenameProfile { n: 1, name });
        },
    },
    PageState {
        name: "name-invalid",
        idle: true,
        setup: |s| {
            // Only spaces: the core takes no empty name.
            s.app.page = Page::Profiles;
            s.app.dialog = Some(Dialog::CreateProfile { n: 2, name: "   ".into(), copy: false });
        },
    },
    PageState {
        name: "name-long",
        idle: true,
        setup: |s| {
            // Past the 16 bytes the mouse keeps: the warning shows the cut name.
            s.app.page = Page::Profiles;
            s.app.dialog = Some(Dialog::CreateProfile { n: 2, name: "Jogos de corrida 2".into(), copy: true });
        },
    },
    PageState {
        name: "switch-pending",
        idle: true,
        setup: |s| {
            s.app.page = Page::Profiles;
            crate::shot::preload_edits(s.app);
            s.app.request_switch(1);
        },
    },
    PageState {
        name: "switch-pending-one",
        idle: true,
        setup: |s| {
            s.app.page = Page::Profiles;
            if let Some(d) = s.app.draft.as_mut() {
                d.set_dpi_x(1, 1000);
            }
            s.app.recompute_pending();
            s.app.request_switch(1);
        },
    },
    PageState {
        name: "switch-pending-rule",
        idle: true,
        setup: |s| {
            // A broken button rule blocks applying: only discarding is offered.
            s.app.page = Page::Profiles;
            if let Some(d) = s.app.draft.as_mut() {
                d.buttons[0] = Action::Key(0x04);
            }
            s.app.recompute_pending();
            s.app.request_switch(1);
        },
    },
    PageState { name: "profiles-full", idle: true, setup: fill_every_slot },
    PageState {
        name: "profiles-reading",
        // The spinner turns while the list is read.
        idle: false,
        setup: |s| {
            s.app.page = Page::Profiles;
            s.app.profiles = None;
        },
    },
    PageState {
        name: "profiles-read-failed",
        idle: true,
        setup: |s| {
            // The list read failed (a mouse that fell asleep right after connecting).
            s.app.page = Page::Profiles;
            s.app.profiles = None;
            s.app.on_event(Ev::Failed(Failure { op: Op::Profile, kind: FailKind::Io, message: "profile list: no answer".into(), offset: None }));
        },
    },
    PageState {
        name: "delete-active",
        idle: true,
        setup: |s| {
            s.app.page = Page::Profiles;
            s.worker.handle(Cmd::SwitchProfile(1));
            s.feed();
            s.app.task_outcome = None;
            s.app.dialog = Some(Dialog::DeleteProfile { n: 1 });
        },
    },
    PageState {
        name: "profiles-error",
        idle: true,
        setup: |s| {
            // A delete that the mouse did not finish: the bar's words, the core's detail here.
            s.app.page = Page::Profiles;
            let text = s.lang.tr(S::DeleteFailed).to_string();
            s.app.task_outcome = Some((Icon::Error, text, Some("profile 2: the name was not cleared after 3 checks".into())));
        },
    },
    PageState {
        name: "delete-macro-sheet",
        idle: true,
        setup: |s| {
            s.app.page = Page::Macros;
            s.app.dialog = Some(Dialog::DeleteMacro { n: 0 });
        },
    },
    PageState {
        name: "leave-macro-sheet",
        idle: true,
        setup: |s| {
            s.app.page = Page::Macros;
            s.app.dialog = Some(Dialog::LeaveMacro { to: LeaveTo::Page(Page::Dpi) });
        },
    },
];

/// Every profile slot in use, created through the worker as the page would.
fn fill_every_slot(s: &mut Setup) {
    s.app.page = Page::Profiles;
    let names = ["Jogos", "Escritório", "Viagem", "Edição", "Desenho", "Noite"];
    for (n, name) in (2..profile::COUNT).zip(names) {
        s.worker.handle(Cmd::CreateProfile { n, name: name.into(), copy_from: None });
    }
    s.feed();
    // Only the list: the creations' own messages are not this state's subject.
    s.app.task_outcome = None;
}

/// The name a profile row shows: its own, or "Perfil N" when it has none.
fn shown_name(lang: Lang, index: u8, name: &str) -> String {
    if name.trim().is_empty() { lang.fill(S::ProfileN, &[&(u16::from(index) + 1).to_string()]) } else { name.to_string() }
}

/// A profile control's spoken name: with the profile's own name in quotes, or only its
/// number when it has none ("Usar o perfil 2", not "Usar o perfil 2 “Perfil 2”").
fn profile_a11y(lang: Lang, named: S, unnamed: S, index: u8, name: &str) -> String {
    let no = (u16::from(index) + 1).to_string();
    if name.trim().is_empty() { lang.fill(unnamed, &[&no]) } else { lang.fill(named, &[&no, name]) }
}

/// The notice under the list for the bar's words of a failed profile operation: what
/// failed, without the bar's advice. Only these four are about this page (macro and
/// list failures land in the same outcome).
fn profile_failure(lang: Lang, text: &str) -> Option<S> {
    [
        (S::SwitchFailed, S::SwitchFailedHere),
        (S::CreateFailed, S::CreateFailedHere),
        (S::RenameFailed, S::RenameFailedHere),
        (S::DeleteFailed, S::DeleteFailedHere),
    ]
    .into_iter()
    .find_map(|(bar, here)| (lang.tr(bar) == text).then_some(here))
}

/// The footer under the profile list: how many there are, why "New profile" is off
/// when every slot is used, and that these actions do not wait for "Aplicar".
fn profiles_footer(lang: Lang, used: usize, full: bool) -> String {
    let mut parts = vec![lang.fill(S::ProfilesCount, &[&used.to_string(), &profile::COUNT.to_string()])];
    if full {
        parts.push(lang.tr(S::ProfilesFull).into());
    }
    parts.push(lang.tr(S::ProfilesHelp).into());
    parts.join(" ")
}

impl App {
    pub fn page_profiles(&mut self, ui: &mut Ui, t: &Tokens) {
        let enabled = self.editable();
        let lang = self.lang;
        let Some(list) = self.profiles.clone() else {
            // A read that failed leaves no list: say so in its place, without a spinner
            // that would turn for ever.
            let failed = matches!(&self.task_outcome, Some((Icon::Error, text, _)) if text == lang.tr(S::ReadListFailed));
            w::group(ui, t, Some(lang.tr(S::ProfilesCard)), None, |ui, g| {
                // The mark in the tiles' column, the text on the names' edge.
                let text_x = theme::ROW_PAD_X + theme::TILE_SMALL + theme::ROW_LEAD_GAP;
                g.custom(ui, theme::ROW_MIN_HEIGHT, text_x, |ui, r| {
                    let mark = pos2(r.left() + theme::ROW_PAD_X + theme::TILE_SMALL / 2.0, r.center().y);
                    let (text, color) = if failed {
                        icons::paint(ui.painter(), mark, theme::GLYPH, Icon::Error, t.danger);
                        (lang.tr(S::ProfilesReadFailed), t.text_primary)
                    } else {
                        // Work without steps: the spinner, then what is read.
                        let text = lang.tr(S::ProfilesLoading);
                        let spin = Rect::from_center_size(mark, Vec2::splat(theme::SPINNER));
                        w::place(ui, spin, Layout::left_to_right(Align::Center), |ui| w::spinner(ui, t, theme::SPINNER, text));
                        (text, t.text_secondary)
                    };
                    let gl = w::galley(ui, text, theme::body(), color, (r.width() - text_x - theme::ROW_PAD_X).max(1.0));
                    let at = Rect::from_min_size(pos2(r.left() + text_x, (r.center().y - gl.size().y / 2.0).round()), gl.size());
                    w::paint_label(ui, at, gl, color, "profiles-loading");
                });
            });
            return;
        };
        let active = self.active_profile();
        let used = list.entries.iter().filter(|e| e.exists).count();
        // "New profile" takes the first free slot, as the old per-slot "Create" did.
        let free = list.entries.iter().find(|e| !e.exists).map(|e| e.index);
        let footer = profiles_footer(lang, used, free.is_none());
        let mut act: Option<(u8, ProfileOp)> = None;
        w::group(ui, t, Some(lang.tr(S::ProfilesCard)), Some(&footer), |ui, g| {
            for e in list.entries.iter().filter(|e| e.exists) {
                if let Some(op) = profile_row(ui, t, lang, g, e, active == Some(e.index), enabled) {
                    act = Some((e.index, op));
                }
            }
            // Disabled, not hidden, when every slot is used: the footer says why. Its
            // label keeps the names' edge, its glyph the tiles' column.
            if g.action_in_column(ui, lang.tr(S::NewProfile), Icon::Plus, theme::TILE_SMALL, enabled && free.is_some()).clicked() {
                act = free.map(|n| (n, ProfileOp::Create));
            }
        });
        if let Some((Icon::Error, text, Some(detail))) = &self.task_outcome
            && let Some(here) = profile_failure(lang, text)
        {
            // What failed, under the list it is about, with the core's words under it.
            // The bar says what to do.
            ui.add_space(12.0);
            w::notice(ui, t, Tone::Danger, lang.tr(here), None);
            ui.add_space(8.0);
            let r = ui.available_rect_before_wrap();
            let inset = Rect::from_min_max(pos2(r.left() + theme::ROW_PAD_X, r.top()), r.max);
            ui.scope_builder(UiBuilder::new().max_rect(inset).layout(Layout::top_down(Align::Min)), |ui| {
                ui.spacing_mut().item_spacing.y = 8.0;
                w::details(ui, t, "profiles-error", lang.tr(S::TechDetails), detail);
            });
        }
        if let Some((n, op)) = act {
            self.dialog_error = None;
            match op {
                ProfileOp::Switch => self.request_switch(n),
                ProfileOp::Create => self.dialog = Some(Dialog::CreateProfile { n, name: String::new(), copy: false }),
                ProfileOp::Rename => {
                    let name = self.profile_name(n).unwrap_or_default();
                    self.dialog = Some(Dialog::RenameProfile { n, name });
                }
                ProfileOp::Delete => self.dialog = Some(Dialog::DeleteProfile { n }),
            }
        }
    }

    /// The bottom bar's words for a finished profile operation.
    pub fn profile_outcome(&self, r: &Result<ProfileDone, (ProfileOp, Failure)>) -> (Icon, String, Option<String>) {
        match r {
            Ok(d) => {
                let no = (u16::from(d.n) + 1).to_string();
                let mut s = match d.op {
                    ProfileOp::Switch => self.fill(S::SwitchedTo, &[&no]),
                    ProfileOp::Create => self.fill(S::ProfileCreated, &[&no, &d.name]),
                    ProfileOp::Rename => self.fill(S::ProfileRenamed, &[&no, &d.name]),
                    ProfileOp::Delete => self.fill(S::ProfileDeleted, &[&no]),
                };
                if d.name_was_cut {
                    s.push(' ');
                    s.push_str(self.tr(S::NameWasCut));
                }
                if d.switched_to_first {
                    s.push(' ');
                    s.push_str(self.tr(S::BackOnProfileOne));
                }
                (Icon::Check, s, None)
            }
            Err((op, f)) => {
                let s = match op {
                    ProfileOp::Switch => S::SwitchFailed,
                    ProfileOp::Create => S::CreateFailed,
                    ProfileOp::Rename => S::RenameFailed,
                    ProfileOp::Delete => S::DeleteFailed,
                };
                // A delete or a copy writes a backup first: its failure names the real folder.
                (Icon::Error, self.tr(s).into(), Some(self.backup.generic(f.message.clone())))
            }
        }
    }

    /// A sheet's title, which also names it for the screen reader.
    fn dialog_title(&self, d: &Dialog) -> String {
        let lang = self.lang;
        match d {
            Dialog::SwitchPending { .. } => lang.tr(S::SwitchPendingTitle).into(),
            Dialog::CreateProfile { n, .. } => lang.fill(S::CreateTitle, &[&(u16::from(*n) + 1).to_string()]),
            Dialog::RenameProfile { n, .. } => lang.fill(S::RenameTitle, &[&(u16::from(*n) + 1).to_string()]),
            Dialog::DeleteProfile { n } => profile_a11y(lang, S::DeleteTitle, S::DeleteTitleNoName, *n, &self.profile_name(*n).unwrap_or_default()),
            Dialog::DeleteMacro { n } => {
                let name = match self.macros.as_ref().and_then(|l| l.get(*n)) {
                    Some(MacroEntry::Macro(m)) => m.name.clone(),
                    Some(MacroEntry::Damaged { name, .. }) => name.clone(),
                    _ => String::new(),
                };
                lang.fill(S::DeleteMacroTitle, &[&(*n + 1).to_string(), &name])
            }
            Dialog::LeaveMacro { .. } => lang.tr(S::LeaveMacroTitle).into(),
        }
    }

    /// The open dialog, if any. Buttons left to right as on screen, Cancel first. The
    /// sheets that can throw something away start with the focus on Cancel and Enter
    /// answers Cancel; in the name sheets the field has the focus and Enter confirms a
    /// name that can go.
    pub fn dialog_ui(&mut self, ctx: &egui::Context, t: &Tokens) {
        let Some(mut d) = self.dialog.clone() else { return };
        let lang = self.lang;
        let title = self.dialog_title(&d);
        let mut close = false;
        let mut run: Option<(Task, Cmd)> = None;
        let mut after: Option<Box<dyn FnOnce(&mut App)>> = None;
        let button = |text: S, kind: Kind, enabled: bool| w::SheetButton { text: lang.tr(text), kind, enabled };
        // Alerts are narrower than the sheets with a field or three buttons.
        let width = match d {
            Dialog::DeleteProfile { .. } | Dialog::DeleteMacro { .. } | Dialog::LeaveMacro { .. } => theme::SHEET_ALERT_WIDTH,
            Dialog::SwitchPending { .. } | Dialog::CreateProfile { .. } | Dialog::RenameProfile { .. } => theme::SHEET_FORM_WIDTH,
        };
        let resp = w::dialog(ctx, t, "dialog", &title, width, |ui| match &mut d {
            Dialog::SwitchPending { target } => {
                let n = self.pending().len();
                let cur = self.active_profile().map_or(1, |p| u16::from(p) + 1).to_string();
                let to = (u16::from(*target) + 1).to_string();
                w::sheet_title(ui, t, &title);
                let body = if n == 1 { lang.fill(S::SwitchPendingBodyOne, &[&cur, &to]) } else { lang.fill(S::SwitchPendingBody, &[&n.to_string(), &cur, &to]) };
                w::label(ui, &body, theme::body(), t.text_primary);
                let target = *target;
                // A broken button rule blocks applying: say which, and offer only discarding.
                let problems = self.button_problems();
                for pr in &problems {
                    w::notice(ui, t, Tone::Danger, &crate::pages::rule_text(lang, pr), None);
                }
                let buttons = [
                    button(S::Cancel, Kind::Neutral, true),
                    // It loses the edits: red, as the close sheet's "Fechar sem aplicar".
                    button(S::DiscardAndSwitch, Kind::DestructivePlain, true),
                    button(S::ApplyAndSwitch, Kind::Primary, problems.is_empty()),
                ];
                // It can throw the edits away: Cancel first, and Enter answers Cancel.
                match w::sheet_buttons(ui, t, &buttons, Some(0), true) {
                    Some(0) => close = true,
                    Some(1) => {
                        close = true;
                        after = Some(Box::new(move |a: &mut App| {
                            a.discard();
                            a.start_task(Task::Profile(ProfileOp::Switch), Cmd::SwitchProfile(target));
                        }));
                    }
                    Some(_) => {
                        close = true;
                        after = Some(Box::new(move |a: &mut App| {
                            a.apply_now();
                            // Switch afterwards only if the write really started.
                            if a.busy() {
                                a.switch_after_apply = Some(target);
                            }
                        }));
                    }
                    None => {}
                }
            }
            Dialog::CreateProfile { n, name, copy } => {
                w::sheet_title(ui, t, &title);
                let (ok, enter, field) = name_field(ui, t, lang, Id::NULL.with("create-name"), name);
                keep_focus_on_refused_enter(ui, field, enter && !ok);
                let cur = self.active_profile().map_or(1, |p| u16::from(p) + 1).to_string();
                copy_row(ui, t, lang.tr(S::CopyCurrent), &lang.fill(S::CopyCurrentHelp, &[&cur]), copy);
                let buttons = [button(S::Cancel, Kind::Neutral, true), button(S::CreateProfileButton, Kind::Primary, ok)];
                let chosen = w::sheet_buttons(ui, t, &buttons, None, false);
                if chosen == Some(0) {
                    close = true;
                } else if chosen == Some(1) || (enter && ok) {
                    let copy_from = if *copy { self.active_profile() } else { None };
                    run = Some((Task::Profile(ProfileOp::Create), Cmd::CreateProfile { n: *n, name: name.clone(), copy_from }));
                }
            }
            Dialog::RenameProfile { n, name } => {
                w::sheet_title(ui, t, &title);
                let (ok, enter, field) = name_field(ui, t, lang, Id::NULL.with("rename-name"), name);
                let same = self.profile_name(*n).as_deref() == Some(name.trim_matches(' '));
                let can = ok && !same;
                keep_focus_on_refused_enter(ui, field, enter && !can);
                let buttons = [button(S::Cancel, Kind::Neutral, true), button(S::Rename, Kind::Primary, can)];
                let chosen = w::sheet_buttons(ui, t, &buttons, None, false);
                if chosen == Some(0) {
                    close = true;
                } else if chosen == Some(1) || (enter && can) {
                    run = Some((Task::Profile(ProfileOp::Rename), Cmd::RenameProfile { n: *n, name: name.clone() }));
                }
            }
            Dialog::DeleteProfile { n } => {
                w::sheet_title(ui, t, &title);
                w::label(ui, lang.tr(S::DeleteBody), theme::body(), t.text_primary);
                if self.active_profile() == Some(*n) {
                    w::notice(ui, t, Tone::Warning, lang.tr(S::DeleteActive), None);
                }
                if self.demo {
                    w::label(ui, lang.tr(S::DeleteBackupDemo), theme::footnote(), t.text_secondary);
                }
                let buttons = [button(S::Cancel, Kind::Neutral, true), button(S::DeleteProfileButton, Kind::Destructive, true)];
                match w::sheet_buttons(ui, t, &buttons, Some(0), true) {
                    Some(0) => close = true,
                    Some(_) => run = Some((Task::Profile(ProfileOp::Delete), Cmd::DeleteProfile(*n))),
                    None => {}
                }
            }
            Dialog::DeleteMacro { n } => {
                w::sheet_title(ui, t, &title);
                w::label(ui, lang.tr(S::DeleteMacroBody), theme::body(), t.text_primary);
                let buttons = [button(S::Cancel, Kind::Neutral, true), button(S::DeleteMacroButton, Kind::Destructive, true)];
                match w::sheet_buttons(ui, t, &buttons, Some(0), true) {
                    Some(0) => close = true,
                    Some(_) => run = Some((Task::Macro { op: MacroOp::Delete, phase: MacroPhase::Writing }, Cmd::DeleteMacro(*n))),
                    None => {}
                }
            }
            Dialog::LeaveMacro { to } => {
                let no = (self.macro_ed.selected + 1).to_string();
                w::sheet_title(ui, t, &title);
                w::label(ui, &lang.fill(S::LeaveMacroBody, &[&no]), theme::body(), t.text_primary);
                let to = *to;
                let buttons = [button(S::KeepEditing, Kind::Neutral, true), button(S::DiscardMacro, Kind::Destructive, true)];
                match w::sheet_buttons(ui, t, &buttons, Some(0), true) {
                    Some(0) => close = true,
                    Some(_) => {
                        close = true;
                        after = Some(Box::new(move |a: &mut App| {
                            a.macro_ed.edit = a.macro_ed.base.clone();
                            a.macro_ed.recording = None;
                            match to {
                                LeaveTo::Page(p) => a.go_to(p),
                                LeaveTo::Macro(i) => a.select_macro(i),
                                LeaveTo::List => a.close_macro(),
                            }
                        }));
                    }
                    None => {}
                }
            }
        });
        if resp.escape || run.is_some() {
            close = true;
        }
        if close {
            self.dialog = None;
        } else {
            self.dialog = Some(d);
        }
        if let Some(f) = after {
            f(self);
        }
        if let Some((task, cmd)) = run {
            self.start_task(task, cmd);
        }
    }
}

/// Between the two icon buttons of a row, and before them.
const ICON_GAP: f32 = 2.0;
const BUTTON_GAP: f32 = 8.0;

/// One profile: its number tile (accent when active), its name, then fixed columns at
/// the right: "Usar" (on the active profile a check and "Em uso" in its place), rename
/// and delete. The columns stay put where profile 1 has no delete button, so every
/// row lines up. Created left to right, so Tab meets them in that order.
fn profile_row(ui: &mut Ui, t: &Tokens, lang: Lang, g: &mut Group, e: &ProfileEntry, active: bool, enabled: bool) -> Option<ProfileOp> {
    let no = (u16::from(e.index) + 1).to_string();
    let name = shown_name(lang, e.index, &e.name);
    let label_x = theme::ROW_PAD_X + theme::TILE_SMALL + theme::ROW_LEAD_GAP;
    g.custom(ui, theme::ROW_MIN_HEIGHT, label_x, |ui, r| {
        let cy = r.center().y;
        let icon_at = |right: f32| Rect::from_min_size(pos2(right - theme::ICON_BUTTON, cy - theme::ICON_BUTTON / 2.0), Vec2::splat(theme::ICON_BUTTON));
        let trash = icon_at(r.right() - theme::ROW_PAD_X);
        let pencil = icon_at(trash.left() - ICON_GAP);
        let use_w = w::button_width(ui, lang.tr(S::UseProfile), Kind::Plain, None);
        let use_r = Rect::from_min_max(pos2(pencil.left() - BUTTON_GAP - use_w, cy - theme::CONTROL_HEIGHT / 2.0), pos2(pencil.left() - BUTTON_GAP, cy + theme::CONTROL_HEIGHT / 2.0));

        let tile = if active {
            Tile::solid(t, TileContent::Text(&no), t.accent, theme::TILE_SMALL)
        } else {
            Tile::neutral(t, TileContent::Text(&no), theme::TILE_SMALL)
        };
        let tile_r = Rect::from_center_size(pos2(r.left() + theme::ROW_PAD_X + theme::TILE_SMALL / 2.0, cy), Vec2::splat(theme::TILE_SMALL));
        w::paint_tile(ui.painter(), tile_r, &tile, None);

        // The in-use mark: its text ends where "Usar"'s label does, so the column
        // reads straight down.
        let mark = active.then(|| w::galley(ui, lang.tr(S::ProfileActive), theme::body(), t.text_secondary, f32::INFINITY));
        // The label is centred in a button that may be wider than it (minimum width).
        let mark_right = use_r.center().x + w::text_width(ui, lang.tr(S::UseProfile), theme::body_medium()) / 2.0;
        let label_right = match &mark {
            Some(m) => mark_right - m.size().x - 6.0 - theme::GLYPH,
            None => use_r.left(),
        } - theme::ROW_GAP;
        let label_left = r.left() + label_x;
        let gl = w::galley_clamped(ui, &name, theme::body(), t.text_primary, (label_right - label_left).max(1.0), 1);
        // One label tells the screen reader the number, the name and whether it is in use.
        let mut spoken = if e.name.trim().is_empty() { name.clone() } else { lang.fill(S::ProfileLine, &[&no, &name]) };
        let a11y = |named: S, unnamed: S| profile_a11y(lang, named, unnamed, e.index, &e.name);
        if active {
            spoken = format!("{spoken} ({})", lang.tr(S::ProfileActive));
        }
        let at = Rect::from_min_size(pos2(label_left, (cy - gl.size().y / 2.0 - 0.5).round()), gl.size());
        w::paint_label_spoken(ui, at, gl, t.text_primary, &format!("profile-{no}"), &spoken);

        let mut op = None;
        match mark {
            Some(m) => {
                let at = pos2(mark_right - m.size().x, (cy - m.size().y / 2.0 - 0.5).round());
                icons::paint(ui.painter(), pos2(at.x - 6.0 - theme::GLYPH / 2.0, cy), theme::GLYPH, Icon::Check, t.accent_text);
                ui.painter().galley(at, m, t.text_secondary);
            }
            None => {
                let a11y = a11y(S::UseProfileA11y, S::UseProfileNoNameA11y);
                if w::place(ui, use_r, Layout::left_to_right(Align::Center), |ui| w::button_a11y(ui, t, lang.tr(S::UseProfile), &a11y, Kind::Plain, enabled)).clicked() {
                    op = Some(ProfileOp::Switch);
                }
            }
        }
        let rename = a11y(S::RenameProfileA11y, S::RenameProfileNoNameA11y);
        if w::place(ui, pencil, Layout::left_to_right(Align::Center), |ui| w::icon_button_ex(ui, t, Icon::Pencil, &rename, &rename, false, enabled)).clicked() {
            op = Some(ProfileOp::Rename);
        }
        // Profile 1 is the factory profile: the core never deletes it.
        if e.index != 0 {
            let delete = a11y(S::DeleteProfileA11y, S::DeleteProfileNoNameA11y);
            if w::place(ui, trash, Layout::left_to_right(Align::Center), |ui| w::icon_button_ex(ui, t, Icon::Trash, &delete, &delete, true, enabled)).clicked() {
                op = Some(ProfileOp::Delete);
            }
        }
        op
    })
}

/// The create sheet's copy switch: the label and its one-line help at the left, the
/// switch at the right, named by the label.
fn copy_row(ui: &mut Ui, t: &Tokens, label: &str, help: &str, copy: &mut bool) {
    let width = ui.available_width();
    let text_w = (width - theme::SWITCH_SIZE.x - theme::ROW_GAP).max(1.0);
    let gl = w::galley(ui, label, theme::body(), t.text_primary, text_w);
    let gh = w::galley(ui, help, theme::footnote(), t.text_secondary, text_w);
    let text_h = gl.size().y + 2.0 + gh.size().y;
    let (rect, _) = ui.allocate_exact_size(vec2(width, text_h.max(theme::SWITCH_SIZE.y)), Sense::hover());
    let top = (rect.center().y - text_h / 2.0).round();
    let (sl, sh) = (gl.size(), gh.size());
    w::paint_label(ui, Rect::from_min_size(pos2(rect.left(), top), sl), gl, t.text_primary, "copy-label");
    w::paint_label(ui, Rect::from_min_size(pos2(rect.left(), top + sl.y + 2.0), sh), gh, t.text_secondary, "copy-help");
    let sw = Rect::from_center_size(pos2(rect.right() - theme::SWITCH_SIZE.x / 2.0, rect.center().y), theme::SWITCH_SIZE);
    w::place(ui, sw, Layout::left_to_right(Align::Center), |ui| w::switch(ui, t, copy, label, true));
}

/// Enter in a single-line field gives up its focus. When Enter does nothing there (the
/// name cannot go, or a confirmation word never starts anything), the field takes it
/// back, so the keyboard user keeps their place in the sheet.
pub(crate) fn keep_focus_on_refused_enter(ui: &Ui, field: Id, refused: bool) {
    if refused {
        ui.memory_mut(|m| m.request_focus(field));
    }
}

/// A name field with the core's verdict under it and, near the limit, its byte counter
/// at the right of the same line, which is kept even when empty. Returns whether the
/// name can be written, whether Enter was pressed in the field, and the field's id.
fn name_field(ui: &mut Ui, t: &Tokens, lang: Lang, id: Id, name: &mut String) -> (bool, bool, Id) {
    ui.add_space(4.0);
    w::label(ui, lang.tr(S::ProfileNameLabel), theme::body(), t.text_primary);
    let width = ui.available_width();
    let r = w::text_field(ui, t, id, name, width, lang.tr(S::ProfileNameLabel), true, lang.tr(S::ProfileNameHint));
    // The field starts with the focus; after that it is the user's to move.
    if w::sheet_opening(ui) {
        r.request_focus();
    }
    let enter = r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
    let (bytes, note, ok) = name_check(lang, name);
    let counter = lang.fill(S::ByteCounter, &[&bytes.to_string(), &profile::NAME_LEN.to_string()]);
    // Past the limit the counter takes the warning's colour, as the verdict beside it.
    let counter_color = if bytes > profile::NAME_LEN { t.warning } else { t.text_secondary };
    // An empty name is only a hint until something is typed.
    let verdict = note.filter(|_| !name.is_empty()).map(|n| if ok { (Icon::Warning, t.warning, n) } else { (Icon::Error, t.danger, n) });
    // The field describes itself with the verdict and the count: the screen reader
    // hears why the confirming button is off without leaving the field.
    let description = match &verdict {
        Some((_, _, n)) => format!("{n} {counter}"),
        None => counter.clone(),
    };
    ui.ctx().accesskit_node_builder(r.id, |b| b.set_description(description));
    // Seen only near the limit, as the macro's name on Macros. A cut name's warning
    // already states the limit: it takes the whole line, the field still says the count.
    let cut = ok && verdict.is_some();
    let gc = (bytes >= NAME_NEAR && !cut).then(|| w::galley(ui, counter.as_str(), theme::footnote(), counter_color, f32::INFINITY));
    let counter_w = gc.as_ref().map_or(0.0, |g| g.size().x + theme::ROW_GAP);
    let text_x = theme::GLYPH + 6.0;
    let gv = verdict.as_ref().map(|(_, c, n)| w::galley(ui, n.as_str(), theme::footnote(), *c, (width - text_x - counter_w).max(1.0)));
    // One line is always kept, so the buttons do not jump when a verdict appears.
    let line = w::galley(ui, "Ag", theme::footnote(), t.text_secondary, f32::INFINITY).size().y;
    let h = gv.as_ref().map_or(line, |g| g.size().y.max(line));
    let (rect, _) = ui.allocate_exact_size(vec2(width, h), Sense::hover());
    if let (Some(g), Some((icon, c, _))) = (gv, verdict) {
        let first = g.rows.first().map_or(g.size().y, |r| r.size.y);
        icons::paint(ui.painter(), pos2(rect.left() + 7.0, rect.top() + first / 2.0), 14.0, icon, c);
        let size = g.size();
        let id = w::paint_label(ui, Rect::from_min_size(pos2(rect.left() + text_x, rect.top()), size), g, c, "name-verdict");
        // Said when it appears or changes, without moving the focus.
        ui.ctx().accesskit_node_builder(id, |b| b.set_live(Live::Polite));
    }
    if let Some(gc) = gc {
        let size = gc.size();
        w::paint_label(ui, Rect::from_min_size(pos2(rect.right() - size.x, rect.top()), size), gc, counter_color, "name-counter");
    }
    // The verdict belongs to the field: keep it clear of what follows.
    ui.add_space(4.0);
    (ok, enter, r.id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shot::tests::{A11yNode, Harness, Role};
    use eframe::egui::{Event, Key, Modifiers};

    /// The names a profile's controls speak, as the page builds them.
    fn names(h: &Harness, n: u8) -> (String, String, String) {
        let no = (u16::from(n) + 1).to_string();
        let name = h.app.profile_name(n).expect("the profile exists");
        let fill = |k: S| h.app.fill(k, &[&no, &name]);
        (fill(S::UseProfileA11y), fill(S::RenameProfileA11y), fill(S::DeleteProfileA11y))
    }

    fn button(nodes: &[A11yNode], name: &str) -> Option<A11yNode> {
        nodes.iter().find(|n| n.role == Role::Button && n.name == name).cloned()
    }

    /// Every profile row has its controls, named with the profile's number and name:
    /// "Usar" on the others, rename on all, delete on all but profile 1. The row's
    /// label says which one is in use.
    #[test]
    fn every_profile_row_has_its_controls_and_names() {
        let mut h = Harness::new("profiles", "profiles-full");
        let nodes = h.nodes();
        let active = h.app.active_profile().expect("connected");
        for n in 0..profile::COUNT {
            let (use_, rename, delete) = names(&h, n);
            assert_eq!(button(&nodes, &use_).is_some(), n != active, "use {n}");
            assert!(button(&nodes, &rename).is_some_and(|b| b.enabled), "rename {n}");
            assert_eq!(button(&nodes, &delete).is_some(), n != 0, "delete {n}");
            let line = h.app.fill(S::ProfileLine, &[&(u16::from(n) + 1).to_string(), &h.app.profile_name(n).unwrap()]);
            let spoken = if n == active { format!("{line} ({})", h.app.tr(S::ProfileActive)) } else { line };
            assert!(nodes.iter().any(|x| x.role == Role::Label && x.name == spoken), "{spoken}");
        }
    }

    /// "Novo perfil" takes the first free slot; with all eight used it is disabled and
    /// the footer says why.
    #[test]
    fn new_profile_is_disabled_at_eight() {
        let mut h = Harness::new("profiles", "normal");
        let nodes = h.nodes();
        assert!(button(&nodes, "Novo perfil").is_some_and(|b| b.enabled));
        let mut h = Harness::new("profiles", "profiles-full");
        let nodes = h.nodes();
        assert!(button(&nodes, "Novo perfil").is_some_and(|b| !b.enabled));
        let why = h.app.tr(S::ProfilesFull).to_string();
        assert!(nodes.iter().any(|n| n.role == Role::Label && n.name.contains(&why)), "the footer says why");
    }

    /// Each action opens its sheet, and the sheet's button sends the command the old
    /// page sent.
    #[test]
    fn each_action_opens_its_sheet_and_sends_the_old_command() {
        let mut h = Harness::new("profiles", "normal");
        let (use_, rename, delete) = names(&h, 1);
        h.sent();
        // Use: no edits pending, so the switch starts at once.
        let b = h.find(Role::Button, &use_).expect("use");
        h.click(&b);
        assert!(matches!(h.sent().as_slice(), [Cmd::SwitchProfile(1)]));
        assert!(matches!(h.app.task, Some(Task::Profile(ProfileOp::Switch))));

        let mut h = Harness::new("profiles", "normal");
        h.sent();
        let b = h.find(Role::Button, &rename).expect("rename");
        h.click(&b);
        assert!(matches!(&h.app.dialog, Some(Dialog::RenameProfile { n: 1, name }) if name == "Trabalho"));
        assert!(h.find(Role::Dialog, "Renomear o perfil 2").is_some());
        // The same name cannot go; a new one can.
        assert!(h.find(Role::Button, "Renomear").is_some_and(|b| !b.enabled));
        h.app.dialog = Some(Dialog::RenameProfile { n: 1, name: "Casa".into() });
        let b = h.find(Role::Button, "Renomear").expect("confirm");
        assert!(b.enabled);
        h.click(&b);
        assert!(matches!(h.sent().as_slice(), [Cmd::RenameProfile { n: 1, name }] if name == "Casa"));
        assert_eq!(h.app.dialog, None);

        let mut h = Harness::new("profiles", "normal");
        h.sent();
        let b = h.find(Role::Button, &delete).expect("delete");
        h.click(&b);
        assert_eq!(h.app.dialog, Some(Dialog::DeleteProfile { n: 1 }));
        let b = h.find(Role::Button, "Apagar perfil").expect("confirm");
        h.click(&b);
        assert!(matches!(h.sent().as_slice(), [Cmd::DeleteProfile(1)]));

        let mut h = Harness::new("profiles", "normal");
        h.sent();
        let b = h.find(Role::Button, "Novo perfil").expect("new");
        h.click(&b);
        assert_eq!(h.app.dialog, Some(Dialog::CreateProfile { n: 2, name: String::new(), copy: false }));
        // Nothing typed yet: "Criar perfil" waits for a name.
        assert!(h.find(Role::Button, "Criar perfil").is_some_and(|b| !b.enabled));
        h.step(vec![Event::Text("Jogos".into())]);
        let b = h.find(Role::Button, "Criar perfil").expect("confirm");
        assert!(b.enabled);
        h.click(&b);
        assert!(matches!(h.sent().as_slice(), [Cmd::CreateProfile { n: 2, name, copy_from: None }] if name == "Jogos"));
    }

    /// The copy switch of the create sheet copies from the active profile.
    #[test]
    fn create_copies_the_active_profile_when_asked() {
        let mut h = Harness::new("profiles", "create");
        h.sent();
        let label = h.app.tr(S::CopyCurrent).to_string();
        let switch = h.find(Role::Switch, &label).expect("switch");
        assert_eq!(switch.selected, Some(true));
        let b = h.find(Role::Button, "Criar perfil").expect("confirm");
        h.click(&b);
        let active = h.app.active_profile();
        assert!(matches!(h.sent().as_slice(), [Cmd::CreateProfile { n: 2, copy_from, .. }] if *copy_from == active));
    }

    /// A name the core refuses keeps "Criar perfil" off and says why under the field;
    /// Enter in the field then does nothing.
    #[test]
    fn an_invalid_name_cannot_be_created() {
        let mut h = Harness::new("profiles", "name-invalid");
        h.sent();
        assert!(h.find(Role::Button, "Criar perfil").is_some_and(|b| !b.enabled));
        let (_, note, ok) = name_check(Lang::Pt, "   ");
        assert!(!ok);
        let note = note.expect("the core's reason");
        assert!(h.nodes().iter().any(|n| n.role == Role::Label && n.name == note), "{note}");
        h.key(Key::Enter, Modifiers::NONE);
        assert!(h.sent().is_empty());
        assert!(h.app.dialog.is_some());
    }

    /// Switching with edits pending asks first, in the singular for one edit; Enter
    /// answers Cancel, "Descartar e trocar" drops the edits and switches.
    #[test]
    fn switching_with_pending_edits_asks_first() {
        let mut h = Harness::new("profiles", "switch-pending-one");
        assert_eq!(h.app.dialog, Some(Dialog::SwitchPending { target: 1 }));
        let one = h.app.fill(S::SwitchPendingBodyOne, &["1", "2"]);
        assert!(h.find(Role::Label, &one).is_some(), "{one}");
        assert_eq!(h.focused_name().as_deref(), Some("Cancelar"));
        h.sent();
        h.key(Key::Enter, Modifiers::NONE);
        assert_eq!(h.app.dialog, None);
        assert!(h.sent().is_empty(), "Enter switches nothing");
        assert!(!h.app.pending().is_empty(), "Enter keeps the edits");

        let mut h = Harness::new("profiles", "switch-pending");
        h.sent();
        let b = h.find(Role::Button, "Descartar e trocar").expect("discard");
        h.click(&b);
        assert!(h.app.pending().is_empty());
        assert!(matches!(h.sent().as_slice(), [Cmd::SwitchProfile(1)]));
    }

    /// A broken button rule blocks "Aplicar e trocar"; discarding is still offered.
    #[test]
    fn a_broken_rule_offers_only_discarding() {
        let mut h = Harness::new("profiles", "switch-pending-rule");
        assert!(h.find(Role::Button, "Aplicar e trocar").is_some_and(|b| !b.enabled));
        assert!(h.find(Role::Button, "Descartar e trocar").is_some_and(|b| b.enabled));
    }

    /// While a profile operation runs nothing on the page takes input.
    #[test]
    fn everything_waits_while_a_task_runs() {
        let mut h = Harness::new("profiles", "task");
        let (use_, rename, delete) = names(&h, 1);
        let nodes = h.nodes();
        for name in [use_.as_str(), rename.as_str(), delete.as_str(), "Novo perfil"] {
            assert!(button(&nodes, name).is_some_and(|b| !b.enabled), "{name} is disabled");
        }
    }

    /// What the keyboard started from a profile row gives the focus back to that row
    /// when the task ends: after the rename sheet, and after "Usar" (no sheet).
    #[test]
    fn the_focus_comes_back_after_a_profile_task() {
        let mut h = Harness::new("profiles", "normal");
        let (use_, rename, delete) = names(&h, 1);
        h.tab_to(&rename);
        h.key(Key::Space, Modifiers::NONE);
        assert!(matches!(h.app.dialog, Some(Dialog::RenameProfile { .. })));
        h.step(vec![Event::Text("Casa".into())]);
        h.key(Key::Enter, Modifiers::NONE);
        assert_eq!(h.app.dialog, None);
        assert!(h.app.task.is_some(), "the rename runs");
        for _ in 0..4 {
            h.step(vec![]);
        }
        h.app.task = None;
        for _ in 0..3 {
            h.step(vec![]);
        }
        assert_eq!(h.focused_name(), Some(rename.clone()));

        let mut h = Harness::new("profiles", "normal");
        h.tab_to(&use_);
        h.key(Key::Space, Modifiers::NONE);
        assert!(matches!(h.app.task, Some(Task::Profile(ProfileOp::Switch))));
        for _ in 0..4 {
            h.step(vec![]);
        }
        h.app.task = None;
        for _ in 0..3 {
            h.step(vec![]);
        }
        assert_eq!(h.focused_name(), Some(use_));

        // A deleted row is gone: the focus is not lost, the page list takes it.
        let mut h = Harness::new("profiles", "normal");
        h.tab_to(&delete);
        h.key(Key::Space, Modifiers::NONE);
        let b = h.find(Role::Button, "Apagar perfil").expect("confirm");
        h.click(&b);
        assert!(h.app.task.is_some(), "the delete runs");
        for _ in 0..4 {
            h.step(vec![]);
        }
        if let Some(l) = h.app.profiles.as_mut() {
            l.entries.retain(|e| e.index != 1);
        }
        h.app.task = None;
        for _ in 0..4 {
            h.step(vec![]);
        }
        assert!(h.focused().is_some(), "the focus is not lost");
    }

    /// A profile without a name is spoken by its number alone, also in the delete
    /// sheet's title (never with empty quotes).
    #[test]
    fn an_unnamed_profile_is_named_by_its_number() {
        let mut h = Harness::new("profiles", "normal");
        if let Some(e) = h.app.profiles.as_mut().and_then(|l| l.entries.iter_mut().find(|e| e.index == 1)) {
            e.name.clear();
        }
        let nodes = h.nodes();
        for name in ["Usar o perfil 2", "Renomear o perfil 2", "Apagar o perfil 2"] {
            assert!(button(&nodes, name).is_some(), "{name}");
        }
        h.app.dialog = Some(Dialog::DeleteProfile { n: 1 });
        h.step(vec![]);
        assert!(h.find(Role::Dialog, "Apagar o perfil 2?").is_some());
    }

    /// Under a sheet the page takes no action from assistive technology either: a
    /// click on "Usar o perfil 2" through the delete sheet starts nothing.
    #[test]
    fn nothing_behind_a_sheet_answers_assistive_technology() {
        let mut h = Harness::new("profiles", "delete");
        h.sent();
        let use_two = h.nodes().into_iter().find(|n| n.role == Role::Button && n.name.starts_with("Usar o perfil 2")).expect("the row's button");
        h.click(&use_two);
        assert!(h.sent().is_empty(), "the page answered through the sheet");
        assert!(matches!(h.app.dialog, Some(Dialog::DeleteProfile { .. })), "the sheet is still open");
    }

    /// Only a failed profile operation shows its notice and details under the list; a
    /// failure from another page (a list that could not be read) stays in the bar.
    #[test]
    fn only_profile_failures_show_under_the_list() {
        let mut h = Harness::new("profiles", "profiles-error");
        let nodes = h.nodes();
        assert!(nodes.iter().any(|n| n.role == Role::DisclosureTriangle));
        assert!(nodes.iter().any(|n| n.role == Role::Label && n.name == Lang::Pt.tr(S::DeleteFailedHere)));

        let mut h = Harness::new("profiles", "normal");
        h.app.task_outcome = Some((Icon::Error, h.app.tr(S::ReadListFailed).into(), Some("macro list: boom".into())));
        let nodes = h.nodes();
        assert!(!nodes.iter().any(|n| n.role == Role::DisclosureTriangle));
        let here = [S::SwitchFailedHere, S::CreateFailedHere, S::RenameFailedHere, S::DeleteFailedHere].map(|k| Lang::Pt.tr(k));
        assert!(!nodes.iter().any(|n| n.role == Role::Label && here.contains(&n.name.as_str())));
    }

    /// The notice names the operation that failed, in each of the four kinds.
    #[test]
    fn the_notice_names_the_failed_operation() {
        for (bar, here) in [
            (S::SwitchFailed, S::SwitchFailedHere),
            (S::CreateFailed, S::CreateFailedHere),
            (S::RenameFailed, S::RenameFailedHere),
            (S::DeleteFailed, S::DeleteFailedHere),
        ] {
            for lang in [Lang::Pt, Lang::En] {
                assert_eq!(profile_failure(lang, lang.tr(bar)), Some(here), "{bar:?}");
            }
        }
        assert_eq!(profile_failure(Lang::Pt, Lang::Pt.tr(S::ReadListFailed)), None);
    }

    /// A list read that failed says so where the list would be, and the spinner stops:
    /// the window is idle again instead of turning for ever.
    #[test]
    fn a_failed_list_read_says_so_and_stops_the_spinner() {
        let mut h = Harness::new("profiles", "profiles-reading");
        assert!(h.find(Role::Label, Lang::Pt.tr(S::ProfilesLoading)).is_some());
        h.app.on_event(Ev::Failed(Failure { op: Op::Profile, kind: FailKind::Io, message: "profile list: no answer".into(), offset: None }));
        let mut out = h.step(vec![]);
        for _ in 0..120 {
            out = h.step(vec![]);
        }
        let idle = out.viewport_output.get(&egui::ViewportId::ROOT).is_none_or(|v| v.repaint_delay == std::time::Duration::MAX);
        assert!(idle, "the last pass still asks for a repaint");
        assert!(h.find(Role::Label, Lang::Pt.tr(S::ProfilesReadFailed)).is_some());
        assert!(h.find(Role::Label, Lang::Pt.tr(S::ProfilesLoading)).is_none());
    }

    /// The backup a delete or a copy writes first can fail with the real folder in the
    /// core's words: the details show the generic %LOCALAPPDATA% path, never the user's.
    #[test]
    fn a_failed_profile_backup_hides_the_real_folder() {
        let mut h = Harness::new("profiles", "normal");
        let real = r"C:\Users\x\AppData\Local\rvt\backups";
        h.app.backup.backup_folder = Some(real.into());
        let f = Failure { op: Op::Profile, kind: FailKind::Io, message: format!(r"cannot write backup {real}\profile2-1.txt: denied"), offset: None };
        let (_, _, detail) = h.app.profile_outcome(&Err((ProfileOp::Delete, f)));
        let detail = detail.expect("the core's words");
        assert!(detail.contains(crate::backup_ui::DISPLAY_FOLDER), "{detail}");
        assert!(!detail.contains(r"Users\x"), "{detail}");
    }

    /// The byte counter shows only near the limit, as on Macros; the field still says
    /// the count to the screen reader. Past the limit the warning states the limit and
    /// takes the whole line instead.
    #[test]
    fn the_byte_counter_shows_near_the_limit() {
        let mut h = Harness::new("profiles", "create");
        assert!(h.find(Role::Label, "5 de 16 bytes").is_none(), "Jogos is far from the limit");
        h.app.dialog = Some(Dialog::CreateProfile { n: 2, name: "Jogos de corrida".into(), copy: true });
        h.step(vec![]);
        assert!(h.find(Role::Label, "16 de 16 bytes").is_some());
        let mut h = Harness::new("profiles", "name-long");
        assert!(h.find(Role::Label, "18 de 16 bytes").is_none());
        assert!(h.find(Role::Label, &Lang::Pt.fill(S::NameCut, &["Jogos de corrida"])).is_some());
    }

    /// Enter in a name field that cannot go does nothing and keeps the focus in the
    /// field, so the next Tab goes on from there.
    #[test]
    fn enter_on_a_refused_name_keeps_the_focus() {
        let mut h = Harness::new("profiles", "rename");
        let field = h.focused().expect("the field starts with the focus");
        h.sent();
        h.key(Key::Enter, Modifiers::NONE);
        h.step(vec![]);
        assert!(h.sent().is_empty(), "the same name is not sent");
        assert!(matches!(h.app.dialog, Some(Dialog::RenameProfile { .. })));
        assert_eq!(h.focused(), Some(field));

        let mut h = Harness::new("profiles", "name-invalid");
        let field = h.focused().expect("the field starts with the focus");
        h.key(Key::Enter, Modifiers::NONE);
        h.step(vec![]);
        assert_eq!(h.focused(), Some(field));
    }

    /// Below the fold, the details disclosure scrolls clear of the floating bar when Tab
    /// reaches it.
    #[test]
    fn the_details_scroll_clear_of_the_bar() {
        let mut h = Harness::new("profiles", "profiles-full");
        h.app.task_outcome = Some((Icon::Error, h.app.tr(S::DeleteFailed).into(), Some("profile 2: the name was not cleared".into())));
        h.tab_to("Detalhes técnicos (em inglês)");
        for _ in 0..12 {
            h.step(vec![]);
        }
        let r = h.ctx.read_response(h.focused().expect("focused")).expect("drawn").rect;
        assert!(r.bottom() <= theme::WINDOW_SIZE.y - theme::BAR_HEIGHT - theme::BAR_MARGIN, "{r:?} clear of the bar");
    }

    /// The name field describes itself with the verdict and the byte count, so the
    /// reason "Criar perfil" is off is heard in the field.
    #[test]
    fn the_name_field_says_why_it_cannot_go() {
        let mut h = Harness::new("profiles", "name-invalid");
        h.ctx.enable_accesskit();
        let out = h.step(vec![]);
        let update = out.platform_output.accesskit_update.expect("the tree");
        let (_, field) = update.nodes.iter().find(|(_, n)| n.role() == Role::TextInput).expect("the field");
        let (_, note, _) = name_check(Lang::Pt, "   ");
        let description = field.description().unwrap_or_default();
        assert!(description.contains(&note.expect("the core's reason")), "{description}");
        assert!(description.contains("0 de 16 bytes"), "{description}");
    }

    /// The macro sheets keep their buttons and start on the one that keeps everything.
    #[test]
    fn the_macro_sheets_start_on_the_safe_button() {
        let mut h = Harness::new("macros", "delete-macro-sheet");
        assert_eq!(h.focused_name().as_deref(), Some("Cancelar"));
        h.sent();
        h.key(Key::Enter, Modifiers::NONE);
        assert_eq!(h.app.dialog, None);
        assert!(h.sent().is_empty(), "Enter never deletes a macro");

        let mut h = Harness::new("macros", "delete-macro-sheet");
        h.sent();
        let confirm = h.app.tr(S::DeleteMacroButton).to_string();
        let b = h.find(Role::Button, &confirm).expect("confirm");
        h.click(&b);
        assert!(matches!(h.sent().as_slice(), [Cmd::DeleteMacro(0)]));

        let mut h = Harness::new("macros", "leave-macro-sheet");
        let keep = h.app.tr(S::KeepEditing).to_string();
        assert_eq!(h.focused_name(), Some(keep));
    }
}