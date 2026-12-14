//! Pictures, drawings, PDFs and video from a manual.

/// CGM vector drawings (the usual format of manual line art).
pub mod cgm;
/// The clickable areas a drawing carries.
pub mod spots;
/// `.pic` drawings: a base picture with numbers and arrows laid over it.
pub mod picdraw;
/// Video files, played inside the program.
pub mod video;
/// Windows metafiles (WMF and EMF).
pub mod wmf;

use std::sync::OnceLock;

use ab_glyph::FontArc;
use image::RgbaImage;
use resvg::{tiny_skia, usvg};

use crate::package;

// ---- Picture kinds ----

/// A loaded picture that can be drawn at any size.
pub enum Picture {
    Cgm(cgm::Drawing),
    Svg(Box<usvg::Tree>),
    Raster(RgbaImage),
    Wmf(Box<wmf::Wmf>),
    Emf(Box<wmf::Emf>),
    /// A picture with numbers and arrows laid over it.
    Pic(Box<picdraw::PicDrawing>),
}

// ---- Fonts for text inside drawings ----

/// Where a system's own sans-serif fonts live (regular, bold).
pub fn system_font_paths() -> [&'static [&'static str]; 2] {
    [
        &[
            "C:/Windows/Fonts/arial.ttf",
            "/usr/share/fonts/truetype/liberation/LiberationSans-Regular.ttf",
            "/usr/share/fonts/liberation-sans/LiberationSans-Regular.ttf",
            "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
            "/system/fonts/Roboto-Regular.ttf",
            "/system/fonts/RobotoStatic-Regular.ttf",
            "/system/fonts/NotoSans-Regular.ttf",
            "/system/fonts/DroidSans.ttf",
        ],
        &[
            "C:/Windows/Fonts/arialbd.ttf",
            "/usr/share/fonts/truetype/liberation/LiberationSans-Bold.ttf",
            "/usr/share/fonts/liberation-sans/LiberationSans-Bold.ttf",
            "/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf",
            "/system/fonts/Roboto-Bold.ttf",
            "/system/fonts/RobotoStatic-Bold.ttf",
            "/system/fonts/NotoSans-Bold.ttf",
            "/system/fonts/DroidSans-Bold.ttf",
        ],
    ]
}

/// The folders Android keeps its fonts in.
const ANDROID_FONT_DIRS: [&str; 3] = ["/system/fonts", "/product/fonts", "/system/product/fonts"];

/// The bytes of the system's sans-serif font (`bold` or regular) if one can be read
/// and understood, else `None`. The listed names are tried first. On Android, whose
/// font names differ from one maker to the next, the font folders are then searched
/// for any Roboto or Noto Sans file of the right weight.
pub fn system_font(bold: bool) -> Option<Vec<u8>> {
    let usable = |bytes: Vec<u8>| FontArc::try_from_vec(bytes.clone()).ok().map(|_| bytes);
    for path in system_font_paths()[usize::from(bold)] {
        if let Some(bytes) = std::fs::read(path).ok().and_then(usable) {
            return Some(bytes);
        }
    }
    if cfg!(target_os = "android") {
        for family in ["roboto", "notosans-", "notosans["] {
            for dir in ANDROID_FONT_DIRS {
                let Ok(entries) = std::fs::read_dir(dir) else { continue };
                let mut names: Vec<_> = entries.flatten().map(|e| e.path()).collect();
                names.sort();
                for path in names {
                    let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("").to_lowercase();
                    let right_weight = if bold {
                        name.contains("bold") && !name.contains("semi") && !name.contains("extra")
                    } else {
                        name.contains("regular") || name.contains("[")
                    };
                    if name.starts_with(family)
                        && name.ends_with(".ttf")
                        && right_weight
                        && !name.contains("italic")
                        && !name.contains("condensed")
                        && !name.contains("mono")
                    {
                        if let Some(bytes) = std::fs::read(&path).ok().and_then(usable) {
                            return Some(bytes);
                        }
                    }
                }
            }
        }
    }
    None
}

/// The font drawings use for their text: the first system font that loads, else a built-in one.
fn drawing_font() -> &'static FontArc {
    static FONT: OnceLock<FontArc> = OnceLock::new();
    FONT.get_or_init(|| {
        system_font(false)
            .and_then(|b| FontArc::try_from_vec(b).ok())
            .unwrap_or_else(|| FontArc::try_from_slice(epaint_default_fonts::UBUNTU_LIGHT).expect("built-in font"))
    })
}

/// Makes sure the generic names a drawing's text may ask for (serif, sans-serif,
/// monospace) lead to a font that is really there. A drawing asks for Arial or
/// Times New Roman; where the system has neither, text would otherwise be left out.
fn name_generic_families(db: &mut usvg::fontdb::Database) {
    use usvg::fontdb::{Family, Query};
    let has = |db: &usvg::fontdb::Database, family: Family| {
        db.query(&Query { families: &[family], ..Default::default() }).is_some()
    };
    let present = |db: &usvg::fontdb::Database, name: &str| has(db, Family::Name(name));
    let best = ["Arial", "Roboto", "Liberation Sans", "DejaVu Sans", "Noto Sans", "Droid Sans", "Ubuntu"]
        .into_iter()
        .find(|n| present(db, n));
    let Some(best) = best else { return };
    if !has(db, Family::SansSerif) {
        db.set_sans_serif_family(best);
    }
    if !has(db, Family::Serif) {
        db.set_serif_family(best);
    }
    if !has(db, Family::Monospace) {
        db.set_monospace_family(best);
    }
}

// ---- Loading pictures ----

/// `linked` fetches a picture that the drawing points to instead of holding.
fn parse_svg(
    bytes: &[u8],
    linked: &(dyn Fn(&str) -> Option<Vec<u8>> + Send + Sync),
) -> Result<usvg::Tree, String> {
    static FONTS: OnceLock<usvg::FontdbResolver> = OnceLock::new();
    let font = FONTS.get_or_init(|| {
        usvg::FontdbResolver::new(|| {
            let mut db = usvg::fontdb::Database::new();
            db.load_system_fonts();
            // fontdb does not look in Android's font folders by itself.
            if cfg!(target_os = "android") {
                for dir in ANDROID_FONT_DIRS {
                    db.load_fonts_dir(dir);
                }
            }
            db.load_font_data(epaint_default_fonts::UBUNTU_LIGHT.to_vec());
            name_generic_families(&mut db);
            db
        })
    });
    // The default would read any file on the computer the drawing names;
    // only files that came in the same package are allowed here.
    let image_href_resolver = usvg::ImageHrefResolver {
        resolve_string: Box::new(move |href, _, _| {
            let data = linked(href)?;
            match data.as_slice() {
                [0x89, b'P', b'N', b'G', ..] => Some(usvg::ImageKind::PNG(data.into())),
                [0xff, 0xd8, ..] => Some(usvg::ImageKind::JPEG(data.into())),
                [b'G', b'I', b'F', b'8', ..] => Some(usvg::ImageKind::GIF(data.into())),
                _ => None,
            }
        }),
        ..Default::default()
    };
    let options = usvg::Options { font_family: "Arial".into(), ..Default::default() };
    let resolvers = usvg::Resolvers { image_href: image_href_resolver, font };
    // A drawing saved in an older text encoding is turned into UTF-8 first.
    let converted;
    let bytes = if std::str::from_utf8(bytes).is_ok() || bytes.starts_with(&[0x1f, 0x8b]) {
        bytes
    } else {
        converted = crate::xml::decode(bytes).into_bytes();
        &converted
    };
    usvg::Tree::from_data(bytes, &options, &resolvers).map_err(|e| e.to_string())
}

/// The file name of the picture, when a drawing file shows nothing else.
/// Some drawing files only wrap another picture; this finds the wrapped picture's file name.
fn wrapped_picture(bytes: &[u8]) -> Option<String> {
    fn only_a_picture(e: &crate::xml::Elem, href: &mut Option<String>) -> bool {
        e.elements().all(|c| match c.name.as_str() {
            "image" => {
                let to = c.attr("href").or_else(|| c.attr("xlink:href"));
                let first = href.is_none();
                *href = to.filter(|t| !t.starts_with("data:")).map(str::to_string);
                first && href.is_some()
            }
            // Click areas and the web page parts that go with them.
            "a" => c.elements().all(|p| p.attr("class").is_some_and(|k| k.starts_with("iads_"))),
            "script" | "foreignObject" | "link" | "metadata" | "title" | "desc" | "style" => true,
            _ => false,
        })
    }
    let doc = crate::xml::parse(&crate::xml::decode(bytes), &|_| None);
    let mut href = None;
    only_a_picture(&doc.root, &mut href).then_some(href).flatten()
}

/// True if the file name is a picture type the program can draw.
pub fn is_picture(path: &str) -> bool {
    matches!(
        package::extension(path).as_str(),
        "cgm" | "svg" | "png" | "jpg" | "jpeg" | "gif" | "bmp" | "tif" | "tiff" | "ico" | "g4"
            | "cal" | "cals" | "mil" | "pcx" | "pic" | "wmf" | "emf"
    )
}

/// True if the file name is a video type.
pub fn is_video(path: &str) -> bool {
    matches!(package::extension(path).as_str(), "mp4" | "m4v" | "mov")
}

/// Load one picture of a package, with whatever other files it points to.
pub fn load_entry(pkg: &package::Package, entry: usize) -> Result<Picture, String> {
    let listed = pkg.entries.get(entry).ok_or("This picture is not in the package.")?;
    let path = &listed.path;
    // The size the manual lists is only a hint: whatever the file holds is tried.
    let bytes = pkg
        .read_partial(entry)
        .map_err(|_| "This picture could not be read from the manual file.".to_string())?;
    load(path, &bytes, &|href| pkg.read(pkg.resolve(path, href)?).ok())
        .map_err(|_| describe_failure(path))
}

/// What the reader is told when a picture cannot be shown.
pub fn describe_failure(path: &str) -> String {
    let kind = package::extension(path).to_uppercase();
    format!("NexTM could not draw this {kind} picture.")
}

/// A `.pic` file stands in for a drawing: either a short settings file or an
/// XML file, naming the picture it shows over. The picture is what is drawn.
fn pic(
    bytes: &[u8],
    linked: &(dyn Fn(&str) -> Option<Vec<u8>> + Send + Sync),
) -> Result<Picture, String> {
    let text = crate::xml::decode(bytes);
    if !text.trim_start().starts_with("PIC") {
        let doc = crate::xml::parse(&text, &|_| None);
        let fetch = |name: &str| -> Result<Picture, String> {
            let data = linked(name).ok_or("the picture this drawing shows is not in the manual")?;
            load(name, &data, &|_| None)
        };
        return picdraw::parse(&doc.root, &fetch).map(|d| Picture::Pic(Box::new(d)));
    }
    let mut inside = false;
    let mut name = None;
    for line in text.lines().map(str::trim) {
        if line.starts_with('[') {
            inside = line.eq_ignore_ascii_case("[Image]");
        } else if let (true, Some((key, value))) = (inside, line.split_once('=')) {
            if key.trim().eq_ignore_ascii_case("file") {
                name = Some(value.trim().to_string());
                break;
            }
        }
    }
    let name = name.ok_or("this drawing does not name its picture")?;
    let data = linked(&name).ok_or("the picture this drawing shows is not in the manual")?;
    load(&name, &data, &|_| None)
}

/// A PNG that stops early still has its top part: show that, with white below.
fn partial_png(bytes: &[u8]) -> Option<RgbaImage> {
    let mut decoder = png::Decoder::new(std::io::Cursor::new(bytes));
    decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = decoder.read_info().ok()?;
    let (w, h) = (reader.info().width, reader.info().height);
    if w == 0 || h == 0 || w > 20000 || h > 20000 || !fits(w, h) {
        return None;
    }
    let mut img = RgbaImage::from_pixel(w, h, image::Rgba([255, 255, 255, 255]));
    let (colour, _) = reader.output_color_type();
    let mut y = 0;
    while y < h {
        let Ok(Some(row)) = reader.next_row() else { break };
        let data = row.data();
        for x in 0..w as usize {
            let px = match colour {
                png::ColorType::Grayscale => data.get(x).map(|&g| [g, g, g, 255]),
                png::ColorType::GrayscaleAlpha => {
                    data.get(x * 2..x * 2 + 2).map(|p| [p[0], p[0], p[0], p[1]])
                }
                png::ColorType::Rgb => data.get(x * 3..x * 3 + 3).map(|p| [p[0], p[1], p[2], 255]),
                png::ColorType::Rgba => {
                    data.get(x * 4..x * 4 + 4).map(|p| [p[0], p[1], p[2], p[3]])
                }
                png::ColorType::Indexed => None,
            };
            if let Some(p) = px {
                img.put_pixel(x as u32, y, image::Rgba(p));
            }
        }
        y += 1;
    }
    (y > 0).then_some(img)
}

/// The clickable areas of one picture of a package.
pub fn load_spots(pkg: &package::Package, entry: usize) -> Vec<spots::Spot> {
    match pkg.entries.get(entry) {
        Some(e) if package::extension(&e.path) == "svg" => {
            pkg.read(entry).map(|b| spots::read(&b)).unwrap_or_default()
        }
        _ => Vec::new(),
    }
}

/// Decodes a picture by its file type; `linked` fetches files it points to.
fn load(
    path: &str,
    bytes: &[u8],
    linked: &(dyn Fn(&str) -> Option<Vec<u8>> + Send + Sync),
) -> Result<Picture, String> {
    match package::extension(path).as_str() {
        "cgm" => cgm::parse(bytes).map(Picture::Cgm),
        // Many manuals store a picture inside a drawing file that adds only
        // invisible click areas. Showing the picture itself keeps fine lines
        // sharp and covers formats a drawing file cannot hold.
        "svg" => match wrapped_picture(bytes).and_then(|href| Some((linked(&href)?, href))) {
            Some((data, href)) => load(&href, &data, &|_| None),
            None => parse_svg(bytes, linked).map(|t| Picture::Svg(Box::new(t))),
        },
        "g4" | "cal" | "cals" | "mil" => cals(bytes).map(Picture::Raster),
        "wmf" => wmf::parse(bytes).map(|m| Picture::Wmf(Box::new(m))),
        "emf" => wmf::parse_emf(bytes).map(|m| Picture::Emf(Box::new(m))),
        "pic" => pic(bytes, linked),
        "pcx" => pcx(bytes).map(Picture::Raster).ok_or_else(|| "damaged PCX picture".into()),
        _ => {
            // Some files carry the wrong extension; the content decides.
            if bytes.starts_with(b"srcdocid") {
                return cals(bytes).map(Picture::Raster);
            }
            match image::load_from_memory(bytes) {
                Ok(i) => Ok(Picture::Raster(i.to_rgba8())),
                Err(e) => match partial_png(bytes) {
                    Some(img) => Ok(Picture::Raster(img)),
                    None => Err(e.to_string()),
                },
            }
        }
    }
}

// ---- Using a loaded picture ----

impl Picture {
    pub fn size(&self) -> (f32, f32) {
        match self {
            Picture::Cgm(d) => d.size(),
            Picture::Svg(t) => (t.size().width(), t.size().height()),
            Picture::Raster(i) => (i.width() as f32, i.height() as f32),
            Picture::Wmf(m) => m.size(),
            Picture::Emf(m) => m.size(),
            Picture::Pic(m) => m.size(),
        }
    }

    pub fn is_vector(&self) -> bool {
        !matches!(self, Picture::Raster(_))
    }

    /// Draw at the given pixel width (height follows), turned by quarter turns.
    pub fn render(&self, width: u32, turns: u8) -> Option<RgbaImage> {
        let (w, h) = self.size();
        let width = width.clamp(8, 6000);
        let height = ((width as f32 * h / w) as u32).clamp(8, 6000);
        let img = match self {
            Picture::Cgm(d) => to_image(d.render(width, height, drawing_font())?),
            Picture::Wmf(m) => to_image(m.render(width, height, drawing_font())?),
            Picture::Emf(m) => to_image(m.render(width, height, drawing_font())?),
            Picture::Pic(m) => to_image(m.render(width, height, drawing_font())?),
            Picture::Svg(t) => {
                let mut pix = tiny_skia::Pixmap::new(width, height)?;
                pix.fill(tiny_skia::Color::WHITE);
                let k = width as f32 / w;
                resvg::render(t, tiny_skia::Transform::from_scale(k, k), &mut pix.as_mut());
                to_image(pix)
            }
            Picture::Raster(i) => {
                if width < i.width() {
                    image::imageops::resize(i, width, height, image::imageops::FilterType::Triangle)
                } else {
                    i.clone()
                }
            }
        };
        Some(match turns % 4 {
            1 => image::imageops::rotate90(&img),
            2 => image::imageops::rotate180(&img),
            3 => image::imageops::rotate270(&img),
            _ => img,
        })
    }

    /// Words in a drawing with their place as fractions of the picture.
    pub fn words(&self) -> Vec<(String, [f32; 4])> {
        match self {
            Picture::Cgm(d) => d.texts(drawing_font()),
            Picture::Svg(t) => {
                let mut out = Vec::new();
                svg_words(t.root(), t.size().width(), t.size().height(), &mut out);
                out
            }
            Picture::Raster(_) | Picture::Wmf(_) | Picture::Emf(_) | Picture::Pic(_) => Vec::new(),
        }
    }
}

/// Collects the words of an SVG drawing with their places, for search highlighting.
fn svg_words(g: &usvg::Group, w: f32, h: f32, out: &mut Vec<(String, [f32; 4])>) {
    for node in g.children() {
        match node {
            usvg::Node::Group(g) => svg_words(g, w, h, out),
            usvg::Node::Text(t) => {
                let text: String = t.chunks().iter().map(|c| c.text()).collect();
                let b = t.abs_bounding_box();
                out.push((
                    text.trim().to_string(),
                    [b.left() / w, b.top() / h, b.right() / w, b.bottom() / h],
                ));
            }
            _ => {}
        }
    }
}

/// Converts a finished bitmap to a standard image.
fn to_image(pix: tiny_skia::Pixmap) -> RgbaImage {
    // The drawing is opaque, so premultiplied and straight alpha are the same.
    let (w, h) = (pix.width(), pix.height());
    RgbaImage::from_raw(w, h, pix.take()).expect("pixmap size")
}

// ---- Old raster formats ----

/// The words in a drawing file, for the search index.
pub fn drawing_words(path: &str, bytes: &[u8]) -> String {
    let words: Vec<String> = match package::extension(path).as_str() {
        "cgm" => match cgm::parse(bytes) {
            Ok(d) => d
                .items
                .into_iter()
                .filter_map(|i| match i {
                    cgm::Item::Text(t) => Some(t.text),
                    _ => None,
                })
                .collect(),
            Err(_) => Vec::new(),
        },
        "svg" => {
            let doc = crate::xml::parse(&crate::xml::decode(bytes), &|_| None);
            let mut out = Vec::new();
            collect_text_elements(&doc.root, &mut out);
            out
        }
        _ => Vec::new(),
    };
    // Single characters and bare numbers are callouts, not searchable words.
    words
        .iter()
        .map(|w| w.trim())
        .filter(|w| w.len() > 1 && w.chars().any(|c| c.is_alphabetic()))
        .collect::<Vec<_>>()
        .join(" ")
}

/// Collects the text of every `text` element (drawing words for search).
fn collect_text_elements(e: &crate::xml::Elem, out: &mut Vec<String>) {
    if e.name == "text" {
        out.push(e.text());
        return;
    }
    for c in e.elements() {
        collect_text_elements(c, out);
    }
}

/// CALS Type 1 raster: a 2048-byte text header followed by CCITT Group 4 data.
fn cals(bytes: &[u8]) -> Result<RgbaImage, String> {
    if bytes.len() <= 2048 {
        return Err("raster file is too short".into());
    }
    let header = String::from_utf8_lossy(&bytes[..2048]).to_lowercase();
    let field = |name: &str| -> Option<(u32, u32)> {
        let rest = &header[header.find(name)? + name.len()..];
        let rest = rest.trim_start_matches([':', ' ']);
        let (a, b) = rest.split_once(',')?;
        let digits = |s: &str| {
            s.trim().chars().take_while(|c| c.is_ascii_digit()).collect::<String>().parse().ok()
        };
        Some((digits(a)?, digits(b)?))
    };
    let (w, h) = field("rpelcnt").ok_or("raster header has no size")?;
    if w == 0 || h == 0 || w > 20000 || h > 20000 || !fits(w, h) {
        return Err("raster size is not usable".into());
    }
    let mut img = RgbaImage::from_pixel(w, h, image::Rgba([255, 255, 255, 255]));
    let mut y = 0;
    fax::decoder::decode_g4(bytes[2048..].iter().copied(), w, Some(h), |line| {
        if y < h {
            for (x, c) in fax::decoder::pels(line, w).enumerate().take(w as usize) {
                if c == fax::Color::Black {
                    img.put_pixel(x as u32, y, image::Rgba([0, 0, 0, 255]));
                }
            }
        }
        y += 1;
    });
    if y == 0 {
        return Err("raster data could not be decoded".into());
    }
    Ok(match field("rorient").map(|o| o.0) {
        Some(90) => image::imageops::rotate270(&img),
        Some(180) => image::imageops::rotate180(&img),
        Some(270) => image::imageops::rotate90(&img),
        _ => img,
    })
}

/// The most pixels a picture read from a package may have (64 million: 8000 by 8000, and
/// 256 MB once drawn). The largest raster in the manuals checked is about ten million.
pub const MAX_PIXELS: u64 = 64_000_000;

/// The most bytes of raw picture data a raster file may claim.
const MAX_RASTER_BYTES: u64 = 512 << 20;

/// Whether a picture of this size is within `MAX_PIXELS`.
fn fits(w: u32, h: u32) -> bool {
    w as u64 * h as u64 <= MAX_PIXELS
}

/// Reads a PCX picture (an old paint format).
fn pcx(b: &[u8]) -> Option<RgbaImage> {
    if b.len() < 128 || b[0] != 10 {
        return None;
    }
    let u16le = |i: usize| u16::from_le_bytes([b[i], b[i + 1]]) as u32;
    let bits = b[3] as u32;
    let w = u16le(8).checked_sub(u16le(4))? + 1;
    let h = u16le(10).checked_sub(u16le(6))? + 1;
    let planes = b[65] as u32;
    let line = u16le(66);
    if w > 10000 || h > 10000 || !fits(w, h) || line * 8 < w * bits {
        return None;
    }
    // Worked out in 64 bits: a header can claim 65535 bytes x 255 planes x 10000 rows.
    let need = line as u64 * planes as u64 * h as u64;
    if need > MAX_RASTER_BYTES {
        return None;
    }
    let need = need as usize;
    let mut data = Vec::with_capacity(need);
    let mut i = 128;
    while data.len() < need && i < b.len() {
        let c = b[i];
        i += 1;
        if c >= 0xC0 {
            let v = *b.get(i)?;
            i += 1;
            data.extend(std::iter::repeat_n(v, (c & 0x3F) as usize));
        } else {
            data.push(c);
        }
    }
    data.resize(need, 0);
    let palette = (b.len() > 769 && b[b.len() - 769] == 12).then(|| &b[b.len() - 768..]);
    Some(RgbaImage::from_fn(w, h, |x, y| {
        let row = &data[(y * line * planes) as usize..];
        let rgb = match (bits, planes) {
            (8, 3) => [row[x as usize], row[(line + x) as usize], row[(2 * line + x) as usize]],
            (8, 1) => {
                let v = row[x as usize] as usize;
                match palette {
                    Some(p) => [p[v * 3], p[v * 3 + 1], p[v * 3 + 2]],
                    None => [v as u8; 3],
                }
            }
            (1, n) => {
                let mut index = 0;
                for plane in 0..n.min(4) {
                    let byte = row[(plane * line + x / 8) as usize];
                    index |= ((byte >> (7 - x % 8)) & 1) << plane;
                }
                if n == 1 {
                    [index * 255; 3]
                } else {
                    let o = 16 + index as usize * 3;
                    [b[o], b[o + 1], b[o + 2]]
                }
            }
            _ => [128; 3],
        };
        image::Rgba([rgb[0], rgb[1], rgb[2], 255])
    }))
}

// ---- PDF ------------------------------------------------------------------

/// A PDF opened for viewing: its page sizes, drawn one page at a time.
pub struct Pdf {
    pdf: hayro::hayro_syntax::Pdf,
    /// Page sizes in points.
    pub pages: Vec<(f32, f32)>,
}

impl Pdf {
    /// Opens a PDF from its bytes.
    pub fn open(bytes: Vec<u8>) -> Result<Pdf, String> {
        let pdf = hayro::hayro_syntax::Pdf::new(bytes)
            .map_err(|e| format!("the PDF could not be read ({e:?})"))?;
        let pages = pdf.pages().iter().map(|p| p.render_dimensions()).collect();
        Ok(Pdf { pdf, pages })
    }

    /// Draws one page at a scale (limited so the bitmap stays a sensible size).
    pub fn render(&self, page: usize, scale: f32) -> Option<RgbaImage> {
        let page = self.pdf.pages().iter().nth(page)?;
        let (w, h) = page.render_dimensions();
        let scale = scale.min(4000.0 / w.max(h).max(1.0));
        let settings = hayro::PixmapSettings {
            x_scale: scale,
            y_scale: scale,
            bg_color: hayro::vello_cpu::color::palette::css::WHITE,
        };
        let pix = hayro::render(
            &page,
            &hayro::RenderCache::new(),
            &Default::default(),
            &Default::default(),
            &settings,
        );
        RgbaImage::from_raw(
            pix.width() as u32,
            pix.height() as u32,
            pix.data_as_u8_slice().to_vec(),
        )
    }
}

#[cfg(test)]
mod linked_picture_tests {
    #[test]
    fn a_drawing_that_only_points_to_a_picture_shows_the_picture() {
        let mut png = std::io::Cursor::new(Vec::new());
        image::RgbaImage::from_pixel(4, 4, image::Rgba([200, 0, 0, 255]))
            .write_to(&mut png, image::ImageFormat::Png)
            .unwrap();
        let png = png.into_inner();
        let svg = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 4 4" style="fill-opacity:0">
<link href="styles.css"/><image width="4" height="4" href="dot.png"/>
<script/><foreignObject/><a href="p.xml"><polygon class="iads_hotspot" points="0,0 1,1 0,1"/></a></svg>"#;
        let picture = super::load("wrap.svg", svg, &|href| (href == "dot.png").then(|| png.clone())).unwrap();
        assert_eq!(picture.render(8, 0).unwrap().get_pixel(2, 2).0, [200, 0, 0, 255]);
        assert!(!picture.is_vector(), "a drawing that is only a picture is shown as one");

        // With something drawn on top, it stays a drawing and keeps both.
        let marked = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 4 4">
<image width="4" height="4" href="dot.png"/><rect width="2" height="2" fill="#000"/></svg>"##;
        let picture = super::load("marked.svg", marked, &|href| (href == "dot.png").then(|| png.clone())).unwrap();
        let drawn = picture.render(8, 0).unwrap();
        assert_eq!(drawn.get_pixel(1, 1).0, [0, 0, 0, 255]);
        assert_eq!(drawn.get_pixel(6, 6).0, [200, 0, 0, 255]);
    }
}

#[cfg(test)]
mod damaged_picture_tests {
    fn png(rows: u32) -> Vec<u8> {
        let mut out = std::io::Cursor::new(Vec::new());
        image::RgbaImage::from_fn(8, rows, |_, y| image::Rgba([200, (y * 20) as u8, 0, 255]))
            .write_to(&mut out, image::ImageFormat::Png)
            .unwrap();
        out.into_inner()
    }

    #[test]
    fn a_png_that_stops_early_shows_what_it_has() {
        let whole = png(40);
        let cut = &whole[..whole.len() * 2 / 3];
        let picture = super::load("cut.png", cut, &|_| None).unwrap();
        let img = picture.render(8, 0).unwrap();
        assert_eq!(img.get_pixel(3, 0).0[0], 200, "the top part is there");
        assert_eq!(img.get_pixel(3, 39).0, [255, 255, 255, 255], "the missing part is white");
    }

    #[test]
    fn a_drawing_in_an_older_text_encoding_is_read() {
        let mut svg = b"<?xml version=\"1.0\" encoding=\"ISO-8859-1\"?><svg xmlns=\"http://www.w3.org/2000/svg\" width=\"4\" height=\"4\"><title>Caf".to_vec();
        svg.push(0xE9);
        svg.extend_from_slice(b"</title><rect width=\"4\" height=\"4\" fill=\"#c80000\"/></svg>");
        let picture = super::load("old.svg", &svg, &|_| None).unwrap();
        assert_eq!(picture.render(4, 0).unwrap().get_pixel(1, 1).0, [200, 0, 0, 255]);
    }

    #[test]
    fn an_unreadable_picture_says_so_in_a_full_sentence() {
        let message = crate::media::describe_failure("x/y.png");
        assert_eq!(message, "NexTM could not draw this PNG picture.");
    }
}

#[cfg(test)]
mod empty_picture_tests {
    #[test]
    fn a_picture_with_nothing_in_it_is_just_not_drawn() {
        let files = [("dataset.xml", "<Dataset><Id>E</Id></Dataset>"), ("wp/none.png", "")];
        let dir = std::env::temp_dir().join(format!("tm-empty-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("e.iads");
        std::fs::write(&file, crate::practice::package(&files).unwrap()).unwrap();
        let pkg = crate::package::Package::open(&file).unwrap();
        let entry = pkg.find("wp/none.png").unwrap();
        let message = super::load_entry(&pkg, entry).err().unwrap();
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(message, "NexTM could not draw this PNG picture.");
    }
}

#[cfg(test)]
mod pic_tests {
    fn png() -> Vec<u8> {
        let mut out = std::io::Cursor::new(Vec::new());
        image::RgbaImage::from_pixel(6, 4, image::Rgba([0, 200, 0, 255]))
            .write_to(&mut out, image::ImageFormat::Png)
            .unwrap();
        out.into_inner()
    }

    #[test]
    fn a_pic_file_shows_the_picture_it_names() {
        let linked = |href: &str| (href.to_lowercase().ends_with("a.png")).then(png);
        let ini = b"PIC4.0 /* note */\n[Image]\nFile=.\\A.png\n[Window]\nTitle=Figure 1\n";
        let picture = super::load("g/x.pic", ini, &linked).unwrap();
        assert_eq!(picture.size(), (6.0, 4.0));
        let xml = br#"<?xml version="1.0"?><graphic id="g" window="0 0 6 4"><grphprim name="A.png" type="cgm" window="0 0 6 4">A.png</grphprim><grphprim type="text" window="1 1 3 3">1</grphprim><grphprim type="rectangle" hot="yes" window="0 0 2 2"/></graphic>"#;
        let picture = super::load("g/y.pic", xml, &linked).unwrap();
        assert_eq!(picture.size(), (6.0, 4.0));
    }

    #[test]
    fn a_picture_listed_with_no_size_is_still_tried() {
        let svg = r#"<svg xmlns="http://www.w3.org/2000/svg" width="6" height="4"><rect width="6" height="4" fill="green"/></svg>"#;
        let files = [("dataset.xml", "<Dataset><Id>E</Id></Dataset>"), ("wp/p.svg", svg)];
        let dir = std::env::temp_dir().join(format!("tm-nosize-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("e.iads");
        std::fs::write(&file, crate::practice::package(&files).unwrap()).unwrap();
        let mut pkg = crate::package::Package::open(&file).unwrap();
        // The manual says nothing about sizes: the picture must still come out.
        for e in pkg.entries.iter_mut() {
            e.uncompressed = 0;
        }
        let entry = pkg.find("wp/p.svg").unwrap();
        let picture = super::load_entry(&pkg, entry);
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(picture.unwrap().size(), (6.0, 4.0));
    }
}

#[cfg(test)]
mod font_tests {
    use super::*;

    /// With only one font in the database (as on Android before its folders are
    /// read), text that asks for Arial or a serif face must still find it.
    #[test]
    fn generic_font_names_lead_to_a_font_that_is_there() {
        let mut db = usvg::fontdb::Database::new();
        db.load_font_data(epaint_default_fonts::UBUNTU_LIGHT.to_vec());
        let ask = |db: &usvg::fontdb::Database, f: usvg::fontdb::Family| {
            db.query(&usvg::fontdb::Query { families: &[f], ..Default::default() }).is_some()
        };
        assert!(!ask(&db, usvg::fontdb::Family::Serif));
        name_generic_families(&mut db);
        assert!(ask(&db, usvg::fontdb::Family::Serif));
        assert!(ask(&db, usvg::fontdb::Family::SansSerif));
    }

    #[test]
    fn a_system_font_is_found_where_there_is_one() {
        // Windows and most Linux machines have one; the built-in font is the fallback elsewhere.
        if let Some(bytes) = system_font(false) {
            assert!(FontArc::try_from_vec(bytes).is_ok());
        }
    }
}

#[cfg(test)]
mod size_tests {
    use super::*;

    /// A PCX header claiming a picture of `w` by `h` with `planes` planes of `line` bytes.
    fn pcx_header(w: u16, h: u16, planes: u8, line: u16) -> Vec<u8> {
        let mut b = vec![0u8; 128];
        b[0] = 10;
        b[3] = 8;
        b[8..10].copy_from_slice(&(w - 1).to_le_bytes());
        b[10..12].copy_from_slice(&(h - 1).to_le_bytes());
        b[65] = planes;
        b[66..68].copy_from_slice(&line.to_le_bytes());
        b
    }

    #[test]
    fn a_pcx_that_claims_an_enormous_size_is_refused_not_wrapped() {
        // 65535 * 255 * 10000 bytes does not fit in 32 bits (and is 164 GB).
        assert!(pcx(&pcx_header(10000, 10000, 255, 65535)).is_none());
        // Sizes that only look small after wrapping.
        assert!(pcx(&pcx_header(10000, 10000, 3, 10000)).is_none(), "100 million pixels is too many");
    }

    /// A PNG file made of its signature, a header claiming `w` by `h`, and one scrap of data.
    fn png_claiming(w: u32, h: u32) -> Vec<u8> {
        fn chunk(out: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
            out.extend((data.len() as u32).to_be_bytes());
            out.extend(kind);
            out.extend(data);
            let mut crc = flate2::Crc::new();
            crc.update(kind);
            crc.update(data);
            out.extend(crc.sum().to_be_bytes());
        }
        let mut out = vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
        let mut header = Vec::new();
        header.extend(w.to_be_bytes());
        header.extend(h.to_be_bytes());
        header.extend([8, 2, 0, 0, 0]);
        chunk(&mut out, b"IHDR", &header);
        chunk(&mut out, b"IDAT", &[0x78]);
        out
    }

    #[test]
    fn a_partial_png_or_cals_raster_cannot_claim_hundreds_of_millions_of_pixels() {
        // 20000 x 20000 was allowed: 1.6 GB once made into a picture.
        assert!(partial_png(&png_claiming(20000, 20000)).is_none());
        let mut cals_bytes = vec![b' '; 2048];
        let header = b"rpelcnt: 020000,020000";
        cals_bytes[..header.len()].copy_from_slice(header);
        cals_bytes.extend([0u8; 16]);
        assert!(cals(&cals_bytes).is_err());
        // The sizes real manuals use are fine.
        assert!(fits(4488, 2208) && fits(8000, 8000) && !fits(8001, 8000));
    }

    #[test]
    fn a_small_pcx_still_reads() {
        let mut b = pcx_header(4, 2, 1, 4);
        b.extend([5, 5, 5, 5, 9, 9, 9, 9]);
        let img = pcx(&b).expect("a small picture");
        assert_eq!((img.width(), img.height()), (4, 2));
    }
}
