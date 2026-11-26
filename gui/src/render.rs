//! A small software rasteriser for egui's output, so screenshots need no window,
//! no GPU and never take focus. It follows egui_glow: vertex colour times texture
//! colour in gamma space, premultiplied alpha, blended ONE / ONE_MINUS_SRC_ALPHA.

use eframe::egui::{
    self, Color32, ImageData, Rect, TextureId, TexturesDelta,
    epaint::{ClippedPrimitive, Mesh, Primitive},
};
use std::collections::HashMap;

pub struct Texture {
    w: usize,
    h: usize,
    px: Vec<[f32; 4]>,
}

impl Texture {
    fn sample(&self, u: f32, v: f32) -> [f32; 4] {
        // bilinear, clamp to edge (egui's textures are linearly filtered)
        let x = u * self.w as f32 - 0.5;
        let y = v * self.h as f32 - 0.5;
        let x0 = x.floor();
        let y0 = y.floor();
        let fx = x - x0;
        let fy = y - y0;
        let at = |xi: f32, yi: f32| {
            let xi = (xi as isize).clamp(0, self.w as isize - 1) as usize;
            let yi = (yi as isize).clamp(0, self.h as isize - 1) as usize;
            self.px[yi * self.w + xi]
        };
        let (a, b, c, d) = (at(x0, y0), at(x0 + 1.0, y0), at(x0, y0 + 1.0), at(x0 + 1.0, y0 + 1.0));
        let mut out = [0.0; 4];
        for k in 0..4 {
            let top = a[k] + (b[k] - a[k]) * fx;
            let bot = c[k] + (d[k] - c[k]) * fx;
            out[k] = top + (bot - top) * fy;
        }
        out
    }
}

fn to_f(c: Color32) -> [f32; 4] {
    [
        f32::from(c.r()) / 255.0,
        f32::from(c.g()) / 255.0,
        f32::from(c.b()) / 255.0,
        f32::from(c.a()) / 255.0,
    ]
}

#[derive(Default)]
pub struct Textures(HashMap<TextureId, Texture>);

impl Textures {
    pub fn update(&mut self, delta: &TexturesDelta) {
        for (id, deltas) in &delta.set {
            for d in deltas {
                let ImageData::Color(img) = &d.image;
                let [w, h] = img.size;
                let px: Vec<[f32; 4]> = img.pixels.iter().map(|&c| to_f(c)).collect();
                match d.pos {
                    None => {
                        self.0.insert(*id, Texture { w, h, px });
                    }
                    Some([x0, y0]) => {
                        if let Some(t) = self.0.get_mut(id) {
                            for y in 0..h {
                                for x in 0..w {
                                    if x0 + x < t.w && y0 + y < t.h {
                                        t.px[(y0 + y) * t.w + x0 + x] = px[y * w + x];
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
        for id in &delta.free {
            self.0.remove(id);
        }
    }
}

pub struct Canvas {
    pub w: usize,
    pub h: usize,
    px: Vec<[f32; 4]>,
}

impl Canvas {
    pub fn new(w: usize, h: usize, clear: Color32) -> Canvas {
        Canvas { w, h, px: vec![to_f(clear); w * h] }
    }

    /// egui's meshes and clip rects are in points; `pixels_per_point` takes them to the
    /// canvas's pixels, as egui_glow's vertex shader does.
    pub fn draw(&mut self, prims: &[ClippedPrimitive], textures: &Textures, pixels_per_point: f32) {
        for p in prims {
            if let Primitive::Mesh(mesh) = &p.primitive {
                if let Some(tex) = textures.0.get(&mesh.texture_id) {
                    self.mesh(p.clip_rect, mesh, tex, pixels_per_point);
                }
            }
        }
    }

    fn mesh(&mut self, clip: Rect, mesh: &Mesh, tex: &Texture, k: f32) {
        let cx0 = (clip.min.x * k).max(0.0).floor() as i64;
        let cy0 = (clip.min.y * k).max(0.0).floor() as i64;
        let cx1 = ((clip.max.x * k).ceil() as i64).min(self.w as i64);
        let cy1 = ((clip.max.y * k).ceil() as i64).min(self.h as i64);
        for tri in mesh.indices.chunks_exact(3) {
            let v = [
                &mesh.vertices[tri[0] as usize],
                &mesh.vertices[tri[1] as usize],
                &mesh.vertices[tri[2] as usize],
            ];
            let pos = [v[0].pos, v[1].pos, v[2].pos].map(|p| egui::pos2(p.x * k, p.y * k));
            let edge = |a: egui::Pos2, b: egui::Pos2, px: f32, py: f32| (b.x - a.x) * (py - a.y) - (b.y - a.y) * (px - a.x);
            let area = edge(pos[0], pos[1], pos[2].x, pos[2].y);
            if area.abs() < 1e-9 {
                continue;
            }
            let minx = pos.iter().map(|p| p.x).fold(f32::INFINITY, f32::min).floor() as i64;
            let maxx = pos.iter().map(|p| p.x).fold(f32::NEG_INFINITY, f32::max).ceil() as i64;
            let miny = pos.iter().map(|p| p.y).fold(f32::INFINITY, f32::min).floor() as i64;
            let maxy = pos.iter().map(|p| p.y).fold(f32::NEG_INFINITY, f32::max).ceil() as i64;
            let (x0, x1) = (minx.max(cx0), maxx.min(cx1));
            let (y0, y1) = (miny.max(cy0), maxy.min(cy1));
            if x0 >= x1 || y0 >= y1 {
                continue;
            }
            let cols = [to_f(v[0].color), to_f(v[1].color), to_f(v[2].color)];
            let sign = area.signum();
            // Top-left fill rule: a pixel centre exactly on a shared edge belongs to one triangle.
            let owns = |a: egui::Pos2, b: egui::Pos2| {
                let (dx, dy) = ((b.x - a.x) * sign, (b.y - a.y) * sign);
                (dy == 0.0 && dx < 0.0) || dy > 0.0
            };
            let tl = [owns(pos[1], pos[2]), owns(pos[2], pos[0]), owns(pos[0], pos[1])];
            for y in y0..y1 {
                let py = y as f32 + 0.5;
                for x in x0..x1 {
                    let px = x as f32 + 0.5;
                    let w = [
                        edge(pos[1], pos[2], px, py) * sign,
                        edge(pos[2], pos[0], px, py) * sign,
                        edge(pos[0], pos[1], px, py) * sign,
                    ];
                    if (0..3).any(|k| w[k] < 0.0 || (w[k] == 0.0 && !tl[k])) {
                        continue;
                    }
                    let a = area.abs();
                    let b = [w[0] / a, w[1] / a, w[2] / a];
                    let u = b[0] * v[0].uv.x + b[1] * v[1].uv.x + b[2] * v[2].uv.x;
                    let vv = b[0] * v[0].uv.y + b[1] * v[1].uv.y + b[2] * v[2].uv.y;
                    let texel = tex.sample(u, vv);
                    let mut src = [0.0f32; 4];
                    for k in 0..4 {
                        src[k] = (b[0] * cols[0][k] + b[1] * cols[1][k] + b[2] * cols[2][k]) * texel[k];
                    }
                    let d = &mut self.px[y as usize * self.w + x as usize];
                    for k in 0..4 {
                        d[k] = src[k] + d[k] * (1.0 - src[3]);
                    }
                }
            }
        }
    }

    /// The part `[x, y, w, h]` of the image (clamped to it).
    pub fn crop(&self, [x, y, w, h]: [usize; 4]) -> Canvas {
        let (x, y) = (x.min(self.w - 1), y.min(self.h - 1));
        let (w, h) = (w.min(self.w - x), h.min(self.h - y));
        let mut px = Vec::with_capacity(w * h);
        for row in y..y + h {
            px.extend_from_slice(&self.px[row * self.w + x..row * self.w + x + w]);
        }
        Canvas { w, h, px }
    }

    /// Every pixel as a `k` x `k` block, to inspect small details.
    pub fn zoom(&self, k: usize) -> Canvas {
        let (w, h) = (self.w * k, self.h * k);
        let mut px = Vec::with_capacity(w * h);
        for y in 0..h {
            for x in 0..w {
                px.push(self.px[(y / k) * self.w + x / k]);
            }
        }
        Canvas { w, h, px }
    }

    pub fn write_png(&self, path: &std::path::Path) -> Result<(), String> {
        let file = std::fs::File::create(path).map_err(|e| format!("{}: {e}", path.display()))?;
        let mut enc = png::Encoder::new(std::io::BufWriter::new(file), self.w as u32, self.h as u32);
        enc.set_color(png::ColorType::Rgb);
        enc.set_depth(png::BitDepth::Eight);
        let mut writer = enc.write_header().map_err(|e| e.to_string())?;
        let mut data = Vec::with_capacity(self.w * self.h * 3);
        for p in &self.px {
            for c in &p[..3] {
                data.push((c.clamp(0.0, 1.0) * 255.0).round() as u8);
            }
        }
        writer.write_image_data(&data).map_err(|e| e.to_string())?;
        writer.finish().map_err(|e| e.to_string())
    }
}
