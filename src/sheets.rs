//! The two parts spreadsheets (`.xlsx`): a work package's parts list, laid out
//! like the one the original writes, and the contents of the parts cart.

use std::fmt::Write as _;

use crate::doc::{self, Block, Page, Part};
use crate::notes_file::{clipped, escape_xml, zip};
use crate::store::CartItem;

const DECLARATION: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>";
const MAIN: &str = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";
const RELS: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const PACKAGE_RELS: &str = "http://schemas.openxmlformats.org/package/2006/relationships";

/// Cell styles, in the order the style sheet lists them.
const LOCKED: u8 = 0;
const OPEN: u8 = 1;
const BOLD: u8 = 2;
const BOLD_RIGHT: u8 = 3;
const RIGHT: u8 = 4;
const BOLD_OPEN: u8 = 5;

/// The parts columns: heading and width.
const PARTS: [(&str, u32); 24] = [
    ("Item", 12),
    ("SMR", 46),
    ("NSN", 19),
    ("CAGEC", 8),
    ("Part Number", 15),
    ("Description", 40),
    ("Qty", 6),
    ("QTY/EI (MC)", 14),
    ("UOC(s)", 9),
    ("UI", 5),
    ("RefDes", 9),
    ("USABLE ON ASSEMBLY", 21),
    ("TYPE", 7),
    ("MRP", 6),
    ("HCI", 6),
    ("ESD", 6),
    ("FSCAP", 8),
    ("CSI", 6),
    ("TEREQ", 8),
    ("USBL EFF SER NO", 18),
    ("BOI", 6),
    ("INTERCHANGEABILITY", 21),
    ("DESCRIPTION FOR LOCATION", 27),
    ("Additional Info", 18),
];
const QTY: usize = 6;
/// Columns up to the quantity always show; later ones only when filled.
const ALWAYS: usize = QTY + 1;

// ---- Building a workbook ----

/// One worksheet of a workbook: its name and its XML.
struct Sheet {
    name: String,
    xml: String,
}

/// The column letter for a zero-based column number.
fn column(i: usize) -> char {
    (b'A' + i as u8) as char
}

/// Writes a text cell.
fn text_cell(out: &mut String, col: usize, row: usize, style: u8, value: &str) {
    let _ = write!(
        out,
        "<c r=\"{}{row}\" s=\"{style}\" t=\"str\"><v xml:space=\"preserve\">{}</v></c>",
        column(col),
        escape_xml(clipped(value))
    );
}

/// A quantity goes in as a number when it is one.
fn qty_cell(out: &mut String, col: usize, row: usize, value: &str) {
    match value.trim().parse::<u32>() {
        Ok(n) => {
            let _ = write!(out, "<c r=\"{}{row}\" s=\"{RIGHT}\"><v>{n}</v></c>", column(col));
        }
        Err(_) => text_cell(out, col, row, RIGHT, value),
    }
}

/// The cells of a parts row, in the order of the PARTS columns.
fn values(p: &Part) -> [String; PARTS.len()] {
    let more = |label: &str| {
        p.more.iter().find(|m| m.0 == label).map(|m| doc::plain(&m.1)).unwrap_or_default()
    };
    let nsn = if p.nsn.trim_matches('-').is_empty() { String::new() } else { p.nsn.clone() };
    let unit = more("UI");
    [
        p.item.clone(),
        p.smr.clone(),
        nsn,
        p.cagec.clone(),
        p.partno.clone(),
        p.description.clone(),
        // A line with no quantity reads as none.
        if p.qty.trim().is_empty() { "0".into() } else { p.qty.clone() },
        more("QTY/EI (MC)"),
        p.uoc.clone(),
        if unit.is_empty() { more("UM") } else { unit },
        more("REFDES"),
        String::new(),
        more("TYPE"),
        more("MRP"),
        more("HCI"),
        more("ESD"),
        more("FSCAP"),
        more("CSI"),
        more("TEREQ"),
        more("USBL EFF SER NO"),
        more("BASIS OF ISSUE"),
        String::new(),
        String::new(),
        p.applic.clone(),
    ]
}

/// A sheet name Excel accepts.
fn sheet_name(title: &str, taken: &[Sheet]) -> String {
    let clean: String = title
        .chars()
        .map(|c| if "[]:*?/\\".contains(c) { ' ' } else { c })
        .take(30)
        .collect();
    let clean = if clean.trim().is_empty() { "Parts".to_string() } else { clean };
    let mut name = clean.clone();
    let mut n = 1;
    while taken.iter().any(|s| s.name.eq_ignore_ascii_case(&name)) {
        n += 1;
        name = format!("{} {n}", clean.chars().take(26).collect::<String>().trim_end());
    }
    name
}

/// The XML of a worksheet with its column widths, rows and an optional filter.
fn worksheet(widths: &[(u32, bool)], rows: &str, filter: &str) -> String {
    let mut s = format!("{DECLARATION}<worksheet xmlns=\"{MAIN}\"><cols>");
    for (i, (width, hidden)) in widths.iter().enumerate() {
        let hidden = if *hidden { " hidden=\"1\"" } else { "" };
        let _ = write!(
            s,
            "<col min=\"{0}\" max=\"{0}\" width=\"{width}\" style=\"{OPEN}\"{hidden} customWidth=\"1\"/>",
            i + 1
        );
    }
    let _ = write!(
        s,
        "</cols><sheetData>{rows}</sheetData><sheetProtection sheet=\"1\" objects=\"1\" scenarios=\"1\" \
         formatColumns=\"0\" formatRows=\"0\" insertRows=\"0\" deleteRows=\"0\" sort=\"0\" autoFilter=\"0\"/>\
         <autoFilter ref=\"{filter}\"/></worksheet>"
    );
    s
}

/// One group of a parts list: two title lines, a gap, headings, the parts.
fn parts_sheet(code: &str, title: &str, parts: &[&Part], taken: &[Sheet]) -> Sheet {
    let heading = if code.is_empty() { title.to_string() } else { format!("{code}  {title}") };
    let group = if code.is_empty() { String::new() } else { format!("{code} {title}") };
    let rows: Vec<_> = parts.iter().map(|p| values(p)).collect();
    let hidden: Vec<bool> = (0..PARTS.len())
        .map(|i| i >= ALWAYS && rows.iter().all(|r| r[i].is_empty()))
        .collect();
    let mut s = String::new();
    for (row, label, value) in [(1, "Title", &heading), (2, "FNC Group", &group)] {
        let _ = write!(s, "<row r=\"{row}\">");
        text_cell(&mut s, 0, row, BOLD, label);
        text_cell(&mut s, 1, row, LOCKED, value);
        s.push_str("</row>");
    }
    s.push_str("<row r=\"4\">");
    for (i, (name, _)) in PARTS.iter().enumerate() {
        let style = match i {
            QTY => BOLD_RIGHT,
            i if i < ALWAYS => BOLD,
            _ => BOLD_OPEN,
        };
        text_cell(&mut s, i, 4, style, name);
    }
    s.push_str("</row>");
    for (n, values) in rows.iter().enumerate() {
        let row = n + 5;
        let _ = write!(s, "<row r=\"{row}\">");
        for (i, value) in values.iter().enumerate() {
            match i {
                QTY => qty_cell(&mut s, i, row, value),
                i => text_cell(&mut s, i, row, if i < ALWAYS { LOCKED } else { OPEN }, value),
            }
        }
        s.push_str("</row>");
    }
    let widths: Vec<_> = PARTS.iter().zip(&hidden).map(|(p, &h)| (p.1, h)).collect();
    Sheet { name: sheet_name(&heading, taken), xml: worksheet(&widths, &s, "A4:G4") }
}

/// Packs the sheets into the .xlsx file (a zip of XML parts).
fn workbook(sheets: &[Sheet]) -> Vec<u8> {
    let mut types = format!(
        "{DECLARATION}<Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\">\
         <Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/>\
         <Default Extension=\"xml\" ContentType=\"application/xml\"/>\
         <Override PartName=\"/xl/workbook.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml\"/>\
         <Override PartName=\"/xl/styles.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.spreadsheetml.styles+xml\"/>"
    );
    let mut list = format!("{DECLARATION}<workbook xmlns=\"{MAIN}\" xmlns:r=\"{RELS}\"><sheets>");
    let mut relations = format!("{DECLARATION}<Relationships xmlns=\"{PACKAGE_RELS}\">");
    let mut names = Vec::new();
    for (i, sheet) in sheets.iter().enumerate() {
        let n = i + 1;
        let _ = write!(
            types,
            "<Override PartName=\"/xl/worksheets/sheet{n}.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml\"/>"
        );
        let _ = write!(
            list,
            "<sheet name=\"{}\" sheetId=\"{n}\" r:id=\"rId{n}\"/>",
            escape_xml(&sheet.name)
        );
        let _ = write!(
            relations,
            "<Relationship Id=\"rId{n}\" Type=\"{RELS}/worksheet\" Target=\"worksheets/sheet{n}.xml\"/>"
        );
        names.push(format!("xl/worksheets/sheet{n}.xml"));
    }
    types.push_str("</Types>");
    list.push_str("</sheets></workbook>");
    let _ = write!(
        relations,
        "<Relationship Id=\"rId{}\" Type=\"{RELS}/styles\" Target=\"styles.xml\"/></Relationships>",
        sheets.len() + 1
    );
    let root = format!(
        "{DECLARATION}<Relationships xmlns=\"{PACKAGE_RELS}\">\
         <Relationship Id=\"rId1\" Type=\"{RELS}/officeDocument\" Target=\"xl/workbook.xml\"/></Relationships>"
    );
    let xf = |font: u8, extra: &str| {
        format!("<xf numFmtId=\"0\" fontId=\"{font}\" fillId=\"0\" borderId=\"0\" xfId=\"0\">{extra}</xf>")
    };
    let free = "<protection locked=\"0\"/>";
    let right = "<alignment horizontal=\"right\"/>";
    let cells = [
        xf(0, ""),
        xf(0, free),
        xf(1, ""),
        xf(1, right),
        xf(0, right),
        xf(1, free),
    ]
    .concat();
    let font = |bold: &str| format!("<font>{bold}<sz val=\"11\"/><name val=\"Calibri\"/><family val=\"2\"/></font>");
    let styles = format!(
        "{DECLARATION}<styleSheet xmlns=\"{MAIN}\"><fonts count=\"2\">{}{}</fonts>\
         <fills count=\"2\"><fill><patternFill patternType=\"none\"/></fill><fill><patternFill patternType=\"gray125\"/></fill></fills>\
         <borders count=\"1\"><border><left/><right/><top/><bottom/><diagonal/></border></borders>\
         <cellStyleXfs count=\"1\"><xf numFmtId=\"0\" fontId=\"0\" fillId=\"0\" borderId=\"0\"/></cellStyleXfs>\
         <cellXfs count=\"6\">{cells}</cellXfs>\
         <cellStyles count=\"1\"><cellStyle name=\"Normal\" xfId=\"0\" builtinId=\"0\"/></cellStyles></styleSheet>",
        font(""),
        font("<b/>"),
    );
    let mut files: Vec<(&str, &str)> = vec![
        ("[Content_Types].xml", &types),
        ("_rels/.rels", &root),
        ("xl/workbook.xml", &list),
        ("xl/_rels/workbook.xml.rels", &relations),
        ("xl/styles.xml", &styles),
    ];
    files.extend(names.iter().zip(sheets).map(|(n, s)| (n.as_str(), s.xml.as_str())));
    zip(&files)
}

/// The parts list of a work package, one sheet for each of its groups.
pub fn parts(page: &Page, title: &str) -> Vec<u8> {
    let mut sheets: Vec<Sheet> = Vec::new();
    let mut starts: Vec<(usize, &str, &str)> =
        page.groups.iter().map(|g| (g.0, g.1.as_str(), g.2.as_str())).collect();
    // Parts ahead of any group heading go under the page's own title.
    starts.insert(0, (0, "", title));
    for (n, &(from, code, name)) in starts.iter().enumerate() {
        let to = starts.get(n + 1).map_or(page.blocks.len(), |s| s.0);
        let parts: Vec<&Part> = page.blocks[from.min(to)..to]
            .iter()
            .filter_map(|b| match b {
                Block::Part(p) => Some(p),
                _ => None,
            })
            .collect();
        if !parts.is_empty() {
            let sheet = parts_sheet(code, name, &parts, &sheets);
            sheets.push(sheet);
        }
    }
    if sheets.is_empty() {
        sheets.push(parts_sheet("", title, &[], &[]));
    }
    workbook(&sheets)
}

/// What is in the cart, in the columns the cart shows.
pub fn cart(items: &[CartItem]) -> Vec<u8> {
    const HEADS: [(&str, u32); 9] = [
        ("Fig", 6),
        ("Item", 7),
        ("NSN", 19),
        ("CAGE", 8),
        ("Part Number", 22),
        ("Description", 44),
        ("Order Qty", 11),
        ("TM", 30),
        ("Work Package", 15),
    ];
    let mut s = String::from("<row r=\"1\">");
    for (i, (name, _)) in HEADS.iter().enumerate() {
        text_cell(&mut s, i, 1, BOLD, name);
    }
    s.push_str("</row>");
    for (n, c) in items.iter().enumerate() {
        let row = n + 2;
        let _ = write!(s, "<row r=\"{row}\">");
        let order = c.ordered().to_string();
        let values =
            [&c.fig, &c.item, &c.nsn, &c.cagec, &c.partno, &c.description, &order, &c.manual, &c.wp];
        for (i, value) in values.into_iter().enumerate() {
            if i == 6 {
                qty_cell(&mut s, i, row, value);
            } else {
                text_cell(&mut s, i, row, LOCKED, value);
            }
        }
        s.push_str("</row>");
    }
    let widths: Vec<_> = HEADS.iter().map(|h| (h.1, false)).collect();
    let sheet = Sheet { name: "Shopping Cart".into(), xml: worksheet(&widths, &s, "A1:I1") };
    workbook(&[sheet])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn part(item: &str, qty: &str, description: &str) -> Block {
        Block::Part(Part {
            item: item.into(),
            qty: qty.into(),
            description: description.into(),
            ..Default::default()
        })
    }

    #[test]
    fn a_parts_list_is_laid_out_like_the_originals() {
        let page = Page {
            blocks: vec![part("1", "2", "SCREW & <WASHER>"), part("2", "", "NOT PROVISIONED")],
            groups: vec![(0, "0145".into(), "Bracket, Angle 11472632 (18876) XDOOO".into())],
            ..Default::default()
        };
        let mut sheets = Vec::new();
        let list: Vec<&Part> = page
            .blocks
            .iter()
            .filter_map(|b| match b {
                Block::Part(p) => Some(p),
                _ => None,
            })
            .collect();
        sheets.push(parts_sheet(&page.groups[0].1, &page.groups[0].2, &list, &[]));
        let s = &sheets[0];
        assert_eq!(s.name, "0145  Bracket, Angle 11472632 ");
        for expected in [
            "r=\"A1\" s=\"2\" t=\"str\"><v xml:space=\"preserve\">Title<",
            "0145  Bracket, Angle 11472632 (18876) XDOOO",
            ">0145 Bracket, Angle 11472632 (18876) XDOOO<",
            "SCREW &amp; &lt;WASHER&gt;",
            "<c r=\"G5\" s=\"4\"><v>2</v></c>",
            "<c r=\"G6\" s=\"4\"><v>0</v></c>",
            "min=\"7\" max=\"7\" width=\"6\" style=\"1\" customWidth",
            "min=\"11\" max=\"11\" width=\"9\" style=\"1\" hidden=\"1\"",
            "<autoFilter ref=\"A4:G4\"/>",
        ] {
            assert!(s.xml.contains(expected), "missing {expected}");
        }
        assert!(parts(&page, "x").starts_with(b"PK"));
    }
}
