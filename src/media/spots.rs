//! The clickable areas a drawing file carries, and the callout numbers in a
//! drawing that a page can make clickable (see MECHANICS.md).

use crate::xml::{self, Elem};

/// A clickable area of a drawing: its id, its corners, and the links or callouts it carries.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Spot {
    pub id: String,
    /// Corners, as fractions of the picture's width and height.
    pub points: Vec<[f32; 2]>,
    /// A named part of the drawing: unseen until something points to it.
    pub region: bool,
    /// Where a click goes: (what to call it, link as written). Empty for a
    /// place that is only pointed to; several make a menu.
    pub links: Vec<(String, String)>,
}

impl Spot {
    /// The box around the corners: left, top, right, bottom.
    pub fn bounds(&self) -> [f32; 4] {
        self.points.iter().fold([f32::MAX, f32::MAX, f32::MIN, f32::MIN], |b, p| {
            [b[0].min(p[0]), b[1].min(p[1]), b[2].max(p[0]), b[3].max(p[1])]
        })
    }

    /// True if the point (as fractions of the picture) lies inside the area.
    pub fn contains(&self, at: [f32; 2]) -> bool {
        let mut inside = false;
        let mut last = match self.points.last() {
            Some(p) => *p,
            None => return false,
        };
        for &p in &self.points {
            if (p[1] > at[1]) != (last[1] > at[1])
                && at[0] < (last[0] - p[0]) * (at[1] - p[1]) / (last[1] - p[1]) + p[0]
            {
                inside = !inside;
            }
            last = p;
        }
        inside
    }
}

/// Reads a list of numbers separated by spaces or commas.
fn numbers(text: &str) -> Vec<f32> {
    text.split([' ', ',', '\n', '\r', '\t']).filter_map(|n| n.parse().ok()).collect()
}

/// The areas of an SVG drawing.
pub fn read(bytes: &[u8]) -> Vec<Spot> {
    // Most drawings have none, and need not be taken apart to find that out.
    let text = xml::decode(bytes);
    if !text.contains("iads_") {
        return Vec::new();
    }
    let doc = xml::parse(&text, &|_| None);
    let view = doc.root.attr("viewBox").map(numbers).unwrap_or_default();
    let view = match view[..] {
        [x, y, w, h] => [x, y, w, h],
        _ => {
            let side = |k: &str| {
                doc.root.attr(k).and_then(|v| v.trim_end_matches("px").parse::<f32>().ok())
            };
            [0.0, 0.0, side("width").unwrap_or(0.0), side("height").unwrap_or(0.0)]
        }
    };
    let mut out = Vec::new();
    if view[2] > 0.0 && view[3] > 0.0 {
        walk(&doc.root, view, &[], &mut out);
    }
    out
}

/// Walks an SVG's elements looking for clickable regions and the links round them.
fn walk(e: &Elem, view: [f32; 4], links: &[(String, String)], out: &mut Vec<Spot>) {
    for c in e.elements() {
        let class = c.attr("class").unwrap_or("");
        let region = class.split_whitespace().any(|k| k == "iads_region");
        if region || class.split_whitespace().any(|k| k == "iads_hotspot") {
            let raw = match c.name.as_str() {
                "rect" => {
                    let n = |k: &str| c.attr(k).and_then(|v| v.parse::<f32>().ok()).unwrap_or(0.0);
                    let (x, y, w, h) = (n("x"), n("y"), n("width"), n("height"));
                    vec![x, y, x + w, y, x + w, y + h, x, y + h]
                }
                _ => c.attr("points").map(numbers).unwrap_or_default(),
            };
            let points: Vec<[f32; 2]> = raw
                .chunks_exact(2)
                .map(|p| [(p[0] - view[0]) / view[2], (p[1] - view[1]) / view[3]])
                .collect();
            if points.len() >= 3 {
                let id = c.attr("id").unwrap_or("").to_string();
                out.push(Spot { id, points, region, links: links.to_vec() });
            }
        }
        if c.name == "a" {
            walk(c, view, &links_of(c), out);
        } else {
            walk(c, view, links, out);
        }
    }
}

/// Where an `<a>` leads: its own address, or the choices of its menu.
fn links_of(a: &Elem) -> Vec<(String, String)> {
    let href = |e: &Elem| {
        e.attr("href").or_else(|| e.attr("xlink:href")).filter(|h| !h.is_empty()).map(str::to_string)
    };
    if let Some(h) = href(a) {
        return vec![(String::new(), h)];
    }
    a.elements()
        .filter(|c| c.name.ends_with("menu-item"))
        .filter_map(|c| Some((c.text().trim().to_string(), href(c)?)))
        .collect()
}

/// Whether the words in a drawing are this callout number, alone or in a list
/// such as "4, 5, 6".
pub fn is_callout(word: &str, label: &str) -> bool {
    let label = trim_zeros(label);
    !label.is_empty() && word.split(',').map(str::trim).any(|w| trim_zeros(w) == label)
}

/// Item numbers are written "01" in some lists and "1" on the drawing.
pub fn trim_zeros(label: &str) -> &str {
    label.trim().trim_start_matches('0')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn click_areas_are_read_with_where_they_lead() {
        let svg = br##"<svg viewBox="0 0 200 100" xmlns="http://www.w3.org/2000/svg">
<image width="200" height="100" href="a.png"/>
<a href="..\wp\p1.xml#s2"><polygon class="iads_hotspot" points="20,10 60,10 60,30 20,30" id="7"/></a>
<a><polygon class="iads_region" points="100,50 200,50 200,100 100,100" id="B2"/></a></svg>"##;
        let spots = read(svg);
        assert_eq!(spots.len(), 2);
        assert_eq!(spots[0].links, [(String::new(), "..\\wp\\p1.xml#s2".to_string())]);
        assert_eq!(spots[0].bounds(), [0.1, 0.1, 0.3, 0.3]);
        assert!(spots[0].contains([0.2, 0.2]) && !spots[0].contains([0.4, 0.2]));
        assert!(spots[1].region && spots[1].links.is_empty() && spots[1].id == "B2");
    }

    #[test]
    fn callout_numbers_match_alone_or_in_a_list() {
        assert!(is_callout("5", "05"));
        assert!(is_callout("4, 5, 6", "5"));
        assert!(!is_callout("15", "5"));
        assert!(!is_callout("5 PIN", "5"));
    }
}
