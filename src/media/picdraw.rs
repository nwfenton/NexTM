//! A `.pic` file written as XML: a picture with numbers and arrows laid over
//! it. It is drawn as one picture, the numbers and arrows where the file puts
//! them.

use ab_glyph::{Font, FontArc, OutlineCurve};
use resvg::tiny_skia::{
    Color, FillRule, FilterQuality, LineCap, LineJoin, Paint, PathBuilder, Pixmap, PixmapPaint,
    Stroke, Transform,
};

use super::Picture;

/// A point.
type P = (f32, f32);

/// What a `.pic` drawing puts over its base picture: a number or an arrow.
pub enum Item {
    Text(String, [f32; 4]),
    /// From, to, and whether an arrow head sits at the start.
    Line([f32; 4], bool),
}

/// A `.pic` drawing: its size, the base picture and the items laid over it.
pub struct PicDrawing {
    size: (f32, f32),
    /// The picture under everything, and where it goes.
    base: Option<(Box<Picture>, [f32; 4])>,
    items: Vec<Item>,
}

/// Reads a `window` attribute (four numbers) as left, top, right, bottom.
fn window(e: &crate::xml::Elem) -> Option<[f32; 4]> {
    let v: Vec<f32> = e.attr("window")?.split_whitespace().filter_map(|n| n.parse().ok()).collect();
    (v.len() == 4).then(|| [v[0], v[1], v[2], v[3]])
}

/// Read the file; `picture` fetches the picture a primitive names.
pub fn parse(
    root: &crate::xml::Elem,
    picture: &dyn Fn(&str) -> Result<Picture, String>,
) -> Result<PicDrawing, String> {
    let win = window(root);
    let mut base = None;
    let mut items = Vec::new();
    for e in root.elements().filter(|e| e.name == "grphprim") {
        let kind = e.attr("type").unwrap_or("");
        let Some(w) = window(e) else { continue };
        match kind {
            "text" => items.push(Item::Text(e.text().trim().to_string(), w)),
            "line" => items.push(Item::Line(w, e.attr("arrow").is_some_and(|a| a == "p1"))),
            "rectangle" | "ellipse" => {}
            // Small buttons the original lays over a drawing are not the drawing.
            _ if e.attr("hot") == Some("yes") => {}
            _ => {
                let text = e.text();
                let text = text.trim();
                let name = if text.is_empty() { e.attr("name").unwrap_or("") } else { text };
                if base.is_none() && !name.is_empty() {
                    base = Some((Box::new(picture(name)?), w));
                }
            }
        }
    }
    let win = win
        .or_else(|| base.as_ref().map(|b| b.1))
        .ok_or("this drawing has nothing to show")?;
    let size = ((win[2] - win[0]).abs().max(1.0), (win[3] - win[1]).abs().max(1.0));
    let origin = (win[0].min(win[2]), win[1].min(win[3]));
    let shift = |r: [f32; 4]| [r[0] - origin.0, r[1] - origin.1, r[2] - origin.0, r[3] - origin.1];
    let base = base.map(|(p, r)| (p, shift(r)));
    let items = items
        .into_iter()
        .map(|i| match i {
            Item::Text(t, r) => Item::Text(t, shift(r)),
            Item::Line(r, a) => Item::Line(shift(r), a),
        })
        .collect();
    Ok(PicDrawing { size, base, items })
}

impl PicDrawing {
    /// The drawing's natural size.
    pub fn size(&self) -> (f32, f32) {
        self.size
    }

    /// Draws the base picture, then the numbers and arrows over it, scaled to the bitmap.
    pub fn render(&self, width: u32, height: u32, font: &FontArc) -> Option<Pixmap> {
        let mut pix = Pixmap::new(width.max(1), height.max(1))?;
        pix.fill(Color::WHITE);
        let (kx, ky) = (width as f32 / self.size.0, height as f32 / self.size.1);
        let k = (kx + ky) / 2.0;
        if let Some((picture, r)) = &self.base {
            let (x0, y0) = (r[0].min(r[2]) * kx, r[1].min(r[3]) * ky);
            let (w, h) = ((r[2] - r[0]).abs() * kx, (r[3] - r[1]).abs() * ky);
            if let Some(img) = picture.render((w.round() as u32).max(8), 0) {
                if let Some(mut src) = Pixmap::new(img.width(), img.height()) {
                    for (d, s) in src.data_mut().chunks_exact_mut(4).zip(img.as_raw().chunks_exact(4)) {
                        d.copy_from_slice(&[s[0], s[1], s[2], 255]);
                    }
                    let t = Transform::from_row(w / img.width() as f32, 0.0, 0.0, h / img.height() as f32, x0, y0);
                    let paint = PixmapPaint { quality: FilterQuality::Bilinear, ..Default::default() };
                    pix.draw_pixmap(0, 0, src.as_ref(), &paint, t, None);
                }
            }
        }
        let ink = |c: [u8; 3]| {
            let mut p = Paint::default();
            p.set_color_rgba8(c[0], c[1], c[2], 255);
            p.anti_alias = true;
            p
        };
        for item in &self.items {
            match item {
                Item::Line(r, arrow) => {
                    let (a, b) = ((r[0] * kx, r[1] * ky), (r[2] * kx, r[3] * ky));
                    let mut pb = PathBuilder::new();
                    pb.move_to(a.0, a.1);
                    pb.line_to(b.0, b.1);
                    let Some(line) = pb.finish() else { continue };
                    let round = |w: f32| Stroke { width: w, line_cap: LineCap::Round, line_join: LineJoin::Round, ..Default::default() };
                    // A pale edge first, so the line shows on dark parts.
                    pix.stroke_path(&line, &ink([255, 255, 255]), &round((3.0 * k).max(3.0)), Transform::identity(), None);
                    pix.stroke_path(&line, &ink([0, 0, 0]), &round((1.2 * k).max(1.2)), Transform::identity(), None);
                    if *arrow {
                        let (dx, dy) = (a.0 - b.0, a.1 - b.1);
                        let len = (dx * dx + dy * dy).sqrt().max(0.001);
                        let (ux, uy) = (dx / len, dy / len);
                        let head = (9.0 * k).max(7.0);
                        let (nx, ny) = (-uy * head * 0.35, ux * head * 0.35);
                        let base = (a.0 - ux * head, a.1 - uy * head);
                        let mut pb = PathBuilder::new();
                        pb.move_to(a.0, a.1);
                        pb.line_to(base.0 + nx, base.1 + ny);
                        pb.line_to(base.0 - nx, base.1 - ny);
                        pb.close();
                        if let Some(tri) = pb.finish() {
                            pix.fill_path(&tri, &ink([0, 0, 0]), FillRule::Winding, Transform::identity(), None);
                        }
                    }
                }
                Item::Text(text, r) => {
                    let (x0, x1) = ((r[0].min(r[2])) * kx, (r[0].max(r[2])) * kx);
                    let (y0, y1) = ((r[1].min(r[3])) * ky, (r[1].max(r[3])) * ky);
                    draw_text(&mut pix, font, text, (x0 + x1) / 2.0, (y0 + y1) / 2.0, (y1 - y0) * 0.8, ink([0, 0, 0]));
                }
            }
        }
        Some(pix)
    }
}

/// `text` centred on (cx, cy), the capital letters about `em` pixels tall.
fn draw_text(pix: &mut Pixmap, font: &FontArc, text: &str, cx: f32, cy: f32, em: f32, paint: Paint) {
    if text.is_empty() {
        return;
    }
    let upem = font.units_per_em().unwrap_or(1000.0);
    let k = em / upem;
    let width: f32 = text.chars().map(|c| font.h_advance_unscaled(font.glyph_id(c))).sum::<f32>() * k;
    let (asc, desc) = (font.ascent_unscaled() * k, font.descent_unscaled() * k);
    let base: P = (cx - width / 2.0, cy + (asc + desc) / 2.0);
    let mut pb = PathBuilder::new();
    let mut pen = 0.0;
    for c in text.chars() {
        let id = font.glyph_id(c);
        if let Some(outline) = font.outline(id) {
            let to = |p: ab_glyph::Point| (base.0 + pen + p.x * k, base.1 - p.y * k);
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
        pix.fill_path(&path, &paint, FillRule::Winding, Transform::identity(), None);
    }
}
