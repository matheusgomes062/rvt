//! Profile management over a `Device`: list, switch, create, rename, delete.
//! See PROTOCOL.md section 5. Profile numbers here are 0-based indexes (0..=7);
//! messages for people say `index + 1`.

use crate::backup::{self, Backup};
use crate::buttons::{self, WRITABLE_SLOTS};
use crate::device::{BackupPlan, CommitOutcome, Device, Event, FieldOutcome, WriteOptions, WriteReport};
use crate::error::Error;
use crate::profile::{self, FieldWrite};
use crate::protocol;
use crate::settings;
use crate::status;
use crate::transport::Transport;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// How long to wait for the status report that confirms a switch.
pub const STATUS_WAIT: Duration = Duration::from_secs(4);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProfileEntry {
    /// 0-based index.
    pub index: u8,
    pub exists: bool,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProfileList {
    pub entries: Vec<ProfileEntry>,
    /// The profile the byte at 0x010C names, when it is 0..=7.
    pub active: Option<u8>,
    /// The raw byte.
    pub raw_active: u8,
    /// The profile in the last status report, when one was available.
    pub status_profile: Option<u8>,
}

impl ProfileList {
    /// Both sources of the active profile, when they disagree.
    pub fn disagreement(&self) -> Option<(u8, u8)> {
        match self.status_profile {
            Some(s) if s != self.raw_active => Some((self.raw_active, s)),
            _ => None,
        }
    }
}

/// How the status report that follows a switch compares with it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StatusConfirm {
    /// A report showed the new profile.
    Confirmed,
    /// Reports arrived but showed this profile.
    Mismatch(u8),
    /// No report within the time. A warning, not an error.
    NoReport,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SwitchReport {
    pub from: u8,
    pub to: u8,
    /// False when the profile was already active and nothing was sent.
    pub changed: bool,
    pub status: StatusConfirm,
    pub commit: CommitOutcome,
}

#[derive(Clone, Debug, Default)]
pub struct ManageOptions {
    /// Do not wait for the mouse to save.
    pub no_wait: bool,
    /// Save a backup before the destructive step. `None` is --no-backup.
    pub backup: Option<BackupPlan>,
}

#[derive(Debug)]
pub struct CreateReport {
    /// The name as written (cut to whole characters when it was too long).
    pub name: String,
    pub name_was_cut: bool,
    pub name_commit: CommitOutcome,
    /// What the copy wrote, when `copy_from` was given.
    pub copy: Option<WriteReport>,
}

#[derive(Debug)]
pub struct RenameReport {
    pub name: String,
    pub name_was_cut: bool,
    /// False when the profile already had this name.
    pub changed: bool,
    pub commit: CommitOutcome,
}

#[derive(Debug)]
pub struct DeleteReport {
    pub backup_path: Option<PathBuf>,
    /// The profile was active, so the mouse was switched to profile 1 first.
    pub switched_to_first: bool,
    /// Button slots written to their defaults.
    pub slots_written: usize,
}

fn human(n: u8) -> u8 {
    n + 1
}

/// What a create that stopped in the middle of its copy has to tell the user: the
/// profile exists, which fields were written, where the backup is, and what to do.
fn partial_create_state(n: u8, name: &str, from: u8, written: &[String], backup: Option<&Path>) -> String {
    let fields = if written.is_empty() {
        "no field was written".to_string()
    } else {
        format!("{} field(s) were written ({})", written.len(), written.join(", "))
    };
    let backup = match backup {
        Some(p) => format!("; the backup of the new profile as it was before the copy is {}", p.display()),
        None => String::new(),
    };
    format!(
        "profile {0} \"{name}\" was created, but copying from profile {1} stopped: {fields}{backup};          the profile exists with a partial copy (a second create is refused): finish it with 'rvt set --profile {0} KEY=VALUE ...',          undo the copy with 'rvt restore FILE --profile {0}', or remove it with 'rvt profile delete {0}'",
        human(n),
        human(from)
    )
}

fn backup_note(backup: Option<&Path>) -> String {
    match backup {
        Some(p) => format!("; the backup of the profile as it was is {}", p.display()),
        None => String::new(),
    }
}

/// What a delete that stopped after its name write has to tell the user.
fn partial_delete_state(n: u8, name: &str, slots_done: usize, backup: Option<&Path>, what: &str) -> String {
    format!(
        "profile {0} \"{name}\" is deleted (the name write cleared it and the firmware reset its settings), but {what}:          {slots_done} of its button slots were set to their defaults before that, the others may still hold the old functions{1};          the profile no longer exists: use the slot again with 'rvt profile create {0} NAME',          and look at its buttons with 'rvt buttons --profile {0}'",
        human(n),
        backup_note(backup)
    )
}

fn check_index(n: u8) -> Result<(), Error> {
    if n >= profile::COUNT {
        return Err(Error::Usage(format!("profile {} invalid: use 1 to {}", human(n), profile::COUNT)));
    }
    Ok(())
}

/// The button slots a deleted profile gets: the vendor's own defaults. Slots 7, 8
/// and 14 are left alone because this mouse holds other factory values there; the
/// wheel slots get `FF FF FF FF`, which is what the mouse holds from the factory.
pub fn delete_default(slot: usize) -> Option<[u8; 4]> {
    match slot {
        9 | 10 => Some([0xFF; 4]),
        s => buttons::default_bytes(s),
    }
}

impl<T: Transport> Device<T> {
    /// The byte at 0x010C: the active profile.
    pub fn read_active(&mut self) -> Result<u8, Error> {
        Ok(self.read_mem(profile::ACTIVE_ADDR, 1)?[0])
    }

    /// The 16 name bytes of profile `n`.
    pub fn read_name_bytes(&mut self, n: u8) -> Result<[u8; profile::NAME_LEN], Error> {
        check_index(n)?;
        let v = self.read_mem(profile::name_addr(n), profile::NAME_LEN)?;
        let mut out = [0u8; profile::NAME_LEN];
        out.copy_from_slice(&v);
        Ok(out)
    }

    pub fn profile_exists(&mut self, n: u8) -> Result<bool, Error> {
        Ok(profile::name_exists(&self.read_name_bytes(n)?))
    }

    fn require_existing(&mut self, n: u8) -> Result<String, Error> {
        let name = self.read_name_bytes(n)?;
        if !profile::name_exists(&name) {
            return Err(Error::Invalid(format!(
                "profile {} does not exist (an empty slot); create it with: rvt profile create {} NAME",
                human(n),
                human(n)
            )));
        }
        Ok(profile::decode_name(&name))
    }

    /// The 8 slots with their names, and which one is active. `status_profile` is the
    /// profile of a status report, when the caller has one, for the cross-check.
    pub fn list_profiles(&mut self, status_profile: Option<u8>) -> Result<ProfileList, Error> {
        let mut entries = Vec::with_capacity(usize::from(profile::COUNT));
        for n in 0..profile::COUNT {
            let name = self.read_name_bytes(n)?;
            entries.push(ProfileEntry {
                index: n,
                exists: profile::name_exists(&name),
                name: profile::decode_name(&name),
            });
        }
        let raw_active = self.read_active()?;
        Ok(ProfileList {
            entries,
            active: (raw_active < profile::COUNT).then_some(raw_active),
            raw_active,
            status_profile,
        })
    }

    /// Switch to the existing profile `n`: the 2-byte write of section 5.1, a read of
    /// 0x010C, the next status report (up to 4 s; a missing one is a warning), and the
    /// checksum at 0x017C.
    pub fn switch_profile(
        &mut self,
        n: u8,
        no_wait: bool,
        say: &mut dyn FnMut(&str),
    ) -> Result<SwitchReport, Error> {
        check_index(n)?;
        let name = self.require_existing(n)?;
        let from = self.read_active()?;
        if from == n {
            say(&format!("profile {} \"{name}\" is already active; nothing was sent", human(n)));
            return Ok(SwitchReport {
                from,
                to: n,
                changed: false,
                status: StatusConfirm::NoReport,
                commit: CommitOutcome::Skipped,
            });
        }

        // The checksum the firmware will store at 0x017C once it has saved the switch.
        let block_len = (profile::GLOBAL_CHECKSUM_ADDR - 0x0100) as usize;
        let mut block = self.read_mem(0x0100, block_len)?;
        let stored_before = {
            let b = self.read_mem(profile::GLOBAL_CHECKSUM_ADDR, 4)?;
            u32::from_le_bytes([b[0], b[1], b[2], b[3]])
        };
        let at = (profile::ACTIVE_ADDR - 0x0100) as usize;
        block[at] = n;
        block[at + 1] = n;
        let expected = profile::byte_sum(&block);

        self.write_at(profile::ACTIVE_ADDR, &[n, n], "write of the active profile")?;
        let back = self.read_active()?;
        if back != n {
            return Err(Error::Verify(format!(
                "wrote profile {} to 0x010C but read back {}",
                human(n),
                if back < profile::COUNT { format!("profile {}", human(back)) } else { format!("{back:#04x}") }
            )));
        }

        let status = self.confirm_by_status(n);
        let commit = if no_wait {
            CommitOutcome::Skipped
        } else if expected == stored_before {
            CommitOutcome::Unconfirmable { checksum: expected }
        } else {
            say("waiting for the mouse to save the switch...");
            self.wait_for_checksum_at(profile::GLOBAL_CHECKSUM_ADDR, expected)?
        };
        Ok(SwitchReport { from, to: n, changed: true, status, commit })
    }

    /// Wait up to the status wait for a status report; true when one shows profile `n`.
    fn confirm_by_status(&mut self, n: u8) -> StatusConfirm {
        let deadline = Instant::now() + self.pauses.status_wait;
        let mut seen: Option<u8> = None;
        loop {
            let remaining = deadline.saturating_duration_since(Instant::now());
            match self.transport.read_status(remaining) {
                Ok(Some(report)) => {
                    if let Ok(s) = status::parse(&report) {
                        if s.profile == n {
                            return StatusConfirm::Confirmed;
                        }
                        seen = Some(s.profile);
                    }
                }
                Ok(None) => {}
                // No status collection, or the read failed: there is nothing to wait for.
                Err(_) => break,
            }
            if Instant::now() >= deadline {
                break;
            }
        }
        match seen {
            Some(p) => StatusConfirm::Mismatch(p),
            None => StatusConfirm::NoReport,
        }
    }

    /// Write 16 name bytes, read them back, and wait for the checksum of the profile.
    fn write_name(&mut self, n: u8, name: &[u8; profile::NAME_LEN], no_wait: bool) -> Result<CommitOutcome, Error> {
        let mut block = self.read_profile(n)?;
        let stored = u32::from_le_bytes([block[1020], block[1021], block[1022], block[1023]]);
        let at = usize::from(profile::OFF_NAME);
        block[at..at + profile::NAME_LEN].copy_from_slice(name);
        let expected = profile::checksum(&block);
        self.write_at(profile::name_addr(n), name, "write of the profile name")?;
        let back = self.read_name_bytes(n)?;
        if &back != name {
            return Err(Error::Verify(format!(
                "wrote the name {} but read back {}",
                crate::transport::hex(name),
                crate::transport::hex(&back)
            )));
        }
        if no_wait {
            return Ok(CommitOutcome::Skipped);
        }
        if expected == stored {
            return Ok(CommitOutcome::Unconfirmable { checksum: expected });
        }
        self.wait_for_commit(n, expected)
    }

    /// Create profile `n` in an empty slot. With `copy_from`, all settings and the ten
    /// button slots of that existing profile are copied through the normal validated
    /// writes (never the name, never slots 7, 8, 11, 12, 14, 15).
    pub fn create_profile(
        &mut self,
        n: u8,
        name: &str,
        copy_from: Option<u8>,
        opts: &ManageOptions,
        say: &mut dyn FnMut(&str),
    ) -> Result<CreateReport, Error> {
        check_index(n)?;
        if let Some(m) = copy_from {
            check_index(m)?;
            if m == n {
                return Err(Error::Usage("--copy-from must name another profile".to_string()));
            }
        }
        let encoded = profile::encode_name(name)?;
        if self.profile_exists(n)? {
            let have = profile::decode_name(&self.read_name_bytes(n)?);
            return Err(Error::Invalid(format!(
                "profile {} already exists (\"{have}\"); create only fills an empty slot, use rename to change the name",
                human(n)
            )));
        }

        // Plan the copy first: nothing is written when it cannot be done.
        let mut writes: Vec<FieldWrite> = Vec::new();
        if let Some(m) = copy_from {
            let src_name = self.require_existing(m)?;
            say(&format!("copying settings and buttons from profile {} \"{src_name}\"", human(m)));
            let source = self.read_profile(m)?;
            let target = self.read_profile(n)?;
            writes = settings::plan_restore(&target, &source)?.writes;
            let mut start = [[0u8; 4]; profile::BUTTON_SLOTS];
            for (i, slot) in start.iter_mut().enumerate() {
                slot.copy_from_slice(&target[4 * i..4 * i + 4]);
            }
            let mut after = start;
            let mut button_writes: Vec<FieldWrite> = Vec::new();
            for &s in &WRITABLE_SLOTS {
                if source[4 * s..4 * s + 4] != target[4 * s..4 * s + 4] {
                    after[s].copy_from_slice(&source[4 * s..4 * s + 4]);
                    button_writes.push(FieldWrite::new(4 * s as u16, source[4 * s..4 * s + 4].to_vec()));
                }
            }
            // A slot that becomes a left click is written before one that stops being
            // one, so no stop of the copy leaves the profile without a left click.
            button_writes.sort_by_key(|w| buttons::left_click_order([w.bytes[0], w.bytes[1], w.bytes[2], w.bytes[3]]));
            writes.extend(button_writes);
            buttons::check_rules(&after, &mut |i| self.macro_state(usize::from(i)))?;
            settings::check_left_click_steps(&start, &writes)?;
        }

        let name_commit = self.write_name(n, &encoded.bytes, opts.no_wait)?;
        let Some(m) = copy_from else {
            return Ok(CreateReport { name: encoded.text, name_was_cut: encoded.cut, name_commit, copy: None });
        };
        // From here on the profile exists. If the copy stops half way, the error says so,
        // what was written, and where the backup is: the report would be lost otherwise.
        let wo = WriteOptions { profile: n, dry_run: false, no_wait: opts.no_wait, backup: opts.backup.clone() };
        let mut written: Vec<String> = Vec::new();
        let mut backup_path: Option<PathBuf> = None;
        let applied = self.apply(&writes, &wo, &mut |event| match event {
            Event::BackupSaved(path) => backup_path = Some(path.to_path_buf()),
            Event::Field(r) if r.outcome == FieldOutcome::Written => {
                written.push(profile::field_label(r.write.offset, r.write.bytes.len()));
            }
            Event::Field(_) | Event::WaitingForCommit => {}
        });
        match applied {
            Ok(copy) => Ok(CreateReport { name: encoded.text, name_was_cut: encoded.cut, name_commit, copy: Some(copy) }),
            Err(e) => Err(e.context(&partial_create_state(n, &encoded.text, m, &written, backup_path.as_deref()))),
        }
    }

    /// Rename an existing profile.
    pub fn rename_profile(&mut self, n: u8, name: &str, no_wait: bool) -> Result<RenameReport, Error> {
        check_index(n)?;
        let encoded = profile::encode_name(name)?;
        self.require_existing(n)?;
        let current = self.read_name_bytes(n)?;
        if current == encoded.bytes {
            return Ok(RenameReport {
                name: encoded.text,
                name_was_cut: encoded.cut,
                changed: false,
                commit: CommitOutcome::Skipped,
            });
        }
        let commit = self.write_name(n, &encoded.bytes, no_wait)?;
        Ok(RenameReport { name: encoded.text, name_was_cut: encoded.cut, changed: true, commit })
    }

    /// Delete profile `n` (never profile 0), following the vendor's sequence of section
    /// 5.3 except that slots 7, 8 and 14 are not touched: switch to profile 0 when it
    /// is the active one, write 16 zero bytes to the name, wait 500 ms, write zero
    /// bytes of length 0 to the name address, write the default to each button slot, and
    /// check that the first name byte reads 00. The firmware also resets the settings of
    /// the profile, and keeps the tail of the old name: only the first byte can be
    /// verified. A backup of the profile is saved first when `opts.backup` is set.
    pub fn delete_profile(
        &mut self,
        n: u8,
        opts: &ManageOptions,
        say: &mut dyn FnMut(&str),
    ) -> Result<DeleteReport, Error> {
        check_index(n)?;
        if n == 0 {
            return Err(Error::Usage("profile 1 is the factory profile and is never deleted".to_string()));
        }
        let name = self.require_existing(n)?;

        let mut backup_path = None;
        if let Some(plan) = &opts.backup {
            let block = self.read_profile(n)?;
            let saved = backup::save(
                &plan.path,
                &Backup {
                    profile: n,
                    created: plan.created,
                    mouse_pid: plan.mouse_pid,
                    firmware: plan.firmware.clone(),
                    block,
                },
                false,
            )?;
            say(&format!("backup saved: {}", saved.display()));
            backup_path = Some(saved);
        }

        let mut switched_to_first = false;
        if self.read_active()? == n {
            say(&format!("profile {} \"{name}\" is the active one: switching to profile 1 first", human(n)));
            self.switch_profile(0, opts.no_wait, say)?;
            switched_to_first = true;
        }

        say(&format!("deleting profile {} \"{name}\" (the firmware also resets its settings)", human(n)));
        let addr = profile::name_addr(n);
        // Nothing is known about the first write if it fails: the name may be gone.
        self.write_at(addr, &[0u8; profile::NAME_LEN], "write of the zeroed profile name").map_err(|e| {
            e.context(&format!(
                "the delete of profile {} \"{name}\" may or may not have taken effect (look with 'rvt profile list'){}",
                human(n),
                backup_note(backup_path.as_deref())
            ))
        })?;
        // From here on the firmware has cleared the name and reset the settings: a failure
        // leaves a profile that no longer exists, with some of its slots not yet reset.
        let d = self.pauses.name_delete;
        self.pause(d);
        self.write_at(addr, &[], "zero-length write at the profile name").map_err(|e| {
            e.context(&partial_delete_state(n, &name, 0, backup_path.as_deref(), "the zero-length write at the name failed"))
        })?;

        let writes: Vec<FieldWrite> = WRITABLE_SLOTS
            .iter()
            .filter_map(|&s| delete_default(s).map(|b| FieldWrite::new(4 * s as u16, b.to_vec())))
            .collect();
        let wo = WriteOptions { profile: n, dry_run: false, no_wait: true, backup: None };
        let mut slots_done = 0usize;
        let applied = self.apply(&writes, &wo, &mut |event| {
            if matches!(event, Event::Field(r) if r.outcome == FieldOutcome::Written) {
                slots_done += 1;
            }
        });
        let report = applied.map_err(|e| {
            e.context(&partial_delete_state(
                n,
                &name,
                slots_done,
                backup_path.as_deref(),
                "writing the default button slots stopped",
            ))
        })?;
        let slots_written = report
            .results
            .iter()
            .filter(|r| r.outcome == FieldOutcome::Written)
            .count();

        // The firmware keeps the tail of the old name, so only the first byte is checked.
        let mut empty = false;
        for attempt in 0..6 {
            if attempt > 0 {
                let p = self.pauses.name_poll;
                self.pause(p);
            }
            let first = self.read_mem(addr, 1).map_err(|e| {
                e.context(&partial_delete_state(
                    n,
                    &name,
                    slots_written,
                    backup_path.as_deref(),
                    "reading the name back failed",
                ))
            })?;
            if first[0] == 0x00 {
                empty = true;
                break;
            }
        }
        if !empty {
            return Err(Error::Verify(format!(
                "the first byte of the name of profile {} does not read 00 after the delete; {}",
                human(n),
                partial_delete_state(n, &name, slots_written, backup_path.as_deref(), "the name did not clear")
            )));
        }
        if !opts.no_wait {
            say("waiting for the mouse to save (up to 4 s)...");
            let p = self.pauses.name_settle;
            self.pause(p);
        }
        Ok(DeleteReport { backup_path, switched_to_first, slots_written })
    }
}

/// Used by the command line to look at a status report for the cross-check.
pub fn profile_of_status(report: &[u8]) -> Option<u8> {
    status::parse(report).ok().map(|s| s.profile)
}

/// The addresses, for the order-of-frames tests and the documentation.
pub fn write_frame_for_switch(link: protocol::Link, n: u8) -> [u8; protocol::FRAME_LEN] {
    protocol::write_frame(link, profile::ACTIVE_ADDR, &[n, n])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::device::Pauses;
    use crate::fake::Fake;
    use crate::protocol::Link;

    fn dev() -> Device<Fake> {
        let mut d = Device::new(Fake::new(), Link::Wireless);
        d.commit_interval = Duration::from_millis(1);
        d.commit_timeout = Duration::from_millis(80);
        d.pauses = Pauses::NONE;
        d.record_pauses = true;
        d.transport.status_interval = Duration::ZERO;
        d.transport.commit_after = Some(2);
        d
    }

    fn silent() -> impl FnMut(&str) {
        |_| {}
    }

    fn writes(d: &Device<Fake>) -> Vec<(u32, Vec<u8>)> {
        d.transport
            .log
            .iter()
            .filter(|f| f[1] == protocol::OP_WRITE)
            .map(|f| {
                let len = usize::from(f[2]);
                (u32::from_le_bytes([f[3], f[4], f[5], f[6]]), f[7..7 + len].to_vec())
            })
            .collect()
    }

    fn name_of(d: &Device<Fake>, n: usize) -> Vec<u8> {
        d.transport.mem[0x600 + 0x400 * n + 1004..0x600 + 0x400 * n + 1020].to_vec()
    }

    fn opts() -> ManageOptions {
        ManageOptions::default()
    }

    // ---- list ----

    #[test]
    fn list_shows_names_existence_and_the_active_profile() {
        let mut d = dev();
        d.transport.name_profile(2, "Work");
        let l = d.list_profiles(Some(0)).unwrap();
        assert_eq!(l.entries.len(), 8);
        assert_eq!((l.entries[0].exists, l.entries[0].name.as_str()), (true, "CFG1"));
        assert_eq!((l.entries[1].exists, l.entries[1].name.as_str()), (false, ""));
        assert_eq!((l.entries[2].exists, l.entries[2].name.as_str()), (true, "Work"));
        assert!(l.entries[3..].iter().all(|e| !e.exists));
        assert_eq!(l.active, Some(0));
        assert_eq!(l.disagreement(), None);
        // the status report names another profile: reported
        let l = d.list_profiles(Some(2)).unwrap();
        assert_eq!(l.disagreement(), Some((0, 2)));
        // no status report: nothing to compare
        assert_eq!(d.list_profiles(None).unwrap().disagreement(), None);
        // 0x010C holds something odd
        d.transport.mem[0x10C] = 0xFF;
        let l = d.list_profiles(None).unwrap();
        assert_eq!((l.active, l.raw_active), (None, 0xFF));
    }

    // ---- switch ----

    #[test]
    fn switch_sends_the_frame_of_section_5_1_and_is_confirmed() {
        let mut d = dev();
        d.transport.name_profile(1, "Work");
        let before_sum = profile::byte_sum(&d.transport.mem[0x100..0x17C]);
        let r = d.switch_profile(1, false, &mut silent()).unwrap();
        assert!(r.changed && r.from == 0 && r.to == 1);
        assert_eq!(r.status, StatusConfirm::Confirmed);
        assert_eq!(r.commit, CommitOutcome::Reached { expected: before_sum + 2 });
        let w: Vec<_> = d.transport.log.iter().filter(|f| f[1] == protocol::OP_WRITE).collect();
        assert_eq!(w.len(), 1);
        assert_eq!(w[0][..9], [0xA5, 0xA5, 0x02, 0x0C, 0x01, 0x00, 0x00, 0x01, 0x01]);
        assert_eq!(&d.transport.mem[0x10C..0x10E], &[1, 1]);
        // the status report follows
        let rep = d.transport.status_report();
        assert_eq!(rep[12], 1);
        // and the checksum waited for is the one at 0x017C
        let last = d.transport.log.last().unwrap();
        assert_eq!(u32::from_le_bytes([last[3], last[4], last[5], last[6]]), 0x017C);
    }

    #[test]
    fn switch_only_to_an_existing_profile() {
        let mut d = dev();
        let e = d.switch_profile(3, false, &mut silent()).unwrap_err();
        assert!(matches!(e, Error::Invalid(_)));
        assert!(e.to_string().contains("profile 4 does not exist"), "{e}");
        assert!(writes(&d).is_empty());
        let e = d.switch_profile(8, false, &mut silent()).unwrap_err();
        assert!(matches!(e, Error::Usage(_)));
        assert!(e.to_string().contains("1 to 8"), "{e}");
        assert!(writes(&d).is_empty());
    }

    #[test]
    fn switching_to_the_active_profile_sends_nothing() {
        let mut d = dev();
        let r = d.switch_profile(0, false, &mut silent()).unwrap();
        assert!(!r.changed);
        assert!(writes(&d).is_empty());
    }

    #[test]
    fn a_missing_status_report_is_a_warning_not_an_error() {
        let mut d = dev();
        d.transport.name_profile(1, "Work");
        d.transport.status_silent = true;
        let r = d.switch_profile(1, false, &mut silent()).unwrap();
        assert_eq!(r.status, StatusConfirm::NoReport);
        assert!(matches!(r.commit, CommitOutcome::Reached { .. }));
        assert_eq!(d.transport.active_profile(), 1);
    }

    #[test]
    fn a_status_report_that_still_shows_the_old_profile_is_noted() {
        let mut d = dev();
        d.transport.name_profile(1, "Work");
        d.transport.status_stuck_on = Some(0);
        let r = d.switch_profile(1, false, &mut silent()).unwrap();
        assert_eq!(r.status, StatusConfirm::Mismatch(0));
    }

    #[test]
    fn a_switch_that_does_not_read_back_is_an_error() {
        let mut d = dev();
        d.transport.name_profile(1, "Work");
        d.transport.ignore_writes = true;
        let e = d.switch_profile(1, false, &mut silent()).unwrap_err();
        assert!(matches!(e, Error::Verify(_)), "{e}");
    }

    #[test]
    fn switch_commit_can_be_skipped() {
        let mut d = dev();
        d.transport.name_profile(1, "Work");
        let r = d.switch_profile(1, true, &mut silent()).unwrap();
        assert_eq!(r.commit, CommitOutcome::Skipped);
    }

    // ---- create ----

    #[test]
    fn create_writes_the_name_into_an_empty_slot() {
        let mut d = dev();
        let r = d.create_profile(2, "Gaming", None, &opts(), &mut silent()).unwrap();
        assert_eq!(r.name, "Gaming");
        assert!(!r.name_was_cut && r.copy.is_none());
        assert!(matches!(r.name_commit, CommitOutcome::Reached { .. }));
        let w = writes(&d);
        assert_eq!(w.len(), 1);
        assert_eq!(w[0].0, 0x600 + 2 * 0x400 + 1004);
        assert_eq!(&w[0].1[..7], b"Gaming\0");
        assert_eq!(w[0].1.len(), 16);
        assert_eq!(&name_of(&d, 2)[..6], b"Gaming");
        // the checksum of that profile moved with it
        let block = d.read_profile(2).unwrap();
        assert!(profile::Profile::decode(&block).unwrap().checksum_ok());
        assert_eq!(d.list_profiles(None).unwrap().entries[2].name, "Gaming");
    }

    #[test]
    fn create_only_into_an_empty_slot_and_with_a_good_name() {
        let mut d = dev();
        let e = d.create_profile(0, "X", None, &opts(), &mut silent()).unwrap_err();
        assert!(e.to_string().contains("already exists"), "{e}");
        for bad in ["", "   ", "\u{0}abc", "\nabc"] {
            assert!(d.create_profile(1, bad, None, &opts(), &mut silent()).is_err(), "{bad:?}");
        }
        assert!(d.create_profile(8, "X", None, &opts(), &mut silent()).is_err());
        assert!(writes(&d).is_empty(), "nothing was sent");
        // a long name is cut to whole characters
        let r = d.create_profile(1, "ééééééééééé", None, &opts(), &mut silent()).unwrap();
        assert!(r.name_was_cut);
        assert_eq!(r.name, "éééééééé");
        assert_eq!(&name_of(&d, 1)[..16], "éééééééé".as_bytes());
    }

    #[test]
    fn create_with_copy_from_copies_settings_and_the_ten_buttons() {
        let mut d = dev();
        // make profile 1 (index 0) differ: sleep, a DPI value, two buttons, and slots 7 and 14
        d.transport.mem[0x600 + 706] = 10;
        d.transport.mem[0x600 + 648..0x600 + 650].copy_from_slice(&[0xB8, 0x0B]); // 3000
        d.transport.mem[0x600 + 20..0x600 + 24].copy_from_slice(&[0x00, 0x00, 0x04, 0x00]); // forward -> key a
        d.transport.mem[0x600 + 52..0x600 + 56].copy_from_slice(&[0x04, 0x00, 0x00, 0xE9]); // bottom -> volume up
        d.transport.mem[0x600 + 28..0x600 + 32].copy_from_slice(&[0x01, 0x02, 0x03, 0x04]); // slot 7
        d.transport.mem[0x600 + 56..0x600 + 60].copy_from_slice(&[0x05, 0x06, 0x07, 0x08]); // slot 14
        let sum = profile::checksum(&d.transport.mem[0x600..0x600 + 1024]);
        d.transport.mem[0x600 + 1020..0x600 + 1024].copy_from_slice(&sum.to_le_bytes());

        let r = d.create_profile(3, "Copy", Some(0), &opts(), &mut silent()).unwrap();
        let copy = r.copy.unwrap();
        assert!(copy.results.iter().any(|x| x.outcome == crate::device::FieldOutcome::Written));
        let t = 0x600 + 3 * 0x400;
        let m = &d.transport.mem;
        assert_eq!(m[t + 706], 10);
        assert_eq!(&m[t + 648..t + 650], &[0xB8, 0x0B]);
        assert_eq!(&m[t + 20..t + 24], &[0x00, 0x00, 0x04, 0x00]);
        assert_eq!(&m[t + 52..t + 56], &[0x04, 0x00, 0x00, 0xE9]);
        // never the name, never the slots of buttons the mouse lacks
        assert_eq!(&m[t + 1004..t + 1008], b"Copy");
        assert_eq!(&m[t + 28..t + 32], &[0x07, 0x00, 0x08, 0x00], "slot 7 untouched");
        assert_eq!(&m[t + 56..t + 60], &[0x03, 0x00, 0x01, 0x01], "slot 14 untouched");
        // the source is unchanged
        assert_eq!(m[0x600 + 706], 10);
        assert_eq!(&m[0x600 + 1004..0x600 + 1008], b"CFG1");
        // every write went to profile 4 (index 3)
        for (addr, _) in writes(&d) {
            assert!(((t as u32)..(t as u32 + 1024)).contains(&addr), "{addr:#x}");
        }
        // the name came first
        assert_eq!(writes(&d)[0].0 as usize, t + 1004);
        assert!(profile::Profile::decode(&d.read_profile(3).unwrap()).unwrap().checksum_ok());
    }

    #[test]
    fn create_copy_refuses_before_writing_when_the_rules_would_break() {
        let mut d = dev();
        // the source has no left click anywhere
        d.transport.mem[0x600..0x600 + 4].copy_from_slice(&[0x00, 0x00, 0x04, 0x00]);
        let e = d.create_profile(3, "Copy", Some(0), &opts(), &mut silent());
        // the target block already has the factory left click, so the copied slot 0 breaks the rule
        let e = e.unwrap_err();
        assert!(e.to_string().contains("left click"), "{e}");
        assert!(writes(&d).is_empty(), "no name was written either");
        // a missing source
        let e = d.create_profile(3, "Copy", Some(5), &opts(), &mut silent()).unwrap_err();
        assert!(e.to_string().contains("profile 6 does not exist"), "{e}");
        assert!(d.create_profile(3, "Copy", Some(3), &opts(), &mut silent()).is_err());
        assert!(writes(&d).is_empty());
    }

    // ---- rename ----

    #[test]
    fn rename_existing_profile_only() {
        let mut d = dev();
        d.transport.name_profile(1, "Old");
        let r = d.rename_profile(1, "New name", false).unwrap();
        assert!(r.changed && r.name == "New name");
        assert!(matches!(r.commit, CommitOutcome::Reached { .. }));
        assert_eq!(&name_of(&d, 1)[..8], b"New name");
        assert_eq!(writes(&d).len(), 1);
        // same name again: nothing is sent
        d.transport.log.clear();
        let r = d.rename_profile(1, "New name", false).unwrap();
        assert!(!r.changed);
        assert!(writes(&d).is_empty());
        // an empty slot, and bad names
        let e = d.rename_profile(4, "X", false).unwrap_err();
        assert!(e.to_string().contains("does not exist"), "{e}");
        assert!(d.rename_profile(1, "", false).is_err());
        assert!(d.rename_profile(9, "x", false).is_err());
        // profile 1 may be renamed
        assert!(d.rename_profile(0, "Renamed", false).is_ok());
        assert_eq!(&name_of(&d, 0)[..7], b"Renamed");
    }

    // ---- delete ----

    #[test]
    fn delete_follows_the_vendor_sequence_and_tolerates_the_kept_tail() {
        let mut d = dev();
        d.pauses.name_delete = Duration::from_millis(7);
        d.pauses.name_settle = Duration::from_millis(9);
        d.transport.name_profile(2, "ProfileThree");
        // make some slots differ from the delete defaults so their writes show up
        d.transport.mem[0x600 + 0x800 + 4..0x600 + 0x800 + 8].copy_from_slice(&[0x00, 0x00, 0x04, 0x00]); // middle
        d.transport.mem[0x600 + 0x800 + 36..0x600 + 0x800 + 40].copy_from_slice(&[0x0B, 0xFF, 0x00, 0xFF]); // wheel up
        d.transport.mem[0x600 + 0x800 + 706] = 77; // sleep: the firmware will not reset it
        let r = d.delete_profile(2, &opts(), &mut silent()).unwrap();
        let frames_after_delete = d.transport.log.len();
        assert!(!r.switched_to_first);
        let w = writes(&d);
        let name_addr = 0x600 + 0x800 + 1004;
        assert_eq!(w[0], (name_addr as u32, vec![0u8; 16]), "16 zero bytes to the name");
        assert_eq!(w[1], (name_addr as u32, vec![]), "then a write of length 0 at the same address");
        let slot_writes: Vec<(u32, Vec<u8>)> = w[2..].to_vec();
        let base = 0x600 + 0x800;
        assert_eq!(
            slot_writes,
            vec![
                ((base + 4) as u32, vec![0x03, 0x00, 0x04, 0x00]),
                ((base + 36) as u32, vec![0xFF, 0xFF, 0xFF, 0xFF]),
            ]
        );
        assert_eq!(r.slots_written, 2);
        // slots 7, 8 and 14 never touched
        for (addr, _) in &w {
            for forbidden in [28u32, 32, 56] {
                assert_ne!(*addr, (base as u32) + forbidden);
            }
        }
        // the firmware cleared the first byte only and kept the tail, and reset settings
        let m = &d.transport.mem;
        assert_eq!(m[name_addr], 0x00);
        assert_eq!(&m[name_addr + 1..name_addr + 12], b"rofileThree");
        assert_eq!((m[base + 704], m[base + 705], m[base + 730]), (4, 16, 0));
        assert_eq!(m[base + 706], 77, "other settings stay as they were");
        // the profile no longer exists, the others do
        let l = d.list_profiles(None).unwrap();
        assert!(!l.entries[2].exists && l.entries[0].exists);
        // the delete pause comes right after the 16 zero bytes, before the zero-length write;
        // the settle pause is the very last thing, after the check of the first name byte
        let log = &d.transport.log;
        let first_write = log.iter().position(|f| f[1] == protocol::OP_WRITE).unwrap();
        assert_eq!((log[first_write][2], log[first_write + 1][2]), (16, 0));
        assert_eq!(d.transport.pauses_at.first(), Some(&(first_write + 1, Duration::from_millis(7))));
        assert_eq!(d.transport.pauses_at.last(), Some(&(frames_after_delete, Duration::from_millis(9))));
        assert_eq!((log[frames_after_delete - 1][1], log[frames_after_delete - 1][2]), (protocol::OP_READ, 1));
        assert_eq!(d.pause_log, vec![Duration::from_millis(7), Duration::from_millis(9)]);
    }

    #[test]
    fn delete_order_of_the_frames_and_pauses() {
        let mut d = dev();
        d.pauses = Pauses::VENDOR;
        d.pauses.name_settle = Duration::from_millis(2); // keep the test quick, and tell the two apart
        d.pauses.name_delete = Duration::from_millis(1);
        d.transport.name_profile(1, "Gone");
        d.delete_profile(1, &opts(), &mut silent()).unwrap();
        let ops: Vec<(u8, u8)> = d
            .transport
            .log
            .iter()
            .map(|f| (f[1], f[2]))
            .filter(|&(op, _)| op == protocol::OP_WRITE)
            .collect();
        assert_eq!(ops[0], (protocol::OP_WRITE, 16));
        assert_eq!(ops[1], (protocol::OP_WRITE, 0));
        // the name check is the last frame: a read of one byte
        let last = d.transport.log.last().unwrap();
        assert_eq!((last[1], last[2]), (protocol::OP_READ, 1));
        assert_eq!(u32::from_le_bytes([last[3], last[4], last[5], last[6]]), 0x600 + 0x400 + 1004);
        // the vendor's pauses are what the constants say
        assert_eq!(Pauses::VENDOR.name_delete, Duration::from_millis(500));
        assert_eq!(Pauses::VENDOR.name_settle, Duration::from_secs(4));
        // name_delete (1 ms) sits between the zeroed name and the zero-length write,
        // name_settle (2 ms) after the last frame: swapping them or moving either fails here
        assert_eq!(d.pause_log, vec![Duration::from_millis(1), Duration::from_millis(2)]);
        let first_write = d.transport.log.iter().position(|f| f[1] == protocol::OP_WRITE).unwrap();
        assert_eq!(
            d.transport.pauses_at,
            vec![
                (first_write + 1, Duration::from_millis(1)),
                (d.transport.log.len(), Duration::from_millis(2)),
            ]
        );
        assert_eq!(d.transport.log[first_write + 1][2], 0, "the zero-length write follows the pause");
    }

    #[test]
    fn delete_of_the_active_profile_switches_to_profile_one_first() {
        let mut d = dev();
        d.transport.name_profile(1, "Active");
        d.switch_profile(1, false, &mut silent()).unwrap();
        d.transport.log.clear();
        let r = d.delete_profile(1, &opts(), &mut silent()).unwrap();
        assert!(r.switched_to_first);
        let w = writes(&d);
        assert_eq!(w[0].0, 0x010C);
        assert_eq!(w[0].1, vec![0, 0]);
        assert_eq!(w[1], ((0x600 + 0x400 + 1004) as u32, vec![0u8; 16]));
        assert_eq!(d.transport.active_profile(), 0);
    }

    #[test]
    fn delete_refuses_profile_one_an_empty_slot_and_a_bad_number() {
        let mut d = dev();
        let e = d.delete_profile(0, &opts(), &mut silent()).unwrap_err();
        assert!(matches!(e, Error::Usage(_)), "{e}");
        let e = d.delete_profile(4, &opts(), &mut silent()).unwrap_err();
        assert!(e.to_string().contains("does not exist"), "{e}");
        assert!(d.delete_profile(8, &opts(), &mut silent()).is_err());
        assert!(writes(&d).is_empty());
        assert_eq!(&name_of(&d, 0)[..4], b"CFG1");
    }

    #[test]
    fn delete_saves_a_backup_first() {
        let dir = std::env::temp_dir().join(format!("rvt-profiles-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mut d = dev();
        d.transport.name_profile(1, "Saved");
        let o = ManageOptions {
            no_wait: false,
            backup: Some(BackupPlan {
                path: dir.join("profile2-1.txt"),
                created: 1,
                mouse_pid: Some(0x4616),
                firmware: Some("1.45".into()),
            }),
        };
        let before = d.read_profile(1).unwrap();
        let r = d.delete_profile(1, &o, &mut silent()).unwrap();
        let b = backup::load(&r.backup_path.unwrap()).unwrap();
        assert_eq!(b.profile, 1, "the file keeps its 0-based header");
        assert_eq!(b.block, before);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_name_that_does_not_clear_is_an_error() {
        let mut d = dev();
        d.transport.name_profile(1, "Stuck");
        d.transport.ignore_writes = true;
        let e = d.delete_profile(1, &opts(), &mut silent()).unwrap_err();
        assert!(matches!(e, Error::Verify(_)), "{e}");
    }

    // ---- the order of a copy ----

    #[test]
    fn create_copy_writes_the_slot_that_becomes_a_left_click_first() {
        let mut d = dev();
        // the source: its left button is key a and its forward button is the left click
        d.transport.mem[0x600..0x600 + 4].copy_from_slice(&[0x00, 0x00, 0x04, 0x00]);
        d.transport.mem[0x600 + 20..0x600 + 24].copy_from_slice(&[0x03, 0x00, 0x01, 0x00]);
        let sum = profile::checksum(&d.transport.mem[0x600..0x600 + 1024]);
        d.transport.mem[0x600 + 1020..0x600 + 1024].copy_from_slice(&sum.to_le_bytes());
        let before = d.read_profile(3).unwrap();
        d.create_profile(3, "Copy", Some(0), &opts(), &mut silent()).unwrap();
        let t = 0x600 + 3 * 0x400;
        let w = writes(&d);
        let forward = w.iter().position(|x| x.0 as usize == t + 20).expect("forward written");
        let left = w.iter().position(|x| x.0 as usize == t).expect("left written");
        assert!(forward < left, "forward (the new left click) is written before left gives it up");
        // replay the writes one by one on the new profile's buttons: a left click after every one
        let mut slots = [[0u8; 4]; profile::BUTTON_SLOTS];
        for (i, s) in slots.iter_mut().enumerate() {
            s.copy_from_slice(&before[4 * i..4 * i + 4]);
        }
        assert!(buttons::has_left_click(&slots));
        for (addr, bytes) in &w {
            let rel = *addr as usize - t;
            if rel < 64 {
                slots[rel / 4].copy_from_slice(bytes);
                assert!(buttons::has_left_click(&slots), "no left click after the write at +{rel}");
            }
        }
        assert_eq!(&d.transport.mem[t..t + 4], &[0x00, 0x00, 0x04, 0x00]);
        assert_eq!(&d.transport.mem[t + 20..t + 24], &[0x03, 0x00, 0x01, 0x00]);
    }

    // ---- a create or delete that stops half way says what state it left ----

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("rvt-profiles-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    fn backup_plan_at(path: PathBuf) -> BackupPlan {
        BackupPlan { path, created: 1, mouse_pid: Some(0x4616), firmware: Some("1.45".into()) }
    }

    #[test]
    fn a_create_copy_that_stops_half_way_says_what_exists_what_was_written_and_where_the_backup_is() {
        let dir = temp_dir("partial-create");
        let mut d = dev();
        d.transport.mem[0x600 + 706] = 10; // sleep
        d.transport.mem[0x600 + 648..0x600 + 650].copy_from_slice(&[0xB8, 0x0B]); // DPI stage 1
        let sum = profile::checksum(&d.transport.mem[0x600..0x600 + 1024]);
        d.transport.mem[0x600 + 1020..0x600 + 1024].copy_from_slice(&sum.to_le_bytes());
        let o = ManageOptions { no_wait: false, backup: Some(backup_plan_at(dir.join("profile4-1.txt"))) };
        // the name write goes through, one field of the copy too, then every write is rejected
        d.transport.reject_writes_after = Some(2);
        let e = d.create_profile(3, "Clone", Some(0), &o, &mut silent()).unwrap_err();
        assert!(matches!(e, Error::Rejected(_)), "the kind of the error is kept: {e:?}");
        let text = e.to_string();
        assert!(text.contains("profile 4 \"Clone\" was created"), "{text}");
        assert!(text.contains("copying from profile 1 stopped"), "{text}");
        assert!(text.contains("1 field(s) were written"), "{text}");
        assert!(text.contains("profile4-1.txt"), "the backup path is named: {text}");
        assert!(text.contains("rvt profile delete 4") && text.contains("rvt set --profile 4"), "{text}");
        assert!(text.contains("rejected"), "the cause is kept: {text}");
        // and all of that is true
        assert!(dir.join("profile4-1.txt").exists());
        let l = d.list_profiles(None).unwrap();
        assert!(l.entries[3].exists && l.entries[3].name == "Clone");
        d.transport.reject_writes_after = None;
        let again = d.create_profile(3, "Clone", Some(0), &o, &mut silent()).unwrap_err();
        assert!(again.to_string().contains("already exists"), "{again}");
        // no field written yet: it says so
        let mut d = dev();
        d.transport.mem[0x600 + 706] = 10;
        let sum = profile::checksum(&d.transport.mem[0x600..0x600 + 1024]);
        d.transport.mem[0x600 + 1020..0x600 + 1024].copy_from_slice(&sum.to_le_bytes());
        d.transport.reject_writes_after = Some(1);
        let e = d.create_profile(2, "Clone", Some(0), &opts(), &mut silent()).unwrap_err().to_string();
        assert!(e.contains("profile 3 \"Clone\" was created") && e.contains("no field was written"), "{e}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_delete_that_stops_after_the_name_write_says_the_profile_is_gone_and_what_is_left() {
        let dir = temp_dir("partial-delete");
        let mut d = dev();
        d.transport.name_profile(2, "Doomed");
        // a slot that differs from its delete default, so a slot write is attempted
        d.transport.mem[0x600 + 0x800 + 4..0x600 + 0x800 + 8].copy_from_slice(&[0x00, 0x00, 0x04, 0x00]);
        let o = ManageOptions { no_wait: false, backup: Some(backup_plan_at(dir.join("profile3-1.txt"))) };
        // the zeroed name and the zero-length write go through, the first slot write is rejected
        d.transport.reject_writes_after = Some(2);
        let e = d.delete_profile(2, &o, &mut silent()).unwrap_err();
        assert!(matches!(e, Error::Rejected(_)), "{e:?}");
        let text = e.to_string();
        assert!(text.contains("profile 3 \"Doomed\" is deleted"), "{text}");
        assert!(text.contains("writing the default button slots stopped"), "{text}");
        assert!(text.contains("0 of its button slots"), "{text}");
        assert!(text.contains("no longer exists") && text.contains("rvt profile create 3 NAME"), "{text}");
        assert!(text.contains("profile3-1.txt"), "{text}");
        assert!(!d.list_profiles(None).unwrap().entries[2].exists, "the profile really is gone");
        // the first write rejected: it is not known whether the name was cleared
        let mut d = dev();
        d.transport.name_profile(1, "Maybe");
        d.transport.reject_writes_after = Some(0);
        let e = d.delete_profile(1, &opts(), &mut silent()).unwrap_err().to_string();
        assert!(e.contains("may or may not have taken effect") && e.contains("rvt profile list"), "{e}");
        // the zero-length write fails
        let mut d = dev();
        d.transport.name_profile(1, "Half");
        d.transport.reject_writes_after = Some(1);
        let e = d.delete_profile(1, &opts(), &mut silent()).unwrap_err().to_string();
        assert!(e.contains("profile 2 \"Half\" is deleted") && e.contains("zero-length write at the name failed"), "{e}");
        // a name that does not clear says what is left, too
        let mut d = dev();
        d.transport.name_profile(1, "Stuck");
        d.transport.ignore_writes = true;
        let e = d.delete_profile(1, &opts(), &mut silent()).unwrap_err().to_string();
        assert!(e.contains("does not read 00") && e.contains("no longer exists"), "{e}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_switch_frame_builder() {
        let f = write_frame_for_switch(Link::Wireless, 1);
        assert_eq!(f[..9], [0xA5, 0xA5, 0x02, 0x0C, 0x01, 0x00, 0x00, 0x01, 0x01]);
        assert_eq!(profile_of_status(&Fake::new().status_report()), Some(0));
    }
}
