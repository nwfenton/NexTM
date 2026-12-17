//! A page of a manual as a PDF, for printing.
//!
//! The page is first laid out as one long list of lines and table rows, which
//! is then cut into sheets of the chosen paper. Positions are in points,
//! measured from the top left corner.

use std::collections::{BTreeMap, HashMap};
use std::io::Write as _;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

use pdf_writer::types::{CidFontType, FontFlags, SystemInfo, UnicodeCmap};
use pdf_writer::{Content, Filter, Finish, Name, Pdf, Rect, Ref, Str, TextStr};
use subsetter::GlyphRemapper;
use ttf_parser::Face;

use crate::doc::{self, AlertKind, Block, Cell, Page, Run, Table};
use crate::manual::Manual;
use crate::media;
use crate::store::PrintOptions;

// ---- Page size and colours ----

const MARGIN: f32 = 43.0;
/// Room above and below the text for the headings and markings.
const TOP: f32 = 56.0;
const BOTTOM: f32 = 52.0;
const SIZE: f32 = 10.0;
const GAP: f32 = 6.0;
const CELL: f32 = 3.0;
/// Screen units (the text is 18.75 there) to points.
const FROM_SCREEN: f32 = SIZE / 18.75;

/// A colour as red, green and blue between 0 and 1.
type Rgb = [f32; 3];
const INK: Rgb = [0.0, 0.0, 0.0];
const WHITE: Rgb = [1.0, 1.0, 1.0];
const LINK: Rgb = [0.0, 0.0, 0.75];
const RED: Rgb = [0.80, 0.0, 0.0];
const YELLOW: Rgb = [0.93, 0.79, 0.0];
const BLUE: Rgb = [0.21, 0.39, 0.55];

// ---- fonts -----------------------------------------------------------------

/// The font files: regular, bold, then others for signs those two lack.
fn font_files() -> Vec<Vec<u8>> {
    let [regular, bold] = media::system_font_paths();
    let first = |paths: &[&str]| {
        paths.iter().find_map(|p| {
            let bytes = std::fs::read(p).ok()?;
            Face::parse(&bytes, 0).ok()?.tables().glyf?;
            Some(bytes)
        })
    };
    let built_in = || epaint_default_fonts::UBUNTU_LIGHT.to_vec();
    let mut files = vec![
        first(regular).unwrap_or_else(built_in),
        first(bold).unwrap_or_else(built_in),
    ];
    files.extend(first(&["C:/Windows/Fonts/seguisym.ttf"]));
    files.push(built_in());
    files.push(epaint_default_fonts::HACK_REGULAR.to_vec());
    files
}
/// One font file: its parsed face, the bytes, and which glyphs the page uses (only those are
/// put in the PDF).

struct Font<'a> {
    face: Face<'a>,
    data: &'a [u8],
    used: GlyphRemapper,
    /// New glyph number to the character it stands for.
    chars: BTreeMap<u16, char>,
}

/// A stretch of text in one font.
#[derive(Clone)]
struct Piece {
    font: usize,
    glyphs: Vec<u16>,
    width: f32,
}

/// The fonts in order of preference; a character comes from the first one that has it.
struct Fonts<'a>(Vec<Font<'a>>);

impl<'a> Fonts<'a> {
    /// Loads every font file, failing if the main one cannot be read.
    fn new(files: &'a [Vec<u8>]) -> Result<Fonts<'a>, String> {
        let fonts = files
            .iter()
            .map(|data| {
                Face::parse(data, 0).map(|face| Font {
                    face,
                    data,
                    used: GlyphRemapper::new(),
                    chars: BTreeMap::new(),
                })
            })
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| format!("a font could not be read: {e}"))?;
        Ok(Fonts(fonts))
    }

    /// Turns text into positioned glyphs, choosing a font for each character.
    fn shape(&mut self, text: &str, bold: bool, size: f32) -> Vec<Piece> {
        let mut out: Vec<Piece> = Vec::new();
        for c in text.chars() {
            let c = match c {
                '\u{a0}' | '\t' => ' ',
                '\u{ad}' | '\r' => continue,
                c if c.is_control() => continue,
                c => c,
            };
            let first = bold as usize;
            let found = std::iter::once(first)
                .chain(2..self.0.len())
                .find_map(|i| self.0[i].face.glyph_index(c).map(|g| (i, g)));
            let (i, glyph) = found.unwrap_or_else(|| {
                (first, self.0[first].face.glyph_index('?').unwrap_or_default())
            });
            let font = &mut self.0[i];
            let new = font.used.remap(glyph.0);
            font.chars.entry(new).or_insert(c);
            let advance = font.face.glyph_hor_advance(glyph).unwrap_or(0) as f32;
            let width = advance * size / font.face.units_per_em() as f32;
            match out.last_mut().filter(|p| p.font == i) {
                Some(p) => {
                    p.glyphs.push(new);
                    p.width += width;
                }
                None => out.push(Piece { font: i, glyphs: vec![new], width }),
            }
        }
        out
    }

    /// The width of some text in points.
    fn width(&mut self, text: &str, bold: bool, size: f32) -> f32 {
        self.shape(text, bold, size).iter().map(|p| p.width).sum()
    }
}

// ---- what goes on a sheet ----------------------------------------------------
/// One drawing instruction placed on a sheet: text, a filled box, a line or a picture.

#[derive(Clone)]
enum Op {
    Text { x: f32, y: f32, size: f32, piece: Piece, colour: Rgb, italic: bool },
    Fill { x: f32, y: f32, w: f32, h: f32, colour: Rgb },
    Stroke { from: (f32, f32), to: (f32, f32), width: f32, colour: Rgb },
    Image { x: f32, y: f32, w: f32, h: f32, entry: usize },
}

impl Op {
    /// The same instruction moved down by `by` points.
    fn down(mut self, by: f32) -> Op {
        match &mut self {
            Op::Text { y, .. } | Op::Fill { y, .. } | Op::Image { y, .. } => *y += by,
            Op::Stroke { from, to, .. } => {
                from.1 += by;
                to.1 += by;
            }
        }
        self
    }
}

/// A border around a run of lines, drawn again on each sheet it reaches.
struct Frame {
    x: f32,
    w: f32,
    colour: Rgb,
    line: f32,
}

/// One line, or one row of a table.
#[derive(Clone, Default)]
struct Item {
    h: f32,
    ops: Vec<Op>,
    frames: Vec<usize>,
    /// Stays on the same sheet as what follows.
    keep: bool,
    /// Blank room, dropped at the head of a sheet.
    blank: bool,
    row: Option<Row>,
}

/// A table row being laid out: its cells, which table it belongs to, whether it is a heading row.
#[derive(Clone)]
struct Row {
    cells: Vec<CellFlow>,
    table: usize,
    head: bool,
}

/// One cell of a row: its place and width, the lines inside it, and whether it has borders.
#[derive(Clone)]
struct CellFlow {
    x: f32,
    w: f32,
    items: Vec<Item>,
    /// Whether there is a line above and below it.
    top: bool,
    bottom: bool,
}

/// The height of a line or row; a row is as tall as its tallest cell.
fn height(item: &Item) -> f32 {
    match &item.row {
        None => item.h,
        Some(r) => {
            let tallest = r
                .cells
                .iter()
                .map(|c| c.items.iter().map(height).sum::<f32>())
                .fold(SIZE, f32::max);
            tallest + 2.0 * CELL
        }
    }
}

/// How a stretch of words is set.
#[derive(Clone, Copy)]
struct Style {
    size: f32,
    bold: bool,
    center: bool,
    colour: Rgb,
}

const BODY: Style = Style { size: SIZE, bold: false, center: false, colour: INK };
const BOLD: Style = Style { size: SIZE, bold: true, center: false, colour: INK };

/// Letters with no space between them, perhaps in more than one style.
#[derive(Default)]
struct Word {
    parts: Vec<(String, bool, bool, Rgb)>,
    spaced: bool,
    new_line: bool,
}

/// Splits runs of text into words, each remembering its look, so lines can break between them.
fn words(runs: &[Run], style: Style) -> Vec<Word> {
    let mut out = Vec::new();
    let mut word = Word::default();
    for run in runs {
        let look = (
            run.bold || style.bold,
            run.italic,
            if run.link.is_some() { LINK } else { style.colour },
        );
        for c in run.text.chars() {
            if c == '\n' || (c.is_whitespace() && c != '\u{a0}') {
                let spaced = c != '\n';
                if !word.parts.is_empty() {
                    out.push(std::mem::take(&mut word));
                    word.spaced = spaced;
                } else {
                    word.spaced |= spaced;
                }
                if c == '\n' {
                    // A second break in a row leaves an empty line.
                    if word.new_line {
                        out.push(std::mem::take(&mut word));
                    }
                    word.new_line = true;
                }
                continue;
            }
            match word.parts.last_mut() {
                Some(p) if (p.1, p.2, p.3) == look => p.0.push(c),
                _ => word.parts.push((c.to_string(), look.0, look.1, look.2)),
            }
        }
    }
    if !word.parts.is_empty() {
        out.push(word);
    }
    out
}

/// A drawn piece of text: its glyphs, whether it is italic, and its colour.
type Set = (Piece, bool, Rgb);

/// The layout engine: turns blocks into one long list of lines and rows, using fonts and the
/// loaded pictures. A later step cuts that list into sheets.
struct Layout<'a> {
    fonts: Fonts<'a>,
    frames: Vec<Frame>,
    inside: Vec<usize>,
    pictures: &'a HashMap<usize, Raster>,
    page: &'a Page,
    /// The tallest thing a sheet can hold.
    room: f32,
    /// Troubleshooting boxes by id, numbered so answers can point to them.
    boxes: HashMap<String, usize>,
    tables: usize,
    out: Vec<Item>,
    /// How many lists of blocks are being laid out inside one another: 0 is the page itself.
    depth: u32,
}

/// Where a change bar stands on a printed sheet: in the left margin, beside the text.
const BAR_X: f32 = MARGIN - 8.0;

impl Layout<'_> {
    /// Adds one line (a height and its drawing instructions).
    fn push(&mut self, h: f32, ops: Vec<Op>, keep: bool) {
        let frames = self.inside.clone();
        self.out.push(Item { h, ops, frames, keep, ..Default::default() });
    }

    /// Adds blank room of the given height.
    fn space(&mut self, h: f32) {
        let frames = self.inside.clone();
        self.out.push(Item { h, frames, blank: true, ..Default::default() });
    }

    /// Runs `add` and returns the lines it made instead of keeping them (for cells, which are laid out alone first).
    fn sub(&mut self, add: impl FnOnce(&mut Self)) -> Vec<Item> {
        let before = std::mem::take(&mut self.out);
        add(self);
        std::mem::replace(&mut self.out, before)
    }

    /// Words wrapped to a width: the height and letters of each line.
    fn wrap(&mut self, runs: &[Run], style: Style, width: f32) -> Vec<Vec<(f32, Set)>> {
        let size = style.size;
        let space = self.fonts.width(" ", style.bold, size);
        let mut lines: Vec<Vec<(f32, Set)>> = vec![Vec::new()];
        let mut at = 0.0;
        for word in words(runs, style) {
            if word.new_line {
                lines.push(Vec::new());
                at = 0.0;
            }
            let mut set: Vec<Set> = Vec::new();
            for (text, bold, italic, colour) in &word.parts {
                for piece in self.fonts.shape(text, *bold, size) {
                    set.push((piece, *italic, *colour));
                }
            }
            let long: f32 = set.iter().map(|s| s.0.width).sum();
            let gap = if at > 0.0 && word.spaced { space } else { 0.0 };
            if at > 0.0 && at + gap + long > width {
                lines.push(Vec::new());
                at = 0.0;
            } else {
                at += gap;
            }
            if long <= width {
                for s in set {
                    let w = s.0.width;
                    lines.last_mut().unwrap().push((at, s));
                    at += w;
                }
                continue;
            }
            // Too long for any line: broken between letters.
            for (text, bold, italic, colour) in &word.parts {
                for c in text.chars() {
                    for piece in self.fonts.shape(&c.to_string(), *bold, size) {
                        let w = piece.width;
                        if at > 0.0 && at + w > width {
                            lines.push(Vec::new());
                            at = 0.0;
                        }
                        lines.last_mut().unwrap().push((at, (piece, *italic, *colour)));
                        at += w;
                    }
                }
            }
        }
        lines
    }

    /// Positions the pieces of one wrapped line, centring it when the style says so.
    fn line_ops(&self, line: Vec<(f32, Set)>, x: f32, width: f32, style: Style) -> Vec<Op> {
        let long = line.last().map_or(0.0, |(at, s)| at + s.0.width);
        let x = if style.center { x + (width - long).max(0.0) / 2.0 } else { x };
        line.into_iter()
            .map(|(at, (piece, italic, colour))| Op::Text {
                x: x + at,
                y: style.size,
                size: style.size,
                piece,
                colour,
                italic,
            })
            .collect()
    }

    /// A paragraph. `first` goes beside its first line.
    fn text(&mut self, runs: &[Run], style: Style, x: f32, width: f32, first: Vec<Op>, keep: bool) {
        let mut first = Some(first);
        for line in self.wrap(runs, style, width.max(20.0)) {
            let mut ops = self.line_ops(line, x, width, style);
            ops.extend(first.take().unwrap_or_default());
            self.push(style.size * 1.28, ops, keep);
        }
    }

    /// Adds a paragraph of plain text.
    fn plain(&mut self, text: &str, style: Style, x: f32, width: f32, keep: bool) {
        let run = Run { text: text.to_string(), ..Default::default() };
        self.text(&[run], style, x, width, Vec::new(), keep);
    }

    /// A label that ends at `right`.
    fn label(&mut self, text: &str, bold: bool, right: f32) -> Vec<Op> {
        let long = self.fonts.width(text, bold, SIZE);
        let mut x = right - long;
        self.fonts
            .shape(text, bold, SIZE)
            .into_iter()
            .map(|piece| {
                let w = piece.width;
                let op = Op::Text { x, y: SIZE, size: SIZE, piece, colour: INK, italic: false };
                x += w;
                op
            })
            .collect()
    }

    /// Adds a horizontal rule.
    fn rule(&mut self, x: f32, width: f32) {
        let line = Op::Stroke { from: (x, 2.0), to: (x + width, 2.0), width: 1.5, colour: INK };
        self.push(4.0, vec![line], false);
    }

    /// Adds what `add` lays out inside a coloured border (the frame of a warning or note).
    fn framed(&mut self, x: f32, w: f32, colour: Rgb, line: f32, add: impl FnOnce(&mut Self)) {
        self.frames.push(Frame { x, w, colour, line });
        self.inside.push(self.frames.len() - 1);
        self.space(line + 3.0);
        // The room above the first line goes where that line goes.
        if let Some(i) = self.out.last_mut() {
            i.keep = true;
            i.blank = false;
        }
        add(self);
        self.space(line + 1.0);
        self.inside.pop();
    }

    /// Adds a picture scaled to fit the width and the room left on a sheet, with its caption.
    fn picture(&mut self, entry: usize, x: f32, width: f32, tallest: f32, caption: &[String]) {
        let tallest = tallest.min(self.room - 14.0 * caption.len() as f32 - 8.0);
        let mut ops = Vec::new();
        let mut y = 0.0;
        if let Some(r) = self.pictures.get(&entry) {
            let k = (width / r.w as f32).min(tallest / r.h as f32);
            let (w, h) = (r.w as f32 * k, r.h as f32 * k);
            ops.push(Op::Image { x: x + (width - w) / 2.0, y: 0.0, w, h, entry });
            y = h + 3.0;
        }
        for text in caption {
            let style = Style { center: true, ..BOLD };
            let run = Run { text: text.clone(), ..Default::default() };
            for line in self.wrap(&[run], style, width) {
                ops.extend(self.line_ops(line, x, width, style).into_iter().map(|o| o.down(y)));
                y += SIZE * 1.28;
            }
        }
        if y > 0.0 {
            self.push(y, ops, false);
            self.space(GAP);
        }
    }

    /// Adds the small icons of a warning in a row.
    fn icons(&mut self, icons: &[usize], x: f32, width: f32) {
        let found: Vec<(usize, f32, f32)> = icons
            .iter()
            .filter_map(|&e| self.pictures.get(&e).map(|r| (e, r.w as f32, r.h as f32)))
            .collect();
        if found.is_empty() {
            return;
        }
        let side = 50.0f32.min((width - 6.0 * found.len() as f32) / found.len() as f32);
        let total = found.len() as f32 * (side + 6.0) - 6.0;
        let mut at = x + (width - total) / 2.0;
        let mut ops = Vec::new();
        for (entry, w, h) in found {
            let k = (side / w).min(side / h);
            let (w, h) = (w * k, h * k);
            ops.push(Op::Image { x: at + (side - w) / 2.0, y: (side - h) / 2.0, w, h, entry });
            at += side + 6.0;
        }
        self.push(side, ops, true);
        self.space(GAP);
    }

    /// Lays out a list of blocks; parts that follow one another are gathered into one table.
    fn blocks(&mut self, list: &[Block], x: f32, width: f32, compact: bool) {
        let top_level = self.depth == 0;
        self.depth += 1;
        let mut i = 0;
        while i < list.len() {
            let (first_item, first_block) = (self.out.len(), i);
            // Parts that follow one another make one table; the marks that
            // links go to sit between them and print nothing.
            if matches!(list[i], Block::Part(_)) {
                let run = list[i..]
                    .iter()
                    .take_while(|b| matches!(b, Block::Part(_) | Block::Anchor(_)))
                    .count();
                self.parts(&list[i..i + run], x, width);
                i += run;
                self.bar_for(top_level, first_block..i, first_item);
                continue;
            }
            self.block(&list[i], x, width, compact);
            i += 1;
            self.bar_for(top_level, first_block..i, first_item);
        }
        self.depth -= 1;
    }

    /// Draws the change bar down the left margin beside the lines made from the top-level
    /// blocks `blocks`, which start at line `first_item`, if the page's current change
    /// marks any of them.
    fn bar_for(&mut self, top_level: bool, blocks: std::ops::Range<usize>, first_item: usize) {
        if !top_level || !blocks.clone().any(|b| self.page.change_for(b).is_some()) {
            return;
        }
        for item in &mut self.out[first_item..] {
            let h = height(item);
            item.ops.push(Op::Stroke { from: (BAR_X, 0.0), to: (BAR_X, h), width: 2.0, colour: INK });
        }
    }

    /// Lays out one block: this `match` decides how each kind of block prints.
    fn block(&mut self, block: &Block, x: f32, width: f32, compact: bool) {
        let gap = if compact { 2.0 } else { GAP };
        match block {
            // Anchors and the parts that are gathered into one table elsewhere print nothing here.
            Block::Anchor(_) | Block::Part(_) => {}
            // Titles and headings.
            Block::Title { runs, level, center } => {
                let style = if *level == 0 {
                    let number = runs.first().is_some_and(|r| r.text.starts_with("TM "));
                    let size = if self.page.cover { 16.0 } else { 13.5 };
                    Style { size, bold: number, center: true, colour: INK }
                } else {
                    Style { center: *center, ..BOLD }
                };
                self.text(runs, style, x, width, Vec::new(), true);
                self.space(gap);
                if let Some(i) = self.out.last_mut() {
                    i.keep = true;
                }
            }
            Block::Heading { runs, indent, label, outer } => {
                let step = doc::indent_width(doc::LEVELLED + 1) * FROM_SCREEN;
                let indent = (doc::indent_width(*indent) * FROM_SCREEN).min(width * 0.4);
                let mut beside = Vec::new();
                for (text, right) in [(label, indent), (outer, indent - step)] {
                    if !text.is_empty() {
                        let long = self.fonts.width(text, true, SIZE);
                        let right = x + (right - 7.0).max(long);
                        beside.extend(self.label(text, true, right));
                    }
                }
                let used = if label.is_empty() {
                    indent
                } else {
                    indent.max(self.fonts.width(label, true, SIZE) + 7.0)
                };
                self.text(runs, BOLD, x + used, width - used, beside, true);
                self.space(gap);
            }
            // Paragraphs.
            Block::Para { runs, indent, label, center } => {
                let labelled = *indent == doc::LABEL_COLUMN;
                let levelled = !labelled && *indent >= doc::LEVELLED;
                let mut used = (doc::indent_width(*indent) * FROM_SCREEN).min(width * 0.4);
                let mut beside = Vec::new();
                if !label.is_empty() {
                    let bold = labelled || (levelled && label.ends_with(['.', ')']));
                    let long = self.fonts.width(label, bold, SIZE);
                    used = used.max(long + 6.0);
                    beside = self.label(label, bold, x + used - 6.0);
                }
                let style = Style { center: *center, ..BODY };
                if runs.is_empty() {
                    self.push(SIZE * 1.28, beside, true);
                } else {
                    self.text(runs, style, x + used, width - used, beside, false);
                    self.space(gap);
                }
            }
            // Rules, tags and the end of a task.
            Block::Rule => {
                self.rule(x, width);
                self.space(gap);
            }
            Block::Banner { label, start } => {
                let text = if *start { label.to_uppercase() } else { "◀".to_string() };
                let style = Style { size: 8.0, bold: true, center: false, colour: [1.0, 1.0, 0.0] };
                let run = Run { text, ..Default::default() };
                for line in self.wrap(&[run], style, width - 8.0) {
                    let long = line.last().map_or(0.0, |(at, s)| at + s.0.width);
                    let back = Op::Fill { x, y: 0.0, w: long + 8.0, h: 11.0, colour: INK };
                    let mut ops = vec![back];
                    ops.extend(self.line_ops(line, x + 4.0, width, style));
                    self.push(11.0, ops, *start);
                }
                self.space(if *start { 2.0 } else { gap });
            }
            Block::EndTask => {
                self.plain("END OF TASK", Style { colour: LINK, ..BOLD }, x, width, true);
                self.space(gap);
                self.rule(x, width);
                self.space(gap);
            }
            // Warnings, cautions and notes get a coloured frame.
            Block::Alert { kind, icons, body, indent } => {
                let (label, colour, ink) = match kind {
                    AlertKind::Warning => ("WARNING", RED, WHITE),
                    AlertKind::Caution => ("CAUTION", YELLOW, INK),
                    AlertKind::Note => ("NOTE", BLUE, WHITE),
                };
                let indent = (doc::indent_width(*indent) * FROM_SCREEN).min(width * 0.3);
                let (x, width) = (x + indent, width - indent);
                self.framed(x, width, colour, 4.0, |me| {
                    let long = me.fonts.width(label, true, 11.0) + 20.0;
                    let left = x + (width - long) / 2.0;
                    let mut ops = vec![Op::Fill { x: left, y: 0.0, w: long, h: 16.0, colour }];
                    let mut at = left + 10.0;
                    for piece in me.fonts.shape(label, true, 11.0) {
                        let w = piece.width;
                        ops.push(Op::Text { x: at, y: 12.0, size: 11.0, piece, colour: ink, italic: false });
                        at += w;
                    }
                    me.push(16.0, ops, true);
                    me.space(5.0);
                    me.icons(icons, x, width);
                    me.blocks(body, x + 14.0, width - 28.0, compact);
                });
                self.space(gap);
            }
            Block::Icons(icons) => self.icons(icons, x, width),
            Block::Boxed(body) => {
                self.framed(x, width, INK, 0.8, |me| me.blocks(body, x + 8.0, width - 16.0, compact));
                self.space(gap);
            }
            // Tests, gates and answers of guided pages print in full (every branch).
            Block::Test(t) => {
                let number = self.boxes.get(&t.id).copied();
                self.framed(x, width, INK, 0.8, |me| {
                    let (x, width) = (x + 8.0, width - 16.0);
                    if let Some(n) = number {
                        me.plain(&format!("Box {n}"), Style { size: 8.0, ..BOLD }, x, width, true);
                    }
                    me.blocks(&t.body, x, width, compact);
                    for a in &t.answers {
                        let mut to = a.label.clone();
                        if !a.step.is_empty() {
                            to.push_str(&format!(" - GO TO STEP {}", a.step));
                        }
                        if let Some(n) = me.boxes.get(&a.to) {
                            to.push_str(&format!(" → Box {n}"));
                        }
                        me.plain(&to, BOLD, x, width, false);
                        me.blocks(&a.result, x + 18.0, width - 18.0, compact);
                    }
                });
                self.space(gap);
            }
            // Paper shows every way through, answered or not.
            Block::Gate { result: true, body, .. } => {
                self.framed(x, width, INK, 0.8, |me| me.blocks(body, x + 8.0, width - 16.0, compact));
                self.space(gap);
            }
            Block::Gate { body, .. } => self.blocks(body, x, width, compact),
            Block::Tracks { automated, manual, .. } => {
                for (name, body) in
                    [("Automated Diagnostics", automated), ("Manual Diagnostics", manual)]
                {
                    if !body.is_empty() {
                        self.plain(name, BOLD, x, width, true);
                        self.blocks(body, x, width, compact);
                    }
                }
            }
            Block::Ask(a) => {
                let prompt = crate::doc::plain(&a.prompt);
                if !prompt.is_empty() {
                    self.plain(&prompt, BOLD, x, width, true);
                }
                for choice in &a.choices {
                    self.plain(&format!("[  ]  {choice}"), BOLD, x + 14.0, width - 14.0, false);
                }
                if a.fill {
                    self.plain("Reading: ______________", BOLD, x + 14.0, width - 14.0, false);
                }
                self.space(gap);
            }
            // Tables, figures and pictures.
            Block::Table(t) => {
                self.table(t, x, width);
                self.space(gap);
            }
            Block::Figure(f) => {
                let page = self.page;
                let Some(fig) = page.figures.get(*f) else { return };
                let many = fig.sheets.len();
                for (i, (title, entry)) in fig.sheets.iter().enumerate() {
                    let mut caption = format!("Figure {}.  {}", fig.number, title);
                    if many > 1 {
                        caption.push_str(&format!(" (Sheet {} of {many})", i + 1));
                    }
                    let mut lines = vec![caption];
                    if entry.is_none_or(|e| !self.pictures.contains_key(&e)) {
                        lines.insert(0, "[This drawing could not be read.]".into());
                    }
                    self.picture(entry.unwrap_or(usize::MAX), x, width, f32::MAX, &lines);
                }
            }
            Block::Image { entry, height } => {
                let tallest = if *height > 0.0 { *height } else { 360.0 } * FROM_SCREEN * 1.3;
                self.picture(*entry, x, width, tallest, &[]);
            }
        }
    }

    /// Column widths in the table's own proportions, none narrower than its
    /// longest word where there is room for that.
    fn columns(&mut self, t: &Table, width: f32) -> Vec<f32> {
        let n = t
            .rows
            .iter()
            .flatten()
            .map(|c| c.col + c.span.max(1))
            .max()
            .unwrap_or(1)
            .max(t.cols.len());
        let mut share: Vec<f32> = t.cols.clone();
        share.resize(n, 1.0);
        let sum: f32 = share.iter().sum::<f32>().max(0.001);
        let mut mins = vec![14.0f32; n];
        for (ri, row) in t.rows.iter().enumerate().take(80) {
            for cell in row.iter().filter(|c| c.span <= 1) {
                for block in &cell.blocks {
                    let Block::Para { runs, .. } = block else { continue };
                    for run in runs {
                        for word in run.text.split_whitespace() {
                            let w = self.fonts.width(word, run.bold || ri < t.head, SIZE);
                            let min = &mut mins[cell.col];
                            *min = min.max((w + 2.0 * CELL + 1.0).min(150.0));
                        }
                    }
                }
            }
        }
        let needed: f32 = mins.iter().sum();
        if needed >= width {
            return mins.iter().map(|m| m * width / needed).collect();
        }
        let mut out: Vec<f32> = share.iter().map(|s| s / sum * width).collect();
        // Widen what is too narrow, taking the room from the others.
        for _ in 0..4 {
            let short: f32 = out.iter().zip(&mins).map(|(w, m)| (m - w).max(0.0)).sum();
            let spare: f32 = out.iter().zip(&mins).map(|(w, m)| (w - m).max(0.0)).sum();
            if short < 0.5 || spare <= 0.0 {
                break;
            }
            for (w, m) in out.iter_mut().zip(&mins) {
                *w = if *w < *m { *m } else { *w - (*w - *m) * (short / spare).min(1.0) };
            }
        }
        out
    }

    /// Lays out a table, with column widths worked out and cells joined across rows.
    fn table(&mut self, t: &Table, x: f32, width: f32) {
        let widths = self.columns(t, width);
        let left = |col: usize| x + widths[..col.min(widths.len())].iter().sum::<f32>();
        self.tables += 1;
        let table = self.tables;
        for (ri, row) in t.rows.iter().enumerate() {
            let head = ri < t.head;
            let mut cells = Vec::new();
            let mut col = 0;
            let blank = |col: usize| Cell {
                col,
                span: 1,
                blocks: Vec::new(),
                joined: false,
                center: false,
            };
            let mut all: Vec<Cell> = Vec::new();
            for cell in row {
                while col < cell.col {
                    all.push(blank(col));
                    col += 1;
                }
                all.push(cell.clone());
                col = cell.col + cell.span.max(1);
            }
            while col < widths.len() {
                all.push(blank(col));
                col += 1;
            }
            for cell in &all {
                let x = left(cell.col);
                let w = left(cell.col + cell.span.max(1)) - x;
                let inner = (w - 2.0 * CELL).max(8.0);
                // A border around the lines inside a cell does not reach out of it.
                let outside = std::mem::take(&mut self.inside);
                let mut items = self.sub(|me| {
                    for block in &cell.blocks {
                        match block {
                            Block::Para { runs, indent: 0, label, center } if label.is_empty() => {
                                let style = Style { bold: head, center: *center || cell.center, ..BODY };
                                me.text(runs, style, x + CELL, inner, Vec::new(), false);
                            }
                            other => me.block(other, x + CELL, inner, true),
                        }
                    }
                });
                self.inside = outside;
                while items.last().is_some_and(|i| i.blank) {
                    items.pop();
                }
                let joined_below = t.rows.get(ri + 1).is_some_and(|next| {
                    next.iter().any(|c| c.col == cell.col && c.joined)
                });
                cells.push(CellFlow { x, w, items, top: !cell.joined, bottom: !joined_below });
            }
            let frames = self.inside.clone();
            let row = Some(Row { cells, table, head });
            self.out.push(Item { frames, keep: head, row, ..Default::default() });
        }
    }

    /// Lays out a run of parts as one table with the original's columns.
    fn parts(&mut self, list: &[Block], x: f32, width: f32) {
        let para = |runs: Vec<Run>| Block::Para { runs, indent: 0, label: String::new(), center: false };
        let words = |text: &str| vec![Run { text: text.to_string(), ..Default::default() }];
        let cell = |col: usize, blocks: Vec<Block>| Cell {
            col,
            span: 1,
            blocks,
            joined: false,
            center: false,
        };
        let heads = ["ITEM", "SMR", "NSN", "CAGEC", "PART NO.", "DESCRIPTION", "QTY"];
        let mut table = Table {
            // The proportions of the parts table on screen.
            cols: vec![36.0, 44.0, 84.0, 40.0, 90.0, 190.0, 30.0],
            head: 1,
            rows: vec![heads
                .iter()
                .enumerate()
                .map(|(i, h)| cell(i, vec![para(words(h))]))
                .collect()],
        };
        for block in list {
            let Block::Part(p) = block else { continue };
            let mut told = vec![para(if p.runs.is_empty() { words(&p.description) } else { p.runs.clone() })];
            let mut under = |name: &str, runs: &[Run]| {
                let mut line = vec![Run { text: format!("{name}: "), bold: true, ..Default::default() }];
                line.extend_from_slice(runs);
                told.push(para(line));
            };
            for (name, runs) in &p.more {
                under(name, runs);
            }
            if !p.uoc.is_empty() && !p.more.iter().any(|m| m.0 == "UOC") {
                under("UOC", &words(&p.uoc));
            }
            let values = [&p.item, &p.smr, &p.nsn, &p.cagec, &p.partno];
            let mut row: Vec<Cell> = values
                .iter()
                .enumerate()
                .map(|(i, v)| cell(i, vec![para(words(v))]))
                .collect();
            row.push(cell(5, told));
            row.push(cell(6, vec![para(words(&p.qty))]));
            table.rows.push(row);
        }
        self.table(&table, x, width);
        self.space(GAP);
    }
}

// ---- cutting into sheets -----------------------------------------------------

/// One sheet of paper: its drawing instructions and where each border starts and ends on it.
#[derive(Default)]
struct Sheet {
    ops: Vec<Op>,
    /// Where each border starts and ends on this sheet.
    frames: BTreeMap<usize, (f32, f32)>,
}

impl Sheet {
    /// Places a line or row at height `y` on this sheet.
    fn put(&mut self, item: &Item, y: f32) {
        let h = height(item);
        for &f in &item.frames {
            let span = self.frames.entry(f).or_insert((y, y + h));
            span.0 = span.0.min(y);
            span.1 = span.1.max(y + h);
        }
        self.ops.extend(item.ops.iter().cloned().map(|o| o.down(y)));
        let Some(row) = &item.row else { return };
        for cell in &row.cells {
            let mut at = y + CELL;
            for inner in &cell.items {
                self.put(inner, at);
                at += height(inner);
            }
            let (l, r, b) = (cell.x, cell.x + cell.w, y + h);
            let mut line = |from, to| {
                self.ops.push(Op::Stroke { from, to, width: 0.5, colour: INK })
            };
            line((l, y), (l, b));
            line((r, y), (r, b));
            if cell.top {
                line((l, y), (r, y));
            }
            if cell.bottom {
                line((l, b), (r, b));
            }
        }
    }
}

/// Divide a row too tall for what is left of a sheet.
fn split(item: &Item, room: f32) -> (Item, Item) {
    let (mut first, mut rest) = (item.clone(), item.clone());
    if let (Some(a), Some(b)) = (&mut first.row, &mut rest.row) {
        for (one, two) in a.cells.iter_mut().zip(&mut b.cells) {
            let mut used = 2.0 * CELL;
            let fit = one
                .items
                .iter()
                .take_while(|i| {
                    used += height(i);
                    used <= room
                })
                .count();
            two.items = one.items.split_off(fit);
            one.bottom = true;
            two.top = true;
        }
    }
    (first, rest)
}

/// Cuts the long list of lines into sheets, splitting tall rows and repeating a table's heading rows.
fn paginate(items: Vec<Item>, top: f32, bottom: f32) -> Vec<Sheet> {
    let mut sheets = vec![Sheet::default()];
    let mut y = top;
    // The heading rows of the table being laid, to repeat on a new sheet.
    let mut heads: (usize, Vec<Item>) = (0, Vec::new());
    let mut queue: std::collections::VecDeque<Item> = items.into();
    while let Some(item) = queue.pop_front() {
        if item.blank && y <= top {
            continue;
        }
        if let Some(row) = &item.row {
            if row.table != heads.0 {
                heads = (row.table, Vec::new());
            }
        }
        let h = height(&item);
        let mut needed = h;
        if item.keep {
            for next in &queue {
                needed += height(next);
                if !next.keep && !next.blank {
                    break;
                }
            }
        }
        let fresh = |y: f32| y <= top + 0.1;
        if y + needed > bottom && !fresh(y) && (needed <= bottom - top || y + h > bottom) {
            let too_tall = item.row.is_some() && h > bottom - top;
            if too_tall && bottom - y > 60.0 {
                let (first, rest) = split(&item, bottom - y);
                sheets.last_mut().unwrap().put(&first, y);
                queue.push_front(rest);
            } else {
                queue.push_front(item);
            }
            sheets.push(Sheet::default());
            y = top;
            if let Some(row) = queue.front().and_then(|i| i.row.as_ref()) {
                if !row.head && row.table == heads.0 {
                    for head in &heads.1 {
                        sheets.last_mut().unwrap().put(head, y);
                        y += height(head);
                    }
                }
            }
            continue;
        }
        if y + h > bottom && item.row.is_some() && h > bottom - y {
            let (first, rest) = split(&item, bottom - y);
            let moved = first.row.as_ref().is_some_and(|r| r.cells.iter().any(|c| !c.items.is_empty()));
            if moved {
                sheets.last_mut().unwrap().put(&first, y);
                queue.push_front(rest);
                sheets.push(Sheet::default());
                y = top;
                continue;
            }
        }
        sheets.last_mut().unwrap().put(&item, y);
        y += h;
        if item.row.as_ref().is_some_and(|r| r.head) && !heads.1.iter().any(|_| y <= top) {
            heads.1.push(item);
        }
    }
    sheets
}

// ---- pictures ----------------------------------------------------------------

/// A picture as pixels ready to be put in the PDF (size, colour or grey, compressed bytes).
struct Raster {
    w: u32,
    h: u32,
    gray: bool,
    data: Vec<u8>,
}

/// Compresses bytes for the PDF.
fn pack(bytes: &[u8]) -> Vec<u8> {
    let mut z = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::new(5));
    // Writing into memory does not fail.
    let _ = z.write_all(bytes);
    z.finish().unwrap_or_default()
}

/// Draws a package picture at the width wanted and turns it into pixels.
fn rasterize(manual: &Manual, entry: usize, width: u32) -> Option<Raster> {
    let picture = media::load_entry(&manual.pkg, entry).ok()?;
    let width = if picture.is_vector() { width } else { width.min(picture.size().0 as u32) };
    let img = picture.render(width.max(16), 0)?;
    let (w, h) = img.dimensions();
    let mut rgb = Vec::with_capacity((w * h * 3) as usize);
    for p in img.pixels() {
        // Over white paper.
        let a = p[3] as u32;
        for c in 0..3 {
            rgb.push(((p[c] as u32 * a + 255 * (255 - a)) / 255) as u8);
        }
    }
    let gray = rgb.chunks_exact(3).all(|p| p[0] == p[1] && p[1] == p[2]);
    if gray {
        rgb = rgb.chunks_exact(3).map(|p| p[0]).collect();
    }
    Some(Raster { w, h, gray, data: pack(&rgb) })
}

/// Every picture the page prints, and how finely to draw each.
fn wanted(page: &Page, list: &[Block], out: &mut HashMap<usize, u32>) {
    let mut want = |entry: usize, width: u32| {
        let w = out.entry(entry).or_insert(width);
        *w = (*w).max(width);
    };
    for block in list {
        match block {
            Block::Figure(f) => {
                for (_, entry) in page.figures.get(*f).iter().flat_map(|f| &f.sheets) {
                    if let Some(e) = entry {
                        want(*e, 2000);
                    }
                }
            }
            Block::Image { entry, .. } => want(*entry, 1200),
            Block::Icons(icons) => icons.iter().for_each(|&e| want(e, 300)),
            _ => {}
        }
    }
    for block in list {
        match block {
            Block::Alert { icons, body, .. } => {
                for &e in icons {
                    out.entry(e).or_insert(300);
                }
                wanted(page, body, out);
            }
            Block::Boxed(body) | Block::Gate { body, .. } => wanted(page, body, out),
            Block::Test(t) => {
                wanted(page, &t.body, out);
                t.answers.iter().for_each(|a| wanted(page, &a.result, out));
            }
            Block::Tracks { automated, manual, .. } => {
                wanted(page, automated, out);
                wanted(page, manual, out);
            }
            Block::Table(t) => {
                for cell in t.rows.iter().flatten() {
                    wanted(page, &cell.blocks, out);
                }
            }
            _ => {}
        }
    }
}

/// Draw them all, several at a time: a parts page can have well over a hundred.
fn pictures(manual: &Manual, page: &Page) -> HashMap<usize, Raster> {
    let mut want = HashMap::new();
    wanted(page, &page.blocks, &mut want);
    let want: Vec<(usize, u32)> = want.into_iter().collect();
    let next = AtomicUsize::new(0);
    let done = Mutex::new(HashMap::new());
    let hands = std::thread::available_parallelism().map_or(2, |n| n.get()).clamp(1, 8);
    std::thread::scope(|scope| {
        for _ in 0..hands.min(want.len()) {
            scope.spawn(|| {
                while let Some(&(entry, width)) = want.get(next.fetch_add(1, Ordering::Relaxed)) {
                    if let Some(r) = rasterize(manual, entry, width) {
                        if let Ok(mut done) = done.lock() {
                            done.insert(entry, r);
                        }
                    }
                }
            });
        }
    });
    done.into_inner().unwrap_or_default()
}

// ---- the file ----------------------------------------------------------------

/// The paper's width and height in points for the chosen size and direction.
fn paper(print: &PrintOptions) -> (f32, f32) {
    let (w, h) = match print.paper.as_str() {
        "Legal" => (612.0, 1008.0),
        "Tabloid" => (792.0, 1224.0),
        _ => (612.0, 792.0),
    };
    if print.landscape {
        (h, w)
    } else {
        (w, h)
    }
}

/// Numbers the check boxes of tests so the printed text can refer to them.
fn number_boxes(list: &[Block], out: &mut HashMap<String, usize>) {
    for block in list {
        match block {
            Block::Test(t) => {
                let n = out.len() + 1;
                out.entry(t.id.clone()).or_insert(n);
                number_boxes(&t.body, out);
            }
            Block::Alert { body, .. } | Block::Boxed(body) | Block::Gate { body, .. } => {
                number_boxes(body, out)
            }
            _ => {}
        }
    }
}

/// Writes one drawing instruction into the PDF page content.
fn draw(content: &mut Content, op: &Op, high: f32) {
    match op {
        Op::Text { x, y, size, piece, colour, italic } => {
            let bytes: Vec<u8> = piece.glyphs.iter().flat_map(|g| g.to_be_bytes()).collect();
            let name = format!("F{}", piece.font);
            let lean = if *italic { 0.21 } else { 0.0 };
            content.set_fill_rgb(colour[0], colour[1], colour[2]);
            content.begin_text();
            content.set_font(Name(name.as_bytes()), *size);
            content.set_text_matrix([1.0, 0.0, lean, 1.0, *x, high - y]);
            content.show(Str(&bytes));
            content.end_text();
        }
        Op::Fill { x, y, w, h, colour } => {
            content.set_fill_rgb(colour[0], colour[1], colour[2]);
            content.rect(*x, high - y - h, *w, *h);
            content.fill_nonzero();
        }
        Op::Stroke { from, to, width, colour } => {
            content.set_stroke_rgb(colour[0], colour[1], colour[2]);
            content.set_line_width(*width);
            content.move_to(from.0, high - from.1);
            content.line_to(to.0, high - to.1);
            content.stroke();
        }
        Op::Image { x, y, w, h, entry } => {
            let name = format!("I{entry}");
            content.save_state();
            content.transform([*w, 0.0, 0.0, *h, *x, high - y - h]);
            content.x_object(Name(name.as_bytes()));
            content.restore_state();
        }
    }
}

/// Small words that start at `x`, or end there when `right`.
fn placed(fonts: &mut Fonts, text: &str, x: f32, y: f32, right: bool) -> Vec<Op> {
    let long = fonts.width(text, false, 8.0);
    let left = if right { x - long } else { x };
    centred(fonts, text, false, 8.0, left + long / 2.0, y)
}

/// Words centred on a point, as the marking and page numbers are set.
fn centred(fonts: &mut Fonts, text: &str, bold: bool, size: f32, x: f32, y: f32) -> Vec<Op> {
    let mut at = x - fonts.width(text, bold, size) / 2.0;
    fonts
        .shape(text, bold, size)
        .into_iter()
        .map(|piece| {
            let w = piece.width;
            let op = Op::Text { x: at, y, size, piece, colour: INK, italic: false };
            at += w;
            op
        })
        .collect()
}

/// The publication's watermark, large and pale across the sheet.
fn watermark(content: &mut Content, fonts: &mut Fonts, text: &str, wide: f32, high: f32) {
    let text = text.trim();
    if text.is_empty() {
        return;
    }
    let lines: Vec<&str> = match text.rfind(' ') {
        Some(i) if text.len() > 9 => vec![&text[..i], &text[i + 1..]],
        _ => vec![text],
    };
    let size = wide / 8.0;
    let (sin, cos) = 0.7f32.sin_cos();
    content.save_state();
    content.set_parameters(Name(b"Pale"));
    content.set_fill_rgb(0.47, 0.47, 0.47);
    for (i, line) in lines.iter().enumerate() {
        let long = fonts.width(line, false, size);
        let along = -long / 2.0;
        let up = ((lines.len() - 1) as f32 / 2.0 - i as f32) * size * 1.15 - size * 0.35;
        let mut x = wide / 2.0 + along * cos - up * sin;
        let mut y = high / 2.0 + along * sin + up * cos;
        for piece in fonts.shape(line, false, size) {
            let bytes: Vec<u8> = piece.glyphs.iter().flat_map(|g| g.to_be_bytes()).collect();
            let name = format!("F{}", piece.font);
            content.begin_text();
            content.set_font(Name(name.as_bytes()), size);
            content.set_text_matrix([cos, sin, -sin, cos, x, y]);
            content.show(Str(&bytes));
            content.end_text();
            x += piece.width * cos;
            y += piece.width * sin;
        }
    }
    content.restore_state();
}

/// The page as the bytes of a PDF file.
pub fn pdf(
    manual: &Manual,
    page: &Page,
    title: &str,
    print: &PrintOptions,
) -> Result<Vec<u8>, String> {
    render(Some(manual), page, title, print, None)
}

/// What is on the screen now, as a one-sheet PDF (MIL-STD-40051E "print screen"): the
/// picture of the window `rgb` (`w` by `h`, three bytes a pixel), set on a landscape sheet
/// with the page's control marking, the manual's watermark and the same header and footer.
pub fn screen_pdf(
    manual: Option<&Manual>,
    marking: &str,
    title: &str,
    rgb: Vec<u8>,
    w: u32,
    h: u32,
    print: &PrintOptions,
) -> Result<Vec<u8>, String> {
    if rgb.len() != (w as usize) * (h as usize) * 3 || w == 0 || h == 0 {
        return Err("the screen could not be read".to_string());
    }
    let page = Page { marking: marking.to_string(), ..Default::default() };
    let print = PrintOptions { landscape: true, ..print.clone() };
    let raster = Raster { w, h, gray: false, data: pack(&rgb) };
    render(manual, &page, title, &print, Some(raster))
}

/// The key the picture of the screen has among a sheet's pictures.
const SCREEN: usize = usize::MAX;

/// Makes the PDF of a page, or of a picture of the screen when `screen` is given.
fn render(
    manual: Option<&Manual>,
    page: &Page,
    title: &str,
    print: &PrintOptions,
    screen: Option<Raster>,
) -> Result<Vec<u8>, String> {
    let (wide, high) = paper(print);
    let width = wide - 2.0 * MARGIN;
    let (top, bottom) = (TOP, high - BOTTOM);
    let mut drawn = match manual {
        Some(m) => pictures(m, page),
        None => HashMap::new(),
    };
    let on_screen = screen.is_some();
    if let Some(r) = screen {
        drawn.insert(SCREEN, r);
    }
    let files = font_files();
    let mut boxes = HashMap::new();
    number_boxes(&page.blocks, &mut boxes);
    let mut layout = Layout {
        fonts: Fonts::new(&files)?,
        frames: Vec::new(),
        inside: Vec::new(),
        pictures: &drawn,
        page,
        room: bottom - top,
        boxes,
        tables: 0,
        out: Vec::new(),
        depth: 0,
    };
    if !page.banner.is_empty() {
        let banner = Block::Banner { label: page.banner.clone(), start: true };
        layout.block(&banner, MARGIN, width, false);
    }
    if on_screen {
        let room = layout.room;
        layout.picture(SCREEN, MARGIN, width, room - 20.0, &[]);
    }
    layout.blocks(&page.blocks, MARGIN, width, false);
    // The last sheet says where the work package ends.
    if !page.blocks.is_empty() {
        layout.space(GAP);
        layout.plain("End of work package", Style { center: true, ..BOLD }, MARGIN, width, false);
    }
    let items = std::mem::take(&mut layout.out);
    let sheets = paginate(items, top, bottom);
    let Layout { mut fonts, frames, .. } = layout;

    let mut next = 1;
    let mut id = move || {
        let r = Ref::new(next);
        next += 1;
        r
    };
    let (catalog, tree, info, pale) = (id(), id(), id(), id());
    let font_ids: Vec<Ref> = fonts.0.iter().map(|_| id()).collect();
    let image_ids: HashMap<usize, Ref> = drawn.keys().map(|&e| (e, id())).collect();
    let sheet_ids: Vec<(Ref, Ref)> = sheets.iter().map(|_| (id(), id())).collect();

    let mut pdf = Pdf::new();
    pdf.catalog(catalog).pages(tree);
    pdf.pages(tree)
        .kids(sheet_ids.iter().map(|s| s.0))
        .count(sheet_ids.len() as i32);
    pdf.document_info(info).title(TextStr(title)).producer(TextStr("NexTM"));
    pdf.ext_graphics(pale).non_stroking_alpha(0.3);

    let heading = match manual {
        Some(m) if on_screen => format!("{}  —  Screen print  —  {title}", m.dataset.id),
        Some(m) => format!("{}  —  {title}", m.dataset.id),
        None => format!("Screen print  —  {title}"),
    };
    let mark = manual.map(|m| m.dataset.watermark.as_str()).unwrap_or("");
    let count = sheets.len();
    let printed = chrono::Local::now().format("%Y-%m-%d %H:%M").to_string();
    for (n, (sheet, &(page_id, content_id))) in sheets.iter().zip(&sheet_ids).enumerate() {
        let mut content = Content::new();
        watermark(&mut content, &mut fonts, mark, wide, high);
        let mut ops = Vec::new();
        if !page.marking.is_empty() {
            ops.extend(centred(&mut fonts, &page.marking, true, 12.0, wide / 2.0, 24.0));
            ops.extend(centred(&mut fonts, &page.marking, true, 12.0, wide / 2.0, high - 18.0));
        }
        // The running heading, cut short if the title is very long.
        let mut short = heading.clone();
        while fonts.width(&short, false, 8.0) > width && short.chars().count() > 8 {
            let keep = short.chars().count() - 5;
            short = short.chars().take(keep).collect::<String>() + "…";
        }
        ops.extend(centred(&mut fonts, &short, false, 8.0, wide / 2.0, 41.0));
        ops.push(Op::Stroke { from: (MARGIN, 46.0), to: (wide - MARGIN, 46.0), width: 0.5, colour: INK });
        let number = format!("Page {} of {count}", n + 1);
        ops.extend(centred(&mut fonts, &number, false, 8.0, wide / 2.0, high - 34.0));
        // Work package number, the change this sheet carries bars for, the time of printing
        // and the reminder to destroy the copy (MIL-STD-40051E A.5.1.10).
        if !page.wp_no.is_empty() {
            ops.extend(placed(&mut fonts, &format!("WP {}", page.wp_no), MARGIN, high - 34.0, false));
        }
        let barred = sheet.ops.iter().any(|o| matches!(o, Op::Stroke { from, .. } if from.0 == BAR_X));
        if barred {
            let text = format!("Change {}", page.change_no);
            ops.extend(placed(&mut fonts, &text, wide - MARGIN, high - 34.0, true));
        }
        ops.extend(placed(&mut fonts, "Printed copy: destroy after use", MARGIN, high - 26.0, false));
        ops.extend(placed(&mut fonts, &format!("Printed {printed}"), wide - MARGIN, high - 26.0, true));
        for op in sheet.ops.iter().chain(&ops) {
            draw(&mut content, op, high);
        }
        for (&i, &(from, to)) in &sheet.frames {
            let f = &frames[i];
            // Where a border runs on to another sheet it stands clear of the
            // words; the outer of two nested ones stands further out.
            let clear = if f.line < 2.0 { 7.0 } else { 5.0 };
            let goes = |s: Option<&Sheet>| s.is_some_and(|s| s.frames.contains_key(&i));
            let from = if goes(n.checked_sub(1).and_then(|p| sheets.get(p))) { from - clear } else { from };
            let to = if goes(sheets.get(n + 1)) { to + clear } else { to };
            content.set_stroke_rgb(f.colour[0], f.colour[1], f.colour[2]);
            content.set_line_width(f.line);
            let half = f.line / 2.0;
            content.rect(f.x + half, high - to + half, f.w - f.line, to - from - f.line);
            content.stroke();
        }
        pdf.stream(content_id, &pack(&content.finish())).filter(Filter::FlateDecode);

        let mut writer = pdf.page(page_id);
        writer
            .parent(tree)
            .media_box(Rect::new(0.0, 0.0, wide, high))
            .contents(content_id);
        let mut resources = writer.resources();
        let mut list = resources.fonts();
        for (i, r) in font_ids.iter().enumerate() {
            if !fonts.0[i].chars.is_empty() {
                list.pair(Name(format!("F{i}").as_bytes()), *r);
            }
        }
        list.finish();
        let mut list = resources.x_objects();
        for op in &sheet.ops {
            // Cells are already flattened into the sheet's own list.
            if let Op::Image { entry, .. } = op {
                if let Some(r) = image_ids.get(entry) {
                    list.pair(Name(format!("I{entry}").as_bytes()), *r);
                }
            }
        }
        list.finish();
        resources.ext_g_states().pair(Name(b"Pale"), pale);
    }

    for (&entry, r) in &image_ids {
        let raster = &drawn[&entry];
        let mut image = pdf.image_xobject(*r, &raster.data);
        image.filter(Filter::FlateDecode);
        image.width(raster.w as i32).height(raster.h as i32).bits_per_component(8);
        if raster.gray {
            image.color_space().device_gray();
        } else {
            image.color_space().device_rgb();
        }
    }

    let system = SystemInfo { registry: Str(b"Adobe"), ordering: Str(b"Identity"), supplement: 0 };
    for (i, font) in fonts.0.iter().enumerate() {
        if font.chars.is_empty() {
            continue;
        }
        let (cid, descriptor, file, unicode) = (id(), id(), id(), id());
        let name = format!("NEXTM{}+Font{i}", (b'A' + i as u8) as char);
        let base = Name(name.as_bytes());
        pdf.type0_font(font_ids[i])
            .base_font(base)
            .encoding_predefined(Name(b"Identity-H"))
            .descendant_font(cid)
            .to_unicode(unicode);
        let scale = 1000.0 / font.face.units_per_em() as f32;
        let widths: Vec<f32> = font
            .used
            .remapped_gids()
            .map(|g| {
                font.face.glyph_hor_advance(ttf_parser::GlyphId(g)).unwrap_or(0) as f32 * scale
            })
            .collect();
        let mut writer = pdf.cid_font(cid);
        writer
            .subtype(CidFontType::Type2)
            .base_font(base)
            .system_info(system)
            .font_descriptor(descriptor)
            .cid_to_gid_map_predefined(Name(b"Identity"));
        writer.widths().consecutive(0, widths);
        writer.finish();
        let b = font.face.global_bounding_box();
        pdf.font_descriptor(descriptor)
            .name(base)
            .flags(FontFlags::NON_SYMBOLIC)
            .bbox(Rect::new(
                b.x_min as f32 * scale,
                b.y_min as f32 * scale,
                b.x_max as f32 * scale,
                b.y_max as f32 * scale,
            ))
            .italic_angle(0.0)
            .ascent(font.face.ascender() as f32 * scale)
            .descent(font.face.descender() as f32 * scale)
            .cap_height(font.face.capital_height().unwrap_or(font.face.ascender()) as f32 * scale)
            .stem_v(80.0)
            .font_file2(file);
        let part = subsetter::subset(font.data, 0, &font.used)
            .map_err(|e| format!("a font could not be put in the file: {e}"))?;
        let packed = pack(&part);
        let mut stream = pdf.stream(file, &packed);
        stream.filter(Filter::FlateDecode);
        stream.pair(Name(b"Length1"), part.len() as i32);
        stream.finish();
        // So that words can be found and copied in the reader.
        let mut map = UnicodeCmap::new(Name(b"Custom"), system);
        for (&glyph, &c) in &font.chars {
            map.pair(glyph, c);
        }
        pdf.stream(unicode, &map.finish());
    }
    Ok(pdf.finish())
}
