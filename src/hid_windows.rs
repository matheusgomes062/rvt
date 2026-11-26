//! Windows HID backend. This is the only module with FFI and the only place unsafe
//! code is allowed. Declared by hand: hid.dll, setupapi.dll and kernel32.dll.
//!
//! Every outgoing frame passes `transport::validate_outgoing` first, so even a bug
//! elsewhere cannot make this module send anything but A3, A4, A5 (allowlisted
//! fields only), A7 and B0 to the mouse, and the pairing frames (A0 81, A1 8F, A1 84,
//! A7, A3 A4) to the receiver. The receiver reuses `HidTransport`; the one extra piece of
//! unsafe code for pairing is the console control handler that turns Ctrl+C into a flag, so
//! the pairing can take the receiver out of pairing mode before the program ends.
//! Two window cosmetics for the window crate live here too (title bar colours, the
//! animation setting), so all FFI stays in this one module.

#![allow(unsafe_code)]

use crate::error::Error;
use crate::protocol::{FRAME_LEN, REPLY_LEN, REPORT_ID};
use crate::transport::{self, Timing, Transport};
use std::ffi::c_void;
use std::io;
use std::ptr;
use std::time::Duration;

const VENDOR_ID: u16 = 0x24AE;
const USAGE_PAGE_VENDOR: u16 = 0xFF00;
const COMMAND_USAGE: u16 = 0x0E;
const COMMAND_OUTPUT_LEN: u16 = 33;
const STATUS_USAGE: u16 = 0x02;
const STATUS_INPUT_LEN: u16 = 16;

// ---------------------------------------------------------------------------
// FFI declarations

type RawHandle = *mut c_void;
const INVALID_HANDLE_VALUE: RawHandle = -1isize as RawHandle;

const GENERIC_READ: u32 = 0x8000_0000;
const GENERIC_WRITE: u32 = 0x4000_0000;
const FILE_SHARE_READ: u32 = 0x1;
const FILE_SHARE_WRITE: u32 = 0x2;
const OPEN_EXISTING: u32 = 3;
const FILE_FLAG_OVERLAPPED: u32 = 0x4000_0000;
const ERROR_IO_PENDING: i32 = 997;
const WAIT_OBJECT_0: u32 = 0;
const WAIT_TIMEOUT: u32 = 0x102;
const DIGCF_PRESENT: u32 = 0x2;
const DIGCF_DEVICEINTERFACE: u32 = 0x10;
const TH32CS_SNAPPROCESS: u32 = 0x2;
const HIDP_STATUS_SUCCESS: i32 = 0x0011_0000;

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Guid {
    data1: u32,
    data2: u16,
    data3: u16,
    data4: [u8; 8],
}

/// {4D1E55B2-F16F-11CF-88CB-001111000030}
const HID_GUID: Guid = Guid {
    data1: 0x4D1E_55B2,
    data2: 0xF16F,
    data3: 0x11CF,
    data4: [0x88, 0xCB, 0x00, 0x11, 0x11, 0x00, 0x00, 0x30],
};

#[repr(C)]
struct SpDeviceInterfaceData {
    cb_size: u32,
    interface_class_guid: Guid,
    flags: u32,
    reserved: usize,
}

#[repr(C)]
#[derive(Default)]
struct HidpCaps {
    usage: u16,
    usage_page: u16,
    input_report_byte_length: u16,
    output_report_byte_length: u16,
    feature_report_byte_length: u16,
    reserved: [u16; 17],
    counts: [u16; 10],
}

#[repr(C)]
struct Overlapped {
    internal: usize,
    internal_high: usize,
    offset: u32,
    offset_high: u32,
    h_event: RawHandle,
}

#[repr(C)]
struct ProcessEntry32W {
    dw_size: u32,
    cnt_usage: u32,
    th32_process_id: u32,
    th32_default_heap_id: usize,
    th32_module_id: u32,
    cnt_threads: u32,
    th32_parent_process_id: u32,
    pc_pri_class_base: i32,
    dw_flags: u32,
    sz_exe_file: [u16; 260],
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct SystemTime {
    fields: [u16; 8],
}

#[repr(C)]
struct TimeZoneInformation {
    bias: i32,
    standard_name: [u16; 32],
    standard_date: SystemTime,
    standard_bias: i32,
    daylight_name: [u16; 32],
    daylight_date: SystemTime,
    daylight_bias: i32,
}

const TIME_ZONE_ID_STANDARD: u32 = 1;
const TIME_ZONE_ID_DAYLIGHT: u32 = 2;
const TIME_ZONE_ID_INVALID: u32 = 0xFFFF_FFFF;

#[link(name = "kernel32")]
extern "system" {
    fn CreateFileW(
        file_name: *const u16,
        desired_access: u32,
        share_mode: u32,
        security_attributes: *mut c_void,
        creation_disposition: u32,
        flags_and_attributes: u32,
        template_file: RawHandle,
    ) -> RawHandle;
    fn CloseHandle(handle: RawHandle) -> i32;
    fn WriteFile(
        handle: RawHandle,
        buffer: *const u8,
        bytes_to_write: u32,
        bytes_written: *mut u32,
        overlapped: *mut Overlapped,
    ) -> i32;
    fn ReadFile(
        handle: RawHandle,
        buffer: *mut u8,
        bytes_to_read: u32,
        bytes_read: *mut u32,
        overlapped: *mut Overlapped,
    ) -> i32;
    fn CreateEventW(
        security_attributes: *mut c_void,
        manual_reset: i32,
        initial_state: i32,
        name: *const u16,
    ) -> RawHandle;
    fn WaitForSingleObject(handle: RawHandle, milliseconds: u32) -> u32;
    fn GetOverlappedResult(
        handle: RawHandle,
        overlapped: *mut Overlapped,
        transferred: *mut u32,
        wait: i32,
    ) -> i32;
    fn CancelIoEx(handle: RawHandle, overlapped: *mut Overlapped) -> i32;
    fn CreateToolhelp32Snapshot(flags: u32, process_id: u32) -> RawHandle;
    fn Process32FirstW(snapshot: RawHandle, entry: *mut ProcessEntry32W) -> i32;
    fn Process32NextW(snapshot: RawHandle, entry: *mut ProcessEntry32W) -> i32;
    fn GetUserDefaultUILanguage() -> u16;
    fn GetTimeZoneInformation(info: *mut TimeZoneInformation) -> u32;
    fn SetConsoleCtrlHandler(handler: Option<extern "system" fn(u32) -> i32>, add: i32) -> i32;
}

#[link(name = "setupapi")]
extern "system" {
    fn SetupDiGetClassDevsW(
        class_guid: *const Guid,
        enumerator: *const u16,
        hwnd_parent: *mut c_void,
        flags: u32,
    ) -> RawHandle;
    fn SetupDiEnumDeviceInterfaces(
        device_info_set: RawHandle,
        device_info_data: *mut c_void,
        interface_class_guid: *const Guid,
        member_index: u32,
        device_interface_data: *mut SpDeviceInterfaceData,
    ) -> i32;
    fn SetupDiGetDeviceInterfaceDetailW(
        device_info_set: RawHandle,
        device_interface_data: *mut SpDeviceInterfaceData,
        detail_data: *mut c_void,
        detail_data_size: u32,
        required_size: *mut u32,
        device_info_data: *mut c_void,
    ) -> i32;
    fn SetupDiDestroyDeviceInfoList(device_info_set: RawHandle) -> i32;
}

#[link(name = "hid")]
extern "system" {
    fn HidD_GetPreparsedData(handle: RawHandle, preparsed: *mut *mut c_void) -> u8;
    fn HidD_FreePreparsedData(preparsed: *mut c_void) -> u8;
    fn HidP_GetCaps(preparsed: *mut c_void, caps: *mut HidpCaps) -> i32;
    fn HidD_GetProductString(handle: RawHandle, buffer: *mut c_void, buffer_length: u32) -> u8;
    fn HidD_GetInputReport(handle: RawHandle, report: *mut c_void, report_length: u32) -> u8;
}

/// DWMWA_CAPTION_COLOR and DWMWA_TEXT_COLOR (Windows 11 build 22000 and later).
const DWMWA_CAPTION_COLOR: u32 = 35;
const DWMWA_TEXT_COLOR: u32 = 36;
const SPI_GETCLIENTAREAANIMATION: u32 = 0x1042;

#[link(name = "dwmapi")]
extern "system" {
    fn DwmSetWindowAttribute(hwnd: RawHandle, attribute: u32, value: *const c_void, size: u32) -> i32;
}

#[link(name = "user32")]
extern "system" {
    fn SystemParametersInfoW(action: u32, param: u32, value: *mut c_void, win_ini: u32) -> i32;
}

// ---------------------------------------------------------------------------
// RAII wrappers

/// A kernel handle, closed on drop.
struct OwnedHandle(RawHandle);

impl Drop for OwnedHandle {
    fn drop(&mut self) {
        // SAFETY: the handle was returned by CreateFileW, CreateEventW or
        // CreateToolhelp32Snapshot, is valid, and is closed exactly once, here.
        unsafe {
            CloseHandle(self.0);
        }
    }
}

/// A SetupDi device information set, destroyed on drop.
struct DevInfoSet(RawHandle);

impl Drop for DevInfoSet {
    fn drop(&mut self) {
        // SAFETY: the set came from SetupDiGetClassDevsW and is destroyed once, here.
        unsafe {
            SetupDiDestroyDeviceInfoList(self.0);
        }
    }
}

/// HID preparsed data, freed on drop.
struct Preparsed(*mut c_void);

impl Drop for Preparsed {
    fn drop(&mut self) {
        // SAFETY: the pointer came from a successful HidD_GetPreparsedData and is
        // freed once, here. No reference into it outlives this guard.
        unsafe {
            HidD_FreePreparsedData(self.0);
        }
    }
}

fn to_wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn os_error(what: &str) -> Error {
    Error::Io(format!("{what}: {}", io::Error::last_os_error()))
}

fn open_path(path: &str, access: u32, overlapped: bool) -> Result<OwnedHandle, Error> {
    let wide = to_wide(path);
    let flags = if overlapped { FILE_FLAG_OVERLAPPED } else { 0 };
    // SAFETY: `wide` is a NUL-terminated UTF-16 string that outlives the call; the
    // security attributes and template handle are allowed to be null.
    let h = unsafe {
        CreateFileW(
            wide.as_ptr(),
            access,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            ptr::null_mut(),
            OPEN_EXISTING,
            flags,
            ptr::null_mut(),
        )
    };
    if h == INVALID_HANDLE_VALUE {
        return Err(os_error(&format!("cannot open {path}")));
    }
    Ok(OwnedHandle(h))
}

// ---------------------------------------------------------------------------
// Enumeration

/// One HID top-level collection of a Rapoo device.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HidInterface {
    pub path: String,
    pub vendor_id: u16,
    pub product_id: u16,
    pub product: String,
    pub usage_page: u16,
    pub usage: u16,
    pub input_len: u16,
    pub output_len: u16,
    pub feature_len: u16,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    Command,
    Status,
}

impl HidInterface {
    /// Which of the two collections rvt uses this is, if any.
    pub fn role(&self) -> Option<Role> {
        if self.usage_page != USAGE_PAGE_VENDOR {
            None
        } else if self.usage == COMMAND_USAGE && self.output_len == COMMAND_OUTPUT_LEN {
            Some(Role::Command)
        } else if self.usage == STATUS_USAGE && self.input_len == STATUS_INPUT_LEN {
            Some(Role::Status)
        } else {
            None
        }
    }

    /// Collections of one USB interface share this key.
    pub fn group_key(&self) -> String {
        group_key(&self.path)
    }
}

/// Device paths look like `\\?\hid#vid_24ae&pid_1416&mi_01&col05#8&5e6f7a8b&0&0004#{guid}`.
/// Collections of the same USB interface share the hardware part (without `&colNN`)
/// and the instance id before its last `&`.
pub fn group_key(path: &str) -> String {
    let lower = path.to_ascii_lowercase();
    let parts: Vec<&str> = lower.split('#').collect();
    if parts.len() < 3 {
        return lower;
    }
    let hardware = match parts[1].find("&col") {
        Some(i) => &parts[1][..i],
        None => parts[1],
    };
    let instance = match parts[2].rfind('&') {
        Some(i) => &parts[2][..i],
        None => parts[2],
    };
    format!("{hardware}|{instance}")
}

fn hex_after(path_lower: &str, tag: &str) -> Option<u16> {
    let i = path_lower.find(tag)? + tag.len();
    u16::from_str_radix(path_lower.get(i..i + 4)?, 16).ok()
}

/// Paths of all present HID interfaces.
fn enumerate_paths() -> Result<Vec<String>, Error> {
    // SAFETY: the GUID is a valid constant; null enumerator and parent window are allowed.
    let set = unsafe {
        SetupDiGetClassDevsW(
            &HID_GUID,
            ptr::null(),
            ptr::null_mut(),
            DIGCF_PRESENT | DIGCF_DEVICEINTERFACE,
        )
    };
    if set == INVALID_HANDLE_VALUE {
        return Err(os_error("cannot list HID devices"));
    }
    let set = DevInfoSet(set);

    let mut paths = Vec::new();
    let mut index = 0u32;
    loop {
        let mut data = SpDeviceInterfaceData {
            cb_size: std::mem::size_of::<SpDeviceInterfaceData>() as u32,
            interface_class_guid: Guid::default(),
            flags: 0,
            reserved: 0,
        };
        // SAFETY: `set` is a valid set; `data` is a properly sized, initialised struct
        // that outlives the call; the optional device info pointer is null.
        let ok = unsafe { SetupDiEnumDeviceInterfaces(set.0, ptr::null_mut(), &HID_GUID, index, &mut data) };
        if ok == 0 {
            break; // ERROR_NO_MORE_ITEMS ends the list; any other error also ends it
        }
        index += 1;

        let mut required = 0u32;
        // SAFETY: a null buffer of size 0 is the documented way to ask for the size.
        unsafe {
            SetupDiGetDeviceInterfaceDetailW(
                set.0,
                &mut data,
                ptr::null_mut(),
                0,
                &mut required,
                ptr::null_mut(),
            );
        }
        if required < 8 {
            continue;
        }
        // Buffer of u32 so the leading cbSize field is aligned. The path starts 4
        // bytes in, as UTF-16, NUL terminated.
        let mut buf = vec![0u32; (required as usize).div_ceil(4)];
        // cbSize of SP_DEVICE_INTERFACE_DETAIL_DATA_W: 8 on 64-bit, 6 on 32-bit.
        buf[0] = if cfg!(target_pointer_width = "64") { 8 } else { 6 };
        // SAFETY: `buf` is at least `required` bytes (rounded up), cbSize is set as the
        // API requires, and `data` is the same struct the size query used.
        let ok = unsafe {
            SetupDiGetDeviceInterfaceDetailW(
                set.0,
                &mut data,
                buf.as_mut_ptr().cast::<c_void>(),
                required,
                ptr::null_mut(),
                ptr::null_mut(),
            )
        };
        if ok == 0 {
            continue;
        }
        let mut units = Vec::new();
        'words: for w in &buf[1..] {
            for u in [*w as u16, (*w >> 16) as u16] {
                if u == 0 {
                    break 'words;
                }
                units.push(u);
            }
        }
        paths.push(String::from_utf16_lossy(&units));
    }
    Ok(paths)
}

/// Read capabilities of one interface. `None` when it cannot be opened or queried.
fn describe(path: &str) -> Option<HidInterface> {
    let lower = path.to_ascii_lowercase();
    let vendor_id = hex_after(&lower, "vid_")?;
    let product_id = hex_after(&lower, "pid_")?;
    // Access 0: query only, no read or write rights needed.
    let handle = open_path(path, 0, false).ok()?;

    let mut pre: *mut c_void = ptr::null_mut();
    // SAFETY: `handle` is a valid open HID handle; `pre` receives the preparsed data.
    if unsafe { HidD_GetPreparsedData(handle.0, &mut pre) } == 0 || pre.is_null() {
        return None;
    }
    let pre = Preparsed(pre);
    let mut caps = HidpCaps::default();
    // SAFETY: `pre.0` is valid preparsed data, `caps` is a properly sized HIDP_CAPS.
    let status = unsafe { HidP_GetCaps(pre.0, &mut caps) };
    if status != HIDP_STATUS_SUCCESS {
        return None;
    }

    let mut name = [0u16; 128];
    // SAFETY: the buffer is `name.len() * 2` bytes long, as the length argument says.
    let got = unsafe {
        HidD_GetProductString(handle.0, name.as_mut_ptr().cast::<c_void>(), (name.len() * 2) as u32)
    };
    let product = if got != 0 {
        let n = name.iter().position(|&c| c == 0).unwrap_or(name.len());
        String::from_utf16_lossy(&name[..n])
    } else {
        String::new()
    };

    Some(HidInterface {
        path: path.to_string(),
        vendor_id,
        product_id,
        product,
        usage_page: caps.usage_page,
        usage: caps.usage,
        input_len: caps.input_report_byte_length,
        output_len: caps.output_report_byte_length,
        feature_len: caps.feature_report_byte_length,
    })
}

/// All HID interfaces of vendor 0x24AE.
pub fn list_interfaces() -> Result<Vec<HidInterface>, Error> {
    let mut out = Vec::new();
    for path in enumerate_paths()? {
        // Only touch Rapoo devices.
        if hex_after(&path.to_ascii_lowercase(), "vid_") != Some(VENDOR_ID) {
            continue;
        }
        if let Some(i) = describe(&path) {
            out.push(i);
        }
    }
    out.sort_by(|a, b| (a.product_id, a.group_key(), &a.path).cmp(&(b.product_id, b.group_key(), &b.path)));
    Ok(out)
}

/// The two collections rvt talks to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Selection {
    pub command: HidInterface,
    pub status: Option<HidInterface>,
}

/// The error for several physical devices. `--pid` only helps when the devices have
/// different product ids; two receivers of the same model cannot be told apart.
fn ambiguous(candidates: &[&HidInterface]) -> Error {
    let mut devices: Vec<(String, u16)> = Vec::new();
    for c in candidates {
        let key = c.group_key();
        if !devices.iter().any(|(k, _)| *k == key) {
            devices.push((key, c.product_id));
        }
    }
    let count_of = |pid: u16| devices.iter().filter(|(_, p)| *p == pid).count();
    let mut pids: Vec<u16> = devices.iter().map(|&(_, p)| p).collect();
    pids.sort_unstable();
    pids.dedup();
    let list = pids.iter().map(|p| format!("{p:#06x}")).collect::<Vec<_>>().join(", ");
    let duplicated: Vec<u16> = pids.iter().copied().filter(|&p| count_of(p) > 1).collect();
    let unique: Vec<u16> = pids.iter().copied().filter(|&p| count_of(p) == 1).collect();
    if duplicated.is_empty() {
        return Error::Usage(format!(
            "several Rapoo devices found (product ids {list}); choose one with --pid"
        ));
    }
    let dup_list = duplicated.iter().map(|p| format!("{p:#06x}")).collect::<Vec<_>>().join(", ");
    let mut msg = format!(
        "several Rapoo devices share the product id {dup_list}, so --pid cannot tell them apart; \
         unplug the receiver or cable you do not want to configure"
    );
    if !unique.is_empty() {
        let u = unique.iter().map(|p| format!("{p:#06x}")).collect::<Vec<_>>().join(", ");
        msg.push_str(&format!(" (or use --pid {u} to pick a device whose product id is unique)"));
    }
    Error::Usage(msg)
}

/// Pick the command collection (and the status collection of the same USB interface).
/// With several devices attached and no `pid` the choice is ambiguous: an error.
pub fn select(all: &[HidInterface], pid: Option<u16>) -> Result<Selection, Error> {
    let candidates: Vec<&HidInterface> = all
        .iter()
        .filter(|i| i.vendor_id == VENDOR_ID && i.role() == Some(Role::Command))
        .filter(|i| pid.is_none_or(|p| i.product_id == p))
        .collect();
    let Some(first) = candidates.first() else {
        let wanted = match pid {
            Some(p) => format!(" with product id {p:#06x}"),
            None => String::new(),
        };
        return Err(Error::NoDevice(format!(
            "no Rapoo device{wanted} with a command interface found; is the receiver plugged in or the mouse on its cable?"
        )));
    };
    let key = first.group_key();
    if candidates.iter().any(|c| c.group_key() != key) {
        return Err(ambiguous(&candidates));
    }
    let status = all
        .iter()
        .find(|i| i.role() == Some(Role::Status) && i.group_key() == key)
        .cloned();
    Ok(Selection {
        command: (*first).clone(),
        status,
    })
}

// ---------------------------------------------------------------------------
// Transport

/// The command channel of one device, plus the path of its status collection.
pub struct HidTransport {
    command: OwnedHandle,
    status_path: Option<String>,
    timing: Timing,
}

/// Open the device and return the transport with the USB product id of the device.
pub fn open(pid: Option<u16>) -> Result<(HidTransport, u16), Error> {
    let selection = select(&list_interfaces()?, pid)?;
    let command = open_path(&selection.command.path, GENERIC_READ | GENERIC_WRITE, false)?;
    Ok((
        HidTransport {
            command,
            status_path: selection.status.map(|s| s.path),
            timing: Timing::VENDOR,
        },
        selection.command.product_id,
    ))
}

// ---------------------------------------------------------------------------
// The receiver, for pairing

/// The command interfaces of the Rapoo receivers attached (USB product id below
/// 0x4000), one per physical device.
pub fn receiver_interfaces(all: &[HidInterface]) -> Vec<HidInterface> {
    let mut out: Vec<HidInterface> = Vec::new();
    for i in all {
        if i.vendor_id == VENDOR_ID
            && i.product_id < 0x4000
            && i.role() == Some(Role::Command)
            && !out.iter().any(|o| o.group_key() == i.group_key())
        {
            out.push(i.clone());
        }
    }
    out
}

/// The command interfaces of the Rapoo devices on their USB cable (product id 0x4000
/// and above), one per physical device. The mouse has to be unplugged for pairing.
pub fn cable_interfaces(all: &[HidInterface]) -> Vec<HidInterface> {
    let mut out: Vec<HidInterface> = Vec::new();
    for i in all {
        if i.vendor_id == VENDOR_ID
            && i.product_id >= 0x4000
            && i.role() == Some(Role::Command)
            && !out.iter().any(|o| o.group_key() == i.group_key())
        {
            out.push(i.clone());
        }
    }
    out
}

/// The command channel of the one attached receiver. Pairing frames go here and
/// nowhere else.
pub struct HidReceiver {
    transport: HidTransport,
    pid: u16,
}

/// Open the receiver. Refuses unless exactly one receiver is attached.
pub fn open_receiver() -> Result<HidReceiver, Error> {
    let found = receiver_interfaces(&list_interfaces()?);
    match found.as_slice() {
        [] => Err(Error::NoDevice(
            "no Rapoo receiver found (the receiver is the USB stick, product id below 0x4000)".to_string(),
        )),
        [one] => {
            let (transport, pid) = open(Some(one.product_id))?;
            Ok(HidReceiver { transport, pid })
        }
        many => {
            let ids: Vec<String> = many.iter().map(|i| format!("{:#06x}", i.product_id)).collect();
            Err(Error::Usage(format!(
                "{} Rapoo receivers are attached ({}); unplug all but one so it is certain which one gets the frames",
                many.len(),
                ids.join(", ")
            )))
        }
    }
}

impl Transport for HidReceiver {
    fn exchange(&mut self, payload: &[u8; FRAME_LEN]) -> Result<[u8; REPLY_LEN], Error> {
        self.transport.exchange(payload)
    }

    fn read_status(&mut self, timeout: Duration) -> Result<Option<Vec<u8>>, Error> {
        self.transport.read_status(timeout)
    }
}

impl crate::pairing::ReceiverPort for HidReceiver {
    fn receivers(&mut self) -> Result<Vec<u16>, Error> {
        Ok(receiver_interfaces(&list_interfaces()?).iter().map(|i| i.product_id).collect())
    }

    fn cables(&mut self) -> Result<Vec<u16>, Error> {
        Ok(cable_interfaces(&list_interfaces()?).iter().map(|i| i.product_id).collect())
    }

    fn pid(&self) -> u16 {
        self.pid
    }

    fn reopen(&mut self, pid: u16) -> Result<(), Error> {
        let found = receiver_interfaces(&list_interfaces()?);
        let matching: Vec<&HidInterface> = found.iter().filter(|i| i.product_id == pid).collect();
        if matching.len() != 1 {
            return Err(Error::NoDevice(format!(
                "{} receiver(s) with product id {pid:#06x} found, expected exactly one",
                matching.len()
            )));
        }
        let (transport, opened) = open(Some(pid))?;
        self.transport = transport;
        self.pid = opened;
        Ok(())
    }
}

impl HidTransport {
    fn write_report(&self, payload: &[u8; FRAME_LEN]) -> Result<(), Error> {
        let mut buf = [0u8; FRAME_LEN + 1];
        buf[0] = REPORT_ID;
        buf[1..].copy_from_slice(payload);
        let mut written = 0u32;
        // SAFETY: the handle is a valid synchronous handle; `buf` is 33 readable bytes
        // that outlive the call; no OVERLAPPED is used.
        let ok = unsafe {
            WriteFile(
                self.command.0,
                buf.as_ptr(),
                buf.len() as u32,
                &mut written,
                ptr::null_mut(),
            )
        };
        if ok == 0 {
            return Err(os_error("cannot write the command report"));
        }
        Ok(())
    }

    fn get_report(&self) -> Result<[u8; REPLY_LEN], Error> {
        let mut buf = [0u8; REPLY_LEN];
        buf[0] = REPORT_ID;
        // SAFETY: the handle is valid; `buf` is 33 writable bytes, the length passed.
        let ok = unsafe {
            HidD_GetInputReport(self.command.0, buf.as_mut_ptr().cast::<c_void>(), buf.len() as u32)
        };
        if ok == 0 {
            return Err(os_error("cannot read the reply report"));
        }
        Ok(buf)
    }
}

impl Transport for HidTransport {
    fn exchange(&mut self, payload: &[u8; FRAME_LEN]) -> Result<[u8; REPLY_LEN], Error> {
        transport::validate_outgoing(payload)?;
        let this = &*self;
        transport::exchange_loop(&this.timing, payload, |p| this.write_report(p), || this.get_report())
    }

    fn read_status(&mut self, timeout: Duration) -> Result<Option<Vec<u8>>, Error> {
        let Some(path) = &self.status_path else {
            return Err(Error::NoDevice(
                "the status collection (usage page 0xFF00, usage 0x02) of this device was not found".to_string(),
            ));
        };
        // Open fresh each time so no old report is waiting in the driver queue.
        let handle = open_path(path, GENERIC_READ, true)?;
        read_overlapped(&handle, timeout)
    }
}

/// One overlapped ReadFile of a status report, with a timeout. On timeout the read
/// is cancelled and awaited before returning, so the buffer and OVERLAPPED are never
/// used by the kernel after they go out of scope.
fn read_overlapped(handle: &OwnedHandle, timeout: Duration) -> Result<Option<Vec<u8>>, Error> {
    // SAFETY: null attributes and name are allowed; manual-reset, initially unsignalled.
    let event = unsafe { CreateEventW(ptr::null_mut(), 1, 0, ptr::null()) };
    if event.is_null() {
        return Err(os_error("cannot create an event"));
    }
    let event = OwnedHandle(event);
    let mut ov = Overlapped {
        internal: 0,
        internal_high: 0,
        offset: 0,
        offset_high: 0,
        h_event: event.0,
    };
    let mut buf = [0u8; STATUS_INPUT_LEN as usize];
    let mut n = 0u32;

    // SAFETY: `handle` is a valid overlapped handle. `buf`, `n` and `ov` are locals that
    // stay alive until the request has completed or been cancelled and awaited below.
    let ok = unsafe { ReadFile(handle.0, buf.as_mut_ptr(), buf.len() as u32, &mut n, &mut ov) };
    if ok == 0 {
        let err = io::Error::last_os_error();
        if err.raw_os_error() != Some(ERROR_IO_PENDING) {
            return Err(Error::Io(format!("cannot read a status report: {err}")));
        }
        let ms = timeout.as_millis().min(u128::from(u32::MAX - 1)) as u32;
        // SAFETY: `event` is a valid event handle.
        let waited = unsafe { WaitForSingleObject(event.0, ms) };
        if waited != WAIT_OBJECT_0 {
            // Timed out (or the wait failed): cancel and wait for the cancellation to
            // finish so the kernel is done with `buf` and `ov`.
            let mut n2 = 0u32;
            // SAFETY: `ov` is the OVERLAPPED of the pending request on `handle`; the
            // blocking GetOverlappedResult returns only once the request is finished.
            let done = unsafe {
                CancelIoEx(handle.0, &mut ov);
                GetOverlappedResult(handle.0, &mut ov, &mut n2, 1)
            };
            if done != 0 && n2 > 0 {
                // It completed just before the cancel took effect.
                return Ok(Some(buf[..n2 as usize].to_vec()));
            }
            return if waited == WAIT_TIMEOUT {
                Ok(None)
            } else {
                Err(Error::Io("waiting for a status report failed".to_string()))
            };
        }
    }
    // SAFETY: the request has completed (immediately or by the signalled event); `ov`
    // and `n` are valid; wait = 0 because there is nothing left to wait for.
    let got = unsafe { GetOverlappedResult(handle.0, &mut ov, &mut n, 0) };
    if got == 0 {
        return Err(os_error("cannot complete the status read"));
    }
    Ok(Some(buf[..n as usize].to_vec()))
}

// ---------------------------------------------------------------------------
// Ctrl+C during pairing

const CTRL_C_EVENT: u32 = 0;
const CTRL_BREAK_EVENT: u32 = 1;
const CTRL_CLOSE_EVENT: u32 = 2;
const CTRL_LOGOFF_EVENT: u32 = 5;
const CTRL_SHUTDOWN_EVENT: u32 = 6;

/// Runs on a thread of its own that Windows starts. It only sets a flag (Ctrl+C and
/// Ctrl+Break are then considered handled, so the process goes on and the pairing can
/// take the receiver out of pairing mode). For the events that end the process anyway
/// (closing the window, logoff, shutdown) it also waits a few seconds for that cleanup.
extern "system" fn console_ctrl_handler(kind: u32) -> i32 {
    use std::sync::atomic::Ordering;
    match kind {
        CTRL_C_EVENT | CTRL_BREAK_EVENT => {
            crate::pairing::INTERRUPTED.store(true, Ordering::SeqCst);
            1
        }
        CTRL_CLOSE_EVENT | CTRL_LOGOFF_EVENT | CTRL_SHUTDOWN_EVENT => {
            crate::pairing::INTERRUPTED.store(true, Ordering::SeqCst);
            // Windows ends the process a few seconds after this returns.
            for _ in 0..40 {
                if crate::pairing::CLEANUP_DONE.load(Ordering::SeqCst) {
                    break;
                }
                std::thread::sleep(Duration::from_millis(100));
            }
            1
        }
        _ => 0,
    }
}

/// From now on Ctrl+C (and Ctrl+Break) no longer end the process: they set
/// `pairing::INTERRUPTED`. Called once the pairing was confirmed. Returns false when
/// Windows refused, in which case Ctrl+C keeps its default effect.
pub fn install_interrupt_handler() -> bool {
    // SAFETY: `console_ctrl_handler` is an `extern "system"` function with the signature
    // Windows expects and lives for the whole program; it only touches atomics.
    unsafe { SetConsoleCtrlHandler(Some(console_ctrl_handler), 1) != 0 }
}

// ---------------------------------------------------------------------------
// Vendor application check

/// True when the vendor application ("A HUB.exe") is running.
pub fn vendor_app_running() -> bool {
    // SAFETY: plain call; the result is checked against INVALID_HANDLE_VALUE below.
    let snapshot = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) };
    if snapshot == INVALID_HANDLE_VALUE || snapshot.is_null() {
        return false;
    }
    let snapshot = OwnedHandle(snapshot);
    let mut entry = ProcessEntry32W {
        dw_size: std::mem::size_of::<ProcessEntry32W>() as u32,
        cnt_usage: 0,
        th32_process_id: 0,
        th32_default_heap_id: 0,
        th32_module_id: 0,
        cnt_threads: 0,
        th32_parent_process_id: 0,
        pc_pri_class_base: 0,
        dw_flags: 0,
        sz_exe_file: [0; 260],
    };
    // SAFETY: valid snapshot handle; `entry` is initialised with dwSize set as required.
    let mut more = unsafe { Process32FirstW(snapshot.0, &mut entry) };
    while more != 0 {
        let len = entry.sz_exe_file.iter().position(|&c| c == 0).unwrap_or(260);
        let name = String::from_utf16_lossy(&entry.sz_exe_file[..len]);
        if name.eq_ignore_ascii_case("A HUB.exe") {
            return true;
        }
        // SAFETY: same snapshot and entry as above.
        more = unsafe { Process32NextW(snapshot.0, &mut entry) };
    }
    false
}

// ---------------------------------------------------------------------------
// Read-only locale lookups for the window (no registry, no child process)

/// The user's Windows display language as a LANGID (for example 0x0416 for pt-BR).
pub fn ui_language_id() -> u16 {
    // SAFETY: takes no arguments and only returns a value.
    unsafe { GetUserDefaultUILanguage() }
}

/// Minutes to add to UTC to get local time now, from the active time zone and its
/// daylight saving state. `None` when Windows cannot say.
pub fn utc_offset_minutes() -> Option<i64> {
    let mut tz = TimeZoneInformation {
        bias: 0,
        standard_name: [0; 32],
        standard_date: SystemTime::default(),
        standard_bias: 0,
        daylight_name: [0; 32],
        daylight_date: SystemTime::default(),
        daylight_bias: 0,
    };
    // SAFETY: `tz` is a properly laid out, writable TIME_ZONE_INFORMATION.
    let id = unsafe { GetTimeZoneInformation(&mut tz) };
    let extra = match id {
        TIME_ZONE_ID_INVALID => return None,
        TIME_ZONE_ID_STANDARD => tz.standard_bias,
        TIME_ZONE_ID_DAYLIGHT => tz.daylight_bias,
        _ => 0,
    };
    Some(-i64::from(tz.bias) - i64::from(extra))
}

// ---------------------------------------------------------------------------
// Window cosmetics for the window crate: nothing is stored or logged

/// An RGB colour as a Windows COLORREF, 0x00BBGGRR.
fn colorref([r, g, b]: [u8; 3]) -> u32 {
    u32::from(r) | u32::from(g) << 8 | u32::from(b) << 16
}

/// Paint the title bar of window `hwnd` in `caption` with its text in `text`, so it
/// reads as one surface with the window. Windows 10 does not know these attributes
/// and refuses them; that is ignored, the title bar then keeps its own colours.
pub fn set_caption_colors(hwnd: isize, caption: [u8; 3], text: [u8; 3]) {
    for (attribute, color) in [(DWMWA_CAPTION_COLOR, caption), (DWMWA_TEXT_COLOR, text)] {
        let value = colorref(color);
        // SAFETY: window handles are looked up by the window manager, not dereferenced:
        // a stale or invalid one makes the call fail with an error code. `value` is a
        // local COLORREF that outlives the call, and the size passed is its size.
        unsafe {
            DwmSetWindowAttribute(
                hwnd as RawHandle,
                attribute,
                (&value as *const u32).cast::<c_void>(),
                std::mem::size_of::<u32>() as u32,
            );
        }
    }
}

/// False when Windows has its animation effects turned off ("Animation effects" in
/// the accessibility settings). True when Windows cannot say.
pub fn animations_enabled() -> bool {
    let mut on: i32 = 1;
    // SAFETY: SPI_GETCLIENTAREAANIMATION writes one BOOL to `value`, which points to a
    // local i32 that outlives the call; param and win_ini must be 0 for a query.
    let ok = unsafe { SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, (&mut on as *mut i32).cast::<c_void>(), 0) };
    ok == 0 || on != 0
}

#[cfg(test)]
mod tests {
    use super::*;

    const CMD_PATH: &str = r"\\?\hid#vid_24ae&pid_1416&mi_01&col05#8&5e6f7a8b&0&0004#{4d1e55b2-f16f-11cf-88cb-001111000030}";
    const STATUS_PATH: &str = r"\\?\hid#vid_24ae&pid_1416&mi_01&col08#8&5e6f7a8b&0&0007#{4d1e55b2-f16f-11cf-88cb-001111000030}";
    const OTHER_IFACE: &str = r"\\?\hid#vid_24ae&pid_1416&mi_00#8&1f2e3d4c&0&0000#{4d1e55b2-f16f-11cf-88cb-001111000030}";

    fn iface(path: &str, pid: u16, page: u16, usage: u16, inp: u16, out: u16) -> HidInterface {
        HidInterface {
            path: path.to_string(),
            vendor_id: 0x24AE,
            product_id: pid,
            product: String::new(),
            usage_page: page,
            usage,
            input_len: inp,
            output_len: out,
            feature_len: 0,
        }
    }

    fn command(path: &str, pid: u16) -> HidInterface {
        iface(path, pid, 0xFF00, 0x0E, 33, 33)
    }

    fn status(path: &str, pid: u16) -> HidInterface {
        iface(path, pid, 0xFF00, 0x02, 16, 0)
    }

    #[test]
    fn group_key_ignores_collection_number() {
        assert_eq!(group_key(CMD_PATH), group_key(STATUS_PATH));
        assert_ne!(group_key(CMD_PATH), group_key(OTHER_IFACE));
        assert_eq!(group_key(CMD_PATH), "vid_24ae&pid_1416&mi_01|8&5e6f7a8b&0");
        // case does not matter
        assert_eq!(group_key(&CMD_PATH.to_uppercase()), group_key(CMD_PATH));
    }

    #[test]
    fn roles() {
        assert_eq!(command(CMD_PATH, 0x1416).role(), Some(Role::Command));
        assert_eq!(status(STATUS_PATH, 0x1416).role(), Some(Role::Status));
        assert_eq!(iface(OTHER_IFACE, 0x1416, 0x0001, 0x02, 8, 0).role(), None);
        // right usage, wrong size: not ours
        assert_eq!(iface(CMD_PATH, 0x1416, 0xFF00, 0x0E, 33, 32).role(), None);
        assert_eq!(iface(CMD_PATH, 0x1416, 0xFF00, 0x11, 32, 32).role(), None);
        assert_eq!(iface(CMD_PATH, 0x1416, 0xFF00, 0x02, 17, 0).role(), None);
    }

    #[test]
    fn selects_command_and_matching_status() {
        let all = vec![
            iface(OTHER_IFACE, 0x1416, 0x0001, 0x02, 8, 0),
            command(CMD_PATH, 0x1416),
            status(STATUS_PATH, 0x1416),
        ];
        let sel = select(&all, None).unwrap();
        assert_eq!(sel.command.path, CMD_PATH);
        assert_eq!(sel.status.unwrap().path, STATUS_PATH);
    }

    #[test]
    fn receivers_are_the_devices_below_0x4000_counted_once_each() {
        let second = r"\\?\hid#vid_24ae&pid_1416&mi_01&col05#8&aaaaaaaa&0&0004#{4d1e55b2-f16f-11cf-88cb-001111000030}";
        let cable = r"\\?\hid#vid_24ae&pid_4616&mi_01&col05#8&bbbbbbbb&0&0004#{4d1e55b2-f16f-11cf-88cb-001111000030}";
        // one receiver: its command and status collections count as one device; a mouse on
        // its cable is not a receiver
        let all = vec![
            command(CMD_PATH, 0x1416),
            status(STATUS_PATH, 0x1416),
            command(cable, 0x4616),
            iface(OTHER_IFACE, 0x1416, 0x0001, 0x02, 8, 0),
        ];
        let r = receiver_interfaces(&all);
        assert_eq!(r.len(), 1);
        assert_eq!(r[0].product_id, 0x1416);
        // two receivers of the same model are two devices
        let mut two = all.clone();
        two.push(command(second, 0x1416));
        assert_eq!(receiver_interfaces(&two).len(), 2);
        // none
        assert!(receiver_interfaces(&[command(cable, 0x4616)]).is_empty());
        assert!(receiver_interfaces(&[]).is_empty());
    }

    #[test]
    fn cables_are_the_devices_from_0x4000_counted_once_each() {
        let cable = r"\\?\hid#vid_24ae&pid_4616&mi_01&col05#8&bbbbbbbb&0&0004#{4d1e55b2-f16f-11cf-88cb-001111000030}";
        let cable_status = r"\\?\hid#vid_24ae&pid_4616&mi_01&col08#8&bbbbbbbb&0&0007#{4d1e55b2-f16f-11cf-88cb-001111000030}";
        let all = vec![
            command(CMD_PATH, 0x1416),
            command(cable, 0x4616),
            status(cable_status, 0x4616),
            iface(OTHER_IFACE, 0x4616, 0x0001, 0x02, 8, 0),
        ];
        let c = cable_interfaces(&all);
        assert_eq!(c.len(), 1);
        assert_eq!(c[0].product_id, 0x4616);
        assert!(cable_interfaces(&[command(CMD_PATH, 0x1416)]).is_empty());
        assert!(cable_interfaces(&[]).is_empty());
    }

    #[test]
    fn the_console_handler_takes_ctrl_c_and_leaves_other_events_alone() {
        use std::sync::atomic::Ordering;
        crate::pairing::INTERRUPTED.store(false, Ordering::SeqCst);
        assert_eq!(console_ctrl_handler(42), 0);
        assert!(!crate::pairing::INTERRUPTED.load(Ordering::SeqCst));
        assert_eq!(console_ctrl_handler(CTRL_C_EVENT), 1);
        assert!(crate::pairing::INTERRUPTED.load(Ordering::SeqCst));
        crate::pairing::INTERRUPTED.store(false, Ordering::SeqCst);
        assert_eq!(console_ctrl_handler(CTRL_BREAK_EVENT), 1);
        assert!(crate::pairing::INTERRUPTED.load(Ordering::SeqCst));
        crate::pairing::INTERRUPTED.store(false, Ordering::SeqCst);
    }

    #[test]
    fn status_must_belong_to_the_same_interface() {
        let other_status = r"\\?\hid#vid_24ae&pid_1416&mi_01&col08#8&99999999&0&0007#{4d1e55b2-f16f-11cf-88cb-001111000030}";
        let all = vec![command(CMD_PATH, 0x1416), status(other_status, 0x1416)];
        assert!(select(&all, None).unwrap().status.is_none());
    }

    #[test]
    fn no_device_is_exit_2() {
        let err = select(&[], None).unwrap_err();
        assert_eq!(err.exit_code(), 2);
        let all = vec![command(CMD_PATH, 0x1416)];
        assert_eq!(select(&all, Some(0x4616)).unwrap_err().exit_code(), 2);
    }

    #[test]
    fn several_devices_need_a_pid() {
        let wired = r"\\?\hid#vid_24ae&pid_4616&mi_01&col05#7&aaaa&0&0004#{4d1e55b2-f16f-11cf-88cb-001111000030}";
        let all = vec![command(CMD_PATH, 0x1416), command(wired, 0x4616)];
        let err = select(&all, None).unwrap_err();
        assert_eq!(err.exit_code(), 1);
        assert_eq!(select(&all, Some(0x4616)).unwrap().command.path, wired);
        assert_eq!(select(&all, Some(0x1416)).unwrap().command.path, CMD_PATH);
    }

    #[test]
    fn two_devices_with_one_product_id_are_not_blamed_on_pid() {
        let second = r"\\?\hid#vid_24ae&pid_1416&mi_01&col05#8&99999999&0&0004#{4d1e55b2-f16f-11cf-88cb-001111000030}";
        let all = vec![command(CMD_PATH, 0x1416), command(second, 0x1416)];
        for pid in [None, Some(0x1416)] {
            let err = select(&all, pid).unwrap_err();
            assert_eq!(err.exit_code(), 1);
            let text = err.to_string();
            assert!(text.contains("share the product id 0x1416"), "{text}");
            assert!(text.contains("cannot tell them apart") && text.contains("unplug"), "{text}");
            assert!(!text.contains("choose one with --pid"), "{text}");
            assert_eq!(text.matches("0x1416").count(), 1, "the id must not be listed twice: {text}");
        }
        // plus a device with a unique id: --pid works for that one only
        let wired = r"\\?\hid#vid_24ae&pid_4616&mi_01&col05#7&aaaa&0&0004#{4d1e55b2-f16f-11cf-88cb-001111000030}";
        let three = vec![command(CMD_PATH, 0x1416), command(second, 0x1416), command(wired, 0x4616)];
        let text = select(&three, None).unwrap_err().to_string();
        assert!(text.contains("--pid 0x4616"), "{text}");
        assert_eq!(select(&three, Some(0x4616)).unwrap().command.path, wired);
        assert!(select(&three, Some(0x1416)).is_err());
        // different ids: the old advice still holds
        let two = vec![command(CMD_PATH, 0x1416), command(wired, 0x4616)];
        let text = select(&two, None).unwrap_err().to_string();
        assert!(text.contains("0x1416, 0x4616") && text.contains("choose one with --pid"), "{text}");
    }

    #[test]
    fn ids_from_paths() {
        let lower = CMD_PATH.to_ascii_lowercase();
        assert_eq!(hex_after(&lower, "vid_"), Some(0x24AE));
        assert_eq!(hex_after(&lower, "pid_"), Some(0x1416));
        assert_eq!(hex_after("nothing", "vid_"), None);
    }

    #[test]
    fn caption_colours_are_colorrefs() {
        assert_eq!(colorref([0x1D, 0x1D, 0x1F]), 0x001F_1D1D);
        assert_eq!(colorref([0xF2, 0x00, 0x07]), 0x0007_00F2);
        // a handle that is no window: the call fails quietly
        set_caption_colors(0, [0, 0, 0], [255, 255, 255]);
        // only reads a setting; either answer is fine
        let _ = animations_enabled();
    }

    #[test]
    fn time_zone_struct_matches_windows() {
        assert_eq!(std::mem::size_of::<TimeZoneInformation>(), 172);
        // the call only reads the clock settings; it works on any machine
        let offset = utc_offset_minutes().expect("time zone");
        assert!((-14 * 60..=14 * 60).contains(&offset), "{offset}");
    }
}
