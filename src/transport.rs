//! The seam between the device logic and the hardware.

use crate::error::Error;
use crate::macros;
use crate::profile;
use crate::protocol::{self, Reply, FRAME_LEN, REPLY_LEN};
use std::thread;
use std::time::{Duration, Instant};

pub trait Transport {
    /// Send one command and return the first reply that is neither Busy nor Pending.
    /// Waits 10 ms after the write, then asks every 5 ms, and gives up after 600 ms,
    /// returning the last buffer so the caller can tell Pending from Rejected.
    fn exchange(&mut self, payload: &[u8; FRAME_LEN]) -> Result<[u8; REPLY_LEN], Error>;

    /// Wait for one status report (16 bytes, report id first). `None` on timeout.
    fn read_status(&mut self, timeout: Duration) -> Result<Option<Vec<u8>>, Error>;

    /// The device logic is about to pause for `d` (only called when it records its
    /// pauses). The in-memory fake notes how many frames it had received by then, so a
    /// test can check where in the sequence a pause sits. Real transports ignore it.
    fn note_pause(&mut self, _d: Duration) {}
}

impl<T: Transport + ?Sized> Transport for Box<T> {
    fn exchange(&mut self, payload: &[u8; FRAME_LEN]) -> Result<[u8; REPLY_LEN], Error> {
        (**self).exchange(payload)
    }

    fn read_status(&mut self, timeout: Duration) -> Result<Option<Vec<u8>>, Error> {
        (**self).read_status(timeout)
    }

    fn note_pause(&mut self, d: Duration) {
        (**self).note_pause(d);
    }
}

/// Timing of one exchange.
#[derive(Clone, Copy, Debug)]
pub struct Timing {
    /// Wait after the write before the first look at the reply.
    pub first_delay: Duration,
    /// Time between further looks.
    pub poll_interval: Duration,
    /// Give up this long after the write.
    pub timeout: Duration,
}

impl Timing {
    /// What the vendor application does.
    pub const VENDOR: Timing = Timing {
        first_delay: Duration::from_millis(10),
        poll_interval: Duration::from_millis(5),
        timeout: Duration::from_millis(600),
    };
}

/// The polling loop shared by every transport: write once, then look at the reply
/// until it is neither Busy nor Pending or the timeout passes (the last buffer is
/// returned then).
pub fn exchange_loop<S, G>(
    timing: &Timing,
    payload: &[u8; FRAME_LEN],
    mut send: S,
    mut get: G,
) -> Result<[u8; REPLY_LEN], Error>
where
    S: FnMut(&[u8; FRAME_LEN]) -> Result<(), Error>,
    G: FnMut() -> Result<[u8; REPLY_LEN], Error>,
{
    send(payload)?;
    let start = Instant::now();
    thread::sleep(timing.first_delay);
    loop {
        let reply = get()?;
        match protocol::classify(&reply) {
            Reply::Busy | Reply::Pending => {}
            Reply::Ok | Reply::Rejected => return Ok(reply),
        }
        if start.elapsed() >= timing.timeout {
            return Ok(reply);
        }
        thread::sleep(timing.poll_interval);
    }
}

/// Last line of defence before a frame leaves the program. An explicit allowlist:
///
/// * to the mouse (link byte first): reads of up to 24 bytes, A3 information, A7, and
///   A5 writes only to these places (everything else is refused):
///   - the settings fields of profiles 0..7, and exactly 4 bytes at each of the ten
///     button slots (never slots 7, 8, 11, 12, 14, 15);
///   - the 16-byte name of a profile, and the zero-length write at its address;
///   - 0x010C, two equal bytes 0..7 (the active profile);
///   - 1..24 bytes inside the 4096 bytes of a macro body, the zero-length write at a
///     body address + 1, the 16-byte name of a macro, and the zero-length write at a
///     name address + 1;
/// * to the receiver (no link byte): B0, A7, A3 A4 (length up to 16, address below
///   0x100), A0 81, A1 8F with exactly four bytes, and A1 84.
///
/// Nothing else leaves the program: not the identity block, not a checksum, not AD
/// (factory reset), not the other A0 and A1 sub-commands.
pub fn validate_outgoing(frame: &[u8; FRAME_LEN]) -> Result<(), Error> {
    protocol::check_frame(frame).map_err(|why| Error::Protocol(format!("refusing to send frame: {why}")))?;
    if protocol::is_receiver_frame(frame) {
        return Ok(());
    }
    if frame[1] == protocol::OP_WRITE {
        let addr = u32::from_le_bytes([frame[3], frame[4], frame[5], frame[6]]);
        let len = usize::from(frame[2]);
        if !write_allowed(addr, &frame[7..7 + len]) {
            return Err(Error::Protocol(format!(
                "refusing to write {len} byte(s) at {addr:#06x}: not an allowlisted field"
            )));
        }
    }
    Ok(())
}

/// The A5 allowlist: may `data` (possibly empty) be written at `addr`?
fn write_allowed(addr: u32, data: &[u8]) -> bool {
    let len = data.len();
    // Settings fields and the ten button slots of every profile.
    if len > 0 && profile::writable_abs(addr, len) {
        return true;
    }
    // Profile names: the 16-byte write and the zero-length write at the address.
    if (0..profile::COUNT).any(|n| addr == profile::name_addr(n)) {
        return len == profile::NAME_LEN || len == 0;
    }
    // The active profile: two equal bytes 0..7.
    if addr == profile::ACTIVE_ADDR {
        return len == 2 && data[0] == data[1] && data[0] < profile::COUNT;
    }
    // Macro bodies.
    let bodies_end = macros::BODY_BASE + macros::BODY_STRIDE * macros::COUNT as u32;
    if (macros::BODY_BASE..bodies_end).contains(&addr) {
        let off = ((addr - macros::BODY_BASE) % macros::BODY_STRIDE) as usize;
        return match len {
            0 => off == 1,
            1..=macros::CHUNK => off + len <= macros::BODY_SPACE,
            _ => false,
        };
    }
    // Macro names.
    let names_end = macros::NAME_BASE + (macros::NAME_LEN * macros::COUNT) as u32;
    if (macros::NAME_BASE..names_end).contains(&addr) {
        let off = ((addr - macros::NAME_BASE) as usize) % macros::NAME_LEN;
        return match len {
            0 => off == 1,
            macros::NAME_LEN => off == 0,
            _ => false,
        };
    }
    false
}

pub fn hex(bytes: &[u8]) -> String {
    bytes
        .iter()
        .map(|b| format!("{b:02X}"))
        .collect::<Vec<_>>()
        .join(" ")
}

/// Wraps a transport and prints every frame sent and reply received, in hex, to stderr.
pub struct LoggingTransport<T: Transport> {
    inner: T,
}

impl<T: Transport> LoggingTransport<T> {
    pub fn new(inner: T) -> Self {
        LoggingTransport { inner }
    }
}

impl<T: Transport> Transport for LoggingTransport<T> {
    fn exchange(&mut self, payload: &[u8; FRAME_LEN]) -> Result<[u8; REPLY_LEN], Error> {
        eprintln!("-> {}", hex(payload));
        let result = self.inner.exchange(payload);
        match &result {
            Ok(reply) => eprintln!("<- {}", hex(reply)),
            Err(e) => eprintln!("<- error: {e}"),
        }
        result
    }

    fn read_status(&mut self, timeout: Duration) -> Result<Option<Vec<u8>>, Error> {
        let result = self.inner.read_status(timeout);
        match &result {
            Ok(Some(report)) => eprintln!("<- status {}", hex(report)),
            Ok(None) => eprintln!("<- status: none within {timeout:?}"),
            Err(e) => eprintln!("<- status error: {e}"),
        }
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::Link;

    const FAST: Timing = Timing {
        first_delay: Duration::ZERO,
        poll_interval: Duration::ZERO,
        timeout: Duration::from_millis(20),
    };

    fn reply(first: u8) -> [u8; REPLY_LEN] {
        let mut r = [0u8; REPLY_LEN];
        r[0] = first;
        r
    }

    #[test]
    fn loop_skips_busy_and_pending() {
        let frame = protocol::read_frame(Link::Wireless, 0x600, 16);
        let mut seq = vec![reply(2), reply(0), reply(1)].into_iter();
        let mut sent = 0;
        let r = exchange_loop(
            &FAST,
            &frame,
            |_| {
                sent += 1;
                Ok(())
            },
            || Ok(seq.next().unwrap()),
        )
        .unwrap();
        assert_eq!(r[0], 1);
        assert_eq!(sent, 1);
    }

    #[test]
    fn loop_returns_last_buffer_on_timeout() {
        let frame = protocol::read_frame(Link::Wireless, 0x600, 16);
        let r = exchange_loop(&FAST, &frame, |_| Ok(()), || Ok(reply(0))).unwrap();
        assert_eq!(protocol::classify(&r), Reply::Pending);
        let r = exchange_loop(&FAST, &frame, |_| Ok(()), || Ok(reply(2))).unwrap();
        assert_eq!(protocol::classify(&r), Reply::Busy);
    }

    #[test]
    fn loop_returns_rejection_at_once() {
        let frame = protocol::read_frame(Link::Wireless, 0x600, 16);
        let mut rej = reply(0);
        rej[1] = 0xA5;
        let mut calls = 0;
        let r = exchange_loop(
            &FAST,
            &frame,
            |_| Ok(()),
            || {
                calls += 1;
                Ok(rej)
            },
        )
        .unwrap();
        assert_eq!(protocol::classify(&r), Reply::Rejected);
        assert_eq!(calls, 1);
    }

    #[test]
    fn loop_propagates_errors() {
        let frame = protocol::read_frame(Link::Wireless, 0x600, 16);
        let r = exchange_loop(&FAST, &frame, |_| Err(Error::Io("x".into())), || Ok(reply(1)));
        assert!(matches!(r, Err(Error::Io(_))));
    }

    #[test]
    fn vendor_timing_is_10_ms_5_ms_600_ms() {
        let t = Timing::VENDOR;
        assert_eq!(t.first_delay, Duration::from_millis(10));
        assert_eq!(t.poll_interval, Duration::from_millis(5));
        assert_eq!(t.timeout, Duration::from_millis(600));
    }

    #[test]
    fn loop_waits_first_delay_then_poll_interval() {
        let timing = Timing {
            first_delay: Duration::from_millis(40),
            poll_interval: Duration::from_millis(25),
            timeout: Duration::from_secs(5),
        };
        let frame = protocol::read_frame(Link::Wireless, 0x600, 16);
        let mut sent_at = None;
        let mut looks: Vec<Instant> = Vec::new();
        let mut replies = vec![reply(2), reply(0), reply(1)].into_iter();
        let r = exchange_loop(
            &timing,
            &frame,
            |_| {
                sent_at = Some(Instant::now());
                Ok(())
            },
            || {
                looks.push(Instant::now());
                Ok(replies.next().unwrap())
            },
        )
        .unwrap();
        assert_eq!(r[0], 1);
        assert_eq!(looks.len(), 3);
        // sleeps never return early, so these lower bounds hold on any machine
        assert!(looks[0] - sent_at.unwrap() >= timing.first_delay, "first look came too early");
        for pair in looks.windows(2) {
            assert!(pair[1] - pair[0] >= timing.poll_interval, "looks came closer than the poll interval");
        }
    }

    #[test]
    fn loop_gives_up_after_the_timeout_not_before() {
        let timing = Timing {
            first_delay: Duration::ZERO,
            poll_interval: Duration::from_millis(10),
            timeout: Duration::from_millis(100),
        };
        let frame = protocol::read_frame(Link::Wireless, 0x600, 16);
        let start = Instant::now();
        let mut looks = 0;
        let r = exchange_loop(
            &timing,
            &frame,
            |_| Ok(()),
            || {
                looks += 1;
                Ok(reply(0))
            },
        )
        .unwrap();
        assert_eq!(protocol::classify(&r), Reply::Pending);
        assert!(start.elapsed() >= timing.timeout, "gave up before the timeout");
        // looks are at least one poll interval apart, so there cannot be more than this
        assert!((2..=100 / 10 + 2).contains(&looks), "{looks} looks");
    }

    #[test]
    fn outgoing_validation() {
        assert!(validate_outgoing(&protocol::read_frame(Link::Wireless, 0, 16)).is_ok());
        assert!(validate_outgoing(&protocol::info_frame(Link::Wired, 0)).is_ok());
        assert!(validate_outgoing(&protocol::receiver_frame(1)).is_ok());
        let ok = protocol::write_frame(Link::Wireless, profile::base(0) + 640, &[0x81]);
        assert!(validate_outgoing(&ok).is_ok());
        let identity = protocol::write_frame(Link::Wireless, 0x60, &[2]);
        assert!(validate_outgoing(&identity).is_err());
        let mut reset = protocol::read_frame(Link::Wireless, 0, 1);
        reset[1] = 0xAD;
        assert!(validate_outgoing(&reset).is_err());
    }

    fn w(addr: u32, data: &[u8]) -> Result<(), Error> {
        validate_outgoing(&protocol::write_frame(Link::Wireless, addr, data))
    }

    fn refused(r: Result<(), Error>, what: &str) {
        match r {
            Err(Error::Protocol(m)) => assert!(m.starts_with("refusing"), "{what}: {m}"),
            other => panic!("{what}: expected a refusal, got {other:?}"),
        }
    }

    #[test]
    fn guard_allows_button_slots_of_every_profile() {
        for n in 0..8u8 {
            for slot in [0u32, 1, 2, 3, 4, 5, 6, 9, 10, 13] {
                assert!(w(profile::base(n) + 4 * slot, &[3, 0, 1, 0]).is_ok(), "profile {n} slot {slot}");
            }
        }
    }

    #[test]
    fn guard_refuses_other_button_slots_and_partial_slot_writes() {
        for slot in [7u32, 8, 11, 12, 14, 15] {
            refused(w(profile::base(0) + 4 * slot, &[3, 0, 1, 0]), &format!("slot {slot}"));
        }
        refused(w(profile::base(0), &[3, 0, 1]), "3 bytes of a slot");
        refused(w(profile::base(0), &[3, 0, 1, 0, 0]), "5 bytes at a slot");
        refused(w(profile::base(0) + 1, &[3, 0, 1, 0]), "unaligned slot write");
        refused(w(profile::base(0), &[3, 0, 1, 0, 3, 0, 1, 0]), "two slots at once");
        refused(w(profile::base(8), &[3, 0, 1, 0]), "profile 8");
    }

    #[test]
    fn guard_names_of_profiles() {
        for n in 0..8u8 {
            assert!(w(profile::name_addr(n), &[b'A'; 16]).is_ok());
            assert!(w(profile::name_addr(n), &[]).is_ok(), "zero-length at the name address");
        }
        refused(w(profile::name_addr(0), b"short"), "5-byte name");
        refused(w(profile::name_addr(0), &[b'A'; 17]), "17-byte name");
        refused(w(profile::name_addr(0) + 1, &[b'A'; 16]), "name at a shifted address");
        refused(w(profile::name_addr(0) + 1, &[]), "zero-length at name + 1");
        refused(w(profile::name_addr(8), &[b'A'; 16]), "name of profile 8");
        refused(w(profile::base(0) + 1004, &[b'A'; 4]), "part of a name");
        refused(w(profile::base(0) + 1000, &[b'A'; 16]), "16 bytes over the name start");
    }

    #[test]
    fn guard_active_profile() {
        for n in 0..8u8 {
            assert!(w(0x010C, &[n, n]).is_ok());
        }
        refused(w(0x010C, &[1, 2]), "two different bytes");
        refused(w(0x010C, &[8, 8]), "profile 8");
        refused(w(0x010C, &[0xFF, 0xFF]), "profile FF");
        refused(w(0x010C, &[1]), "one byte");
        refused(w(0x010C, &[1, 1, 1]), "three bytes");
        refused(w(0x010D, &[1, 1]), "shifted by one");
        refused(w(0x0104, &[0, 0]), "the field before");
        refused(w(0x017C, &[0, 0, 0, 0]), "the checksum of that block");
        // the exact frame of section 5.1
        let f = protocol::write_frame(Link::Wireless, 0x010C, &[1, 1]);
        assert_eq!(&f[..9], &[0xA5, 0xA5, 0x02, 0x0C, 0x01, 0x00, 0x00, 0x01, 0x01]);
        assert!(validate_outgoing(&f).is_ok());
    }

    #[test]
    fn guard_macro_bodies() {
        for n in 0..12u32 {
            let base = 0x10000 + 0x1000 * n;
            assert!(w(base, &[0; 24]).is_ok(), "macro {n}");
            assert!(w(base, &[0; 1]).is_ok());
            assert!(w(base + 24 * 169, &[0; 24]).is_ok(), "inside the body");
            assert!(w(base + 4096 - 24, &[0; 24]).is_ok(), "last 24 bytes of the 4096");
            assert!(w(base + 1, &[]).is_ok(), "activation");
        }
        refused(w(0x10000 + 4096 - 23, &[0; 24]), "one byte beyond the body");
        refused(w(0x10000 + 4095, &[0; 2]), "two bytes at the last byte");
        let mut f25 = protocol::write_frame(Link::Wireless, 0x10000, &[0; 24]);
        f25[2] = 25;
        refused(validate_outgoing(&f25), "25 bytes");
        refused(w(0x10000, &[]), "zero-length at the body address itself");
        refused(w(0x10002, &[]), "zero-length at body + 2");
        refused(w(0x10000 + 0x1000 + 2, &[]), "zero-length at body + 2 of macro 2");
        refused(w(0x10000 + 12 * 0x1000, &[0; 4]), "macro 13");
        refused(w(0x10000 + 12 * 0x1000 + 1, &[]), "activation of macro 13");
        refused(w(0xFFFF, &[0; 4]), "just below the bodies");
        refused(w(0x20000, &[0; 4]), "the pressure macros");
    }

    #[test]
    fn guard_macro_names() {
        for n in 0..12u32 {
            let a = 0xFD00 + 16 * n;
            assert!(w(a, &[b'x'; 16]).is_ok(), "macro {n}");
            assert!(w(a + 1, &[]).is_ok(), "activation of the name {n}");
        }
        refused(w(0xFD00, &[b'x'; 15]), "15-byte macro name");
        refused(w(0xFD00, &[b'x'; 17]), "17-byte macro name");
        refused(w(0xFD00 + 1, &[b'x'; 16]), "macro name at +1");
        refused(w(0xFD00 + 8, &[b'x'; 16]), "macro name across two");
        refused(w(0xFD00, &[]), "zero-length at the name address itself");
        refused(w(0xFD00 + 2, &[]), "zero-length at name + 2");
        refused(w(0xFD00 + 16 * 12, &[b'x'; 16]), "macro name 13");
        refused(w(0xFD00 - 16, &[b'x'; 16]), "the 16 bytes before");
    }

    #[test]
    fn guard_refuses_the_identity_block_checksums_and_everything_else() {
        refused(w(0x0000, &[0; 4]), "vendor id");
        refused(w(0x0060, &[2]), "radio protocol setting");
        refused(w(0x0020, &[1, 2, 3, 4]), "radio address of the mouse");
        refused(w(0x00FC, &[0; 4]), "identity checksum");
        refused(w(0x0100, &[0; 4]), "second global block");
        refused(w(0x017C, &[0; 4]), "its checksum");
        refused(w(profile::checksum_addr(0), &[0; 4]), "profile checksum");
        refused(w(profile::base(3) + 1020, &[0; 4]), "profile 3 checksum");
        refused(w(profile::base(0) + 16 * 4, &[0; 4]), "just after the 16 slots");
        refused(w(0x0180, &[0; 4]), "unmapped");
        refused(w(0x2600, &[0; 4]), "after profile 7");
    }

    #[test]
    fn guard_refuses_dangerous_opcodes() {
        for link in [Link::Wireless, Link::Wired] {
            for op in [0xAD, 0xA0, 0xA1, 0xA2, 0xA6, 0xA8, 0xB0, 0xB1, 0xB2, 0xFF, 0x00, 0x01] {
                let mut f = protocol::read_frame(link, 0, 1);
                f[1] = op;
                refused(validate_outgoing(&f), &format!("opcode {op:02X} behind a link byte"));
            }
        }
        // factory reset AD 52 3D, with and without a link byte
        let mut f = [0u8; FRAME_LEN];
        f[..4].copy_from_slice(&[0xA5, 0xAD, 0x52, 0x3D]);
        refused(validate_outgoing(&f), "AD 52 3D behind a link byte");
        f[..4].copy_from_slice(&[0xAD, 0x52, 0x3D, 0x00]);
        refused(validate_outgoing(&f), "bare AD 52 3D");
        // other receiver sub-commands
        for (a, b) in [(0xA0, 0x00), (0xA0, 0x82), (0xA1, 0x82), (0xA1, 0x01), (0xA1, 0x00)] {
            let mut f = [0u8; FRAME_LEN];
            f[0] = a;
            f[1] = b;
            refused(validate_outgoing(&f), &format!("{a:02X} {b:02X}"));
        }
        // firmware update lives on another interface and has no frame here at all
        let mut f = [0u8; FRAME_LEN];
        f[0] = 0xA5;
        f[1] = 0xA6;
        refused(validate_outgoing(&f), "A5 A6");
    }

    #[test]
    fn guard_receiver_frames() {
        assert!(validate_outgoing(&protocol::receiver_mode_frame()).is_ok());
        assert!(validate_outgoing(&protocol::receiver_read_frame(0x20, 8)).is_ok());
        assert!(validate_outgoing(&protocol::receiver_read_frame(0, 16)).is_ok());
        assert!(validate_outgoing(&protocol::receiver_read_frame(0xFF, 1)).is_ok());
        assert!(validate_outgoing(&protocol::pair_enter_frame()).is_ok());
        assert!(validate_outgoing(&protocol::pair_address_frame([9, 8, 7, 6])).is_ok());
        assert!(validate_outgoing(&protocol::pair_exit_frame()).is_ok());
        // out of range
        let mut f = protocol::receiver_read_frame(0x20, 8);
        f[3..7].copy_from_slice(&0x100u32.to_le_bytes());
        refused(validate_outgoing(&f), "receiver address 0x100");
        let mut f = protocol::receiver_read_frame(0x20, 8);
        f[2] = 17;
        refused(validate_outgoing(&f), "receiver read of 17");
        // five address bytes
        let mut f = protocol::pair_address_frame([9, 8, 7, 6]);
        f[6] = 5;
        refused(validate_outgoing(&f), "A1 8F with five bytes");
    }

    #[test]
    fn guard_reads_up_to_24() {
        for len in 1..=24 {
            assert!(validate_outgoing(&protocol::read_frame(Link::Wireless, 0x10000, len)).is_ok());
        }
        let mut f = protocol::read_frame(Link::Wireless, 0, 16);
        f[2] = 25;
        refused(validate_outgoing(&f), "read of 25");
        f[2] = 0;
        refused(validate_outgoing(&f), "read of 0");
    }

    #[test]
    fn hex_format() {
        assert_eq!(hex(&[0xA5, 0x00, 0x1C]), "A5 00 1C");
    }
}
