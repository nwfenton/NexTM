//! The dataset description file, the table of contents and work-package types.

use crate::package::{self, Package};
use crate::titles::SubEntry;
use crate::xml;

/// The dataset whose contents list the original never adds entries to, kept as a hash of
/// its id (FNV-1a, 64 bits) so that no manual's number is written down in this project.
const NO_FOLD_OUTS: u64 = 0xf622_0e9c_e19e_6f3e;

/// A 64-bit FNV-1a hash of `text`.
fn fnv1a(text: &str) -> u64 {
    text.bytes().fold(0xcbf2_9ce4_8422_2325, |h, b| (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3))
}

/// One entry of the contents tree: its title, its document, its children and applicability.
#[derive(Debug, Clone, Default)]
pub struct TocNode {
    pub title: String,
    /// Normalized package path of the document, if the entry has one.
    pub path: Option<String>,
    pub applic: String,
    pub parent: Option<usize>,
    pub children: Vec<usize>,
    /// A fold-out into part of a document, and the element id it opens at.
    pub sub: bool,
    pub anchor: String,
    /// Work package numbers start again here.
    pub restart: bool,
}

/// One configuration choice: its label, the applicability tokens it stands for, and choices under it.
#[derive(Debug, Clone)]
pub struct Config {
    pub label: String,
    pub applic: String,
    pub groups: Vec<ConfigGroup>,
}

/// A group of choices (one only, or several) with its heading.
#[derive(Debug, Clone)]
pub struct ConfigGroup {
    pub name: String,
    pub single: bool,
    pub items: Vec<Config>,
}

/// The manual's description file as read: ids, dates, cover, contents tree and configuration groups.
#[derive(Debug, Clone, Default)]
pub struct Dataset {
    pub id: String,
    pub weapon_system: String,
    pub pub_date: String,
    pub revision: String,
    pub description: String,
    pub image: Option<usize>,
    pub watermark: String,
    pub toc: Vec<TocNode>,
    pub roots: Vec<usize>,
    pub configs: Vec<ConfigGroup>,
}

/// Reads a configuration group with all its choices (nested groups included).
fn config_group(e: &xml::Elem) -> ConfigGroup {
    let mut items = Vec::new();
    let mut stack = vec![e];
    while let Some(g) = stack.pop() {
        for c in g.elements() {
            match c.name.as_str() {
                "Configurations" => stack.push(c),
                "Configuration" => items.push(Config {
                    label: c.attr("Label").unwrap_or("").to_string(),
                    applic: c.attr("Applicable").unwrap_or("").to_string(),
                    groups: c
                        .elements()
                        .filter(|g| g.name == "ConfigurationGroup")
                        .map(config_group)
                        .collect(),
                }),
                _ => {}
            }
        }
    }
    ConfigGroup {
        name: e.attr("Name").unwrap_or("Configuration").to_string(),
        single: e.attr("SelectionMode").unwrap_or("Single") != "Multiple",
        items,
    }
}

/// Every applicability token with the label the manual gives it.
pub fn config_labels(groups: &[ConfigGroup], out: &mut Vec<(String, String)>) {
    for g in groups {
        for c in &g.items {
            for t in c.applic.split_whitespace() {
                if !out.iter().any(|(k, _)| k == t) {
                    out.push((t.to_string(), c.label.clone()));
                }
            }
            config_labels(&c.groups, out);
        }
    }
}

impl Dataset {
    /// Loads the dataset file of a package and its table of contents.
    pub fn load(pkg: &Package) -> Result<Dataset, String> {
        let ds_index = pkg
            .entries
            .iter()
            .position(|e| e.is_dataset)
            .or_else(|| {
                pkg.entries.iter().enumerate().position(|(_, e)| {
                    !e.path.contains('/')
                        && e.path.to_lowercase().ends_with(".xml")
                        && e.path.to_lowercase().contains("dataset")
                })
            })
            .ok_or("The package has no dataset description file.")?;
        let text = xml::decode(&pkg.read(ds_index).map_err(|e| e.to_string())?);
        let doc = xml::parse(&text, &|_| None);
        let r = &doc.root;
        let ds_path = package::normalize(&pkg.entries[ds_index].path);
        let pick = |a: String, b: &str| if a.is_empty() { b.to_string() } else { a };
        let mut ds = Dataset {
            id: pick(r.child_text("Id"), &pkg.info.dataset_id),
            weapon_system: pick(r.child_text("Weapsys"), &pkg.info.weapon_system),
            pub_date: pick(r.child_text("PubDate"), &pkg.info.pub_date),
            revision: pick(r.child_text("Revision"), &pkg.info.revision),
            description: r.child_text("Description"),
            watermark: r.child_text("Watermark"),
            ..Default::default()
        };
        let image = r.child_text("Image");
        if !image.is_empty() {
            ds.image = pkg.resolve(&ds_path, &image);
        }
        if let Some(groups) = r.child("ConfigurationGroups") {
            ds.configs = groups
                .elements()
                .filter(|e| e.name == "ConfigurationGroup")
                .map(config_group)
                .collect();
        }
        let toc_rel = r.child_text("TocFilepath");
        let toc_index = pkg
            .resolve(&ds_path, &toc_rel)
            .ok_or("The package has no table of contents.")?;
        let toc_path = package::normalize(&pkg.entries[toc_index].path);
        let text = xml::decode(&pkg.read(toc_index).map_err(|e| e.to_string())?);
        let toc = xml::parse(&text, &|_| None);
        for child in toc.root.elements().filter(|e| e.name == "tocEntry") {
            let i = ds.add_toc(pkg, &toc_path, child, None);
            ds.roots.push(i);
        }
        Ok(ds)
    }

    /// Adds a contents entry (and its children), resolving the document it points at.
    fn add_toc(&mut self, pkg: &Package, base: &str, e: &xml::Elem, parent: Option<usize>) -> usize {
        let index = self.toc.len();
        let path = e.attr("filename").filter(|f| !f.is_empty()).and_then(|f| {
            pkg.resolve(base, f)
                .map(|i| package::normalize(&pkg.entries[i].path))
        });
        self.toc.push(TocNode {
            title: e
                .attr("title")
                .or_else(|| e.attr("sectionTitle"))
                .unwrap_or("")
                .to_string(),
            path,
            applic: e.attr("applic").unwrap_or("").to_string(),
            parent,
            children: Vec::new(),
            restart: e.attr("restartSeq").is_some_and(|v| v == "true" || v == "yes" || v == "1"),
            ..Default::default()
        });
        for c in e.elements().filter(|c| c.name == "tocEntry") {
            let ci = self.add_toc(pkg, base, c, Some(index));
            self.toc[index].children.push(ci);
        }
        index
    }

    /// Hang each document's fold-outs under its contents entries, ahead of the
    /// entries the contents file itself lists there. One dataset gets none: the
    /// original names it by id and leaves its contents file exactly as written
    /// (see MECHANICS.md).
    pub fn add_sub_entries<'a>(&mut self, docs: impl Iterator<Item = (&'a str, &'a [SubEntry])>) {
        self.add_sub_entries_but(NO_FOLD_OUTS, docs);
    }

    /// `add_sub_entries`, with the hash of the one dataset left alone given.
    fn add_sub_entries_but<'a>(
        &mut self,
        spared: u64,
        docs: impl Iterator<Item = (&'a str, &'a [SubEntry])>,
    ) {
        if fnv1a(&self.id) == spared {
            return;
        }
        let subs: std::collections::HashMap<&str, &[SubEntry]> =
            docs.filter(|d| !d.1.is_empty()).collect();
        for node in 0..self.toc.len() {
            let Some(path) = self.toc[node].path.clone() else { continue };
            let Some(list) = subs.get(path.as_str()) else { continue };
            let listed = std::mem::take(&mut self.toc[node].children);
            let mut upper = node;
            for s in list.iter() {
                let parent = if s.depth > 1 { upper } else { node };
                let index = self.toc.len();
                self.toc.push(TocNode {
                    title: s.title.clone(),
                    path: Some(path.clone()),
                    parent: Some(parent),
                    sub: true,
                    anchor: s.anchor.clone(),
                    ..Default::default()
                });
                self.toc[parent].children.push(index);
                if s.depth <= 1 {
                    upper = index;
                }
            }
            self.toc[node].children.extend(listed);
        }
    }

    /// TOC nodes in reading order.
    pub fn reading_order(&self) -> Vec<usize> {
        let mut out = Vec::with_capacity(self.toc.len());
        let mut stack: Vec<usize> = self.roots.iter().rev().copied().collect();
        while let Some(i) = stack.pop() {
            out.push(i);
            stack.extend(self.toc[i].children.iter().rev().copied());
        }
        out
    }
}

/// The kind of work package, used to narrow searches.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Category {
    General,
    Operator,
    Troubleshooting,
    Pmcs,
    Maintenance,
    Parts,
    Ammunition,
    Supporting,
    Other,
}

impl Category {
    pub const ALL: [Category; 9] = [
        Category::General,
        Category::Operator,
        Category::Troubleshooting,
        Category::Pmcs,
        Category::Maintenance,
        Category::Parts,
        Category::Ammunition,
        Category::Supporting,
        Category::Other,
    ];
    /// The name the search limits and the contents show for this kind of page.
    pub fn label(self) -> &'static str {
        match self {
            Category::General => "General info",
            Category::Operator => "Operator instructions",
            Category::Troubleshooting => "Troubleshooting",
            Category::Pmcs => "PMCS",
            Category::Maintenance => "Maintenance",
            Category::Parts => "Parts (RPSTL)",
            Category::Ammunition => "Ammunition",
            Category::Supporting => "Supporting info",
            Category::Other => "Front matter & other",
        }
    }
    /// The kind of page with this number.
    pub fn from_index(i: u8) -> Category {
        Category::ALL[(i as usize).min(8)]
    }
    /// Guesses the kind of a page from the name of its root element.
    pub fn of_root(root: &str) -> Category {
        let r = root.to_ascii_lowercase();
        let has = |s: &str| r.contains(s);
        if has("pmcs") || has("pmi") {
            Category::Pmcs
        } else if r.starts_with("ts") || has("opcheck") || has("troubleshoot") || has("-ts") {
            Category::Troubleshooting
        } else if r == "plwp" || has("pnindx") || has("rpstl") || has("nsnindx") || has("refdes")
            || has("bulk_item") || has("kits") || has("stl_part")
        {
            Category::Parts
        } else if has("ammo") || has("natowp") {
            Category::Ammunition
        } else if r.starts_with("op") || has("ctrlind") || has("emergency") || has("stowage")
            || has("decalguide")
        {
            Category::Operator
        } else if matches!(
            r.as_str(),
            "ginfowp" | "descwp" | "thrywp" | "introwp" | "genwp" | "softginfowp"
        ) {
            Category::General
        } else if has("refwp") || has("mac") || has("coei") || has("aalwp") || has("explist")
            || has("mrplwp") || has("toolidwp") || has("supitem") || has("manu") || has("bdar")
            || has("destr") || has("torque") || has("wiring")
        {
            Category::Supporting
        } else if r.ends_with("wp") {
            Category::Maintenance
        } else {
            Category::Other
        }
    }
}

/// True for the root element of a numbered work package.
pub fn is_work_package(root: &xml::Elem) -> bool {
    root.attr("wpno").is_some() || (root.name.ends_with("wp") && root.name != "wp")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn one_entry(id: &str) -> Dataset {
        let node = |path: &str, parent, children: Vec<usize>| TocNode {
            path: Some(path.to_string()),
            parent,
            children,
            ..Default::default()
        };
        Dataset {
            id: id.to_string(),
            toc: vec![node("a.xml", None, vec![1]), node("b.xml", Some(0), Vec::new())],
            roots: vec![0],
            ..Default::default()
        }
    }

    fn order(ds: &mut Dataset) -> Vec<String> {
        let subs = [SubEntry { title: "Part".into(), anchor: "p".into(), depth: 1 }];
        ds.add_sub_entries_but(fnv1a("BOOK A&P"), [("a.xml", &subs[..])].into_iter());
        let name = |i: usize| match &ds.toc[i] {
            n if n.sub => n.title.clone(),
            n => n.path.clone().unwrap_or_default(),
        };
        ds.reading_order().into_iter().map(name).collect()
    }

    #[test]
    fn fold_outs_come_before_listed_entries() {
        let mut ds = one_entry("BOOK A&P Rev5");
        assert_eq!(order(&mut ds), ["a.xml", "Part", "b.xml"]);
    }

    #[test]
    fn the_hash_is_the_usual_fnv1a() {
        assert_eq!(fnv1a("a"), 0xaf63_dc4c_8601_ec8c);
        assert_eq!(fnv1a(""), 0xcbf2_9ce4_8422_2325);
    }

    #[test]
    fn the_named_dataset_gets_no_fold_outs() {
        let mut ds = one_entry("BOOK A&P");
        assert_eq!(order(&mut ds), ["a.xml", "b.xml"]);
    }
}
