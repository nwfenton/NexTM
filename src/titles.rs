//! Contents-list names, work package numbering and the fold-outs inside a work
//! package, following the original's rules (see MECHANICS.md).

use crate::xml::{Elem, Node};

/// How a document's title is numbered in the contents.
#[derive(Clone, Copy, PartialEq)]
enum Class {
    /// Never numbered.
    Front,
    /// A kind of work package, numbered in contents order.
    Work,
}

/// The standard name and class the original keeps for a document's root element.
fn mapped(root: &str) -> Option<(&'static str, Class)> {
    use Class::{Front, Work};
    Some(match root {
        "gim" => ("General Information, Equipment Description and Theory of Operation", Front),
        "mim" => ("Maintenance Instructions", Front),
        "sim" => ("Supporting Information", Front),
        "tim" => ("Troubleshooting Procedures", Front),
        "pim" => ("Parts Information", Front),
        "opim" => ("Operator Instructions", Front),
        "frntcover" => ("Front Cover", Front),
        "authent" => ("Authentication Page", Front),
        "revisionsummary" => ("Revision Summary", Front),
        "warnsum" => ("Warning Summary", Front),
        "howtouse" => ("How to Use", Front),
        "titlepg" => ("Title Page", Front),
        "prtitle" => ("Primary Title", Front),
        "chgwp" => ("TM Changes", Front),
        "loepwp" => ("List of Effective Work Packages", Front),
        "framed.frnt" => ("Introductory Matter", Front),
        "descwp" => ("Equipment Description", Work),
        "ginfowp" => ("General Information", Work),
        "pm-ginfowp" => ("Phased Maintenance General Information", Work),
        "pms-ginfowp" => ("PMS General Information", Work),
        "thrywp" => ("System Theory of Operation", Work),
        "genmaint_ginfowp" => ("General Maintenance Information", Work),
        "dmwr_introwp" => ("DMWR Introduction", Work),
        "ctrlindwp" => ("Controls and Indicators", Work),
        "eqploadwp" => ("Loading Plan", Work),
        "opusualwp" => ("Usual Conditions", Work),
        "opunuwp" => ("Unusual Conditions", Work),
        "emergencywp" => ("Emergency Procedures", Work),
        "stowagewp" => ("Stowage and Decal Information", Work),
        "dmwr_operationalreqwp" => ("Operational Requirements", Work),
        "functionaldisplaywp" => ("Functional Display", Work),
        "softoperwp" => ("Software Operation", Work),
        "softpwrexitwp" => ("Software Power Exit", Work),
        "softpwraccesswp" => ("Software Power Access", Work),
        "compchklistwp" => ("Component Checklist", Work),
        "opcheck-tswp" => ("Operational Checkout and Troubleshooting", Work),
        "opcheckwp" => ("Operational Checkout", Work),
        "pshopanalwp" => ("Preshop Analysis", Work),
        "techdescwp" => ("Technical Description", Work),
        "tsindxwp" => ("Troubleshooting Index", Work),
        "tsintrowp" => ("Troubleshooting Introduction", Work),
        "tswp" => ("Troubleshooting Procedures", Work),
        "diagnosticwp" => ("Diagnostic Procedures", Work),
        "ammowp" => ("Ammunition Maintenance", Work),
        "ammo.markingwp" => ("Ammunition Marking Information", Work),
        "auxeqpwp" => ("Auxiliary Equipment", Work),
        "gen.maintwp" => ("General Maintenance", Work),
        "inventorywp" => ("Inventory Master Guide", Work),
        "lointrowp" => ("Lubrication Order Introduction", Work),
        "lubewp" => ("Lubrication", Work),
        "maintwp" => ("Maintenance", Work),
        "ppmgeninfowp" => ("PPM General Information", Work),
        "muni_dswp" => ("Munitions Data Sheet", Work),
        "pmcsintrowp" => ("PMCS Introduction", Work),
        "pmcswp" => ("PMCS", Work),
        "introwp" => ("RPSTL Introduction", Work),
        "nsnindxwp" => ("RPSTL NSN Index", Work),
        "plwp" => ("Repair Parts List", Work),
        "bulk_itemswp" => ("Bulk Items List", Work),
        "pnindxwp" => ("RPSTL Part Number Index", Work),
        "refdesindxwp" => ("RPSTL Reference Designator Index", Work),
        "rpstlwp" => ("RPSTL", Work),
        "stlwp" => ("Special Tools List", Work),
        "kitswp" => ("Kit Parts List", Work),
        "stl_partswp" => ("Special Tools Repair Parts", Work),
        "aalwp" => ("Additional Authorization List", Work),
        "coeibiiwp" => ("COEI and BII Lists", Work),
        "csi.fscap.wp" => ("CSI and FSCAP", Work),
        "csi.wp" => ("Critical Safety Items", Work),
        "explistwp" => ("Expendable and Durable Items", Work),
        "genwp" => ("Additional Supporting Information", Work),
        "macintrowp" => ("MAC Introduction", Work),
        "facilwp" => ("Facilities", Work),
        "macwp" => ("Maintenance Allocation Chart", Work),
        "mrplwp" => ("Mandatory Replacement Parts", Work),
        "refwp" => ("References", Work),
        "cmwp" => ("Collateral Material", Work),
        "handreceiptwp" => ("Hand Receipt", Work),
        "supitemwp" => ("Support Items", Work),
        "toolidwp" => ("Tool Identification List", Work),
        "lubricantsymbolwp" => ("Lubricants and Military Symbols", Work),
        "lubetypeswp" => ("Lubricant Types", Work),
        "lospecnoteswp" => ("Lubricant Special Notes", Work),
        "damage-assesswp" => ("Battle Damage Assessment", Work),
        "bdar-geninfowp" => ("BDAR Unique General Information", Work),
        "bdartoolswp" => ("BDAR Special or Fabricated Tools", Work),
        "genrepairwp" => ("General Repair", Work),
        "substitute-matwp" => ("Substitute Materials and Parts", Work),
        "destruct-introwp" => ("Destruction Introduction", Work),
        "destruct-ginfowp" => ("Destruction General Information", Work),
        "destruct-materialwp" => ("Destruction Procedures", Work),
        "rear" => ("Rear Matter", Work),
        "glossary" => ("Glossary", Work),
        "aindx" => ("Index", Work),
        "softginfowp" => ("Software General Information", Work),
        "softsumwp" => ("Software Summary", Work),
        "softeffectwp" => ("Software Effectivity", Work),
        "softdiffversionwp" => ("Software Version Differences", Work),
        "softfeaturescapwp" => ("Features and Capabilities", Work),
        "softscreendisplaywp" => ("Software Screen Displays", Work),
        "softmenuwp" => ("Software Menus and Directories", Work),
        "softtoolswp" => ("Software Tools and Buttons", Work),
        "softsecprivwp" => ("Software Security and Privacy", Work),
        "softsuperctrlswp" => ("Software Supervisory Controls", Work),
        "softpowerupwp" => ("Software Startup and Shutdown", Work),
        "softpowerdownwp" => ("Software Shutdown", Work),
        "softaccesswp" => ("Accessing/Exiting Software", Work),
        "softkeycmdswp" => ("Software Key Commands", Work),
        "softproccmdwp" => ("Software Processes and Commands", Work),
        "softguiwp" => ("Software User Interface", Work),
        "softopconventionswp" => ("Software Operating Conventions", Work),
        "softgenwp" => ("Additional Software Operations", Work),
        "softmessageswp" => ("Software Messages", Work),
        "softerrorswp" => ("Software Error Recovery", Work),
        "softbiiwp" => ("Software BII List", Work),
        "dmwr_qarwp" => ("Quality Acceptance Requirements", Work),
        "manu_items_introwp" => ("Manufactured Items List Introduction", Work),
        "manuwp" => ("Manufacturing Procedures", Work),
        "mobilwp" => ("Depot Mobilization Requirements", Work),
        "natowp" => ("Foreign Ammunition (NATO)", Work),
        "oipwp" => ("Overhaul Inspection Procedures", Work),
        "orschwp" => ("Overhaul and Retirement Schedule", Work),
        "perseqpwp" => ("Equipment/User Fitting", Work),
        "pmi-cklistwp" => ("PMI Checklist", Work),
        "pmiwp" => ("Preventative Maintenance Inspection", Work),
        "pms-inspecwp" => ("Preventive Maintenance Services", Work),
        "qawp" => ("Quality Assurance Requirements", Work),
        "storagewp" => ("Aircraft Storage", Work),
        "surwp" => ("Service Upon Receipt", Work),
        "torquewp" => ("Torque Limits", Work),
        "wiringwp" => ("Wiring Diagrams", Work),
        "wtloadwp" => ("Weighing and Loading", Work),
        _ => return None,
    })
}

/// Whether the original treats the file as MIL-STD-40051 (else the older 38784
/// style, which names and numbers differently).
fn is_40051(root: &Elem) -> bool {
    mapped(&root.name).is_some() || root.child("wpidinfo").is_some()
}

/// Whether the document takes the next "WP nnnn" number.
pub fn is_numbered(root: &Elem) -> bool {
    matches!(mapped(&root.name), Some((_, Class::Work)))
}

/// Collapses runs of spaces and line breaks into single spaces.
fn squeeze(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The words of a title element, without its footnotes.
const TERM_FROM: char = '\u{1}';
const TERM_TO: char = '\u{2}';

/// Put the defined terms where a title refers to them.
/// A figure or table referred to this way reads "Figure N" or "Table N".
pub fn fill_terms<'a>(title: &mut String, term: impl Fn(&str) -> Option<&'a str>) {
    while let Some(from) = title.find(TERM_FROM) {
        let Some(len) = title[from..].find(TERM_TO) else { break };
        let id = &title[from + 1..from + len];
        // An effectivity code whose list was not read still names itself:
        // "..._snec_KS" is code KS.
        let code = || id.rsplit_once("_snec_").map(|(_, code)| code);
        let text = term(id).filter(|t| !t.is_empty()).or_else(code).unwrap_or("").to_string();
        title.replace_range(from..=from + len, &text);
    }
}

/// The words of a title element, without its footnotes.
fn inner(e: &Elem) -> String {
    // Adds the text below `e` to `out`, skipping footnote parts.
    fn walk(e: &Elem, out: &mut String) {
        for n in &e.children {
            match n {
                Node::Text(t) => out.push_str(t),
                // A code defined in another work package: filled in once all
                // of them have been read (see `fill_terms`).
                Node::Elem(c) if c.name == "xref" && c.text().is_empty() => {
                    if let Some(id) = c.attr("termdefid").or_else(|| c.attr("xrefid")) {
                        out.push_str(&format!("{TERM_FROM}{id}{TERM_TO}"));
                    }
                }
                Node::Elem(c) if c.name != "ftnote" && c.name != "footnote" => walk(c, out),
                _ => {}
            }
        }
    }
    let mut out = String::new();
    walk(e, &mut out);
    squeeze(&out)
}

/// Collects every descendant with the name.
fn descendants<'a>(e: &'a Elem, name: &str, out: &mut Vec<&'a Elem>) {
    for c in e.elements() {
        if c.name == name {
            out.push(c);
        }
        descendants(c, name, out);
    }
}

/// All descendants with the name.
fn all<'a>(e: &'a Elem, name: &str) -> Vec<&'a Elem> {
    let mut out = Vec::new();
    descendants(e, name, &mut out);
    out
}

/// The first child with the name, skipping those under an element named `skip`.
fn first<'a>(e: &'a Elem, name: &str, skip: &str) -> Option<&'a Elem> {
    for c in e.elements() {
        if c.name == name {
            return Some(c);
        }
        if c.name != skip {
            if let Some(x) = first(c, name, skip) {
                return Some(x);
            }
        }
    }
    None
}

/// The titles of several elements joined into one line.
fn joined(items: &[&Elem]) -> String {
    squeeze(&items.iter().map(|e| inner(e)).collect::<Vec<_>>().join(" "))
}

/// The name the contents list and the page heading give a document.
pub fn document_title(root: &Elem) -> String {
    let named = || mapped(&root.name).map(|m| m.0.to_string()).unwrap_or_default();
    if !is_40051(root) {
        let title = ["prtitle", "nomen", "title"]
            .iter()
            .find_map(|n| first(root, n, ""))
            .map(inner)
            .unwrap_or_default();
        return match root.attr("docid") {
            Some(id) => {
                let kind = root.child("doctype").and_then(|d| d.attr("pubtype")).unwrap_or("");
                format!("{} {id} - {title}", kind.to_uppercase()).trim().to_string()
            }
            None => title,
        };
    }
    let own = match root.name.as_str() {
        "warnsum" | "authent" | "howtouse" | "gim" | "sim" | "pim" | "opim" => named(),
        "mim" | "tim" => {
            let level = root
                .find("maintlvl")
                .and_then(|m| m.attr("level"))
                .map(|l| {
                    let mut c = l.chars();
                    c.next().map(|f| f.to_uppercase().chain(c).collect::<String>()).unwrap_or_default()
                })
                .unwrap_or_default();
            squeeze(&format!("{level} {}", named()))
        }
        "titlepg" => joined(&root.elements().filter(|e| e.name == "name").collect::<Vec<_>>()),
        "titleblk" => match (root.child("title"), root.child("prtitle")) {
            (Some(t), _) => inner(t),
            (None, Some(p)) => joined(&all(p, "name")),
            _ => String::new(),
        },
        "frntcover" | "frntcover_abbreviated" | "frntcover-alt" | "mod_work_order" => {
            let from = root.child("frntcover").unwrap_or(root);
            from.child("tmtitle").map(|t| joined(&all(t, "tmno"))).unwrap_or_default()
        }
        _ => first(root, "title", "wp.metadata").map(inner).unwrap_or_else(|| {
            first(root, "sysnomen", "")
                .and_then(|s| s.child("name"))
                .map(inner)
                .unwrap_or_default()
        }),
    };
    if own.is_empty() {
        named()
    } else {
        own
    }
}

/// Whether the file is laid out by the 40051 rules.
pub fn laid_out_as_40051(root: &Elem) -> bool {
    is_40051(root)
}

/// "MAINTAINER MAINTENANCE": who the work is for and what kind of work it is.
pub fn level_heading(root: &str, level: &str) -> String {
    let who = match level {
        "amc" => "AVIATION MAINTENANCE COMPANY".to_string(),
        "asb" => "AVIATION SUPPORT BATTALION".to_string(),
        "avim" => "AVIATION INTERMEDIATE".to_string(),
        "avum" => "AVIATION UNIT".to_string(),
        "below_depot" => "BELOW DEPOT".to_string(),
        "dirsup" => "DIRECT SUPPORT".to_string(),
        "gensup" => "GENERAL SUPPORT".to_string(),
        "inter" => "INTERMEDIATE".to_string(),
        "sustain" => "SUSTAINMENT".to_string(),
        "tasmg" => "THEATER AVIATION SUSTAINMENT MAINTENANCE GROUP".to_string(),
        "tmlvls" => "OPERATOR, UNIT, GENERAL AND DIRECT SUPPORT".to_string(),
        "unit" | "unitlvl" => "UNIT LEVEL".to_string(),
        "field" => "FIELD LEVEL SUPPORT".to_string(),
        "avum-avim" => "AVIATION UNIT OR AVIATION INTERMEDIATE".to_string(),
        other => other.to_uppercase(),
    };
    let work = match root {
        "ammowp" | "ammo.markingwp" | "auxeqpwp" | "gen.maintwp" | "inventorywp"
        | "lointrowp" | "lubewp" | "maintwp" | "ppmgeninfowp" | "muni_dswp" | "dmwr_qarwp"
        | "manu_items_introwp" | "manuwp" | "mobilwp" | "natowp" | "oipwp" | "orschwp"
        | "perseqpwp" | "pmi-cklistwp" | "pmiwp" | "pms-inspecwp" | "qawp" | "storagewp"
        | "surwp" | "torquewp" | "wiringwp" | "wtloadwp" => " MAINTENANCE",
        "ctrlindwp" | "eqploadwp" | "opusualwp" | "opunuwp" | "emergencywp" | "stowagewp"
        | "dmwr_operationalreqwp" | "functionaldisplaywp" | "softoperwp" | "softpwrexitwp"
        | "softpwraccesswp" | "softsecprivwp" | "softsuperctrlswp" | "softpowerupwp"
        | "softpowerdownwp" | "softaccesswp" | "softkeycmdswp" | "softproccmdwp"
        | "softguiwp" | "softopconventionswp" | "softgenwp" => " INSTRUCTIONS",
        "compchklistwp" | "opcheck-tswp" | "opcheckwp" | "pshopanalwp" | "techdescwp"
        | "tsindxwp" | "tsintrowp" | "tswp" | "diagnosticwp" | "softmessageswp"
        | "softerrorswp" => " TROUBLESHOOTING",
        _ => "",
    };
    format!("{who}{work}").trim().to_string()
}

/// An entry the contents list adds under a work package, pointing at a part of it.
#[derive(Debug, Clone, PartialEq)]
pub struct SubEntry {
    pub title: String,
    /// The element id to open at; empty opens the top of the page.
    pub anchor: String,
    /// 1 directly under the document, 2 under the entry before it.
    pub depth: u8,
}

/// The element's title, put after the standard name when it says something else.
fn titled(e: &Elem, standard: &str) -> String {
    let own = e.child("title").map(inner).unwrap_or_default();
    if standard.is_empty() {
        own
    } else if own.is_empty() || own.eq_ignore_ascii_case(standard) {
        standard.to_string()
    } else {
        format!("{standard} - {own}")
    }
}

/// Adds a heading to the list when it has a title.
fn push(out: &mut Vec<SubEntry>, e: &Elem, title: String, depth: u8) {
    if !title.is_empty() {
        let anchor = e.attr("id").unwrap_or("").to_string();
        out.push(SubEntry { title, anchor, depth });
    }
}

/// Adds an entry for each element of this name below `under`.
fn titled_children(out: &mut Vec<SubEntry>, under: &Elem, name: &str, depth: u8) {
    for e in all(under, name) {
        push(out, e, titled(e, ""), depth);
    }
}

/// The headings that are listed under a page in the contents tree, depending on its kind.
pub fn sub_entries(root: &Elem) -> Vec<SubEntry> {
    let mut out = Vec::new();
    match root.name.as_str() {
        "descwp" => {
            for e in all(root, "eqpinfo") {
                push(&mut out, e, titled(e, "Equipment Characteristics, Capabilities, and Features"), 1);
                titled_children(&mut out, e, "eqpdesc", 2);
            }
            for e in all(root, "locdesc") {
                push(&mut out, e, titled(e, "Location and Description of Major Components"), 1);
                for item in all(e, "comp-item") {
                    if let Some(table) = first(item, "table", "") {
                        push(&mut out, item, titled(table, ""), 2);
                    }
                }
            }
            for (name, standard) in [
                ("eqpdiff", "Equipment Differences"),
                ("eqpdata", "Equipment Data"),
                ("eqpconfig", "Equipment Configuration"),
            ] {
                for e in all(root, name) {
                    push(&mut out, e, titled(e, standard), 1);
                }
            }
        }
        "thrywp" => {
            let systems: Vec<&Elem> =
                all(root, "systhry").into_iter().filter(|e| !titled(e, "").is_empty()).collect();
            if systems.len() > 1 {
                for e in systems {
                    push(&mut out, e, titled(e, ""), 1);
                    titled_children(&mut out, e, "ssysthry", 2);
                }
            } else {
                titled_children(&mut out, root, "ssysthry", 1);
            }
        }
        "ctrlindwp" => titled_children(&mut out, root, "ctrlindtab", 1),
        "opcheckwp" | "opcheck-tswp" => {
            for p in all(root, "opcheckproc") {
                titled_children(&mut out, p, "messageindx", 1);
                titled_children(&mut out, p, "opcheck", 1);
            }
        }
        _ => {}
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn root(xml: &str) -> Elem {
        crate::xml::parse(xml, &|_| None).root
    }

    #[test]
    fn names_follow_the_original() {
        let how = root("<howtouse><title>How To Use This Manual</title></howtouse>");
        assert_eq!(document_title(&how), "How to Use");
        let old = root("<etm id='a'><para0><title>Equipment Description</title></para0></etm>");
        assert_eq!(document_title(&old), "Equipment Description");
        assert!(!is_numbered(&old) && !is_numbered(&how));
        let wp = root("<maintwp><wp.metadata><title>no</title></wp.metadata><wpidinfo><title>Cable Listings</title></wpidinfo></maintwp>");
        assert_eq!(document_title(&wp), "Cable Listings");
        assert!(is_numbered(&wp));
        let cover = root("<frntcover><tmtitle><tmno>EM 1</tmno><tmno>BOOK 2</tmno></tmtitle></frntcover>");
        assert_eq!(document_title(&cover), "EM 1 BOOK 2");
    }

    #[test]
    fn description_work_packages_fold_out() {
        let d = root(
            "<descwp><eqpinfo id='e'><title>Equipment Characteristics, Capabilities, and Features</title>\
             <eqpdesc id='x'><title>Identification</title></eqpdesc></eqpinfo>\
             <eqpdata id='d'><title>Weights</title></eqpdata></descwp>",
        );
        let got: Vec<(String, u8)> = sub_entries(&d).into_iter().map(|s| (s.title, s.depth)).collect();
        assert_eq!(
            got,
            [
                ("Equipment Characteristics, Capabilities, and Features".to_string(), 1),
                ("Identification".to_string(), 2),
                ("Equipment Data - Weights".to_string(), 1),
            ]
        );
    }
}
