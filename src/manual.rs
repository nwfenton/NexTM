//! An opened manual and its prepared index. The index is built once per package
//! and saved, so opening again and searching are immediate.

use std::collections::{HashMap, HashSet};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

use crate::dataset::{self, Category, Dataset};
use crate::doc::{self, Block, BuildOpts, IdInfo, IdKind, Page, Refs};
use crate::package::{self, Package};
use crate::titles::{self, SubEntry};

// ---- Index file format ----

/// The first bytes of a saved index. Changing the file layout means changing this number,
/// so an old file is rebuilt instead of misread.
const MAGIC: &[u8] = b"TMIX0021";

/// Kinds of searchable text.
pub mod kind {
    pub const TITLE: u8 = 0;
    pub const HEADING: u8 = 1;
    pub const TEXT: u8 = 2;
    pub const WARNING: u8 = 3;
    pub const CAUTION: u8 = 4;
    pub const NOTE: u8 = 5;
    pub const TABLE: u8 = 6;
    pub const PART: u8 = 7;
    pub const FIGURE: u8 = 8;
    pub const DRAWING: u8 = 9;
    pub const COUNT: usize = 10;
    pub const LABELS: [&str; COUNT] = [
        "Title", "Heading", "Text", "Warning", "Caution", "Note", "Table", "Parts data",
        "Figure title", "Words in drawing",
    ];
}

// ---- The search index ----

/// What the index knows about one document (page) of the package.
#[derive(Debug, Clone, Default)]
pub struct DocMeta {
    /// Normalized package path.
    pub path: String,
    pub title: String,
    /// "WP 0002", empty for unnumbered documents.
    pub wp: String,
    pub wpid: String,
    /// The document id that notes name the page by.
    pub docid: String,
    pub category: u8,
    /// Maintenance level, e.g. "operator" or "maintainer".
    pub level: String,
    /// First table-of-contents node, or u32::MAX.
    pub toc: u32,
    /// The fold-outs the contents list shows under this document.
    pub subs: Vec<SubEntry>,
}

/// One piece of searchable text: which document and block it came from, its kind, and where
/// it sits in the index's text.
#[derive(Debug, Clone, Copy)]
pub struct Segment {
    pub doc: u32,
    pub block: u32,
    pub kind: u8,
    pub start: u32,
    pub len: u32,
}

/// The prepared index of a whole manual: its documents, ids, all the text (and a
/// lower-cased copy for matching), and the list of text segments.
#[derive(Default)]
pub struct Index {
    pub docs: Vec<DocMeta>,
    pub ids: Vec<(String, IdInfo)>,
    /// All text, and the same bytes with ASCII lower-cased for matching.
    pub text: String,
    pub lower: String,
    pub segments: Vec<Segment>,
    /// (picture, the page that shows it), for links from one drawing to another.
    pub drawings: Vec<(u32, u32)>,
}

impl Index {
    /// The text of one segment.
    pub fn segment_text(&self, s: &Segment) -> &str {
        &self.text[s.start as usize..(s.start + s.len) as usize]
    }
}

/// Progress of a running index build.
#[derive(Default)]
pub struct Progress {
    pub done: AtomicUsize,
    pub total: AtomicUsize,
    pub stage: Mutex<&'static str>,
}

/// The steps of preparing a manual, in the order they run.
pub const STAGES: [&str; 4] =
    ["Opening", "Reading work packages", "Indexing text", "Reading words in drawings"];

/// One step of preparing a manual, as the progress screen shows it.
pub struct Step {
    pub name: &'static str,
    pub fraction: f32,
    pub state: String,
}

impl Progress {
    /// Every step: those done, the one running and those still to come.
    pub fn steps(&self) -> Vec<Step> {
        let stage = *self.stage.lock().unwrap();
        let running = STAGES.iter().position(|s| *s == stage).unwrap_or(0);
        let done = self.done.load(Ordering::Relaxed);
        let total = self.total.load(Ordering::Relaxed).max(1);
        STAGES
            .iter()
            .enumerate()
            .map(|(i, &name)| {
                let (fraction, state) = match i.cmp(&running) {
                    std::cmp::Ordering::Less => (1.0, "Done".to_string()),
                    // Opening is one piece of work with nothing to count.
                    std::cmp::Ordering::Equal if total == 1 => (0.0, "Working".to_string()),
                    std::cmp::Ordering::Equal => {
                        (done as f32 / total as f32, format!("{done} of {total}"))
                    }
                    std::cmp::Ordering::Greater => (0.0, "Waiting".to_string()),
                };
                Step { name, fraction, state }
            })
            .collect()
    }

    /// Starts a new stage of indexing and resets its counter.
    fn start(&self, stage: &'static str, total: usize) {
        *self.stage.lock().unwrap() = stage;
        self.done.store(0, Ordering::Relaxed);
        self.total.store(total.max(1), Ordering::Relaxed);
    }
}

// ---- Building the index ----

/// Runs `f` over all items on several threads, in order of result, counting finished ones for the progress bar.
fn par_map<T: Sync, R: Send>(
    items: &[T],
    progress: &Progress,
    f: impl Fn(usize, &T) -> R + Sync,
) -> Vec<R> {
    let next = AtomicUsize::new(0);
    let results: Mutex<Vec<(usize, R)>> = Mutex::new(Vec::with_capacity(items.len()));
    let threads = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(4)
        .clamp(1, 12);
    std::thread::scope(|s| {
        for _ in 0..threads {
            s.spawn(|| loop {
                let i = next.fetch_add(1, Ordering::Relaxed);
                if i >= items.len() {
                    break;
                }
                let r = f(i, &items[i]);
                results.lock().unwrap().push((i, r));
                progress.done.fetch_add(1, Ordering::Relaxed);
            });
        }
    });
    let mut v = results.into_inner().unwrap();
    v.sort_by_key(|x| x.0);
    v.into_iter().map(|x| x.1).collect()
}

/// What the first pass learns about a file: root element, title, work-package id, document id.
struct First {
    root: String,
    title: String,
    wpid: String,
    docid: String,
    level: String,
    work_package: bool,
    numbered: bool,
    /// A number the file states for itself.
    wpseq: String,
    /// Marked as inserted by a change.
    inserted: bool,
    subs: Vec<SubEntry>,
    ids: Vec<(String, IdKind, String)>,
}

/// True for folders that hold templates (DTDs, style sheets), which are not manual pages.
fn is_support_folder(path: &str) -> bool {
    // DTD and stylesheet folders hold templates, not manual content.
    path.split('/').rev().skip(1).any(|p| {
        p == "dtd" || p.starts_with("40051") || p == "cstyle" || p.starts_with("cstyle-")
            || p == "tagtemplates" || p == "boilerplate" || p == "support"
    })
}

/// First pass over one file: reads just enough to tell whether it is a page and what it is.
fn first_pass(pkg: &Package, path: &str) -> Option<First> {
    if package::extension(path) != "xml" {
        return None;
    }
    let bytes = pkg.read_path(path)?;
    let xml = doc::parse_entry(pkg, path, &bytes);
    let refs = Refs::default();
    let opts = BuildOpts { pkg, path, refs: &refs, doc: 0, active: None, labels: &[] };
    let page = doc::build(&xml, &opts);
    let root = &xml.root;
    let info = root.child("wpidinfo");
    let title = titles::document_title(root);
    let level = info
        .and_then(|i| i.child("maintlvl"))
        .and_then(|m| m.attr("level"))
        .unwrap_or("")
        .to_string();
    Some(First {
        root: root.name.clone(),
        title,
        wpid: root.attr("wpno").unwrap_or("").to_string(),
        docid: document_id(root),
        level,
        work_package: dataset::is_work_package(root),
        numbered: titles::is_numbered(root),
        wpseq: root.attr("wpseq").unwrap_or("").trim().to_string(),
        inserted: matches!(root.attr("insertwp"), Some("yes" | "1"))
            && root.attr("chngno").is_some(),
        subs: titles::sub_entries(root),
        ids: page.ids,
    })
}

/// The original's document id: "docid" (with the publication type) in 38784
/// files, else the work package number, else the root id. Empty when the file
/// has none of these and its path serves instead.
fn document_id(root: &crate::xml::Elem) -> String {
    if let Some(id) = root.attr("docid") {
        let kind = root.child("doctype").and_then(|d| d.attr("pubtype")).unwrap_or("");
        return format!("{} {id}", kind.to_uppercase());
    }
    root.attr("wpno").or_else(|| root.attr("id")).unwrap_or("").to_string()
}

/// Collect searchable text from display blocks.
fn gather(
    blocks: &[Block],
    page: &Page,
    top: Option<u32>,
    inside: u8,
    out: &mut Vec<(u32, u8, String)>,
) {
    for (i, b) in blocks.iter().enumerate() {
        let at = top.unwrap_or(i as u32);
        let mut push = |k: u8, s: String| {
            let s = s.split_whitespace().collect::<Vec<_>>().join(" ");
            if !s.is_empty() {
                out.push((at, k, s));
            }
        };
        let pick = |own: u8| if inside == kind::TEXT { own } else { inside };
        match b {
            Block::Title { runs, .. } | Block::Heading { runs, .. } => {
                push(pick(kind::HEADING), doc::plain(runs))
            }
            Block::Para { runs, .. } => push(inside, doc::plain(runs)),
            Block::Alert { kind: k, body, .. } => {
                let k = match k {
                    doc::AlertKind::Warning => kind::WARNING,
                    doc::AlertKind::Caution => kind::CAUTION,
                    doc::AlertKind::Note => kind::NOTE,
                };
                gather(body, page, Some(at), k, out);
            }
            Block::Boxed(body) => gather(body, page, Some(at), inside, out),
            Block::Test(t) => {
                gather(&t.body, page, Some(at), inside, out);
                for a in &t.answers {
                    gather(&a.result, page, Some(at), inside, out);
                }
            }
            Block::Gate { body, .. } => gather(body, page, Some(at), inside, out),
            Block::Tracks { automated, manual, .. } => {
                gather(automated, page, Some(at), inside, out);
                gather(manual, page, Some(at), inside, out);
            }
            Block::Ask(a) => {
                push(inside, doc::plain(&a.prompt));
                push(inside, a.choices.join(" | "));
            }
            Block::Table(t) => {
                for row in &t.rows {
                    // A row is one unit, so words in neighbouring cells match together.
                    let mut cells = Vec::new();
                    for c in row {
                        let mut sub = Vec::new();
                        gather(&c.blocks, page, Some(at), pick(kind::TABLE), &mut sub);
                        cells.extend(sub);
                    }
                    for k in [kind::WARNING, kind::CAUTION, kind::NOTE, kind::TABLE] {
                        let line: Vec<&str> = cells
                            .iter()
                            .filter(|c| c.1 == k)
                            .map(|c| c.2.as_str())
                            .collect();
                        if !line.is_empty() {
                            out.push((at, k, line.join(" | ")));
                        }
                    }
                }
            }
            Block::Part(p) => push(
                kind::PART,
                format!(
                    "{} | NSN {} | P/N {} | CAGEC {} | SMR {} | UOC {} | QTY {}{}",
                    p.description,
                    p.nsn,
                    p.partno,
                    p.cagec,
                    p.smr,
                    p.uoc,
                    p.qty,
                    p.more
                        .iter()
                        .map(|(label, runs)| format!(" | {label} {}", doc::plain(runs)))
                        .collect::<String>()
                ),
            ),
            Block::Figure(f) => {
                if let Some(fig) = page.figures.get(*f) {
                    push(kind::FIGURE, format!("Figure {}. {}", fig.number, fig.title));
                }
            }
            _ => {}
        }
    }
}

/// What the second pass takes from a page: its texts, drawings and figure count.
struct Second {
    texts: Vec<(u32, u8, String)>,
    graphics: Vec<(u32, usize)>,
    /// Every picture a figure of the page holds, and how many figures it has.
    shown: Vec<usize>,
    figures: usize,
}

impl Index {
    /// Builds the index for a package: first pass over every file, then each page is built and
    /// its text, figures and drawing words are added, with progress reported as it goes.
    pub fn build(pkg: &Package, ds: &Dataset, progress: &Progress) -> Index {
        // Documents: table-of-contents order first, then other work packages.
        let order = ds.reading_order();
        let mut paths: Vec<String> = Vec::new();
        let mut toc_of: Vec<u32> = Vec::new();
        let mut toc_title: Vec<String> = Vec::new();
        let mut seen = HashSet::new();
        for &n in &order {
            if let Some(p) = &ds.toc[n].path {
                if seen.insert(p.clone()) {
                    paths.push(p.clone());
                    toc_of.push(n as u32);
                    toc_title.push(ds.toc[n].title.clone());
                }
            }
        }
        let in_toc = paths.len();
        for e in &pkg.entries {
            let p = package::normalize(&e.path);
            if package::extension(&p) == "xml" && !is_support_folder(&p) && p.contains('/')
                && seen.insert(p.clone())
            {
                paths.push(p);
                toc_of.push(u32::MAX);
                toc_title.push(String::new());
            }
        }

        progress.start("Reading work packages", paths.len());
        let firsts = par_map(&paths, progress, |_, p| first_pass(pkg, p));

        // Numbers run in contents order, counting every place an entry appears.
        let by_path: HashMap<&str, usize> =
            paths.iter().enumerate().map(|(i, p)| (p.as_str(), i)).collect();
        let mut numbers = vec![String::new(); paths.len()];
        let mut counter = 0u32;
        let mut inserted = 0u32;
        for &n in &order {
            let node = &ds.toc[n];
            let Some(&i) = node.path.as_deref().and_then(|p| by_path.get(p)) else { continue };
            let Some(f) = &firsts[i] else { continue };
            if !f.wpseq.is_empty() {
                let stated = f.wpseq.to_ascii_uppercase().starts_with("WP");
                numbers[i] =
                    if stated { f.wpseq.clone() } else { format!("WP {}", f.wpseq) };
            } else if f.numbered && f.inserted {
                // Added by a change: numbered after the one before it.
                inserted += 1;
                numbers[i] = format!("WP {counter:04}.{inserted}");
            } else if f.numbered {
                counter = if node.restart { 1 } else { counter + 1 };
                inserted = 0;
                numbers[i] = format!("WP {counter:04}");
            }
        }

        let mut docs = Vec::new();
        let mut ids = Vec::new();
        let mut sources = Vec::new();
        for (i, first) in firsts.into_iter().enumerate() {
            let path = &paths[i];
            // Outside the contents list only real work packages are kept.
            if i >= in_toc && !first.as_ref().is_some_and(|f| f.work_package) {
                continue;
            }
            let doc_index = docs.len() as u32;
            let mut meta = DocMeta {
                path: path.clone(),
                title: toc_title[i].clone(),
                category: Category::Other as u8,
                toc: toc_of[i],
                ..Default::default()
            };
            if let Some(f) = first {
                if !f.title.is_empty() {
                    meta.title = f.title;
                }
                meta.category = Category::of_root(&f.root) as u8;
                meta.level = f.level;
                meta.wpid = f.wpid;
                meta.docid = f.docid;
                meta.wp = std::mem::take(&mut numbers[i]);
                meta.subs = f.subs;
                for (id, k, num) in f.ids {
                    ids.push((id, IdInfo { doc: doc_index, kind: k, num }));
                }
            }
            if meta.title.is_empty() {
                meta.title = package::file_name(path).to_string();
            }
            if meta.docid.is_empty() {
                meta.docid = path.clone();
            }
            sources.push(path.clone());
            docs.push(meta);
        }

        // Titles that quote a code now that every definition is known.
        let terms: HashMap<&str, String> = ids
            .iter()
            .map(|(id, i)| {
                let text = match i.kind {
                    IdKind::Figure => format!("Figure {}", i.num),
                    IdKind::Table => format!("Table {}", i.num),
                    _ => i.num.clone(),
                };
                (id.as_str(), text)
            })
            .collect();
        let term = |id: &str| terms.get(id).map(String::as_str);
        for d in &mut docs {
            titles::fill_terms(&mut d.title, term);
            for s in &mut d.subs {
                titles::fill_terms(&mut s.title, term);
            }
        }
        drop(terms);

        let mut index = Index { docs, ids, ..Default::default() };
        let refs = index.refs();

        progress.start("Indexing text", sources.len());
        let seconds = par_map(&sources, progress, |i, path| {
            let mut s =
                Second { texts: Vec::new(), graphics: Vec::new(), shown: Vec::new(), figures: 0 };
            if package::extension(path) != "xml" {
                return s;
            }
            let Some(bytes) = pkg.read_path(path) else { return s };
            let xml = doc::parse_entry(pkg, path, &bytes);
            let opts =
                BuildOpts { pkg, path, refs: &refs, doc: i as u32, active: None, labels: &[] };
            let page = doc::build(&xml, &opts);
            gather(&page.blocks, &page, None, kind::TEXT, &mut s.texts);
            s.figures = page.figures.len();
            s.shown = page.figures.iter().flat_map(|f| f.sheets.iter().filter_map(|x| x.1)).collect();
            for (at, b) in page.blocks.iter().enumerate() {
                if let Block::Figure(f) = b {
                    for (_, entry) in &page.figures[*f].sheets {
                        if let Some(e) = entry {
                            s.graphics.push((at as u32, *e));
                        }
                    }
                }
            }
            s
        });

        // Words inside drawings (callouts, labels).
        let mut wanted: Vec<usize> = seconds
            .iter()
            .flat_map(|s| s.graphics.iter().map(|g| g.1))
            .filter(|&e| {
                matches!(package::extension(&pkg.entries[e].path).as_str(), "cgm" | "svg")
            })
            .collect();
        wanted.sort_unstable();
        wanted.dedup();
        progress.start("Reading words in drawings", wanted.len());
        let words = par_map(&wanted, progress, |_, &e| {
            pkg.read(e)
                .ok()
                .map(|b| crate::media::drawing_words(&pkg.entries[e].path, &b))
                .unwrap_or_default()
        });
        let words: HashMap<usize, String> = wanted.into_iter().zip(words).collect();

        // A drawing is best seen on the page with the fewest other figures.
        let mut home: HashMap<usize, (usize, u32)> = HashMap::new();
        for (d, s) in seconds.iter().enumerate() {
            for &e in &s.shown {
                let this = (s.figures, d as u32);
                let best = home.entry(e).or_insert(this);
                *best = (*best).min(this);
            }
        }
        index.drawings = home.into_iter().map(|(e, (_, d))| (e as u32, d)).collect();
        index.drawings.sort_unstable();

        for (doc_index, s) in seconds.into_iter().enumerate() {
            let d = doc_index as u32;
            let m = &index.docs[doc_index];
            let title = if m.wp.is_empty() {
                m.title.clone()
            } else {
                format!("{} [{}]", m.title, m.wp)
            };
            index.add(d, 0, kind::TITLE, &title);
            for (block, k, text) in s.texts {
                index.add(d, block, k, &text);
            }
            for (block, e) in s.graphics {
                if let Some(w) = words.get(&e) {
                    index.add(d, block, kind::DRAWING, w);
                }
            }
        }
        index.lower = index.text.to_ascii_lowercase();
        index
    }

    /// Adds one piece of text to the index (ignored if empty or if the index is full).
    fn add(&mut self, doc: u32, block: u32, kind: u8, text: &str) {
        if text.is_empty() || self.text.len() + text.len() > u32::MAX as usize - 2 {
            return;
        }
        let start = self.text.len() as u32;
        self.text.push_str(text);
        self.segments.push(Segment { doc, block, kind, start, len: text.len() as u32 });
        // Keeps a match from running from one segment into the next.
        self.text.push('\u{1}');
    }

    /// The cross-reference tables (work-package ids, labels, titles) made from the index.
    pub fn refs(&self) -> Refs {
        let mut r = Refs::default();
        for (i, d) in self.docs.iter().enumerate() {
            if !d.wpid.is_empty() {
                r.wpids.entry(d.wpid.to_ascii_lowercase()).or_insert(i as u32);
            }
            r.labels.push(d.wp.clone());
            r.titles.push(d.title.clone());
        }
        for (id, info) in &self.ids {
            r.ids.entry(id.clone()).or_insert_with(|| info.clone());
        }
        r
    }

    // ---- Saving and loading the index ----

    /// Writes the index to `file`.
    pub fn save(&self, file: &Path) -> std::io::Result<()> {
        if let Some(dir) = file.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let tmp = file.with_extension("part");
        let mut w = std::io::BufWriter::new(std::fs::File::create(&tmp)?);
        w.write_all(MAGIC)?;
        put_u32(&mut w, self.docs.len() as u32)?;
        for d in &self.docs {
            for s in [&d.path, &d.title, &d.wp, &d.wpid, &d.level, &d.docid] {
                put_str(&mut w, s)?;
            }
            put_u32(&mut w, d.category as u32)?;
            put_u32(&mut w, d.toc)?;
            put_u32(&mut w, d.subs.len() as u32)?;
            for s in &d.subs {
                put_str(&mut w, &s.title)?;
                put_str(&mut w, &s.anchor)?;
                put_u32(&mut w, s.depth as u32)?;
            }
        }
        put_u32(&mut w, self.ids.len() as u32)?;
        for (id, i) in &self.ids {
            put_str(&mut w, id)?;
            put_u32(&mut w, i.doc)?;
            put_u32(&mut w, i.kind as u32)?;
            put_str(&mut w, &i.num)?;
        }
        put_str(&mut w, &self.text)?;
        put_u32(&mut w, self.segments.len() as u32)?;
        for s in &self.segments {
            for v in [s.doc, s.block, s.kind as u32, s.start, s.len] {
                put_u32(&mut w, v)?;
            }
        }
        put_u32(&mut w, self.drawings.len() as u32)?;
        for &(entry, doc) in &self.drawings {
            put_u32(&mut w, entry)?;
            put_u32(&mut w, doc)?;
        }
        w.flush()?;
        drop(w);
        std::fs::rename(tmp, file)
    }

    /// Reads an index back from `file`; `None` if it is missing, damaged or from another version.
    pub fn load(file: &Path) -> Option<Index> {
        let data = std::fs::read(file).ok()?;
        let mut r = Reader(&data);
        if r.take(MAGIC.len())? != MAGIC {
            return None;
        }
        let mut ix = Index::default();
        for _ in 0..r.u32()? {
            let path = r.str()?;
            let title = r.str()?;
            let wp = r.str()?;
            let wpid = r.str()?;
            let level = r.str()?;
            let docid = r.str()?;
            let category = r.u32()? as u8;
            let toc = r.u32()?;
            let mut subs = Vec::new();
            for _ in 0..r.u32()? {
                let title = r.str()?;
                let anchor = r.str()?;
                subs.push(SubEntry { title, anchor, depth: r.u32()? as u8 });
            }
            ix.docs.push(DocMeta { path, title, wp, wpid, docid, category, level, toc, subs });
        }
        for _ in 0..r.u32()? {
            let id = r.str()?;
            let doc = r.u32()?;
            let kind = match r.u32()? {
                0 => IdKind::Figure,
                1 => IdKind::Table,
                2 => IdKind::Step,
                3 => IdKind::Item,
                _ => IdKind::Other,
            };
            let num = r.str()?;
            ix.ids.push((id, IdInfo { doc, kind, num }));
        }
        ix.text = r.str()?;
        for _ in 0..r.u32()? {
            let doc = r.u32()?;
            let block = r.u32()?;
            let kind = r.u32()? as u8;
            let start = r.u32()?;
            let len = r.u32()?;
            if (start as usize + len as usize) > ix.text.len() || doc as usize >= ix.docs.len() {
                return None;
            }
            ix.segments.push(Segment { doc, block, kind, start, len });
        }
        for _ in 0..r.u32()? {
            ix.drawings.push((r.u32()?, r.u32()?));
        }
        ix.lower = ix.text.to_ascii_lowercase();
        Some(ix)
    }
}

/// Writes a 32-bit number, low byte first.
fn put_u32(w: &mut impl Write, v: u32) -> std::io::Result<()> {
    w.write_all(&v.to_le_bytes())
}

/// Writes a string as its length then its bytes.
fn put_str(w: &mut impl Write, s: &str) -> std::io::Result<()> {
    put_u32(w, s.len() as u32)?;
    w.write_all(s.as_bytes())
}

/// Reads back what `put_u32` and `put_str` wrote, stopping safely at the end of the data.
struct Reader<'a>(&'a [u8]);

impl<'a> Reader<'a> {
    /// Takes the next `n` bytes.
    fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        if self.0.len() < n {
            return None;
        }
        let (a, b) = self.0.split_at(n);
        self.0 = b;
        Some(a)
    }
    /// Reads a 32-bit number.
    fn u32(&mut self) -> Option<u32> {
        let mut b = [0u8; 4];
        self.take(4)?.read_exact(&mut b).ok()?;
        Some(u32::from_le_bytes(b))
    }
    /// Reads a string.
    fn str(&mut self) -> Option<String> {
        let n = self.u32()? as usize;
        String::from_utf8(self.take(n)?.to_vec()).ok()
    }
}

/// Where the prepared index of a package file is kept. The name changes when
/// the package changes.
pub fn index_file(data_dir: &Path, package: &Path) -> PathBuf {
    let meta = std::fs::metadata(package).ok();
    let size = meta.as_ref().map(|m| m.len()).unwrap_or(0);
    let time = meta
        .and_then(|m| m.modified().ok())
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_secs())
        .unwrap_or(0);
    // FNV-1a over path, size and time.
    let mut h: u64 = 0xcbf29ce484222325;
    for b in package
        .to_string_lossy()
        .to_lowercase()
        .bytes()
        .chain(size.to_le_bytes())
        .chain(time.to_le_bytes())
    {
        h = (h ^ b as u64).wrapping_mul(0x100000001b3);
    }
    data_dir.join("index").join(format!("{h:016x}.tmix"))
}

/// "TERM: meaning" of the term entry with this id, found anywhere below `e`.
fn term_entry(e: &crate::xml::Elem, id: &str) -> Option<String> {
    if e.name == "term.def" && e.attr("id") == Some(id) {
        let term = e.child("term")?.text();
        let meaning = e.child("def").map(|d| d.text()).unwrap_or_default();
        let words: Vec<&str> = meaning.split_whitespace().collect();
        let meaning = words.join(" ");
        if meaning.is_empty() {
            return None;
        }
        // A long definition is cut at a word, so the pop-up stays small.
        let mut text = format!("{}: {meaning}", term.trim());
        if text.chars().count() > 600 {
            text = text.chars().take(600).collect::<String>();
            if let Some(at) = text.rfind(' ') {
                text.truncate(at);
            }
            text.push('…');
        }
        return Some(text);
    }
    e.elements().find_map(|c| term_entry(c, id))
}

/// Where a click on a drawing goes.
#[derive(Debug, PartialEq, Eq)]
pub enum Target {
    /// A page, optionally at an element id.
    Page(u32, Option<String>),
    /// A picture, optionally at one of its named places.
    Drawing(usize, Option<String>),
    /// Any other file of the package.
    File(usize),
    Web(String),
}

// ---- An opened manual ----

/// An opened manual: the package, its dataset description, its index and its cross-references.
pub struct Manual {
    pub pkg: Package,
    pub dataset: Dataset,
    pub index: Index,
    pub refs: Refs,
    /// applicability token -> label
    pub labels: Vec<(String, String)>,
    by_path: HashMap<String, u32>,
    /// Lower-cased document id (and, failing that, file name) to document.
    by_id: HashMap<String, u32>,
    /// What each defined term means, read from its page the first time it is asked for.
    definitions: std::sync::Mutex<HashMap<(u32, String), Option<String>>>,
}

impl Manual {
    /// Open a package, preparing (or loading) its index.
    pub fn open(file: &Path, data_dir: &Path, progress: &Progress) -> Result<Manual, String> {
        progress.start("Opening", 1);
        let pkg = Package::open(file).map_err(|e| e.to_string())?;
        let mut dataset = Dataset::load(&pkg)?;
        let cache = index_file(data_dir, file);
        let index = match Index::load(&cache) {
            Some(ix) => ix,
            None => {
                let ix = Index::build(&pkg, &dataset, progress);
                if let Err(e) = ix.save(&cache) {
                    eprintln!("could not save the search index: {e}");
                }
                ix
            }
        };
        dataset.add_sub_entries(index.docs.iter().map(|d| (d.path.as_str(), d.subs.as_slice())));
        let mut labels = Vec::new();
        dataset::config_labels(&dataset.configs, &mut labels);
        let refs = index.refs();
        let by_path = index
            .docs
            .iter()
            .enumerate()
            .map(|(i, d)| (d.path.clone(), i as u32))
            .collect();
        let mut by_id = HashMap::new();
        for (i, d) in index.docs.iter().enumerate() {
            by_id.entry(d.docid.to_lowercase()).or_insert(i as u32);
        }
        for (i, d) in index.docs.iter().enumerate() {
            let name = package::file_name(&d.path);
            let stem = name.rsplit_once('.').map_or(name, |n| n.0);
            by_id.entry(stem.to_lowercase()).or_insert(i as u32);
        }
        Ok(Manual { pkg, dataset, index, refs, labels, by_path, by_id, definitions: Default::default() })
    }

    /// The meaning of a defined term or abbreviation: "TERM: what it stands for".
    /// `id` is the element id of its entry in the page `doc`. Asked for when the
    /// pointer rests on the term, so the page is read once and the answer kept.
    pub fn definition(&self, doc: u32, id: &str) -> Option<String> {
        let key = (doc, id.to_string());
        if let Some(known) = self.definitions.lock().ok()?.get(&key) {
            return known.clone();
        }
        let path = &self.index.docs.get(doc as usize)?.path;
        let found = self.pkg.read_path(path).and_then(|bytes| {
            let xml = doc::parse_entry(&self.pkg, path, &bytes);
            term_entry(&xml.root, id)
        });
        if let Ok(mut known) = self.definitions.lock() {
            known.insert(key, found.clone());
        }
        found
    }

    /// The document with this package path.
    pub fn doc_by_path(&self, path: &str) -> Option<u32> {
        self.by_path.get(path).copied()
    }

    /// The page whose figures hold this picture.
    pub fn doc_showing(&self, entry: usize) -> Option<u32> {
        let list = &self.index.drawings;
        let at = list.binary_search_by_key(&(entry as u32), |d| d.0).ok()?;
        Some(list[at].1).filter(|&d| (d as usize) < self.index.docs.len())
    }

    /// What a link written inside the drawing `from` leads to.
    pub fn drawing_link(&self, from: usize, href: &str) -> Option<Target> {
        if ["http:", "https:", "mailto:"].iter().any(|p| href.starts_with(p)) {
            return Some(Target::Web(href.to_string()));
        }
        let (file, id) = href.split_once('#').unwrap_or((href, ""));
        let id = (!id.is_empty()).then(|| id.to_string());
        let entry = if file.is_empty() {
            from
        } else {
            let base = package::normalize(&self.pkg.entries.get(from)?.path);
            self.pkg.resolve(&base, file)?
        };
        let path = &self.pkg.entries.get(entry)?.path;
        if crate::media::is_picture(path) {
            return Some(Target::Drawing(entry, id));
        }
        Some(match self.doc_by_path(&package::normalize(path)) {
            Some(doc) => Target::Page(doc, id),
            None => Target::File(entry),
        })
    }

    /// The document a note names.
    pub fn doc_by_id(&self, id: &str) -> Option<u32> {
        self.by_id.get(&id.to_lowercase()).copied()
    }

    /// The document a contents-tree node shows.
    pub fn doc_of_toc(&self, node: usize) -> Option<u32> {
        self.dataset.toc[node].path.as_ref().and_then(|p| self.doc_by_path(p))
    }

    /// Title as shown in the page header.
    pub fn heading(&self, doc: u32) -> String {
        let d = &self.index.docs[doc as usize];
        if d.wp.is_empty() {
            d.title.clone()
        } else {
            format!("{} [{}]", d.title, d.wp)
        }
    }

    /// Label shown in the table of contents.
    pub fn toc_label(&self, node: usize) -> String {
        let n = &self.dataset.toc[node];
        if !n.title.is_empty() {
            return n.title.clone();
        }
        match self.doc_of_toc(node) {
            Some(d) => self.index.docs[d as usize].title.clone(),
            None => "Untitled".into(),
        }
    }

    /// "[WP 0001]" after a contents entry that has a number.
    pub fn toc_number(&self, node: usize) -> Option<&str> {
        if self.dataset.toc[node].sub {
            return None;
        }
        let d = self.doc_of_toc(node)?;
        Some(self.index.docs[d as usize].wp.as_str()).filter(|w| !w.is_empty())
    }

    /// Builds the page for a document, for the active configuration (or all if none).
    pub fn page(&self, doc: u32, active: Option<&HashSet<String>>) -> Page {
        let path = &self.index.docs[doc as usize].path;
        let Some(bytes) = self.pkg.read_path(path) else { return Page::default() };
        let xml = doc::parse_entry(&self.pkg, path, &bytes);
        let opts = BuildOpts {
            pkg: &self.pkg,
            path,
            refs: &self.refs,
            doc,
            active,
            labels: &self.labels,
        };
        doc::build(&xml, &opts)
    }

    /// Whether a TOC node (and its parents) applies to the configuration.
    pub fn toc_applies(&self, mut node: usize, active: Option<&HashSet<String>>) -> bool {
        let Some(active) = active else { return true };
        loop {
            let n = &self.dataset.toc[node];
            if !n.applic.is_empty()
                && !n.applic.split_whitespace().any(|t| {
                    active.contains(t) || !self.labels.iter().any(|(k, _)| k == t)
                })
            {
                return false;
            }
            match n.parent {
                Some(p) => node = p,
                None => return true,
            }
        }
    }

    /// All documents below a TOC node.
    pub fn docs_under(&self, node: usize) -> HashSet<u32> {
        let mut out = HashSet::new();
        let mut stack = vec![node];
        while let Some(n) = stack.pop() {
            if let Some(d) = self.doc_of_toc(n) {
                out.insert(d);
            }
            stack.extend(&self.dataset.toc[n].children);
        }
        out
    }

    /// "Troubleshooting › Operator" for a document.
    pub fn breadcrumb(&self, doc: u32) -> String {
        let mut node = self.index.docs[doc as usize].toc;
        if node == u32::MAX {
            return String::new();
        }
        let mut parts = Vec::new();
        while let Some(p) = self.dataset.toc[node as usize].parent {
            // The single top node repeats the manual's number.
            if self.dataset.toc[p].parent.is_some() || self.dataset.roots.len() > 1 {
                parts.push(self.toc_label(p));
            }
            node = p as u32;
        }
        parts.reverse();
        parts.join(" › ")
    }

    /// Top-level sections to offer as search limits.
    pub fn sections(&self) -> Vec<usize> {
        let top: &[usize] = if self.dataset.roots.len() == 1 {
            &self.dataset.toc[self.dataset.roots[0]].children
        } else {
            &self.dataset.roots
        };
        top.iter()
            .copied()
            .filter(|&n| !self.dataset.toc[n].children.is_empty())
            .collect()
    }
}
