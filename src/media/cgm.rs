//! Computer Graphics Metafile (ISO 8632) binary reader and renderer, covering
//! the elements technical-manual line art uses.

use ab_glyph::{Font, FontArc, OutlineCurve};
use resvg::tiny_skia::{
    Color, FillRule, LineCap, LineJoin, Paint, PathBuilder, Pixmap, Stroke, StrokeDash, Transform,
};

// ---- What a drawing is made of ----

/// A point: x and y in drawing units.
type P = (f32, f32);
/// A colour as red, green and blue bytes.
type Rgb = [u8; 3];

/// One step of an outline: move, straight line, or a cubic curve (arcs are turned into curves).
#[derive(Debug, Clone, Copy)]
pub enum Seg {
    Move(P),
    Line(P),
    Cubic(P, P, P),
    Close,
}

/// A filled and/or stroked outline, with its colours, line width and dash style.
#[derive(Debug, Clone)]
pub struct Shape {
    pub path: Vec<Seg>,
    pub fill: Option<Rgb>,
    /// colour, width in drawing units (0 = hairline), dash style
    pub stroke: Option<(Rgb, f32, u8)>,
}

/// A piece of text with its place, size, direction and colour.
#[derive(Debug, Clone)]
pub struct Text {
    pub text: String,
    pub pos: P,
    pub height: f32,
    pub base: P,
    pub up: P,
    pub halign: u8,
    pub valign: u8,
    pub colour: Rgb,
    /// Width the text must fit (restricted text).
    pub width: Option<f32>,
}

/// One thing to draw.
#[derive(Debug, Clone)]
pub enum Item {
    Shape(Shape),
    Text(Text),
}

/// A read drawing: the extent it covers, its background and its items, in drawing order.
#[derive(Debug, Clone)]
pub struct Drawing {
    /// First and second corner of the drawing extent.
    pub extent: [f32; 4],
    pub background: Rgb,
    pub items: Vec<Item>,
}

// ---- Reading the file ----

/// How the file stores real numbers (fixed or floating point, 32 or 64 bits).
#[derive(Clone, Copy)]
enum Real {
    Fixed32,
    Fixed64,
    Float32,
    Float64,
}

/// The settings that elements change as the file is read: number sizes, colours, line and
/// text styles, and the coordinate type.
struct State {
    int_bits: u8,
    real: Real,
    index_bits: u8,
    colour_bits: u8,
    colour_index_bits: u8,
    colour_min: [u32; 3],
    colour_max: [u32; 3],
    vdc_real: bool,
    vdc_int_bits: u8,
    vdc_real_kind: Real,
    direct_colour: bool,
    line_mode: u16,
    edge_mode: u16,
    table: Vec<Rgb>,
    line_colour: Option<Rgb>,
    line_width: f32,
    line_type: u8,
    fill_colour: Option<Rgb>,
    interior: u8,
    edge_visible: bool,
    edge_colour: Option<Rgb>,
    edge_width: f32,
    edge_type: u8,
    text_colour: Option<Rgb>,
    char_height: f32,
    char_up: P,
    char_base: P,
    halign: u8,
    valign: u8,
}

/// A cursor over the arguments of one element, reading numbers in the file's formats.
struct Args<'a> {
    data: &'a [u8],
    at: usize,
}

impl<'a> Args<'a> {
    /// How many bytes remain.
    fn left(&self) -> usize {
        self.data.len().saturating_sub(self.at)
    }
    /// Reads an unsigned whole number of `bits` bits.
    fn uint(&mut self, bits: u8) -> u32 {
        let n = (bits / 8).clamp(1, 4) as usize;
        let mut v = 0u32;
        for _ in 0..n {
            v = (v << 8) | self.data.get(self.at).copied().unwrap_or(0) as u32;
            self.at += 1;
        }
        v
    }
    /// Reads a signed whole number of `bits` bits.
    fn int(&mut self, bits: u8) -> i32 {
        let v = self.uint(bits);
        let b = (bits / 8).clamp(1, 4) as u32 * 8;
        ((v << (32 - b)) as i32) >> (32 - b)
    }
    /// Reads an enumeration value (a 16-bit number).
    fn en(&mut self) -> u16 {
        self.uint(16) as u16
    }
    /// Reads a real number in the format the file declared.
    fn real(&mut self, kind: Real) -> f32 {
        match kind {
            Real::Fixed32 => {
                let w = self.int(16) as f32;
                let f = self.uint(16) as f32;
                w + f / 65536.0
            }
            Real::Fixed64 => {
                let w = self.int(32) as f64;
                let f = self.uint(32) as f64;
                (w + f / 4294967296.0) as f32
            }
            Real::Float32 => f32::from_bits(self.uint(32)),
            Real::Float64 => {
                let hi = self.uint(32) as u64;
                let lo = self.uint(32) as u64;
                f64::from_bits((hi << 32) | lo) as f32
            }
        }
    }
    /// Reads a string (a length byte, then the characters; longer ones continue in pieces).
    fn string(&mut self) -> String {
        let mut n = self.uint(8) as usize;
        let mut bytes = Vec::new();
        if n == 255 {
            loop {
                let w = self.uint(16);
                n = (w & 0x7fff) as usize;
                let end = (self.at + n).min(self.data.len());
                bytes.extend_from_slice(&self.data[self.at.min(end)..end]);
                self.at = end;
                if w & 0x8000 == 0 || self.left() == 0 {
                    break;
                }
            }
        } else {
            let end = (self.at + n).min(self.data.len());
            bytes.extend_from_slice(&self.data[self.at.min(end)..end]);
            self.at = end;
        }
        match String::from_utf8(bytes) {
            Ok(s) => s,
            Err(e) => e.into_bytes().iter().map(|&b| b as char).collect(),
        }
    }
}

impl State {
    /// Reads one coordinate.
    fn vdc(&self, a: &mut Args) -> f32 {
        if self.vdc_real {
            a.real(self.vdc_real_kind)
        } else {
            a.int(self.vdc_int_bits) as f32
        }
    }
    /// Reads one point.
    fn point(&self, a: &mut Args) -> P {
        let x = self.vdc(a);
        let y = self.vdc(a);
        (x, y)
    }
    /// Reads a list of points to the end of the arguments.
    fn points(&self, a: &mut Args) -> Vec<P> {
        let size = if self.vdc_real {
            match self.vdc_real_kind {
                Real::Fixed64 | Real::Float64 => 16,
                _ => 8,
            }
        } else {
            self.vdc_int_bits as usize / 4
        };
        let n = a.left() / size.max(2);
        (0..n).map(|_| self.point(a)).collect()
    }
    /// Scales one colour value to 0 to 255 using the file's declared range.
    fn component(&self, v: u32, i: usize) -> u8 {
        let (lo, hi) = (self.colour_min[i], self.colour_max[i]);
        if hi > lo {
            ((v.saturating_sub(lo)) as u64 * 255 / (hi - lo) as u64).min(255) as u8
        } else {
            v.min(255) as u8
        }
    }
    /// Reads a colour given directly as red, green, blue.
    fn direct(&self, a: &mut Args) -> Rgb {
        let mut c = [0u8; 3];
        for (i, out) in c.iter_mut().enumerate() {
            let v = a.uint(self.colour_bits);
            *out = self.component(v, i);
        }
        c
    }
    /// Reads a colour, direct or as an entry of the colour table.
    fn colour(&self, a: &mut Args) -> Rgb {
        if self.direct_colour {
            self.direct(a)
        } else {
            let i = a.uint(self.colour_index_bits) as usize;
            self.table.get(i).copied().unwrap_or([0, 0, 0])
        }
    }
    /// Reads a line width, absolute or as a multiple of the usual one.
    fn width(&self, a: &mut Args, mode: u16) -> f32 {
        match mode {
            0 => self.vdc(a),
            // Negative values mark a multiple of the nominal width.
            1 => -a.real(self.real).abs(),
            _ => -1.0 * a.real(self.real).abs().max(0.001),
        }
    }
    /// The colour, width and dash style that lines are drawn with now.
    fn stroke(&self) -> (Rgb, f32, u8) {
        (self.line_colour.unwrap_or([0, 0, 0]), self.line_width, self.line_type)
    }
    /// Fill and edge for closed shapes.
    fn closed(&self, path: Vec<Seg>) -> Shape {
        let ink = [0, 0, 0];
        let fill = match self.interior {
            1..=3 => Some(self.fill_colour.unwrap_or(ink)),
            _ => None,
        };
        let stroke = if self.edge_visible {
            Some((self.edge_colour.unwrap_or(ink), self.edge_width, self.edge_type))
        } else if self.interior == 0 {
            Some((self.fill_colour.unwrap_or(ink), 0.0, 1))
        } else {
            None
        };
        Shape { path, fill, stroke }
    }
}

// ---- Shapes: lines and arcs ----

/// Turns points into straight line steps.
fn line_path(points: &[P]) -> Vec<Seg> {
    points
        .iter()
        .enumerate()
        .map(|(i, &p)| if i == 0 { Seg::Move(p) } else { Seg::Line(p) })
        .collect()
}

/// Bezier path along `c + cos t * u + sin t * w` for t in [t0, t0 + sweep].
/// An elliptical arc: centre `c`, two conjugate radii `u` and `w`, starting at angle `t0`, turning `sweep`.
fn arc_path(c: P, u: P, w: P, t0: f32, sweep: f32) -> Vec<Seg> {
    let pieces = (sweep.abs() / std::f32::consts::FRAC_PI_2).ceil().max(1.0) as usize;
    let step = sweep / pieces as f32;
    let k = 4.0 / 3.0 * (step / 4.0).tan();
    let at = |t: f32| {
        (
            c.0 + t.cos() * u.0 + t.sin() * w.0,
            c.1 + t.cos() * u.1 + t.sin() * w.1,
        )
    };
    let deriv = |t: f32| (-t.sin() * u.0 + t.cos() * w.0, -t.sin() * u.1 + t.cos() * w.1);
    let mut out = vec![Seg::Move(at(t0))];
    for i in 0..pieces {
        let a = t0 + step * i as f32;
        let b = a + step;
        let (pa, pb, da, db) = (at(a), at(b), deriv(a), deriv(b));
        out.push(Seg::Cubic(
            (pa.0 + k * da.0, pa.1 + k * da.1),
            (pb.0 - k * db.0, pb.1 - k * db.1),
            pb,
        ));
    }
    out
}

/// Positive sweep from t0 to t1.
/// The angle to turn through from `t0` to `t1`.
fn sweep_between(t0: f32, t1: f32) -> f32 {
    let tau = std::f32::consts::TAU;
    let s = (t1 - t0).rem_euclid(tau);
    if s < 1e-5 {
        tau
    } else {
        s
    }
}

/// Parameter of direction `v` on the ellipse with conjugate radii u, w.
/// The angle of point `v` on the ellipse given by the radii `u` and `w`.
fn param_of(u: P, w: P, v: P) -> f32 {
    let det = u.0 * w.1 - u.1 * w.0;
    if det.abs() < 1e-9 {
        return 0.0;
    }
    let c = (v.0 * w.1 - v.1 * w.0) / det;
    let s = (u.0 * v.1 - u.1 * v.0) / det;
    s.atan2(c)
}

/// The circle through three points: its centre and radius, or none if they are in a line.
fn circle_through(a: P, b: P, c: P) -> Option<(P, f32)> {
    let d = 2.0 * (a.0 * (b.1 - c.1) + b.0 * (c.1 - a.1) + c.0 * (a.1 - b.1));
    if d.abs() < 1e-6 {
        return None;
    }
    let sq = |p: P| p.0 * p.0 + p.1 * p.1;
    let x = (sq(a) * (b.1 - c.1) + sq(b) * (c.1 - a.1) + sq(c) * (a.1 - b.1)) / d;
    let y = (sq(a) * (c.0 - b.0) + sq(b) * (a.0 - c.0) + sq(c) * (b.0 - a.0)) / d;
    let r = ((a.0 - x).powi(2) + (a.1 - y).powi(2)).sqrt();
    Some(((x, y), r))
}

/// Closes an arc as a pie slice (through the centre) or a chord, as the element asks.
fn close_arc(mut path: Vec<Seg>, centre: P, close_type: u16) -> Vec<Seg> {
    // 0 = pie (through the centre), 1 = chord.
    if close_type == 0 {
        path.push(Seg::Line(centre));
    }
    path.push(Seg::Close);
    path
}

/// Reads a whole file. Each element is a class, an id and arguments; the match below
/// handles each kind the manuals use, and ignores the rest.
pub fn parse(data: &[u8]) -> Result<Drawing, String> {
    let mut st = State {
        int_bits: 16,
        real: Real::Fixed32,
        index_bits: 16,
        colour_bits: 8,
        colour_index_bits: 8,
        colour_min: [0; 3],
        colour_max: [255; 3],
        vdc_real: false,
        vdc_int_bits: 16,
        vdc_real_kind: Real::Fixed32,
        direct_colour: false,
        line_mode: 1,
        edge_mode: 1,
        table: vec![[255, 255, 255], [0, 0, 0]],
        line_colour: None,
        line_width: -1.0,
        line_type: 1,
        fill_colour: None,
        interior: 0,
        edge_visible: false,
        edge_colour: None,
        edge_width: -1.0,
        edge_type: 1,
        text_colour: None,
        char_height: 0.0,
        char_up: (0.0, 1.0),
        char_base: (1.0, 0.0),
        halign: 0,
        valign: 0,
    };
    let mut dr = Drawing {
        extent: [0.0, 0.0, 32767.0, 32767.0],
        background: [255, 255, 255],
        items: Vec::new(),
    };
    let mut extent_set = false;
    let mut figure: Option<Vec<Seg>> = None;
    let mut open_text: Option<usize> = None;
    let mut i = 0;
    let mut seen_begin = false;
    let mut long = Vec::new();
    let mut data = std::borrow::Cow::Borrowed(data);
    // One element at a time: its 16-bit header gives the class, the id and the argument length.
    while i + 2 <= data.len() {
        let mut defaults = None;
        let word = u16::from_be_bytes([data[i], data[i + 1]]);
        i += 2;
        let class = word >> 12;
        let id = (word >> 5) & 127;
        let mut len = (word & 31) as usize;
        let args: &[u8] = if len == 31 {
            long.clear();
            loop {
                if i + 2 > data.len() {
                    break;
                }
                let p = u16::from_be_bytes([data[i], data[i + 1]]);
                i += 2;
                let n = (p & 0x7fff) as usize;
                let end = (i + n).min(data.len());
                long.extend_from_slice(&data[i..end]);
                i = end + (n & 1);
                if p & 0x8000 == 0 {
                    break;
                }
            }
            &long
        } else {
            let end = (i + len).min(data.len());
            let a = &data[i..end];
            len += len & 1;
            i += len;
            a
        };
        let mut a = Args { data: args, at: 0 };
        if !seen_begin {
            if (class, id) != (0, 1) {
                return Err("not a binary CGM drawing".into());
            }
            seen_begin = true;
        }
        let mut add = |shape: Shape, figure: &mut Option<Vec<Seg>>| {
            if let Some(f) = figure {
                // Inside a figure the pieces join into one region.
                let skip_move = !f.is_empty() && !matches!(f.last(), Some(Seg::Close));
                for (k, s) in shape.path.into_iter().enumerate() {
                    match s {
                        Seg::Move(p) if k == 0 && skip_move => f.push(Seg::Line(p)),
                        s => f.push(s),
                    }
                }
            } else if dr.items.len() < 400_000 {
                dr.items.push(Item::Shape(shape));
            }
        };
        match (class, id) {
            (0, 2) => break,
            (0, 5) => break, // first picture only
            // New defaults are whole elements, often the number format the
            // coordinates are written in.
            (1, 12) => defaults = Some(args.to_vec()),
            (0, 8) => figure = Some(Vec::new()),
            (0, 9) => {
                if let Some(mut path) = figure.take() {
                    path.push(Seg::Close);
                    dr.items.push(Item::Shape(st.closed(path)));
                }
            }
            (1, 3) => st.vdc_real = a.en() == 1,
            (1, 4) => st.int_bits = a.int(st.int_bits) as u8,
            (1, 5) => {
                let repr = a.en();
                let w = a.int(st.int_bits);
                st.real = match (repr, w) {
                    (0, 9) => Real::Float32,
                    (0, 12) => Real::Float64,
                    (1, 32) => Real::Fixed64,
                    _ => Real::Fixed32,
                };
            }
            (1, 6) => st.index_bits = a.int(st.int_bits) as u8,
            (1, 7) => {
                st.colour_bits = a.int(st.int_bits) as u8;
                let max = ((1u64 << st.colour_bits.clamp(8, 32)) - 1) as u32;
                st.colour_max = [max; 3];
            }
            (1, 8) => st.colour_index_bits = a.int(st.int_bits) as u8,
            (1, 10) => {
                for k in 0..3 {
                    st.colour_min[k] = a.uint(st.colour_bits);
                }
                for k in 0..3 {
                    st.colour_max[k] = a.uint(st.colour_bits);
                }
            }
            (2, 2) => st.direct_colour = a.en() == 1,
            (2, 3) => st.line_mode = a.en(),
            (2, 5) => st.edge_mode = a.en(),
            (2, 6) => {
                let p1 = st.point(&mut a);
                let p2 = st.point(&mut a);
                dr.extent = [p1.0, p1.1, p2.0, p2.1];
                extent_set = true;
            }
            (2, 7) => dr.background = st.direct(&mut a),
            (3, 1) => st.vdc_int_bits = a.int(st.int_bits) as u8,
            (3, 2) => {
                let repr = a.en();
                let w = a.int(st.int_bits);
                st.vdc_real_kind = match (repr, w) {
                    (0, 9) => Real::Float32,
                    (0, 12) => Real::Float64,
                    (1, 32) => Real::Fixed64,
                    _ => Real::Fixed32,
                };
            }
            (4, 1) => {
                let pts = st.points(&mut a);
                let shape =
                    Shape { path: line_path(&pts), fill: None, stroke: Some(st.stroke()) };
                add(shape, &mut figure);
            }
            (4, 2) => {
                let pts = st.points(&mut a);
                let mut path = Vec::new();
                for pair in pts.chunks_exact(2) {
                    path.push(Seg::Move(pair[0]));
                    path.push(Seg::Line(pair[1]));
                }
                add(Shape { path, fill: None, stroke: Some(st.stroke()) }, &mut figure);
            }
            (4, 4) | (4, 5) => {
                let width = if id == 5 {
                    let w = st.vdc(&mut a).abs();
                    let _height = st.vdc(&mut a);
                    Some(w).filter(|w| *w > 0.0)
                } else {
                    None
                };
                let pos = st.point(&mut a);
                let fin = a.en();
                let text = a.string();
                let height = if st.char_height > 0.0 {
                    st.char_height
                } else {
                    (dr.extent[3] - dr.extent[1]).abs() / 100.0
                };
                open_text = (fin == 0).then_some(dr.items.len());
                dr.items.push(Item::Text(Text {
                    text,
                    pos,
                    height,
                    base: st.char_base,
                    up: st.char_up,
                    halign: st.halign,
                    valign: st.valign,
                    colour: st.text_colour.unwrap_or([0, 0, 0]),
                    width,
                }));
            }
            (4, 6) => {
                let fin = a.en();
                let more = a.string();
                if let Some(Item::Text(t)) = open_text.and_then(|k| dr.items.get_mut(k)) {
                    t.text.push_str(&more);
                }
                if fin == 1 {
                    open_text = None;
                }
            }
            (4, 7) => {
                let pts = st.points(&mut a);
                let mut path = line_path(&pts);
                path.push(Seg::Close);
                add(st.closed(path), &mut figure);
            }
            (4, 8) => {
                let mut path = Vec::new();
                let mut start = true;
                while a.left() >= 4 {
                    let p = st.point(&mut a);
                    let flag = a.en();
                    path.push(if start { Seg::Move(p) } else { Seg::Line(p) });
                    start = flag >= 2;
                    if start {
                        path.push(Seg::Close);
                    }
                }
                path.push(Seg::Close);
                add(st.closed(path), &mut figure);
            }
            (4, 11) => {
                let p = st.point(&mut a);
                let q = st.point(&mut a);
                let mut path = line_path(&[p, (q.0, p.1), q, (p.0, q.1)]);
                path.push(Seg::Close);
                add(st.closed(path), &mut figure);
            }
            (4, 12) => {
                let c = st.point(&mut a);
                let r = st.vdc(&mut a).abs();
                let mut path = arc_path(c, (r, 0.0), (0.0, r), 0.0, std::f32::consts::TAU);
                path.push(Seg::Close);
                add(st.closed(path), &mut figure);
            }
            (4, 13) | (4, 14) => {
                let p1 = st.point(&mut a);
                let p2 = st.point(&mut a);
                let p3 = st.point(&mut a);
                let path = match circle_through(p1, p2, p3) {
                    Some((c, r)) => {
                        let ang = |p: P| (p.1 - c.1).atan2(p.0 - c.0);
                        let (t1, t2, t3) = (ang(p1), ang(p2), ang(p3));
                        // Go the way that passes through the middle point.
                        let forward = sweep_between(t1, t3);
                        let sweep = if sweep_between(t1, t2) <= forward {
                            forward
                        } else {
                            forward - std::f32::consts::TAU
                        };
                        let path = arc_path(c, (r, 0.0), (0.0, r), t1, sweep);
                        if id == 14 {
                            let ct = a.en();
                            add(st.closed(close_arc(path, c, ct)), &mut figure);
                            continue;
                        }
                        path
                    }
                    None => line_path(&[p1, p2, p3]),
                };
                add(Shape { path, fill: None, stroke: Some(st.stroke()) }, &mut figure);
            }
            (4, 15) | (4, 16) | (4, 20) => {
                let c = st.point(&mut a);
                let d1 = st.point(&mut a);
                let d2 = st.point(&mut a);
                let r = st.vdc(&mut a).abs();
                let t1 = d1.1.atan2(d1.0);
                let t2 = d2.1.atan2(d2.0);
                let sweep = if id == 20 {
                    -sweep_between(t2, t1)
                } else {
                    sweep_between(t1, t2)
                };
                let path = arc_path(c, (r, 0.0), (0.0, r), t1, sweep);
                if id == 16 {
                    let ct = a.en();
                    add(st.closed(close_arc(path, c, ct)), &mut figure);
                } else {
                    add(Shape { path, fill: None, stroke: Some(st.stroke()) }, &mut figure);
                }
            }
            (4, 17..=19) => {
                let c = st.point(&mut a);
                let e1 = st.point(&mut a);
                let e2 = st.point(&mut a);
                let u = (e1.0 - c.0, e1.1 - c.1);
                let w = (e2.0 - c.0, e2.1 - c.1);
                if id == 17 {
                    let mut path = arc_path(c, u, w, 0.0, std::f32::consts::TAU);
                    path.push(Seg::Close);
                    add(st.closed(path), &mut figure);
                } else {
                    let d1 = st.point(&mut a);
                    let d2 = st.point(&mut a);
                    let t1 = param_of(u, w, d1);
                    let t2 = param_of(u, w, d2);
                    let path = arc_path(c, u, w, t1, sweep_between(t1, t2));
                    if id == 19 {
                        let ct = a.en();
                        add(st.closed(close_arc(path, c, ct)), &mut figure);
                    } else {
                        add(Shape { path, fill: None, stroke: Some(st.stroke()) }, &mut figure);
                    }
                }
            }
            (4, 26) => {
                let continuity = a.int(st.index_bits);
                let pts = st.points(&mut a);
                let mut path = Vec::new();
                if continuity == 2 && pts.len() >= 4 {
                    path.push(Seg::Move(pts[0]));
                    for c in pts[1..].chunks_exact(3) {
                        path.push(Seg::Cubic(c[0], c[1], c[2]));
                    }
                } else {
                    for c in pts.chunks_exact(4) {
                        if !matches!(path.last(), Some(Seg::Cubic(_, _, p)) if *p == c[0]) {
                            path.push(Seg::Move(c[0]));
                        }
                        path.push(Seg::Cubic(c[1], c[2], c[3]));
                    }
                }
                add(Shape { path, fill: None, stroke: Some(st.stroke()) }, &mut figure);
            }
            (5, 2) => st.line_type = a.int(st.index_bits) as u8,
            (5, 3) => st.line_width = st.width(&mut a, st.line_mode),
            (5, 4) => st.line_colour = Some(st.colour(&mut a)),
            (5, 14) => st.text_colour = Some(st.colour(&mut a)),
            (5, 15) => st.char_height = st.vdc(&mut a).abs(),
            (5, 16) => {
                st.char_up = st.point(&mut a);
                st.char_base = st.point(&mut a);
            }
            (5, 18) => {
                st.halign = a.en() as u8;
                st.valign = a.en() as u8;
            }
            (5, 22) => st.interior = a.en() as u8,
            (5, 23) => st.fill_colour = Some(st.colour(&mut a)),
            (5, 27) => st.edge_type = a.int(st.index_bits) as u8,
            (5, 28) => st.edge_width = st.width(&mut a, st.edge_mode),
            (5, 29) => st.edge_colour = Some(st.colour(&mut a)),
            (5, 30) => st.edge_visible = a.en() == 1,
            (5, 34) => {
                let start = a.uint(st.colour_index_bits) as usize;
                let size = (st.colour_bits as usize / 8).max(1) * 3;
                let n = a.left() / size;
                for k in 0..n.min(1024) {
                    let c = st.direct(&mut a);
                    if st.table.len() <= start + k {
                        st.table.resize(start + k + 1, [0, 0, 0]);
                    }
                    st.table[start + k] = c;
                }
            }
            _ => {}
        }
        if let Some(mut next) = defaults {
            // Read them next, ahead of the rest of the file.
            next.resize(next.len() + (next.len() & 1), 0);
            next.extend_from_slice(&data[i..]);
            data = std::borrow::Cow::Owned(next);
            i = 0;
        }
    }
    if !seen_begin {
        return Err("empty drawing".into());
    }
    if !extent_set && st.vdc_real {
        dr.extent = [0.0, 0.0, 1.0, 1.0];
    }
    Ok(dr)
}

// ---- Drawing the result ----

impl Drawing {
    /// Natural size in points, longest side 1000.
    pub fn size(&self) -> (f32, f32) {
        let w = (self.extent[2] - self.extent[0]).abs().max(1e-6);
        let h = (self.extent[3] - self.extent[1]).abs().max(1e-6);
        let k = 1000.0 / w.max(h);
        ((w * k).max(1.0), (h * k).max(1.0))
    }

    /// Returns a function that maps drawing coordinates to pixels for a picture `w` by `h`.
    fn mapper(&self, w: f32, h: f32) -> impl Fn(P) -> P + '_ {
        let [x1, y1, x2, y2] = self.extent;
        let dx = if x2 == x1 { 1.0 } else { x2 - x1 };
        let dy = if y2 == y1 { 1.0 } else { y2 - y1 };
        move |p: P| ((p.0 - x1) / dx * w, h - (p.1 - y1) / dy * h)
    }

    /// Texts with their position as fractions of the drawing (x0, y0, x1, y1).
    pub fn texts(&self, font: &FontArc) -> Vec<(String, [f32; 4])> {
        let (w, h) = self.size();
        let map = self.mapper(w, h);
        self.items
            .iter()
            .filter_map(|i| match i {
                Item::Text(t) => {
                    let g = layout(t, font);
                    let corners = [
                        g.point(0.0, 0.0),
                        g.point(g.advance, 0.0),
                        g.point(0.0, t.height),
                        g.point(g.advance, t.height),
                    ]
                    .map(&map);
                    let min = |f: fn(&P) -> f32| corners.iter().map(f).fold(f32::MAX, f32::min);
                    let max = |f: fn(&P) -> f32| corners.iter().map(f).fold(f32::MIN, f32::max);
                    Some((
                        t.text.trim().to_string(),
                        [min(|p| p.0) / w, min(|p| p.1) / h, max(|p| p.0) / w, max(|p| p.1) / h],
                    ))
                }
                _ => None,
            })
            .collect()
    }

    /// Draws the drawing into a bitmap of the given size, using `font` for text.
    pub fn render(&self, width: u32, height: u32, font: &FontArc) -> Option<Pixmap> {
        let mut pix = Pixmap::new(width.max(1), height.max(1))?;
        let b = self.background;
        pix.fill(Color::from_rgba8(b[0], b[1], b[2], 255));
        let (w, h) = (width as f32, height as f32);
        let map = self.mapper(w, h);
        let ex = (self.extent[2] - self.extent[0]).abs().max(1e-6);
        let ey = (self.extent[3] - self.extent[1]).abs().max(1e-6);
        let unit = w / ex;
        let nominal = ex.max(ey) / 1000.0 * unit;
        let paint = |c: Rgb| {
            let mut p = Paint::default();
            p.set_color_rgba8(c[0], c[1], c[2], 255);
            p.anti_alias = true;
            p
        };
        let build = |segs: &[Seg]| {
            let mut pb = PathBuilder::new();
            for s in segs {
                match *s {
                    Seg::Move(p) => {
                        let p = map(p);
                        pb.move_to(p.0, p.1);
                    }
                    Seg::Line(p) => {
                        let p = map(p);
                        pb.line_to(p.0, p.1);
                    }
                    Seg::Cubic(a, b, c) => {
                        let (a, b, c) = (map(a), map(b), map(c));
                        pb.cubic_to(a.0, a.1, b.0, b.1, c.0, c.1);
                    }
                    Seg::Close => pb.close(),
                }
            }
            pb.finish()
        };
        for item in &self.items {
            match item {
                Item::Shape(s) => {
                    let Some(path) = build(&s.path) else { continue };
                    if let Some(c) = s.fill {
                        pix.fill_path(
                            &path,
                            &paint(c),
                            FillRule::EvenOdd,
                            Transform::identity(),
                            None,
                        );
                    }
                    if let Some((c, lw, dash)) = s.stroke {
                        // Negative widths are multiples of the nominal width.
                        let px = if lw < 0.0 { -lw * nominal } else { lw * unit };
                        let px = px.max(0.9);
                        let mut stroke = Stroke {
                            width: px,
                            line_cap: LineCap::Round,
                            line_join: LineJoin::Round,
                            ..Default::default()
                        };
                        let k = (px * 2.0).max(nominal * 3.0);
                        let pattern: &[f32] = match dash {
                            2 => &[4.0, 2.0],
                            3 => &[1.0, 1.5],
                            4 => &[4.0, 1.5, 1.0, 1.5],
                            5 => &[4.0, 1.5, 1.0, 1.5, 1.0, 1.5],
                            _ => &[],
                        };
                        if !pattern.is_empty() {
                            stroke.line_cap = LineCap::Butt;
                            stroke.dash =
                                StrokeDash::new(pattern.iter().map(|v| v * k).collect(), 0.0);
                        }
                        pix.stroke_path(&path, &paint(c), &stroke, Transform::identity(), None);
                    }
                }
                Item::Text(t) => draw_text(&mut pix, t, font, &map, paint(t.colour)),
            }
        }
        Some(pix)
    }
}

/// Where a piece of text sits: its origin, baseline and up directions.
struct TextLayout {
    origin: P,
    base: P,
    up: P,
    /// drawing units per font unit, horizontal and vertical
    sx: f32,
    sy: f32,
    advance: f32,
}

impl TextLayout {
    /// Drawing coordinates of a point `along` the baseline and `above` it.
    fn point(&self, along: f32, above: f32) -> P {
        (
            self.origin.0 + self.base.0 * along + self.up.0 * above,
            self.origin.1 + self.base.1 * along + self.up.1 * above,
        )
    }
}

/// A unit-length copy of a direction, or `fallback` if it has no length.
fn unit_vec(v: P, fallback: P) -> P {
    let n = (v.0 * v.0 + v.1 * v.1).sqrt();
    if n < 1e-9 {
        fallback
    } else {
        (v.0 / n, v.1 / n)
    }
}

/// Works out where text sits for its size, alignment and direction.
fn layout(t: &Text, font: &FontArc) -> TextLayout {
    let upem = font.units_per_em().unwrap_or(1000.0);
    // CGM character height is the height of a capital letter.
    let cap = upem * 0.716;
    let sy = t.height / cap;
    let units: f32 = t.text.chars().map(|c| font.h_advance_unscaled(font.glyph_id(c))).sum();
    let mut sx = sy;
    if let Some(w) = t.width {
        if units > 0.0 && units * sx > w {
            sx = w / units;
        }
    }
    let advance = units * sx;
    let base = unit_vec(t.base, (1.0, 0.0));
    let up = unit_vec(t.up, (0.0, 1.0));
    let dx = match t.halign {
        2 => -advance / 2.0,
        3 => -advance,
        _ => 0.0,
    };
    let dy = match t.valign {
        1 | 2 => -t.height,
        3 => -t.height / 2.0,
        5 => t.height * 0.25,
        _ => 0.0,
    };
    TextLayout {
        origin: (t.pos.0 + base.0 * dx + up.0 * dy, t.pos.1 + base.1 * dx + up.1 * dy),
        base,
        up,
        sx,
        sy,
        advance,
    }
}

/// Draws text by filling the letter outlines of the font.
fn draw_text(pix: &mut Pixmap, t: &Text, font: &FontArc, map: &impl Fn(P) -> P, paint: Paint) {
    let g = layout(t, font);
    let mut pen = 0.0;
    let mut pb = PathBuilder::new();
    for c in t.text.chars() {
        let id = font.glyph_id(c);
        if let Some(outline) = font.outline(id) {
            let to = |p: ab_glyph::Point| map(g.point(pen + p.x * g.sx, p.y * g.sy));
            let mut last: Option<ab_glyph::Point> = None;
            for curve in outline.curves {
                let (start, end) = match curve {
                    OutlineCurve::Line(a, b) => (a, b),
                    OutlineCurve::Quad(a, _, b) => (a, b),
                    OutlineCurve::Cubic(a, _, _, b) => (a, b),
                };
                if last != Some(start) {
                    let s = to(start);
                    pb.move_to(s.0, s.1);
                }
                match curve {
                    OutlineCurve::Line(_, b) => {
                        let b = to(b);
                        pb.line_to(b.0, b.1);
                    }
                    OutlineCurve::Quad(_, q, b) => {
                        let (q, b) = (to(q), to(b));
                        pb.quad_to(q.0, q.1, b.0, b.1);
                    }
                    OutlineCurve::Cubic(_, p, q, b) => {
                        let (p, q, b) = (to(p), to(q), to(b));
                        pb.cubic_to(p.0, p.1, q.0, q.1, b.0, b.1);
                    }
                }
                last = Some(end);
            }
        }
        pen += font.h_advance_unscaled(id) * g.sx;
    }
    if let Some(path) = pb.finish() {
        pix.fill_path(&path, &paint, FillRule::Winding, Transform::identity(), None);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn element(class: u16, id: u16, args: &[u8]) -> Vec<u8> {
        let mut out = ((class << 12) | (id << 5) | args.len() as u16).to_be_bytes().to_vec();
        out.extend_from_slice(args);
        out.resize(out.len() + (args.len() & 1), 0);
        out
    }

    #[test]
    fn a_number_format_given_as_a_new_default_is_used() {
        let corners = [0.0f32, 0.0, 6.0, 4.0].map(f32::to_be_bytes).concat();
        // Coordinates are reals, and the new default makes them floating point.
        let format = element(3, 2, &[0, 0, 0, 9, 0, 23]);
        let data = [
            element(0, 1, &[0]),
            element(1, 3, &[0, 1]),
            element(1, 12, &format),
            element(2, 6, &corners),
            element(4, 1, &corners),
        ]
        .concat();
        let drawing = parse(&data).unwrap();
        assert_eq!(drawing.extent, [0.0, 0.0, 6.0, 4.0]);
        assert_eq!(drawing.items.len(), 1);
    }
}
