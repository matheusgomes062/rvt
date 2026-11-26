//! Pure protocol layer: constants, frame builders, reply classification.
//! See docs/PROTOCOL.md section 2.

/// Output report id of the command channel.
pub const REPORT_ID: u8 = 0x06;
/// Command payload length (without the report id).
pub const FRAME_LEN: usize = 32;
/// Reply buffer length: status byte plus 32 bytes.
pub const REPLY_LEN: usize = 33;

pub const OP_READ: u8 = 0xA4;
pub const OP_WRITE: u8 = 0xA5;
pub const OP_INFO: u8 = 0xA3;
pub const OP_MODE: u8 = 0xA7;
pub const OP_RECEIVER: u8 = 0xB0;

// Frames the receiver answers itself (no link byte, section 2.6 and 7). The first
// byte is the command.
/// `A0 81`: the receiver enters pairing mode.
pub const RX_PAIR_ENTER: u8 = 0xA0;
/// `A1 8F r0 r1 r2 r3` sets the radio address, `A1 84` leaves pairing mode.
pub const RX_PAIR_CONFIG: u8 = 0xA1;
pub const RX_PAIR_ADDRESS: u8 = 0x8F;
pub const RX_PAIR_EXIT: u8 = 0x84;
pub const RX_PAIR_ENTER_ARG: u8 = 0x81;
/// `A3 A4 len addr`: read the receiver's own memory.
pub const RX_READ: u8 = 0xA3;
/// `A7`: the receiver's work mode.
pub const RX_MODE: u8 = 0xA7;
/// Largest read of the receiver's own memory rvt allows, and the end of the part of
/// it that may be read.
pub const RX_READ_MAX: usize = 16;
pub const RX_READ_LIMIT: u32 = 0x100;

/// Read size the vendor application uses.
pub const READ_CHUNK: usize = 16;
/// Largest read the firmware accepts (28 is rejected).
pub const READ_MAX: usize = 24;
/// Largest write of the settings and button fields.
pub const WRITE_MAX: usize = 16;
/// Largest write frame of any kind: a chunk of a macro body.
pub const WRITE_LIMIT: usize = 24;

/// Offset of the data bytes of a read reply (after status and three zero bytes).
pub const READ_DATA_OFFSET: usize = 4;

const STATUS_OK: u8 = 0x01;
const STATUS_BUSY: u8 = 0x02;

/// First payload byte of commands addressed to the mouse.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Link {
    /// Through the 2.4 GHz receiver.
    Wireless,
    /// Mouse on its USB cable.
    Wired,
}

impl Link {
    pub const fn byte(self) -> u8 {
        match self {
            Link::Wireless => 0xA5,
            Link::Wired => 0xFF,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Link::Wireless => "wireless",
            Link::Wired => "wired",
        }
    }

    /// Product ids of 0x4000 and above are mice on their own cable.
    pub fn default_for_pid(pid: u16) -> Link {
        if pid >= 0x4000 {
            Link::Wired
        } else {
            Link::Wireless
        }
    }
}

/// Outcome of one look at the reply buffer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reply {
    /// Done, data follows.
    Ok,
    /// Ask again.
    Busy,
    /// Nothing yet (all zero). Ask again; an unmapped address stays like this.
    Pending,
    /// The device refused the command.
    Rejected,
}

pub fn classify(reply: &[u8]) -> Reply {
    match reply.first() {
        Some(&STATUS_OK) => Reply::Ok,
        Some(&STATUS_BUSY) => Reply::Busy,
        Some(&0) | None => {
            if reply.iter().all(|&b| b == 0) {
                Reply::Pending
            } else {
                Reply::Rejected
            }
        }
        Some(_) => Reply::Rejected,
    }
}

/// `[link] A4 [len] [addr u32 LE]`. Panics when `len` is outside 1..=READ_MAX.
pub fn read_frame(link: Link, addr: u32, len: usize) -> [u8; FRAME_LEN] {
    assert!(
        (1..=READ_MAX).contains(&len),
        "read length {len} outside 1..={READ_MAX}"
    );
    let mut f = [0u8; FRAME_LEN];
    f[0] = link.byte();
    f[1] = OP_READ;
    f[2] = len as u8;
    f[3..7].copy_from_slice(&addr.to_le_bytes());
    f
}

/// `[link] A5 [len] [addr u32 LE] [data]`. Panics when `data` is longer than
/// WRITE_LIMIT. Empty `data` gives the zero-length write the vendor uses to make the
/// firmware take over a macro or a deleted name.
pub fn write_frame(link: Link, addr: u32, data: &[u8]) -> [u8; FRAME_LEN] {
    assert!(
        data.len() <= WRITE_LIMIT,
        "write length {} above {WRITE_LIMIT}",
        data.len()
    );
    let mut f = [0u8; FRAME_LEN];
    f[0] = link.byte();
    f[1] = OP_WRITE;
    f[2] = data.len() as u8;
    f[3..7].copy_from_slice(&addr.to_le_bytes());
    f[7..7 + data.len()].copy_from_slice(data);
    f
}

/// `[link] A3 [arg]`: mouse information.
pub fn info_frame(link: Link, arg: u8) -> [u8; FRAME_LEN] {
    let mut f = [0u8; FRAME_LEN];
    f[0] = link.byte();
    f[1] = OP_INFO;
    f[2] = arg;
    f
}

/// `[link] A7`: work mode.
pub fn mode_frame(link: Link) -> [u8; FRAME_LEN] {
    let mut f = [0u8; FRAME_LEN];
    f[0] = link.byte();
    f[1] = OP_MODE;
    f
}

/// `B0 [arg]`: receiver information. No link byte, the receiver answers itself.
pub fn receiver_frame(arg: u8) -> [u8; FRAME_LEN] {
    let mut f = [0u8; FRAME_LEN];
    f[0] = OP_RECEIVER;
    f[1] = arg;
    f
}

/// `A7`: the receiver's work mode (no link byte).
pub fn receiver_mode_frame() -> [u8; FRAME_LEN] {
    let mut f = [0u8; FRAME_LEN];
    f[0] = RX_MODE;
    f
}

/// `A3 A4 [len] [addr u32 LE]`: read the receiver's own memory. Panics when `len`
/// is outside 1..=RX_READ_MAX.
pub fn receiver_read_frame(addr: u32, len: usize) -> [u8; FRAME_LEN] {
    assert!(
        (1..=RX_READ_MAX).contains(&len),
        "receiver read length {len} outside 1..={RX_READ_MAX}"
    );
    let mut f = [0u8; FRAME_LEN];
    f[0] = RX_READ;
    f[1] = OP_READ;
    f[2] = len as u8;
    f[3..7].copy_from_slice(&addr.to_le_bytes());
    f
}

/// `A0 81`: the receiver enters pairing mode.
pub fn pair_enter_frame() -> [u8; FRAME_LEN] {
    let mut f = [0u8; FRAME_LEN];
    f[0] = RX_PAIR_ENTER;
    f[1] = RX_PAIR_ENTER_ARG;
    f
}

/// `A1 8F r0 r1 r2 r3`: offer a new radio address.
pub fn pair_address_frame(addr: [u8; 4]) -> [u8; FRAME_LEN] {
    let mut f = [0u8; FRAME_LEN];
    f[0] = RX_PAIR_CONFIG;
    f[1] = RX_PAIR_ADDRESS;
    f[2..6].copy_from_slice(&addr);
    f
}

/// `A1 84`: leave pairing mode.
pub fn pair_exit_frame() -> [u8; FRAME_LEN] {
    let mut f = [0u8; FRAME_LEN];
    f[0] = RX_PAIR_CONFIG;
    f[1] = RX_PAIR_EXIT;
    f
}

/// True for the frames the receiver handles itself: no link byte, the first byte is
/// the command.
pub fn is_receiver_frame(frame: &[u8; FRAME_LEN]) -> bool {
    matches!(frame[0], OP_RECEIVER | RX_PAIR_ENTER | RX_PAIR_CONFIG | RX_READ | RX_MODE)
}

/// The opcode of an outgoing frame: the first byte of a receiver frame, the second
/// byte of a frame that starts with a link byte.
pub fn opcode(frame: &[u8; FRAME_LEN]) -> u8 {
    if is_receiver_frame(frame) {
        frame[0]
    } else {
        frame[1]
    }
}

/// Structural check of an outgoing frame. Frames to the mouse (link byte first): A3,
/// A4, A5 and A7 with sane lengths and zero padding. Frames to the receiver: B0,
/// A7, A3 A4 (length up to 16, address below 0x100), A0 81, A1 8F plus four bytes
/// and A1 84. The allowlist of the addresses an A5 may write is checked by the
/// caller (see `transport::validate_outgoing`).
pub fn check_frame(frame: &[u8; FRAME_LEN]) -> Result<(), String> {
    match frame[0] {
        OP_RECEIVER => {
            if frame[1] > 1 {
                return Err(format!("B0 argument {:#04x} not allowed", frame[1]));
            }
            return zero_tail(frame, 2);
        }
        RX_MODE => return zero_tail(frame, 1),
        RX_PAIR_ENTER => {
            if frame[1] != RX_PAIR_ENTER_ARG {
                return Err(format!("A0 {:#04x} not allowed", frame[1]));
            }
            return zero_tail(frame, 2);
        }
        RX_PAIR_CONFIG => {
            return match frame[1] {
                RX_PAIR_ADDRESS => zero_tail(frame, 6),
                RX_PAIR_EXIT => zero_tail(frame, 2),
                other => Err(format!("A1 {other:#04x} not allowed")),
            };
        }
        RX_READ => {
            if frame[1] != OP_READ {
                return Err(format!("A3 {:#04x} not allowed on the receiver", frame[1]));
            }
            let len = usize::from(frame[2]);
            if !(1..=RX_READ_MAX).contains(&len) {
                return Err(format!("receiver read length {len} not allowed"));
            }
            let addr = u32::from_le_bytes([frame[3], frame[4], frame[5], frame[6]]);
            if addr >= RX_READ_LIMIT {
                return Err(format!("receiver address {addr:#x} not allowed"));
            }
            return zero_tail(frame, 7);
        }
        _ => {}
    }
    if frame[0] != Link::Wireless.byte() && frame[0] != Link::Wired.byte() {
        return Err(format!("link byte {:#04x} not allowed", frame[0]));
    }
    match frame[1] {
        OP_READ => {
            let len = usize::from(frame[2]);
            if !(1..=READ_MAX).contains(&len) {
                return Err(format!("read length {len} not allowed"));
            }
            zero_tail(frame, 7)
        }
        OP_WRITE => {
            let len = usize::from(frame[2]);
            if len > WRITE_LIMIT {
                return Err(format!("write length {len} not allowed"));
            }
            zero_tail(frame, 7 + len)
        }
        OP_INFO => {
            if frame[2] > 1 {
                return Err(format!("A3 argument {:#04x} not allowed", frame[2]));
            }
            zero_tail(frame, 3)
        }
        OP_MODE => zero_tail(frame, 2),
        other => Err(format!("opcode {other:#04x} not allowed")),
    }
}

fn zero_tail(frame: &[u8; FRAME_LEN], from: usize) -> Result<(), String> {
    if frame[from..].iter().all(|&b| b == 0) {
        Ok(())
    } else {
        Err("unexpected bytes after the command".to_string())
    }
}

/// Decoded A3 reply.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MouseInfo {
    /// Firmware version as an integer: 145 is 1.45.
    pub version: u16,
    pub product_id: u16,
}

/// `01 [version u16 LE] 00 00 [pid u16 LE] 0F 02 01`
pub fn parse_mouse_info(r: &[u8; REPLY_LEN]) -> MouseInfo {
    MouseInfo {
        version: u16::from_le_bytes([r[1], r[2]]),
        product_id: u16::from_le_bytes([r[5], r[6]]),
    }
}

/// Decoded B0 reply.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ReceiverInfo {
    /// Version byte: 30 is 0.30.
    pub version: u8,
    pub product_id: u16,
}

/// `01 [version] 00 00 00 [pid u16 LE] [one more byte]`
pub fn parse_receiver_info(r: &[u8; REPLY_LEN]) -> ReceiverInfo {
    ReceiverInfo {
        version: r[1],
        product_id: u16::from_le_bytes([r[5], r[6]]),
    }
}

/// Version integer as `major.minor`: 145 is "1.45", 30 is "0.30".
pub fn format_version(v: u32) -> String {
    format!("{}.{:02}", v / 100, v % 100)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn padded(prefix: &[u8], total: usize) -> Vec<u8> {
        let mut v = prefix.to_vec();
        v.resize(total, 0);
        v
    }

    #[test]
    fn read_frame_bytes() {
        let f = read_frame(Link::Wireless, 0x09EC, 16);
        assert_eq!(&f[..], &padded(&[0xA5, 0xA4, 0x10, 0xEC, 0x09, 0x00, 0x00], 32)[..]);
    }

    #[test]
    fn write_frame_bytes() {
        let f = write_frame(Link::Wireless, 0x08C2, &[0x33]);
        assert_eq!(
            &f[..],
            &padded(&[0xA5, 0xA5, 0x01, 0xC2, 0x08, 0x00, 0x00, 0x33], 32)[..]
        );
    }

    #[test]
    fn wired_link_byte() {
        assert_eq!(read_frame(Link::Wired, 0, 1)[0], 0xFF);
        assert_eq!(Link::default_for_pid(0x4616), Link::Wired);
        assert_eq!(Link::default_for_pid(0x1416), Link::Wireless);
    }

    #[test]
    fn other_frames() {
        assert_eq!(&info_frame(Link::Wireless, 1)[..3], &[0xA5, 0xA3, 0x01]);
        assert_eq!(&mode_frame(Link::Wired)[..2], &[0xFF, 0xA7]);
        assert_eq!(&receiver_frame(1)[..2], &[0xB0, 0x01]);
    }

    #[test]
    #[should_panic]
    fn read_over_limit_panics() {
        let _ = read_frame(Link::Wireless, 0, READ_MAX + 1);
    }

    #[test]
    #[should_panic]
    fn write_over_limit_panics() {
        let _ = write_frame(Link::Wireless, 0, &[0; WRITE_LIMIT + 1]);
    }

    #[test]
    fn classification() {
        let mut ok = [0u8; REPLY_LEN];
        ok[0] = 0x01;
        assert_eq!(classify(&ok), Reply::Ok);

        let mut busy = [0u8; REPLY_LEN];
        busy[0] = 0x02;
        assert_eq!(classify(&busy), Reply::Busy);

        assert_eq!(classify(&[0u8; REPLY_LEN]), Reply::Pending);

        let mut rej = [0u8; REPLY_LEN];
        rej[1] = 0xA5;
        rej[2] = 0xA4;
        rej[3] = 0x1C;
        assert_eq!(classify(&rej), Reply::Rejected);

        let mut odd = [0u8; REPLY_LEN];
        odd[0] = 0x07;
        assert_eq!(classify(&odd), Reply::Rejected);
    }

    #[test]
    fn frame_checks() {
        assert!(check_frame(&read_frame(Link::Wireless, 0x600, 16)).is_ok());
        assert!(check_frame(&write_frame(Link::Wired, 0x600, &[1, 2])).is_ok());
        assert!(check_frame(&info_frame(Link::Wireless, 0)).is_ok());
        assert!(check_frame(&mode_frame(Link::Wireless)).is_ok());
        assert!(check_frame(&receiver_frame(0)).is_ok());

        let mut bad = read_frame(Link::Wireless, 0, 16);
        bad[1] = 0xAD; // factory reset
        assert!(check_frame(&bad).is_err());
        bad[1] = 0xA0; // pairing
        assert!(check_frame(&bad).is_err());
        let mut bad_link = read_frame(Link::Wireless, 0, 16);
        bad_link[0] = 0x00;
        assert!(check_frame(&bad_link).is_err());
        let mut long = read_frame(Link::Wireless, 0, 16);
        long[2] = 28;
        assert!(check_frame(&long).is_err());
        let mut tail = write_frame(Link::Wireless, 0x600, &[1]);
        tail[20] = 1;
        assert!(check_frame(&tail).is_err());
    }

    #[test]
    fn zero_length_and_long_writes() {
        let f = write_frame(Link::Wireless, 0x10001, &[]);
        assert_eq!(&f[..7], &[0xA5, 0xA5, 0x00, 0x01, 0x00, 0x01, 0x00]);
        assert!(check_frame(&f).is_ok());
        let f = write_frame(Link::Wireless, 0x10000, &[7; 24]);
        assert_eq!(f[2], 24);
        assert!(check_frame(&f).is_ok());
        let mut over = write_frame(Link::Wireless, 0x10000, &[7; 24]);
        over[2] = 25;
        assert!(check_frame(&over).is_err());
    }

    #[test]
    fn receiver_frames() {
        assert_eq!(&receiver_mode_frame()[..2], &[0xA7, 0x00]);
        assert_eq!(&receiver_read_frame(0x20, 8)[..7], &[0xA3, 0xA4, 0x08, 0x20, 0, 0, 0]);
        assert_eq!(&pair_enter_frame()[..3], &[0xA0, 0x81, 0x00]);
        assert_eq!(&pair_address_frame([1, 2, 3, 4])[..7], &[0xA1, 0x8F, 1, 2, 3, 4, 0]);
        assert_eq!(&pair_exit_frame()[..3], &[0xA1, 0x84, 0x00]);
        for f in [
            receiver_mode_frame(),
            receiver_read_frame(0x20, 8),
            receiver_read_frame(0xFF, 16),
            pair_enter_frame(),
            pair_address_frame([0, 0, 0, 0]),
            pair_address_frame([0xFF, 1, 0, 0x80]),
            pair_exit_frame(),
        ] {
            assert!(check_frame(&f).is_ok(), "{f:02x?}");
            assert!(is_receiver_frame(&f));
        }
        assert_eq!(opcode(&receiver_mode_frame()), 0xA7);
        assert_eq!(opcode(&pair_exit_frame()), 0xA1);
        assert_eq!(opcode(&read_frame(Link::Wireless, 0, 1)), OP_READ);
        assert!(!is_receiver_frame(&info_frame(Link::Wireless, 0)));
    }

    #[test]
    fn receiver_frames_with_anything_else_are_refused() {
        let base = |b0: u8, b1: u8| {
            let mut f = [0u8; FRAME_LEN];
            f[0] = b0;
            f[1] = b1;
            f
        };
        // other A0 and A1 sub-commands (clear pairing, pairing status, ...)
        for (a, b) in [(0xA0, 0x00), (0xA0, 0x82), (0xA0, 0x01), (0xA1, 0x82), (0xA1, 0x01), (0xA1, 0x00), (0xA1, 0x81)] {
            assert!(check_frame(&base(a, b)).is_err(), "{a:02X} {b:02X}");
        }
        // A3 with anything but A4, a zero or too long read, an address at or above 0x100
        assert!(check_frame(&base(0xA3, 0x00)).is_err());
        let mut f = receiver_read_frame(0x20, 8);
        f[2] = 0;
        assert!(check_frame(&f).is_err());
        f[2] = 17;
        assert!(check_frame(&f).is_err());
        assert!(check_frame(&{ let mut g = receiver_read_frame(0x20, 8); g[3..7].copy_from_slice(&0x100u32.to_le_bytes()); g }).is_err());
        assert!(check_frame(&{ let mut g = receiver_read_frame(0x20, 8); g[5] = 1; g }).is_err());
        // stray bytes after a frame
        let mut f = pair_enter_frame();
        f[5] = 1;
        assert!(check_frame(&f).is_err());
        let mut f = pair_address_frame([1, 2, 3, 4]);
        f[6] = 1;
        assert!(check_frame(&f).is_err());
        let mut f = receiver_mode_frame();
        f[1] = 1;
        assert!(check_frame(&f).is_err());
        // AD stays refused, with or without a link byte
        assert!(check_frame(&base(0xAD, 0x52)).is_err());
        assert!(check_frame(&base(0xA5, 0xAD)).is_err());
    }

    #[test]
    fn info_parsing() {
        let mut r = [0u8; REPLY_LEN];
        r[..10].copy_from_slice(&[0x01, 0x91, 0x00, 0, 0, 0x16, 0x46, 0x0F, 0x02, 0x01]);
        let m = parse_mouse_info(&r);
        assert_eq!(m, MouseInfo { version: 145, product_id: 0x4616 });
        assert_eq!(format_version(u32::from(m.version)), "1.45");

        let mut b = [0u8; REPLY_LEN];
        b[..8].copy_from_slice(&[0x01, 0x1E, 0, 0, 0, 0x16, 0x14, 0]);
        let r = parse_receiver_info(&b);
        assert_eq!(r, ReceiverInfo { version: 30, product_id: 0x1416 });
        assert_eq!(format_version(30), "0.30");
        assert_eq!(format_version(175), "1.75");
    }
}
