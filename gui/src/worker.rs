//! The worker thread: the only owner of the device. The window sends commands and
//! gets events back. Every write goes through `settings::plan` (or `plan_restore`)
//! and `Device::apply`; nothing here builds a frame.
//!
//! While idle the worker waits on the mouse's own status report (about every 3 s)
//! with a short timeout, then looks at the command queue: battery and DPI stay live
//! without polling the mouse.

use rvt::backup::{self, Backup};
use rvt::device::{BackupPlan, CommitOutcome, Device, Event as DevEvent, FieldOutcome, Info, Pauses, WriteOptions};
use rvt::error::Error;
use rvt::macro_dev::{ButtonRef, MacroEntry};
use rvt::macros::Macro;
use rvt::pairing::{self, FailureParts, PairHost, PairOutcome, PairStep, PairTiming, ReceiverPort, ReceiverState, Recovery};
use std::panic::{AssertUnwindSafe, catch_unwind};
use rvt::profile::{self, FieldWrite, Profile};
use rvt::profiles::{ManageOptions, ProfileList};
use rvt::protocol::{self, Link};
use rvt::settings::{self, Setting};
use rvt::status::{self, Status};
use rvt::transport::Transport;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, TryRecvError};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// How long one idle wait for a status report lasts before the queue is checked.
pub const IDLE_WAIT: Duration = Duration::from_millis(200);
/// How often to look for a receiver again while none is attached.
pub const RESCAN_EVERY: Duration = Duration::from_secs(3);
/// How long after a refused wake-up reconnect a second refusal counts as a real one
/// (an awake mouse reports about every 3 s).
const WAKE_GRACE: Duration = Duration::from_secs(10);

#[derive(Clone, Debug)]
pub enum Cmd {
    Connect,
    Refresh,
    /// Write `settings` to `profile` (0-based), the profile the window's draft was
    /// made for. Nothing is written when the mouse is on another profile by then.
    Apply { profile: u8, settings: Vec<Setting> },
    BackupNow,
    ListBackups,
    PlanRestore(String),
    /// Restore the backup `id` onto `profile`, but only if the mouse is still on it
    /// and still differs from the backup exactly as in `expected`, the table the user
    /// confirmed.
    Restore { id: String, expected: Vec<Diff>, profile: u8 },
    ListProfiles,
    SwitchProfile(u8),
    CreateProfile { n: u8, name: String, copy_from: Option<u8> },
    RenameProfile { n: u8, name: String },
    DeleteProfile(u8),
    ListMacros,
    SaveMacro { n: usize, m: Macro },
    DeleteMacro(usize),
    /// Read the receiver: versions, work mode and radio address.
    ReceiverStatus,
    /// The read-only checks before pairing.
    PairCheck,
    /// Pair. `cancel` set (the window is closing) stops it the core's safe way.
    Pair { cancel: Arc<AtomicBool> },
    PairExit,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Op {
    Connect,
    Refresh,
    Apply,
    Backup,
    PlanRestore,
    Profile,
    Macro,
    Receiver,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProfileOp {
    Switch,
    Create,
    Rename,
    Delete,
}

/// What a finished profile operation has to say.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProfileDone {
    pub op: ProfileOp,
    /// 0-based.
    pub n: u8,
    /// The name as written, for create and rename.
    pub name: String,
    pub name_was_cut: bool,
    /// A delete of the active profile moved the mouse to profile 1.
    pub switched_to_first: bool,
    pub backup: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MacroOp {
    Save,
    Delete,
}

/// Where a macro save stands, from the core's own progress lines.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MacroPhase {
    Writing,
    /// Written; waiting (4 s on the mouse) before reading it back.
    Verifying,
    /// It did not hold: running the save again (attempt number).
    Retrying(u32),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MacroFail {
    /// Buttons use the macro: refused, nothing written.
    InUse(Vec<ButtonRef>),
    Other(Failure),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReceiverInfo {
    pub link: Link,
    pub versions: Option<rvt::device::ReceiverVersions>,
    pub work_mode: u8,
    /// The receiver's own state (radio address), or why it could not be read.
    pub state: Result<ReceiverState, Failure>,
}

/// A pairing that did not end paired.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PairFail {
    /// The core's report: why, the state left, and the recovery it names.
    Stopped(FailureParts),
    /// A check before anything was sent, or another error.
    Other(Failure),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FailKind {
    NotFound,
    Several,
    Asleep,
    Mismatch,
    Rejected,
    Invalid,
    Io,
    /// The mouse is on another profile than the one the edits were made for.
    ProfileChanged,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Failure {
    pub op: Op,
    pub kind: FailKind,
    /// The core's message, in English: shown only as a technical detail.
    pub message: String,
    /// The field a read-back mismatch stopped at.
    pub offset: Option<u16>,
}

#[derive(Clone, Debug)]
pub struct Connection {
    pub info: Info,
    pub profile_no: u8,
    pub block: Vec<u8>,
    pub vendor_app: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Progress {
    /// Planned: this many field writes (some may turn out unchanged).
    Started { total: usize },
    BackupSaved(String),
    Field { done: usize, total: usize },
    WaitingForCommit,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BackupEntry {
    pub id: String,
    pub created: u64,
    pub profile: u8,
    pub firmware: Option<String>,
}

/// One setting a restore would change: field offset, bytes now, bytes in the backup.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Diff {
    pub offset: u16,
    pub old: Vec<u8>,
    pub new: Vec<u8>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RestorePlan {
    pub id: String,
    pub backup_profile: u8,
    pub target_profile: u8,
    pub diffs: Vec<Diff>,
    /// Sent instead of a write: the mouse no longer matched the confirmed table.
    pub changed: bool,
}

#[derive(Clone, Debug)]
pub enum Ev {
    Searching,
    Connected(Box<Connection>),
    /// A fresh read of the profile `profile_no` (the worker follows the mouse's
    /// active profile from its status report).
    Profile { profile_no: u8, block: Vec<u8> },
    Status(Status),
    VendorApp(bool),
    Progress(Progress),
    Applied { commit: CommitOutcome, written: usize },
    Failed(Failure),
    Backups { list: Vec<BackupEntry>, utc_offset_min: i64 },
    BackupSaved(String),
    RestorePlan(RestorePlan),
    Profiles(ProfileList),
    /// A profile operation started (so the window can say so) and ended.
    ProfileBusy(ProfileOp),
    ProfileDone(Result<ProfileDone, (ProfileOp, Failure)>),
    Macros(Vec<MacroEntry>),
    MacroProgress(MacroPhase),
    MacroDone { op: MacroOp, n: usize, result: Result<u32, MacroFail> },
    Receiver(ReceiverInfo),
    PairChecked(Result<ReceiverState, Failure>),
    PairStep(PairStep),
    /// The pairing ended: the new address, or how it stopped.
    PairDone(Result<[u8; 4], PairFail>),
    PairExited(Result<(), PairFail>),
}

/// Opens the one receiver attached, for its status and for pairing.
pub type ReceiverOpener = Box<dyn FnMut() -> Result<Box<dyn ReceiverPort>, Error> + Send>;

/// The window as the pairing's host: progress goes out as events, the word was
/// typed in the window already, and a closing window asks the pairing to stop.
struct GuiHost<'a> {
    emit: &'a mut Emit,
    cancel: Arc<AtomicBool>,
}

impl PairHost for GuiHost<'_> {
    fn say(&mut self, _line: &str) {}
    fn ask(&mut self, _prompt: &str) -> Option<String> {
        // The window enables "Start" only once the word was typed.
        Some(pairing::CONFIRM_WORD.to_string())
    }
    fn random4(&mut self) -> [u8; 4] {
        pairing::random4()
    }
    fn interrupted(&mut self) -> bool {
        self.cancel.load(Ordering::SeqCst)
    }
    fn step(&mut self, step: PairStep) {
        (self.emit)(Ev::PairStep(step));
    }
}

fn pair_fail(e: &Error, op: Op) -> PairFail {
    match pairing::failure_parts(e) {
        Some(p) => PairFail::Stopped(p),
        None => PairFail::Other(classify(op, e)),
    }
}

/// The report of a pairing step that panicked, in the core's shape: the receiver is
/// in normal mode when the exit after it worked, otherwise it must be replugged.
fn panicked_parts(why: &str, exited: bool) -> PairFail {
    let (state, recover, recovery) = if exited {
        ("A1 84 was sent afterwards and A7 reads 0: the receiver is in normal mode", "pair again", Recovery::PairAgain)
    } else {
        ("the receiver could not be confirmed out of pairing mode", "unplug the receiver, plug it back in, then pair again", Recovery::Unplug)
    };
    PairFail::Stopped(FailureParts { why: why.into(), state: state.into(), recover: recover.into(), recovery })
}

/// Where backups go: the core's folder on disk, or memory (demo mode, so the fake
/// mouse never fills the real backup folder).
pub enum BackupStore {
    Disk(PathBuf),
    Memory(Vec<(String, Backup)>),
}

pub struct Opened {
    pub transport: Box<dyn Transport>,
    pub usb_pid: u16,
}

pub type Opener = Box<dyn FnMut() -> Result<Opened, Error> + Send>;
pub type Emit = Box<dyn FnMut(Ev) + Send>;

pub struct Worker {
    opener: Opener,
    vendor_check: Box<dyn Fn() -> bool + Send>,
    pub store: BackupStore,
    emit: Emit,
    dev: Option<Device<Box<dyn Transport>>>,
    info: Option<Info>,
    profile_no: u8,
    /// The last vendor-app check, so a change is reported once.
    vendor_last: Option<bool>,
    /// When reading a status report last failed, so a lasting error is not retried
    /// in a tight loop.
    last_status_error: Option<Instant>,
    /// The transport is open but the mouse did not answer: retry on its next status report.
    asleep: bool,
    /// Set only while a status report is acted on: the mouse is awake, so a refusal
    /// then is a real one.
    woke: bool,
    /// When the reconnect that a status report started was last refused. The link to
    /// the receiver may still be forming when the first report arrives, so one refusal
    /// is forgiven and the next report decides.
    wake_refused: Option<Instant>,
    /// The status collection cannot be read: wait on the queue instead.
    status_broken: bool,
    /// No device: look again every `RESCAN_EVERY`.
    rescan: bool,
    /// Overrides for tests (the commit wait of the core is 8 s).
    pub commit_interval: Option<Duration>,
    pub commit_timeout: Option<Duration>,
    utc_offset: Option<i64>,
    pub utc_offset_lookup: fn() -> i64,
    /// Overrides the pauses of the profile and macro procedures (tests, screenshots).
    pub pauses: Option<Pauses>,
    pub receiver_opener: Option<ReceiverOpener>,
    pub pair_timing: PairTiming,
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

fn classify(op: Op, e: &Error) -> Failure {
    let kind = match e {
        Error::NoDevice(_) => FailKind::NotFound,
        Error::Usage(m) if m.contains("several") => FailKind::Several,
        Error::NoReply(_) => FailKind::Asleep,
        Error::Verify(_) => FailKind::Mismatch,
        Error::Rejected(_) => FailKind::Rejected,
        Error::Invalid(_) | Error::Usage(_) => FailKind::Invalid,
        Error::Io(_) | Error::Protocol(_) => FailKind::Io,
    };
    Failure { op, kind, message: e.to_string(), offset: None }
}

impl Worker {
    pub fn new(opener: Opener, vendor_check: Box<dyn Fn() -> bool + Send>, store: BackupStore, emit: Emit) -> Worker {
        Worker {
            opener,
            vendor_check,
            store,
            emit,
            dev: None,
            info: None,
            profile_no: 0,
            vendor_last: None,
            last_status_error: None,
            asleep: false,
            woke: false,
            wake_refused: None,
            status_broken: false,
            rescan: false,
            commit_interval: None,
            commit_timeout: None,
            utc_offset: None,
            utc_offset_lookup: || 0,
            pauses: None,
            receiver_opener: None,
            pair_timing: PairTiming::VENDOR,
        }
    }

    fn fail(&mut self, op: Op, e: &Error) {
        let f = classify(op, e);
        (self.emit)(Ev::Failed(f));
    }

    /// `classify` for a failed read. A read refused on the wireless link means the
    /// receiver cannot reach the mouse, so it counts as no answer: a VT7 MAX receiver
    /// answered `00 A5 A3` at once to the first read of a mouse left untouched for
    /// hours, presumably in deep sleep; switched off or out of range is expected to
    /// look the same (PROTOCOL.md 2). While a status report is acted on the mouse is
    /// awake, so a refusal then is reported as one (`on_status` forgives the first
    /// refusal of a wake-up reconnect).
    fn read_failure(&self, op: Op, e: &Error) -> Failure {
        let mut f = classify(op, e);
        let wireless = self.dev.as_ref().is_some_and(|d| d.link() == Link::Wireless);
        if f.kind == FailKind::Rejected && wireless && !self.woke {
            f.kind = FailKind::Asleep;
        }
        f
    }

    /// Look for the vendor application and report it when that changed.
    fn check_vendor(&mut self) {
        let running = (self.vendor_check)();
        if self.vendor_last != Some(running) {
            self.vendor_last = Some(running);
            (self.emit)(Ev::VendorApp(running));
        }
    }

    /// The thread body: runs until the window drops its sender.
    pub fn run(mut self, rx: Receiver<Cmd>) {
        loop {
            let listening = self.dev.is_some() && !self.status_broken;
            if listening {
                self.poll_status(IDLE_WAIT);
                loop {
                    match rx.try_recv() {
                        Ok(cmd) => self.handle(cmd),
                        Err(TryRecvError::Empty) => break,
                        Err(TryRecvError::Disconnected) => return,
                    }
                }
            } else {
                let wait = if self.rescan { RESCAN_EVERY } else { Duration::from_secs(3600) };
                match rx.recv_timeout(wait) {
                    Ok(cmd) => self.handle(cmd),
                    Err(RecvTimeoutError::Timeout) => {
                        if self.rescan {
                            self.connect(true);
                        }
                    }
                    Err(RecvTimeoutError::Disconnected) => return,
                }
            }
        }
    }

    /// Wait up to `timeout` for one status report and act on it.
    pub fn poll_status(&mut self, timeout: Duration) {
        let Some(dev) = self.dev.as_mut() else { return };
        match dev.transport_mut().read_status(timeout) {
            Ok(Some(buf)) => {
                let Ok(s) = status::parse(&buf) else { return };
                // It sent a report, so it is awake while this report is acted on.
                self.woke = true;
                self.on_status(s);
                self.woke = false;
            }
            Ok(None) => {}
            Err(Error::NoDevice(_)) => self.status_broken = true,
            Err(_) => {
                // Unplugged, or a passing read error: open the device again. A real
                // removal ends as "not found" and the rescan; a passing error just
                // reconnects, and the window keeps the edits it holds.
                self.dev = None;
                self.info = None;
                self.asleep = false;
                let now = Instant::now();
                let repeated = self.last_status_error.is_some_and(|t| now.duration_since(t) < RESCAN_EVERY * 2);
                self.last_status_error = Some(now);
                if repeated {
                    // The same error again right after reopening: wait for the rescan.
                    self.rescan = true;
                    (self.emit)(Ev::Failed(Failure {
                        op: Op::Connect,
                        kind: FailKind::NotFound,
                        message: "the device went away".into(),
                        offset: None,
                    }));
                } else {
                    self.connect(false);
                }
            }
        }
    }

    fn on_status(&mut self, s: status::Status) {
        if self.asleep {
            // It is awake: try again now. The first refusal is forgiven (the link to the
            // receiver may still be forming); a second one on a following report is real.
            let strict = self.wake_refused.is_some_and(|t| t.elapsed() < WAKE_GRACE);
            self.woke = strict;
            self.connect(false);
            self.woke = true;
            self.wake_refused = (self.asleep && !strict).then(Instant::now);
            return;
        }
        let profile_changed = s.profile != self.profile_no && s.profile < profile::COUNT;
        (self.emit)(Ev::Status(s.clone()));
        // A report arrives about every 3 s: a cheap moment to notice A HUB.
        self.check_vendor();
        if profile_changed {
            // The mouse changed profile by itself (a "next profile" button).
            self.profile_no = s.profile;
            self.refresh();
            self.list_profiles();
        }
    }

    pub fn handle(&mut self, cmd: Cmd) {
        match cmd {
            Cmd::Connect => self.connect(false),
            Cmd::Refresh => self.refresh(),
            Cmd::Apply { profile, settings } => self.apply_settings(profile, &settings),
            Cmd::BackupNow => self.backup_now(),
            Cmd::ListBackups => self.list_backups(),
            Cmd::PlanRestore(id) => self.plan_restore(&id),
            Cmd::Restore { id, expected, profile } => self.restore(&id, &expected, profile),
            Cmd::ListProfiles => self.list_profiles(),
            Cmd::SwitchProfile(n) => self.profile_op(ProfileOp::Switch, n, String::new(), None),
            Cmd::CreateProfile { n, name, copy_from } => self.profile_op(ProfileOp::Create, n, name, copy_from),
            Cmd::RenameProfile { n, name } => self.profile_op(ProfileOp::Rename, n, name, None),
            Cmd::DeleteProfile(n) => self.profile_op(ProfileOp::Delete, n, String::new(), None),
            Cmd::ListMacros => self.list_macros(),
            Cmd::SaveMacro { n, m } => self.save_macro(n, &m),
            Cmd::DeleteMacro(n) => self.delete_macro(n),
            Cmd::ReceiverStatus => self.receiver_status(),
            Cmd::PairCheck => self.pair_check(),
            Cmd::Pair { cancel } => self.pair(cancel),
            Cmd::PairExit => self.pair_exit(),
        }
    }

    // -----------------------------------------------------------------------
    // Profiles

    fn list_profiles(&mut self) {
        let Some(dev) = self.dev.as_mut() else { return };
        match dev.list_profiles(None) {
            Ok(l) => (self.emit)(Ev::Profiles(l)),
            Err(e) => self.fail(Op::Profile, &e),
        }
    }

    /// A backup of profile `n` before a destructive step: on disk through the core,
    /// or in memory in demo mode.
    fn manage_backup(&mut self, n: u8) -> Option<BackupPlan> {
        match &self.store {
            BackupStore::Disk(dir) => {
                let created = now();
                Some(BackupPlan {
                    path: dir.join(format!("profile{}-{created}.txt", n + 1)),
                    created,
                    mouse_pid: self.info.map(|i| i.mouse_pid),
                    firmware: self.info.map(|i| protocol::format_version(u32::from(i.mouse_version))),
                })
            }
            BackupStore::Memory(_) => {
                if let Some(Ok(block)) = self.dev.as_mut().map(|d| d.read_profile(n)) {
                    let keep = self.profile_no;
                    self.profile_no = n;
                    self.memory_backup(block);
                    self.profile_no = keep;
                }
                None
            }
        }
    }

    fn profile_op(&mut self, op: ProfileOp, n: u8, name: String, copy_from: Option<u8>) {
        if self.dev.is_none() {
            return (self.emit)(Ev::ProfileDone(Err((op, classify(Op::Profile, &Error::NoDevice("no device".into()))))));
        }
        (self.emit)(Ev::ProfileBusy(op));
        let mut done = ProfileDone { op, n, name, name_was_cut: false, switched_to_first: false, backup: None };
        let backup = match op {
            ProfileOp::Delete => self.manage_backup(n),
            ProfileOp::Create if copy_from.is_some() => self.manage_backup(n),
            _ => None,
        };
        let dev = self.dev.as_mut().expect("checked above");
        let opts = ManageOptions { no_wait: false, backup };
        let mut quiet = |_: &str| {};
        let result: Result<(), Error> = match op {
            ProfileOp::Switch => dev.switch_profile(n, false, &mut quiet).map(|_| ()),
            ProfileOp::Create => dev.create_profile(n, &done.name, copy_from, &opts, &mut quiet).map(|r| {
                done.name = r.name;
                done.name_was_cut = r.name_was_cut;
                done.backup = r.copy.and_then(|c| c.backup_path).map(|p| p.display().to_string());
            }),
            ProfileOp::Rename => dev.rename_profile(n, &done.name, false).map(|r| {
                done.name = r.name;
                done.name_was_cut = r.name_was_cut;
            }),
            ProfileOp::Delete => dev.delete_profile(n, &opts, &mut quiet).map(|r| {
                done.switched_to_first = r.switched_to_first;
                done.backup = r.backup_path.map(|p| p.display().to_string());
            }),
        };
        // Follow the mouse to whatever profile is active now, whatever happened.
        if let Ok(a) = dev.read_active() {
            if a < profile::COUNT {
                self.profile_no = a;
            }
        }
        if matches!(self.store, BackupStore::Memory(_)) && op == ProfileOp::Delete {
            self.list_backups();
        }
        // The new list and profile go out first: the window keeps its controls off
        // until "done", so nothing is edited against a profile that is no longer shown.
        self.list_profiles();
        self.refresh();
        match result {
            Ok(()) => (self.emit)(Ev::ProfileDone(Ok(done))),
            Err(e) => (self.emit)(Ev::ProfileDone(Err((op, classify(Op::Profile, &e))))),
        }
    }

    // -----------------------------------------------------------------------
    // Macros

    fn list_macros(&mut self) {
        let Some(dev) = self.dev.as_mut() else { return };
        match dev.list_macros() {
            Ok(l) => (self.emit)(Ev::Macros(l)),
            Err(e) => self.fail(Op::Macro, &e),
        }
    }

    fn save_macro(&mut self, n: usize, m: &Macro) {
        let Some(dev) = self.dev.as_mut() else {
            return (self.emit)(Ev::MacroDone {
                op: MacroOp::Save,
                n,
                result: Err(MacroFail::Other(classify(Op::Macro, &Error::NoDevice("no device".into())))),
            });
        };
        let emit = &mut self.emit;
        emit(Ev::MacroProgress(MacroPhase::Writing));
        let mut say = |line: &str| {
            if line.contains("written; waiting") {
                emit(Ev::MacroProgress(MacroPhase::Verifying));
            } else if let Some(at) = line.find("attempt ") {
                let n = line[at + 8..].split_whitespace().next().and_then(|s| s.parse().ok()).unwrap_or(2);
                emit(Ev::MacroProgress(MacroPhase::Retrying(n)));
            }
        };
        let result = match dev.save_macro(n, m, &mut say) {
            Ok(r) => Ok(r.attempt),
            Err(e) => Err(match dev.macro_users(n) {
                Ok(users) if !users.is_empty() && matches!(e, Error::Invalid(_)) => MacroFail::InUse(users),
                _ => MacroFail::Other(classify(Op::Macro, &e)),
            }),
        };
        (self.emit)(Ev::MacroDone { op: MacroOp::Save, n, result });
        self.list_macros();
    }

    fn delete_macro(&mut self, n: usize) {
        let Some(dev) = self.dev.as_mut() else { return };
        let emit = &mut self.emit;
        emit(Ev::MacroProgress(MacroPhase::Writing));
        let mut say = |line: &str| {
            if line.contains("written; waiting") {
                emit(Ev::MacroProgress(MacroPhase::Verifying));
            }
        };
        let result = match dev.delete_macro(n, &mut say) {
            Ok(r) => Ok(r.attempt),
            Err(e) => Err(match dev.macro_users(n) {
                Ok(users) if !users.is_empty() => MacroFail::InUse(users),
                _ => MacroFail::Other(classify(Op::Macro, &e)),
            }),
        };
        (self.emit)(Ev::MacroDone { op: MacroOp::Delete, n, result });
        self.list_macros();
    }

    // -----------------------------------------------------------------------
    // Receiver and pairing

    fn open_receiver(&mut self) -> Result<Box<dyn ReceiverPort>, Error> {
        match self.receiver_opener.as_mut() {
            Some(open) => open(),
            None => Err(Error::NoDevice("no receiver".into())),
        }
    }

    fn receiver_status(&mut self) {
        let Some(info) = self.info else { return };
        let state = self
            .open_receiver()
            .and_then(|mut port| pairing::status(&mut *port))
            .map_err(|e| classify(Op::Receiver, &e));
        (self.emit)(Ev::Receiver(ReceiverInfo { link: info.link, versions: info.receiver, work_mode: info.work_mode, state }));
    }

    fn pair_check(&mut self) {
        let r = self.open_receiver().and_then(|mut port| pairing::precheck(&mut *port));
        (self.emit)(Ev::PairChecked(r.map_err(|e| classify(Op::Receiver, &e))));
    }

    /// Nothing else runs while this does: the mouse's own channel is closed first and
    /// opened again only when the pairing has ended, whichever way.
    fn pair(&mut self, cancel: Arc<AtomicBool>) {
        self.dev = None;
        self.info = None;
        let result = match self.open_receiver() {
            Ok(mut port) => {
                let timing = self.pair_timing;
                let mut host = GuiHost { emit: &mut self.emit, cancel: cancel.clone() };
                // A panic inside must not leave the receiver in pairing mode with no
                // one to say so: it ends as a failure, after the core's own exit.
                let run = catch_unwind(AssertUnwindSafe(|| pairing::pair(&mut *port, &mut host, &timing)));
                drop(port);
                match run {
                    Ok(Ok(PairOutcome::Paired { address })) => Ok(address),
                    Ok(Ok(PairOutcome::Cancelled)) => Err(PairFail::Other(classify(Op::Receiver, &Error::Usage("cancelled".into())))),
                    Ok(Err(e)) => Err(pair_fail(&e, Op::Receiver)),
                    Err(_) => Err(self.exit_after_panic("the pairing stopped on an internal error")),
                }
            }
            Err(e) => Err(pair_fail(&e, Op::Receiver)),
        };
        let cancelled = cancel.load(Ordering::SeqCst);
        (self.emit)(Ev::PairDone(result));
        if !cancelled {
            self.connect(false);
        }
    }

    fn pair_exit(&mut self) {
        let result = self.try_exit().map_err(|e| match e {
            Some(e) => pair_fail(&e, Op::Receiver),
            None => panicked_parts("leaving pairing mode stopped on an internal error", false),
        });
        (self.emit)(Ev::PairExited(result));
        self.receiver_status();
    }

    /// The core's way out of pairing mode (A1 84, then the mode read back). `None`:
    /// it panicked.
    fn try_exit(&mut self) -> Result<(), Option<Error>> {
        let timing = self.pair_timing;
        let mut port = self.open_receiver().map_err(Some)?;
        let mut host = GuiHost { emit: &mut self.emit, cancel: Arc::new(AtomicBool::new(false)) };
        match catch_unwind(AssertUnwindSafe(|| pairing::exit(&mut *port, &timing, &mut host))) {
            Ok(r) => r.map_err(Some),
            Err(_) => Err(None),
        }
    }

    /// After a panic in the pairing: take the receiver out of pairing mode the core's
    /// way and report the state it is left in, with the recovery that fits.
    fn exit_after_panic(&mut self, why: &str) -> PairFail {
        panicked_parts(why, self.try_exit().is_ok())
    }

    /// Open the device (unless it is open and only asleep), read its info and profile.
    /// `quiet`: an automatic rescan, which reports only a change.
    fn connect(&mut self, quiet: bool) {
        if !quiet {
            (self.emit)(Ev::Searching);
        }
        if self.dev.is_none() || !self.asleep {
            self.dev = None;
            match (self.opener)() {
                Ok(o) => {
                    let link = Link::default_for_pid(o.usb_pid);
                    let mut d = Device::new(o.transport, link);
                    if let Some(i) = self.commit_interval {
                        d.commit_interval = i;
                    }
                    if let Some(t) = self.commit_timeout {
                        d.commit_timeout = t;
                    }
                    if let Some(p) = self.pauses {
                        d.pauses = p;
                    }
                    self.dev = Some(d);
                    self.status_broken = false;
                    self.rescan = false;
                }
                Err(e) => {
                    let f = classify(Op::Connect, &e);
                    self.rescan = f.kind == FailKind::NotFound || f.kind == FailKind::Several;
                    if !quiet {
                        (self.emit)(Ev::Failed(f));
                    }
                    return;
                }
            }
        }
        if quiet {
            (self.emit)(Ev::Searching);
        }
        let dev = self.dev.as_mut().expect("opened above");
        // Start on the profile the mouse is on (0x010C), not always on the first one.
        let result = dev.info().and_then(|info| {
            if let Ok(a) = dev.read_active() {
                if a < profile::COUNT {
                    self.profile_no = a;
                }
            }
            Ok((info, dev.read_profile(self.profile_no)?))
        });
        match result {
            Ok((info, block)) => {
                self.asleep = false;
                self.info = Some(info);
                let vendor_app = (self.vendor_check)();
                self.vendor_last = Some(vendor_app);
                (self.emit)(Ev::Connected(Box::new(Connection {
                    info,
                    profile_no: self.profile_no,
                    block,
                    vendor_app,
                })));
            }
            Err(e) => {
                let f = self.read_failure(Op::Connect, &e);
                self.asleep = f.kind == FailKind::Asleep;
                if !self.asleep {
                    self.dev = None;
                }
                (self.emit)(Ev::Failed(f));
            }
        }
    }

    fn refresh(&mut self) {
        let Some(dev) = self.dev.as_mut() else {
            return self.connect(false);
        };
        match dev.read_profile(self.profile_no) {
            Ok(block) => {
                let profile_no = self.profile_no;
                (self.emit)(Ev::Profile { profile_no, block });
                self.check_vendor();
            }
            Err(e) => {
                let f = self.read_failure(Op::Refresh, &e);
                self.asleep = f.kind == FailKind::Asleep;
                (self.emit)(Ev::Failed(f));
            }
        }
    }

    fn backup_plan(&self) -> Option<BackupPlan> {
        let BackupStore::Disk(dir) = &self.store else { return None };
        let created = now();
        Some(BackupPlan {
            path: dir.join(format!("profile{}-{created}.txt", self.profile_no)),
            created,
            mouse_pid: self.info.map(|i| i.mouse_pid),
            firmware: self.info.map(|i| protocol::format_version(u32::from(i.mouse_version))),
        })
    }

    fn memory_backup(&mut self, block: Vec<u8>) {
        let created = now();
        let fw = self.info.map(|i| protocol::format_version(u32::from(i.mouse_version)));
        let pid = self.info.map(|i| i.mouse_pid);
        let profile = self.profile_no;
        if let BackupStore::Memory(list) = &mut self.store {
            let id = format!("memory-{}", list.len() + 1);
            list.push((id, Backup { profile, created, mouse_pid: pid, firmware: fw, block }));
        }
    }

    /// Plan against the profile as it is on the mouse now, then write.
    fn apply_settings(&mut self, profile: u8, s: &[Setting]) {
        if self.dev.is_none() {
            return self.fail(Op::Apply, &Error::NoDevice("no device".into()));
        }
        if self.profile_changed(profile) {
            return;
        }
        let Some(dev) = self.dev.as_mut() else { return };
        (self.emit)(Ev::Progress(Progress::Started { total: 0 }));
        // A macro button is checked against the macros on the mouse.
        let planned = dev
            .read_profile(self.profile_no)
            .and_then(|block| Ok((Profile::decode(&block)?, block)))
            .and_then(|(current, block)| {
                Ok((settings::plan_with(&current, s, &mut |i| dev.macro_state(usize::from(i)))?, block))
            });
        match planned {
            Ok((plan, block)) => self.write(&plan.writes, block),
            // Nothing was written: a refused read is the mouse not answering.
            Err(e) => {
                let f = self.read_failure(Op::Apply, &e);
                (self.emit)(Ev::Failed(f));
            }
        }
    }

    /// The edits were made for `profile`, but the mouse is on another one now (its
    /// "next profile" button, or a profile operation that ended first): write
    /// nothing, say so, and send the profile it is on.
    fn profile_changed(&mut self, profile: u8) -> bool {
        if profile == self.profile_no {
            return false;
        }
        (self.emit)(Ev::Failed(Failure {
            op: Op::Apply,
            kind: FailKind::ProfileChanged,
            message: format!(
                "the edits were made for profile {} but the mouse is on profile {}; nothing was written",
                u16::from(profile) + 1,
                u16::from(self.profile_no) + 1
            ),
            offset: None,
        }));
        self.refresh();
        true
    }

    /// The common write path of apply and restore: `Device::apply`, then a fresh read.
    fn write(&mut self, writes: &[FieldWrite], block_before: Vec<u8>) {
        self.check_vendor();
        let changes = writes.iter().any(|w| {
            let a = usize::from(w.offset);
            block_before[a..a + w.bytes.len()] != w.bytes[..]
        });
        if changes {
            self.memory_backup_if_needed(&block_before);
        }
        let opts = WriteOptions {
            profile: self.profile_no,
            dry_run: false,
            no_wait: false,
            backup: self.backup_plan(),
        };
        let total = writes.len();
        (self.emit)(Ev::Progress(Progress::Started { total }));
        let emit = &mut self.emit;
        let dev = self.dev.as_mut().expect("checked by the caller");
        let mut done = 0;
        let result = dev.apply(writes, &opts, &mut |e| match e {
            DevEvent::BackupSaved(p) => emit(Ev::Progress(Progress::BackupSaved(p.display().to_string()))),
            DevEvent::Field(_) => {
                done += 1;
                emit(Ev::Progress(Progress::Field { done, total }));
            }
            DevEvent::WaitingForCommit => emit(Ev::Progress(Progress::WaitingForCommit)),
        });
        match result {
            Ok(report) => {
                let written = report.results.iter().filter(|r| r.outcome == FieldOutcome::Written).count();
                self.refresh();
                (self.emit)(Ev::Applied { commit: report.commit, written });
            }
            Err(e) => {
                self.asleep = matches!(e, Error::NoReply(_));
                let mut f = classify(Op::Apply, &e);
                if f.kind == FailKind::Mismatch {
                    // The fields before it were reported one by one: it is the next one.
                    f.offset = writes.get(done).map(|w| w.offset);
                }
                (self.emit)(Ev::Failed(f));
                // Show what the mouse holds now. Reading writes nothing.
                if !self.asleep {
                    self.refresh();
                }
            }
        }
    }

    fn memory_backup_if_needed(&mut self, block: &[u8]) {
        if matches!(self.store, BackupStore::Memory(_)) {
            self.memory_backup(block.to_vec());
            self.list_backups();
        }
    }

    fn backup_now(&mut self) {
        let Some(dev) = self.dev.as_mut() else {
            return self.fail(Op::Backup, &Error::NoDevice("no device".into()));
        };
        let block = match dev.read_profile(self.profile_no) {
            Ok(b) => b,
            Err(e) => return self.fail(Op::Backup, &e),
        };
        match &self.store {
            BackupStore::Disk(_) => {
                let plan = self.backup_plan().expect("disk store");
                let b = Backup {
                    profile: self.profile_no,
                    created: plan.created,
                    mouse_pid: plan.mouse_pid,
                    firmware: plan.firmware,
                    block,
                };
                match backup::save(&plan.path, &b, false) {
                    Ok(p) => (self.emit)(Ev::BackupSaved(p.display().to_string())),
                    Err(e) => return self.fail(Op::Backup, &e),
                }
            }
            BackupStore::Memory(_) => {
                self.memory_backup(block);
                let id = match &self.store {
                    BackupStore::Memory(l) => l.last().map(|(id, _)| id.clone()).unwrap_or_default(),
                    BackupStore::Disk(_) => String::new(),
                };
                (self.emit)(Ev::BackupSaved(id));
            }
        }
        self.list_backups();
    }

    fn list_backups(&mut self) {
        let offset = *self.utc_offset.get_or_insert_with(self.utc_offset_lookup);
        let mut list: Vec<BackupEntry> = match &self.store {
            BackupStore::Memory(l) => l
                .iter()
                .map(|(id, b)| BackupEntry { id: id.clone(), created: b.created, profile: b.profile, firmware: b.firmware.clone() })
                .collect(),
            BackupStore::Disk(dir) => match std::fs::read_dir(dir) {
                Ok(entries) => entries
                    .filter_map(Result::ok)
                    .map(|e| e.path())
                    .filter(|p| p.extension().is_some_and(|x| x == "txt"))
                    .filter_map(|p| {
                        let b = backup::load(&p).ok()?;
                        Some(BackupEntry {
                            id: p.display().to_string(),
                            created: b.created,
                            profile: b.profile,
                            firmware: b.firmware,
                        })
                    })
                    .collect(),
                Err(_) => Vec::new(), // no folder yet: no backups
            },
        };
        list.sort_by(|a, b| b.created.cmp(&a.created).then(b.id.cmp(&a.id)));
        list.truncate(50);
        (self.emit)(Ev::Backups { list, utc_offset_min: offset });
    }

    fn load_backup(&self, id: &str) -> Result<Backup, Error> {
        match &self.store {
            BackupStore::Disk(_) => backup::load(std::path::Path::new(id)),
            BackupStore::Memory(l) => l
                .iter()
                .find(|(i, _)| i == id)
                .map(|(_, b)| b.clone())
                .ok_or_else(|| Error::Invalid(format!("backup {id} not found"))),
        }
    }

    /// Load the backup and compare it with the profile on the mouse now.
    fn restore_plan(&mut self, id: &str) -> Result<(Backup, Vec<u8>, settings::Plan), Error> {
        let b = self.load_backup(id)?;
        let dev = self.dev.as_mut().ok_or_else(|| Error::NoDevice("no device".into()))?;
        let current = dev.read_profile(self.profile_no)?;
        let plan = settings::plan_restore(&current, &b.block)?;
        Ok((b, current, plan))
    }

    fn plan_restore(&mut self, id: &str) {
        match self.restore_plan(id) {
            Ok((b, current, plan)) => {
                let diffs = diffs_of(&plan, &current);
                (self.emit)(Ev::RestorePlan(RestorePlan {
                    id: id.to_string(),
                    backup_profile: b.profile,
                    target_profile: self.profile_no,
                    diffs,
                    changed: false,
                }));
            }
            Err(e) => self.fail(Op::PlanRestore, &e),
        }
    }

    /// Restore writes settings only. The plan is recomputed against the mouse as it
    /// is now and written only when it is exactly the table the user confirmed;
    /// otherwise the new table goes back to the window and nothing is written.
    fn restore(&mut self, id: &str, expected: &[Diff], profile: u8) {
        if self.dev.is_some() && self.profile_changed(profile) {
            return;
        }
        match self.restore_plan(id) {
            Ok((b, current, plan)) => {
                let diffs = diffs_of(&plan, &current);
                if diffs != expected {
                    (self.emit)(Ev::RestorePlan(RestorePlan {
                        id: id.to_string(),
                        backup_profile: b.profile,
                        target_profile: self.profile_no,
                        diffs,
                        changed: true,
                    }));
                    return;
                }
                (self.emit)(Ev::Progress(Progress::Started { total: plan.writes.len() }));
                self.write(&plan.writes, current);
            }
            // Nothing was written: a refused read is the mouse not answering.
            Err(e) => {
                let f = self.read_failure(Op::Apply, &e);
                (self.emit)(Ev::Failed(f));
            }
        }
    }
}

/// Each write of a restore plan with the bytes it replaces.
fn diffs_of(plan: &settings::Plan, current: &[u8]) -> Vec<Diff> {
    plan.writes
        .iter()
        .map(|w| {
            let a = usize::from(w.offset);
            Diff { offset: w.offset, old: current[a..a + w.bytes.len()].to_vec(), new: w.bytes.clone() }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use rvt::device::CommitOutcome;
    use rvt::fake::Fake;
    use std::sync::mpsc;

    const FIXTURE: &[u8] = include_bytes!("../../tests/fixtures/vt7max_profile0.bin");

    fn worker_with(setup: impl Fn(&mut Fake) + Send + 'static, store: BackupStore) -> (Worker, mpsc::Receiver<Ev>) {
        let (tx, rx) = mpsc::channel();
        let opener: Opener = Box::new(move || {
            let mut f = Fake::new();
            f.status_interval = Duration::ZERO;
            setup(&mut f);
            Ok(Opened { transport: Box::new(f), usb_pid: 0x1416 })
        });
        let mut w = Worker::new(opener, Box::new(|| false), store, Box::new(move |e| {
            let _ = tx.send(e);
        }));
        w.commit_interval = Some(Duration::from_millis(1));
        w.commit_timeout = Some(Duration::from_millis(300));
        (w, rx)
    }

    fn apply(settings: Vec<Setting>) -> Cmd {
        Cmd::Apply { profile: 0, settings }
    }

    fn drain(rx: &mpsc::Receiver<Ev>) -> Vec<Ev> {
        rx.try_iter().collect()
    }

    fn connected(events: &[Ev]) -> Option<&Connection> {
        events.iter().find_map(|e| match e {
            Ev::Connected(c) => Some(&**c),
            _ => None,
        })
    }

    fn failure(events: &[Ev]) -> Option<&Failure> {
        events.iter().find_map(|e| match e {
            Ev::Failed(f) => Some(f),
            _ => None,
        })
    }

    fn last_profile(events: &[Ev]) -> Option<Profile> {
        events.iter().rev().find_map(|e| match e {
            Ev::Profile { block, .. } => Some(Profile::decode(block).unwrap()),
            _ => None,
        })
    }

    #[test]
    fn connect_reads_info_and_profile() {
        let (mut w, rx) = worker_with(|_| {}, BackupStore::Memory(Vec::new()));
        w.handle(Cmd::Connect);
        let ev = drain(&rx);
        assert!(matches!(ev[0], Ev::Searching));
        let c = connected(&ev).expect("connected");
        assert_eq!(c.info.mouse_pid, 0x4616);
        assert_eq!(c.info.mouse_version, 145);
        assert_eq!(c.block, FIXTURE);
        // the live status comes from the mouse's own report
        w.poll_status(Duration::from_millis(10));
        let ev = drain(&rx);
        match &ev[..] {
            [Ev::Status(s)] => assert_eq!((s.battery_percent, s.dpi_x), (59, 3200)),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn apply_then_reread() {
        let (mut w, rx) = worker_with(|_| {}, BackupStore::Memory(Vec::new()));
        w.handle(Cmd::Connect);
        drain(&rx);
        w.handle(apply(vec![Setting::Polling(1000), Setting::Sleep(10), Setting::AngleSnap(false)]));
        let ev = drain(&rx);
        assert!(failure(&ev).is_none(), "{ev:?}");
        let fields = ev.iter().filter(|e| matches!(e, Ev::Progress(Progress::Field { .. }))).count();
        assert_eq!(fields, 3);
        assert!(ev.iter().any(|e| matches!(e, Ev::Progress(Progress::WaitingForCommit))));
        let p = last_profile(&ev).expect("re-read after the write");
        assert_eq!((p.polling_hz, p.sleep_minutes, p.angle_snapping, p.ripple), (Some(1000), 10, false, true));
        match ev.last() {
            Some(Ev::Applied { commit: CommitOutcome::Reached { .. }, written: 3 }) => {}
            other => panic!("{other:?}"),
        }
        // the state before the write was kept as a (memory) backup
        let BackupStore::Memory(list) = &w.store else { unreachable!() };
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].1.block, FIXTURE);
        // the same settings again change nothing and save no second backup
        w.handle(apply(vec![Setting::Polling(1000)]));
        let ev = drain(&rx);
        assert!(matches!(ev.last(), Some(Ev::Applied { commit: CommitOutcome::Skipped, written: 0 })));
        let BackupStore::Memory(list) = &w.store else { unreachable!() };
        assert_eq!(list.len(), 1);
    }

    #[test]
    fn edits_for_another_profile_are_not_written() {
        let (mut w, rx) = worker_with(|_| {}, BackupStore::Memory(Vec::new()));
        w.handle(Cmd::Connect);
        let on = connected(&drain(&rx)).expect("connected").profile_no;
        // the window still showed profile `other` when the mouse moved on
        let other = (on + 1) % profile::COUNT;
        w.handle(Cmd::Apply { profile: other, settings: vec![Setting::Sleep(10)] });
        let ev = drain(&rx);
        assert_eq!(failure(&ev).map(|f| (f.op, f.kind)), Some((Op::Apply, FailKind::ProfileChanged)));
        assert!(!ev.iter().any(|e| matches!(e, Ev::Progress(_) | Ev::Applied { .. })), "{ev:?}");
        // the profile it is on goes back to the window, unchanged
        assert!(ev.iter().any(|e| matches!(e, Ev::Profile { profile_no, block } if *profile_no == on && block == FIXTURE)));
        let BackupStore::Memory(list) = &w.store else { unreachable!() };
        assert!(list.is_empty(), "nothing was written, so no backup either");
        // a restore planned for another profile is refused the same way
        w.handle(Cmd::Restore { id: "x".into(), expected: Vec::new(), profile: other });
        assert_eq!(failure(&drain(&rx)).map(|f| f.kind), Some(FailKind::ProfileChanged));
    }

    #[test]
    fn plan_errors_send_nothing() {
        let (mut w, rx) = worker_with(|_| {}, BackupStore::Memory(Vec::new()));
        w.handle(Cmd::Connect);
        drain(&rx);
        // office is not offered at the fixture's 8000 Hz
        w.handle(apply(vec![Setting::SensorMode(0)]));
        let ev = drain(&rx);
        assert_eq!(failure(&ev).map(|f| f.kind), Some(FailKind::Invalid));
        assert!(!ev.iter().any(|e| matches!(e, Ev::Progress(Progress::Field { .. }))));
    }

    #[test]
    fn asleep_then_answering_after_a_status_report() {
        let (mut w, rx) = worker_with(|f| f.asleep = Some(2), BackupStore::Memory(Vec::new()));
        w.handle(Cmd::Connect);
        let ev = drain(&rx);
        assert_eq!(failure(&ev).map(|f| (f.op, f.kind)), Some((Op::Connect, FailKind::Asleep)));
        assert!(connected(&ev).is_none());
        // two quiet waits, then the mouse is moved and reports: the worker retries by itself
        w.poll_status(Duration::from_millis(1));
        w.poll_status(Duration::from_millis(1));
        assert!(connected(&drain(&rx)).is_none());
        w.poll_status(Duration::from_millis(1));
        let ev = drain(&rx);
        let c = connected(&ev).expect("connected after the status report");
        assert_eq!(c.block, FIXTURE);
    }

    /// A worker on one mouse the test can still reach after the worker opened it.
    fn worker_on(f: Fake, usb_pid: u16) -> (Worker, mpsc::Receiver<Ev>, crate::demo::SharedFake) {
        let shared = crate::demo::SharedFake(Arc::new(std::sync::Mutex::new(f)));
        let mouse = shared.clone();
        let (tx, rx) = mpsc::channel();
        let opener: Opener = Box::new(move || Ok(Opened { transport: Box::new(mouse.clone()), usb_pid }));
        let w = Worker::new(opener, Box::new(|| false), BackupStore::Memory(Vec::new()), Box::new(move |e| {
            let _ = tx.send(e);
        }));
        (w, rx, shared)
    }

    fn failures(events: &[Ev]) -> Vec<(Op, FailKind)> {
        events
            .iter()
            .filter_map(|e| match e {
                Ev::Failed(f) => Some((f.op, f.kind)),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn a_receiver_that_cannot_reach_the_mouse_counts_as_asleep() {
        // what the real receiver did after a night: 00 A5 A3 at once, no status report
        let (mut w, rx) = worker_with(|f| f.out_of_reach = Some(2), BackupStore::Memory(Vec::new()));
        w.handle(Cmd::Connect);
        let ev = drain(&rx);
        assert_eq!(failures(&ev), vec![(Op::Connect, FailKind::Asleep)]);
        assert!(failure(&ev).unwrap().message.contains("rejected"), "the core's message stays as the detail");
        assert!(connected(&ev).is_none());
        // two quiet waits, then the mouse is back and reports: the worker connects by itself
        w.poll_status(Duration::from_millis(1));
        w.poll_status(Duration::from_millis(1));
        assert!(drain(&rx).is_empty());
        w.poll_status(Duration::from_millis(1));
        let ev = drain(&rx);
        assert!(failure(&ev).is_none(), "{ev:?}");
        assert_eq!(connected(&ev).expect("connected after the status report").block, FIXTURE);
    }

    #[test]
    fn a_mouse_that_reports_but_keeps_refusing_is_a_real_failure() {
        let mut f = Fake::new();
        f.status_interval = Duration::ZERO;
        f.reject_reads = true;
        let (mut w, rx, mouse) = worker_on(f, 0x1416);
        w.handle(Cmd::Connect);
        assert_eq!(failures(&drain(&rx)), vec![(Op::Connect, FailKind::Asleep)]);
        // it reports, so it is awake; the first refusal is forgiven (the link may still be forming)
        w.poll_status(Duration::from_millis(1));
        let ev = drain(&rx);
        assert_eq!(failures(&ev), vec![(Op::Connect, FailKind::Asleep)]);
        assert!(w.dev.is_some() && w.asleep, "still waiting with the device open");
        // the next report decides: a second refusal is a real one
        w.poll_status(Duration::from_millis(1));
        let ev = drain(&rx);
        assert_eq!(failures(&ev), vec![(Op::Connect, FailKind::Rejected)]);
        assert!(connected(&ev).is_none());
        assert!(w.dev.is_none() && !w.asleep);
        // and the retrying ends there: nothing more is sent, nothing more reported
        let sent = mouse.0.lock().unwrap().exchanges;
        for _ in 0..3 {
            w.poll_status(Duration::from_millis(1));
        }
        assert!(drain(&rx).is_empty());
        assert_eq!(mouse.0.lock().unwrap().exchanges, sent);
    }

    #[test]
    fn a_refusal_while_the_link_forms_again_is_forgiven_once() {
        let mut f = Fake::new();
        f.status_interval = Duration::ZERO;
        f.reject_reads = true;
        let (mut w, rx, mouse) = worker_on(f, 0x1416);
        w.handle(Cmd::Connect);
        assert_eq!(failures(&drain(&rx)), vec![(Op::Connect, FailKind::Asleep)]);
        // the first report after waking: the read is still refused, and that is not final
        w.poll_status(Duration::from_millis(1));
        assert_eq!(failures(&drain(&rx)), vec![(Op::Connect, FailKind::Asleep)]);
        // by the next report the mouse answers
        mouse.0.lock().unwrap().reject_reads = false;
        w.poll_status(Duration::from_millis(1));
        let ev = drain(&rx);
        assert!(failure(&ev).is_none(), "{ev:?}");
        assert_eq!(connected(&ev).expect("connected on the second report").block, FIXTURE);
        // and a later sleep starts from a clean slate
        assert!(w.wake_refused.is_none());
    }

    #[test]
    fn a_refusal_on_the_cable_is_reported_as_before() {
        let mut f = Fake::wired();
        f.reject_reads = true;
        let (mut w, rx, _) = worker_on(f, 0x4616);
        w.handle(Cmd::Connect);
        let ev = drain(&rx);
        assert_eq!(failures(&ev), vec![(Op::Connect, FailKind::Rejected)]);
        assert!(w.dev.is_none() && !w.asleep);
    }

    #[test]
    fn a_refused_refresh_waits_for_the_mouse_to_wake() {
        let mut f = Fake::new();
        f.status_interval = Duration::ZERO;
        let (mut w, rx, mouse) = worker_on(f, 0x1416);
        w.handle(Cmd::Connect);
        assert!(connected(&drain(&rx)).is_some());
        mouse.0.lock().unwrap().out_of_reach = Some(1);
        w.handle(Cmd::Refresh);
        assert_eq!(failures(&drain(&rx)), vec![(Op::Refresh, FailKind::Asleep)]);
        w.poll_status(Duration::from_millis(1));
        assert!(drain(&rx).is_empty());
        w.poll_status(Duration::from_millis(1));
        let ev = drain(&rx);
        assert!(failure(&ev).is_none(), "{ev:?}");
        assert_eq!(connected(&ev).expect("a fresh connection").block, FIXTURE);
    }

    #[test]
    fn an_apply_whose_read_is_refused_says_the_mouse_is_not_answering() {
        let (mut w, rx, mouse) = worker_on(Fake::new(), 0x1416);
        w.handle(Cmd::Connect);
        assert!(connected(&drain(&rx)).is_some());
        mouse.0.lock().unwrap().out_of_reach = Some(1);
        w.handle(apply(vec![Setting::Sleep(10)]));
        let ev = drain(&rx);
        assert_eq!(failures(&ev), vec![(Op::Apply, FailKind::Asleep)]);
        let fake = mouse.0.lock().unwrap();
        assert_eq!(fake.log.iter().filter(|f| f[1] == 0xA5).count(), 0, "no write frame was sent");
    }

    #[test]
    fn a_restore_whose_read_is_refused_says_the_mouse_is_not_answering() {
        let (mut w, rx, mouse) = worker_on(Fake::new(), 0x1416);
        w.handle(Cmd::Connect);
        let on = connected(&drain(&rx)).expect("connected").profile_no;
        w.handle(Cmd::BackupNow);
        drain(&rx);
        mouse.0.lock().unwrap().out_of_reach = Some(1);
        w.handle(Cmd::Restore { id: "memory-1".into(), expected: Vec::new(), profile: on });
        assert_eq!(failures(&drain(&rx)), vec![(Op::Apply, FailKind::Asleep)]);
        let fake = mouse.0.lock().unwrap();
        assert_eq!(fake.log.iter().filter(|f| f[1] == 0xA5).count(), 0, "no write frame was sent");
    }

    #[test]
    fn a_wake_does_not_make_later_refusals_real() {
        let mut f = Fake::new();
        f.status_interval = Duration::ZERO;
        let (mut w, rx, mouse) = worker_on(f, 0x1416);
        w.handle(Cmd::Connect);
        assert!(connected(&drain(&rx)).is_some());
        mouse.0.lock().unwrap().out_of_reach = Some(0);
        w.handle(Cmd::Refresh);
        assert_eq!(failures(&drain(&rx)), vec![(Op::Refresh, FailKind::Asleep)]);
        w.poll_status(Duration::from_millis(1));
        assert!(connected(&drain(&rx)).is_some());
        // it sleeps again: the earlier report proves nothing now
        mouse.0.lock().unwrap().out_of_reach = Some(5);
        w.handle(Cmd::Refresh);
        assert_eq!(failures(&drain(&rx)), vec![(Op::Refresh, FailKind::Asleep)]);
    }

    #[test]
    fn a_refusal_right_after_a_profile_change_report_is_a_real_one() {
        let mut f = Fake::new();
        f.status_interval = Duration::ZERO;
        let (mut w, rx, mouse) = worker_on(f, 0x1416);
        w.handle(Cmd::Connect);
        let on = connected(&drain(&rx)).expect("connected").profile_no;
        {
            // the mouse's own "next profile" button, then its reads are refused
            let mut g = mouse.0.lock().unwrap();
            g.mem[0x010C] = (on + 1) % profile::COUNT;
            g.reject_reads = true;
        }
        w.poll_status(Duration::from_millis(1));
        let ev = drain(&rx);
        assert_eq!(failures(&ev).first(), Some(&(Op::Refresh, FailKind::Rejected)), "{ev:?}");
        assert!(!w.asleep);
        for _ in 0..3 {
            w.poll_status(Duration::from_millis(1));
        }
        assert!(failures(&drain(&rx)).is_empty());
    }

    #[test]
    fn manual_retry_while_asleep_reuses_the_open_device() {
        let (mut w, rx) = worker_with(|f| f.asleep = Some(1), BackupStore::Memory(Vec::new()));
        w.handle(Cmd::Connect);
        drain(&rx);
        w.handle(Cmd::Connect); // still asleep: no status report yet
        assert_eq!(failure(&drain(&rx)).map(|f| f.kind), Some(FailKind::Asleep));
    }

    #[test]
    fn readback_mismatch_stops_and_rereads() {
        let (mut w, rx) = worker_with(|f| f.ignore_writes = true, BackupStore::Memory(Vec::new()));
        w.handle(Cmd::Connect);
        drain(&rx);
        w.handle(apply(vec![Setting::Sleep(10), Setting::Glass(true)]));
        let ev = drain(&rx);
        let f = failure(&ev).expect("mismatch");
        assert_eq!((f.op, f.kind), (Op::Apply, FailKind::Mismatch));
        assert_eq!(f.offset, Some(profile::OFF_SLEEP), "names the field it stopped at");
        let fields = ev.iter().filter(|e| matches!(e, Ev::Progress(Progress::Field { .. }))).count();
        assert_eq!(fields, 0, "stopped at the first field");
        assert_eq!(last_profile(&ev).unwrap().sleep_minutes, 50);
    }

    #[test]
    fn not_found_and_several() {
        for (err, kind) in [
            (Error::NoDevice("no Rapoo device".into()), FailKind::NotFound),
            (Error::Usage("several Rapoo devices share the product id 0x1416".into()), FailKind::Several),
        ] {
            let (tx, rx) = mpsc::channel();
            let e2 = err.clone();
            let mut w = Worker::new(Box::new(move || Err(e2.clone())), Box::new(|| false), BackupStore::Memory(Vec::new()), Box::new(move |e| {
                let _ = tx.send(e);
            }));
            w.handle(Cmd::Connect);
            assert_eq!(failure(&drain(&rx)).map(|f| f.kind), Some(kind));
            assert!(w.rescan, "keeps looking");
        }
    }

    #[test]
    fn restore_plan_and_restore() {
        let mut changed = FIXTURE.to_vec();
        changed[640] = 0x82; // 4000 Hz
        changed[706] = 10; // sleep 10 min
        changed[0] = 0x07; // a button slot: never restored
        let b = Backup { profile: 0, created: 1_700_000_000, mouse_pid: Some(0x4616), firmware: Some("1.45".into()), block: changed };
        let (mut w, rx) = worker_with(|_| {}, BackupStore::Memory(vec![("m1".into(), b)]));
        w.handle(Cmd::Connect);
        w.handle(Cmd::ListBackups);
        let ev = drain(&rx);
        match ev.last() {
            Some(Ev::Backups { list, .. }) => assert_eq!(list[0].id, "m1"),
            other => panic!("{other:?}"),
        }
        w.handle(Cmd::PlanRestore("m1".into()));
        let plan = match drain(&rx).pop() {
            Some(Ev::RestorePlan(p)) => p,
            other => panic!("{other:?}"),
        };
        let offsets: Vec<u16> = plan.diffs.iter().map(|d| d.offset).collect();
        assert_eq!(offsets, vec![640, 706]);
        assert_eq!(plan.diffs[0].old, vec![0x81]);
        assert_eq!(plan.diffs[0].new, vec![0x82]);

        // a table that no longer matches the mouse writes nothing
        w.handle(Cmd::Restore { id: "m1".into(), expected: plan.diffs[..1].to_vec(), profile: 0 });
        let ev = drain(&rx);
        assert!(!ev.iter().any(|e| matches!(e, Ev::Progress(_))), "{ev:?}");
        match ev.last() {
            Some(Ev::RestorePlan(p)) => assert!(p.changed && p.diffs == plan.diffs),
            other => panic!("{other:?}"),
        }

        w.handle(Cmd::Restore { id: "m1".into(), expected: plan.diffs.clone(), profile: 0 });
        let ev = drain(&rx);
        assert!(failure(&ev).is_none(), "{ev:?}");
        let p = last_profile(&ev).unwrap();
        assert_eq!((p.polling_hz, p.sleep_minutes), (Some(4000), 10));
        assert_eq!(p.buttons[0], [3, 0, 1, 0], "button slots untouched");
        assert!(matches!(ev.last(), Some(Ev::Applied { written: 2, .. })));
        // nothing left to restore
        w.handle(Cmd::PlanRestore("m1".into()));
        match drain(&rx).pop() {
            Some(Ev::RestorePlan(p)) => assert!(p.diffs.is_empty()),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn disk_backups_go_to_the_given_folder() {
        let dir = std::env::temp_dir().join(format!("rvt-gui-worker-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let (mut w, rx) = worker_with(|_| {}, BackupStore::Disk(dir.clone()));
        w.handle(Cmd::Connect);
        w.handle(Cmd::BackupNow);
        let ev = drain(&rx);
        let saved = ev.iter().find_map(|e| match e {
            Ev::BackupSaved(p) => Some(p.clone()),
            _ => None,
        });
        let saved = saved.expect("saved");
        assert!(saved.starts_with(&dir.display().to_string()));
        assert_eq!(backup::load(std::path::Path::new(&saved)).unwrap().block, FIXTURE);
        match ev.last() {
            Some(Ev::Backups { list, .. }) => assert_eq!(list.len(), 1),
            other => panic!("{other:?}"),
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn quick(w: &mut Worker) {
        w.pauses = Some(Pauses::NONE);
        w.pair_timing = PairTiming {
            poll_interval: Duration::ZERO,
            max_polls: 20,
            poll_slack: Duration::from_secs(5),
            progress_every: Duration::from_secs(5),
            reconnect_wait: Duration::from_millis(10),
            reconnect_poll: Duration::ZERO,
            exit_checks: 3,
        };
    }

    fn profile_done(events: &[Ev]) -> Option<Result<ProfileDone, (ProfileOp, Failure)>> {
        events.iter().find_map(|e| match e {
            Ev::ProfileDone(r) => Some(r.clone()),
            _ => None,
        })
    }

    fn profiles(events: &[Ev]) -> Option<ProfileList> {
        events.iter().rev().find_map(|e| match e {
            Ev::Profiles(l) => Some(l.clone()),
            _ => None,
        })
    }

    #[test]
    fn profile_operations_go_through_the_core() {
        let (mut w, rx) = worker_with(|_| {}, BackupStore::Memory(Vec::new()));
        quick(&mut w);
        w.handle(Cmd::Connect);
        drain(&rx);
        // create profile 3 as a copy of the active one
        w.handle(Cmd::CreateProfile { n: 2, name: "Jogos".into(), copy_from: Some(0) });
        let ev = drain(&rx);
        let done = profile_done(&ev).unwrap().expect("created");
        assert_eq!((done.op, done.n, done.name.as_str()), (ProfileOp::Create, 2, "Jogos"));
        let l = profiles(&ev).unwrap();
        assert!(l.entries[2].exists && l.entries[2].name == "Jogos");
        // switch to it: the window gets that profile's block
        w.handle(Cmd::SwitchProfile(2));
        let ev = drain(&rx);
        assert!(profile_done(&ev).unwrap().is_ok(), "{ev:?}");
        // the new profile reaches the window before "done" frees its controls
        let profile_at = ev.iter().position(|e| matches!(e, Ev::Profile { profile_no: 2, .. })).expect("new profile");
        let done_at = ev.iter().position(|e| matches!(e, Ev::ProfileDone(_))).expect("done");
        assert!(profile_at < done_at, "{ev:?}");
        // rename
        w.handle(Cmd::RenameProfile { n: 2, name: "Jogo".into() });
        let ev = drain(&rx);
        assert!(profile_done(&ev).unwrap().is_ok());
        assert_eq!(profiles(&ev).unwrap().entries[2].name, "Jogo");
        // delete the active one: back on profile 1, with a backup kept first
        w.handle(Cmd::DeleteProfile(2));
        let ev = drain(&rx);
        let done = profile_done(&ev).unwrap().expect("deleted");
        assert!(done.switched_to_first);
        assert!(ev.iter().any(|e| matches!(e, Ev::Profile { profile_no: 0, .. })));
        assert!(!profiles(&ev).unwrap().entries[2].exists);
        let BackupStore::Memory(list) = &w.store else { unreachable!() };
        assert!(list.iter().any(|(_, b)| b.profile == 2), "a backup of the deleted profile");
        // the core's own rule: profile 1 is never deleted
        w.handle(Cmd::DeleteProfile(0));
        match profile_done(&drain(&rx)) {
            Some(Err((ProfileOp::Delete, f))) => assert!(f.message.contains("factory profile"), "{f:?}"),
            other => panic!("{other:?}"),
        }
    }

    fn macro_done(events: &[Ev]) -> Option<(MacroOp, usize, Result<u32, MacroFail>)> {
        events.iter().find_map(|e| match e {
            Ev::MacroDone { op, n, result } => Some((*op, *n, result.clone())),
            _ => None,
        })
    }

    #[test]
    fn macro_save_delete_and_the_refusal_while_a_button_uses_it() {
        let (mut w, rx) = worker_with(|_| {}, BackupStore::Memory(Vec::new()));
        quick(&mut w);
        w.handle(Cmd::Connect);
        drain(&rx);
        let m = Macro { name: "Copiar".into(), mode: rvt::macros::PlayMode::Repeat(1), events: vec![
            rvt::macros::Event::key(0x06, true, 20),
            rvt::macros::Event::key(0x06, false, 0),
        ] };
        w.handle(Cmd::SaveMacro { n: 0, m: m.clone() });
        let ev = drain(&rx);
        assert!(ev.iter().any(|e| matches!(e, Ev::MacroProgress(MacroPhase::Verifying))), "the read-back wait is shown");
        assert_eq!(macro_done(&ev).map(|d| (d.0, d.1, d.2.is_ok())), Some((MacroOp::Save, 0, true)));
        match ev.iter().rev().find_map(|e| if let Ev::Macros(l) = e { Some(l.clone()) } else { None }) {
            Some(l) => assert_eq!(l[0], MacroEntry::Macro(m.clone())),
            None => panic!("the list is read again"),
        }
        // a button may now use it: the plan asks the mouse for the macro's state
        w.handle(apply(vec![Setting::Button { slot: 13, action: rvt::buttons::Action::Macro(0) }]));
        let ev = drain(&rx);
        assert!(failure(&ev).is_none(), "{ev:?}");
        // and while it does, the core refuses the delete and names the button
        w.handle(Cmd::DeleteMacro(0));
        match macro_done(&drain(&rx)) {
            Some((MacroOp::Delete, 0, Err(MacroFail::InUse(users)))) => {
                assert_eq!((users[0].profile, users[0].slot), (0, 13));
            }
            other => panic!("{other:?}"),
        }
        // an empty macro over it is refused the same way
        w.handle(Cmd::SaveMacro { n: 0, m: Macro::empty("Vazia") });
        assert!(matches!(macro_done(&drain(&rx)), Some((_, _, Err(MacroFail::InUse(_))))));
        // once the button does something else, the delete goes through
        w.handle(apply(vec![Setting::Button { slot: 13, action: rvt::buttons::Action::Default }]));
        drain(&rx);
        w.handle(Cmd::DeleteMacro(0));
        let ev = drain(&rx);
        assert!(matches!(macro_done(&ev), Some((MacroOp::Delete, 0, Ok(_)))), "{ev:?}");
    }

    fn receiver_worker(r: rvt::fake::FakeReceiver) -> (Worker, mpsc::Receiver<Ev>, crate::demo::SharedReceiver) {
        let shared = crate::demo::SharedReceiver(Arc::new(std::sync::Mutex::new(r)));
        let (mut w, rx) = worker_with(|_| {}, BackupStore::Memory(Vec::new()));
        quick(&mut w);
        w.receiver_opener = Some(crate::demo::receiver_opener(shared.clone()));
        w.handle(Cmd::Connect);
        drain(&rx);
        (w, rx, shared)
    }

    fn pair_done(events: &[Ev]) -> Option<Result<[u8; 4], PairFail>> {
        events.iter().find_map(|e| match e {
            Ev::PairDone(r) => Some(r.clone()),
            _ => None,
        })
    }

    #[test]
    fn pairing_runs_through_the_core_against_the_fake_receiver() {
        let (mut w, rx, shared) = receiver_worker(rvt::fake::FakeReceiver::new());
        w.handle(Cmd::ReceiverStatus);
        match drain(&rx).pop() {
            Some(Ev::Receiver(i)) => assert_eq!(i.state.unwrap().address, [0x1A, 0x2B, 0x3C, 0x4D]),
            other => panic!("{other:?}"),
        }
        w.handle(Cmd::PairCheck);
        assert!(matches!(drain(&rx).pop(), Some(Ev::PairChecked(Ok(_)))));
        w.handle(Cmd::Pair { cancel: Arc::new(AtomicBool::new(false)) });
        let ev = drain(&rx);
        assert!(ev.iter().any(|e| matches!(e, Ev::PairStep(PairStep::WaitingForMouse { .. }))));
        let addr = pair_done(&ev).unwrap().expect("paired");
        assert_eq!(shared.0.lock().unwrap().address(), addr);
        // the mouse is opened again afterwards
        assert!(connected(&ev).is_some());
    }

    #[test]
    fn a_failed_pairing_offers_the_recovery_the_core_names() {
        // nobody pairs and A1 84 does not work: take the receiver out of pairing mode
        let mut r = rvt::fake::FakeReceiver::new();
        r.pairing_ends_after = None;
        r.exit_works = false;
        let (mut w, rx, shared) = receiver_worker(r);
        w.handle(Cmd::Pair { cancel: Arc::new(AtomicBool::new(false)) });
        match pair_done(&drain(&rx)) {
            Some(Err(PairFail::Stopped(p))) => assert_eq!(p.recovery, rvt::pairing::Recovery::Exit, "{p:?}"),
            other => panic!("{other:?}"),
        }
        // the recovery itself goes through the core's exit
        shared.0.lock().unwrap().exit_works = true;
        w.handle(Cmd::PairExit);
        let ev = drain(&rx);
        assert!(ev.iter().any(|e| matches!(e, Ev::PairExited(Ok(())))), "{ev:?}");
        assert_eq!(shared.0.lock().unwrap().work_mode, 0);
        // nobody pairs but the receiver leaves pairing mode: try again
        let mut r = rvt::fake::FakeReceiver::new();
        r.pairing_ends_after = None;
        let (mut w, rx, _) = receiver_worker(r);
        w.handle(Cmd::Pair { cancel: Arc::new(AtomicBool::new(false)) });
        match pair_done(&drain(&rx)) {
            Some(Err(PairFail::Stopped(p))) => assert_eq!(p.recovery, rvt::pairing::Recovery::PairAgain),
            other => panic!("{other:?}"),
        }
        // a second receiver: refused before anything is sent
        let mut r = rvt::fake::FakeReceiver::new();
        r.other_receivers = vec![0x1416];
        let (mut w, rx, shared) = receiver_worker(r);
        w.handle(Cmd::PairCheck);
        assert!(matches!(drain(&rx).pop(), Some(Ev::PairChecked(Err(_)))));
        assert!(shared.0.lock().unwrap().log.is_empty());
    }

    #[test]
    fn thread_runs_and_stops_when_the_window_closes() {
        let (tx, rx) = mpsc::channel();
        let (etx, erx) = mpsc::channel();
        let handle = std::thread::spawn(move || {
            let opener: Opener = Box::new(|| {
                let mut f = Fake::new();
                f.status_interval = Duration::from_millis(20);
                Ok(Opened { transport: Box::new(f), usb_pid: 0x1416 })
            });
            let w = Worker::new(opener, Box::new(|| false), BackupStore::Memory(Vec::new()), Box::new(move |e| {
                let _ = etx.send(e);
            }));
            w.run(rx);
        });
        tx.send(Cmd::Connect).unwrap();
        let mut got_status = false;
        let deadline = std::time::Instant::now() + Duration::from_secs(5);
        while std::time::Instant::now() < deadline && !got_status {
            if let Ok(Ev::Status(_)) = erx.recv_timeout(Duration::from_millis(100)) {
                got_status = true;
            }
        }
        assert!(got_status, "status reports arrive while idle");
        drop(tx);
        handle.join().unwrap();
    }
}
