//! Command line: hand-written argument parsing and output.

use crate::backup::{self, Backup};
use crate::device::{BackupPlan, CommitOutcome, Device, Event, FieldOutcome, WriteOptions};
use crate::cli_exec;
use crate::error::Error;
use crate::profile::{self, Profile};
use crate::protocol::{self, Link};
use crate::pairing::PairTiming;
use crate::settings::{self, Setting};
use crate::status;
use crate::transport::{hex, Transport};
use std::fmt::Display;
use std::io::{self, BufRead, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

pub const HELP: &str = "\
rvt - configure Rapoo VT-series mice without the vendor application

Usage: rvt [options] <command> [args]

Commands:
  list                      HID interfaces of connected Rapoo devices; marks the two rvt uses
  info                      link type, product ids, firmware versions, work mode
  status [--timeout S]      wait for one status report (default 8 s) and print it decoded
  get [--json] [--buttons]  read the profile and print every setting
  set KEY=VALUE ...         change settings and buttons (keys below)
  buttons [--json]          the ten buttons of the profile and what each does
  keys                      the key and media names that key:, combo:, keys: and media: accept
  profile list              the 8 profiles: name, existing or empty slot, which one is active
  profile switch N          switch the mouse to an existing profile
  profile create N NAME [--copy-from M]
                            fill an empty slot with a named profile; --copy-from copies all
                            settings and the ten buttons of profile M
  profile rename N NAME     rename an existing profile
  profile delete N          delete a profile (never profile 1). The firmware also resets that
                            profile's settings to their defaults; a backup is saved first
  macro list                the 12 macros: number, name, play mode, number of events
  macro show N              print macro N in the text format
  macro save N FILE [--name NAME]
                            save a macro from a text file into slot N (name line of the file
                            unless --name is given; with neither, the name is MacroN). Asks
                            before replacing a macro unless --yes. A file without events is
                            refused while a button of any profile uses that macro
  macro delete N            delete macro N (refused while a button of any profile uses it)
  macro export N FILE       write macro N to a text file; refuses to overwrite FILE unless --yes
  pair status               read-only: the receiver's work mode and radio address
  pair exit                 take the receiver out of pairing mode (the recovery command)
  pair                      pair the mouse with its receiver. UNTESTED ON REAL HARDWARE, see below
  backup [FILE]             write a backup of the profile
  restore FILE              apply the settings found in a backup (settings only: never
                            button slots, name or checksum); asks first unless --yes
  dump ADDR LEN             read-only hex dump (ADDR in hex, LEN decimal, at most 4096)
  help                      this text

Options:
  --profile N               profile 1..8 (default 1); for get, set, buttons, backup, restore
  --pid HEX                 USB product id of the device to use
  --link wired|wireless     default: wired when the product id is 0x4000 or above
  --dry-run                 read and validate, print the frames, send no write (set, restore)
  --no-wait                 do not wait for the mouse to save (not for macros and pairing)
  --no-backup               do not save a backup before the first write (only where one is made:
                            set, restore, profile create --copy-from, profile delete)
  --yes                     do not ask for confirmation; macro export overwrites an existing file
                            (never skips the word of 'pair')
  --name NAME               the name of a macro, for macro save
  --copy-from M             the profile to copy, for profile create
  -v, --verbose             print every frame sent and reply received, in hex

Keys for set (several per call):
  polling=125|250|500|1000|2000|4000|8000
  key-scan=1000|2000|4000|8000
  sensor-mode=office|balanced|firepower|hypercore|competitive|frenzy
                            for the polling rate in effect after this command; only the
                            modes the vendor software offers at that rate
  dpi-stage=N               active stage, 1-based, at most the enabled count
  dpi-stages=N              enabled count, 1..7
  dpi.N=V or dpi.N=X,Y      DPI of stage N (1..7)
  dpi-list=V1,V2,...        1 to 7 values: stages 1..k and the enabled count k
  lod=MM                    lift-off distance, 0.7 to 1.7 in steps of 0.1
  motion-sync=on|off  angle-snap=on|off  ripple=on|off  glass=on|off
  sensor-angle=-30..30
  debounce-press=0..32  debounce-release=0..32   (above 16 only even values)
  sleep=2..120              minutes
  rf-power=adaptive|max
  low-battery-light=on|off
  button.NAME=ACTION        NAME is left, middle, right, dpi-up, dpi-down, forward, back,
                            wheel-up, wheel-down or bottom. ACTION is one of:
                              left, right, middle, back, forward     a mouse button
                              key:NAME                               a keyboard key
                              combo:MOD+...+KEY[+KEY2]               e.g. combo:ctrl+c
                              keys:K1[+K2[+K3]]                      up to three keys together
                              media:NAME                             e.g. media:volume-up
                              dpi-up, dpi-down, dpi-cycle-up, dpi-cycle-down
                              sniper, fire, polling-switch, profile-next, receiver-next
                              macro:N                                macro 1..12 (it must exist)
                              wheel-up, wheel-down, wheel-left, wheel-right   wheel buttons only
                              disabled
                              default                                the button's own default
                            At least one button stays a plain left click; the two wheel buttons
                            take only wheel functions. Slots of buttons this mouse lacks are
                            never written. See 'rvt keys' for the key names.
DPI values: 50 to 30000 in multiples of 50. Stages and profiles are 1-based on the command line.

Macro files are plain text, one event per line ('#' starts a comment):
  name TEXT                 1 to 16 UTF-8 bytes
  play repeat N | once | toggle | held     N 1..65533; toggle: the button starts and stops it;
                                           held: plays while the button is held
  down KEY [WAIT]  up KEY [WAIT]           key press / release, WAIT ms (0..32767) after it
  mousedown BUTTON [WAIT]  mouseup BUTTON [WAIT]    left, right, middle, back, forward
  wheel up|down|left|right [WAIT]          one wheel step
  move X Y [WAIT]                          pointer move, -2048..2047
  tap KEY [HOLD [WAIT]]                    down, wait HOLD (default 20 ms), up, wait WAIT
  click BUTTON [HOLD [WAIT]]               the same for a mouse button
  wait MS                                  adds to the wait of the previous event
'macro show' and 'macro export' also print what a macro written by another tool can hold, so
that nothing read from the mouse is lost and the text parses back to the same macro:
  pointer BUTTONS X Y V H [WAIT]           a full pointer event; BUTTONS 0..255 (decimal or 0x..),
                                           X and Y whole numbers, V and H -128..127 (the wheel)
  rawdown CODE [WAIT]  rawup CODE [WAIT]   an event code this tool does not know (0xF5, 0xF6,
                                           0xF9..0xFF), kept as read
  a trailing 'flag' on wheel, move and pointer  keeps the press bit of the event as it was read
The file must be UTF-8 (a byte order mark is fine); a UTF-16 file is refused with a message.
A macro is at most 4080 bytes (about 1350 key events). In toggle mode a wait of 0 becomes 20 ms.
'macro save' reads the macro back after 4 s and saves it again when it did not stay (3 tries).

Pairing (pair, pair status, pair exit) talks only to the 2.4 GHz receiver, never to the mouse.
  WARNING: pairing has NOT been tried on real hardware. If it stops half way, the mouse loses
  its wireless link until pairing is run again. The mouse keeps working on its USB cable.
  'rvt pair' prints the steps, shows the receiver's current radio address and waits for you to
  type the word 'pair'; no option skips that. It needs exactly one receiver attached and the
  mouse's USB cable unplugged (it refuses to start while a Rapoo device is on a cable).
  Once the receiver is in pairing mode, every way out (a refused or unanswered frame, the wait
  running out, Ctrl+C, an internal error) sends A1 84 and checks that the receiver reads normal
  mode again; Ctrl+C is held back until then. Then it prints the state it reached and the
  command that recovers from it; 'rvt pair exit' always takes the receiver out of pairing mode.

Exit codes: 0 ok, 1 usage or validation error, 2 no device found, 3 device or protocol error.
";

// ---------------------------------------------------------------------------
// Argument parsing

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Options {
    /// The profile, 0-based inside the program; the command line takes 1..=8.
    pub profile: u8,
    pub pid: Option<u16>,
    pub link: Option<Link>,
    pub dry_run: bool,
    pub no_wait: bool,
    pub no_backup: bool,
    pub yes: bool,
    pub verbose: bool,
    pub json: bool,
    pub buttons: bool,
    /// Seconds, for `status`.
    pub timeout: Option<f64>,
    /// `--name`, for `macro save`.
    pub name: Option<String>,
    /// `--copy-from`, 0-based, for `profile create`.
    pub copy_from: Option<u8>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Command {
    Help,
    List,
    Info,
    Status,
    Get,
    Set(Vec<Setting>),
    Backup(Option<PathBuf>),
    Restore(PathBuf),
    Dump { addr: u32, len: usize },
    /// The ten buttons of the profile.
    Buttons,
    /// The key and media names.
    Keys,
    ProfileList,
    /// Profile numbers are 0-based here.
    ProfileSwitch(u8),
    ProfileCreate { index: u8, name: String },
    ProfileRename { index: u8, name: String },
    ProfileDelete(u8),
    MacroList,
    /// Macro numbers are 0-based here.
    MacroShow(usize),
    MacroSave { index: usize, file: PathBuf },
    MacroDelete(usize),
    MacroExport { index: usize, file: PathBuf },
    Pair,
    PairStatus,
    PairExit,
}

impl Command {
    /// Commands that talk to the receiver and not to the mouse.
    pub fn is_pairing(&self) -> bool {
        matches!(self, Command::Pair | Command::PairStatus | Command::PairExit)
    }

    /// Commands that change something in the mouse or the receiver.
    pub fn writes(&self) -> bool {
        matches!(
            self,
            Command::Set(_)
                | Command::Restore(_)
                | Command::ProfileSwitch(_)
                | Command::ProfileCreate { .. }
                | Command::ProfileRename { .. }
                | Command::ProfileDelete(_)
                | Command::MacroSave { .. }
                | Command::MacroDelete(_)
                | Command::Pair
                | Command::PairExit
        )
    }

    /// Commands of the new groups: they have no profile option and no dry run.
    fn takes_no_profile_option(&self) -> bool {
        !matches!(
            self,
            Command::Help
                | Command::List
                | Command::Info
                | Command::Status
                | Command::Get
                | Command::Set(_)
                | Command::Backup(_)
                | Command::Restore(_)
                | Command::Dump { .. }
                | Command::Buttons
        )
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Invocation {
    pub options: Options,
    pub command: Command,
}

fn usage(msg: impl Into<String>) -> Error {
    Error::Usage(msg.into())
}

/// A profile number as typed (1..=8), returned as the 0-based index.
fn parse_profile_number(text: &str, what: &str) -> Result<u8, Error> {
    text.trim()
        .parse::<u8>()
        .ok()
        .filter(|n| (1..=profile::COUNT).contains(n))
        .map(|n| n - 1)
        .ok_or_else(|| usage(format!("{what} '{text}' invalid: profiles are numbered 1 to {}", profile::COUNT)))
}

/// A macro number as typed (1..=12), returned as the 0-based index.
fn parse_macro_number(text: &str) -> Result<usize, Error> {
    text.trim()
        .parse::<usize>()
        .ok()
        .filter(|n| (1..=crate::macros::COUNT).contains(n))
        .map(|n| n - 1)
        .ok_or_else(|| usage(format!("macro number '{text}' invalid: use 1 to {}", crate::macros::COUNT)))
}

fn parse_hex_u32(text: &str, what: &str) -> Result<u32, Error> {
    let t = text.trim_start_matches("0x").trim_start_matches("0X");
    u32::from_str_radix(t, 16).map_err(|_| usage(format!("{what} '{text}' is not a hex number")))
}

/// A flag takes no value: `--yes=no` must not silently switch the flag on.
fn flag_only(name: &str, inline: &Option<String>) -> Result<(), Error> {
    match inline {
        Some(_) => Err(usage(format!("{name} takes no value"))),
        None => Ok(()),
    }
}

pub fn parse_args(args: &[String]) -> Result<Invocation, Error> {
    let mut o = Options::default();
    let mut positional: Vec<String> = Vec::new();
    // Options that only make sense for one command, checked after the command is known.
    let mut seen_json = false;
    let mut seen_buttons = false;
    let mut seen_timeout = false;
    let mut seen_profile = false;
    let mut seen_name = false;
    let mut seen_copy = false;

    let mut i = 0;
    while i < args.len() {
        let arg = &args[i];
        i += 1;
        if !arg.starts_with('-') || arg == "-" {
            positional.push(arg.clone());
            continue;
        }
        let (name, inline) = match arg.split_once('=') {
            Some((n, v)) if n.starts_with("--") => (n, Some(v.to_string())),
            _ => (arg.as_str(), None),
        };
        let mut value = |what: &str| -> Result<String, Error> {
            if let Some(v) = inline.clone() {
                return Ok(v);
            }
            let v = args.get(i).cloned().ok_or_else(|| usage(format!("{name} needs {what}")))?;
            i += 1;
            Ok(v)
        };
        match name {
            "-h" | "--help" => {
                flag_only(name, &inline)?;
                return Ok(Invocation {
                    options: o,
                    command: Command::Help,
                })
            }
            "--profile" => {
                let v = value("a profile number")?;
                o.profile = parse_profile_number(&v, "--profile")?;
                seen_profile = true;
            }
            "--name" => {
                o.name = Some(value("a name")?);
                seen_name = true;
            }
            "--copy-from" => {
                let v = value("a profile number")?;
                o.copy_from = Some(parse_profile_number(&v, "--copy-from")?);
                seen_copy = true;
            }
            "--pid" => {
                let v = value("a hex product id")?;
                let n = parse_hex_u32(&v, "--pid")?;
                o.pid = Some(u16::try_from(n).map_err(|_| usage(format!("--pid '{v}' does not fit 16 bits")))?);
            }
            "--link" => {
                let v = value("wired or wireless")?;
                o.link = Some(match v.as_str() {
                    "wired" => Link::Wired,
                    "wireless" => Link::Wireless,
                    _ => return Err(usage(format!("--link '{v}' invalid: use wired or wireless"))),
                });
            }
            "--timeout" => {
                let v = value("seconds")?;
                let secs: f64 = v.parse().map_err(|_| usage(format!("--timeout '{v}' is not a number")))?;
                if !secs.is_finite() || secs <= 0.0 || secs > 3600.0 {
                    return Err(usage(format!("--timeout '{v}' invalid: use more than 0 and at most 3600 seconds")));
                }
                o.timeout = Some(secs);
                seen_timeout = true;
            }
            "--dry-run" => {
                flag_only(name, &inline)?;
                o.dry_run = true;
            }
            "--no-wait" => {
                flag_only(name, &inline)?;
                o.no_wait = true;
            }
            "--no-backup" => {
                flag_only(name, &inline)?;
                o.no_backup = true;
            }
            "--yes" | "-y" => {
                flag_only(name, &inline)?;
                o.yes = true;
            }
            "-v" | "--verbose" => {
                flag_only(name, &inline)?;
                o.verbose = true;
            }
            "--json" => {
                flag_only(name, &inline)?;
                o.json = true;
                seen_json = true;
            }
            "--buttons" => {
                flag_only(name, &inline)?;
                o.buttons = true;
                seen_buttons = true;
            }
            _ => return Err(usage(format!("unknown option '{arg}'"))),
        }
    }

    let Some(name) = positional.first().cloned() else {
        return Err(usage("no command given"));
    };
    let rest = &positional[1..];
    let no_args = |cmd: &str| -> Result<(), Error> {
        if rest.is_empty() {
            Ok(())
        } else {
            Err(usage(format!("{cmd} takes no arguments, got '{}'", rest[0])))
        }
    };
    let command = match name.as_str() {
        "help" => Command::Help,
        "list" => {
            no_args("list")?;
            Command::List
        }
        "info" => {
            no_args("info")?;
            Command::Info
        }
        "status" => {
            no_args("status")?;
            Command::Status
        }
        "get" => {
            no_args("get")?;
            Command::Get
        }
        "set" => {
            if rest.is_empty() {
                return Err(usage("set needs at least one KEY=VALUE"));
            }
            let parsed = rest
                .iter()
                .map(|a| settings::parse_setting(a))
                .collect::<Result<Vec<_>, _>>()?;
            settings::check_duplicates(&parsed)?;
            Command::Set(parsed)
        }
        "backup" => match rest {
            [] => Command::Backup(None),
            [file] => Command::Backup(Some(PathBuf::from(file))),
            _ => return Err(usage("backup takes at most one FILE")),
        },
        "restore" => match rest {
            [file] => Command::Restore(PathBuf::from(file)),
            _ => return Err(usage("restore needs exactly one FILE")),
        },
        "dump" => match rest {
            [addr, len] => {
                let addr = parse_hex_u32(addr, "ADDR")?;
                let len: usize = len
                    .parse()
                    .map_err(|_| usage(format!("LEN '{len}' is not a decimal number")))?;
                if !(1..=4096).contains(&len) {
                    return Err(usage(format!("LEN {len} invalid: use 1 to 4096")));
                }
                if u64::from(addr) + len as u64 > u64::from(u32::MAX) + 1 {
                    return Err(usage("ADDR + LEN runs past the 32-bit address space"));
                }
                Command::Dump { addr, len }
            }
            _ => return Err(usage("dump needs ADDR (hex) and LEN (decimal)")),
        },
        "buttons" => {
            no_args("buttons")?;
            Command::Buttons
        }
        "keys" => {
            no_args("keys")?;
            Command::Keys
        }
        "profile" => match rest {
            [] => return Err(usage("profile needs list, switch N, create N NAME, rename N NAME or delete N")),
            [sub, args @ ..] => match (sub.as_str(), args) {
                ("list", []) => Command::ProfileList,
                ("list", _) => return Err(usage("profile list takes no arguments")),
                ("switch", [n]) => Command::ProfileSwitch(parse_profile_number(n, "profile")?),
                ("switch", _) => return Err(usage("profile switch needs one profile number, 1 to 8")),
                ("delete", [n]) => Command::ProfileDelete(parse_profile_number(n, "profile")?),
                ("delete", _) => return Err(usage("profile delete needs one profile number, 1 to 8")),
                ("create", [n, words @ ..]) if !words.is_empty() => Command::ProfileCreate {
                    index: parse_profile_number(n, "profile")?,
                    name: words.join(" "),
                },
                ("create", _) => return Err(usage("profile create needs a profile number and a name")),
                ("rename", [n, words @ ..]) if !words.is_empty() => Command::ProfileRename {
                    index: parse_profile_number(n, "profile")?,
                    name: words.join(" "),
                },
                ("rename", _) => return Err(usage("profile rename needs a profile number and a name")),
                (other, _) => return Err(usage(format!("unknown profile command '{other}'"))),
            },
        },
        "macro" => match rest {
            [] => return Err(usage("macro needs list, show N, save N FILE, delete N or export N FILE")),
            [sub, args @ ..] => match (sub.as_str(), args) {
                ("list", []) => Command::MacroList,
                ("list", _) => return Err(usage("macro list takes no arguments")),
                ("show", [n]) => Command::MacroShow(parse_macro_number(n)?),
                ("show", _) => return Err(usage("macro show needs one macro number, 1 to 12")),
                ("delete", [n]) => Command::MacroDelete(parse_macro_number(n)?),
                ("delete", _) => return Err(usage("macro delete needs one macro number, 1 to 12")),
                ("save", [n, file]) => Command::MacroSave { index: parse_macro_number(n)?, file: PathBuf::from(file) },
                ("save", _) => return Err(usage("macro save needs a macro number and a FILE")),
                ("export", [n, file]) => {
                    Command::MacroExport { index: parse_macro_number(n)?, file: PathBuf::from(file) }
                }
                ("export", _) => return Err(usage("macro export needs a macro number and a FILE")),
                (other, _) => return Err(usage(format!("unknown macro command '{other}'"))),
            },
        },
        "pair" => match rest {
            [] => Command::Pair,
            [w] if w == "status" => Command::PairStatus,
            [w] if w == "exit" => Command::PairExit,
            [other, ..] => return Err(usage(format!("unknown pair command '{other}': use pair, pair status or pair exit"))),
        },
        other => return Err(usage(format!("unknown command '{other}'"))),
    };
    if command.takes_no_profile_option() {
        if seen_profile {
            return Err(usage("--profile does not apply to this command (profile numbers are arguments of profile ...)"));
        }
        if o.dry_run {
            return Err(usage("--dry-run is not available for this command: it always acts on the mouse"));
        }
    }
    if command.is_pairing() {
        if o.yes {
            return Err(usage("--yes does not apply to pairing: the word that starts it cannot be skipped"));
        }
        if o.pid.is_some() || o.link.is_some() {
            return Err(usage("--pid and --link do not apply to pairing: it talks only to the receiver"));
        }
        if o.no_backup || o.no_wait {
            return Err(usage("--no-backup and --no-wait do not apply to pairing"));
        }
    }
    // Flags that would be accepted and then do nothing are refused.
    if matches!(
        command,
        Command::MacroList
            | Command::MacroShow(_)
            | Command::MacroSave { .. }
            | Command::MacroDelete(_)
            | Command::MacroExport { .. }
    ) && (o.no_wait || o.no_backup)
    {
        return Err(usage(
            "--no-wait and --no-backup do not apply to macros: a macro is read back after 4 s and saved again by itself",
        ));
    }
    if matches!(command, Command::ProfileList | Command::ProfileSwitch(_) | Command::ProfileRename { .. }) && o.no_backup {
        return Err(usage("--no-backup does not apply to this command: it saves no backup"));
    }
    if command == Command::ProfileList && o.no_wait {
        return Err(usage("--no-wait does not apply to profile list: it writes nothing"));
    }
    if seen_name && !matches!(command, Command::MacroSave { .. }) {
        return Err(usage("--name belongs to macro save"));
    }
    if seen_copy && !matches!(command, Command::ProfileCreate { .. }) {
        return Err(usage("--copy-from belongs to profile create"));
    }
    if seen_buttons && command != Command::Get {
        return Err(usage("--buttons belongs to the get command"));
    }
    if seen_json && !matches!(command, Command::Get | Command::Buttons) {
        return Err(usage("--json belongs to the get and buttons commands"));
    }
    if seen_timeout && command != Command::Status {
        return Err(usage("--timeout belongs to the status command"));
    }
    Ok(Invocation { options: o, command })
}

// ---------------------------------------------------------------------------
// Backend: the real HID transport on Windows, nothing elsewhere

pub struct ListEntry {
    pub product_id: u16,
    pub product: String,
    pub usage_page: u16,
    pub usage: u16,
    pub input_len: u16,
    pub output_len: u16,
    pub feature_len: u16,
    pub note: &'static str,
    pub path: String,
}

#[cfg(windows)]
mod backend {
    use super::ListEntry;
    use crate::error::Error;
    use crate::hid_windows::{self as hid, Role};
    use crate::pairing::{LoggingPort, ReceiverPort};
    use crate::transport::{LoggingTransport, Transport};

    pub struct Opened {
        pub transport: Box<dyn Transport>,
        pub pid: u16,
    }

    pub fn open(pid: Option<u16>, verbose: bool) -> Result<Opened, Error> {
        let (transport, pid) = hid::open(pid)?;
        let transport: Box<dyn Transport> = if verbose {
            Box::new(LoggingTransport::new(transport))
        } else {
            Box::new(transport)
        };
        Ok(Opened { transport, pid })
    }

    pub fn open_receiver(verbose: bool) -> Result<Box<dyn ReceiverPort>, Error> {
        let rx = hid::open_receiver()?;
        Ok(if verbose { Box::new(LoggingPort::new(rx)) } else { Box::new(rx) })
    }

    pub fn list() -> Result<Vec<ListEntry>, Error> {
        Ok(hid::list_interfaces()?
            .into_iter()
            .map(|i| ListEntry {
                note: match i.role() {
                    Some(Role::Command) => "rvt: command channel",
                    Some(Role::Status) => "rvt: status reports",
                    None => "",
                },
                product_id: i.product_id,
                product: i.product,
                usage_page: i.usage_page,
                usage: i.usage,
                input_len: i.input_len,
                output_len: i.output_len,
                feature_len: i.feature_len,
                path: i.path,
            })
            .collect())
    }

    pub fn vendor_app_running() -> bool {
        hid::vendor_app_running()
    }

    /// Ctrl+C stops ending the process: it is reported to the pairing instead.
    pub fn arm_interrupt() {
        if !hid::install_interrupt_handler() {
            eprintln!("warning: could not take over Ctrl+C; if you press it, run 'rvt pair exit' afterwards");
        }
    }
}

#[cfg(not(windows))]
mod backend {
    use super::ListEntry;
    use crate::error::Error;
    use crate::pairing::ReceiverPort;
    use crate::transport::Transport;

    pub struct Opened {
        pub transport: Box<dyn Transport>,
        pub pid: u16,
    }

    pub fn open(_pid: Option<u16>, _verbose: bool) -> Result<Opened, Error> {
        Err(Error::NoDevice("rvt only supports Windows".to_string()))
    }

    pub fn open_receiver(_verbose: bool) -> Result<Box<dyn ReceiverPort>, Error> {
        Err(Error::NoDevice("rvt only supports Windows".to_string()))
    }

    pub fn list() -> Result<Vec<ListEntry>, Error> {
        Err(Error::NoDevice("rvt only supports Windows".to_string()))
    }

    pub fn vendor_app_running() -> bool {
        false
    }

    pub fn arm_interrupt() {}
}

/// See `backend::arm_interrupt`.
pub(crate) fn arm_interrupt() {
    backend::arm_interrupt();
}

// ---------------------------------------------------------------------------
// Entry point

/// Run with the arguments after the program name. Returns the exit code.
pub fn run(args: Vec<String>) -> i32 {
    match run_inner(&args) {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("rvt: {e}");
            if matches!(e, Error::Usage(_)) {
                eprintln!("try 'rvt help'");
            }
            e.exit_code()
        }
    }
}

fn run_inner(args: &[String]) -> Result<(), Error> {
    let inv = parse_args(args)?;
    let o = &inv.options;
    match &inv.command {
        Command::Help => {
            print!("{HELP}");
            Ok(())
        }
        Command::List => cmd_list(o),
        Command::Keys => {
            print!("{}", crate::keys::render_table());
            Ok(())
        }
        cmd if cmd.is_pairing() => {
            warn_if_vendor_app_runs();
            let mut port = backend::open_receiver(o.verbose)?;
            cli_exec::exec_pair(&mut *port, cmd, &mut cli_exec::CliPairHost, &PairTiming::VENDOR).map(|_| ())
        }
        cmd => {
            // Fail on a bad backup or macro file before the device is touched.
            let backup = match cmd {
                Command::Restore(path) => Some(backup::load(path)?),
                _ => None,
            };
            if let Command::MacroSave { file, .. } = cmd {
                cli_exec::load_macro_file(file)?;
            }
            if cmd.writes() {
                warn_if_vendor_app_runs();
            }
            let opened = backend::open(o.pid, o.verbose)?;
            let link = o.link.unwrap_or_else(|| Link::default_for_pid(opened.pid));
            let mut dev = Device::new(opened.transport, link);
            execute(&mut dev, o, cmd, backup.as_ref(), opened.pid)
        }
    }
}

fn warn_if_vendor_app_runs() {
    if backend::vendor_app_running() {
        eprintln!(
            "warning: the vendor application (A HUB.exe) is running; two programs sending commands at once can mix up replies"
        );
    }
}

/// Run a device command. `backup` is the loaded file for `restore`.
pub fn execute<T: Transport>(
    dev: &mut Device<T>,
    o: &Options,
    cmd: &Command,
    backup: Option<&Backup>,
    usb_pid: u16,
) -> Result<(), Error> {
    match cmd {
        Command::Info => exec_info(dev, usb_pid),
        Command::Status => exec_status(dev, o),
        Command::Get => exec_get(dev, o),
        Command::Set(settings) => exec_set(dev, o, settings),
        Command::Backup(path) => exec_backup(dev, o, path.as_deref()),
        Command::Restore(_) => match backup {
            Some(b) => exec_restore(dev, o, b),
            None => Err(Error::Usage("restore needs a backup file".to_string())),
        },
        Command::Dump { addr, len } => exec_dump(dev, *addr, *len),
        Command::Buttons => cli_exec::exec_buttons(dev, o),
        Command::ProfileList => cli_exec::exec_profile_list(dev),
        Command::ProfileSwitch(n) => cli_exec::exec_profile_switch(dev, o, *n),
        Command::ProfileCreate { index, name } => cli_exec::exec_profile_create(dev, o, *index, name),
        Command::ProfileRename { index, name } => cli_exec::exec_profile_rename(dev, o, *index, name),
        Command::ProfileDelete(n) => cli_exec::exec_profile_delete(dev, o, *n),
        Command::MacroList => cli_exec::exec_macro_list(dev),
        Command::MacroShow(n) => cli_exec::exec_macro_show(dev, *n),
        Command::MacroSave { index, file } => cli_exec::exec_macro_save(dev, o, *index, file),
        Command::MacroDelete(n) => cli_exec::exec_macro_delete(dev, o, *n),
        Command::MacroExport { index, file } => cli_exec::exec_macro_export(dev, o, *index, file),
        Command::Help | Command::List | Command::Keys => Ok(()),
        Command::Pair | Command::PairStatus | Command::PairExit => Err(Error::Usage(
            "pairing talks to the receiver, not to the mouse: it has its own channel".to_string(),
        )),
    }
}

pub(crate) fn unix_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

// ---------------------------------------------------------------------------
// Commands

fn cmd_list(o: &Options) -> Result<(), Error> {
    let entries = backend::list()?;
    if entries.is_empty() {
        return Err(Error::NoDevice(
            "no Rapoo HID interfaces found (is the receiver plugged in or the mouse on its cable?)".to_string(),
        ));
    }
    println!(
        "{:<8} {:<11} {:>4} {:>4} {:>5}  {:<28} NOTE",
        "PID", "USAGE", "IN", "OUT", "FEAT", "PRODUCT"
    );
    for e in &entries {
        println!(
            "{:<8} {:04X}:{:04X}   {:>4} {:>4} {:>5}  {:<28} {}",
            format!("{:#06x}", e.product_id),
            e.usage_page,
            e.usage,
            e.input_len,
            e.output_len,
            e.feature_len,
            e.product,
            e.note
        );
        if o.verbose && !e.path.is_empty() {
            println!("           {}", e.path);
        }
    }
    Ok(())
}

fn exec_info<T: Transport>(dev: &mut Device<T>, usb_pid: u16) -> Result<(), Error> {
    let info = dev.info()?;
    let link = match info.link {
        Link::Wireless => "wireless (2.4 GHz receiver)",
        Link::Wired => "wired (USB cable)",
    };
    println!("link:                {link}");
    println!("USB product id:      {usb_pid:#06x}");
    println!("mouse product id:    {:#06x}", info.mouse_pid);
    println!("mouse firmware:      {}", protocol::format_version(u32::from(info.mouse_version)));
    match info.receiver {
        Some(r) => {
            println!("receiver product id: {:#06x}", r.product_id);
            println!(
                "receiver firmware:   {} (B0 00) and {} (B0 01)",
                protocol::format_version(u32::from(r.image0)),
                protocol::format_version(u32::from(r.image1))
            );
        }
        None if info.link == Link::Wireless => println!("receiver:            no answer to B0 00 / B0 01"),
        None => {}
    }
    match info.work_mode {
        0 => println!("work mode:           normal"),
        n => println!("work mode:           {n} (not documented)"),
    }
    Ok(())
}

fn exec_status<T: Transport>(dev: &mut Device<T>, o: &Options) -> Result<(), Error> {
    let secs = o.timeout.unwrap_or(8.0);
    match dev.transport_mut().read_status(Duration::from_secs_f64(secs))? {
        Some(report) => {
            println!("{}", status::parse(&report)?);
            Ok(())
        }
        None => Err(Error::NoReply(format!(
            "no status report within {secs} s (the mouse sends one about every 3 s)"
        ))),
    }
}

fn exec_get<T: Transport>(dev: &mut Device<T>, o: &Options) -> Result<(), Error> {
    let block = dev.read_profile(o.profile)?;
    let p = Profile::decode(&block)?;
    if o.json {
        println!("{}", render_json(&p, o.profile + 1, o.buttons));
    } else {
        print!("{}", render_text(&p, o.profile + 1, o.buttons));
    }
    if !p.checksum_ok() {
        eprintln!(
            "warning: stored checksum {:#010x} differs from the computed {:#010x}; a change may be waiting to be saved",
            p.stored_checksum, p.computed_checksum
        );
    }
    Ok(())
}

fn exec_set<T: Transport>(dev: &mut Device<T>, o: &Options, settings: &[Setting]) -> Result<(), Error> {
    let block = dev.read_profile(o.profile)?;
    let current = Profile::decode(&block)?;
    if !current.checksum_ok() {
        eprintln!("warning: the profile checksum does not match its contents; a change may still be waiting to be saved");
    }
    let plan = settings::plan_with(&current, settings, &mut |i| dev.macro_state(usize::from(i)))?;
    for note in &plan.notes {
        println!("note: {note}");
    }
    run_writes(dev, o, &plan.writes)
}

/// Shared by `set` and `restore`: the write procedure with its progress output.
pub(crate) fn run_writes<T: Transport>(dev: &mut Device<T>, o: &Options, writes: &[profile::FieldWrite]) -> Result<(), Error> {
    let backup = if o.no_backup || o.dry_run || writes.is_empty() {
        None
    } else {
        let info = dev.mouse_info()?;
        let now = unix_now();
        Some(BackupPlan {
            path: backup::default_path(o.profile + 1, now),
            created: now,
            mouse_pid: Some(info.product_id),
            firmware: Some(protocol::format_version(u32::from(info.version))),
        })
    };
    let opts = WriteOptions {
        profile: o.profile,
        dry_run: o.dry_run,
        no_wait: o.no_wait,
        backup,
    };
    let report = dev.apply(writes, &opts, &mut print_event)?;

    let written = report.results.iter().filter(|r| r.outcome == FieldOutcome::Written).count();
    let unchanged = report.results.iter().filter(|r| r.outcome == FieldOutcome::Unchanged).count();
    if o.dry_run {
        println!("dry run: nothing was written");
    } else if written == 0 {
        println!("nothing to change: the mouse already has these settings");
    } else {
        println!("{written} field(s) written, {unchanged} unchanged");
    }
    match report.commit {
        CommitOutcome::Skipped if written > 0 => println!("not waiting for the mouse to save (--no-wait)"),
        CommitOutcome::Skipped => {}
        CommitOutcome::Reached { expected } => {
            println!("saved: the profile checksum reached the expected {expected:#010x}")
        }
        CommitOutcome::Unconfirmable { checksum } => eprintln!(
            "warning: cannot confirm the save by checksum: the changes cancel out byte for byte, so the checksum stays {checksum:#010x}; \
             keep the mouse powered and in range for about 3 s so it can save"
        ),
        CommitOutcome::TimedOut { expected, last_seen } => {
            let seen = last_seen.map_or("no reading".to_string(), |c| format!("{c:#010x}"));
            eprintln!(
                "warning: the profile checksum did not reach the expected {expected:#010x} within 8 s (last seen: {seen}); \
                 the mouse may still be saving, or the change may not have been stored"
            );
        }
    }
    Ok(())
}

pub(crate) fn print_event(ev: Event<'_>) {
    match ev {
        Event::BackupSaved(path) => println!("backup saved: {}", path.display()),
        Event::WaitingForCommit => println!("waiting for the mouse to save (checks every 0.5 s, up to 8 s)..."),
        Event::Field(r) => {
            let label = profile::field_label(r.write.offset, r.write.bytes.len());
            let new = profile::describe_field(r.write.offset, &r.write.bytes);
            let old = profile::describe_field(r.write.offset, &r.old);
            match &r.outcome {
                FieldOutcome::Unchanged => println!("{label}: unchanged ({new})"),
                FieldOutcome::WouldWrite(frame) => {
                    println!("{label}: {old} -> {new} (dry run, not sent)");
                    println!("  frame: {}", hex(frame));
                }
                FieldOutcome::Written => println!("{label}: {old} -> {new} written, read back OK"),
            }
        }
    }
}

fn exec_backup<T: Transport>(dev: &mut Device<T>, o: &Options, file: Option<&Path>) -> Result<(), Error> {
    let block = dev.read_profile(o.profile)?;
    let info = dev.mouse_info()?;
    let now = unix_now();
    let b = Backup {
        profile: o.profile,
        created: now,
        mouse_pid: Some(info.product_id),
        firmware: Some(protocol::format_version(u32::from(info.version))),
        block,
    };
    let written = match file {
        Some(path) => backup::save(path, &b, true)?,
        None => backup::save(&backup::default_path(o.profile + 1, now), &b, false)?,
    };
    println!("backup saved: {}", written.display());
    Ok(())
}

pub(crate) fn confirm(prompt: &str) -> bool {
    print!("{prompt} [y/N] ");
    let _ = io::stdout().flush();
    let mut line = String::new();
    match io::stdin().lock().read_line(&mut line) {
        Ok(n) if n > 0 => matches!(line.trim().to_ascii_lowercase().as_str(), "y" | "yes"),
        _ => false,
    }
}

fn exec_restore<T: Transport>(dev: &mut Device<T>, o: &Options, b: &Backup) -> Result<(), Error> {
    if b.profile != o.profile {
        eprintln!(
            "note: the backup is of profile {} and is being applied to profile {} (change with --profile)",
            b.profile + 1,
            o.profile + 1
        );
    }
    if profile::checksum(&b.block) != u32::from_le_bytes([b.block[1020], b.block[1021], b.block[1022], b.block[1023]]) {
        eprintln!("warning: the checksum stored in the backup does not match its contents; it was probably taken while a change was being saved");
    }
    let current = dev.read_profile(o.profile)?;
    let plan = settings::plan_restore(&current, &b.block)?;
    if plan.writes.is_empty() {
        println!("nothing to restore: the profile already holds these settings");
        return Ok(());
    }
    println!("{} setting(s) differ from the backup:", plan.writes.len());
    for w in &plan.writes {
        let a = usize::from(w.offset);
        let old = profile::describe_field(w.offset, &current[a..a + w.bytes.len()]);
        let new = profile::describe_field(w.offset, &w.bytes);
        println!("  {}: {old} -> {new}", profile::field_label(w.offset, w.bytes.len()));
    }
    if !o.yes && !o.dry_run && !confirm(&format!("Apply these to profile {}?", o.profile + 1)) {
        println!("cancelled, nothing was written");
        return Ok(());
    }
    run_writes(dev, o, &plan.writes)
}

fn exec_dump<T: Transport>(dev: &mut Device<T>, addr: u32, len: usize) -> Result<(), Error> {
    let mut data = Vec::new();
    let result = dev.read_mem_into(addr, len, &mut data);
    for (i, line) in data.chunks(16).enumerate() {
        let bytes: Vec<String> = line.iter().map(|b| format!("{b:02X}")).collect();
        let text: String = line
            .iter()
            .map(|&b| if (0x20..0x7F).contains(&b) { b as char } else { '.' })
            .collect();
        println!("{:08X}: {:<47}  {text}", u64::from(addr) + (i * 16) as u64, bytes.join(" "));
    }
    match result {
        Ok(()) => Ok(()),
        Err(Error::NoReply(_)) => {
            let at = u64::from(addr) + data.len() as u64;
            Err(Error::NoReply(format!(
                "no reply for the chunk at {at:#06x}; dump stopped after {} of {len} byte(s) (the address may be unmapped)",
                data.len()
            )))
        }
        Err(e) => Err(e),
    }
}

// ---------------------------------------------------------------------------
// Rendering of `get`

fn kv(s: &mut String, key: &str, value: impl Display) {
    s.push_str(&format!("{key:<19}{value}\n"));
}

fn onoff(b: bool) -> &'static str {
    if b {
        "on"
    } else {
        "off"
    }
}

fn hz_or_unknown(hz: Option<u32>, code: u8) -> String {
    hz.map_or_else(|| format!("unknown (code {code:#04x})"), |h| format!("{h} Hz"))
}

pub fn render_text(p: &Profile, profile_no: u8, buttons: bool) -> String {
    let mut s = String::new();
    kv(&mut s, "profile:", profile_no);
    kv(&mut s, "name:", &p.name);
    kv(&mut s, "polling:", hz_or_unknown(p.polling_hz, p.polling_code));
    kv(&mut s, "key-scan:", hz_or_unknown(p.key_scan_hz, p.key_scan_code));
    match (p.polling_index(), p.sensor_mode_in_effect()) {
        (Some(i), Some(m)) => kv(
            &mut s,
            "sensor-mode:",
            format!("{} (slot of {} Hz)", profile::sensor_mode_name(m), profile::POLLING[i].1),
        ),
        _ => kv(&mut s, "sensor-mode:", "unknown (polling rate not recognised)"),
    }
    kv(
        &mut s,
        "lod:",
        p.lod_tenths()
            .map_or_else(|| format!("unknown (index {})", p.lod_index), |t| format!("{} mm", profile::format_tenths(t))),
    );
    kv(&mut s, "motion-sync:", onoff(p.motion_sync));
    kv(&mut s, "dpi-stages:", format!("{} enabled", p.stages_enabled));
    kv(&mut s, "dpi-stage:", format!("{} active", u16::from(p.active_stage) + 1));
    for i in 0..profile::DPI_STAGES {
        let value = if p.dpi_x[i] == p.dpi_y[i] {
            p.dpi_x[i].to_string()
        } else {
            format!("{},{}", p.dpi_x[i], p.dpi_y[i])
        };
        let mut notes = String::new();
        if i >= usize::from(p.stages_enabled) {
            notes.push_str(" (disabled)");
        }
        if i == usize::from(p.active_stage) {
            notes.push_str(" (active)");
        }
        kv(&mut s, &format!("dpi.{}:", i + 1), format!("{value}{notes}"));
    }
    kv(&mut s, "debounce-press:", format!("{} ms", p.debounce_press_ms));
    kv(&mut s, "debounce-release:", format!("{} ms", p.debounce_release_ms));
    kv(&mut s, "sleep:", format!("{} min", p.sleep_minutes));
    kv(&mut s, "angle-snap:", onoff(p.angle_snapping));
    kv(&mut s, "ripple:", onoff(p.ripple));
    kv(&mut s, "sensor-angle:", format!("{} deg", p.sensor_angle));
    kv(&mut s, "glass:", onoff(p.glass));
    kv(&mut s, "rf-power:", p.radio_power.name());
    kv(&mut s, "low-battery-light:", onoff(p.low_battery_light));
    let modes: Vec<String> = profile::POLLING
        .iter()
        .enumerate()
        .map(|(i, &(_, hz))| format!("{hz} Hz {}", profile::sensor_mode_name(p.sensor_modes[i])))
        .collect();
    kv(&mut s, "sensor modes:", modes.join(", "));
    kv(
        &mut s,
        "checksum:",
        format!(
            "{:#010x} stored, {:#010x} computed ({})",
            p.stored_checksum,
            p.computed_checksum,
            if p.checksum_ok() { "match" } else { "MISMATCH" }
        ),
    );
    if buttons {
        s.push_str("buttons:\n");
        for (i, slot) in p.buttons.iter().enumerate() {
            let name = profile::button_slot_name(i).map_or(String::new(), |n| format!(" ({n})"));
            s.push_str(&format!(
                "  slot {i:>2}{name:<16} {}  {}\n",
                hex(slot),
                crate::buttons::describe(i, *slot)
            ));
        }
    }
    s
}

pub(crate) fn json_str(s: &str) -> String {
    let mut o = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => o.push_str("\\\""),
            '\\' => o.push_str("\\\\"),
            '\n' => o.push_str("\\n"),
            '\r' => o.push_str("\\r"),
            '\t' => o.push_str("\\t"),
            c if (c as u32) < 0x20 => o.push_str(&format!("\\u{:04x}", c as u32)),
            c => o.push(c),
        }
    }
    o.push('"');
    o
}

fn json_opt<T: Display>(v: Option<T>) -> String {
    v.map_or_else(|| "null".to_string(), |v| v.to_string())
}

fn json_list<T: Display>(v: &[T]) -> String {
    format!("[{}]", v.iter().map(|x| x.to_string()).collect::<Vec<_>>().join(", "))
}

pub fn render_json(p: &Profile, profile_no: u8, buttons: bool) -> String {
    let mut f: Vec<String> = Vec::new();
    let mut add = |k: &str, v: String| f.push(format!("  \"{k}\": {v}"));
    add("profile", profile_no.to_string());
    add("name", json_str(&p.name));
    add("polling_hz", json_opt(p.polling_hz));
    add("key_scan_hz", json_opt(p.key_scan_hz));
    add(
        "sensor_mode",
        p.sensor_mode_in_effect()
            .map_or("null".to_string(), |m| json_str(&profile::sensor_mode_name(m))),
    );
    let modes: Vec<String> = profile::POLLING
        .iter()
        .enumerate()
        .map(|(i, &(_, hz))| {
            format!(
                "{{\"polling_hz\": {hz}, \"mode\": {}}}",
                json_str(&profile::sensor_mode_name(p.sensor_modes[i]))
            )
        })
        .collect();
    add("sensor_modes", format!("[{}]", modes.join(", ")));
    add("lift_off_mm", p.lod_tenths().map_or("null".to_string(), profile::format_tenths));
    add("motion_sync", p.motion_sync.to_string());
    add("dpi_x", json_list(&p.dpi_x));
    add("dpi_y", json_list(&p.dpi_y));
    add("dpi_stages_enabled", p.stages_enabled.to_string());
    add("dpi_active_stage", (u16::from(p.active_stage) + 1).to_string());
    add("debounce_press_ms", p.debounce_press_ms.to_string());
    add("debounce_release_ms", p.debounce_release_ms.to_string());
    add("sleep_minutes", p.sleep_minutes.to_string());
    add("angle_snap", p.angle_snapping.to_string());
    add("ripple", p.ripple.to_string());
    add("sensor_angle", p.sensor_angle.to_string());
    add("glass", p.glass.to_string());
    add("rf_power", json_str(&p.radio_power.name()));
    add("low_battery_light", p.low_battery_light.to_string());
    add("checksum_stored", json_str(&format!("{:#010x}", p.stored_checksum)));
    add("checksum_computed", json_str(&format!("{:#010x}", p.computed_checksum)));
    add("checksum_ok", p.checksum_ok().to_string());
    if buttons {
        let slots: Vec<String> = p
            .buttons
            .iter()
            .enumerate()
            .map(|(i, slot)| {
                format!(
                    "    {{\"slot\": {i}, \"name\": {}, \"bytes\": {}, \"description\": {}}}",
                    profile::button_slot_name(i).map_or("null".to_string(), json_str),
                    json_str(&hex(slot)),
                    json_str(&crate::buttons::describe(i, *slot))
                )
            })
            .collect();
        add("buttons", format!("[\n{}\n  ]", slots.join(",\n")));
    }
    format!("{{\n{}\n}}", f.join(",\n"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fake::Fake;

    const FIXTURE: &[u8] = include_bytes!("../tests/fixtures/vt7max_profile0.bin");

    fn args(a: &[&str]) -> Vec<String> {
        a.iter().map(|s| s.to_string()).collect()
    }

    fn parse(a: &[&str]) -> Result<Invocation, Error> {
        parse_args(&args(a))
    }

    #[test]
    fn simple_commands() {
        assert_eq!(parse(&["list"]).unwrap().command, Command::List);
        assert_eq!(parse(&["info"]).unwrap().command, Command::Info);
        assert_eq!(parse(&["help"]).unwrap().command, Command::Help);
        assert_eq!(parse(&["--help"]).unwrap().command, Command::Help);
        assert_eq!(parse(&["get", "--json", "--buttons"]).unwrap().command, Command::Get);
        let inv = parse(&["get", "--json", "--buttons"]).unwrap();
        assert!(inv.options.json && inv.options.buttons);
    }

    #[test]
    fn options_anywhere() {
        let inv = parse(&["--profile", "3", "--pid", "0x1416", "get"]).unwrap();
        assert_eq!(inv.options.profile, 2);
        assert_eq!(inv.options.pid, Some(0x1416));
        let inv = parse(&["set", "sleep=10", "--dry-run", "--no-backup", "--no-wait", "-v", "--yes"]).unwrap();
        assert!(inv.options.dry_run && inv.options.no_backup && inv.options.no_wait);
        assert!(inv.options.verbose && inv.options.yes);
        let inv = parse(&["--profile=8", "--link=wired", "info"]).unwrap();
        assert_eq!((inv.options.profile, inv.options.link), (7, Some(Link::Wired)));
        let inv = parse(&["--pid", "4616", "info"]).unwrap();
        assert_eq!(inv.options.pid, Some(0x4616));
    }

    #[test]
    fn set_collects_settings() {
        let inv = parse(&["set", "polling=1000", "sensor-angle=-30", "dpi.2=800,1600"]).unwrap();
        match inv.command {
            Command::Set(s) => assert_eq!(
                s,
                vec![
                    Setting::Polling(1000),
                    Setting::SensorAngle(-30),
                    Setting::Dpi { stage: 2, x: 800, y: 1600 }
                ]
            ),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn status_timeout() {
        let inv = parse(&["status", "--timeout", "2.5"]).unwrap();
        assert_eq!(inv.options.timeout, Some(2.5));
        assert!(parse(&["status", "--timeout", "0"]).is_err());
        assert!(parse(&["status", "--timeout", "x"]).is_err());
        assert!(parse(&["get", "--timeout", "2"]).is_err());
    }

    #[test]
    fn backup_restore_dump() {
        assert_eq!(parse(&["backup"]).unwrap().command, Command::Backup(None));
        assert_eq!(
            parse(&["backup", "a.txt"]).unwrap().command,
            Command::Backup(Some(PathBuf::from("a.txt")))
        );
        assert_eq!(
            parse(&["restore", "a.txt"]).unwrap().command,
            Command::Restore(PathBuf::from("a.txt"))
        );
        assert_eq!(
            parse(&["dump", "0x600", "64"]).unwrap().command,
            Command::Dump { addr: 0x600, len: 64 }
        );
        assert_eq!(
            parse(&["dump", "9EC", "16"]).unwrap().command,
            Command::Dump { addr: 0x9EC, len: 16 }
        );
        assert!(parse(&["dump", "600", "4096"]).is_ok());
        assert!(parse(&["dump", "600", "4097"]).is_err());
        assert!(parse(&["dump", "600", "0"]).is_err());
        assert!(parse(&["dump", "zz", "16"]).is_err());
        assert!(parse(&["dump", "600"]).is_err());
        assert!(parse(&["restore"]).is_err());
        assert!(parse(&["backup", "a", "b"]).is_err());
    }

    #[test]
    fn usage_errors_exit_1() {
        for bad in [
            vec![],
            vec!["frobnicate"],
            vec!["get", "extra"],
            vec!["set"],
            vec!["set", "polling=100"],
            vec!["set", "nonsense"],
            vec!["--profile", "9", "get"],
            vec!["--profile", "get"],
            vec!["--profile", "0", "get"],
            vec!["--link", "usb", "get"],
            vec!["--pid", "12345", "get"],
            vec!["--bogus", "get"],
            vec!["list", "--json"],
        ] {
            let err = parse(&bad).unwrap_err();
            assert_eq!(err.exit_code(), 1, "{bad:?}");
        }
    }

    #[test]
    fn help_text_lists_every_command_and_key() {
        for word in [
            "list", "info", "status", "get", "set", "backup", "restore", "dump", "--profile", "--pid", "--link",
            "--dry-run", "--no-wait", "--no-backup", "--yes", "--verbose", "polling=", "key-scan=",
            "sensor-mode=", "dpi-stage=", "dpi-stages=", "dpi.N=", "dpi-list=", "lod=", "motion-sync=",
            "angle-snap=", "ripple=", "glass=", "sensor-angle=", "debounce-press=", "debounce-release=",
            "sleep=", "rf-power=", "low-battery-light=",
        ] {
            assert!(HELP.contains(word), "help lacks {word}");
        }
    }

    #[test]
    fn text_rendering() {
        let p = Profile::decode(FIXTURE).unwrap();
        let t = render_text(&p, 0, false);
        for want in [
            "polling:           8000 Hz",
            "key-scan:          1000 Hz",
            "lod:               0.7 mm",
            "dpi-stages:        7 enabled",
            "dpi-stage:         5 active",
            "dpi.1:             400",
            "dpi.5:             3200 (active)",
            "dpi.7:             30000",
            "sleep:             50 min",
            "name:              CFG1",
            "0x00037c47 stored, 0x00037c47 computed (match)",
            "hypercore (slot of 8000 Hz)",
        ] {
            assert!(t.contains(want), "missing {want:?} in\n{t}");
        }
        assert!(!t.contains("buttons:"));
        let t = render_text(&p, 0, true);
        assert!(t.contains("buttons:"));
        assert!(t.contains("slot  0 (left)"));
        assert!(t.contains("03 00 01 00  left click"));
        assert_eq!(t.matches("  slot ").count(), 16);
    }

    #[test]
    fn json_rendering() {
        let p = Profile::decode(FIXTURE).unwrap();
        let j = render_json(&p, 0, true);
        assert!(j.starts_with('{') && j.ends_with('}'));
        for want in [
            "\"polling_hz\": 8000",
            "\"key_scan_hz\": 1000",
            "\"lift_off_mm\": 0.7",
            "\"dpi_x\": [400, 800, 1200, 1600, 3200, 6400, 30000]",
            "\"dpi_active_stage\": 5",
            "\"name\": \"CFG1\"",
            "\"checksum_ok\": true",
            "\"sensor_mode\": \"hypercore\"",
            "\"rf_power\": \"adaptive\"",
            "\"slot\": 15",
        ] {
            assert!(j.contains(want), "missing {want:?} in\n{j}");
        }
        assert!(!render_json(&p, 0, false).contains("buttons"));
        assert_eq!(json_str("a\"b\\c\n"), "\"a\\\"b\\\\c\\n\"");
        // balanced braces and brackets as a cheap well-formedness check
        assert_eq!(j.matches('{').count(), j.matches('}').count());
        assert_eq!(j.matches('[').count(), j.matches(']').count());
    }

    fn fake_device() -> Device<Fake> {
        let mut d = Device::new(Fake::new(), Link::Wireless);
        d.commit_interval = Duration::from_millis(1);
        d.commit_timeout = Duration::from_millis(50);
        d
    }

    fn opts_for(a: &[&str]) -> (Options, Command) {
        let inv = parse(a).unwrap();
        (inv.options, inv.command)
    }

    fn a5_count(d: &mut Device<Fake>) -> usize {
        d.transport_mut().log.iter().filter(|f| f[1] == 0xA5).count()
    }

    #[test]
    fn set_dry_run_sends_nothing() {
        let mut d = fake_device();
        let (o, c) = opts_for(&["set", "polling=1000", "sleep=10", "--dry-run"]);
        execute(&mut d, &o, &c, None, 0x1416).unwrap();
        assert_eq!(a5_count(&mut d), 0);
    }

    #[test]
    fn set_writes_and_second_run_is_unchanged() {
        let mut d = fake_device();
        d.transport_mut().commit_after = Some(2);
        let (o, c) = opts_for(&["set", "polling=1000", "ripple=off", "--no-backup"]);
        execute(&mut d, &o, &c, None, 0x1416).unwrap();
        assert_eq!(a5_count(&mut d), 2);
        let mem = d.transport_mut().mem.clone();
        assert_eq!(mem[0x600 + 640], 0x01);
        assert_eq!(mem[0x600 + 707], 0x01);
        // same command again: everything unchanged, nothing written
        d.transport_mut().log.clear();
        execute(&mut d, &o, &c, None, 0x1416).unwrap();
        assert_eq!(a5_count(&mut d), 0);
    }

    #[test]
    fn set_rejects_context_errors_before_writing() {
        let mut d = fake_device();
        let (o, c) = opts_for(&["set", "sensor-mode=office", "--no-backup"]); // not offered at 8000 Hz
        let err = execute(&mut d, &o, &c, None, 0x1416).unwrap_err();
        assert_eq!(err.exit_code(), 1);
        assert_eq!(a5_count(&mut d), 0);
    }

    #[test]
    fn restore_applies_only_settings() {
        let mut d = fake_device();
        d.transport_mut().commit_after = Some(2);
        let mut block = FIXTURE.to_vec();
        block[640] = 0x82; // polling 4000
        block[0] = 0x07; // button slot, must not be written
        let b = Backup { profile: 0, created: 1, mouse_pid: None, firmware: None, block };
        let (o, c) = opts_for(&["restore", "x.txt", "--yes", "--no-backup"]);
        execute(&mut d, &o, &c, Some(&b), 0x1416).unwrap();
        assert_eq!(a5_count(&mut d), 1);
        assert_eq!(d.transport_mut().mem[0x600 + 640], 0x82);
        assert_eq!(d.transport_mut().mem[0x600], 0x03);
    }

    #[test]
    fn dump_stops_at_first_silent_chunk() {
        let mut d = fake_device();
        let err = exec_dump(&mut d, 0x170, 48).unwrap_err();
        assert!(matches!(err, Error::NoReply(_)));
        assert!(err.to_string().contains("stopped after 16 of 48"));
        assert!(exec_dump(&mut d, 0x600, 32).is_ok());
    }

    #[test]
    fn get_and_info_and_status_run() {
        let mut d = fake_device();
        let (o, c) = opts_for(&["get", "--json"]);
        execute(&mut d, &o, &c, None, 0x1416).unwrap();
        let (o, c) = opts_for(&["info"]);
        execute(&mut d, &o, &c, None, 0x1416).unwrap();
        let (o, c) = opts_for(&["status"]);
        execute(&mut d, &o, &c, None, 0x1416).unwrap();
        assert_eq!(a5_count(&mut d), 0);
    }

    #[test]
    fn flags_reject_an_inline_value() {
        // `--yes=no` and `--no-backup=false` used to switch the flag ON
        for flag in [
            "--dry-run=false",
            "--no-wait=0",
            "--no-backup=false",
            "--yes=no",
            "--verbose=0",
            "--json=false",
            "--buttons=no",
            "--help=1",
        ] {
            let err = parse(&["get", flag]).unwrap_err();
            assert_eq!(err.exit_code(), 1, "{flag}");
            assert!(err.to_string().contains("takes no value"), "{flag}: {err}");
        }
        let err = parse(&["restore", "old.txt", "--yes=no"]).unwrap_err();
        assert_eq!(err.exit_code(), 1);
        let err = parse(&["set", "sleep=10", "--no-backup=false"]).unwrap_err();
        assert_eq!(err.exit_code(), 1);
        // flags without a value, and options that do take one, still work
        let inv = parse(&["restore", "old.txt", "--yes", "--profile=3"]).unwrap();
        assert!(inv.options.yes);
        assert_eq!(inv.options.profile, 2);
        // short flags never accepted a value
        assert!(parse(&["get", "-v=1"]).is_err());
    }

    #[test]
    fn repeated_set_key_is_a_usage_error_before_the_device() {
        for bad in [
            vec!["set", "polling=1000", "polling=2000"],
            vec!["set", "sleep=10", "sleep=50"],
            vec!["set", "dpi.1=800", "dpi.1=900"],
        ] {
            let err = parse(&bad).unwrap_err();
            assert_eq!(err.exit_code(), 1, "{bad:?}");
            assert!(err.to_string().contains("more than once"), "{err}");
        }
        assert!(parse(&["set", "dpi.1=800", "dpi.2=900"]).is_ok());
    }

    // ---- a small strict JSON validator, so the output is checked as JSON, not as text ----

    struct Json<'a> {
        b: &'a [u8],
        i: usize,
    }

    impl Json<'_> {
        fn ws(&mut self) {
            while matches!(self.b.get(self.i), Some(b' ' | b'\n' | b'\r' | b'\t')) {
                self.i += 1;
            }
        }

        fn eat(&mut self, c: u8) -> Result<(), String> {
            if self.b.get(self.i) == Some(&c) {
                self.i += 1;
                Ok(())
            } else {
                Err(format!("expected {:?} at byte {}", c as char, self.i))
            }
        }

        fn lit(&mut self, word: &str) -> Result<(), String> {
            if self.b[self.i..].starts_with(word.as_bytes()) {
                self.i += word.len();
                Ok(())
            } else {
                Err(format!("bad literal at byte {}", self.i))
            }
        }

        fn string(&mut self) -> Result<String, String> {
            self.eat(b'"')?;
            let mut out = String::new();
            loop {
                let Some(&c) = self.b.get(self.i) else {
                    return Err("unterminated string".to_string());
                };
                self.i += 1;
                match c {
                    b'"' => return Ok(out),
                    0x00..=0x1F => return Err(format!("raw control character {c:#04x} in string")),
                    b'\\' => {
                        let Some(&e) = self.b.get(self.i) else {
                            return Err("dangling backslash".to_string());
                        };
                        self.i += 1;
                        match e {
                            b'"' => out.push('"'),
                            b'\\' => out.push('\\'),
                            b'/' => out.push('/'),
                            b'n' => out.push('\n'),
                            b'r' => out.push('\r'),
                            b't' => out.push('\t'),
                            b'b' => out.push('\u{8}'),
                            b'f' => out.push('\u{c}'),
                            b'u' => {
                                let hex = self.b.get(self.i..self.i + 4).ok_or("short \\u escape")?;
                                let hex = std::str::from_utf8(hex).map_err(|e| e.to_string())?;
                                if !hex.bytes().all(|h| h.is_ascii_hexdigit()) {
                                    return Err(format!("bad \\u escape {hex}"));
                                }
                                let code = u32::from_str_radix(hex, 16).unwrap();
                                out.push(char::from_u32(code).ok_or("surrogate escape")?);
                                self.i += 4;
                            }
                            other => return Err(format!("bad escape \\{}", other as char)),
                        }
                    }
                    _ => {
                        // copy a whole UTF-8 sequence
                        let start = self.i - 1;
                        let mut end = self.i;
                        while end < self.b.len() && (self.b[end] & 0xC0) == 0x80 {
                            end += 1;
                        }
                        out.push_str(std::str::from_utf8(&self.b[start..end]).map_err(|e| e.to_string())?);
                        self.i = end;
                    }
                }
            }
        }

        fn number(&mut self) -> Result<(), String> {
            let start = self.i;
            if self.b.get(self.i) == Some(&b'-') {
                self.i += 1;
            }
            let digits = |s: &mut Self| {
                let from = s.i;
                while matches!(s.b.get(s.i), Some(b'0'..=b'9')) {
                    s.i += 1;
                }
                s.i - from
            };
            match self.b.get(self.i) {
                Some(b'0') => self.i += 1,
                Some(b'1'..=b'9') => {
                    digits(self);
                }
                _ => return Err(format!("bad number at byte {start}")),
            }
            if self.b.get(self.i) == Some(&b'.') {
                self.i += 1;
                if digits(self) == 0 {
                    return Err(format!("no digits after the point at byte {start}"));
                }
            }
            Ok(())
        }

        /// A value; returns a rough description of its kind for the tests.
        fn value(&mut self) -> Result<(), String> {
            self.ws();
            match self.b.get(self.i) {
                Some(b'{') => {
                    self.i += 1;
                    self.ws();
                    if self.b.get(self.i) == Some(&b'}') {
                        self.i += 1;
                        return Ok(());
                    }
                    let mut keys: Vec<String> = Vec::new();
                    loop {
                        self.ws();
                        let k = self.string()?;
                        if keys.contains(&k) {
                            return Err(format!("duplicate key {k}"));
                        }
                        keys.push(k);
                        self.ws();
                        self.eat(b':')?;
                        self.value()?;
                        self.ws();
                        match self.b.get(self.i) {
                            Some(b',') => self.i += 1,
                            Some(b'}') => {
                                self.i += 1;
                                return Ok(());
                            }
                            _ => return Err(format!("expected , or }} at byte {}", self.i)),
                        }
                    }
                }
                Some(b'[') => {
                    self.i += 1;
                    self.ws();
                    if self.b.get(self.i) == Some(&b']') {
                        self.i += 1;
                        return Ok(());
                    }
                    loop {
                        self.value()?;
                        self.ws();
                        match self.b.get(self.i) {
                            Some(b',') => self.i += 1,
                            Some(b']') => {
                                self.i += 1;
                                return Ok(());
                            }
                            _ => return Err(format!("expected , or ] at byte {}", self.i)),
                        }
                    }
                }
                Some(b'"') => self.string().map(|_| ()),
                Some(b't') => self.lit("true"),
                Some(b'f') => self.lit("false"),
                Some(b'n') => self.lit("null"),
                Some(b'-' | b'0'..=b'9') => self.number(),
                _ => Err(format!("unexpected input at byte {}", self.i)),
            }
        }
    }

    fn check_json(text: &str) -> Result<(), String> {
        let mut j = Json { b: text.as_bytes(), i: 0 };
        j.value()?;
        j.ws();
        if j.i != text.len() {
            return Err(format!("trailing input at byte {}", j.i));
        }
        Ok(())
    }

    #[test]
    fn the_json_validator_itself_is_strict() {
        for good in [
            "{}",
            "[]",
            "{\"a\": [1, 2.5, -3, true, false, null, \"x\\n\\u0001\"]}",
            "  {\"a\": {\"b\": []}}\n",
        ] {
            assert!(check_json(good).is_ok(), "{good}");
        }
        for bad in [
            "{\"a\": 1,}",
            "[1, 2,]",
            "{\"a\": 1 \"b\": 2}",
            "{\"a\": 1,, \"b\": 2}",
            "{a: 1}",
            "{\"a\": hello}",
            "{\"a\": \"x\ny\"}",
            "{\"a\": \"bad \\q escape\"}",
            "{\"a\": 1} extra",
            "{\"a\": 1, \"a\": 2}",
            "{\"a\": 01}",
            "{\"a\": 1.}",
            "{\"a\": .5}",
            "{\"a\": \"unterminated}",
            "[1 2]",
            "",
        ] {
            assert!(check_json(bad).is_err(), "{bad:?} must be rejected");
        }
    }

    fn block_with(edit: impl Fn(&mut Vec<u8>)) -> Vec<u8> {
        let mut b = FIXTURE.to_vec();
        edit(&mut b);
        let sum = profile::checksum(&b);
        b[1020..1024].copy_from_slice(&sum.to_le_bytes());
        b
    }

    #[test]
    fn json_is_valid_json_in_every_shape() {
        // the fixture, with and without buttons
        let p = Profile::decode(FIXTURE).unwrap();
        for buttons in [false, true] {
            let j = render_json(&p, 0, buttons);
            check_json(&j).unwrap_or_else(|e| panic!("{e}\n{j}"));
        }

        // unknown codes everywhere and a name with a quote and a backslash
        let odd = block_with(|b| {
            b[640] = 0x55; // polling: unknown
            b[641] = 9; // key scan: unknown
            b[644] = 0; // lift-off index: unknown
            b[728] = 5; // radio power: unknown
            b[732 + 3] = 9; // sensor mode slot: unknown
            b[1004..1004 + 16].fill(0xFF);
            b[1004..1009].copy_from_slice(b"a\"b\\c");
            b[1009] = 0;
        });
        let p = Profile::decode(&odd).unwrap();
        assert_eq!(p.name, "a\"b\\c");
        let j = render_json(&p, 3, true);
        check_json(&j).unwrap_or_else(|e| panic!("{e}\n{j}"));
        for want in [
            "\"profile\": 3",
            "\"name\": \"a\\\"b\\\\c\"",
            "\"polling_hz\": null",
            "\"key_scan_hz\": null",
            "\"sensor_mode\": null",
            "\"lift_off_mm\": null",
            "\"rf_power\": \"unknown (5)\"",
            "{\"polling_hz\": 1000, \"mode\": \"unknown (9)\"}",
        ] {
            assert!(j.contains(want), "missing {want:?} in\n{j}");
        }

        // a mismatching checksum is still valid JSON and says so
        let mut stale = FIXTURE.to_vec();
        stale[706] = 10;
        let j = render_json(&Profile::decode(&stale).unwrap(), 0, false);
        check_json(&j).unwrap();
        assert!(j.contains("\"checksum_ok\": false"));

        // control characters and non-ASCII in strings are escaped or passed through
        let doc = format!("{{\"s\": {}}}", json_str("tab\there \u{1} nul\u{0} \u{e9} \u{1f600}"));
        check_json(&doc).unwrap_or_else(|e| panic!("{e}\n{doc}"));
        assert!(doc.contains("\\u0001") && doc.contains("\\u0000") && doc.contains("\\t"));
    }

    #[test]
    fn json_exact_text_for_the_fixture_without_buttons() {
        let p = Profile::decode(FIXTURE).unwrap();
        let want = r#"{
  "profile": 0,
  "name": "CFG1",
  "polling_hz": 8000,
  "key_scan_hz": 1000,
  "sensor_mode": "hypercore",
  "sensor_modes": [{"polling_hz": 125, "mode": "office"}, {"polling_hz": 250, "mode": "office"}, {"polling_hz": 500, "mode": "balanced"}, {"polling_hz": 1000, "mode": "firepower"}, {"polling_hz": 2000, "mode": "hypercore"}, {"polling_hz": 4000, "mode": "hypercore"}, {"polling_hz": 8000, "mode": "hypercore"}],
  "lift_off_mm": 0.7,
  "motion_sync": true,
  "dpi_x": [400, 800, 1200, 1600, 3200, 6400, 30000],
  "dpi_y": [400, 800, 1200, 1600, 3200, 6400, 30000],
  "dpi_stages_enabled": 7,
  "dpi_active_stage": 5,
  "debounce_press_ms": 2,
  "debounce_release_ms": 8,
  "sleep_minutes": 50,
  "angle_snap": true,
  "ripple": true,
  "sensor_angle": 0,
  "glass": false,
  "rf_power": "adaptive",
  "low_battery_light": true,
  "checksum_stored": "0x00037c47",
  "checksum_computed": "0x00037c47",
  "checksum_ok": true
}"#;
        assert_eq!(render_json(&p, 0, false), want);
    }

    // ---- other profiles, the wired link and a silent mouse through execute() ----

    #[test]
    fn set_on_profile_3_through_execute() {
        let slot3 = block_with(|b| b[640] = 0x01);
        let mut d = fake_device();
        d.transport_mut().put_profile(3, &slot3);
        d.transport_mut().commit_after = Some(2);
        let (o, c) = opts_for(&["set", "sleep=10", "glass=on", "--profile", "4", "--no-backup"]);
        execute(&mut d, &o, &c, None, 0x1416).unwrap();
        let base = 0x600 + 3 * 0x400;
        let f = d.transport_mut();
        assert_eq!(f.mem[base + 706], 10);
        assert_eq!(f.mem[base + 709], 1);
        assert_eq!(f.mem[0x600 + 706], 50, "profile 0 untouched");
        assert_eq!(f.mem[0x600 + 709], 0, "profile 0 untouched");
        let writes: Vec<u32> = f
            .log
            .iter()
            .filter(|fr| fr[1] == 0xA5)
            .map(|fr| u32::from_le_bytes([fr[3], fr[4], fr[5], fr[6]]))
            .collect();
        assert_eq!(writes, vec![base as u32 + 706, base as u32 + 709]);
        // get --profile 3 reads profile 3
        let (o, c) = opts_for(&["get", "--profile", "4"]);
        d.transport_mut().log.clear();
        execute(&mut d, &o, &c, None, 0x1416).unwrap();
        assert_eq!(d.transport_mut().log[0][3..7], [0x00, 0x12, 0x00, 0x00]); // 0x1200
    }

    #[test]
    fn restore_to_profile_3_through_execute() {
        let mut d = fake_device();
        d.transport_mut().put_profile(3, FIXTURE);
        d.transport_mut().commit_after = Some(2);
        let mut block = FIXTURE.to_vec();
        block[640] = 0x82;
        let b = Backup { profile: 0, created: 1, mouse_pid: None, firmware: None, block };
        let (o, c) = opts_for(&["restore", "x.txt", "--profile", "4", "--yes", "--no-backup"]);
        execute(&mut d, &o, &c, Some(&b), 0x1416).unwrap();
        assert_eq!(d.transport_mut().mem[0x600 + 3 * 0x400 + 640], 0x82);
        assert_eq!(d.transport_mut().mem[0x600 + 640], 0x81);
    }

    #[test]
    fn wired_info_and_get_through_execute() {
        let mut d = Device::new(Fake::wired(), Link::Wired);
        let (o, c) = opts_for(&["info"]);
        execute(&mut d, &o, &c, None, 0x4616).unwrap();
        let (o, c) = opts_for(&["get"]);
        execute(&mut d, &o, &c, None, 0x4616).unwrap();
        let ops: Vec<u8> = d.transport_mut().log.iter().map(protocol::opcode).collect();
        assert!(!ops.contains(&0xB0), "no receiver query on a cable");
        assert!(d.transport_mut().log.iter().all(|f| f[0] == 0xFF));
    }

    #[test]
    fn a_silent_mouse_is_exit_3_with_the_asleep_hint() {
        for args in [
            &["get"][..],
            &["info"],
            &["set", "sleep=10", "--no-backup"],
            &["backup", "unused.txt"],
        ] {
            let mut d = fake_device();
            d.transport_mut().drop_replies = u32::MAX;
            let (o, c) = opts_for(args);
            let err = execute(&mut d, &o, &c, None, 0x1416).unwrap_err();
            assert_eq!(err.exit_code(), 3, "{args:?}");
            let text = err.to_string();
            assert!(text.contains("asleep") && text.contains("out of range") && text.contains("moving it"), "{text}");
            assert_eq!(a5_count(&mut d), 0, "nothing written to a silent mouse");
        }
        // restore too
        let mut d = fake_device();
        d.transport_mut().drop_replies = u32::MAX;
        let b = Backup { profile: 0, created: 1, mouse_pid: None, firmware: None, block: FIXTURE.to_vec() };
        let (o, c) = opts_for(&["restore", "x.txt", "--yes", "--no-backup"]);
        let err = execute(&mut d, &o, &c, Some(&b), 0x1416).unwrap_err();
        assert_eq!(err.exit_code(), 3);
        assert!(err.to_string().contains("asleep"));
        // dump stops with the same hint
        let mut d = fake_device();
        d.transport_mut().drop_replies = u32::MAX;
        let err = exec_dump(&mut d, 0x600, 32).unwrap_err();
        assert_eq!(err.exit_code(), 3);
        assert!(err.to_string().contains("asleep"));
    }

    // ---- the second round of commands: parsing ----

    #[test]
    fn profile_numbers_on_the_command_line_are_1_based() {
        for (typed, index) in [("1", 0u8), ("2", 1), ("8", 7)] {
            assert_eq!(parse(&["--profile", typed, "get"]).unwrap().options.profile, index);
            assert_eq!(parse(&["profile", "switch", typed]).unwrap().command, Command::ProfileSwitch(index));
            assert_eq!(parse(&["profile", "delete", typed]).unwrap().command, Command::ProfileDelete(index));
        }
        assert_eq!(parse(&["get"]).unwrap().options.profile, 0, "the default is profile 1");
        for bad in ["0", "9", "-1", "x", ""] {
            assert!(parse(&["--profile", bad, "get"]).is_err(), "--profile {bad}");
            assert!(parse(&["profile", "switch", bad]).is_err(), "switch {bad}");
        }
        let inv = parse(&["profile", "create", "3", "My", "profile", "--copy-from", "1"]).unwrap();
        assert_eq!(inv.command, Command::ProfileCreate { index: 2, name: "My profile".into() });
        assert_eq!(inv.options.copy_from, Some(0));
        assert!(parse(&["profile", "create", "3", "X", "--copy-from", "9"]).is_err());
        assert_eq!(
            parse(&["profile", "rename", "8", "Last"]).unwrap().command,
            Command::ProfileRename { index: 7, name: "Last".into() }
        );
    }

    #[test]
    fn the_new_commands_parse() {
        assert_eq!(parse(&["buttons"]).unwrap().command, Command::Buttons);
        assert!(parse(&["buttons", "--json"]).unwrap().options.json);
        assert_eq!(parse(&["keys"]).unwrap().command, Command::Keys);
        assert_eq!(parse(&["profile", "list"]).unwrap().command, Command::ProfileList);
        assert_eq!(parse(&["macro", "list"]).unwrap().command, Command::MacroList);
        assert_eq!(parse(&["macro", "show", "12"]).unwrap().command, Command::MacroShow(11));
        assert_eq!(parse(&["macro", "delete", "1"]).unwrap().command, Command::MacroDelete(0));
        assert_eq!(
            parse(&["macro", "save", "3", "a.txt", "--name", "Fast"]).unwrap().command,
            Command::MacroSave { index: 2, file: PathBuf::from("a.txt") }
        );
        assert_eq!(parse(&["macro", "save", "3", "a.txt", "--name", "Fast"]).unwrap().options.name.as_deref(), Some("Fast"));
        assert_eq!(
            parse(&["macro", "export", "4", "b.txt"]).unwrap().command,
            Command::MacroExport { index: 3, file: PathBuf::from("b.txt") }
        );
        assert_eq!(parse(&["pair"]).unwrap().command, Command::Pair);
        assert_eq!(parse(&["pair", "status"]).unwrap().command, Command::PairStatus);
        assert_eq!(parse(&["pair", "exit"]).unwrap().command, Command::PairExit);
        let inv = parse(&["set", "button.left=left", "button.forward=combo:ctrl+c", "sleep=10"]).unwrap();
        match inv.command {
            Command::Set(s) => assert_eq!(s.len(), 3),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn the_new_commands_refuse_bad_arguments_and_misplaced_options() {
        for bad in [
            vec!["profile"],
            vec!["profile", "frob"],
            vec!["profile", "list", "x"],
            vec!["profile", "switch"],
            vec!["profile", "create", "2"],
            vec!["profile", "rename", "2"],
            vec!["profile", "delete"],
            vec!["macro"],
            vec!["macro", "show"],
            vec!["macro", "show", "0"],
            vec!["macro", "show", "13"],
            vec!["macro", "save", "1"],
            vec!["macro", "save", "13", "a.txt"],
            vec!["macro", "export", "1"],
            vec!["pair", "now"],
            vec!["pair", "status", "x"],
            vec!["keys", "x"],
            vec!["buttons", "x"],
            // options that belong elsewhere
            vec!["--name", "x", "get"],
            vec!["profile", "list", "--name", "x"],
            vec!["--copy-from", "1", "get"],
            vec!["profile", "switch", "2", "--copy-from", "1"],
            vec!["profile", "switch", "2", "--profile", "3"],
            vec!["macro", "list", "--profile", "3"],
            vec!["pair", "--profile", "3"],
            vec!["profile", "delete", "2", "--dry-run"],
            vec!["macro", "save", "1", "a.txt", "--dry-run"],
            vec!["pair", "--dry-run"],
            vec!["get", "--buttons", "--json", "--name", "x"],
            vec!["buttons", "--buttons"],
            vec!["set", "button.left=nonsense"],
            vec!["set", "button.thumb=left"],
            vec!["set", "button.left=left", "button.left=right"],
        ] {
            let err = parse(&bad).unwrap_err();
            assert_eq!(err.exit_code(), 1, "{bad:?}");
        }
    }

    #[test]
    fn no_flag_skips_the_word_of_pairing() {
        for bad in [
            vec!["pair", "--yes"],
            vec!["--yes", "pair"],
            vec!["pair", "-y"],
            vec!["pair", "exit", "--yes"],
            vec!["pair", "status", "--yes"],
        ] {
            let err = parse(&bad).unwrap_err();
            assert_eq!(err.exit_code(), 1, "{bad:?}");
            assert!(err.to_string().contains("--yes"), "{err}");
        }
        for bad in [vec!["pair", "--pid", "1416"], vec!["pair", "--link", "wired"], vec!["pair", "--no-wait"], vec!["pair", "--no-backup"]] {
            assert!(parse(&bad).is_err(), "{bad:?}");
        }
        assert!(parse(&["pair", "-v"]).is_ok());
    }

    #[test]
    fn help_text_lists_the_new_commands() {
        for word in [
            "buttons [--json]", "keys", "profile list", "profile switch N", "profile create N NAME [--copy-from M]",
            "profile rename N NAME", "profile delete N", "macro list", "macro show N", "macro save N FILE [--name NAME]",
            "macro delete N", "macro export N FILE", "pair status", "pair exit", "button.NAME=ACTION", "key:NAME",
            "combo:MOD+...+KEY[+KEY2]", "keys:K1[+K2[+K3]]", "media:NAME", "dpi-cycle-up", "dpi-cycle-down", "sniper",
            "fire", "polling-switch", "profile-next", "receiver-next", "macro:N", "wheel-up", "wheel-left", "disabled",
            "default", "--name", "--copy-from", "UNTESTED", "NOT been tried", "loses", "wireless link", "pair exit",
            "type the word 'pair'", "no option skips that", "profile 1..8", "1-based",
        ] {
            assert!(HELP.contains(word), "help lacks {word}");
        }
        // the words of the ten buttons
        for word in ["left", "middle", "right", "dpi-up", "dpi-down", "forward", "back", "wheel-down", "bottom"] {
            assert!(HELP.contains(word), "help lacks {word}");
        }
    }

    // ---- through execute() against the fake ----

    fn name_bytes(d: &mut Device<Fake>, n: usize) -> Vec<u8> {
        d.transport_mut().mem[0x600 + 0x400 * n + 1004..0x600 + 0x400 * n + 1020].to_vec()
    }

    fn quick_device() -> Device<Fake> {
        let mut d = fake_device();
        d.pauses = crate::device::Pauses::NONE;
        d.transport_mut().status_interval = Duration::ZERO;
        d.transport_mut().commit_after = Some(2);
        d
    }

    #[test]
    fn profile_1_is_the_first_block_and_profile_8_the_last() {
        for (typed, base) in [("1", 0x0600u32), ("2", 0x0A00), ("8", 0x2200)] {
            let mut d = quick_device();
            let (o, c) = opts_for(&["get", "--profile", typed]);
            execute(&mut d, &o, &c, None, 0x1416).unwrap();
            let first = d.transport_mut().log[0];
            assert_eq!(u32::from_le_bytes([first[3], first[4], first[5], first[6]]), base, "--profile {typed}");
        }
    }

    #[test]
    fn output_names_profiles_from_1() {
        let p = Profile::decode(FIXTURE).unwrap();
        assert!(render_text(&p, 1, false).starts_with("profile:           1\n"));
        assert!(render_json(&p, 1, false).contains("\"profile\": 1"));
        assert!(crate::cli_exec::render_buttons_text(&p, 1).starts_with("profile 1 \"CFG1\": the ten buttons"));
        // the backup file keeps its 0-based header and the CLI names its file from 1
        let b = Backup { profile: 0, created: 1, mouse_pid: None, firmware: None, block: FIXTURE.to_vec() };
        assert!(backup::render(&b).contains("\nprofile: 0\n"));
        assert!(backup::default_path(1, 5).to_string_lossy().ends_with("profile1-5.txt"));
    }

    #[test]
    fn buttons_command_prints_the_ten_and_a_set_changes_one() {
        let p = Profile::decode(FIXTURE).unwrap();
        let t = crate::cli_exec::render_buttons_text(&p, 1);
        assert_eq!(t.lines().count(), 11);
        assert!(t.contains("left        03 00 01 00  left click"), "{t}");
        assert!(t.contains("dpi-up      08 00 05 00  DPI stage up"), "{t}");
        assert!(t.contains("wheel-up    FF FF FF FF  default (firmware default)"), "{t}");
        assert!(t.contains("bottom      0A 00 00 00  polling-rate switch"), "{t}");
        assert!(!t.contains("slot"));
        let j = crate::cli_exec::render_buttons_json(&p, 1);
        check_json(&j).unwrap_or_else(|e| panic!("{e}\n{j}"));
        assert!(j.contains("\"button\": \"forward\"") && j.contains("\"set\": \"forward\""));

        let mut d = quick_device();
        let (o, c) = opts_for(&["buttons"]);
        execute(&mut d, &o, &c, None, 0x1416).unwrap();
        let (o, c) = opts_for(&["buttons", "--json"]);
        execute(&mut d, &o, &c, None, 0x1416).unwrap();
        assert_eq!(a5_count(&mut d), 0);
        let (o, c) = opts_for(&["set", "button.forward=combo:ctrl+c", "button.bottom=media:volume-up", "--no-backup"]);
        execute(&mut d, &o, &c, None, 0x1416).unwrap();
        let m = d.transport_mut().mem.clone();
        assert_eq!(&m[0x600 + 20..0x600 + 24], &[0x02, 0x06, 0x01, 0x00]);
        assert_eq!(&m[0x600 + 52..0x600 + 56], &[0x04, 0x00, 0x00, 0xE9]);
        assert_eq!(&m[0x600 + 28..0x600 + 32], &[0x07, 0x00, 0x08, 0x00], "slot 7 is never written");
        assert_eq!(&m[0x600 + 56..0x600 + 60], &[0x03, 0x00, 0x01, 0x01], "slot 14 is never written");
        // a set that breaks a rule writes nothing
        d.transport_mut().log.clear();
        let (o, c) = opts_for(&["set", "button.left=disabled", "--no-backup"]);
        let err = execute(&mut d, &o, &c, None, 0x1416).unwrap_err();
        assert_eq!(err.exit_code(), 1);
        assert!(err.to_string().contains("left click"), "{err}");
        assert_eq!(a5_count(&mut d), 0);
    }

    #[test]
    fn set_a_macro_button_checks_the_macro_on_the_mouse() {
        let mut d = quick_device();
        let (o, c) = opts_for(&["set", "button.back=macro:2", "--no-backup"]);
        let err = execute(&mut d, &o, &c, None, 0x1416).unwrap_err();
        assert!(err.to_string().contains("macro 2 does not exist"), "{err}");
        assert_eq!(a5_count(&mut d), 0);
        let body = crate::macros::Macro::from_text("name Hi\ntap a\n").unwrap().encode().unwrap();
        d.transport_mut().put_macro(1, &body, "Hi");
        execute(&mut d, &o, &c, None, 0x1416).unwrap();
        assert_eq!(&d.transport_mut().mem[0x600 + 24..0x600 + 28], &[0x05, 0x00, 0x01, 0x00]);
    }

    #[test]
    fn profile_commands_through_execute() {
        let mut d = quick_device();
        // list changes nothing
        let (o, c) = opts_for(&["profile", "list"]);
        execute(&mut d, &o, &c, None, 0x1416).unwrap();
        assert_eq!(a5_count(&mut d), 0);
        // create 2 and 3
        for a in [["profile", "create", "2", "Work"], ["profile", "create", "3", "Play"]] {
            let (o, c) = opts_for(&a);
            execute(&mut d, &o, &c, None, 0x1416).unwrap();
        }
        assert_eq!(&name_bytes(&mut d, 1)[..5], b"Work\0");
        assert_eq!(&name_bytes(&mut d, 2)[..5], b"Play\0");
        // creating over an existing one is refused
        let (o, c) = opts_for(&["profile", "create", "2", "Again"]);
        assert!(execute(&mut d, &o, &c, None, 0x1416).is_err());
        // switch, rename, switch back
        let (o, c) = opts_for(&["profile", "switch", "3"]);
        execute(&mut d, &o, &c, None, 0x1416).unwrap();
        assert_eq!(d.transport_mut().active_profile(), 2);
        let (o, c) = opts_for(&["profile", "rename", "3", "Gaming"]);
        execute(&mut d, &o, &c, None, 0x1416).unwrap();
        assert_eq!(&name_bytes(&mut d, 2)[..7], b"Gaming\0");
        // delete the active one (--yes: no question) without a backup: back to profile 1
        let (o, c) = opts_for(&["profile", "delete", "3", "--yes", "--no-backup"]);
        execute(&mut d, &o, &c, None, 0x1416).unwrap();
        assert_eq!(d.transport_mut().active_profile(), 0);
        assert_eq!(name_bytes(&mut d, 2)[0], 0);
        // profile 1 can never be deleted
        let (o, c) = opts_for(&["profile", "delete", "1", "--yes", "--no-backup"]);
        let err = execute(&mut d, &o, &c, None, 0x1416).unwrap_err();
        assert_eq!(err.exit_code(), 1);
        assert_eq!(&name_bytes(&mut d, 0)[..4], b"CFG1");
        // profile create --copy-from through the CLI
        d.transport_mut().mem[0x600 + 706] = 20;
        let (o, c) = opts_for(&["profile", "create", "4", "Clone", "--copy-from", "1", "--no-backup"]);
        execute(&mut d, &o, &c, None, 0x1416).unwrap();
        assert_eq!(d.transport_mut().mem[0x600 + 3 * 0x400 + 706], 20);
    }

    #[test]
    fn macro_commands_through_execute() {
        let dir = std::env::temp_dir().join(format!("rvt-cli-macro-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("fast.txt");
        std::fs::write(&file, "# fast\nname Fast clicks\nplay repeat 3\nclick left 20 30\nwheel up 5\n").unwrap();
        let f = file.to_string_lossy().to_string();
        let mut d = quick_device();

        let (o, c) = opts_for(&["macro", "save", "2", &f, "--yes"]);
        execute(&mut d, &o, &c, None, 0x1416).unwrap();
        let (o, c) = opts_for(&["macro", "list"]);
        execute(&mut d, &o, &c, None, 0x1416).unwrap();
        let (o, c) = opts_for(&["macro", "show", "2"]);
        execute(&mut d, &o, &c, None, 0x1416).unwrap();
        // the mouse holds it as written: 4 + 3 + 3 + 10 bytes
        let body = &d.transport_mut().mem[0x11000..0x11000 + 20];
        assert_eq!(&body[..4], &[20, 0, 3, 0]);
        assert_eq!(&d.transport_mut().mem[0xFD10..0xFD10 + 12], b"Fast clicks\0");

        // --name wins over the name line
        let (o, c) = opts_for(&["macro", "save", "3", &f, "--name", "Other", "--yes"]);
        execute(&mut d, &o, &c, None, 0x1416).unwrap();
        assert_eq!(&d.transport_mut().mem[0xFD20..0xFD26], b"Other\0");

        // export, then save the export into another slot: the same macro
        let out = dir.join("out.txt");
        let o_f = out.to_string_lossy().to_string();
        let (o, c) = opts_for(&["macro", "export", "2", &o_f]);
        execute(&mut d, &o, &c, None, 0x1416).unwrap();
        assert!(execute(&mut d, &o, &c, None, 0x1416).is_err(), "no overwrite without --yes");
        let (o, c) = opts_for(&["macro", "export", "2", &o_f, "--yes"]);
        execute(&mut d, &o, &c, None, 0x1416).unwrap();
        let exported = crate::macros::Macro::from_text(&std::fs::read_to_string(&out).unwrap()).unwrap();
        assert_eq!(exported.name, "Fast clicks");
        assert_eq!(exported.events.len(), 3);
        let (o, c) = opts_for(&["macro", "save", "5", &o_f, "--yes"]);
        execute(&mut d, &o, &c, None, 0x1416).unwrap();
        let (a, b) = (d.read_macro(1).unwrap(), d.read_macro(4).unwrap());
        assert_eq!(a, b);

        // a button uses macro 2: delete is refused and says which
        let (o, c) = opts_for(&["set", "button.back=macro:2", "--no-backup"]);
        execute(&mut d, &o, &c, None, 0x1416).unwrap();
        let (o, c) = opts_for(&["macro", "delete", "2", "--yes"]);
        let err = execute(&mut d, &o, &c, None, 0x1416).unwrap_err();
        assert!(err.to_string().contains("profile 1 \"CFG1\" button back"), "{err}");
        // free the button, then it goes
        let (o, c) = opts_for(&["set", "button.back=default", "--no-backup"]);
        execute(&mut d, &o, &c, None, 0x1416).unwrap();
        let (o, c) = opts_for(&["macro", "delete", "2", "--yes"]);
        execute(&mut d, &o, &c, None, 0x1416).unwrap();
        assert_eq!(d.read_macro(1).unwrap(), crate::macro_dev::MacroEntry::Empty);

        // errors that come before the mouse is touched
        d.transport_mut().log.clear();
        let bad = dir.join("bad.txt");
        std::fs::write(&bad, "down nosuchkey\n").unwrap();
        let (o, c) = opts_for(&["macro", "save", "1", &bad.to_string_lossy(), "--yes"]);
        assert_eq!(execute(&mut d, &o, &c, None, 0x1416).unwrap_err().exit_code(), 1);
        let (o, c) = opts_for(&["macro", "save", "1", &dir.join("missing.txt").to_string_lossy(), "--yes"]);
        assert_eq!(execute(&mut d, &o, &c, None, 0x1416).unwrap_err().exit_code(), 1);
        let (o, c) = opts_for(&["macro", "show", "9"]);
        assert!(execute(&mut d, &o, &c, None, 0x1416).is_err(), "an empty slot has nothing to show");
        assert_eq!(a5_count(&mut d), 0);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn flags_that_would_do_nothing_are_refused() {
        for bad in [
            vec!["macro", "save", "1", "a.txt", "--no-wait"],
            vec!["macro", "save", "1", "a.txt", "--no-backup"],
            vec!["macro", "delete", "1", "--no-wait"],
            vec!["macro", "list", "--no-backup"],
            vec!["macro", "show", "1", "--no-wait"],
            vec!["macro", "export", "1", "a.txt", "--no-backup"],
            vec!["profile", "switch", "2", "--no-backup"],
            vec!["profile", "rename", "2", "X", "--no-backup"],
            vec!["profile", "list", "--no-backup"],
            vec!["profile", "list", "--no-wait"],
        ] {
            let e = parse(&bad).unwrap_err();
            assert_eq!(e.exit_code(), 1, "{bad:?}");
            assert!(e.to_string().contains("do not apply") || e.to_string().contains("does not apply"), "{bad:?}: {e}");
        }
        // where they do something they stay
        for ok in [
            vec!["profile", "switch", "2", "--no-wait"],
            vec!["profile", "rename", "2", "X", "--no-wait"],
            vec!["profile", "create", "2", "X", "--no-wait", "--no-backup"],
            vec!["profile", "delete", "2", "--no-wait", "--no-backup"],
            vec!["set", "sleep=10", "--no-wait", "--no-backup"],
            vec!["restore", "x.txt", "--no-wait", "--no-backup"],
        ] {
            assert!(parse(&ok).is_ok(), "{ok:?}");
        }
    }

    #[test]
    fn the_help_documents_what_macro_show_prints_and_what_the_flags_do() {
        for needle in [
            "pointer BUTTONS X Y V H",
            "rawdown CODE",
            "rawup CODE",
            "trailing 'flag'",
            "the name is MacroN",
            "refuses to overwrite FILE unless --yes",
            "macro export overwrites an existing file",
            "UTF-8",
            "Ctrl+C",
        ] {
            assert!(HELP.contains(needle), "the help does not say: {needle}");
        }
        // everything event_line prints is a keyword of the help
        use crate::macros::{Event, Macro, PlayMode, What};
        let m = Macro {
            name: "All".into(),
            mode: PlayMode::Repeat(1),
            events: vec![
                Event { what: What::Unknown(0xF5), down: true, wait_ms: 1 },
                Event { what: What::Unknown(0xF5), down: false, wait_ms: 1 },
                Event { what: What::Pointer { buttons: 1, x: 2, y: 3, v: 4, h: 5 }, down: true, wait_ms: 6 },
                Event::wheel(crate::buttons::WheelDir::Up, 1),
            ],
        };
        for line in m.to_text().lines().filter(|l| !l.starts_with('#')) {
            let keyword = line.split_whitespace().next().unwrap();
            assert!(HELP.contains(keyword), "the help does not know '{keyword}' (printed by macro show)");
        }
        assert_eq!(Macro::from_text(&m.to_text()).unwrap(), m);
    }

    #[test]
    fn macro_files_with_a_byte_order_mark_load_and_utf16_files_say_why_not() {
        let dir = std::env::temp_dir().join(format!("rvt-cli-bom-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let text = "# fast\nname Fast\nplay once\ntap a\n";
        let plain = dir.join("plain.txt");
        std::fs::write(&plain, text).unwrap();
        let bom = dir.join("bom.txt");
        std::fs::write(&bom, format!("\u{feff}{text}")).unwrap();
        assert_eq!(
            crate::cli_exec::load_macro_file(&bom).unwrap(),
            crate::cli_exec::load_macro_file(&plain).unwrap()
        );
        // a BOM in front of a comment line works too
        let bom_comment = dir.join("bom2.txt");
        std::fs::write(&bom_comment, format!("\u{feff}# only a comment\nname X\ntap b\n")).unwrap();
        assert_eq!(crate::cli_exec::load_macro_file(&bom_comment).unwrap().name, "X");
        // UTF-16 as Windows PowerShell 5 writes it
        let utf16 = dir.join("utf16.txt");
        let mut bytes = vec![0xFF, 0xFE];
        for u in text.encode_utf16() {
            bytes.extend_from_slice(&u.to_le_bytes());
        }
        std::fs::write(&utf16, &bytes).unwrap();
        let e = crate::cli_exec::load_macro_file(&utf16).unwrap_err();
        assert_eq!(e.exit_code(), 1);
        assert!(e.to_string().contains("UTF-16") && e.to_string().contains("save it as UTF-8"), "{e}");
        let big_endian = dir.join("utf16be.txt");
        std::fs::write(&big_endian, [0xFE, 0xFF, 0x00, 0x61]).unwrap();
        assert!(crate::cli_exec::load_macro_file(&big_endian).unwrap_err().to_string().contains("UTF-16"));
        // other bytes that are not UTF-8
        let latin1 = dir.join("latin1.txt");
        std::fs::write(&latin1, b"name caf\xE9\ntap a\n").unwrap();
        let e = crate::cli_exec::load_macro_file(&latin1).unwrap_err().to_string();
        assert!(e.contains("not valid UTF-8") && e.contains("offset 8"), "{e}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn saving_a_file_without_events_over_a_macro_a_button_uses_is_refused_before_the_question() {
        let dir = std::env::temp_dir().join(format!("rvt-cli-empty-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let empty = dir.join("empty.txt");
        std::fs::write(&empty, "name X\n").unwrap();
        let f = empty.to_string_lossy().to_string();
        let mut d = quick_device();
        let body = crate::macros::Macro::from_text("name Hi\ntap a\n").unwrap().encode().unwrap();
        d.transport_mut().put_macro(2, &body, "Hi");
        d.transport_mut().mem[0x600 + 20..0x600 + 24].copy_from_slice(&[0x05, 0x00, 0x02, 0x00]); // forward -> macro 3
        d.transport_mut().log.clear();
        // no --yes: the refusal comes before any question would be asked (there is no terminal here)
        let (o, c) = opts_for(&["macro", "save", "3", &f]);
        let e = execute(&mut d, &o, &c, None, 0x1416).unwrap_err();
        assert_eq!(e.exit_code(), 1);
        assert!(e.to_string().contains("profile 1 \"CFG1\" button forward"), "{e}");
        assert_eq!(a5_count(&mut d), 0);
        assert!(matches!(d.read_macro(2).unwrap(), crate::macro_dev::MacroEntry::Macro(_)));
        // and an empty file into a slot nobody uses is fine
        let (o, c) = opts_for(&["macro", "save", "4", &f, "--yes"]);
        execute(&mut d, &o, &c, None, 0x1416).unwrap();
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn keys_table_is_printed_without_a_device() {
        // run_inner would print it; here only that it parses and renders
        assert_eq!(parse(&["keys"]).unwrap().command, Command::Keys);
        assert!(crate::keys::render_table().contains("volume-up"));
    }

    // ---- pairing through the CLI layer ----

    struct Typed(Option<String>, Vec<String>);

    impl crate::pairing::PairHost for Typed {
        fn say(&mut self, line: &str) {
            self.1.push(line.to_string());
        }
        fn ask(&mut self, _prompt: &str) -> Option<String> {
            self.0.clone()
        }
        fn random4(&mut self) -> [u8; 4] {
            [1, 2, 3, 4]
        }
    }

    fn quick_pairing() -> PairTiming {
        PairTiming {
            poll_interval: Duration::ZERO,
            reconnect_wait: Duration::from_millis(20),
            reconnect_poll: Duration::ZERO,
            exit_checks: 3,
            ..PairTiming::VENDOR
        }
    }

    #[test]
    fn pair_status_exit_and_pair_through_exec_pair() {
        use crate::fake::FakeReceiver;
        let timing = quick_pairing();
        let mut rx = FakeReceiver::new();
        let mut host = Typed(None, Vec::new());
        crate::cli_exec::exec_pair(&mut rx, &Command::PairStatus, &mut host, &timing).unwrap();
        assert_eq!(rx.log.len(), 2);
        // without the word: nothing changes
        let mut host = Typed(Some("yes".into()), Vec::new());
        crate::cli_exec::exec_pair(&mut rx, &Command::Pair, &mut host, &timing).unwrap();
        assert_eq!(rx.work_mode, 0);
        assert!(!rx.log.iter().any(|f| f[0] == 0xA0 || f[0] == 0xA1));
        // with it
        let mut host = Typed(Some("pair".into()), Vec::new());
        crate::cli_exec::exec_pair(&mut rx, &Command::Pair, &mut host, &timing).unwrap();
        assert_eq!(rx.address(), [1, 2, 3, 4]);
        // exit
        rx.work_mode = 1;
        crate::cli_exec::exec_pair(&mut rx, &Command::PairExit, &mut host, &timing).unwrap();
        assert_eq!(rx.work_mode, 0);
        // the mouse path refuses pairing commands
        let mut d = quick_device();
        let err = execute(&mut d, &Options::default(), &Command::Pair, None, 0x1416).unwrap_err();
        assert!(matches!(err, Error::Usage(_)));
        assert!(d.transport_mut().log.is_empty());
    }
}
