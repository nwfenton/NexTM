//! A small practice manual, so the reader can be tried before a real manual is
//! added. The pump and everything written about it are made up.

use std::io::Write;
use std::path::{Path, PathBuf};

use flate2::{write::GzEncoder, Compression};

const ID: &str = "PRACTICE MANUAL";
const SYSTEM: &str = "Practice Hand Pump (made up)";
const DATE: &str = "01 December 2026";

/// The first file is the dataset description.
const FILES: [(&str, &str); 6] = [
    (
        "dataset.xml",
        "<Dataset><Id>PRACTICE MANUAL</Id><Weapsys>Practice Hand Pump (made up)</Weapsys>\
         <PubDate>01 December 2026</PubDate><Revision>0</Revision>\
         <Description>A made-up manual for trying out the reader. Remove it whenever you like.</Description>\
         <TocFilepath>toc.xml</TocFilepath></Dataset>",
    ),
    (
        "toc.xml",
        r#"<toc><tocEntry title="PRACTICE MANUAL">
<tocEntry title="General Information" filename="wp/general.xml"/>
<tocEntry title="Troubleshooting"><tocEntry title="Low or No Pressure" filename="wp/pressure.xml"/></tocEntry>
<tocEntry title="Maintenance"><tocEntry title="Replace the Piston Seal" filename="wp/seal.xml"/></tocEntry>
</tocEntry></toc>"#,
    ),
    (
        "wp/general.xml",
        r#"<ginfowp wpno="P0001"><wpidinfo><maintlvl level="operator"/><title>General Information</title></wpidinfo>
<para0><title>ABOUT THIS PRACTICE MANUAL</title>
<para>This manual and the pump in it are made up. Use it to try the contents list, search, drawings and notes.</para></para0>
<para0><title>HOW THE PUMP WORKS</title>
<para>Moving the handle draws fluid through the inlet and pushes it out of the outlet. A seal on the piston holds the pressure. If the pressure is low, see <xref wpid="P0002"/>.</para></para0>
</ginfowp>"#,
    ),
    (
        "wp/pressure.xml",
        r#"<tswp wpno="P0002"><wpidinfo><maintlvl level="operator"/><title>Low or No Pressure</title></wpidinfo>
<proc><title>CHECKS</title>
<step1><para>Check that the reservoir is full of clean fluid.</para></step1>
<step1><para>Check the inlet hose for kinks and loose fittings.</para></step1>
<step1><para>If the pressure is still low, replace the piston seal. See <xref wpid="P0003"/>.</para></step1>
</proc></tswp>"#,
    ),
    (
        "wp/seal.xml",
        r#"<maintwp wpno="P0003"><wpidinfo><maintlvl level="maintainer"/><title>Replace the Piston Seal</title></wpidinfo>
<figure id="pumpfig"><title>Hand Pump and Piston Seal</title><graphic boardno="pump"/></figure>
<maintsk>
<remove>
<warning><para>Release the pressure before opening the pump. Trapped fluid can spray out.</para></warning>
<step1 id="open-valve"><para>Open the release valve and wait for the gauge to read zero. See <xref figid="pumpfig"/>.</para></step1>
<step1><para>Unscrew the end cap and pull out the piston.</para></step1>
<step1><para>Remove the old seal from its groove.</para></step1>
</remove>
<install>
<caution><para>Do not use a sharp tool on the new seal. A cut seal will leak.</para></caution>
<step1><para>Wet the new seal with clean fluid and press it into the groove.</para></step1>
<step1><para>Put the piston back and tighten the end cap by hand.</para></step1>
<step1><para>Close the release valve that you opened in <xref stepstart="open-valve"/>.</para></step1>
</install>
</maintsk></maintwp>"#,
    ),
    (
        "wp/pump.svg",
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="600" height="360" viewBox="0 0 600 360">
<g fill="none" stroke="#111" stroke-width="3">
<rect x="130" y="150" width="300" height="90" rx="8"/><rect x="430" y="140" width="34" height="110" rx="4"/>
<path d="M60 195H260"/><rect x="260" y="156" width="28" height="78"/><path d="M60 160V230"/>
<path d="M170 240V290H120M390 150V100H450"/>
</g>
<rect x="268" y="156" width="12" height="78" fill="#111"/>
<g stroke="#111" stroke-width="1.5"><path d="M274 156L300 70M447 250L490 308M120 290L90 325M60 160L60 90"/></g>
<g font-family="Arial" font-size="20" fill="#111">
<text x="262" y="60">PISTON SEAL</text><text x="460" y="332">END CAP</text>
<text x="40" y="345">INLET</text><text x="30" y="75">HANDLE</text><text x="462" y="107">OUTLET</text>
</g></svg>"##,
    ),
];

/// A .iads file holding these files; the first is the dataset description.
pub(crate) fn package(files: &[(&str, &str)]) -> std::io::Result<Vec<u8>> {
    let mut list = String::new();
    let mut data = Vec::new();
    for (i, (path, text)) in files.iter().enumerate() {
        let mut gz = GzEncoder::new(Vec::new(), Compression::default());
        gz.write_all(text.as_bytes())?;
        let packed = gz.finish()?;
        list.push_str(&format!(
            "<PackageFile><RelativeFilepath>{path}</RelativeFilepath>\
             <CompressedLength>{}</CompressedLength><UncompressedLength>{}</UncompressedLength>\
             <IsDatasetFile>{}</IsDatasetFile></PackageFile>",
            packed.len(),
            text.len(),
            i == 0,
        ));
        data.extend_from_slice(&packed);
    }
    let mut out = format!(
        "<Package><WeaponSystem>{SYSTEM}</WeaponSystem><DatasetId>{ID}</DatasetId>\
         <PubDate>{DATE}</PubDate><Revision>0</Revision><Files>{list}</Files></Package>"
    )
    .into_bytes();
    out.push(0);
    out.extend_from_slice(&data);
    Ok(out)
}

/// Write the practice manual into the reader's own folder and say where it is.
pub fn install(data_dir: &Path) -> std::io::Result<PathBuf> {
    let dir = data_dir.join("practice");
    std::fs::create_dir_all(&dir)?;
    let file = dir.join("practice-manual.iads");
    std::fs::write(&file, package(&FILES)?)?;
    std::path::absolute(file)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::manual::{Manual, Progress};

    #[test]
    fn the_practice_manual_opens_like_any_other() {
        let dir = std::env::temp_dir().join(format!("tm-practice-{}", std::process::id()));
        let file = install(&dir).unwrap();
        let manual = Manual::open(&file, &dir, &Progress::default()).unwrap();
        assert_eq!(manual.dataset.id, ID);
        assert_eq!(manual.dataset.weapon_system, SYSTEM);
        assert_eq!(manual.index.docs.len(), 3);
        assert!(manual.pkg.find("wp/pump.svg").is_some());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_page_that_is_one_figure_gets_the_drawing_pane_and_button() {
        let svg = r#"<svg xmlns="http://www.w3.org/2000/svg" width="9" height="9"/>"#;
        let figure = r#"<figure id="f1" label="6-3"><title>Wiring</title>
<subfig><graphic boardno="one"/></subfig><subfig><graphic boardno="two"/></subfig></figure>"#;
        let lube = format!("<lubewp>{figure}</lubewp>");
        let dir = std::env::temp_dir().join(format!("tm-figure-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for (page, offered) in [(figure, true), (lube.as_str(), false), ("<maintwp/>", false)] {
            let files = [FILES[0], FILES[1], ("wp/general.xml", page), ("wp/one.svg", svg), ("wp/two.svg", svg)];
            let file = dir.join(format!("{}.iads", page.len()));
            std::fs::write(&file, package(&files).unwrap()).unwrap();
            let manual = Manual::open(&file, &dir, &Progress::default()).unwrap();
            let doc = manual.index.docs.iter().position(|d| d.path.ends_with("general.xml")).unwrap();
            let built = manual.page(doc as u32, None);
            assert_eq!(built.figure_tool, offered, "{page}");
            if offered {
                assert_eq!(built.figures[0].number, "6-3");
                assert_eq!(built.figures[0].sheets.iter().filter(|s| s.1.is_some()).count(), 2);
            }
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_reference_to_a_heading_on_the_same_page_reads_the_heading() {
        use crate::doc::{Block, Link};
        // The id may sit on the heading itself or on the part that holds the heading.
        let page = r#"<descwp><title>Intro</title>
<para>See <xref taskid="a1"/>, <xref xrefid="a2"/>, <xref xrefid="a3"/>, <xref itemid="a4"/>, <xref taskid="a5"/>, <xref taskid="a6"/>, <xref taskid="a7"/> and <xref xrefid="nowhere"/>.</para>
<eqpdesc><title id="a1">GDU TYPICAL SCREEN</title><para>x</para></eqpdesc>
<eqpdesc><title id="a2">Software</title></eqpdesc>
<eqpdesc id="a3"><title>Display</title></eqpdesc>
<table><itemno id="a4"> 7</itemno></table>
<remove id="a5"><proc><step1><para>Go.</para></step1></proc></remove>
<specpara id="a6">Press the reload key twice and wait for the screen to change.</specpara><testwithstate id="a7"/></descwp>"#;
        let files = [FILES[0], FILES[1], ("wp/general.xml", page)];
        let dir = std::env::temp_dir().join(format!("tm-xref-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("xref.iads");
        std::fs::write(&file, package(&files).unwrap()).unwrap();
        let manual = Manual::open(&file, &dir, &Progress::default()).unwrap();
        let doc = manual.index.docs.iter().position(|d| d.path.ends_with("general.xml")).unwrap();
        let built = manual.page(doc as u32, None);
        let runs: Vec<(String, Option<Link>)> = built
            .blocks
            .iter()
            .filter_map(|b| match b {
                Block::Para { runs, .. } => Some(runs.iter().map(|r| (r.text.clone(), r.link.clone()))),
                _ => None,
            })
            .flatten()
            .filter(|r| r.1.is_some() || r.0.contains("Unresolved"))
            .collect();
        let words: Vec<&str> = runs.iter().map(|r| r.0.as_str()).collect();
        assert_eq!(
            &words[..7],
            [
                "GDU TYPICAL SCREEN",
                "Software",
                "Display",
                "Item 7",
                "REMOVE",
                "Press the reload key twice and wait for…",
                "this test"
            ]
        );
        assert!(words[7].contains("[Unresolved Link]"), "{words:?}");
        assert!(matches!(&runs[0].1, Some(Link::Anchor(a)) if a == "a1"));
        assert!(runs[7].1.is_none(), "an id nobody has leads nowhere");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn each_hazard_picture_stays_with_its_own_warning() {
        use crate::doc::Block;
        let svg = r#"<svg xmlns="http://www.w3.org/2000/svg" width="9" height="9"/>"#;
        let page = r#"<maintwp><warning>
<warning.group><icon-set boardno="hot"/><trim.para>Hot.</trim.para></warning.group>
<warning.group><icon-set boardno="eye"/><trim.para>Eyes.</trim.para></warning.group>
</warning></maintwp>"#;
        let files = [FILES[0], FILES[1], ("wp/general.xml", page), ("wp/hot.svg", svg), ("wp/eye.svg", svg)];
        let dir = std::env::temp_dir().join(format!("tm-hazard-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("hazard.iads");
        std::fs::write(&file, package(&files).unwrap()).unwrap();
        let manual = Manual::open(&file, &dir, &Progress::default()).unwrap();
        let doc = manual.index.docs.iter().position(|d| d.path.ends_with("general.xml")).unwrap();
        let built = manual.page(doc as u32, None);
        let (icons, body) = built
            .blocks
            .iter()
            .find_map(|b| match b {
                Block::Alert { icons, body, .. } => Some((icons, body)),
                _ => None,
            })
            .unwrap();
        assert_eq!(*icons, [manual.pkg.find("wp/hot.svg").unwrap()]);
        let order: Vec<&str> = body
            .iter()
            .filter_map(|b| match b {
                Block::Para { .. } => Some("text"),
                Block::Icons(row) if *row == [manual.pkg.find("wp/eye.svg").unwrap()] => Some("eye"),
                _ => None,
            })
            .collect();
        assert_eq!(order, ["text", "eye", "text"]);
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// Builds the page `xml` inside a one-page package and returns it.
    fn built_page(name: &str, xml: &str) -> crate::doc::Page {
        let files = [FILES[0], FILES[1], ("wp/general.xml", xml)];
        let dir = std::env::temp_dir().join(format!("tm-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("page.iads");
        std::fs::write(&file, package(&files).unwrap()).unwrap();
        let manual = Manual::open(&file, &dir, &Progress::default()).unwrap();
        let doc = manual.index.docs.iter().position(|d| d.path.ends_with("general.xml")).unwrap();
        let page = manual.page(doc as u32, None);
        std::fs::remove_dir_all(dir).unwrap();
        page
    }

    #[test]
    fn text_added_by_the_current_change_gets_a_bar_and_earlier_changes_get_none() {
        let page = built_page(
            "bars",
            r#"<descwp chngno="2"><title>Intro</title>
<para>Plain.</para>
<para inschlvl="2" changeref="PCR_7" comment="New torque value">Torque to 40.</para>
<para inschlvl="1">An earlier change.</para>
<para>Fit the <change inschlvl="2" comment="Part renamed">new</change> seal.</para>
<para inschlvl="2" delchlvl="3">Marked twice.</para></descwp>"#,
        );
        assert_eq!(page.change_no, "2");
        let texts: Vec<String> = page
            .changes
            .iter()
            .map(|c| format!("{}|{}", c.comment, c.change_ref))
            .collect();
        assert_eq!(texts, ["New torque value|PCR_7", "Part renamed|", "|"], "{:?}", page.changes);
        // Each bar covers the block of the changed text and no other.
        let first = page.changes[0].first;
        assert!(page.change_for(first).is_some());
        assert!(page.change_for(first - 1).is_none(), "the plain paragraph got a bar");
        assert!(page.change_for(first + 1).is_none(), "the earlier change got a bar");
    }

    #[test]
    fn a_page_with_no_change_number_shows_no_bars() {
        let page = built_page("nobars", r#"<descwp><title>Intro</title><para inschlvl="1">Text.</para></descwp>"#);
        assert!(page.changes.is_empty());
    }

    #[test]
    fn a_defined_term_says_what_it_means_from_any_page() {
        let glossary = r#"<descwp><title>Terms</title><term.def.list>
<term.def id="t1"><term>RPM</term><def><para>Revolutions per    minute.</para></def></term.def>
<term.def id="t2"><term>NOPE</term></term.def></term.def.list></descwp>"#;
        let files = [FILES[0], FILES[1], ("wp/general.xml", glossary), ("wp/pressure.xml", r#"<tswp><para>Speed in <xref wpid="x" termdefid="t1"/>.</para></tswp>"#)];
        let dir = std::env::temp_dir().join(format!("tm-terms-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("terms.iads");
        std::fs::write(&file, package(&files).unwrap()).unwrap();
        let manual = Manual::open(&file, &dir, &Progress::default()).unwrap();
        let doc = manual.index.docs.iter().position(|d| d.path.ends_with("general.xml")).unwrap() as u32;
        assert_eq!(manual.definition(doc, "t1").as_deref(), Some("RPM: Revolutions per minute."));
        // Asked again, it comes from the kept answer; one with no meaning gives nothing.
        assert_eq!(manual.definition(doc, "t1").as_deref(), Some("RPM: Revolutions per minute."));
        assert_eq!(manual.definition(doc, "t2"), None);
        assert_eq!(manual.definition(doc, "missing"), None);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
