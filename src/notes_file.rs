//! The notes spreadsheet (`.xlsx`) the original reader imports and exports: one
//! sheet, "Notes", with the same columns, link form, widths and protection.
//! The rules are in MECHANICS.md.

use std::collections::HashMap;
use std::fmt::Write as _;
use std::io::{Read, Write};

use crate::xml::{self, Elem, Node};

/// One note as a spreadsheet row.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Row {
    pub dataset: String,
    pub document: String,
    pub category: String,
    pub title: String,
    pub text: String,
    pub link: String,
    pub author: String,
}

const HEADERS: [&str; 11] = [
    "Dataset Id", "Document Id", "Category", "Title", "Text", "Link", "Created by", "", "", "",
    "Attachments",
];
/// Cell styles of data rows, by column.
const STYLES: [u8; 11] = [0, 0, 1, 4, 5, 3, 1, 1, 1, 1, 1];
const COLUMNS: &str = "ABCDEFGHIJK";
const LINK_COLUMN: usize = 5;
/// The most Excel holds in one cell.
const CELL_LIMIT: usize = 32_767;

// ---- links ------------------------------------------------------------------

/// Percent-encode everything but letters, digits and `-_.~`.
fn escape_uri(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) {
            out.push(b as char);
        } else {
            let _ = write!(out, "%{b:02X}");
        }
    }
    out
}

/// Decodes the `%xx` escapes of a web address.
fn unescape_uri(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        let hex = (b[i] == b'%')
            .then(|| s.get(i + 1..i + 3))
            .flatten()
            .and_then(|h| u8::from_str_radix(h, 16).ok());
        match hex {
            Some(v) => {
                out.push(v);
                i += 3;
            }
            None => {
                out.push(b[i]);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// `iadsx:<manual>?file=<document>&id=<element>`.
pub fn link(dataset: &str, document: &str, element: &str) -> String {
    let mut out = format!("iadsx:{}?file={}", escape_uri(dataset), escape_uri(document));
    if !element.is_empty() {
        let _ = write!(out, "&id={}", escape_uri(element));
    }
    out
}

/// The place within a page that a note link names, if any.
pub fn link_element(link: &str) -> String {
    link.split_once('?')
        .and_then(|(_, q)| q.split('&').find_map(|p| p.strip_prefix("id=")))
        .map(unescape_uri)
        .unwrap_or_default()
}

// ---- writing ----------------------------------------------------------------

/// Makes text safe to put in XML.
pub(crate) fn escape_xml(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\t' | '\n' => out.push(c),
            // Other control characters are not allowed in XML.
            c if c < ' ' || c == '\u{FFFE}' || c == '\u{FFFF}' => {}
            c => out.push(c),
        }
    }
    out
}

/// The eleven cells of a note's row (the last four are empty, as in the original's files).
fn cells(r: &Row) -> [&str; 11] {
    [&r.dataset, &r.document, &r.category, &r.title, &r.text, &r.link, &r.author, "", "", "", ""]
}

/// A cell's text cut to the length a spreadsheet cell can hold.
pub(crate) fn clipped(s: &str) -> &str {
    match s.char_indices().nth(CELL_LIMIT) {
        Some((i, _)) => &s[..i],
        None => s,
    }
}

const DECLARATION: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n";
const MAIN: &str = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";
const RELS: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const PACKAGE_RELS: &str = "http://schemas.openxmlformats.org/package/2006/relationships";

/// The XML of the notes worksheet and its column setup.
fn sheet(rows: &[Row]) -> (String, String) {
    let mut s = format!("{DECLARATION}<worksheet xmlns=\"{MAIN}\" xmlns:r=\"{RELS}\"><cols>");
    for (i, header) in HEADERS.iter().enumerate() {
        let longest = rows
            .iter()
            .map(|r| cells(r)[i].chars().count())
            .max()
            .unwrap_or(0)
            .max(header.chars().count());
        let hidden = if i == HEADERS.len() - 1 { " hidden=\"1\"" } else { "" };
        let _ = write!(
            s,
            "<col min=\"{0}\" max=\"{0}\" width=\"{1}\" style=\"1\"{hidden} customWidth=\"1\"/>",
            i + 1,
            (longest + 3).min(60)
        );
    }
    s.push_str("</cols><sheetData>");
    let cell = |s: &mut String, column: usize, row: usize, style: u8, value: &str| {
        let letter = &COLUMNS[column..column + 1];
        let _ = write!(
            s,
            "<c r=\"{letter}{row}\" s=\"{style}\" t=\"str\"><v xml:space=\"preserve\">{}</v></c>",
            escape_xml(clipped(value))
        );
    };
    s.push_str("<row r=\"1\">");
    for (i, header) in HEADERS.iter().enumerate() {
        cell(&mut s, i, 1, if header.is_empty() { 1 } else { 2 }, header);
    }
    s.push_str("</row>");
    let mut links = String::new();
    let mut relations = format!("{DECLARATION}<Relationships xmlns=\"{PACKAGE_RELS}\">");
    for (n, r) in rows.iter().enumerate() {
        let row = n + 2;
        let _ = write!(s, "<row r=\"{row}\">");
        for (i, value) in cells(r).into_iter().enumerate() {
            cell(&mut s, i, row, STYLES[i], value);
        }
        s.push_str("</row>");
        if !r.link.is_empty() {
            let id = format!("rId{}_{row}", LINK_COLUMN + 1);
            let _ = write!(links, "<hyperlink ref=\"F{row}\" r:id=\"{id}\"/>");
            let _ = write!(
                relations,
                "<Relationship Id=\"{id}\" Type=\"{RELS}/hyperlink\" Target=\"{}\" TargetMode=\"External\"/>",
                escape_xml(&r.link)
            );
        }
    }
    s.push_str(
        "</sheetData><sheetProtection sheet=\"1\" objects=\"1\" scenarios=\"1\" formatColumns=\"0\" \
         formatRows=\"0\" insertRows=\"0\" deleteRows=\"0\" sort=\"0\" autoFilter=\"0\"/>\
         <autoFilter ref=\"A1:G1\"/>",
    );
    if !links.is_empty() {
        let _ = write!(s, "<hyperlinks>{links}</hyperlinks>");
    }
    s.push_str("</worksheet>");
    relations.push_str("</Relationships>");
    (s, relations)
}

/// Build the whole `.xlsx` file.
pub fn write(rows: &[Row]) -> Vec<u8> {
    let (sheet, sheet_rels) = sheet(rows);
    let types = format!(
        "{DECLARATION}<Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\">\
         <Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/>\
         <Default Extension=\"xml\" ContentType=\"application/xml\"/>\
         <Override PartName=\"/xl/workbook.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml\"/>\
         <Override PartName=\"/xl/worksheets/sheet1.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml\"/>\
         <Override PartName=\"/xl/styles.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.spreadsheetml.styles+xml\"/>\
         </Types>"
    );
    let root_rels = format!(
        "{DECLARATION}<Relationships xmlns=\"{PACKAGE_RELS}\">\
         <Relationship Id=\"rId1\" Type=\"{RELS}/officeDocument\" Target=\"xl/workbook.xml\"/></Relationships>"
    );
    let workbook = format!(
        "{DECLARATION}<workbook xmlns=\"{MAIN}\" xmlns:r=\"{RELS}\"><sheets>\
         <sheet name=\"Notes\" sheetId=\"1\" r:id=\"rId1\"/></sheets></workbook>"
    );
    let workbook_rels = format!(
        "{DECLARATION}<Relationships xmlns=\"{PACKAGE_RELS}\">\
         <Relationship Id=\"rId1\" Type=\"{RELS}/worksheet\" Target=\"worksheets/sheet1.xml\"/>\
         <Relationship Id=\"rId2\" Type=\"{RELS}/styles\" Target=\"styles.xml\"/></Relationships>"
    );
    let font = |extra: &str, colour: &str| {
        format!("<font>{extra}<sz val=\"11\"/>{colour}<name val=\"Calibri\"/><family val=\"2\"/></font>")
    };
    let styles = format!(
        "{DECLARATION}<styleSheet xmlns=\"{MAIN}\"><fonts count=\"3\">{}{}{}</fonts>\
         <fills count=\"2\"><fill><patternFill patternType=\"none\"/></fill><fill><patternFill patternType=\"gray125\"/></fill></fills>\
         <borders count=\"1\"><border><left/><right/><top/><bottom/><diagonal/></border></borders>\
         <cellStyleXfs count=\"2\"><xf numFmtId=\"0\" fontId=\"0\" fillId=\"0\" borderId=\"0\"/><xf numFmtId=\"0\" fontId=\"2\" fillId=\"0\" borderId=\"0\"/></cellStyleXfs>\
         <cellXfs count=\"6\">\
         <xf numFmtId=\"0\" fontId=\"0\" fillId=\"0\" borderId=\"0\" xfId=\"0\"/>\
         <xf numFmtId=\"0\" fontId=\"0\" fillId=\"0\" borderId=\"0\" xfId=\"0\" applyProtection=\"1\"><protection locked=\"0\"/></xf>\
         <xf numFmtId=\"0\" fontId=\"1\" fillId=\"0\" borderId=\"0\" xfId=\"0\" applyFont=\"1\"/>\
         <xf numFmtId=\"0\" fontId=\"2\" fillId=\"0\" borderId=\"0\" xfId=\"1\" applyFont=\"1\"/>\
         <xf numFmtId=\"0\" fontId=\"0\" fillId=\"0\" borderId=\"0\" xfId=\"0\" applyAlignment=\"1\"><alignment wrapText=\"1\"/></xf>\
         <xf numFmtId=\"0\" fontId=\"0\" fillId=\"0\" borderId=\"0\" xfId=\"0\" applyAlignment=\"1\" applyProtection=\"1\"><alignment wrapText=\"1\"/><protection locked=\"0\"/></xf>\
         </cellXfs>\
         <cellStyles count=\"2\"><cellStyle name=\"Normal\" xfId=\"0\" builtinId=\"0\"/><cellStyle name=\"Hyperlink\" xfId=\"1\" builtinId=\"8\"/></cellStyles>\
         </styleSheet>",
        font("", ""),
        font("<b/>", ""),
        font("<u/>", "<color rgb=\"FF0563C1\"/>"),
    );
    zip(&[
        ("[Content_Types].xml", &types),
        ("_rels/.rels", &root_rels),
        ("xl/workbook.xml", &workbook),
        ("xl/_rels/workbook.xml.rels", &workbook_rels),
        ("xl/styles.xml", &styles),
        ("xl/worksheets/sheet1.xml", &sheet),
        ("xl/worksheets/_rels/sheet1.xml.rels", &sheet_rels),
    ])
}

/// Builds a zip file from named parts (stored, not compressed, which spreadsheets accept).
pub(crate) fn zip(files: &[(&str, &str)]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut directory = Vec::new();
    // 1 January 1980, the earliest date the format holds.
    const DATE: u16 = 0x0021;
    for (name, content) in files {
        let mut crc = flate2::Crc::new();
        crc.update(content.as_bytes());
        let mut encoder =
            flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::default());
        // Writing into memory cannot fail.
        let _ = encoder.write_all(content.as_bytes());
        let packed = encoder.finish().unwrap_or_default();
        let at = out.len() as u32;
        let mut common = Vec::new();
        for v in [20u16, 0x0800, 8, 0, DATE] {
            common.extend(v.to_le_bytes());
        }
        for v in [crc.sum(), packed.len() as u32, content.len() as u32] {
            common.extend(v.to_le_bytes());
        }
        common.extend((name.len() as u16).to_le_bytes());
        common.extend(0u16.to_le_bytes());

        out.extend(b"PK\x03\x04");
        out.extend(&common);
        out.extend(name.as_bytes());
        out.extend(&packed);

        directory.extend(b"PK\x01\x02");
        directory.extend(20u16.to_le_bytes());
        directory.extend(&common);
        // Comment length, disk, and attributes.
        directory.extend([0u8; 10]);
        directory.extend(at.to_le_bytes());
        directory.extend(name.as_bytes());
    }
    let start = out.len() as u32;
    out.extend(&directory);
    out.extend(b"PK\x05\x06");
    out.extend([0u8; 4]);
    out.extend((files.len() as u16).to_le_bytes());
    out.extend((files.len() as u16).to_le_bytes());
    out.extend((directory.len() as u32).to_le_bytes());
    out.extend(start.to_le_bytes());
    out.extend(0u16.to_le_bytes());
    out
}

// ---- reading ----------------------------------------------------------------

/// The largest part of a spreadsheet that is unpacked.
const PART_LIMIT: u64 = 64 << 20;

/// Reads a 16-bit number from a zip file's bytes.
fn u16_at(b: &[u8], at: usize) -> Option<usize> {
    Some(u16::from_le_bytes(b.get(at..at + 2)?.try_into().ok()?) as usize)
}

/// Reads a 32-bit number from a zip file's bytes.
fn u32_at(b: &[u8], at: usize) -> Option<usize> {
    Some(u32::from_le_bytes(b.get(at..at + 4)?.try_into().ok()?) as usize)
}

/// The most that all the parts of a spreadsheet may unpack to between them (a notes file
/// is a few kilobytes; each part alone may be 64 MB, and a zip can hold 65 535 parts).
const TOTAL_LIMIT: u64 = 128 << 20;

/// The XML parts of a zip file, by name.
fn unzip(b: &[u8]) -> Option<HashMap<String, String>> {
    unzip_within(b, PART_LIMIT, TOTAL_LIMIT)
}

/// `unzip` with the limits stated: none of the parts may unpack to more than `part`,
/// and together not more than `total`; going over either gives `None`.
fn unzip_within(b: &[u8], part: u64, total: u64) -> Option<HashMap<String, String>> {
    let mut used: u64 = 0;
    let end = (0..=b.len().checked_sub(22)?)
        .rev()
        .find(|&i| b[i..].starts_with(b"PK\x05\x06"))?;
    let count = u16_at(b, end + 10)?;
    let mut at = u32_at(b, end + 16)?;
    let mut out = HashMap::new();
    for _ in 0..count {
        if !b.get(at..)?.starts_with(b"PK\x01\x02") {
            return None;
        }
        let method = u16_at(b, at + 10)?;
        let packed = u32_at(b, at + 20)?;
        let name_len = u16_at(b, at + 28)?;
        let skip = name_len + u16_at(b, at + 30)? + u16_at(b, at + 32)?;
        let local = u32_at(b, at + 42)?;
        let name = String::from_utf8_lossy(b.get(at + 46..at + 46 + name_len)?).into_owned();
        at += 46 + skip;
        if !name.ends_with(".xml") {
            continue;
        }
        let data = local
            .checked_add(30)?
            .checked_add(u16_at(b, local + 26)?)?
            .checked_add(u16_at(b, local + 28)?)?;
        let data = b.get(data..data.checked_add(packed)?)?;
        let mut bytes = Vec::new();
        match method {
            0 => bytes.extend_from_slice(data),
            8 => {
                // One byte over the limit tells reaching it from going past it.
                flate2::read::DeflateDecoder::new(data)
                    .take(part + 1)
                    .read_to_end(&mut bytes)
                    .ok()?;
            }
            _ => return None,
        }
        used = used.checked_add(bytes.len() as u64)?;
        if bytes.len() as u64 > part || used > total {
            return None;
        }
        out.insert(name, xml::decode(&bytes));
    }
    Some(out)
}

/// An element name without its namespace prefix.
fn local(name: &str) -> &str {
    name.rsplit(':').next().unwrap_or(name)
}

/// The child elements whose name, without any `prefix:`, matches.
fn named<'a>(e: &'a Elem, name: &'a str) -> impl Iterator<Item = &'a Elem> {
    e.elements().filter(move |c| local(&c.name) == name)
}

/// The text of every `t` element below, spacing kept.
fn cell_text(e: &Elem, out: &mut String) {
    for c in e.elements() {
        match local(&c.name) {
            "t" => {
                for n in &c.children {
                    if let Node::Text(t) = n {
                        out.push_str(t);
                    }
                }
            }
            // Phonetic guides are not part of the text.
            "rPh" => {}
            _ => cell_text(c, out),
        }
    }
}

/// Tidies line breaks in a cell's text.
fn tidy(s: &str) -> String {
    s.replace("_x000D_", "").replace("\r\n", "\n").replace('\r', "\n")
}

/// Column number from a cell name such as "AB12".
fn column_of(cell: &str) -> Option<usize> {
    let mut n = 0;
    for c in cell.chars().take_while(char::is_ascii_alphabetic) {
        n = n * 26 + (c.to_ascii_uppercase() as usize - 'A' as usize + 1);
        if n > 16_384 {
            return None;
        }
    }
    n.checked_sub(1)
}

/// The rows of a sheet as column number to text.
fn sheet_rows(sheet: &str, shared: &[String]) -> Vec<HashMap<usize, String>> {
    let doc = xml::parse(sheet, &|_| None);
    let Some(data) = named(&doc.root, "sheetData").next() else { return Vec::new() };
    named(data, "row")
        .map(|row| {
            let mut next = 0;
            named(row, "c")
                .map(|c| {
                    let column = c.attr("r").and_then(column_of).unwrap_or(next);
                    next = column + 1;
                    let value = || {
                        let mut s = String::new();
                        for v in named(c, "v") {
                            for n in &v.children {
                                if let Node::Text(t) = n {
                                    s.push_str(t);
                                }
                            }
                        }
                        s
                    };
                    let text = match c.attr("t") {
                        Some("s") => value()
                            .trim()
                            .parse::<usize>()
                            .ok()
                            .and_then(|i| shared.get(i).cloned())
                            .unwrap_or_default(),
                        Some("inlineStr") => {
                            let mut s = String::new();
                            cell_text(c, &mut s);
                            s
                        }
                        _ => value(),
                    };
                    (column, tidy(&text))
                })
                .collect()
        })
        .collect()
}

/// Read the notes of a spreadsheet. A file whose headings are not those of a
/// notes export gives no rows.
pub fn read(bytes: &[u8]) -> Result<Vec<Row>, String> {
    let parts = unzip(bytes).ok_or("This is not an Excel (.xlsx) file.")?;
    let shared: Vec<String> = parts
        .get("xl/sharedStrings.xml")
        .map(|s| {
            let doc = xml::parse(s, &|_| None);
            named(&doc.root, "si")
                .map(|si| {
                    let mut text = String::new();
                    cell_text(si, &mut text);
                    text
                })
                .collect()
        })
        .unwrap_or_default();
    let mut names: Vec<&String> =
        parts.keys().filter(|n| n.starts_with("xl/worksheets/")).collect();
    names.sort();
    let wanted: Vec<&str> = HEADERS.iter().copied().filter(|h| !h.is_empty()).collect();
    for name in names {
        let mut rows = sheet_rows(&parts[name], &shared).into_iter();
        let Some(head) = rows.next() else { continue };
        let mut columns: Vec<(usize, &str)> = head
            .iter()
            .filter(|(_, v)| !v.is_empty())
            .map(|(&c, v)| (c, v.as_str()))
            .collect();
        columns.sort_unstable_by_key(|c| c.0);
        if !columns.iter().map(|c| c.1).eq(wanted.iter().copied()) {
            continue;
        }
        let at: Vec<usize> = columns.iter().map(|c| c.0).collect();
        return Ok(rows
            .map(|mut r| {
                let mut take = |i: usize| r.remove(&at[i]).unwrap_or_default();
                Row {
                    dataset: take(0),
                    document: take(1),
                    category: take(2),
                    title: take(3),
                    text: take(4),
                    link: take(5),
                    author: take(6),
                }
            })
            // Blank lines left in the sheet are not notes.
            .filter(|r| *r != Row::default())
            .collect());
    }
    Ok(Vec::new())
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_spreadsheet_is_refused_when_its_parts_together_unpack_too_far() {
        use super::*;
        let zeros = " ".repeat(1 << 20);
        let parts: Vec<(String, String)> = (0..4).map(|n| (format!("p{n}.xml"), zeros.clone())).collect();
        let files: Vec<(&str, &str)> = parts.iter().map(|(n, c)| (n.as_str(), c.as_str())).collect();
        let zipped = zip(&files);
        assert!(zipped.len() < 50_000, "the file itself is small: {}", zipped.len());
        // Each part is within its limit, but four of them are over a total of three.
        assert!(unzip_within(&zipped, 2 << 20, 3 << 20).is_none());
        assert_eq!(unzip_within(&zipped, 2 << 20, 4 << 20).map(|m| m.len()), Some(4));
        // A part over its own limit is refused too, not cut short.
        assert!(unzip_within(&zipped, 1 << 19, 1 << 30).is_none());
    }

    use super::*;

    fn sample() -> Row {
        Row {
            dataset: "BOOK 2&P Rev1".into(),
            document: "m0001".into(),
            category: "ALL".into(),
            title: "Seal <replace> [WP 0003]".into(),
            text: "First line\n  second \"line\" & more".into(),
            link: link("BOOK 2&P Rev1", "m0001", ""),
            author: "CHIEF".into(),
        }
    }

    #[test]
    fn links_are_written_like_the_originals() {
        assert_eq!(
            link("BOOK A&P Rev5", "im1_0a00.p5001", ""),
            "iadsx:BOOK%20A%26P%20Rev5?file=im1_0a00.p5001"
        );
        assert_eq!(link_element(&link("a b", "c", "step 2")), "step 2");
        assert_eq!(link_element("iadsx:x?file=y"), "");
    }

    #[test]
    fn what_is_written_reads_back() {
        let rows = vec![sample(), Row { category: String::new(), ..sample() }];
        assert_eq!(read(&write(&rows)).unwrap(), rows);
        assert!(read(&write(&[])).unwrap().is_empty());
        assert!(read(b"not a spreadsheet").is_err());
    }

    #[test]
    fn the_sheet_has_the_originals_layout() {
        let parts = unzip(&write(&[sample()])).unwrap();
        let sheet = &parts["xl/worksheets/sheet1.xml"];
        for want in [
            "<autoFilter ref=\"A1:G1\"/>",
            "<col min=\"11\" max=\"11\" width=\"14\" style=\"1\" hidden=\"1\"",
            "<col min=\"8\" max=\"8\" width=\"3\"",
            "<hyperlink ref=\"F2\" r:id=\"rId6_2\"/>",
            "sheet=\"1\"",
        ] {
            assert!(sheet.contains(want), "missing {want}");
        }
        assert!(parts["xl/workbook.xml"].contains("name=\"Notes\""));
    }
}
