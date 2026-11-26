//! Pairing the mouse with its 2.4 GHz receiver. See PROTOCOL.md section 7.
//!
//! This is the dangerous feature and it has NOT been tried on real hardware. Every
//! frame goes to the receiver, none to the mouse. The procedure is written so that
//! each failure says which state the receiver was left in and which command brings it
//! back (`rvt pair exit`, `rvt pair status`, or `rvt pair` again).
//!
//! Once `A0 81` has been sent the receiver may be in pairing mode, and the mouse has no
//! wireless link until it leaves it. So from that point on every way out of the
//! procedure (a refused or unanswered frame, a polling that runs out, Ctrl+C, a panic)
//! goes through one cleanup: send `A1 84`, check that `A7` reads 0, read the stored
//! address, and print the exact state reached and the command that recovers from it.

use crate::error::Error;
use crate::protocol::{self, Reply, FRAME_LEN, REPLY_LEN};
use crate::transport::{hex, Transport};
use std::collections::hash_map::RandomState;
use std::hash::{BuildHasher, Hasher};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// The word the user has to type to start pairing. No flag replaces it.
pub const CONFIRM_WORD: &str = "pair";

/// Address of the radio address in the receiver's own memory.
const RADIO_ADDR: u32 = 0x20;

/// Set by the console control handler (Ctrl+C, Ctrl+Break, closing the window) once
/// the pairing has been armed. The polling loop looks at it through
/// `PairHost::interrupted`.
pub static INTERRUPTED: AtomicBool = AtomicBool::new(false);

/// Set when `pair` is done, so a handler that is asked to end the process can wait for
/// the cleanup to finish first.
pub static CLEANUP_DONE: AtomicBool = AtomicBool::new(true);

/// The channel to the receiver: frames without a link byte, a count of the receivers
/// that are attached, and a way to open the same receiver again after it dropped off
/// USB.
pub trait ReceiverPort: Transport {
    /// Product id of every Rapoo receiver (USB product id below 0x4000) attached now,
    /// one entry per device.
    fn receivers(&mut self) -> Result<Vec<u16>, Error>;
    /// Product id of every Rapoo device on its USB cable (product id 0x4000 and above)
    /// attached now. The mouse has to be unplugged for pairing.
    fn cables(&mut self) -> Result<Vec<u16>, Error> {
        Ok(Vec::new())
    }
    /// Product id of the receiver in use.
    fn pid(&self) -> u16;
    /// Open the receiver with this product id again.
    fn reopen(&mut self, pid: u16) -> Result<(), Error>;
}

/// Prints every frame and reply to stderr, in hex (`--verbose`).
pub struct LoggingPort<P: ReceiverPort> {
    inner: P,
}

impl<P: ReceiverPort> LoggingPort<P> {
    pub fn new(inner: P) -> Self {
        LoggingPort { inner }
    }
}

impl<P: ReceiverPort> Transport for LoggingPort<P> {
    fn exchange(&mut self, payload: &[u8; FRAME_LEN]) -> Result<[u8; REPLY_LEN], Error> {
        eprintln!("-> {}", hex(payload));
        let r = self.inner.exchange(payload);
        match &r {
            Ok(reply) => eprintln!("<- {}", hex(reply)),
            Err(e) => eprintln!("<- error: {e}"),
        }
        r
    }

    fn read_status(&mut self, timeout: Duration) -> Result<Option<Vec<u8>>, Error> {
        self.inner.read_status(timeout)
    }
}

impl<P: ReceiverPort> ReceiverPort for LoggingPort<P> {
    fn receivers(&mut self) -> Result<Vec<u16>, Error> {
        self.inner.receivers()
    }

    fn cables(&mut self) -> Result<Vec<u16>, Error> {
        self.inner.cables()
    }

    fn pid(&self) -> u16 {
        self.inner.pid()
    }

    fn reopen(&mut self, pid: u16) -> Result<(), Error> {
        self.inner.reopen(pid)
    }
}

/// What the procedure needs from the person and the machine.
pub trait PairHost {
    fn say(&mut self, line: &str);
    /// Show `prompt` and return the line the user typed, `None` when there is no input.
    fn ask(&mut self, prompt: &str) -> Option<String>;
    /// Four random bytes.
    fn random4(&mut self) -> [u8; 4];
    /// Called once the word has been typed, before the first frame that changes the
    /// receiver: from now on Ctrl+C must not end the process but be reported through
    /// `interrupted`, so the receiver can be taken out of pairing mode first.
    fn arm_interrupt(&mut self) {}
    /// Whether the user asked to stop (Ctrl+C).
    fn interrupted(&mut self) -> bool {
        false
    }
    /// The step the procedure has reached, for a host that shows progress in its own
    /// words. Called next to the matching `say` lines; the terminal ignores it.
    fn step(&mut self, _step: PairStep) {}
}

/// The steps of `pair`, as reported to `PairHost::step`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PairStep {
    /// The word was typed; `A0 81` is about to be sent.
    Entering,
    /// `A0 81` and `A1 8F` were accepted: the user has to switch the mouse off and on
    /// and hold left, middle and right.
    WaitingForMouse { offered: [u8; 4] },
    /// The receiver dropped off USB and is being waited for.
    ReceiverLost,
    /// It came back.
    ReceiverBack,
    /// The mode reads 0 again: the stored address is being read.
    Checking,
    /// Something stopped the pairing: `A1 84` is being sent and the mode checked.
    Recovering,
}

#[derive(Clone, Copy, Debug)]
pub struct PairTiming {
    /// Between two reads of the work mode.
    pub poll_interval: Duration,
    /// How many reads at most.
    pub max_polls: u32,
    /// Extra time on top of `max_polls` x `poll_interval`. Every read of the work mode
    /// is itself an exchange that can wait up to 600 ms when the receiver answers 00,
    /// so the loop is bounded by time as well as by count: it ends at
    /// `max_polls x poll_interval + poll_slack`.
    pub poll_slack: Duration,
    /// A progress line this often.
    pub progress_every: Duration,
    /// How long to wait for a receiver that dropped off USB to come back.
    pub reconnect_wait: Duration,
    /// How often to look for it.
    pub reconnect_poll: Duration,
    /// How many times `A7` is read after `A1 84` to see the mode reach 0.
    pub exit_checks: u32,
}

impl PairTiming {
    /// The vendor's: 350 reads 100 ms apart (35 s, and about 40 to 45 s in all because
    /// each read takes time too), 5 s to reconnect.
    pub const VENDOR: PairTiming = PairTiming {
        poll_interval: Duration::from_millis(100),
        max_polls: 350,
        poll_slack: Duration::from_secs(10),
        progress_every: Duration::from_secs(5),
        reconnect_wait: Duration::from_secs(5),
        reconnect_poll: Duration::from_millis(100),
        exit_checks: 20,
    };

    /// The longest the polling can take: the reads at their interval, plus the slack.
    pub fn poll_window(&self) -> Duration {
        self.poll_interval * self.max_polls + self.poll_slack
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PairOutcome {
    /// The receiver holds the address that was offered.
    Paired { address: [u8; 4] },
    /// The user did not type the word. Nothing was sent that changes the receiver.
    Cancelled,
}

/// The receiver as `rvt pair status` shows it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ReceiverState {
    /// 0 normal, 1 pairing.
    pub mode: u8,
    /// The radio address: the first four bytes of the receiver's memory at 0x20.
    pub address: [u8; 4],
    /// The four bytes after it (the mouse holds the same eight).
    pub extra: [u8; 4],
}

pub fn mode_name(mode: u8) -> String {
    match mode {
        0 => "normal (0)".to_string(),
        1 => "pairing (1)".to_string(),
        n => format!("unknown ({n})"),
    }
}

pub fn render_status(s: &ReceiverState) -> String {
    format!(
        "receiver work mode: {}\nradio address:      {} (followed by {})\n",
        mode_name(s.mode),
        hex(&s.address),
        hex(&s.extra)
    )
}

fn protocol_err(msg: impl Into<String>) -> Error {
    Error::Protocol(msg.into())
}

/// Send one frame; the receiver must answer with status 01.
fn send_ok<P: ReceiverPort + ?Sized>(port: &mut P, frame: &[u8; FRAME_LEN], what: &str) -> Result<[u8; REPLY_LEN], Error> {
    let reply = port.exchange(frame)?;
    match protocol::classify(&reply) {
        Reply::Ok => Ok(reply),
        Reply::Pending => Err(protocol_err(format!("the receiver gave no answer to {what}"))),
        Reply::Busy => Err(protocol_err(format!("the receiver stayed busy on {what}"))),
        Reply::Rejected => Err(Error::Rejected(format!(
            "{what} was rejected by the receiver (reply {})",
            hex(&reply[..8])
        ))),
    }
}

/// `A7`. `Some(mode)`, or `None` when the receiver did not answer (a reply of 00 is
/// "not answered yet", not an error).
fn read_mode<P: ReceiverPort + ?Sized>(port: &mut P) -> Result<Option<u8>, Error> {
    let reply = port.exchange(&protocol::receiver_mode_frame())?;
    match protocol::classify(&reply) {
        Reply::Ok => Ok(Some(reply[1])),
        Reply::Pending | Reply::Busy => Ok(None),
        Reply::Rejected => Err(Error::Rejected(format!(
            "A7 was rejected by the receiver (reply {})",
            hex(&reply[..8])
        ))),
    }
}

/// `A3 A4 08 20 00 00 00`: eight bytes of the receiver's memory at 0x20.
fn read_radio<P: ReceiverPort + ?Sized>(port: &mut P) -> Result<([u8; 4], [u8; 4]), Error> {
    let reply = send_ok(port, &protocol::receiver_read_frame(RADIO_ADDR, 8), "the read of the radio address")?;
    let d = &reply[protocol::READ_DATA_OFFSET..protocol::READ_DATA_OFFSET + 8];
    Ok(([d[0], d[1], d[2], d[3]], [d[4], d[5], d[6], d[7]]))
}

/// Exactly one receiver must be attached, or nothing is sent.
fn require_one_receiver<P: ReceiverPort + ?Sized>(port: &mut P) -> Result<(), Error> {
    let found = port.receivers()?;
    match found.len() {
        1 => Ok(()),
        0 => Err(Error::NoDevice(
            "no Rapoo receiver found (the receiver is the USB stick, product id below 0x4000); nothing was sent".to_string(),
        )),
        n => {
            let ids: Vec<String> = found.iter().map(|p| format!("{p:#06x}")).collect();
            Err(Error::Usage(format!(
                "{n} Rapoo receivers are attached ({}); unplug all but one, so it is certain which one gets the frames; nothing was sent",
                ids.join(", ")
            )))
        }
    }
}

/// The mouse must be off its USB cable: the vendor tool will not start pairing with the
/// cable in, and a mouse on its cable takes no part in the wireless pairing.
fn require_no_cable<P: ReceiverPort + ?Sized>(port: &mut P) -> Result<(), Error> {
    let cables = port.cables()?;
    if cables.is_empty() {
        return Ok(());
    }
    let ids: Vec<String> = cables.iter().map(|p| format!("{p:#06x}")).collect();
    Err(Error::Usage(format!(
        "a Rapoo device is attached on its USB cable (product id {}); unplug the mouse's USB cable and run 'rvt pair' again; nothing was sent",
        ids.join(", ")
    )))
}

/// `rvt pair status`: read-only.
pub fn status<P: ReceiverPort + ?Sized>(port: &mut P) -> Result<ReceiverState, Error> {
    require_one_receiver(port)?;
    read_state(port)
}

fn read_state<P: ReceiverPort + ?Sized>(port: &mut P) -> Result<ReceiverState, Error> {
    let mode = read_mode(port)?.ok_or_else(|| protocol_err("the receiver gave no answer to A7 (work mode)"))?;
    let (address, extra) = read_radio(port)?;
    Ok(ReceiverState { mode, address, extra })
}

fn is_disconnect(e: &Error) -> bool {
    matches!(e, Error::Io(_) | Error::NoDevice(_))
}

/// Four random bytes from std alone: the randomly seeded hasher of `RandomState`,
/// mixed with the clock and a counter.
pub fn random4() -> [u8; 4] {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let mut h = RandomState::new().build_hasher();
    let nanos = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_nanos());
    h.write_u128(nanos);
    h.write_u64(COUNTER.fetch_add(1, Ordering::Relaxed));
    let v = h.finish();
    let mixed = v ^ (v >> 32);
    (mixed as u32).to_le_bytes()
}

/// Whether `candidate` may be offered: not all four bytes equal (which excludes
/// 00000000 and FFFFFFFF) and not the address the receiver holds now.
pub fn address_ok(candidate: [u8; 4], current: [u8; 4]) -> bool {
    let all_equal = candidate.iter().all(|&b| b == candidate[0]);
    !all_equal && candidate != [0, 0, 0, 0] && candidate != [0xFF; 4] && candidate != current
}

/// Draw until `address_ok`.
pub fn pick_address(current: [u8; 4], mut draw: impl FnMut() -> [u8; 4]) -> Result<[u8; 4], Error> {
    for _ in 0..1000 {
        let c = draw();
        if address_ok(c, current) {
            return Ok(c);
        }
    }
    Err(protocol_err("could not draw a usable radio address"))
}

fn failure(why: &str, state: &str, recover: &str) -> Error {
    Error::Protocol(format!("{why}\n  state:   {state}\n  recover: {recover}"))
}

/// What a failed pairing says should be done next.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Recovery {
    /// Take the receiver out of pairing mode (`exit`).
    Exit,
    /// Unplug the receiver and plug it back in.
    Unplug,
    /// Look at the receiver and run the pairing again.
    PairAgain,
}

/// The three parts of a pairing failure: why it stopped, the state the receiver was
/// left in, and what recovers from it, as `pair` and `exit` report them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FailureParts {
    pub why: String,
    pub state: String,
    pub recover: String,
    pub recovery: Recovery,
}

/// Split a failure of `pair` or `exit` into its parts. `None` for any other error
/// (a check before anything was sent, for example).
pub fn failure_parts(e: &Error) -> Option<FailureParts> {
    let Error::Protocol(text) = e else { return None };
    let (why, rest) = text.split_once("\n  state:   ")?;
    let (state, recover) = rest.split_once("\n  recover: ")?;
    let recovery = if recover == RECOVER_EXIT {
        Recovery::Exit
    } else if recover == RECOVER_UNPLUG {
        Recovery::Unplug
    } else {
        Recovery::PairAgain
    };
    Some(FailureParts { why: why.to_string(), state: state.to_string(), recover: recover.to_string(), recovery })
}

/// The checks `pair` makes before it shows the notice: exactly one receiver, no
/// mouse on its cable, and the receiver in normal mode. Read-only; returns the
/// receiver's state.
pub fn precheck<P: ReceiverPort + ?Sized>(port: &mut P) -> Result<ReceiverState, Error> {
    require_one_receiver(port)?;
    require_no_cable(port)?;
    let before = read_state(port)?;
    if before.mode != 0 {
        return Err(Error::Usage(format!(
            "the receiver is already in {} mode; run 'rvt pair exit' first; nothing was changed",
            mode_name(before.mode)
        )));
    }
    Ok(before)
}

const RECOVER_EXIT: &str =
    "run 'rvt pair exit' (it sends A1 84 and checks that the mode reads 0), then 'rvt pair status'; \
     unplugging and replugging the receiver also resets it. The mouse keeps working on its USB cable";

const RECOVER_UNPLUG: &str =
    "unplug the receiver and plug it back in, then run 'rvt pair status'. The mouse keeps working on its USB cable";

/// After a disconnect: wait for a receiver with the same product id and open it again.
/// With `honor_interrupt` a Ctrl+C ends the wait.
fn reconnect<P: ReceiverPort + ?Sized>(
    port: &mut P,
    timing: &PairTiming,
    host: &mut dyn PairHost,
    honor_interrupt: bool,
) -> Result<(), Error> {
    let pid = port.pid();
    host.step(PairStep::ReceiverLost);
    host.say(&format!(
        "the receiver dropped off USB; waiting up to {} s for it to come back (product id {pid:#06x})",
        timing.reconnect_wait.as_secs_f64()
    ));
    let start = Instant::now();
    let mut copies = 0usize;
    loop {
        if let Ok(list) = port.receivers() {
            copies = list.iter().filter(|&&p| p == pid).count();
            // Only when exactly one receiver of that product id is attached is it
            // certain which one gets the frames.
            if copies == 1 && port.reopen(pid).is_ok() {
                host.step(PairStep::ReceiverBack);
                host.say("the receiver is back; carrying on");
                return Ok(());
            }
        }
        if honor_interrupt && host.interrupted() {
            return Err(Error::NoDevice("stopped by Ctrl+C while waiting for the receiver".to_string()));
        }
        if start.elapsed() >= timing.reconnect_wait {
            return Err(if copies > 1 {
                Error::NoDevice(format!(
                    "{copies} receivers with product id {pid:#06x} are attached, so it is not certain which one is the receiver in use; unplug the extra one"
                ))
            } else {
                Error::NoDevice("the receiver did not come back".to_string())
            });
        }
        thread::sleep(timing.reconnect_poll);
    }
}

/// Run `op` on the receiver. When the receiver has dropped off USB (the analysis of the
/// vendor's configurator says it most likely does when it commits a new address, and on
/// `A1 84`), wait for it to come back, open it again and run `op` once more.
fn with_reconnect<P: ReceiverPort + ?Sized, R>(
    port: &mut P,
    timing: &PairTiming,
    host: &mut dyn PairHost,
    reconnect_allowed: bool,
    honor_interrupt: bool,
    mut op: impl FnMut(&mut P) -> Result<R, Error>,
) -> Result<R, Error> {
    match op(port) {
        Err(e) if reconnect_allowed && is_disconnect(&e) => {
            reconnect(port, timing, host, honor_interrupt)?;
            op(port)
        }
        other => other,
    }
}

/// `rvt pair exit`: send `A1 84`, then check that the work mode reads 0.
pub fn exit<P: ReceiverPort + ?Sized>(port: &mut P, timing: &PairTiming, host: &mut dyn PairHost) -> Result<(), Error> {
    require_one_receiver(port)?;
    host.say("sending A1 84 (leave pairing mode) to the receiver");
    with_reconnect(port, timing, host, true, false, |p| {
        send_ok(p, &protocol::pair_exit_frame(), "A1 84 (leave pairing mode)")
    })
    .map_err(|e| {
        failure(
            &format!("A1 84 failed: {e}"),
            "unknown: the receiver may still be in pairing mode",
            RECOVER_UNPLUG,
        )
    })?;
    confirm_normal_mode(port, timing, host, true).map_err(|last| {
        failure(
            &format!("after A1 84 the work mode (A7) does not read 0 ({last})"),
            "the receiver may still be in pairing mode",
            RECOVER_UNPLUG,
        )
    })?;
    host.say("the receiver is in normal mode (A7 reads 0)");
    Ok(())
}

/// Read `A7` until it reads 0. The error is a description of the last reading. A
/// receiver that drops off USB while it does this (as it may when it leaves pairing
/// mode) is waited for like everywhere else.
fn confirm_normal_mode<P: ReceiverPort + ?Sized>(
    port: &mut P,
    timing: &PairTiming,
    host: &mut dyn PairHost,
    reconnect_allowed: bool,
) -> Result<(), String> {
    let mut last = "no answer".to_string();
    for i in 0..timing.exit_checks.max(1) {
        if i > 0 {
            thread::sleep(timing.poll_interval);
        }
        match with_reconnect(port, timing, host, reconnect_allowed, false, read_mode) {
            Ok(Some(0)) => return Ok(()),
            Ok(Some(m)) => last = format!("it reads {m}"),
            Ok(None) => last = "no answer".to_string(),
            Err(e) => last = e.to_string(),
        }
    }
    Err(last)
}

/// One `A7` poll that survives the receiver dropping off USB.
fn poll_mode<P: ReceiverPort + ?Sized>(
    port: &mut P,
    timing: &PairTiming,
    host: &mut dyn PairHost,
) -> Result<Option<u8>, Error> {
    with_reconnect(port, timing, host, true, true, read_mode)
}

/// How far the receiver got, for the state line of a failure.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Reached {
    /// `A0 81` was sent; whether it arrived is not known (no answer, or refused).
    EnterSent,
    /// `A0 81` was accepted: the receiver is in pairing mode.
    EnterAccepted,
    /// `A1 8F` was accepted too: the offered address is with the receiver.
    AddressAccepted,
}

impl Reached {
    fn describe(self, current: [u8; 4], offered: [u8; 4]) -> String {
        match self {
            Reached::EnterSent => format!(
                "A0 81 was sent but not accepted, so the receiver may be in pairing mode; A1 8F was not sent, the radio address {} was not touched",
                hex(&current)
            ),
            Reached::EnterAccepted => format!(
                "A0 81 was accepted (pairing mode) but A1 8F was not; the receiver still holds {} unless A1 8F was applied before it failed",
                hex(&current)
            ),
            Reached::AddressAccepted => format!(
                "pairing was started (A0 81 and A1 8F accepted) and is not finished; the receiver may hold {} or still {}",
                hex(&offered),
                hex(&current)
            ),
        }
    }
}

/// How the steps after `A0 81` ended when they did not succeed.
enum Stop {
    /// The receiver may be in pairing mode: run the cleanup (`A1 84`).
    Abort {
        why: String,
        /// The receiver dropped off USB and did not come back: the cleanup tries once
        /// and does not wait for it again.
        receiver_lost: bool,
    },
    /// Judged already; nothing is left to clean up.
    Done(Error),
}

fn abort(why: impl Into<String>) -> Stop {
    Stop::Abort { why: why.into(), receiver_lost: false }
}

/// `rvt pair`. Prints the steps and the risk, needs the typed word, then runs the
/// sequence of section 7 and judges it by reading the receiver's stored address.
pub fn pair<P: ReceiverPort + ?Sized>(
    port: &mut P,
    host: &mut dyn PairHost,
    timing: &PairTiming,
) -> Result<PairOutcome, Error> {
    let before = precheck(port)?;

    host.say("Pairing the mouse with its receiver");
    host.say("  WARNING: this has NOT been tried on real hardware.");
    host.say("  If it stops half way, the mouse loses its wireless link until pairing is run again.");
    host.say("  The mouse keeps working on its USB cable, and 'rvt pair exit' takes the receiver out of pairing mode.");
    host.say("Steps:");
    host.say("  1. Unplug the mouse's USB cable.");
    host.say("  2. rvt puts the receiver in pairing mode (A0 81) and gives it a new random radio address (A1 8F).");
    host.say("  3. You switch the mouse off and on, then hold the left, middle and right buttons together for 3 seconds.");
    host.say(&format!(
        "  4. rvt waits for the receiver to finish for at most {:.0} s (the vendor tool waits {:.0} s), then checks that it holds the new address.",
        timing.poll_window().as_secs_f64(),
        (timing.poll_interval * timing.max_polls).as_secs_f64()
    ));
    host.say("  If the time runs out, or you press Ctrl+C, rvt sends A1 84 to take the receiver out of pairing mode.");
    host.say(&format!("The receiver's current radio address: {}", hex(&before.address)));
    let typed = host.ask(&format!("Type the word '{CONFIRM_WORD}' and press Enter to start, anything else cancels: "));
    if typed.map(|t| t.trim().to_ascii_lowercase()) != Some(CONFIRM_WORD.to_string()) {
        host.say("cancelled, nothing was changed");
        return Ok(PairOutcome::Cancelled);
    }

    // Ctrl+C is taken over from here on: it is reported to the polling loop, which
    // takes the receiver out of pairing mode before the program ends.
    host.arm_interrupt();
    let (current, _) = read_radio(port)?;
    host.say(&format!("current radio address: {}", hex(&current)));
    let new = pick_address(current, || host.random4())?;
    host.say(&format!("new radio address offered: {}", hex(&new)));

    CLEANUP_DONE.store(false, Ordering::SeqCst);
    let mut reached = Reached::EnterSent;
    let run = catch_unwind(AssertUnwindSafe(|| {
        run_steps(port, host, timing, current, new, &mut reached)
    }));
    let result = match run {
        Ok(Ok(outcome)) => Ok(outcome),
        Ok(Err(Stop::Done(e))) => Err(e),
        Ok(Err(Stop::Abort { why, receiver_lost })) => {
            Err(recover(port, host, timing, &why, reached, current, new, receiver_lost))
        }
        Err(payload) => {
            let msg = payload
                .downcast_ref::<&str>()
                .map(|s| (*s).to_string())
                .or_else(|| payload.downcast_ref::<String>().cloned())
                .unwrap_or_else(|| "unknown panic".to_string());
            Err(recover(
                port,
                host,
                timing,
                &format!("an internal error stopped the pairing ({msg})"),
                reached,
                current,
                new,
                false,
            ))
        }
    };
    CLEANUP_DONE.store(true, Ordering::SeqCst);
    result
}

/// Steps 1 to 4 of section 7, from `A0 81` to the judgement.
fn run_steps<P: ReceiverPort + ?Sized>(
    port: &mut P,
    host: &mut dyn PairHost,
    timing: &PairTiming,
    current: [u8; 4],
    new: [u8; 4],
    reached: &mut Reached,
) -> Result<PairOutcome, Stop> {
    // Step 1
    host.step(PairStep::Entering);
    *reached = Reached::EnterSent;
    if let Err(e) = send_ok(port, &protocol::pair_enter_frame(), "A0 81 (enter pairing mode)") {
        return Err(abort(format!("A0 81 failed: {e}")));
    }
    *reached = Reached::EnterAccepted;
    host.say("receiver is in pairing mode (A0 81 accepted)");

    // Step 2
    if let Err(e) = send_ok(port, &protocol::pair_address_frame(new), "A1 8F (new radio address)") {
        return Err(abort(format!("A1 8F failed: {e}")));
    }
    *reached = Reached::AddressAccepted;
    host.say(&format!("radio address {} offered to the receiver (A1 8F accepted)", hex(&new)));
    host.say("");
    host.step(PairStep::WaitingForMouse { offered: new });
    host.say("NOW: switch the mouse off and on, then hold left + middle + right together for 3 seconds.");
    host.say("(Ctrl+C stops the wait: rvt then sends A1 84 and checks that the receiver is back in normal mode.)");

    // Step 3: poll, bounded by count and by time.
    let start = Instant::now();
    let deadline = start + timing.poll_window();
    let mut last_progress = start;
    let mut saw_pairing = false;
    let mut reached_zero = false;
    for _ in 0..timing.max_polls {
        if host.interrupted() {
            return Err(abort("stopped by Ctrl+C"));
        }
        if Instant::now() >= deadline {
            break;
        }
        match poll_mode(port, timing, host) {
            Ok(Some(0)) => {
                reached_zero = true;
                break;
            }
            Ok(Some(_)) => saw_pairing = true,
            Ok(None) => {}
            Err(e) if is_disconnect(&e) => {
                return Err(Stop::Abort { why: format!("lost the receiver while waiting: {e}"), receiver_lost: true });
            }
            // A rejected read is not fatal while polling: look again.
            Err(_) => {}
        }
        if last_progress.elapsed() >= timing.progress_every {
            last_progress = Instant::now();
            host.say(&format!(
                "still waiting for the pairing to finish ({:.0} s); hold left + middle + right on the mouse",
                start.elapsed().as_secs_f64()
            ));
        }
        thread::sleep(timing.poll_interval);
    }

    // Step 4: judge.
    let mode_after = if reached_zero {
        Some(0)
    } else {
        // The polling ran out: look once more.
        match poll_mode(port, timing, host) {
            Ok(m) => m,
            Err(e) if is_disconnect(&e) => {
                return Err(Stop::Abort { why: format!("lost the receiver at the end of the polling: {e}"), receiver_lost: true });
            }
            Err(_) => None,
        }
    };
    match mode_after {
        Some(0) => judge(port, host, timing, new, current, saw_pairing).map_err(Stop::Done),
        Some(m) => {
            host.say(&format!(
                "no pairing within the time limit (the receiver is still in mode {m}, after {:.0} s); sending A1 84",
                start.elapsed().as_secs_f64()
            ));
            Err(abort("the mouse did not pair in time"))
        }
        None => Err(abort("the receiver gave no answer to A7 at the end of the polling")),
    }
}

/// Every way out after `A0 81`: send `A1 84`, check that `A7` reads 0, read the stored
/// address, and build the error that says the exact state reached and the command that
/// recovers from it.
#[allow(clippy::too_many_arguments)]
fn recover<P: ReceiverPort + ?Sized>(
    port: &mut P,
    host: &mut dyn PairHost,
    timing: &PairTiming,
    why: &str,
    reached: Reached,
    current: [u8; 4],
    offered: [u8; 4],
    receiver_lost: bool,
) -> Error {
    let reconnect_allowed = !receiver_lost;
    host.step(PairStep::Recovering);
    host.say(&format!("{why}; sending A1 84 to take the receiver out of pairing mode"));
    let sent = with_reconnect(port, timing, host, reconnect_allowed, false, |p| {
        send_ok(p, &protocol::pair_exit_frame(), "A1 84 (leave pairing mode)")
    });
    let normal = confirm_normal_mode(port, timing, host, reconnect_allowed);
    let went_to = reached.describe(current, offered);
    match (sent, normal) {
        (Ok(_), Ok(())) => {
            let address = match with_reconnect(port, timing, host, reconnect_allowed, false, read_radio) {
                Ok((now, _)) => format!("its radio address reads {}", hex(&now)),
                Err(e) => format!("its radio address could not be read ({e})"),
            };
            failure(
                why,
                &format!(
                    "{went_to}. A1 84 was sent and the receiver is back in normal mode (A7 reads 0); {address} (before: {}, offered: {})",
                    hex(&current),
                    hex(&offered)
                ),
                "run 'rvt pair status' to see the address, then 'rvt pair' again; \
                 if the mouse no longer links, pairing has to be completed. The mouse keeps working on its USB cable",
            )
        }
        (sent, normal) => failure(
            &format!("{why}, and the receiver could not be taken out of pairing mode"),
            &format!(
                "{went_to}. A1 84 {}; A7 {}",
                match sent {
                    Ok(_) => "was accepted".to_string(),
                    Err(e) => format!("failed ({e})"),
                },
                match normal {
                    Ok(()) => "reads 0".to_string(),
                    Err(last) => format!("does not read 0 ({last})"),
                }
            ),
            RECOVER_EXIT,
        ),
    }
}

/// The mode reads 0: success only when the stored address equals the one offered.
fn judge<P: ReceiverPort + ?Sized>(
    port: &mut P,
    host: &mut dyn PairHost,
    timing: &PairTiming,
    offered: [u8; 4],
    old: [u8; 4],
    saw_pairing: bool,
) -> Result<PairOutcome, Error> {
    host.step(PairStep::Checking);
    let (stored, _) = with_reconnect(port, timing, host, true, false, read_radio).map_err(|e| {
        failure(
            &format!("the receiver is back in normal mode but its address could not be read: {e}"),
            "normal mode (A7 reads 0); the radio address is unknown",
            "run 'rvt pair status' to read the address; run 'rvt pair' again if it is not the one offered",
        )
    })?;
    host.say(&format!("receiver is back in normal mode; stored radio address: {}", hex(&stored)));
    if stored == offered {
        if !saw_pairing {
            host.say("note: the mode read 0 at the very first look, so this does not prove that the mouse took part; check with 'rvt status'");
        }
        host.say(&format!("paired: the receiver holds the new address {}", hex(&stored)));
        Ok(PairOutcome::Paired { address: stored })
    } else {
        let relation = if stored == old {
            "the old address is still stored: the link of the mouse is as it was before"
        } else {
            "the stored address is neither the old one nor the one offered: the mouse may not link until pairing succeeds"
        };
        Err(failure(
            &format!(
                "the stored address {} is not the offered one {}",
                hex(&stored),
                hex(&offered)
            ),
            &format!("normal mode (A7 reads 0); {relation}"),
            "run 'rvt pair' again (switch the mouse off and on first); 'rvt pair status' shows the stored address. \
             The mouse keeps working on its USB cable",
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fake::{FakeReceiver, PairingStores};
    use std::collections::VecDeque;

    struct TestHost {
        lines: Vec<String>,
        input: Option<String>,
        randoms: VecDeque<[u8; 4]>,
        asked: u32,
        /// `interrupted` answers true from its n-th call on.
        interrupt_at_call: Option<u32>,
        interrupt_calls: u32,
        armed: u32,
        /// `say` panics on a progress line, like println! on a closed stdout.
        panic_on_progress: bool,
    }

    impl TestHost {
        fn typing(word: &str) -> TestHost {
            TestHost {
                lines: Vec::new(),
                input: Some(word.to_string()),
                randoms: VecDeque::from([[0x11, 0x22, 0x33, 0x44]]),
                asked: 0,
                interrupt_at_call: None,
                interrupt_calls: 0,
                armed: 0,
                panic_on_progress: false,
            }
        }

        fn said(&self, needle: &str) -> bool {
            self.lines.iter().any(|l| l.contains(needle))
        }
    }

    impl PairHost for TestHost {
        fn say(&mut self, line: &str) {
            if self.panic_on_progress && line.contains("still waiting") {
                panic!("stdout was closed");
            }
            self.lines.push(line.to_string());
        }

        fn arm_interrupt(&mut self) {
            self.armed += 1;
        }

        fn interrupted(&mut self) -> bool {
            self.interrupt_calls += 1;
            self.interrupt_at_call.is_some_and(|n| self.interrupt_calls >= n)
        }

        fn ask(&mut self, _prompt: &str) -> Option<String> {
            self.asked += 1;
            self.input.clone()
        }

        fn random4(&mut self) -> [u8; 4] {
            self.randoms.pop_front().unwrap_or([0xAB, 0xCD, 0xEF, 0x01])
        }
    }

    const FAST: PairTiming = PairTiming {
        poll_interval: Duration::ZERO,
        max_polls: 350,
        poll_slack: Duration::from_secs(60),
        progress_every: Duration::from_secs(5),
        reconnect_wait: Duration::from_millis(30),
        reconnect_poll: Duration::ZERO,
        exit_checks: 5,
    };

    fn frame(bytes: &[u8]) -> [u8; FRAME_LEN] {
        let mut f = [0u8; FRAME_LEN];
        f[..bytes.len()].copy_from_slice(bytes);
        f
    }

    const A7: &[u8] = &[0xA7];
    const READ20: &[u8] = &[0xA3, 0xA4, 0x08, 0x20, 0x00, 0x00, 0x00];

    #[test]
    fn happy_path_sends_exactly_these_frames_in_this_order() {
        let mut rx = FakeReceiver::new();
        rx.pairing_ends_after = Some(2);
        let mut host = TestHost::typing("pair");
        let out = pair(&mut rx, &mut host, &FAST).unwrap();
        assert_eq!(out, PairOutcome::Paired { address: [0x11, 0x22, 0x33, 0x44] });
        let want = vec![
            frame(A7),                                              // status before the notice
            frame(READ20),                                          //   and the current address
            frame(READ20),                                          // read again after the word
            frame(&[0xA0, 0x81]),                                   // enter pairing mode
            frame(&[0xA1, 0x8F, 0x11, 0x22, 0x33, 0x44]),           // the new address
            frame(A7),                                              // reads 1
            frame(A7),                                              // reads 1
            frame(A7),                                              // reads 0
            frame(READ20),                                          // the stored address
        ];
        assert_eq!(rx.log, want);
        assert_eq!(rx.address(), [0x11, 0x22, 0x33, 0x44]);
        assert!(host.said("paired"));
        assert!(host.said("WARNING") && host.said("NOT been tried") && host.said("USB cable"));
        assert!(host.said("1A 2B 3C 4D"), "the current address is shown before the word is asked");
        assert_eq!(host.asked, 1);
        // never a frame with a link byte
        assert!(rx.log.iter().all(|f| matches!(f[0], 0xA7 | 0xA3 | 0xA0 | 0xA1)));
        // and every frame passes the guard
        for f in &rx.log {
            crate::transport::validate_outgoing(f).unwrap();
        }
    }

    #[test]
    fn a_reply_of_00_while_polling_is_not_an_error() {
        let mut rx = FakeReceiver::new();
        rx.silent_polls = 4;
        let mut host = TestHost::typing("pair");
        assert!(matches!(pair(&mut rx, &mut host, &FAST), Ok(PairOutcome::Paired { .. })));
        let polls = rx.log.iter().filter(|f| f[0] == 0xA7).count();
        assert!(polls >= 4 + 3, "{polls} polls");
    }

    #[test]
    fn mismatch_is_a_failure_that_says_where_things_stand() {
        let mut rx = FakeReceiver::new();
        rx.stores = PairingStores::Other([9, 9, 9, 8]);
        let mut host = TestHost::typing("pair");
        let e = pair(&mut rx, &mut host, &FAST).unwrap_err().to_string();
        assert!(e.contains("09 09 09 08") && e.contains("11 22 33 44"), "{e}");
        assert!(e.contains("state:") && e.contains("recover:") && e.contains("rvt pair"), "{e}");
        assert!(e.contains("neither the old one nor"), "{e}");
        // the receiver had already left pairing mode: no A1 84
        assert!(!rx.log.iter().any(|f| f[0] == 0xA1 && f[1] == 0x84));
        assert_eq!(rx.work_mode, 0);

        // the old address still stored: say that the link is as before
        let mut rx = FakeReceiver::new();
        rx.stores = PairingStores::Nothing;
        let mut host = TestHost::typing("pair");
        let e = pair(&mut rx, &mut host, &FAST).unwrap_err().to_string();
        assert!(e.contains("old address is still stored"), "{e}");
    }

    #[test]
    fn timeout_sends_a1_84_and_confirms_mode_0() {
        let mut rx = FakeReceiver::new();
        rx.pairing_ends_after = None; // nobody pairs
        let mut host = TestHost::typing("pair");
        let timing = PairTiming { max_polls: 5, ..FAST };
        let e = pair(&mut rx, &mut host, &timing).unwrap_err().to_string();
        assert!(e.contains("did not pair in time") && e.contains("A1 84 was sent"), "{e}");
        assert!(e.contains("recover:") && e.contains("rvt pair status"), "{e}");
        let exits = rx.log.iter().filter(|f| f[0] == 0xA1 && f[1] == 0x84).count();
        assert_eq!(exits, 1, "A1 84 exactly once");
        // 5 polls, one more look, A1 84, then A7 read back as 0
        let ops: Vec<u8> = rx.log.iter().skip(5).map(|f| f[0]).collect();
        assert_eq!(ops, vec![0xA7, 0xA7, 0xA7, 0xA7, 0xA7, 0xA7, 0xA1, 0xA7, 0xA3]);
        assert_eq!(rx.work_mode, 0);
        assert_eq!(rx.address(), [0x1A, 0x2B, 0x3C, 0x4D], "the old address is untouched");
    }

    #[test]
    fn a_receiver_that_never_leaves_pairing_mode_is_reported() {
        let mut rx = FakeReceiver::new();
        rx.pairing_ends_after = None;
        rx.exit_works = false;
        let mut host = TestHost::typing("pair");
        let timing = PairTiming { max_polls: 3, ..FAST };
        let e = pair(&mut rx, &mut host, &timing).unwrap_err().to_string();
        assert!(e.contains("could not be taken out of pairing mode"), "{e}");
        assert!(e.contains("does not read 0") && e.contains("rvt pair exit"), "{e}");
        assert_eq!(rx.work_mode, 1);
        // and the recovery command says so too
        let e = exit(&mut rx, &timing_for_exit(), &mut host).unwrap_err().to_string();
        assert!(e.contains("does not read 0") && e.contains("unplug"), "{e}");
    }

    fn timing_for_exit() -> PairTiming {
        PairTiming { exit_checks: 3, ..FAST }
    }

    #[test]
    fn a_receiver_that_drops_and_returns_is_reopened_and_pairing_goes_on() {
        let mut rx = FakeReceiver::new();
        rx.pairing_ends_after = Some(4);
        rx.drop_at_poll = Some(2);
        rx.back_after_checks = 2;
        let mut host = TestHost::typing("pair");
        let out = pair(&mut rx, &mut host, &FAST).unwrap();
        assert_eq!(out, PairOutcome::Paired { address: [0x11, 0x22, 0x33, 0x44] });
        assert_eq!(rx.reopened, 1);
        assert!(host.said("dropped off USB") && host.said("is back"));
        assert!(!rx.is_gone());
    }

    #[test]
    fn a_receiver_that_does_not_come_back_within_5_s_ends_with_the_state() {
        let mut rx = FakeReceiver::new();
        rx.drop_at_poll = Some(1);
        rx.back_after_checks = u32::MAX;
        let mut host = TestHost::typing("pair");
        let e = pair(&mut rx, &mut host, &FAST).unwrap_err().to_string();
        assert!(e.contains("lost the receiver") && e.contains("did not come back"), "{e}");
        assert!(e.contains("A0 81 and A1 8F accepted") && e.contains("recover:") && e.contains("rvt pair exit"), "{e}");
        assert_eq!(rx.reopened, 0);
    }

    #[test]
    fn the_reconnect_wait_is_5_s_and_polls_every_100_ms() {
        assert_eq!(PairTiming::VENDOR.reconnect_wait, Duration::from_secs(5));
        assert_eq!(PairTiming::VENDOR.reconnect_poll, Duration::from_millis(100));
        assert_eq!(PairTiming::VENDOR.poll_interval, Duration::from_millis(100));
        assert_eq!(PairTiming::VENDOR.max_polls, 350);
        assert_eq!(PairTiming::VENDOR.progress_every, Duration::from_secs(5));
    }

    #[test]
    fn two_receivers_are_refused_and_nothing_is_sent() {
        for others in [vec![0x1416], vec![0x1417]] {
            let mut rx = FakeReceiver::new();
            rx.other_receivers = others;
            for what in 0..3 {
                let mut host = TestHost::typing("pair");
                let e = match what {
                    0 => pair(&mut rx, &mut host, &FAST).map(|_| ()),
                    1 => status(&mut rx).map(|_| ()),
                    _ => exit(&mut rx, &FAST, &mut host),
                }
                .unwrap_err();
                assert!(matches!(e, Error::Usage(_)), "{e}");
                assert!(e.to_string().contains("2 Rapoo receivers"), "{e}");
            }
            assert!(rx.log.is_empty(), "no frame may be sent with two receivers attached");
        }
    }

    #[test]
    fn no_receiver_is_refused() {
        struct None0(FakeReceiver);
        impl Transport for None0 {
            fn exchange(&mut self, f: &[u8; FRAME_LEN]) -> Result<[u8; REPLY_LEN], Error> {
                self.0.exchange(f)
            }
            fn read_status(&mut self, t: Duration) -> Result<Option<Vec<u8>>, Error> {
                self.0.read_status(t)
            }
        }
        impl ReceiverPort for None0 {
            fn receivers(&mut self) -> Result<Vec<u16>, Error> {
                Ok(vec![])
            }
            fn pid(&self) -> u16 {
                0x1416
            }
            fn reopen(&mut self, _: u16) -> Result<(), Error> {
                Err(Error::NoDevice("none".into()))
            }
        }
        let mut rx = None0(FakeReceiver::new());
        let mut host = TestHost::typing("pair");
        let e = pair(&mut rx, &mut host, &FAST).unwrap_err();
        assert!(matches!(e, Error::NoDevice(_)));
        assert!(rx.0.log.is_empty());
    }

    #[test]
    fn without_the_typed_word_nothing_is_sent_that_changes_anything() {
        for typed in [None, Some(""), Some("y"), Some("yes"), Some("p"), Some("pairing"), Some("no")] {
            let mut rx = FakeReceiver::new();
            let mut host = TestHost::typing("x");
            host.input = typed.map(str::to_string);
            let out = pair(&mut rx, &mut host, &FAST).unwrap();
            assert_eq!(out, PairOutcome::Cancelled, "{typed:?}");
            // only the two read-only frames of the notice
            assert_eq!(rx.log, vec![frame(A7), frame(READ20)], "{typed:?}");
            assert_eq!(rx.work_mode, 0);
            assert!(host.said("cancelled"));
        }
        // the word is accepted in any case and with spaces around it
        let mut rx = FakeReceiver::new();
        let mut host = TestHost::typing("  PAIR ");
        assert!(matches!(pair(&mut rx, &mut host, &FAST), Ok(PairOutcome::Paired { .. })));
    }

    #[test]
    fn already_in_pairing_mode_is_refused() {
        let mut rx = FakeReceiver::new();
        rx.work_mode = 1;
        let mut host = TestHost::typing("pair");
        let e = pair(&mut rx, &mut host, &FAST).unwrap_err();
        assert!(matches!(e, Error::Usage(_)));
        assert!(e.to_string().contains("rvt pair exit"));
        assert_eq!(host.asked, 0);
        assert!(!rx.log.iter().any(|f| f[0] == 0xA0 || f[0] == 0xA1));
    }

    #[test]
    fn status_is_read_only() {
        let mut rx = FakeReceiver::new();
        let s = status(&mut rx).unwrap();
        assert_eq!(s.mode, 0);
        assert_eq!(s.address, [0x1A, 0x2B, 0x3C, 0x4D]);
        assert_eq!(s.extra, [0x5A, 0, 0, 0]);
        assert_eq!(rx.log, vec![frame(A7), frame(READ20)]);
        let text = render_status(&s);
        assert!(text.contains("normal (0)") && text.contains("1A 2B 3C 4D") && text.contains("5A 00 00 00"), "{text}");
        assert_eq!(mode_name(1), "pairing (1)");
    }

    #[test]
    fn exit_sends_a1_84_then_checks_a7() {
        let mut rx = FakeReceiver::new();
        rx.work_mode = 1;
        let mut host = TestHost::typing("");
        exit(&mut rx, &FAST, &mut host).unwrap();
        assert_eq!(rx.log, vec![frame(&[0xA1, 0x84]), frame(A7)]);
        assert_eq!(rx.work_mode, 0);
        assert!(host.said("normal mode"));
    }

    #[test]
    fn progress_lines_are_printed() {
        let mut rx = FakeReceiver::new();
        rx.pairing_ends_after = None;
        let mut host = TestHost::typing("pair");
        let timing = PairTiming {
            poll_interval: Duration::from_millis(2),
            max_polls: 30,
            progress_every: Duration::from_millis(10),
            ..FAST
        };
        let _ = pair(&mut rx, &mut host, &timing);
        assert!(host.said("still waiting"), "{:?}", host.lines);
    }

    #[test]
    fn the_new_address_follows_the_rules() {
        let cur = [1, 2, 3, 4];
        for bad in [[0, 0, 0, 0], [0xFF; 4], [7, 7, 7, 7], [1, 2, 3, 4]] {
            assert!(!address_ok(bad, cur), "{bad:02X?}");
        }
        for good in [[1, 2, 3, 5], [0, 0, 0, 1], [0xFF, 0xFF, 0xFF, 0xFE], [4, 3, 2, 1]] {
            assert!(address_ok(good, cur), "{good:02X?}");
        }
        // bad draws are skipped
        let mut draws = VecDeque::from([[0, 0, 0, 0], [0xFF; 4], [5, 5, 5, 5], cur, [9, 8, 7, 6]]);
        assert_eq!(pick_address(cur, || draws.pop_front().unwrap()).unwrap(), [9, 8, 7, 6]);
        assert!(pick_address(cur, || [3, 3, 3, 3]).is_err());
        // and the real source gives bytes that vary
        let mut seen = std::collections::HashSet::new();
        for _ in 0..64 {
            seen.insert(random4());
        }
        assert!(seen.len() > 32, "random4 repeats too much: {} distinct of 64", seen.len());
    }

    #[test]
    fn a_pairing_that_draws_a_bad_address_first_offers_a_good_one() {
        let mut rx = FakeReceiver::new();
        let mut host = TestHost::typing("pair");
        host.randoms = VecDeque::from([[0, 0, 0, 0], [0x1A, 0x2B, 0x3C, 0x4D], [1, 2, 3, 4]]);
        let out = pair(&mut rx, &mut host, &FAST).unwrap();
        assert_eq!(out, PairOutcome::Paired { address: [1, 2, 3, 4] });
        assert_eq!(&rx.log[4][..6], &[0xA1, 0x8F, 1, 2, 3, 4]);
    }

    // ---- every way out after A0 81 ends with A1 84 and a look at A7 ----

    /// The frames after the three of the notice (A7, A3 and the read after the word).
    fn after_notice(rx: &FakeReceiver) -> Vec<(u8, u8)> {
        rx.log.iter().skip(3).map(|f| (f[0], f[1])).collect()
    }

    /// The last three frames: A1 84, A7 (reads 0), and the read of the address.
    fn ends_with_cleanup(rx: &FakeReceiver) {
        let n = rx.log.len();
        assert!(n >= 3, "{:?}", rx.log);
        assert_eq!((rx.log[n - 3][0], rx.log[n - 3][1]), (0xA1, 0x84), "A1 84 is third from last");
        assert_eq!(rx.log[n - 2][0], 0xA7);
        assert_eq!(rx.log[n - 1][..7], *READ20);
        assert_eq!(rx.work_mode, 0, "the receiver is back in normal mode");
        assert_eq!(rx.log.iter().filter(|f| f[0] == 0xA1 && f[1] == 0x84).count(), 1, "A1 84 exactly once");
    }

    #[test]
    fn a_refused_a0_81_is_followed_by_a1_84() {
        let mut rx = FakeReceiver::new();
        rx.reject_enter = true;
        let mut host = TestHost::typing("pair");
        let e = pair(&mut rx, &mut host, &FAST).unwrap_err().to_string();
        assert!(e.contains("A0 81 failed") && e.contains("state:") && e.contains("recover:"), "{e}");
        assert!(e.contains("A0 81 was sent but not accepted") && e.contains("radio address 1A 2B 3C 4D was not touched"), "{e}");
        assert_eq!(after_notice(&rx), vec![(0xA0, 0x81), (0xA1, 0x84), (0xA7, 0x00), (0xA3, 0xA4)]);
        assert!(!rx.log.iter().any(|f| f[0] == 0xA1 && f[1] == 0x8F), "A1 8F was never sent");
        ends_with_cleanup(&rx);
        assert_eq!(rx.address(), [0x1A, 0x2B, 0x3C, 0x4D]);
    }

    #[test]
    fn an_a0_81_without_an_answer_is_followed_by_a1_84_too() {
        // A0 81 may have arrived even though no answer came: the receiver is taken out of
        // pairing mode all the same
        struct DropsFirstAnswer(FakeReceiver, bool);
        impl Transport for DropsFirstAnswer {
            fn exchange(&mut self, f: &[u8; FRAME_LEN]) -> Result<[u8; REPLY_LEN], Error> {
                let r = self.0.exchange(f)?;
                if f[0] == 0xA0 && !self.1 {
                    self.1 = true;
                    return Ok([0u8; REPLY_LEN]);
                }
                Ok(r)
            }
            fn read_status(&mut self, t: Duration) -> Result<Option<Vec<u8>>, Error> {
                self.0.read_status(t)
            }
        }
        impl ReceiverPort for DropsFirstAnswer {
            fn receivers(&mut self) -> Result<Vec<u16>, Error> {
                self.0.receivers()
            }
            fn pid(&self) -> u16 {
                self.0.pid()
            }
            fn reopen(&mut self, pid: u16) -> Result<(), Error> {
                self.0.reopen(pid)
            }
        }
        let mut rx = DropsFirstAnswer(FakeReceiver::new(), false);
        let mut host = TestHost::typing("pair");
        let e = pair(&mut rx, &mut host, &FAST).unwrap_err().to_string();
        assert!(e.contains("A0 81 failed") && e.contains("no answer"), "{e}");
        assert_eq!(rx.0.work_mode, 0, "A0 81 had put it in pairing mode; A1 84 took it out");
        let n = rx.0.log.len();
        assert_eq!((rx.0.log[n - 3][0], rx.0.log[n - 3][1]), (0xA1, 0x84));
    }

    #[test]
    fn a_refused_a1_8f_is_followed_by_a1_84() {
        let mut rx = FakeReceiver::new();
        rx.reject_address = true;
        let mut host = TestHost::typing("pair");
        let e = pair(&mut rx, &mut host, &FAST).unwrap_err().to_string();
        assert!(e.contains("A1 8F failed") && e.contains("state:") && e.contains("recover:"), "{e}");
        assert!(e.contains("A0 81 was accepted") && e.contains("still holds 1A 2B 3C 4D"), "{e}");
        assert_eq!(
            after_notice(&rx),
            vec![(0xA0, 0x81), (0xA1, 0x8F), (0xA1, 0x84), (0xA7, 0x00), (0xA3, 0xA4)]
        );
        ends_with_cleanup(&rx);
        assert!(e.contains("its radio address reads 1A 2B 3C 4D"), "{e}");
    }

    #[test]
    fn a_rejected_a7_all_along_ends_with_a1_84() {
        let mut rx = FakeReceiver::new();
        rx.reject_a7_while_pairing = true;
        let mut host = TestHost::typing("pair");
        let timing = PairTiming { max_polls: 5, ..FAST };
        let e = pair(&mut rx, &mut host, &timing).unwrap_err().to_string();
        assert!(e.contains("no answer to A7 at the end of the polling"), "{e}");
        assert!(e.contains("state:") && e.contains("recover:"), "{e}");
        assert!(e.contains("pairing was started (A0 81 and A1 8F accepted)"), "{e}");
        // the look of the notice, 5 polls and the last look (all rejected), then the cleanup's
        assert_eq!(rx.log.iter().filter(|f| f[0] == 0xA7).count(), 1 + 5 + 1 + 1);
        ends_with_cleanup(&rx);
    }

    #[test]
    fn a_receiver_that_answers_00_all_along_ends_with_a1_84() {
        let mut rx = FakeReceiver::new();
        rx.silent_polls = u32::MAX;
        let mut host = TestHost::typing("pair");
        let timing = PairTiming { max_polls: 4, ..FAST };
        let e = pair(&mut rx, &mut host, &timing).unwrap_err().to_string();
        assert!(e.contains("no answer to A7"), "{e}");
        ends_with_cleanup(&rx);
    }

    #[test]
    fn when_a1_84_is_refused_too_the_state_says_so_and_the_receiver_stays_in_pairing_mode() {
        let mut rx = FakeReceiver::new();
        rx.pairing_ends_after = None;
        rx.reject_exit = true;
        let mut host = TestHost::typing("pair");
        let timing = PairTiming { max_polls: 3, ..FAST };
        let e = pair(&mut rx, &mut host, &timing).unwrap_err().to_string();
        assert!(e.contains("could not be taken out of pairing mode"), "{e}");
        assert!(e.contains("A1 84 failed") && e.contains("rvt pair exit") && e.contains("unplugging"), "{e}");
        assert_eq!(rx.work_mode, 1);
    }

    #[test]
    fn ctrl_c_during_the_wait_sends_a1_84_and_says_so() {
        let mut rx = FakeReceiver::new();
        rx.pairing_ends_after = None;
        let mut host = TestHost::typing("pair");
        host.interrupt_at_call = Some(3);
        let e = pair(&mut rx, &mut host, &FAST).unwrap_err().to_string();
        assert!(e.contains("stopped by Ctrl+C") && e.contains("state:") && e.contains("recover:"), "{e}");
        assert!(e.contains("A1 84 was sent and the receiver is back in normal mode"), "{e}");
        // two polls were made before the third look at the interrupt flag, then A7 once more
        // to check the mode after A1 84
        assert_eq!(rx.log.iter().filter(|f| f[0] == 0xA7).count(), 1 + 2 + 1);
        ends_with_cleanup(&rx);
        assert!(host.said("Ctrl+C"), "the user is told about Ctrl+C before the wait");
        assert_eq!(host.armed, 1, "the handler is armed once, after the word");
    }

    #[test]
    fn a_panic_after_a0_81_still_ends_with_a1_84() {
        let mut rx = FakeReceiver::new();
        rx.pairing_ends_after = None;
        let mut host = TestHost::typing("pair");
        host.panic_on_progress = true;
        let timing = PairTiming {
            poll_interval: Duration::from_millis(2),
            max_polls: 100,
            progress_every: Duration::from_millis(6),
            ..FAST
        };
        let e = pair(&mut rx, &mut host, &timing).unwrap_err().to_string();
        assert!(e.contains("internal error") && e.contains("stdout was closed"), "{e}");
        assert!(e.contains("state:") && e.contains("recover:"), "{e}");
        ends_with_cleanup(&rx);
    }

    #[test]
    fn the_handler_is_armed_only_after_the_word_is_typed() {
        let mut rx = FakeReceiver::new();
        let mut host = TestHost::typing("no");
        assert_eq!(pair(&mut rx, &mut host, &FAST).unwrap(), PairOutcome::Cancelled);
        assert_eq!(host.armed, 0, "Ctrl+C keeps its default effect at the question");
        let mut host = TestHost::typing("pair");
        let mut rx = FakeReceiver::new();
        pair(&mut rx, &mut host, &FAST).unwrap();
        assert_eq!(host.armed, 1);
    }

    #[test]
    fn a_failed_address_read_after_a1_84_is_not_reported_as_zeros() {
        let mut rx = FakeReceiver::new();
        rx.pairing_ends_after = None;
        rx.reads_fail_after_exit = true;
        let mut host = TestHost::typing("pair");
        let timing = PairTiming { max_polls: 3, ..FAST };
        let e = pair(&mut rx, &mut host, &timing).unwrap_err().to_string();
        assert!(e.contains("its radio address could not be read"), "{e}");
        assert!(!e.contains("radio address reads"), "an address that was never read must not be printed: {e}");
        assert!(e.contains("back in normal mode") && e.contains("recover:"), "{e}");
    }

    // ---- pair exit ----

    #[test]
    fn exit_says_the_state_and_the_way_out_when_a1_84_itself_fails() {
        let mut rx = FakeReceiver::new();
        rx.work_mode = 1;
        rx.reject_exit = true;
        let mut host = TestHost::typing("");
        let e = exit(&mut rx, &FAST, &mut host).unwrap_err().to_string();
        assert!(e.contains("A1 84 failed") && e.contains("rejected"), "{e}");
        assert!(e.contains("state:") && e.contains("may still be in pairing mode"), "{e}");
        assert!(e.contains("recover:") && e.contains("unplug the receiver") && e.contains("rvt pair status"), "{e}");
        assert_eq!(rx.work_mode, 1);
    }

    #[test]
    fn exit_waits_for_a_receiver_that_drops_off_when_it_leaves_pairing_mode() {
        let mut rx = FakeReceiver::new();
        rx.work_mode = 1;
        rx.drop_on_exit = true;
        rx.back_after_checks = 2;
        let mut host = TestHost::typing("");
        exit(&mut rx, &FAST, &mut host).unwrap();
        assert_eq!(rx.reopened, 1);
        assert_eq!(rx.work_mode, 0);
        assert!(host.said("dropped off USB") && host.said("is back") && host.said("normal mode"));
        // and when it does not come back the failure says what to do
        let mut rx = FakeReceiver::new();
        rx.work_mode = 1;
        rx.drop_on_exit = true;
        rx.back_after_checks = u32::MAX;
        let e = exit(&mut rx, &FAST, &mut host).unwrap_err().to_string();
        assert!(e.contains("did not come back") && e.contains("recover:") && e.contains("unplug"), "{e}");
    }

    // ---- the receiver drops off USB at other moments than a poll ----

    #[test]
    fn a_receiver_that_drops_off_right_after_the_mode_reads_0_is_reopened_and_judged() {
        let mut rx = FakeReceiver::new();
        rx.pairing_ends_after = Some(2);
        rx.drop_after_zero = true;
        rx.back_after_checks = 2;
        let mut host = TestHost::typing("pair");
        let out = pair(&mut rx, &mut host, &FAST).unwrap();
        assert_eq!(out, PairOutcome::Paired { address: [0x11, 0x22, 0x33, 0x44] });
        assert_eq!(rx.reopened, 1);
        assert!(host.said("dropped off USB") && host.said("is back") && host.said("paired"));
        // A7 reads 0, the address read fails on the dropped receiver, then it is read again
        let n = rx.log.len();
        assert_eq!(rx.log[n - 1][..7], *READ20);
        assert_eq!(rx.log[n - 2][..7], *READ20);
        assert_eq!(rx.log[n - 3][0], 0xA7);
    }

    #[test]
    fn a_mismatch_after_the_drop_is_still_a_mismatch() {
        let mut rx = FakeReceiver::new();
        rx.stores = PairingStores::Other([9, 9, 9, 8]);
        rx.pairing_ends_after = Some(1);
        rx.drop_after_zero = true;
        let mut host = TestHost::typing("pair");
        let e = pair(&mut rx, &mut host, &FAST).unwrap_err().to_string();
        assert!(e.contains("09 09 09 08") && e.contains("neither the old one nor"), "{e}");
        assert_eq!(rx.reopened, 1);
    }

    #[test]
    fn a_receiver_that_drops_off_after_mode_0_and_stays_away_leaves_an_address_that_is_unknown_not_wrong() {
        let mut rx = FakeReceiver::new();
        rx.pairing_ends_after = Some(1);
        rx.drop_after_zero = true;
        rx.back_after_checks = u32::MAX;
        let mut host = TestHost::typing("pair");
        let e = pair(&mut rx, &mut host, &FAST).unwrap_err().to_string();
        assert!(e.contains("address could not be read") && e.contains("did not come back"), "{e}");
        assert!(e.contains("the radio address is unknown") && e.contains("rvt pair status"), "{e}");
        assert_eq!(rx.reopened, 0);
    }

    #[test]
    fn the_cleanup_after_a_timeout_waits_for_a_receiver_that_drops_off_on_a1_84() {
        let mut rx = FakeReceiver::new();
        rx.pairing_ends_after = None;
        rx.drop_on_exit = true;
        rx.back_after_checks = 1;
        let mut host = TestHost::typing("pair");
        let timing = PairTiming { max_polls: 3, ..FAST };
        let e = pair(&mut rx, &mut host, &timing).unwrap_err().to_string();
        assert!(e.contains("did not pair in time"), "{e}");
        assert!(e.contains("back in normal mode") && e.contains("its radio address reads 1A 2B 3C 4D"), "{e}");
        assert_eq!(rx.reopened, 1);
        assert_eq!(rx.work_mode, 0);
    }

    #[test]
    fn a_receiver_that_comes_back_with_another_product_id_is_not_reopened() {
        let mut rx = FakeReceiver::new();
        rx.drop_at_poll = Some(1);
        rx.back_after_checks = 0;
        rx.comes_back_as = Some(0x1417);
        let mut host = TestHost::typing("pair");
        let e = pair(&mut rx, &mut host, &FAST).unwrap_err().to_string();
        assert!(e.contains("lost the receiver") && e.contains("did not come back"), "{e}");
        assert_eq!(rx.reopened, 0, "a receiver with another product id is not the one in use");
        // the same pid is reopened
        let mut rx = FakeReceiver::new();
        rx.drop_at_poll = Some(1);
        rx.back_after_checks = 0;
        let mut host = TestHost::typing("pair");
        assert!(pair(&mut rx, &mut host, &FAST).is_ok());
        assert_eq!(rx.reopened, 1);
    }

    #[test]
    fn a_second_receiver_of_the_same_model_after_the_drop_is_named_and_not_reopened() {
        let mut rx = FakeReceiver::new();
        rx.drop_at_poll = Some(2);
        rx.back_after_checks = 0;
        rx.appear_when_gone = vec![0x1416];
        let mut host = TestHost::typing("pair");
        let e = pair(&mut rx, &mut host, &FAST).unwrap_err().to_string();
        assert!(e.contains("2 receivers with product id 0x1416"), "{e}");
        assert!(e.contains("unplug the extra one"), "{e}");
        assert!(!e.contains("did not come back"), "it did come back; the problem is the second one: {e}");
        assert_eq!(rx.reopened, 0);
        // a second receiver of another model does not matter
        let mut rx = FakeReceiver::new();
        rx.drop_at_poll = Some(2);
        rx.back_after_checks = 0;
        rx.appear_when_gone = vec![0x1417];
        let mut host = TestHost::typing("pair");
        assert!(pair(&mut rx, &mut host, &FAST).is_ok());
        assert_eq!(rx.reopened, 1);
    }

    // ---- the wait is bounded by time ----

    #[test]
    fn the_polling_is_bounded_by_time_when_every_read_takes_long() {
        let mut rx = FakeReceiver::new();
        rx.pairing_ends_after = None;
        rx.poll_delay = Duration::from_millis(10);
        let mut host = TestHost::typing("pair");
        // 500 reads would take 5 s; the window is 50 x 1 ms + 20 ms
        let timing = PairTiming {
            poll_interval: Duration::from_millis(1),
            max_polls: 50,
            poll_slack: Duration::from_millis(20),
            ..FAST
        };
        assert_eq!(timing.poll_window(), Duration::from_millis(70));
        let start = Instant::now();
        let e = pair(&mut rx, &mut host, &timing).unwrap_err().to_string();
        assert!(start.elapsed() < Duration::from_secs(2), "{:?}", start.elapsed());
        let polls = rx.log.iter().filter(|f| f[0] == 0xA7).count();
        assert!(polls < 30, "{polls} polls: the deadline did not end the loop");
        assert!(e.contains("did not pair in time"), "{e}");
        ends_with_cleanup(&rx);
    }

    #[test]
    fn the_notice_gives_the_real_limit() {
        assert_eq!(PairTiming::VENDOR.poll_window(), Duration::from_secs(45));
        let mut rx = FakeReceiver::new();
        let mut host = TestHost::typing("no");
        pair(&mut rx, &mut host, &PairTiming::VENDOR).unwrap();
        assert!(host.said("at most 45 s"), "{:?}", host.lines);
        assert!(host.said("the vendor tool waits 35 s"), "{:?}", host.lines);
        assert!(!host.lines.iter().any(|l| l.contains("up to 35 s")));
        assert!(host.said("Ctrl+C") && host.said("A1 84"));
    }

    // ---- the mouse's cable ----

    #[test]
    fn a_mouse_on_its_cable_stops_pairing_before_anything_is_sent() {
        let mut rx = FakeReceiver::new();
        rx.cables = vec![0x4616];
        let mut host = TestHost::typing("pair");
        let e = pair(&mut rx, &mut host, &FAST).unwrap_err();
        assert!(matches!(e, Error::Usage(_)), "{e:?}");
        let text = e.to_string();
        assert!(text.contains("unplug the mouse's USB cable") && text.contains("0x4616"), "{text}");
        assert!(rx.log.is_empty(), "not even a read was sent");
        assert_eq!(host.asked, 0);
        // status and exit do not mind the cable
        assert!(status(&mut rx).is_ok());
        rx.work_mode = 1;
        assert!(exit(&mut rx, &FAST, &mut host).is_ok());
    }

    #[test]
    fn failures_split_into_their_parts_and_name_the_recovery() {
        // a timeout ends with A1 84 accepted: run it again
        let mut rx = FakeReceiver::new();
        rx.pairing_ends_after = None;
        let mut host = TestHost::typing("pair");
        let e = pair(&mut rx, &mut host, &PairTiming { max_polls: 3, ..FAST }).unwrap_err();
        let p = failure_parts(&e).expect("parts");
        assert!(p.why.contains("did not pair in time"), "{p:?}");
        assert!(p.state.contains("A1 84 was sent"), "{p:?}");
        assert_eq!(p.recovery, Recovery::PairAgain);
        // a receiver that stays in pairing mode: take it out
        let mut rx = FakeReceiver::new();
        rx.pairing_ends_after = None;
        rx.exit_works = false;
        let e = pair(&mut rx, &mut host, &PairTiming { max_polls: 3, ..FAST }).unwrap_err();
        assert_eq!(failure_parts(&e).unwrap().recovery, Recovery::Exit);
        // exit that does not work: unplug
        let e = exit(&mut rx, &PairTiming { exit_checks: 2, ..FAST }, &mut host).unwrap_err();
        assert_eq!(failure_parts(&e).unwrap().recovery, Recovery::Unplug);
        // a check before anything was sent has no parts
        assert_eq!(failure_parts(&Error::Usage("x".into())), None);
    }

    #[test]
    fn precheck_is_the_read_only_start_of_pair() {
        let mut rx = FakeReceiver::new();
        let s = precheck(&mut rx).unwrap();
        assert_eq!(s.address, [0x1A, 0x2B, 0x3C, 0x4D]);
        assert_eq!(rx.log, vec![frame(A7), frame(READ20)]);
        rx.work_mode = 1;
        assert!(precheck(&mut rx).unwrap_err().to_string().contains("already in"));
        let mut rx = FakeReceiver::new();
        rx.cables = vec![0x4616];
        assert!(matches!(precheck(&mut rx), Err(Error::Usage(_))));
    }

    #[test]
    fn the_host_hears_the_steps() {
        struct Steps(Vec<PairStep>, TestHost);
        impl PairHost for Steps {
            fn say(&mut self, l: &str) {
                self.1.say(l)
            }
            fn ask(&mut self, p: &str) -> Option<String> {
                self.1.ask(p)
            }
            fn random4(&mut self) -> [u8; 4] {
                self.1.random4()
            }
            fn step(&mut self, s: PairStep) {
                self.0.push(s)
            }
        }
        let mut rx = FakeReceiver::new();
        let mut h = Steps(Vec::new(), TestHost::typing("pair"));
        pair(&mut rx, &mut h, &FAST).unwrap();
        assert_eq!(
            h.0,
            vec![
                PairStep::Entering,
                PairStep::WaitingForMouse { offered: [0x11, 0x22, 0x33, 0x44] },
                PairStep::Checking
            ]
        );
    }
}
