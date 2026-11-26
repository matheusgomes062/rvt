//! Device logic over any `Transport`: chunked reads, the write procedure, info,
//! and the commit wait.

use crate::backup::{self, Backup};
use crate::error::Error;
use crate::profile::{self, FieldWrite};
use crate::protocol::{self, Link, Reply, FRAME_LEN, READ_CHUNK, READ_DATA_OFFSET, REPLY_LEN};
use crate::transport::Transport;
use std::path::{Path, PathBuf};
use std::thread;
use std::time::{Duration, Instant};

/// How often one read chunk is tried before giving up.
const READ_ATTEMPTS: usize = 3;

/// Default commit wait: look every 500 ms, for up to 8 s.
pub const COMMIT_INTERVAL: Duration = Duration::from_millis(500);
pub const COMMIT_TIMEOUT: Duration = Duration::from_secs(8);

/// The fixed pauses of the profile and macro procedures. Injectable for tests.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Pauses {
    /// After each zero-length "activation" write of a macro body or name.
    pub activation: Duration,
    /// Between the zeroed name and the zero-length write of a profile delete.
    pub name_delete: Duration,
    /// Wait for the mouse to save after a profile name was deleted: the firmware also
    /// resets settings, so there is no checksum to wait for.
    pub name_settle: Duration,
    /// Between the end of a macro save and reading it back.
    pub macro_settle: Duration,
    /// Before a macro save is run again.
    pub macro_retry: Duration,
    /// How long to wait for the status report that confirms a profile switch.
    pub status_wait: Duration,
    /// Between reads of a name that is being deleted, and how often.
    pub name_poll: Duration,
}

impl Pauses {
    /// What the vendor application and PROTOCOL.md prescribe.
    pub const VENDOR: Pauses = Pauses {
        activation: Duration::from_millis(200),
        name_delete: Duration::from_millis(500),
        name_settle: Duration::from_secs(4),
        macro_settle: Duration::from_secs(4),
        macro_retry: Duration::from_secs(2),
        status_wait: Duration::from_secs(4),
        name_poll: Duration::from_millis(200),
    };

    /// No waiting at all, for tests.
    pub const NONE: Pauses = Pauses {
        activation: Duration::ZERO,
        name_delete: Duration::ZERO,
        name_settle: Duration::ZERO,
        macro_settle: Duration::ZERO,
        macro_retry: Duration::ZERO,
        status_wait: Duration::from_millis(5),
        name_poll: Duration::ZERO,
    };
}

pub struct Device<T: Transport> {
    pub(crate) transport: T,
    pub(crate) link: Link,
    /// Time between checksum reads in the commit wait. Injectable for tests.
    pub commit_interval: Duration,
    /// Give up on the commit wait after this long.
    pub commit_timeout: Duration,
    /// The pauses of the profile and macro procedures.
    pub pauses: Pauses,
    /// When true every pause is also appended to `pause_log`, so tests can check them.
    pub record_pauses: bool,
    pub pause_log: Vec<Duration>,
}

/// Everything `info` reports.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Info {
    pub link: Link,
    pub mouse_version: u16,
    pub mouse_pid: u16,
    /// Receiver version bytes from B0 00 and B0 01, with its product id. `None` on a
    /// wired link or when the receiver did not answer.
    pub receiver: Option<ReceiverVersions>,
    pub work_mode: u8,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ReceiverVersions {
    pub image0: u8,
    pub image1: u8,
    pub product_id: u16,
}

/// Where and how to save the pre-write backup.
#[derive(Clone, Debug)]
pub struct BackupPlan {
    pub path: PathBuf,
    pub created: u64,
    pub mouse_pid: Option<u16>,
    pub firmware: Option<String>,
}

#[derive(Clone, Debug)]
pub struct WriteOptions {
    pub profile: u8,
    /// Do steps a and b, report the frames that would be sent, send no write.
    pub dry_run: bool,
    /// Skip the commit wait.
    pub no_wait: bool,
    /// Save a backup before the first write. `None` is --no-backup.
    pub backup: Option<BackupPlan>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FieldOutcome {
    /// The device already holds these bytes: nothing sent.
    Unchanged,
    /// Dry run: this is the frame that would be sent.
    WouldWrite([u8; FRAME_LEN]),
    /// Sent, acknowledged, and read back equal.
    Written,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FieldResult {
    pub write: FieldWrite,
    /// Bytes on the device before.
    pub old: Vec<u8>,
    pub outcome: FieldOutcome,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CommitOutcome {
    /// `--no-wait`, or nothing was written.
    Skipped,
    /// The checksum reached the expected value.
    Reached { expected: u32 },
    /// The run's writes cancel out byte for byte, so the checksum the firmware will
    /// save equals the one stored now. Reading it proves nothing: no wait was done.
    Unconfirmable { checksum: u32 },
    /// It did not within the time limit. A warning, not an error.
    TimedOut { expected: u32, last_seen: Option<u32> },
}

#[derive(Clone, Debug)]
pub struct WriteReport {
    pub results: Vec<FieldResult>,
    pub backup_path: Option<PathBuf>,
    pub commit: CommitOutcome,
}

/// Progress, reported while the procedure runs.
pub enum Event<'a> {
    BackupSaved(&'a Path),
    Field(&'a FieldResult),
    WaitingForCommit,
}

fn no_reply(what: &str) -> Error {
    Error::NoReply(format!("no reply to {what}"))
}

impl<T: Transport> Device<T> {
    pub fn new(transport: T, link: Link) -> Self {
        Device {
            transport,
            link,
            commit_interval: COMMIT_INTERVAL,
            commit_timeout: COMMIT_TIMEOUT,
            pauses: Pauses::VENDOR,
            record_pauses: false,
            pause_log: Vec::new(),
        }
    }

    /// Sleep for `d`, noting it when `record_pauses` is on.
    pub(crate) fn pause(&mut self, d: Duration) {
        if self.record_pauses {
            self.pause_log.push(d);
            self.transport.note_pause(d);
        }
        thread::sleep(d);
    }

    /// Send one write frame (`data` may be empty) and require status 0x01.
    pub(crate) fn write_at(&mut self, addr: u32, data: &[u8], what: &str) -> Result<(), Error> {
        let frame = protocol::write_frame(self.link, addr, data);
        self.command(&frame, what).map(|_| ())
    }

    pub fn link(&self) -> Link {
        self.link
    }

    pub fn transport_mut(&mut self) -> &mut T {
        &mut self.transport
    }

    pub fn into_transport(self) -> T {
        self.transport
    }

    /// Send one frame and require status 0x01.
    pub(crate) fn command(&mut self, frame: &[u8; FRAME_LEN], what: &str) -> Result<[u8; REPLY_LEN], Error> {
        let reply = self.transport.exchange(frame)?;
        match protocol::classify(&reply) {
            Reply::Ok => Ok(reply),
            Reply::Pending => Err(no_reply(what)),
            Reply::Busy => Err(Error::NoReply(format!("{what}: the device stayed busy"))),
            Reply::Rejected => Err(Error::Rejected(format!(
                "{what} was rejected by the device (reply {})",
                crate::transport::hex(&reply[..8])
            ))),
        }
    }

    fn read_chunk(&mut self, addr: u32, len: usize) -> Result<Vec<u8>, Error> {
        let frame = protocol::read_frame(self.link, addr, len);
        let what = format!("read of {len} byte(s) at {addr:#06x}");
        let mut last = no_reply(&what);
        for _ in 0..READ_ATTEMPTS {
            match self.command(&frame, &what) {
                Ok(reply) => return Ok(reply[READ_DATA_OFFSET..READ_DATA_OFFSET + len].to_vec()),
                Err(e @ Error::NoReply(_)) => last = e,
                Err(e) => return Err(e),
            }
        }
        Err(last)
    }

    /// Read `len` bytes in chunks of 16 into `out`, which keeps whatever was read
    /// before an error. Each chunk is tried up to three times.
    pub fn read_mem_into(&mut self, addr: u32, len: usize, out: &mut Vec<u8>) -> Result<(), Error> {
        self.read_mem_chunked(addr, len, READ_CHUNK, out)
    }

    /// Like `read_mem_into` with reads of up to `chunk` bytes (at most 24).
    pub fn read_mem_chunked(&mut self, addr: u32, len: usize, chunk: usize, out: &mut Vec<u8>) -> Result<(), Error> {
        let chunk = chunk.clamp(1, protocol::READ_MAX);
        let mut done = 0;
        while done < len {
            let n = chunk.min(len - done);
            let bytes = self.read_chunk(addr + done as u32, n)?;
            out.extend_from_slice(&bytes);
            done += n;
        }
        Ok(())
    }

    pub fn read_mem(&mut self, addr: u32, len: usize) -> Result<Vec<u8>, Error> {
        let mut out = Vec::with_capacity(len);
        self.read_mem_into(addr, len, &mut out)?;
        Ok(out)
    }

    /// The whole 1024-byte block of profile `n`.
    pub fn read_profile(&mut self, n: u8) -> Result<Vec<u8>, Error> {
        if n >= profile::COUNT {
            return Err(Error::Usage(format!("profile {n} out of range 0..=7")));
        }
        self.read_mem(profile::base(n), profile::SIZE)
    }

    /// The stored checksum of profile `n`.
    pub fn read_checksum(&mut self, n: u8) -> Result<u32, Error> {
        let b = self.read_mem(profile::checksum_addr(n), 4)?;
        Ok(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }

    /// A3: firmware version and product id of the mouse.
    pub fn mouse_info(&mut self) -> Result<protocol::MouseInfo, Error> {
        let reply = self.command(&protocol::info_frame(self.link, 0), "mouse information (A3)")?;
        Ok(protocol::parse_mouse_info(&reply))
    }

    /// A3, B0 00, B0 01 and A7. The receiver queries are skipped on a wired link and
    /// their failure is not fatal.
    pub fn info(&mut self) -> Result<Info, Error> {
        let mouse = self.mouse_info()?;
        let receiver = if self.link == Link::Wireless {
            self.receiver_versions().ok()
        } else {
            None
        };
        let mode = self.command(&protocol::mode_frame(self.link), "work mode (A7)")?;
        Ok(Info {
            link: self.link,
            mouse_version: mouse.version,
            mouse_pid: mouse.product_id,
            receiver,
            work_mode: mode[1],
        })
    }

    fn receiver_versions(&mut self) -> Result<ReceiverVersions, Error> {
        let a = self.command(&protocol::receiver_frame(0), "receiver information (B0 00)")?;
        let b = self.command(&protocol::receiver_frame(1), "receiver information (B0 01)")?;
        let (ia, ib) = (protocol::parse_receiver_info(&a), protocol::parse_receiver_info(&b));
        Ok(ReceiverVersions {
            image0: ia.version,
            image1: ib.version,
            product_id: ia.product_id,
        })
    }

    /// The write procedure. Every setting change goes through here.
    ///
    /// a. Check each write against the allowlist (the value was validated by the encoder).
    /// b. Read the current bytes; equal means unchanged and nothing is sent.
    /// c. Before the first real write, read the whole profile (the checksum baseline)
    ///    and save a backup of it.
    /// d. Send the A5 write and require status 0x01.
    /// e. Read back and require equality; on a mismatch stop with an error.
    /// f. After the last write, wait for the firmware to save (checksum check).
    pub fn apply(
        &mut self,
        writes: &[FieldWrite],
        opts: &WriteOptions,
        on_event: &mut dyn FnMut(Event<'_>),
    ) -> Result<WriteReport, Error> {
        if opts.profile >= profile::COUNT {
            return Err(Error::Usage(format!("profile {} out of range 0..=7", opts.profile)));
        }
        for w in writes {
            if !profile::is_writable(w.offset, w.bytes.len()) || w.bytes.len() > protocol::WRITE_MAX {
                return Err(Error::Invalid(format!(
                    "{} is not a settable field; nothing was sent",
                    profile::field_label(w.offset, w.bytes.len())
                )));
            }
        }

        let mut report = WriteReport {
            results: Vec::new(),
            backup_path: None,
            commit: CommitOutcome::Skipped,
        };
        let mut started = false;
        // Checksum the firmware will store once it has saved this run's changes.
        let mut expected = 0u32;
        // Checksum stored on the device before the first write.
        let mut stored_before = 0u32;

        for w in writes {
            let addr = w.abs_addr(opts.profile);
            let old = self.read_mem(addr, w.bytes.len())?;
            let mut result = FieldResult {
                write: w.clone(),
                old,
                outcome: FieldOutcome::Unchanged,
            };
            if result.old == w.bytes {
                on_event(Event::Field(&result));
                report.results.push(result);
                continue;
            }
            let frame = protocol::write_frame(self.link, addr, &w.bytes);
            if opts.dry_run {
                result.outcome = FieldOutcome::WouldWrite(frame);
                on_event(Event::Field(&result));
                report.results.push(result);
                continue;
            }

            if !started {
                started = true;
                let block = self.read_profile(opts.profile)?;
                // The firmware stores the byte sum of the whole block, so that sum is
                // the baseline. The stored field is stale while an earlier change
                // still waits to be saved, and would make `expected` unreachable.
                expected = profile::checksum(&block);
                stored_before = u32::from_le_bytes([
                    block[usize::from(profile::OFF_CHECKSUM)],
                    block[usize::from(profile::OFF_CHECKSUM) + 1],
                    block[usize::from(profile::OFF_CHECKSUM) + 2],
                    block[usize::from(profile::OFF_CHECKSUM) + 3],
                ]);
                if let Some(plan) = &opts.backup {
                    let saved = backup::save(
                        &plan.path,
                        &Backup {
                            profile: opts.profile,
                            created: plan.created,
                            mouse_pid: plan.mouse_pid,
                            firmware: plan.firmware.clone(),
                            block,
                        },
                        false,
                    )?;
                    on_event(Event::BackupSaved(&saved));
                    report.backup_path = Some(saved);
                }
            }

            let label = profile::field_label(w.offset, w.bytes.len());
            self.command(&frame, &format!("write of {label}"))?;
            let back = self.read_mem(addr, w.bytes.len())?;
            if back != w.bytes {
                return Err(Error::Verify(format!(
                    "{label}: wrote {} but read back {}; stopping, later fields were not touched",
                    crate::transport::hex(&w.bytes),
                    crate::transport::hex(&back)
                )));
            }
            expected = expected
                .wrapping_add(profile::byte_sum(&w.bytes))
                .wrapping_sub(profile::byte_sum(&result.old));
            result.outcome = FieldOutcome::Written;
            on_event(Event::Field(&result));
            report.results.push(result);
        }

        if started && !opts.no_wait {
            if expected == stored_before {
                // The save will not change the stored checksum, so the first poll would
                // match at once, before the firmware has saved anything.
                report.commit = CommitOutcome::Unconfirmable { checksum: expected };
            } else {
                on_event(Event::WaitingForCommit);
                report.commit = self.wait_for_commit(opts.profile, expected)?;
            }
        }
        Ok(report)
    }

    /// Read the checksum every `commit_interval` for up to `commit_timeout` until it
    /// equals `expected`. A read that gets no reply counts as "not yet".
    pub fn wait_for_commit(&mut self, profile: u8, expected: u32) -> Result<CommitOutcome, Error> {
        self.wait_for_checksum_at(profile::checksum_addr(profile), expected)
    }

    /// The same wait for the checksum stored at any address (the one at 0x017C
    /// follows a profile switch).
    pub fn wait_for_checksum_at(&mut self, addr: u32, expected: u32) -> Result<CommitOutcome, Error> {
        let start = Instant::now();
        let mut last_seen = None;
        loop {
            thread::sleep(self.commit_interval);
            let read = self.read_mem(addr, 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]));
            match read {
                Ok(c) if c == expected => return Ok(CommitOutcome::Reached { expected }),
                Ok(c) => last_seen = Some(c),
                Err(Error::NoReply(_)) => {}
                Err(e) => return Err(e),
            }
            if start.elapsed() >= self.commit_timeout {
                return Ok(CommitOutcome::TimedOut { expected, last_seen });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fake::Fake;
    use crate::profile::Profile;

    const FIXTURE: &[u8] = include_bytes!("../tests/fixtures/vt7max_profile0.bin");

    fn device(fake: Fake) -> Device<Fake> {
        let mut d = Device::new(fake, Link::Wireless);
        d.commit_interval = Duration::from_millis(1);
        d.commit_timeout = Duration::from_millis(60);
        d
    }

    fn opts() -> WriteOptions {
        WriteOptions {
            profile: 0,
            dry_run: false,
            no_wait: false,
            backup: None,
        }
    }

    fn run(d: &mut Device<Fake>, writes: &[FieldWrite], o: &WriteOptions) -> Result<WriteReport, Error> {
        d.apply(writes, o, &mut |_| {})
    }

    fn a5_count(f: &Fake) -> usize {
        f.log.iter().filter(|fr| fr[1] == protocol::OP_WRITE).count()
    }

    #[test]
    fn chunked_read_of_a_profile() {
        let mut d = device(Fake::new());
        let block = d.read_profile(0).unwrap();
        assert_eq!(block, FIXTURE);
        let f = &d.transport_mut().log;
        assert_eq!(f.len(), 64);
        assert!(f.iter().all(|fr| fr[1] == protocol::OP_READ && fr[2] == 16));
        assert_eq!(f[0][3..7], [0x00, 0x06, 0x00, 0x00]);
        assert_eq!(f[1][3..7], [0x10, 0x06, 0x00, 0x00]);
    }

    #[test]
    fn partial_chunk_at_the_end() {
        let mut d = device(Fake::new());
        let bytes = d.read_mem(profile::base(0) + 636, 21).unwrap();
        assert_eq!(bytes, &FIXTURE[636..657]);
        let f = &d.transport_mut().log;
        assert_eq!((f[0][2], f[1][2]), (16, 5));
    }

    #[test]
    fn read_retries_three_times_then_fails() {
        let mut d = device(Fake::new());
        let err = d.read_mem(0x0200, 16).unwrap_err(); // unmapped
        assert!(matches!(err, Error::NoReply(_)));
        assert_eq!(d.transport_mut().log.len(), 3);
    }

    #[test]
    fn read_into_keeps_partial_data() {
        let mut d = device(Fake::new());
        let mut out = Vec::new();
        // 0x0170..0x0180 is mapped, 0x0180.. is not
        let err = d.read_mem_into(0x0170, 32, &mut out).unwrap_err();
        assert!(matches!(err, Error::NoReply(_)));
        assert_eq!(out.len(), 16);
    }

    #[test]
    fn read_retries_recover() {
        let mut fake = Fake::new();
        fake.drop_replies = 2; // first two attempts get nothing
        let mut d = device(fake);
        assert_eq!(d.read_mem(profile::base(0) + 640, 1).unwrap(), vec![0x81]);
        assert_eq!(d.transport_mut().log.len(), 3);
    }

    #[test]
    fn rejection_is_not_retried() {
        let mut d = device(Fake::new());
        // bypass the builder's limit to model a firmware rejection
        let mut frame = protocol::read_frame(Link::Wireless, 0x600, 16);
        frame[2] = 28;
        let err = d.command(&frame, "read").unwrap_err();
        assert!(matches!(err, Error::Rejected(_)));
    }

    #[test]
    fn info_queries() {
        let mut d = device(Fake::new());
        let i = d.info().unwrap();
        assert_eq!(i.mouse_version, 145);
        assert_eq!(i.mouse_pid, 0x4616);
        let r = i.receiver.unwrap();
        assert_eq!((r.image0, r.image1, r.product_id), (30, 175, 0x1416));
        assert_eq!(i.work_mode, 0);
        let ops: Vec<u8> = d.transport_mut().log.iter().map(protocol::opcode).collect();
        assert_eq!(ops, vec![0xA3, 0xB0, 0xB0, 0xA7]);
    }

    #[test]
    fn writes_and_verifies() {
        let mut d = device(Fake::new());
        d.transport_mut().commit_after = Some(3);
        let w = profile::encode_polling(4000).unwrap();
        let mut events = 0;
        let r = d.apply(std::slice::from_ref(&w), &opts(), &mut |_| events += 1).unwrap();
        assert_eq!(r.results.len(), 1);
        assert_eq!(r.results[0].outcome, FieldOutcome::Written);
        assert_eq!(r.results[0].old, vec![0x81]);
        assert!(events >= 2);
        assert_eq!(a5_count(d.transport_mut()), 1);
        assert_eq!(d.transport_mut().mem[0x600 + 640], 0x82);
        let expected = 0x37C47 + 0x82 - 0x81;
        assert_eq!(r.commit, CommitOutcome::Reached { expected });
        // the A5 frame is the documented one
        let frame = d.transport_mut().log.iter().find(|f| f[1] == 0xA5).copied().unwrap();
        assert_eq!(frame[..8], [0xA5, 0xA5, 0x01, 0x80, 0x08, 0x00, 0x00, 0x82]);
    }

    #[test]
    fn unchanged_is_not_written() {
        let mut d = device(Fake::new());
        let same = profile::encode_polling(8000).unwrap();
        let r = run(&mut d, &[same], &opts()).unwrap();
        assert_eq!(r.results[0].outcome, FieldOutcome::Unchanged);
        assert_eq!(a5_count(d.transport_mut()), 0);
        assert_eq!(r.commit, CommitOutcome::Skipped);
        // no backup and no checksum read either: only the one field read happened
        assert_eq!(d.transport_mut().log.len(), 1);
    }

    #[test]
    fn mixed_changed_and_unchanged() {
        let mut d = device(Fake::new());
        d.transport_mut().commit_after = Some(2);
        let writes = [
            profile::encode_polling(8000).unwrap(), // unchanged
            profile::encode_sleep(10).unwrap(),     // 50 -> 10
            profile::encode_debounce_press(4).unwrap(), // 2 -> 4
        ];
        let r = run(&mut d, &writes, &opts()).unwrap();
        let outcomes: Vec<_> = r.results.iter().map(|x| x.outcome.clone()).collect();
        assert_eq!(
            outcomes,
            vec![FieldOutcome::Unchanged, FieldOutcome::Written, FieldOutcome::Written]
        );
        assert_eq!(a5_count(d.transport_mut()), 2);
        // expected checksum accounts for both byte differences
        let expected = 0x37C47u32 + 10 + 4 - 50 - 2;
        assert_eq!(r.commit, CommitOutcome::Reached { expected });
    }

    #[test]
    fn two_writes_to_one_field_telescope() {
        let mut d = device(Fake::new());
        d.transport_mut().commit_after = Some(2);
        let writes = [profile::encode_sleep(10).unwrap(), profile::encode_sleep(20).unwrap()];
        let r = run(&mut d, &writes, &opts()).unwrap();
        assert_eq!(r.commit, CommitOutcome::Reached { expected: 0x37C47 + 20 - 50 });
    }

    #[test]
    fn readback_mismatch_stops() {
        let mut fake = Fake::new();
        fake.ignore_writes = true; // acknowledges but does not store
        let mut d = device(fake);
        let writes = [profile::encode_sleep(10).unwrap(), profile::encode_debounce_press(4).unwrap()];
        let err = run(&mut d, &writes, &opts()).unwrap_err();
        assert!(matches!(err, Error::Verify(_)));
        assert_eq!(err.exit_code(), 3);
        // stopped after the first field: one A5 only
        assert_eq!(a5_count(d.transport_mut()), 1);
    }

    #[test]
    fn rejected_write_is_an_error() {
        let mut fake = Fake::new();
        fake.reject_writes = true;
        let mut d = device(fake);
        let err = run(&mut d, &[profile::encode_sleep(10).unwrap()], &opts()).unwrap_err();
        assert!(matches!(err, Error::Rejected(_)));
    }

    #[test]
    fn dry_run_sends_no_write() {
        let mut d = device(Fake::new());
        let mut o = opts();
        o.dry_run = true;
        o.backup = Some(BackupPlan {
            path: std::env::temp_dir().join("rvt-must-not-exist.txt"),
            created: 1,
            mouse_pid: None,
            firmware: None,
        });
        let writes = [profile::encode_polling(8000).unwrap(), profile::encode_polling(4000).unwrap()];
        let r = run(&mut d, &writes, &o).unwrap();
        assert_eq!(a5_count(d.transport_mut()), 0);
        assert_eq!(r.results[0].outcome, FieldOutcome::Unchanged);
        match &r.results[1].outcome {
            FieldOutcome::WouldWrite(frame) => {
                assert_eq!(frame[..8], [0xA5, 0xA5, 0x01, 0x80, 0x08, 0x00, 0x00, 0x82]);
            }
            other => panic!("unexpected {other:?}"),
        }
        assert_eq!(d.transport_mut().mem[0x600 + 640], 0x81);
        assert_eq!(r.commit, CommitOutcome::Skipped);
        assert!(r.backup_path.is_none());
        assert!(!std::env::temp_dir().join("rvt-must-not-exist.txt").exists());
    }

    #[test]
    fn commit_wait_times_out_with_a_warning() {
        let mut fake = Fake::new();
        fake.commit_after = None; // the firmware never saves
        let mut d = device(fake);
        let r = run(&mut d, &[profile::encode_sleep(10).unwrap()], &opts()).unwrap();
        match r.commit {
            CommitOutcome::TimedOut { expected, last_seen } => {
                assert_eq!(expected, 0x37C47 - 40);
                assert_eq!(last_seen, Some(0x37C47));
            }
            other => panic!("unexpected {other:?}"),
        }
        // the write itself went through
        assert_eq!(d.transport_mut().mem[0x600 + 706], 10);
    }

    #[test]
    fn no_wait_skips_the_commit_wait() {
        let mut d = device(Fake::new());
        let mut o = opts();
        o.no_wait = true;
        let before = {
            let r = run(&mut d, &[profile::encode_sleep(10).unwrap()], &o).unwrap();
            assert_eq!(r.commit, CommitOutcome::Skipped);
            d.transport_mut().log.len()
        };
        // field read, whole-profile read (checksum baseline), write, read back: nothing after
        assert_eq!(before, 1 + 64 + 1 + 1);
    }

    #[test]
    fn backup_is_saved_before_the_first_write() {
        let dir = std::env::temp_dir().join(format!("rvt-device-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mut d = device(Fake::new());
        d.transport_mut().commit_after = Some(2);
        let mut o = opts();
        o.backup = Some(BackupPlan {
            path: dir.join("profile0-5.txt"),
            created: 5,
            mouse_pid: Some(0x4616),
            firmware: Some("1.45".into()),
        });
        let mut saved = None;
        let r = d
            .apply(&[profile::encode_sleep(10).unwrap()], &o, &mut |e| {
                if let Event::BackupSaved(p) = e {
                    saved = Some(p.to_path_buf());
                }
            })
            .unwrap();
        let path = r.backup_path.unwrap();
        assert_eq!(saved.as_deref(), Some(path.as_path()));
        let b = backup::load(&path).unwrap();
        assert_eq!(b.block, FIXTURE, "backup holds the state before the write");
        assert_eq!(b.created, 5);
        assert_eq!(b.mouse_pid, Some(0x4616));
        // and it is the first thing after the field read
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn no_backup_when_nothing_changes() {
        let dir = std::env::temp_dir().join(format!("rvt-device-test2-{}", std::process::id()));
        let mut d = device(Fake::new());
        let mut o = opts();
        o.backup = Some(BackupPlan {
            path: dir.join("x.txt"),
            created: 1,
            mouse_pid: None,
            firmware: None,
        });
        let r = run(&mut d, &[profile::encode_polling(8000).unwrap()], &o).unwrap();
        assert!(r.backup_path.is_none());
        assert!(!dir.exists());
    }

    #[test]
    fn refuses_fields_outside_the_allowlist() {
        let mut d = device(Fake::new());
        for bad in [
            FieldWrite::new(28, vec![1, 0, 1, 0]),      // slot 7: a button this mouse lacks
            FieldWrite::new(56, vec![1, 0, 1, 0]),      // slot 14
            FieldWrite::new(0, vec![1, 0]),             // half a button slot
            FieldWrite::new(1004, b"HACK".to_vec()),    // name
            FieldWrite::new(1020, vec![0, 0, 0, 0]),    // checksum
            FieldWrite::new(640, vec![1, 2]),           // spans a gap
            FieldWrite::new(640, vec![]),               // empty
        ] {
            let err = run(&mut d, &[bad], &opts()).unwrap_err();
            assert!(matches!(err, Error::Invalid(_)));
        }
        assert!(d.transport_mut().log.is_empty(), "nothing may reach the device");
    }

    #[test]
    fn full_restore_flow_matches_decode() {
        // end-to-end through the pure layers: plan, apply, decode what the device holds
        let mut d = device(Fake::new());
        d.transport_mut().commit_after = Some(2);
        let block = d.read_profile(0).unwrap();
        let current = Profile::decode(&block).unwrap();
        let settings: Vec<_> = ["polling=1000", "sensor-mode=competitive", "dpi-stages=3", "ripple=off"]
            .iter()
            .map(|s| crate::settings::parse_setting(s).unwrap())
            .collect();
        let plan = crate::settings::plan(&current, &settings).unwrap();
        let r = run(&mut d, &plan.writes, &opts()).unwrap();
        assert!(matches!(r.commit, CommitOutcome::Reached { .. }));
        let after = Profile::decode(&d.read_profile(0).unwrap()).unwrap();
        assert_eq!(after.polling_hz, Some(1000));
        assert_eq!(after.sensor_modes[3], 4);
        assert_eq!(after.stages_enabled, 3);
        assert_eq!(after.active_stage, 2);
        assert!(after.angle_snapping && !after.ripple);
        assert!(after.checksum_ok());
    }

    // ---- commit wait: baseline and net-zero runs ----

    /// The fixture with `edit` applied and its checksum field made right again.
    fn block_with(edit: impl Fn(&mut Vec<u8>)) -> Vec<u8> {
        let mut b = FIXTURE.to_vec();
        edit(&mut b);
        let sum = profile::checksum(&b);
        b[1020..1024].copy_from_slice(&sum.to_le_bytes());
        b
    }

    fn frames_after_last_readback(f: &Fake) -> usize {
        let last_write = f.log.iter().rposition(|fr| fr[1] == protocol::OP_WRITE).unwrap();
        // the read-back of the write itself is the next frame; everything after it is the wait
        f.log.len() - last_write - 2
    }

    #[test]
    fn net_zero_run_is_not_reported_as_saved() {
        // 2 -> 4 (+2) and 8 -> 6 (-2): the byte sum does not change
        let mut d = device(Fake::new());
        d.transport_mut().commit_after = Some(2);
        let writes = [profile::encode_debounce_press(4).unwrap(), profile::encode_debounce_release(6).unwrap()];
        let mut waited = false;
        let r = d
            .apply(&writes, &opts(), &mut |e| waited |= matches!(e, Event::WaitingForCommit))
            .unwrap();
        assert_eq!(r.commit, CommitOutcome::Unconfirmable { checksum: 0x37C47 });
        assert!(!waited, "no wait that could only match at once");
        assert_eq!(frames_after_last_readback(d.transport_mut()), 0);
        // both writes did go through
        assert_eq!(d.transport_mut().mem[0x600 + 704], 4);
        assert_eq!(d.transport_mut().mem[0x600 + 705], 6);
    }

    #[test]
    fn swapping_two_dpi_stages_is_unconfirmable() {
        // dpi-list=800,400,1200,... swaps stages 1 and 2: same byte sum
        let mut d = device(Fake::new());
        let current = Profile::decode(&d.read_profile(0).unwrap()).unwrap();
        let s = crate::settings::parse_setting("dpi-list=800,400,1200,1600,3200,6400,30000").unwrap();
        let plan = crate::settings::plan(&current, &[s]).unwrap();
        let r = run(&mut d, &plan.writes, &opts()).unwrap();
        assert_eq!(r.commit, CommitOutcome::Unconfirmable { checksum: 0x37C47 });
        assert_eq!(d.transport_mut().mem[0x600 + 648..0x600 + 652], [0x20, 0x03, 0x90, 0x01]);
    }

    #[test]
    fn same_field_written_back_to_its_old_value_is_unconfirmable() {
        let mut d = device(Fake::new());
        let writes = [profile::encode_sleep(10).unwrap(), profile::encode_sleep(50).unwrap()];
        let r = run(&mut d, &writes, &opts()).unwrap();
        assert_eq!(r.commit, CommitOutcome::Unconfirmable { checksum: 0x37C47 });
    }

    #[test]
    fn a_pending_earlier_change_does_not_make_the_commit_unreachable() {
        // An earlier run changed sleep 50 -> 10 and the firmware has not saved yet:
        // the stored checksum is stale (still 0x37C47), the block sums to 40 less.
        let mut fake = Fake::new();
        fake.mem[0x600 + 706] = 10;
        fake.commit_after = Some(2);
        let mut d = device(fake);
        let r = run(&mut d, &[profile::encode_glass(true)], &opts()).unwrap();
        let expected = 0x37C47 - 40 + 1;
        assert_eq!(r.commit, CommitOutcome::Reached { expected });
        // what the firmware stored really is the sum of the whole block
        assert_eq!(profile::checksum(&d.read_profile(0).unwrap()), expected);
    }

    #[test]
    fn pending_change_and_a_net_zero_run_still_waits_for_the_save() {
        // stale stored checksum, and a run whose own changes cancel: expected is the
        // computed sum, which differs from the stale stored value, so the wait is real
        let mut fake = Fake::new();
        fake.mem[0x600 + 706] = 10;
        fake.commit_after = Some(2);
        let mut d = device(fake);
        let writes = [profile::encode_debounce_press(4).unwrap(), profile::encode_debounce_release(6).unwrap()];
        let r = run(&mut d, &writes, &opts()).unwrap();
        assert_eq!(r.commit, CommitOutcome::Reached { expected: 0x37C47 - 40 });
    }

    // ---- other profiles and the wired link ----

    #[test]
    fn profile_3_is_addressed_everywhere() {
        let dir = std::env::temp_dir().join(format!("rvt-device-test3-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let slot3 = block_with(|b| b[640] = 0x01); // 1000 Hz
        let mut fake = Fake::new();
        fake.put_profile(3, &slot3);
        fake.commit_after = Some(2);
        let mut d = device(fake);

        assert_eq!(d.read_profile(3).unwrap(), slot3);
        assert_eq!(d.read_profile(0).unwrap(), FIXTURE);
        d.transport_mut().log.clear();

        let mut o = opts();
        o.profile = 3;
        o.backup = Some(BackupPlan {
            path: dir.join("profile3-9.txt"),
            created: 9,
            mouse_pid: None,
            firmware: None,
        });
        let writes = [profile::encode_sleep(10).unwrap(), profile::encode_polling(500).unwrap()];
        let r = run(&mut d, &writes, &o).unwrap();

        let base = 0x600 + 3 * 0x400;
        let f = d.transport_mut();
        // every A5 lands in profile 3 at the field's offset
        let a5: Vec<u32> = f
            .log
            .iter()
            .filter(|fr| fr[1] == protocol::OP_WRITE)
            .map(|fr| u32::from_le_bytes([fr[3], fr[4], fr[5], fr[6]]))
            .collect();
        assert_eq!(a5, vec![base as u32 + 706, base as u32 + 640]);
        // no frame of this run touches profile 0 or anything outside profile 3
        for fr in &f.log {
            let addr = u32::from_le_bytes([fr[3], fr[4], fr[5], fr[6]]) as usize;
            assert!((base..base + 1024).contains(&addr), "frame at {addr:#06x} is outside profile 3");
        }
        assert_eq!(f.mem[base + 706], 10);
        assert_eq!(f.mem[base + 640], 0x02);
        assert_eq!(f.mem[0x600 + 706], 50, "profile 0 untouched");
        assert_eq!(f.mem[0x600 + 640], 0x81, "profile 0 untouched");
        // the checksum that was waited for is the one at the end of profile 3
        let last = f.log.last().unwrap();
        assert_eq!(u32::from_le_bytes([last[3], last[4], last[5], last[6]]) as usize, base + 1020);
        let expected = profile::checksum(&slot3) - 40 + 0x02 - 0x01;
        assert_eq!(r.commit, CommitOutcome::Reached { expected });
        // the backup is of profile 3, as it was before the first write
        let b = backup::load(&r.backup_path.unwrap()).unwrap();
        assert_eq!(b.profile, 3);
        assert_eq!(b.block, slot3);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn every_profile_is_reachable_and_an_eighth_is_not() {
        let mut fake = Fake::new();
        for n in 0..8u8 {
            fake.put_profile(n, &block_with(|b| b[1004] = b'0' + n));
        }
        let mut d = device(fake);
        for n in 0..8u8 {
            let p = Profile::decode(&d.read_profile(n).unwrap()).unwrap();
            assert_eq!(p.name, format!("{n}FG1"), "profile {n}");
            assert!(p.checksum_ok());
            assert_eq!(d.read_checksum(n).unwrap(), p.stored_checksum);
        }
        assert!(matches!(d.read_profile(8), Err(Error::Usage(_))));
        let mut o = opts();
        o.profile = 8;
        let before = d.transport_mut().log.len();
        let err = run(&mut d, &[profile::encode_sleep(10).unwrap()], &o).unwrap_err();
        assert!(matches!(err, Error::Usage(_)));
        assert_eq!(d.transport_mut().log.len(), before, "nothing sent for profile 8");
    }

    #[test]
    fn wired_link_skips_the_receiver_and_uses_the_cable_byte() {
        let mut d = Device::new(Fake::wired(), Link::Wired);
        d.commit_interval = Duration::from_millis(1);
        d.commit_timeout = Duration::from_millis(60);
        d.transport_mut().commit_after = Some(2);
        let i = d.info().unwrap();
        assert_eq!(i.link, Link::Wired);
        assert!(i.receiver.is_none());
        assert_eq!(i.mouse_pid, 0x4616);
        let ops: Vec<u8> = d.transport_mut().log.iter().map(protocol::opcode).collect();
        assert_eq!(ops, vec![0xA3, 0xA7], "no B0 query on a cable");

        let r = d.apply(&[profile::encode_sleep(10).unwrap()], &opts(), &mut |_| {}).unwrap();
        assert!(matches!(r.commit, CommitOutcome::Reached { .. }));
        let f = d.transport_mut();
        assert!(f.log.iter().all(|fr| fr[0] == 0xFF), "every frame carries the cable link byte");
        let w = f.log.iter().find(|fr| fr[1] == 0xA5).unwrap();
        assert_eq!(w[..8], [0xFF, 0xA5, 0x01, 0xC2, 0x08, 0x00, 0x00, 0x0A]);
    }

    #[test]
    fn every_exchange_got_a_busy_first() {
        let mut d = device(Fake::new());
        d.read_profile(0).unwrap();
        let f = d.transport_mut();
        assert_eq!(f.exchanges, 64);
        assert_eq!(f.busy_replies, f.exchanges);
    }
}
