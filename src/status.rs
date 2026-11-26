//! Pure: the 16-byte periodic status report (input report 0x07). See PROTOCOL.md section 4.

use crate::error::Error;
use crate::profile;
use std::fmt;

pub const STATUS_REPORT_ID: u8 = 0x07;
pub const STATUS_LEN: usize = 16;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Status {
    /// Low nibble of byte 1: 0 receiver, 2 cable.
    pub link: u8,
    /// High nibble of byte 1.
    pub sensor_class: u8,
    /// Active DPI stage, 0-based.
    pub active_stage: u8,
    pub dpi_x: u16,
    pub dpi_y: u16,
    pub battery_state: u8,
    pub battery_percent: u8,
    pub backlight_mode: u8,
    pub key_scan_index: u8,
    pub polling_code: u8,
    pub profile: u8,
    pub mouse_pid: u16,
    pub button_type: u8,
}

/// Parse a status report, including its report id byte.
pub fn parse(buf: &[u8]) -> Result<Status, Error> {
    if buf.len() < STATUS_LEN {
        return Err(Error::Protocol(format!(
            "status report is {} bytes, expected {STATUS_LEN}",
            buf.len()
        )));
    }
    if buf[0] != STATUS_REPORT_ID {
        return Err(Error::Protocol(format!(
            "status report has id {:#04x}, expected {STATUS_REPORT_ID:#04x}",
            buf[0]
        )));
    }
    Ok(Status {
        link: buf[1] & 0x0F,
        sensor_class: buf[1] >> 4,
        active_stage: buf[2],
        dpi_x: u16::from_le_bytes([buf[3], buf[4]]),
        dpi_y: u16::from_le_bytes([buf[5], buf[6]]),
        battery_state: buf[7],
        battery_percent: buf[8],
        backlight_mode: buf[9],
        key_scan_index: buf[10],
        polling_code: buf[11],
        profile: buf[12],
        mouse_pid: u16::from_le_bytes([buf[13], buf[14]]),
        button_type: buf[15],
    })
}

impl fmt::Display for Status {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let link = match self.link {
            0 => "receiver".to_string(),
            2 => "cable".to_string(),
            n => format!("unknown ({n})"),
        };
        writeln!(f, "link:             {link}")?;
        writeln!(f, "sensor class:     {}", self.sensor_class)?;
        // Profile numbers are 1-based in all output; `self.profile` is the raw byte.
        if self.profile < profile::COUNT {
            writeln!(f, "active profile:   {}", self.profile + 1)?;
        } else {
            writeln!(f, "active profile:   unknown (the report says {:#04x})", self.profile)?;
        }
        writeln!(
            f,
            "active DPI stage: {} (index {})",
            u16::from(self.active_stage) + 1,
            self.active_stage
        )?;
        writeln!(f, "DPI:              X {}, Y {}", self.dpi_x, self.dpi_y)?;
        writeln!(
            f,
            "battery:          {} % (state {})",
            self.battery_percent, self.battery_state
        )?;
        writeln!(f, "backlight mode:   {}", self.backlight_mode)?;
        match profile::key_scan_hz_from_code(self.key_scan_index) {
            Some(hz) => writeln!(f, "key scan rate:    {hz} Hz (index {})", self.key_scan_index)?,
            None => writeln!(f, "key scan rate:    unknown (index {})", self.key_scan_index)?,
        }
        match profile::polling_hz_from_code(self.polling_code) {
            Some(hz) => writeln!(f, "polling rate:     {hz} Hz (code {:#04x})", self.polling_code)?,
            None => writeln!(f, "polling rate:     unknown (code {:#04x})", self.polling_code)?,
        }
        writeln!(f, "mouse product id: {:#06x}", self.mouse_pid)?;
        write!(f, "button type:      {}", self.button_type)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: [u8; 16] = [
        0x07, 0x20, 0x04, 0x80, 0x0C, 0x80, 0x0C, 0x01, 0x3B, 0x00, 0x03, 0x81, 0x00, 0x16, 0x46, 0x00,
    ];

    #[test]
    fn parses_sample() {
        let s = parse(&SAMPLE).unwrap();
        assert_eq!(s.link, 0);
        assert_eq!(s.sensor_class, 2);
        assert_eq!(s.active_stage, 4);
        assert_eq!(s.dpi_x, 3200);
        assert_eq!(s.dpi_y, 3200);
        assert_eq!(s.battery_state, 1);
        assert_eq!(s.battery_percent, 59);
        assert_eq!(s.backlight_mode, 0);
        assert_eq!(s.key_scan_index, 3);
        assert_eq!(s.polling_code, 0x81);
        assert_eq!(s.profile, 0);
        assert_eq!(s.mouse_pid, 0x4616);
        assert_eq!(s.button_type, 0);
    }

    #[test]
    fn display_is_decoded() {
        let text = parse(&SAMPLE).unwrap().to_string();
        assert!(text.contains("8000 Hz"));
        assert!(text.contains("1000 Hz"));
        assert!(text.contains("59 %"));
        assert!(text.contains("0x4616"));
        assert!(text.contains("receiver"));
    }

    #[test]
    fn the_active_profile_is_printed_1_based() {
        let mut report = SAMPLE;
        for (raw, shown) in [(0u8, "active profile:   1\n"), (1, "active profile:   2\n"), (7, "active profile:   8\n")] {
            report[12] = raw;
            let text = parse(&report).unwrap().to_string();
            assert!(text.contains(shown), "raw {raw}: {text}");
        }
        report[12] = 9;
        let text = parse(&report).unwrap().to_string();
        assert!(text.contains("active profile:   unknown (the report says 0x09)"), "{text}");
        // the struct keeps the raw byte
        assert_eq!(parse(&SAMPLE).unwrap().profile, 0);
    }

    #[test]
    fn rejects_bad_reports() {
        assert!(parse(&SAMPLE[..15]).is_err());
        let mut wrong = SAMPLE;
        wrong[0] = 0x06;
        assert!(parse(&wrong).is_err());
    }
}
