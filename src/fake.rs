//! In-memory fake transport (no hardware): used by the tests and, with the `demo`
//! feature, by the window's demo mode.
//!
//! `Fake` is the mouse. It models the memory map (identity and global blocks, eight
//! profiles, twelve macro bodies and names), answers Busy once before every reply,
//! and updates a block checksum only some exchanges after a write, like the firmware
//! does. It sends a status report every `status_interval`, built from its own memory
//! like the real mouse's (the active profile is the byte at 0x010C). It reproduces the
//! name-delete behaviour of PROTOCOL.md 5.3 and can make a macro save vanish. It
//! panics when it receives anything the tool must never send.
//!
//! `FakeReceiver` is the 2.4 GHz receiver, for the pairing tests: work mode, stored
//! radio address, a scripted pairing, a receiver that drops off USB (at a poll, right
//! after the mode reads 0, or right after `A1 84`) and comes back, with the same or
//! another product id, or with a second receiver beside it; one that rejects `A0 81`,
//! `A1 8F`, `A7` or `A1 84`; one that never leaves pairing mode; and a cable list. It
//! panics on any frame meant for the mouse.

use crate::error::Error;
use crate::protocol::{Link, FRAME_LEN, REPLY_LEN};
use crate::transport::{exchange_loop, Timing, Transport};
use std::thread;
use std::time::{Duration, Instant};

const FIXTURE: &[u8] = include_bytes!("../tests/fixtures/vt7max_profile0.bin");

const FAST: Timing = Timing {
    first_delay: Duration::ZERO,
    poll_interval: Duration::ZERO,
    timeout: Duration::from_millis(3),
};

/// Independent copy of the writable fields, so the fake does not just trust the
/// allowlist it is meant to check.
const ALLOWED: &[(usize, usize)] = &[
    (640, 1),
    (641, 1),
    (644, 1),
    (645, 1),
    (648, 14),
    (662, 1),
    (664, 1),
    (704, 1),
    (705, 1),
    (706, 1),
    (707, 1),
    (708, 1),
    (709, 1),
    (712, 14),
    (728, 1),
    (729, 1),
    (732, 7),
];

/// Independent copy of the ten writable button slots.
const BUTTON_SLOTS: [usize; 10] = [0, 1, 2, 3, 4, 5, 6, 9, 10, 13];

const PROFILES_END: usize = 0x600 + 8 * 0x400;
const BODIES: usize = 0x10000;
const BODIES_END: usize = BODIES + 12 * 0x1000;
const NAMES: usize = 0xFD00;
const NAMES_END: usize = NAMES + 12 * 16;
const ACTIVE: usize = 0x010C;
const GLOBAL_SUM: usize = 0x017C;

/// What a pending save of the firmware will fix up.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum CommitTarget {
    Profile(usize),
    Global,
}

/// The state of a macro slot before a save began, kept so that a save can vanish.
struct MacroSnapshot {
    n: usize,
    body: Vec<u8>,
    name: Vec<u8>,
}

pub struct Fake {
    pub mem: Vec<u8>,
    /// Every frame received, in order.
    pub log: Vec<[u8; FRAME_LEN]>,
    /// Exchanges received so far.
    pub exchanges: u64,
    /// Busy buffers handed to the exchange loop. The fake answers Busy once before
    /// every reply, so this equals `exchanges`.
    pub busy_replies: u64,
    /// The firmware saves, and fixes the checksum, this many exchanges after a write.
    /// `None`: never.
    pub commit_after: Option<u64>,
    /// Acknowledge writes without storing them (models a read-back mismatch).
    pub ignore_writes: bool,
    /// Answer writes with a rejection.
    pub reject_writes: bool,
    /// Give no answer at all to this many of the next exchanges.
    pub drop_replies: u32,
    /// A5 writes counted since the fake was made (1-based once received).
    pub write_count: u64,
    /// The A5 writes with these numbers (counted by `write_count`) get no answer and
    /// are not stored.
    pub silent_writes: Vec<u64>,
    /// Accept this many more A5 writes, then reject every later one. `None`: no limit.
    pub reject_writes_after: Option<u32>,
    /// Every pause the device logic asked for, with the number of frames received
    /// before it (see `Transport::note_pause`).
    pub pauses_at: Vec<(usize, Duration)>,
    /// The mouse is asleep: it answers no command until it sends a status report,
    /// which happens after this many more `read_status` calls that return nothing.
    pub asleep: Option<u32>,
    /// The receiver cannot reach the mouse (deep sleep, switched off, out of range): it
    /// refuses every command for the mouse at once, as the real receiver does, until
    /// the mouse sends a status report after this many more quiet `read_status` calls.
    pub out_of_reach: Option<u32>,
    /// Refuse every read (`A3`, `A4`) although the mouse is awake and reporting.
    pub reject_reads: bool,
    /// Battery percentage put into status reports.
    pub battery_percent: u8,
    /// Time between two status reports. The real mouse sends one about every 3 s.
    pub status_interval: Duration,
    /// The next this many macro saves vanish: when the save sequence ends, the macro
    /// slot goes back to what it held before, as seen once on the real mouse.
    pub macro_vanish: u32,
    /// After a save vanished, refuse (reject) this many of the next reads.
    pub refuse_reads_after_vanish: u32,
    /// Do not report the profile switch in status reports (keeps the old profile).
    pub status_stuck_on: Option<u8>,
    /// No status report ever arrives.
    pub status_silent: bool,
    /// Zero-length writes received, as addresses, in order.
    pub activations: Vec<u32>,
    refuse_reads: u32,
    snapshot: Option<MacroSnapshot>,
    last_status: Option<Instant>,
    commit_due: Option<(u64, CommitTarget)>,
    link: u8,
}

fn sum(bytes: &[u8]) -> u32 {
    bytes.iter().map(|&b| u32::from(b)).sum()
}

impl Fake {
    pub fn new() -> Fake {
        let mut mem = vec![0u8; BODIES_END];
        mem[0x600..0x600 + 1024].copy_from_slice(FIXTURE);
        // Profiles 1..7 as a mouse holds them from the factory: default settings and an
        // empty name (`00` then `FF`).
        for n in 1..8usize {
            let base = 0x600 + 0x400 * n;
            mem.copy_within(0x600..0x600 + 1024, base);
            mem[base + 1004] = 0x00;
            mem[base + 1005..base + 1020].fill(0xFF);
            let s = sum(&mem[base..base + 1020]);
            mem[base + 1020..base + 1024].copy_from_slice(&s.to_le_bytes());
        }
        // Second global block: the active profile reads `00 00 FF FF` at 0x010C.
        mem[ACTIVE + 2] = 0xFF;
        mem[ACTIVE + 3] = 0xFF;
        let s = sum(&mem[0x100..GLOBAL_SUM]);
        mem[GLOBAL_SUM..GLOBAL_SUM + 4].copy_from_slice(&s.to_le_bytes());
        // Macros in their factory state: bodies read FF, names read 0A and 15 spaces.
        mem[BODIES..BODIES_END].fill(0xFF);
        for n in 0..12 {
            let a = NAMES + 16 * n;
            mem[a] = 0x0A;
            mem[a + 1..a + 16].fill(0x20);
        }
        Fake {
            mem,
            log: Vec::new(),
            exchanges: 0,
            busy_replies: 0,
            commit_after: Some(3),
            ignore_writes: false,
            reject_writes: false,
            drop_replies: 0,
            write_count: 0,
            silent_writes: Vec::new(),
            reject_writes_after: None,
            pauses_at: Vec::new(),
            asleep: None,
            out_of_reach: None,
            reject_reads: false,
            battery_percent: 59,
            status_interval: Duration::from_secs(3),
            macro_vanish: 0,
            refuse_reads_after_vanish: 0,
            status_stuck_on: None,
            status_silent: false,
            activations: Vec::new(),
            refuse_reads: 0,
            snapshot: None,
            last_status: None,
            commit_due: None,
            link: 0xA5,
        }
    }

    /// The profile the mouse is on: the byte at 0x010C.
    pub fn active_profile(&self) -> u8 {
        self.mem[ACTIVE]
    }

    /// The status report the mouse would send now, from the active profile.
    pub fn status_report(&self) -> Vec<u8> {
        let active_profile = self.status_stuck_on.unwrap_or(self.mem[ACTIVE]);
        let base = 0x600 + 0x400 * usize::from(active_profile.min(7));
        let active = self.mem[base + 664];
        let stage = usize::from(active.min(6));
        let x = [self.mem[base + 648 + 2 * stage], self.mem[base + 649 + 2 * stage]];
        let y = [self.mem[base + 712 + 2 * stage], self.mem[base + 713 + 2 * stage]];
        let link = if self.link == Link::Wired.byte() { 0x22 } else { 0x20 };
        vec![
            0x07,
            link,
            active,
            x[0],
            x[1],
            y[0],
            y[1],
            0x01,
            self.battery_percent,
            0x00,
            self.mem[base + 641],
            self.mem[base + 640],
            active_profile,
            0x16,
            0x46,
            0x00,
        ]
    }

    /// A fake whose mouse is on its USB cable: frames carry link byte 0xFF.
    pub fn wired() -> Fake {
        let mut f = Fake::new();
        f.link = Link::Wired.byte();
        f
    }

    /// Put a 1024-byte profile block into slot `n`.
    pub fn put_profile(&mut self, n: u8, block: &[u8]) {
        let base = 0x600 + 0x400 * usize::from(n);
        self.mem[base..base + 1024].copy_from_slice(block);
    }

    /// Name a profile (as if it had been created): `name` up to 16 bytes, zero padded,
    /// and the checksum made right.
    pub fn name_profile(&mut self, n: u8, name: &str) {
        let base = 0x600 + 0x400 * usize::from(n);
        self.mem[base + 1004..base + 1020].fill(0);
        self.mem[base + 1004..base + 1004 + name.len()].copy_from_slice(name.as_bytes());
        let s = sum(&self.mem[base..base + 1020]);
        self.mem[base + 1020..base + 1024].copy_from_slice(&s.to_le_bytes());
    }

    /// Put a macro into slot `n` (0..=11): body bytes and name, as a finished save leaves them.
    pub fn put_macro(&mut self, n: usize, body: &[u8], name: &str) {
        self.mem[BODIES + 0x1000 * n..BODIES + 0x1000 * n + body.len()].copy_from_slice(body);
        let a = NAMES + 16 * n;
        self.mem[a..a + 16].fill(0);
        self.mem[a..a + name.len()].copy_from_slice(name.as_bytes());
    }

    fn mapped(addr: usize, len: usize) -> bool {
        let end = addr + len;
        (end <= 0x180)
            || (addr >= 0x600 && end <= PROFILES_END)
            || (addr >= NAMES && end <= NAMES_END)
            || (addr >= BODIES && end <= BODIES_END)
    }

    fn name_addr_of_profile(addr: usize) -> Option<usize> {
        ((0x600..PROFILES_END).contains(&addr) && (addr - 0x600) % 0x400 == 1004).then(|| (addr - 0x600) / 0x400)
    }

    /// Panic on anything the tool must never send.
    fn check(&self, f: &[u8; FRAME_LEN]) {
        let op = if f[0] == 0xB0 { 0xB0 } else { f[1] };
        assert!(
            matches!(op, 0xA4 | 0xA5 | 0xA3 | 0xA7 | 0xB0),
            "fake received forbidden opcode {op:#04x}: {f:02x?}"
        );
        if op != 0xB0 {
            assert_eq!(f[0], self.link, "fake received wrong link byte: {f:02x?}");
        }
        if op == 0xA5 {
            let len = usize::from(f[2]);
            let addr = u32::from_le_bytes([f[3], f[4], f[5], f[6]]) as usize;
            let data = &f[7..7 + len];
            assert!(len <= 24, "write length {len}");
            let ok = if (0x600..PROFILES_END).contains(&addr) {
                let rel = (addr - 0x600) % 0x400;
                if rel == 1004 {
                    len == 16 || len == 0
                } else if rel < 64 {
                    len == 4 && rel.is_multiple_of(4) && BUTTON_SLOTS.contains(&(rel / 4))
                } else {
                    len > 0 && ALLOWED.iter().any(|&(o, l)| rel >= o && rel + len <= o + l)
                }
            } else if addr == ACTIVE {
                len == 2 && data[0] == data[1] && data[0] < 8
            } else if (BODIES..BODIES_END).contains(&addr) {
                let off = (addr - BODIES) % 0x1000;
                if len == 0 {
                    off == 1
                } else {
                    off + len <= 0x1000
                }
            } else if (NAMES..NAMES_END).contains(&addr) {
                let off = (addr - NAMES) % 16;
                (len == 16 && off == 0) || (len == 0 && off == 1)
            } else {
                false
            };
            assert!(
                ok,
                "fake: forbidden write of {len} byte(s) at {addr:#06x} (outside every allowlisted field): {f:02x?}"
            );
        }
    }

    /// Bookkeeping around macro writes: remember the slot before the first write of a
    /// save, and let the save vanish at its last step.
    fn macro_write(&mut self, addr: usize, len: usize) {
        let slot_of = |a: usize| {
            if (BODIES..BODIES_END).contains(&a) {
                Some((a - BODIES) / 0x1000)
            } else if (NAMES..NAMES_END).contains(&a) {
                Some((a - NAMES) / 16)
            } else {
                None
            }
        };
        let Some(n) = slot_of(addr) else { return };
        if len > 0 && self.snapshot.as_ref().map(|s| s.n) != Some(n) {
            self.snapshot = Some(MacroSnapshot {
                n,
                body: self.mem[BODIES + 0x1000 * n..BODIES + 0x1000 * (n + 1)].to_vec(),
                name: self.mem[NAMES + 16 * n..NAMES + 16 * (n + 1)].to_vec(),
            });
        }
        // The zero-length write at name address + 1 ends a save.
        if len == 0 && (NAMES..NAMES_END).contains(&addr) {
            if self.macro_vanish > 0 {
                self.macro_vanish -= 1;
                self.refuse_reads = self.refuse_reads_after_vanish;
                if let Some(s) = self.snapshot.take() {
                    self.mem[BODIES + 0x1000 * s.n..BODIES + 0x1000 * (s.n + 1)].copy_from_slice(&s.body);
                    self.mem[NAMES + 16 * s.n..NAMES + 16 * (s.n + 1)].copy_from_slice(&s.name);
                }
            } else {
                self.snapshot = None;
            }
        }
    }

    fn respond(&mut self, f: &[u8; FRAME_LEN]) -> [u8; REPLY_LEN] {
        let mut r = [0u8; REPLY_LEN];
        if self.drop_replies > 0 {
            self.drop_replies -= 1;
            return r;
        }
        let op = if f[0] == 0xB0 { 0xB0 } else { f[1] };
        if op == 0xA5 && self.silent_writes.contains(&self.write_count) {
            return r;
        }
        match op {
            0xA4 => {
                let len = usize::from(f[2]);
                let addr = u32::from_le_bytes([f[3], f[4], f[5], f[6]]) as usize;
                if len > 24 {
                    r[1..4].copy_from_slice(&f[0..3]);
                } else if self.refuse_reads > 0 && ((BODIES..BODIES_END).contains(&addr) || (NAMES..NAMES_END).contains(&addr)) {
                    self.refuse_reads -= 1;
                    r[1..4].copy_from_slice(&f[0..3]);
                } else if Self::mapped(addr, len) {
                    r[0] = 1;
                    r[4..4 + len].copy_from_slice(&self.mem[addr..addr + len]);
                }
            }
            0xA5 => {
                let limit_reached = match self.reject_writes_after {
                    Some(0) => true,
                    Some(k) => {
                        self.reject_writes_after = Some(k - 1);
                        false
                    }
                    None => false,
                };
                if self.reject_writes || limit_reached {
                    r[1..4].copy_from_slice(&f[0..3]);
                    return r;
                }
                let len = usize::from(f[2]);
                let addr = u32::from_le_bytes([f[3], f[4], f[5], f[6]]) as usize;
                self.macro_write(addr, len);
                if len == 0 {
                    self.activations.push(addr as u32);
                }
                let target = if (0x600..PROFILES_END).contains(&addr) {
                    Some(CommitTarget::Profile((addr - 0x600) / 0x400))
                } else if addr == ACTIVE {
                    Some(CommitTarget::Global)
                } else {
                    None
                };
                if !self.ignore_writes && len > 0 {
                    // Deleting a name (PROTOCOL.md 5.3): the firmware clears the first
                    // byte only, keeps the tail it had, and resets some settings.
                    if let Some(n) = Self::name_addr_of_profile(addr).filter(|_| len == 16 && f[7] == 0x00) {
                        let base = 0x600 + 0x400 * n;
                        self.mem[addr] = 0x00;
                        self.mem[base + 704] = 4;
                        self.mem[base + 705] = 16;
                        self.mem[base + 730] = 0;
                    } else {
                        self.mem[addr..addr + len].copy_from_slice(&f[7..7 + len]);
                    }
                }
                if let (Some(k), Some(t)) = (self.commit_after, target) {
                    if len > 0 {
                        self.commit_due = Some((self.exchanges + k, t));
                    }
                }
                r[0] = 1;
            }
            0xA3 => r[..10].copy_from_slice(&[0x01, 0x91, 0x00, 0x00, 0x00, 0x16, 0x46, 0x0F, 0x02, 0x01]),
            0xB0 => {
                let version = if f[1] == 0 { 30 } else { 175 };
                r[..8].copy_from_slice(&[0x01, version, 0, 0, 0, 0x16, 0x14, 0x00]);
            }
            0xA7 => r[0] = 1,
            _ => unreachable!(),
        }
        r
    }

    /// The firmware's own save: recompute the block checksum.
    fn maybe_commit(&mut self) {
        if let Some((due, target)) = self.commit_due {
            if self.exchanges >= due {
                match target {
                    CommitTarget::Profile(profile) => {
                        let base = 0x600 + profile * 0x400;
                        let s = sum(&self.mem[base..base + 1020]);
                        self.mem[base + 1020..base + 1024].copy_from_slice(&s.to_le_bytes());
                    }
                    CommitTarget::Global => {
                        let s = sum(&self.mem[0x100..GLOBAL_SUM]);
                        self.mem[GLOBAL_SUM..GLOBAL_SUM + 4].copy_from_slice(&s.to_le_bytes());
                    }
                }
                self.commit_due = None;
            }
        }
    }
}

impl Transport for Fake {
    fn exchange(&mut self, payload: &[u8; FRAME_LEN]) -> Result<[u8; REPLY_LEN], Error> {
        self.check(payload);
        self.exchanges += 1;
        self.maybe_commit();
        self.log.push(*payload);
        if payload[1] == 0xA5 {
            self.write_count += 1;
        }
        if self.asleep.is_some() {
            // An asleep mouse never answers: the reply buffer stays empty.
            return Ok([0u8; REPLY_LEN]);
        }
        let refused = (self.out_of_reach.is_some() && payload[0] != 0xB0)
            || (self.reject_reads && matches!(payload[1], 0xA3 | 0xA4));
        if refused {
            // Status 0 and the first command bytes, at once (PROTOCOL.md 2).
            let mut r = [0u8; REPLY_LEN];
            r[1..4].copy_from_slice(&payload[0..3]);
            return Ok(r);
        }
        let reply = self.respond(payload);
        let mut busy_first = true;
        let mut busy = 0;
        let result = exchange_loop(&FAST, payload, |_| Ok(()), || {
            if busy_first {
                busy_first = false;
                busy += 1;
                let mut b = [0u8; REPLY_LEN];
                b[0] = 2;
                Ok(b)
            } else {
                Ok(reply)
            }
        });
        self.busy_replies += busy;
        // The loop gives up 3 ms after the write. On a loaded machine that time can pass
        // before its second look, and it then hands back the Busy buffer. This mouse had
        // its answer ready, so give that: the fake must not depend on the scheduler.
        match result {
            Ok(r) if crate::protocol::classify(&r) == crate::protocol::Reply::Busy => Ok(reply),
            other => other,
        }
    }

    fn note_pause(&mut self, d: Duration) {
        self.pauses_at.push((self.log.len(), d));
    }

    fn read_status(&mut self, timeout: Duration) -> Result<Option<Vec<u8>>, Error> {
        if self.status_silent {
            thread::sleep(timeout.min(Duration::from_millis(5)));
            return Ok(None);
        }
        if let Some(n) = self.asleep {
            if n > 0 {
                self.asleep = Some(n - 1);
                thread::sleep(timeout.min(Duration::from_millis(5)));
                return Ok(None);
            }
            // Moved: it wakes up and reports.
            self.asleep = None;
            self.last_status = Some(Instant::now());
            return Ok(Some(self.status_report()));
        }
        if let Some(n) = self.out_of_reach {
            if n > 0 {
                self.out_of_reach = Some(n - 1);
                thread::sleep(timeout.min(Duration::from_millis(5)));
                return Ok(None);
            }
            // Back in reach: it reports, and the receiver passes commands on again.
            self.out_of_reach = None;
            self.last_status = Some(Instant::now());
            return Ok(Some(self.status_report()));
        }
        let due = |last: Option<Instant>, interval: Duration| match last {
            None => Duration::ZERO,
            Some(t) => interval.saturating_sub(t.elapsed()),
        };
        let wait = due(self.last_status, self.status_interval);
        if wait > timeout {
            thread::sleep(timeout);
            return Ok(None);
        }
        thread::sleep(wait);
        self.last_status = Some(Instant::now());
        Ok(Some(self.status_report()))
    }
}

/// What a scripted pairing leaves in the receiver when it ends.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PairingStores {
    /// The address offered with `A1 8F`: a successful pairing.
    Offered,
    /// Some other address.
    Other([u8; 4]),
    /// Nothing: the old address stays.
    Nothing,
}

/// The 2.4 GHz receiver, for the pairing tests. It only knows the frames of
/// PROTOCOL.md 2.6 and 7 and panics on anything else, in particular on a frame that
/// carries a link byte (those are for the mouse).
pub struct FakeReceiver {
    /// The USB product id.
    pub pid: u16,
    /// Every frame received, in order.
    pub log: Vec<[u8; FRAME_LEN]>,
    /// 0 normal, 1 pairing.
    pub work_mode: u8,
    /// The receiver's own memory, 0x100 bytes; the radio address is at 0x20.
    pub memory: [u8; 0x100],
    /// The address offered with `A1 8F` in the pairing that is running.
    pub offered: Option<[u8; 4]>,
    /// After this many `A7` polls that read 1 the next one reads 0 and the pairing ends
    /// with `stores`. `None`: the receiver never leaves pairing mode by itself.
    pub pairing_ends_after: Option<u32>,
    pub stores: PairingStores,
    /// The first this many `A7` polls in pairing mode get no answer (all zero).
    pub silent_polls: u32,
    /// The receiver drops off USB when this many polls have been answered, and is
    /// back after `back_after_checks` calls of `receivers()`.
    pub drop_at_poll: Option<u32>,
    pub back_after_checks: u32,
    /// Other Rapoo receivers attached at the same time (their product ids).
    pub other_receivers: Vec<u16>,
    /// Whether `A1 84` brings the receiver back to normal mode.
    pub exit_works: bool,
    /// How often the receiver was opened again.
    pub reopened: u32,
    /// `A0 81` is answered with a rejection (and does not start pairing mode).
    pub reject_enter: bool,
    /// `A1 8F` is answered with a rejection (and the address is not taken).
    pub reject_address: bool,
    /// `A7` is answered with a rejection while the receiver is in pairing mode.
    pub reject_a7_while_pairing: bool,
    /// `A1 84` is answered with a rejection (and does not leave pairing mode).
    pub reject_exit: bool,
    /// The receiver drops off USB right after the `A7` that reads 0 at the end of a
    /// pairing (as the analysis of the vendor's configurator says it most likely does
    /// when it commits the new address). The reply itself is delivered; the next frame
    /// fails. It is back after `back_after_checks` calls of `receivers()`.
    pub drop_after_zero: bool,
    /// The receiver drops off USB right after it acknowledged `A1 84`.
    pub drop_on_exit: bool,
    /// When it comes back after a drop, the receiver has this product id instead.
    pub comes_back_as: Option<u16>,
    /// Other receivers that show up once the receiver has dropped off USB.
    pub appear_when_gone: Vec<u16>,
    /// Rapoo devices on their USB cable attached (product ids 0x4000 and above).
    pub cables: Vec<u16>,
    /// Time every `A7` takes to answer (the real exchange waits when it gets 00).
    pub poll_delay: Duration,
    /// Memory reads (`A3 A4`) are rejected once `A1 84` has been received.
    pub reads_fail_after_exit: bool,
    polls: u32,
    exited: bool,
    gone: bool,
    dropped_once: bool,
    checks_left: u32,
}

impl FakeReceiver {
    pub fn new() -> FakeReceiver {
        let mut memory = [0u8; 0x100];
        memory[0..2].copy_from_slice(&0x24AEu16.to_le_bytes());
        memory[4..6].copy_from_slice(&0x1416u16.to_le_bytes());
        memory[0x10] = 175;
        memory[0x20..0x28].copy_from_slice(&[0x1A, 0x2B, 0x3C, 0x4D, 0x5A, 0x00, 0x00, 0x00]);
        FakeReceiver {
            pid: 0x1416,
            log: Vec::new(),
            work_mode: 0,
            memory,
            offered: None,
            pairing_ends_after: Some(3),
            stores: PairingStores::Offered,
            silent_polls: 0,
            drop_at_poll: None,
            back_after_checks: 0,
            other_receivers: Vec::new(),
            exit_works: true,
            reopened: 0,
            reject_enter: false,
            reject_address: false,
            reject_a7_while_pairing: false,
            reject_exit: false,
            drop_after_zero: false,
            drop_on_exit: false,
            comes_back_as: None,
            appear_when_gone: Vec::new(),
            cables: Vec::new(),
            poll_delay: Duration::ZERO,
            reads_fail_after_exit: false,
            polls: 0,
            exited: false,
            gone: false,
            dropped_once: false,
            checks_left: 0,
        }
    }

    /// Drop off USB now: every frame fails until `receivers()` has been asked
    /// `back_after_checks` times.
    fn drop_off(&mut self) {
        self.gone = true;
        self.dropped_once = true;
        self.checks_left = self.back_after_checks;
    }

    /// The product id the receiver has when it is on USB again.
    fn pid_when_back(&self) -> u16 {
        self.comes_back_as.unwrap_or(self.pid)
    }

    /// The radio address held now (bytes 0x20..0x24).
    pub fn address(&self) -> [u8; 4] {
        [self.memory[0x20], self.memory[0x21], self.memory[0x22], self.memory[0x23]]
    }

    pub fn is_gone(&self) -> bool {
        self.gone
    }

    fn zero() -> [u8; REPLY_LEN] {
        [0u8; REPLY_LEN]
    }

    fn ok() -> [u8; REPLY_LEN] {
        let mut r = [0u8; REPLY_LEN];
        r[0] = 1;
        r
    }
}

impl Transport for FakeReceiver {
    fn exchange(&mut self, f: &[u8; FRAME_LEN]) -> Result<[u8; REPLY_LEN], Error> {
        assert!(
            matches!(f[0], 0xA7 | 0xA3 | 0xA0 | 0xA1 | 0xB0),
            "the receiver got a frame that is not for it (first byte {:#04x}): {f:02x?}",
            f[0]
        );
        self.log.push(*f);
        if self.gone {
            return Err(Error::Io("the receiver was removed from USB".to_string()));
        }
        let mut r = Self::ok();
        match f[0] {
            0xA7 => {
                if !self.poll_delay.is_zero() {
                    thread::sleep(self.poll_delay);
                }
                if self.work_mode == 1 {
                    if self.reject_a7_while_pairing {
                        return Ok(Self::zero_rejection(f));
                    }
                    if self.silent_polls > 0 {
                        self.silent_polls -= 1;
                        return Ok(Self::zero());
                    }
                    self.polls += 1;
                    if self.drop_at_poll == Some(self.polls) {
                        self.drop_off();
                        return Err(Error::Io("the receiver was removed from USB".to_string()));
                    }
                    if self.pairing_ends_after.is_some_and(|k| self.polls > k) {
                        self.work_mode = 0;
                        if self.drop_after_zero {
                            self.drop_off();
                        }
                        match self.stores {
                            PairingStores::Offered => {
                                if let Some(o) = self.offered {
                                    self.memory[0x20..0x24].copy_from_slice(&o);
                                }
                            }
                            PairingStores::Other(a) => self.memory[0x20..0x24].copy_from_slice(&a),
                            PairingStores::Nothing => {}
                        }
                    }
                }
                r[1] = self.work_mode;
            }
            0xA3 => {
                assert_eq!(f[1], 0xA4, "A3 is only a memory read on the receiver: {f:02x?}");
                if self.reads_fail_after_exit && self.exited {
                    return Ok(Self::zero_rejection(f));
                }
                let len = usize::from(f[2]);
                let addr = u32::from_le_bytes([f[3], f[4], f[5], f[6]]) as usize;
                assert!((1..=16).contains(&len) && addr < 0x100, "receiver read {len} at {addr:#x}");
                let end = (addr + len).min(0x100);
                r[4..4 + (end - addr)].copy_from_slice(&self.memory[addr..end]);
            }
            0xA0 => {
                assert_eq!(f[1], 0x81, "only A0 81 is allowed: {f:02x?}");
                if self.reject_enter {
                    return Ok(Self::zero_rejection(f));
                }
                self.work_mode = 1;
                self.polls = 0;
                self.offered = None;
            }
            0xA1 => match f[1] {
                0x8F => {
                    if self.work_mode != 1 || self.reject_address {
                        return Ok(Self::zero_rejection(f));
                    }
                    self.offered = Some([f[2], f[3], f[4], f[5]]);
                }
                0x84 => {
                    if self.reject_exit {
                        return Ok(Self::zero_rejection(f));
                    }
                    self.exited = true;
                    if self.exit_works {
                        self.work_mode = 0;
                    }
                    if self.drop_on_exit {
                        self.drop_off();
                    }
                }
                other => panic!("the receiver got the forbidden sub-command A1 {other:#04x}"),
            },
            0xB0 => {
                r[1] = if f[1] == 0 { 30 } else { 175 };
                r[5] = 0x16;
                r[6] = 0x14;
            }
            _ => unreachable!(),
        }
        Ok(r)
    }

    fn read_status(&mut self, _timeout: Duration) -> Result<Option<Vec<u8>>, Error> {
        Ok(None)
    }
}

impl FakeReceiver {
    fn zero_rejection(f: &[u8; FRAME_LEN]) -> [u8; REPLY_LEN] {
        let mut r = [0u8; REPLY_LEN];
        r[1..4].copy_from_slice(&f[0..3]);
        r
    }
}

impl crate::pairing::ReceiverPort for FakeReceiver {
    fn receivers(&mut self) -> Result<Vec<u16>, Error> {
        let mut v = Vec::new();
        if self.gone {
            if self.checks_left > 0 {
                self.checks_left -= 1;
            } else {
                v.push(self.pid_when_back());
            }
        } else {
            v.push(self.pid);
        }
        v.extend(self.other_receivers.iter().copied());
        if self.dropped_once {
            v.extend(self.appear_when_gone.iter().copied());
        }
        Ok(v)
    }

    fn cables(&mut self) -> Result<Vec<u16>, Error> {
        Ok(self.cables.clone())
    }

    fn pid(&self) -> u16 {
        self.pid
    }

    fn reopen(&mut self, pid: u16) -> Result<(), Error> {
        let on_usb = if self.gone { self.pid_when_back() } else { self.pid };
        if pid != on_usb || (self.gone && self.checks_left > 0) {
            return Err(Error::NoDevice(format!("no receiver with product id {pid:#06x}")));
        }
        self.gone = false;
        self.pid = on_usb;
        self.reopened += 1;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::{self, Link};

    #[test]
    #[should_panic(expected = "forbidden opcode")]
    fn panics_on_factory_reset() {
        let mut f = Fake::new();
        let mut frame = protocol::read_frame(Link::Wireless, 0, 1);
        frame[1] = 0xAD;
        let _ = f.exchange(&frame);
    }

    #[test]
    #[should_panic(expected = "forbidden opcode")]
    fn panics_on_pairing() {
        let mut f = Fake::new();
        let mut frame = protocol::read_frame(Link::Wireless, 0, 1);
        frame[1] = 0xA0;
        let _ = f.exchange(&frame);
    }

    #[test]
    #[should_panic(expected = "forbidden write")]
    fn panics_on_a_button_slot_this_mouse_lacks() {
        let mut f = Fake::new();
        let frame = protocol::write_frame(Link::Wireless, 0x600 + 28, &[3, 0, 1, 0]); // slot 7
        let _ = f.exchange(&frame);
    }

    #[test]
    #[should_panic(expected = "forbidden write")]
    fn panics_on_identity_block_write() {
        let mut f = Fake::new();
        let frame = protocol::write_frame(Link::Wireless, 0x60, &[2]);
        let _ = f.exchange(&frame);
    }

    #[test]
    #[should_panic(expected = "forbidden write")]
    fn panics_on_checksum_write() {
        let mut f = Fake::new();
        let frame = protocol::write_frame(Link::Wireless, 0x600 + 1020, &[0, 0, 0, 0]);
        let _ = f.exchange(&frame);
    }

    #[test]
    fn answers_busy_then_data() {
        let mut f = Fake::new();
        let frame = protocol::read_frame(Link::Wireless, 0x600 + 640, 2);
        let r = f.exchange(&frame).unwrap();
        assert_eq!(&r[..6], &[1, 0, 0, 0, 0x81, 0x03]);
        // the Busy buffer really was handed out first, once per exchange
        assert_eq!((f.exchanges, f.busy_replies), (1, 1));
        let _ = f.exchange(&frame).unwrap();
        assert_eq!((f.exchanges, f.busy_replies), (2, 2));
    }

    #[test]
    fn wired_fake_wants_the_cable_link_byte() {
        let mut f = Fake::wired();
        let r = f.exchange(&protocol::read_frame(Link::Wired, 0x600 + 640, 1)).unwrap();
        assert_eq!(r[4], 0x81);
    }

    #[test]
    #[should_panic(expected = "wrong link byte")]
    fn wired_fake_panics_on_the_wireless_link_byte() {
        let mut f = Fake::wired();
        let _ = f.exchange(&protocol::read_frame(Link::Wireless, 0x600, 1));
    }

    #[test]
    fn unmapped_address_never_answers() {
        let mut f = Fake::new();
        let frame = protocol::read_frame(Link::Wireless, 0x200, 16);
        let r = f.exchange(&frame).unwrap();
        assert_eq!(protocol::classify(&r), protocol::Reply::Pending);
    }

    #[test]
    fn status_report_matches_the_real_sample_and_follows_the_state() {
        let mut f = Fake::new();
        let sample = [
            0x07, 0x20, 0x04, 0x80, 0x0C, 0x80, 0x0C, 0x01, 0x3B, 0x00, 0x03, 0x81, 0x00, 0x16, 0x46, 0x00,
        ];
        assert_eq!(f.read_status(Duration::from_millis(10)).unwrap().unwrap(), sample);
        // the next one is not due for 3 s
        assert_eq!(f.read_status(Duration::from_millis(1)).unwrap(), None);
        f.status_interval = Duration::ZERO;
        f.mem[0x600 + 664] = 1; // stage 2: 800 DPI
        f.mem[0x600 + 640] = 0x01; // 1000 Hz
        let s = crate::status::parse(&f.read_status(Duration::ZERO).unwrap().unwrap()).unwrap();
        assert_eq!((s.active_stage, s.dpi_x, s.dpi_y, s.polling_code), (1, 800, 800, 0x01));
    }

    #[test]
    fn asleep_mouse_answers_after_its_status_report() {
        let mut f = Fake::new();
        f.asleep = Some(2);
        let frame = protocol::read_frame(Link::Wireless, 0x600 + 640, 1);
        assert_eq!(protocol::classify(&f.exchange(&frame).unwrap()), protocol::Reply::Pending);
        assert_eq!(f.read_status(Duration::from_millis(1)).unwrap(), None);
        assert_eq!(f.read_status(Duration::from_millis(1)).unwrap(), None);
        assert!(f.read_status(Duration::from_millis(1)).unwrap().is_some());
        assert_eq!(f.exchange(&frame).unwrap()[4], 0x81);
    }

    #[test]
    fn out_of_reach_mouse_is_refused_until_its_status_report() {
        let mut f = Fake::new();
        f.out_of_reach = Some(1);
        let r = f.exchange(&protocol::info_frame(Link::Wireless, 0)).unwrap();
        assert_eq!(&r[..8], &[0x00, 0xA5, 0xA3, 0x00, 0x00, 0x00, 0x00, 0x00], "the reply seen on the real receiver");
        assert_eq!(f.busy_replies, 0, "refused at once");
        // the receiver still answers its own commands
        assert_eq!(protocol::classify(&f.exchange(&protocol::receiver_frame(0)).unwrap()), protocol::Reply::Ok);
        assert_eq!(f.read_status(Duration::from_millis(1)).unwrap(), None);
        assert!(f.read_status(Duration::from_millis(1)).unwrap().is_some());
        let frame = protocol::read_frame(Link::Wireless, 0x600 + 640, 1);
        assert_eq!(f.exchange(&frame).unwrap()[4], 0x81);
        // refused reads while awake: the status reports go on
        f.reject_reads = true;
        f.status_interval = Duration::ZERO;
        assert_eq!(protocol::classify(&f.exchange(&frame).unwrap()), protocol::Reply::Rejected);
        assert!(f.read_status(Duration::from_millis(1)).unwrap().is_some());
    }

    #[test]
    fn oversize_read_is_rejected() {
        let mut f = Fake::new();
        let mut frame = protocol::read_frame(Link::Wireless, 0x600, 16);
        frame[2] = 28;
        let r = f.exchange(&frame).unwrap();
        assert_eq!(protocol::classify(&r), protocol::Reply::Rejected);
    }

    // ---- the mouse model of the second round ----

    #[test]
    fn macro_area_starts_in_its_factory_state() {
        let mut f = Fake::new();
        for n in 0..12u32 {
            let name = f.exchange(&protocol::read_frame(Link::Wireless, 0xFD00 + 16 * n, 16)).unwrap();
            assert_eq!(name[4], 0x0A);
            assert!(name[5..20].iter().all(|&b| b == 0x20));
            let body = f.exchange(&protocol::read_frame(Link::Wireless, 0x10000 + 0x1000 * n, 8)).unwrap();
            assert!(body[4..12].iter().all(|&b| b == 0xFF));
        }
        // the 4096 bytes of the last body are mapped, what follows is not
        let last = f.exchange(&protocol::read_frame(Link::Wireless, 0x1B000 + 4096 - 24, 24)).unwrap();
        assert_eq!(protocol::classify(&last), protocol::Reply::Ok);
        let beyond = f.exchange(&protocol::read_frame(Link::Wireless, 0x1C000, 8)).unwrap();
        assert_eq!(protocol::classify(&beyond), protocol::Reply::Pending);
    }

    #[test]
    fn name_delete_clears_the_first_byte_keeps_the_tail_and_resets_settings() {
        let mut f = Fake::new();
        f.name_profile(2, "OldName");
        let base = 0x600 + 2 * 0x400;
        f.mem[base + 704] = 9;
        f.mem[base + 705] = 9;
        f.mem[base + 730] = 7;
        f.mem[base + 706] = 33; // a setting the firmware does not reset
        let frame = protocol::write_frame(Link::Wireless, (base + 1004) as u32, &[0u8; 16]);
        assert_eq!(protocol::classify(&f.exchange(&frame).unwrap()), protocol::Reply::Ok);
        assert_eq!(f.mem[base + 1004], 0);
        assert_eq!(&f.mem[base + 1005..base + 1011], b"ldName", "the tail stays in memory");
        assert_eq!((f.mem[base + 704], f.mem[base + 705], f.mem[base + 730]), (4, 16, 0));
        assert_eq!(f.mem[base + 706], 33);
        // a name that does not start with 00 is an ordinary write
        let frame = protocol::write_frame(Link::Wireless, (base + 1004) as u32, b"NewNameNewNameNe");
        f.exchange(&frame).unwrap();
        assert_eq!(&f.mem[base + 1004..base + 1020], b"NewNameNewNameNe");
    }

    #[test]
    fn the_switch_at_0x010c_shows_in_the_status_reports_and_the_global_checksum_follows() {
        let mut f = Fake::new();
        f.status_interval = Duration::ZERO;
        f.commit_after = Some(2);
        f.name_profile(1, "Two");
        f.mem[0x600 + 0x400 + 664] = 2; // profile 2: active DPI stage 3
        f.mem[0x600 + 0x400 + 640] = 0x01; // 1000 Hz
        let sum_before = f.mem[0x17C..0x180].to_vec();
        let frame = protocol::write_frame(Link::Wireless, 0x010C, &[1, 1]);
        f.exchange(&frame).unwrap();
        let r = f.exchange(&protocol::read_frame(Link::Wireless, 0x010C, 2)).unwrap();
        assert_eq!(&r[4..6], &[1, 1]);
        let s = crate::status::parse(&f.read_status(Duration::ZERO).unwrap().unwrap()).unwrap();
        assert_eq!((s.profile, s.active_stage, s.polling_code), (1, 2, 0x01));
        assert_eq!(s.dpi_x, 1200);
        // two exchanges later the block checksum at 0x017C has moved by the two bytes
        f.exchange(&protocol::read_frame(Link::Wireless, 0x017C, 4)).unwrap();
        let r = f.exchange(&protocol::read_frame(Link::Wireless, 0x017C, 4)).unwrap();
        let before = u32::from_le_bytes([sum_before[0], sum_before[1], sum_before[2], sum_before[3]]);
        assert_eq!(u32::from_le_bytes([r[4], r[5], r[6], r[7]]), before + 2);
    }

    #[test]
    #[should_panic(expected = "forbidden write")]
    fn panics_on_a_write_beyond_a_macro_body() {
        let mut f = Fake::new();
        let frame = protocol::write_frame(Link::Wireless, 0x10000 + 4096 - 4, &[0u8; 8]);
        let _ = f.exchange(&frame);
    }

    #[test]
    #[should_panic(expected = "forbidden write")]
    fn panics_on_a_switch_with_two_different_bytes() {
        let mut f = Fake::new();
        let _ = f.exchange(&protocol::write_frame(Link::Wireless, 0x010C, &[1, 2]));
    }

    #[test]
    #[should_panic(expected = "wrong link byte")]
    fn the_mouse_panics_on_a_receiver_read() {
        let mut f = Fake::new();
        let _ = f.exchange(&protocol::receiver_read_frame(0x20, 8));
    }

    #[test]
    #[should_panic(expected = "forbidden opcode")]
    fn the_mouse_panics_on_pairing_frames() {
        let mut f = Fake::new();
        let _ = f.exchange(&protocol::pair_enter_frame());
    }

    #[test]
    #[should_panic(expected = "not for it")]
    fn the_receiver_panics_on_a_frame_with_a_link_byte() {
        let mut rx = FakeReceiver::new();
        let _ = rx.exchange(&protocol::read_frame(Link::Wireless, 0x600, 16));
    }

    #[test]
    #[should_panic(expected = "forbidden sub-command")]
    fn the_receiver_panics_on_other_a1_sub_commands() {
        let mut rx = FakeReceiver::new();
        let mut f = [0u8; protocol::FRAME_LEN];
        f[0] = 0xA1;
        f[1] = 0x82;
        let _ = rx.exchange(&f);
    }

    #[test]
    fn the_receiver_model() {
        use crate::pairing::ReceiverPort;
        let mut rx = FakeReceiver::new();
        // work mode and the stored address
        let r = rx.exchange(&protocol::receiver_mode_frame()).unwrap();
        assert_eq!((r[0], r[1]), (1, 0));
        let r = rx.exchange(&protocol::receiver_read_frame(0x20, 8)).unwrap();
        assert_eq!(&r[4..12], &[0x1A, 0x2B, 0x3C, 0x4D, 0x5A, 0, 0, 0]);
        // a scripted pairing that ends with a different address
        rx.pairing_ends_after = Some(1);
        rx.stores = PairingStores::Other([9, 9, 9, 8]);
        rx.exchange(&protocol::pair_enter_frame()).unwrap();
        rx.exchange(&protocol::pair_address_frame([1, 2, 3, 4])).unwrap();
        assert_eq!(rx.exchange(&protocol::receiver_mode_frame()).unwrap()[1], 1);
        assert_eq!(rx.exchange(&protocol::receiver_mode_frame()).unwrap()[1], 0);
        assert_eq!(rx.address(), [9, 9, 9, 8]);
        // a receiver that drops off and returns
        rx.drop_at_poll = Some(1);
        rx.back_after_checks = 1;
        rx.exchange(&protocol::pair_enter_frame()).unwrap();
        assert!(rx.exchange(&protocol::receiver_mode_frame()).is_err());
        assert!(rx.is_gone());
        assert!(rx.exchange(&protocol::receiver_mode_frame()).is_err());
        assert!(rx.reopen(rx.pid).is_err(), "not back yet");
        assert!(rx.receivers().unwrap().is_empty());
        assert_eq!(rx.receivers().unwrap(), vec![0x1416]);
        rx.reopen(0x1416).unwrap();
        assert!(!rx.is_gone());
        // one that never leaves pairing mode
        let mut stuck = FakeReceiver::new();
        stuck.pairing_ends_after = None;
        stuck.exit_works = false;
        stuck.exchange(&protocol::pair_enter_frame()).unwrap();
        for _ in 0..10 {
            assert_eq!(stuck.exchange(&protocol::receiver_mode_frame()).unwrap()[1], 1);
        }
        stuck.exchange(&protocol::pair_exit_frame()).unwrap();
        assert_eq!(stuck.exchange(&protocol::receiver_mode_frame()).unwrap()[1], 1);
    }
}
