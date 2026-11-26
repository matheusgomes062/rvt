//! Macros over a `Device`: list, read, save and delete, with the sequence of
//! PROTOCOL.md 6.2 and the read-back-and-retry the first save on the real mouse made
//! necessary. Macro numbers here are 0-based indexes; messages say `index + 1`.

use crate::buttons::{Action, WRITABLE_SLOTS};
use crate::device::Device;
use crate::error::Error;
use crate::macros::{self, Macro, MacroState};
use crate::profile;
use crate::transport::Transport;

/// How often a save is tried in all.
pub const SAVE_ATTEMPTS: u32 = 3;

/// What one macro slot holds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MacroEntry {
    /// No macro (the factory state, or deleted).
    Empty,
    Macro(Macro),
    /// A name, but a body that cannot be read as a macro.
    Damaged { name: String, why: String },
}

/// A button that points at a macro.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ButtonRef {
    /// 0-based profile index.
    pub profile: u8,
    pub profile_name: String,
    pub slot: usize,
}

impl ButtonRef {
    pub fn describe(&self) -> String {
        format!(
            "profile {} \"{}\" button {}",
            self.profile + 1,
            self.profile_name,
            crate::buttons::name_of_slot(self.slot).unwrap_or("?")
        )
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SaveReport {
    /// Which attempt of 3 stuck (1 when the first one did).
    pub attempt: u32,
    /// Bytes written, header included.
    pub body_len: usize,
    /// The name was longer than 16 bytes and was cut at a character boundary.
    pub name_was_cut: bool,
}

/// What went wrong in one attempt.
enum Problem {
    /// The attempt did not hold; try again after a pause.
    Retry(String),
    Fatal(Error),
}

fn human(n: usize) -> usize {
    n + 1
}

fn check_number(n: usize) -> Result<(), Error> {
    if n >= macros::COUNT {
        return Err(Error::Usage(format!("macro {} invalid: use 1 to {}", human(n), macros::COUNT)));
    }
    Ok(())
}

impl<T: Transport> Device<T> {
    /// The 16 name bytes of macro `n`.
    pub fn read_macro_name_bytes(&mut self, n: usize) -> Result<[u8; macros::NAME_LEN], Error> {
        check_number(n)?;
        let v = self.read_mem(macros::name_addr(n), macros::NAME_LEN)?;
        let mut out = [0u8; macros::NAME_LEN];
        out.copy_from_slice(&v);
        Ok(out)
    }

    fn read_body_len(&mut self, n: usize) -> Result<usize, Error> {
        let h = self.read_mem(macros::body_addr(n), macros::HEADER_LEN)?;
        Ok(usize::from(u16::from_le_bytes([h[0], h[1]])))
    }

    /// Whether a button can use macro `n`: it needs a name, a body and at least one
    /// event. Reads the name and the 4-byte header only.
    pub fn macro_state(&mut self, n: usize) -> Result<MacroState, Error> {
        if !macros::name_exists(&self.read_macro_name_bytes(n)?) {
            return Ok(MacroState::Missing);
        }
        let len = self.read_body_len(n)?;
        Ok(match len {
            l if !(macros::HEADER_LEN..=macros::BODY_SPACE).contains(&l) => MacroState::Missing,
            // the smallest event takes 3 bytes
            l if l < macros::HEADER_LEN + 3 => MacroState::Empty,
            _ => MacroState::Ready,
        })
    }

    /// Read macro `n`: its name and its whole body, in reads of up to 24 bytes.
    pub fn read_macro(&mut self, n: usize) -> Result<MacroEntry, Error> {
        let name_bytes = self.read_macro_name_bytes(n)?;
        if !macros::name_exists(&name_bytes) {
            return Ok(MacroEntry::Empty);
        }
        let name = macros::decode_name(&name_bytes);
        let len = self.read_body_len(n)?;
        if !(macros::HEADER_LEN..=macros::BODY_SPACE).contains(&len) {
            return Ok(MacroEntry::Damaged {
                name,
                why: format!("its body header says {len} bytes, which is not a macro"),
            });
        }
        let mut body = Vec::with_capacity(len);
        self.read_mem_chunked(macros::body_addr(n), len, macros::CHUNK, &mut body)?;
        Ok(match Macro::decode(&name, &body) {
            Ok(m) => MacroEntry::Macro(m),
            Err(e) => MacroEntry::Damaged { name, why: e.to_string() },
        })
    }

    /// All 12 slots.
    pub fn list_macros(&mut self) -> Result<Vec<MacroEntry>, Error> {
        (0..macros::COUNT).map(|n| self.read_macro(n)).collect()
    }

    /// The buttons of every existing profile that point at macro `n`.
    pub fn macro_users(&mut self, n: usize) -> Result<Vec<ButtonRef>, Error> {
        check_number(n)?;
        let mut users = Vec::new();
        for p in 0..profile::COUNT {
            let name = self.read_name_bytes(p)?;
            if !profile::name_exists(&name) {
                continue;
            }
            let slots = self.read_mem(profile::base(p), 4 * profile::BUTTON_SLOTS)?;
            for &s in &WRITABLE_SLOTS {
                let b = [slots[4 * s], slots[4 * s + 1], slots[4 * s + 2], slots[4 * s + 3]];
                if Action::decode(b) == Action::Macro(n as u8) {
                    users.push(ButtonRef { profile: p, profile_name: profile::decode_name(&name), slot: s });
                }
            }
        }
        Ok(users)
    }

    /// Save `m` into slot `n`: body in chunks of at most 24 bytes in ascending order, a
    /// zero-length write at body address plus 1 and 200 ms, the name, a zero-length write at the name
    /// address plus 1 and 200 ms; then 4 s later read body and name back, and when they differ
    /// (or the read is refused) wait 2 s and run the whole save again, three attempts
    /// in all.
    pub fn save_macro(&mut self, n: usize, m: &Macro, say: &mut dyn FnMut(&str)) -> Result<SaveReport, Error> {
        check_number(n)?;
        let body = m.encode()?;
        let name = profile::encode_name(&m.name)?;
        self.refuse_empty_macro_in_use(n, m)?;
        let repair = format!(
            "macro {0} may now hold a partly written body; save it again (rvt macro save {0} FILE) to repair it, or remove it (rvt macro delete {0})",
            human(n)
        );
        let attempt = self.save_with_retries(n, &body, &name.bytes, NameCheck::Exact, &repair, say)?;
        Ok(SaveReport { attempt, body_len: body.len(), name_was_cut: name.cut })
    }

    /// A macro without events cannot be used by a button, and `set` refuses to point a
    /// button at one. So saving one over a macro that a button of any existing profile
    /// uses is refused, with those buttons listed, before anything is written.
    pub fn refuse_empty_macro_in_use(&mut self, n: usize, m: &Macro) -> Result<(), Error> {
        if !m.events.is_empty() {
            return Ok(());
        }
        let users = self.macro_users(n)?;
        if users.is_empty() {
            return Ok(());
        }
        let list: Vec<String> = users.iter().map(ButtonRef::describe).collect();
        Err(Error::Invalid(format!(
            "macro {0} is used by {1}, and a macro without events cannot be used by a button; \
             give those buttons another function first (rvt set button.NAME=default), or save the macro with at least one event",
            human(n),
            list.join(", ")
        )))
    }

    /// Delete macro `n`: the same sequence with the empty body `04 00 01 00` and a name
    /// of 16 zero bytes. Refused while a button of any existing profile points at it.
    pub fn delete_macro(&mut self, n: usize, say: &mut dyn FnMut(&str)) -> Result<SaveReport, Error> {
        check_number(n)?;
        if !macros::name_exists(&self.read_macro_name_bytes(n)?) {
            return Err(Error::Invalid(format!("macro {} does not exist", human(n))));
        }
        let users = self.macro_users(n)?;
        if !users.is_empty() {
            let list: Vec<String> = users.iter().map(ButtonRef::describe).collect();
            return Err(Error::Invalid(format!(
                "macro {} is used by {}; give those buttons another function first (rvt set button.NAME=default), then delete the macro",
                human(n),
                list.join(", ")
            )));
        }
        let body = Macro::empty("").encode()?;
        let repair = format!(
            "macro {0} may now hold a partly written body; run 'rvt macro delete {0}' again to finish the delete",
            human(n)
        );
        let attempt = self.save_with_retries(
            n,
            &body,
            &[0u8; macros::NAME_LEN],
            NameCheck::FirstByteZero,
            &repair,
            say,
        )?;
        Ok(SaveReport { attempt, body_len: body.len(), name_was_cut: false })
    }

    /// Run the sequence up to `SAVE_ATTEMPTS` times. A write that is refused or gets no
    /// answer, and a read-back that differs or is refused, all count as "did not hold":
    /// wait and run the whole sequence again. Once a write has been sent the slot may
    /// hold a partial body, so every failure from then on says so and names `repair`.
    fn save_with_retries(
        &mut self,
        n: usize,
        body: &[u8],
        name: &[u8; macros::NAME_LEN],
        check: NameCheck,
        repair: &str,
        say: &mut dyn FnMut(&str),
    ) -> Result<u32, Error> {
        let mut last = String::new();
        for attempt in 1..=SAVE_ATTEMPTS {
            if attempt > 1 {
                say(&format!("did not hold ({last}); waiting 2 s and running the whole save again (attempt {attempt} of {SAVE_ATTEMPTS})"));
                let p = self.pauses.macro_retry;
                self.pause(p);
            }
            match self.save_once(n, body, name, check, say) {
                Ok(()) => return Ok(attempt),
                Err(Problem::Retry(why)) => last = why,
                // The first write is sent before anything can fail, so the slot may
                // hold a partial body whatever the error is.
                Err(Problem::Fatal(e)) => return Err(e.context(repair)),
            }
        }
        Err(Error::Verify(format!(
            "macro {} did not stay in the mouse after {SAVE_ATTEMPTS} attempts: {last}; {repair}",
            human(n)
        )))
    }

    fn save_once(
        &mut self,
        n: usize,
        body: &[u8],
        name: &[u8; macros::NAME_LEN],
        check: NameCheck,
        say: &mut dyn FnMut(&str),
    ) -> Result<(), Problem> {
        // A refusal and a missing answer (no reply, or still busy) are alike: the write
        // may not have arrived, so the whole save is run again after a pause.
        let fatal_unless_refused = |e: Error| match e {
            Error::Rejected(m) => Problem::Retry(format!("a write was refused: {m}")),
            Error::NoReply(m) => Problem::Retry(format!("a write got no answer: {m}")),
            other => Problem::Fatal(other),
        };
        let base = macros::body_addr(n);
        for (addr, chunk) in macros::chunks(base, body) {
            self.write_at(addr, chunk, "write of a macro body chunk").map_err(fatal_unless_refused)?;
        }
        self.write_at(base + 1, &[], "activation of the macro body").map_err(fatal_unless_refused)?;
        let a = self.pauses.activation;
        self.pause(a);
        let name_addr = macros::name_addr(n);
        self.write_at(name_addr, name, "write of the macro name").map_err(fatal_unless_refused)?;
        self.write_at(name_addr + 1, &[], "activation of the macro name").map_err(fatal_unless_refused)?;
        self.pause(a);

        let settle = self.pauses.macro_settle;
        say(&format!("macro {} written; waiting {} s before reading it back...", human(n), settle.as_secs_f64()));
        self.pause(settle);

        // Read back. A refused or unanswered read counts as "did not hold".
        let read_problem = |e: Error| match e {
            Error::Rejected(_) | Error::NoReply(_) => Problem::Retry(format!("the read-back was refused ({e})")),
            other => Problem::Fatal(other),
        };
        let mut got = Vec::with_capacity(body.len());
        self.read_mem_chunked(base, body.len(), macros::CHUNK, &mut got).map_err(read_problem)?;
        let got_name = self.read_mem(name_addr, macros::NAME_LEN).map_err(read_problem)?;
        if got != body {
            return Err(Problem::Retry("the body read back differs from the one written".to_string()));
        }
        let name_ok = match check {
            NameCheck::Exact => got_name == name,
            NameCheck::FirstByteZero => got_name[0] == 0x00,
        };
        if !name_ok {
            return Err(Problem::Retry("the name read back differs from the one written".to_string()));
        }
        Ok(())
    }
}

/// How the name is judged after a save. A deleted macro has a name of zero bytes; as
/// with profile names only the first byte is required to read 00.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum NameCheck {
    Exact,
    FirstByteZero,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::buttons::WheelDir;
    use crate::device::Pauses;
    use crate::fake::Fake;
    use crate::macros::{Event, PlayMode};
    use crate::protocol::{self, Link};
    use std::time::Duration;

    const ACT: Duration = Duration::from_millis(3);
    const SETTLE: Duration = Duration::from_millis(5);
    const RETRY: Duration = Duration::from_millis(7);

    fn dev() -> Device<Fake> {
        let mut d = Device::new(Fake::new(), Link::Wireless);
        d.commit_interval = Duration::from_millis(1);
        d.commit_timeout = Duration::from_millis(50);
        d.pauses = Pauses { activation: ACT, macro_settle: SETTLE, macro_retry: RETRY, ..Pauses::NONE };
        d.record_pauses = true;
        d
    }

    fn press_a() -> Macro {
        Macro {
            name: "Press A".into(),
            mode: PlayMode::Repeat(1),
            events: vec![Event::key(0x04, true, 50), Event::key(0x04, false, 0)],
        }
    }

    fn silent() -> impl FnMut(&str) {
        |_| {}
    }

    /// (opcode, length, address) of every frame of the log.
    fn trace(d: &Device<Fake>) -> Vec<(u8, usize, u32)> {
        d.transport
            .log
            .iter()
            .map(|f| (f[1], usize::from(f[2]), u32::from_le_bytes([f[3], f[4], f[5], f[6]])))
            .collect()
    }

    const W: u8 = protocol::OP_WRITE;
    const R: u8 = protocol::OP_READ;

    #[test]
    fn factory_state_is_twelve_empty_slots() {
        let mut d = dev();
        let l = d.list_macros().unwrap();
        assert_eq!(l.len(), 12);
        assert!(l.iter().all(|e| *e == MacroEntry::Empty));
        for n in 0..12 {
            assert_eq!(d.macro_state(n).unwrap(), MacroState::Missing);
        }
        assert!(d.read_macro(12).is_err());
    }

    #[test]
    fn the_save_sequence_in_exact_order() {
        let mut d = dev();
        let r = d.save_macro(2, &press_a(), &mut silent()).unwrap();
        assert_eq!(r, SaveReport { attempt: 1, body_len: 10, name_was_cut: false });
        assert_eq!(
            trace(&d),
            vec![
                (W, 10, 0x12000), // the body in one chunk
                (W, 0, 0x12001),  // zero length at body + 1 (then 200 ms)
                (W, 16, 0xFD20),  // the name
                (W, 0, 0xFD21),   // zero length at name + 1 (then 200 ms)
                (R, 10, 0x12000), // read back after the settle time
                (R, 16, 0xFD20),
            ]
        );
        // the first body frame is the documented one
        let f = &d.transport.log[0];
        assert_eq!(f[..17], [0xA5, 0xA5, 0x0A, 0x00, 0x20, 0x01, 0x00, 0x0A, 0x00, 0x01, 0x00, 0x65, 0x00, 0x04, 0x00, 0x00, 0x04]);
        assert_eq!(d.pause_log, vec![ACT, ACT, SETTLE], "200 ms after each activation, then the settle time");
        // and where they sit among the frames: the activation write comes first and the
        // 200 ms after it (2 frames in), then the name and its activation and 200 ms (4 frames
        // in), then the settle time, and only then the two reads
        assert_eq!(d.transport.pauses_at, vec![(2, ACT), (4, ACT), (4, SETTLE)]);
        // and what the mouse holds reads back as the macro
        match d.read_macro(2).unwrap() {
            MacroEntry::Macro(m) => assert_eq!(m, press_a()),
            other => panic!("{other:?}"),
        }
        assert_eq!(d.macro_state(2).unwrap(), MacroState::Ready);
        assert_eq!(d.transport.activations, vec![0x12001, 0xFD21]);
    }

    #[test]
    fn the_pauses_are_the_documented_ones() {
        assert_eq!(Pauses::VENDOR.activation, Duration::from_millis(200));
        assert_eq!(Pauses::VENDOR.macro_settle, Duration::from_secs(4));
        assert_eq!(Pauses::VENDOR.macro_retry, Duration::from_secs(2));
    }

    #[test]
    fn a_100_byte_body_goes_out_in_chunks_of_24_at_the_right_addresses() {
        let mut d = dev();
        let m = Macro {
            name: "Long".into(),
            mode: PlayMode::Toggle,
            events: (0..32).map(|i| Event::key(0x04 + (i % 20) as u8, i % 2 == 0, 5)).collect(),
        };
        assert_eq!(m.body_len(), 100);
        d.save_macro(0, &m, &mut silent()).unwrap();
        let writes: Vec<_> = trace(&d).into_iter().filter(|t| t.0 == W).collect();
        assert_eq!(
            writes,
            vec![
                (W, 24, 0x10000),
                (W, 24, 0x10018),
                (W, 24, 0x10030),
                (W, 24, 0x10048),
                (W, 4, 0x10060),
                (W, 0, 0x10001),
                (W, 16, 0xFD00),
                (W, 0, 0xFD01),
            ]
        );
        // reads of the body come in chunks of 24 as well
        let reads: Vec<_> = trace(&d).into_iter().filter(|t| t.0 == R).collect();
        assert_eq!(reads[0], (R, 24, 0x10000));
        assert_eq!(reads[4], (R, 4, 0x10060));
        assert_eq!(reads.last().unwrap(), &(R, 16, 0xFD00));
        // ascending order
        let addrs: Vec<u32> = writes[..5].iter().map(|t| t.2).collect();
        assert!(addrs.windows(2).all(|w| w[0] < w[1]));
    }

    #[test]
    fn a_vanished_save_is_saved_again_and_the_attempt_is_reported() {
        let mut d = dev();
        d.transport.macro_vanish = 1;
        let mut said = Vec::new();
        let r = d.save_macro(11, &press_a(), &mut |s| said.push(s.to_string())).unwrap();
        assert_eq!(r.attempt, 2);
        assert!(said.iter().any(|s| s.contains("attempt 2 of 3")), "{said:?}");
        let writes = trace(&d).into_iter().filter(|t| t.0 == W).count();
        assert_eq!(writes, 8, "the whole save ran twice");
        assert_eq!(d.pause_log, vec![ACT, ACT, SETTLE, RETRY, ACT, ACT, SETTLE]);
        // 4 write frames and 2 read frames per attempt; the retry pause sits between them
        assert_eq!(
            d.transport.pauses_at,
            vec![(2, ACT), (4, ACT), (4, SETTLE), (6, RETRY), (8, ACT), (10, ACT), (10, SETTLE)]
        );
        assert!(matches!(d.read_macro(11).unwrap(), MacroEntry::Macro(_)));
    }

    #[test]
    fn a_refused_read_after_a_vanished_save_also_retries() {
        let mut d = dev();
        d.transport.macro_vanish = 1;
        d.transport.refuse_reads_after_vanish = 1;
        let r = d.save_macro(0, &press_a(), &mut silent()).unwrap();
        assert_eq!(r.attempt, 2);
    }

    #[test]
    fn three_vanished_saves_are_a_failure() {
        let mut d = dev();
        d.transport.macro_vanish = 3;
        let e = d.save_macro(0, &press_a(), &mut silent()).unwrap_err();
        assert!(matches!(e, Error::Verify(_)), "{e}");
        assert!(e.to_string().contains("3 attempts"), "{e}");
        assert_eq!(trace(&d).iter().filter(|t| t.0 == W).count(), 12, "three whole saves, no fourth");
        assert_eq!(d.pause_log.iter().filter(|&&p| p == RETRY).count(), 2);
        assert_eq!(d.read_macro(0).unwrap(), MacroEntry::Empty, "nothing stayed");
    }

    fn long_macro() -> Macro {
        Macro {
            name: "Long".into(),
            mode: PlayMode::Toggle,
            events: (0..32).map(|i| Event::key(0x04 + (i % 20) as u8, i % 2 == 0, 5)).collect(),
        }
    }

    #[test]
    fn a_write_that_gets_no_answer_is_run_again_like_a_refusal() {
        let mut d = dev();
        // the second chunk of the first attempt (write 2) gets no answer
        d.transport.silent_writes = vec![2];
        let mut said = Vec::new();
        let r = d.save_macro(0, &long_macro(), &mut |s| said.push(s.to_string())).unwrap();
        assert_eq!(r.attempt, 2);
        assert!(said.iter().any(|s| s.contains("no answer") && s.contains("attempt 2 of 3")), "{said:?}");
        // the first attempt stopped after its second write; the second ran in full
        let writes: Vec<_> = trace(&d).into_iter().filter(|t| t.0 == W).collect();
        assert_eq!(writes.len(), 2 + 8);
        assert_eq!(&writes[..2], &[(W, 24, 0x10000), (W, 24, 0x10018)]);
        assert_eq!(&writes[2..4], &[(W, 24, 0x10000), (W, 24, 0x10018)]);
        assert_eq!(d.pause_log.iter().filter(|&&p| p == RETRY).count(), 1);
        match d.read_macro(0).unwrap() {
            MacroEntry::Macro(m) => assert_eq!(m, long_macro()),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn a_save_that_never_gets_an_answer_fails_after_three_attempts_and_says_the_slot_may_be_damaged() {
        let mut d = dev();
        d.transport.silent_writes = vec![1, 2, 3];
        let e = d.save_macro(2, &press_a(), &mut silent()).unwrap_err();
        assert!(matches!(e, Error::Verify(_)), "{e}");
        let text = e.to_string();
        assert!(text.contains("3 attempts"), "{text}");
        assert!(text.contains("macro 3 may now hold a partly written body"), "{text}");
        assert!(text.contains("rvt macro save 3 FILE") && text.contains("rvt macro delete 3"), "{text}");
        assert_eq!(trace(&d).iter().filter(|t| t.0 == W).count(), 3, "one write per attempt, no fourth attempt");
        assert_eq!(d.pause_log.iter().filter(|&&p| p == RETRY).count(), 2);
        // a delete that fails the same way names its own repair
        let mut d = dev();
        d.save_macro(4, &press_a(), &mut silent()).unwrap();
        let n = d.transport.write_count;
        d.transport.silent_writes = (n + 1..=n + 40).collect();
        let e = d.delete_macro(4, &mut silent()).unwrap_err().to_string();
        assert!(e.contains("macro 5 may now hold a partly written body") && e.contains("rvt macro delete 5"), "{e}");
    }

    #[test]
    fn any_other_failure_in_the_middle_of_a_save_also_says_the_slot_may_be_damaged() {
        struct Broken(u32);
        impl Transport for Broken {
            fn exchange(
                &mut self,
                _: &[u8; protocol::FRAME_LEN],
            ) -> Result<[u8; protocol::REPLY_LEN], Error> {
                self.0 += 1;
                let mut ok = [0u8; protocol::REPLY_LEN];
                ok[0] = 1;
                if self.0 == 1 {
                    Ok(ok)
                } else {
                    Err(Error::Io("the cable was pulled".into()))
                }
            }
            fn read_status(&mut self, _: Duration) -> Result<Option<Vec<u8>>, Error> {
                Ok(None)
            }
        }
        let mut d = Device::new(Broken(0), Link::Wireless);
        d.pauses = Pauses::NONE;
        let e = d.save_macro(0, &long_macro(), &mut silent()).unwrap_err();
        assert!(matches!(e, Error::Io(_)), "the kind of the error is kept: {e:?}");
        assert!(e.to_string().contains("may now hold a partly written body"), "{e}");
        assert!(e.to_string().contains("the cable was pulled"), "{e}");
    }

    #[test]
    fn an_empty_macro_over_one_that_a_button_uses_is_refused() {
        let mut d = dev();
        d.save_macro(2, &press_a(), &mut silent()).unwrap();
        // profile 1 forward -> macro 3, and an existing profile 4 bottom -> macro 3
        d.transport.mem[0x600 + 20..0x600 + 24].copy_from_slice(&[0x05, 0x00, 0x02, 0x00]);
        d.transport.name_profile(3, "Work");
        d.transport.mem[0x600 + 3 * 0x400 + 52..0x600 + 3 * 0x400 + 56].copy_from_slice(&[0x05, 0x00, 0x02, 0x00]);
        d.transport.log.clear();
        let empty = Macro::empty("Empty");
        let e = d.save_macro(2, &empty, &mut silent()).unwrap_err();
        let text = e.to_string();
        assert!(matches!(e, Error::Invalid(_)), "{e:?}");
        assert!(text.contains("profile 1 \"CFG1\" button forward"), "{text}");
        assert!(text.contains("profile 4 \"Work\" button bottom"), "{text}");
        assert!(text.contains("without events"), "{text}");
        assert!(trace(&d).iter().all(|t| t.0 != W), "nothing was written");
        assert!(matches!(d.read_macro(2).unwrap(), MacroEntry::Macro(m) if m == press_a()), "the macro is as it was");
        // a macro with events replaces it freely
        assert!(d.save_macro(2, &long_macro(), &mut silent()).is_ok());
        // an empty macro in a slot that no button uses is allowed
        assert!(d.save_macro(3, &empty, &mut silent()).is_ok());
        assert_eq!(d.macro_state(3).unwrap(), MacroState::Empty);
    }

    #[test]
    fn invalid_macros_and_names_send_nothing() {
        let mut d = dev();
        let mut too_long = press_a();
        too_long.events = vec![Event::key(4, true, 1); 1359];
        assert!(d.save_macro(0, &too_long, &mut silent()).is_err());
        let mut m = press_a();
        m.name = "".into();
        assert!(d.save_macro(0, &m, &mut silent()).is_err());
        m.name = "\nx".into();
        assert!(d.save_macro(0, &m, &mut silent()).is_err());
        m.name = "ok".into();
        m.mode = PlayMode::Repeat(0);
        assert!(d.save_macro(0, &m, &mut silent()).is_err());
        assert!(d.save_macro(12, &press_a(), &mut silent()).is_err());
        assert!(d.transport.log.is_empty());
    }

    #[test]
    fn a_long_name_is_cut_and_said() {
        let mut d = dev();
        let mut m = press_a();
        m.name = "ÀÉÎÕÜàéîõüÀÉÎÕÜ".into(); // 15 two-byte characters: 30 bytes
        let r = d.save_macro(0, &m, &mut silent()).unwrap();
        assert!(r.name_was_cut);
        match d.read_macro(0).unwrap() {
            MacroEntry::Macro(read) => assert_eq!(read.name, "ÀÉÎÕÜàéî"),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn delete_writes_the_empty_body_and_a_zero_name_in_the_same_sequence() {
        let mut d = dev();
        d.save_macro(4, &press_a(), &mut silent()).unwrap();
        d.transport.log.clear();
        d.pause_log.clear();
        d.transport.pauses_at.clear();
        d.transport.activations.clear();
        let r = d.delete_macro(4, &mut silent()).unwrap();
        assert_eq!(r.attempt, 1);
        let t = trace(&d);
        let writes: Vec<_> = t.iter().filter(|x| x.0 == W).cloned().collect();
        assert_eq!(
            writes,
            vec![(W, 4, 0x14000), (W, 0, 0x14001), (W, 16, 0xFD40), (W, 0, 0xFD41)]
        );
        let body = &d.transport.log.iter().find(|f| f[1] == W && f[2] == 4).unwrap()[7..11];
        assert_eq!(body, &[0x04, 0x00, 0x01, 0x00]);
        let name = &d.transport.log.iter().find(|f| f[1] == W && f[2] == 16).unwrap()[7..23];
        assert_eq!(name, &[0u8; 16]);
        // the read-back of the body and of the name come after all four writes
        let last_write = t.iter().rposition(|x| x.0 == W).unwrap();
        assert_eq!(&t[last_write + 1..], &[(R, 4, 0x14000), (R, 16, 0xFD40)]);
        assert_eq!(d.pause_log, vec![ACT, ACT, SETTLE]);
        // each 200 ms follows its zero-length write at once, the settle time follows the last
        let body_act = t.iter().position(|x| *x == (W, 0, 0x14001)).unwrap();
        let name_act = t.iter().position(|x| *x == (W, 0, 0xFD41)).unwrap();
        assert_eq!(
            d.transport.pauses_at,
            vec![(body_act + 1, ACT), (name_act + 1, ACT), (name_act + 1, SETTLE)]
        );
        assert!(body_act < name_act && name_act == last_write);
        assert_eq!(d.read_macro(4).unwrap(), MacroEntry::Empty);
        assert_eq!(d.macro_state(4).unwrap(), MacroState::Missing);
    }

    #[test]
    fn delete_of_a_slot_without_a_macro_is_refused() {
        let mut d = dev();
        let e = d.delete_macro(3, &mut silent()).unwrap_err();
        assert!(e.to_string().contains("macro 4 does not exist"), "{e}");
        assert!(trace(&d).iter().all(|t| t.0 != W));
    }

    #[test]
    fn delete_is_refused_while_a_button_of_any_existing_profile_points_at_it() {
        let mut d = dev();
        d.save_macro(2, &press_a(), &mut silent()).unwrap();
        // profile 1: forward -> macro 3; profile 4 (exists): bottom -> macro 3;
        // profile 6 does not exist (empty name) and does not count
        d.transport.mem[0x600 + 20..0x600 + 24].copy_from_slice(&[0x05, 0x00, 0x02, 0x00]);
        d.transport.name_profile(3, "Work");
        d.transport.mem[0x600 + 3 * 0x400 + 52..0x600 + 3 * 0x400 + 56].copy_from_slice(&[0x05, 0x00, 0x02, 0x00]);
        d.transport.mem[0x600 + 5 * 0x400 + 8..0x600 + 5 * 0x400 + 12].copy_from_slice(&[0x05, 0x00, 0x02, 0x00]);
        // another macro is pointed at by someone else and does not matter
        d.transport.mem[0x600 + 4..0x600 + 8].copy_from_slice(&[0x05, 0x00, 0x07, 0x00]);
        d.transport.log.clear();
        let e = d.delete_macro(2, &mut silent()).unwrap_err();
        let text = e.to_string();
        assert!(matches!(e, Error::Invalid(_)));
        assert!(text.contains("profile 1 \"CFG1\" button forward"), "{text}");
        assert!(text.contains("profile 4 \"Work\" button bottom"), "{text}");
        assert!(!text.contains("profile 6"), "{text}");
        assert!(!text.contains("button middle"), "{text}");
        assert!(trace(&d).iter().all(|t| t.0 != W), "nothing was written");
        assert!(matches!(d.read_macro(2).unwrap(), MacroEntry::Macro(_)));
        // once the buttons are changed it goes
        d.transport.mem[0x600 + 20..0x600 + 24].copy_from_slice(&[0x03, 0x00, 0x10, 0x00]);
        d.transport.mem[0x600 + 3 * 0x400 + 52..0x600 + 3 * 0x400 + 56].copy_from_slice(&[0x0A, 0, 0, 0]);
        assert!(d.delete_macro(2, &mut silent()).is_ok());
    }

    #[test]
    fn delete_that_vanishes_is_retried_too() {
        let mut d = dev();
        d.save_macro(1, &press_a(), &mut silent()).unwrap();
        d.transport.macro_vanish = 1;
        let r = d.delete_macro(1, &mut silent()).unwrap();
        assert_eq!(r.attempt, 2);
        assert_eq!(d.read_macro(1).unwrap(), MacroEntry::Empty);
    }

    #[test]
    fn states_of_a_macro_for_the_button_rule() {
        let mut d = dev();
        d.transport.put_macro(0, &[0x04, 0x00, 0x01, 0x00], "Empty one");
        d.transport.put_macro(1, &press_a().encode().unwrap(), "Ready");
        // a name with a body that is not a macro
        d.transport.put_macro(2, &[0xFF, 0xFF, 0xFF, 0xFF], "Broken");
        assert_eq!(d.macro_state(0).unwrap(), MacroState::Empty);
        assert_eq!(d.macro_state(1).unwrap(), MacroState::Ready);
        assert_eq!(d.macro_state(2).unwrap(), MacroState::Missing);
        assert_eq!(d.macro_state(3).unwrap(), MacroState::Missing);
        let l = d.list_macros().unwrap();
        assert!(matches!(&l[0], MacroEntry::Macro(m) if m.events.is_empty() && m.name == "Empty one"));
        assert!(matches!(&l[2], MacroEntry::Damaged { name, .. } if name == "Broken"));
        assert_eq!(l[3], MacroEntry::Empty);
    }

    #[test]
    fn a_macro_with_every_event_kind_reads_back_as_saved() {
        let mut d = dev();
        let m = Macro {
            name: "Everything".into(),
            mode: PlayMode::WhileHeld,
            events: vec![
                Event::key(0xE0, true, 1),
                Event::key(0x06, true, 2),
                Event::key(0x06, false, 0),
                Event::key(0xE0, false, 3),
                Event::button(0, true, 10),
                Event::button(0, false, 0),
                Event::wheel(WheelDir::Up, 4),
                Event::wheel(WheelDir::Right, 5),
                Event { what: macros::What::Move { x: -3, y: 4 }, down: false, wait_ms: 6 },
            ],
        };
        d.save_macro(7, &m, &mut silent()).unwrap();
        match d.read_macro(7).unwrap() {
            MacroEntry::Macro(read) => {
                assert_eq!(read, m);
                assert_eq!(Macro::from_text(&read.to_text()).unwrap(), read);
            }
            other => panic!("{other:?}"),
        }
    }
}
