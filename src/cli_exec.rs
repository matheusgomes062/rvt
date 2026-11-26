//! The commands of the second round: buttons, keys, profiles, macros and pairing.
//! Profile and macro numbers typed and printed are 1-based; the functions here take
//! the 0-based indexes the parser produced.

use crate::backup;
use crate::buttons;
use crate::cli::{confirm, json_str, print_event, unix_now, Command, Options};
use crate::device::{BackupPlan, CommitOutcome, Device, Event};
use crate::error::Error;
use crate::macro_dev::MacroEntry;
use crate::macros::{self, Macro};
use crate::pairing::{self, PairHost, PairTiming, ReceiverPort};
use crate::profile::{self, Profile};
use crate::profiles::{ManageOptions, StatusConfirm};
use crate::protocol;
use crate::transport::{hex, Transport};
use std::io::{self, BufRead, Write};
use std::path::Path;
use std::time::Duration;

/// How long `profile list` waits for a status report to cross-check the active profile.
const LIST_STATUS_WAIT: Duration = Duration::from_secs(4);
/// Macro files are small text; refuse anything absurd before reading it.
const MAX_MACRO_FILE: u64 = 1_000_000;

fn say(s: &str) {
    println!("{s}");
}

/// A profile number from a raw byte, for messages: 1..=8, or the raw value when it is
/// not a profile.
fn profile_label(raw: u8) -> String {
    if raw < profile::COUNT {
        (raw + 1).to_string()
    } else {
        format!("(invalid value {raw:#04x})")
    }
}

fn print_commit(c: &CommitOutcome, no_wait: bool) {
    match c {
        CommitOutcome::Skipped if no_wait => println!("not waiting for the mouse to save (--no-wait)"),
        CommitOutcome::Skipped => {}
        CommitOutcome::Reached { expected } => {
            println!("saved: the checksum reached the expected {expected:#010x}")
        }
        CommitOutcome::Unconfirmable { checksum } => eprintln!(
            "warning: cannot confirm the save by checksum: the change leaves the checksum at {checksum:#010x}; \
             keep the mouse powered and in range for about 3 s so it can save"
        ),
        CommitOutcome::TimedOut { expected, last_seen } => {
            let seen = last_seen.map_or("no reading".to_string(), |c| format!("{c:#010x}"));
            eprintln!(
                "warning: the checksum did not reach the expected {expected:#010x} within 8 s (last seen: {seen}); \
                 the mouse may still be saving, or the change may not have been stored"
            );
        }
    }
}

fn backup_plan<T: Transport>(dev: &mut Device<T>, o: &Options, profile_index: u8) -> Result<Option<BackupPlan>, Error> {
    if o.no_backup {
        return Ok(None);
    }
    let info = dev.mouse_info()?;
    let now = unix_now();
    Ok(Some(BackupPlan {
        path: backup::default_path(profile_index + 1, now),
        created: now,
        mouse_pid: Some(info.product_id),
        firmware: Some(protocol::format_version(u32::from(info.version))),
    }))
}

// ---------------------------------------------------------------------------
// buttons

pub fn render_buttons_text(p: &Profile, display_no: u8) -> String {
    let mut s = String::new();
    let name = if p.name.is_empty() { String::new() } else { format!(" \"{}\"", p.name) };
    s.push_str(&format!("profile {display_no}{name}: the ten buttons\n"));
    for &(button, slot) in &buttons::BUTTON_NAMES {
        let bytes = p.buttons[slot];
        s.push_str(&format!("  {button:<11} {}  {}\n", hex(&bytes), buttons::describe(slot, bytes)));
    }
    s
}

pub fn render_buttons_json(p: &Profile, display_no: u8) -> String {
    let rows: Vec<String> = buttons::BUTTON_NAMES
        .iter()
        .map(|&(button, slot)| {
            let bytes = p.buttons[slot];
            let set = buttons::Action::decode(bytes)
                .to_cli(Some(slot))
                .map_or("null".to_string(), |t| json_str(&t));
            format!(
                "    {{\"button\": {}, \"slot\": {slot}, \"bytes\": {}, \"action\": {}, \"set\": {set}}}",
                json_str(button),
                json_str(&hex(&bytes)),
                json_str(&buttons::describe(slot, bytes))
            )
        })
        .collect();
    format!(
        "{{\n  \"profile\": {display_no},\n  \"name\": {},\n  \"buttons\": [\n{}\n  ]\n}}",
        json_str(&p.name),
        rows.join(",\n")
    )
}

pub fn exec_buttons<T: Transport>(dev: &mut Device<T>, o: &Options) -> Result<(), Error> {
    let block = dev.read_profile(o.profile)?;
    let p = Profile::decode(&block)?;
    if o.json {
        println!("{}", render_buttons_json(&p, o.profile + 1));
    } else {
        print!("{}", render_buttons_text(&p, o.profile + 1));
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// profiles

pub fn exec_profile_list<T: Transport>(dev: &mut Device<T>) -> Result<(), Error> {
    let status_profile = dev
        .transport_mut()
        .read_status(LIST_STATUS_WAIT)
        .ok()
        .flatten()
        .and_then(|r| crate::profiles::profile_of_status(&r));
    let list = dev.list_profiles(status_profile)?;
    println!("{:>3}  {:<18} STATE", "NO", "NAME");
    for e in &list.entries {
        let active = list.active == Some(e.index);
        let (name, state) = if e.exists {
            (e.name.clone(), if active { "active" } else { "" })
        } else {
            ("-".to_string(), if active { "empty slot, but 0x010C names it" } else { "empty" })
        };
        println!("{:>3}  {:<18} {state}", e.index + 1, name);
    }
    match list.active {
        Some(a) => println!("active profile: {} (the byte at 0x010C)", a + 1),
        None => eprintln!("warning: the byte at 0x010C is {:#04x}, which is not a profile", list.raw_active),
    }
    match (list.status_profile, list.disagreement()) {
        (Some(_), None) => println!("the latest status report agrees"),
        (Some(s), Some((raw, _))) => eprintln!(
            "warning: 0x010C says profile {} but the latest status report says profile {}",
            profile_label(raw),
            profile_label(s)
        ),
        (None, _) => println!("note: no status report arrived to cross-check (the mouse sends one about every 3 s)"),
    }
    Ok(())
}

pub fn exec_profile_switch<T: Transport>(dev: &mut Device<T>, o: &Options, n: u8) -> Result<(), Error> {
    let r = dev.switch_profile(n, o.no_wait, &mut say)?;
    if !r.changed {
        return Ok(());
    }
    println!("switched from profile {} to profile {}", profile_label(r.from), n + 1);
    match r.status {
        StatusConfirm::Confirmed => println!("confirmed by the next status report"),
        StatusConfirm::Mismatch(p) => eprintln!(
            "warning: a status report still shows profile {}; 0x010C reads profile {}, so the switch is probably in effect \
             and the report was sent before it",
            profile_label(p),
            n + 1
        ),
        StatusConfirm::NoReport => eprintln!(
            "warning: no status report arrived within 4 s to confirm the switch (0x010C reads profile {})",
            n + 1
        ),
    }
    print_commit(&r.commit, o.no_wait);
    Ok(())
}

pub fn exec_profile_create<T: Transport>(dev: &mut Device<T>, o: &Options, n: u8, name: &str) -> Result<(), Error> {
    let backup = if o.copy_from.is_some() { backup_plan(dev, o, n)? } else { None };
    let opts = ManageOptions { no_wait: o.no_wait, backup };
    let r = dev.create_profile(n, name, o.copy_from, &opts, &mut say)?;
    if r.name_was_cut {
        println!("note: the name was longer than 16 bytes and was cut to \"{}\"", r.name);
    }
    println!("created profile {} \"{}\"", n + 1, r.name);
    print_commit(&r.name_commit, o.no_wait);
    if let Some(copy) = &r.copy {
        let written = copy
            .results
            .iter()
            .filter(|x| x.outcome == crate::device::FieldOutcome::Written)
            .count();
        for field in &copy.results {
            print_event(Event::Field(field));
        }
        if let Some(path) = &copy.backup_path {
            println!("backup saved: {}", path.display());
        }
        println!(
            "copied from profile {}: {written} field(s) written, {} already equal",
            o.copy_from.map_or(0, |m| m + 1),
            copy.results.len() - written
        );
        print_commit(&copy.commit, o.no_wait);
    }
    println!("switch to it with: rvt profile switch {}", n + 1);
    Ok(())
}

pub fn exec_profile_rename<T: Transport>(dev: &mut Device<T>, o: &Options, n: u8, name: &str) -> Result<(), Error> {
    let r = dev.rename_profile(n, name, o.no_wait)?;
    if r.name_was_cut {
        println!("note: the name was longer than 16 bytes and was cut to \"{}\"", r.name);
    }
    if !r.changed {
        println!("profile {} is already named \"{}\"; nothing was written", n + 1, r.name);
        return Ok(());
    }
    println!("renamed profile {} to \"{}\"", n + 1, r.name);
    print_commit(&r.commit, o.no_wait);
    Ok(())
}

pub fn exec_profile_delete<T: Transport>(dev: &mut Device<T>, o: &Options, n: u8) -> Result<(), Error> {
    // Profile 1 is refused by the procedure itself, before anything is sent.
    if n == 0 {
        return dev.delete_profile(0, &ManageOptions::default(), &mut say).map(|_| ());
    }
    // The question is only asked for a profile that exists.
    {
        let name_bytes = dev.read_name_bytes(n)?;
        if profile::name_exists(&name_bytes) && !o.yes {
            let question = format!(
                "Delete profile {} \"{}\"? The firmware also resets that profile's settings to their defaults{}.",
                n + 1,
                profile::decode_name(&name_bytes),
                if o.no_backup { " (no backup, --no-backup)" } else { "; a backup is saved first" }
            );
            if !confirm(&question) {
                println!("cancelled, nothing was changed");
                return Ok(());
            }
        }
    }
    let backup = backup_plan(dev, o, n)?;
    let opts = ManageOptions { no_wait: o.no_wait, backup };
    let r = dev.delete_profile(n, &opts, &mut say)?;
    println!("deleted profile {}", n + 1);
    println!(
        "note: the firmware resets that profile's settings when its name is deleted (debounce and others went back to \
         their defaults, {} button slot(s) were set to their defaults); the profile no longer exists",
        r.slots_written
    );
    if r.switched_to_first {
        println!("the mouse is now on profile 1");
    }
    if let Some(p) = &r.backup_path {
        println!("a backup of the profile as it was is in {}", p.display());
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// macros

pub fn load_macro_file(path: &Path) -> Result<Macro, Error> {
    let len = std::fs::metadata(path)
        .map_err(|e| Error::Invalid(format!("cannot read {}: {e}", path.display())))?
        .len();
    if len > MAX_MACRO_FILE {
        return Err(Error::Invalid(format!("{} is {len} bytes: too big for a macro file", path.display())));
    }
    let bytes = std::fs::read(path).map_err(|e| Error::Invalid(format!("cannot read {}: {e}", path.display())))?;
    let text = decode_macro_text(&bytes).map_err(|why| Error::Invalid(format!("{}: {why}", path.display())))?;
    Macro::from_text(&text).map_err(|e| Error::Invalid(format!("{}: {e}", path.display())))
}

/// The text of a macro file. UTF-8 (with or without a byte order mark) only: a UTF-16
/// file, which Windows PowerShell 5 writes with `>` or Out-File, is named as such.
pub fn decode_macro_text(bytes: &[u8]) -> Result<String, String> {
    if bytes.starts_with(&[0xFF, 0xFE]) || bytes.starts_with(&[0xFE, 0xFF]) {
        return Err("the file is UTF-16 text; save it as UTF-8 (in PowerShell: Set-Content -Encoding utf8)".to_string());
    }
    String::from_utf8(bytes.to_vec())
        .map_err(|e| format!("the file is not valid UTF-8 text (bad byte at offset {}); save it as UTF-8", e.utf8_error().valid_up_to()))
}

pub fn exec_macro_list<T: Transport>(dev: &mut Device<T>) -> Result<(), Error> {
    let list = dev.list_macros()?;
    println!("{:>3}  {:<18} {:<14} EVENTS", "NO", "NAME", "PLAY");
    for (i, e) in list.iter().enumerate() {
        match e {
            MacroEntry::Empty => println!("{:>3}  -", i + 1),
            MacroEntry::Macro(m) => {
                println!("{:>3}  {:<18} {:<14} {}", i + 1, m.name, m.mode.text(), m.events.len())
            }
            MacroEntry::Damaged { name, why } => println!("{:>3}  {:<18} damaged: {why}", i + 1, name),
        }
    }
    Ok(())
}

fn require_macro<T: Transport>(dev: &mut Device<T>, n: usize) -> Result<Macro, Error> {
    match dev.read_macro(n)? {
        MacroEntry::Macro(m) => Ok(m),
        MacroEntry::Empty => Err(Error::Invalid(format!("macro {} is empty (no macro in that slot)", n + 1))),
        MacroEntry::Damaged { name, why } => {
            Err(Error::Invalid(format!("macro {} \"{name}\" cannot be read: {why}", n + 1)))
        }
    }
}

pub fn exec_macro_show<T: Transport>(dev: &mut Device<T>, n: usize) -> Result<(), Error> {
    let m = require_macro(dev, n)?;
    println!("# macro {} of {}: {} event(s), {} bytes", n + 1, macros::COUNT, m.events.len(), m.body_len());
    print!("{}", m.to_text());
    Ok(())
}

pub fn exec_macro_export<T: Transport>(dev: &mut Device<T>, o: &Options, n: usize, file: &Path) -> Result<(), Error> {
    let m = require_macro(dev, n)?;
    if file.exists() && !o.yes {
        return Err(Error::Invalid(format!("{} already exists; --yes overwrites it", file.display())));
    }
    std::fs::write(file, m.to_text())
        .map_err(|e| Error::Io(format!("cannot write {}: {e}", file.display())))?;
    println!("macro {} \"{}\" written to {}", n + 1, m.name, file.display());
    Ok(())
}

pub fn exec_macro_save<T: Transport>(dev: &mut Device<T>, o: &Options, n: usize, file: &Path) -> Result<(), Error> {
    let mut m = load_macro_file(file)?;
    if let Some(name) = &o.name {
        m.name = name.clone();
    }
    if m.name.trim().is_empty() {
        m.name = format!("Macro{}", n + 1);
    }
    // Everything that can be checked without the mouse, before it is touched.
    m.encode()?;
    let name = profile::encode_name(&m.name)?;
    if name.cut {
        println!("note: the name was longer than 16 bytes and will be cut to \"{}\"", name.text);
    }
    // A macro without events over one that a button uses: refused before any question.
    dev.refuse_empty_macro_in_use(n, &m)?;
    match dev.read_macro(n)? {
        MacroEntry::Empty => {}
        MacroEntry::Macro(old) => {
            if !o.yes && !confirm(&format!("Replace macro {} \"{}\" ({} events)?", n + 1, old.name, old.events.len())) {
                println!("cancelled, nothing was changed");
                return Ok(());
            }
        }
        MacroEntry::Damaged { name, .. } => {
            if !o.yes && !confirm(&format!("Replace the unreadable macro {} \"{name}\"?", n + 1)) {
                println!("cancelled, nothing was changed");
                return Ok(());
            }
        }
    }
    let r = dev.save_macro(n, &m, &mut say)?;
    println!(
        "macro {} \"{}\" saved: {} event(s), {} bytes, play {}; it read back right on attempt {} of {}",
        n + 1,
        name.text,
        m.events.len(),
        r.body_len,
        m.mode.text(),
        r.attempt,
        crate::macro_dev::SAVE_ATTEMPTS
    );
    if m.mode == macros::PlayMode::Toggle && m.events.iter().any(|e| e.wait_ms == 0) {
        println!("note: in toggle mode a wait of 0 was written as {} ms", macros::TOGGLE_MIN_WAIT);
    }
    Ok(())
}

pub fn exec_macro_delete<T: Transport>(dev: &mut Device<T>, o: &Options, n: usize) -> Result<(), Error> {
    if let MacroEntry::Macro(m) = dev.read_macro(n)? {
        if !o.yes && !confirm(&format!("Delete macro {} \"{}\" ({} events)?", n + 1, m.name, m.events.len())) {
            println!("cancelled, nothing was changed");
            return Ok(());
        }
    }
    let r = dev.delete_macro(n, &mut say)?;
    println!("macro {} deleted (it read back empty on attempt {} of {})", n + 1, r.attempt, crate::macro_dev::SAVE_ATTEMPTS);
    Ok(())
}

// ---------------------------------------------------------------------------
// pairing

/// The real terminal: lines to stdout, the answer from stdin.
pub struct CliPairHost;

impl PairHost for CliPairHost {
    /// A closed or broken stdout (`rvt pair | tool` where the tool exited) must not
    /// panic in the middle of a pairing: the line is dropped.
    fn say(&mut self, line: &str) {
        let mut out = io::stdout().lock();
        let _ = writeln!(out, "{line}");
        let _ = out.flush();
    }

    fn arm_interrupt(&mut self) {
        crate::cli::arm_interrupt();
    }

    fn interrupted(&mut self) -> bool {
        pairing::INTERRUPTED.load(std::sync::atomic::Ordering::SeqCst)
    }

    fn ask(&mut self, prompt: &str) -> Option<String> {
        let mut out = io::stdout().lock();
        let _ = write!(out, "{prompt}");
        let _ = out.flush();
        drop(out);
        let mut line = String::new();
        match io::stdin().lock().read_line(&mut line) {
            Ok(n) if n > 0 => Some(line),
            _ => None,
        }
    }

    fn random4(&mut self) -> [u8; 4] {
        pairing::random4()
    }
}

/// `pair`, `pair status` and `pair exit`, on a receiver channel.
pub fn exec_pair<P: ReceiverPort + ?Sized>(
    port: &mut P,
    cmd: &Command,
    host: &mut dyn PairHost,
    timing: &PairTiming,
) -> Result<(), Error> {
    match cmd {
        Command::PairStatus => {
            let s = pairing::status(port)?;
            print!("{}", pairing::render_status(&s));
            Ok(())
        }
        Command::PairExit => pairing::exit(port, timing, host),
        Command::Pair => pairing::pair(port, host, timing).map(|_| ()),
        _ => Err(Error::Usage("not a pairing command".to_string())),
    }
}
