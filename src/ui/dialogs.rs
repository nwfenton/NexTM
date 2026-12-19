//! Pop-up windows: configuration, notes, settings, help and, where
//! the system has no file picker, a simple one of our own.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver};
use std::sync::Arc;

use eframe::egui::{self, vec2, Color32};

use crate::dataset::ConfigGroup;
use crate::manual::Manual;
use crate::{media, package};
use crate::store::{Note, PrintOptions, APP_SIZES, PAPER_SIZES, SIZE_NAMES, TEXT_SIZES};

use super::keys::{self, Pane};
use super::theme;
use super::App;

/// The figures (or tables) a manual numbers, in book order: the line to show,
/// the page it is on, and its element id. Read from the manual's index, so no
/// page has to be opened.
pub fn list_entries(manual: &Manual, tables: bool) -> Vec<(String, u32, String)> {
    let want = if tables { crate::doc::IdKind::Table } else { crate::doc::IdKind::Figure };
    let word = if tables { "Table" } else { "Figure" };
    let mut seen = HashSet::new();
    let mut list = Vec::new();
    for (id, info) in &manual.index.ids {
        if info.kind != want || !seen.insert((info.doc, info.num.clone(), id.clone())) {
            continue;
        }
        let Some(doc) = manual.index.docs.get(info.doc as usize) else { continue };
        let number = if info.num.is_empty() { String::new() } else { format!(" {}", info.num) };
        let place = if doc.wp.is_empty() { doc.title.clone() } else { format!("{}  {}", doc.wp, doc.title) };
        list.push((format!("{word}{number}   –   {place}"), info.doc, id.clone()));
    }
    list
}

/// The dialog boxes. Only one is open at a time; `show` draws it and acts on the buttons.
pub enum Dialog {
    Help,
    /// The full user manual; `jump` is a chapter to scroll to on the next frame.
    Manual { jump: Option<usize> },
    Configuration { manual: PathBuf, selected: HashSet<String> },
    Note { index: Option<usize>, note: Box<Note> },
    RemoveManual(PathBuf),
    RemoveNote(usize),
    ClearHistory,
    /// Our own file list, where the system has none to offer.
    PickFile {
        folder: PathBuf,
        want: Want,
        /// List every file, not only the ones that could be chosen.
        show_all: bool,
        /// Whether the system lets us read the device's files.
        access: bool,
        /// When that was last asked, in seconds of the program's clock.
        checked: f64,
    },
    Settings,
    PrintOptions,
    /// The parts cart, shown as a page of its own in the touch layout.
    Cart,
    About,
    /// The MIT License, who holds the rights, and what the name and icon are.
    License,
    /// A paragraph of the page, to choose part of and copy.
    SelectText { text: String },
    ReleaseNotes,
    /// The manual's figures (or its tables), each opening where it is.
    Lists { tables: bool },
    /// Something to tell the person, until they press OK.
    Notice { title: String, text: String },
    /// What is known about one file of a manual. The checks that need the file
    /// opened arrive later, in `checking`.
    Properties {
        rows: Vec<(String, String)>,
        checking: Option<Receiver<Vec<(String, String)>>>,
        path: String,
    },
}

/// The licence of the program: the same file the project carries as `LICENSE`.
const MIT_LICENSE: &str = include_str!("../../LICENSE");

/// What the name and the icon are, and that the licence does not cover them.
const NAME_AND_ICON: &str = "NexTM and its icon belong to Nathan Fenton, who reserves all rights in them; the MIT License does not cover them. The icon is the kanji shō (shown in the icon itself), slanted forward for speed and read as nimble, quick and victory. The drawing of the character with two lines swept beneath it, and its colour scheme, are the mark. If you share a changed version, give it another name and icon.";

/// A size in bytes, in words a person reads.
fn human(n: u64) -> String {
    let n_f = n as f64;
    if n < 1024 {
        format!("{n} bytes")
    } else if n < 1024 * 1024 {
        format!("{:.1} KB ({n} bytes)", n_f / 1024.0)
    } else {
        format!("{:.2} MB ({n} bytes)", n_f / 1024.0 / 1024.0)
    }
}

/// What kind of file this is, from its name.
fn kind_of(path: &str) -> String {
    let ext = package::extension(path);
    let words = match ext.as_str() {
        "cgm" => "CGM vector drawing",
        "svg" => "SVG drawing",
        "png" => "PNG picture",
        "jpg" | "jpeg" => "JPEG picture",
        "gif" => "GIF picture",
        "bmp" => "BMP picture",
        "tif" | "tiff" => "TIFF picture",
        "g4" | "cal" | "cals" | "mil" => "CALS raster picture",
        "pcx" => "PCX picture",
        "ico" => "Icon picture",
        "pdf" => "PDF document",
        "xml" => "XML page",
        "mp4" | "m4v" | "mov" => "Video",
        "" => "File without a type",
        _ => return format!("{} file", ext.to_uppercase()),
    };
    format!("{words} (.{ext})")
}

/// Open the file and say what came of it. Slow for a large drawing, so it
/// runs away from the window.
fn diagnose(manual: &Manual, entry: usize) -> Vec<(String, String)> {
    let mut rows = Vec::new();
    let Some(e) = manual.pkg.entries.get(entry) else {
        rows.push(("Check".to_string(), "This file is not in the manual.".to_string()));
        return rows;
    };
    let mut say = |what: &str, text: String| rows.push((what.to_string(), text));
    if e.uncompressed == 0 {
        say("Check", "The file is empty in the manual itself, so there is nothing to show.".into());
        return rows;
    }
    let bytes = match manual.pkg.read(entry) {
        Ok(b) => {
            say("Reading it", format!("Read in full: {}.", human(b.len() as u64)));
            Some(b)
        }
        Err(err) => {
            let part = manual.pkg.read_partial(entry).map(|b| b.len()).unwrap_or(0);
            say(
                "Reading it",
                format!(
                    "Failed ({err}). {} of the {} the manual lists could be recovered.",
                    human(part as u64),
                    human(e.uncompressed)
                ),
            );
            None
        }
    };
    if media::is_picture(&e.path) {
        match media::load_entry(&manual.pkg, entry) {
            Ok(p) => {
                let (w, h) = p.size();
                let how = if p.is_vector() { "Vector (stays sharp when enlarged)" } else { "Raster" };
                say("Picture", format!("{how}, {w:.0} × {h:.0}"));
                say("Showing it", "Drawn without trouble.".into());
                let places = media::load_spots(&manual.pkg, entry).len();
                if places > 0 {
                    say("Clickable places", places.to_string());
                }
            }
            Err(why) => say("Showing it", why),
        }
    } else if package::extension(&e.path) == "pdf" {
        match bytes.map(media::Pdf::open) {
            Some(Ok(pdf)) => say("Document", format!("{} page(s)", pdf.pages.len())),
            Some(Err(why)) => say("Document", why),
            None => {}
        }
    } else if package::extension(&e.path) == "xml" {
        if let Some(b) = bytes {
            let text = crate::xml::decode(&b);
            let page = manual.doc_by_path(&package::normalize(&e.path)).is_some();
            say("Text", format!("{} characters", text.chars().count()));
            say("Page of the manual", if page { "Yes" } else { "No: other data" }.into());
        }
    }
    rows
}

/// What our own file list is choosing.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Want {
    Manual,
    /// A notes spreadsheet.
    Notes,
    /// A folder to keep NexTM's own files in, for one user or everyone.
    Workspace { all_users: bool },
}

impl Dialog {
    /// A configuration dialog starting from the choice now in force.
    pub fn configuration(app: &App, manual: PathBuf) -> Dialog {
        let selected = app.active_config(&manual).unwrap_or_default();
        Dialog::Configuration { manual, selected }
    }

    /// The window for one file: what it is called, where it is, how big, and
    /// (a moment later) whether it opens.
    pub fn properties(manual_path: &Path, manual: Arc<Manual>, entry: usize) -> Dialog {
        let mut rows = Vec::new();
        let mut path = String::new();
        if let Some(e) = manual.pkg.entries.get(entry) {
            path = format!("package:///{}", e.path.replace('\\', "/"));
            rows.push(("Name".to_string(), package::file_name(&e.path).to_string()));
            rows.push(("Type".to_string(), kind_of(&e.path)));
            rows.push(("Size".to_string(), human(e.uncompressed)));
            rows.push(("Stored in the manual as".to_string(), human(e.compressed)));
            rows.push(("Path in the manual".to_string(), path.clone()));
            rows.push(("The manual file".to_string(), manual_path.display().to_string()));
        }
        let (tx, rx) = channel();
        std::thread::spawn(move || {
            let _ = tx.send(diagnose(&manual, entry));
        });
        Dialog::Properties { rows, checking: Some(rx), path }
    }

    /// A dialog for a new note on the current page.
    pub fn new_note(app: &App) -> Option<Dialog> {
        Some(Dialog::Note { index: None, note: Box::new(app.blank_note()?) })
    }

    /// A dialog to edit note number `index`.
    pub fn edit_note(app: &App, index: usize) -> Option<Dialog> {
        let note = Box::new(app.store.notes.get(index)?.clone());
        Some(Dialog::Note { index: Some(index), note })
    }
}

/// Where our own file list starts.
#[cfg(not(windows))]
fn home() -> PathBuf {
    if cfg!(target_os = "android") {
        let first = ["/storage/emulated/0/Download", "/storage/emulated/0", "/sdcard"];
        first
            .iter()
            .map(PathBuf::from)
            .find(|p| p.is_dir())
            .unwrap_or_else(|| PathBuf::from("/storage/emulated/0"))
    } else {
        std::env::var_os("HOME").map(PathBuf::from).unwrap_or_else(|| "/".into())
    }
}

/// A file list that starts in `folder`.
#[cfg(not(windows))]
fn picker(folder: PathBuf, want: Want) -> Dialog {
    Dialog::PickFile { folder, want, show_all: false, access: storage_access(), checked: 0.0 }
}

/// Does the system let us read the device's files? (Always, except on Android.)
fn storage_access() -> bool {
    #[cfg(target_os = "android")]
    {
        crate::android::has_all_files_access()
    }
    #[cfg(not(target_os = "android"))]
    {
        true
    }
}

/// Open the system page where the person allows reading the device's files.
fn ask_storage_access() {
    #[cfg(target_os = "android")]
    crate::android::open_all_files_settings();
}

/// Places worth jumping to in the file list: the device's own storage, its
/// download and document folders, and any memory card or USB drive.
fn places() -> Vec<(String, PathBuf)> {
    let mut out: Vec<(String, PathBuf)> = Vec::new();
    let mut add = |name: String, path: PathBuf| {
        if path.is_dir() && !out.iter().any(|(_, p)| *p == path) {
            out.push((name, path));
        }
    };
    if cfg!(target_os = "android") {
        let root = PathBuf::from("/storage/emulated/0");
        add("Internal storage".into(), root.clone());
        add("Downloads".into(), root.join("Download"));
        add("Documents".into(), root.join("Documents"));
        if let Ok(list) = std::fs::read_dir("/storage") {
            let mut cards: Vec<PathBuf> = list
                .flatten()
                .map(|e| e.path())
                .filter(|p| {
                    let name = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
                    !matches!(name, "emulated" | "self") && p.is_dir()
                })
                .collect();
            cards.sort();
            for (i, card) in cards.into_iter().enumerate() {
                add(format!("Memory card {}", i + 1), card);
            }
        }
    } else if let Some(home) = std::env::var_os("HOME").map(PathBuf::from) {
        add("Home".into(), home.clone());
        add("Downloads".into(), home.join("Downloads"));
        add("Documents".into(), home.join("Documents"));
    }
    out
}

/// Ask for a notes spreadsheet and bring its notes in.
pub fn pick_notes(app: &mut App) {
    #[cfg(windows)]
    {
        let file = rfd::FileDialog::new()
            .set_title("Select IADS notes Excel file")
            .add_filter("Excel files", &["xlsx"])
            .pick_file();
        if let Some(f) = file {
            app.import_notes(&f);
        }
    }
    #[cfg(not(windows))]
    {
        app.dialog = Some(picker(home(), Want::Notes));
    }
}

/// Ask where NexTM should keep notes, history and search indexes.
pub fn pick_workspace(app: &mut App, all_users: bool) {
    #[cfg(windows)]
    {
        let folder = rfd::FileDialog::new()
            .set_title("Choose the NexTM workspace folder")
            .set_directory(&app.data_dir)
            .pick_folder();
        if let Some(f) = folder {
            use_workspace(app, &f, all_users);
        }
    }
    #[cfg(not(windows))]
    {
        let want = Want::Workspace { all_users };
        app.dialog = Some(picker(home(), want));
    }
}

/// Keeps NexTM's data in a folder chosen by the person, remembering the choice in a pointer file.
fn use_workspace(app: &mut App, folder: &Path, all_users: bool) {
    // What every user of the computer follows must be on this computer.
    if crate::store::pointer_target(&folder.to_string_lossy(), all_users).is_none() {
        app.message("A workspace for all users must be a folder on this computer, not one on a network.");
        return;
    }
    let pointer = crate::store::pointer_file(all_users);
    let written = pointer
        .parent()
        .map_or(Ok(()), std::fs::create_dir_all)
        .and_then(|()| std::fs::write(&pointer, folder.to_string_lossy().as_bytes()));
    match written {
        Ok(()) => {
            app.data_dir = folder.to_path_buf();
            if folder.join("state.json").exists() {
                app.store = crate::store::Store::load(folder);
                app.store.name_old_notes();
            }
            app.dirty = true;
            app.message(format!("NexTM now keeps its files in {}", folder.display()));
        }
        Err(e) => app.message(format!("Could not set the workspace: {e}")),
    }
}

/// Ask for a manual file.
pub fn pick_manual(app: &mut App, ctx: &egui::Context) {
    #[cfg(windows)]
    {
        let files = rfd::FileDialog::new()
            .set_title("Add technical manuals")
            .add_filter("IADS manuals", &["iads"])
            .add_filter("All files", &["*"])
            .pick_files()
            .unwrap_or_default();
        let mut first = None;
        for f in &files {
            let added = app.add_manual(f);
            first = first.or(added);
        }
        if let (Some(p), 1) = (first, files.len()) {
            app.open_manual(ctx, &p);
        }
    }
    #[cfg(not(windows))]
    {
        let _ = ctx;
        app.dialog = Some(picker(home(), Want::Manual));
    }
}

/// Draws the configuration choices: radio buttons for single groups, check boxes for the rest,
/// with the choices under a chosen one shown beneath it.
fn config_groups(ui: &mut egui::Ui, groups: &[ConfigGroup], selected: &mut HashSet<String>, id: usize) {
    for (gi, g) in groups.iter().enumerate() {
        ui.add_space(4.0);
        ui.label(egui::RichText::new(&g.name).strong());
        // Applying fills a group left unanswered with all of its choices. Opened
        // again, such a group shows no radio chosen, so it can be answered afresh.
        let held = |c: &crate::dataset::Config, selected: &HashSet<String>| {
            let mut t: Vec<String> = c.applic.split_whitespace().map(str::to_string).collect();
            t.extend(branch_token(g, c));
            !t.is_empty() && t.iter().all(|t| selected.contains(t))
        };
        let unanswered = g.single && g.items.len() > 1 && g.items.iter().all(|c| held(c, selected));
        for (ci, c) in g.items.iter().enumerate() {
            let branch = branch_token(g, c);
            let mut tokens: Vec<&str> = c.applic.split_whitespace().collect();
            tokens.extend(branch.as_deref());
            let on = !tokens.is_empty() && tokens.iter().all(|t| selected.contains(*t)) && !unanswered;
            let clicked = ui
                .push_id((id, gi, ci), |ui| {
                    if g.single {
                        ui.radio(on, &c.label).clicked()
                    } else {
                        let mut v = on;
                        ui.checkbox(&mut v, &c.label).clicked()
                    }
                })
                .inner;
            if clicked {
                click_choice(g, c, on, selected);
            }
            if !c.groups.is_empty() && tokens.iter().any(|t| selected.contains(*t)) {
                ui.indent((id, gi, ci, "sub"), |ui| {
                    config_groups(ui, &c.groups, selected, id * 31 + ci + 1)
                });
            }
        }
    }
}

/// What a click on choice `c` of group `g` does; `on` is whether it was chosen.
/// In a one-of-several group the others go first. A choice that is already on is
/// taken off again, a radio button included: otherwise such a group could never
/// go back to "no answer".
fn click_choice(g: &ConfigGroup, c: &crate::dataset::Config, on: bool, selected: &mut HashSet<String>) {
    if g.single {
        for other in &g.items {
            remove(g, other, selected);
        }
    }
    if on {
        remove(g, c, selected);
    } else {
        selected.extend(c.applic.split_whitespace().map(str::to_string));
        selected.extend(branch_token(g, c));
    }
}

/// A group left unanswered means "any of these", so its text stays visible.
fn complete(groups: &[ConfigGroup], selected: &mut HashSet<String>) {
    let tokens_of = |g: &ConfigGroup, c: &crate::dataset::Config| -> Vec<String> {
        let mut t: Vec<String> = c.applic.split_whitespace().map(str::to_string).collect();
        t.extend(branch_token(g, c));
        t
    };
    let chosen = |g: &ConfigGroup, c: &crate::dataset::Config, set: &HashSet<String>| {
        let t = tokens_of(g, c);
        !t.is_empty() && t.iter().all(|t| set.contains(t))
    };
    for g in groups {
        if !g.items.iter().any(|c| chosen(g, c, selected)) {
            for c in &g.items {
                selected.extend(tokens_of(g, c));
            }
        }
        for c in &g.items {
            if chosen(g, c, selected) {
                complete(&c.groups, selected);
            }
        }
    }
}

/// A choice that only opens further choices (such as the vehicle platform,
/// which holds the models under it) has no applicability of its own, so it is
/// remembered under a name of its own. No page ever carries such a name.
fn branch_token(g: &ConfigGroup, c: &crate::dataset::Config) -> Option<String> {
    (c.applic.trim().is_empty() && !c.groups.is_empty())
        .then(|| format!("@{}/{}", g.name, c.label))
}

/// Forgets a choice and everything under it.
fn remove(g: &ConfigGroup, c: &crate::dataset::Config, selected: &mut HashSet<String>) {
    for t in c.applic.split_whitespace() {
        selected.remove(t);
    }
    if let Some(t) = branch_token(g, c) {
        selected.remove(&t);
    }
    for sub_group in &c.groups {
        for sub in &sub_group.items {
            remove(sub_group, sub, selected);
        }
    }
}

/// Draws the open dialog (if any) in a modal, and carries out what its buttons ask.
pub fn show(app: &mut App, ctx: &egui::Context) {
    let Some(mut dialog) = app.dialog.take() else { return };
    let mut keep = true;
    // Set by the Help box's button: swap this dialog for the full manual.
    let mut open_manual = false;
    // Set by the lists of figures and tables: the page and the element to go to.
    let mut go_to: Option<(PathBuf, String, String)> = None;
    let screen = ctx.content_rect().size();
    let width = |w: f32| w.min(screen.x - 60.0);
    // The touch layout does not shrink the window for the keyboard. A box with
    // something to type in goes to the top of the window while it is up.
    let id = egui::Id::unique("dialog");
    let mut modal = egui::Modal::new(id);
    if app.touch.keyboard > 0.0 {
        modal = modal.area(
            egui::Modal::default_area(id).anchor(egui::Align2::CENTER_TOP, vec2(0.0, 12.0)),
        );
    }
    let modal = modal.show(ctx, |ui| match &mut dialog {
        Dialog::Help => {
            ui.set_width(width(560.0));
            ui.heading("How to use this reader");
            ui.add_space(8.0);
            let rows = [
                ("Open a manual", "File → Open, or drop a .iads file onto the window."),
                ("Search", "Type in the box at the top right. Results appear as you type."),
                ("Narrow a search", "Pick a work package type, a section, or open More filters."),
                ("Search one section", "Right-click it in the table of contents."),
                ("Quotes", "\"fire control panel\" finds those words together."),
                ("Short words", "Words under 4 letters match whole words only."),
                ("Drawings", "Use + and −, scroll to zoom, drag a box to zoom in, double-click to fit."),
                ("Divider", "The buttons between drawing and text hide a side, stack them or swap them."),
                ("Notes", "The share button above the notes imports and exports Excel files."),
                ("Open in a new tab", "Ctrl-click or middle-click a link."),
                ("Pictures and links", "A click shows a figure in the pane beside the text. Right-click a link or picture to open it in its own window or a new tab, or to see its properties."),
                ("Other files", "The folder button in the table of contents lists PDFs, videos and graphics."),
                ("Touch or Desktop", "View → Interface switches between the large-button Touch layout and this one."),
            ];
            let keyboard = [
                ("Move around", "Tab and Shift+Tab go from one thing to the next, Enter opens it, Esc steps back. F6 goes to the next part of the window."),
                ("Scroll", "Arrow keys, Page Up and Page Down, Space and Shift+Space, Home and End."),
                ("Contents", "Up and Down choose, Right opens, Left closes, Enter shows the page, Ctrl+Enter opens it in a new tab, Shift+F10 searches the section."),
                ("Drawings", "+ and − zoom, 0 fits, R turns, arrows move, Page Up and Page Down change sheet."),
                ("Pages", "Alt+← back, Alt+→ forward, Alt+↑ previous page, Alt+↓ next page."),
                ("Panels", "Ctrl+Shift+T contents, H history, N notes, F search. F10 or Alt+F, E, V, H for the menus."),
                ("Tabs", "Ctrl+T new, Ctrl+W close, Ctrl+Tab and Ctrl+Shift+Tab to switch."),
                ("Find", "Ctrl+F on this page, F3 next match, Shift+F3 previous."),
                ("Size", "Ctrl + and Ctrl − change the text size, Ctrl+0 resets it. F11 full screen."),
            ];
            egui::ScrollArea::vertical().max_height(screen.y * 0.6).show(ui, |ui| {
                let line = |ui: &mut egui::Ui, what: &str, how: &str| {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(egui::RichText::new(format!("{what}:")).strong());
                        ui.label(how);
                    });
                };
                for (what, how) in rows {
                    line(ui, what, how);
                }
                ui.add_space(8.0);
                ui.label(egui::RichText::new("Keyboard").strong().size(17.0));
                for (what, how) in keyboard {
                    line(ui, what, how);
                }
                keys::scroll(ui, Pane::Dialog);
            });
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                if ui.button("Open the full user manual").clicked() {
                    open_manual = true;
                }
                if ui.button("Close").clicked() {
                    keep = false;
                }
            });
        }
        Dialog::Manual { jump } => {
            // A chapter list at the left, the text at the right.
            let total = width(940.0);
            ui.set_width(total);
            ui.set_height((screen.y * 0.78).max(300.0));
            let pieces = super::manual_view::pieces();
            ui.horizontal_top(|ui| {
                ui.vertical(|ui| {
                    ui.set_width(210.0);
                    ui.label(egui::RichText::new("Chapters").strong());
                    egui::ScrollArea::vertical().id_salt("manual-chapters").max_height(screen.y * 0.78 - 70.0).show(ui, |ui| {
                        for (n, title) in super::manual_view::chapters(pieces).into_iter().enumerate() {
                            let r = ui.add(egui::Button::new(title).wrap().min_size(vec2(200.0, 0.0)));
                            if r.clicked() {
                                *jump = Some(n);
                            }
                        }
                    });
                    ui.add_space(8.0);
                    if ui.button("Close").clicked() {
                        keep = false;
                    }
                });
                ui.separator();
                ui.vertical(|ui| {
                    ui.set_width(total - 240.0);
                    egui::ScrollArea::vertical().id_salt("manual-text").max_height(screen.y * 0.78).show(ui, |ui| {
                        ui.set_width(total - 260.0);
                        super::manual_view::show(ui, pieces, jump);
                        keys::scroll(ui, Pane::Dialog);
                    });
                });
            });
        }
        Dialog::Configuration { manual, selected } => {
            ui.set_width(width(480.0));
            ui.heading("Active configuration");
            ui.label("Choose your equipment. Text that does not apply to it is hidden.");
            let groups = app
                .manuals
                .get(manual)
                .map(|m| m.dataset.configs.clone())
                .unwrap_or_default();
            egui::ScrollArea::vertical().max_height(screen.y * 0.55).show(ui, |ui| {
                config_groups(ui, &groups, selected, 1);
                keys::scroll(ui, Pane::Dialog);
            });
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                // Takes every choice off, radio buttons too, keeping the box open.
                if ui.button("Clear choices").clicked() {
                    selected.clear();
                }
                let all = ui.button("Show All").clicked();
                if all {
                    selected.clear();
                }
                if ui.button("Apply").clicked() || all {
                    if !selected.is_empty() {
                        complete(&groups, selected);
                    }
                    let mut list: Vec<String> = selected.iter().cloned().collect();
                    list.sort();
                    app.store
                        .configurations
                        .insert(manual.to_string_lossy().to_string(), list);
                    app.dirty = true;
                    app.refresh_pages(manual);
                    keep = false;
                }
                if ui.button("Cancel").clicked() {
                    keep = false;
                }
            });
        }
        Dialog::Note { index, note } => {
            ui.set_width(width(460.0));
            ui.heading(if index.is_some() { "Edit note" } else { "Add a note" });
            ui.label(&note.title);
            ui.add_space(6.0);
            // Categories are the reader's own words; used ones are offered again.
            let mut used: Vec<&str> = app
                .store
                .notes
                .iter()
                .map(|n| n.category.as_str())
                .filter(|c| !c.is_empty())
                .collect();
            used.sort_unstable();
            used.dedup();
            ui.horizontal_wrapped(|ui| {
                ui.label("Category:");
                ui.add(
                    egui::TextEdit::singleline(&mut note.category)
                        .hint_text("optional")
                        .desired_width(180.0),
                );
                for c in used {
                    if ui.selectable_label(note.category == c, c).clicked() {
                        note.category = c.to_string();
                    }
                }
            });
            ui.add(
                egui::TextEdit::multiline(&mut note.text)
                    .desired_rows(5)
                    .desired_width(f32::INFINITY),
            );
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if ui.add_enabled(!note.text.trim().is_empty(), egui::Button::new("Save")).clicked() {
                    let mut note = (**note).clone();
                    note.category = note.category.trim().to_string();
                    note.text = note.text.trim().to_string();
                    match index {
                        Some(i) if *i < app.store.notes.len() => app.store.notes[*i] = note,
                        _ => {
                            app.store.notes.push(note);
                            app.notes.selected = Some(app.store.notes.len() - 1);
                            app.store.notes_tray_closed = false;
                        }
                    }
                    app.dirty = true;
                    keep = false;
                }
                if ui.button("Cancel").clicked() {
                    keep = false;
                }
            });
        }
        Dialog::Settings => {
            ui.set_width(width(460.0));
            ui.heading("User Settings");
            ui.add_space(8.0);
            egui::Grid::new("settings").num_columns(2).spacing(vec2(14.0, 8.0)).show(ui, |ui| {
                ui.label("Name on your notes");
                app.dirty |= ui.text_edit_singleline(&mut app.store.author).changed();
                ui.end_row();
                ui.label("Keep history for");
                let before = app.store.history_days;
                egui::ComboBox::from_id_salt("settings_days")
                    .selected_text(format!("{before} days"))
                    .show_ui(ui, |ui| {
                        for days in [7, crate::store::HISTORY_DAYS, 90, 365] {
                            ui.selectable_value(&mut app.store.history_days, days, format!("{days} days"));
                        }
                    });
                if app.store.history_days != before {
                    app.store.trim_history();
                    app.dirty = true;
                }
                ui.end_row();
                for (label, value, sizes) in [
                    ("Document Font Size", &mut app.store.text_scale, TEXT_SIZES),
                    ("Application Font Size", &mut app.store.app_scale, APP_SIZES),
                ] {
                    ui.label(label);
                    let at = sizes.iter().position(|s| s == value).unwrap_or(2);
                    egui::ComboBox::from_id_salt(label)
                        .selected_text(SIZE_NAMES[at])
                        .show_ui(ui, |ui| {
                            for (name, size) in SIZE_NAMES.into_iter().zip(sizes) {
                                app.dirty |= ui.selectable_value(value, size, name).changed();
                            }
                        });
                    ui.end_row();
                }
                ui.label("Display in-line figures");
                app.dirty |= ui.checkbox(&mut app.store.figures_inline, "").changed();
                ui.end_row();
                ui.label("Links as in the original");
                app.dirty |= ui
                    .checkbox(&mut app.store.original_links, "")
                    .on_hover_text("Blue and not underlined, with no colour for links already followed")
                    .changed();
                ui.end_row();
                ui.label("Interface");
                let mut desktop = !app.is_touch();
                ui.horizontal(|ui| {
                    ui.radio_value(&mut desktop, false, "Touch");
                    ui.radio_value(&mut desktop, true, "Desktop");
                });
                if desktop == app.is_touch() {
                    super::touch::set_interface(app, ctx, desktop);
                }
                ui.end_row();
            });
            ui.add_space(10.0);
            if ui.button("Close").clicked() {
                keep = false;
            }
        }
        Dialog::PrintOptions => {
            ui.set_width(width(360.0));
            ui.heading("Print Options");
            ui.add_space(8.0);
            let PrintOptions { paper, landscape } = &mut app.store.print;
            ui.label("Paper size");
            for (i, size) in PAPER_SIZES.into_iter().enumerate() {
                let on = paper == size || (paper.is_empty() && i == 0);
                let label = if i == 0 { format!("{size} (Default)") } else { size.to_string() };
                if ui.radio(on, label).clicked() {
                    *paper = size.to_string();
                    app.dirty = true;
                }
            }
            ui.add_space(6.0);
            ui.label("Orientation");
            ui.horizontal(|ui| {
                app.dirty |= ui.radio_value(landscape, false, "Portrait").changed();
                app.dirty |= ui.radio_value(landscape, true, "Landscape").changed();
            });
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                if ui.add_enabled(app.can_print(), egui::Button::new("Print")).clicked() {
                    app.print_page();
                    keep = false;
                }
                if ui.button("Close").clicked() {
                    keep = false;
                }
            });
        }
        Dialog::Cart => {
            ui.set_width(width(840.0));
            app.cart_popup(ui);
            ui.add_space(8.0);
            if ui.button("Close").clicked() {
                keep = false;
            }
        }
        Dialog::About => {
            ui.set_width(width(420.0));
            ui.heading(format!("NexTM {}", env!("CARGO_PKG_VERSION")));
            ui.add_space(6.0);
            ui.label("A reader for technical manuals in .iads packages.");
            ui.label("Your manuals are only read. Nothing is sent anywhere.");
            ui.add_space(8.0);
            ui.label("Copyright © 2026 Nathan Fenton.");
            ui.label("The program is released under the MIT License (Help, License).");
            ui.add_space(8.0);
            ui.label(NAME_AND_ICON);
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                if ui.button("License").clicked() {
                    app.dialog = Some(Dialog::License);
                }
                if ui.button("Close").clicked() {
                    keep = false;
                }
            });
        }
        Dialog::SelectText { text } => {
            ui.set_width(width(560.0));
            ui.heading("Select text");
            ui.add_space(6.0);
            ui.label("Drag across the words you want, then press Copy selection. Copy all takes the whole paragraph.");
            ui.add_space(6.0);
            egui::ScrollArea::vertical().max_height(screen.y * 0.4).show(ui, |ui| {
                // A box that cannot be typed in, but whose words can be chosen.
                let mut shown: &str = text.as_str();
                let out = egui::TextEdit::multiline(&mut shown)
                    .desired_width(f32::INFINITY)
                    .desired_rows(4)
                    .show(ui);
                let chosen = out.cursor_range.and_then(|r| {
                    let (a, b) = (r.primary.index.0.min(r.secondary.index.0), r.primary.index.0.max(r.secondary.index.0));
                    (a != b).then(|| text.chars().skip(a).take(b - a).collect::<String>())
                });
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if ui.add_enabled(chosen.is_some(), egui::Button::new("Copy selection")).clicked() {
                        if let Some(c) = chosen {
                            ui.ctx().copy_text(c);
                        }
                    }
                    if ui.button("Copy all").clicked() {
                        ui.ctx().copy_text(text.clone());
                    }
                    if ui.button("Close").clicked() {
                        keep = false;
                    }
                });
            });
        }
        Dialog::License => {
            ui.set_width(width(560.0));
            ui.heading("License");
            ui.add_space(6.0);
            ui.label("NexTM is free software under the MIT License. You may use, copy, change and share it on the terms below.");
            ui.add_space(6.0);
            egui::ScrollArea::vertical().max_height(screen.y * 0.4).show(ui, |ui| {
                ui.label(MIT_LICENSE);
            });
            ui.add_space(8.0);
            ui.label(NAME_AND_ICON);
            ui.add_space(4.0);
            ui.label("The Rust libraries NexTM is built with keep their own licences (listed in the project's Cargo.lock). Manuals you open are never part of the program and keep their own distribution rules.");
            ui.add_space(10.0);
            if ui.button("Close").clicked() {
                keep = false;
            }
        }
        Dialog::ReleaseNotes => {
            ui.set_width(width(520.0));
            ui.heading("Release Notes");
            ui.add_space(6.0);
            // The list keeps growing with every version: it scrolls inside the box, and the
            // Close button stays in view below it.
            egui::ScrollArea::vertical()
                .max_height((screen.y * 0.6).max(160.0))
                .scroll_source(theme::scroll_source())
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
            for (version, changes) in [
                (
                    "1.3.2",
                    &[
                        "Change bars: a black bar beside each paragraph, table or step that the manual's current change added or altered. Rest the pointer on it (or press and hold) to read the change number and its comment. Earlier changes show no bar. Printed pages carry the same bars and \"Change n\" at the foot.",
                        "Printed pages now show the work package number, the date and time of printing, \"Printed copy: destroy after use\", and an \"End of work package\" line after the last block.",
                        "File → Print Screen makes a one-sheet PDF of what the window shows, with the control marking. On a touch screen it is on the \"...\" sheet.",
                        "View → Restore Initial View puts the panels, their widths, the drawing pane and its zoom back as they start, and keeps your page and tabs. On a touch screen it is on the \"...\" sheet.",
                        "Lists of figures and tables: a Figures and tables button in the contents panel (and View → Lists of Figures and Tables) lists every numbered figure or table of the manual. Each entry opens where it is.",
                        "Abbreviations and defined terms: rest the pointer on one (or press and hold) to read what it stands for. A click still goes to the glossary entry.",
                        "Long tables keep their header rows at the top of the window while you scroll through them.",
                        "Links are underlined, and turn purple once you have followed them. Edit → User Settings, Links as in the original, brings back the old look.",
                        "Controls that are only a picture, such as the close button on a tab, Back and the notes close button, now say what they do when hovered or held.",
                        "Android: the screen now turns with the device, in every direction, unless rotation is locked in Android's quick settings. It was fixed sideways before.",
                        "Touch, held upright: the drawing sits above the text instead of beside it. The notes drawer stays at the side.",
                        "Touch: the notes tab no longer has a bar of its own down the page edge, so the page keeps its whole width. The notes drawer is only as tall as its notes and the Add note button need, and lies over the text.",
                        "Touch: a drawing opened in its own window is sized to the picture, stays on the screen with room around it, and its edges and corners are wide enough to drag with a finger.",
                        "NexTM follows the 40051E viewer functionality and display rules for the items above, with two exceptions: it has no deficiency or improvement reporting, and no automated logistics (parts requisitions, fault status reporting, supply links). The parts cart and Excel export work as before. NexTM is not an authorised or compliant viewer; IADS remains the only authorised Army viewer. Content the manual marks as deleted is not hidden or flagged yet.",
                    ][..],
                ),
                (
                    "1.3.1",
                    &[
                        "Help and the User Manual now match the program: the Touch or Desktop switch, Release Notes, where Linux keeps its data, and what has been tried on Android and Linux.",
                        "The Help box has a line on switching between Touch and Desktop.",
                    ][..],
                ),
                (
                    "1.3",
                    &[
                        "Release Notes now scrolls inside its box, so a long list no longer runs off the page.",
                        "The contents panel's Previous, Next and Collapse all buttons are smaller and fit one line.",
                        "The Touch interface can now be chosen on every version, not only Android: View → Interface, or User Settings. A computer still starts on Desktop.",
                        "Touch: a finger dragged over the page now scrolls it wherever it lands. Before, a drag that began on a line of text did nothing, and the first drag after starting did nothing anywhere.",
                    ][..],
                ),
                (
                    "1.2.2",
                    &[
                        "Touch: fixed the page text not being drawn in 1.2.1. A new check now looks at what is really painted on screen, in both layouts.",
                    ][..],
                ),
                (
                    "1.2.1",
                    &[
                        "Touch: dragging a finger over page text no longer selects it.",
                        "Touch: the hold menu also offers Find the word on this page and Add a note to this page, beside the copy and search choices and the choices a link or picture always had.",
                    ][..],
                ),
                (
                    "1.2",
                    &[
                        "Touch: holding a finger on page text opens a menu that works on the word under it (copy it, copy the paragraph, select text, search for it) as well as the usual choices. Words are no longer lit by a touch.",
                        "Touch: a yellow tab at the edge of the page pulls out a drawer with the page's notes and an Add note button.",
                        "References that showed \"[Unresolved Link]\" but worked when tapped now read as the heading, step, item or task they lead to.",
                    ][..],
                ),
                (
                    "1.1",
                    &[
                        "Android: a Touch interface, the default there: a top bar, a bottom bar, a drawer, a page of tabs with pictures, a sheet of page actions and a settings page.",
                        "Choose Touch or Desktop under Settings, Interface, with nothing lost when you switch.",
                        "A figure takes the left half of the screen and can be expanded to the whole page.",
                        "Find on page along the bottom, above the keyboard.",
                        "Android is held sideways for now.",
                        "NexTM is released under the MIT License. See Help, License and About for who holds the rights and what the name and icon are.",
                        "In the contents list on a touch screen, drag a long heading sideways to read the rest of it.",
                        "Lists show a shade under the finger, and holding a press to open a menu gives a short tick.",
                        "Symbols that manuals write as names, such as an asterisk, percent sign, triangle bullets and block marks, now draw correctly, as does text that was escaped twice.",
                        "Security hardening of the files NexTM reads and writes.",
                    ][..],
                ),
                (
                    "1.0",
                    &[
                        "Troubleshooting walks through a manual's fault trees and the maintenance allocation chart is set out as a table.",
                        "Warnings and cautions that use shared text now read correctly.",
                        "Android: a file list of our own, a spacer under the status bar, and a prompt for access to files.",
                        "A built-in user manual (Help, User Manual).",
                    ][..],
                ),
                (
                    "0.2",
                    &[
                        "The program is now called NexTM.",
                        "Notes import and export as Excel files.",
                        "A link within a page lights up the line it goes to.",
                        "Figures can be shown in the text, beside it, or in their own window.",
                        "Menus rearranged to match the reader you know.",
                    ][..],
                ),
                ("0.1", &["First version."][..]),
            ] {
                ui.label(egui::RichText::new(format!("Version {version}")).strong());
                for c in changes {
                    ui.label(format!("• {c}"));
                }
                ui.add_space(6.0);
            }
                    keys::scroll(ui, Pane::Dialog);
                });
            ui.add_space(6.0);
            if ui.button("Close").clicked() {
                keep = false;
            }
        }
        Dialog::Properties { rows, checking, path } => {
            ui.set_width(width(560.0));
            ui.heading("Properties");
            ui.add_space(8.0);
            if let Some(rx) = checking {
                match rx.try_recv() {
                    Ok(more) => {
                        rows.extend(more);
                        *checking = None;
                    }
                    Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                        rows.push(("Check".into(), "The check did not finish.".into()));
                        *checking = None;
                    }
                    Err(_) => ctx.request_repaint_after(std::time::Duration::from_millis(60)),
                }
            }
            egui::Grid::new("properties").num_columns(2).spacing([14.0, 6.0]).show(ui, |ui| {
                for (what, value) in rows.iter() {
                    ui.label(egui::RichText::new(what.as_str()).strong());
                    ui.add(egui::Label::new(value.as_str()).selectable(true).wrap());
                    ui.end_row();
                }
                if checking.is_some() {
                    ui.label(egui::RichText::new("Checking it").strong());
                    ui.label("Opening the file to see whether it can be shown…");
                    ui.end_row();
                }
            });
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                if ui.button("Copy path").clicked() {
                    ctx.copy_text(path.clone());
                }
                if ui.button("Close").clicked() {
                    keep = false;
                }
            });
        }
        Dialog::Notice { title, text } => {
            ui.set_width(width(460.0));
            ui.heading(title.as_str());
            ui.add_space(8.0);
            ui.label(text.as_str());
            ui.add_space(10.0);
            if ui.button("OK").clicked() {
                keep = false;
            }
        }
        Dialog::RemoveManual(path) => {
            ui.set_width(width(420.0));
            ui.heading("Remove from the list?");
            ui.label("The manual file itself is not deleted.");
            ui.label(egui::RichText::new(path.display().to_string()).color(Color32::GRAY));
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                if ui.button("Remove").clicked() {
                    app.store.library.retain(|m| &m.path != path);
                    app.dirty = true;
                    keep = false;
                }
                if ui.button("Cancel").clicked() {
                    keep = false;
                }
            });
        }
        Dialog::RemoveNote(i) => {
            ui.set_width(width(360.0));
            ui.heading("Remove this note?");
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                if ui.button("Remove").clicked() {
                    if *i < app.store.notes.len() {
                        app.store.notes.remove(*i);
                        app.notes.selected = None;
                        app.dirty = true;
                    }
                    keep = false;
                }
                if ui.button("Cancel").clicked() {
                    keep = false;
                }
            });
        }
        Dialog::ClearHistory => {
            ui.set_width(width(360.0));
            ui.heading("Clear the history?");
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                if ui.button("Clear History").clicked() {
                    app.store.history.clear();
                    app.dirty = true;
                    keep = false;
                }
                if ui.button("Cancel").clicked() {
                    keep = false;
                }
            });
        }
        Dialog::Lists { tables } => {
            ui.set_width(width(560.0));
            ui.heading("Figures and tables");
            ui.add_space(4.0);
            let row = if theme::touch() { 46.0 } else { 24.0 };
            ui.horizontal(|ui| {
                ui.selectable_value(tables, false, "List of figures");
                ui.selectable_value(tables, true, "List of tables");
            });
            ui.add_space(4.0);
            match app.current_manual() {
                None => {
                    ui.label("Open a manual to see its lists.");
                }
                Some((path, manual)) => {
                    let list = list_entries(&manual, *tables);
                    if list.is_empty() {
                        ui.label(if *tables {
                            "This manual has no numbered tables."
                        } else {
                            "This manual has no numbered figures."
                        });
                    }
                    egui::ScrollArea::vertical().max_height(screen.y * 0.6).show_rows(
                        ui,
                        row,
                        list.len(),
                        |ui, range| {
                            for (label, doc, id) in &list[range] {
                                let resp = ui.add_sized(
                                    [ui.available_width(), row],
                                    egui::Button::new(label).wrap().frame(false),
                                );
                                if resp.clicked() {
                                    let at = manual.index.docs[*doc as usize].path.clone();
                                    go_to = Some((path.clone(), at, id.clone()));
                                }
                            }
                            keys::scroll(ui, Pane::Dialog);
                        },
                    );
                }
            }
            ui.add_space(8.0);
            if ui.button("Close").clicked() {
                keep = false;
            }
        }
        Dialog::PickFile { folder, want, show_all, access, checked } => {
            let want = *want;
            let touch = cfg!(target_os = "android");
            let row = if touch { 46.0 } else { 24.0 };
            ui.set_width(width(640.0));
            ui.heading(match want {
                Want::Manual => "Choose a manual",
                Want::Notes => "Select IADS notes Excel file",
                Want::Workspace { .. } => "Choose the NexTM workspace folder",
            });
            // Until Android allows it, folders read as empty: say so, and offer
            // the system page where the person allows it. Looked at again
            // every moment or two, so coming back from that page is enough.
            let now = ui.input(|i| i.time);
            if !*access && now - *checked > 1.0 {
                *access = storage_access();
                *checked = now;
            }
            if !*access {
                ui.add_space(4.0);
                ui.colored_label(
                    egui::Color32::from_rgb(170, 60, 0),
                    "Android is not yet letting NexTM see the files on this device.",
                );
                ui.horizontal_wrapped(|ui| {
                    if ui.add_sized([220.0, row], egui::Button::new("Allow access to files")).clicked() {
                        ask_storage_access();
                    }
                    if ui.add_sized([120.0, row], egui::Button::new("Check again")).clicked() {
                        *access = storage_access();
                    }
                });
                ui.ctx().request_repaint_after(std::time::Duration::from_secs(1));
            }
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                for (name, path) in places() {
                    if ui.add_sized([0.0, row], egui::Button::new(name)).clicked() {
                        *folder = path;
                    }
                }
            });
            ui.label(egui::RichText::new(folder.display().to_string()).weak());
            let ending = match want {
                Want::Manual if !*show_all => Some(".iads"),
                Want::Notes if !*show_all => Some(".xlsx"),
                _ => None,
            };
            let listing = std::fs::read_dir(&folder);
            let problem = listing.as_ref().err().map(|e| e.to_string());
            let mut entries: Vec<(bool, PathBuf)> = listing
                .map(|d| {
                    d.flatten()
                        .map(|e| (e.path().is_dir(), e.path()))
                        .filter(|(dir, p)| {
                            let name = p.file_name().and_then(|n| n.to_str()).unwrap_or(".");
                            !name.starts_with('.')
                                && (*dir
                                    || match want {
                                        Want::Workspace { .. } => false,
                                        _ => ending
                                            .is_none_or(|e| name.to_ascii_lowercase().ends_with(e)),
                                    })
                        })
                        .collect()
                })
                .unwrap_or_default();
            entries.sort_by_key(|(dir, p)| {
                (!dir, p.file_name().map(|n| n.to_string_lossy().to_lowercase()))
            });
            if !matches!(want, Want::Workspace { .. }) {
                ui.checkbox(show_all, "Show all files, not only manuals");
            }
            let mut next = None;
            egui::ScrollArea::vertical().max_height(screen.y * 0.5).show(ui, |ui| {
                let full = ui.available_width();
                if let Some(up) = folder.parent() {
                    if ui.add_sized([full, row], egui::Button::new("⬆  Up one folder")).clicked() {
                        next = Some(up.to_path_buf());
                    }
                }
                if let Some(why) = &problem {
                    ui.colored_label(
                        egui::Color32::from_rgb(170, 60, 0),
                        format!("This folder cannot be read ({why})."),
                    );
                } else if entries.is_empty() {
                    ui.label(if *show_all || ending.is_none() {
                        "There is nothing in this folder."
                    } else {
                        "No manuals in this folder. Tick the box above to see every file."
                    });
                }
                for (dir, p) in &entries {
                    let name = p.file_name().map(|n| n.to_string_lossy()).unwrap_or_default();
                    let label = if *dir { format!("🗀  {name}") } else { name.to_string() };
                    let button = egui::Button::new(label).wrap_mode(egui::TextWrapMode::Truncate);
                    if ui.add_sized([full, row], button).clicked() {
                        if *dir {
                            next = Some(p.clone());
                        } else if want == Want::Notes {
                            app.import_notes(p);
                            keep = false;
                        } else if let Some(path) = app.add_manual(p) {
                            app.open_manual(ui.ctx(), &path);
                            keep = false;
                        }
                    }
                }
                keys::scroll(ui, Pane::Dialog);
            });
            if let Some(n) = next {
                *folder = n;
            }
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if let Want::Workspace { all_users } = want {
                    if ui.add_sized([160.0, row], egui::Button::new("Use this folder")).clicked() {
                        use_workspace(app, folder, all_users);
                        keep = false;
                    }
                }
                if ui.add_sized([100.0, row], egui::Button::new("Cancel")).clicked() {
                    keep = false;
                }
            });
        }
    });
    if let Some((manual, doc, id)) = go_to {
        app.go(ctx, super::Place::Page { manual, doc }, super::Jump::Anchor(id));
    } else if open_manual {
        app.dialog = Some(Dialog::Manual { jump: None });
    } else if keep && !modal.should_close() && app.dialog.is_none() {
        app.dialog = Some(dialog);
    }
}

#[cfg(test)]
mod config_tests {
    use super::*;
    use crate::dataset::Config;

    fn leaf(label: &str, applic: &str) -> Config {
        Config { label: label.into(), applic: applic.into(), groups: Vec::new() }
    }

    /// The vehicle platform choices hold the models and have no tokens of their own.
    fn platforms() -> Vec<ConfigGroup> {
        let models = |name: &str, tokens: &[&str]| ConfigGroup {
            name: name.into(),
            single: true,
            items: tokens.iter().map(|t| leaf(t, t)).collect(),
        };
        let platform = |label: &str, tokens: &[&str]| Config {
            label: label.into(),
            applic: String::new(),
            groups: vec![models(label, tokens), models("Transmission", &["GENIV", "GENV"])],
        };
        vec![ConfigGroup {
            name: "Select Vehicle Platform".into(),
            single: true,
            items: vec![platform("2.5 Ton", &["A1", "A2"]), platform("5 Ton", &["B1", "B2"])],
        }]
    }

    #[test]
    fn a_chosen_radio_button_can_be_taken_off_again() {
        let group = ConfigGroup {
            name: "Sample".into(),
            single: true,
            items: vec![leaf("One", "R1"), leaf("Two", "R2")],
        };
        let mut selected: HashSet<String> = HashSet::new();
        click_choice(&group, &group.items[0], false, &mut selected);
        assert!(selected.contains("R1"));
        click_choice(&group, &group.items[1], false, &mut selected);
        assert!(selected.contains("R2") && !selected.contains("R1"), "one at a time");
        click_choice(&group, &group.items[1], true, &mut selected);
        assert!(selected.is_empty(), "clicking the chosen one clears the group");
    }

    #[test]
    fn a_choice_that_only_holds_others_can_be_picked() {
        let groups = platforms();
        let five = &groups[0].items[1];
        let token = branch_token(&groups[0], five).expect("a name of its own");
        let mut selected: HashSet<String> = HashSet::new();
        selected.insert(token.clone());
        complete(&groups, &mut selected);
        assert!(selected.contains("B1") && selected.contains("B2"));
        assert!(!selected.contains("A1"), "the other platform stays out");
        // Choosing the other platform instead drops the first one's models.
        for other in &groups[0].items {
            remove(&groups[0], other, &mut selected);
        }
        assert!(selected.is_empty());
    }
}
