//! The window: menu, toolbar, side panel, tabs, page area and status bar.

// ---- Parts of the window, each in its own file ----

/// The dialog boxes (help, configuration, notes, file lists and so on).
mod dialogs;
/// Keyboard control: which pane has the focus and what the keys do.
mod keys;
/// The library: the list of manuals shown at start-up.
mod library;
/// The user manual shown from the Help menu.
mod manual_view;
/// The File, Edit, View and Help menus.
mod menus;
/// Drawing one page of a manual.
mod page;
/// The left panels: contents, history, notes and search.
mod panels;
/// Colours, fonts and icons.
mod theme;
/// The touch layout of the Android build.
mod touch;
/// Drawings, PDFs and videos in a pane or window.
mod viewer;
#[cfg(test)]
mod clicks;

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use eframe::egui::{
    self, pos2, vec2, Align2, Color32, Rect, Sense, Stroke, TextureHandle, Ui, UiBuilder,
};

use crate::manual::{Manual, Progress, Target};
use crate::notes_file;
use crate::package;
use crate::store::{CartItem, Note, PageMark, Store};
use crate::walk::Walk;
use theme::Icon;

pub use dialogs::Dialog;

/// Something a tab can show.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Place {
    Library,
    /// A document inside a manual; an empty path means its first page.
    Page { manual: PathBuf, doc: String },
    /// The list of every file in a package.
    Files { manual: PathBuf },
    /// One file of a package: PDF, picture, video or text.
    File { manual: PathBuf, entry: usize },
}

impl Place {
    pub fn manual(&self) -> Option<&PathBuf> {
        match self {
            Place::Library => None,
            Place::Page { manual, .. } | Place::Files { manual } | Place::File { manual, .. } => {
                Some(manual)
            }
        }
    }
}

#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub enum Jump {
    #[default]
    Stay,
    Top,
    Block(u32),
    Anchor(String),
    /// A fold-out of the contents list: part of a page.
    Part {
        anchor: String,
        title: String,
    },
    /// A picture on the page, and a place on it to light up.
    Drawing { entry: usize, spot: Option<String> },
    /// A numbered callout of the figure with this id.
    Callout { figure: String, label: String },
}

pub const MISSING_LINK: &str = "That link's file is not in this manual.";

/// What following a drawing's link does, away from the page it is already on.
pub fn drawing_action(manual: &Manual, path: &Path, target: Target) -> Action {
    let manual_path = path.to_path_buf();
    let page = |doc: u32| Place::Page {
        manual: path.to_path_buf(),
        doc: manual.index.docs[doc as usize].path.clone(),
    };
    match target {
        Target::Page(doc, id) => Action::Go(page(doc), id.map(Jump::Anchor).unwrap_or(Jump::Top)),
        Target::Drawing(entry, spot) => {
            let place = match manual.doc_showing(entry) {
                Some(doc) => page(doc),
                None => Place::File { manual: manual_path, entry },
            };
            Action::Go(place, Jump::Drawing { entry, spot })
        }
        Target::File(entry) => Action::Go(Place::File { manual: manual_path, entry }, Jump::Top),
        Target::Web(url) => Action::Url(url),
    }
}

pub enum View {
    /// Not built yet (the manual may still be opening).
    Empty,
    Page(Box<page::PageState>),
    Pdf(viewer::PdfView),
    Video(viewer::VideoView),
    Picture(viewer::Viewer),
    Text { text: String },
    Files { filter: String },
    Missing(String),
}

pub struct Tab {
    /// Tells this tab from the others for as long as the program runs (the
    /// touch layout keeps a little picture of each page against it).
    pub id: u64,
    pub place: Place,
    back: Vec<Place>,
    forward: Vec<Place>,
    pub view: View,
    pub jump: Jump,
    /// Search words to highlight, and whether they form a phrase.
    pub marks: Option<(Vec<String>, bool)>,
}

impl Tab {
    fn new(place: Place) -> Tab {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        Tab {
            id: NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed),
            place,
            back: Vec::new(),
            forward: Vec::new(),
            view: View::Empty,
            jump: Jump::Top,
            marks: None,
        }
    }
}

/// Things a view asks the window to do.
pub enum Action {
    Go(Place, Jump),
    NewTab(Place, Jump),
    Url(String),
    Cart(CartItem),
    Message(String),
    /// Show one drawing in a window of its own.
    PopOut { manual: PathBuf, entry: usize, title: String, from: Option<viewer::PopFrom> },
    /// Show what is known about a file of the manual in a window.
    Properties { manual: PathBuf, entry: usize },
    /// Drawing and text side by side, or one above the other.
    ToggleStacked,
    /// Drawing and text change places.
    ToggleSwapped,
    /// Put this text on the clipboard.
    Copy(String),
    /// Search the open manual for this word.
    SearchFor(String),
    /// Show this text in a box where part of it can be chosen and copied.
    SelectText(String),
    /// Start a note on the page on screen.
    NewNote,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Panel {
    Toc,
    History,
    Notes,
    Search,
}

struct Loading {
    progress: Arc<Progress>,
    result: Receiver<Result<Manual, String>>,
}

struct Shot {
    file: PathBuf,
    frames: u32,
    /// Frames in a row with nothing still loading.
    quiet: u32,
    started: Instant,
    requested: bool,
    image: Arc<Mutex<Option<Arc<egui::ColorImage>>>>,
    /// The size to draw the picture at, in the same units as the layout.
    size: [f32; 2],
}

/// How the program was started.
#[derive(Default)]
pub struct Options {
    pub data_dir: Option<PathBuf>,
    pub open: Vec<PathBuf>,
    pub screenshot: Option<PathBuf>,
    /// Open at this document (path inside the package or "WP 0002").
    pub doc: Option<String>,
    pub search: Option<String>,
    pub panel: Option<String>,
    /// Start with "find on this page" showing these words.
    pub find: Option<String>,
    /// List the files in `open` without opening them.
    pub library_only: bool,
    /// Hold this menu open, for pictures of it.
    pub menu: Option<String>,
    /// Window size, to try out small screens.
    pub size: Option<[f32; 2]>,
    /// Draw the touch layout on a computer too (it is always so on Android
    /// unless the person chose the Desktop one).
    pub touch: bool,
    /// Start on this screen of the touch layout: home, library, tabs,
    /// settings, sheet, help.
    pub screen: Option<String>,
    /// Empty space above the menu bar, in points: on a phone the status bar
    /// (clock, battery) is drawn over the top of the window.
    pub top_inset: f32,
}

/// The least space kept above the menu bar on a phone, in points (a status bar is about 24).
pub const MIN_STATUS_BAR: f32 = 36.0;

/// The inside of the original's window in the person's pictures of it.
const PICTURE_SIZE: [f32; 2] = [1860.0, 1050.0];

pub struct App {
    pub data_dir: PathBuf,
    pub store: Store,
    pub dirty: bool,
    /// Space kept clear above the menu bar (see `Options::top_inset`).
    top_inset: f32,
    pub manuals: HashMap<PathBuf, Arc<Manual>>,
    loading: HashMap<PathBuf, Loading>,
    /// Troubleshooting answers given since the program started, by page.
    walks: HashMap<(PathBuf, u32), Arc<Mutex<Walk>>>,
    pub errors: HashMap<PathBuf, String>,
    pub tabs: Vec<Tab>,
    pub active: usize,
    pub panel: Option<Panel>,
    /// Chosen widths: the other panels, and search.
    pub panel_width: [f32; 2],
    pub search: panels::SearchState,
    pub toc: panels::TocState,
    pub notes: panels::NotesState,
    pub dialog: Option<Dialog>,
    message: Option<(String, Instant)>,
    pub thumbs: HashMap<PathBuf, Option<TextureHandle>>,
    title: String,
    shot: Option<Shot>,
    start_doc: Option<String>,
    start_find: Option<String>,
    /// Start with the page's first figure showing (for pictures of the touch layout).
    start_figure: u8,
    pub quit: bool,
    /// Drawings shown in their own windows, and a number for the next one.
    popouts: Vec<viewer::Popout>,
    popped: u64,
    /// A PDF of a page being made.
    printing: Option<Receiver<Result<PathBuf, String>>>,
    /// The picture of the window that "Print Screen" asked for, once it arrives.
    screen_shot: Arc<Mutex<Option<Arc<egui::ColorImage>>>>,
    /// The last PDF made. Tests look at it instead of starting a PDF reader.
    #[cfg(test)]
    printed: Option<PathBuf>,
    /// Spreadsheets the tests were asked to save: name and contents.
    #[cfg(test)]
    saved: Vec<(String, Vec<u8>)>,
    /// The Edit menu has page text ready for "Copy".
    copy_ready: bool,
    /// The menu and panel size in force.
    zoomed: f32,
    held_menu: Option<String>,
    /// F10: put the keyboard on the menu bar.
    focus_menu: bool,
    /// What belongs to the touch layout: its drawer, sheet and tab pictures.
    pub touch: touch::TouchState,
    /// The touch layout was asked for on a computer (`--touch`).
    force_touch: bool,
}

impl App {
    pub fn new(ctx: &egui::Context, options: Options) -> App {
        theme::install_fonts(ctx);
        theme::apply_style(ctx);
        // Ctrl +/- changes the page text size, not the whole window.
        ctx.options_mut(|o| o.zoom_with_keyboard = false);
        let data_dir = options
            .data_dir
            .clone()
            .unwrap_or_else(crate::store::default_data_dir);
        let store = Store::load(&data_dir);
        let mut app = App {
            data_dir,
            store,
            dirty: false,
            manuals: HashMap::new(),
            loading: HashMap::new(),
            walks: HashMap::new(),
            errors: HashMap::new(),
            tabs: vec![Tab::new(Place::Library)],
            active: 0,
            panel: Some(Panel::History),
            panel_width: [320.0, 400.0],
            search: Default::default(),
            toc: Default::default(),
            notes: Default::default(),
            dialog: None,
            top_inset: options.top_inset.max(0.0),
            message: None,
            thumbs: HashMap::new(),
            title: String::new(),
            shot: options.screenshot.map(|file| Shot {
                file,
                frames: 0,
                quiet: 0,
                started: Instant::now(),
                requested: false,
                image: Default::default(),
                size: options.size.unwrap_or(PICTURE_SIZE),
            }),
            start_doc: options.doc,
            start_find: options.find,
            start_figure: match options.screen.as_deref() {
                Some("figure") => 1,
                Some("figure-full") => 2,
                _ => 0,
            },
            quit: false,
            popouts: Vec::new(),
            popped: 0,
            printing: None,
            screen_shot: Arc::new(Mutex::new(None)),
            #[cfg(test)]
            printed: None,
            #[cfg(test)]
            saved: Vec::new(),
            copy_ready: false,
            zoomed: 0.0,
            held_menu: options.menu.clone(),
            focus_menu: false,
            touch: Default::default(),
            force_touch: options.touch,
        };
        // The touch layout starts with the page showing and the drawer shut.
        if app.is_touch() {
            app.panel = None;
        }
        app.apply_zoom(ctx);
        if !app.store.practice_added {
            match crate::practice::install(&app.data_dir) {
                Ok(file) => app.store.practice_added = app.add_manual(&file).is_some(),
                Err(e) => eprintln!("could not make the practice manual: {e}"),
            }
        }
        for (i, file) in options.open.iter().enumerate() {
            if let Some(path) = app.add_manual(file) {
                if options.library_only {
                    continue;
                }
                if i == 0 {
                    app.open_manual(ctx, &path);
                } else {
                    app.new_tab(ctx, Place::Page { manual: path, doc: String::new() }, Jump::Top);
                    app.active = 0;
                }
            }
        }
        app.store.name_old_notes();
        if let Some(text) = options.search {
            app.search.set_text(&text);
            app.panel = Some(Panel::Search);
        }
        match options.screen.as_deref() {
            Some("library") => app.touch.library = true,
            Some("tabs") => app.touch.tabs = true,
            Some("settings") => app.touch.settings = true,
            Some("sheet") => app.touch.sheet = true,
            Some("help") => app.touch.drawer = Some(touch::Section::Help),
            Some("notes-tray") => app.touch.notes_open = true,
            Some("release-notes") => app.dialog = Some(Dialog::ReleaseNotes),
            _ => {}
        }
        match options.panel.as_deref() {
            Some("toc") => app.panel = Some(Panel::Toc),
            Some("search") => app.panel = Some(Panel::Search),
            Some("history") => app.panel = Some(Panel::History),

            Some("notes") => app.panel = Some(Panel::Notes),
            Some("none") => app.panel = None,
            _ => {}
        }
        app
    }

    /// The layout is drawn to the original's size (the person's pictures of it
    /// were taken at 125% screen scaling), then by the chosen menu size. Phones
    /// keep the larger size for fingers.
    fn apply_zoom(&mut self, ctx: &egui::Context) {
        if self.zoomed != self.store.app_scale {
            self.zoomed = self.store.app_scale;
            let base = if cfg!(target_os = "android") { 1.0 } else { 0.8 };
            ctx.set_zoom_factor(base * self.zoomed);
        }
    }

    pub fn message(&mut self, text: impl Into<String>) {
        self.message = Some((text.into(), Instant::now()));
    }

    /// Add a package to the library and return its full path.
    pub fn add_manual(&mut self, file: &Path) -> Option<PathBuf> {
        let path = std::path::absolute(file).unwrap_or_else(|_| file.to_path_buf());
        match self.store.add_manual(&self.data_dir, &path) {
            Ok(()) => {
                self.dirty = true;
                self.thumbs.clear();
                Some(path)
            }
            Err(e) => {
                self.message(format!("{}: {e}", file.display()));
                None
            }
        }
    }

    /// Start preparing a manual in the background if it is not open yet.
    pub fn load(&mut self, ctx: &egui::Context, path: &Path) {
        if self.manuals.contains_key(path)
            || self.loading.contains_key(path)
            || self.errors.contains_key(path)
        {
            return;
        }
        let progress = Arc::new(Progress::default());
        let (tx, rx) = channel();
        let (p, file, dir, ctx) =
            (progress.clone(), path.to_path_buf(), self.data_dir.clone(), ctx.clone());
        std::thread::spawn(move || {
            let _ = tx.send(Manual::open(&file, &dir, &p));
            ctx.request_repaint();
        });
        self.loading.insert(path.to_path_buf(), Loading { progress, result: rx });
    }

    pub fn loading_state(&self, path: &Path) -> Option<Vec<crate::manual::Step>> {
        self.loading.get(path).map(|l| l.progress.steps())
    }

    fn poll_loading(&mut self) {
        let mut done = Vec::new();
        for (path, l) in &self.loading {
            match l.result.try_recv() {
                Ok(r) => done.push((path.clone(), r)),
                Err(std::sync::mpsc::TryRecvError::Disconnected) => done.push((
                    path.clone(),
                    Err("The manual could not be read.".to_string()),
                )),
                Err(_) => {}
            }
        }
        for (path, r) in done {
            self.loading.remove(&path);
            match r {
                Ok(m) => {
                    self.place_old_notes(&path, &m);
                    self.rename_history(&path, &m);
                    self.manuals.insert(path, Arc::new(m));
                    self.search.invalidate();
                    self.toc.reveal = true;
                }
                Err(e) => {
                    self.errors.insert(path, e);
                }
            }
        }
    }

    pub fn open_manual(&mut self, ctx: &egui::Context, path: &Path) {
        self.errors.remove(path);
        self.load(ctx, path);
        self.go(ctx, Place::Page { manual: path.to_path_buf(), doc: String::new() }, Jump::Top);
        if matches!(self.panel, None | Some(Panel::History)) && !self.is_touch() {
            self.panel = Some(Panel::Toc);
        }
    }

    pub fn tab(&self) -> &Tab {
        &self.tabs[self.active]
    }

    /// The manual shown by the active tab, once it is open.
    pub fn current_manual(&self) -> Option<(PathBuf, Arc<Manual>)> {
        let path = self.tab().place.manual()?;
        Some((path.clone(), self.manuals.get(path)?.clone()))
    }

    /// The manual and document number of the active page.
    pub fn current_doc(&self) -> Option<(PathBuf, Arc<Manual>, u32)> {
        let (path, manual) = self.current_manual()?;
        match &self.tab().place {
            Place::Page { doc, .. } => {
                let d = if doc.is_empty() { 0 } else { manual.doc_by_path(doc)? };
                Some((path, manual, d))
            }
            _ => None,
        }
    }

    /// Returns the window to how it starts (MIL-STD-40051E "restore initial navigation
    /// view"): the side panel and its width, the drawing pane and its zoom, the divider, and
    /// the floating drawers and sheets. The open pages, tabs, history and settings stay.
    pub fn restore_initial_view(&mut self, ctx: &egui::Context) {
        self.panel_width = [320.0, 400.0];
        self.touch.close_all();
        self.panel = if self.is_touch() {
            None
        } else if self.current_manual().is_some() {
            Some(Panel::Toc)
        } else {
            Some(Panel::History)
        };
        for tab in &mut self.tabs {
            if let View::Page(p) = &mut tab.view {
                p.restore_view();
            }
        }
        ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(false));
        self.message("The view is back as it started.");
        ctx.request_repaint();
    }

    pub fn go(&mut self, ctx: &egui::Context, place: Place, jump: Jump) {
        if let Some(m) = place.manual() {
            let m = m.clone();
            self.load(ctx, &m);
        }
        let tab = &mut self.tabs[self.active];
        if tab.place != place {
            let old = std::mem::replace(&mut tab.place, place);
            tab.back.push(old);
            tab.forward.clear();
            tab.view = View::Empty;
            tab.marks = None;
            self.toc.reveal = true;
        }
        tab.jump = jump;
    }

    pub fn new_tab(&mut self, ctx: &egui::Context, place: Place, jump: Jump) {
        if let Some(m) = place.manual() {
            let m = m.clone();
            self.load(ctx, &m);
        }
        let mut tab = Tab::new(place);
        tab.jump = jump;
        self.tabs.push(tab);
        self.active = self.tabs.len() - 1;
        self.toc.reveal = true;
    }

    fn close_tab(&mut self, i: usize) {
        self.tabs.remove(i);
        if self.tabs.is_empty() {
            self.tabs.push(Tab::new(Place::Library));
        }
        if self.active > i || self.active >= self.tabs.len() {
            self.active = self.active.saturating_sub(1);
        }
        self.toc.reveal = true;
    }

    fn step_history(&mut self, ctx: &egui::Context, forward: bool) {
        let tab = &mut self.tabs[self.active];
        let from = if forward { &mut tab.forward } else { &mut tab.back };
        let Some(place) = from.pop() else { return };
        let old = std::mem::replace(&mut tab.place, place.clone());
        if forward {
            tab.back.push(old);
        } else {
            tab.forward.push(old);
        }
        tab.view = View::Empty;
        tab.jump = Jump::Top;
        tab.marks = None;
        self.toc.reveal = true;
        if let Some(m) = place.manual() {
            self.load(ctx, &m.clone());
        }
    }

    /// The previous or next document in the table of contents.
    pub fn neighbour(&self, forward: bool) -> Option<Place> {
        let (path, manual, doc) = self.current_doc()?;
        let docs = &manual.index.docs;
        let active = self.active_config(&path);
        let mut i = doc as i64;
        loop {
            i += if forward { 1 } else { -1 };
            let d = docs.get(usize::try_from(i).ok()?)?;
            if d.toc == u32::MAX
                || manual.toc_applies(d.toc as usize, active.as_ref())
            {
                return Some(Place::Page { manual: path, doc: d.path.clone() });
            }
        }
    }

    /// Selected configuration for a manual; `None` shows everything.
    pub fn active_config(&self, manual: &Path) -> Option<HashSet<String>> {
        self.store
            .configurations
            .get(&manual.to_string_lossy().to_string())
            .filter(|v| !v.is_empty())
            .map(|v| v.iter().cloned().collect())
    }

    /// Rebuild every page of a manual (after its configuration changes).
    pub fn refresh_pages(&mut self, manual: &Path) {
        for t in &mut self.tabs {
            if t.place.manual().is_some_and(|m| m == manual) {
                t.view = View::Empty;
            }
        }
        self.search.invalidate();
    }

    /// History saved by an earlier version can name a page by its file: give
    /// those pages the names they have now.
    fn rename_history(&mut self, path: &Path, manual: &Manual) {
        for h in self.store.history.iter_mut().filter(|h| h.manual == path) {
            let Some(d) = manual.doc_by_path(&h.doc) else { continue };
            let title = manual.heading(d);
            if h.title != title {
                h.title = title;
                self.dirty = true;
            }
        }
    }

    // ---- notes ------------------------------------------------------------

    /// Give notes made by an earlier version the ids of their pages.
    fn place_old_notes(&mut self, path: &Path, manual: &Manual) {
        for n in &mut self.store.notes {
            if !n.page.as_ref().is_some_and(|p| p.manual == path) {
                continue;
            }
            let Some(page) = n.page.take() else { continue };
            n.dataset = manual.dataset.id.clone();
            n.title = page.title.clone();
            n.document = match manual.doc_by_path(&page.doc) {
                Some(d) => manual.index.docs[d as usize].docid.clone(),
                None => page.doc,
            };
            self.dirty = true;
        }
    }

    /// The notes that belong to the manual on screen.
    pub fn notes_here(&self) -> Vec<usize> {
        let Some((_, manual)) = self.current_manual() else { return Vec::new() };
        (0..self.store.notes.len())
            .filter(|&i| self.store.notes[i].dataset.eq_ignore_ascii_case(&manual.dataset.id))
            .collect()
    }

    /// The notes on the page on screen.
    pub fn notes_on_page(&self) -> Vec<usize> {
        let Some((_, manual, doc)) = self.current_doc() else { return Vec::new() };
        let mut list = self.notes_here();
        list.retain(|&i| manual.doc_by_id(&self.store.notes[i].document) == Some(doc));
        list
    }

    /// A blank note for the page on screen.
    pub fn blank_note(&self) -> Option<Note> {
        let (_, manual, doc) = self.current_doc()?;
        Some(Note {
            dataset: manual.dataset.id.clone(),
            document: manual.index.docs[doc as usize].docid.clone(),
            category: crate::store::DEFAULT_CATEGORY.into(),
            title: manual.heading(doc),
            author: self.store.author.clone(),
            ..Default::default()
        })
    }

    /// Go to the page, and the line if it names one, that a note is on.
    pub fn open_note(&mut self, ctx: &egui::Context, index: usize) {
        let Some(note) = self.store.notes.get(index) else { return };
        let Some((path, manual)) = self.current_manual() else { return };
        let Some(doc) = manual.doc_by_id(&note.document) else {
            self.message("The page of this note is not in this manual.");
            return;
        };
        let jump = match note.element.as_str() {
            "" => Jump::Top,
            id => Jump::Anchor(id.to_string()),
        };
        let doc = manual.index.docs[doc as usize].path.clone();
        self.go(ctx, Place::Page { manual: path, doc }, jump);
    }

    /// Save the manual's notes of one category (`None`: all) as a spreadsheet.
    pub fn export_notes(&mut self, category: Option<&str>) {
        let Some((_, manual)) = self.current_manual() else { return };
        let rows = self.store.export_notes(&manual.dataset.id, category);
        if rows.is_empty() {
            self.message("There are no notes to export.");
            return;
        }
        let name: String = format!("{} Notes", manual.dataset.id)
            .chars()
            .map(|c| if "\\/:*?\"<>|".contains(c) { '_' } else { c })
            .collect();
        let kind = category.filter(|c| !c.is_empty()).unwrap_or("All");
        let title = format!("Export {kind} Notes to Excel");
        let bytes = notes_file::write(&rows);
        match crate::export::save_as(&title, &format!("{name}.xlsx"), "Excel files", "xlsx", &bytes)
        {
            Ok(Some(f)) => {
                self.message(format!("Exported {} notes to {}", rows.len(), f.display()))
            }
            Ok(None) => {}
            Err(e) => self.message(format!("Could not export the notes: {e}")),
        }
    }

    /// Read a notes spreadsheet and say what came of it.
    pub fn import_notes(&mut self, file: &Path) {
        let read = std::fs::read(file)
            .map_err(|e| e.to_string())
            .and_then(|b| notes_file::read(&b));
        let current = self.current_manual().map(|m| m.1.dataset.id.clone());
        let text = match read {
            Ok(rows) => {
                let done = self.store.import_notes(rows);
                self.dirty = true;
                done.message(current.as_deref())
            }
            Err(e) => format!("The following error occurred while trying to import notes: {e}"),
        };
        self.dialog = Some(Dialog::Notice { title: "Import Notes".into(), text });
    }

    pub fn apply(&mut self, ctx: &egui::Context, action: Action) {
        match action {
            Action::Go(p, j) => self.go(ctx, p, j),
            Action::NewTab(p, j) => self.new_tab(ctx, p, j),
            Action::Url(u) => {
                let ok = ["http://", "https://", "mailto:"]
                    .iter()
                    .any(|s| u.to_ascii_lowercase().starts_with(s));
                if ok {
                    ctx.open_url(egui::OpenUrl::new_tab(u));
                } else {
                    self.message(
                        "NexTM cannot open this link: it starts another program, or names a file \
                         this manual does not contain.",
                    );
                }
            }
            Action::Cart(item) => {
                self.message(format!("Added {} to the parts cart.", item.partno));
                // The same line again asks for one more of it.
                match self.store.cart.iter_mut().find(|c| c.same_part(&item)) {
                    Some(c) => c.order = c.ordered().saturating_add(1),
                    None => self.store.cart.push(item),
                }
                self.dirty = true;
            }
            Action::Message(m) => self.message(m),
            Action::PopOut { manual, entry, title, from } => {
                let picture = self
                    .manuals
                    .get(&manual)
                    .and_then(|m| m.pkg.entries.get(entry))
                    .is_some_and(|e| crate::media::is_picture(&e.path));
                if picture {
                    self.popped += 1;
                    self.popouts.push(viewer::Popout::new(self.popped, manual, entry, title, from));
                } else {
                    self.new_tab(ctx, Place::File { manual, entry }, Jump::Top);
                }
            }
            Action::Properties { manual, entry } => {
                if let Some(m) = self.manuals.get(&manual).cloned() {
                    self.dialog = Some(dialogs::Dialog::properties(&manual, m, entry));
                }
            }
            Action::ToggleStacked => {
                self.store.figures_stacked = !self.store.figures_stacked;
                self.dirty = true;
            }
            Action::ToggleSwapped => {
                self.store.figures_swapped = !self.store.figures_swapped;
                self.dirty = true;
            }
            Action::Copy(text) => {
                ctx.copy_text(text);
                self.message("Copied.");
            }
            Action::SearchFor(word) => {
                self.search.look_for(word);
                self.open_search();
            }
            Action::SelectText(text) => self.dialog = Some(Dialog::SelectText { text }),
            Action::NewNote => self.dialog = Dialog::new_note(self),
        }
    }

    /// Whether there is a page on screen that can be printed.
    pub fn can_print(&self) -> bool {
        matches!(self.tab().view, View::Page(_))
    }

    /// Build the active tab's view once its manual is open.
    fn build_view(&mut self, ctx: &egui::Context) {
        let i = self.active;
        if !matches!(self.tabs[i].view, View::Empty) {
            return;
        }
        let Some(path) = self.tabs[i].place.manual().cloned() else { return };
        let Some(manual) = self.manuals.get(&path).cloned() else {
            return;
        };
        let place = self.tabs[i].place.clone();
        let view = match place {
            Place::Library => return,
            Place::Files { .. } => View::Files { filter: String::new() },
            Place::File { entry, .. } => file_view(ctx, &manual, entry),
            Place::Page { doc, .. } => {
                // A start-up request for a particular page.
                let mut doc = doc;
                if let Some(want) = self.start_doc.take() {
                    let found = manual.index.docs.iter().find(|d| {
                        d.wp.eq_ignore_ascii_case(&want) || d.path.ends_with(&want.to_lowercase())
                    });
                    doc = match found {
                        Some(d) => d.path.clone(),
                        None => package::normalize(&want),
                    };
                }
                let number = if doc.is_empty() { Some(0) } else { manual.doc_by_path(&doc) };
                match number.filter(|&n| (n as usize) < manual.index.docs.len()) {
                    Some(n) => {
                        let meta = &manual.index.docs[n as usize];
                        self.tabs[i].place =
                            Place::Page { manual: path.clone(), doc: meta.path.clone() };
                        self.store.record_history(PageMark {
                            manual: path.clone(),
                            doc: meta.path.clone(),
                            title: manual.heading(n),
                            time: 0,
                        });
                        self.dirty = true;
                        if package::extension(&meta.path) == "xml" {
                            let active = self.active_config(&path);
                            let mut state =
                                page::PageState::new(manual.page(n, active.as_ref()), n);
                            let walk = self.walks.entry((path.clone(), n)).or_default();
                            state.resume(walk.clone());
                            if let Some(words) = self.start_find.take() {
                                state.find_words(&words);
                            }
                            if self.start_figure > 0 {
                                state.show_first_figure();
                                if self.start_figure == 2 {
                                    state.expand_figure();
                                }
                                self.start_figure = 0;
                            }
                            View::Page(Box::new(state))
                        } else {
                            match manual.pkg.find(&meta.path) {
                                Some(e) => file_view(ctx, &manual, e),
                                None => View::Missing("This file is not in the package.".into()),
                            }
                        }
                    }
                    // A link to a file that is not a work package.
                    None => match manual.pkg.find(&doc) {
                        Some(e) => file_view(ctx, &manual, e),
                        None => View::Missing(format!("\"{doc}\" is not in this package.")),
                    },
                }
            }
        };
        self.tabs[i].view = view;
    }

    fn tab_title(&self, t: &Tab) -> String {
        match &t.place {
            Place::Library => "Select a dataset".into(),
            Place::Files { .. } => "Package files".into(),
            Place::File { manual, entry } => self
                .manuals
                .get(manual)
                .and_then(|m| m.pkg.entries.get(*entry))
                .map(|e| package::file_name(&e.path).to_string())
                .unwrap_or_else(|| "File".into()),
            Place::Page { manual, doc } => match self.manuals.get(manual) {
                Some(m) => match m.doc_by_path(doc).or(doc.is_empty().then_some(0)) {
                    Some(0) => m.dataset.id.clone(),
                    Some(d) => m.heading(d),
                    None => package::file_name(doc).to_string(),
                },
                None => package::file_name(&manual.to_string_lossy().replace('\\', "/")).to_string(),
            },
        }
    }

    // ---- window chrome ----------------------------------------------------

    /// One size up or down; 0 goes back to normal.
    pub fn scale_text(&mut self, step: i32) {
        let sizes = crate::store::TEXT_SIZES;
        let now = crate::store::nearest_text_size(self.store.text_scale);
        let at = sizes.iter().position(|&s| s == now).unwrap_or(2) as i32;
        self.store.text_scale = if step == 0 {
            1.0
        } else {
            sizes[(at + step).clamp(0, sizes.len() as i32 - 1) as usize]
        };
        self.dirty = true;
    }

    fn open_search(&mut self) {
        self.panel = Some(Panel::Search);
        self.search.focus = true;
    }

    fn find_again(&mut self, step: i64) {
        if let View::Page(p) = &mut self.tabs[self.active].view {
            p.find_again(step);
        }
    }

    fn start_find(&mut self) {
        if let View::Page(p) = &mut self.tabs[self.active].view {
            p.open_find();
        } else {
            self.open_search();
        }
    }

    pub fn open_configuration(&mut self) {
        match self.current_manual() {
            Some((path, m)) if !m.dataset.configs.is_empty() => {
                self.dialog = Some(Dialog::configuration(self, path));
            }
            Some(_) => self.message("This manual has no configurations to choose from."),
            None => self.message("Open a manual first."),
        }
    }

    /// Make a PDF of the page, then hand it to the system's PDF reader.
    pub fn print_page(&mut self) {
        let Some((_, manual, doc)) = self.current_doc() else {
            self.message("Open a page first, then print it.");
            return;
        };
        let View::Page(p) = &self.tabs[self.active].view else { return };
        if self.printing.is_some() {
            self.message("Still making the PDF…");
            return;
        }
        let page = p.page.clone();
        let print = self.store.print.clone();
        let (tx, rx) = channel();
        std::thread::spawn(move || {
            let _ = tx.send(crate::export::pdf(&manual, &page, &manual.heading(doc), &print));
        });
        self.printing = Some(rx);
        self.message("Making the PDF…");
    }

    /// "Print Screen": asks for a picture of the window as it is. It arrives a frame or two
    /// later and `poll_screen_shot` turns it into a PDF.
    pub fn print_screen(&mut self, ctx: &egui::Context) {
        if self.printing.is_some() {
            self.message("Still making the PDF…");
            return;
        }
        let slot = self.screen_shot.clone();
        ctx.request_screenshot(move |image| {
            if let Ok(mut s) = slot.lock() {
                *s = Some(image);
            }
        });
        ctx.request_repaint();
        self.message("Making a PDF of the screen…");
    }

    /// Makes the PDF of the screen once its picture has arrived.
    fn poll_screen_shot(&mut self) {
        let Some(image) = self.screen_shot.lock().ok().and_then(|mut s| s.take()) else { return };
        let [w, h] = image.resolution();
        let rgb: Vec<u8> = image.pixels().iter().flat_map(|p| [p.r(), p.g(), p.b()]).collect();
        let manual = self.current_manual().map(|(_, m)| m);
        let marking = match &self.tabs[self.active].view {
            View::Page(p) => p.page.marking.clone(),
            _ => String::new(),
        };
        let title = match self.current_doc() {
            Some((_, m, d)) => m.heading(d),
            None => "NexTM".to_string(),
        };
        let print = self.store.print.clone();
        let (tx, rx) = channel();
        std::thread::spawn(move || {
            let _ = tx.send(crate::export::screen_pdf(manual.as_deref(), &marking, &title, rgb, w as u32, h as u32, &print));
        });
        self.printing = Some(rx);
    }

    fn poll_printing(&mut self, ctx: &egui::Context) {
        let Some(rx) = &self.printing else { return };
        let made = match rx.try_recv() {
            Ok(made) => made,
            Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                Err("the page could not be laid out".to_string())
            }
            Err(_) => {
                // Pages with many drawings take a while: keep saying so.
                self.message("Making the PDF…");
                ctx.request_repaint_after(std::time::Duration::from_millis(150));
                return;
            }
        };
        self.printing = None;
        // Android cannot open one app's file in another, so the PDF is saved where
        // the person's own apps can find it.
        if cfg!(target_os = "android") {
            match made.and_then(|file| crate::export::share_copy(&file)) {
                Ok(saved) => self.message(format!(
                    "Saved the PDF as {}. Open it from your Files app to print it.",
                    saved.display()
                )),
                Err(e) => self.message(format!("Could not save the PDF: {e}")),
            }
            return;
        }
        match made.and_then(|file| self.hand_to_reader(file)) {
            Ok(()) => self.message("Opened the PDF in your PDF reader. Print it from there."),
            Err(e) => self.message(format!("Could not make the PDF: {e}")),
        }
    }

    #[cfg(not(test))]
    fn hand_to_reader(&mut self, file: PathBuf) -> Result<(), String> {
        open::that_detached(file).map_err(|e| e.to_string())
    }

    #[cfg(test)]
    fn hand_to_reader(&mut self, file: PathBuf) -> Result<(), String> {
        self.printed = Some(file);
        Ok(())
    }

    fn toolbar(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        let rect = ui.max_rect();
        theme::gradient(ui.painter(), rect, theme::TOOLBAR_TOP, theme::TOOLBAR_BOTTOM);
        let on_library = self.tab().place == Place::Library;
        // On a phone the buttons sit closer and "Back" loses its label.
        let narrow = rect.width() < 600.0;
        ui.horizontal_centered(|ui| {
            ui.spacing_mut().item_spacing.x = if narrow { 2.0 } else { 8.0 };
            ui.add_space(if narrow { 2.0 } else { 8.0 });
            // Back, with its label.
            let can_back = !self.tab().back.is_empty();
            let width = if narrow { 34.0 } else { 80.0 };
            let (r, resp) = ui.allocate_exact_size(vec2(width, 38.0), Sense::click());
            if resp.hovered() && can_back {
                ui.painter().rect_filled(r, 3, Color32::from_white_alpha(28));
            }
            let ink = if can_back { theme::TEXT_LIGHT } else { theme::TEXT_DIM };
            theme::paint_icon(
                ui.painter(),
                Icon::Back,
                Rect::from_center_size(pos2(r.min.x + 17.0, r.center().y), vec2(25.0, 25.0)),
                ink,
            );
            if !narrow {
                ui.painter().text(
                    pos2(r.min.x + 35.0, r.center().y),
                    Align2::LEFT_CENTER,
                    "Back",
                    theme::ui_font(17.0),
                    ink,
                );
            }
            theme::named(&resp, egui::accesskit::Role::Button, "Back");
            let resp = resp.on_hover_text("Back to the page before (Alt+Left)");
            if resp.clicked() {
                self.step_history(&ctx, false);
            }
            let size = vec2(34.0, 38.0);
            let can_forward = !self.tab().forward.is_empty();
            if ui
                .add_enabled_ui(can_forward, |ui| {
                    theme::icon_button(ui, Icon::Forward, size, theme::TEXT_LIGHT, "Forward")
                })
                .inner
                .clicked()
            {
                self.step_history(&ctx, true);
            }
            // As in the original, buttons with nothing to act on are greyed.
            // Search stays: from the dataset list it searches every manual.
            let in_manual = self.tab().place.manual().is_some();
            for (icon, panel, tip) in [
                (Icon::Toc, Panel::Toc, "Table of contents"),
                (Icon::History, Panel::History, "History"),
                (Icon::Notes, Panel::Notes, "Notes"),
                (Icon::Search, Panel::Search, "Search"),
            ] {
                let usable = in_manual || !matches!(panel, Panel::Toc | Panel::Notes);
                let r = ui
                    .add_enabled_ui(usable, |ui| {
                        theme::icon_button(ui, icon, size, theme::TEXT_LIGHT, tip)
                    })
                    .inner;
                if self.panel == Some(panel) {
                    let u = Rect::from_min_max(
                        pos2(r.rect.min.x, r.rect.max.y + 1.0),
                        pos2(r.rect.max.x, r.rect.max.y + 4.0),
                    );
                    ui.painter().rect_filled(u, 0, theme::SIGNAL_ON_DARK);
                }
                if r.clicked() {
                    if self.panel == Some(panel) {
                        self.panel = None;
                    } else if panel == Panel::Search {
                        self.open_search();
                    } else {
                        self.panel = Some(panel);
                        self.toc.reveal = true;
                    }
                }
            }
            let print = ui.add_enabled_ui(self.can_print(), |ui| {
                theme::icon_button(ui, Icon::Print, size, theme::TEXT_LIGHT, "Print")
            });
            if print.inner.clicked() {
                self.print_page();
            }

            if theme::icon_button(ui, Icon::Help, size, theme::TEXT_LIGHT, "Help").clicked() {
                self.dialog = Some(Dialog::Help);
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.add_space(10.0);
                self.cart_button(ui);
                // A search box that is always within reach.
                if !on_library && ui.available_width() > 420.0 {
                    let edit = egui::TextEdit::singleline(&mut self.search.text)
                        .hint_text("Search this manual…")
                        .desired_width(300.0)
                        .margin(vec2(8.0, 6.0));
                    let r = ui.add(edit);
                    if r.changed() || (r.gained_focus() && !self.search.text.is_empty()) {
                        self.search.changed();
                        self.panel = Some(Panel::Search);
                    }
                }
            });
        });
    }

    fn tab_strip(&mut self, ui: &mut Ui) {
        let rect = ui.max_rect();
        ui.painter().rect_filled(rect, 0, theme::TAB_STRIP);
        let ctx = ui.ctx().clone();
        let mut close = None;
        let mut select = None;
        let n = self.tabs.len();
        // Room is kept for "+" and for the three buttons at the right.
        let room = rect.width() - 124.0;
        let width = (room / n as f32 - 4.0).clamp(60.0, 290.0);
        // With more tabs than fit, the strip slides to keep the current one.
        let fits = ((room / (width + 4.0)) as usize).max(1);
        let first = (self.active + 1).saturating_sub(fits);
        let mut x = rect.min.x + 6.0;
        for i in first..n.min(first + fits) {
            let title = self.tab_title(&self.tabs[i]);
            let galley_width = ui
                .painter()
                .layout_no_wrap(title.clone(), theme::ui_font(14.0), Color32::WHITE)
                .size()
                .x;
            let w = (galley_width + 52.0).min(width);
            let r = Rect::from_min_max(pos2(x, rect.min.y + 3.0), pos2(x + w, rect.max.y));
            x += w + 4.0;
            let resp = ui.interact(r, ui.scope_id().with(("tab", i)), Sense::click());
            let on = i == self.active;
            ui.painter().rect_filled(r, 2, if on { theme::BAND_TOP } else { theme::TAB_OFF });
            theme::elided(
                ui.painter(),
                pos2(r.min.x + 11.0, r.center().y),
                &title,
                theme::ui_font(14.0),
                if on { Color32::WHITE } else { theme::TEXT_FOLDER },
                w - 44.0,
            );
            let xr = Rect::from_center_size(pos2(r.max.x - 18.0, r.center().y), vec2(20.0, 20.0));
            let xresp = ui.interact(xr, ui.scope_id().with(("close", i)), Sense::click());
            theme::paint_icon(
                ui.painter(),
                Icon::Close,
                xr.shrink(2.0),
                if xresp.hovered() { Color32::WHITE } else { theme::TEXT_FOLDER },
            );
            theme::named(&resp, egui::accesskit::Role::Tab, &title);
            theme::named(&xresp, egui::accesskit::Role::Button, "Close tab");
            let xresp = xresp.on_hover_text("Close tab");
            if xresp.clicked() || resp.middle_clicked() {
                close = Some(i);
            } else if resp.clicked() {
                select = Some(i);
            }
            resp.on_hover_text(title);
        }
        let plus = Rect::from_center_size(pos2(x + 16.0, rect.center().y), vec2(26.0, 26.0));
        let resp = ui.interact(plus, ui.scope_id().with("newtab"), Sense::click());
        ui.painter().text(
            plus.center(),
            Align2::CENTER_CENTER,
            "+",
            theme::ui_font(21.0),
            if resp.hovered() { Color32::WHITE } else { theme::TEXT_FOLDER },
        );
        theme::named(&resp, egui::accesskit::Role::Button, "+");
        if resp.on_hover_text("New tab").clicked() {
            self.new_tab(&ctx, Place::Library, Jump::Top);
        }
        let mut right = rect.max.x - 56.0;
        let mut small = |ui: &mut Ui, icon: Icon, on: bool, tip: &str| {
            let r = Rect::from_min_size(pos2(right, rect.center().y - 8.0), vec2(17.0, 17.0));
            right += 19.0;
            let resp = ui.interact(r, ui.scope_id().with(("tabs", tip)), Sense::click());
            let fill = if on { theme::BAND_BOTTOM } else { theme::TAB_OFF };
            ui.painter().rect_filled(r, 1, fill);
            let ink = if on { theme::TEXT_LIGHT } else { theme::TEXT_DIM };
            theme::paint_icon(ui.painter(), icon, r, ink);
            theme::named(&resp, egui::accesskit::Role::Button, tip);
            resp.on_hover_text(tip)
        };
        let at = self.active;
        if small(ui, Icon::TabBack, at > 0, "Previous tab").clicked() && at > 0 {
            select = Some(at - 1);
        }
        if small(ui, Icon::TabNext, at + 1 < n, "Next tab").clicked() && at + 1 < n {
            select = Some(at + 1);
        }
        let list = small(ui, Icon::TabList, true, "List of open tabs");
        egui::Popup::menu(&list).show(|ui| {
            theme::compact_menu(ui);
            for i in 0..n {
                let title = self.tab_title(&self.tabs[i]);
                if ui.selectable_label(i == at, title).clicked() {
                    select = Some(i);
                    ui.close();
                }
            }
        });
        if let Some(i) = select {
            self.active = i;
            self.toc.reveal = true;
        }
        if let Some(i) = close {
            self.close_tab(i);
        }
    }

    fn status_bar(&mut self, ui: &mut Ui) {
        let rect = ui.max_rect();
        ui.painter().rect_filled(rect, 0, theme::STATUS_BAR);
        let here = self.current_manual();
        let left = match &here {
            Some((_, m)) if rect.width() >= 700.0 => {
                format!("{} {}", m.dataset.weapon_system, m.dataset.id)
            }
            _ => String::new(),
        };
        ui.painter().text(
            pos2(rect.min.x + 7.0, rect.center().y),
            Align2::LEFT_CENTER,
            left,
            theme::ui_font(14.0),
            theme::TEXT_LIGHT,
        );
        if let Some((path, m)) = here {
            let active = self.active_config(&path);
            let value = match &active {
                None => "Show All".to_string(),
                Some(set) => {
                    let mut names: Vec<&str> = m
                        .labels
                        .iter()
                        .filter(|(k, _)| set.contains(k))
                        .map(|(_, v)| v.as_str())
                        .collect();
                    names.dedup();
                    names.join(", ")
                }
            };
            let g = ui.painter().layout_no_wrap(value, theme::ui_font(14.0), theme::TEXT_LIGHT);
            let value_rect = Rect::from_min_size(
                pos2(rect.max.x - 10.0 - g.size().x, rect.center().y - g.size().y / 2.0),
                g.size(),
            );
            let resp = ui.interact(value_rect, ui.scope_id().with("config"), Sense::click());
            ui.painter().galley(value_rect.min, g, theme::TEXT_LIGHT);
            ui.painter().line_segment(
                [value_rect.left_bottom(), value_rect.right_bottom()],
                Stroke::new(1.0, theme::TEXT_LIGHT),
            );
            ui.painter().text(
                pos2(value_rect.min.x - 6.0, rect.center().y),
                Align2::RIGHT_CENTER,
                "Active Configuration:",
                theme::ui_font(14.0),
                theme::TEXT_LIGHT,
            );
            theme::named(&resp, egui::accesskit::Role::Link, "Active Configuration");
            if resp.on_hover_text("Choose which configuration to show").clicked() {
                self.open_configuration();
            }
        }
    }

    /// The grey title band above a page, with its page tools.
    fn header(&mut self, ui: &mut Ui, rect: Rect, title: &str) {
        theme::gradient(ui.painter(), rect, theme::BAND_TOP, theme::BAND_BOTTOM);
        let mut right = rect.max.x - 8.0;
        let button = |ui: &mut Ui, right: &mut f32, icon: Icon, color: Color32, tip: &str| {
            let r = Rect::from_min_size(pos2(*right - 38.0, rect.min.y + 6.0), vec2(38.0, 36.0));
            *right -= 42.0;
            ui.scope_builder(UiBuilder::new().max_rect(r), |ui| {
                theme::icon_button(ui, icon, r.size(), color, tip)
            })
            .inner
        };
        let ctx = ui.ctx().clone();
        let is_page = matches!(self.tab().view, View::Page(_));
        if is_page {
            if button(ui, &mut right, Icon::Pdf, Color32::WHITE, "Print or save as PDF").clicked() {
                self.print_page();
            }
            let has_parts = matches!(&self.tab().view, View::Page(p) if p.has_parts());
            if has_parts
                && button(ui, &mut right, Icon::Sheet, Color32::WHITE, "Save the parts list as a spreadsheet")
                    .clicked()
            {
                self.export_parts();
            }
            let blue = Color32::from_rgb(0x8C, 0xB8, 0xFF);
            if button(ui, &mut right, Icon::Ring, blue, "Show this page in the table of contents")
                .clicked()
            {
                self.panel = Some(Panel::Toc);
                self.toc.reveal = true;
            }
            let figures = matches!(&self.tab().view, View::Page(p) if p.has_figures());
            if figures {
                let on = self.store.figures_inline;
                let color = if on { theme::SIGNAL_ON_DARK } else { theme::TEXT_LIGHT };
                if button(ui, &mut right, Icon::NoteCard, color, "Display in-line figures").clicked() {
                    self.store.figures_inline = !on;
                    self.dirty = true;
                    if let View::Page(p) = &mut self.tabs[self.active].view {
                        p.hold_place();
                    }
                }
            }
            // Only a page that has notes can open their tray.
            if !self.notes_on_page().is_empty() {
                let open = !self.store.notes_tray_closed;
                let color = if open { theme::SIGNAL_ON_DARK } else { theme::TEXT_LIGHT };
                let tip = if open { "Hide the notes tray" } else { "Show the notes tray" };
                if button(ui, &mut right, Icon::Tray, color, tip).clicked() {
                    self.store.notes_tray_closed = open;
                    self.dirty = true;
                }
            }
            if button(ui, &mut right, Icon::Notes, theme::TEXT_LIGHT, "Add a note to this page")
                .clicked()
            {
                self.dialog = Dialog::new_note(self);
                self.panel = Some(Panel::Notes);
            }
        } else if let Place::File { manual, entry } = self.tab().place.clone() {
            if button(ui, &mut right, Icon::Folder, theme::TEXT_LIGHT, "All files in this package")
                .clicked()
            {
                self.go(&ctx, Place::Files { manual: manual.clone() }, Jump::Top);
            }
            if button(ui, &mut right, Icon::Down, theme::TEXT_LIGHT, "Save a copy of this file")
                .clicked()
            {
                if let Some(m) = self.manuals.get(&manual).cloned() {
                    self.save_entry(&m, entry);
                }
            }
        }
        theme::elided(
            ui.painter(),
            pos2(rect.min.x + 18.0, rect.center().y),
            title,
            theme::ui_font(23.0),
            Color32::WHITE,
            right - rect.min.x - 30.0,
        );
    }

    fn export_parts(&mut self) {
        let Some((_, manual, doc)) = self.current_doc() else { return };
        let View::Page(p) = &self.tabs[self.active].view else { return };
        // Named for the work package, as the original names it.
        let meta = &manual.index.docs[doc as usize];
        let id = if meta.docid == meta.path {
            let file = crate::package::file_name(&meta.path);
            file.rsplit_once('.').map_or(file, |f| f.0)
        } else {
            &meta.docid
        };
        let name = format!("{}_parts_info.xlsx", crate::export::file_safe(id));
        let bytes = crate::sheets::parts(&p.page, &manual.heading(doc));
        match self.save_sheet("Save as", &name, &bytes) {
            Ok(true) => self.message("Saved the parts list."),
            Ok(false) => {}
            Err(e) => self.message(format!("Could not save the parts list: {e}")),
        }
    }

    /// Ask where to keep a spreadsheet and write it. `false` if cancelled.
    fn save_sheet(&mut self, title: &str, name: &str, bytes: &[u8]) -> Result<bool, String> {
        #[cfg(test)]
        {
            let _ = title;
            self.saved.push((name.to_string(), bytes.to_vec()));
            Ok(true)
        }
        #[cfg(not(test))]
        {
            crate::export::save_as(title, name, "Excel files", "xlsx", bytes).map(|f| f.is_some())
        }
    }

    /// The parts cart at the end of the toolbar, with its number of lines. It
    /// appears once something is in it, as in the original.
    fn cart_button(&mut self, ui: &mut Ui) {
        let count = self.store.cart.len();
        if count == 0 {
            return;
        }
        let (r, resp) = ui.allocate_exact_size(vec2(40.0, 38.0), Sense::click());
        if resp.hovered() {
            ui.painter().rect_filled(r, 3, Color32::from_white_alpha(28));
        }
        let icon = Rect::from_center_size(r.center() + vec2(-3.0, 3.0), vec2(24.0, 24.0));
        theme::paint_icon(ui.painter(), Icon::Cart, icon, theme::TEXT_LIGHT);
        let badge = pos2(r.max.x - 10.0, r.min.y + 10.0);
        let number = ui.painter().layout_no_wrap(count.to_string(), theme::ui_bold(12.0), Color32::WHITE);
        let pill = Rect::from_center_size(badge, vec2((number.size().x + 8.0).max(17.0), 17.0));
        ui.painter().rect_filled(pill, 8, theme::SIGNAL);
        ui.painter().galley(pill.center() - number.size() / 2.0, number, Color32::WHITE);
        let label = format!("Parts cart ({count})");
        theme::named(&resp, egui::accesskit::Role::Button, "Parts cart");
        let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(label);
        if self.held_menu.as_deref() == Some("Cart") {
            egui::Popup::open_id(ui.ctx(), egui::Popup::default_response_id(&resp));
        }
        egui::Popup::menu(&resp)
            .align(egui::RectAlign::BOTTOM_END)
            .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
            .frame(
                egui::Frame::new()
                    .fill(theme::NIGHT)
                    .stroke(Stroke::new(1.0, theme::SILVER))
                    .inner_margin(14),
            )
            .show(|ui| self.cart_popup(ui));
    }

    fn cart_popup(&mut self, ui: &mut Ui) {
        let width = (ui.ctx().content_rect().width() - 40.0).min(810.0);
        ui.set_width(width);
        // Light words on the dark frame; the list sits on a white sheet.
        let light = ui.visuals().clone();
        ui.horizontal(|ui| {
            let (r, _) = ui.allocate_exact_size(vec2(24.0, 24.0), Sense::hover());
            theme::paint_icon(ui.painter(), Icon::Cart, r.shrink(2.0), theme::TEXT_LIGHT);
            ui.label(egui::RichText::new("Shopping Cart").size(16.0).color(theme::TEXT_LIGHT));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let size = vec2(24.0, 24.0);
                if theme::icon_button(ui, Icon::Close, size, theme::TEXT_LIGHT, "Close the cart").clicked() {
                    ui.close();
                }
            });
        });
        ui.add_space(6.0);
        let mut drop_line = None;
        let mut changed = false;
        let height = (ui.ctx().content_rect().height() - 240.0).clamp(80.0, 420.0);
        egui::Frame::new().fill(Color32::WHITE).inner_margin(6).show(ui, |ui| {
            *ui.visuals_mut() = light;
            ui.visuals_mut().override_text_color = Some(theme::NIGHT);
            // The quantity reads as a box to type in.
            ui.visuals_mut().widgets.inactive.bg_stroke = Stroke::new(1.0, theme::SILVER);
            ui.set_width(width - 12.0);
            egui::ScrollArea::both().id_salt("cart_lines").max_height(height).show(ui, |ui| {
                egui::Grid::new("cart").striped(true).num_columns(8).spacing(vec2(14.0, 6.0)).show(
                    ui,
                    |ui| {
                        for h in ["Fig", "Item", "NSN", "CAGE", "Part Number", "Description", "Order Qty", ""]
                        {
                            ui.label(egui::RichText::new(h).strong());
                        }
                        ui.end_row();
                        for (i, c) in self.store.cart.iter_mut().enumerate() {
                            ui.label(&c.fig);
                            ui.label(&c.item);
                            ui.label(&c.nsn);
                            ui.label(&c.cagec);
                            ui.label(&c.partno);
                            let room = vec2((width - 580.0).max(120.0), 18.0);
                            let words = ui
                                .allocate_ui_with_layout(room, egui::Layout::left_to_right(egui::Align::Center), |ui| {
                                    ui.set_min_width(room.x);
                                    ui.add(egui::Label::new(&c.description).truncate())
                                })
                                .inner;
                            words.on_hover_text(format!("{}\n{} {}", c.description, c.manual, c.wp));
                            let mut order = c.ordered();
                            let box_ = egui::DragValue::new(&mut order).range(1..=9999).speed(0.1);
                            if ui.add_sized(vec2(56.0, 22.0), box_).changed() {
                                c.order = order;
                                changed = true;
                            }
                            let size = vec2(20.0, 20.0);
                            let tip = "Remove from the cart";
                            if theme::icon_button(ui, Icon::Close, size, theme::PANEL_SOFT, tip).clicked() {
                                drop_line = Some(i);
                            }
                            ui.end_row();
                        }
                    },
                );
            });
        });
        if let Some(i) = drop_line {
            self.store.cart.remove(i);
            changed = true;
        }
        ui.add_space(14.0);
        let button = |text: &str| {
            egui::Button::new(egui::RichText::new(text).color(theme::TEXT_LIGHT))
                .fill(Color32::TRANSPARENT)
                .stroke(Stroke::new(1.0, theme::TEXT_LIGHT))
                .min_size(vec2(100.0, 34.0))
        };
        ui.horizontal(|ui| {
            if ui.add(button("Clear Cart")).clicked() {
                self.store.cart.clear();
                changed = true;
                ui.close();
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.add(button("Export...")).clicked() {
                    self.export_cart();
                    if self.store.cart.is_empty() {
                        ui.close();
                    }
                }
                ui.add_space(8.0);
                let mut clear = !self.store.keep_cart_on_export;
                ui.visuals_mut().override_text_color = Some(theme::TEXT_LIGHT);
                if ui.checkbox(&mut clear, "Clear Cart On Export").changed() {
                    self.store.keep_cart_on_export = !clear;
                    changed = true;
                }
            });
        });
        self.dirty |= changed;
    }

    fn export_cart(&mut self) {
        if self.store.cart.is_empty() {
            return;
        }
        let bytes = crate::sheets::cart(&self.store.cart);
        match self.save_sheet("Select the Excel File to Create", "Shopping Cart Export.xlsx", &bytes) {
            Ok(true) => {
                if !self.store.keep_cart_on_export {
                    self.store.cart.clear();
                    self.dirty = true;
                }
                self.message("Saved the cart.");
            }
            Ok(false) => {}
            Err(e) => self.message(format!("Could not save the cart: {e}")),
        }
    }

    fn save_entry(&mut self, manual: &Manual, entry: usize) {
        let name = package::file_name(&manual.pkg.entries[entry].path).to_string();
        let result = manual
            .pkg
            .read(entry)
            .map_err(|e| e.to_string())
            .and_then(|b| crate::export::save_bytes(&name, &b));
        match result {
            Ok(Some(f)) => {
                crate::export::carry_mark(&manual.pkg.file, &f);
                self.message(format!("Saved {}", f.display()))
            }
            Ok(None) => {}
            Err(e) => self.message(format!("Could not save: {e}")),
        }
    }

    fn content(&mut self, ui: &mut Ui) {
        let full = ui.max_rect();
        let ctx = ui.ctx().clone();
        ui.painter().rect_filled(full, 0, Color32::WHITE);
        if self.tab().place == Place::Library {
            library::show(self, ui);
            return;
        }
        // The touch layout has its own title in the top bar, so no band here.
        let touch = self.is_touch();
        let head = Rect::from_min_size(full.min, vec2(full.width(), if touch { 0.0 } else { 49.0 }));
        let body = Rect::from_min_max(pos2(full.min.x, head.max.y), full.max);
        let title = match &self.tab().place {
            Place::Page { manual, doc } => match self.manuals.get(manual) {
                Some(m) => m
                    .doc_by_path(doc)
                    .map(|d| if d == 0 { m.dataset.id.clone() } else { m.heading(d) })
                    .unwrap_or_else(|| package::file_name(doc).to_string()),
                None => "Opening manual".into(),
            },
            _ => self.tab_title(self.tab()),
        };
        if !touch {
            self.header(ui, head, &title);
        }

        let path = self.tab().place.manual().cloned().unwrap_or_default();
        let Some(manual) = self.manuals.get(&path).cloned() else {
            ui.scope_builder(UiBuilder::new().max_rect(body), |ui| {
                ui.vertical_centered(|ui| {
                    ui.add_space(body.height() * 0.3);
                    if let Some(e) = self.errors.get(&path).cloned() {
                        ui.label(egui::RichText::new("This manual could not be opened").size(22.0));
                        ui.add_space(8.0);
                        ui.label(e);
                        ui.add_space(12.0);
                        if ui.button("Try again").clicked() {
                            self.errors.remove(&path);
                            self.load(&ctx, &path);
                        }
                    } else {
                        let steps = self.loading_state(&path).unwrap_or_default();
                        ui.label(egui::RichText::new("Preparing this manual").size(22.0));
                        ui.add_space(6.0);
                        ui.label("This happens once. After that it opens and searches right away.");
                        ui.add_space(14.0);
                        preparing(ui, &steps);
                        ctx.request_repaint_after(std::time::Duration::from_millis(100));
                    }
                });
            });
            return;
        };

        let mut actions = Vec::new();
        // The touch layout has its own tab and drawer for a page's notes; on a wide screen a
        // strip at the edge keeps the tab off the text.
        let notes = if touch { 0 } else { self.notes_on_page().len() };
        let note_width = if touch {
            let wide = body.width() >= body.height();
            if wide && matches!(self.tab().view, View::Page(_)) { touch::NOTES_EDGE } else { 0.0 }
        } else if notes == 0 {
            0.0
        } else if self.store.notes_tray_closed {
            TRAY_EDGE
        } else {
            (body.width() * 0.156).clamp(200.0, 240.0)
        };
        let main = Rect::from_min_max(body.min, pos2(body.max.x - note_width, body.max.y));
        let active = self.active_config(&path);
        // The menu size does not change the size of the manual's own text.
        let scale = self.store.text_scale / self.store.app_scale;
        let (inline, stacked, swapped) = (
            self.store.figures_inline,
            self.store.figures_stacked,
            self.store.figures_swapped,
        );
        let i = self.active;
        // A page of text names its own panes.
        if !matches!(self.tabs[i].view, View::Page(_)) {
            keys::pane(&ctx, keys::Pane::Text, main);
        }
        ui.scope_builder(UiBuilder::new().max_rect(main).id_salt(("view", i)), |ui| {
            ui.set_clip_rect(main);
            let tab = &mut self.tabs[i];
            match &mut tab.view {
                View::Empty => {}
                View::Page(p) => {
                    let jump = std::mem::take(&mut tab.jump);
                    let env = page::Env {
                        manual: &manual,
                        path: &path,
                        scale,
                        active: active.as_ref(),
                        marks: tab.marks.as_ref(),
                        inline,
                        stacked,
                        swapped,
                        standard_links: !self.store.original_links,
                    };
                    p.show(ui, &env, jump, &mut actions);
                }
                View::Pdf(v) => v.ui(ui, keys::Pane::Text),
                View::Video(v) => v.ui(ui),
                View::Picture(v) => {
                    let bar = Rect::from_min_size(main.min, vec2(main.width(), 40.0));
                    ui.painter().rect_filled(bar, 0, theme::MIST);
                    let mut pop_out = false;
                    ui.scope_builder(UiBuilder::new().max_rect(bar), |ui| {
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            pop_out = v.tools(ui, true)
                        });
                    });
                    if let (true, Place::File { entry, .. }) = (pop_out, &tab.place) {
                        let title = manual.pkg.entries.get(*entry).map(|e| e.path.clone());
                        actions.push(Action::PopOut {
                            manual: path.clone(),
                            entry: *entry,
                            title: package::file_name(&title.unwrap_or_default()).to_string(),
                            from: None,
                        });
                    }
                    if let Jump::Drawing { spot, .. } = std::mem::take(&mut tab.jump) {
                        v.chosen = spot;
                    }
                    v.keys(ui.ctx(), Some(keys::Pane::Text), 0, 1);
                    let hit = v.ui(ui, Rect::from_min_max(bar.left_bottom(), main.max), &[]);
                    if let (Some(viewer::Hit::Link(href)), Place::File { entry, .. }) =
                        (hit, &tab.place)
                    {
                        match manual.drawing_link(*entry, &href) {
                            Some(Target::Drawing(to, spot)) if to == *entry => v.chosen = spot,
                            Some(target) => actions.push(drawing_action(&manual, &path, target)),
                            None => actions.push(Action::Message(MISSING_LINK.into())),
                        }
                    }
                }
                View::Text { text } => {
                    egui::ScrollArea::both().auto_shrink(false).show(ui, |ui| {
                        egui::Frame::new().inner_margin(14).show(ui, |ui| {
                            ui.add(
                                egui::Label::new(egui::RichText::new(text.as_str()).monospace())
                                    .selectable(!theme::touch()),
                            );
                        });
                        keys::scroll(ui, keys::Pane::Text);
                    });
                }
                View::Files { filter } => library::files(ui, &manual, &path, filter, &mut actions),
                View::Missing(m) => {
                    ui.centered_and_justified(|ui| ui.label(m.as_str()));
                }
            }
        });
        if note_width > 0.0 && !touch {
            let side = Rect::from_min_max(pos2(main.max.x, body.min.y), body.max);
            if self.store.notes_tray_closed {
                ui.scope_builder(UiBuilder::new().max_rect(side), |ui| {
                    if tray_bulge(ui, side, notes) {
                        self.store.notes_tray_closed = false;
                        self.dirty = true;
                    }
                });
            } else {
                keys::pane(&ctx, keys::Pane::Notes, side);
                ui.scope_builder(UiBuilder::new().max_rect(side), |ui| {
                    panels::page_notes(self, ui);
                });
            }
        }
        for a in actions {
            self.apply(&ctx, a);
        }
    }

    /// Another tab by keyboard: the keys go to its page.
    fn switch_tab(&mut self, ctx: &egui::Context, step: i64) {
        let n = self.tabs.len() as i64;
        self.active = (self.active as i64 + step).rem_euclid(n) as usize;
        self.toc.reveal = true;
        if let Some(f) = ctx.memory(|m| m.focused()) {
            ctx.memory_mut(|m| m.surrender_focus(f));
        }
        keys::use_pane(ctx, keys::Pane::Text);
    }

    /// Show a side panel and go to it, or put it away if it is showing.
    fn toggle_panel(&mut self, ctx: &egui::Context, panel: Panel) {
        if self.panel == Some(panel) {
            self.panel = None;
            keys::use_pane(ctx, keys::Pane::Text);
            return;
        }
        if panel == Panel::Search {
            self.open_search();
        } else {
            self.panel = Some(panel);
            self.toc.reveal = true;
            self.toc.take_keys = true;
        }
        keys::use_pane(ctx, keys::Pane::Side);
    }

    fn keys(&mut self, ctx: &egui::Context) {
        use egui::{Key, Modifiers};
        let press = |m: Modifiers, k: Key| ctx.input_mut(|i| i.consume_key(m, k));
        // A dialog keeps the keys to itself until it is closed.
        if self.dialog.is_some() {
            return;
        }
        // The shifted ones first: a plain match ignores an extra Shift.
        let shifted = Modifiers::COMMAND | Modifiers::SHIFT;
        if press(shifted, Key::F) {
            self.open_search();
            keys::use_pane(ctx, keys::Pane::Side);
        }
        for (key, panel) in
            [(Key::T, Panel::Toc), (Key::H, Panel::History), (Key::N, Panel::Notes)]
        {
            if press(shifted, key) {
                self.toggle_panel(ctx, panel);
            }
        }
        if press(shifted, Key::Tab) || press(Modifiers::COMMAND, Key::PageUp) {
            self.switch_tab(ctx, -1);
        }
        if press(Modifiers::COMMAND, Key::Tab) || press(Modifiers::COMMAND, Key::PageDown) {
            self.switch_tab(ctx, 1);
        }
        if press(Modifiers::SHIFT, Key::F3) || press(shifted, Key::G) {
            self.find_again(-1);
        }
        if press(Modifiers::NONE, Key::F3) || press(Modifiers::COMMAND, Key::G) {
            self.find_again(1);
        }
        if press(Modifiers::COMMAND, Key::F) {
            self.start_find();
        }
        if press(Modifiers::ALT, Key::ArrowLeft) {
            self.step_history(ctx, false);
        }
        if press(Modifiers::ALT, Key::ArrowRight) || press(Modifiers::NONE, Key::BrowserForward) {
            self.step_history(ctx, true);
        }
        // The page before or after this one in the table of contents.
        for (forward, a, b) in
            [(false, Key::PageUp, Key::ArrowUp), (true, Key::PageDown, Key::ArrowDown)]
        {
            if press(Modifiers::ALT, a) || press(Modifiers::ALT, b) {
                if let Some(p) = self.neighbour(forward) {
                    self.go(ctx, p, Jump::Top);
                }
            }
        }
        if press(Modifiers::NONE, Key::F1) {
            self.dialog = Some(Dialog::Help);
        }
        if press(Modifiers::NONE, Key::F10) {
            self.focus_menu = true;
        }
        if press(Modifiers::COMMAND, Key::T) {
            self.new_tab(ctx, Place::Library, Jump::Top);
        }
        if press(Modifiers::COMMAND, Key::W) {
            self.close_tab(self.active);
        }
        if press(Modifiers::COMMAND, Key::Plus) || press(Modifiers::COMMAND, Key::Equals) {
            self.scale_text(1);
        }
        if press(Modifiers::COMMAND, Key::Minus) {
            self.scale_text(-1);
        }
        if press(Modifiers::COMMAND, Key::Num0) {
            self.scale_text(0);
        }
    }

    /// Whether anything is still loading or drawing.
    fn busy(&self) -> bool {
        !self.loading.is_empty()
            || (self.panel == Some(Panel::Search) && self.search.pending())
            || match &self.tab().view {
                View::Empty => self.tab().place != Place::Library,
                View::Page(p) => p.busy(),
                View::Pdf(v) => v.busy(),
                View::Video(v) => v.busy(),
                View::Picture(v) => v.busy(),
                _ => false,
            }
    }

    /// `--screenshot`: wait for the window to settle, save it and exit.
    fn screenshot(&mut self, ctx: &egui::Context) {
        let busy = self.busy();
        let Some(shot) = &mut self.shot else { return };
        ctx.request_repaint();
        shot.frames += 1;
        // Asked for once the layout scale is in force, so that the picture is
        // the same size as the original's window.
        if shot.frames == 2 {
            let [w, h] = shot.size;
            ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(vec2(w, h)));
        }
        let waited = shot.started.elapsed().as_secs();
        // A page that has just opened asks for its drawing a frame later.
        shot.quiet = if busy { 0 } else { shot.quiet + 1 };
        if !shot.requested && shot.frames >= 120 && (shot.quiet >= 30 || waited > 240) {
            shot.requested = true;
            let slot = shot.image.clone();
            ctx.request_screenshot(move |img| {
                *slot.lock().unwrap() = Some(img);
            });
        }
        let image = shot.image.lock().unwrap().take();
        if let Some(img) = image {
            let [w, h] = img.resolution();
            let data: Vec<u8> = img.pixels().iter().flat_map(|p| [p.r(), p.g(), p.b(), 255]).collect();
            if let Some(dir) = shot.file.parent() {
                let _ = std::fs::create_dir_all(dir);
            }
            match image::RgbaImage::from_raw(w as u32, h as u32, data) {
                Some(out) => {
                    if let Err(e) = out.save_with_format(&shot.file, image::ImageFormat::Png) {
                        eprintln!("could not save the screenshot: {e}");
                    }
                }
                None => eprintln!("could not save the screenshot"),
            }
            self.shot = None;
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        } else if waited > 300 {
            eprintln!("no screenshot arrived");
            std::process::exit(2);
        }
    }
}


/// Width taken by a closed notes tray that has something in it.
const TRAY_EDGE: f32 = 22.0;

/// A closed tray with notes inside bulges out at its edge. True when clicked.
fn tray_bulge(ui: &mut Ui, side: Rect, notes: usize) -> bool {
    let edge = Rect::from_min_max(pos2(side.max.x - 6.0, side.min.y), side.max);
    ui.painter().rect_filled(edge, 0, theme::SILVER);
    let middle = side.min.y + (side.height() * 0.3).min(220.0);
    let bulge = Rect::from_min_max(
        pos2(side.min.x + 2.0, middle - 48.0),
        pos2(side.max.x, middle + 48.0),
    );
    let name = format!("Show the notes tray ({notes} note{})", if notes == 1 { "" } else { "s" });
    let response = ui.interact(bulge, ui.scope_id().with("tray-bulge"), Sense::click());
    let paper = if response.hovered() {
        Color32::from_rgb(252, 240, 160)
    } else {
        Color32::from_rgb(244, 229, 130)
    };
    let round = egui::CornerRadius { nw: 16, sw: 16, ne: 0, se: 0 };
    ui.painter().rect(
        bulge,
        round,
        paper,
        Stroke::new(1.0, Color32::from_rgb(168, 148, 48)),
        egui::StrokeKind::Inside,
    );
    for (dy, text, size) in [(-14.0, "«".to_string(), 20.0), (14.0, notes.to_string(), 14.0)] {
        ui.painter().text(
            bulge.center() + vec2(0.0, dy),
            Align2::CENTER_CENTER,
            text,
            theme::ui_bold(size),
            Color32::BLACK,
        );
    }
    theme::named(&response, egui::accesskit::Role::Button, &name);
    if response.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    response.on_hover_text(name).clicked()
}

/// One bar for every step of preparing a manual, all on screen together.
fn preparing(ui: &mut Ui, steps: &[crate::manual::Step]) {
    let width = (ui.available_width() - 40.0).clamp(260.0, 560.0);
    for step in steps {
        let (row, _) = ui.allocate_exact_size(vec2(width, 46.0), Sense::hover());
        let waiting = step.state == "Waiting";
        let ink = if waiting { theme::PANEL_DIM } else { theme::NIGHT };
        let painter = ui.painter();
        painter.text(row.left_top(), Align2::LEFT_TOP, step.name, theme::ui_font(15.0), ink);
        painter.text(row.right_top(), Align2::RIGHT_TOP, &step.state, theme::ui_font(14.0), ink);
        let bar = Rect::from_min_size(pos2(row.min.x, row.min.y + 24.0), vec2(width, 10.0));
        painter.rect_filled(bar, 5, theme::TRACK);
        if step.fraction > 0.0 {
            let filled = vec2((width * step.fraction.min(1.0)).max(10.0), bar.height());
            let colour = if step.fraction >= 1.0 { theme::DONE } else { theme::BUSY };
            painter.rect_filled(Rect::from_min_size(bar.min, filled), 5, colour);
        }
    }
}

fn file_view(ctx: &egui::Context, manual: &Arc<Manual>, entry: usize) -> View {
    let Some(e) = manual.pkg.entries.get(entry) else {
        return View::Missing("This file is not in the package.".into());
    };
    let ext = package::extension(&e.path);
    if ext == "pdf" {
        View::Pdf(viewer::PdfView::open(ctx, manual, entry))
    } else if crate::media::is_video(&e.path) {
        View::Video(viewer::VideoView::open(ctx, manual, entry))
    } else if crate::media::is_picture(&e.path) {
        let mut v = viewer::Viewer::default();
        v.show_entry(ctx, manual, Some(entry));
        View::Picture(v)
    } else {
        match manual.pkg.read(entry) {
            Ok(bytes) => {
                let head = &bytes[..bytes.len().min(2000)];
                let binary = !bytes.starts_with(&[0xFF, 0xFE]) && head.contains(&0);
                let text = if binary {
                    format!(
                        "This file type ({ext}) cannot be shown here.\nUse the down-arrow button above to save a copy."
                    )
                } else {
                    let full = crate::xml::decode(&bytes);
                    let mut text: String = full.chars().take(60_000).collect();
                    if text.len() < full.len() {
                        text.push_str("\n… (long file, shortened)");
                    }
                    text
                };
                View::Text { text }
            }
            Err(err) => View::Missing(err.to_string()),
        }
    }
}

impl eframe::App for App {
    fn ui(&mut self, root: &mut Ui, _frame: &mut eframe::Frame) {
        let ctx = root.ctx().clone();
        // Housekeeping at the start of every frame: finish background work (loading, printing),
        // then take any manuals dropped on the window.
        self.poll_loading();
        self.poll_screen_shot();
        self.poll_printing(&ctx);
        let dropped: Vec<PathBuf> = ctx.input(|i| {
            i.raw.dropped_files.iter().map(|f| f.path().to_path_buf()).collect()
        });
        for file in dropped {
            if let Some(p) = self.add_manual(&file) {
                self.open_manual(&ctx, &p);
            }
        }
        // Text size and keyboard handling, then work out what each tab should show.
        self.apply_zoom(&ctx);
        keys::begin(&ctx, self.dialog.is_some());
        self.keys(&ctx);
        self.menu_keys(&ctx);
        self.build_view(&ctx);
        panels::run_search(self, &ctx);

        // The window title follows the current page.
        let title = format!("{} - NexTM", self.tab_title(self.tab()));
        if title != self.title {
            self.title = title.clone();
            ctx.send_viewport_cmd(egui::ViewportCommand::Title(title));
        }

        // The touch layout draws its own bars, drawer and page.
        theme::set_touch(self.is_touch());
        let touch_layout = self.is_touch();
        // A finger drags to scroll, so words are never lit by a touch on them anywhere;
        // holding a press on the page text opens the menu to copy them instead.
        ctx.global_style_mut(|s| s.interaction.selectable_labels = !touch_layout);
        if touch_layout {
            touch::frame(self, root);
        }
        // The fixed bars first (menu, toolbar, status line), then the side panel, then the page area.
        let bare = |fill: Color32| egui::Frame::new().fill(fill);
        if !touch_layout {
        if self.top_inset > 0.0 {
            egui::Panel::top("top-inset")
                .exact_size(self.top_inset)
                .show_separator_line(false)
                .frame(bare(theme::TITLE_BAR))
                .show(root, |_| {});
        }
        egui::Panel::top("menu")
            .exact_size(28.0)
            .show_separator_line(false)
            .frame(bare(theme::TITLE_BAR).inner_margin(egui::Margin::symmetric(1, 3)))
            .show(root, |ui| self.menu(ui));
        egui::Panel::top("toolbar")
            .exact_size(49.0)
            .show_separator_line(false)
            .frame(bare(theme::TOOLBAR_BOTTOM))
            .show(root, |ui| self.toolbar(ui));
        // The status line only belongs to an open manual.
        // The status line only belongs to an open manual.
        if self.current_manual().is_some() {
            egui::Panel::bottom("status")
                .exact_size(33.0)
                .show_separator_line(false)
                .frame(bare(theme::STATUS_BAR))
                .show(root, |ui| self.status_bar(ui));
        }
        // The side panel (contents, search, history or notes).
        if let Some(panel) = self.panel {
            let space = root.available_width();
            let chosen = self.panel_width[usize::from(panel == Panel::Search)];
            // On a narrow screen (a phone) the panel takes the whole width.
            let width = if space < 760.0 { space } else { chosen.min(space * 0.6) };
            egui::Panel::left("side_panel")
                .exact_size(width)
                .resizable(false)
                .show_separator_line(false)
                .frame(bare(theme::PANEL))
                .show(root, |ui| panels::show(self, ui, panel));
        }
        // The middle: tab strip above, the open page or the library below.
        egui::CentralPanel::default()
            .frame(bare(Color32::WHITE))
            .show(root, |ui| {
                let full = ui.max_rect();
                let strip = Rect::from_min_size(full.min, vec2(full.width(), 38.0));
                ui.scope_builder(UiBuilder::new().max_rect(strip), |ui| self.tab_strip(ui));
                let rest = Rect::from_min_max(pos2(full.min.x, strip.max.y), full.max);
                ui.scope_builder(UiBuilder::new().max_rect(rest), |ui| self.content(ui));
            });
        }

        // Things that float over the window: dialogs, pop-out drawings and the short message.
        dialogs::show(self, &ctx);
        let manuals = &self.manuals;
        let mut asked = Vec::new();
        self.popouts.retain_mut(|p| p.show(&ctx, manuals, &mut asked));
        for action in asked {
            self.apply(&ctx, action);
        }

        if let Some((text, at)) = &self.message {
            if at.elapsed().as_secs() < 4 {
                egui::Area::new(egui::Id::unique("message"))
                    .anchor(Align2::CENTER_BOTTOM, vec2(0.0, -46.0))
                    .order(egui::Order::Foreground)
                    .show(&ctx, |ui| {
                        egui::Frame::new()
                            .fill(theme::NIGHT)
                            .corner_radius(6)
                            .inner_margin(egui::Margin::symmetric(16, 10))
                            .show(ui, |ui| {
                                ui.label(egui::RichText::new(text).color(Color32::WHITE));
                            });
                    });
                ctx.request_repaint_after(std::time::Duration::from_millis(300));
            } else {
                self.message = None;
            }
        }
        // Android's Back key (and a keyboard's) goes back a page when nothing
        // on screen has used it to close itself.
        if ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::BrowserBack)) {
            if egui::Popup::is_any_open(&ctx) {
                egui::Popup::close_all(&ctx);
            } else if self.dialog.is_some() {
                self.dialog = None;
            } else if self.is_touch() {
                touch::back(self, &ctx);
            } else {
                self.step_history(&ctx, false);
            }
        }
        // Draw the focus outline, save settings if they changed, and close if asked.
        keys::outline(&ctx);
        if self.dirty && self.shot.is_none() {
            self.store.save(&self.data_dir);
            self.dirty = false;
        }
        if self.quit {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
        self.screenshot(&ctx);
    }
}

/// The icon shown on windows and the taskbar.
fn window_icon() -> Arc<egui::IconData> {
    let png = include_bytes!("../../assets/icon-256.png");
    Arc::new(eframe::icon_data::from_png_bytes(png).unwrap_or_default())
}

/// Opens the window and runs until it is closed.
pub fn run(options: Options, mut native: eframe::NativeOptions) -> eframe::Result {
    let quiet = options.screenshot.is_some();
    let mut viewport = egui::ViewportBuilder::default()
        .with_title("NexTM")
        // The size the window goes back to when it is un-maximised; it has to
        // fit a laptop screen.
        .with_inner_size(options.size.unwrap_or([1200.0, 700.0]))
        .with_min_inner_size([360.0, 360.0])
        .with_app_id("nextm")
        .with_icon(window_icon())
        .with_drag_and_drop(true);
    if quiet {
        viewport = viewport
            .with_active(false)
            .with_window_level(egui::WindowLevel::AlwaysOnBottom);
    } else if options.size.is_none() {
        viewport = viewport.with_maximized(true);
    }
    native.viewport = viewport;
    // Copies handed to other programs by runs that are over are cleared when the
    // folder for this run is made (see `export::handed_over_dir`).
    crate::export::sweep_old_handed_over();
    eframe::run_native(
        "NexTM",
        native,
        Box::new(move |cc| Ok(Box::new(App::new(&cc.egui_ctx, options)))),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn alt_and_a_letter_opens_that_menu() {
        let dir = std::env::temp_dir().join(format!("nextm-menu-{}", std::process::id()));
        let ctx = egui::Context::default();
        let options = Options { data_dir: Some(dir.clone()), ..Default::default() };
        let mut app = App::new(&ctx, options);
        // No window here, so the font pictures are thrown away.
        let mut frame = |input| {
            ctx.run_ui(input, |ui| app.menu(ui)).textures_delta.clear();
        };
        frame(egui::RawInput::default());
        assert!(!egui::Popup::is_any_open(&ctx));
        for key in [egui::Key::F, egui::Key::E, egui::Key::V, egui::Key::H] {
            let input = egui::RawInput {
                events: vec![egui::Event::Key {
                    key,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: egui::Modifiers::ALT,
                }],
                ..Default::default()
            };
            frame(input);
            assert!(egui::Popup::is_any_open(&ctx), "Alt+{key:?} opened nothing");
            egui::Popup::close_all(&ctx);
        }
        let _ = std::fs::remove_dir_all(dir);
    }
}
