//! The app's icon: the accent tile with the white mouse, drawn in software at any
//! size. The window, `assets\rvt.ico` (the icon of both executables) and the READMEs'
//! image all come from here, so they show the same picture.
//!
//! Coverage is supersampled; pixels come out as straight (not premultiplied) RGBA.
//! Only multiplication, division and square roots: the same bytes on every machine.

use crate::theme;
use std::path::{Path, PathBuf};

/// The images in `rvt.ico`: what Explorer, the desktop and the taskbar ask for at
/// 100 % to 200 % display scaling. 256 is stored as PNG, the rest as 32-bit BMP.
pub const ICO_SIZES: [u32; 8] = [16, 20, 24, 32, 40, 48, 64, 256];

/// An axis-aligned rectangle with circular corners, in pixels.
#[derive(Clone, Copy)]
struct Round {
    x0: f32,
    y0: f32,
    x1: f32,
    y1: f32,
    r: f32,
}

impl Round {
    fn new([x0, y0, x1, y1]: [f32; 4], r: f32) -> Round {
        Round { x0, y0, x1, y1, r }
    }

    fn contains(&self, x: f32, y: f32) -> bool {
        if x < self.x0 || x > self.x1 || y < self.y0 || y > self.y1 {
            return false;
        }
        // max/min rather than clamp: at r = half the width the bounds can cross by a float step.
        let cx = x.max(self.x0 + self.r).min(self.x1 - self.r);
        let cy = y.max(self.y0 + self.r).min(self.y1 - self.r);
        (x - cx) * (x - cx) + (y - cy) * (y - cy) <= self.r * self.r
    }

    fn inset(&self, d: f32) -> Round {
        Round { x0: self.x0 + d, y0: self.y0 + d, x1: self.x1 - d, y1: self.y1 - d, r: (self.r - d).max(0.0) }
    }
}

/// The drawing at one size, in pixels.
struct Spec {
    /// The tile's bounds: a superellipse that fills them.
    tile: [f32; 4],
    /// The outer edge of the mouse's outline.
    body: Round,
    stroke: f32,
    /// The wheel, filled.
    wheel: Round,
    /// The split between the two buttons, filled (large sizes only).
    split: Option<Round>,
    /// The shadow under the tile: (drop, blur, opacity).
    shadow: Option<(f32, f32, f32)>,
    /// A lighter band along the tile's top edge, this many pixels deep.
    highlight: Option<f32>,
}

/// The tile's corners: |x|^5 + |y|^5 <= 1 over the whole tile, the squircle of app
/// tiles. Its 45-degree point matches a circular corner of 22 % of the side.
fn in_squircle(t: &[f32; 4], x: f32, y: f32) -> bool {
    let (hw, hh) = ((t[2] - t[0]) / 2.0, (t[3] - t[1]) / 2.0);
    let u = ((x - (t[0] + hw)) / hw).abs();
    let v = ((y - (t[1] + hh)) / hh).abs();
    if u > 1.0 || v > 1.0 {
        return false;
    }
    let p5 = |a: f32| a * a * a * a * a;
    p5(u) + p5(v) <= 1.0
}

/// Small sizes are drawn on the pixel grid by hand: whole-pixel strokes and edges, a
/// simpler glyph. From 65 px on the drawing follows the tile's size.
fn spec(n: u32) -> Spec {
    let hand = |m: f32, body: [f32; 4], r: f32, stroke: f32, wheel: [f32; 4], wr: f32| {
        let n = n as f32;
        Spec {
            tile: [m, m, n - m, n - m],
            body: Round::new(body, r),
            stroke,
            wheel: Round::new(wheel, wr),
            split: None,
            shadow: None,
            highlight: None,
        }
    };
    match n {
        16 => hand(1.0, [5.0, 3.0, 11.0, 13.0], 3.0, 1.0, [7.0, 5.0, 9.0, 7.0], 0.0),
        20 => hand(1.0, [6.0, 4.0, 14.0, 16.0], 4.0, 1.0, [9.0, 6.0, 11.0, 9.0], 0.0),
        // The 32's body on a smaller tile: a 2 px outline on a 10 px body read as a bold zero.
        24 => hand(1.0, [6.0, 3.0, 18.0, 21.0], 6.0, 2.0, [11.0, 6.0, 13.0, 10.0], 0.0),
        // A 2 px wheel cannot show round ends, only grey half rows: square up to 40.
        32 => hand(2.0, [10.0, 7.0, 22.0, 25.0], 6.0, 2.0, [15.0, 10.0, 17.0, 13.0], 0.0),
        40 => hand(2.0, [13.0, 9.0, 27.0, 31.0], 7.0, 2.0, [19.0, 13.0, 21.0, 17.0], 0.0),
        48 => Spec { shadow: Some((0.75, 1.75, 0.22)), ..hand(3.0, [16.0, 11.0, 32.0, 37.0], 8.0, 3.0, [23.0, 15.0, 25.0, 21.0], 1.0) },
        64 => Spec {
            shadow: Some((1.0, 2.5, 0.22)),
            highlight: Some(1.0),
            ..hand(4.0, [21.0, 14.0, 43.0, 50.0], 11.0, 3.0, [30.0, 19.0, 34.0, 26.0], 2.0)
        },
        _ => {
            let n = n as f32;
            let m = (n / 16.0).round();
            let t = n - 2.0 * m;
            let c = n / 2.0;
            let (w, h, s) = (0.38 * t, 0.62 * t, 0.05 * t);
            let body = [c - w / 2.0, c - h / 2.0, c + w / 2.0, c + h / 2.0];
            let ww = 1.3 * s;
            let wheel = [c - ww / 2.0, body[1] + 0.17 * h, c + ww / 2.0, body[1] + 0.37 * h];
            let split = Round::new([c - 0.2 * s, body[1], c + 0.2 * s, wheel[1] + ww / 2.0], 0.0);
            Spec {
                tile: [m, m, n - m, n - m],
                body: Round::new(body, w / 2.0),
                stroke: s,
                wheel: Round::new(wheel, ww / 2.0),
                split: Some(split),
                shadow: Some((0.016 * n, 0.04 * n, 0.22)),
                highlight: Some((0.006 * n).max(1.0)),
            }
        }
    }
}

/// The window's image: the 16 px drawing times four, every edge on a 4 px grid, and no
/// shadow. eframe scales it (Lanczos) to 16 and 32 px, where each stroke then lands on
/// whole pixels; at 200 % it is shown as drawn.
pub const WINDOW_SIZE: u32 = 64;

fn window_spec() -> Spec {
    Spec {
        tile: [4.0, 4.0, 60.0, 60.0],
        body: Round::new([20.0, 12.0, 44.0, 52.0], 12.0),
        stroke: 4.0,
        wheel: Round::new([28.0, 20.0, 36.0, 28.0], 0.0),
        split: None,
        shadow: None,
        highlight: None,
    }
}

/// `size` x `size` pixels, RGBA, rows from the top, straight alpha; fully transparent
/// pixels are (0, 0, 0, 0).
pub fn rgba(size: u32) -> Vec<u8> {
    draw(&spec(size), size)
}

/// `WINDOW_SIZE` x `WINDOW_SIZE` pixels for the window. eframe resizes straight alpha
/// as if it were premultiplied, so transparent pixels carry the tile's colour of their
/// row: the scaled edge then fades into blue instead of into black.
pub fn window_rgba() -> Vec<u8> {
    let s = window_spec();
    let n = WINDOW_SIZE as usize;
    let mut out = draw(&s, WINDOW_SIZE);
    for (i, p) in out.chunks_exact_mut(4).enumerate() {
        if p[3] == 0 {
            let c = tile_colour(&s.tile, (i / n) as f32 + 0.5);
            p[..3].copy_from_slice(&c.map(to_u8));
        }
    }
    out
}

/// The tile's vertical gradient at `y`: a little lighter at the top, a little deeper at
/// the bottom, and the accent itself across the middle.
fn tile_colour(t: &[f32; 4], y: f32) -> [f32; 3] {
    let top = to_f(lighten(theme::LIGHT.accent, 0.10));
    let mid = to_f(theme::LIGHT.accent);
    let bottom = to_f(darken(theme::LIGHT.accent, 0.12));
    let k = ((y - t[1]) / (t[3] - t[1])).clamp(0.0, 1.0);
    let (a, b, k) = if k < 0.5 { (top, mid, 2.0 * k) } else { (mid, bottom, 2.0 * k - 1.0) };
    [0, 1, 2].map(|i| a[i] + (b[i] - a[i]) * k)
}

fn draw(s: &Spec, size: u32) -> Vec<u8> {
    let n = size as usize;
    // Enough levels for smooth edges; large sizes need fewer samples per pixel.
    let ss = if size <= 64 { 16 } else { 8 };
    let inner = s.body.inset(s.stroke);
    let white = to_f(theme::LIGHT.on_accent);
    let mut out = vec![0u8; n * n * 4];
    for py in 0..n {
        for px in 0..n {
            let (mut hits, mut sum) = (0u32, [0.0f32; 3]);
            let inside_box = |v: usize, lo: f32, hi: f32| (v + 1) as f32 > lo && (v as f32) < hi;
            if inside_box(px, s.tile[0], s.tile[2]) && inside_box(py, s.tile[1], s.tile[3]) {
                for sy in 0..ss {
                    let y = py as f32 + (sy as f32 + 0.5) / ss as f32;
                    let grad = tile_colour(&s.tile, y);
                    for sx in 0..ss {
                        let x = px as f32 + (sx as f32 + 0.5) / ss as f32;
                        if !in_squircle(&s.tile, x, y) {
                            continue;
                        }
                        hits += 1;
                        let glyph = (s.body.contains(x, y) && !inner.contains(x, y))
                            || s.wheel.contains(x, y)
                            || s.split.is_some_and(|r| r.contains(x, y));
                        let c = if glyph {
                            white
                        } else if s.highlight.is_some_and(|h| !in_squircle(&s.tile, x, y - h)) {
                            [0, 1, 2].map(|i| grad[i] + (white[i] - grad[i]) * 0.18)
                        } else {
                            grad
                        };
                        for i in 0..3 {
                            sum[i] += c[i];
                        }
                    }
                }
            }
            let a_tile = hits as f32 / (ss * ss) as f32;
            let a_shadow = s.shadow.map_or(0.0, |sh| shadow(&s.tile, sh, px as f32 + 0.5, py as f32 + 0.5));
            // The tile over its shadow (black): the shadow adds alpha, never colour.
            let a = a_tile + a_shadow * (1.0 - a_tile);
            let o = (py * n + px) * 4;
            if a > 0.0 && hits > 0 {
                for i in 0..3 {
                    out[o + i] = to_u8(sum[i] / hits as f32 * a_tile / a);
                }
            }
            out[o + 3] = to_u8(a);
        }
    }
    out
}

/// The shadow's opacity at a pixel centre: a rounded rectangle under the tile, faded
/// over `blur` on each side of its edge, so it ends inside the canvas. Light from above:
/// narrower than the tile so the sides get about half, and none at the top.
fn shadow(t: &[f32; 4], (drop, blur, alpha): (f32, f32, f32), x: f32, y: f32) -> f32 {
    let r = 0.22 * (t[2] - t[0]);
    let (hw, hh) = ((t[2] - t[0]) / 2.0 - r - 0.35 * blur, (t[3] - t[1]) / 2.0 - r);
    let dx = ((x - (t[0] + t[2]) / 2.0).abs() - hw).max(0.0);
    let dy = ((y - drop - (t[1] + t[3]) / 2.0).abs() - hh).max(0.0);
    let d = (dx * dx + dy * dy).sqrt() - r;
    let k = ((blur - d) / (2.0 * blur)).clamp(0.0, 1.0);
    // Fades in over the tile's upper half: nothing above the tile, full at the middle.
    let v = ((y - t[1]) / ((t[3] - t[1]) / 2.0)).clamp(0.0, 1.0);
    alpha * k * k * (3.0 - 2.0 * k) * v
}

fn to_f(c: eframe::egui::Color32) -> [f32; 3] {
    [c.r(), c.g(), c.b()].map(|v| f32::from(v) / 255.0)
}

fn to_u8(v: f32) -> u8 {
    (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u8
}

fn lighten(c: eframe::egui::Color32, k: f32) -> eframe::egui::Color32 {
    let f = |v: u8| (f32::from(v) + (255.0 - f32::from(v)) * k + 0.5) as u8;
    eframe::egui::Color32::from_rgb(f(c.r()), f(c.g()), f(c.b()))
}

fn darken(c: eframe::egui::Color32, k: f32) -> eframe::egui::Color32 {
    let f = |v: u8| (f32::from(v) * (1.0 - k) + 0.5) as u8;
    eframe::egui::Color32::from_rgb(f(c.r()), f(c.g()), f(c.b()))
}

/// A PNG with only the image: no text, time or colour-space chunks.
pub fn png(size: u32, rgba: &[u8]) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    let mut enc = png::Encoder::new(&mut out, size, size);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    let mut writer = enc.write_header().map_err(|e| e.to_string())?;
    writer.write_image_data(rgba).map_err(|e| e.to_string())?;
    writer.finish().map_err(|e| e.to_string())?;
    Ok(out)
}

/// One icon image as Windows stores it: a BITMAPINFOHEADER whose height counts the
/// colour rows and the mask rows, BGRA rows from the bottom, then the 1-bit AND mask
/// (set where fully transparent, for programs that ignore alpha).
fn bmp(size: u32, rgba: &[u8]) -> Vec<u8> {
    let n = size as usize;
    let mask_row = n.div_ceil(32) * 4;
    let mut out = Vec::with_capacity(40 + n * n * 4 + mask_row * n);
    let image_size = (n * n * 4 + mask_row * n) as u32;
    for v in [40, size, 2 * size] {
        out.extend_from_slice(&v.to_le_bytes());
    }
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&32u16.to_le_bytes());
    for v in [0, image_size, 0, 0, 0, 0] {
        out.extend_from_slice(&v.to_le_bytes());
    }
    for y in (0..n).rev() {
        for p in rgba[y * n * 4..(y + 1) * n * 4].chunks_exact(4) {
            out.extend_from_slice(&[p[2], p[1], p[0], p[3]]);
        }
    }
    for y in (0..n).rev() {
        let mut row = vec![0u8; mask_row];
        for x in 0..n {
            if rgba[(y * n + x) * 4 + 3] == 0 {
                row[x / 8] |= 0x80 >> (x % 8);
            }
        }
        out.extend_from_slice(&row);
    }
    out
}

/// The whole `.ico` file: a directory, then each image, smallest first.
pub fn ico() -> Result<Vec<u8>, String> {
    let mut images = Vec::new();
    for size in ICO_SIZES {
        let px = rgba(size);
        images.push((size, if size == 256 { png(size, &px)? } else { bmp(size, &px) }));
    }
    let mut out = Vec::new();
    for v in [0u16, 1, images.len() as u16] {
        out.extend_from_slice(&v.to_le_bytes());
    }
    let mut offset = 6 + 16 * images.len();
    for (size, data) in &images {
        // A width or height of 0 means 256.
        let side = if *size >= 256 { 0 } else { *size as u8 };
        out.extend_from_slice(&[side, side, 0, 0]);
        out.extend_from_slice(&1u16.to_le_bytes());
        out.extend_from_slice(&32u16.to_le_bytes());
        out.extend_from_slice(&(data.len() as u32).to_le_bytes());
        out.extend_from_slice(&(offset as u32).to_le_bytes());
        offset += data.len();
    }
    for (_, data) in &images {
        out.extend_from_slice(data);
    }
    Ok(out)
}

/// `--icon`: writes `rvt.ico`, `icon-256.png` and `icon-512.png` into `folder` and
/// returns their paths. Nothing else is read or written.
pub fn write(folder: &Path) -> Result<Vec<PathBuf>, String> {
    // An empty path would mean the current folder, which nobody asked for.
    if folder.as_os_str().is_empty() {
        return Err("--icon needs a folder".into());
    }
    std::fs::create_dir_all(folder).map_err(|e| format!("{}: {e}", folder.display()))?;
    let files = [
        ("rvt.ico", ico()?),
        ("icon-256.png", png(256, &rgba(256))?),
        ("icon-512.png", png(512, &rgba(512))?),
    ];
    let mut written = Vec::new();
    for (name, bytes) in files {
        let path = folder.join(name);
        std::fs::write(&path, bytes).map_err(|e| format!("{}: {e}", path.display()))?;
        written.push(path);
    }
    Ok(written)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pixel(px: &[u8], n: u32, x: u32, y: u32) -> [u8; 4] {
        let o = ((y * n + x) * 4) as usize;
        [px[o], px[o + 1], px[o + 2], px[o + 3]]
    }

    fn le16(b: &[u8], o: usize) -> u32 {
        u32::from(u16::from_le_bytes([b[o], b[o + 1]]))
    }

    fn le32(b: &[u8], o: usize) -> u32 {
        u32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]])
    }

    fn decode_png(bytes: &[u8]) -> (u32, u32, Vec<u8>) {
        let mut reader = png::Decoder::new(std::io::Cursor::new(bytes)).read_info().unwrap();
        let mut buf = vec![0; reader.output_buffer_size().unwrap()];
        let info = reader.next_frame(&mut buf).unwrap();
        assert_eq!((info.color_type, info.bit_depth), (png::ColorType::Rgba, png::BitDepth::Eight));
        buf.truncate(info.buffer_size());
        (info.width, info.height, buf)
    }

    /// The images of an .ico: (directory width, bytes), checked against the directory.
    fn entries(ico: &[u8]) -> Vec<(u32, &[u8])> {
        assert_eq!((le16(ico, 0), le16(ico, 2)), (0, 1));
        let count = le16(ico, 4) as usize;
        let mut end_of_last = 6 + 16 * count;
        let mut out = Vec::new();
        for i in 0..count {
            let e = &ico[6 + 16 * i..6 + 16 * (i + 1)];
            assert_eq!(e[0], e[1], "square");
            assert_eq!((e[2], e[3], le16(e, 4), le16(e, 6)), (0, 0, 1, 32));
            let (len, offset) = (le32(e, 8) as usize, le32(e, 12) as usize);
            // Packed one after the other, inside the file.
            assert_eq!(offset, end_of_last);
            assert!(offset + len <= ico.len());
            end_of_last = offset + len;
            out.push((if e[0] == 0 { 256 } else { u32::from(e[0]) }, &ico[offset..offset + len]));
        }
        assert_eq!(end_of_last, ico.len());
        out
    }

    #[test]
    fn every_size_is_a_tile_with_a_white_mouse() {
        for n in ICO_SIZES {
            let px = rgba(n);
            assert_eq!(px.len(), (n * n * 4) as usize);
            for (x, y) in [(0, 0), (n - 1, 0), (0, n - 1), (n - 1, n - 1)] {
                assert_eq!(pixel(&px, n, x, y)[3], 0, "{n} px: corner {x},{y} is transparent");
            }
            // The tile beside the mouse: opaque blue.
            let [r, g, b, a] = pixel(&px, n, n / 6, n / 2);
            assert_eq!(a, 255, "{n} px: the tile is opaque");
            assert!(b > 180 && r < 60 && g < 160, "{n} px: the tile is blue, got {r},{g},{b}");
            // The middle of the left side of the outline, and the wheel.
            let s = spec(n);
            let side = (s.body.x0 + s.stroke / 2.0) as u32;
            assert_eq!(pixel(&px, n, side, n / 2), [255; 4], "{n} px: the outline is white");
            let wheel = ((s.wheel.y0 + s.wheel.y1) / 2.0) as u32;
            assert_eq!(pixel(&px, n, n / 2, wheel), [255; 4], "{n} px: the wheel is white");
            // Inside the outline, below the wheel: the tile again.
            let [r, g, b, a] = pixel(&px, n, n / 2, (s.body.y1 - s.stroke - 2.0) as u32);
            assert!(a == 255 && b > 180 && r < 60 && g < 160, "{n} px: the mouse is an outline, got {r},{g},{b}");
        }
    }

    #[test]
    fn the_icon_is_symmetric_left_to_right() {
        for n in ICO_SIZES {
            let px = rgba(n);
            for y in 0..n {
                for x in 0..n / 2 {
                    assert_eq!(pixel(&px, n, x, y), pixel(&px, n, n - 1 - x, y), "{n} px at {x},{y}");
                }
            }
        }
    }

    #[test]
    fn the_same_bytes_on_every_call() {
        assert!(rgba(32) == rgba(32));
        assert!(ico().unwrap() == ico().unwrap());
    }

    #[test]
    fn transparent_pixels_have_no_colour() {
        // Straight alpha: a colour under alpha 0 would show as a fringe when scaled.
        let px = rgba(48);
        assert!(px.chunks_exact(4).filter(|p| p[3] == 0).all(|p| p == [0; 4]));
    }

    #[test]
    fn the_tile_is_the_accent_across_its_middle() {
        let px = rgba(256);
        let [r, g, b, _] = pixel(&px, 256, 40, 128);
        let a = theme::LIGHT.accent;
        assert!(r.abs_diff(a.r()) <= 1 && g.abs_diff(a.g()) <= 1 && b.abs_diff(a.b()) <= 1, "got {r},{g},{b}");
    }

    #[test]
    fn the_shadow_falls_below_the_tile_only() {
        let px = rgba(256);
        let s = spec(256);
        let top = s.tile[1] as u32 - 1;
        assert!((0..256).all(|x| pixel(&px, 256, x, top)[3] == 0), "no shadow above the tile");
        let below = pixel(&px, 256, 128, s.tile[3] as u32 + 1)[3];
        let side = pixel(&px, 256, s.tile[0] as u32 - 1, 128)[3];
        assert!(below > 2 * side && side > 0, "below {below}, beside {side}");
    }

    /// Box-filtered down to 16 and 32 px, as a stand-in for eframe's resampling.
    fn shrink(px: &[u8], n: usize, to: usize) -> Vec<[f32; 4]> {
        let f = n / to;
        let mut out = vec![[0.0; 4]; to * to];
        for y in 0..n {
            for x in 0..n {
                for c in 0..4 {
                    out[(y / f) * to + x / f][c] += f32::from(px[(y * n + x) * 4 + c]) / (f * f) as f32;
                }
            }
        }
        out
    }

    #[test]
    fn the_window_image_scales_to_whole_pixel_strokes() {
        let px = window_rgba();
        let n = WINDOW_SIZE as usize;
        for to in [16, 32] {
            let small = shrink(&px, n, to);
            let k = to / 16;
            let at = |x: usize, y: usize| small[y * to + x];
            // The outline's two sides at mid-height, and the wheel: white.
            for x in [5 * k, 11 * k - 1, 7 * k, 8 * k] {
                let y = if x == 7 * k || x == 8 * k { 6 * k - 1 } else { 8 * k };
                let p = at(x, y);
                assert!(p.iter().all(|&v| v >= 0.9 * 255.0), "{to} px at {x},{y}: {p:?}");
            }
            // Inside the outline: the tile.
            let p = at(8 * k, 10 * k);
            assert!(p[3] == 255.0 && p[2] > 180.0 && p[0] < 60.0, "{to} px: {p:?}");
        }
    }

    #[test]
    fn the_window_image_has_no_dark_fringe() {
        let px = window_rgba();
        for p in px.chunks_exact(4).filter(|p| p[3] < 255) {
            // Transparent and edge pixels are tile blue, never black.
            assert!(p[2] > 180, "{p:?}");
        }
    }

    #[test]
    fn an_empty_folder_is_refused() {
        assert!(write(Path::new("")).is_err());
    }

    #[test]
    fn the_ico_holds_every_size_bmp_below_256_and_png_at_256() {
        let ico = ico().unwrap();
        let images = entries(&ico);
        assert_eq!(images.iter().map(|i| i.0).collect::<Vec<_>>(), ICO_SIZES);
        for (n, data) in images {
            let px = rgba(n);
            if n == 256 {
                assert_eq!(&data[..8], b"\x89PNG\r\n\x1a\n");
                assert_eq!(decode_png(data), (256, 256, px));
                continue;
            }
            let nn = n as usize;
            let mask_row = nn.div_ceil(32) * 4;
            assert_eq!(data.len(), 40 + nn * nn * 4 + mask_row * nn, "{n} px");
            // BITMAPINFOHEADER: the height counts the colour and the mask rows.
            assert_eq!((le32(data, 0), le32(data, 4), le32(data, 8)), (40, n, 2 * n));
            assert_eq!((le16(data, 12), le16(data, 14), le32(data, 16)), (1, 32, 0));
            // Rows from the bottom, BGRA: the first stored pixel is the bottom-left one.
            let bottom_left = pixel(&px, n, 0, n - 1);
            let mid = (nn * (nn / 2) + nn / 2) * 4;
            let [r, g, b, a] = pixel(&px, n, n / 2, n / 2 - 1);
            assert_eq!(&data[40..44], &[bottom_left[2], bottom_left[1], bottom_left[0], bottom_left[3]]);
            assert_eq!(&data[40 + mid..44 + mid], &[b, g, r, a]);
            // The AND mask: the transparent corner is set, the opaque middle is not.
            let mask = &data[40 + nn * nn * 4..];
            assert_eq!(mask[0] & 0x80, 0x80, "{n} px: corner masked");
            assert_eq!(mask[(nn / 2) * mask_row + nn / 16] & (0x80 >> (nn / 2 % 8)), 0);
        }
    }

    #[test]
    fn the_png_has_no_metadata() {
        let bytes = png(16, &rgba(16)).unwrap();
        let mut chunks = Vec::new();
        let mut o = 8;
        while o < bytes.len() {
            let len = u32::from_be_bytes([bytes[o], bytes[o + 1], bytes[o + 2], bytes[o + 3]]) as usize;
            chunks.push(String::from_utf8_lossy(&bytes[o + 4..o + 8]).into_owned());
            o += 12 + len;
        }
        chunks.dedup();
        assert_eq!(chunks, ["IHDR", "IDAT", "IEND"]);
    }

    /// The committed files are what this code draws: run scripts\icon.ps1 after a change.
    #[test]
    fn the_committed_icon_files_are_up_to_date() {
        let committed: &[u8] = include_bytes!("../../assets/rvt.ico");
        let fresh = ico().unwrap();
        // Compared as pixels for the PNG image, so a different zlib stream does not count.
        let (a, b) = (entries(committed), entries(&fresh));
        assert_eq!(a.len(), b.len(), "assets\\rvt.ico is stale: run scripts\\icon.ps1");
        for ((n, old), (_, new)) in a.into_iter().zip(b) {
            if n == 256 {
                assert!(decode_png(old) == decode_png(new), "assets\\rvt.ico is stale at {n} px: run scripts\\icon.ps1");
            } else {
                assert!(old == new, "assets\\rvt.ico is stale at {n} px: run scripts\\icon.ps1");
            }
        }
        let readme = decode_png(include_bytes!("../../docs/icon.png"));
        assert!(readme == (256, 256, rgba(256)), "docs\\icon.png is stale: run scripts\\icon.ps1");
    }
}