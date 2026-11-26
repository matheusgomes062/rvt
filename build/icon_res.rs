// Shared by build.rs (rvt.exe) and gui/build.rs (rvt-gui.exe) through include!: turns
// assets/rvt.ico into a compiled resource file (.res) and hands it to the MSVC linker,
// which converts it itself, so neither rc.exe nor a crate is needed. Std only.
//
// The .res layout: a 32-byte empty entry, then one entry per resource, each a header
// (sizes, type and name as ordinals, flags, language) and its data, both padded to 4
// bytes. Each image of the .ico becomes an RT_ICON (3) with ids 1..n, and its directory
// an RT_GROUP_ICON (14) with id 1, the first icon group: the one Explorer shows.

const RT_ICON: u16 = 3;
const RT_GROUP_ICON: u16 = 14;
// MOVEABLE | DISCARDABLE for the images, plus PURE for the group, as rc.exe writes them.
const FLAGS_ICON: u16 = 0x1010;
const FLAGS_GROUP: u16 = 0x1030;
const LANG_NEUTRAL: u16 = 0;

/// One image of the .ico: its 16-byte directory entry and its bytes.
struct IcoImage<'a> {
    entry: &'a [u8],
    data: &'a [u8],
}

fn parse_ico(ico: &[u8]) -> Result<Vec<IcoImage<'_>>, String> {
    let u16_at = |o: usize| u16::from_le_bytes([ico[o], ico[o + 1]]);
    let u32_at = |o: usize| u32::from_le_bytes([ico[o], ico[o + 1], ico[o + 2], ico[o + 3]]) as usize;
    if ico.len() < 6 || u16_at(0) != 0 || u16_at(2) != 1 {
        return Err("not an icon file".into());
    }
    let count = u16_at(4) as usize;
    if count == 0 || ico.len() < 6 + 16 * count {
        return Err("the icon directory is empty or cut short".into());
    }
    let mut images = Vec::with_capacity(count);
    for i in 0..count {
        let e = 6 + 16 * i;
        let (size, offset) = (u32_at(e + 8), u32_at(e + 12));
        let end = offset.checked_add(size).filter(|&end| size > 0 && end <= ico.len());
        let Some(end) = end else {
            return Err(format!("image {} lies outside the file", i + 1));
        };
        images.push(IcoImage { entry: &ico[e..e + 16], data: &ico[offset..end] });
    }
    Ok(images)
}

fn push_resource(out: &mut Vec<u8>, kind: u16, id: u16, flags: u16, data: &[u8]) {
    out.extend_from_slice(&(data.len() as u32).to_le_bytes());
    out.extend_from_slice(&32u32.to_le_bytes());
    for v in [0xFFFF, kind, 0xFFFF, id] {
        out.extend_from_slice(&v.to_le_bytes());
    }
    // Data version, flags, language, version, characteristics.
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&flags.to_le_bytes());
    out.extend_from_slice(&LANG_NEUTRAL.to_le_bytes());
    out.extend_from_slice(&[0; 8]);
    out.extend_from_slice(data);
    out.resize(out.len().next_multiple_of(4), 0);
}

fn icon_res(ico: &[u8]) -> Result<Vec<u8>, String> {
    let images = parse_ico(ico)?;
    if images.len() > u16::MAX as usize - 1 {
        return Err("too many images".into());
    }
    let mut out = Vec::new();
    push_resource(&mut out, 0, 0, 0, &[]);
    // GRPICONDIR: reserved, type 1, count; then per image the first 12 bytes of its
    // .ico entry and, instead of the file offset, the RT_ICON id.
    let mut group = Vec::with_capacity(6 + 14 * images.len());
    for v in [0, 1, images.len() as u16] {
        group.extend_from_slice(&v.to_le_bytes());
    }
    for (i, image) in images.iter().enumerate() {
        let id = i as u16 + 1;
        push_resource(&mut out, RT_ICON, id, FLAGS_ICON, image.data);
        group.extend_from_slice(&image.entry[..12]);
        group.extend_from_slice(&id.to_le_bytes());
    }
    push_resource(&mut out, RT_GROUP_ICON, 1, FLAGS_GROUP, &group);
    Ok(out)
}

/// Embeds `ico` (relative to the package) in the package's executables. Never fails
/// the build: without the icon the program is the same, so problems are warnings.
fn embed_icon(ico: &str) {
    println!("cargo:rerun-if-changed={ico}");
    let os = std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    let env = std::env::var("CARGO_CFG_TARGET_ENV").unwrap_or_default();
    if os != "windows" || env != "msvc" {
        println!("cargo:warning=no icon embedded: only Windows MSVC targets get one");
        return;
    }
    let res = std::fs::read(ico).map_err(|e| format!("{ico}: {e}")).and_then(|b| icon_res(&b));
    let res = match res {
        Ok(res) => res,
        Err(e) => {
            println!("cargo:warning=no icon embedded: {e}");
            return;
        }
    };
    let Some(out_dir) = std::env::var_os("OUT_DIR") else {
        println!("cargo:warning=no icon embedded: OUT_DIR is not set");
        return;
    };
    let path = std::path::Path::new(&out_dir).join("icon.res");
    if let Err(e) = std::fs::write(&path, res) {
        println!("cargo:warning=no icon embedded: {e}");
        return;
    }
    // Binaries only (and their test builds): the library and the integration tests
    // link as before.
    println!("cargo:rustc-link-arg-bins={}", path.display());
}
