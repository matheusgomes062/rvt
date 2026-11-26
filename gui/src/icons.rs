//! Every pictogram of the window, drawn with the painter on a 24 x 24 grid: strokes of
//! about 1.75 units with round caps (faked with discs, egui has none) and simple
//! convex fills. Axis-aligned points snap to the pixel grid, so 15 and 16 px glyphs
//! stay crisp at scale 1; curves keep their exact geometry.

use eframe::egui::{Color32, CornerRadius, Painter, Pos2, Rect, Response, Sense, Shape, Stroke, StrokeKind, Ui, pos2, vec2};
use std::f32::consts::PI;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Icon {
    /// DPI.
    Target,
    /// Performance.
    Gauge,
    /// Sensor.
    Sensor,
    /// Buttons, the device tile.
    Mouse,
    /// Macros: a list with a play mark.
    Macro,
    /// Power and the status pill, with the charge in percent.
    Battery(u8),
    /// Profiles.
    Layers,
    /// Backup: a clock inside a counter-clockwise arrow.
    Backup,
    /// Receiver.
    Radio,
    /// Preferences.
    Gear,
    Info,
    ChevronRight,
    ChevronLeft,
    ChevronDown,
    ChevronUp,
    /// The pop-up menu button.
    ChevronUpDown,
    Check,
    Plus,
    Minus,
    /// Remove a DPI stage.
    MinusCircle,
    Close,
    Trash,
    Pencil,
    Refresh,
    /// Back to the default: a counter-clockwise arrow.
    Restore,
    Warning,
    Error,
    Success,
    ArrowUp,
    ArrowDown,
    Record,
    Stop,
    Keyboard,
    Wheel,
    Cable,
    /// The mouse is asleep.
    Moon,
    /// No mouse found.
    MouseSlash,
    Search,
    Ellipsis,
}

impl Icon {
    /// Every icon once, for the gallery.
    pub const ALL: [Icon; 39] = [
        Icon::Target,
        Icon::Gauge,
        Icon::Sensor,
        Icon::Mouse,
        Icon::Macro,
        Icon::Battery(60),
        Icon::Layers,
        Icon::Backup,
        Icon::Radio,
        Icon::Gear,
        Icon::Info,
        Icon::ChevronRight,
        Icon::ChevronLeft,
        Icon::ChevronDown,
        Icon::ChevronUp,
        Icon::ChevronUpDown,
        Icon::Check,
        Icon::Plus,
        Icon::Minus,
        Icon::MinusCircle,
        Icon::Close,
        Icon::Trash,
        Icon::Pencil,
        Icon::Refresh,
        Icon::Restore,
        Icon::Warning,
        Icon::Error,
        Icon::Success,
        Icon::ArrowUp,
        Icon::ArrowDown,
        Icon::Record,
        Icon::Stop,
        Icon::Keyboard,
        Icon::Wheel,
        Icon::Cable,
        Icon::Moon,
        Icon::MouseSlash,
        Icon::Search,
        Icon::Ellipsis,
    ];
}

/// Allocate `size` x `size` and paint the icon in it (decoration: no accessibility
/// node; the text next to it carries the meaning).
pub fn show(ui: &mut Ui, size: f32, icon: Icon, color: Color32) -> Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(size, size), Sense::hover());
    paint(ui.painter(), rect.center(), size, icon, color);
    resp
}


/// Paint the icon `size` px tall and wide, centred on `center`.
pub fn paint(p: &Painter, center: Pos2, size: f32, icon: Icon, color: Color32) {
    paint_rotated(p, center, size, icon, color, 0.0);
}

/// Like `paint`, turned clockwise by `angle` radians about its centre (the disclosure
/// chevron). A turned icon does not snap to pixels.
pub fn paint_rotated(p: &Painter, center: Pos2, size: f32, icon: Icon, color: Color32, angle: f32) {
    draw(p, center, size, icon, color, angle, None);
}

/// Like `paint`, on a known opaque background `bg`: a crossing stroke (the slash of
/// `MouseSlash`) cuts a gap of `bg` through the outline under it.
pub fn paint_knockout(p: &Painter, center: Pos2, size: f32, icon: Icon, color: Color32, bg: Color32) {
    draw(p, center, size, icon, color, 0.0, Some(bg));
}

fn draw(p: &Painter, center: Pos2, size: f32, icon: Icon, color: Color32, angle: f32, knockout: Option<Color32>) {
    let pen = Pen::new(p, center, size, color, angle);
    match icon {
        Icon::Target => {
            pen.circle(12.0, 12.0, 7.5);
            pen.disc(12.0, 12.0, 2.0);
            for (a, b) in [((12.0, 1.75), (12.0, 6.5)), ((12.0, 17.5), (12.0, 22.25)), ((1.75, 12.0), (6.5, 12.0)), ((17.5, 12.0), (22.25, 12.0))] {
                pen.line(&[a, b]);
            }
        }
        Icon::Gauge => {
            pen.arc(12.0, 13.5, 9.0, 150.0, 390.0);
            let tip = polar(12.0, 13.5, 6.0, 305.0);
            pen.line(&[(12.0, 13.5), tip]);
            pen.disc(12.0, 13.5, 2.0);
        }
        Icon::Sensor => {
            // The sensor chip with its lens.
            pen.rect(4.0, 4.0, 20.0, 20.0, 4.5);
            pen.disc(12.0, 12.0, 3.25);
        }
        Icon::Mouse => mouse(&pen),
        Icon::Macro => {
            pen.line(&[(3.5, 6.0), (20.5, 6.0)]);
            pen.line(&[(3.5, 11.5), (12.5, 11.5)]);
            pen.line(&[(3.5, 17.0), (9.5, 17.0)]);
            pen.fill(&[(14.5, 12.25), (21.5, 16.75), (14.5, 21.25)]);
            pen.line_closed(&[(14.5, 12.25), (21.5, 16.75), (14.5, 21.25)]);
        }
        Icon::Battery(level) => {
            // A nub at least 1.5 px wide at 16 px, clear of the body, and a square-cornered
            // level: a round level next to a merged nub read as a toggle switch.
            pen.rect(2.0, 7.0, 18.5, 17.0, 2.5);
            pen.rect_fill(20.25, 9.75, 22.5, 14.25, 1.0);
            // The level runs on a faint track, so a low charge reads as a short bar in an
            // empty battery, not as a thicker wall.
            pen.rect_fill_in(4.5, 9.0, 16.0, 15.0, 0.0, pen.color.gamma_multiply(0.25));
            let f = f32::from(level.min(100)) / 100.0;
            if f > 0.0 {
                // At least a 2 px sliver at 16 px.
                let right = 4.5 + (11.5 * f).max(3.0);
                pen.rect_fill(4.5, 9.0, right, 15.0, 0.0);
            }
        }
        Icon::Layers => {
            pen.line_closed(&[(12.0, 3.0), (21.0, 7.75), (12.0, 12.5), (3.0, 7.75)]);
            pen.line(&[(3.0, 12.0), (12.0, 16.75), (21.0, 12.0)]);
            pen.line(&[(3.0, 16.25), (12.0, 21.0), (21.0, 16.25)]);
        }
        Icon::Backup => {
            circular_arrow(&pen, false);
            pen.line(&[(12.0, 8.25), (12.0, 12.5), (15.0, 14.25)]);
        }
        Icon::Radio => {
            pen.disc(12.0, 12.0, 2.25);
            for r in [5.5, 9.5] {
                pen.arc(12.0, 12.0, r, 140.0, 220.0);
                pen.arc(12.0, 12.0, r, -40.0, 40.0);
            }
        }
        Icon::Gear => {
            // Six long, wide-rooted teeth on a small body: eight made a dark blob at 15 and
            // 16 px, and short ones left only a ring.
            for k in 0..6 {
                let a = 60.0 * k as f32;
                let (s, c) = (a.to_radians().sin(), a.to_radians().cos());
                let (px, py) = (-s, c);
                let at = |r: f32, half: f32| (12.0 + c * r + px * half, 12.0 + s * r + py * half);
                pen.fill(&[at(6.0, 2.3), at(10.25, 1.6), at(10.25, -1.6), at(6.0, -2.3)]);
            }
            pen.circle(12.0, 12.0, 6.25);
            pen.circle(12.0, 12.0, 2.5);
        }
        Icon::Info => {
            pen.circle(12.0, 12.0, 9.25);
            // The stem's round cap stays ~1.5 px clear of the dot at 15 px; closer, they
            // fused into a power symbol.
            pen.disc(12.0, 7.0, 1.4);
            pen.line(&[(12.0, 11.75), (12.0, 17.0)]);
        }
        Icon::ChevronRight => pen.line(&[(9.0, 5.0), (16.0, 12.0), (9.0, 19.0)]),
        Icon::ChevronLeft => pen.line(&[(15.0, 5.0), (8.0, 12.0), (15.0, 19.0)]),
        Icon::ChevronDown => pen.line(&[(5.0, 9.0), (12.0, 16.0), (19.0, 9.0)]),
        Icon::ChevronUp => pen.line(&[(5.0, 15.0), (12.0, 8.0), (19.0, 15.0)]),
        Icon::ChevronUpDown => {
            pen.line(&[(7.5, 9.5), (12.0, 5.0), (16.5, 9.5)]);
            pen.line(&[(7.5, 14.5), (12.0, 19.0), (16.5, 14.5)]);
        }
        Icon::Check => pen.line(&[(4.75, 12.75), (9.75, 17.75), (19.25, 6.75)]),
        Icon::Plus => {
            pen.line(&[(12.0, 4.5), (12.0, 19.5)]);
            pen.line(&[(4.5, 12.0), (19.5, 12.0)]);
        }
        Icon::Minus => pen.line(&[(4.5, 12.0), (19.5, 12.0)]),
        Icon::MinusCircle => {
            pen.circle(12.0, 12.0, 9.25);
            pen.line(&[(7.5, 12.0), (16.5, 12.0)]);
        }
        Icon::Close => {
            pen.line(&[(6.0, 6.0), (18.0, 18.0)]);
            pen.line(&[(18.0, 6.0), (6.0, 18.0)]);
        }
        Icon::Trash => {
            pen.line(&[(3.5, 6.5), (20.5, 6.5)]);
            pen.line(&[(9.0, 6.5), (9.0, 3.5), (15.0, 3.5), (15.0, 6.5)]);
            pen.line(&[(5.75, 6.5), (6.75, 20.5), (17.25, 20.5), (18.25, 6.5)]);
            pen.line(&[(10.0, 10.5), (10.0, 16.5)]);
            pen.line(&[(14.0, 10.5), (14.0, 16.5)]);
        }
        Icon::Pencil => {
            pen.line_closed(&[(16.0, 3.5), (20.5, 8.0), (8.5, 20.0), (3.5, 20.5), (4.0, 15.5)]);
            pen.line(&[(13.5, 6.0), (18.0, 10.5)]);
        }
        Icon::Refresh => circular_arrow(&pen, true),
        Icon::Restore => circular_arrow(&pen, false),
        Icon::Warning => {
            pen.line_closed(&[(12.0, 3.25), (21.75, 20.25), (2.25, 20.25)]);
            pen.line(&[(12.0, 9.5), (12.0, 14.25)]);
            pen.disc(12.0, 17.25, 1.3);
        }
        Icon::Error => {
            pen.circle(12.0, 12.0, 9.25);
            pen.line(&[(8.75, 8.75), (15.25, 15.25)]);
            pen.line(&[(15.25, 8.75), (8.75, 15.25)]);
        }
        Icon::Success => {
            pen.circle(12.0, 12.0, 9.25);
            pen.line(&[(7.75, 12.5), (10.75, 15.5), (16.25, 9.0)]);
        }
        Icon::ArrowUp => {
            pen.line(&[(12.0, 19.5), (12.0, 4.75)]);
            pen.line(&[(6.0, 10.5), (12.0, 4.5), (18.0, 10.5)]);
        }
        Icon::ArrowDown => {
            pen.line(&[(12.0, 4.5), (12.0, 19.25)]);
            pen.line(&[(6.0, 13.5), (12.0, 19.5), (18.0, 13.5)]);
        }
        Icon::Record => pen.disc(12.0, 12.0, 7.0),
        Icon::Stop => pen.rect_fill(6.0, 6.0, 18.0, 18.0, 2.5),
        Icon::Keyboard => {
            // One row of keys: two rows merged into a bar at 16 px.
            pen.rect(2.5, 6.0, 21.5, 18.0, 2.5);
            for x in [6.5, 10.0, 14.0, 17.5] {
                pen.dot(x, 10.0);
            }
            pen.line(&[(8.0, 14.5), (16.0, 14.5)]);
        }
        Icon::Wheel => {
            pen.rect(8.0, 2.75, 16.0, 21.25, 4.0);
            for y in [8.5, 12.0, 15.5] {
                pen.line(&[(10.75, y), (13.25, y)]);
            }
        }
        Icon::Cable => {
            pen.rect(7.0, 7.5, 17.0, 13.5, 1.5);
            pen.line(&[(10.0, 7.5), (10.0, 3.5)]);
            pen.line(&[(14.0, 7.5), (14.0, 3.5)]);
            pen.line(&[(12.0, 13.5), (12.0, 21.0)]);
        }
        Icon::Moon => moon(&pen),
        Icon::MouseSlash => {
            const SLASH: [(f32, f32); 2] = [(3.5, 3.5), (20.5, 20.5)];
            mouse(&pen);
            if let Some(bg) = knockout {
                // A gap either side of the slash, so it does not fuse with the outline.
                let gap = Pen { width: pen.width + 3.0 * pen.scale, color: bg, ..pen };
                gap.line(&SLASH);
            }
            pen.line(&SLASH);
        }
        Icon::Search => {
            pen.circle(10.25, 10.25, 6.5);
            pen.line(&[(15.0, 15.0), (20.5, 20.5)]);
        }
        Icon::Ellipsis => {
            for x in [5.5, 12.0, 18.5] {
                pen.disc(x, 12.0, 1.75);
            }
        }
    }
}

fn mouse(pen: &Pen) {
    pen.rect(6.5, 2.5, 17.5, 21.5, 5.5);
    pen.line(&[(12.0, 6.25), (12.0, 9.75)]);
}

/// The arrow round a circle: clockwise (refresh) has a filled head at the top
/// pointing right; counter-clockwise (restore, backup) is its mirror image.
fn circular_arrow(pen: &Pen, clockwise: bool) {
    let flip = |(x, y): (f32, f32)| if clockwise { (x, y) } else { (24.0 - x, y) };
    let pts: Vec<(f32, f32)> = arc_points(12.0, 12.5, 8.0, -30.0, 262.0).into_iter().map(flip).collect();
    pen.line(&pts);
    // Clockwise point order in both cases, as the fill expects.
    let mut head = [flip((10.75, 1.0)), flip((16.25, 4.5)), flip((10.75, 8.0))];
    if !clockwise {
        head.reverse();
    }
    pen.fill(&head);
}

/// A crescent: an outer arc and the inner arc of a second circle that bites into it.
fn moon(pen: &Pen) {
    let (c1, r1) = ((12.0f32, 12.5f32), 8.75f32);
    let (c2, r2) = ((17.25f32, 7.25f32), 7.0f32);
    let (dx, dy) = (c2.0 - c1.0, c2.1 - c1.1);
    let d = (dx * dx + dy * dy).sqrt();
    let a = (r1 * r1 - r2 * r2 + d * d) / (2.0 * d);
    let h = (r1 * r1 - a * a).sqrt();
    let (ux, uy) = (dx / d, dy / d);
    let (mx, my) = (c1.0 + a * ux, c1.1 + a * uy);
    let i1 = (mx - h * uy, my + h * ux);
    let i2 = (mx + h * uy, my - h * ux);
    let ang = |c: (f32, f32), p: (f32, f32)| (p.1 - c.1).atan2(p.0 - c.0).to_degrees();
    // Outer: the long way round from i1 to i2. Inner: back from i2 to i1 on the side
    // that faces the first circle's centre.
    let (o0, mut o1) = (ang(c1, i1), ang(c1, i2));
    while o1 < o0 {
        o1 += 360.0;
    }
    if o1 - o0 < 180.0 {
        o1 -= 360.0;
    }
    let (n0, mut n1) = (ang(c2, i2), ang(c2, i1));
    let toward = ang(c2, c1);
    // Pick the direction from n0 to n1 that passes through `toward`.
    let within = |from: f32, to: f32, x: f32| {
        let (mut t, mut x) = (to, x);
        while t < from {
            t += 360.0;
        }
        while x < from {
            x += 360.0;
        }
        x <= t
    };
    if within(n0, n1, toward) {
        while n1 < n0 {
            n1 += 360.0;
        }
    } else {
        while n1 > n0 {
            n1 -= 360.0;
        }
    }
    let mut pts = arc_points(c1.0, c1.1, r1, o0, o1);
    let inner = arc_points(c2.0, c2.1, r2, n0, n1);
    pts.extend(inner.into_iter().skip(1));
    pen.line_closed(&pts);
}

fn polar(cx: f32, cy: f32, r: f32, deg: f32) -> (f32, f32) {
    let a = deg.to_radians();
    (cx + r * a.cos(), cy + r * a.sin())
}

/// Points along an arc in grid units; angles in degrees, 0 = right, clockwise.
fn arc_points(cx: f32, cy: f32, r: f32, from: f32, to: f32) -> Vec<(f32, f32)> {
    let span = (to - from).abs();
    let n = ((span / 360.0 * 2.0 * PI * r) / 1.2).ceil().max(4.0) as usize;
    (0..=n).map(|i| polar(cx, cy, r, from + (to - from) * i as f32 / n as f32)).collect()
}

/// Grid-to-pixel mapping and the stroke for one icon.
struct Pen<'a> {
    p: &'a Painter,
    origin: Pos2,
    scale: f32,
    width: f32,
    color: Color32,
    /// Clockwise turn about the icon's centre, in radians.
    angle: f32,
}

impl<'a> Pen<'a> {
    fn new(p: &'a Painter, center: Pos2, size: f32, color: Color32, angle: f32) -> Self {
        let scale = size / 24.0;
        // 1.75 units, but never thinner than 1.5 px so 15 and 16 px glyphs keep their weight.
        let width = (1.75 * scale).max(1.5);
        let ppp = p.pixels_per_point();
        let origin = center - vec2(size, size) / 2.0;
        let origin = pos2((origin.x * ppp).round() / ppp, (origin.y * ppp).round() / ppp);
        Pen { p, origin, scale, width, color, angle }
    }

    fn at(&self, (x, y): (f32, f32)) -> Pos2 {
        if self.angle == 0.0 {
            return self.origin + vec2(x, y) * self.scale;
        }
        let (s, c) = self.angle.sin_cos();
        let (dx, dy) = (x - 12.0, y - 12.0);
        self.origin + vec2(12.0 + dx * c - dy * s, 12.0 + dx * s + dy * c) * self.scale
    }

    /// Snapped so a stroke of this width covers whole pixels where it can: on pixel
    /// centres for thin strokes, on pixel edges for strokes near 2 px.
    fn snap(&self, p: Pos2) -> Pos2 {
        if self.angle != 0.0 {
            return p;
        }
        let ppp = self.p.pixels_per_point();
        let w = self.width * ppp;
        let s = |v: f32| {
            let v = v * ppp;
            let v = if w < 1.75 { (v - 0.5).round() + 0.5 } else { v.round() };
            v / ppp
        };
        pos2(s(p.x), s(p.y))
    }

    fn stroke(&self) -> Stroke {
        Stroke::new(self.width, self.color)
    }

    fn cap(&self, p: Pos2) {
        self.p.circle_filled(p, self.width / 2.0, self.color);
    }

    /// A polyline with round caps and joins. Only straight two-point and axis-aligned
    /// segments snap; longer runs (arcs) keep their exact points.
    fn line(&self, pts: &[(f32, f32)]) {
        let snap = pts.len() <= 4;
        let mut pts: Vec<Pos2> = pts.iter().map(|&q| if snap { self.snap(self.at(q)) } else { self.at(q) }).collect();
        let square = |a: Pos2, b: Pos2| a.x == b.x || a.y == b.y;
        if snap && pts.windows(2).all(|s| square(s[0], s[1])) {
            // Only horizontal and vertical runs: lengthen the ends by half the width
            // instead of adding discs, which would bulge at 15 and 16 px.
            let n = pts.len();
            for (end, next) in [(0, 1), (n - 1, n - 2)] {
                let d = (pts[end] - pts[next]).normalized() * (self.width / 2.0);
                pts[end] += d;
            }
            self.p.add(Shape::line(pts, self.stroke()));
            return;
        }
        self.p.add(Shape::line(pts.clone(), self.stroke()));
        let joins: Vec<Pos2> = if snap { pts } else { vec![pts[0], pts[pts.len() - 1]] };
        for q in joins {
            self.cap(q);
        }
    }

    fn line_closed(&self, pts: &[(f32, f32)]) {
        let snap = pts.len() <= 6;
        let pts: Vec<Pos2> = pts.iter().map(|&q| if snap { self.snap(self.at(q)) } else { self.at(q) }).collect();
        self.p.add(Shape::closed_line(pts.clone(), self.stroke()));
        if snap {
            for q in pts {
                self.cap(q);
            }
        }
    }

    fn arc(&self, cx: f32, cy: f32, r: f32, from: f32, to: f32) {
        // The centre snaps like a circle's; the points follow it.
        let c = self.at((cx, cy));
        let shift = self.snap(c) - c;
        let pts: Vec<Pos2> = arc_points(cx, cy, r, from, to).into_iter().map(|q| self.at(q) + shift).collect();
        self.cap(pts[0]);
        self.cap(pts[pts.len() - 1]);
        self.p.add(Shape::line(pts, self.stroke()));
    }

    fn circle(&self, cx: f32, cy: f32, r: f32) {
        let c = self.snap(self.at((cx, cy)));
        self.p.circle_stroke(c, r * self.scale, self.stroke());
    }

    fn disc(&self, cx: f32, cy: f32, r: f32) {
        let c = self.snap(self.at((cx, cy)));
        self.p.circle_filled(c, (r * self.scale).max(self.width * 0.6), self.color);
    }

    /// A key on the keyboard: a dot no smaller than the stroke.
    fn dot(&self, cx: f32, cy: f32) {
        let c = self.at((cx, cy));
        self.p.circle_filled(c, (0.9 * self.scale).max(self.width * 0.45), self.color);
    }

    fn fill(&self, pts: &[(f32, f32)]) {
        let pts: Vec<Pos2> = pts.iter().map(|&q| self.at(q)).collect();
        self.p.add(Shape::convex_polygon(pts, self.color, Stroke::NONE));
    }

    fn rect_px(&self, x0: f32, y0: f32, x1: f32, y1: f32) -> Rect {
        Rect::from_min_max(self.snap(self.at((x0, y0))), self.snap(self.at((x1, y1))))
    }

    fn rect(&self, x0: f32, y0: f32, x1: f32, y1: f32, r: f32) {
        let rect = self.rect_px(x0, y0, x1, y1);
        self.p.rect_stroke(rect, CornerRadius::from(r * self.scale), self.stroke(), StrokeKind::Middle);
    }

    fn rect_fill(&self, x0: f32, y0: f32, x1: f32, y1: f32, r: f32) {
        self.rect_fill_in(x0, y0, x1, y1, r, self.color);
    }

    fn rect_fill_in(&self, x0: f32, y0: f32, x1: f32, y1: f32, r: f32, color: Color32) {
        let rect = Rect::from_min_max(self.at((x0, y0)), self.at((x1, y1)));
        let ppp = self.p.pixels_per_point();
        // Snap the corner and the size, not both edges: rounding each edge could turn a
        // 1.7 px sliver (a low battery) into 1 px, which antialiasing then erases.
        let px = |v: f32| (v * ppp).round();
        let size = |v: f32| (v * ppp).round().max(1.0);
        let min = pos2(px(rect.min.x), px(rect.min.y));
        let rect = Rect::from_min_size(min / ppp, vec2(size(rect.width()), size(rect.height())) / ppp);
        self.p.rect_filled(rect, CornerRadius::from(r * self.scale), color);
    }
}
