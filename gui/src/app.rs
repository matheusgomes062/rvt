//! Window state, worker events, and the shell around the pages: the sidebar with the
//! device header, the page frame, the floating bar, the state screens, the window's
//! shortcuts and the question before closing with unsaved work.

use crate::draft::{self, Draft};
use crate::i18n::{Lang, S};
use crate::icons::Icon;
use crate::macro_ui::{MacroEditor, macro_problem};
use crate::backup_ui::BackupPage;
use crate::pair_ui::{PairModal, PairStage};
use crate::picker::Picker;
use crate::prefs::{self, Prefs, ThemePref};
pub use crate::profiles_ui::{Dialog, LeaveTo};
use crate::theme::{self, Tokens, motion};
use crate::widgets::{self as w, BarButton, BarLead, Kind, Tone};
use crate::worker::{
    Cmd, Connection, Ev, FailKind, Failure, MacroOp, MacroPhase, Op, PairFail, ProfileOp, Progress, ReceiverInfo,
};
use eframe::egui::{
    self, Align, CentralPanel, Color32, Frame, Id, Key, Layout, Modifiers, Panel, Pos2, Rect, ScrollArea,
    Sense, ThemePreference, Ui, UiBuilder, Vec2, pos2, vec2,
};
use rvt::buttons::RuleProblem;
use rvt::device::CommitOutcome;
use rvt::macro_dev::MacroEntry;
use rvt::macros::MacroState;
use rvt::profile::Profile;
use rvt::profiles::ProfileList;
use rvt::protocol::{self, Link};
use rvt::settings::Setting;
use rvt::status::Status;
use std::sync::mpsc::{Receiver, Sender, TryRecvError};
use std::thread::JoinHandle;

/// The pages, in sidebar order (`PAGES` follows it).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Page {
    Dpi,
    Performance,
    Sensor,
    Buttons,
    Macros,
    Power,
    Profiles,
    Backup,
    Receiver,
    Preferences,
    About,
}

/// A page's row in the sidebar, its large title and its one-line description.
#[derive(Clone, Copy, Debug)]
pub struct PageInfo {
    pub page: Page,
    pub nav: S,
    pub title: S,
    pub desc: S,
    pub icon: Icon,
    pub tile: Color32,
    /// Drawn only with a mouse; without one the state screen takes its place.
    pub needs_mouse: bool,
}

const fn page(page: Page, nav: S, title: S, desc: S, icon: Icon, tile: Color32, needs_mouse: bool) -> PageInfo {
    PageInfo { page, nav, title, desc, icon, tile, needs_mouse }
}

/// Every page, in sidebar order: Ctrl+1 … Ctrl+9 and Ctrl+0 open the first ten.
pub const PAGES: [PageInfo; 11] = {
    use theme::tile;
    [
        page(Page::Dpi, S::NavDpi, S::DpiTitle, S::DpiDesc, Icon::Target, tile::DPI, true),
        page(Page::Performance, S::NavPerformance, S::PerfTitle, S::PerfDesc, Icon::Gauge, tile::PERFORMANCE, true),
        page(Page::Sensor, S::NavSensor, S::SensorTitle, S::SensorDesc, Icon::Sensor, tile::SENSOR, true),
        page(Page::Buttons, S::NavButtons, S::ButtonsTitle, S::ButtonsDesc, Icon::Mouse, tile::BUTTONS, true),
        page(Page::Macros, S::NavMacros, S::MacrosTitle, S::MacrosDesc, Icon::Macro, tile::MACROS, true),
        page(Page::Power, S::NavPower, S::PowerTitle, S::PowerDesc, Icon::Battery(70), tile::POWER, true),
        page(Page::Profiles, S::NavProfiles, S::ProfilesTitle, S::ProfilesDesc, Icon::Layers, tile::PROFILES, true),
        page(Page::Backup, S::NavBackup, S::BackupTitle, S::BackupDesc, Icon::Backup, tile::BACKUP, true),
        page(Page::Receiver, S::NavReceiver, S::ReceiverTitle, S::ReceiverDesc, Icon::Radio, tile::RECEIVER, true),
        page(Page::Preferences, S::NavPreferences, S::PrefsTitle, S::PrefsDesc, Icon::Gear, tile::PREFERENCES, false),
        page(Page::About, S::NavAbout, S::AboutTitle, S::AboutDesc, Icon::Info, tile::ABOUT, false),
    ]
};

/// Where the sidebar's second and third groups start (mouse, device, app).
const GROUP_STARTS: [usize; 2] = [6, 9];

/// How far in a sidebar row draws its tile: the device tile, the status pills and the
/// demo note line up with it.
const ROW_TILE_X: f32 = 6.0;
/// The device header's text to its status pills.
const PILLS_GAP: f32 = 10.0;
/// The device header to the top of the scrolling page list (the rest of the header's
/// 22 px gap is the list's own top space, where scrolled rows fade out).
const NAV_TOP_GAP: f32 = 10.0;

pub fn info(page: Page) -> &'static PageInfo {
    &PAGES[page as usize]
}

/// A profile or macro operation the worker is running. These are immediate, not
/// part of the draft.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Task {
    Profile(ProfileOp),
    Macro { op: MacroOp, phase: MacroPhase },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Conn {
    Searching,
    NotFound,
    Several,
    Asleep,
    /// The mouse could not be reached; the text is the core's technical detail.
    Failed(String),
    /// The worker thread is gone (it could not start, or it stopped).
    Stopped(String),
    Connected,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ApplyState {
    Idle,
    Running { total: usize, done: usize, backup: bool, waiting: bool },
    Saved,
    NothingChanged,
    NotConfirmed,
    Unconfirmable,
    /// The read-back differed; the offset of the field, when known.
    Mismatch(Option<u16>),
    WriteAsleep,
    Failed(FailKind, String),
}

/// What a button of the floating bar does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BarAction {
    Discard,
    Apply,
    Refresh,
    DiscardMacro,
    SaveMacro,
}

/// The floating bar's content, decided from the window's state each frame.
#[derive(Clone, Debug, PartialEq)]
pub struct BarView {
    pub lead: BarLead,
    pub text: String,
    /// The words of a rule that blocks saving, in `danger`.
    pub danger: bool,
    /// Left to right, each with whether it is enabled; the last one is the main action.
    pub actions: Vec<(BarAction, bool)>,
    /// The fraction done, for work with real steps.
    pub progress: Option<f32>,
}

/// Starts a worker thread and returns its channels and handle.
pub type Spawner = Box<dyn FnMut() -> Result<(Sender<Cmd>, Receiver<Ev>, JoinHandle<()>), String>>;

pub struct App {
    pub lang: Lang,
    pub prefs: Prefs,
    /// Write `gui.txt` when a preference changes (off for screenshots).
    pub save_prefs: bool,
    pub demo: bool,
    pub page: Page,
    pub conn: Conn,
    pub connection: Option<Connection>,
    pub profile: Option<Profile>,
    pub draft: Option<Draft>,
    pub status: Option<Status>,
    pub vendor_app: bool,
    pub apply: ApplyState,
    pub backup: BackupPage,
    pub prefs_error: Option<String>,
    pub edit_buffer: Option<(Id, String)>,
    /// The DPI field being typed in: (stage, axis), so a click on "Apply" or a page
    /// change can take the typed value before the field itself reports it.
    pub edit_target: Option<(usize, usize)>,
    /// The window was asked to close during a write: close when it ends.
    pub close_after_write: bool,
    pub profiles: Option<ProfileList>,
    pub macros: Option<Vec<MacroEntry>>,
    pub receiver: Option<ReceiverInfo>,
    pub task: Option<Task>,
    /// What the last profile or macro operation ended with, for the floating bar.
    pub task_outcome: Option<(Icon, String, Option<String>)>,
    pub dialog: Option<Dialog>,
    /// A name typed in a dialog failed the core's check: the reason.
    pub dialog_error: Option<String>,
    pub picker: Option<Picker>,
    pub pairing: Option<PairModal>,
    pub macro_ed: MacroEditor,
    /// Switch to this profile once the pending edits are applied.
    pub switch_after_apply: Option<u8>,
    /// The window was asked to close during pairing: close once it has stopped safely.
    pub close_after_pair: bool,
    /// The sheet "Fechar sem aplicar?" is open.
    pub close_ask: bool,
    /// The user chose to close without applying: the next close request goes through.
    close_confirmed: bool,
    /// Screenshots only: where the page is scrolled to.
    pub shot_scroll: Option<f32>,
    /// The page list had the keyboard focus in the last frame.
    nav_focused: bool,
    /// Give the selected page's row the focus when it is next drawn.
    nav_focus: bool,
    /// The page whose row the page list last scrolled into view.
    nav_revealed: Option<Page>,
    /// When the success message now in the bar appeared (input time).
    success_since: Option<f64>,
    /// The widget with the keyboard focus at the end of the last frame.
    focus_prev: Option<Id>,
    /// Where the focus goes back to when the open sheet closes.
    focus_return: Option<Id>,
    /// The sheet closed: the focus goes back here as soon as egui allows it.
    focus_restore: Option<Id>,
    /// A sheet was open in the last frame.
    sheet_was_open: bool,
    /// The bar's last content, kept while it fades out.
    bar_last: Option<BarView>,
    /// The bar shows in this frame.
    bar_shown: bool,
    tx: Option<Sender<Cmd>>,
    rx: Option<Receiver<Ev>>,
    join: Option<JoinHandle<()>>,
    spawner: Option<Spawner>,
    pub(crate) pending_cache: Vec<Setting>,
}

impl App {
    pub fn new(lang: Lang, prefs: Prefs, demo: bool, backup_folder: Option<String>) -> App {
        App {
            lang,
            prefs,
            // A demo leaves no trace: the real `gui.txt` is not written.
            save_prefs: !demo,
            demo,
            page: Page::Dpi,
            conn: Conn::Searching,
            connection: None,
            profile: None,
            draft: None,
            status: None,
            vendor_app: false,
            apply: ApplyState::Idle,
            backup: BackupPage::new(backup_folder),
            prefs_error: None,
            edit_buffer: None,
            edit_target: None,
            close_after_write: false,
            profiles: None,
            macros: None,
            receiver: None,
            task: None,
            task_outcome: None,
            dialog: None,
            dialog_error: None,
            picker: None,
            pairing: None,
            macro_ed: MacroEditor::default(),
            switch_after_apply: None,
            close_after_pair: false,
            close_ask: false,
            close_confirmed: false,
            shot_scroll: None,
            nav_focused: false,
            nav_focus: false,
            nav_revealed: None,
            success_since: None,
            focus_prev: None,
            focus_return: None,
            focus_restore: None,
            sheet_was_open: false,
            bar_last: None,
            bar_shown: false,
            tx: None,
            rx: None,
            join: None,
            spawner: None,
            pending_cache: Vec::new(),
        }
    }

    pub fn connect_worker(&mut self, tx: Sender<Cmd>, rx: Receiver<Ev>) {
        self.tx = Some(tx);
        self.rx = Some(rx);
    }

    /// Start the worker with `spawner`, now and again after it stopped.
    pub fn start_worker(&mut self, spawner: Spawner) {
        self.spawner = Some(spawner);
        self.respawn();
    }

    fn respawn(&mut self) {
        let Some(spawn) = self.spawner.as_mut() else { return };
        match spawn() {
            Ok((tx, rx, join)) => {
                self.conn = Conn::Searching;
                self.connect_worker(tx, rx);
                self.join = Some(join);
                self.send(Cmd::Connect);
            }
            Err(e) => self.worker_stopped(e),
        }
    }

    /// The worker is gone: say so, and stop waiting for it.
    fn worker_stopped(&mut self, detail: String) {
        let detail = self.scrub(&detail);
        self.tx = None;
        self.rx = None;
        if let Some(j) = self.join.take() {
            let _ = j.join();
        }
        // Nothing it was doing will report back: end every wait on it, so the window
        // can close and the error state with its button is reachable.
        if self.busy() {
            self.apply = ApplyState::Idle;
        }
        self.task = None;
        self.switch_after_apply = None;
        self.close_after_write = false;
        self.close_after_pair = false;
        self.picker = None;
        self.backup.worker_gone();
        self.macro_ed.stop_recording();
        self.macro_ed.key_pick = None;
        self.macro_ed.key_listening = false;
        if let Some(p) = self.pairing.as_mut() {
            let gone = || PairFail::Other(Failure { op: Op::Receiver, kind: FailKind::Io, message: detail.clone(), offset: None });
            if p.stage == PairStage::Running {
                p.finish(Err(gone()));
            }
            if p.exiting {
                p.exited(Err(gone()));
            }
        }
        self.conn = Conn::Stopped(detail);
    }

    /// The worker is there to take commands.
    pub fn worker_alive(&self) -> bool {
        self.tx.is_some()
    }

    /// The window lost the keyboard: stop everything that listens to keys.
    pub fn window_unfocused(&mut self) {
        self.macro_ed.focus_lost();
        if let Some(p) = self.picker.as_mut() {
            p.listening = false;
            p.key_target = None;
        }
    }

    /// Close the channel and wait for the worker to finish what it is doing. Idle, it
    /// returns within a fraction of a second.
    pub fn shutdown(&mut self) {
        // A pairing still running stops the core's safe way (A1 84) before the
        // worker ends.
        if let Some(p) = &self.pairing {
            p.cancel.store(true, std::sync::atomic::Ordering::SeqCst);
        }
        self.tx = None;
        self.rx = None;
        if let Some(j) = self.join.take() {
            let _ = j.join();
        }
    }

    pub fn send(&self, cmd: Cmd) {
        if let Some(tx) = &self.tx {
            let _ = tx.send(cmd);
        }
    }

    pub fn tr(&self, s: S) -> &'static str {
        self.lang.tr(s)
    }

    pub fn fill(&self, s: S, args: &[&str]) -> String {
        self.lang.fill(s, args)
    }

    pub fn busy(&self) -> bool {
        matches!(self.apply, ApplyState::Running { .. })
    }

    /// A pairing is running: nothing else may happen.
    pub fn pairing_running(&self) -> bool {
        self.pairing.as_ref().is_some_and(PairModal::running)
    }

    /// Controls are live only with a mouse and nothing being written.
    pub fn editable(&self) -> bool {
        self.conn == Conn::Connected && !self.busy() && self.task.is_none() && !self.pairing_running()
    }

    pub fn pending(&self) -> &[Setting] {
        &self.pending_cache
    }

    /// The state of each macro, for the button rules, from the list last read.
    pub fn macro_states(&self) -> Option<Vec<MacroState>> {
        self.macros.as_ref().map(|l| {
            l.iter()
                .map(|e| match e {
                    MacroEntry::Macro(m) if m.events.is_empty() => MacroState::Empty,
                    MacroEntry::Macro(_) => MacroState::Ready,
                    _ => MacroState::Missing,
                })
                .collect()
        })
    }

    /// The button rules the draft breaks. Applying is blocked while there are any.
    pub fn button_problems(&self) -> Vec<RuleProblem> {
        match (&self.profile, &self.draft) {
            (Some(p), Some(d)) => draft::button_problems(p, d, self.macro_states().as_deref()),
            _ => Vec::new(),
        }
    }

    /// The name of profile `n` (0-based) from the list, when it exists.
    pub fn profile_name(&self, n: u8) -> Option<String> {
        let l = self.profiles.as_ref()?;
        l.entries.iter().find(|e| e.index == n && e.exists).map(|e| e.name.clone())
    }

    /// The active profile, 0-based.
    pub fn active_profile(&self) -> Option<u8> {
        self.connection.as_ref().map(|c| c.profile_no)
    }

    /// Start a profile or macro operation.
    pub fn start_task(&mut self, task: Task, cmd: Cmd) {
        if !self.editable() {
            return;
        }
        self.task = Some(task);
        self.task_outcome = None;
        self.apply = ApplyState::Idle;
        self.send(cmd);
    }

    /// Switch to profile `n`; with edits pending, ask first.
    pub fn request_switch(&mut self, n: u8) {
        if !self.pending_cache.is_empty() {
            self.dialog = Some(Dialog::SwitchPending { target: n });
            return;
        }
        self.start_task(Task::Profile(ProfileOp::Switch), Cmd::SwitchProfile(n));
    }

    /// The window was asked to close. Returns true when the close must wait: a write
    /// or a pairing is running. A pairing is then asked to stop the core's safe way.
    pub fn on_close_requested(&mut self) -> bool {
        if self.pairing_running() {
            if let Some(p) = &self.pairing {
                p.cancel.store(true, std::sync::atomic::Ordering::SeqCst);
            }
            self.close_after_pair = true;
            return true;
        }
        if self.busy() || self.task.is_some() {
            self.close_after_write = true;
            return true;
        }
        false
    }

    pub(crate) fn recompute_pending(&mut self) {
        self.pending_cache = match (&self.profile, &self.draft) {
            (Some(p), Some(d)) => draft::to_settings(p, d),
            _ => Vec::new(),
        };
    }

    pub fn drain_events(&mut self) {
        let mut events = Vec::new();
        let mut gone = false;
        if let Some(rx) = &self.rx {
            loop {
                match rx.try_recv() {
                    Ok(e) => events.push(e),
                    Err(TryRecvError::Empty) => break,
                    Err(TryRecvError::Disconnected) => {
                        gone = true;
                        break;
                    }
                }
            }
        }
        for e in events {
            self.on_event(e);
        }
        if gone {
            self.worker_stopped("the worker thread stopped".into());
        }
    }

    /// Take a new profile from the mouse. The draft is rebuilt from it when asked
    /// to, or when it holds no edits; otherwise the edits stay on top of it.
    fn set_profile(&mut self, block: &[u8], reset_draft: bool) {
        let Ok(p) = Profile::decode(block) else { return };
        let pending = !self.pending_cache.is_empty();
        if reset_draft || !pending || self.draft.is_none() {
            self.draft = Some(Draft::from_profile(&p));
            self.edit_buffer = None;
            self.edit_target = None;
        }
        self.profile = Some(p);
        self.recompute_pending();
    }

    /// Take the number typed in a DPI field that still has focus into the draft.
    pub fn commit_typed(&mut self) {
        let (Some((_, text)), Some((i, axis))) = (self.edit_buffer.take(), self.edit_target.take()) else {
            return;
        };
        let (Ok(v), Some(d)) = (text.trim().parse::<u32>(), self.draft.as_mut()) else { return };
        let v = draft::snap_dpi(f64::from(v));
        if axis == 0 {
            d.set_dpi_x(i, v);
        } else {
            d.set_dpi_y(i, v);
        }
        self.recompute_pending();
    }

    /// The core's words as the window may show them, behind "Detalhes técnicos" and in
    /// outcomes: the real backups folder (it holds the user's name) named generically,
    /// and a device path (with its instance id) left out.
    pub(crate) fn scrub(&self, text: &str) -> String {
        let text = self.backup.generic(text.to_string());
        let words: Vec<String> = text
            .split(' ')
            .map(|w| match w.strip_prefix(r"\\?\") {
                Some(rest) => format!("<device>{}", if rest.ends_with(':') { ":" } else { "" }),
                None => w.to_string(),
            })
            .collect();
        words.join(" ")
    }

    /// Every failure the worker reports, scrubbed once on its way in.
    pub(crate) fn scrubbed(&self, mut ev: Ev) -> Ev {
        match &mut ev {
            Ev::Failed(f)
            | Ev::ProfileDone(Err((_, f)))
            | Ev::PairChecked(Err(f))
            | Ev::MacroDone { result: Err(crate::worker::MacroFail::Other(f)), .. }
            | Ev::Receiver(crate::worker::ReceiverInfo { state: Err(f), .. })
            | Ev::PairDone(Err(PairFail::Other(f)))
            | Ev::PairExited(Err(PairFail::Other(f))) => f.message = self.scrub(&f.message),
            // The core's pairing report embeds the error that stopped it.
            Ev::PairDone(Err(PairFail::Stopped(p))) | Ev::PairExited(Err(PairFail::Stopped(p))) => {
                p.why = self.scrub(&p.why);
                p.state = self.scrub(&p.state);
                p.recover = self.scrub(&p.recover);
            }
            _ => {}
        }
        ev
    }

    pub fn on_event(&mut self, ev: Ev) {
        let ev = self.scrubbed(ev);
        match ev {
            Ev::Searching => {
                if self.conn != Conn::Connected {
                    self.conn = Conn::Searching;
                }
            }
            Ev::Connected(c) => {
                self.conn = Conn::Connected;
                self.vendor_app = c.vendor_app;
                let block = c.block.clone();
                // A reconnect (the mouse woke up, or a passing error) keeps the edits
                // when it is the same profile; another profile starts afresh.
                let same = self.connection.as_ref().is_some_and(|old| old.profile_no == c.profile_no);
                self.connection = Some(*c);
                self.set_profile(&block, !same);
                // A switch waiting for an apply no longer has one coming; a question
                // about switching away from another profile no longer applies.
                self.switch_after_apply = None;
                if !same && matches!(self.dialog, Some(Dialog::SwitchPending { .. })) {
                    self.dialog = None;
                }
                if matches!(self.apply, ApplyState::WriteAsleep | ApplyState::Running { .. }) {
                    self.apply = ApplyState::Idle;
                }
                if self.page == Page::Backup {
                    self.send(Cmd::ListBackups);
                }
                // The lists are asked for again here, so an older failure to read them
                // (the mouse could not be reached) is no longer true.
                if matches!(&self.task_outcome, Some((Icon::Error, t, _)) if t == self.tr(S::ReadListFailed)) {
                    self.task_outcome = None;
                }
                self.send(Cmd::ListProfiles);
                self.send(Cmd::ListMacros);
                if self.page == Page::Receiver {
                    self.send(Cmd::ReceiverStatus);
                }
            }
            Ev::Profile { profile_no, block } => {
                let mut reset = matches!(self.apply, ApplyState::Running { .. });
                if let Some(c) = self.connection.as_mut() {
                    if c.profile_no != profile_no {
                        // The mouse switched profiles (by itself or on request): edits
                        // made on the old one do not belong here. The page stays.
                        c.profile_no = profile_no;
                        reset = true;
                        self.backup.close_plan();
                        self.picker = None;
                        if matches!(self.dialog, Some(Dialog::SwitchPending { .. })) {
                            self.dialog = None;
                        }
                    }
                }
                self.set_profile(&block, reset);
            }
            Ev::Profiles(l) => self.profiles = Some(l),
            Ev::ProfileBusy(op) => {
                if self.task.is_none() {
                    self.task = Some(Task::Profile(op));
                }
            }
            Ev::ProfileDone(r) => {
                self.task = None;
                self.task_outcome = Some(self.profile_outcome(&r));
            }
            Ev::Macros(l) => {
                self.macros = Some(l);
                self.macro_ed.sync(self.macros.as_deref().unwrap_or(&[]));
                self.recompute_pending();
            }
            Ev::MacroProgress(phase) => {
                let op = match self.task {
                    Some(Task::Macro { op, .. }) => op,
                    _ => MacroOp::Save,
                };
                self.task = Some(Task::Macro { op, phase });
            }
            Ev::MacroDone { op, n, result } => {
                self.task = None;
                if result.is_ok() {
                    // What was saved is now what the mouse holds: no unsaved edits.
                    self.macro_ed.saved(n, op);
                }
                let outcome = self.macro_outcome(op, n, &result);
                // A refusal stays next to the macro too: it names the buttons to change.
                if matches!(result, Err(crate::worker::MacroFail::InUse(_))) && n == self.macro_ed.selected {
                    self.macro_ed.refusal = Some(outcome.1.clone());
                }
                self.task_outcome = Some(outcome);
            }
            Ev::Receiver(r) => self.receiver = Some(r),
            Ev::PairChecked(r) => {
                if let Some(p) = self.pairing.as_mut() {
                    p.check = Some(r);
                }
            }
            Ev::PairStep(s) => {
                if let Some(p) = self.pairing.as_mut() {
                    p.step = Some(s);
                }
            }
            Ev::PairDone(result) => {
                if let Some(p) = self.pairing.as_mut() {
                    p.finish(result);
                }
                self.receiver = None;
            }
            Ev::PairExited(r) => {
                if let Some(p) = self.pairing.as_mut() {
                    p.exited(r);
                }
            }
            Ev::Status(s) => self.on_status(s),
            Ev::VendorApp(v) => self.vendor_app = v,
            Ev::Progress(p) => {
                let (mut total, mut done, mut backup, mut waiting) = match self.apply {
                    ApplyState::Running { total, done, backup, waiting } => (total, done, backup, waiting),
                    _ => (0, 0, false, false),
                };
                match p {
                    Progress::Started { total: t } => {
                        total = t;
                        done = 0;
                    }
                    Progress::BackupSaved(_) => backup = true,
                    Progress::Field { done: d, total: t } => {
                        done = d;
                        total = t;
                    }
                    Progress::WaitingForCommit => waiting = true,
                }
                self.apply = ApplyState::Running { total, done, backup, waiting };
            }
            Ev::Applied { commit, written } => {
                self.apply = match commit {
                    CommitOutcome::Reached { .. } => ApplyState::Saved,
                    CommitOutcome::Unconfirmable { .. } => ApplyState::Unconfirmable,
                    CommitOutcome::TimedOut { .. } => ApplyState::NotConfirmed,
                    CommitOutcome::Skipped if written == 0 => ApplyState::NothingChanged,
                    CommitOutcome::Skipped => ApplyState::Saved,
                };
                if let Some(p) = &self.profile {
                    self.draft = Some(Draft::from_profile(p));
                }
                self.edit_buffer = None;
                self.edit_target = None;
                self.backup.close_plan();
                self.recompute_pending();
                if self.page == Page::Backup {
                    self.send(Cmd::ListBackups);
                }
                if let Some(n) = self.switch_after_apply.take() {
                    self.start_task(Task::Profile(ProfileOp::Switch), Cmd::SwitchProfile(n));
                }
            }
            Ev::Failed(f) => match f.op {
                Op::Connect | Op::Refresh => {
                    self.conn = match f.kind {
                        FailKind::NotFound => Conn::NotFound,
                        FailKind::Several => Conn::Several,
                        FailKind::Asleep => Conn::Asleep,
                        _ => Conn::Failed(f.message),
                    };
                    if matches!(self.apply, ApplyState::Running { .. }) {
                        self.apply = ApplyState::Idle;
                    }
                    self.task = None;
                    self.switch_after_apply = None;
                    // The state screen replaces the page: a recording or a key being
                    // listened for ends here, rather than going on unseen and picking
                    // up again by itself when the mouse answers.
                    self.window_unfocused();
                }
                Op::Apply => {
                    self.switch_after_apply = None;
                    self.apply = match f.kind {
                        FailKind::Mismatch => ApplyState::Mismatch(f.offset),
                        FailKind::Asleep => ApplyState::WriteAsleep,
                        // The failure of the backup made before a write names its real folder.
                        k => ApplyState::Failed(k, self.backup.generic(f.message)),
                    };
                }
                Op::Backup => self.backup.on_saved(Err(f.message)),
                Op::PlanRestore => self.backup.on_plan(Err(f.message)),
                // A list that could not be read: say so where the list would be.
                Op::Profile | Op::Macro | Op::Receiver => {
                    self.task = None;
                    self.task_outcome = Some((Icon::Error, self.tr(S::ReadListFailed).into(), Some(f.message)));
                }
            },
            Ev::Backups { list, utc_offset_min } => self.backup.on_list(list, utc_offset_min),
            Ev::BackupSaved(p) => self.backup.on_saved(Ok(p)),
            Ev::RestorePlan(p) => {
                if p.changed && self.busy() {
                    // Nothing was written: the confirmation was for another table.
                    self.apply = ApplyState::Idle;
                }
                self.backup.on_plan(Ok(p));
            }
        }
    }

    /// The mouse's own report: keep the active stage in step when its DPI button
    /// changes it, without touching an edit the user made.
    fn on_status(&mut self, s: Status) {
        let same_profile = self.connection.as_ref().is_some_and(|c| c.profile_no == s.profile);
        if let (true, Some(p)) = (same_profile, self.profile.as_mut()) {
            let old = p.active_stage;
            if s.active_stage != old && s.active_stage < p.stages_enabled {
                p.active_stage = s.active_stage;
                if let Some(d) = self.draft.as_mut() {
                    // Follow the mouse only to a stage the draft still has.
                    let new = usize::from(s.active_stage);
                    if d.active == usize::from(old) && new < d.stages.len() {
                        d.active = new;
                    }
                }
            }
        }
        self.status = Some(s);
        self.recompute_pending();
    }

    pub fn apply_now(&mut self) {
        // A number still being typed counts: the click on "Apply" ends its editing.
        self.commit_typed();
        self.recompute_pending();
        let s = self.pending_cache.clone();
        // A broken button rule blocks the write; the rows say which.
        if s.is_empty() || self.busy() || self.task.is_some() || !self.button_problems().is_empty() {
            return;
        }
        // The edits belong to the profile shown: the worker writes nothing if the
        // mouse is on another one by the time the command arrives.
        let Some(profile) = self.active_profile() else { return };
        self.task_outcome = None;
        self.apply = ApplyState::Running { total: 0, done: 0, backup: false, waiting: false };
        self.send(Cmd::Apply { profile, settings: s });
    }

    pub fn discard(&mut self) {
        if let Some(p) = &self.profile {
            self.draft = Some(Draft::from_profile(p));
        }
        self.edit_buffer = None;
        self.edit_target = None;
        self.apply = ApplyState::Idle;
        self.recompute_pending();
    }

    pub fn set_lang(&mut self, lang: Lang) {
        self.lang = lang;
        self.prefs.lang = Some(lang);
        self.store_prefs();
    }

    pub fn set_theme(&mut self, ctx: &egui::Context, theme: ThemePref) {
        self.prefs.theme = theme;
        ctx.set_theme(theme_preference(theme));
        // This frame was drawn in the old theme: one more in the new one.
        ctx.request_repaint();
        self.store_prefs();
    }

    /// The window settled at a new size (or closes): keep it in `gui.txt`.
    pub fn remember_size(&mut self, size: (u32, u32)) {
        self.prefs.size = Some(size);
        self.store_prefs();
    }

    fn store_prefs(&mut self) {
        if self.save_prefs {
            self.prefs_error = prefs::save(&self.prefs).err();
        }
    }

    // -----------------------------------------------------------------------
    // Frame

    /// One frame of the real window: the worker's events, the close button, then the
    /// drawing.
    pub fn frame(&mut self, ui: &mut Ui) {
        self.drain_events();
        let ctx = ui.ctx().clone();
        // Never close in the middle of a write: hold the close until it ends, so the
        // mouse is not left with half of the changes. A pairing that is running is
        // first stopped the core's safe way (A1 84 and a check of the mode); the window
        // closes once the worker says it has ended. Edits not yet on the mouse are
        // asked about first.
        if ctx.input(|i| i.viewport().close_requested()) && (self.on_close_requested() || self.ask_before_close(&ctx)) {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
        }
        // The held close goes on once the work ends, still asking first about edits it
        // did not put on the mouse (a task, a pairing or a failed write leaves them).
        if self.close_after_write && !self.busy() && self.task.is_none() {
            self.close_after_write = false;
            if !self.ask_before_close(&ctx) {
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
        }
        if self.close_after_pair && !self.pairing_running() {
            self.close_after_pair = false;
            if !self.ask_before_close(&ctx) {
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
        }
        // The seconds counter of a running pairing needs frames without input.
        if self.pairing_running() {
            ctx.request_repaint_after(std::time::Duration::from_millis(250));
        }
        self.draw(ui);
    }

    /// Closing now would lose edits that are not on the mouse: open the sheet that
    /// asks, unless the user already chose to close. Returns true when the close must
    /// wait for the answer.
    pub fn ask_before_close(&mut self, ctx: &egui::Context) -> bool {
        if self.close_confirmed {
            return false;
        }
        // The title bar's X and Alt+F4 do not take the focus from a field: a DPI number
        // still being typed counts as an edit. A macro number being typed reaches the
        // macro when its field loses the focus, in this frame's drawing; until then it
        // is asked about, and the sheet closes the window by itself if it changed
        // nothing.
        self.commit_typed();
        let typing_macro = self.macro_ed.buffer.as_ref().map(|(id, _)| *id);
        if self.pending_cache.is_empty() && !self.macro_ed.dirty() && typing_macro.is_none() {
            return false;
        }
        if let Some(id) = typing_macro {
            ctx.memory_mut(|m| m.surrender_focus(id));
        }
        self.close_ask = true;
        // Nothing may listen to keys behind the sheet: its Tab, Enter and clicks are
        // not the macro's, nor a key being chosen.
        self.window_unfocused();
        true
    }

    pub fn draw(&mut self, ui: &mut Ui) {
        // Keys are read only while this window has the keyboard: losing it (Alt+Tab,
        // a click on another window) ends recording and key listening at once.
        let focus_lost = ui.input(|i| {
            i.viewport().focused == Some(false) || i.events.iter().any(|e| matches!(e, egui::Event::WindowFocused(false)))
        });
        if focus_lost {
            self.window_unfocused();
        }
        self.recompute_pending();
        let t = *Tokens::for_theme(ui.ctx().theme());
        let ctx = ui.ctx().clone();
        let focus_start = ctx.memory(|m| m.focused());
        self.focus_vanished(&ctx, focus_start);
        self.shortcuts(&ctx);
        let bar = self.bar_state();
        self.bar_shown = self.bar_shows(&ctx, bar.as_ref());
        if bar.is_some() {
            self.bar_last = bar;
        }
        // Under a sheet the window takes no action, from the pointer or from assistive
        // technology (egui's modal stops only the first). Disabled without the dimming:
        // the sheet's scrim does that.
        let behind = self.sheet_open();
        // A menu still open on the page when a sheet opens over it (the close button)
        // would take the first Esc together with the sheet: it closes now.
        if behind && !self.sheet_was_open {
            egui::Popup::close_all(&ctx);
        }
        // The sidebar first, the page, then the bar: Tab follows the screen.
        Panel::left("nav")
            .exact_size(theme::SIDEBAR_WIDTH)
            .resizable(false)
            .show_separator_line(false)
            .frame(Frame::new().fill(t.window))
            .show(ui, |ui| {
                set_behind(ui, behind);
                self.sidebar(ui, &t);
            });
        CentralPanel::default().frame(Frame::new().fill(t.window)).show(ui, |ui| {
            set_behind(ui, behind);
            self.content(ui, &t);
        });
        // Sheets over everything; the topmost one takes the input.
        if self.picker.is_some() {
            self.picker_dialog(&ctx, &t);
        }
        if self.dialog.is_some() {
            self.dialog_ui(&ctx, &t);
        }
        if self.macro_ed.key_pick.is_some() {
            self.macro_key_dialog(&ctx, &t);
        }
        if self.pairing.is_some() {
            self.pair_dialog(&ctx, &t);
        }
        if self.close_ask {
            self.close_sheet(&ctx, &t);
        }
        self.return_focus(&ctx, focus_start);
    }

    /// A sheet is open over the window.
    pub(crate) fn sheet_open(&self) -> bool {
        self.dialog.is_some() || self.picker.is_some() || self.macro_ed.key_pick.is_some() || self.pairing.is_some() || self.close_ask
    }

    /// The focused widget went away with what it did (a bar button whose bar changed, a
    /// removed row, a page left): egui drops the focus, and the next Tab would start
    /// again at the top. The selected page in the sidebar takes it instead.
    fn focus_vanished(&mut self, ctx: &egui::Context, now: Option<Id>) {
        // egui refuses the focus to the window under a sheet until a pass has gone by
        // without one: the widget a closed sheet gives the focus back to gets it then.
        if let Some(id) = self.focus_restore {
            if !self.sheet_open() && ctx.memory(|m| m.top_modal_layer()).is_none() {
                match ctx.read_response(id).map(|r| focusable(&r)) {
                    // Disabled while the task it started runs (a rename): it takes the
                    // focus back when enabled again, unless the user moved it meanwhile.
                    Some(false) if now.is_none() => return,
                    Some(false) => {}
                    Some(true) => ctx.memory_mut(|m| m.request_focus(id)),
                    // Gone with what it did (a deleted row): the page list takes it.
                    None => self.nav_focus = true,
                }
                self.focus_restore = None;
            }
            return;
        }
        if now.is_none() && !self.sheet_was_open && self.focus_prev.is_some_and(|id| ctx.read_response(id).is_none()) {
            self.nav_focus = true;
        }
    }

    /// When a sheet closes, the focus goes back to where it was when the sheet opened.
    /// A sheet opened with the mouse leaves no focus behind, so no ring appears.
    fn return_focus(&mut self, ctx: &egui::Context, at_start: Option<Id>) {
        let open = self.sheet_open();
        if open && !self.sheet_was_open {
            self.focus_return = at_start;
        }
        if !open && self.sheet_was_open {
            if let Some(id) = ctx.memory(|m| m.focused()) {
                ctx.memory_mut(|m| m.surrender_focus(id));
            }
            self.focus_restore = self.focus_return.take();
        }
        // A control that disabled itself with what it started ("Usar") loses the focus
        // to egui: it comes back as after a sheet.
        let lost = at_start.filter(|_| ctx.memory(|m| m.focused()).is_none());
        if !open && !self.sheet_was_open && self.focus_restore.is_none() && lost.is_some_and(|id| ctx.read_response(id).is_some_and(|r| !focusable(&r))) {
            self.focus_restore = lost;
        }
        self.sheet_was_open = open;
        self.focus_prev = ctx.memory(|m| m.focused());
    }

    /// Leave the current page for `page`, unless an unsaved macro edit has to be
    /// confirmed first. Clicks, the arrow keys in the sidebar and Ctrl+1 … Ctrl+0 all
    /// come through here.
    pub fn go_to(&mut self, page: Page) {
        if self.page == page {
            return;
        }
        // Never record behind a dialog: its keys and clicks are not the macro's.
        self.macro_ed.stop_recording();
        if self.page == Page::Macros && self.macro_ed.dirty() {
            self.dialog = Some(Dialog::LeaveMacro { to: LeaveTo::Page(page) });
            return;
        }
        // A number still being typed on the page being left is kept.
        self.commit_typed();
        self.page = page;
        if self.conn == Conn::Connected {
            match page {
                Page::Backup => self.send(Cmd::ListBackups),
                Page::Receiver => self.send(Cmd::ReceiverStatus),
                Page::Profiles => self.send(Cmd::ListProfiles),
                _ => {}
            }
        }
    }

    /// Read the mouse again: the header's button and F5.
    pub fn refresh(&mut self) {
        if !self.editable() {
            return;
        }
        self.apply = ApplyState::Idle;
        self.task_outcome = None;
        self.send(Cmd::Refresh);
        self.send(Cmd::ListProfiles);
        self.send(Cmd::ListMacros);
    }

    /// The state screen's button (and F5 there): look for the mouse again, or start the
    /// worker again when it stopped.
    fn search_again(&mut self) {
        match self.conn {
            Conn::Stopped(_) => self.respawn(),
            Conn::Searching | Conn::Connected => {}
            _ => {
                self.conn = Conn::Searching;
                self.send(Cmd::Connect);
            }
        }
    }

    // -----------------------------------------------------------------------
    // Shortcuts

    /// The keys belong to something else: a sheet, a text field, a key being listened
    /// for, or a macro being recorded.
    pub fn keys_taken(&self, ctx: &egui::Context) -> bool {
        self.sheet_open()
            || ctx.text_edit_focused()
            || self.macro_ed.key_listening
            || self.macro_ed.recording.is_some()
    }

    /// Ctrl+S saves (what the bar's main button does), F5 reads the mouse again,
    /// Ctrl+1 … Ctrl+9 and Ctrl+0 open the pages in sidebar order. Only this window's
    /// own key events; a key is taken only when its shortcut acts.
    fn shortcuts(&mut self, ctx: &egui::Context) {
        if self.keys_taken(ctx) {
            return;
        }
        // Exactly these modifiers: egui's own matching lets Alt and Shift ride along,
        // and on Windows AltGr arrives as Ctrl+Alt, so AltGr+2 or AltGr+S (characters on
        // many layouts) would switch the page or write to the mouse.
        let take = |mods: Modifiers, key: Key| {
            ctx.input_mut(|i| {
                let exact = i.events.iter().any(|e| matches!(e, egui::Event::Key { key: k, pressed: true, modifiers: m, .. } if *k == key && m.matches_exact(mods)));
                exact && i.consume_key(mods, key)
            })
        };
        let shortcut = |key: Key| take(Modifiers::COMMAND, key);
        if take(Modifiers::NONE, Key::F5) {
            if self.conn == Conn::Connected {
                self.refresh();
            } else {
                self.search_again();
            }
        }
        if shortcut(Key::S) {
            if let Some(&(a @ (BarAction::Apply | BarAction::SaveMacro), true)) = self.bar_state().and_then(|b| b.actions.last().copied()).as_ref() {
                self.bar_action(a);
            }
        }
        const DIGITS: [Key; 10] =
            [Key::Num1, Key::Num2, Key::Num3, Key::Num4, Key::Num5, Key::Num6, Key::Num7, Key::Num8, Key::Num9, Key::Num0];
        for (key, p) in DIGITS.into_iter().zip(PAGES) {
            if shortcut(key) {
                // The keyboard stays in the page list when it was there.
                self.nav_focus |= self.nav_focused;
                self.go_to(p.page);
            }
        }
    }

    // -----------------------------------------------------------------------
    // Sidebar

    /// The mouse's name: short in the narrow header, in full where it is read out.
    pub(crate) fn device_name(&self) -> (String, String) {
        match &self.connection {
            Some(c) if c.info.mouse_pid == 0x4616 => ("VT7 MAX".to_string(), "Rapoo VT7 MAX".to_string()),
            Some(c) => {
                let name = self.fill(S::DeviceGeneric, &[&format!("{:#06x}", c.info.mouse_pid)]);
                (name.clone(), name)
            }
            None => (String::new(), String::new()),
        }
    }

    /// The DPI in effect: from the status report when there is one, else the profile.
    fn active_dpi_live(&self) -> Option<(u32, u32)> {
        if let Some(s) = &self.status {
            return Some((u32::from(s.dpi_x), u32::from(s.dpi_y)));
        }
        let p = self.profile.as_ref()?;
        let i = usize::from(p.active_stage).min(6);
        Some((u32::from(p.dpi_x[i]), u32::from(p.dpi_y[i])))
    }

    fn sidebar(&mut self, ui: &mut Ui, t: &Tokens) {
        let full = ui.max_rect();
        let mut go = None;
        let mut focused = false;
        // The demo note keeps the foot, outside the list: at the minimum size the one
        // sign that no real mouse is changed never scrolls out of view.
        let note = self.demo.then(|| {
            let width = (full.width() - 2.0 * theme::SIDEBAR_INSET - ROW_TILE_X).max(1.0);
            w::galley(ui, self.tr(S::DemoNote), theme::footnote(), t.text_secondary, width)
        });
        // A group's gap above it, so a scrolled list never runs into the badge.
        let foot = note.as_ref().map_or(0.0, |g| theme::SIDEBAR_GROUP_GAP + theme::BADGE_HEIGHT + 4.0 + g.size().y + 16.0);
        let bottom = (full.bottom() - foot).max(full.top());
        let inset = theme::SIDEBAR_INSET;
        // The device header stays put, as an account header does: only the page list
        // under it scrolls, so a short window never cuts the name in half.
        let head = Rect::from_min_max(pos2(full.left() + inset, full.top() + 16.0), pos2((full.right() - inset).max(full.left() + inset), f32::INFINITY));
        let header = ui.scope_builder(UiBuilder::new().max_rect(head).layout(Layout::top_down(Align::Min)), |ui| {
            ui.spacing_mut().item_spacing = Vec2::ZERO;
            self.device_header(ui, t)
        });
        let refresh = header.inner;
        // The list's own top space makes the header's 22 px gap while it is not scrolled.
        let list_top = (header.response.rect.bottom() + NAV_TOP_GAP).min(bottom);
        let list = Rect::from_min_max(pos2(full.left(), list_top), pos2(full.right(), bottom));
        // A page opened while its row is out of the list's view (a short window, the
        // demo note) brings the row into view; not before the list has room.
        let reveal = self.nav_revealed != Some(self.page) && list.height() > 0.0;
        // The pages fit at the default size; a short window scrolls them.
        let shown = ui.scope_builder(UiBuilder::new().max_rect(list), |ui| ScrollArea::vertical().id_salt("nav").auto_shrink([false, false]).show(ui, |ui| {
            let content_top = ui.cursor().top();
            let column = Rect::from_min_max(pos2(full.left() + inset, content_top + 22.0 - NAV_TOP_GAP), pos2(full.right() - inset, f32::INFINITY));
            ui.scope_builder(UiBuilder::new().max_rect(column).layout(Layout::top_down(Align::Min)), |ui| {
                ui.spacing_mut().item_spacing = Vec2::ZERO;
                let note = self.tr(S::PendingNote);
                let unsaved = self.tr(S::MacroUnsavedNote);
                for (i, p) in PAGES.iter().enumerate() {
                    if i > 0 {
                        ui.add_space(if GROUP_STARTS.contains(&i) { theme::SIDEBAR_GROUP_GAP } else { theme::SIDEBAR_ROW_GAP });
                    }
                    let pending = if p.page == Page::Macros && self.macro_ed.dirty() {
                        Some(unsaved)
                    } else {
                        self.pending_cache.iter().any(|s| page_of(s) == p.page).then_some(note)
                    };
                    let selected = self.page == p.page;
                    let r = w::sidebar_row(ui, t, self.tr(p.nav), p.icon, p.tile, selected, pending);
                    if r.clicked() {
                        go = Some(p.page);
                    }
                    if selected {
                        if reveal {
                            r.scroll_to_me(None);
                            self.nav_revealed = Some(p.page);
                        }
                        if self.nav_focus {
                            r.request_focus();
                            self.nav_focus = false;
                        }
                        if r.has_focus() {
                            focused = true;
                            if let Some(to) = nav_key(ui, r.id, i) {
                                go = Some(to);
                            }
                        }
                    }
                }
                ui.add_space(16.0);
            });
        }));
        // A list cut by the foot fades out there rather than slicing a row.
        let out = shown.inner;
        let hidden_below = out.content_size.y - out.inner_rect.height() - out.state.clamped_offset().y;
        if hidden_below > 0.5 {
            let fade = Rect::from_min_max(pos2(list.left(), (list.bottom() - 16.0).max(list.top())), list.max);
            ui.painter().add(w::fade_to(fade, t.window));
        }
        // Rows scrolled up go under the header the same way, below a hairline that
        // shows only then (as a toolbar's does over scrolled content).
        if out.state.clamped_offset().y > 0.5 {
            let fade = Rect::from_min_max(list.min, pos2(list.right(), (list.top() + 16.0).min(list.bottom())));
            ui.painter().add(w::fade_from(fade, t.window));
            ui.painter().hline(full.left()..=full.right() - 1.0, list.top() + 0.5, t.hairline());
        }
        if let Some(g) = note {
            self.demo_note(ui, t, pos2(full.left() + theme::SIDEBAR_INSET + ROW_TILE_X, list.bottom() + theme::SIDEBAR_GROUP_GAP), g);
        }
        // The one divider of the window.
        ui.painter().vline(full.right() - 0.5, full.y_range(), t.hairline());
        self.nav_focused = focused;
        if refresh {
            self.refresh();
        }
        if let Some(p) = go {
            if focused && p != self.page {
                // The keyboard follows the selection to the new row in the next frame.
                self.nav_focus = true;
                ui.ctx().request_repaint();
            }
            self.go_to(p);
        }
    }

    /// The device at the top of the sidebar: tile, name, profile and link, the refresh
    /// button and the status pills; the firmware in its tooltip. Without a mouse: a
    /// grey tile and the state in words. Returns true when refresh was clicked.
    fn device_header(&self, ui: &mut Ui, t: &Tokens) -> bool {
        let connected = self.conn == Conn::Connected && self.connection.is_some();
        let width = ui.available_width();
        let left = ui.max_rect().left();
        let top = ui.cursor().top();
        let s = theme::DEVICE_TILE;
        let tile = Rect::from_min_size(pos2(left + ROW_TILE_X, top), Vec2::splat(s));
        let button = Rect::from_min_size(pos2(left + width - theme::ICON_BUTTON, top - 4.0), Vec2::splat(theme::ICON_BUTTON));
        let tx = tile.right() + 10.0;
        // Without a mouse there is nothing to read again (the state screen has the
        // action): the words take the button's room.
        let text_right = if connected { button.left() - 4.0 } else { left + width };
        let text_w = (text_right - tx).max(1.0);
        let n = self.pending_cache.len();
        let (name, spoken, lines, tip, rows) = match (connected, &self.connection) {
            (true, Some(c)) => {
                let profile = self.active_profile().map(|n| {
                    let no = (u16::from(n) + 1).to_string();
                    match self.profile_name(n) {
                        Some(name) => self.fill(S::ProfileLine, &[&no, &name]),
                        None => self.fill(S::ProfileN, &[&no]),
                    }
                });
                let link = match c.info.link {
                    Link::Wireless => self.tr(S::LinkReceiver),
                    Link::Wired => self.tr(S::LinkCable),
                };
                let fw = self.fill(S::FirmwareTip, &[&protocol::format_version(u32::from(c.info.mouse_version))]);
                let sync = match n {
                    0 => self.tr(S::Synced).to_string(),
                    1 => self.tr(S::PendingOne).to_string(),
                    _ => self.fill(S::PendingMany, &[&n.to_string()]),
                };
                let lines: Vec<String> = profile.into_iter().chain([link.to_string()]).collect();
                let (short, full) = self.device_name();
                let tip = format!("{full}\n{fw}\n{sync}");
                (short, full, lines, tip, 1)
            }
            _ => {
                let (words, tip) = match self.conn {
                    Conn::Searching => (S::TopSearching, S::SearchingBody),
                    Conn::Asleep => (S::TopAsleep, S::NoMouseBarAsleep),
                    Conn::Several => (S::TopSeveral, S::SeveralBody),
                    Conn::Failed(_) => (S::TopFailed, S::FailedBody),
                    Conn::Stopped(_) => (S::TopFailed, S::WorkerStopped),
                    _ => (S::TopNoDevice, S::NoMouseBar),
                };
                let words = self.tr(words).to_string();
                (words.clone(), words, Vec::new(), self.tr(tip).to_string(), 1)
            }
        };
        // A long name or state ends with an ellipsis; the full text is spoken.
        let g_name = w::galley_clamped(ui, &name, theme::headline(), t.text_primary, text_w, rows);
        let g_lines: Vec<_> = lines.iter().map(|l| w::galley_clamped(ui, l, theme::footnote(), t.text_secondary, text_w, 1)).collect();
        let text_h = g_name.size().y + 2.0 + g_lines.iter().map(|g| g.size().y).sum::<f32>();
        let (rect, _) = ui.allocate_exact_size(vec2(width, s.max(text_h - 1.0)), Sense::hover());
        let fill = if connected { t.accent } else { t.text_tertiary };
        w::paint_tile(ui.painter(), tile, &w::Tile::solid(t, w::TileContent::Icon(Icon::Mouse), fill, s), None);
        // The name's capitals line up with the tile's top edge; the state in words,
        // one line, sits in the middle of the tile.
        let h = g_name.size().y;
        let mut y = if connected { top - 1.0 } else { (tile.center().y - h / 2.0).round() };
        w::paint_label_spoken(ui, Rect::from_min_size(pos2(tx, y), g_name.size()), g_name, t.text_primary, "device-name", &spoken);
        y += h + 2.0;
        for (i, (g, text)) in g_lines.into_iter().zip(&lines).enumerate() {
            let h = g.size().y;
            w::paint_label_spoken(ui, Rect::from_min_size(pos2(tx, y), g.size()), g, t.text_secondary, &format!("device-line-{i}"), text);
            y += h;
        }
        let about = Rect::from_min_max(tile.min, pos2(text_right, rect.bottom()));
        w::tooltip(ui.interact(about, ui.scope_id().with("device-tip"), Sense::hover()), t, &tip);
        if !connected {
            // As tall as with a mouse (name, two lines, the pills), so the page list
            // never moves under the pointer when the mouse comes, sleeps or goes.
            let line = |font| w::galley(ui, "Ag", font, t.text_primary, f32::INFINITY).size().y;
            let text_h = line(theme::headline()) + 2.0 + 2.0 * line(theme::footnote());
            ui.add_space((s.max(text_h - 1.0) + PILLS_GAP + theme::PILL_HEIGHT - rect.height()).max(0.0));
            return false;
        }
        let refresh = w::place(ui, button, Layout::left_to_right(Align::Center), |ui| {
            w::icon_button_ex(ui, t, Icon::Refresh, self.tr(S::Refresh), self.tr(S::RefreshTip), false, self.editable()).clicked()
        });
        self.status_pills(ui, t, tile.left());
        refresh
    }

    /// Battery and DPI under the device header, from its tile's edge; they wrap
    /// rather than run under the divider.
    fn status_pills(&self, ui: &mut Ui, t: &Tokens, left: f32) {
        ui.add_space(PILLS_GAP);
        let top = ui.cursor().top();
        let right = ui.max_rect().right().max(left + 1.0);
        let area = Rect::from_min_max(pos2(left, top), pos2(right, top + 2.0 * theme::PILL_HEIGHT + 6.0));
        ui.scope_builder(UiBuilder::new().max_rect(area).layout(Layout::left_to_right(Align::Min).with_main_wrap(true)), |ui| {
            ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
            if let Some(s) = &self.status {
                let pct = s.battery_percent.min(100);
                let low = pct <= 15;
                let text = self.fill(S::BatteryChip, &[&pct.to_string()]);
                let spoken = self.fill(if low { S::BatteryLowA11y } else { S::BatteryA11y }, &[&pct.to_string()]);
                w::status_pill(ui, t, Some((Icon::Battery(pct), w::battery_color(t, pct))), &text, &spoken);
            }
            if let Some((x, y)) = self.active_dpi_live() {
                let v = if x == y { x.to_string() } else { format!("{x} × {y}") };
                let text = self.fill(S::DpiChip, &[&v]);
                let spoken = self.fill(S::DpiA11y, &[&v]);
                w::status_pill(ui, t, None, &text, &spoken);
            }
        });
    }

    /// Demo mode, at the foot of the sidebar under the page list: a badge and its one
    /// sentence `g`, from `at` (the badge's top left).
    fn demo_note(&self, ui: &mut Ui, t: &Tokens, at: Pos2, g: std::sync::Arc<egui::Galley>) {
        let badge = Rect::from_min_size(at, vec2(g.size().x.max(1.0), theme::BADGE_HEIGHT));
        w::place(ui, badge, Layout::left_to_right(Align::Center), |ui| w::badge(ui, t, self.tr(S::DemoBadge), Tone::Warning));
        let text = Rect::from_min_size(pos2(at.x, badge.bottom() + 4.0), g.size());
        w::paint_label(ui, text, g, t.text_secondary, "demo-note");
    }

    // -----------------------------------------------------------------------
    // Page frame

    fn content(&mut self, ui: &mut Ui, t: &Tokens) {
        let pane = ui.max_rect();
        // The content column: margins, at most 720 wide, centred in the pane. Never
        // negative: the first frames can come with no room at all.
        let width = (pane.width() - 2.0 * theme::CONTENT_MARGIN).min(theme::CONTENT_MAX_WIDTH).max(0.0);
        let left = (pane.center().x - width / 2.0).round();
        let column = Rect::from_min_max(pos2(left, pane.top()), pos2(left + width, pane.bottom().max(pane.top())));
        if info(self.page).needs_mouse && self.conn != Conn::Connected {
            w::place(ui, column, Layout::top_down(Align::Min), |ui| {
                // The worker looks for the vendor app while no mouse answers: a likely
                // reason for the state, so it shows above it.
                if self.vendor_app {
                    ui.add_space(theme::CONTENT_TOP);
                    w::notice(ui, t, Tone::Warning, self.tr(S::BannerVendor), None);
                }
                self.connection_state(ui, t)
            });
        } else {
            self.page_frame(ui, t, left, width);
        }
        self.floating_bar(ui, t, column);
    }

    /// The frame of every page: one scroll area, the content column, the vendor-app
    /// warning when it applies, the title block, then the page's own body, and room at
    /// the bottom for the floating bar. The page fades in when it opens.
    fn page_frame(&mut self, ui: &mut Ui, t: &Tokens, left: f32, width: f32) {
        let mut area = ScrollArea::vertical().id_salt(("page", self.page as u8)).auto_shrink([false, false]);
        if let Some(o) = self.shot_scroll {
            area = area.vertical_scroll_offset(o);
        }
        // While the bar shows, the last row can scroll clear of it.
        let bar_room = w::bar_room(ui.ctx());
        let bottom = if self.bar_shown { bar_room } else { theme::CONTENT_BOTTOM };
        let shown = area.show(ui, |ui| {
            let a = motion::appear(ui.ctx(), Id::NULL.with(("page-appear", self.page as u8)), motion::STANDARD);
            ui.multiply_opacity(a);
            ui.add_space(theme::CONTENT_TOP);
            let column = Rect::from_min_size(pos2(left, ui.cursor().top()), vec2(width, f32::INFINITY));
            ui.scope_builder(UiBuilder::new().max_rect(column).layout(Layout::top_down(Align::Min)), |ui| {
                ui.set_width(width);
                ui.spacing_mut().item_spacing.y = 0.0;
                if self.vendor_app {
                    w::notice(ui, t, Tone::Warning, self.tr(S::BannerVendor), None);
                    ui.add_space(12.0);
                }
                // The pages that work without a mouse still offer the way back to one.
                if !info(self.page).needs_mouse && self.no_mouse_notice(ui, t) {
                    self.search_again();
                }
                self.page_title(ui, t);
                self.page_body(ui, t);
            });
            ui.add_space(bottom);
        });
        w::report_bar_view(ui.ctx(), ui.layer_id(), shown.inner_rect, if self.bar_shown { bar_room } else { 0.0 });
        // A screenshot's scroll position is forced until the page is laid out and the
        // area holds it (or its end, for a shorter page); forcing it any longer would
        // keep the scroll physics busy. A page that does not scroll drops it at once:
        // forced past the end, it would draw an empty pane.
        let max = shown.content_size.y - shown.inner_rect.height();
        if self.shot_scroll.is_some_and(|o| max <= 0.0 || (shown.state.clamped_offset().y - o.min(max)).abs() < 0.5) {
            self.shot_scroll = None;
        }
    }

    /// The page's large title and one-line description, from `PAGES`.
    pub fn default_title(&self, ui: &mut Ui, t: &Tokens) {
        let i = info(self.page);
        w::title_block(ui, t, self.tr(i.title), Some(self.tr(i.desc)));
    }

    /// A page may draw its own title block (the Macros page, for its detail view).
    fn page_title(&mut self, ui: &mut Ui, t: &Tokens) {
        match self.page {
            Page::Macros => self.macros_title(ui, t),
            _ => self.default_title(ui, t),
        }
    }

    fn page_body(&mut self, ui: &mut Ui, t: &Tokens) {
        match self.page {
            Page::Dpi => self.page_dpi(ui, t),
            Page::Performance => self.page_performance(ui, t),
            Page::Sensor => self.page_sensor(ui, t),
            Page::Buttons => self.page_buttons(ui, t),
            Page::Macros => self.page_macros(ui, t),
            Page::Power => self.page_power(ui, t),
            Page::Profiles => self.page_profiles(ui, t),
            Page::Backup => self.page_backup(ui, t),
            Page::Receiver => self.page_receiver(ui, t),
            Page::Preferences => self.page_preferences(ui, t),
            Page::About => self.page_about(ui, t),
        }
    }

    /// Above Preferences and About while no mouse answers: the state screen's action
    /// (and that edits are kept), as a notice. Returns true when the action was clicked.
    /// Each state says what its own screen says: a mouse that is there but does not
    /// answer is never asked to be connected.
    fn no_mouse_notice(&self, ui: &mut Ui, t: &Tokens) -> bool {
        let (text, action) = match self.conn {
            Conn::Connected | Conn::Searching => return false,
            Conn::NotFound => (S::NoMouseBar, S::SearchAgain),
            Conn::Several => (S::SeveralBody, S::SearchAgain),
            Conn::Asleep => (S::NoMouseBarAsleep, S::TryAgain),
            Conn::Failed(_) => (S::FailedBody, S::TryAgain),
            Conn::Stopped(_) => (S::WorkerStopped, S::TryAgain),
        };
        let n = self.pending_cache.len();
        let mut text = self.tr(text).to_string();
        match n {
            0 => {}
            1 => text = format!("{text} {}", self.tr(S::PendingKeptOne)),
            _ => text = format!("{text} {}", self.fill(S::PendingKeptMany, &[&n.to_string()])),
        }
        let clicked = w::notice(ui, t, Tone::Neutral, &text, Some(self.tr(action)));
        ui.add_space(12.0);
        clicked
    }

    /// The pages that need a mouse show this without one: what is going on, what to
    /// do, the core's words behind "Detalhes técnicos", and that edits are kept.
    fn connection_state(&mut self, ui: &mut Ui, t: &Tokens) {
        let (icon, title, body, action) = match &self.conn {
            Conn::Searching => (Icon::Search, S::SearchingTitle, S::SearchingBody, None),
            Conn::NotFound => (Icon::MouseSlash, S::NotFoundTitle, S::NotFoundBody, Some(S::SearchAgain)),
            Conn::Several => (Icon::Mouse, S::SeveralTitle, S::SeveralBody, Some(S::SearchAgain)),
            Conn::Asleep => (Icon::Moon, S::AsleepTitle, S::AsleepBody, Some(S::TryAgain)),
            Conn::Failed(_) => (Icon::Error, S::FailedTitle, S::FailedBody, Some(S::TryAgain)),
            Conn::Stopped(_) => (Icon::Warning, S::FailedTitle, S::WorkerStopped, Some(S::TryAgain)),
            Conn::Connected => return,
        };
        let detail = match &self.conn {
            Conn::Failed(m) | Conn::Stopped(m) if !m.is_empty() => Some(m.clone()),
            _ => None,
        };
        let n = self.pending_cache.len();
        let kept = match n {
            0 => None,
            1 => Some(self.tr(S::PendingKeptOne).to_string()),
            _ => Some(self.fill(S::PendingKeptMany, &[&n.to_string()])),
        };
        let extras = w::StateExtras {
            extra: kept.as_deref(),
            action: action.map(|a| self.tr(a)),
            details: detail.as_deref().map(|d| (self.tr(S::TechDetails), d)),
        };
        if w::state_screen(ui, t, icon, self.tr(title), self.tr(body), extras) {
            self.search_again();
        }
    }

    // -----------------------------------------------------------------------
    // Floating bar

    /// What the floating bar says now, or `None` when it hides: in sync, without a
    /// mouse (the state screen says it), or while a macro is being recorded.
    pub fn bar_state(&self) -> Option<BarView> {
        if self.conn != Conn::Connected || self.macro_ed.recording.is_some() {
            return None;
        }
        let n = self.pending_cache.len();
        let view = |lead: BarLead, text: String, actions: Vec<(BarAction, bool)>| Some(BarView { lead, text, danger: false, actions, progress: None });
        // While the window waits for a write to end before closing, it says so.
        let closing = |text: String| if self.close_after_write { format!("{text}\n{}", self.tr(S::ClosingAfterWrite)) } else { text };
        if let ApplyState::Running { total, done, backup, waiting } = self.apply {
            let text = if waiting {
                self.tr(S::WaitingCommit).to_string()
            } else if total == 0 {
                self.tr(S::ApplyingStart).to_string()
            } else if done == 0 && backup {
                self.tr(S::ApplyingBackup).to_string()
            } else {
                self.fill(S::Applying, &[&done.to_string(), &total.to_string()])
            };
            // The line only for real steps: before the first one, the spinner alone.
            let progress = match (total, waiting) {
                (0, _) => None,
                (_, true) => Some(1.0),
                _ => Some(done as f32 / total as f32),
            };
            return Some(BarView { lead: BarLead::Spinner, text: closing(text), danger: false, actions: Vec::new(), progress });
        }
        // Profile and macro operations have no steps to count.
        if let Some(task) = self.task {
            return view(BarLead::Spinner, closing(self.task_text(task)), Vec::new());
        }
        let outcome_lead = |g: Icon| match g {
            Icon::Error => BarLead::Error,
            Icon::Warning => BarLead::Warning,
            _ => BarLead::Success,
        };
        let pending_words = || if n == 1 { self.tr(S::PendingOne).to_string() } else { self.fill(S::PendingMany, &[&n.to_string()]) };
        // On the Macros page an unsaved macro has the bar, with its own actions. Edits
        // of the settings still waiting are named on a second line: they are applied
        // once the macro is saved or discarded.
        if self.page == Page::Macros && self.macro_ed.dirty() {
            let actions = vec![(BarAction::DiscardMacro, true), (BarAction::SaveMacro, self.macro_can_save())];
            let also = |text: String| if n > 0 { format!("{text}\n{}", pending_words()) } else { text };
            if let Some((g @ (Icon::Error | Icon::Warning), text, _)) = &self.task_outcome {
                return view(outcome_lead(*g), text.clone(), actions);
            }
            if let Some(problem) = self.macro_ed.edit.as_ref().and_then(|m| macro_problem(self.lang, m)) {
                return Some(BarView { lead: BarLead::Error, text: also(problem), danger: true, actions, progress: None });
            }
            let no = (self.macro_ed.selected + 1).to_string();
            return view(BarLead::Pending, also(self.fill(S::MacroUnsavedBar, &[&no])), actions);
        }
        let actions = if n > 0 {
            vec![(BarAction::Discard, true), (BarAction::Apply, self.button_problems().is_empty())]
        } else {
            vec![(BarAction::Refresh, self.editable())]
        };
        // A broken button rule blocks applying, in its own words.
        if n > 0 && !self.button_problems().is_empty() {
            return Some(BarView { lead: BarLead::Error, text: self.tr(S::RulesBlockApply).into(), danger: true, actions, progress: None });
        }
        if let Some((g, text, _)) = &self.task_outcome {
            if *g != Icon::Check || n == 0 {
                let actions = if *g == Icon::Check { Vec::new() } else { actions };
                return view(outcome_lead(*g), text.clone(), actions);
            }
        }
        // The core's English message never appears here.
        let write_failed = |s: S| match s {
            S::WriteAsleep => BarLead::Warning,
            _ => BarLead::Error,
        };
        let failure = match &self.apply {
            ApplyState::Mismatch(Some(off)) => Some((S::Mismatch, self.fill(S::Mismatch, &[&crate::pages::field_name(self.lang, *off)]))),
            ApplyState::Mismatch(None) => Some((S::MismatchUnknown, self.tr(S::MismatchUnknown).into())),
            ApplyState::Failed(kind, _) => {
                let s = match kind {
                    FailKind::Rejected => S::WriteRejected,
                    FailKind::Invalid => S::WriteInvalid,
                    FailKind::ProfileChanged => S::WriteProfileChanged,
                    _ => S::WriteIo,
                };
                Some((s, self.tr(s).into()))
            }
            ApplyState::WriteAsleep => Some((S::WriteAsleep, self.tr(S::WriteAsleep).into())),
            _ => None,
        };
        if let Some((s, text)) = failure {
            return view(write_failed(s), text, actions);
        }
        if n > 0 {
            return view(BarLead::Pending, pending_words(), actions);
        }
        match self.apply {
            ApplyState::Saved => view(BarLead::Success, self.tr(S::Saved).into(), Vec::new()),
            ApplyState::NothingChanged => view(BarLead::Success, self.tr(S::NothingChanged).into(), Vec::new()),
            ApplyState::NotConfirmed => view(BarLead::Warning, self.tr(S::NotConfirmed).into(), actions),
            ApplyState::Unconfirmable => view(BarLead::Warning, self.tr(S::Unconfirmable).into(), actions),
            _ => None,
        }
    }

    /// Whether the bar shows in this frame. A success stays `motion::HOLD` seconds,
    /// with one repaint scheduled for its end, and then fades out. A success is said
    /// once: when its hold ends, or anything else takes the bar (or hides it), what it
    /// reported is done with, so it never comes back later as if it had just happened.
    fn bar_shows(&mut self, ctx: &egui::Context, bar: Option<&BarView>) -> bool {
        if bar.is_none_or(|b| b.lead != BarLead::Success) {
            self.success_since = None;
            self.success_said();
            return bar.is_some();
        }
        let now = ctx.input(|i| i.time);
        let since = *self.success_since.get_or_insert(now);
        let left = f64::from(motion::HOLD) - (now - since);
        if left > 0.0 {
            ctx.request_repaint_after_secs(left as f32);
            return true;
        }
        self.success_said();
        false
    }

    /// Forget the successes the bar reports: a save that went through, and a profile or
    /// macro operation that did.
    fn success_said(&mut self) {
        if matches!(self.apply, ApplyState::Saved | ApplyState::NothingChanged) {
            self.apply = ApplyState::Idle;
        }
        if matches!(self.task_outcome, Some((Icon::Check, ..))) {
            self.task_outcome = None;
        }
    }

    /// The bar shows in this frame.
    #[cfg(test)]
    pub fn bar_visible(&self) -> bool {
        self.bar_shown
    }

    /// The words of a running profile or macro operation.
    fn task_text(&self, task: Task) -> String {
        match task {
            Task::Profile(op) => self
                .tr(match op {
                    ProfileOp::Switch => S::TaskSwitching,
                    ProfileOp::Create => S::TaskCreating,
                    ProfileOp::Rename => S::TaskRenaming,
                    ProfileOp::Delete => S::TaskDeleting,
                })
                .to_string(),
            Task::Macro { op, phase } => match phase {
                MacroPhase::Writing => self.tr(if op == MacroOp::Save { S::MacroWriting } else { S::MacroDeleting }).to_string(),
                MacroPhase::Verifying => self.tr(S::MacroVerifying).to_string(),
                MacroPhase::Retrying(n) => self.fill(S::MacroRetrying, &[&n.to_string()]),
            },
        }
    }

    /// Draw the bar over the bottom of the column, after the page so Tab reaches it
    /// last. Called every frame: it fades in and out by itself.
    fn floating_bar(&mut self, ui: &mut Ui, t: &Tokens, column: Rect) {
        let Some(view) = self.bar_last.clone() else { return };
        let n = self.pending_cache.len();
        // The visible "Aplicar" is short; its spoken name keeps the count.
        let apply_name = if n == 1 { self.tr(S::ApplyOne).to_string() } else { self.fill(S::ApplyMany, &[&n.to_string()]) };
        let labels: Vec<(&str, String, Option<&str>, Kind)> = view
            .actions
            .iter()
            .map(|(a, _)| match a {
                BarAction::Discard => (self.tr(S::Discard), self.tr(S::Discard).to_string(), None, Kind::Neutral),
                BarAction::Apply => (self.tr(S::Apply), apply_name.clone(), Some(self.tr(S::ApplyTip)), Kind::Primary),
                BarAction::Refresh => (self.tr(S::Refresh), self.tr(S::Refresh).to_string(), Some(self.tr(S::RefreshTip)), Kind::Neutral),
                BarAction::DiscardMacro => (self.tr(S::Discard), self.tr(S::DiscardMacro).to_string(), None, Kind::Neutral),
                BarAction::SaveMacro => (self.tr(S::SaveToMouse), self.tr(S::SaveToMouse).to_string(), Some(self.tr(S::SaveMacroTip)), Kind::Primary),
            })
            .collect();
        let buttons: Vec<BarButton> = labels
            .iter()
            .zip(&view.actions)
            .map(|((text, a11y, tip, kind), (_, enabled))| BarButton { text, a11y, tip: *tip, kind: *kind, enabled: *enabled })
            .collect();
        let bar = w::Bar { lead: view.lead, text: &view.text, text_color: view.danger.then_some(t.danger), buttons: &buttons, progress: view.progress };
        if let Some(i) = w::floating_bar(ui, t, Id::NULL.with("floating-bar"), column, self.bar_shown, &bar) {
            self.bar_action(view.actions[i].0);
        }
    }

    fn bar_action(&mut self, a: BarAction) {
        match a {
            BarAction::Discard => self.discard(),
            BarAction::Apply => self.apply_now(),
            BarAction::Refresh => self.refresh(),
            BarAction::DiscardMacro => self.discard_macro(),
            BarAction::SaveMacro => self.save_macro(),
        }
    }

    // -----------------------------------------------------------------------
    // Closing with unsaved work

    /// "Fechar sem aplicar?": Cancel has the focus and is the default, Enter never
    /// confirms, Esc cancels. There is no "apply and close".
    fn close_sheet(&mut self, ctx: &egui::Context, t: &Tokens) {
        let n = self.pending_cache.len();
        let macro_no = self.macro_ed.dirty().then(|| (self.macro_ed.selected + 1).to_string());
        if n == 0 && macro_no.is_none() {
            // The edits went while it was open (the mouse switched profile, a typed
            // number matched the mouse after all): nothing is lost, so close as asked.
            self.close_ask = false;
            self.close_confirmed = true;
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            return;
        }
        let lang = self.lang;
        let mut cancel = false;
        let mut close = false;
        let resp = w::dialog(ctx, t, "close", lang.tr(S::CloseTitle), theme::SHEET_ALERT_WIDTH, |ui| {
            w::sheet_title(ui, t, lang.tr(S::CloseTitle));
            match n {
                0 => {}
                1 => {
                    w::label(ui, lang.tr(S::ClosePendingOne), theme::body(), t.text_primary);
                }
                _ => {
                    w::label(ui, &lang.fill(S::ClosePendingMany, &[&n.to_string()]), theme::body(), t.text_primary);
                }
            }
            if let Some(no) = &macro_no {
                w::label(ui, &lang.fill(S::LeaveMacroBody, &[no]), theme::body(), t.text_primary);
            }
            w::label(ui, lang.tr(S::CloseLost), theme::footnote(), t.text_secondary);
            let buttons = [
                w::SheetButton { text: lang.tr(S::Cancel), kind: Kind::Neutral, enabled: true },
                w::SheetButton { text: lang.tr(S::CloseAnyway), kind: Kind::Destructive, enabled: true },
            ];
            // Cancel has the focus and answers Enter.
            match w::sheet_buttons(ui, t, &buttons, Some(0), true) {
                Some(0) => cancel = true,
                Some(_) => close = true,
                None => {}
            }
        });
        if close {
            self.close_confirmed = true;
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
        if close || cancel || resp.escape {
            self.close_ask = false;
        }
    }
}

/// Up and Down (Home and End) on the focused page list: the page to open. The list
/// keeps the arrows, so they never also move the focus.
fn nav_key(ui: &Ui, id: Id, at: usize) -> Option<Page> {
    w::hold_arrows(ui, id, false, true);
    let last = PAGES.len() - 1;
    let to = ui.input(|i| {
        if i.key_pressed(Key::ArrowUp) {
            Some(at.saturating_sub(1))
        } else if i.key_pressed(Key::ArrowDown) {
            Some((at + 1).min(last))
        } else if i.key_pressed(Key::Home) {
            Some(0)
        } else if i.key_pressed(Key::End) {
            Some(last)
        } else {
            None
        }
    })?;
    Some(PAGES[to].page)
}

/// Disable what is behind a sheet, for assistive technology too, without the dimming
/// egui adds to a disabled `Ui`.
fn set_behind(ui: &mut Ui, behind: bool) {
    if behind {
        ui.visuals_mut().disabled_alpha = 1.0;
        ui.disable();
    }
}

/// The widget (as drawn in the last pass) can take the keyboard focus: the widgets
/// sense only hover while disabled, so egui drops the focus they had.
fn focusable(r: &egui::Response) -> bool {
    r.enabled() && r.sense.is_focusable()
}

/// The page where a setting is edited.
pub fn page_of(s: &Setting) -> Page {
    match s {
        Setting::Polling(_) | Setting::KeyScan(_) | Setting::SensorMode(_) => Page::Performance,
        Setting::DpiStage(_) | Setting::DpiStages(_) | Setting::Dpi { .. } | Setting::DpiList(_) => Page::Dpi,
        Setting::Lod(_)
        | Setting::MotionSync(_)
        | Setting::AngleSnap(_)
        | Setting::Ripple(_)
        | Setting::Glass(_)
        | Setting::SensorAngle(_) => Page::Sensor,
        Setting::DebouncePress(_) | Setting::DebounceRelease(_) | Setting::Button { .. } => Page::Buttons,
        Setting::Sleep(_) | Setting::RfPower(_) | Setting::LowBatteryLight(_) => Page::Power,
    }
}

pub fn theme_preference(p: ThemePref) -> ThemePreference {
    match p {
        ThemePref::System => ThemePreference::System,
        ThemePref::Light => ThemePreference::Light,
        ThemePref::Dark => ThemePreference::Dark,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::worker::Worker;
    use std::sync::mpsc;
    use std::time::Duration;

    const FIXTURE: &[u8] = include_bytes!("../../tests/fixtures/vt7max_profile0.bin");

    /// A window connected to the fake mouse; the worker runs synchronously.
    fn connected() -> (App, Worker, mpsc::Receiver<Ev>) {
        let (tx, rx) = mpsc::channel();
        let mut worker = crate::demo::worker(
            |_| {},
            Box::new(move |e| {
                let _ = tx.send(e);
            }),
        );
        worker.commit_interval = Some(Duration::from_millis(1));
        let mut app = App::new(Lang::En, Prefs::default(), true, None);
        app.save_prefs = false;
        worker.handle(Cmd::Connect);
        feed(&mut app, &rx);
        assert_eq!(app.conn, Conn::Connected);
        (app, worker, rx)
    }

    fn feed(app: &mut App, rx: &mpsc::Receiver<Ev>) {
        for e in rx.try_iter() {
            app.on_event(e);
        }
    }

    /// `PAGES` is in `Page` order, which is the sidebar's.
    #[test]
    fn the_page_table_follows_the_page_order() {
        for (i, p) in PAGES.iter().enumerate() {
            assert_eq!(p.page as usize, i, "{:?}", p.page);
            assert_eq!(info(p.page).page, p.page);
            // Only the app's own pages work without a mouse.
            assert_eq!(!p.needs_mouse, matches!(p.page, Page::Preferences | Page::About), "{:?}", p.page);
        }
    }

    #[test]
    fn a_number_still_being_typed_is_applied() {
        let (mut app, _w, _rx) = connected();
        let x = app.profile.as_ref().unwrap().dpi_x[0];
        let typed = if x == 1600 { 1650 } else { 1600 };
        app.edit_buffer = Some((Id::NULL.with("field"), typed.to_string()));
        app.edit_target = Some((0, 0));
        app.recompute_pending();
        assert!(app.pending().is_empty(), "not in the draft yet");
        app.apply_now();
        assert!(app.busy());
        assert!(app.pending().iter().any(|s| matches!(s, Setting::Dpi { stage: 1, x, .. } if *x == typed)), "{:?}", app.pending());
        // and "Discard" drops it instead of bringing it back
        let (mut app, _w, _rx) = connected();
        app.edit_buffer = Some((Id::NULL.with("field"), typed.to_string()));
        app.edit_target = Some((0, 0));
        app.discard();
        app.commit_typed();
        assert!(app.pending().is_empty());
    }

    #[test]
    fn status_never_moves_the_active_stage_past_the_draft() {
        let (mut app, mut w, rx) = connected();
        let enabled = app.profile.as_ref().unwrap().stages_enabled;
        assert!(enabled >= 2, "fixture has several stages");
        let d = app.draft.as_mut().unwrap();
        d.active = 0;
        while d.stages.len() > 1 {
            d.remove_stage(d.stages.len() - 1);
        }
        app.profile.as_mut().unwrap().active_stage = 0;
        app.recompute_pending();
        w.poll_status(Duration::ZERO);
        let mut s = rx.try_iter().find_map(|e| match e {
            Ev::Status(s) => Some(s),
            _ => None,
        });
        let mut s = s.take().expect("a status report");
        s.profile = app.connection.as_ref().unwrap().profile_no;
        s.active_stage = enabled - 1;
        app.on_event(Ev::Status(s));
        let d = app.draft.as_ref().unwrap();
        assert_eq!(d.active, 0);
        let p = app.profile.as_ref().unwrap();
        // whatever the index, the settings never name a stage beyond the draft
        let settings = draft::to_settings(p, d);
        assert!(rvt::settings::plan(p, &settings).is_ok(), "{settings:?}");
    }

    #[test]
    fn a_reconnect_keeps_the_edits_and_clears_the_asleep_warning() {
        let (mut app, mut w, rx) = connected();
        app.draft.as_mut().unwrap().sleep_min = 10;
        app.recompute_pending();
        app.apply = ApplyState::WriteAsleep;
        w.handle(Cmd::Connect);
        feed(&mut app, &rx);
        assert_eq!(app.pending(), &[Setting::Sleep(10)]);
        assert_eq!(app.apply, ApplyState::Idle);
    }

    #[test]
    fn a_reconnect_clears_a_list_that_could_not_be_read() {
        let (mut app, mut w, rx) = connected();
        // a refresh while the mouse cannot be reached: the lists asked with it fail too
        let failed = |op, kind| Ev::Failed(Failure { op, kind, message: "x".into(), offset: None });
        app.on_event(failed(Op::Refresh, FailKind::Asleep));
        app.on_event(failed(Op::Profile, FailKind::Rejected));
        app.on_event(failed(Op::Macro, FailKind::Rejected));
        assert_eq!(app.conn, Conn::Asleep);
        assert!(app.task_outcome.is_some());
        // it wakes and the worker reconnects by itself: the lists are asked for again
        w.handle(Cmd::Connect);
        feed(&mut app, &rx);
        assert_eq!(app.conn, Conn::Connected);
        assert!(app.task_outcome.is_none());
    }

    #[test]
    fn a_profile_switch_starts_a_fresh_draft() {
        let (mut app, _w, _rx) = connected();
        app.draft.as_mut().unwrap().sleep_min = 10;
        app.recompute_pending();
        app.on_event(Ev::Profile { profile_no: 1, block: FIXTURE.to_vec() });
        assert!(app.pending().is_empty());
        assert_eq!(app.connection.as_ref().unwrap().profile_no, 1);
        // the same profile again keeps edits
        app.draft.as_mut().unwrap().sleep_min = 10;
        app.recompute_pending();
        app.on_event(Ev::Profile { profile_no: 1, block: FIXTURE.to_vec() });
        assert_eq!(app.pending().len(), 1);
    }

    #[test]
    fn closing_the_window_while_pairing_takes_the_safe_way_out() {
        let (mut app, _w, _rx) = connected();
        let mut r = rvt::fake::FakeReceiver::new();
        r.pairing_ends_after = None; // nobody pairs: it would run until the time is up
        let shared = crate::demo::SharedReceiver(std::sync::Arc::new(std::sync::Mutex::new(r)));
        let (tx, rx) = mpsc::channel();
        let mut w = crate::demo::worker_with_receiver(|_| {}, shared.clone(), Box::new(move |e| {
            let _ = tx.send(e);
        }));
        w.pair_timing.poll_interval = Duration::ZERO;
        w.pair_timing.exit_checks = 3;
        app.pairing = Some(PairModal::new());
        app.pairing.as_mut().unwrap().check = Some(Ok(rvt::pairing::ReceiverState { mode: 0, address: [1, 2, 3, 4], extra: [0; 4] }));
        app.pairing.as_mut().unwrap().start(0.0);
        let cancel = app.pairing.as_ref().unwrap().cancel.clone();
        // the close waits, and asks the pairing to stop
        assert!(app.on_close_requested());
        assert!(app.close_after_pair && app.pairing_running());
        assert!(cancel.load(std::sync::atomic::Ordering::SeqCst));
        w.handle(Cmd::Pair { cancel });
        feed(&mut app, &rx);
        // the core sent A1 84 and read the mode back before the pairing ended
        let log = shared.0.lock().unwrap().log.clone();
        let exit = log.iter().position(|f| f[0] == 0xA1 && f[1] == 0x84).expect("A1 84 was sent");
        assert!(log[exit + 1..].iter().any(|f| f[0] == 0xA7), "the mode was checked after A1 84");
        assert_eq!(shared.0.lock().unwrap().work_mode, 0);
        // now the window may close
        assert!(!app.pairing_running());
        assert!(app.close_after_pair);
    }

    #[test]
    fn a_pending_switch_asks_first_and_a_status_switch_follows_the_mouse() {
        let (tx, rx) = mpsc::channel();
        let (mut w, mouse) = crate::demo::worker_shared(|_| {}, crate::demo::demo_receiver(), Box::new(move |e| {
            let _ = tx.send(e);
        }));
        w.commit_interval = Some(Duration::from_millis(1));
        let mut app = App::new(Lang::En, Prefs::default(), true, None);
        app.save_prefs = false;
        w.handle(Cmd::Connect);
        w.handle(Cmd::ListProfiles);
        feed(&mut app, &rx);
        app.draft.as_mut().unwrap().sleep_min = 10;
        app.recompute_pending();
        app.request_switch(1);
        assert_eq!(app.dialog, Some(Dialog::SwitchPending { target: 1 }));
        assert!(app.task.is_none(), "nothing was sent");
        // the mouse changes profile by itself (a "next profile" button): the window
        // follows, keeps its page, and the old edits are dropped
        app.page = Page::Macros;
        {
            let mut f = mouse.0.lock().unwrap();
            f.status_interval = Duration::ZERO;
            f.mem[0x10C] = 1;
            f.mem[0x10D] = 1;
        }
        w.poll_status(Duration::ZERO);
        feed(&mut app, &rx);
        assert_eq!(app.active_profile(), Some(1));
        assert_eq!(app.page, Page::Macros);
        assert!(app.pending().is_empty());
        assert_eq!(app.dialog, None);
        assert_eq!(app.profile_name(1).as_deref(), Some("Trabalho"));
    }

    #[test]
    fn a_broken_button_rule_blocks_applying() {
        let (mut app, _w, _rx) = connected();
        app.draft.as_mut().unwrap().buttons[0] = rvt::buttons::Action::Key(4);
        app.recompute_pending();
        assert_eq!(app.button_problems(), vec![RuleProblem::NoLeftClick]);
        app.apply_now();
        assert!(!app.busy(), "nothing is written while a rule is broken");
    }

    #[test]
    fn a_worker_that_stops_ends_a_running_pairing_and_every_wait() {
        let mut app = App::new(Lang::En, Prefs::default(), true, None);
        let (tx, cmd_rx) = mpsc::channel();
        let (ev_tx, ev_rx) = mpsc::channel::<Ev>();
        app.connect_worker(tx, ev_rx);
        app.conn = Conn::Connected;
        app.pairing = Some(PairModal::new());
        app.pairing.as_mut().unwrap().start(0.0);
        app.task = Some(Task::Profile(ProfileOp::Switch));
        app.switch_after_apply = Some(1);
        assert!(app.on_close_requested(), "the close waits for the pairing");
        drop(ev_tx);
        drop(cmd_rx);
        app.drain_events();
        assert!(!app.worker_alive());
        let p = app.pairing.as_ref().unwrap();
        assert!(matches!(p.stage, PairStage::Done(Err(_))), "{:?}", p.stage);
        assert!(!p.running() && p.can_close());
        // the failure step offers a recovery, but nothing that would wait on the worker
        assert!(p.recovery().is_some());
        assert!(app.task.is_none() && app.switch_after_apply.is_none());
        assert!(!app.close_after_pair && !app.close_after_write);
        assert!(!app.on_close_requested(), "the window can close now");
    }

    #[test]
    fn a_reconnect_drops_a_waiting_switch() {
        let (mut app, mut w, rx) = connected();
        app.switch_after_apply = Some(1);
        app.dialog = Some(Dialog::SwitchPending { target: 1 });
        w.handle(Cmd::Connect);
        feed(&mut app, &rx);
        assert_eq!(app.switch_after_apply, None);
        // the same profile: the question about leaving it still holds
        assert_eq!(app.dialog, Some(Dialog::SwitchPending { target: 1 }));
        // a failed connection drops it too
        app.switch_after_apply = Some(1);
        app.on_event(Ev::Failed(Failure { op: Op::Connect, kind: FailKind::NotFound, message: String::new(), offset: None }));
        assert_eq!(app.switch_after_apply, None);
    }

    #[test]
    fn a_worker_that_stops_becomes_an_error_state() {
        let mut app = App::new(Lang::En, Prefs::default(), true, None);
        let (tx, _cmd_rx) = mpsc::channel();
        let (ev_tx, ev_rx) = mpsc::channel::<Ev>();
        app.connect_worker(tx, ev_rx);
        app.apply = ApplyState::Running { total: 3, done: 1, backup: true, waiting: false };
        drop(ev_tx);
        app.drain_events();
        assert!(matches!(app.conn, Conn::Stopped(_)));
        assert!(!app.busy());
        // a spawner that fails also says so instead of searching forever
        let mut app = App::new(Lang::En, Prefs::default(), true, None);
        app.start_worker(Box::new(|| Err("no thread".into())));
        assert_eq!(app.conn, Conn::Stopped("no thread".into()));
    }
}
