//! Turns technical-manual XML (MIL-STD-40051 work packages and similar) into a
//! flat list of display blocks. The same blocks feed the page view, the search
//! index and the HTML export, so what you search is what you see.

use std::collections::{HashMap, HashSet};

use crate::package::Package;
use crate::walk;
use crate::xml::{self, Elem, Node};

// ---- What a page is made of ----

/// Where a click on a piece of text goes: another page, a figure or sheet, a line on this
/// page, a file in the package, or a web address.
#[derive(Debug, Clone)]
pub enum Link {
    /// Another document, optionally at an element id.
    Doc { doc: u32, anchor: Option<String> },
    /// A figure of this page.
    Figure(usize),
    /// An element on this page.
    Anchor(String),
    /// A numbered callout on the drawing of the figure with this id.
    Callout { figure: String, label: String },
    /// A web or mail address.
    Url(String),
    /// Another file in the package (a PDF, a picture, a video).
    File(usize),
}

/// A stretch of text with one look (bold, italic, a link). Pages are lists of runs.
#[derive(Debug, Clone, Default)]
pub struct Run {
    pub text: String,
    pub bold: bool,
    pub italic: bool,
    pub link: Option<Link>,
}

/// Text as a list of runs.
pub type Runs = Vec<Run>;

/// The runs joined as plain text, with the looks thrown away.
pub fn plain(runs: &[Run]) -> String {
    runs.iter().map(|r| r.text.as_str()).collect()
}

/// The three kinds of boxed notice in a manual.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AlertKind {
    Warning,
    Caution,
    Note,
}

/// One cell of a table: its first column, how many columns it covers, and what it holds.
#[derive(Debug, Clone)]
pub struct Cell {
    pub col: usize,
    pub span: usize,
    pub blocks: Vec<Block>,
    /// Part of the cell above: no line between them.
    pub joined: bool,
    pub center: bool,
}

/// A table: relative column widths, how many top rows are headings, and the rows.
#[derive(Debug, Clone, Default)]
pub struct Table {
    pub cols: Vec<f32>,
    pub head: usize,
    pub rows: Vec<Vec<Cell>>,
}

/// One line of a parts list (a figure item), with the data the cart and spreadsheet need.
#[derive(Debug, Clone, Default)]
pub struct Part {
    pub item: String,
    pub smr: String,
    pub nsn: String,
    pub cagec: String,
    pub partno: String,
    pub description: String,
    pub qty: String,
    pub uoc: String,
    pub applic: String,
    pub breakdown: Option<Link>,
    /// The description as it reads on the page, with its links.
    pub runs: Runs,
    /// REFDES and the other lines kept under a description.
    pub more: Vec<(&'static str, Runs)>,
    /// The figure or sheet each of the item's callouts is on.
    pub drawings: Vec<String>,
    /// The item's own element id, empty where it has none.
    pub id: String,
    /// The line of the list one assembly up that holds this part.
    pub nha: Option<Link>,
    /// Whether its source code lets it be ordered (see MECHANICS.md).
    pub orderable: bool,
}

/// One step of a guided troubleshooting page: what it shows, and the answers that lead on.
#[derive(Debug, Clone, Default)]
pub struct Test {
    pub id: String,
    pub body: Vec<Block>,
    pub answers: Vec<Answer>,
    pub origin: bool,
    pub end: bool,
}

/// One answer button of a troubleshooting step, and where it leads.
#[derive(Debug, Clone, Default)]
pub struct Answer {
    /// What the button says ("YES", "NO", a reading).
    pub label: String,
    /// The id of the block it leads to.
    pub to: String,
    /// The first numbered step there, named when every step is on show.
    pub step: String,
    /// What the file says beside the answer, shown once it is given.
    pub result: Vec<Block>,
}

/// A question of an interactive diagnostic test.
#[derive(Debug, Clone, Default)]
pub struct Ask {
    pub gate: u32,
    pub prompt: Runs,
    pub choices: Vec<String>,
    /// Several may be ticked before they are sent.
    pub multiple: bool,
    /// The answer is typed in.
    pub fill: bool,
}

/// One piece of a page, drawn top to bottom: headings, paragraphs, steps, tables, figures,
/// notices, banners and so on. The page view, search and HTML export all read these.
#[derive(Debug, Clone)]
pub enum Block {
    /// Marks the position of an element id for links.
    Anchor(String),
    /// level 0 = centred page heading, 1 = section, 2 = sub-heading.
    Title { runs: Runs, level: u8, center: bool },
    /// The title of a numbered paragraph: its own label, and the label of an
    /// untitled paragraph above it that shares the line.
    Heading { runs: Runs, indent: u8, label: String, outer: String },
    Para { runs: Runs, indent: u8, label: String, center: bool },
    Rule,
    Banner { label: String, start: bool },
    Alert { kind: AlertKind, icons: Vec<usize>, body: Vec<Block>, indent: u8 },
    /// Hazard pictures further down a warning, above the text they belong to.
    Icons(Vec<usize>),
    Boxed(Vec<Block>),
    Table(Table),
    Figure(usize),
    Image { entry: usize, height: f32 },
    Part(Part),
    Test(Test),
    /// Part of a troubleshooting page that shows only once it is reached;
    /// `result` marks what a test concluded.
    Gate { gate: u32, result: bool, body: Vec<Block> },
    Ask(Ask),
    /// The "Automated Diagnostics" and "Manual Diagnostics" ways of a test.
    Tracks { id: u32, automated: Vec<Block>, manual: Vec<Block> },
    EndTask,
}

/// A figure: its number and title, and its sheets (the drawings), each with the manual's
/// own sheet number.
#[derive(Debug, Clone, Default)]
pub struct Figure {
    pub id: String,
    pub number: String,
    pub title: String,
    /// (sheet title, package entry)
    pub sheets: Vec<(String, Option<usize>)>,
    /// The element id of each sheet, empty where it has none.
    pub sheet_ids: Vec<String>,
    /// The number the manual gives each sheet ("17", "4.1"), empty where it
    /// gives none. Sheets added later carry numbers like 4.1, so a sheet's
    /// place in the list is not its number.
    pub sheet_labels: Vec<String>,
    /// How many sheets the manual says the drawing has, empty if it does not say.
    pub sheet_total: String,
    pub callouts: Vec<String>,
    /// (callout number, id of the table row about it)
    pub rows: Vec<(String, String)>,
}

impl Figure {
    /// What to call the sheet at `index`: the manual's own number for it.
    pub fn sheet_name(&self, index: usize) -> String {
        sheet_name(&self.sheet_labels, index)
    }

    /// "17 of 30" for the sheet at `index`.
    pub fn sheet_of_total(&self, index: usize) -> String {
        sheet_of_total(&self.sheet_labels, &self.sheet_total, self.sheets.len(), index)
    }
}

/// The manual's number for the sheet at `index`, or its place in the list.
pub fn sheet_name(labels: &[String], index: usize) -> String {
    match labels.get(index) {
        Some(l) if !l.is_empty() => l.clone(),
        _ => (index + 1).to_string(),
    }
}

/// "17 of 30": the sheet's number and how many sheets the drawing has.
pub fn sheet_of_total(labels: &[String], total: &str, count: usize, index: usize) -> String {
    let total = if total.is_empty() { count.to_string() } else { total.to_string() };
    format!("{} of {total}", sheet_name(labels, index))
}

/// What an element id stands for, so a link can be worded ("Figure 4", "Table 2").
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IdKind {
    Figure,
    Table,
    Step,
    Item,
    Other,
}

/// Where an element id lives: its document, what it is, and its number.
#[derive(Debug, Clone)]
pub struct IdInfo {
    pub doc: u32,
    pub kind: IdKind,
    pub num: String,
}

/// Cross-reference data for a whole manual.
#[derive(Default)]
pub struct Refs {
    /// work-package id (lower case) -> document index
    pub wpids: HashMap<String, u32>,
    /// "WP 0002" per document (empty when not numbered)
    pub labels: Vec<String>,
    pub titles: Vec<String>,
    pub ids: HashMap<String, IdInfo>,
}

/// A built page: the blocks to draw, its figures, and what the contents list and
/// headers need to know about it.
#[derive(Default)]
pub struct Page {
    pub blocks: Vec<Block>,
    pub figures: Vec<Figure>,
    pub ids: Vec<(String, IdKind, String)>,
    /// Configuration the page's own metadata names for the whole page. Kept
    /// outside `blocks` so that search positions do not move.
    pub banner: String,
    /// Headings listed under the page in the table of contents.
    pub sections: Vec<Section>,
    /// A cover or title page, whose centred lines are set larger.
    pub cover: bool,
    /// The control marking to show above the page, e.g. "CUI".
    pub marking: String,
    /// Whether the page offers to show its figures in line: it has some, and
    /// is not a lubrication chart (see MECHANICS.md).
    pub figure_tool: bool,
    /// Parts-list groups: the block each starts at, its code and its title.
    pub groups: Vec<(usize, String, String)>,
    /// What opens what on a diagnostic page.
    pub flow: walk::Flow,
    /// Text added or changed by the page's current change (MIL-STD-40051E 4.13.1.1).
    /// Kept outside `blocks` so that search positions do not move.
    pub changes: Vec<ChangeMark>,
    /// The page's current change number (`chngno` of its root), empty if it has none.
    pub change_no: String,
    /// The work package number the page's root gives itself (`wpno`).
    pub wp_no: String,
}

/// A stretch of blocks that carries a change bar: the top-level blocks from `first` up to
/// (not including) `last`, the note the author gave it, and the change record it names.
#[derive(Debug, Clone, PartialEq)]
pub struct ChangeMark {
    pub first: usize,
    pub last: usize,
    pub comment: String,
    pub change_ref: String,
}

impl Page {
    /// The change mark that covers the top-level block `i`, if there is one.
    pub fn change_for(&self, i: usize) -> Option<&ChangeMark> {
        self.changes.iter().find(|c| c.first <= i && i < c.last)
    }
}

/// A heading listed under a page in the contents tree.
#[derive(Debug, Clone, PartialEq)]
pub struct Section {
    pub title: String,
    pub depth: u8,
    pub block: usize,
}

/// A heading element met while building: element name, title text, block.
type Heading = (String, String, usize);

/// Which headings the contents list shows under a page. The original does this
/// for description, theory, controls and operational-check pages only (see
/// MECHANICS.md).
fn page_sections(root: &str, found: &[Heading]) -> Vec<Section> {
    let named = |title: &str, standard: &str| {
        let title = title.split_whitespace().collect::<Vec<_>>().join(" ");
        if title.is_empty() {
            standard.to_string()
        } else if standard.is_empty() || title.eq_ignore_ascii_case(standard) {
            title
        } else {
            format!("{standard} - {title}")
        }
    };
    let count = |element: &str| {
        found.iter().filter(|h| h.0 == element && !h.1.trim().is_empty()).count()
    };
    let several_systems = count("systhry") > 1;
    let checks = (root == "opcheckproc" || found.iter().any(|h| h.0 == "opcheckproc"))
        && count("messageindx") + count("opcheck") > 1;
    let mut out: Vec<Section> = Vec::new();
    let mut once = Vec::new();
    for (element, title, block) in found {
        let titled = !title.trim().is_empty();
        let entry = match (root, element.as_str()) {
            ("descwp", "eqpinfo") => {
                Some((0, named(title, "Equipment Characteristics, Capabilities, and Features")))
            }
            ("descwp", "locdesc") => {
                Some((0, named(title, "Location and Description of Major Components")))
            }
            ("descwp", "eqpdesc" | "comp-item") if titled => Some((1, named(title, ""))),
            ("descwp", kind @ ("eqpdiff" | "eqpdata" | "eqpconfig")) if !once.contains(&kind) => {
                once.push(kind);
                let standard = match kind {
                    "eqpdiff" => "Equipment Differences",
                    "eqpdata" => "Equipment Data",
                    _ => "Equipment Configuration",
                };
                Some((0, named(title, standard)))
            }
            ("thrywp", "systhry") if titled && several_systems => Some((0, named(title, ""))),
            ("thrywp", "ssysthry") if titled => {
                Some((u8::from(several_systems), named(title, "")))
            }
            ("ctrlindwp", "ctrlindtab") if titled && count("ctrlindtab") > 1 => {
                Some((0, named(title, "")))
            }
            (_, "messageindx" | "opcheck") if titled && checks => Some((0, named(title, ""))),
            _ => None,
        };
        if let Some((depth, title)) = entry {
            out.push(Section { title, depth, block: *block });
        }
    }
    out
}

// ---- Building a page ----

/// What the builder needs: the package, the page's path, cross-references, the chosen
/// configuration, and the labels for configuration tokens.
pub struct BuildOpts<'a> {
    pub pkg: &'a Package,
    pub path: &'a str,
    pub refs: &'a Refs,
    pub doc: u32,
    /// Selected configuration tokens; `None` shows everything.
    pub active: Option<&'a HashSet<String>>,
    pub labels: &'a [(String, String)],
}

/// Parse a package XML file, loading its included entity files.
pub fn parse_entry(pkg: &Package, path: &str, bytes: &[u8]) -> xml::Doc {
    let text = xml::decode(bytes);
    let mut doc = xml::parse(&text, &|rel| {
        pkg.resolve(path, rel).and_then(|i| pkg.read(i).ok())
    });
    name_footnote_refs(&mut doc.root);
    doc
}

/// A footnote reference reads as the footnote's term (the original shows an
/// effectivity code such as "AP" this way, in titles too).
fn name_footnote_refs(root: &mut xml::Elem) {
    // Collects each footnote's id and its term.
    fn terms(e: &xml::Elem, out: &mut HashMap<String, String>) {
        if e.name == "ftnote" {
            if let (Some(id), Some(term)) = (e.attr("id"), e.find("term")) {
                out.insert(id.to_string(), term.text());
            }
        }
        e.elements().for_each(|c| terms(c, out));
    }
    // Writes the term into each reference to a footnote that has no text.
    fn fill(e: &mut xml::Elem, terms: &HashMap<String, String>) {
        if e.name == "ftnref" && e.text().is_empty() {
            if let Some(term) = e.attr("xrefid").and_then(|id| terms.get(id)).cloned() {
                e.children.push(xml::Node::Text(term));
            }
        }
        for c in &mut e.children {
            if let xml::Node::Elem(c) = c {
                fill(c, terms);
            }
        }
    }
    let mut found = HashMap::new();
    terms(root, &mut found);
    if !found.is_empty() {
        fill(root, &found);
    }
}

/// The state kept while one page is built: the blocks so far, figures, ids, step counters,
/// and which configuration ranges are open.
struct Builder<'a> {
    o: &'a BuildOpts<'a>,
    /// Every element of this page that has an id.
    local: HashMap<&'a str, &'a Elem>,
    /// (figure id, callout number, table row id), given to figures at the end.
    row_spots: Vec<(String, String, String)>,
    entities: &'a HashMap<String, String>,
    out: Vec<Block>,
    figures: Vec<Figure>,
    ids: Vec<(String, IdKind, String)>,
    fig_no: u32,
    table_no: u32,
    item_no: u32,
    steps: [u32; 6],
    applic: Vec<String>,
    headings: Vec<Heading>,
    groups: Vec<(usize, String, String)>,
    cover: bool,
    root_name: String,
    /// Paragraphs are numbered and indented (40051 pages).
    levelled: bool,
    paras: [u32; 8],
    /// The label of an untitled paragraph, waiting for the next line.
    pending: String,
    flow: walk::Flow,
    gates: u32,
    /// The checkout procedure and testing branch the steps are numbered under.
    checks: (u32, u32),
    /// The number of the first step of the troubleshooting block being built.
    first_step: String,
    /// Entries met so far in a troubleshooting index.
    symptoms: u32,
    /// A logic tree with an ending has been laid out.
    tree_ends: bool,
    /// Steps counted so far on an inspection page.
    inspected: u32,
    /// The page's current change number; only text marked with it gets a bar.
    change_no: String,
    changes: Vec<ChangeMark>,
    /// While nested blocks are built into a list of their own: the top-level block each
    /// outer list is about to receive, outermost first.
    nest: Vec<usize>,
}

/// Builds a page from its parsed XML. One pass over the tree, element by element.
pub fn build(doc: &xml::Doc, o: &BuildOpts) -> Page {
    // Records every element that has an id, so links on the page can find their target.
    fn index_ids<'a>(e: &'a Elem, out: &mut HashMap<&'a str, &'a Elem>) {
        if let Some(id) = e.attr("id") {
            out.entry(id).or_insert(e);
        }
        e.elements().for_each(|c| index_ids(c, out));
    }
    let mut local = HashMap::new();
    index_ids(&doc.root, &mut local);
    let mut b = Builder {
        o,
        local,
        row_spots: Vec::new(),
        entities: &doc.entities,
        out: Vec::new(),
        figures: Vec::new(),
        ids: Vec::new(),
        fig_no: 0,
        table_no: 0,
        item_no: 0,
        steps: [0; 6],
        applic: Vec::new(),
        headings: Vec::new(),
        groups: Vec::new(),
        cover: false,
        root_name: doc.root.name.clone(),
        levelled: crate::titles::laid_out_as_40051(&doc.root),
        paras: [0; 8],
        pending: String::new(),
        flow: walk::Flow::default(),
        gates: 0,
        checks: (0, 0),
        first_step: String::new(),
        symptoms: 0,
        tree_ends: false,
        inspected: 0,
        change_no: doc.root.attr("chngno").unwrap_or("").trim().to_string(),
        changes: Vec::new(),
        nest: Vec::new(),
    };
    b.starting_values(&doc.root);
    b.root(&doc.root);
    for (figure, label, row) in std::mem::take(&mut b.row_spots) {
        if let Some(f) = b.figures.iter_mut().find(|f| f.id == figure) {
            f.rows.push((label, row));
        }
    }
    let sections = page_sections(&doc.root.name, &b.headings);
    let mut banner = b.label_for(&page_applicability(&doc.root));
    // The page may already say the same thing itself.
    let own = b.out.iter().find(|b| !matches!(b, Block::Anchor(_)));
    if matches!(own, Some(Block::Banner { label, start: true }) if *label == banner) {
        banner.clear();
    }
    let figure_tool =
        !b.figures.is_empty() && !matches!(doc.root.name.as_str(), "lubewp" | "lubetypeswp");
    let marking = match doc.root.attr("security") {
        Some(s) if s.eq_ignore_ascii_case("cui") => "CUI".to_string(),
        _ => String::new(),
    };
    Page {
        blocks: b.out,
        figures: b.figures,
        ids: b.ids,
        banner,
        sections,
        cover: b.cover,
        marking,
        figure_tool,
        groups: b.groups,
        flow: b.flow,
        changes: b.changes,
        change_no: b.change_no,
        wp_no: doc.root.attr("wpno").unwrap_or("").trim().to_string(),
    }
}


/// One column of a record table: its heading, share of the width, and the
/// fields written in it.
struct Column {
    head: &'static str,
    width: f32,
    fields: &'static [&'static str],
}

// ---- Pages made of fixed records ----

/// How one kind of record list is set out: its title and columns.
struct Layout {
    /// The title the original writes when the file gives none.
    title: &'static str,
    columns: Vec<Column>,
}

/// The layout for a record page named `name`, or `None` if it is not one.
fn record_layout(name: &str) -> Option<Layout> {
    let c = |head, width, fields| Column { head, width, fields };
    let (title, columns) = match name {
        "toolidlist" => (
            "Tool Identification List",
            vec![
                c("Item No.", 0.6, &["itemno"][..]),
                c("Item Name", 2.4, &["name"]),
                c("National Stock Number (NSN)", 1.3, &["nsn"]),
                c("Part Number", 1.2, &["partno"]),
                c("CAGEC", 0.7, &["cageno"]),
                c("Reference", 1.0, &["extref", "link"]),
            ],
        ),
        "coeitab" | "biitab" => (
            if name == "coeitab" { "COMPONENTS OF END ITEM LIST" } else { "BASIC ISSUE ITEMS LIST" },
            vec![
                c("ILLUS NUMBER", 0.7, &["illno"][..]),
                c("NATIONAL STOCK NUMBER (NSN)", 1.3, &["nsn"]),
                c("DESCRIPTION", 2.2, &["name", "desc"]),
                c("PART NUMBER", 1.1, &["partno"]),
                c("CAGEC", 0.7, &["cageno"]),
                c("USABLE ON CODE", 0.7, &["uoc"]),
                c("U/I", 0.45, &["ui"]),
                c("QTY RQR", 0.45, &["qty"]),
            ],
        ),
        "coei-opt" | "bii-opt" => (
            if name == "coei-opt" { "Components of End Item List" } else { "Basic Issue Item List" },
            vec![
                c("ITEM NUMBER", 0.7, &["itemno"][..]),
                c("NATIONAL STOCK NUMBER (NSN) AND ILLUSTRATION", 1.8, &["nsn", "graphic"]),
                c("DESCRIPTION, PART NUMBER/(CAGEC)", 2.4, &["name", "desc", "partno", "cageno"]),
                c("USABLE ON CODE", 0.8, &["uoc"]),
                c("U/I", 0.45, &["ui"]),
                c("QTY RQR", 0.45, &["qty"]),
            ],
        ),
        "aal" => (
            "Additional Authorization List",
            vec![
                c("NSN", 1.3, &["nsn"][..]),
                c("DESCRIPTION", 2.4, &["name", "desc"]),
                c("PART NUMBER", 1.1, &["partno"]),
                c("CAGEC", 0.7, &["cageno"]),
                c("USABLE ON CODE", 0.7, &["uoc"]),
                c("U/I", 0.45, &["ui"]),
                c("QTY RECM", 0.5, &["qty"]),
            ],
        ),
        "explist" => (
            "EXPENDABLE AND DURABLE ITEMS LIST",
            vec![
                c("Item No.", 0.55, &["itemno"][..]),
                c("Level", 0.5, &["maintenance"]),
                c("National Stock Number", 1.2, &["nsn"]),
                c("Item Name", 1.4, &["name"]),
                c("Description", 1.8, &["desc"]),
                c("Part Number", 1.1, &["partno"]),
                c("CAGEC", 0.65, &["cageno"]),
                c("U/I", 0.45, &["um", "ui"]),
            ],
        ),
        "mrpl" => (
            "Mandatory Replacement Parts List",
            vec![
                c("ITEM NO.", 0.55, &["itemno"][..]),
                c("PART NUMBER", 1.2, &["partno"]),
                c("CAGEC", 0.7, &["cageno"]),
                c("NATIONAL STOCK NUMBER (NSN)", 1.3, &["nsn"]),
                c("NOMENCLATURE", 2.0, &["name", "nomenclature"]),
                c("QTY", 0.45, &["qty"]),
            ],
        ),
        "csi.tab" => (
            "Critical Safety Items List",
            vec![
                c("NOMENCLATURE", 1.5, &["name"][..]),
                c("PART NO.", 1.0, &["partno"]),
                c("CAGEC", 0.6, &["cageno"]),
                c("CRITICAL CHARACTERISTIC", 2.4, &["desc"]),
            ],
        ),
        "ctrlindtab" => (
            "",
            vec![
                c("Key", 0.45, &["key"][..]),
                c("Control/Indicator", 1.3, &["ctrlind"]),
                c("Function", 3.0, &["function"]),
            ],
        ),
        "nsnindx" => (
            "",
            vec![c("STOCK NUMBER", 1.0, &["nsn"][..]), c("FIGURE, ITEM", 2.0, &["callout"])],
        ),
        "pnindx" => (
            "",
            vec![c("PART NUMBER", 1.0, &["partno"][..]), c("FIGURE, ITEM", 2.0, &["callout"])],
        ),
        "refdesindx" => (
            "",
            vec![
                c("REFERENCE DESIGNATOR", 1.0, &["refdes"][..]),
                c("FIGURE, ITEM", 2.0, &["callout"]),
            ],
        ),
        _ => return None,
    };
    Some(Layout { title, columns })
}

/// Collects every descendant element with this name, depth first.
fn descendants<'a>(e: &'a Elem, name: &str, out: &mut Vec<&'a Elem>) {
    for c in e.elements() {
        if c.name == name {
            out.push(c);
        } else if !matches!(c.name.as_str(), "change_block" | "warning" | "caution" | "note") {
            descendants(c, name, out);
        }
    }
}

/// The name the chart gives a kind of maintenance work.
fn mac_function(code: &str) -> String {
    let name = match code {
        "adjust" => "Adjust",
        "align" => "Align",
        "arm" => "Arming",
        "assem" => "Assemble",
        "calibration" => "Calibrate",
        "clean" => "Clean",
        "cover" => "Covering",
        "configure" => "Configure",
        "debug" => "Debug",
        "disassem" => "Disassemble",
        "extpwr" => "External Power",
        "hoist" => "Hoisting",
        "inspect" => "Inspect",
        "installperdev" => "Install Peripheral Device",
        "install" => "Install",
        "jack" => "Jacking",
        "load" => "Loading",
        "lube" => "Lubricate/Lubrication",
        "mark" => "Marking",
        "moor" => "Mooring",
        "ndi" => "Non Destructive Inspection",
        "other.maintsk" => "Other",
        "overhaul" => "Overhaul",
        "pack" => "Packing",
        "paint" => "Paint",
        "park" => "Parking",
        "pis" => "Place In Service",
        "prepship" => "Preparation for Shipment",
        "prepstore" => "Preparation for Storage",
        "prepforuse" => "Preparation for Use",
        "preserv" => "Preservation",
        "rebuild" => "Rebuild",
        "remove" => "Remove",
        "repair" => "Repair",
        "replace" => "Replace",
        "ris" => "Radio Interference Suppression",
        "service" => "Service",
        "sling" => "Slinging",
        "softwaremaint" => "Software Maintenance",
        "test" => "Test",
        "transport" => "Transport",
        "tow" => "Towing",
        "uninstallperdev" => "Uninstall Peripheral Device",
        "unload" => "Unloading",
        "unpack" => "Unpacking",
        "upgrade" => "Upgrade/patch",
        "none" => "",
        other => other,
    };
    name.to_string()
}

/// A table cell holding the given blocks.
fn cell(col: usize, span: usize, blocks: Vec<Block>) -> Cell {
    Cell { col, span, blocks, joined: false, center: false }
}

/// A row of centred bold column headings.
fn heading_row(heads: &[&str]) -> Vec<Cell> {
    heads
        .iter()
        .enumerate()
        .map(|(col, text)| Cell {
            col,
            span: 1,
            joined: false,
            center: true,
            blocks: vec![Block::Para {
                runs: vec![Run { text: text.to_string(), bold: true, ..Default::default() }],
                indent: 0,
                label: String::new(),
                center: true,
            }],
        })
        .collect()
}


/// The configurations in `wp.metadata/applicability`, space separated.
fn page_applicability(root: &Elem) -> String {
    let Some(metadata) = root.child("wp.metadata") else { return String::new() };
    let named: Vec<String> = metadata
        .elements()
        .filter(|e| e.name == "applicability")
        .map(|e| e.text().trim().to_string())
        .filter(|t| !t.is_empty())
        .collect();
    named.join(" ")
}

/// The first `table` element in or below `e`.
fn first_table(e: &Elem) -> Option<&Elem> {
    e.elements().find_map(|c| if c.name == "table" { Some(c) } else { first_table(c) })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_sheet_is_called_by_the_number_the_manual_gives_it() {
        // Sheets such as 2.1 sit between whole numbers, so the 29th drawing
        // in the list is the manual's sheet 17.
        let labels: Vec<String> = ["1", "2", "2.1", "", "4"].iter().map(|s| s.to_string()).collect();
        let fig = Figure {
            sheets: vec![(String::new(), None); 5],
            sheet_labels: labels,
            sheet_total: "30".into(),
            ..Default::default()
        };
        assert_eq!(fig.sheet_name(2), "2.1");
        assert_eq!(fig.sheet_name(3), "4", "a sheet with no number is called by its place");
        assert_eq!(fig.sheet_of_total(4), "4 of 30");
        let plain = Figure { sheets: vec![(String::new(), None); 2], ..Default::default() };
        assert_eq!(plain.sheet_of_total(1), "2 of 2");
    }

    fn heading(element: &str, title: &str, block: usize) -> Heading {
        (element.to_string(), title.to_string(), block)
    }

    #[test]
    fn description_pages_list_their_headings() {
        let found = [
            heading("eqpinfo", "Equipment characteristics, capabilities, and features", 2),
            heading("eqpdesc", "Launcher", 3),
            heading("eqpdesc", "", 5),
            heading("eqpdata", "Weights", 8),
        ];
        let titles: Vec<(u8, String)> =
            page_sections("descwp", &found).into_iter().map(|s| (s.depth, s.title)).collect();
        assert_eq!(
            titles,
            [
                (0, "Equipment characteristics, capabilities, and features".to_string()),
                (1, "Launcher".to_string()),
                (0, "Equipment Data - Weights".to_string()),
            ]
        );
        // Maintenance pages list nothing.
        assert!(page_sections("maintwp", &found).is_empty());
    }
}

/// "1." for a main paragraph, then "a.", "(1)", "(a)" and "1".
fn para_label(depth: usize, n: u32) -> String {
    let mut letters = String::new();
    let mut k = n;
    while k > 0 {
        k -= 1;
        letters.insert(0, (b'a' + (k % 26) as u8) as char);
        k /= 26;
    }
    match depth {
        0 => format!("{n}."),
        1 => format!("{letters}."),
        2 => format!("({n})"),
        3 => format!("({letters})"),
        _ => n.to_string(),
    }
}

fn embolden(blocks: &mut [Block]) {
    for b in blocks {
        if let Block::Para { runs, .. } = b {
            runs.iter_mut().for_each(|r| r.bold = true);
        }
    }
}

/// Make the words of a table cell show their callout on a drawing.
fn point_at(blocks: &mut [Block], figure: &str, label: &str) {
    for b in blocks {
        if let Block::Para { runs, .. } = b {
            for r in runs.iter_mut().filter(|r| r.link.is_none()) {
                r.link = Some(Link::Callout { figure: figure.into(), label: label.into() });
            }
        }
    }
}

/// Whether something that interrupts a paragraph is anywhere inside.
fn holds_blocks(e: &Elem) -> bool {
    e.elements().any(|c| (c.name != "title" && c.name != "para" && is_block(&c.name)) || holds_blocks(c))
}

/// Elements that interrupt a paragraph.
/// The note and change record of the first thing at or under `e` that the change `number`
/// inserted or changed (`inschlvl` equal to it), looking through text but not into the
/// blocks inside `e`, which get their own bars. `None` if there is nothing.
fn changed_by(e: &Elem, number: &str) -> Option<(String, String)> {
    fn marked(e: &Elem, number: &str) -> Option<(String, String)> {
        if e.attr("inschlvl").map(str::trim) == Some(number) {
            return Some((
                e.attr("comment").unwrap_or("").trim().to_string(),
                e.attr("changeref").unwrap_or("").trim().to_string(),
            ));
        }
        None
    }
    fn under(e: &Elem, number: &str) -> Option<(String, String)> {
        for c in e.elements() {
            if let Some(found) = marked(c, number) {
                return Some(found);
            }
            if !is_block(&c.name) {
                if let Some(found) = under(c, number) {
                    return Some(found);
                }
            }
        }
        None
    }
    marked(e, number).or_else(|| under(e, number))
}

fn is_block(name: &str) -> bool {
    matches!(
        name,
        "para" | "trim.para" | "randlist" | "seqlist" | "deflist" | "table" | "figure" | "note"
            | "caution" | "warning" | "csi.alert" | "hazard" | "emergency" | "graphic"
            | "verbatim" | "step1" | "step2" | "step3"
            | "step4" | "step5" | "proc" | "title" | "specpara" | "subpara1" | "subpara2"
            | "subpara3" | "subpara4" | "para0" | "list"
    )
}

fn task_heading(name: &str) -> String {
    name.replace(['.', '_', '-'], " ").to_uppercase()
}

/// The words a reference to this element of the same page reads as when the author gave
/// none: its heading (the id may sit on the `title` itself), "Item 7" for an item number,
/// the heading a task is given, or else its first few words (or "this section" when it
/// holds no words at all).
fn words_for(e: &Elem) -> String {
    let squeeze = |t: String| t.split_whitespace().collect::<Vec<_>>().join(" ");
    if e.name == "title" {
        return squeeze(e.text());
    }
    if let Some(t) = e.child("title") {
        return squeeze(t.text());
    }
    match e.name.as_str() {
        "itemno" => {
            let n = squeeze(e.text());
            return if n.is_empty() { n } else { format!("Item {n}") };
        }
        "followon.maintsk" => return "FOLLOW-ON MAINTENANCE".into(),
        // A task is headed by its element's name, as on the page itself.
        _ if e.child("proc").is_some() => return task_heading(&e.name),
        _ => {}
    }
    let all = squeeze(e.text());
    if all.is_empty() {
        // Nothing to quote: say what it is, so that a link that works never reads as broken.
        return if e.name.starts_with("test") { "this test".into() } else { "this section".into() };
    }
    let mut words = all.split(' ').take(8).collect::<Vec<_>>().join(" ");
    if words.chars().count() > 48 {
        words = words.chars().take(48).collect::<String>().trim_end().to_string();
    }
    if words.len() < all.len() {
        words.push('…');
    }
    words
}

fn level_label(level: usize, n: u32) -> String {
    let letter = |n: u32| {
        let c = (b'a' + ((n.max(1) - 1) % 26) as u8) as char;
        let reps = 1 + (n.max(1) - 1) / 26;
        std::iter::repeat_n(c, reps as usize).collect::<String>()
    };
    match level {
        0 => format!("{n}."),
        1 => format!("{}.", letter(n)),
        2 => format!("({n})"),
        3 => format!("({})", letter(n)),
        _ => "•".into(),
    }
}

impl<'a> Builder<'a> {
    fn applies(&self, e: &Elem) -> bool {
        let Some(active) = self.o.active else { return true };
        let Some(a) = e.attr("applicable").or_else(|| e.attr("applic")) else { return true };
        let mut known = false;
        for t in a.split_whitespace() {
            if active.contains(t) {
                return true;
            }
            known |= self.o.labels.iter().any(|(k, _)| k == t);
        }
        !known
    }

    fn label_for(&self, applic: &str) -> String {
        applic
            .split_whitespace()
            .map(|t| {
                self.o
                    .labels
                    .iter()
                    .find(|(k, _)| k == t)
                    .map(|(_, v)| v.clone())
                    .unwrap_or_else(|| t.trim_start_matches("v_").to_uppercase())
            })
            .collect::<Vec<_>>()
            .join(", ")
    }

    /// Open an applicability banner if this element narrows applicability.
    fn open_applic(&mut self, e: &Elem) -> bool {
        match e.attr("applicable") {
            Some(a) if !a.trim().is_empty() && self.applic.last().map(|s| s.as_str()) != Some(a) => {
                self.applic.push(a.to_string());
                self.out.push(Block::Banner { label: self.label_for(a), start: true });
                true
            }
            _ => false,
        }
    }

    fn close_applic(&mut self, opened: bool) {
        if opened {
            self.applic.pop();
            self.out.push(Block::Banner { label: String::new(), start: false });
        }
    }

    fn anchor(&mut self, e: &Elem, kind: IdKind, num: &str) {
        if let Some(id) = e.attr("id") {
            self.ids.push((id.to_string(), kind, num.to_string()));
            self.out.push(Block::Anchor(id.to_string()));
        }
    }

    fn graphic_entry(&self, boardno: &str) -> Option<usize> {
        if let Some(path) = self.entities.get(boardno) {
            if let Some(i) = self.o.pkg.resolve(self.o.path, path) {
                return Some(i);
            }
        }
        // Some manuals name the file directly.
        ["", ".cgm", ".svg", ".png", ".jpg", ".tif"].iter().find_map(|ext| {
            self.o
                .pkg
                .resolve(self.o.path, &format!("{boardno}{ext}"))
                .filter(|_| !boardno.is_empty())
        })
    }

    // ---- inline content -------------------------------------------------

    fn push_run(runs: &mut Runs, text: &str, bold: bool, italic: bool, link: Option<Link>) {
        // Collapse whitespace, keeping a single space between runs.
        let mut space = runs.last().is_none_or(|r| r.text.ends_with([' ', '\n']));
        let mut s = String::with_capacity(text.len());
        for c in text.chars() {
            if c.is_whitespace() && c != '\u{a0}' {
                if !space {
                    s.push(' ');
                    space = true;
                }
            } else {
                s.push(c);
                space = false;
            }
        }
        if s.is_empty() {
            return;
        }
        if let Some(last) = runs.last_mut() {
            if last.link.is_none() && link.is_none() && last.bold == bold && last.italic == italic {
                last.text.push_str(&s);
                return;
            }
        }
        runs.push(Run { text: s, bold, italic, link });
    }

    /// A reference as it reads. Words the author gave in `callout` win over
    /// the words worked out from the target (see MECHANICS.md).
    fn xref(&self, e: &Elem) -> (String, Option<Link>) {
        let (found, link) = self.xref_target(e);
        let given = |a: &str| e.attr(a).map(str::trim).filter(|s| !s.is_empty());
        let mut text = given("callout").map_or(found, str::to_string);
        if text.is_empty() {
            text = given("label").unwrap_or("[Unresolved Link]").to_string();
        }
        if let Some(pre) = given("pretext") {
            let gap = if pre.ends_with(['(', '[']) { "" } else { " " };
            text = format!("{pre}{gap}{text}");
        }
        if let Some(post) = given("posttext") {
            let gap = if post.starts_with([')', ']', '.', ',']) { "" } else { " " };
            text = format!("{text}{gap}{post}");
        }
        for word in ["Figure", "Table", "Step"] {
            text = text.replace(&format!("{word} {word}"), word);
        }
        (text, link)
    }

    fn xref_target(&self, e: &Elem) -> (String, Option<Link>) {
        let refs = self.o.refs;
        let wp = e
            .attr("wpid")
            .and_then(|w| refs.wpids.get(&w.to_ascii_lowercase()).copied());
        let doc_label = |d: u32| -> String {
            match refs.labels.get(d as usize) {
                Some(l) if !l.is_empty() => l.clone(),
                _ => refs.titles.get(d as usize).cloned().unwrap_or_default(),
            }
        };
        let target = [
            "figid", "tableid", "itemid", "stepstart", "taskid", "stepend", "xrefid", "ftnrefid",
        ]
        .iter()
        .find_map(|a| e.attr(a).map(|v| (*a, v)));
        // An effectivity code or abbreviation shows the term itself.
        if let Some(id) = e.attr("termdefid") {
            if let Some(info) = refs.ids.get(id).filter(|i| !i.num.is_empty()) {
                let link = if info.doc == self.o.doc {
                    Link::Anchor(id.to_string())
                } else {
                    Link::Doc { doc: info.doc, anchor: Some(id.to_string()) }
                };
                return (info.num.clone(), Some(link));
            }
        }
        let Some((kind, id)) = target else {
            return match wp {
                Some(d) => (doc_label(d), Some(Link::Doc { doc: d, anchor: None })),
                None => (e.attr("wpid").unwrap_or("").to_string(), None),
            };
        };
        let info = refs.ids.get(id);
        // An id this page has itself wins over the same id elsewhere.
        let here = self.local.get(id).copied().filter(|_| wp.is_none_or(|d| d == self.o.doc));
        let doc = match here {
            Some(_) => Some(self.o.doc),
            None => info.map(|i| i.doc).or(wp),
        };
        let elsewhere = doc.is_some_and(|d| d != self.o.doc);
        let num = info.map(|i| i.num.clone()).unwrap_or_default();
        // A plain `xrefid` does not say what it points at; the target does.
        let kind = match (kind, info.map(|i| i.kind)) {
            ("xrefid" | "ftnrefid", Some(IdKind::Figure)) => "figid",
            ("xrefid" | "ftnrefid", Some(IdKind::Table)) => "tableid",
            ("xrefid" | "ftnrefid" | "taskid", Some(IdKind::Step)) => "stepstart",
            ("xrefid" | "ftnrefid", Some(IdKind::Item)) => "itemid",
            _ => kind,
        };
        // A form or publication in a list goes by its own number.
        let listed = kind == "itemid"
            && info.is_some_and(|i| i.kind == IdKind::Other && !i.num.is_empty());
        let what = match kind {
            _ if listed => num.clone(),
            "figid" => format!("Figure {num}"),
            "tableid" => format!("Table {num}"),
            "itemid" => {
                if num.is_empty() {
                    String::new()
                } else {
                    format!("Item {num}")
                }
            }
            "stepstart" | "stepend" => {
                let end = e
                    .attr("stepend")
                    .and_then(|s| refs.ids.get(s))
                    .map(|i| i.num.clone());
                match end {
                    Some(end) if kind == "stepstart" && !end.is_empty() => {
                        format!("steps {num} through {end}")
                    }
                    _ => format!("step {num}"),
                }
            }
            _ => String::new(),
        };
        let what = what.trim_end().to_string();
        let unnumbered = doc.is_some_and(|d| {
            refs.labels.get(d as usize).is_some_and(|l| l.is_empty())
        });
        // A part of this page goes by its own heading, or by what it is.
        let own_title = here.map(words_for).unwrap_or_default();
        let text = match doc {
            _ if listed => what,
            // A table or drawing kept as a page of its own goes by its title.
            Some(d) if elsewhere && unnumbered && kind == "tableid" => doc_label(d),
            Some(d) if elsewhere && unnumbered && kind == "figid" && !what.is_empty() => {
                let title = doc_label(d);
                let number = format!("({what})");
                if title.ends_with(&number) {
                    title
                } else {
                    format!("{title} {number}")
                }
            }
            Some(d) if elsewhere && !what.is_empty() => format!("{}, {what}", doc_label(d)),
            Some(d) if what.is_empty() && elsewhere => doc_label(d),
            _ if what.is_empty() => own_title,
            _ => what,
        };
        let link = match doc {
            Some(d) if d != self.o.doc => Some(Link::Doc { doc: d, anchor: Some(id.to_string()) }),
            Some(_) => Some(Link::Anchor(id.to_string())),
            None => None,
        };
        (text, link)
    }

    /// Where a `<link>` leads: the web, or another file in the package. The
    /// file may be written relative to the page with either kind of slash.
    fn link_to(&self, address: &str) -> Link {
        let lower = address.to_ascii_lowercase();
        if ["http:", "https:", "mailto:"].iter().any(|p| lower.starts_with(p)) {
            return Link::Url(address.to_string());
        }
        let file = address.split('#').next().unwrap_or(address);
        match self.o.pkg.resolve(self.o.path, file).filter(|_| !file.is_empty()) {
            Some(entry) => Link::File(entry),
            None => Link::Url(address.to_string()),
        }
    }

    /// A reference to a numbered part of a drawing: "Figure 2, Item 5".
    fn callout_run(&self, e: &Elem) -> Run {
        let label = e.attr("label").unwrap_or("").trim();
        let figure = e.attr("assocfig").unwrap_or("");
        let number = self
            .o
            .refs
            .ids
            .get(figure)
            .map(|i| i.num.clone())
            .or_else(|| self.figures.iter().find(|f| f.id == figure).map(|f| f.number.clone()))
            .filter(|n| !n.is_empty());
        let text = match (&number, label.is_empty()) {
            (Some(n), false) => format!("Figure {n}, Item {label}"),
            (Some(n), true) => format!("Figure {n}"),
            (None, _) => label.to_string(),
        };
        let link = (!figure.is_empty())
            .then(|| Link::Callout { figure: figure.to_string(), label: label.to_string() });
        Run { text, link, ..Default::default() }
    }

    /// Append the inline content of `e` to `runs`; blocks found inside are
    /// returned so the caller can place them after the paragraph.
    fn inline<'e>(
        &mut self,
        e: &'e Elem,
        runs: &mut Runs,
        bold: bool,
        italic: bool,
        link: &Option<Link>,
        blocks: &mut Vec<&'e Elem>,
    ) {
        for n in &e.children {
            match n {
                Node::Text(t) => Self::push_run(runs, t, bold, italic, link.clone()),
                Node::Elem(c) => self.inline_elem(c, runs, bold, italic, link, blocks),
            }
        }
    }

    fn inline_elem<'e>(
        &mut self,
        c: &'e Elem,
        runs: &mut Runs,
        bold: bool,
        italic: bool,
        link: &Option<Link>,
        blocks: &mut Vec<&'e Elem>,
    ) {
        if !self.applies(c) {
            return;
        }
        match c.name.as_str() {
            "xref" => {
                let (text, l) = self.xref(c);
                Self::push_run(runs, &text, bold, italic, l);
            }
            "ftnref" => {
                let to = c.attr("xrefid").map(|id| Link::Anchor(id.to_string()));
                Self::push_run(runs, &c.text(), bold, italic, to.or_else(|| link.clone()));
            }
            "extref" => {
                let text = c.attr("docno").unwrap_or("").to_string();
                let wp = c
                    .attr("wpid")
                    .and_then(|w| self.o.refs.wpids.get(&w.to_ascii_lowercase()).copied());
                let l = wp.map(|d| Link::Doc { doc: d, anchor: None });
                Self::push_run(runs, &text, bold, italic, l);
                self.inline(c, runs, bold, italic, link, blocks);
            }
            "link" => {
                let url = c.attr("xlink:href").or_else(|| c.attr("href")).map(str::trim);
                let l = url.map(|u| self.link_to(u)).or_else(|| link.clone());
                // The words of a link are often written as its title.
                let before = runs.len();
                for n in &c.children {
                    match n {
                        Node::Text(t) => Self::push_run(runs, t, bold, italic, l.clone()),
                        Node::Elem(t) if t.name == "title" => {
                            self.inline(t, runs, bold, italic, &l, blocks)
                        }
                        Node::Elem(x) => self.inline_elem(x, runs, bold, italic, &l, blocks),
                    }
                }
                let silent = runs[before.min(runs.len())..].iter().all(|r| r.text.trim().is_empty());
                if let (true, Some(u)) = (silent, url) {
                    let name = u.rsplit(['/', '\\']).next().unwrap_or(u);
                    Self::push_run(runs, name, bold, italic, l);
                }
            }
            "email" => {
                let a = c.attr("address").unwrap_or("");
                Self::push_run(runs, a, bold, italic, Some(Link::Url(format!("mailto:{a}"))));
                self.inline(c, runs, bold, italic, link, blocks);
            }
            "homepage" => {
                let a = c.attr("uri").map(str::to_string).unwrap_or_else(|| c.text());
                let a = a.trim();
                Self::push_run(runs, a, bold, italic, Some(Link::Url(a.to_string())));
            }
            "street" | "city" | "state" if !runs.is_empty() => {
                Self::push_run(runs, ", ", bold, italic, None);
                self.inline(c, runs, bold, italic, link, blocks);
            }
            "emphasis" => {
                let em = c.attr("emph").unwrap_or("bold");
                self.inline(
                    c,
                    runs,
                    bold || em.contains("bold"),
                    italic || em.contains("ital"),
                    link,
                    blocks,
                );
            }
            "brk" => runs.push(Run { text: "\n".into(), ..Default::default() }),
            "nsn" if c.child("niin").is_some() => {
                let t = format!(" {}-{} ", c.child_text("fsc"), c.child_text("niin"));
                Self::push_run(runs, &t, bold, italic, link.clone());
            }
            "inlinegraphic" | "symbol" | "graphic" => blocks.push(c),
            "callout" => {
                let run = self.callout_run(c);
                if !run.text.is_empty() {
                    Self::push_run(runs, "(", bold, italic, link.clone());
                    Self::push_run(runs, &run.text, bold, italic, run.link);
                    self.inline(c, runs, bold, italic, link, blocks);
                    Self::push_run(runs, ")", bold, italic, link.clone());
                }
            }
            n if is_block(n) => blocks.push(c),
            _ => self.inline(c, runs, bold, italic, link, blocks),
        }
    }

    fn runs_of<'e>(&mut self, e: &'e Elem, blocks: &mut Vec<&'e Elem>) -> Runs {
        let mut runs = Runs::new();
        self.inline(e, &mut runs, false, false, &None, blocks);
        trim(&mut runs);
        runs
    }

    fn text_runs(&mut self, e: &Elem) -> Runs {
        let mut ignored = Vec::new();
        self.runs_of(e, &mut ignored)
    }

    // ---- blocks -----------------------------------------------------------

    fn para(&mut self, e: &Elem, indent: u8, label: String, center: bool) {
        let opened = self.open_applic(e);
        self.anchor(e, IdKind::Other, "");
        // Split around any block-level children so reading order is kept.
        let mut runs = Runs::new();
        let mut label = label;
        for n in &e.children {
            match n {
                Node::Text(t) => Self::push_run(&mut runs, t, false, false, None),
                Node::Elem(c) => {
                    let mut blocks = Vec::new();
                    self.inline_elem(c, &mut runs, false, false, &None, &mut blocks);
                    if !blocks.is_empty() {
                        self.flush(&mut runs, indent, &mut label, center);
                        for b in blocks {
                            self.elem(b, indent);
                        }
                    }
                }
            }
        }
        self.flush(&mut runs, indent, &mut label, center);
        self.close_applic(opened);
    }

    fn flush(&mut self, runs: &mut Runs, indent: u8, label: &mut String, center: bool) {
        trim(runs);
        if !runs.is_empty() || !label.is_empty() {
            self.out.push(Block::Para {
                runs: std::mem::take(runs),
                indent,
                label: std::mem::take(label),
                center,
            });
        }
    }

    fn title(&mut self, e: &Elem, level: u8, center: bool) {
        let runs = self.text_runs(e);
        self.anchor(e, IdKind::Other, "");
        if !runs.is_empty() {
            self.out.push(Block::Title { runs, level, center });
        }
    }

    fn children(&mut self, e: &Elem, indent: u8) {
        for c in e.elements() {
            self.elem(c, indent);
        }
    }

    /// A container with possibly mixed text.
    fn mixed(&mut self, e: &Elem, indent: u8) {
        // A cell may hold nothing but a reference.
        let inline = |c: &Elem| {
            matches!(
                c.name.as_str(),
                "xref" | "ftnref" | "extref" | "link" | "emphasis" | "subscript" | "superscript"
                    | "callout"
            )
        };
        if e.has_direct_text() || e.elements().any(inline) {
            self.para(e, indent, String::new(), false);
        } else {
            self.children(e, indent);
        }
    }

    fn sub_blocks(&mut self, f: impl FnOnce(&mut Self)) -> Vec<Block> {
        let outer = std::mem::take(&mut self.out);
        self.nest.push(outer.len());
        f(self);
        self.nest.pop();
        std::mem::replace(&mut self.out, outer)
    }

    fn root(&mut self, r: &Elem) {
        // Big tables are often stored as a page of their own.
        if r.name == "table" {
            self.cals_table(r);
            return;
        }
        // Many drawings are stored as a page of their own: the figure is the
        // whole document.
        if matches!(r.name.as_str(), "figure" | "foldout") {
            self.figure(r);
            return;
        }
        self.anchor(r, IdKind::Other, "");
        let opened = self.open_applic(r);
        match r.name.as_str() {
            "frntcover" | "titlepg" => self.title_page(r),
            "toc" | "Dataset" => self.outline(r, 0),
            "revisionsummary" => self.revision_summary(r),
            "warnsum" => {
                self.out.push(Block::Title {
                    runs: vec![Run { text: "WARNING SUMMARY".into(), ..Default::default() }],
                    level: 0,
                    center: true,
                });
                self.out.push(Block::Rule);
                self.children(r, 0);
            }
            _ => {
                for c in r.elements() {
                    self.elem(c, 0);
                }
            }
        }
        self.close_applic(opened);
        if self.out.iter().all(|b| matches!(b, Block::Anchor(_) | Block::Banner { .. })) {
            self.outline(r, 0);
        }
    }

    /// A revision summary is written as `wpno`, `desc`, `wpno`, `desc`... and
    /// the original sets those pairs out as a table, naming each work package.
    fn revision_summary(&mut self, r: &Elem) {
        let one = |blocks: Vec<Block>, col: usize| Cell {
            col,
            span: 1,
            blocks,
            joined: false,
            center: false,
        };
        let line = |run: Run| Block::Para {
            runs: vec![run],
            indent: 0,
            label: String::new(),
            center: false,
        };
        let head = |text: &str| line(Run { text: text.into(), bold: true, ..Default::default() });
        let mut table = Table { cols: vec![1.0, 1.0], head: 1, rows: Vec::new() };
        table.rows.push(vec![
            one(vec![head("WP TITLE")], 0),
            one(vec![head("REASONS FOR CHANGE")], 1),
        ]);
        let parts: Vec<&Elem> = r.elements().collect();
        for (i, c) in parts.iter().enumerate() {
            match c.name.as_str() {
                "wpno" if self.applies(c) => {
                    let name = line(self.work_package_run(c.attr("wpref").unwrap_or("")));
                    let reason = match parts[i + 1..].iter().find(|e| e.name == "desc") {
                        Some(d) => self.sub_blocks(|b| b.field(d)),
                        None => Vec::new(),
                    };
                    table.rows.push(vec![one(vec![name], 0), one(reason, 1)]);
                }
                "wpno" | "desc" => {}
                _ => self.elem(c, 0),
            }
        }
        if table.rows.len() > 1 {
            self.out.push(Block::Table(table));
        }
    }

    /// A link that names a work package by its number and title.
    fn work_package_run(&self, wpref: &str) -> Run {
        let refs = self.o.refs;
        let doc = refs
            .wpids
            .get(&wpref.to_ascii_lowercase())
            .copied()
            .or_else(|| refs.ids.get(wpref).map(|i| i.doc));
        let Some(d) = doc else {
            return Run { text: wpref.to_string(), ..Default::default() };
        };
        let number = refs.labels.get(d as usize).map_or("", String::as_str);
        let title = refs.titles.get(d as usize).map_or("", String::as_str);
        let text = match (number.is_empty(), title.is_empty()) {
            (false, false) => format!("{number}: {title}"),
            (false, true) => number.to_string(),
            (true, false) => title.to_string(),
            (true, true) => wpref.to_string(),
        };
        Run { text, link: Some(Link::Doc { doc: d, anchor: None }), ..Default::default() }
    }

    /// Fallback view for XML that is not a work package.
    fn outline(&mut self, e: &Elem, depth: u8) {
        if depth > 12 || self.out.len() > 6000 {
            return;
        }
        let mut label = e.name.clone();
        for (k, v) in &e.attrs {
            if !k.starts_with("xmlns") {
                label.push_str(&format!("  {k}=\"{v}\""));
            }
        }
        let mut runs = vec![Run { text: label, bold: true, ..Default::default() }];
        if e.elements().next().is_none() {
            let t = e.text();
            if !t.is_empty() {
                runs.push(Run { text: format!(":  {t}"), ..Default::default() });
            }
        }
        self.out.push(Block::Para { runs, indent: depth.min(8), label: String::new(), center: false });
        for c in e.elements() {
            self.outline(c, depth + 1);
        }
    }

    /// Builds one element, then notes a change bar for it if the page's current change
    /// added or changed it.
    fn elem(&mut self, e: &Elem, indent: u8) {
        let start = self.out.len();
        self.elem_inner(e, indent);
        if !self.change_no.is_empty() {
            self.mark_change(e, start);
        }
    }

    /// Notes a change bar for the blocks made from `e` (made at `start` onwards) when `e`, or
    /// text inside it that is not a block of its own, is marked as inserted or changed by
    /// the current change. Deleted text (`delchlvl`) is not shown at all by the standard,
    /// and is not marked here.
    fn mark_change(&mut self, e: &Elem, start: usize) {
        let Some((comment, change_ref)) = changed_by(e, &self.change_no) else { return };
        let (first, last) = match self.nest.first() {
            // Inside a box or table cell: the top-level block that holds it gets the bar.
            Some(&top) => (top, top + 1),
            None => (start, self.out.len()),
        };
        if last > first {
            self.changes.push(ChangeMark { first, last, comment, change_ref });
        }
    }

    // Elements that get a heading in the contents tree are noted first, with the block they start at.
    fn elem_inner(&mut self, e: &Elem, indent: u8) {
        if !self.applies(e) {
            return;
        }
        let name = e.name.as_str();
        if matches!(
            name,
            "eqpinfo" | "eqpdesc" | "locdesc" | "comp-item" | "eqpdiff" | "eqpdata" | "eqpconfig"
                | "systhry" | "ssysthry" | "ctrlindtab" | "opcheckproc" | "messageindx" | "opcheck"
        ) {
            // A component is listed by the title of its first table.
            let titled = if name == "comp-item" { first_table(e) } else { Some(e) };
            let title = titled.and_then(|t| t.child("title")).map(|t| t.text()).unwrap_or_default();
            self.headings.push((name.to_string(), title, self.out.len()));
        }
        match name {
            // Not shown on the page.
            // Metadata and index entries are not shown.
            "wp.metadata" | "tocentry" | "indxref" | "changeref" | "dcpno" => {}
            // Text, headings and the title of a work package.
            "para" | "trim.para" => self.para(e, indent, String::new(), false),
            "title" => self.title(e, 2, false),
            "subtitle" => self.title(e, 2, false),
            "wpidinfo" => {
                if let Some(level) = e.child("maintlvl").and_then(|m| m.attr("level")) {
                    let text = crate::titles::level_heading(&self.root_name, level);
                    self.out.push(Block::Title {
                        runs: vec![Run { text, ..Default::default() }],
                        level: 0,
                        center: true,
                    });
                }
                if let Some(t) = e.child("title") {
                    let mut runs = self.text_runs(t);
                    for r in &mut runs {
                        r.text = r.text.to_uppercase();
                    }
                    self.out.push(Block::Title { runs, level: 0, center: true });
                }
                self.out.push(Block::Rule);
            }
            "para0" | "subpara1" | "subpara2" | "subpara3" | "subpara4" if self.levelled => {
                let depth = name.strip_prefix("subpara").and_then(|n| n.parse().ok()).unwrap_or(0);
                self.levelled_para(e, depth);
            }
            "para0" | "subpara1" | "subpara2" | "subpara3" | "subpara4" | "intro" | "geninfo"
            | "eqpdesc" | "systhry" => {
                let opened = self.open_applic(e);
                self.anchor(e, IdKind::Other, "");
                let level = if name == "para0" { 1 } else { 2 };
                for c in e.elements() {
                    if c.name == "title" {
                        self.title(c, level, false);
                    } else {
                        self.elem(c, indent);
                    }
                }
                self.close_applic(opened);
            }
            // Procedures, steps and lists.
            "proc" => {
                let opened = self.open_applic(e);
                self.anchor(e, IdKind::Other, "");
                self.steps = [0; 6];
                for c in e.elements() {
                    if c.name == "title" {
                        self.title(c, 1, false);
                    } else {
                        self.elem(c, indent);
                    }
                }
                self.close_applic(opened);
            }
            "step1" | "step2" | "step3" | "step4" | "step5" | "pmcsstep1" | "pmcsstep2"
            | "pmcsstep3" => {
                let level = (name.as_bytes()[name.len() - 1] - b'1') as usize;
                self.step(e, level, indent);
            }
            "seqlist" => {
                let mut n = 0;
                for c in e.elements() {
                    if c.name == "title" {
                        self.title(c, 2, false);
                    } else if self.applies(c) {
                        n += 1;
                        let label = level_label(1, n);
                        self.list_item(c, indent + 1, label);
                    }
                }
            }
            "randlist" => {
                let bullet = match e.attr("bullet") {
                    Some("none") => "",
                    Some("dash") => "–",
                    _ => "•",
                };
                for c in e.elements() {
                    if c.name == "title" {
                        self.title(c, 2, false);
                    } else {
                        self.list_item(c, indent + 1, bullet.into());
                    }
                }
            }
            // Document identity, footnotes, definitions and legends.
            "pubident" => {
                let number = e.child("name").map(|n| {
                    let quoted = n.child("extref").and_then(|x| x.attr("docno"));
                    quoted.map_or_else(|| n.text(), str::to_string)
                });
                let opened = self.open_applic(e);
                self.anchor(e, IdKind::Other, number.unwrap_or_default().trim());
                self.mixed(e, indent);
                self.close_applic(opened);
            }
            "ftnote" => {
                self.anchor(e, IdKind::Other, "");
                self.mixed(e, indent);
            }
            "deflist" | "term.def.list" => self.children(e, indent),
            "term.def" => {
                if let Some(id) = e.attr("id") {
                    let term = e.child("term").map(|t| t.text()).unwrap_or_default();
                    self.ids.push((id.to_string(), IdKind::Other, term.trim().to_string()));
                    self.out.push(Block::Anchor(id.to_string()));
                }
                let mut runs = Runs::new();
                if let Some(t) = e.child("term") {
                    let text = t.text();
                    Self::push_run(&mut runs, &text, true, false, None);
                }
                self.definition(e.child("def"), runs, indent);
            }
            // A figure's key: a term or a callout number, and what it means.
            "legend.item" => {
                let mut runs = Runs::new();
                for c in e.elements() {
                    match c.name.as_str() {
                        "term" => {
                            let text = c.text();
                            Self::push_run(&mut runs, &text, true, false, None);
                        }
                        "callout" => runs.push(self.callout_run(c)),
                        _ => {}
                    }
                }
                self.definition(e.child("def"), runs, indent);
            }
            "legend" => {
                for c in e.elements() {
                    if c.name == "title" {
                        self.title(c, 2, false);
                    } else {
                        self.elem(c, indent);
                    }
                }
            }
            // Warnings, cautions and notes.
            "warning" | "caution" | "note" | "csi.alert" | "hazard" | "emergency" => {
                let kind = match name {
                    "caution" => AlertKind::Caution,
                    "note" => AlertKind::Note,
                    _ => AlertKind::Warning,
                };
                self.alert(e, kind, indent);
            }
            // Guided troubleshooting: tests with state, indications, fault procedures (see the section below).
            "testwithstate" => self.test_with_state(e),
            // What a diagnostic page uses to work, not to be read.
            "precond" | "expression" | "stateinitialization" | "statemanipulation"
            | "reasonfortest" | "diagnostic" | "sendparameter" | "receiveparameter" => {}
            "indication" => {
                if e.find("null").is_some() {
                    return;
                }
                self.heading("CONDITION/INDICATION", 2);
                for p in e.elements() {
                    // Steps, figures and warnings keep their own form; only
                    // plain sentences are set bold.
                    if is_block(&p.name) && p.name != "para" || holds_blocks(p) {
                        self.elem(p, indent);
                        continue;
                    }
                    let mut runs = self.text_runs(p);
                    for run in &mut runs {
                        run.bold = true;
                    }
                    self.line(runs, indent, "");
                }
                if e.has_direct_text() {
                    self.para(e, indent, String::new(), false);
                }
            }
            "action" if !self.root_name.starts_with("tsindx") => {
                self.heading("CORRECTIVE ACTION", 2);
                self.mixed(e, indent);
            }
            "malfunc" => {
                let label = e.attr("label").map_or("MALFUNCTION".into(), str::to_uppercase);
                self.heading(&label, 2);
                self.mixed(e, indent);
            }
            "symptom" => self.labelled(e, "SYMPTOM ", indent),
            "muxproc" => self.mux_proc(e, indent),
            "signame" => self.labelled(e, "SIGNAL NAME: ", indent),
            "sigfunc" => self.labelled(e, "SIGNAL FUNCTION: ", indent),
            "memloc" => self.labelled(e, "MEMORY LOCATION: ", indent),
            "memdata" => self.labelled(e, "MEMORY DATA BIT(S): ", indent),
            "faultproc" => {
                self.anchor(e, IdKind::Other, "");
                self.heading("TROUBLESHOOTING PROCEDURE", 1);
                self.steps = [0; 6];
                for c in e.elements() {
                    if c.name == "title" {
                        self.title(c, 2, false);
                    } else {
                        self.elem(c, indent);
                    }
                }
                self.out.push(Block::EndTask);
            }
            // Operational checks and the checkout procedure.
            "opcheck" | "opcheck-tsproc" => {
                self.checks = (self.checks.0 + 1, 0);
                self.anchor(e, IdKind::Other, "");
                let title = format!("OPERATIONAL CHECKOUT TEST PROCEDURE {}", self.checks.0);
                self.heading(&title, 1);
                for c in e.elements() {
                    if c.name == "title" {
                        self.title(c, 2, false);
                    } else {
                        self.elem(c, indent);
                    }
                }
            }
            "checkstep" => {
                self.checks.1 += 1;
                self.anchor(e, IdKind::Other, "");
                let title = format!("TESTING - BRANCH {}", self.checks.1);
                self.heading(&title, 2);
                self.steps = [0; 6];
                self.mixed(e, indent);
            }
            // Troubleshooting indexes, figures, tables and charts.
            "tsindx" | "tsindx.symptom" | "tsindx.system" | "tsindx.messageword" => {
                self.ts_index(e)
            }
            "figure" | "foldout" => self.figure(e),
            "graphic" | "inlinegraphic" | "symbol" => {
                if let Some(entry) = e.attr("boardno").and_then(|b| self.graphic_entry(b)) {
                    let height = if name == "graphic" { 240.0 } else { 48.0 };
                    self.out.push(Block::Image { entry, height });
                }
            }
            "table" => self.cals_table(e),
            "pmcstable" => self.pmcs_table(e),
            "mac" | "tereqtab" | "remarktab" => self.mac_table(e),
            "verbatim" => {
                let text = e.text();
                self.out.push(Block::Boxed(vec![Block::Para {
                    runs: vec![Run { text, ..Default::default() }],
                    indent: 0,
                    label: String::new(),
                    center: false,
                }]));
            }
            "initial_setup" => self.initial_setup(e),
            // Task wrappers: maintenance, operator, unit and follow-on tasks.
            "maintsk" | "opertsk" | "opunutsk" | "surtsk" => {
                for task in e.elements() {
                    if !self.applies(task) {
                        continue;
                    }
                    let opened = self.open_applic(task);
                    self.anchor(task, IdKind::Other, "");
                    self.steps = [0; 6];
                    self.out.push(Block::Title {
                        runs: vec![Run { text: task_heading(&task.name), ..Default::default() }],
                        level: 1,
                        center: false,
                    });
                    self.mixed(task, indent);
                    self.close_applic(opened);
                    self.out.push(Block::EndTask);
                }
            }
            "followon.maintsk" => {
                let body = self.sub_blocks(|b| {
                    b.out.push(Block::Title {
                        runs: vec![Run { text: "FOLLOW-ON MAINTENANCE".into(), ..Default::default() }],
                        level: 1,
                        center: false,
                    });
                    b.steps = [0; 6];
                    b.mixed(e, indent);
                    b.out.push(Block::EndTask);
                });
                // After a logic tree it waits for one of the tree's endings.
                if self.tree_ends {
                    let gate = walk::AFTER_END;
                    self.out.push(Block::Gate { gate, result: false, body });
                } else {
                    self.out.extend(body);
                }
            }
            // Logic trees, function groups, parts list items and title pages.
            "logicproc" => self.logic_proc(e),
            "pi.category" => self.children(e, indent),
            "fncgrp" => self.function_group(e),
            "pi.item" => self.part_item(e, ""),
            "titlepg" | "frntcover" | "titleblk" | "chgsheet" => self.title_page(e),
            // Reporting, distribution and notices of the front matter.
            "reporting" | "reporting.errors" => {
                let body = self.sub_blocks(|b| {
                    for c in e.elements() {
                        if c.name == "title" {
                            b.title(c, 2, true);
                        } else {
                            b.elem(c, 0);
                        }
                    }
                });
                self.out.push(Block::Boxed(body));
            }
            "dist" => self.mixed(e, indent),
            "a.statement" | "b.statement" | "c.statement" | "d.statement" | "e.statement"
            | "f.statement" | "x.statement" => self.distribution(e),
            "supersedes" | "super" => self.notice(e, "SUPERSEDURE NOTICE", ""),
            "export" => self.notice(e, "WARNING", EXPORT_WARNING),
            "destr" => self.notice(e, "DESTRUCTION NOTICE", DESTRUCTION_NOTICE),
            _ => {
                // Headings the manual leaves to the reader to write.
                let written = e.child("title").is_some_and(|t| !t.text().trim().is_empty());
                if let (false, Some(heading)) = (written, standard_heading(name)) {
                    self.out.push(Block::Title {
                        runs: vec![Run { text: heading.into(), ..Default::default() }],
                        level: 1,
                        center: false,
                    });
                }
                if self.record_table(e) {
                    return;
                }
                if self.is_row_list(e) {
                    self.row_table(e);
                    return;
                }
                let opened = self.open_applic(e);
                self.anchor(e, IdKind::Other, "");
                self.mixed(e, indent);
                self.close_applic(opened);
            }
        }
    }

    /// A numbered paragraph: "1." then "a." then "(1)", each level set further
    /// in, unless the file gives its own label or asks for none.
    fn levelled_para(&mut self, e: &Elem, depth: usize) {
        if !self.applies(e) {
            return;
        }
        let opened = self.open_applic(e);
        self.anchor(e, IdKind::Other, "");
        self.paras[depth] += 1;
        for n in &mut self.paras[depth + 1..] {
            *n = 0;
        }
        let mut label = match e.attr("label") {
            Some("nonum") => String::new(),
            Some(own) => own.to_string(),
            None => para_label(depth, self.paras[depth]),
        };
        let own = LEVELLED + 1 + depth as u8;
        for c in e.elements() {
            if !self.applies(c) {
                continue;
            }
            match c.name.as_str() {
                "title" => {
                    let runs = self.text_runs(c);
                    self.anchor(c, IdKind::Other, "");
                    if !runs.is_empty() {
                        self.out.push(Block::Heading {
                            runs,
                            indent: own,
                            label: std::mem::take(&mut label),
                            outer: std::mem::take(&mut self.pending),
                        });
                    }
                }
                "para" if !label.is_empty() => {
                    // A waiting label from above has no title to share a line with.
                    let outer = std::mem::take(&mut self.pending);
                    if !outer.is_empty() {
                        let indent = own - 1;
                        self.out.push(Block::Para {
                            runs: Vec::new(),
                            indent,
                            label: outer,
                            center: false,
                        });
                    }
                    self.para(c, own, std::mem::take(&mut label), false)
                }
                n if n.starts_with("subpara") => {
                    if !label.is_empty() {
                        self.pending = std::mem::take(&mut label);
                    }
                    self.elem(c, own);
                }
                _ => self.elem(c, own),
            }
        }
        // A label nothing took up still gets a line.
        for label in [std::mem::take(&mut self.pending), label] {
            if !label.is_empty() {
                self.out.push(Block::Para { runs: Vec::new(), indent: own, label, center: false });
            }
        }
        self.close_applic(opened);
    }

    fn step(&mut self, e: &Elem, level: usize, indent: u8) {
        let own_label = e.attr("label");
        if own_label != Some("nonum") {
            self.steps[level] += 1;
            for s in &mut self.steps[level + 1..] {
                *s = 0;
            }
        }
        let number = match own_label {
            Some("nonum") => String::new(),
            Some(own) => own.to_string(),
            // Checkout steps carry the procedure and branch they are in.
            None if level == 0 && self.checks.1 > 0 => {
                format!("{}.{}.{}.", self.checks.0, self.checks.1, self.steps[0])
            }
            // An inspection page counts its steps right through.
            None if level == 0 && self.root_name == "pms-inspecwp" => {
                self.inspected += 1;
                level_label(0, self.inspected)
            }
            None => level_label(level, self.steps[level]),
        };
        if level == 0 && self.first_step.is_empty() {
            self.first_step = number.trim_end_matches('.').to_string();
        }
        let opened = self.open_applic(e);
        let short = number.trim_end_matches('.').to_string();
        self.anchor(e, IdKind::Step, &short);
        let own = indent + level as u8 + 1;
        let mut label = number;
        // Alerts inside a step come before its text; the number goes on the
        // first paragraph.
        let mut queue: Vec<&Elem> = Vec::new();
        for c in e.elements() {
            if c.name == "specpara" {
                queue.extend(c.elements());
                if c.has_direct_text() {
                    queue.push(c);
                }
            } else {
                queue.push(c);
            }
        }
        if e.has_direct_text() {
            self.para(e, own, std::mem::take(&mut label), false);
        } else {
            for c in queue {
                if !label.is_empty() && matches!(c.name.as_str(), "para" | "specpara") {
                    self.para(c, own, std::mem::take(&mut label), false);
                } else {
                    self.elem(c, if is_block_step(&c.name) { indent } else { own });
                }
            }
        }
        if !label.is_empty() {
            self.out.push(Block::Para { runs: Vec::new(), indent: own, label, center: false });
        }
        self.close_applic(opened);
    }

    fn list_item(&mut self, c: &Elem, indent: u8, label: String) {
        if !self.applies(c) {
            return;
        }
        let mut blocks = Vec::new();
        let mut runs = Runs::new();
        // An <item> usually holds paragraphs; join the first one to the bullet.
        let first_para = c.elements().next().filter(|p| p.name == "para" && !c.has_direct_text());
        if let Some(p) = first_para {
            self.inline(p, &mut runs, false, false, &None, &mut blocks);
            for extra in c.elements().skip(1) {
                blocks.push(extra);
            }
        } else {
            self.inline(c, &mut runs, false, false, &None, &mut blocks);
        }
        trim(&mut runs);
        self.anchor(c, IdKind::Item, label.trim_end_matches('.'));
        self.out.push(Block::Para { runs, indent, label, center: false });
        for b in blocks {
            self.elem(b, indent);
        }
    }

    /// Numbered signals, each with the symptom written just before it.
    fn mux_proc(&mut self, e: &Elem, indent: u8) {
        let mut n = 0;
        let mut symptom = None;
        for c in e.elements() {
            match c.name.as_str() {
                "symptom" => symptom = Some(c),
                "signal-item" => {
                    n += 1;
                    self.anchor(c, IdKind::Other, "");
                    self.line(Vec::new(), indent, &format!("{n}."));
                    if let Some(s) = symptom.take() {
                        self.labelled(s, "SYMPTOM: ", indent + 1);
                    }
                    let fields = c.elements().flat_map(|x| match x.name.as_str() {
                        "dataitem" => x.elements().collect::<Vec<_>>(),
                        _ => vec![x],
                    });
                    for x in fields {
                        match x.name.as_str() {
                            "condition" => self.labelled(x, "CONDITION: ", indent + 1),
                            "symptom" => self.labelled(x, "SYMPTOM: ", indent + 1),
                            _ => self.elem(x, indent + 1),
                        }
                    }
                }
                _ => self.elem(c, indent),
            }
        }
    }

    // ---- interactive diagnostics ----------------------------------------

    fn gate(&mut self) -> u32 {
        self.gates += 1;
        self.gates
    }

    /// The values a diagnostic page starts with.
    fn starting_values(&mut self, root: &Elem) {
        let Some(init) = root.child("stateinitialization") else { return };
        for v in init.elements().filter(|v| v.name == "variable") {
            let given = v
                .child("initialize")
                .and_then(|i| i.elements().next())
                .and_then(walk::Expr::read)
                .and_then(|e| e.eval(&self.flow.vars));
            if let (Some(name), Some(value)) = (v.attr("name"), given) {
                self.flow.vars.insert(name.to_string(), value);
            }
        }
    }

    /// One test: its question, what to do, how to answer, and what each
    /// answer leads to. The reason for the test is not shown.
    fn test_with_state(&mut self, e: &Elem) {
        if !self.applies(e) {
            return;
        }
        let gate = self.gate();
        let pre = e.child("precond").and_then(|p| p.child("expression")).and_then(walk::Expr::read);
        let mut parts = Vec::new();
        self.steps = [0; 6];
        let opened = self.open_applic(e);
        let body = self.sub_blocks(|b| {
            b.anchor(e, IdKind::Other, "");
            for c in e.elements() {
                match c.name.as_str() {
                    "title" => b.title(c, 1, false),
                    "diagnostic-tracks" => b.tracks(c, &mut parts),
                    "interaction" => b.interaction(c, &mut parts),
                    "evaluate" => b.evaluate(c, &mut parts),
                    _ => b.elem(c, 0),
                }
            }
        });
        self.out.push(Block::Gate { gate, result: false, body });
        self.close_applic(opened);
        self.flow.tests.push(walk::Node::Block {
            gate: Some(gate),
            pre,
            enter: Vec::new(),
            children: parts,
        });
    }

    fn tracks(&mut self, e: &Elem, parts: &mut Vec<walk::Node>) {
        self.anchor(e, IdKind::Other, "");
        let ours = ["diagnostic-track-automated", "diagnostic-track-manual", "evaluate", "disconnect"];
        for c in e.elements().filter(|c| !ours.contains(&c.name.as_str())) {
            self.elem(c, 0);
        }
        let id = self.gate();
        // Either way continues the numbering from the steps above it.
        let numbering = self.steps;
        let side = |b: &mut Self, name: &str| {
            let mut inner = Vec::new();
            let mut blocks = Vec::new();
            let node = e.child(name).map(|t| {
                b.steps = numbering;
                blocks = b.sub_blocks(|b| {
                    b.anchor(t, IdKind::Other, "");
                    for c in t.elements() {
                        match c.name.as_str() {
                            "interaction" => b.interaction(c, &mut inner),
                            "evaluate" => b.evaluate(c, &mut inner),
                            "diagnostic_group" => b.diagnostic_group(c, &mut inner),
                            _ => b.elem(c, 0),
                        }
                    }
                });
                Box::new(walk::Node::Block {
                    gate: None,
                    pre: None,
                    enter: Vec::new(),
                    children: std::mem::take(&mut inner),
                })
            });
            (blocks, node)
        };
        let (auto_blocks, automated) = side(self, "diagnostic-track-automated");
        let (manual_blocks, manual) = side(self, "diagnostic-track-manual");
        if automated.is_some() || manual.is_some() {
            self.out.push(Block::Tracks { id, automated: auto_blocks, manual: manual_blocks });
        }
        let mut then = Vec::new();
        for c in e.elements() {
            match c.name.as_str() {
                "evaluate" => self.evaluate(c, &mut then),
                "disconnect" => self.elem(c, 0),
                _ => {}
            }
        }
        parts.push(walk::Node::Tracks { id, automated, manual, then });
    }

    /// An automated test, which needs diagnostic equipment on the vehicle.
    fn diagnostic_group(&mut self, e: &Elem, parts: &mut Vec<walk::Node>) {
        let name = e.attr("button_title").filter(|t| !t.is_empty()).unwrap_or("Run Diagnostic");
        let note = " — needs the diagnostic equipment connected, which NexTM does not \
                    operate. Use Manual Diagnostics.";
        self.out.push(Block::Boxed(vec![Block::Para {
            runs: vec![
                Run { text: name.to_string(), bold: true, ..Default::default() },
                Run { text: note.into(), italic: true, ..Default::default() },
            ],
            indent: 0,
            label: String::new(),
            center: false,
        }]));
        let gate = self.gate();
        parts.push(walk::Node::Ask { gate, choices: Vec::new(), fill: None });
    }

    fn interaction(&mut self, e: &Elem, parts: &mut Vec<walk::Node>) {
        for c in e.elements() {
            if !self.applies(c) {
                continue;
            }
            match c.name.as_str() {
                "dialog" | "dialog-group" => {
                    self.anchor(c, IdKind::Other, "");
                    self.interaction(c, parts);
                }
                "menu" | "binarymenu" | "fillin" => self.question(c, parts),
                "title" => self.title(c, 2, false),
                _ => self.elem(c, 0),
            }
        }
    }

    fn question(&mut self, e: &Elem, parts: &mut Vec<walk::Node>) {
        let gate = self.gate();
        let mut ask = Ask {
            gate,
            multiple: e.attr("select") == Some("multiple"),
            fill: e.name == "fillin",
            ..Default::default()
        };
        if let Some(p) = e.find("prompt") {
            ask.prompt = self.text_runs(p);
        }
        let mut choices = Vec::new();
        for c in e.elements() {
            let word = match (c.name.as_str(), e.attr("answer")) {
                ("choice", _) if self.applies(c) => c.child_text("text"),
                ("yesstate", Some("passfail")) => "PASS".into(),
                ("yesstate", Some("truefalse")) => "TRUE".into(),
                ("yesstate", _) => "YES".into(),
                ("nostate", Some("passfail")) => "FAIL".into(),
                ("nostate", Some("truefalse")) => "FALSE".into(),
                ("nostate", _) => "NO".into(),
                _ => continue,
            };
            ask.choices.push(word);
            choices.push(walk::Set::read_in(c));
        }
        let fill = ask.fill.then(|| {
            let name = e.find("variableref").and_then(|v| v.attr("name")).unwrap_or("");
            let number = e.child("numrange").is_some();
            (name.to_string(), number)
        });
        self.anchor(e, IdKind::Other, "");
        self.out.push(Block::Ask(ask));
        parts.push(walk::Node::Ask { gate, choices, fill });
    }

    fn evaluate(&mut self, e: &Elem, parts: &mut Vec<walk::Node>) {
        self.anchor(e, IdKind::Other, "");
        for c in e.elements() {
            if c.name == "if" {
                self.conditions(c, parts);
            } else {
                self.elem(c, 0);
            }
        }
    }

    /// `if` / `elseif` / `else`: each arm's result stays hidden until the
    /// answers pick it.
    fn conditions(&mut self, e: &Elem, parts: &mut Vec<walk::Node>) {
        let mut arms = Vec::new();
        let first = std::iter::once((e, true));
        let rest = e.elements().filter(|c| c.name == "elseif" || c.name == "else");
        for (arm, is_if) in first.chain(rest.map(|c| (c, false))) {
            let is_else = !is_if && arm.name == "else";
            let test = arm.child("expression").and_then(walk::Expr::read);
            // A condition the file leaves unreadable is never met.
            let test = match (is_else, test) {
                (true, _) => None,
                (false, Some(t)) => Some(t),
                (false, None) => Some(walk::Expr::Value(walk::Value::Bool(false))),
            };
            let holder = if is_else { Some(arm) } else { arm.child("then") };
            let Some(holder) = holder else { continue };
            let gate = self.gate();
            let mut inner = Vec::new();
            let mut enter = walk::Set::read_in(holder);
            let body = self.sub_blocks(|b| {
                for c in holder.elements() {
                    match c.name.as_str() {
                        "resultwithstate" | "resultwithoutstate" => {
                            enter.extend(walk::Set::read_in(c));
                            b.anchor(c, IdKind::Other, "");
                            b.steps = [0; 6];
                            for x in c.elements() {
                                match x.name.as_str() {
                                    "if" => b.conditions(x, &mut inner),
                                    _ => b.elem(x, 0),
                                }
                            }
                        }
                        "if" => b.conditions(c, &mut inner),
                        _ => b.elem(c, 0),
                    }
                }
            });
            // A result that only sets values has nothing to show.
            if body.iter().all(|b| matches!(b, Block::Anchor(_))) {
                self.out.extend(body);
            } else {
                self.out.push(Block::Gate { gate, result: true, body });
            }
            let node = walk::Node::Block { gate: Some(gate), pre: None, enter, children: inner };
            arms.push((test, node));
        }
        parts.push(walk::Node::If { arms });
    }

    // ---- troubleshooting indexes ----------------------------------------

    /// The three troubleshooting indexes, each set out as the original does.
    fn ts_index(&mut self, e: &Elem) {
        if let Some(t) = e.child("title") {
            self.title(t, 2, true);
        }
        let (heads, widths): (&[&str], &[f32]) = match e.name.as_str() {
            "tsindx.system" => (&[], &[0.1, 1.1, 0.85]),
            "tsindx.messageword" => (&["MESSAGE", "CORRECTIVE ACTION"], &[1.0, 1.0]),
            _ => (&["Malfunction/Symptom", "Troubleshooting Procedure"], &[2.2, 1.0]),
        };
        let mut table = Table { cols: widths.to_vec(), head: 0, rows: Vec::new() };
        if !heads.is_empty() {
            table.head = 1;
            table.rows.push(heading_row(heads));
        }
        self.ts_rows(e, &mut table, 0);
        if table.rows.len() > table.head {
            self.out.push(Block::Table(table));
        }
    }

    fn ts_rows(&mut self, e: &Elem, table: &mut Table, depth: u8) {
        let wide = table.cols.len();
        for c in e.elements() {
            if !self.applies(c) || c.name == "title" {
                continue;
            }
            let name = c.name.as_str();
            if name.ends_with("-category") {
                let blocks = self.sub_blocks(|b| {
                    b.anchor(c, IdKind::Other, "");
                    if let Some(t) = c.child("title") {
                        let mut runs = b.text_runs(t);
                        runs.iter_mut().for_each(|r| r.bold = true);
                        b.line(runs, depth, "");
                    }
                });
                table.rows.push(vec![cell(0, wide, blocks)]);
                self.ts_rows(c, table, depth + 1);
            } else if name.ends_with("entry") {
                let key = ["malfunc", "name", "messageword"]
                    .iter()
                    .find_map(|n| c.child(n));
                let numbered = name != "tsindx.system-entry" && name != "tsindx.messageword-entry";
                let first = self.sub_blocks(|b| {
                    b.anchor(c, IdKind::Other, "");
                    let mut label = String::new();
                    if numbered {
                        b.symptoms += 1;
                        label = format!("{}.", b.symptoms);
                    }
                    match key {
                        // Help written with the symptom goes under it.
                        Some(k) if k.child("help.info").is_some() => b.para(k, 0, label, false),
                        Some(k) => {
                            b.anchor(k, IdKind::Other, "");
                            let runs = b.text_runs(k);
                            b.line(runs, 0, &label);
                        }
                        None => b.line(Vec::new(), 0, &label),
                    }
                });
                let rest = self.sub_blocks(|b| {
                    for x in c.elements() {
                        if key.is_some_and(|k| std::ptr::eq(k, x)) {
                            continue;
                        }
                        match x.name.as_str() {
                            "xref" | "extref" | "link" => {
                                let runs = b.reference(x);
                                b.line(runs, 0, "");
                            }
                            "action" => b.mixed(x, 0),
                            _ => b.elem(x, 0),
                        }
                    }
                });
                let cells = if wide == 3 {
                    vec![cell(0, 1, Vec::new()), cell(1, 1, first), cell(2, 1, rest)]
                } else {
                    vec![cell(0, 1, first), cell(1, 1, rest)]
                };
                table.rows.push(cells);
            } else {
                // Warnings and notes that head a category.
                let blocks = self.sub_blocks(|b| b.elem(c, 0));
                if !blocks.is_empty() {
                    table.rows.push(vec![cell(0, wide, blocks)]);
                }
            }
        }
    }

    /// A reference element on a line of its own.
    fn reference(&mut self, e: &Elem) -> Runs {
        let mut runs = Runs::new();
        let mut blocks = Vec::new();
        self.inline_elem(e, &mut runs, false, false, &None, &mut blocks);
        trim(&mut runs);
        runs
    }

    // ---- fixed record tables ----------------------------------------------

    /// Lists whose columns the standard fixes (tools, spares, indexes), set
    /// out with the original's headings. False for anything else.
    fn record_table(&mut self, e: &Elem) -> bool {
        let Some(mut layout) = record_layout(&e.name) else { return false };
        fn any(e: &Elem, names: &[&str]) -> bool {
            e.elements().any(|c| names.contains(&c.name.as_str()) || any(c, names))
        }
        // The references column is there only where something fills it.
        layout.columns.retain(|c| c.head != "Reference" || any(e, c.fields));
        let wide = layout.columns.len();
        for figure in e.elements().filter(|c| c.name == "figure") {
            self.elem(figure, 0);
        }
        self.anchor(e, IdKind::Other, "");
        match e.child("title") {
            Some(t) if !t.text().is_empty() => self.title(t, 2, true),
            _ if !layout.title.is_empty() => self.out.push(Block::Title {
                runs: vec![Run { text: layout.title.into(), ..Default::default() }],
                level: 2,
                center: true,
            }),
            _ => {}
        }
        let heads: Vec<&str> = layout.columns.iter().map(|c| c.head).collect();
        let mut table = Table {
            cols: layout.columns.iter().map(|c| c.width).collect(),
            head: 1,
            rows: vec![heading_row(&heads)],
        };
        self.record_rows(e, &layout, wide, &mut table);
        if table.rows.len() > 1 {
            self.out.push(Block::Table(table));
        }
        true
    }

    fn record_rows(&mut self, e: &Elem, layout: &Layout, wide: usize, table: &mut Table) {
        for c in e.elements() {
            let name = c.name.as_str();
            if matches!(name, "title" | "figure") || !self.applies(c) {
                continue;
            }
            if name.ends_with("-category") || name == "on-board-spares" {
                let blocks = self.sub_blocks(|b| {
                    b.anchor(c, IdKind::Other, "");
                    if let Some(t) = c.child("title") {
                        let mut runs = b.text_runs(t);
                        runs.iter_mut().for_each(|r| r.bold = true);
                        b.line(runs, 0, "");
                    }
                });
                table.rows.push(vec![cell(0, wide, blocks)]);
                self.record_rows(c, layout, wide, table);
                continue;
            }
            if !(name.ends_with("-entry") || name.ends_with("row")) {
                let blocks = self.sub_blocks(|b| b.elem(c, 0));
                if !blocks.is_empty() {
                    table.rows.push(vec![cell(0, wide, blocks)]);
                }
                continue;
            }
            self.item_no += 1;
            let number = c
                .child("itemno")
                .map(|n| n.text())
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| self.item_no.to_string());
            let mut cells = Vec::new();
            for (i, column) in layout.columns.iter().enumerate() {
                let mut found = Vec::new();
                for field in column.fields {
                    descendants(c, field, &mut found);
                }
                let mut blocks = self.sub_blocks(|b| {
                    for f in &found {
                        if f.name == "nsn" && f.child("niin").is_some() {
                            let (fsc, niin) = (f.child_text("fsc"), f.child_text("niin"));
                            let dash = if fsc.is_empty() || niin.is_empty() { "" } else { "-" };
                            let text = format!("{fsc}{dash}{niin}");
                            b.line(vec![Run { text, ..Default::default() }], 0, "");
                        } else if matches!(f.name.as_str(), "extref" | "link" | "graphic") {
                            b.elem_or_reference(f);
                        } else {
                            b.field(f);
                        }
                    }
                });
                if i == 0 {
                    if let Some(id) = c.attr("id") {
                        self.ids.push((id.to_string(), IdKind::Item, number.clone()));
                        blocks.insert(0, Block::Anchor(id.to_string()));
                    }
                    // A numbered list whose rows leave their number out.
                    if column.fields == ["itemno"] && found.is_empty() {
                        let runs = vec![Run { text: number.clone(), ..Default::default() }];
                        blocks.extend(self.sub_blocks(|b| b.line(runs, 0, "")));
                    }
                }
                cells.push(cell(i, 1, blocks));
            }
            table.rows.push(cells);
            // Notes written inside a row go under it.
            let notes = self.sub_blocks(|b| {
                for x in c.elements() {
                    if matches!(x.name.as_str(), "warning" | "caution" | "note") {
                        b.elem(x, 0);
                    }
                }
            });
            if !notes.is_empty() {
                table.rows.push(vec![cell(0, wide, notes)]);
            }
        }
    }

    fn elem_or_reference(&mut self, f: &Elem) {
        if f.name == "graphic" {
            self.elem(f, 0);
        } else {
            let runs = self.reference(f);
            self.line(runs, 0, "");
        }
    }

    /// A heading the reader writes itself.
    fn heading(&mut self, text: &str, level: u8) {
        self.out.push(Block::Title {
            runs: vec![Run { text: text.into(), ..Default::default() }],
            level,
            center: false,
        });
    }

    fn line(&mut self, runs: Runs, indent: u8, label: &str) {
        if !runs.is_empty() || !label.is_empty() {
            self.out.push(Block::Para { runs, indent, label: label.into(), center: false });
        }
    }

    /// A field written after its name, in bold.
    fn labelled(&mut self, e: &Elem, label: &str, indent: u8) {
        let mut blocks = Vec::new();
        let mut runs = vec![Run { text: label.into(), bold: true, ..Default::default() }];
        self.anchor(e, IdKind::Other, "");
        self.inline(e, &mut runs, false, false, &None, &mut blocks);
        trim(&mut runs);
        self.line(runs, indent, "");
        for b in blocks {
            self.elem(b, indent);
        }
    }

    /// "Term — what it means", for a definition or a figure's key.
    fn definition(&mut self, def: Option<&Elem>, mut runs: Runs, indent: u8) {
        let mut blocks = Vec::new();
        if let Some(d) = def {
            if !runs.is_empty() {
                Self::push_run(&mut runs, " — ", false, false, None);
            }
            // The first paragraph of the meaning stays on the term's line.
            let first = d.elements().next().filter(|p| p.name == "para" && !d.has_direct_text());
            match first {
                Some(p) => {
                    self.inline(p, &mut runs, false, false, &None, &mut blocks);
                    blocks.extend(d.elements().skip(1));
                }
                None => self.inline(d, &mut runs, false, false, &None, &mut blocks),
            }
        }
        trim(&mut runs);
        self.line(runs, indent, "");
        for b in blocks {
            self.elem(b, indent + 1);
        }
    }

    /// The text and hazard pictures of a warning, which may come in groups.
    fn alert_content(&mut self, x: &Elem, icons: &mut Vec<usize>) {
        if let Some(word) = x.attr("keyword").filter(|w| !w.trim().is_empty()) {
            let runs = vec![Run { text: word.to_string(), bold: true, ..Default::default() }];
            self.line(runs, 0, "");
        }
        if x.has_direct_text() {
            self.para(x, 0, String::new(), false);
            return;
        }
        for c in x.elements() {
            if !self.applies(c) {
                continue;
            }
            match c.name.as_str() {
                "icon-set" | "symbol" => {
                    if let Some(i) = c.attr("boardno").and_then(|n| self.graphic_entry(n)) {
                        // Pictures before any text head the warning; later
                        // ones stay with the paragraphs that follow them.
                        if self.out.iter().all(|b| matches!(b, Block::Anchor(_))) {
                            if !icons.contains(&i) {
                                icons.push(i);
                            }
                        } else if let Some(Block::Icons(row)) = self.out.last_mut() {
                            if !row.contains(&i) {
                                row.push(i);
                            }
                        } else {
                            self.out.push(Block::Icons(vec![i]));
                        }
                    }
                }
                "warning.group" | "caution.group" | "note.group" => self.alert_content(c, icons),
                _ => self.elem(c, 0),
            }
        }
    }

    fn alert(&mut self, e: &Elem, kind: AlertKind, indent: u8) {
        let mut icons = Vec::new();
        let body = self.sub_blocks(|b| {
            if e.name == "csi.alert" {
                let runs = vec![Run { text: "CSI".into(), bold: true, ..Default::default() }];
                b.line(runs, 0, "");
            }
            b.alert_content(e, &mut icons)
        });
        let opened = self.open_applic(e);
        self.anchor(e, IdKind::Other, "");
        self.out.push(Block::Alert { kind, icons, body, indent });
        self.close_applic(opened);
    }

    fn figure(&mut self, e: &Elem) {
        self.fig_no += 1;
        let number = e
            .attr("label")
            .map(|l| l.trim().trim_end_matches('.'))
            .filter(|l| !l.is_empty())
            .map(str::to_string)
            .unwrap_or_else(|| self.fig_no.to_string());
        let mut fig = Figure {
            id: e.attr("id").unwrap_or("").to_string(),
            number: number.clone(),
            title: e.child("title").map(|t| t.text()).unwrap_or_default(),
            ..Default::default()
        };
        let sheet = |b: &Self, g: &Elem| g.attr("boardno").and_then(|n| b.graphic_entry(n));
        for c in e.elements() {
            if !self.applies(c) {
                continue;
            }
            match c.name.as_str() {
                "graphic" => {
                    fig.sheets.push((fig.title.clone(), sheet(self, c)));
                    fig.sheet_ids.push(c.attr("id").unwrap_or("").to_string());
                    fig.sheet_labels.push(c.attr("sheet").unwrap_or("").trim().to_string());
                    if fig.sheet_total.is_empty() {
                        fig.sheet_total = c.attr("totalsheets").unwrap_or("").trim().to_string();
                    }
                }
                "subfig" => {
                    let title = c.child("title").map(|t| t.text()).unwrap_or_default();
                    let mut title = if title.is_empty() { fig.title.clone() } else { title };
                    if let Some(sub) = c.child("subtitle").map(|t| t.text()) {
                        title = format!("{title} {sub}").trim().to_string();
                    }
                    let at = fig.sheets.len() + 1;
                    for g in c.elements().filter(|g| g.name == "graphic") {
                        if self.applies(g) {
                            fig.sheets.push((title.clone(), sheet(self, g)));
                            fig.sheet_ids.push(c.attr("id").unwrap_or("").to_string());
                            fig.sheet_labels.push(c.attr("sheet").unwrap_or("").trim().to_string());
                            if fig.sheet_total.is_empty() {
                                fig.sheet_total =
                                    c.attr("totalsheets").unwrap_or("").trim().to_string();
                            }
                        }
                    }
                    if let Some(id) = c.attr("id") {
                        let which = c.attr("sheet").map_or_else(|| at.to_string(), str::to_string);
                        let num = format!("{number}, Sheet {which}");
                        self.ids.push((id.to_string(), IdKind::Figure, num));
                    }
                }
                _ => {}
            }
        }
        let opened = self.open_applic(e);
        self.anchor(e, IdKind::Figure, &number);
        self.out.push(Block::Figure(self.figures.len()));
        self.figures.push(fig);
        // What is written under the drawing, or under one of its sheets: keys,
        // notes, signal tables. Some figures are nothing else.
        let tables = self.table_no;
        for t in e.elements() {
            match t.name.as_str() {
                "title" | "graphic" => {}
                "subfig" => {
                    for x in t.elements() {
                        if !matches!(x.name.as_str(), "title" | "subtitle" | "graphic") {
                            self.elem(x, 0);
                        }
                    }
                }
                _ => self.elem(t, 0),
            }
        }
        self.table_no = tables;
        self.close_applic(opened);
    }

    fn cals_table(&mut self, e: &Elem) {
        self.table_no += 1;
        let number = e
            .attr("label")
            .map(|l| l.trim().trim_end_matches('.'))
            .filter(|l| !l.is_empty())
            .map_or_else(|| self.table_no.to_string(), str::to_string);
        self.anchor(e, IdKind::Table, &number);
        if let Some(t) = e.child("title") {
            let mut runs =
                vec![Run { text: format!("Table {number}. "), bold: true, ..Default::default() }];
            runs.extend(self.text_runs(t));
            if let Some(last) = runs.last_mut() {
                if !last.text.ends_with(['.', ':', '?', '!']) && last.link.is_none() {
                    last.text.push('.');
                }
            }
            self.out.push(Block::Title { runs, level: 2, center: true });
        }
        for tg in e.elements().filter(|c| c.name == "tgroup") {
            let mut names: Vec<String> = Vec::new();
            let mut widths: Vec<f32> = Vec::new();
            for cs in tg.elements().filter(|c| c.name == "colspec") {
                names.push(cs.attr("colname").unwrap_or("").to_string());
                widths.push(col_width(cs.attr("colwidth").unwrap_or("1*")));
            }
            let n = tg
                .attr("cols")
                .and_then(|c| c.parse::<usize>().ok())
                .unwrap_or(widths.len())
                .clamp(1, 24);
            widths.resize(n, 1.0);
            names.resize(n, String::new());
            let spans: HashMap<&str, (&str, &str)> = tg
                .elements()
                .filter(|c| c.name == "spanspec")
                .filter_map(|s| {
                    Some((s.attr("spanname")?, (s.attr("namest")?, s.attr("nameend")?)))
                })
                .collect();
            let mut table = Table { cols: widths, head: 0, rows: Vec::new() };
            // Columns still covered by a cell from an earlier row.
            let mut covered = vec![0u32; n];
            // (width, row) of the cell that covers from each starting column.
            let mut origin = vec![(0usize, 0usize); n];
            for part in ["thead", "tbody", "tfoot"] {
                for sec in tg.elements().filter(|c| c.name == part) {
                    for row in sec.elements().filter(|c| c.name == "row") {
                        if !self.applies(row) {
                            continue;
                        }
                        let mut cells = Vec::new();
                        let mut col = 0;
                        let busy: Vec<bool> = covered.iter().map(|&c| c > 0).collect();
                        for c in covered.iter_mut() {
                            *c = c.saturating_sub(1);
                        }
                        if let Some(id) = row.attr("id") {
                            self.ids.push((id.to_string(), IdKind::Other, String::new()));
                        }
                        for entry in row.elements().filter(|c| c.name == "entry") {
                            while col < n && busy[col] {
                                col += 1;
                            }
                            let find = |nm: &str| names.iter().position(|x| x == nm);
                            let (st, en) = match entry.attr("spanname").and_then(|s| spans.get(s)) {
                                Some((a, b)) => (Some(*a), Some(*b)),
                                None => (
                                    entry.attr("namest").or_else(|| entry.attr("colname")),
                                    entry.attr("nameend"),
                                ),
                            };
                            let start = st.and_then(find).unwrap_or(col).min(n - 1);
                            let end = en.and_then(find).unwrap_or(start).max(start).min(n - 1);
                            let more: u32 = entry
                                .attr("morerows")
                                .and_then(|m| m.parse().ok())
                                .unwrap_or(0);
                            if more > 0 {
                                for c in covered.iter_mut().take(end + 1).skip(start) {
                                    *c = more;
                                }
                                origin[start] = (end - start + 1, table.rows.len());
                            }
                            let mut blocks = self.sub_blocks(|b| b.mixed(entry, 0));
                            if let Some(figure) = entry.attr("assocfig") {
                                let label = entry.text().trim().to_string();
                                point_at(&mut blocks, figure, &label);
                                if let Some(id) = row.attr("id") {
                                    self.row_spots.push((figure.into(), label, id.into()));
                                }
                            }
                            // Column headings are bold and centred.
                            let head = part == "thead";
                            if head {
                                embolden(&mut blocks);
                            }
                            cells.push(Cell {
                                col: start,
                                span: end - start + 1,
                                blocks,
                                joined: false,
                                center: head || entry.attr("align") == Some("center"),
                            });
                            col = end + 1;
                        }
                        // A row a drawing points to needs a place to go.
                        if let Some(id) = row.attr("id") {
                            if self.row_spots.last().is_some_and(|s| s.2 == id) {
                                if let Some(first) = cells.first_mut() {
                                    first.blocks.insert(0, Block::Anchor(id.to_string()));
                                }
                            }
                        }
                        // Complete the grid: columns the row leaves out are
                        // empty, or continue a cell from above.
                        let mut x = 0;
                        while x < n {
                            if let Some(c) = cells.iter().find(|c| c.col <= x && x < c.col + c.span) {
                                x = c.col + c.span;
                                continue;
                            }
                            let (width, from) = origin[x];
                            let joined = busy[x] && width > 0;
                            let width = if joined { width } else { 1 };
                            let mut blocks = Vec::new();
                            // A heading over several rows sits on the last one.
                            if joined && part == "thead" && covered[x] == 0 {
                                if let Some(c) = table
                                    .rows
                                    .get_mut(from)
                                    .and_then(|r: &mut Vec<Cell>| r.iter_mut().find(|c| c.col == x))
                                {
                                    blocks = std::mem::take(&mut c.blocks);
                                }
                            }
                            cells.push(Cell { col: x, span: width, blocks, joined, center: true });
                            x += width;
                        }
                        cells.sort_by_key(|c| c.col);
                        table.rows.push(cells);
                        if part == "thead" {
                            table.head += 1;
                        }
                    }
                }
            }
            self.out.push(Block::Table(table));
        }
    }

    /// A container whose children are repeated records (tool lists, indexes).
    fn is_row_list(&self, e: &Elem) -> bool {
        let mut rows = 0;
        for c in e.elements() {
            let n = c.name.as_str();
            if n == "title" {
                continue;
            }
            let record = (n.ends_with("-entry") && !n.contains("setup") && n != "tsindx.symptom-entry")
                || n.ends_with("row") && n != "row";
            if !record || c.has_direct_text() {
                return false;
            }
            rows += 1;
        }
        rows > 0
    }

    fn row_table(&mut self, e: &Elem) {
        if let Some(t) = e.child("title") {
            self.title(t, 2, true);
        }
        // Columns are the field names, in the order first met.
        let mut cols: Vec<String> = Vec::new();
        for row in e.elements().filter(|c| c.name != "title") {
            for f in row.elements() {
                if !cols.contains(&f.name) && cols.len() < 9 {
                    cols.push(f.name.clone());
                }
            }
        }
        if cols.is_empty() {
            return;
        }
        let has_itemno = cols.iter().any(|c| c == "itemno");
        let numbered = e
            .elements()
            .any(|c| c.name.ends_with("-entry") && c.attr("id").is_some());
        if numbered && !has_itemno {
            cols.insert(0, "itemno".into());
        }
        let mut table = Table { head: 1, ..Default::default() };
        let heading = |c: &str| match c {
            "itemno" => "Item No.".to_string(),
            "nsn" => "NSN".into(),
            "partno" => "Part Number".into(),
            "name" => "Item Name".into(),
            "ui" => "U/I".into(),
            "qty" => "Qty".into(),
            "cageno" => "CAGEC".into(),
            other => other.replace(['.', '_', '-'], " ").to_uppercase(),
        };
        table.cols = cols
            .iter()
            .map(|c| match c.as_str() {
                "itemno" | "qty" | "ui" => 0.5,
                "name" | "desc" | "action" | "function" | "procedure" => 2.5,
                _ => 1.0,
            })
            .collect();
        table.rows.push(
            cols.iter()
                .enumerate()
                .map(|(i, c)| Cell {
                    col: i,
                    span: 1,
                    joined: false,
                    center: true,
                    blocks: vec![Block::Para {
                        runs: vec![Run { text: heading(c), bold: true, ..Default::default() }],
                        indent: 0,
                        label: String::new(),
                        center: true,
                    }],
                })
                .collect(),
        );
        for row in e.elements().filter(|c| c.name != "title") {
            if !self.applies(row) {
                continue;
            }
            self.item_no += 1;
            let num = row
                .child("itemno")
                .map(|n| n.text())
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| self.item_no.to_string());
            let mut cells = Vec::new();
            for (i, c) in cols.iter().enumerate() {
                let mut blocks = Vec::new();
                if i == 0 {
                    if let Some(id) = row.attr("id") {
                        self.ids.push((id.to_string(), IdKind::Item, num.clone()));
                        blocks.push(Block::Anchor(id.to_string()));
                    }
                }
                if c == "itemno" {
                    blocks.push(Block::Para {
                        runs: vec![Run { text: num.clone(), ..Default::default() }],
                        indent: 0,
                        label: String::new(),
                        center: true,
                    });
                } else {
                    for f in row.elements().filter(|f| &f.name == c) {
                        blocks.extend(self.sub_blocks(|b| {
                            if f.name == "nsn" && f.child("niin").is_some() {
                                let t = format!("{}-{}", f.child_text("fsc"), f.child_text("niin"));
                                b.out.push(Block::Para {
                                    runs: vec![Run { text: t, ..Default::default() }],
                                    indent: 0,
                                    label: String::new(),
                                    center: false,
                                });
                            } else {
                                b.field(f);
                            }
                        }));
                    }
                }
                cells.push(Cell { col: i, span: 1, blocks, joined: false, center: false });
            }
            table.rows.push(cells);
        }
        self.out.push(Block::Table(table));
    }

    /// One record field inside a table cell.
    fn field(&mut self, f: &Elem) {
        if f.name == "callout" {
            let run = self.callout_run(f);
            if !run.text.is_empty() {
                self.out.push(Block::Para {
                    runs: vec![run],
                    indent: 0,
                    label: String::new(),
                    center: false,
                });
            }
        } else if let Some(figure) = f.attr("assocfig") {
            let mut runs = self.text_runs(f);
            let label = plain(&runs);
            for r in runs.iter_mut().filter(|r| r.link.is_none()) {
                r.link = Some(Link::Callout { figure: figure.into(), label: label.clone() });
            }
            if !runs.is_empty() {
                self.out.push(Block::Para { runs, indent: 0, label: String::new(), center: false });
            }
        } else if f.elements().any(|c| is_block(&c.name) || c.name.starts_with("warning")) {
            self.mixed(f, 0);
        } else {
            let mut blocks = Vec::new();
            let mut runs = Runs::new();
            self.inline(f, &mut runs, false, false, &None, &mut blocks);
            trim(&mut runs);
            if !runs.is_empty() {
                self.out.push(Block::Para { runs, indent: 0, label: String::new(), center: false });
            }
            for b in blocks {
                self.elem(b, 0);
            }
        }
    }

    fn pmcs_table(&mut self, e: &Elem) {
        if e.child("pmcs-entry").is_none() {
            self.children(e, 0);
            return;
        }
        if let Some(t) = e.child("title") {
            self.title(t, 2, true);
        }
        let heads = ["Item No.", "Interval", "Item To Be Checked or Serviced", "Procedure",
            "Equipment Not Ready/Available If:"];
        let mut table = Table { cols: vec![0.5, 0.8, 1.3, 3.5, 1.6], head: 1, rows: Vec::new() };
        let text_cell = |col: usize, text: &str, bold: bool| Cell {
            col,
            span: 1,
            joined: false,
            center: bold,
            blocks: vec![Block::Para {
                runs: vec![Run { text: text.to_string(), bold, ..Default::default() }],
                indent: 0,
                label: String::new(),
                center: bold,
            }],
        };
        table
            .rows
            .push(heads.iter().enumerate().map(|(i, h)| text_cell(i, h, true)).collect());
        let mut n = 0;
        for entry in e.elements() {
            if matches!(entry.name.as_str(), "warning" | "caution" | "note" | "csi.alert") {
                // A warning between inspections runs across the whole table.
                let blocks = self.sub_blocks(|b| b.elem(entry, 0));
                table.rows.push(vec![Cell { col: 0, span: 5, blocks, joined: false, center: false }]);
                continue;
            }
            if entry.name != "pmcs-entry" {
                continue;
            }
            n += 1;
            if !self.applies(entry) {
                continue;
            }
            let item = entry.child_text("itemno");
            let item = if item.is_empty() { n.to_string() } else { item };
            let mut cells = vec![text_cell(0, &item, false)];
            if let Some(id) = entry.attr("id") {
                self.ids.push((id.to_string(), IdKind::Item, item.clone()));
                cells[0].blocks.insert(0, Block::Anchor(id.to_string()));
            }
            let mut interval = Vec::new();
            let mut checked = Vec::new();
            let mut proc = Vec::new();
            let mut not_ready = Vec::new();
            for c in entry.elements() {
                match c.name.as_str() {
                    "itemno" => {}
                    "interval" => interval.push(c),
                    "checked" => checked.push(c),
                    "eqpnotavail" => not_ready.push(c),
                    _ => proc.push(c),
                }
            }
            for (col, list) in [interval, checked, proc, not_ready].into_iter().enumerate() {
                self.steps = [0; 6];
                let blocks = self.sub_blocks(|b| {
                    for f in list {
                        b.field(f);
                    }
                });
                cells.push(Cell { col: col + 1, span: 1, blocks, joined: false, center: false });
            }
            table.rows.push(cells);
        }
        self.out.push(Block::Table(table));
    }

    /// The maintenance allocation chart and the two lists that go with it
    /// (tools and test equipment, remarks), each set out as a ruled table.
    fn mac_table(&mut self, e: &Elem) {
        if let Some(t) = e.child("title") {
            self.title(t, 2, true);
        }
        let para = |text: &str, bold: bool, center: bool| Block::Para {
            runs: vec![Run { text: text.to_string(), bold, ..Default::default() }],
            indent: 0,
            label: String::new(),
            center,
        };
        let plain = |col: usize, text: &str, center: bool| Cell {
            col,
            span: 1,
            joined: false,
            center,
            blocks: if text.is_empty() { Vec::new() } else { vec![para(text, false, center)] },
        };
        let head = |col: usize, span: usize, text: &str| Cell {
            col,
            span,
            joined: false,
            center: true,
            blocks: if text.is_empty() { Vec::new() } else { vec![para(text, true, true)] },
        };
        let code_of = |id: &str| -> String {
            self.local.get(id).map(|c| c.text().trim().to_string()).unwrap_or_default()
        };
        let mut table = Table::default();
        match e.name.as_str() {
            "tereqtab" => {
                table.cols = vec![1.0, 0.9, 2.4, 1.6, 1.4];
                table.head = 1;
                table.rows.push(
                    ["TOOLS OR TEST EQUIPMENT REF CODE", "MAINTENANCE LEVEL", "NOMENCLATURE",
                        "NATIONAL STOCK NUMBER", "TOOL NUMBER"]
                        .iter()
                        .enumerate()
                        .map(|(i, t)| head(i, 1, t))
                        .collect(),
                );
                for g in e.elements().filter(|g| g.name == "teref-group" && self.applies(g)) {
                    let nsn = g.child("nsn").map(|n| {
                        [n.child_text("fsc"), n.child_text("niin")]
                            .iter()
                            .map(|s| s.trim().to_string())
                            .filter(|s| !s.is_empty())
                            .collect::<Vec<_>>()
                            .join("-")
                    });
                    let level = g
                        .child("maintenance")
                        .and_then(|m| m.attr("lvl"))
                        .unwrap_or("")
                        .to_uppercase();
                    let code = g.child("terefcode");
                    let mut first = plain(0, code.map(|c| c.text()).unwrap_or_default().trim(), true);
                    if let Some(id) = code.and_then(|c| c.attr("id")) {
                        first.blocks.insert(0, Block::Anchor(id.to_string()));
                    }
                    table.rows.push(vec![
                        first,
                        plain(1, &level, true),
                        plain(2, g.child_text("name").trim(), false),
                        plain(3, &nsn.unwrap_or_default(), false),
                        plain(4, g.child_text("toolno").trim(), false),
                    ]);
                }
            }
            "remarktab" => {
                table.cols = vec![1.0, 5.0];
                table.head = 1;
                table.rows.push(vec![head(0, 1, "REMARKS CODE"), head(1, 1, "REMARKS")]);
                for g in e.elements().filter(|g| g.name == "remark-group" && self.applies(g)) {
                    let mut first = plain(0, g.child_text("remarkcode").trim(), true);
                    if let Some(id) = g.child("remarkcode").and_then(|c| c.attr("id")) {
                        first.blocks.insert(0, Block::Anchor(id.to_string()));
                    }
                    table.rows.push(vec![first, plain(1, g.child_text("remarks").trim(), false)]);
                }
            }
            _ => {
                table.cols = vec![0.9, 2.0, 1.4, 0.6, 0.7, 0.7, 0.6, 1.2, 0.9];
                table.head = 3;
                table.rows.push(vec![
                    head(0, 3, ""),
                    head(3, 4, "MAINTENANCE LEVEL"),
                    head(7, 2, ""),
                ]);
                table.rows.push(vec![
                    head(0, 3, ""),
                    head(3, 2, "FIELD"),
                    head(5, 2, "SUSTAINMENT"),
                    head(7, 2, ""),
                ]);
                table.rows.push(
                    ["GROUP NUMBER", "COMPONENT / ASSEMBLY", "MAINTENANCE FUNCTION", "CREW (C)",
                        "MAINTAINER (F)", "BELOW DEPOT (H)", "DEPOT (D)",
                        "TOOLS AND EQUIPMENT REF CODE", "REMARKS CODE"]
                        .iter()
                        .enumerate()
                        .map(|(i, t)| head(i, 1, t))
                        .collect(),
                );
                for group in e.elements().filter(|g| g.name.starts_with("mac-group") && self.applies(g)) {
                    // Assemblies come straight under the group, or in sub-groups.
                    let mut sets: Vec<&Elem> = Vec::new();
                    if group.child("compassem").is_some() {
                        sets.push(group);
                    }
                    sets.extend(group.elements().filter(|c| c.name.starts_with("compassemgroup")));
                    let mut group_no = Some(group.child_text("groupno").trim().to_string());
                    for set in sets {
                        let mut assembly = set
                            .child("compassem")
                            .map(|c| c.child("name").map(|n| n.text()).unwrap_or_else(|| c.text()))
                            .map(|t| t.trim().to_string());
                        for q in set.elements().filter(|q| q.name.starts_with("qualify") && self.applies(q)) {
                            let function = q
                                .child("maintfunc")
                                .and_then(|m| m.attr("func"))
                                .map(mac_function)
                                .unwrap_or_default();
                            let level = |letter: &str| {
                                q.child("maintclass-2lvl")
                                    .or_else(|| q.child("maintclass"))
                                    .map(|m| m.child_text(letter).trim().to_string())
                                    .unwrap_or_default()
                            };
                            let refs = |list: &str, one: &str| -> String {
                                q.child(list)
                                    .map(|l| {
                                        l.elements()
                                            .filter(|r| r.name == one)
                                            .filter_map(|r| r.attr("refs"))
                                            .map(code_of)
                                            .filter(|c| !c.is_empty())
                                            .collect::<Vec<_>>()
                                            .join(", ")
                                    })
                                    .unwrap_or_default()
                            };
                            table.rows.push(vec![
                                plain(0, &group_no.take().unwrap_or_default(), false),
                                plain(1, &assembly.take().unwrap_or_default(), false),
                                plain(2, &function, false),
                                plain(3, &level("c"), true),
                                plain(4, &level("f"), true),
                                plain(5, &level("h"), true),
                                plain(6, &level("d"), true),
                                plain(7, &refs("terefs", "teref"), false),
                                plain(8, &refs("remarkrefs", "remarkref"), true),
                            ]);
                        }
                    }
                }
            }
        }
        if table.rows.len() > table.head {
            self.out.push(Block::Table(table));
        }
    }

    fn initial_setup(&mut self, e: &Elem) {
        self.out.push(Block::Title {
            runs: vec![Run { text: "INITIAL SETUP:".into(), ..Default::default() }],
            level: 1,
            center: false,
        });
        for group in e.elements() {
            if !self.applies(group) {
                continue;
            }
            let heading = match group.name.as_str() {
                "testeqp" => "Test Equipment",
                "tools" => "Tools and Special Tools",
                "spectools" => "Special Tools",
                "mtrlpart" => "Materials/Parts",
                "mrp" => "Mandatory Replacement Parts",
                "persnreq" => "Personnel Required",
                "ref" => "References",
                "eqpconds" => "Equipment Conditions",
                "specenvcond" => "Special Environmental Conditions",
                "drawrq" => "Drawings Required",
                _ => "",
            };
            if !heading.is_empty() {
                self.out.push(Block::Title {
                    runs: vec![Run { text: heading.into(), ..Default::default() }],
                    level: 2,
                    center: false,
                });
            }
            // The items of a group are set as close lines of one paragraph.
            let mut lines = Runs::new();
            for item in group.elements() {
                if !self.applies(item) {
                    continue;
                }
                if item.attr("applicable").is_some() {
                    self.setup_lines(&mut lines);
                }
                let opened = self.open_applic(item);
                let mut runs = Runs::new();
                let mut blocks = Vec::new();
                let mut after = Vec::new();
                for c in item.elements() {
                    match c.name.as_str() {
                        "itemref" | "teref" => {
                            let mut r = Runs::new();
                            self.inline(c, &mut r, false, false, &None, &mut blocks);
                            trim(&mut r);
                            if !r.is_empty() {
                                after.extend(r);
                            }
                        }
                        "qty" if !c.text().trim().is_empty() => {
                            let t = format!(" ({})", c.text().trim());
                            Self::push_run(&mut runs, &t, false, false, None);
                        }
                        _ => {
                            Self::push_run(&mut runs, " ", false, false, None);
                            self.inline_elem(c, &mut runs, false, false, &None, &mut blocks);
                            // A reference to a whole work package names it too.
                            if group.name == "ref" {
                                self.name_reference(c, &mut runs);
                            }
                        }
                    }
                }
                if item.has_direct_text() || item.name == "xref" {
                    self.inline(item, &mut runs, false, false, &None, &mut blocks);
                }
                trim(&mut runs);
                if !after.is_empty() {
                    if !runs.is_empty() {
                        runs.push(Run { text: " (".into(), ..Default::default() });
                        runs.extend(after);
                        runs.push(Run { text: ")".into(), ..Default::default() });
                    } else {
                        runs = after;
                    }
                }
                if !runs.is_empty() {
                    if !lines.is_empty() {
                        lines.push(Run { text: "\n".into(), ..Default::default() });
                    }
                    lines.extend(runs);
                }
                if !blocks.is_empty() || opened {
                    self.setup_lines(&mut lines);
                }
                for b in blocks {
                    self.elem(b, SETUP_INDENT);
                }
                self.close_applic(opened);
            }
            self.setup_lines(&mut lines);
        }
        self.out.push(Block::Rule);
    }

    fn setup_lines(&mut self, lines: &mut Runs) {
        if !lines.is_empty() {
            self.out.push(Block::Para {
                runs: std::mem::take(lines),
                indent: SETUP_INDENT,
                label: String::new(),
                center: false,
            });
        }
    }

    /// "WP 0004, Title" for a setup reference that names a whole work package.
    fn name_reference(&self, e: &Elem, runs: &mut Runs) {
        let whole = e.name == "xref"
            && ["figid", "tableid", "itemid", "stepstart", "taskid", "stepend", "termdefid"]
                .iter()
                .all(|a| e.attr(a).is_none());
        let Some(wp) = e.attr("wpid").filter(|_| whole) else { return };
        let refs = self.o.refs;
        let Some(&d) = refs.wpids.get(&wp.to_ascii_lowercase()) else { return };
        let (Some(label), Some(title)) = (refs.labels.get(d as usize), refs.titles.get(d as usize))
        else {
            return;
        };
        if !label.is_empty() && !title.is_empty() {
            if let Some(last) = runs.last_mut().filter(|r| r.text == *label) {
                last.text = format!("{label}, {title}");
            }
        }
    }

    /// A troubleshooting logic tree. Its steps are numbered right through,
    /// and anything written between its blocks (warnings most of all) stays
    /// where the file puts it.
    fn logic_proc(&mut self, e: &Elem) {
        self.steps = [0; 6];
        let mut first_steps: HashMap<String, String> = HashMap::new();
        let from = self.out.len();
        for blk in e.elements() {
            if !self.applies(blk) {
                continue;
            }
            match blk.name.as_str() {
                "title" => self.title(blk, 1, false),
                "origin" | "testblock" | "endblock" => {
                    let origin = blk.name == "origin";
                    let end = blk.name == "endblock";
                    let id = blk
                        .attr(if origin { "origin" } else { "branch" })
                        .or_else(|| blk.attr("id"))
                        .map_or_else(|| format!("block {}", self.out.len()), str::to_string);
                    let mut answers = Vec::new();
                    self.first_step.clear();
                    let mut body = self.sub_blocks(|b| {
                        for c in blk.elements() {
                            match c.name.as_str() {
                                "answer" => answers.push(b.answer(c)),
                                "test" => {
                                    for t in c.elements() {
                                        if t.name == "title" {
                                            b.title(t, 2, false);
                                        } else {
                                            b.elem(t, 0);
                                        }
                                    }
                                }
                                _ => b.elem(c, 0),
                            }
                        }
                    });
                    if end {
                        body.push(Block::EndTask);
                        self.tree_ends = true;
                    }
                    first_steps.insert(id.clone(), std::mem::take(&mut self.first_step));
                    self.ids.push((id.clone(), IdKind::Other, String::new()));
                    self.out.push(Block::Anchor(id.clone()));
                    self.out.push(Block::Test(Test { id, body, answers, origin, end }));
                }
                _ => self.elem(blk, 0),
            }
        }
        for b in &mut self.out[from..] {
            if let Block::Test(t) = b {
                for a in &mut t.answers {
                    a.step = first_steps.get(&a.to).cloned().unwrap_or_default();
                }
            }
        }
    }

    fn answer(&mut self, e: &Elem) -> Answer {
        let label = match e.attr("answerval") {
            // A reading is written as the file gives it.
            Some("value") => e.attr("value").unwrap_or("VALUE").to_string(),
            Some(word) => word.to_uppercase(),
            None => e.attr("value").unwrap_or("NEXT").to_uppercase(),
        };
        let result = if e.children.is_empty() {
            Vec::new()
        } else {
            self.sub_blocks(|b| b.mixed(e, 0))
        };
        Answer {
            label,
            to: e.attr("idref").unwrap_or("").to_string(),
            step: String::new(),
            result,
        }
    }

    fn function_group(&mut self, e: &Elem) {
        let tidy = |s: String| s.split_whitespace().collect::<Vec<_>>().join(" ");
        let (code, title) = (tidy(e.child_text("fnccode")), tidy(e.child_text("fnctitle")));
        self.groups.push((self.out.len(), code, title));
        let mut lines = vec![format!("DESCRIPTION: GROUP {}", e.child_text("fnccode"))];
        lines.push(e.child_text("fnctitle"));
        let mut part = String::new();
        for c in e.elements() {
            match c.name.as_str() {
                "partno" => part = c.text(),
                "smr" => {
                    lines.push(format!("{part} ({})", smr(c)));
                    part.clear();
                }
                _ => {}
            }
        }
        if !part.is_empty() {
            lines.push(part);
        }
        // One block: the lines line up after the "DESCRIPTION:" label.
        lines[0] = lines[0].trim_start_matches("DESCRIPTION: ").to_string();
        self.out.push(Block::Para {
            runs: vec![Run { text: lines.join("\n"), bold: true, ..Default::default() }],
            indent: LABEL_COLUMN,
            label: "DESCRIPTION:".into(),
            center: false,
        });
        self.out.push(Block::Rule);
    }

    fn part_item(&mut self, e: &Elem, callout: &str) {
        if !self.applies(e) {
            return;
        }
        let own = e
            .elements()
            .find(|c| c.name == "callout")
            .and_then(|c| c.attr("label"))
            .unwrap_or(callout)
            .to_string();
        let drawings: Vec<String> = e
            .elements()
            .filter(|c| c.name == "callout" && self.applies(c))
            .map(|c| c.attr("assocfig").unwrap_or("").to_string())
            .collect();
        for assoc in &drawings {
            let on = self
                .figures
                .iter()
                .position(|f| f.id == *assoc || f.sheet_ids.iter().any(|s| s == assoc))
                .or((!self.figures.is_empty()).then_some(0));
            if let Some(f) = on.map(|i| &mut self.figures[i]) {
                if !f.callouts.contains(&own) {
                    f.callouts.push(own.clone());
                }
            }
        }
        if let Some(id) = e.attr("id") {
            self.ids.push((id.to_string(), IdKind::Item, own.clone()));
            self.out.push(Block::Anchor(id.to_string()));
        }
        if e.child("pi.item").is_some() {
            for c in e.elements().filter(|c| c.name == "pi.item") {
                self.part_item(c, &own);
            }
            return;
        }
        let mut name = Runs::new();
        let mut rest = Runs::new();
        let mut p = Part {
            item: own,
            drawings,
            applic: e.attr("applicable").map(|a| self.label_for(a)).unwrap_or_default(),
            id: e.attr("id").unwrap_or("").to_string(),
            ..Default::default()
        };
        let line = |text: String| vec![Run { text, ..Default::default() }];
        if let Some(kind) = e.attr("type") {
            p.more.push(("TYPE", line(kind.to_string())));
        }
        for (flag, label) in PART_FLAGS {
            if e.attr(flag) == Some("yes") || e.elements().any(|c| c.attr(flag) == Some("yes")) {
                p.more.push((label, line("YES".into())));
            }
        }
        for c in e.elements() {
            match c.name.as_str() {
                "nha_item" if p.nha.is_none() => {
                    p.nha = c.attr("nha.ref").and_then(|id| {
                        let doc = self.o.refs.ids.get(id)?.doc;
                        Some(if doc == self.o.doc {
                            Link::Anchor(id.to_string())
                        } else {
                            Link::Doc { doc, anchor: Some(id.to_string()) }
                        })
                    });
                }
                "ui" => {
                    let mut runs = self.every_run(c);
                    if let Some(um) = c.attr("um") {
                        runs.extend(line(format!(" {um}")));
                    }
                    p.more.push(("UI", runs));
                }
                "usbefserno" => {
                    let ends = [c.attr("beginserno"), c.attr("endserno")];
                    let text = ends.into_iter().flatten().collect::<Vec<_>>().join(" - ");
                    if !text.is_empty() {
                        p.more.push(("USBL EFF SER NO", line(text)));
                    }
                }
                "qty_per_end_item" => p.more.push(("QTY/EI (MC)", self.every_run(c))),
                "smr" => p.smr = smr(c),
                "nsn" => {
                    let (f, n) = (c.child_text("fsc"), c.child_text("niin"));
                    p.nsn = if n.is_empty() { c.text() } else { format!("{f}-{n}") };
                }
                "cageno" => p.cagec = c.text(),
                "partno" => p.partno = c.text(),
                "name" => name = self.every_run(c),
                "desc" => rest = self.every_run(c),
                "desc-uoc" => {
                    if let Some(n) = c.child("name") {
                        name = self.every_run(n);
                    }
                    for part in c.elements().filter(|x| x.name != "name") {
                        rest.extend(self.every_run(part));
                    }
                }
                "refdes" => p.more.push(("REFDES", self.every_run(c))),
                // What a kit holds, with where each piece is drawn.
                "kititem" => {
                    let mut runs = line(c.child_text("name"));
                    let qty = c.child_text("qty");
                    if !qty.is_empty() {
                        runs.extend(line(format!(" ({qty})")));
                    }
                    for x in c.elements().filter(|x| x.name == "callout") {
                        runs.extend(line(", ".into()));
                        runs.push(self.callout_run(x));
                    }
                    match p.more.iter_mut().find(|m| m.0 == "KIT INCLUDES") {
                        Some(kit) => {
                            kit.1.extend(line("\n".into()));
                            kit.1.extend(runs);
                        }
                        None => p.more.push(("KIT INCLUDES", runs)),
                    }
                }
                "um" => p.more.push(("UM", self.every_run(c))),
                "boi" => p.more.push(("BASIS OF ISSUE", self.every_run(c))),
                "qty" if p.qty.is_empty() => p.qty = c.text(),
                "uoc" => {
                    if !p.uoc.is_empty() {
                        p.uoc.push_str(", ");
                    }
                    p.uoc.push_str(&c.text());
                }
                "part.breakdown.ref" => {
                    p.breakdown = c
                        .attr("idref")
                        .and_then(|w| self.o.refs.wpids.get(&w.to_ascii_lowercase()))
                        .map(|&d| Link::Doc { doc: d, anchor: None });
                }
                _ => {}
            }
        }
        if !name.is_empty() && !rest.is_empty() {
            name.push(Run { text: " ".into(), ..Default::default() });
        }
        name.extend(rest);
        trim(&mut name);
        p.more.retain(|m| !m.1.is_empty());
        // In the original's order, however the file has them.
        p.more.sort_by_key(|m| PART_LINES.iter().position(|l| *l == m.0));
        // The source code decides whether the part can be ordered.
        let source = e.child("smr").and_then(|s| s.attr("sourcecode")).unwrap_or(&p.smr);
        p.orderable = source.starts_with('P')
            || ["XB", "XC", "XD"].iter().any(|x| source.starts_with(x));
        p.description = plain(&name).trim().to_string();
        p.runs = name;
        self.out.push(Block::Part(p));
    }

    /// All the words of `e` as one line, keeping their links.
    fn every_run(&mut self, e: &Elem) -> Runs {
        let mut blocks = Vec::new();
        let mut runs = self.runs_of(e, &mut blocks);
        for b in blocks {
            let more = self.every_run(b);
            if !more.is_empty() {
                if !runs.is_empty() {
                    runs.push(Run { text: " ".into(), ..Default::default() });
                }
                runs.extend(more);
            }
        }
        runs
    }

    /// A notice with a bold run-in heading; `standard` is used when the
    /// manual leaves the wording to the reader.
    fn notice(&mut self, e: &Elem, heading: &str, standard: &str) {
        let mut runs = vec![Run {
            text: format!("{heading} – "),
            bold: true,
            ..Default::default()
        }];
        let mut blocks = Vec::new();
        if e.text().trim().is_empty() && e.elements().next().is_none() {
            Self::push_run(&mut runs, standard, false, false, None);
        } else {
            for c in e.elements() {
                match c.name.as_str() {
                    "title" => {}
                    "para" => {
                        Self::push_run(&mut runs, " ", false, false, None);
                        self.inline(c, &mut runs, false, false, &None, &mut blocks);
                    }
                    _ => self.inline_elem(c, &mut runs, false, false, &None, &mut blocks),
                }
            }
            if e.has_direct_text() && e.elements().next().is_none() {
                self.inline(e, &mut runs, false, false, &None, &mut blocks);
            }
        }
        trim(&mut runs);
        self.out.push(Block::Para { runs, indent: 0, label: String::new(), center: false });
        for b in blocks {
            self.elem(b, 0);
        }
    }

    /// Distribution statements are written from coded reasons.
    fn distribution(&mut self, e: &Elem) {
        let letter = e.name.chars().next().unwrap_or('d').to_ascii_uppercase();
        let who = match letter {
            'A' => "Approved for public release, distribution is unlimited",
            'B' => "Distribution authorized to U.S. Government Agencies only",
            'C' => "Distribution authorized to U.S. Government Agencies and their Subcontractors only",
            'D' => "Distribution authorized to the Department of Defense and U.S. DoD contractors only",
            'E' => "Distribution authorized to DOD Components only",
            'F' => "Further dissemination only as directed",
            _ => "Distribution authorized to U.S. Government Agencies and private individuals or enterprises eligible to obtain export-controlled technical data in accordance with DoD Directive 5230.25",
        };
        let mut text = who.to_string();
        for c in e.elements() {
            let reason = match c.name.as_str() {
                "adminops" => "Administrative or Operational Use",
                "cntrctperform" => "Contractor Performance Evaluation",
                "crittech" => "Critical Technology",
                "exportctrl" => "Export Controlled",
                "frgngvt" => "Foreign Government Information",
                "milsprt" => "Direct Military Support",
                "opsec" => "Operations Security",
                "premature" => "Premature Dissemination",
                "proprietary" => "Proprietary Information",
                "softwaredoc" => "Software Documentation",
                "specauth" => "Specific Authority",
                "testeval" => "Test and Evaluation",
                "vulninfo" => "Vulnerability Information",
                _ => continue,
            };
            text.push_str("; ");
            text.push_str(reason);
            if let Some(r) = c.attr("distreason") {
                text.push_str(" - ");
                text.push_str(r);
            }
        }
        let date = e.child_text("reasondate");
        if !date.is_empty() {
            text.push_str(&format!("; {date}"));
        }
        text.push('.');
        let agent = e.child_text("releaseagent");
        if !agent.is_empty() {
            let lead = if letter == 'X' {
                "Controlling DoD office is"
            } else {
                "Other requests for this document shall be referred to"
            };
            text.push_str(&format!(" {lead} {}.", agent.trim_end_matches('.')));
        }
        let runs = vec![
            Run { text: format!("DISTRIBUTION STATEMENT {letter} – "), bold: true, ..Default::default() },
            Run { text, ..Default::default() },
        ];
        self.out.push(Block::Para { runs, indent: 0, label: String::new(), center: false });
    }

    fn centred(&mut self, text: String) {
        if !text.is_empty() {
            self.out.push(Block::Title {
                runs: vec![Run { text, ..Default::default() }],
                level: 0,
                center: true,
            });
        }
    }

    /// Model names, each followed by its stock, part and equipment numbers.
    fn nomenclature(&mut self, e: &Elem) {
        let mut line: Vec<String> = Vec::new();
        for c in e.elements() {
            if !self.applies(c) {
                continue;
            }
            match c.name.as_str() {
                "nsn" => {
                    let (f, n) = (c.child_text("fsc"), c.child_text("niin"));
                    let nsn = if n.is_empty() { c.text() } else { format!("{f}-{n}") };
                    line.push(format!("(NSN: {nsn})"));
                }
                "partno" => line.push(format!("(P/N: {})", c.text())),
                "eic" => line.push(format!("(EIC: {})", c.text())),
                _ => {
                    self.centred(std::mem::take(&mut line).join("  "));
                    self.centred(c.text());
                }
            }
        }
        self.centred(line.join("  "));
    }

    fn title_page(&mut self, e: &Elem) {
        self.cover = true;
        for c in e.elements() {
            if !self.applies(c) {
                continue;
            }
            match c.name.as_str() {
                "sysnomen" => self.nomenclature(c),
                "tmno" => {
                    self.title(c, 0, true);
                    self.out.push(Block::Rule);
                }
                "reporting" | "reporting.errors" | "super" | "supersedes" | "dist"
                | "d.statement" | "export" | "destr" | "notices" => self.elem(c, 0),
                "nsn" if c.child("niin").is_some() => {
                    let text =
                        format!("(NSN: {}-{})", c.child_text("fsc"), c.child_text("niin"));
                    self.out.push(Block::Title {
                        runs: vec![Run { text, ..Default::default() }],
                        level: 0,
                        center: true,
                    });
                }
                _ => {
                    if c.has_direct_text() {
                        let mut blocks = Vec::new();
                        let runs = self.runs_of(c, &mut blocks);
                        self.out.push(Block::Title { runs, level: 0, center: true });
                        for b in blocks {
                            self.elem(b, 0);
                        }
                    } else if c.name == "graphic" || c.name == "figure" {
                        self.elem(c, 0);
                    } else {
                        self.title_page(c);
                    }
                }
            }
        }
    }
}

fn standard_heading(name: &str) -> Option<&'static str> {
    Some(match name {
        "eqpinfo" => "EQUIPMENT CHARACTERISTICS, CAPABILITIES, AND FEATURES",
        "eqpdata" => "EQUIPMENT DATA",
        "locdesc" => "LOCATION AND DESCRIPTION OF MAJOR COMPONENTS",
        "eqpconfig" => "EQUIPMENT CONFIGURATION",
        "howtouse" => "HOW TO USE",
        _ => return None,
    })
}

/// Paragraph indent used for text that follows a bold label column.
pub const LABEL_COLUMN: u8 = 99;
/// The slight indent of the items under "INITIAL SETUP:".
pub const SETUP_INDENT: u8 = 98;
/// `LEVELLED + n` is the n-th step in of numbered paragraphs.
pub const LEVELLED: u8 = 100;

/// How far in a paragraph of that indent starts, in screen units.
pub fn indent_width(indent: u8) -> f32 {
    if indent == LABEL_COLUMN {
        142.0
    } else if indent == SETUP_INDENT {
        25.0
    } else if indent >= LEVELLED {
        (indent - LEVELLED).min(7) as f32 * 62.5
    } else if indent == 0 {
        0.0
    } else {
        48.0 + indent.min(6) as f32 * 38.0
    }
}

const EXPORT_WARNING: &str = "This document contains technical data whose export is restricted by \
the Arms Export Control Act (Section 2751 of Title 22, United States Code) or the Export Control \
Reform Act of 2018 (Chapter 58 Sections 4801-4852 of Title 50, United States Code). Violations of \
these export laws are subject to severe criminal penalties. Disseminate in accordance with \
provisions of DoD Directive 5230.25 and DoD Instruction 2040.02.";

const DESTRUCTION_NOTICE: &str = "For classified documents, follow the procedures in DOD 5220.22-M \
and/or DODM 5200.01. For unclassified, limited documents, destroy by any method that will prevent \
disclosure of contents or reconstruction of the document.";

fn is_block_step(name: &str) -> bool {
    name.starts_with("step") || name.starts_with("pmcsstep")
}

/// Yes/no marks a parts-list line can carry, with the names they show under.
const PART_FLAGS: [(&str, &str); 6] = [
    ("hci", "HCI"),
    ("esd", "ESD"),
    ("fscap", "FSCAP"),
    ("mrp", "MRP"),
    ("csi", "CSI"),
    ("tereq", "TEREQ"),
];

/// The order of the supplemental lines under a part.
const PART_LINES: [&str; 14] = [
    "REFDES",
    "TYPE",
    "UI",
    "UM",
    "USBL EFF SER NO",
    "BASIS OF ISSUE",
    "HCI",
    "ESD",
    "FSCAP",
    "MRP",
    "CSI",
    "TEREQ",
    "QTY/EI (MC)",
    "KIT INCLUDES",
];

fn smr(e: &Elem) -> String {
    let joined = format!(
        "{}{}{}",
        e.attr("sourcecode").unwrap_or(""),
        e.attr("maintcode").unwrap_or(""),
        e.attr("recovercode").unwrap_or("")
    );
    if joined.is_empty() {
        e.text()
    } else {
        joined
    }
}

fn col_width(w: &str) -> f32 {
    let num: f32 = w
        .trim()
        .trim_end_matches(|c: char| c.is_alphabetic() || c == '*' || c == '%')
        .parse()
        .unwrap_or(1.0);
    let unit = w.trim().trim_start_matches(|c: char| c.is_ascii_digit() || c == '.');
    let v = match unit {
        "in" => num,
        "cm" => num / 2.54,
        "mm" => num / 25.4,
        "pt" => num / 72.0,
        "pi" => num / 6.0,
        _ => num,
    };
    v.max(0.2)
}

fn trim(runs: &mut Runs) {
    while let Some(first) = runs.first_mut() {
        let t = first.text.trim_start_matches([' ', '\n']).len();
        let cut = first.text.len() - t;
        first.text.drain(..cut);
        if first.text.is_empty() {
            runs.remove(0);
        } else {
            break;
        }
    }
    while let Some(last) = runs.last_mut() {
        let t = last.text.trim_end_matches([' ', '\n']).len();
        last.text.truncate(t);
        if last.text.is_empty() {
            runs.pop();
        } else {
            break;
        }
    }
}
