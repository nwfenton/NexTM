//! What the reader remembers between runs: the library, history, notes and
//! settings.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::dataset::Dataset;
use crate::notes_file::{self, Row};
use crate::package::{self, Package};

// ---- Items the reader remembers ----
/// A manual in the library: where its file is, how it is described, and its cover picture.
#[derive(Serialize, Deserialize, Clone, Default)]
pub struct LibraryItem {
    pub path: PathBuf,
    pub id: String,
    pub weapon_system: String,
    pub description: String,
    pub pub_date: String,
    pub revision: String,
    pub favorite: bool,
    /// Picture file extracted to the data folder.
    pub image: Option<PathBuf>,
}

/// A page inside a manual.
#[derive(Serialize, Deserialize, Clone, Default)]
pub struct PageMark {
    pub manual: PathBuf,
    /// Normalized path inside the package.
    pub doc: String,
    pub title: String,
    pub time: u64,
}

/// A note on a page. It names its manual and page by their ids, so that it
/// travels between computers in the notes spreadsheet.
#[derive(Serialize, Deserialize, Clone, Default)]
#[serde(default)]
pub struct Note {
    /// Manual id, e.g. "BOOK B-10".
    pub dataset: String,
    /// Document id of the page.
    pub document: String,
    /// A place within the page, when the note came with one.
    pub element: String,
    pub category: String,
    pub title: String,
    pub text: String,
    pub author: String,
    /// Where an earlier version made the note, until that manual is opened and
    /// the ids can be filled in.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub page: Option<PageMark>,
}

/// The category a new note starts with, as in the original.
pub const DEFAULT_CATEGORY: &str = "ALL";

/// What an import of a notes spreadsheet did.
#[derive(Default, Debug)]
pub struct Imported {
    pub total: usize,
    pub imported: usize,
    pub failed: usize,
    pub skipped: usize,
    /// Manual ids of the notes that came in.
    pub datasets: Vec<String>,
}

impl Imported {
    /// The wording of the original's "Import Notes" box.
    pub fn message(&self, current: Option<&str>) -> String {
        let mut out = format!("Imported {} of {} notes.", self.imported, self.total);
        if self.failed > 0 {
            out += &format!(
                "\n\n{} notes were not imported due to errors or missing required content.",
                self.failed
            );
        }
        if self.skipped > 0 {
            out += &format!(
                "\n\n{} notes were not imported because they are duplicates of existing notes.",
                self.skipped
            );
        }
        if let Some(current) = current {
            if let Some(other) = self.datasets.iter().find(|d| !d.eq_ignore_ascii_case(current)) {
                out += &format!(
                    "\n\nNote: The imported notes are intended for dataset '{other}', but dataset \
                     '{current}' is currently selected. Notes only display when they apply to the \
                     selected dataset."
                );
            }
        }
        if self.imported == 0 && self.failed == 0 && self.skipped == 0 {
            out += "\n\nNote: Only note exports created with IADS 4.1.1.0 or later can be imported.";
        }
        out
    }
}

/// Paper choices for printed copies.
pub const PAPER_SIZES: [&str; 3] = ["Letter", "Legal", "Tabloid"];

/// The person's choice of paper for printing (size and direction).
#[derive(Serialize, Deserialize, Clone, Default)]
#[serde(default)]
pub struct PrintOptions {
    /// One of `PAPER_SIZES`; empty means Letter.
    pub paper: String,
    pub landscape: bool,
}

/// One part in the order cart: which figure and item it came from and how many to order.
#[derive(Serialize, Deserialize, Clone, Default)]
#[serde(default)]
pub struct CartItem {
    /// How many to order; read it through `ordered`.
    pub order: u32,
    pub fig: String,
    /// The part's element id, which tells one line of a list from another.
    pub id: String,
    pub manual: String,
    pub wp: String,
    pub item: String,
    pub nsn: String,
    pub partno: String,
    pub cagec: String,
    pub description: String,
    pub qty: String,
}

impl CartItem {
    /// How many to order. Lines saved by an earlier version have no number.
    pub fn ordered(&self) -> u32 {
        self.order.max(1)
    }

    /// Whether adding `other` means one more of this line.
    pub fn same_part(&self, other: &CartItem) -> bool {
        self.manual == other.manual
            && if self.id.is_empty() || other.id.is_empty() {
                self.wp == other.wp && self.item == other.item && self.partno == other.partno
            } else {
                self.id == other.id
            }
    }
}

/// Everything saved between runs, kept as `state.json` in the data folder: library,
/// history, notes, searches, cart, chosen configurations, and settings.
#[derive(Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Store {
    pub library: Vec<LibraryItem>,
    pub history: Vec<PageMark>,
    /// Days a visited page stays in the history.
    pub history_days: u32,
    pub notes: Vec<Note>,
    /// Name put on notes this person writes.
    pub author: String,
    /// Figures drawn inside the text instead of beside it.
    pub figures_inline: bool,
    /// Links keep the original reader's look: blue, not underlined, with no colour for
    /// the ones already followed. Off (the usual) gives the MIL-STD-40051E look: blue and
    /// underlined, purple once followed (A.5.1.8).
    pub original_links: bool,
    /// Drawing above the text instead of beside it.
    pub figures_stacked: bool,
    /// Drawing on the right (or underneath).
    pub figures_swapped: bool,
    /// The notes tray beside a page that has notes was put away.
    pub notes_tray_closed: bool,
    pub print: PrintOptions,
    /// Size of menus and panels, one of `APP_SIZES`.
    pub app_scale: f32,
    pub cart: Vec<CartItem>,
    /// Leave the cart as it is after saving it (the original empties it).
    pub keep_cart_on_export: bool,
    /// Searches made in each manual, newest first.
    pub searches: HashMap<String, Vec<String>>,
    /// Selected configuration tokens per manual path.
    pub configurations: HashMap<String, Vec<String>>,
    pub text_scale: f32,
    pub grid_view: bool,
    /// An unpinned side panel closes once a page is opened from it.
    pub panel_unpinned: bool,
    /// The practice manual is listed once; removing it is final.
    pub practice_added: bool,
    /// The Desktop interface (menus, toolbar, side panels) is chosen instead of
    /// the Touch one. Android starts on Touch; other systems start on Desktop until
    /// the person picks Touch (see `interface_chosen`).
    pub desktop_interface: bool,
    /// The person has picked an interface themselves, so Touch is wanted on a computer too.
    pub interface_chosen: bool,
}

// ---- Sizes and time ----

/// The page text sizes the reader offers, in percent.
/// Text size choices, smallest first (1.0 is the normal size).
pub const TEXT_SIZES: [f32; 5] = [0.70, 0.85, 1.00, 1.30, 1.70];
/// Days a page stays in the history by default.
pub const HISTORY_DAYS: u32 = 30;
/// Menu and panel sizes, smallest first.
pub const APP_SIZES: [f32; 5] = [0.8, 0.9, 1.0, 1.1, 1.2];
/// The names the original gives its five sizes.
pub const SIZE_NAMES: [&str; 5] = ["Very Small", "Small", "Default", "Large", "Very Large"];

/// The calendar day, in local time, that a moment falls on.
pub fn local_day(time: u64) -> chrono::NaiveDate {
    chrono::DateTime::from_timestamp(time as i64, 0)
        .unwrap_or_default()
        .with_timezone(&chrono::Local)
        .date_naive()
}

/// The history heading for a visit: Today, Yesterday, a weekday of this week
/// (weeks start on Sunday), Last Week or Older.
pub fn age_label(visit: chrono::NaiveDate, today: chrono::NaiveDate) -> String {
    use chrono::Datelike;
    let days = (today - visit).num_days();
    let this_week = i64::from(today.weekday().num_days_from_sunday());
    match days {
        ..=0 => "Today".into(),
        1 => "Yesterday".into(),
        d if d <= this_week => visit.format("%A").to_string(),
        d if d <= this_week + 7 => "Last Week".into(),
        _ => "Older".into(),
    }
}

/// The current time, in seconds since 1970.
pub fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

// ---- Where the data folder is ----

/// The folder named by an environment variable, if it is set.
fn env_dir(key: &str) -> Option<PathBuf> {
    std::env::var_os(key).map(PathBuf::from)
}

/// The usual per-user folder, under the given name.
fn user_dir(windows: &str, other: &str) -> PathBuf {
    if cfg!(windows) {
        env_dir("APPDATA").unwrap_or_else(|| ".".into()).join(windows)
    } else {
        env_dir("XDG_DATA_HOME")
            .or_else(|| env_dir("HOME").map(|h| h.join(".local/share")))
            .unwrap_or_else(|| ".".into())
            .join(other)
    }
}

/// The file that says where a chosen workspace folder is.
const POINTER: &str = "workspace.txt";

/// The folder holding the workspace choice for one user or for everyone.
pub fn pointer_file(all_users: bool) -> PathBuf {
    if all_users {
        let shared = if cfg!(windows) {
            env_dir("ProgramData").unwrap_or_else(|| ".".into()).join("NexTM")
        } else {
            "/etc/nextm".into()
        };
        shared.join(POINTER)
    } else {
        user_dir("NexTM", "nextm").join(POINTER)
    }
}

/// Whether a path is on another computer: a `\\server\share`, `//server/share`,
/// `\\?\UNC\...` or device (`\\.\`) path, or, on Windows, a drive that is a network drive.
pub fn is_network_path(path: &str) -> bool {
    let p = path.trim();
    if p.starts_with("\\\\") || p.starts_with("//") {
        return true;
    }
    #[cfg(windows)]
    {
        // A mapped drive letter (Z:) that points at a network share.
        if let [d, b':', ..] = p.as_bytes() {
            if d.is_ascii_alphabetic() {
                extern "system" {
                    fn GetDriveTypeW(root: *const u16) -> u32;
                }
                const DRIVE_REMOTE: u32 = 4;
                let root: Vec<u16> = format!("{}:\\", *d as char).encode_utf16().chain([0]).collect();
                // SAFETY: `root` is a null-terminated wide string that lives through the call.
                return unsafe { GetDriveTypeW(root.as_ptr()) } == DRIVE_REMOTE;
            }
        }
    }
    false
}

/// The workspace folder a pointer file's text names, if it can be trusted. The shared
/// (all users) pointer can be written by any standard user on a shared Windows PC, and
/// every other user's copy follows it, so it is only followed when it names a full path
/// on this computer's own drives: a relative path, or one on another computer, is
/// ignored. The person's own pointer may name any full path.
pub fn pointer_target(text: &str, all_users: bool) -> Option<PathBuf> {
    let text = text.trim();
    if text.is_empty() || text.contains('\0') {
        return None;
    }
    let path = PathBuf::from(text);
    if !path.is_absolute() {
        return None;
    }
    if all_users && is_network_path(text) {
        return None;
    }
    Some(path)
}

/// The folder for settings, notes and prepared search indexes: the chosen
/// workspace, or else the usual one.
pub fn default_data_dir() -> PathBuf {
    for all_users in [false, true] {
        if let Ok(text) = std::fs::read_to_string(pointer_file(all_users)) {
            if let Some(dir) = pointer_target(&text, all_users) {
                return dir;
            }
        }
    }
    let new = user_dir("NexTM", "nextm");
    bring_over(&user_dir("TMReader", "tm-reader"), &new);
    new
}

/// Copy what an earlier version (under its old name) saved. The old folder is
/// left as it was.
fn bring_over(old: &Path, new: &Path) {
    if new.join("state.json").exists() {
        return;
    }
    let Ok(state) = std::fs::read_to_string(old.join("state.json")) else { return };
    copy_files(old, new);
    copy_files(&old.join("thumbs"), &new.join("thumbs"));
    // The practice manual is made afresh, so that it describes this version.
    if old.join("practice").is_dir() {
        let _ = crate::practice::install(new);
    }
    // Saved paths into the old folder now point into the new one.
    let quoted = |p: &Path| {
        let json = serde_json::to_string(&p.to_string_lossy()).unwrap_or_default();
        json.trim_matches('"').to_string()
    };
    let state = state.replace(&quoted(old), &quoted(new));
    let _ = std::fs::create_dir_all(new);
    let _ = std::fs::write(new.join("state.json"), state);
}

/// Copies the plain files of one folder into another (not `state.json`, which is rewritten).
fn copy_files(from: &Path, to: &Path) {
    let Ok(list) = std::fs::read_dir(from) else { return };
    let _ = std::fs::create_dir_all(to);
    for entry in list.flatten() {
        if entry.path().is_file() && entry.file_name() != "state.json" {
            let _ = std::fs::copy(entry.path(), to.join(entry.file_name()));
        }
    }
}

/// The file extension to keep a library cover picture under, if the picture is of a kind
/// the library view opens (the same kinds the image reader is built with); `None` for
/// anything else, so that a package cannot choose the kind of file written to disk.
pub fn thumbnail_extension(ext: &str) -> Option<&'static str> {
    ["png", "jpg", "jpeg", "gif", "bmp", "tif", "tiff", "ico"]
        .into_iter()
        .find(|e| ext.eq_ignore_ascii_case(e))
}

// ---- Loading, saving and changing the store ----

impl Store {
    /// Reads `state.json` from `dir`. A missing or damaged file gives an empty store, so the
    /// program always starts.
    pub fn load(dir: &Path) -> Store {
        let file = dir.join("state.json");
        let mut s: Store = match std::fs::read(&file) {
            Ok(bytes) => serde_json::from_slice(&bytes).unwrap_or_else(|_| {
                // Keep the unreadable file so nothing is silently lost.
                let _ = std::fs::copy(&file, dir.join("state.damaged.json"));
                Store::default()
            }),
            Err(_) => Store::default(),
        };
        s.text_scale = nearest_text_size(s.text_scale);
        if !APP_SIZES.contains(&s.app_scale) {
            s.app_scale = 1.0;
        }
        if s.author.is_empty() {
            s.author = std::env::var("USERNAME").or_else(|_| std::env::var("USER")).unwrap_or_default();
        }
        if s.history_days == 0 {
            s.history_days = HISTORY_DAYS;
        }
        s.trim_history();
        s
    }

    /// Writes `state.json` safely (to a temporary file first, then renamed over the old one).
    pub fn save(&self, dir: &Path) {
        let _ = std::fs::create_dir_all(dir);
        if let Ok(bytes) = serde_json::to_vec_pretty(self) {
            let tmp = dir.join("state.tmp");
            if std::fs::write(&tmp, bytes).is_ok() {
                let _ = std::fs::rename(tmp, dir.join("state.json"));
            }
        }
    }

    /// Adds a manual to the library: opens the package, reads its description and cover picture.
    pub fn add_manual(&mut self, dir: &Path, file: &Path) -> Result<(), String> {
        let file = std::path::absolute(file).map_err(|e| e.to_string())?;
        let pkg = Package::open(&file).map_err(|e| e.to_string())?;
        let ds = Dataset::load(&pkg)?;
        let image = ds.image.and_then(|i| {
            // The extension comes from the package: only a picture kind the library
            // view can open is kept (never `.exe`, `.bat`, or a stream name like `x:y`).
            let ext = thumbnail_extension(&package::extension(&pkg.entries[i].path))?;
            let bytes = pkg.read(i).ok()?;
            let name: String = ds
                .id
                .chars()
                .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
                .collect();
            let out = dir.join("thumbs").join(format!("{name}.{ext}"));
            std::fs::create_dir_all(out.parent()?).ok()?;
            std::fs::write(&out, bytes).ok()?;
            Some(out)
        });
        let mut item = LibraryItem {
            path: file.clone(),
            id: ds.id,
            weapon_system: ds.weapon_system,
            description: ds.description,
            pub_date: ds.pub_date,
            revision: if ds.revision.is_empty() { "0".into() } else { ds.revision },
            favorite: false,
            image,
        };
        match self.library.iter_mut().find(|m| m.path == file) {
            Some(old) => {
                item.favorite = old.favorite;
                *old = item;
            }
            None => self.library.push(item),
        }
        Ok(())
    }

    /// A page is listed once per day: visiting it again moves it up.
    pub fn record_history(&mut self, mut mark: PageMark) {
        mark.time = now();
        let today = local_day(mark.time);
        self.history.retain(|h| {
            h.manual != mark.manual || h.doc != mark.doc || local_day(h.time) != today
        });
        self.history.insert(0, mark);
        self.trim_history();
    }

    /// Drops history older than `history_days`.
    pub fn trim_history(&mut self) {
        let oldest = now().saturating_sub(u64::from(self.history_days.max(1)) * 86_400);
        self.history.retain(|h| h.time >= oldest);
    }

    /// A manual id for each note made before notes had one.
    pub fn name_old_notes(&mut self) {
        for n in self.notes.iter_mut().filter(|n| n.dataset.is_empty()) {
            let Some(page) = &n.page else { continue };
            if let Some(item) = self.library.iter().find(|m| m.path == page.manual) {
                n.dataset = item.id.clone();
                n.title = page.title.clone();
            }
        }
    }

    /// The notes of one manual in one category (`None`: every category), as
    /// spreadsheet rows.
    pub fn export_notes(&self, dataset: &str, category: Option<&str>) -> Vec<Row> {
        self.notes
            .iter()
            .filter(|n| n.dataset.eq_ignore_ascii_case(dataset))
            .filter(|n| category.is_none_or(|c| n.category == c))
            .map(|n| Row {
                dataset: n.dataset.clone(),
                document: n.document.clone(),
                category: n.category.trim().to_string(),
                title: n.title.trim().to_string(),
                text: n.text.trim().to_string(),
                link: notes_file::link(&n.dataset, &n.document, &n.element),
                author: n.author.clone(),
            })
            .collect()
    }

    /// Add the notes of a spreadsheet. A note already here is not added twice.
    pub fn import_notes(&mut self, rows: Vec<Row>) -> Imported {
        let mut out = Imported { total: rows.len(), ..Default::default() };
        for r in rows {
            let required = [&r.dataset, &r.document, &r.title, &r.author, &r.text];
            if required.iter().any(|v| v.trim().is_empty()) {
                out.failed += 1;
                continue;
            }
            let note = Note {
                element: notes_file::link_element(&r.link),
                dataset: r.dataset,
                document: r.document,
                category: r.category.trim().to_string(),
                title: r.title.trim().to_string(),
                text: r.text.trim().to_string(),
                author: r.author,
                page: None,
            };
            let duplicate = self.notes.iter().any(|n| {
                n.text == note.text
                    && n.element == note.element
                    && n.document == note.document
                    && n.title == note.title
                    && n.author == note.author
                    && n.category == note.category
                    && n.dataset == note.dataset
            });
            if duplicate {
                out.skipped += 1;
                continue;
            }
            if !out.datasets.contains(&note.dataset) {
                out.datasets.push(note.dataset.clone());
            }
            out.imported += 1;
            self.notes.push(note);
        }
        out
    }

    /// Remember a search for one manual; a repeat moves to the top.
    pub fn record_search(&mut self, manual: &Path, text: &str) {
        let t = text.trim().to_string();
        if t.len() < 2 {
            return;
        }
        let list = self.searches.entry(manual.to_string_lossy().to_string()).or_default();
        list.retain(|s| !s.eq_ignore_ascii_case(&t));
        list.insert(0, t);
    }
}

/// The size in `TEXT_SIZES` closest to `scale`, for showing the current size as a name.
pub fn nearest_text_size(scale: f32) -> f32 {
    if scale <= 0.0 {
        return 1.0;
    }
    TEXT_SIZES
        .into_iter()
        .min_by(|a, b| (a - scale).abs().total_cmp(&(b - scale).abs()))
        .unwrap_or(1.0)
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_cover_picture_is_only_kept_under_a_picture_extension() {
        use super::thumbnail_extension;
        assert_eq!(thumbnail_extension("PNG"), Some("png"));
        assert_eq!(thumbnail_extension("jpeg"), Some("jpeg"));
        for bad in ["exe", "bat", "lnk", "ps1", "", "png:stream", "png ", "../x", "svg", "html"] {
            assert_eq!(thumbnail_extension(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn the_shared_workspace_pointer_never_leads_to_another_computer() {
        use super::{is_network_path, pointer_target};
        for net in ["\\\\server\\share\\nextm", "//server/share/nextm", "\\\\?\\UNC\\server\\share", "\\\\.\\pipe\\x"] {
            assert!(is_network_path(net), "{net}");
            assert!(pointer_target(net, true).is_none(), "{net}");
        }
        // Not a full path: never followed, for anyone.
        assert!(pointer_target("data\\nextm", true).is_none());
        assert!(pointer_target("data/nextm", false).is_none());
        assert!(pointer_target("  ", true).is_none());
        // An ordinary full path on this computer is fine.
        let local = if cfg!(windows) { "C:\\NexTMData" } else { "/var/lib/nextm" };
        assert_eq!(pointer_target(local, true), Some(local.into()));
        // The person's own pointer may name a share; the shared one may not.
        assert!(pointer_target("\\\\server\\share\\me", false).is_some() || !cfg!(windows));
    }

    use super::*;

    #[test]
    fn history_headings() {
        let day = |d| chrono::NaiveDate::from_ymd_opt(2026, 12, d).unwrap();
        // 10 December 2026 is a Thursday.
        let label = |d| age_label(day(d), day(10));
        assert_eq!(label(10), "Today");
        assert_eq!(label(9), "Yesterday");
        assert_eq!(label(8), "Tuesday");
        assert_eq!(label(6), "Sunday");
        assert_eq!(label(5), "Last Week");
        assert_eq!(age_label(chrono::NaiveDate::from_ymd_opt(2026, 11, 29).unwrap(), day(10)), "Last Week");
        assert_eq!(age_label(chrono::NaiveDate::from_ymd_opt(2026, 11, 28).unwrap(), day(10)), "Older");
    }

    #[test]
    fn history_lists_a_page_once_a_day_for_thirty_days() {
        let mut s = Store { history_days: HISTORY_DAYS, ..Default::default() };
        let mark = |doc: &str| PageMark { doc: doc.into(), ..Default::default() };
        s.history.push(PageMark { time: now() - 31 * 86_400, ..mark("old") });
        s.record_history(mark("a"));
        s.record_history(mark("b"));
        s.record_history(mark("a"));
        let docs: Vec<&str> = s.history.iter().map(|h| h.doc.as_str()).collect();
        assert_eq!(docs, ["a", "b"]);
    }

    #[test]
    fn notes_export_by_category_and_import_once() {
        let note = |category: &str, text: &str| Note {
            dataset: "BOOK 1".into(),
            document: "m1".into(),
            category: category.into(),
            title: "Page [WP 0001]".into(),
            text: text.into(),
            author: "A".into(),
            ..Default::default()
        };
        let mut s = Store { notes: vec![note("ALL", "one"), note("", "two")], ..Default::default() };
        assert_eq!(s.export_notes("BOOK 1", None).len(), 2);
        assert_eq!(s.export_notes("BOOK 1", Some("")).len(), 1);
        assert_eq!(s.export_notes("BOOK 2", None).len(), 0);
        let rows = s.export_notes("BOOK 1", Some("ALL"));
        assert_eq!(rows[0].link, "iadsx:BOOK%201?file=m1");
        // Importing what is already here adds nothing.
        let again = s.import_notes(rows.clone());
        assert_eq!((again.imported, again.skipped), (0, 1));
        s.notes.clear();
        let mut broken = rows[0].clone();
        broken.text.clear();
        let out = s.import_notes(vec![rows[0].clone(), broken]);
        assert_eq!((out.total, out.imported, out.failed), (2, 1, 1));
        assert!(out.message(Some("BOOK 2")).contains("intended for dataset 'BOOK 1'"));
    }

    #[test]
    fn an_earlier_versions_folder_is_brought_over() {
        let root = std::env::temp_dir().join(format!("nextm-move-{}", std::process::id()));
        let (old, new) = (root.join("old"), root.join("new"));
        std::fs::create_dir_all(old.join("thumbs")).unwrap();
        let item = LibraryItem { path: old.join("a.iads"), id: "BOOK 1".into(), ..Default::default() };
        let mark = PageMark { manual: item.path.clone(), doc: "a.xml".into(), ..Default::default() };
        let note = Note { page: Some(mark), text: "kept".into(), ..Default::default() };
        let before = Store { library: vec![item], notes: vec![note], ..Default::default() };
        before.save(&old);
        std::fs::write(old.join("a.iads"), b"x").unwrap();
        std::fs::create_dir_all(old.join("practice")).unwrap();
        bring_over(&old, &new);
        assert!(new.join("practice").join("practice-manual.iads").exists());
        let mut after = Store::load(&new);
        after.name_old_notes();
        assert_eq!(after.library[0].path, new.join("a.iads"));
        assert_eq!(after.notes[0].dataset, "BOOK 1");
        assert!(new.join("a.iads").exists() && old.join("state.json").exists());
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn searches_are_kept_per_manual_without_repeats() {
        let mut s = Store::default();
        let (a, b) = (Path::new("a.iads"), Path::new("b.iads"));
        s.record_search(a, "pump");
        s.record_search(a, "hose");
        s.record_search(a, "PUMP");
        s.record_search(b, "valve");
        assert_eq!(s.searches["a.iads"], ["PUMP", "hose"]);
        assert_eq!(s.searches["b.iads"], ["valve"]);
    }
}
