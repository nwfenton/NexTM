//! Windows Metafile (WMF) reader and renderer, covering the records that line
//! art and block diagrams in technical manuals use: lines, polygons, boxes,
//! ellipses and arcs, text, and pictures carried inside the file.

use ab_glyph::{Font, FontArc, OutlineCurve};
use resvg::tiny_skia::{
    Color, FillRule, FilterQuality, LineCap, LineJoin, Paint, Path, PathBuilder, Pixmap,
    PixmapPaint, Rect, Stroke, StrokeDash, Transform,
};

// ---- Windows metafiles (WMF) ----

/// A point.
type P = (f32, f32);
/// A colour as red, green and blue bytes.
type Rgb = [u8; 3];

/// A read WMF file: the bytes, where records start, and the size and placement of the picture.
pub struct Wmf {
    bytes: Vec<u8>,
    /// Where the first record starts.
    first: usize,
    /// The picture's own size, in the file's units.
    size: (f32, f32),
    /// The window the drawing starts with: its corner and its extent.
    org: P,
    ext: P,
}

/// Reads a little-endian 16-bit number at a byte position, if the data reaches that far.
fn u16_at(b: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_le_bytes([*b.get(at)?, *b.get(at + 1)?]))
}

/// Reads a signed 16-bit number.
fn i16_at(b: &[u8], at: usize) -> Option<i16> {
    u16_at(b, at).map(|v| v as i16)
}

/// Reads a 32-bit number.
fn u32_at(b: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes([*b.get(at)?, *b.get(at + 1)?, *b.get(at + 2)?, *b.get(at + 3)?]))
}

/// A parameter of a record, counted in 16-bit words from its start.
fn w(p: &[u8], i: usize) -> f32 {
    i16_at(p, i * 2).unwrap_or(0) as f32
}

/// Reads a colour (red, green, blue) from a record.
fn colour(p: &[u8], at: usize) -> Rgb {
    [
        p.get(at).copied().unwrap_or(0),
        p.get(at + 1).copied().unwrap_or(0),
        p.get(at + 2).copied().unwrap_or(0),
    ]
}

/// Each record: its size in 16-bit words (counting the header), its function
/// and its parameters.
fn records(b: &[u8], from: usize) -> impl Iterator<Item = (u16, &[u8])> {
    let mut at = from;
    std::iter::from_fn(move || {
        let words = u32_at(b, at)? as usize;
        let size = words.checked_mul(2)?;
        if size < 6 || at.checked_add(size)? > b.len() {
            return None;
        }
        let func = u16_at(b, at + 4)?;
        let body = &b[at + 6..at + size];
        at += size;
        (func != 0).then_some((func, body))
    })
}

/// Reads a WMF file, with or without the usual placeable header, checking it is a metafile.
pub fn parse(bytes: &[u8]) -> Result<Wmf, String> {
    let (start, frame) = if u32_at(bytes, 0) == Some(0x9AC6_CDD7) {
        let f = (
            i16_at(bytes, 6).unwrap_or(0) as f32,
            i16_at(bytes, 8).unwrap_or(0) as f32,
            i16_at(bytes, 10).unwrap_or(0) as f32,
            i16_at(bytes, 12).unwrap_or(0) as f32,
        );
        (22, Some(f))
    } else {
        (0, None)
    };
    // The ordinary header: type 1 or 2, then its own length, 9 words.
    let kind = u16_at(bytes, start).unwrap_or(0);
    if !(kind == 1 || kind == 2) || u16_at(bytes, start + 2) != Some(9) {
        return Err("not a Windows metafile".into());
    }
    let first = start + 18;
    let (mut org, mut ext) = (None, None);
    let mut count = 0usize;
    for (func, p) in records(bytes, first) {
        count += 1;
        match func {
            0x020B if org.is_none() => org = Some((w(p, 1), w(p, 0))),
            0x020C if ext.is_none() => ext = Some((w(p, 1), w(p, 0))),
            _ => {}
        }
    }
    if count == 0 {
        return Err("no drawing in the metafile".into());
    }
    let frame_org = frame.map(|f| (f.0.min(f.2), f.1.min(f.3)));
    let frame_ext = frame.map(|f| ((f.2 - f.0).abs(), (f.3 - f.1).abs())).filter(|e| e.0 >= 1.0 && e.1 >= 1.0);
    let ext = ext.filter(|e| e.0 != 0.0 && e.1 != 0.0);
    // The window the drawing sets for itself wins; the frame fills in what it leaves out.
    let (org, ext) = match (frame_ext, ext) {
        (_, Some(e)) => (org.unwrap_or(frame_org.unwrap_or((0.0, 0.0))), e),
        (Some(fe), None) => (frame_org.unwrap_or((0.0, 0.0)), fe),
        (None, None) => return Err("the metafile does not say how big it is".into()),
    };
    let size = frame_ext.unwrap_or((ext.0.abs(), ext.1.abs()));
    Ok(Wmf { bytes: bytes.to_vec(), first, size, org, ext })
}

/// A pen as the metafile defines it: colour, width and line style.
#[derive(Clone)]
struct Pen {
    colour: Rgb,
    width: f32,
    /// 0 solid, 1 dash, 2 dot, 3 dash-dot, 4 dash-dot-dot, 5 none
    style: u16,
}

/// A font as the metafile defines it: size and angle.
#[derive(Clone)]
struct Font1 {
    height: f32,
    escapement: f32,
}

/// An object in the metafile's object table (pen, brush, font ...).
#[derive(Clone)]
enum Obj {
    Pen(Pen),
    /// None for a brush that paints nothing.
    Brush(Option<Rgb>),
    Font(Font1),
    Other,
}

/// The drawing state while records are played: window mapping, pen, brush, font, colours.
#[derive(Clone)]
struct Dc {
    org: P,
    ext: P,
    pen: Pen,
    brush: Option<Rgb>,
    font: Font1,
    text: Rgb,
    align: u16,
    /// Fill with the winding rule rather than alternate.
    winding: bool,
    at: P,
}

/// A solid anti-aliased paint of one colour.
fn paint(c: Rgb) -> Paint<'static> {
    let mut p = Paint::default();
    p.set_color_rgba8(c[0], c[1], c[2], 255);
    p.anti_alias = true;
    p
}

/// The rectangle between two corner points, never empty.
fn rect(a: P, b: P) -> Option<Rect> {
    let (l, t) = (a.0.min(b.0), a.1.min(b.1));
    Rect::from_ltrb(l, t, a.0.max(b.0).max(l + 0.01), a.1.max(b.1).max(t + 0.01))
}

/// A bitmap carried in the file, as a picture.
fn dib(data: &[u8]) -> Option<image::RgbaImage> {
    let header = u32_at(data, 0)? as usize;
    if !(12..=124).contains(&header) || data.len() < header {
        return None;
    }
    let bits = if header == 12 { u16_at(data, 10)? } else { u16_at(data, 14)? };
    let compression = if header >= 20 { u32_at(data, 16)? } else { 0 };
    let used = if header >= 36 { u32_at(data, 32)? as usize } else { 0 };
    let entry = if header == 12 { 3 } else { 4 };
    let colours = if bits <= 8 { if used > 0 { used } else { 1 << bits } } else { used };
    let masks = if compression == 3 && header == 40 { 12 } else { 0 };
    let offset = 14 + header + masks + colours * entry;
    let mut file = Vec::with_capacity(14 + data.len());
    file.extend_from_slice(b"BM");
    file.extend_from_slice(&((14 + data.len()) as u32).to_le_bytes());
    file.extend_from_slice(&[0; 4]);
    file.extend_from_slice(&(offset as u32).to_le_bytes());
    file.extend_from_slice(data);
    image::load_from_memory_with_format(&file, image::ImageFormat::Bmp).ok().map(|i| i.to_rgba8())
}

impl Wmf {
    /// The picture's natural size.
    pub fn size(&self) -> (f32, f32) {
        (self.size.0.max(1.0), self.size.1.max(1.0))
    }

    /// Plays the records into a bitmap of the given size, using `font` for text.
    pub fn render(&self, width: u32, height: u32, font: &FontArc) -> Option<Pixmap> {
        let mut pix = Pixmap::new(width.max(1), height.max(1))?;
        pix.fill(Color::WHITE);
        let (pw, ph) = (width as f32, height as f32);
        let mut dc = Dc {
            org: self.org,
            ext: self.ext,
            pen: Pen { colour: [0, 0, 0], width: 1.0, style: 0 },
            brush: Some([255, 255, 255]),
            font: Font1 { height: -12.0, escapement: 0.0 },
            text: [0, 0, 0],
            align: 0,
            winding: false,
            at: (0.0, 0.0),
        };
        let mut objects: Vec<Option<Obj>> = Vec::new();
        let mut saved: Vec<Dc> = Vec::new();
        let fixed = |e: f32| if e == 0.0 { 1.0 } else { e };
        let map = |dc: &Dc, x: f32, y: f32| -> P {
            ((x - dc.org.0) * pw / fixed(dc.ext.0), (y - dc.org.1) * ph / fixed(dc.ext.1))
        };
        let scale = |dc: &Dc| -> P { ((pw / fixed(dc.ext.0)).abs(), (ph / fixed(dc.ext.1)).abs()) };
        let add = |objects: &mut Vec<Option<Obj>>, o: Obj| {
            match objects.iter().position(Option::is_none) {
                Some(i) => objects[i] = Some(o),
                None => objects.push(Some(o)),
            }
        };
        let draw = |pix: &mut Pixmap, dc: &Dc, path: Option<Path>, fillable: bool| {
            draw_shape(pix, dc, scale(dc), path, fillable)
        };
        for (func, p) in records(&self.bytes, self.first) {
            match func {
                0x001E => saved.push(dc.clone()),
                0x0127 => {
                    let n = i16_at(p, 0).unwrap_or(-1);
                    let keep = if n < 0 { saved.len().saturating_sub((-n) as usize) } else { n.max(1) as usize - 1 };
                    if keep < saved.len() {
                        dc = saved[keep].clone();
                        saved.truncate(keep);
                    }
                }
                0x020B => dc.org = (w(p, 1), w(p, 0)),
                0x020C => {
                    let e = (w(p, 1), w(p, 0));
                    if e.0 != 0.0 && e.1 != 0.0 {
                        dc.ext = e;
                    }
                }
                0x0209 => dc.text = colour(p, 0),
                0x012E => dc.align = u16_at(p, 0).unwrap_or(0),
                0x0106 => dc.winding = u16_at(p, 0) == Some(2),
                0x02FA => {
                    let style = u16_at(p, 0).unwrap_or(0) & 0xFF;
                    let width = w(p, 1);
                    add(&mut objects, Obj::Pen(Pen { colour: colour(p, 6), width, style }));
                }
                0x02FC => {
                    let style = u16_at(p, 0).unwrap_or(0);
                    let brush = match style {
                        0 => Some(colour(p, 2)),
                        _ => None,
                    };
                    add(&mut objects, Obj::Brush(brush));
                }
                0x02FB => {
                    let font = Font1 { height: w(p, 0), escapement: w(p, 2) };
                    add(&mut objects, Obj::Font(font));
                }
                0x00F7 | 0x06FF | 0x01F9 | 0x0142 => add(&mut objects, Obj::Other),
                0x012D => {
                    let i = u16_at(p, 0).unwrap_or(0) as usize;
                    match objects.get(i).cloned().flatten() {
                        Some(Obj::Pen(pen)) => dc.pen = pen,
                        Some(Obj::Brush(b)) => dc.brush = b,
                        Some(Obj::Font(f)) => dc.font = f,
                        _ => {}
                    }
                }
                0x01F0 => {
                    let i = u16_at(p, 0).unwrap_or(0) as usize;
                    if let Some(slot) = objects.get_mut(i) {
                        *slot = None;
                    }
                }
                0x0214 => dc.at = (w(p, 1), w(p, 0)),
                0x0213 => {
                    let to = (w(p, 1), w(p, 0));
                    let (a, b) = (map(&dc, dc.at.0, dc.at.1), map(&dc, to.0, to.1));
                    let mut pb = PathBuilder::new();
                    pb.move_to(a.0, a.1);
                    pb.line_to(b.0, b.1);
                    draw(&mut pix, &dc, pb.finish(), false);
                    dc.at = to;
                }
                0x0324 | 0x0325 => {
                    let n = u16_at(p, 0).unwrap_or(0) as usize;
                    let mut pb = PathBuilder::new();
                    for i in 0..n.min(p.len() / 4) {
                        let q = map(&dc, w(p, 1 + i * 2), w(p, 2 + i * 2));
                        if i == 0 {
                            pb.move_to(q.0, q.1);
                        } else {
                            pb.line_to(q.0, q.1);
                        }
                    }
                    if func == 0x0324 {
                        pb.close();
                    }
                    draw(&mut pix, &dc, pb.finish(), func == 0x0324);
                }
                0x0538 => {
                    let polys = u16_at(p, 0).unwrap_or(0) as usize;
                    let mut pb = PathBuilder::new();
                    let mut index = 1 + polys;
                    for k in 0..polys.min(p.len() / 2) {
                        let n = u16_at(p, 2 + k * 2).unwrap_or(0) as usize;
                        for i in 0..n {
                            if (index + 2) * 2 > p.len() {
                                break;
                            }
                            let q = map(&dc, w(p, index), w(p, index + 1));
                            index += 2;
                            if i == 0 {
                                pb.move_to(q.0, q.1);
                            } else {
                                pb.line_to(q.0, q.1);
                            }
                        }
                        pb.close();
                    }
                    draw(&mut pix, &dc, pb.finish(), true);
                }
                0x041B | 0x0418 | 0x061C => {
                    // Bottom, right, top, left come last-to-first.
                    let o = if func == 0x061C { 2 } else { 0 };
                    let a = map(&dc, w(p, o + 3), w(p, o + 2));
                    let b = map(&dc, w(p, o + 1), w(p, o));
                    let Some(r) = rect(a, b) else { continue };
                    let path = match func {
                        0x0418 => PathBuilder::from_oval(r),
                        0x041B => Some(PathBuilder::from_rect(r)),
                        _ => {
                            let s = scale(&dc);
                            let (rx, ry) = (
                                (w(p, 1) * s.0 / 2.0).abs().min(r.width() / 2.0),
                                (w(p, 0) * s.1 / 2.0).abs().min(r.height() / 2.0),
                            );
                            let mut pb = PathBuilder::new();
                            pb.move_to(r.left() + rx, r.top());
                            pb.line_to(r.right() - rx, r.top());
                            pb.quad_to(r.right(), r.top(), r.right(), r.top() + ry);
                            pb.line_to(r.right(), r.bottom() - ry);
                            pb.quad_to(r.right(), r.bottom(), r.right() - rx, r.bottom());
                            pb.line_to(r.left() + rx, r.bottom());
                            pb.quad_to(r.left(), r.bottom(), r.left(), r.bottom() - ry);
                            pb.line_to(r.left(), r.top() + ry);
                            pb.quad_to(r.left(), r.top(), r.left() + rx, r.top());
                            pb.close();
                            pb.finish()
                        }
                    };
                    draw(&mut pix, &dc, path, true);
                }
                0x0817 | 0x081A | 0x0830 => {
                    let (ye, xe, ys, xs) = (w(p, 0), w(p, 1), w(p, 2), w(p, 3));
                    let (bottom, right, top, left) = (w(p, 4), w(p, 5), w(p, 6), w(p, 7));
                    let (cx, cy) = ((left + right) / 2.0, (top + bottom) / 2.0);
                    let (rx, ry) = (((right - left) / 2.0).abs().max(0.01), ((bottom - top) / 2.0).abs().max(0.01));
                    let mut a0 = ((ys - cy) / ry).atan2((xs - cx) / rx);
                    let a1 = ((ye - cy) / ry).atan2((xe - cx) / rx);
                    // Arcs run counter-clockwise as seen on the screen.
                    let mut end = a1;
                    if end >= a0 {
                        end -= std::f32::consts::TAU;
                    }
                    if (xs, ys) == (xe, ye) {
                        a0 = 0.0;
                        end = -std::f32::consts::TAU;
                    }
                    let mut pb = PathBuilder::new();
                    let steps = 72;
                    if func == 0x081A {
                        let c = map(&dc, cx, cy);
                        pb.move_to(c.0, c.1);
                    }
                    for i in 0..=steps {
                        let a = a0 + (end - a0) * i as f32 / steps as f32;
                        let q = map(&dc, cx + rx * a.cos(), cy + ry * a.sin());
                        if i == 0 && func != 0x081A {
                            pb.move_to(q.0, q.1);
                        } else {
                            pb.line_to(q.0, q.1);
                        }
                    }
                    if func != 0x0817 {
                        pb.close();
                    }
                    draw(&mut pix, &dc, pb.finish(), func != 0x0817);
                }
                0x0521 | 0x0A32 => {
                    let (text, x, y) = if func == 0x0521 {
                        let n = u16_at(p, 0).unwrap_or(0) as usize;
                        let text = p.get(2..2 + n.min(p.len().saturating_sub(2))).unwrap_or(&[]);
                        let at = 2 + n + n % 2;
                        (text, w(p, at / 2 + 1), w(p, at / 2))
                    } else {
                        let n = u16_at(p, 4).unwrap_or(0) as usize;
                        let options = u16_at(p, 6).unwrap_or(0);
                        let from = if options & 6 != 0 { 16 } else { 8 };
                        (p.get(from..from + n.min(p.len().saturating_sub(from))).unwrap_or(&[]), w(p, 1), w(p, 0))
                    };
                    let text: String = text.iter().map(|&b| b as char).collect();
                    let at = if dc.align & 1 != 0 { dc.at } else { (x, y) };
                    let at = map(&dc, at.0, at.1);
                    let s = scale(&dc);
                    draw_text(&mut pix, font, &text, at, &dc, s.1);
                }
                0x0F43 => {
                    // StretchDIBits: rop (2 words), usage, source then destination, the bitmap.
                    let (sh, sw, sy, sx) = (w(p, 3), w(p, 4), w(p, 5), w(p, 6));
                    let (dh, dw, dy, dx) = (w(p, 7), w(p, 8), w(p, 9), w(p, 10));
                    if let Some(img) = p.get(22..).and_then(dib) {
                        place_image(&mut pix, &dc, &img, (sx, sy, sw, sh), (dx, dy, dw, dh), &map);
                    }
                }
                0x0B41 => {
                    // DibStretchBlt: rop (2 words), then source and destination, then the bitmap.
                    let (sh, sw, sy, sx) = (w(p, 2), w(p, 3), w(p, 4), w(p, 5));
                    let (dh, dw, dy, dx) = (w(p, 6), w(p, 7), w(p, 8), w(p, 9));
                    if let Some(img) = p.get(20..).and_then(dib) {
                        place_image(&mut pix, &dc, &img, (sx, sy, sw, sh), (dx, dy, dw, dh), &map);
                    }
                }
                _ => {}
            }
        }
        Some(pix)
    }
}

/// Fill and outline a finished shape the way the current pen and brush say.
fn draw_shape(pix: &mut Pixmap, dc: &Dc, s: P, path: Option<Path>, fillable: bool) {
    let Some(path) = path else { return };
    if let (true, Some(c)) = (fillable, dc.brush) {
        let rule = if dc.winding { FillRule::Winding } else { FillRule::EvenOdd };
        pix.fill_path(&path, &paint(c), rule, Transform::identity(), None);
    }
    if dc.pen.style != 5 {
        let px = (dc.pen.width * (s.0 + s.1) / 2.0).max(1.0);
        let mut stroke = Stroke {
            width: px,
            line_cap: LineCap::Round,
            line_join: LineJoin::Round,
            ..Default::default()
        };
        let pattern: &[f32] = match dc.pen.style {
            1 => &[7.0, 3.0],
            2 => &[1.0, 2.0],
            3 => &[7.0, 2.0, 1.0, 2.0],
            4 => &[7.0, 2.0, 1.0, 2.0, 1.0, 2.0],
            _ => &[],
        };
        if !pattern.is_empty() {
            stroke.line_cap = LineCap::Butt;
            stroke.dash = StrokeDash::new(pattern.iter().map(|v| v * px.max(1.5)).collect(), 0.0);
        }
        pix.stroke_path(&path, &paint(dc.pen.colour), &stroke, Transform::identity(), None);
    }
}

// ---- Enhanced Metafiles ----------------------------------------------------

/// A read EMF file (the newer 32-bit metafile): its bytes, size and placement.
pub struct Emf {
    bytes: Vec<u8>,
    size: (f32, f32),
    org: P,
    ext: P,
}

/// Reads a signed 32-bit number.
fn i32_at(b: &[u8], at: usize) -> Option<i32> {
    u32_at(b, at).map(|v| v as i32)
}

/// A 32-bit number as a float, for coordinates.
fn f(b: &[u8], at: usize) -> f32 {
    i32_at(b, at).unwrap_or(0) as f32
}

/// Each record: its type and the whole record (type and size included).
fn emf_records(b: &[u8]) -> impl Iterator<Item = (u32, &[u8])> {
    let mut at = 0usize;
    std::iter::from_fn(move || {
        let kind = u32_at(b, at)?;
        let size = u32_at(b, at + 4)? as usize;
        if size < 8 || size % 4 != 0 || at.checked_add(size)? > b.len() {
            return None;
        }
        let rec = &b[at..at + size];
        at += size;
        (kind != 14).then_some((kind, rec))
    })
}

/// Reads an EMF file, checking its signature.
pub fn parse_emf(bytes: &[u8]) -> Result<Emf, String> {
    if u32_at(bytes, 0) != Some(1) || bytes.get(40..44) != Some(b" EMF") {
        return Err("not an enhanced metafile".into());
    }
    let (l, t, r, b) = (f(bytes, 8), f(bytes, 12), f(bytes, 16), f(bytes, 20));
    let (fl, ft, fr, fb) = (f(bytes, 24), f(bytes, 28), f(bytes, 32), f(bytes, 36));
    let device = ((r - l + 1.0).max(0.0), (b - t + 1.0).max(0.0));
    // The bounds are in device units; the frame (in hundredths of a millimetre) is the fallback.
    let (org, size) = if device.0 > 1.0 && device.1 > 1.0 {
        ((l, t), device)
    } else {
        ((fl, ft), ((fr - fl).abs(), (fb - ft).abs()))
    };
    if size.0 < 1.0 || size.1 < 1.0 {
        return Err("the metafile does not say how big it is".into());
    }
    let (mut win_org, mut win_ext) = (None, None);
    for (kind, rec) in emf_records(bytes) {
        match kind {
            9 if win_ext.is_none() => win_ext = Some((f(rec, 8), f(rec, 12))),
            10 if win_org.is_none() => win_org = Some((f(rec, 8), f(rec, 12))),
            _ => {}
        }
    }
    let ext = win_ext.filter(|e| e.0 != 0.0 && e.1 != 0.0).unwrap_or(size);
    let org = win_org.unwrap_or(org);
    Ok(Emf { bytes: bytes.to_vec(), size, org, ext })
}

impl Emf {
    /// The picture's natural size.
    pub fn size(&self) -> (f32, f32) {
        (self.size.0.max(1.0), self.size.1.max(1.0))
    }

    /// Plays the records into a bitmap of the given size.
    pub fn render(&self, width: u32, height: u32, font: &FontArc) -> Option<Pixmap> {
        let mut pix = Pixmap::new(width.max(1), height.max(1))?;
        pix.fill(Color::WHITE);
        let (pw, ph) = (width as f32, height as f32);
        let mut dc = Dc {
            org: self.org,
            ext: self.ext,
            pen: Pen { colour: [0, 0, 0], width: 1.0, style: 0 },
            brush: Some([255, 255, 255]),
            font: Font1 { height: -12.0, escapement: 0.0 },
            text: [0, 0, 0],
            align: 0,
            winding: false,
            at: (0.0, 0.0),
        };
        let mut objects: Vec<Option<Obj>> = Vec::new();
        let mut saved: Vec<Dc> = Vec::new();
        let fixed = |e: f32| if e == 0.0 { 1.0 } else { e };
        let map = |dc: &Dc, x: f32, y: f32| -> P {
            ((x - dc.org.0) * pw / fixed(dc.ext.0), (y - dc.org.1) * ph / fixed(dc.ext.1))
        };
        let scale = |dc: &Dc| -> P { ((pw / fixed(dc.ext.0)).abs(), (ph / fixed(dc.ext.1)).abs()) };
        let put = |objects: &mut Vec<Option<Obj>>, at: usize, o: Obj| {
            if at < 4096 {
                if objects.len() <= at {
                    objects.resize(at + 1, None);
                }
                objects[at] = Some(o);
            }
        };
        for (kind, r) in emf_records(&self.bytes) {
            match kind {
                33 => saved.push(dc.clone()),
                34 => {
                    let n = i32_at(r, 8).unwrap_or(-1);
                    let keep = if n < 0 { saved.len().saturating_sub((-n) as usize) } else { (n as usize).max(1) - 1 };
                    if keep < saved.len() {
                        dc = saved[keep].clone();
                        saved.truncate(keep);
                    }
                }
                9 => {
                    let e = (f(r, 8), f(r, 12));
                    if e.0 != 0.0 && e.1 != 0.0 {
                        dc.ext = e;
                    }
                }
                10 => dc.org = (f(r, 8), f(r, 12)),
                19 => dc.winding = u32_at(r, 8) == Some(2),
                22 => dc.align = u32_at(r, 8).unwrap_or(0) as u16,
                24 => dc.text = colour(r, 8),
                38 => {
                    let at = u32_at(r, 8).unwrap_or(0) as usize;
                    let style = (u32_at(r, 12).unwrap_or(0) & 0xFF) as u16;
                    put(&mut objects, at, Obj::Pen(Pen { colour: colour(r, 24), width: f(r, 16), style }));
                }
                95 => {
                    let at = u32_at(r, 8).unwrap_or(0) as usize;
                    let style = (u32_at(r, 28).unwrap_or(0) & 0xFF) as u16;
                    put(&mut objects, at, Obj::Pen(Pen { colour: colour(r, 40), width: f(r, 32), style }));
                }
                39 => {
                    let at = u32_at(r, 8).unwrap_or(0) as usize;
                    let brush = (u32_at(r, 12) == Some(0)).then(|| colour(r, 16));
                    put(&mut objects, at, Obj::Brush(brush));
                }
                82 => {
                    let at = u32_at(r, 8).unwrap_or(0) as usize;
                    put(&mut objects, at, Obj::Font(Font1 { height: f(r, 12), escapement: f(r, 20) }));
                }
                37 => {
                    let i = u32_at(r, 8).unwrap_or(0);
                    if i & 0x8000_0000 != 0 {
                        // The stock objects.
                        match i & 0x7FFF_FFFF {
                            0 => dc.brush = Some([255, 255, 255]),
                            1 => dc.brush = Some([192, 192, 192]),
                            2 => dc.brush = Some([128, 128, 128]),
                            3 => dc.brush = Some([64, 64, 64]),
                            4 => dc.brush = Some([0, 0, 0]),
                            5 => dc.brush = None,
                            6 => dc.pen = Pen { colour: [255, 255, 255], width: 1.0, style: 0 },
                            7 => dc.pen = Pen { colour: [0, 0, 0], width: 1.0, style: 0 },
                            8 => dc.pen.style = 5,
                            _ => {}
                        }
                    } else {
                        match objects.get(i as usize).cloned().flatten() {
                            Some(Obj::Pen(p)) => dc.pen = p,
                            Some(Obj::Brush(b)) => dc.brush = b,
                            Some(Obj::Font(x)) => dc.font = x,
                            _ => {}
                        }
                    }
                }
                40 => {
                    let i = u32_at(r, 8).unwrap_or(0) as usize;
                    if let Some(slot) = objects.get_mut(i) {
                        *slot = None;
                    }
                }
                27 => dc.at = (f(r, 8), f(r, 12)),
                54 => {
                    let to = (f(r, 8), f(r, 12));
                    let (a, b) = (map(&dc, dc.at.0, dc.at.1), map(&dc, to.0, to.1));
                    let mut pb = PathBuilder::new();
                    pb.move_to(a.0, a.1);
                    pb.line_to(b.0, b.1);
                    draw_shape(&mut pix, &dc, scale(&dc), pb.finish(), false);
                    dc.at = to;
                }
                3 | 4 | 86 | 87 => {
                    let n = u32_at(r, 24).unwrap_or(0) as usize;
                    let wide = kind == 3 || kind == 4;
                    let step = if wide { 8 } else { 4 };
                    let mut pb = PathBuilder::new();
                    for i in 0..n.min(r.len().saturating_sub(28) / step) {
                        let at = 28 + i * step;
                        let (x, y) = if wide {
                            (f(r, at), f(r, at + 4))
                        } else {
                            (i16_at(r, at).unwrap_or(0) as f32, i16_at(r, at + 2).unwrap_or(0) as f32)
                        };
                        let q = map(&dc, x, y);
                        if i == 0 {
                            pb.move_to(q.0, q.1);
                        } else {
                            pb.line_to(q.0, q.1);
                        }
                    }
                    let closed = kind == 3 || kind == 86;
                    if closed {
                        pb.close();
                    }
                    draw_shape(&mut pix, &dc, scale(&dc), pb.finish(), closed);
                }
                91 | 8 => {
                    // PolyPolygon16 (and the 32-bit one): counts, then every point.
                    let polys = u32_at(r, 24).unwrap_or(0) as usize;
                    let wide = kind == 8;
                    let step = if wide { 8 } else { 4 };
                    let mut at = 32 + polys.min(4096) * 4;
                    let mut pb = PathBuilder::new();
                    for k in 0..polys.min(4096) {
                        let n = u32_at(r, 32 + k * 4).unwrap_or(0) as usize;
                        for i in 0..n {
                            if at + step > r.len() {
                                break;
                            }
                            let (x, y) = if wide {
                                (f(r, at), f(r, at + 4))
                            } else {
                                (i16_at(r, at).unwrap_or(0) as f32, i16_at(r, at + 2).unwrap_or(0) as f32)
                            };
                            at += step;
                            let q = map(&dc, x, y);
                            if i == 0 {
                                pb.move_to(q.0, q.1);
                            } else {
                                pb.line_to(q.0, q.1);
                            }
                        }
                        pb.close();
                    }
                    draw_shape(&mut pix, &dc, scale(&dc), pb.finish(), true);
                }
                42 | 43 | 44 => {
                    let a = map(&dc, f(r, 8), f(r, 12));
                    let b = map(&dc, f(r, 16), f(r, 20));
                    let Some(rc) = rect(a, b) else { continue };
                    let path = match kind {
                        42 => PathBuilder::from_oval(rc),
                        43 => Some(PathBuilder::from_rect(rc)),
                        _ => {
                            let s = scale(&dc);
                            let (rx, ry) = (
                                (f(r, 24) * s.0 / 2.0).abs().min(rc.width() / 2.0),
                                (f(r, 28) * s.1 / 2.0).abs().min(rc.height() / 2.0),
                            );
                            let mut pb = PathBuilder::new();
                            pb.move_to(rc.left() + rx, rc.top());
                            pb.line_to(rc.right() - rx, rc.top());
                            pb.quad_to(rc.right(), rc.top(), rc.right(), rc.top() + ry);
                            pb.line_to(rc.right(), rc.bottom() - ry);
                            pb.quad_to(rc.right(), rc.bottom(), rc.right() - rx, rc.bottom());
                            pb.line_to(rc.left() + rx, rc.bottom());
                            pb.quad_to(rc.left(), rc.bottom(), rc.left(), rc.bottom() - ry);
                            pb.line_to(rc.left(), rc.top() + ry);
                            pb.quad_to(rc.left(), rc.top(), rc.left() + rx, rc.top());
                            pb.close();
                            pb.finish()
                        }
                    };
                    draw_shape(&mut pix, &dc, scale(&dc), path, true);
                }
                84 => {
                    let (x, y) = (f(r, 36), f(r, 40));
                    let n = u32_at(r, 44).unwrap_or(0) as usize;
                    let from = u32_at(r, 48).unwrap_or(0) as usize;
                    let units: Vec<u16> = (0..n.min(r.len() / 2))
                        .filter_map(|i| u16_at(r, from + i * 2))
                        .collect();
                    let text = String::from_utf16_lossy(&units);
                    let at = if dc.align & 1 != 0 { dc.at } else { (x, y) };
                    let at = map(&dc, at.0, at.1);
                    draw_text(&mut pix, font, &text, at, &dc, scale(&dc).1);
                }
                81 => {
                    let (dx, dy) = (f(r, 24), f(r, 28));
                    let (sx, sy, sw, sh) = (f(r, 32), f(r, 36), f(r, 40), f(r, 44));
                    let (dw, dh) = (f(r, 72), f(r, 76));
                    let (bmi, cb) = (u32_at(r, 48).unwrap_or(0) as usize, u32_at(r, 52).unwrap_or(0) as usize);
                    let (bits, cbits) = (u32_at(r, 56).unwrap_or(0) as usize, u32_at(r, 60).unwrap_or(0) as usize);
                    let mut data = r.get(bmi..bmi.saturating_add(cb)).unwrap_or(&[]).to_vec();
                    data.extend_from_slice(r.get(bits..bits.saturating_add(cbits)).unwrap_or(&[]));
                    if let Some(img) = dib(&data) {
                        place_image(&mut pix, &dc, &img, (sx, sy, sw, sh), (dx, dy, dw, dh), &map);
                    }
                }
                _ => {}
            }
        }
        Some(pix)
    }
}

/// Put a bitmap of the file where the drawing says. `from` and `to` are
/// (x, y, width, height); the bitmap's rows run bottom to top in the file.
fn place_image(
    pix: &mut Pixmap,
    dc: &Dc,
    img: &image::RgbaImage,
    from: (f32, f32, f32, f32),
    to: (f32, f32, f32, f32),
    map: &impl Fn(&Dc, f32, f32) -> P,
) {
    let (iw, ih) = (img.width() as f32, img.height() as f32);
    let whole = from.2.abs() >= iw - 0.5 && from.3.abs() >= ih - 0.5;
    let part;
    let img = if whole || from.2 <= 0.0 || from.3 <= 0.0 {
        img
    } else {
        let y = (ih - from.1 - from.3).max(0.0) as u32;
        part = image::imageops::crop_imm(img, from.0.max(0.0) as u32, y, from.2 as u32, from.3 as u32).to_image();
        &part
    };
    if img.width() == 0 || img.height() == 0 {
        return;
    }
    let Some(mut src) = Pixmap::new(img.width(), img.height()) else { return };
    for (d, s) in src.data_mut().chunks_exact_mut(4).zip(img.as_raw().chunks_exact(4)) {
        d.copy_from_slice(&[s[0], s[1], s[2], 255]);
    }
    let a = map(dc, to.0, to.1);
    let b = map(dc, to.0 + to.2, to.1 + to.3);
    let (sx, sy) = ((b.0 - a.0) / img.width() as f32, (b.1 - a.1) / img.height() as f32);
    let paint = PixmapPaint { quality: FilterQuality::Bilinear, ..Default::default() };
    pix.draw_pixmap(0, 0, src.as_ref(), &paint, Transform::from_row(sx, 0.0, 0.0, sy, a.0, a.1), None);
}

/// Draws text at a point with the current font, size and angle.
fn draw_text(pix: &mut Pixmap, font: &FontArc, text: &str, at: P, dc: &Dc, sy: f32) {
    if text.trim().is_empty() {
        return;
    }
    let upem = font.units_per_em().unwrap_or(1000.0);
    let (asc, desc) = (font.ascent_unscaled(), font.descent_unscaled());
    let h = dc.font.height;
    // A negative height is the letters' own size; a positive one is the line's.
    let em = if h < 0.0 { -h * sy } else if h > 0.0 { h * sy * upem / (asc - desc).max(1.0) } else { 12.0 * sy };
    let k = em / upem;
    let width: f32 = text.chars().map(|c| font.h_advance_unscaled(font.glyph_id(c))).sum::<f32>() * k;
    let across = match dc.align & 6 {
        6 => -width / 2.0,
        2 => -width,
        _ => 0.0,
    };
    let down = match dc.align & 24 {
        24 => 0.0,
        8 => desc * k,
        _ => asc * k,
    };
    let angle = -dc.font.escapement / 10.0 * std::f32::consts::PI / 180.0;
    let (sin, cos) = angle.sin_cos();
    let place = |x: f32, y: f32| -> P {
        let (lx, ly) = (x + across, y + down);
        (at.0 + lx * cos - ly * sin, at.1 + lx * sin + ly * cos)
    };
    let mut pb = PathBuilder::new();
    let mut pen = 0.0;
    for c in text.chars() {
        let id = font.glyph_id(c);
        if let Some(outline) = font.outline(id) {
            let to = |p: ab_glyph::Point| place(pen + p.x * k, -p.y * k);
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
        pen += font.h_advance_unscaled(id) * k;
    }
    if let Some(path) = pb.finish() {
        pix.fill_path(&path, &paint(dc.text), FillRule::Winding, Transform::identity(), None);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A one-record-at-a-time metafile builder.
    fn file(frame: [i16; 4], records: &[(u16, Vec<i16>)]) -> Vec<u8> {
        let mut out = Vec::new();
        out.extend_from_slice(&0x9AC6_CDD7u32.to_le_bytes());
        out.extend_from_slice(&[0, 0]);
        for v in frame {
            out.extend_from_slice(&v.to_le_bytes());
        }
        out.extend_from_slice(&[0xA0, 0x05, 0, 0, 0, 0, 0, 0]);
        out.extend_from_slice(&[1, 0, 9, 0, 0, 3, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
        for (func, params) in records {
            out.extend_from_slice(&((3 + params.len()) as u32).to_le_bytes());
            out.extend_from_slice(&func.to_le_bytes());
            for p in params {
                out.extend_from_slice(&p.to_le_bytes());
            }
        }
        out.extend_from_slice(&[3, 0, 0, 0, 0, 0]);
        out
    }

    fn pixel(p: &Pixmap, x: u32, y: u32) -> [u8; 3] {
        let d = p.pixel(x, y).unwrap();
        [d.red(), d.green(), d.blue()]
    }

    #[test]
    fn a_filled_box_is_drawn_where_the_file_puts_it() {
        let bytes = file(
            [0, 0, 100, 50],
            &[
                (0x020B, vec![0, 0]),
                (0x020C, vec![50, 100]),
                // A solid red brush, selected as object 0.
                (0x02FC, vec![0, 0x00FF, 0x0000, 0]),
                (0x012D, vec![0]),
                // Rectangle: bottom, right, top, left.
                (0x041B, vec![40, 60, 10, 20]),
            ],
        );
        let wmf = parse(&bytes).expect("reads");
        assert_eq!(wmf.size(), (100.0, 50.0));
        let font = FontArc::try_from_slice(epaint_default_fonts::UBUNTU_LIGHT).unwrap();
        let pix = wmf.render(200, 100, &font).unwrap();
        assert_eq!(pixel(&pix, 80, 50), [255, 0, 0], "inside the box");
        assert_eq!(pixel(&pix, 10, 10), [255, 255, 255], "outside the box");
    }

    #[test]
    fn lines_and_text_are_drawn_and_junk_is_refused() {
        let text: Vec<i16> = vec![2, i16::from_le_bytes([b'A', b'B']), 5, 5];
        let bytes = file(
            [0, 0, 100, 50],
            &[(0x020B, vec![0, 0]), (0x020C, vec![50, 100]), (0x0214, vec![5, 5]), (0x0213, vec![5, 95]), (0x0521, text)],
        );
        let wmf = parse(&bytes).expect("reads");
        let font = FontArc::try_from_slice(epaint_default_fonts::UBUNTU_LIGHT).unwrap();
        let pix = wmf.render(200, 100, &font).unwrap();
        assert!(pix.data().chunks_exact(4).any(|p| p[0] < 128), "nothing dark was drawn");
        assert!(parse(b"not a metafile at all, just words").is_err());
    }
}
