//! Text backup of a profile block.
//!
//! ```text
//! rvt-backup 1
//! profile: 0
//! created: 1700000000
//! mouse-pid: 0x4616
//! firmware: 1.45
//!
//! 0000: 03 00 01 00 ... (16 bytes per line, 64 lines, offset relative to the profile base)
//! ```

use crate::error::Error;
use crate::profile;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

const MAGIC: &str = "rvt-backup 1";
const LINE_BYTES: usize = 16;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Backup {
    pub profile: u8,
    /// Unix seconds.
    pub created: u64,
    pub mouse_pid: Option<u16>,
    /// Firmware as `major.minor`.
    pub firmware: Option<String>,
    /// Exactly 1024 bytes.
    pub block: Vec<u8>,
}

pub fn render(b: &Backup) -> String {
    let mut s = String::new();
    s.push_str(MAGIC);
    s.push('\n');
    s.push_str(&format!("profile: {}\n", b.profile));
    s.push_str(&format!("created: {}\n", b.created));
    if let Some(pid) = b.mouse_pid {
        s.push_str(&format!("mouse-pid: {pid:#06x}\n"));
    }
    if let Some(fw) = &b.firmware {
        s.push_str(&format!("firmware: {fw}\n"));
    }
    s.push('\n');
    for (i, line) in b.block.chunks(LINE_BYTES).enumerate() {
        s.push_str(&format!("{:04X}:", i * LINE_BYTES));
        for byte in line {
            s.push_str(&format!(" {byte:02x}"));
        }
        s.push('\n');
    }
    s
}

fn bad(msg: impl Into<String>) -> Error {
    Error::Invalid(format!("backup file: {}", msg.into()))
}

pub fn parse(text: &str) -> Result<Backup, Error> {
    let mut lines = text.lines();
    match lines.next() {
        Some(first) if first.trim() == MAGIC => {}
        _ => return Err(bad(format!("first line must be \"{MAGIC}\""))),
    }

    let mut profile_no: Option<u8> = None;
    let mut created: Option<u64> = None;
    let mut mouse_pid: Option<u16> = None;
    let mut firmware: Option<String> = None;
    let mut saw_blank = false;
    for line in lines.by_ref() {
        let line = line.trim();
        if line.is_empty() {
            saw_blank = true;
            break;
        }
        let Some((key, val)) = line.split_once(':') else {
            return Err(bad(format!("header line \"{line}\" is not \"key: value\"")));
        };
        let val = val.trim();
        match key.trim() {
            "profile" => {
                let n: u8 = val.parse().map_err(|_| bad(format!("profile \"{val}\" is not a number")))?;
                if n >= profile::COUNT {
                    return Err(bad(format!("profile {n} out of range 0..=7")));
                }
                profile_no = Some(n);
            }
            "created" => {
                created = Some(val.parse().map_err(|_| bad(format!("created \"{val}\" is not a number")))?);
            }
            "mouse-pid" => {
                let digits = val.trim_start_matches("0x").trim_start_matches("0X");
                mouse_pid = Some(
                    u16::from_str_radix(digits, 16)
                        .map_err(|_| bad(format!("mouse-pid \"{val}\" is not a hex number")))?,
                );
            }
            "firmware" => firmware = Some(val.to_string()),
            _ => {}
        }
    }
    if !saw_blank {
        return Err(bad("no blank line after the header"));
    }
    let profile_no = profile_no.ok_or_else(|| bad("header lacks \"profile\""))?;
    let created = created.ok_or_else(|| bad("header lacks \"created\""))?;

    let mut block = Vec::with_capacity(profile::SIZE);
    for line in lines {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let Some((label, data)) = line.split_once(':') else {
            return Err(bad(format!("data line \"{line}\" has no offset")));
        };
        let offset = usize::from_str_radix(label.trim(), 16)
            .map_err(|_| bad(format!("offset \"{}\" is not hex", label.trim())))?;
        if offset != block.len() {
            return Err(bad(format!(
                "line at offset {offset:04X} where {:04X} was expected",
                block.len()
            )));
        }
        let mut count = 0;
        for tok in data.split_whitespace() {
            if tok.len() != 2 {
                return Err(bad(format!("\"{tok}\" is not a byte")));
            }
            let b = u8::from_str_radix(tok, 16).map_err(|_| bad(format!("\"{tok}\" is not a byte")))?;
            block.push(b);
            count += 1;
        }
        if count != LINE_BYTES {
            return Err(bad(format!("line at offset {offset:04X} has {count} bytes, expected {LINE_BYTES}")));
        }
        if block.len() > profile::SIZE {
            return Err(bad(format!("more than {} bytes", profile::SIZE)));
        }
    }
    if block.len() != profile::SIZE {
        return Err(bad(format!("{} bytes of data, expected exactly {}", block.len(), profile::SIZE)));
    }
    Ok(Backup {
        profile: profile_no,
        created,
        mouse_pid,
        firmware,
        block,
    })
}

/// `%LOCALAPPDATA%\rvt\backups`, or the current directory when the variable is missing.
pub fn default_dir() -> PathBuf {
    match std::env::var_os("LOCALAPPDATA") {
        Some(base) if !base.is_empty() => PathBuf::from(base).join("rvt").join("backups"),
        _ => PathBuf::from("."),
    }
}

/// `profile<N>-<unix seconds>.txt` in the default directory.
pub fn default_path(profile: u8, unix_seconds: u64) -> PathBuf {
    default_dir().join(format!("profile{profile}-{unix_seconds}.txt"))
}

/// Write the backup. With `overwrite` false an existing file is never replaced: a
/// numeric suffix is added instead. Missing parent directories are created.
/// Returns the path actually written.
pub fn save(path: &Path, b: &Backup, overwrite: bool) -> Result<PathBuf, Error> {
    let io = |e: std::io::Error, p: &Path| Error::Io(format!("cannot write backup {}: {e}", p.display()));
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent).map_err(|e| io(e, path))?;
        }
    }
    let text = render(b);
    if overwrite {
        fs::write(path, text).map_err(|e| io(e, path))?;
        return Ok(path.to_path_buf());
    }
    let stem = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let ext = path.extension().map(|s| s.to_string_lossy().into_owned());
    for n in 0..1000u32 {
        let candidate = if n == 0 {
            path.to_path_buf()
        } else {
            let name = match &ext {
                Some(e) => format!("{stem}-{n}.{e}"),
                None => format!("{stem}-{n}"),
            };
            path.with_file_name(name)
        };
        match fs::OpenOptions::new().write(true).create_new(true).open(&candidate) {
            Ok(mut f) => {
                f.write_all(text.as_bytes()).map_err(|e| io(e, &candidate))?;
                return Ok(candidate);
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(io(e, &candidate)),
        }
    }
    Err(Error::Io(format!("cannot find a free file name next to {}", path.display())))
}

pub fn load(path: &Path) -> Result<Backup, Error> {
    let text = fs::read_to_string(path)
        .map_err(|e| Error::Invalid(format!("cannot read backup {}: {e}", path.display())))?;
    parse(&text)
}

#[cfg(test)]
mod tests {
    use super::*;

    const FIXTURE: &[u8] = include_bytes!("../tests/fixtures/vt7max_profile0.bin");

    fn sample() -> Backup {
        Backup {
            profile: 3,
            created: 1_700_000_000,
            mouse_pid: Some(0x4616),
            firmware: Some("1.45".to_string()),
            block: FIXTURE.to_vec(),
        }
    }

    #[test]
    fn round_trip() {
        let b = sample();
        let text = render(&b);
        assert_eq!(parse(&text).unwrap(), b);
    }

    #[test]
    fn round_trip_without_optional_headers() {
        let mut b = sample();
        b.mouse_pid = None;
        b.firmware = None;
        assert_eq!(parse(&render(&b)).unwrap(), b);
    }

    #[test]
    fn format_is_as_specified() {
        let text = render(&sample());
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines[0], "rvt-backup 1");
        assert_eq!(lines[1], "profile: 3");
        assert_eq!(lines[2], "created: 1700000000");
        assert_eq!(lines[3], "mouse-pid: 0x4616");
        assert_eq!(lines[4], "firmware: 1.45");
        assert_eq!(lines[5], "");
        assert_eq!(lines[6], "0000: 03 00 01 00 03 00 04 00 03 00 02 00 08 00 05 00");
        assert_eq!(lines.len(), 6 + 64);
        assert!(lines[69].starts_with("03F0:"));
    }

    #[test]
    fn rejects_wrong_size() {
        let text = render(&sample());
        // drop the last data line
        let short: String = text.lines().take(69).map(|l| format!("{l}\n")).collect();
        assert!(parse(&short).is_err());
        // add a line
        let long = format!("{text}0400: {}\n", vec!["00"; 16].join(" "));
        assert!(parse(&long).is_err());
        // a short line
        let cut = text.replacen("0000: 03 00 01 00 03 00 04 00 03 00 02 00 08 00 05 00", "0000: 03 00", 1);
        assert!(parse(&cut).is_err());
        // empty data
        assert!(parse("rvt-backup 1\nprofile: 0\ncreated: 1\n\n").is_err());
    }

    #[test]
    fn rejects_malformed() {
        let text = render(&sample());
        assert!(parse("").is_err());
        assert!(parse(&text.replacen("rvt-backup 1", "rvt-backup 2", 1)).is_err());
        assert!(parse(&text.replacen("profile: 3\n", "", 1)).is_err());
        assert!(parse(&text.replacen("profile: 3", "profile: 9", 1)).is_err());
        assert!(parse(&text.replacen("created: 1700000000\n", "", 1)).is_err());
        assert!(parse(&text.replacen("0010:", "0020:", 1)).is_err());
        assert!(parse(&text.replacen("00 05 00", "00 zz 00", 1)).is_err());
        assert!(parse(&text.replacen("mouse-pid: 0x4616", "mouse-pid: nope", 1)).is_err());
    }

    #[test]
    fn default_path_shape() {
        let p = default_path(2, 1234);
        assert_eq!(p.file_name().unwrap().to_string_lossy(), "profile2-1234.txt");
    }

    #[test]
    fn save_and_load() {
        let dir = std::env::temp_dir().join(format!("rvt-backup-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let path = dir.join("nested").join("profile3-1.txt");
        let b = sample();
        let written = save(&path, &b, false).unwrap();
        assert_eq!(written, path);
        assert_eq!(load(&written).unwrap(), b);
        // a second save must not replace the first
        let second = save(&path, &b, false).unwrap();
        assert_ne!(second, path);
        assert!(second.to_string_lossy().ends_with("profile3-1-1.txt"));
        // overwrite replaces
        let third = save(&path, &b, true).unwrap();
        assert_eq!(third, path);
        let _ = fs::remove_dir_all(&dir);
    }
}
