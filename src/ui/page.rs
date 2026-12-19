//! One work package: the text on the right and, when it has figures, the
//! drawing pane beside it.

use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver, TryRecvError};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Instant;

use eframe::egui::{
    self, pos2, text::LayoutJob, vec2, Align, Color32, CursorIcon, FontId, Pos2, Rect, Sense,
    Shape, Stroke, StrokeKind, TextFormat, TextureHandle, TextureOptions, Ui, UiBuilder,
};

use crate::doc::{self, AlertKind, Block, IdKind, Link, Page, Part, Run, Table};
use crate::manual::{Manual, Target};
use crate::media::{self, spots};
use crate::package;
use crate::search;
use crate::store::CartItem;
use crate::walk::{self, Pick, Walk};

use super::keys::{self, Pane};
use super::theme::{self, Icon};
use super::viewer::{self, Hit, PopFrom, Viewer};
use super::{drawing_action, Action, Jump, Place, MISSING_LINK};

// ---- Sizes and colours of page text ----

/// The colour of page text.
const INK: Color32 = Color32::from_rgb(18, 18, 18);

/// Draws the change bar in the margin beside `block`, the text the page's current change
/// added or changed (MIL-STD-40051E 4.13.1.1). Resting the pointer on it, or holding a
/// finger on it, says what changed.
fn change_bar(ui: &mut Ui, i: usize, block: Rect, mark: &doc::ChangeMark, number: &str) {
    let bar = Rect::from_min_max(pos2(block.min.x - 12.0, block.min.y), pos2(block.min.x - 9.0, block.max.y));
    ui.painter().rect_filled(bar, 0, Color32::BLACK);
    let hit = Rect::from_min_max(pos2(bar.min.x - 4.0, bar.min.y), pos2(bar.max.x + 4.0, bar.max.y));
    let id = ui.scope_id().with(("change-bar", i));
    let response = ui.interact(hit, id, Sense::click());
    let said = if mark.comment.is_empty() {
        format!("Changed by change {number}")
    } else {
        format!("Change {number}: {}", mark.comment)
    };
    let said = if mark.change_ref.is_empty() { said } else { format!("{said}\n{}", mark.change_ref) };
    theme::named(&response, egui::accesskit::Role::Image, &format!("Change bar. {said}"));
    response.on_hover_text(said);
}
/// The original sets page text at 15 px; its pictures are at 125% scaling and
/// the window is drawn at 0.8, so that is 18.75 here.
const SIZE: f32 = 18.75;
/// Height of one line of page text, before scaling.
const LINE: f32 = 22.0;
/// Height of the control marking above a page.
const MARKING: f32 = 28.0;
/// How long the bar stays on a line a link jumped to, and its fading end.
const FLASH: f32 = 2.5;
/// How long a lit line takes to fade out, in seconds.
const FADE: f32 = 0.8;
/// The divider between drawing and text, which carries its four buttons.
const BAR: f32 = 30.0;
/// Text at least this wide lays parts out as a table: the original does from
/// 851 px of view (1064 here), less the margins at either side.
const PARTS_TABLE: f32 = 1000.0;

/// The width of the longest word in each column, as far as the first rows go.
fn column_mins(ui: &Ui, t: &Table, s: f32, n: usize) -> Vec<f32> {
    let mut mins = vec![54.0 * s; n];
    for (ri, row) in t.rows.iter().take(60).enumerate() {
        for cell in row.iter().filter(|c| c.span <= 1) {
            let min = &mut mins[cell.col.min(n - 1)];
            for block in &cell.blocks {
                let Block::Para { runs, .. } = block else { continue };
                for run in runs {
                    let font = if run.bold || ri < t.head {
                        theme::doc_bold(SIZE * s)
                    } else {
                        theme::doc_font(SIZE * s)
                    };
                    for word in run.text.split_inclusive(['-', ' ', '\n', '/', '_']) {
                        let word = word.trim_end();
                        if word.is_empty() {
                            continue;
                        }
                        let galley =
                            ui.painter().layout_no_wrap(word.to_string(), font.clone(), INK);
                        *min = min.max((galley.size().x + 15.0).min(240.0 * s));
                    }
                }
            }
        }
    }
    mins
}

/// The word `act_on` knows a choice from the viewer's right-click list by.
fn wish_word(w: viewer::Wish) -> &'static str {
    match w {
        viewer::Wish::Window => "window",
        viewer::Wish::Properties => "props",
    }
}

// ---- What the page is drawn with ----

/// A list of choices opened from the keyboard is ready for the arrow keys.
fn viewer_menu_keys(ctx: &egui::Context) {
    // A list of choices opened by keyboard is ready for the arrow keys.
    if ctx.input(|i| i.key_pressed(egui::Key::Enter) || i.key_pressed(egui::Key::Space)) {
        keys::menu_opened(ctx);
    }
}

/// What the page view needs from the rest of the program for one frame: the manual, its
/// path, text size, chosen configuration, search words, and the drawing layout.
pub struct Env<'a> {
    pub manual: &'a Arc<Manual>,
    pub path: &'a Path,
    pub scale: f32,
    pub active: Option<&'a HashSet<String>>,
    /// Search words to highlight.
    pub marks: Option<&'a (Vec<String>, bool)>,
    /// Figures are drawn inside the text, not beside it.
    pub inline: bool,
    /// Drawing and text sit one above the other.
    pub stacked: bool,
    /// The drawing is on the right (or underneath).
    pub swapped: bool,
    /// Links are underlined, and purple once followed (MIL-STD-40051E A.5.1.8).
    pub standard_links: bool,
}

thread_local! {
    /// The links followed so far in this run, by manual and place. Kept for the run only.
    static FOLLOWED: std::cell::RefCell<HashSet<String>> = std::cell::RefCell::new(HashSet::new());
}

/// What names a link for the "followed" colour: the manual and where the link goes.
fn link_key(path: &Path, link: &Link) -> String {
    format!("{}|{link:?}", path.display())
}

/// Whether the link with this key has been followed.
fn followed(key: &str) -> bool {
    FOLLOWED.with(|f| f.borrow().contains(key))
}

/// Remembers that the link with this key has been followed.
fn follow_noted(key: String) {
    FOLLOWED.with(|f| f.borrow_mut().insert(key));
}

/// The colour of a link: blue, purple once followed if the standard look is on.
fn link_colour(env: &Env, key: &str) -> Color32 {
    if env.standard_links && followed(key) {
        theme::VISITED
    } else {
        theme::LINK
    }
}

/// A line being highlighted after a jump to it.
#[derive(Default)]
struct Open {
    /// The answers this was worked out from.
    of: Walk,
    branches: HashSet<String>,
    gates: HashSet<u32>,
    /// An end of the logic tree is on show.
    ended: bool,
}

/// A line lit up after a jump: where it is, when it started, and whether the view has
/// scrolled to it yet. It fades away.
struct Flash {
    /// The element id the line starts at, or a block number.
    anchor: String,
    block: Option<usize>,
    since: Instant,
    /// Not scrolled to yet.
    scroll: bool,
}

/// A figure drawn inside the text.
enum Art {
    Loading(Receiver<Option<(egui::ColorImage, viewer::Words, Vec<spots::Spot>)>>),
    Ready(TextureHandle, viewer::Words, Vec<spots::Spot>),
    Failed,
}

/// "Find on this page".
#[derive(Default)]
struct Find {
    open: bool,
    focus: bool,
    text: String,
    /// Every match: the block it is in, and which one of that block's it is.
    hits: Vec<(usize, usize)>,
    at: usize,
    /// While the block holding the current match is drawn, how many of its
    /// matches come before that one.
    left: Option<usize>,
    /// Frames left in which to bring the current match into view.
    scroll: u8,
    /// The text from the current match onwards, as drawn, and where.
    #[cfg(test)]
    shown: Option<(String, Rect)>,
}

impl Find {
    /// What is looked for, lower-cased, once there is enough of it.
    fn word(&self) -> Option<String> {
        let word = self.text.trim().to_ascii_lowercase();
        (word.len() > 1).then_some(word)
    }

    /// Go past `n` matches; if the current one is among them, say which.
    fn pass(&mut self, n: usize) -> Option<usize> {
        let left = self.left?;
        self.left = left.checked_sub(n);
        (left < n).then_some(left)
    }
}

// ---- The state of one open page ----

/// Everything one open page remembers while it is on screen: the built page, scroll place,
/// the drawing pane and its sheet, find-on-page, answers to troubleshooting questions, and
/// pictures already loaded.
pub struct PageState {
    pub page: Arc<Page>,
    pub doc: u32,
    /// The first block on screen, for the contents list's place marker.
    pub top_block: usize,
    /// Measured block heights, used to skip drawing what is off screen.
    heights: Vec<Option<f32>>,
    rows: HashMap<(usize, usize), f32>,
    layout: (u32, u32),
    anchors: HashMap<String, usize>,
    figure: usize,
    sheet: usize,
    /// The drawing pane stays closed until a click asks for something to be
    /// shown in it (a figure link, a picture, an item number). After that it
    /// keeps what it shows until another is picked: scrolling the text never
    /// opens it or changes it.
    reached: bool,
    /// A side pushed out of view: `Some(true)` the left (or top) one.
    collapsed: Option<bool>,
    /// Touch layout: the drawing fills the page, the text hidden behind it.
    full: bool,
    /// Where the divider sits, from the left or top.
    split: f32,
    /// The narrowest each column of a table may be, and the text size then.
    column_mins: HashMap<usize, (f32, Vec<f32>)>,
    /// A table's header rows were drawn again at the top of the page in the last frame.
    #[cfg(test)]
    sticky_head: bool,
    /// Where the arrow beside the link to the open file belongs.
    file_mark: Option<f32>,
    /// The open list of sheets of an item drawn on several, and that item.
    sheets_of: Option<viewer::Menu>,
    sheets_item: String,
    /// Parts whose supplemental lines have been put away.
    folded: HashSet<usize>,
    /// A file a link asked for, shown where the drawings go.
    file: Option<FilePane>,
    /// Copied from `Env` each time the page is drawn.
    inline: bool,
    swapped: bool,
    flash: Option<Flash>,
    /// The next block drawn is the flashing line.
    armed: bool,
    /// The block drawn just before this one was an opening applicability tag.
    after_start_tag: bool,
    /// Where the flashing line was drawn.
    flash_line: Option<Rect>,
    art: HashMap<usize, Art>,
    /// The choices of a place on an in-line drawing that leads several ways,
    /// and which drawing it was opened on.
    menu: Option<viewer::Menu>,
    menu_on: usize,
    /// The list that a right-click on a link or picture opens, and the file
    /// it was opened on.
    file_menu: Option<viewer::Menu>,
    file_menu_for: Option<Offer>,
    /// On a touch screen, the word that was held down and the paragraph it is in; the list
    /// above then also offers to copy and search them.
    text_pick: Option<(String, String)>,
    /// The id or callout number lit up on the drawing.
    callout: Option<String>,
    viewer: Viewer,
    target: Option<usize>,
    /// A table in which the first searched-for word is to be brought into view.
    seek: Option<usize>,
    /// Block marked with the position arrow, and when it was chosen.
    marker: Option<(usize, Instant)>,
    find: Find,
    /// The answers given on a troubleshooting page. The window keeps them, so
    /// they are still there on coming back from a linked procedure.
    pub walk: Arc<Mutex<Walk>>,
    /// What those answers have opened.
    open: Open,
    /// Typed readings and ticked boxes not yet sent.
    typed: HashMap<u32, String>,
    ticked: HashMap<u32, Vec<bool>>,
    textures: HashMap<usize, Option<TextureHandle>>,
    /// Where links were drawn, and whether a highlighted line was.
    #[cfg(test)]
    pub link_spots: Vec<(Rect, Link)>,
    #[cfg(test)]
    pub flash_drawn: bool,
}

/// A PDF or other file shown in the side pane instead of a figure.
struct FilePane {
    entry: usize,
    /// Opened on the first frame that draws it.
    view: Option<viewer::PdfView>,
    /// For a picture that is not one of the page's figures.
    art: Viewer,
}

/// What a right-click was on: a link, a file, or both.
struct Offer {
    file: Option<FileRef>,
    link: Option<Link>,
}

/// A file of the manual that a link or a picture leads to.
#[derive(Clone)]
struct FileRef {
    entry: usize,
    /// The figure and sheet of this page it is, if it is one.
    figure: Option<(usize, usize)>,
    title: String,
}

/// Where inline drawing happens.
#[derive(Clone, Copy)]
struct Ctx {
    /// Top-level block number.
    top: usize,
    /// Inside a table cell or box: tighter spacing.
    compact: bool,
}

impl PageState {
    /// Starts the state for a freshly built page.
    pub fn new(page: Page, doc: u32) -> PageState {
        let mut anchors = HashMap::new();
        for (i, b) in page.blocks.iter().enumerate() {
            collect_anchors(b, i, &mut anchors);
        }
        let n = page.blocks.len();
        let mut state = PageState {
            page: Arc::new(page),
            doc,
            top_block: 0,
            heights: vec![None; n],
            rows: HashMap::new(),
            layout: (0, 0),
            anchors,
            figure: 0,
            sheet: 0,
            reached: false,
            collapsed: None,
            full: false,
            // Where the original puts the divider beside a drawing.
            split: 0.4912,
            file: None,
            column_mins: HashMap::new(),
            #[cfg(test)]
            sticky_head: false,
            file_mark: None,
            sheets_of: None,
            sheets_item: String::new(),
            folded: HashSet::new(),
            inline: false,
            swapped: false,
            flash: None,
            armed: false,
            after_start_tag: false,
            flash_line: None,
            art: HashMap::new(),
            menu: None,
            menu_on: 0,
            file_menu: None,
            file_menu_for: None,
            text_pick: None,
            callout: None,
            viewer: Viewer::default(),
            target: None,
            seek: None,
            marker: None,
            find: Find::default(),
            walk: Arc::default(),
            open: Open::default(),
            typed: HashMap::new(),
            ticked: HashMap::new(),
            textures: HashMap::new(),
            #[cfg(test)]
            link_spots: Vec::new(),
            #[cfg(test)]
            flash_drawn: false,
        };
        state.reopen();
        state
    }

    /// Carry on with the answers already given on this page.
    pub fn resume(&mut self, walk: Arc<Mutex<Walk>>) {
        self.walk = walk;
        self.reopen();
    }

    /// Locks the troubleshooting walk (a poisoned lock is still usable).
    fn walked(&self) -> MutexGuard<'_, Walk> {
        self.walk.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Whether the page leads the reader through answers.
    pub fn guided(&self) -> bool {
        !self.page.flow.tests.is_empty()
            || self.page.blocks.iter().any(|b| match b {
                Block::Test(t) => !t.answers.is_empty() || t.end,
                _ => false,
            })
    }

    /// Work out what the answers have opened, after any change to them.
    fn reopen(&mut self) {
        let page = self.page.clone();
        let tree: Vec<walk::Branch> = page
            .blocks
            .iter()
            .filter_map(|b| match b {
                Block::Test(t) => Some(walk::Branch {
                    id: &t.id,
                    origin: t.origin,
                    end: t.end,
                    leads: t.answers.iter().map(|a| a.to.as_str()).collect(),
                }),
                _ => None,
            })
            .collect();
        let of = self.walked().clone();
        let branches: HashSet<String> =
            walk::open_branches(&tree, &of).into_iter().map(str::to_string).collect();
        let gates = walk::open_gates(&page.flow, &of);
        let ended = tree.iter().any(|b| b.end && branches.contains(b.id));
        self.open = Open { of, branches, gates, ended };
        self.heights.fill(None);
        self.rows.clear();
    }

    /// Whether a block is on show with the answers given so far.
    fn shows(&self, b: &Block) -> bool {
        if self.walked().all {
            return true;
        }
        match b {
            Block::Test(t) => self.open.branches.contains(&t.id),
            Block::Gate { gate: walk::AFTER_END, .. } => self.open.ended,
            Block::Gate { gate, .. } => self.open.gates.contains(gate),
            Block::Ask(a) => self.open.gates.contains(&a.gate),
            _ => true,
        }
    }

    /// Whether the line with this id is somewhere the answers have not opened.
    fn hidden(&self, b: &Block, id: &str) -> Option<bool> {
        let among = |v: &[Block]| v.iter().find_map(|b| self.hidden(b, id));
        let found = match b {
            Block::Anchor(a) => (a == id).then_some(false),
            Block::Alert { body, .. } | Block::Boxed(body) | Block::Gate { body, .. } => among(body),
            Block::Test(t) => among(&t.body),
            Block::Table(t) => t.rows.iter().flatten().find_map(|c| among(&c.blocks)),
            Block::Tracks { id: track, automated, manual } => {
                let auto = manual.is_empty() || self.walked().automated.contains(track);
                among(automated)
                    .map(|h| h || !auto)
                    .or_else(|| among(manual).map(|h| h || auto))
            }
            _ => None,
        };
        found.map(|h| h || !self.shows(b))
    }

    /// Show every step, for a jump or a search into one not yet reached.
    pub fn show_all(&mut self, all: bool) {
        let changed = std::mem::replace(&mut self.walked().all, all) != all;
        if changed {
            self.reopen();
        }
    }

    /// How many branches and gates are open, for tests and the status line.
    #[cfg(test)]
    pub fn open_count(&self) -> (usize, usize) {
        (self.open.branches.len(), self.open.gates.len())
    }

    /// Records an answer to a troubleshooting question, or takes it back when `pick` is none.
    pub fn answer(&mut self, key: &str, pick: Option<Pick>) {
        match pick {
            Some(pick) => self.walked().answer(key, pick),
            None => self.walked().undo(key),
        }
        self.reopen();
    }

    /// True if the page has a parts list (so the spreadsheet button is shown).
    pub fn has_parts(&self) -> bool {
        self.page.blocks.iter().any(|b| matches!(b, Block::Part(_)))
    }

    /// True while something is still loading, so the program keeps redrawing.
    pub fn busy(&self) -> bool {
        self.viewer.busy()
            || self.art.values().any(|a| matches!(a, Art::Loading(_)))
            || self.file.as_ref().is_some_and(|f| f.view.as_ref().is_none_or(|v| v.busy()))
    }

    /// Which sheet of the figure the pane shows.
    #[cfg(test)]
    pub fn shown_sheet(&self) -> usize {
        self.sheet
    }

    /// Which figure the drawing pane shows.
    #[cfg(test)]
    pub fn shown_figure(&self) -> usize {
        self.figure
    }

    /// The package entry shown beside the text, if a link opened one.
    #[cfg(test)]
    pub fn open_entry(&self) -> Option<usize> {
        self.file.as_ref().map(|f| f.entry)
    }

    /// Shows a file (PDF and so on) in the side pane, unless it is already there.
    fn open_file(&mut self, entry: usize) {
        if self.file.as_ref().is_some_and(|f| f.entry == entry) {
            self.reveal_figure();
            return;
        }
        self.hold_place();
        self.file = Some(FilePane { entry, view: None, art: Viewer::default() });
        self.reveal_figure();
    }

    /// Whether a table's header rows were drawn again at the top of the page since it opened.
    #[cfg(test)]
    pub fn sticky_head(&self) -> bool {
        self.sticky_head
    }

    /// Whether the pane beside the text is open.
    #[cfg(test)]
    pub fn pane_open(&self) -> bool {
        self.file.is_some() || (self.has_graphics() && self.reached)
    }

    /// The drawing's zoom, position and turn, and its rectangle on screen.
    #[cfg(test)]
    pub fn drawing(&self) -> ((f32, egui::Vec2, u8), Rect) {
        self.viewer.state()
    }

    /// Where links and hot spots were drawn, for tests.
    #[cfg(test)]
    pub fn places(&self) -> &[(Rect, Option<Hit>)] {
        &self.viewer.placed
    }

    /// The callout chosen in the drawing, for tests.
    #[cfg(test)]
    pub fn chosen(&self) -> Option<&str> {
        self.callout.as_deref()
    }

    /// Whether the title bar offers "Display in-line figures".
    pub fn has_figures(&self) -> bool {
        self.page.figure_tool
    }

    /// The id of the line being highlighted, if any.
    #[cfg(test)]
    pub fn flashing(&self) -> Option<&str> {
        self.flash.as_ref().map(|f| f.anchor.as_str())
    }

    /// Keep the reader's place when the layout is about to change.
    pub fn hold_place(&mut self) {
        if self.top_block > 0 {
            self.target = Some(self.top_block);
        }
    }

    // ---- Find on this page ----

    /// Opens the find bar and puts the cursor in it.
    pub fn open_find(&mut self) {
        self.find.open = true;
        self.find.focus = true;
    }

    /// Open "find on this page" with these words and go to the first match.
    pub fn find_words(&mut self, words: &str) {
        self.find.open = true;
        self.find.text = words.to_string();
        self.update_find();
    }

    /// The next (or previous) match of "find on this page".
    pub fn find_again(&mut self, step: i64) {
        if !self.find.open {
            self.open_find();
            return;
        }
        let n = self.find.hits.len() as i64;
        if n > 0 {
            self.find.at = (self.find.at as i64 + step).rem_euclid(n) as usize;
            self.show_hit();
        }
    }

    /// Runs after the find word changes: reveals hidden steps that hold it, recounts, and moves on.
    fn update_find(&mut self) {
        // A word can be in a step the answers have not reached.
        if self.find.word().is_some() && self.guided() {
            self.show_all(true);
        }
        self.count_hits();
        self.find.at = 0;
        self.show_hit();
    }

    /// Counts the blocks that contain the find word.
    fn count_hits(&mut self) {
        let mut hits = Vec::new();
        if let Some(word) = self.find.word() {
            for (i, block) in self.page.blocks.iter().enumerate() {
                let n = matches_in(&self.page, block, self.folded.contains(&i), &word);
                hits.extend((0..n).map(|k| (i, k)));
            }
        }
        self.find.at = self.find.at.min(hits.len().saturating_sub(1));
        self.find.hits = hits;
    }

    /// Bring the current match into view.
    fn show_hit(&mut self) {
        let Some(&(block, _)) = self.find.hits.get(self.find.at) else { return };
        self.jump_to(block);
        // Not to the top of its block: the word itself is scrolled to when it
        // is drawn, which matters in a long table. A few frames, as a drawing
        // pane opening can move it.
        self.target = None;
        self.find.scroll = 3;
    }

    /// The match the reader is on and the text after it, as drawn, and where.
    #[cfg(test)]
    pub fn found(&self) -> Option<(String, Rect)> {
        self.find.shown.clone()
    }

    // ---- Figures and the drawing pane ----

    /// True if any figure on the page has a drawing that could be shown.
    fn has_graphics(&self) -> bool {
        self.page.figures.iter().any(|f| f.sheets.iter().any(|s| s.1.is_some()))
    }

    /// True if this figure has a drawing that could be shown.
    fn has_graphic(&self, figure: usize) -> bool {
        self.page.figures.get(figure).is_some_and(|f| f.sheets.iter().any(|s| s.1.is_some()))
    }

    /// Puts a figure's sheet in the pane (and opens the pane), if it has a drawing.
    fn show_figure(&mut self, figure: usize, sheet: usize) {
        if !self.has_graphic(figure) {
            return;
        }
        self.open_in_pane(figure, sheet);
        if self.inline {
            self.flash_figure(figure);
        }
    }

    /// Take the text to a figure's line and light it up.
    fn flash_figure(&mut self, figure: usize) {
        let at = self.page.blocks.iter().position(|b| matches!(b, Block::Figure(f) if *f == figure));
        if let Some(i) = at {
            self.jump_to(i);
            self.flash = Some(Flash {
                anchor: String::new(),
                block: Some(i),
                since: Instant::now(),
                scroll: true,
            });
        }
    }

    /// The figure and sheet an element id names, if it names one.
    fn figure_of_id(&self, id: &str) -> Option<(usize, usize)> {
        self.page.figures.iter().enumerate().find_map(|(f, fig)| {
            if fig.id == id {
                Some((f, 0))
            } else {
                fig.sheet_ids.iter().position(|s| s == id).map(|s| (f, s))
            }
        })
    }

    /// Go to what an element id names, as a link to it does: a figure or one
    /// of its sheets is shown in the pane and its line lights up; any other
    /// line lights up where it is.
    fn go_to_id(&mut self, id: &str) {
        if let Some((f, s)) = self.figure_of_id(id) {
            self.show_figure(f, s);
            if !self.inline && !self.anchors.contains_key(id) {
                self.flash_figure(f);
                return;
            }
        }
        self.flash_to(id);
    }

    /// Put a drawing in the pane beside the text, opening the pane if it was
    /// shut. The text keeps its place.
    fn open_in_pane(&mut self, figure: usize, sheet: usize) {
        if !self.has_graphic(figure) {
            return;
        }
        if self.file.is_none() && !self.reached {
            self.hold_place();
        }
        self.figure = figure;
        self.sheet = sheet;
        self.reached = true;
        self.file = None;
        self.reveal_figure();
    }

    /// Which sheet of a figure a file is.
    fn sheet_in(&self, figure: usize, entry: usize) -> usize {
        self.page
            .figures
            .get(figure)
            .and_then(|f| f.sheets.iter().position(|s| s.1 == Some(entry)))
            .unwrap_or(0)
    }

    /// The file of the manual behind an entry number, as a figure of this page
    /// when it is one.
    fn file_ref(&self, env: &Env, entry: usize) -> Option<FileRef> {
        let e = env.manual.pkg.entries.get(entry)?;
        match self.sheet_of(entry) {
            Some((f, s)) => {
                let fig = &self.page.figures[f];
                Some(FileRef {
                    entry,
                    figure: Some((f, s)),
                    title: format!("Figure {}. {}", fig.number, fig.title),
                })
            }
            None => Some(FileRef {
                entry,
                figure: None,
                title: package::file_name(&e.path).to_string(),
            }),
        }
    }

    /// The file a link leads to, if it leads to one.
    fn file_of(&self, env: &Env, link: &Link) -> Option<FileRef> {
        let of_figure = |f: usize| {
            let fig = self.page.figures.get(f)?;
            let entry = fig.sheets.iter().find_map(|s| s.1)?;
            self.file_ref(env, entry)
        };
        match link {
            Link::Figure(f) => of_figure(*f),
            Link::Anchor(id) | Link::Callout { figure: id, .. } => {
                of_figure(self.page.figures.iter().position(|f| &f.id == id)?)
            }
            Link::File(entry) => self.file_ref(env, *entry),
            Link::Doc { doc, .. } => {
                let d = env.manual.index.docs.get(*doc as usize)?;
                self.file_ref(env, env.manual.pkg.find(&d.path)?)
            }
            Link::Url(_) => None,
        }
    }

    /// Where a file is inside the manual, as the person is shown it.
    fn package_path(env: &Env, entry: usize) -> Option<String> {
        let e = env.manual.pkg.entries.get(entry)?;
        Some(format!("package:///{}", e.path.replace('\\', "/")))
    }

    /// Where a link leads inside the manual.
    fn link_path(&self, env: &Env, link: &Link) -> Option<String> {
        if let Some(file) = self.file_of(env, link) {
            return Self::package_path(env, file.entry);
        }
        match link {
            Link::Anchor(_) => {
                let d = env.manual.index.docs.get(self.doc as usize)?;
                Some(format!("package:///{}", d.path.replace('\\', "/")))
            }
            _ => None,
        }
    }

    /// Whether a link carries the reader to another page, so that a new tab
    /// is the page itself, opened as a click on the link would open it.
    fn is_page_link(&self, link: &Link, file: &Option<FileRef>) -> bool {
        match link {
            Link::Doc { .. } | Link::File(_) => true,
            Link::Callout { .. } => file.is_none(),
            _ => false,
        }
    }

    /// Open the list of choices a right-click on a link or a picture gives.
    fn offer(&mut self, env: &Env, at: Pos2, file: Option<FileRef>, link: Option<Link>) {
        let path = file
            .as_ref()
            .and_then(|f| env.manual.pkg.entries.get(f.entry))
            .map(|e| e.path.clone());
        let picture = path.as_deref().is_some_and(media::is_picture);
        let pdf = path.as_deref().is_some_and(|p| package::extension(p) == "pdf");
        let mut choices = Vec::new();
        if file.as_ref().is_some_and(|f| f.figure.is_some()) || picture || pdf {
            choices.push(("Open in the side pane".to_string(), "pane".to_string()));
        }
        if picture {
            choices.push(("Open in a new pop-out window".to_string(), "window".to_string()));
        }
        if picture || pdf || link.as_ref().is_some_and(|l| self.is_page_link(l, &file)) {
            choices.push(("Open in a new tab".to_string(), "tab".to_string()));
        }
        if file.is_some() {
            choices.push(("Properties…".to_string(), "props".to_string()));
        }
        if let Some((word, _)) = &self.text_pick {
            if !word.is_empty() {
                choices.push((format!("Copy “{word}”"), "copy-word".to_string()));
            }
            choices.push(("Copy this paragraph".to_string(), "copy-paragraph".to_string()));
            choices.push(("Select text…".to_string(), "select".to_string()));
            if !word.is_empty() {
                choices.push((format!("Find “{word}” on this page"), "find".to_string()));
                choices.push((format!("Search the manual for “{word}”"), "search".to_string()));
            }
            choices.push(("Add a note to this page…".to_string(), "note".to_string()));
        }
        if choices.is_empty() {
            return;
        }
        self.file_menu = Some(viewer::Menu::new(at, choices));
        self.file_menu_for = Some(Offer { file, link });
    }

    /// The list of choices, if open: do the one picked.
    fn file_choice(&mut self, env: &Env, ctx: &egui::Context, actions: &mut Vec<Action>) {
        let Some(Hit::Link(choice)) = viewer::choose(ctx, &mut self.file_menu) else {
            if self.file_menu.is_none() {
                self.file_menu_for = None;
            }
            return;
        };
        if let Some(offer) = self.file_menu_for.take() {
            self.act_on(env, &offer, &choice, actions);
        }
    }

    /// Do what was asked: "pane", "window", "tab" or "props".
    fn act_on(&mut self, env: &Env, offer: &Offer, what: &str, actions: &mut Vec<Action>) {
        let manual = env.path.to_path_buf();
        if matches!(what, "copy-word" | "copy-paragraph" | "select" | "find" | "search" | "note") {
            if let Some((word, paragraph)) = self.text_pick.take() {
                match what {
                    "copy-word" => actions.push(Action::Copy(word)),
                    "copy-paragraph" => actions.push(Action::Copy(paragraph)),
                    "select" => actions.push(Action::SelectText(paragraph)),
                    "find" => self.find_words(&word),
                    "note" => actions.push(Action::NewNote),
                    _ => actions.push(Action::SearchFor(word)),
                }
            }
            return;
        }
        if what == "tab" {
            // A link opens as it would from a click with Ctrl held; a picture
            // or PDF with no page behind it is shown by itself.
            match (&offer.link, &offer.file) {
                (Some(l), file) if self.is_page_link(l, file) => {
                    self.follow(env, l, true, actions)
                }
                (_, Some(f)) => actions.push(Action::NewTab(
                    Place::File { manual, entry: f.entry },
                    Jump::Top,
                )),
                _ => {}
            }
            return;
        }
        let Some(file) = &offer.file else { return };
        let entry = file.entry;
        match what {
            "pane" => match file.figure {
                Some((f, s)) => self.open_in_pane(f, s),
                None => self.open_file(entry),
            },
            "window" => actions.push(Action::PopOut {
                manual,
                entry,
                from: file.figure.and_then(|(f, _)| self.pop_from(env, f)),
                title: file.title.clone(),
            }),
            _ => actions.push(Action::Properties { manual, entry }),
        }
    }

    /// Whether the drawing's side of the divider is the first one.
    fn figure_first(&self) -> bool {
        !self.swapped
    }

    /// Bring the drawing back if its side was pushed out of view.
    fn reveal_figure(&mut self) {
        if self.collapsed == Some(self.figure_first()) {
            self.collapsed = None;
        }
    }

    /// Where a part of the page that the contents list names begins: by its
    /// element id, else by its heading.
    pub fn part_block(&self, anchor: &str, title: &str) -> Option<usize> {
        self.anchors.get(anchor).copied().or_else(|| {
            let wanted = title.rsplit(" - ").next().unwrap_or(title);
            self.page
                .sections
                .iter()
                .find(|s| s.title.eq_ignore_ascii_case(title) || s.title.eq_ignore_ascii_case(wanted))
                .map(|s| s.block)
        })
    }

    /// Go to the line with this element id and light it up for a moment.
    fn flash_to(&mut self, id: &str) {
        let Some(&i) = self.anchors.get(id) else { return };
        if self.page.blocks.get(i).and_then(|b| self.hidden(b, id)) == Some(true) {
            self.show_all(true);
        }
        self.jump_to(i);
        self.flash = Some(Flash {
            anchor: id.to_string(),
            block: None,
            since: Instant::now(),
            scroll: true,
        });
    }

    /// Scrolls to a block and lights its line, opening hidden steps first when needed.
    fn jump_to(&mut self, block: usize) {
        // An id stands just before the step it names.
        let named = self.page.blocks.iter().skip(block).find(|b| !matches!(b, Block::Anchor(_)));
        if named.is_some_and(|b| !self.shows(b)) {
            self.show_all(true);
        }
        self.target = Some(block);
        self.marker = Some((block, Instant::now()));
        self.flash = None;
    }

    /// Resolve a requested position.
    fn take_jump(&mut self, env: &Env, jump: Jump) -> bool {
        match jump {
            Jump::Stay => {}
            Jump::Top => return true,
            Jump::Block(b) => {
                let b = b as usize;
                // A search result may be in a step not yet reached.
                if env.marks.is_some() && self.guided() {
                    self.show_all(true);
                }
                // A configuration filter shifts block numbers: look for the words.
                let ok = |i: usize| {
                    env.marks.is_none_or(|(w, phrase)| {
                        !search::highlight(&block_text(&self.page, &self.page.blocks[i]), w, *phrase)
                            .is_empty()
                    })
                };
                let found = if b < self.page.blocks.len() && ok(b) {
                    Some(b)
                } else {
                    (0..self.page.blocks.len()).find(|&i| env.marks.is_some() && ok(i))
                };
                if let Some(i) = found {
                    if i == 0 {
                        return true;
                    }
                    self.jump_to(i);
                    // A table can be thousands of rows long: go to the word
                    // that was searched for, not just to the table.
                    if env.marks.is_some() && matches!(self.page.blocks[i], Block::Table(_)) {
                        self.target = None;
                        self.seek = Some(i);
                        self.find.scroll = 3;
                    }
                }
            }
            Jump::Part { anchor, title } => match self.part_block(&anchor, &title) {
                Some(i) if i > 0 => self.jump_to(i),
                _ => return true,
            },
            Jump::Anchor(id) => self.go_to_id(&id),
            Jump::Drawing { entry, spot } => {
                if let Some((f, sheet)) = self.sheet_of(entry) {
                    self.show_figure(f, sheet);
                    self.callout = spot;
                    let at = self
                        .page
                        .blocks
                        .iter()
                        .position(|b| matches!(b, Block::Figure(g) if *g == f));
                    match at {
                        Some(i) if i > 0 => self.jump_to(i),
                        _ => return true,
                    }
                }
            }
            Jump::Callout { figure, label } => {
                if let Some(f) = self.page.figures.iter().position(|f| f.id == figure) {
                    self.show_figure(f, 0);
                    self.go_to_callout(f, &label);
                    self.callout = Some(label);
                }
            }
        }
        false
    }

    /// The figure and sheet that a package file is drawn on, if it is on this page.
    fn sheet_of(&self, entry: usize) -> Option<(usize, usize)> {
        self.page.figures.iter().enumerate().find_map(|(f, fig)| {
            fig.sheets.iter().position(|s| s.1 == Some(entry)).map(|s| (f, s))
        })
    }

    /// Go to what the text says about a callout number: its parts entry, or
    /// its table row.
    fn go_to_callout(&mut self, figure: usize, label: &str) {
        let number = spots::trim_zeros(label);
        let page = self.page.clone();
        let from = page
            .blocks
            .iter()
            .position(|b| matches!(b, Block::Figure(f) if *f == figure))
            .unwrap_or(0);
        let is_it = |i: &usize| {
            matches!(&page.blocks[*i], Block::Part(p) if spots::trim_zeros(&p.item) == number)
        };
        if let Some(i) = (from..page.blocks.len()).chain(0..from).find(is_it) {
            self.jump_to(i);
            return;
        }
        let row = page.figures.get(figure).and_then(|f| {
            f.rows.iter().find(|r| spots::trim_zeros(&r.0) == number).map(|r| r.1.clone())
        });
        if let Some(id) = row {
            self.flash_to(&id);
        }
    }

    /// Something on a drawing of this page was clicked.
    fn hit(&mut self, env: &Env, figure: usize, entry: usize, hit: Hit, actions: &mut Vec<Action>) {
        let href = match hit {
            Hit::Callout(label) => {
                // Clicking a number on a picture in the text shows it in the pane.
                let sheet = self.sheet_in(figure, entry);
                self.open_in_pane(figure, sheet);
                self.figure = figure;
                self.go_to_callout(figure, &label);
                self.callout = Some(label);
                return;
            }
            Hit::Link(href) => href,
        };
        match env.manual.drawing_link(entry, &href) {
            Some(Target::Page(doc, id)) if doc == self.doc => match id {
                Some(id) => self.follow(env, &Link::Anchor(id), false, actions),
                None => self.target = Some(0),
            },
            Some(Target::Drawing(to, spot)) => match self.sheet_of(to) {
                Some((f, sheet)) => {
                    self.show_figure(f, sheet);
                    self.callout = spot;
                }
                // Its page is this one, but a chosen configuration hides it.
                None if env.manual.doc_showing(to) == Some(self.doc) => {
                    let place = Place::File { manual: env.path.to_path_buf(), entry: to };
                    actions.push(Action::Go(place, Jump::Drawing { entry: to, spot }));
                }
                None => actions.push(drawing_action(env.manual, env.path, Target::Drawing(to, spot))),
            },
            Some(target) => actions.push(drawing_action(env.manual, env.path, target)),
            None => actions.push(Action::Message(MISSING_LINK.into())),
        }
    }

    /// What a drawing taken out of this page remembers about it.
    fn pop_from(&self, env: &Env, figure: usize) -> Option<PopFrom> {
        let fig = self.page.figures.get(figure)?;
        Some(PopFrom {
            doc: env.manual.index.docs.get(self.doc as usize)?.path.clone(),
            figure: fig.id.clone(),
            callouts: callout_numbers(fig),
            sheets: fig.sheets.iter().map(|s| s.1).collect(),
            labels: fig.sheet_labels.clone(),
            total: fig.sheet_total.clone(),
        })
    }

    /// Every (figure, sheet) an item is drawn on, in the order it names them.
    fn drawn_on(&self, ids: &[String]) -> Vec<(usize, usize)> {
        let mut out = Vec::new();
        for id in ids.iter().filter(|id| !id.is_empty()) {
            let at = self.page.figures.iter().enumerate().find_map(|(f, fig)| {
                if fig.id == *id {
                    Some((f, 0))
                } else {
                    fig.sheet_ids.iter().position(|s| s == id).map(|s| (f, s))
                }
            });
            if let Some(at) = at.filter(|a| self.has_graphic(a.0) && !out.contains(a)) {
                out.push(at);
            }
        }
        out
    }

    /// Show a part's item on its drawing, asking which when there are several.
    fn show_item(&mut self, ctx: &egui::Context, p: &Part, at: Pos2) {
        let places = self.drawn_on(&p.drawings);
        match places.as_slice() {
            [] => {
                self.callout = Some(p.item.clone());
                // Clicking the item number asks for the drawing.
                if self.has_graphics() && self.file.is_none() && !self.reached {
                    self.hold_place();
                    self.reached = true;
                }
                self.reveal_figure();
            }
            &[(figure, sheet)] => {
                self.show_figure(figure, sheet);
                self.callout = Some(p.item.clone());
            }
            _ => {
                let figures = places.iter().any(|x| x.0 != places[0].0);
                let choices = places
                    .iter()
                    .map(|&(f, s)| {
                        let sheet = format!("Sheet {}", self.page.figures[f].sheet_name(s));
                        let label = match figures {
                            true => format!("Figure {}, {sheet}", self.page.figures[f].number),
                            false => sheet,
                        };
                        (label, format!("{f}:{s}"))
                    })
                    .collect();
                self.sheets_item = p.item.clone();
                self.sheets_of = Some(viewer::Menu::new(at, choices));
                viewer_menu_keys(ctx);
            }
        }
    }

    /// The list of sheets, if open: go to the one picked.
    fn sheet_choice(&mut self, ctx: &egui::Context) {
        let Some(Hit::Link(choice)) = viewer::choose(ctx, &mut self.sheets_of) else { return };
        let Some((f, s)) = choice.split_once(':') else { return };
        if let (Ok(figure), Ok(sheet)) = (f.parse(), s.parse()) {
            self.show_figure(figure, sheet);
            self.callout = Some(self.sheets_item.clone());
        }
    }

// ---- Drawing the page ----

    /// Draws the page for one frame: the text, the drawing pane and the divider between them,
    /// and reports clicks as actions for the rest of the program.
    pub fn show(&mut self, ui: &mut Ui, env: &Env, jump: Jump, actions: &mut Vec<Action>) {
        #[cfg(test)]
        self.link_spots.clear();
        self.inline = env.inline;
        self.swapped = env.swapped;
        // The same page in another tab may have been answered since.
        if *self.walked() != self.open.of {
            self.reopen();
        }
        let to_top = self.take_jump(env, jump);
        let mut area = ui.max_rect();
        // The control marking runs across the top of the page.
        if !self.page.marking.is_empty() {
            let band = Rect::from_min_size(area.min, vec2(area.width(), MARKING));
            ui.painter().rect_filled(band, 0, theme::CUI);
            ui.painter().text(
                band.center(),
                egui::Align2::CENTER_CENTER,
                &self.page.marking,
                theme::doc_bold(18.0),
                Color32::WHITE,
            );
            area.min.y = band.max.y;
        }
        // Escape puts away a file opened beside the text.
        let covered = keys::modal(ui.ctx()) || egui::Popup::is_any_open(ui.ctx());
        let free = !self.find.open && !covered && self.sheets_of.is_none();
        if self.file.is_some() && free && ui.memory(|m| m.focused().is_none()) {
            let away = ui.input_mut(|i| {
                i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)
                    || i.consume_key(egui::Modifiers::NONE, egui::Key::BrowserBack)
            });
            if away {
                self.hold_place();
                self.file = None;
                keys::use_pane(ui.ctx(), Pane::Text);
            }
        }
        self.sheet_choice(ui.ctx());
        self.file_choice(env, ui.ctx(), actions);
        // The pane stays shut until a click asks for something to show in it.
        if self.file.is_none() && (!self.has_graphics() || !self.reached) {
            self.text(ui, env, area, to_top, actions);
            return;
        }

        // The touch layout always halves the page: drawing left, text right.
        if theme::touch() {
            self.touch_split(ui, env, area, to_top, actions);
            return;
        }
        // Narrow screens always put one above the other.
        let stacked = env.stacked || area.width() < 760.0;
        let total = if stacked { area.height() } else { area.width() };
        let room = (total - BAR).max(0.0);
        let least = 160.0f32.min(room * 0.5);
        let first = match self.collapsed {
            Some(true) => 0.0,
            Some(false) => room,
            None => (total * self.split).clamp(least, room - least),
        };
        // A rectangle covering a stretch measured from the left or top.
        let slice = |from: f32, to: f32| {
            if stacked {
                Rect::from_min_max(
                    pos2(area.min.x, area.min.y + from),
                    pos2(area.max.x, area.min.y + to),
                )
            } else {
                Rect::from_min_max(
                    pos2(area.min.x + from, area.min.y),
                    pos2(area.min.x + to, area.max.y),
                )
            }
        };
        let (a, bar, b) = (slice(0.0, first), slice(first, first + BAR), slice(first + BAR, total));
        let (figure, text) = if self.figure_first() { (a, b) } else { (b, a) };
        let hidden = |first_side: bool| self.collapsed == Some(first_side);
        let (show_figure, show_text) =
            (!hidden(self.figure_first()), !hidden(!self.figure_first()));
        if show_figure {
            keys::pane(ui.ctx(), Pane::Figure, figure);
            ui.scope_builder(UiBuilder::new().max_rect(figure).id_salt("figure"), |ui| {
                ui.set_clip_rect(figure.intersect(ui.clip_rect()));
                if self.file.is_some() {
                    self.file_pane(ui, env, figure, actions);
                } else {
                    self.figure_pane(ui, env, figure, actions);
                }
            });
        }
        if show_text {
            self.text(ui, env, text, to_top, actions);
        }
        self.divider(ui, area, bar, stacked, actions);
    }

    /// The bar between drawing and text: push either side away or bring it
    /// back, change the arrangement, swap sides, or drag to resize.
    fn divider(
        &mut self,
        ui: &mut Ui,
        area: Rect,
        bar: Rect,
        stacked: bool,
        actions: &mut Vec<Action>,
    ) {
        ui.painter().rect_filled(bar, 0, theme::MIST);
        let drag = ui.interact(bar, ui.scope_id().with("split"), Sense::DRAG);
        if drag.hovered() || drag.dragged() {
            ui.ctx().set_cursor_icon(if stacked {
                CursorIcon::ResizeVertical
            } else {
                CursorIcon::ResizeHorizontal
            });
        }
        if let (true, Some(p)) = (drag.dragged(), drag.interact_pointer_pos()) {
            let (at, total) = if stacked {
                (p.y - area.min.y, area.height())
            } else {
                (p.x - area.min.x, area.width())
            };
            self.split = ((at - BAR / 2.0) / total.max(1.0)).clamp(0.15, 0.82);
            self.collapsed = None;
        }
        // The grip lines.
        let grip = Stroke::new(1.0, theme::PANEL_DIM);
        let c = bar.center();
        for d in [-2.5, 2.5] {
            let ends = if stacked {
                [c + vec2(-30.0, d), c + vec2(30.0, d)]
            } else {
                [c + vec2(d, -30.0), c + vec2(d, 30.0)]
            };
            ui.painter().line_segment(ends, grip);
        }
        let (back, forward, first, second) = if stacked {
            (Icon::Up, Icon::DownSide, "top", "bottom")
        } else {
            (Icon::Prev, Icon::Next, "left", "right")
        };
        let hide_first = match self.collapsed {
            Some(false) => format!("Bring back the {second} side"),
            _ => format!("Hide the {first} side"),
        };
        let hide_second = match self.collapsed {
            Some(true) => format!("Bring back the {first} side"),
            _ => format!("Hide the {second} side"),
        };
        let arrange = if stacked { "Show side by side" } else { "Show one above the other" };
        let buttons = [
            (back, hide_first.as_str()),
            (forward, hide_second.as_str()),
            (Icon::Collapse, arrange),
            (Icon::Swap, "Swap sides"),
        ];
        for (i, (icon, tip)) in buttons.into_iter().enumerate() {
            let step = 6.0 + 28.0 * i as f32;
            let min = if stacked {
                pos2(bar.min.x + step, bar.min.y + 3.0)
            } else {
                pos2(bar.min.x + 3.0, bar.min.y + step)
            };
            let r = Rect::from_min_size(min, vec2(24.0, 24.0));
            let button = ui
                .scope_builder(UiBuilder::new().max_rect(r).id_salt(("divider", i)), |ui| {
                    theme::icon_button(ui, icon, r.size(), INK, tip)
                })
                .inner;
            // Over a button the pointer says "click", not "drag the bar".
            if button.contains_pointer() && !drag.dragged() {
                ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
            }
            if !button.clicked() {
                continue;
            }
            self.hold_place();
            match i {
                // Hiding one side while the other is away brings that back.
                0 => self.collapsed = (self.collapsed != Some(false)).then_some(true),
                1 => self.collapsed = (self.collapsed != Some(true)).then_some(false),
                2 => actions.push(Action::ToggleStacked),
                _ => actions.push(Action::ToggleSwapped),
            }
        }
    }

    /// The touch layout of a page with a drawing: drawing on the left half with
    /// its title bar, text on the right half. Expanding the drawing gives it the
    /// whole page. There is no divider to drag.
    fn touch_split(
        &mut self,
        ui: &mut Ui,
        env: &Env,
        area: Rect,
        to_top: bool,
        actions: &mut Vec<Action>,
    ) {
        // Held upright the drawing goes above the text; held sideways, beside it.
        let upright = area.height() > area.width();
        let half = if upright { (area.height() / 2.0).floor() } else { (area.width() / 2.0).floor() };
        // Tapping the title bar changes `self.full` for the next frame, not this one.
        let full = self.full;
        let (figure, text) = if full {
            (area, Rect::NOTHING)
        } else if upright {
            let edge = pos2(area.max.x, area.min.y + half);
            (
                Rect::from_min_max(area.min, edge - vec2(0.0, 1.0)),
                Rect::from_min_max(pos2(area.min.x, area.min.y + half + 1.0), area.max),
            )
        } else {
            let edge = pos2(area.min.x + half, area.max.y);
            (
                Rect::from_min_max(area.min, edge - vec2(1.0, 0.0)),
                Rect::from_min_max(pos2(area.min.x + half + 1.0, area.min.y), area.max),
            )
        };
        keys::pane(ui.ctx(), Pane::Figure, figure);
        ui.scope_builder(UiBuilder::new().max_rect(figure).id_salt("figure"), |ui| {
            ui.set_clip_rect(figure.intersect(ui.clip_rect()));
            if self.file.is_some() {
                self.file_pane(ui, env, figure, actions);
            } else {
                self.figure_pane(ui, env, figure, actions);
            }
        });
        if !full {
            let line = if upright {
                Rect::from_min_max(pos2(area.min.x, figure.max.y), pos2(area.max.x, text.min.y))
            } else {
                Rect::from_min_max(pos2(figure.max.x, area.min.y), pos2(text.min.x, area.max.y))
            };
            ui.painter().rect_filled(line, 0, theme::SILVER);
            self.text(ui, env, text, to_top, actions);
        }
    }

    /// Applies what the title bar of the drawing pane was used for.
    fn title_taps(&mut self, taps: &TitleTaps) {
        if taps.expand {
            self.full = true;
        }
        if taps.close {
            // The X of a full-screen drawing goes back to the half; the X of the
            // half puts the drawing away.
            if self.full {
                self.full = false;
            } else {
                self.close_pane();
            }
        }
    }

    /// A file of the package where the drawings go: its name, a way to close
    /// it, and the pages themselves.
    fn file_pane(&mut self, ui: &mut Ui, env: &Env, rect: Rect, actions: &mut Vec<Action>) {
        let Some(file) = &mut self.file else { return };
        let Some(e) = env.manual.pkg.entries.get(file.entry) else {
            self.file = None;
            return;
        };
        let picture = media::is_picture(&e.path);
        let entry = file.entry;
        let name = package::file_name(&e.path).to_string();
        if theme::touch() {
            let taps = touch_title_bar(ui, rect, &name, self.full, None);
            let body = taps.body;
            let (mut hit, mut wish) = (None, None);
            if picture {
                file.art.file_menu = true;
                file.art.show_entry(ui.ctx(), env.manual, Some(entry));
                file.art.keys(ui.ctx(), Some(Pane::Figure), 0, 1);
                hit = file.art.ui(ui, body, &[]);
                wish = file.art.wish.take();
            } else {
                let view = file
                    .view
                    .get_or_insert_with(|| viewer::PdfView::open(ui.ctx(), env.manual, entry));
                ui.painter().rect_filled(body, 0, theme::MIST);
                ui.scope_builder(UiBuilder::new().max_rect(body).id_salt(("file", entry)), |ui| {
                    ui.set_clip_rect(body.intersect(ui.clip_rect()));
                    view.ui(ui, Pane::Figure);
                });
            }
            self.title_taps(&taps);
            if let Some(hit) = hit {
                self.hit(env, self.figure, entry, hit, actions);
            }
            if let Some(w) = wish {
                let file = FileRef { entry, figure: None, title: name };
                self.act_on(env, &Offer { file: Some(file), link: None }, wish_word(w), actions);
            }
            return;
        }
        let bar = Rect::from_min_size(rect.min, vec2(rect.width(), 40.0));
        ui.painter().rect_filled(bar, 0, theme::MIST);
        ui.painter()
            .line_segment([bar.left_bottom(), bar.right_bottom()], Stroke::new(1.0, theme::SILVER));
        let at = Rect::from_min_size(pos2(bar.max.x - 38.0, bar.min.y + 4.0), vec2(32.0, 32.0));
        let close = ui
            .scope_builder(UiBuilder::new().max_rect(at).id_salt("close-file"), |ui| {
                theme::icon_button(ui, Icon::Close, at.size(), INK, "Close this file (Esc)")
            })
            .inner
            .clicked();
        // A picture has the same tools as the figures have.
        let mut title_right = at.min.x - 6.0;
        if picture {
            let tools = Rect::from_min_max(
                pos2(bar.min.x, bar.min.y + 3.0),
                pos2(at.min.x - 4.0, bar.max.y - 3.0),
            );
            ui.scope_builder(UiBuilder::new().max_rect(tools), |ui| {
                ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                    file.art.tools(ui, false);
                    title_right = ui.min_rect().min.x;
                });
            });
        }
        theme::elided(
            ui.painter(),
            pos2(bar.min.x + 12.0, bar.center().y),
            &format!("package:///{}", e.path.replace('\\', "/")),
            theme::ui_font(14.0),
            INK,
            title_right - bar.min.x - 18.0,
        );
        let body = Rect::from_min_max(bar.left_bottom(), rect.max);
        let (mut hit, mut wish) = (None, None);
        if picture {
            file.art.file_menu = true;
            file.art.show_entry(ui.ctx(), env.manual, Some(entry));
            file.art.keys(ui.ctx(), Some(Pane::Figure), 0, 1);
            hit = file.art.ui(ui, body, &[]);
            wish = file.art.wish.take();
        } else {
            let view = file
                .view
                .get_or_insert_with(|| viewer::PdfView::open(ui.ctx(), env.manual, entry));
            ui.painter().rect_filled(body, 0, theme::MIST);
            ui.scope_builder(UiBuilder::new().max_rect(body).id_salt(("file", entry)), |ui| {
                ui.set_clip_rect(body.intersect(ui.clip_rect()));
                view.ui(ui, Pane::Figure);
            });
        }
        if close {
            self.hold_place();
            self.file = None;
        }
        if let Some(hit) = hit {
            self.hit(env, self.figure, entry, hit, actions);
        }
        if let Some(w) = wish {
            let file = FileRef { entry, figure: None, title: name };
            self.act_on(env, &Offer { file: Some(file), link: None }, wish_word(w), actions);
        }
    }

    /// Draws the drawing pane: the shown figure's sheet with its title bar and sheet buttons.
    fn figure_pane(&mut self, ui: &mut Ui, env: &Env, rect: Rect, actions: &mut Vec<Action>) {
        let page = self.page.clone();
        self.figure = self.figure.min(page.figures.len() - 1);
        if !self.has_graphic(self.figure) {
            self.figure = (0..page.figures.len()).find(|&f| self.has_graphic(f)).unwrap_or(0);
        }
        let fig = &page.figures[self.figure];
        self.sheet = self.sheet.min(fig.sheets.len().saturating_sub(1));
        let sheet = self.viewer.keys(ui.ctx(), Some(Pane::Figure), self.sheet, fig.sheets.len());
        if sheet != self.sheet {
            self.sheet = sheet;
            self.callout = None;
        }
        let entry = fig.sheets.get(self.sheet).and_then(|s| s.1);

        if theme::touch() {
            let title = format!("Figure {}. {}", fig.number, fig.title);
            let sheets = Some((&mut self.sheet, fig.sheets.len(), &fig.sheet_labels[..], &fig.sheet_total[..]));
            let taps = touch_title_bar(ui, rect, &title, self.full, sheets);
            if taps.sheet {
                self.callout = None;
            }
            self.viewer.show_entry(ui.ctx(), env.manual, entry);
            self.viewer.chosen = self.callout.clone();
            self.viewer.file_menu = true;
            let clicked = self.viewer.ui(ui, taps.body, &callout_numbers(fig));
            if let (Some(w), Some(entry)) = (self.viewer.wish.take(), entry) {
                let file = FileRef {
                    entry,
                    figure: Some((self.figure, self.sheet)),
                    title: title.clone(),
                };
                self.act_on(env, &Offer { file: Some(file), link: None }, wish_word(w), actions);
            }
            if let (Some(hit), Some(entry)) = (clicked, entry) {
                self.hit(env, self.figure, entry, hit, actions);
            }
            self.title_taps(&taps);
            return;
        }
        let bar = Rect::from_min_size(rect.min, vec2(rect.width(), 40.0));
        ui.painter().rect_filled(bar, 0, theme::MIST);
        ui.painter()
            .line_segment([bar.left_bottom(), bar.right_bottom()], Stroke::new(1.0, theme::SILVER));
        let mut title_right = bar.max.x;
        let mut pop_out = false;
        ui.scope_builder(UiBuilder::new().max_rect(bar.shrink2(vec2(4.0, 3.0))), |ui| {
            ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                pop_out = self.viewer.tools(ui, true);
                if viewer::sheet_control(
                    ui,
                    &mut self.sheet,
                    fig.sheets.len(),
                    &fig.sheet_labels,
                    &fig.sheet_total,
                ) {
                    self.callout = None;
                }
                title_right = ui.min_rect().min.x;
            });
        });
        theme::elided(
            ui.painter(),
            pos2(bar.min.x + 18.0, bar.center().y),
            &format!("Figure {}. {}", fig.number, fig.title),
            theme::ui_font(15.0),
            INK,
            title_right - bar.min.x - 30.0,
        );

        if let (true, Some(entry)) = (pop_out, entry) {
            actions.push(Action::PopOut {
                manual: env.path.to_path_buf(),
                entry,
                from: self.pop_from(env, self.figure),
                title: format!("Figure {}. {}", fig.number, fig.title),
            });
        }
        let view = Rect::from_min_max(bar.left_bottom(), rect.max);
        self.viewer.show_entry(ui.ctx(), env.manual, entry);
        self.viewer.chosen = self.callout.clone();
        self.viewer.file_menu = true;
        let clicked = self.viewer.ui(ui, view, &callout_numbers(fig));
        if let (Some(w), Some(entry)) = (self.viewer.wish.take(), entry) {
            let file = FileRef {
                entry,
                figure: Some((self.figure, self.sheet)),
                title: format!("Figure {}. {}", fig.number, fig.title),
            };
            self.act_on(env, &Offer { file: Some(file), link: None }, wish_word(w), actions);
        }
        if let (Some(hit), Some(entry)) = (clicked, entry) {
            self.hit(env, self.figure, entry, hit, actions);
        }
    }

    /// Shows the page's first figure that has a drawing, as if its link was tapped.
    pub fn show_first_figure(&mut self) {
        if let Some(f) = (0..self.page.figures.len()).find(|&f| self.has_graphic(f)) {
            self.show_figure(f, 0);
            self.callout = None;
        }
    }

    /// Where the text is on screen in the touch layout: the right half beside a
    /// drawing (the lower half when the screen is upright), nothing under a
    /// full-screen one, all of it otherwise.
    pub fn touch_text_area(&self, area: Rect) -> Rect {
        if self.full {
            Rect::NOTHING
        } else if self.file.is_some() || (self.has_graphics() && self.reached) {
            if area.height() > area.width() {
                Rect::from_min_max(pos2(area.min.x, area.center().y), area.max)
            } else {
                Rect::from_min_max(pos2(area.center().x, area.min.y), area.max)
            }
        } else {
            area
        }
    }

    /// Gives the drawing the whole page (touch layout), if it is showing.
    pub fn expand_figure(&mut self) {
        self.full = true;
    }

    /// True while "find on this page" is showing.
    pub fn find_open(&self) -> bool {
        self.find.open
    }

    /// Puts "find on this page" away.
    pub fn close_find(&mut self) {
        self.find.open = false;
    }

    /// The touch layout's Back: puts away, one at a time, the find bar, a
    /// full-screen drawing, and the drawing beside the text. True if it did.
    pub fn touch_back(&mut self) -> bool {
        if self.find.open {
            self.find.open = false;
        } else if self.full {
            self.full = false;
        } else if self.file.is_some() || (self.has_graphics() && self.reached) {
            self.close_pane();
        } else {
            return false;
        }
        true
    }

    /// Puts the page's own view back as it starts: the drawing pane shut and fitted, the
    /// divider in its first place and not swapped. The page, scroll place and answers stay.
    pub fn restore_view(&mut self) {
        self.close_pane();
        self.collapsed = None;
        self.swapped = false;
        self.split = 0.4912;
        self.viewer.reset();
    }

    /// Shuts the pane beside the text, keeping the reader's place.
    fn close_pane(&mut self) {
        self.hold_place();
        self.file = None;
        self.reached = false;
        self.full = false;
    }

    /// The touch layout's find bar, along the bottom of the window: Close, the
    /// words, how many matches, and Previous and Next.
    pub fn touch_find_bar(&mut self, ui: &mut Ui, rect: Rect) {
        ui.painter().rect_filled(rect, 0, theme::NIGHT);
        let mut changed = false;
        let mut step = 0i64;
        ui.scope_builder(UiBuilder::new().max_rect(rect.shrink2(vec2(8.0, 4.0))), |ui| {
            ui.horizontal_centered(|ui| {
                ui.spacing_mut().item_spacing.x = 10.0;
                let close = egui::Button::new(
                    egui::RichText::new("Close").color(theme::TEXT_LIGHT).size(16.0),
                )
                .fill(Color32::TRANSPARENT)
                .stroke(Stroke::new(1.0, theme::TEXT_DIM))
                .min_size(vec2(76.0, 40.0));
                if ui.add(close).clicked() {
                    self.find.open = false;
                }
                let n = self.find.hits.len();
                let count = if self.find.word().is_none() {
                    String::new()
                } else if n == 0 {
                    "no matches".to_string()
                } else {
                    format!("{} of {n}", self.find.at + 1)
                };
                let room = (ui.available_width() - 60.0 * 2.0 - 110.0).max(120.0);
                let edit = ui.add(
                    egui::TextEdit::singleline(&mut self.find.text)
                        .hint_text("Find on page")
                        .font(theme::ui_font(17.0))
                        .text_color(theme::INK)
                        .background_color(theme::PILL)
                        .margin(egui::Margin::symmetric(10, 9))
                        .desired_width(room),
                );
                if std::mem::take(&mut self.find.focus) {
                    edit.request_focus();
                }
                changed = edit.changed();
                if edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                    step = 1;
                }
                ui.add_sized(
                    vec2(100.0, 40.0),
                    egui::Label::new(egui::RichText::new(count).color(theme::TEXT_LIGHT).size(15.0)),
                );
                for (icon, tip, by) in
                    [(Icon::Up, "Previous match", -1), (Icon::DownSide, "Next match", 1)]
                {
                    let r = theme::icon_button(ui, icon, vec2(52.0, 44.0), theme::TEXT_LIGHT, tip);
                    if r.clicked() {
                        step = by;
                    }
                }
            });
        });
        if changed {
            self.update_find();
        } else if step != 0 {
            self.find_again(step);
        }
    }

    /// Draws the find bar above the text (its box, the count, Previous, Next, Close).
    fn find_bar(&mut self, ui: &mut Ui, rect: Rect) {
        ui.painter().rect_filled(rect, 0, theme::MIST);
        let mut changed = false;
        let mut step = 0i64;
        ui.scope_builder(UiBuilder::new().max_rect(rect.shrink2(vec2(10.0, 4.0))), |ui| {
            ui.horizontal_centered(|ui| {
                ui.label("Find on this page:");
                let edit = ui.add(egui::TextEdit::singleline(&mut self.find.text).desired_width(240.0));
                if std::mem::take(&mut self.find.focus) {
                    edit.request_focus();
                }
                changed = edit.changed();
                if edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                    step = 1;
                    edit.request_focus();
                }
                let n = self.find.hits.len();
                ui.label(if n == 0 {
                    "no matches".to_string()
                } else {
                    format!("{} of {n}", self.find.at + 1)
                });
                if ui.button("Previous").clicked() {
                    step = -1;
                }
                if ui.button("Next").clicked() {
                    step = 1;
                }
                if ui.button("Close").clicked() || ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                    self.find.open = false;
                }
            });
        });
        if changed {
            self.update_find();
        } else if step != 0 {
            self.find_again(step);
        }
    }

    /// Draws the scrolling text: the control marking, the find bar and all visible blocks.
    fn text(
        &mut self,
        ui: &mut Ui,
        env: &Env,
        mut rect: Rect,
        to_top: bool,
        actions: &mut Vec<Action>,
    ) {
        // The touch layout draws the find bar at the bottom of the window itself.
        if self.find.open && !theme::touch() {
            let bar = Rect::from_min_size(rect.min, vec2(rect.width(), 38.0));
            self.find_bar(ui, bar);
            rect.min.y = bar.max.y;
        }
        let current = self.find.hits.get(self.find.at).copied().filter(|_| self.find.open);
        #[cfg(test)]
        {
            self.find.shown = None;
        }
        if self.flash.as_ref().is_some_and(|f| f.since.elapsed().as_secs_f32() > FLASH) {
            self.flash = None;
        }
        keys::pane(ui.ctx(), Pane::Text, rect);
        let page = self.page.clone();
        ui.scope_builder(UiBuilder::new().max_rect(rect), |ui| {
            ui.set_clip_rect(rect.intersect(ui.clip_rect()));
            watermark(ui, rect, &env.manual.dataset.watermark);
            ui.visuals_mut().override_text_color = Some(INK);
            let mut area = egui::ScrollArea::vertical().scroll_source(theme::scroll_source())
                .id_salt(("page", self.doc, env.path))
                .auto_shrink(false);
            if to_top {
                area = area.vertical_scroll_offset(0.0);
            }
            let target = self.target.take();
            let out = area.show(ui, |ui| {
                ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
                // The original leaves more room on the right, by the scroll bar.
                let narrow = rect.width() < 600.0;
                let (margin, right) = if narrow { (14.0, 14.0) } else { (26.0, 38.0) };
                let width = (ui.available_width() - margin - right).max(120.0);
                let layout = (width as u32, (env.scale * 100.0) as u32 * 2 + u32::from(env.inline));
                if layout != self.layout {
                    self.layout = layout;
                    self.heights.fill(None);
                    self.rows.clear();
                }
                let left = ui.cursor().min.x + margin;
                let clip = ui.clip_rect();
                let mut first_visible = None;
                ui.add_space(if narrow { 8.0 } else { 24.0 });
                let banner = |me: &mut Self, ui: &mut Ui, start: bool, actions: &mut Vec<Action>| {
                    if page.banner.is_empty() {
                        return;
                    }
                    let label = if start { page.banner.clone() } else { String::new() };
                    let top = ui.cursor().min.y;
                    let column = Rect::from_min_size(pos2(left, top), vec2(width, f32::INFINITY));
                    let mut child = ui.new_child(UiBuilder::new().max_rect(column).id_salt(("banner", start)));
                    let block = Block::Banner { label, start };
                    me.block(&mut child, env, &block, Ctx { top: 0, compact: false }, actions);
                    let h = (child.min_rect().max.y - top).max(0.0);
                    ui.allocate_space(vec2(width, h));
                };
                banner(self, ui, true, actions);
                if self.guided() {
                    let top = ui.cursor().min.y;
                    let column = Rect::from_min_size(pos2(left, top), vec2(width, f32::INFINITY));
                    let mut child = ui.new_child(UiBuilder::new().max_rect(column).id_salt("guide"));
                    self.guide_bar(&mut child, env);
                    let h = (child.min_rect().max.y - top).max(0.0);
                    ui.allocate_space(vec2(width, h));
                }
                self.armed = false;
                for (i, block) in page.blocks.iter().enumerate() {
                    if !self.shows(block) {
                        continue;
                    }
                    let top = ui.cursor().min.y;
                    let offscreen = self.heights[i].is_some_and(|h| {
                        top + h < clip.min.y - 300.0 || top > clip.max.y + 300.0
                    });
                    // The highlight goes under the words, so its place is
                    // kept before they are drawn.
                    let under = self.flash.is_some().then(|| ui.painter().add(Shape::Noop));
                    if self.flash.as_ref().is_some_and(|f| f.block == Some(i)) {
                        self.armed = true;
                    }
                    self.find.left = current
                        .filter(|c| c.0 == i)
                        .map(|c| c.1)
                        .or_else(|| (self.seek == Some(i)).then_some(0));
                    let wanted = self.find.left.is_some() && self.find.scroll > 0;
                    if offscreen && target != Some(i) && !self.armed && !wanted {
                        ui.allocate_space(vec2(width, self.heights[i].unwrap_or(0.0)));
                    } else {
                        let column = Rect::from_min_size(pos2(left, top), vec2(width, f32::INFINITY));
                        let mut child = ui.new_child(UiBuilder::new().max_rect(column).id_salt(i));
                        self.block(&mut child, env, block, Ctx { top: i, compact: false }, actions);
                        let h = (child.min_rect().max.y - top).max(0.0);
                        self.heights[i] = Some(h);
                        ui.allocate_space(vec2(width, h));
                        if let Some(mark) = page.change_for(i) {
                            change_bar(ui, i, Rect::from_min_size(pos2(left, top), vec2(width, h)), mark, &page.change_no);
                        }
                    }
                    if first_visible.is_none() && ui.cursor().min.y > clip.min.y {
                        first_visible = Some(i);
                    }
                    if target == Some(i) {
                        let r = Rect::from_min_size(pos2(left, top - 8.0), vec2(width, 40.0));
                        ui.scroll_to_rect(r, Some(Align::TOP));
                    }
                    let line = self.flash_line.take();
                    if let (Some(line), Some(under), Some(flash)) = (line, under, &mut self.flash) {
                        let remaining = FLASH - flash.since.elapsed().as_secs_f32();
                        let strength = (remaining / FADE).clamp(0.0, 1.0);
                        let band = Rect::from_x_y_ranges(left - 8.0..=left + width + 8.0, line.y_range())
                            .expand2(vec2(0.0, 4.0));
                        ui.painter().set(
                            under,
                            Shape::rect_filled(
                                band,
                                3,
                                Color32::from_rgba_unmultiplied(255, 190, 0, (160.0 * strength) as u8),
                            ),
                        );
                        if std::mem::take(&mut flash.scroll) {
                            let r = Rect::from_min_size(
                                pos2(left, line.min.y - 8.0),
                                vec2(width, 40.0),
                            );
                            ui.scroll_to_rect(r, Some(Align::TOP));
                        }
                        #[cfg(test)]
                        {
                            self.flash_drawn = true;
                        }
                        // The arrow sits beside the line itself, and stays
                        // after the bar has faded.
                        self.marker = Some((i, flash.since));
                        marker(ui, pos2(left - 12.0, line.min.y + 11.0 * env.scale));
                        ui.ctx().request_repaint_after(std::time::Duration::from_millis(40));
                    } else if self.marker.is_some_and(|m| m.0 == i) && self.flash.is_none() {
                        marker(ui, pos2(left - 12.0, top + 11.0 * env.scale));
                    }
                }
                if page.blocks.is_empty() {
                    ui.add_space(40.0);
                    ui.vertical_centered(|ui| ui.label("This page has no readable text."));
                }
                self.find.left = None;
                if self.find.scroll > 0 {
                    self.find.scroll -= 1;
                    ui.ctx().request_repaint();
                } else {
                    self.seek = None;
                }
                banner(self, ui, false, actions);
                if let Some(y) = self.file_mark.take() {
                    marker(ui, pos2(left - 12.0, y));
                }
                ui.add_space(40.0);
                keys::scroll(ui, Pane::Text);
                first_visible
            });
            if let Some(i) = out.inner.filter(|&i| i != self.top_block) {
                self.top_block = i;
                ui.ctx().request_repaint();
            }
        });
    }

    // ---- blocks ------------------------------------------------------------

    /// Draws each block in turn.
    fn blocks(
        &mut self,
        ui: &mut Ui,
        env: &Env,
        blocks: &[Block],
        at: Ctx,
        actions: &mut Vec<Action>,
    ) {
        for (i, b) in blocks.iter().enumerate() {
            ui.push_id(i, |ui| self.block(ui, env, b, at, actions));
        }
    }

    /// Draws one block, then lights its line if a jump has just brought the reader here.
    fn block(
        &mut self,
        ui: &mut Ui,
        env: &Env,
        block: &Block,
        at: Ctx,
        actions: &mut Vec<Action>,
    ) {
        if let Block::Anchor(id) = block {
            if self.flash.as_ref().is_some_and(|f| f.anchor == *id) {
                self.armed = true;
            }
            return;
        }
        let lit = std::mem::take(&mut self.armed);
        let top = ui.cursor().min;
        self.draw_block(ui, env, block, at, actions);
        self.after_start_tag = matches!(block, Block::Banner { start: true, .. });
        if !lit {
            return;
        }
        let gap = if at.compact { 5.0 } else { 14.0 } * env.scale;
        let bottom = (ui.cursor().min.y - gap).max(top.y + LINE * env.scale);
        let line = Rect::from_min_max(top, pos2(top.x + 1.0, bottom));
        self.flash_line = Some(self.flash_line.map_or(line, |r| r.union(line)));
        // A step number or a tag alone is not the line: light the next too.
        self.armed = match block {
            Block::Para { runs, .. } => runs.is_empty(),
            Block::Banner { .. } => true,
            _ => false,
        };
    }

    /// Draws one block, whatever kind it is. This is the big `match` that decides how each
    /// kind of block looks.
    fn draw_block(
        &mut self,
        ui: &mut Ui,
        env: &Env,
        block: &Block,
        at: Ctx,
        actions: &mut Vec<Action>,
    ) {
        if !self.shows(block) {
            return;
        }
        let s = env.scale;
        let gap = if at.compact { 5.0 } else { 14.0 } * s;
        let width = ui.available_width();
        match block {
            // An anchor has no look; it only marks a place for links.
            Block::Anchor(_) => {}
            // Troubleshooting: gates hold back what follows until the reader's answers open them.
            Block::Gate { result, body, .. } => {
                if *result {
                    self.result_box(ui, env, body, at, actions);
                    ui.add_space(gap);
                } else {
                    self.blocks(ui, env, body, at, actions);
                    // A line closes each test.
                    let test = !matches!(block, Block::Gate { gate: walk::AFTER_END, .. });
                    if test && !at.compact && body.iter().any(|b| matches!(b, Block::Title { .. })) {
                        let (r, _) = ui.allocate_exact_size(vec2(width, 2.0), Sense::hover());
                        ui.painter().rect_filled(r, 0, INK);
                        ui.add_space(gap);
                    }
                }
            }
            Block::Tracks { id, automated, manual } => {
                self.tracks(ui, env, *id, automated, manual, at, actions);
            }
            Block::Ask(a) => {
                self.ask(ui, env, a, actions);
                ui.add_space(gap);
            }
            // Titles and headings (the page heading, section headings, numbered paragraph titles).
            Block::Title { runs, level, center } => {
                let style = match level {
                    0 => {
                        let number = runs.first().is_some_and(|r| r.text.starts_with("TM "));
                        // Sizes measured on the person's pictures of the original.
                        let size = match (self.page.cover, number) {
                            (true, _) => 31.0,
                            (false, true) => 28.0,
                            (false, false) => 25.0,
                        };
                        TextSpec { size: size * s, bold: number, center: true }
                    }
                    _ => TextSpec { size: SIZE * s, bold: true, center: *center },
                };
                if !at.compact && *level > 0 {
                    ui.add_space(3.0 * s);
                }
                self.rich(ui, env, runs, style, width, actions);
                // The lines of a cover title follow each other closely.
                let stacked = self.page.cover
                    && *level == 0
                    && !at.compact
                    && matches!(self.page.blocks.get(at.top + 1), Some(Block::Title { .. }));
                // The setup items sit right under their heading.
                let setup = !at.compact
                    && matches!(
                        self.page.blocks.get(at.top + 1),
                        Some(Block::Para { indent: doc::SETUP_INDENT, .. })
                    );
                ui.add_space(if stacked || setup { 0.0 } else { gap });
            }
            Block::Heading { runs, indent, label, outer } => {
                let step = indent_width(doc::LEVELLED + 1) * s;
                let indent = (indent_width(*indent) * s).min(width * 0.4);
                let top = ui.cursor().min;
                let middle = top.y + LINE * s / 2.0;
                for (text, right) in [(label, indent), (outer, indent - step)] {
                    if !text.is_empty() {
                        ui.painter().text(
                            pos2(top.x + right - 13.0 * s, middle),
                            egui::Align2::RIGHT_CENTER,
                            text,
                            theme::doc_bold(SIZE * s),
                            INK,
                        );
                    }
                }
                let inner = Rect::from_min_size(
                    top + vec2(indent, 0.0),
                    vec2((width - indent).max(60.0), f32::INFINITY),
                );
                let mut child = ui.new_child(UiBuilder::new().max_rect(inner).id_salt("head"));
                let spec = TextSpec { size: SIZE * s, bold: true, center: false };
                self.rich(&mut child, env, runs, spec, inner.width(), actions);
                let h = child.min_rect().max.y - top.y;
                ui.allocate_space(vec2(width, h));
                ui.add_space(gap);
            }
            // Ordinary paragraphs, with their numbers or step labels.
            Block::Para { runs, indent, label, center } => {
                let labelled = *indent == doc::LABEL_COLUMN;
                let levelled = !labelled && *indent >= doc::LEVELLED;
                let indent = (indent_width(*indent) * s).min(width * 0.4);
                let spec = TextSpec { size: SIZE * s, bold: false, center: *center };
                let top = ui.cursor().min;
                if !label.is_empty() {
                    let (gap, font) = if labelled {
                        (6.0, theme::doc_bold(SIZE * s))
                    } else if levelled && label.ends_with(['.', ')']) {
                        (13.0, theme::doc_bold(SIZE * s))
                    } else {
                        (10.0, theme::doc_font(SIZE * s))
                    };
                    ui.painter().text(
                        pos2(top.x + indent - gap * s, top.y + LINE * s / 2.0),
                        egui::Align2::RIGHT_CENTER,
                        label,
                        font,
                        INK,
                    );
                }
                let inner = Rect::from_min_size(
                    top + vec2(indent, 0.0),
                    vec2((width - indent).max(60.0), f32::INFINITY),
                );
                let mut child = ui.new_child(UiBuilder::new().max_rect(inner).id_salt("para"));
                if runs.is_empty() {
                    child.allocate_space(vec2(1.0, LINE * s));
                } else {
                    self.rich(&mut child, env, runs, spec, inner.width(), actions);
                }
                let h = child.min_rect().max.y - top.y;
                ui.allocate_space(vec2(width, h));
                // A step with only a number is followed closely by its content.
                ui.add_space(if runs.is_empty() { 2.0 } else { gap });
            }
            // Rules and the black applicability tags.
            Block::Rule => {
                let (r, _) = ui.allocate_exact_size(vec2(width, 2.0), Sense::hover());
                ui.painter().rect_filled(r, 0, INK);
                ui.add_space(gap);
            }
            Block::Banner { label, start } => {
                // A closing marker sits right under the text it ends, unless
                // it ends nothing at all: then it follows the opening tag.
                if !*start && !self.after_start_tag {
                    ui.add_space(-(gap - 2.0 * s));
                }
                banner(ui, label, *start, s);
                ui.add_space(if *start { 1.0 } else { gap });
            }
            Block::EndTask => {
                let spec = TextSpec { size: SIZE * s, bold: true, center: false };
                let runs = [Run { text: "END OF TASK".into(), ..Default::default() }];
                self.rich_colored(ui, env, &runs, spec, width, theme::SERVICE, actions);
                ui.add_space(14.0 * s);
                let (r, _) = ui.allocate_exact_size(vec2(width, 2.0), Sense::hover());
                ui.painter().rect_filled(r, 0, INK);
                ui.add_space(gap);
            }
            // Boxed notices, then picture rows and plain boxes.
            Block::Alert { kind, icons, body, indent } => {
                self.alert(ui, env, *kind, icons, body, indent_width(*indent) * s, at, actions);
                ui.add_space(gap);
            }
            Block::Icons(icons) => self.icon_row(ui, env, icons),
            Block::Boxed(body) => {
                let bg = ui.painter().add(Shape::Noop);
                let top = ui.cursor().min;
                let pad = if at.compact { 8.0 } else { 26.0 };
                let inner = Rect::from_min_size(
                    top + vec2(pad, pad),
                    vec2(width - pad * 2.0, f32::INFINITY),
                );
                let mut child = ui.new_child(UiBuilder::new().max_rect(inner).id_salt("boxed"));
                self.blocks(&mut child, env, body, Ctx { compact: false, ..at }, actions);
                let r = Rect::from_min_max(top, pos2(top.x + width, child.min_rect().max.y + pad - 10.0));
                ui.painter()
                    .set(bg, Shape::rect_stroke(r, 0, Stroke::new(2.0, INK), StrokeKind::Inside));
                ui.allocate_space(r.size());
                ui.add_space(gap);
            }
            // Tables, figures and pictures.
            Block::Table(t) => {
                self.table(ui, env, t, at, actions);
                ui.add_space(gap);
            }
            Block::Figure(f) => {
                self.figure_line(ui, env, *f, actions);
                ui.add_space(gap);
            }
            Block::Image { entry, height } => {
                if let Some(t) = self.texture(ui.ctx(), env, *entry) {
                    let natural = t.resolution_vec2();
                    let mut h = if *height > 0.0 { *height * s } else { natural.y.min(360.0 * s) };
                    let mut w = natural.x * h / natural.y.max(1.0);
                    if w > width {
                        h *= width / w;
                        w = width;
                    }
                    let (r, _) = ui.allocate_exact_size(vec2(width, h), Sense::hover());
                    ui.painter().image(
                        t.id(),
                        Rect::from_center_size(r.center(), vec2(w, h)),
                        Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
                        Color32::WHITE,
                    );
                    ui.add_space(gap);
                }
            }
            // Parts list lines and tests with answer buttons.
            Block::Part(p) => self.part(ui, env, p, at, actions),
            Block::Test(t) => {
                let bg = ui.painter().add(Shape::Noop);
                let top = ui.cursor().min;
                let inner = Rect::from_min_size(
                    top + vec2(16.0, 12.0),
                    vec2(width - 32.0, f32::INFINITY),
                );
                let mut child = ui.new_child(UiBuilder::new().max_rect(inner).id_salt("test"));
                self.blocks(&mut child, env, &t.body, Ctx { compact: false, ..at }, actions);
                self.answers(&mut child, env, t, at, actions);
                let r = Rect::from_min_max(top, pos2(top.x + width, child.min_rect().max.y + 6.0));
                let current = self.marker.is_some_and(|m| m.0 == at.top || m.0 + 1 == at.top);
                let (fill, line) = if current {
                    (Color32::from_rgb(238, 246, 255), theme::BLUE)
                } else {
                    (Color32::TRANSPARENT, Color32::from_gray(190))
                };
                ui.painter().set(
                    bg,
                    Shape::Rect(egui::epaint::RectShape::new(r, 6, fill, Stroke::new(1.5, line), StrokeKind::Inside)),
                );
                ui.allocate_space(r.size());
                ui.add_space(gap);
            }
        }
    }

    // ---- guided troubleshooting ------------------------------------------

    /// The two switches above a troubleshooting page.
    fn guide_bar(&mut self, ui: &mut Ui, env: &Env) {
        let s = env.scale;
        let all = self.walked().all;
        let (mut flip, mut over) = (false, false);
        ui.add_space(8.0 * s);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 10.0;
            let text = if all { "Guide me step by step" } else { "Show all steps" };
            flip = ui.button(text).clicked();
            over = ui.button("Start over").clicked();
            let note = if all {
                "Every step is shown."
            } else {
                "Answer each question to see the next step."
            };
            ui.label(egui::RichText::new(note).font(theme::ui_font(14.0 * s)).weak());
        });
        ui.add_space(12.0 * s);
        if flip {
            self.hold_place();
            self.show_all(!all);
        }
        if over {
            self.walked().reset();
            self.typed.clear();
            self.ticked.clear();
            self.reopen();
            self.target = Some(0);
        }
    }

    /// One answer button, filled in when it is the one that was given.
    fn choice(ui: &mut Ui, s: f32, text: &str, chosen: bool) -> egui::Response {
        let mut words = egui::RichText::new(text).font(theme::doc_bold(SIZE * s));
        if chosen {
            words = words.color(Color32::WHITE);
        }
        let mut button = egui::Button::new(words).min_size(vec2(90.0 * s, 32.0 * s));
        if chosen {
            button = button.fill(theme::BLUE);
        }
        ui.add(button)
    }

    /// The small UNDO button beside an answered question.
    fn undo_button(ui: &mut Ui, s: f32) -> bool {
        let words = egui::RichText::new("UNDO").font(theme::doc_bold(SIZE * 0.85 * s));
        ui.add(egui::Button::new(words)).on_hover_text("Take this answer back").clicked()
    }

    /// The answers of a logic tree block. Guided, the one given stays and
    /// the rest go; otherwise each says which step it leads to.
    fn answers(
        &mut self,
        ui: &mut Ui,
        env: &Env,
        t: &doc::Test,
        at: Ctx,
        actions: &mut Vec<Action>,
    ) {
        if t.answers.is_empty() {
            return;
        }
        let s = env.scale;
        let (all, picked) = {
            let walk = self.walked();
            let picked = match walk.picked(&t.id) {
                Some(Pick::Choices(c)) if !walk.all => c.first().copied(),
                _ => None,
            };
            (walk.all, picked)
        };
        if picked.is_some() && Self::undo_button(ui, s) {
            self.answer(&t.id, None);
            return;
        }
        let mut chosen = None;
        let button = |ui: &mut Ui, i: usize, a: &doc::Answer| {
            let mut text = a.label.clone();
            if all && !a.step.is_empty() {
                text.push_str(&format!(" - GO TO STEP {}", a.step));
            }
            let tip = "Go to the next step for this answer";
            Self::choice(ui, s, &text, picked == Some(i)).on_hover_text(tip).clicked()
        };
        let offered = || {
            t.answers.iter().enumerate().filter(|(i, _)| picked.is_none_or(|p| p == *i))
        };
        let said = |i: usize, a: &doc::Answer| !a.result.is_empty() && (all || picked == Some(i));
        if offered().any(|(i, a)| said(i, a)) {
            // Each answer has what it means written beside it.
            for (i, a) in offered() {
                ui.push_id(("answer", i), |ui| {
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing.x = 10.0;
                        if button(ui, i, a) {
                            chosen = Some(i);
                        }
                        if said(i, a) {
                            ui.vertical(|ui| self.blocks(ui, env, &a.result, at, actions));
                        }
                    });
                });
            }
        } else {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 10.0;
                for (i, a) in offered() {
                    if button(ui, i, a) {
                        chosen = Some(i);
                    }
                }
            });
        }
        ui.add_space(6.0);
        let Some(i) = chosen else { return };
        let Some(a) = t.answers.get(i) else { return };
        if !all {
            self.answer(&t.id, Some(Pick::Choices(vec![i])));
        }
        if self.anchors.contains_key(&a.to) {
            self.flash_to(&a.to);
        } else if !a.to.is_empty() {
            actions.push(Action::Message("That step is not on this page.".into()));
        }
    }

    /// A question of a diagnostic test.
    fn ask(&mut self, ui: &mut Ui, env: &Env, a: &doc::Ask, actions: &mut Vec<Action>) {
        let s = env.scale;
        let key = walk::ask_key(a.gate);
        let (all, given) = {
            let walk = self.walked();
            (walk.all, walk.picked(&key).cloned().filter(|_| !walk.all))
        };
        let width = ui.available_width();
        if !a.prompt.is_empty() {
            let spec = TextSpec { size: SIZE * s, bold: true, center: false };
            self.rich(ui, env, &a.prompt, spec, width, actions);
            ui.add_space(6.0 * s);
        }
        let mut send = None;
        let mut undo = false;
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 10.0;
            let was = |i: usize| matches!(&given, Some(Pick::Choices(c)) if c.contains(&i));
            if a.fill {
                let typed = self.typed.entry(a.gate).or_default();
                if let Some(Pick::Text(t)) = &given {
                    typed.clone_from(t);
                }
                let edit = egui::TextEdit::singleline(typed).desired_width(160.0 * s);
                let edit = ui.add_enabled(!all && given.is_none(), edit);
                let entered = edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                if given.is_none() && !all {
                    let ready = !typed.trim().is_empty();
                    let sent = ui.add_enabled(ready, egui::Button::new("Submit")).clicked();
                    if ready && (sent || entered) {
                        send = Some(Pick::Text(typed.clone()));
                    }
                }
            } else if a.multiple && given.is_none() {
                let ticked = self.ticked.entry(a.gate).or_default();
                ticked.resize(a.choices.len(), false);
                for (i, c) in a.choices.iter().enumerate() {
                    ui.checkbox(&mut ticked[i], c);
                }
                if ui.add_enabled(!all, egui::Button::new("Submit")).clicked() {
                    let which = (0..ticked.len()).filter(|&i| ticked[i]).collect();
                    send = Some(Pick::Choices(which));
                }
            } else {
                for (i, c) in a.choices.iter().enumerate() {
                    if given.is_some() && !was(i) {
                        continue;
                    }
                    if Self::choice(ui, s, c, was(i)).clicked() && given.is_none() {
                        send = Some(Pick::Choices(vec![i]));
                    }
                }
            }
            undo = given.is_some() && Self::undo_button(ui, s);
        });
        if all {
            // Nothing is led anywhere while everything is on show.
            if send.is_some() {
                actions.push(Action::Message(
                    "Choose \"Guide me step by step\" to answer questions.".into(),
                ));
            }
        } else if send.is_some() {
            self.answer(&key, send);
        } else if undo {
            self.answer(&key, None);
        }
    }

    /// What a test concluded, on the original's pale yellow.
    fn result_box(
        &mut self,
        ui: &mut Ui,
        env: &Env,
        body: &[Block],
        at: Ctx,
        actions: &mut Vec<Action>,
    ) {
        let width = ui.available_width();
        let bg = ui.painter().add(Shape::Noop);
        let top = ui.cursor().min;
        let inner =
            Rect::from_min_size(top + vec2(18.0, 8.0), vec2(width - 36.0, f32::INFINITY));
        let mut child = ui.new_child(UiBuilder::new().max_rect(inner).id_salt("result"));
        self.blocks(&mut child, env, body, Ctx { compact: true, ..at }, actions);
        let r = Rect::from_min_max(top, pos2(top.x + width, child.min_rect().max.y + 6.0));
        ui.painter().set(
            bg,
            Shape::Rect(egui::epaint::RectShape::new(
                r,
                0,
                Color32::from_rgb(240, 230, 140),
                Stroke::new(1.0, INK),
                StrokeKind::Inside,
            )),
        );
        ui.allocate_space(r.size());
    }

    /// Draws the tracks of a guided page: the steps done automatically and those left to the reader.
    #[allow(clippy::too_many_arguments)]
    fn tracks(
        &mut self,
        ui: &mut Ui,
        env: &Env,
        id: u32,
        automated: &[Block],
        manual: &[Block],
        at: Ctx,
        actions: &mut Vec<Action>,
    ) {
        let s = env.scale;
        let names = ["Automated Diagnostics", "Manual Diagnostics"];
        let (all, auto) = {
            let walk = self.walked();
            (walk.all, manual.is_empty() || walk.automated.contains(&id))
        };
        if all {
            for (name, body) in names.iter().zip([automated, manual]) {
                if !body.is_empty() {
                    ui.label(egui::RichText::new(*name).font(theme::doc_bold(SIZE * s)));
                    ui.add_space(6.0 * s);
                    ui.push_id(*name, |ui| self.blocks(ui, env, body, at, actions));
                }
            }
            return;
        }
        let mut switch = None;
        ui.horizontal(|ui| {
            for (i, (name, body)) in names.iter().zip([automated, manual]).enumerate() {
                if !body.is_empty() && Self::choice(ui, s, name, auto == (i == 0)).clicked() {
                    switch = Some(i == 0);
                }
            }
        });
        ui.add_space(8.0 * s);
        let body = if auto { automated } else { manual };
        ui.push_id(auto, |ui| self.blocks(ui, env, body, at, actions));
        if let Some(to) = switch.filter(|&to| to != auto) {
            if to {
                self.walked().automated.insert(id);
            } else {
                self.walked().automated.remove(&id);
            }
            self.reopen();
        }
    }

    /// The picture for a package file, loaded once and kept as a texture.
    fn texture(&mut self, ctx: &egui::Context, env: &Env, entry: usize) -> Option<TextureHandle> {
        self.textures
            .entry(entry)
            .or_insert_with(|| {
                let picture = media::load_entry(&env.manual.pkg, entry).ok()?;
                let (w, h) = picture.size();
                let want = if picture.is_vector() { 600 } else { (w as u32).min(1600) };
                let want = super::viewer::within(ctx, want as f32, w, h) as u32;
                let img = picture.render(want.max(16), 0)?;
                let color = egui::ColorImage::from_rgba_unmultiplied(
                    [img.width() as usize, img.height() as usize],
                    img.as_raw(),
                );
                Some(ctx.load_texture("inline", color, TextureOptions::LINEAR))
            })
            .clone()
    }

    /// Draws a warning, caution or note: its border, icons, label and text.
    #[allow(clippy::too_many_arguments)]
    fn alert(
        &mut self,
        ui: &mut Ui,
        env: &Env,
        kind: AlertKind,
        icons: &[usize],
        body: &[Block],
        indent: f32,
        at: Ctx,
        actions: &mut Vec<Action>,
    ) {
        let s = env.scale;
        let (label, colour, text) = match kind {
            AlertKind::Warning => ("WARNING", theme::WARNING, Color32::WHITE),
            AlertKind::Caution => ("CAUTION", theme::CAUTION, Color32::BLACK),
            AlertKind::Note => ("NOTE", theme::NOTE, Color32::WHITE),
        };
        let full = ui.available_width();
        let indent = indent.min(full * 0.3);
        let width = full - indent;
        let top = ui.cursor().min + vec2(indent, 0.0);
        let border = if at.compact { 7.0 } else { 12.0 };
        let bg = ui.painter().add(Shape::Noop);
        let pad = match (width < 360.0, at.compact) {
            (true, _) => 8.0,
            (false, true) => 24.0,
            (false, false) => 50.0,
        };
        let inner = Rect::from_min_size(
            top + vec2(border + pad, border + 19.0),
            vec2((width - 2.0 * (border + pad)).max(60.0), f32::INFINITY),
        );
        let mut child = ui.new_child(UiBuilder::new().max_rect(inner).id_salt("alert"));
        // Badge.
        let font = theme::doc_bold(20.0 * s);
        let g = child.painter().layout_no_wrap(label.to_string(), font, text);
        let triangle = if kind == AlertKind::Note { 0.0 } else { 28.0 * s };
        let badge_size = vec2(g.size().x + triangle + 28.0 * s, g.size().y + 14.0 * s);
        let (row, _) = child.allocate_exact_size(vec2(inner.width(), badge_size.y), Sense::hover());
        let badge = Rect::from_center_size(row.center(), badge_size);
        child.painter().rect(badge, 10, colour, Stroke::new(1.5, Color32::BLACK), StrokeKind::Inside);
        if triangle > 0.0 {
            let c = pos2(badge.min.x + 14.0 * s + 9.0 * s, badge.center().y);
            child.painter().add(Shape::convex_polygon(
                vec![c + vec2(0.0, -11.0) * s, c + vec2(12.0, 10.0) * s, c + vec2(-12.0, 10.0) * s],
                text,
                Stroke::NONE,
            ));
            child.painter().text(
                c + vec2(0.0, 2.5) * s,
                egui::Align2::CENTER_CENTER,
                "!",
                theme::doc_bold(14.0 * s),
                colour,
            );
        }
        child.painter().galley(
            pos2(badge.min.x + 14.0 * s + triangle, badge.center().y - g.size().y / 2.0),
            g,
            text,
        );
        child.add_space(16.0 * s);
        self.icon_row(&mut child, env, icons);
        self.blocks(&mut child, env, body, Ctx { compact: false, ..at }, actions);
        let r = Rect::from_min_max(top, pos2(top.x + width, child.min_rect().max.y + border + 2.0));
        ui.painter().set(bg, alert_frame(r, border, colour, kind));
        ui.allocate_space(vec2(full, r.height()));
    }

    /// Hazard pictures side by side, centred.
    fn icon_row(&mut self, ui: &mut Ui, env: &Env, icons: &[usize]) {
        if icons.is_empty() {
            return;
        }
        let s = env.scale;
        let textures: Vec<TextureHandle> = icons
            .iter()
            .filter_map(|&e| self.texture(ui.ctx(), env, e))
            .collect();
        let side = 92.0 * s;
        let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), side), Sense::hover());
        let total = textures.len() as f32 * (side + 12.0) - 12.0;
        let mut x = row.center().x - total / 2.0;
        for t in textures {
            let n = t.resolution_vec2();
            let k = (side / n.x).min(side / n.y);
            ui.painter().image(
                t.id(),
                Rect::from_center_size(pos2(x + side / 2.0, row.center().y), n * k),
                Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
                Color32::WHITE,
            );
            x += side + 12.0;
        }
        ui.add_space(14.0 * s);
    }

    /// Draws the list of a figure's sheets, or its inline drawings when figures are shown in line.
    fn figure_line(&mut self, ui: &mut Ui, env: &Env, f: usize, actions: &mut Vec<Action>) {
        let page = self.page.clone();
        let Some(fig) = page.figures.get(f) else { return };
        let s = env.scale;
        let width = ui.available_width();
        let top = ui.cursor().min;
        let head = Run {
            text: format!("Figure {}.  ", fig.number),
            bold: true,
            ..Default::default()
        };
        let present = fig.sheets.iter().filter(|x| x.1.is_some()).count();
        let spec = TextSpec { size: SIZE * s, bold: false, center: false };
        if fig.sheets.len() > 1 {
            let title = Run { text: format!("{}.", fig.title.trim_end_matches('.')), bold: true, ..Default::default() };
            self.rich(ui, env, &[head, title], spec, width, actions);
            for (i, (title, entry)) in fig.sheets.iter().enumerate() {
                let text = format!("{title} (Sheet {})", fig.sheet_of_total(i));
                ui.horizontal(|ui| {
                    ui.add_space(24.0 * s);
                    let rich = egui::RichText::new(text)
                        .font(theme::doc_font(SIZE * s))
                        .color(if entry.is_some() { theme::LINK } else { Color32::GRAY });
                    let label = egui::Label::new(rich).sense(Sense::click()).wrap();
                    let mut sheet = ui.add(label).on_hover_cursor(CursorIcon::PointingHand);
                    if let Some(path) = entry.and_then(|e| Self::package_path(env, e)) {
                        sheet = sheet.on_hover_text(path);
                    }
                    if sheet.clicked() {
                        self.show_figure(f, i);
                    }
                    if let (true, Some(e), Some(at)) =
                        (sheet.secondary_clicked(), entry, sheet.interact_pointer_pos())
                    {
                        if let Some(file) = self.file_ref(env, *e) {
                            self.text_pick = None;
                            self.offer(env, at, Some(file), None);
                        }
                    }
                });
            }
        } else {
            let title = Run {
                text: format!("{}.", fig.title.trim_end_matches('.')),
                link: (present > 0).then_some(Link::Figure(f)),
                bold: fig.sheets.is_empty(),
                ..Default::default()
            };
            self.rich(ui, env, &[head, title], spec, width, actions);
            if present == 0 && !fig.sheets.is_empty() {
                ui.label(
                    egui::RichText::new("(The graphic for this figure is not in the package.)")
                        .color(Color32::GRAY),
                );
            }
        }
        if env.inline {
            let caption = format!("Figure {}. {}", fig.number, fig.title);
            for (i, (title, entry)) in fig.sheets.iter().enumerate() {
                let Some(entry) = *entry else { continue };
                ui.add_space(8.0 * s);
                self.inline_art(ui, env, f, entry, &caption, actions);
                if fig.sheets.len() > 1 {
                    ui.vertical_centered(|ui| {
                        ui.label(
                            egui::RichText::new(format!("{title} (Sheet {})", fig.sheet_of_total(i)))
                            .font(theme::doc_font(SIZE * s * 0.9)),
                        );
                    });
                }
            }
        } else if self.figure == f && present > 0 && self.collapsed != Some(self.figure_first()) {
            marker(ui, pos2(top.x - 12.0, top.y + 11.0 * s));
        }
    }

    /// One drawing inside the text. It is prepared when it comes near the
    /// screen; clicking it, away from its clickable places, shows it in the
    /// pane beside the text. Right-clicking it offers other ways to open it.
    fn inline_art(
        &mut self,
        ui: &mut Ui,
        env: &Env,
        figure: usize,
        entry: usize,
        title: &str,
        actions: &mut Vec<Action>,
    ) {
        let width = ui.available_width();
        let tallest = 560.0 * env.scale;
        let near = ui.clip_rect().expand2(vec2(0.0, 600.0));
        let near = (near.min.y..=near.max.y).contains(&ui.cursor().min.y);
        if near && !self.art.contains_key(&entry) {
            let (tx, rx) = channel();
            let manual = env.manual.clone();
            let ctx = ui.ctx().clone();
            let want = ((width * ctx.pixels_per_point()).clamp(300.0, 1600.0)) as u32;
            std::thread::spawn(move || {
                let image = media::load_entry(&manual.pkg, entry).ok().and_then(|picture| {
                    let (w, h) = picture.size();
                    let want = if picture.is_vector() { want } else { want.min(w as u32) };
                    let want = super::viewer::within(&ctx, want as f32, w, h) as u32;
                    let img = picture.render(want.max(16), 0)?;
                    let image = egui::ColorImage::from_rgba_unmultiplied(
                        [img.width() as usize, img.height() as usize],
                        img.as_raw(),
                    );
                    Some((image, picture.words(), media::load_spots(&manual.pkg, entry)))
                });
                let _ = tx.send(image);
                ctx.request_repaint();
            });
            self.art.insert(entry, Art::Loading(rx));
        }
        if let Some(Art::Loading(rx)) = self.art.get(&entry) {
            let ready = match rx.try_recv() {
                Ok(Some((img, words, spots))) => {
                    let texture = ui.ctx().load_texture("inline", img, TextureOptions::LINEAR);
                    Some(Art::Ready(texture, words, spots))
                }
                Ok(None) | Err(TryRecvError::Disconnected) => Some(Art::Failed),
                Err(TryRecvError::Empty) => None,
            };
            if let Some(a) = ready {
                self.art.insert(entry, a);
            }
        }
        let mut hit = None;
        let mut menu = None;
        let mut offered = None;
        let open = match self.art.get(&entry) {
            Some(Art::Ready(t, words, spots)) => {
                let natural = t.resolution_vec2() / ui.ctx().pixels_per_point();
                let k = (width / natural.x).min(tallest / natural.y).min(1.0);
                let (row, _) = ui.allocate_exact_size(vec2(width, natural.y * k), Sense::hover());
                let r = Rect::from_center_size(row.center(), natural * k);
                ui.painter().image(
                    t.id(),
                    r,
                    Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
                    Color32::WHITE,
                );
                let response = ui.interact(r, ui.scope_id().with(("art", entry)), Sense::click());
                theme::named(&response, egui::accesskit::Role::Image, title);
                let chosen = self.callout.as_deref().filter(|_| self.figure == figure);
                let callouts = self.page.figures.get(figure).map(callout_numbers).unwrap_or_default();
                let areas = viewer::areas(spots, words, &callouts, chosen);
                let over = response.hover_pos().and_then(|p| viewer::under(&areas, r, 0, p));
                viewer::paint_areas(ui.painter(), r, 0, &areas, chosen, over);
                let at = response.interact_pointer_pos().filter(|_| response.clicked());
                let on = at.and_then(|p| viewer::under(&areas, r, 0, p).map(|i| (p, i)));
                if let Some((p, i)) = on {
                    hit = areas[i].hit();
                    if hit.is_none() {
                        menu = Some(viewer::Menu::new(p, areas[i].links()));
                    }
                }
                if response.secondary_clicked() {
                    offered = response.interact_pointer_pos();
                }
                let response = response.on_hover_cursor(CursorIcon::PointingHand);
                if over.is_none() {
                    let tip = format!(
                        "Click to show it in the side pane. Right-click for more choices.\n{}",
                        Self::package_path(env, entry).unwrap_or_default()
                    );
                    response.on_hover_text(tip).clicked() && on.is_none()
                } else {
                    false
                }
            }
            other => {
                let text = match other {
                    Some(Art::Failed) => {
                        "This graphic could not be drawn here. Click to try it in the side pane."
                    }
                    _ => "Loading drawing…",
                };
                let (row, response) =
                    ui.allocate_exact_size(vec2(width, 120.0 * env.scale), Sense::click());
                if response.secondary_clicked() {
                    offered = response.interact_pointer_pos();
                }
                let response = match Self::package_path(env, entry) {
                    Some(path) => response.on_hover_text(path),
                    None => response,
                };
                ui.painter().text(
                    row.center(),
                    egui::Align2::CENTER_CENTER,
                    text,
                    theme::ui_font(15.0),
                    Color32::GRAY,
                );
                theme::named(&response, egui::accesskit::Role::Image, title);
                response.clicked()
            }
        };
        if menu.is_some() {
            self.menu = menu;
            self.menu_on = entry;
        }
        // Only the drawing the menu was opened on takes its answer.
        if self.menu_on == entry {
            hit = hit.or_else(|| viewer::choose(ui.ctx(), &mut self.menu));
        }
        if let Some(hit) = hit {
            self.hit(env, figure, entry, hit, actions);
        }
        if let (Some(at), Some(file)) = (offered, self.file_ref(env, entry)) {
            self.text_pick = None;
            self.offer(env, at, Some(file), None);
        }
        if open {
            let sheet = self.sheet_in(figure, entry);
            self.open_in_pane(figure, sheet);
        }
    }

    /// One entry of a parts list: a row of a table where there is room for the
    /// columns, and otherwise a card with a label beside each value.
    fn part(&mut self, ui: &mut Ui, env: &Env, p: &Part, at: Ctx, actions: &mut Vec<Action>) {
        if ui.available_width() >= PARTS_TABLE * env.scale {
            self.part_row(ui, env, p, at, actions);
        } else {
            self.part_card(ui, env, p, at, actions);
        }
    }

    /// The item number as a link, with "+" when it is on several drawings.
    fn item_link(&mut self, ui: &mut Ui, env: &Env, p: &Part, width: f32, center: bool) {
        let several = self.drawn_on(&p.drawings).len() > 1;
        let text = format!("{}{}", p.item, if several { "+" } else { "" });
        let font = theme::doc_font(SIZE * env.scale);
        let key = format!("item|{}|{}", env.path.display(), p.item);
        let colour = link_colour(env, &key);
        let galley = ui.painter().layout_no_wrap(text.clone(), font, colour);
        let (row, _) = ui.allocate_exact_size(vec2(width, LINE * env.scale), Sense::hover());
        let x = if center { row.center().x - galley.size().x / 2.0 } else { row.min.x };
        let area = Rect::from_min_size(
            pos2(x, row.center().y - galley.size().y / 2.0),
            galley.size(),
        );
        let link = ui.interact(area.expand(3.0), ui.scope_id().with("item"), Sense::click());
        ui.painter().galley(area.min, galley, colour);
        if link.hovered() || env.standard_links {
            ui.painter().hline(area.x_range(), area.max.y - 1.0, Stroke::new(1.0, colour));
        }
        theme::named(&link, egui::accesskit::Role::Link, &text);
        let mut tip = if several {
            "Choose which drawing to show".to_string()
        } else {
            "Show this item on the drawing".to_string()
        };
        if !p.uoc.is_empty() {
            tip = format!("{tip}\nUsable on code: {}", p.uoc);
        }
        let link = link.on_hover_cursor(CursorIcon::PointingHand).on_hover_text(tip);
        if link.clicked() {
            follow_noted(key);
            self.show_item(ui.ctx(), p, area.left_bottom());
        }
    }

    /// Description, and the lines kept under it.
    fn part_words(&mut self, ui: &mut Ui, env: &Env, p: &Part, at: Ctx, actions: &mut Vec<Action>) {
        let width = ui.available_width();
        let spec = TextSpec { size: SIZE * env.scale, bold: false, center: false };
        self.rich(ui, env, &p.runs, spec, width, actions);
        if self.folded.contains(&at.top) {
            return;
        }
        let uoc = Run { text: p.uoc.clone(), ..Default::default() };
        let uoc = (!p.uoc.is_empty()).then(|| ("UOC", vec![uoc]));
        for (label, runs) in uoc.iter().chain(&p.more) {
            let mut line = vec![Run { text: format!("{label}: "), bold: true, ..Default::default() }];
            line.extend(runs.iter().cloned());
            ui.push_id(label, |ui| self.rich(ui, env, &line, spec, width, actions));
        }
    }

    /// The icons at the end of a part: the assembly above it, its own list,
    /// supplemental lines and the cart.
    fn part_tools(
        &mut self,
        ui: &mut Ui,
        env: &Env,
        p: &Part,
        at: Ctx,
        right: Pos2,
        actions: &mut Vec<Action>,
    ) {
        let folded = self.folded.contains(&at.top);
        let more = !p.more.is_empty() || !p.uoc.is_empty();
        let fold = if folded {
            (Icon::Plus, "Show supplemental info")
        } else {
            (Icon::Minus, "Hide supplemental info")
        };
        // Right to left, each keeping its own place.
        let tools = [
            (p.orderable, (Icon::Cart, "Add to the parts cart")),
            (more, fold),
            (p.breakdown.is_some(), (Icon::Down, "View parts breakdown")),
            (p.nha.is_some(), (Icon::Higher, "View next higher assembly")),
        ];
        for (i, (there, (icon, tip))) in tools.into_iter().enumerate() {
            if !there {
                continue;
            }
            let min = pos2(right.x - 28.0 - 31.0 * i as f32, right.y);
            let r = Rect::from_min_size(min, vec2(28.0, 28.0));
            // A child of its own, so the icons do not push the row down.
            let mut child = ui.new_child(UiBuilder::new().max_rect(r).id_salt(("act", i)));
            if !theme::icon_button(&mut child, icon, r.size(), INK, tip).clicked() {
                continue;
            }
            match i {
                0 => actions.push(Action::Cart(CartItem {
                    order: 1,
                    fig: self.figure_of(p),
                    id: p.id.clone(),
                    manual: env.manual.dataset.id.clone(),
                    wp: env.manual.index.docs[self.doc as usize].wp.clone(),
                    item: p.item.clone(),
                    nsn: p.nsn.clone(),
                    partno: p.partno.clone(),
                    cagec: p.cagec.clone(),
                    description: p.description.clone(),
                    qty: p.qty.clone(),
                })),
                1 => {
                    if !self.folded.remove(&at.top) {
                        self.folded.insert(at.top);
                    }
                    self.heights[at.top.min(self.page.blocks.len() - 1)] = None;
                    // Lines put away are not found.
                    self.count_hits();
                }
                _ => {
                    let to = if i == 2 { &p.breakdown } else { &p.nha };
                    if let Some(l) = to.clone() {
                        self.follow(env, &l, false, actions);
                    }
                }
            }
        }
    }

    /// The number of the figure a part is drawn on.
    fn figure_of(&self, p: &Part) -> String {
        let figures = &self.page.figures;
        p.drawings
            .iter()
            .find_map(|a| figures.iter().find(|f| f.id == *a || f.sheet_ids.iter().any(|s| s == a)))
            .or_else(|| figures.first())
            .map(|f| f.number.clone())
            .unwrap_or_default()
    }

    /// A parts list line, laid out in columns as the original does on a wide window.
    fn part_row(&mut self, ui: &mut Ui, env: &Env, p: &Part, at: Ctx, actions: &mut Vec<Action>) {
        let s = env.scale;
        let width = ui.available_width();
        // The original's columns (see MECHANICS.md).
        let (item, smr, nsn, cagec, partno, qty, tools) =
            (75.0 * s, 78.0 * s, 169.0 * s, 75.0 * s, 175.0 * s, 62.0 * s, 125.0);
        let words = (width - item - smr - nsn - cagec - partno - qty - tools).max(140.0);
        let spec = TextSpec { size: SIZE * s, bold: false, center: false };
        ui.spacing_mut().item_spacing.y = 0.0;
        // The first part of a list carries the column names.
        let previous = self.page.blocks[..at.top.min(self.page.blocks.len())]
            .iter()
            .rev()
            .find(|b| !matches!(b, Block::Anchor(_)));
        if !matches!(previous, Some(Block::Part(_))) {
            let (head, _) = ui.allocate_exact_size(vec2(width, LINE * s + 8.0), Sense::hover());
            let mut x = head.min.x;
            for (name, w) in [
                ("ITEM", item),
                ("SMR", smr),
                ("NSN", nsn),
                ("CAGEC", cagec),
                ("PART NO.", partno),
                ("DESCRIPTION", words),
                ("QTY", qty),
            ] {
                let (to, align) = match name {
                    "ITEM" | "QTY" => (x + w / 2.0, egui::Align2::CENTER_CENTER),
                    _ => (x, egui::Align2::LEFT_CENTER),
                };
                let font = theme::doc_bold(SIZE * s * 0.9);
                ui.painter().text(pos2(to, head.center().y), align, name, font, INK);
                x += w;
            }
        }
        let (line, _) = ui.allocate_exact_size(vec2(width, 1.0), Sense::hover());
        ui.painter().rect_filled(line, 0, INK);
        ui.add_space(5.0);
        let top = ui.cursor().min;
        let mut x = top.x;
        let mut bottom = top.y + LINE * s;
        let columns = [item, smr, nsn, cagec, partno, words, qty];
        for (i, w) in columns.into_iter().enumerate() {
            let r = Rect::from_min_size(pos2(x, top.y), vec2((w - 8.0).max(20.0), f32::INFINITY));
            x += w;
            let mut child = ui.new_child(UiBuilder::new().max_rect(r).id_salt(("cell", i)));
            child.spacing_mut().item_spacing = vec2(0.0, 0.0);
            let value = match i {
                1 => &p.smr,
                2 => &p.nsn,
                3 => &p.cagec,
                4 => &p.partno,
                _ => &p.qty,
            };
            match i {
                0 => self.item_link(&mut child, env, p, r.width(), true),
                5 => {
                    self.part_words(&mut child, env, p, at, actions);
                    if !p.applic.is_empty() {
                        let run = [Run { text: p.applic.clone(), ..Default::default() }];
                        self.rich(&mut child, env, &run, spec, r.width(), actions);
                    }
                }
                _ if value.is_empty() => {}
                _ => {
                    let run = [Run { text: value.clone(), ..Default::default() }];
                    let center = TextSpec { center: i == 6, ..spec };
                    self.rich(&mut child, env, &run, center, r.width(), actions);
                }
            }
            bottom = bottom.max(child.min_rect().max.y);
        }
        self.part_tools(ui, env, p, at, pos2(top.x + width - 4.0, top.y - 3.0), actions);
        ui.allocate_space(vec2(width, (bottom - top.y).max(24.0)));
        ui.add_space(if at.compact { 2.0 } else { 5.0 });
    }

    /// A parts list entry on a narrow window: stacked as a card.
    fn part_card(&mut self, ui: &mut Ui, env: &Env, p: &Part, at: Ctx, actions: &mut Vec<Action>) {
        let s = env.scale;
        let width = ui.available_width();
        let (line, _) = ui.allocate_exact_size(vec2(width, 1.0), Sense::hover());
        ui.painter().rect_filled(line, 0, INK);
        ui.add_space(4.0);
        let top = ui.cursor().min;
        let column = (136.0 * s).min(width * 0.4);
        let rows: [(&str, &str); 8] = [
            ("ITEM:", &p.item),
            ("SMR:", &p.smr),
            ("NSN :", &p.nsn),
            ("CAGEC:", &p.cagec),
            ("PART NO:", &p.partno),
            ("DESCRIPTION:", &p.description),
            ("APPLICABLE:", &p.applic),
            ("QTY:", &p.qty),
        ];
        let spec = TextSpec { size: SIZE * s, bold: false, center: false };
        for (i, (label, value)) in rows.iter().enumerate() {
            if value.is_empty() {
                continue;
            }
            let y = ui.cursor().min.y;
            ui.painter().text(
                pos2(top.x + column, y + LINE * s / 2.0),
                egui::Align2::RIGHT_CENTER,
                *label,
                theme::doc_bold(SIZE * s),
                INK,
            );
            let r = Rect::from_min_size(
                pos2(top.x + column + 6.0, y),
                vec2((width - column - 6.0 - if i < 3 { 126.0 } else { 0.0 }).max(60.0), f32::INFINITY),
            );
            let mut child = ui.new_child(UiBuilder::new().max_rect(r).id_salt(("row", i)));
            child.spacing_mut().item_spacing = vec2(0.0, 0.0);
            match i {
                0 => self.item_link(&mut child, env, p, r.width(), false),
                5 => self.part_words(&mut child, env, p, at, actions),
                _ => {
                    let run = [Run { text: value.to_string(), ..Default::default() }];
                    self.rich(&mut child, env, &run, spec, r.width(), actions);
                }
            }
            let h = (child.min_rect().height()).max(LINE * s);
            ui.allocate_space(vec2(width, h));
        }
        self.part_tools(ui, env, p, at, pos2(top.x + width - 2.0, top.y), actions);
        // ui.cursor was moved by the buttons only if they were lowest.
        ui.add_space(if at.compact { 2.0 } else { 6.0 });
    }

    /// Draws a table, working out column widths and joining cells across rows and columns.
    fn table(&mut self, ui: &mut Ui, env: &Env, t: &Table, at: Ctx, actions: &mut Vec<Action>) {
        let s = env.scale;
        let n = t.cols.len().max(1);
        let avail = ui.available_width();
        let sum: f32 = t.cols.iter().sum::<f32>().max(0.001);
        // No column is narrower than its longest word; a table that then does
        // not fit scrolls sideways.
        let known = (!at.compact)
            .then(|| self.column_mins.get(&at.top))
            .flatten()
            .filter(|m| m.0 == s && m.1.len() == n)
            .map(|m| m.1.clone());
        let mins = known.unwrap_or_else(|| column_mins(ui, t, s, n));
        if !at.compact {
            self.column_mins.insert(at.top, (s, mins.clone()));
        }
        let least: f32 = mins.iter().sum();
        let mut widths: Vec<f32> = if t.cols.is_empty() {
            vec![avail]
        } else {
            t.cols.iter().zip(&mins).map(|(c, m)| (avail * c / sum).max(*m)).collect()
        };
        let total: f32 = widths.iter().sum();
        if !t.cols.is_empty() && total > avail && least <= avail {
            let extra: f32 = widths.iter().zip(&mins).map(|(w, m)| w - m).sum();
            let k = (avail - least) / extra.max(0.001);
            for (w, m) in widths.iter_mut().zip(&mins) {
                *w = m + (*w - m) * k;
            }
        }
        let total: f32 = widths.iter().sum();
        let mut starts = vec![0.0];
        for w in &widths {
            starts.push(starts.last().unwrap() + w);
        }
        // Rows of top-level tables are skipped when off screen.
        let key = (!at.compact).then_some(at.top);
        let draw = |me: &mut PageState, ui: &mut Ui, actions: &mut Vec<Action>, only: std::ops::Range<usize>| {
            ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
            let clip = ui.clip_rect();
            for (ri, row) in t.rows.iter().enumerate().skip(only.start).take(only.len()) {
                let top = ui.cursor().min;
                if let Some(h) = key.and_then(|k| me.rows.get(&(k, ri)).copied()) {
                    // Every row is drawn while a line or a word is being
                    // looked for.
                    let looking = me.find.left.is_some() && me.find.scroll > 0;
                    if me.flash.is_none()
                        && !looking
                        && (top.y + h < clip.min.y - 300.0 || top.y > clip.max.y + 300.0)
                    {
                        // Its matches still count towards the current one.
                        if me.find.left.is_some() {
                            if let Some(word) = me.find.word() {
                                let n = row
                                    .iter()
                                    .flat_map(|c| &c.blocks)
                                    .map(|b| matches_in(&me.page, b, false, &word))
                                    .sum();
                                me.find.pass(n);
                            }
                        }
                        ui.allocate_space(vec2(total, h));
                        continue;
                    }
                }
                let bg = ui.painter().add(Shape::Noop);
                let mut height: f32 = LINE * s;
                for (ci, cell) in row.iter().enumerate() {
                    let a = cell.col.min(n - 1);
                    let b = (a + cell.span.max(1)).min(n);
                    let r = Rect::from_min_size(
                        pos2(top.x + starts[a] + 6.0, top.y + 4.0),
                        vec2((starts[b] - starts[a] - 12.0).max(20.0), f32::INFINITY),
                    );
                    let mut child = ui.new_child(UiBuilder::new().max_rect(r).id_salt((ri, ci)));
                    child.set_clip_rect(
                        child.clip_rect().intersect(Rect::from_x_y_ranges(
                            r.min.x - 4.0..=r.max.x + 4.0,
                            clip.y_range(),
                        )),
                    );
                    let inside = Ctx { compact: true, ..at };
                    if cell.center {
                        for (bi, blk) in cell.blocks.iter().enumerate() {
                            let centred = match blk {
                                Block::Para { runs, indent: 0, label, .. } if label.is_empty() => {
                                    Some(Block::Para {
                                        runs: runs.clone(),
                                        indent: 0,
                                        label: String::new(),
                                        center: true,
                                    })
                                }
                                _ => None,
                            };
                            child.push_id(bi, |ui| {
                                me.block(ui, env, centred.as_ref().unwrap_or(blk), inside, actions)
                            });
                        }
                    } else {
                        me.blocks(&mut child, env, &cell.blocks, inside, actions);
                    }
                    height = height.max(child.min_rect().height());
                }
                let height = height + 8.0;
                let full = Rect::from_min_size(top, vec2(total, height));
                if ri < t.head {
                    ui.painter().set(bg, Shape::rect_filled(full, 0, Color32::from_rgb(0xE4, 0xE8, 0xEF)));
                }
                let line = Stroke::new(1.0, Color32::from_gray(40));
                if ri + 1 == t.rows.len() {
                    ui.painter().line_segment([full.left_bottom(), full.right_bottom()], line);
                }
                for cell in row {
                    let a = cell.col.min(n - 1);
                    let b = (a + cell.span.max(1)).min(n);
                    if !cell.joined {
                        let across = [top.x + starts[a], top.x + starts[b]];
                        ui.painter()
                            .line_segment([pos2(across[0], top.y), pos2(across[1], top.y)], line);
                    }
                    for x in [top.x + starts[a], top.x + starts[b]] {
                        ui.painter()
                            .line_segment([pos2(x, top.y), pos2(x, top.y + height)], line);
                    }
                }
                if let Some(k) = key {
                    me.rows.insert((k, ri), height);
                }
                ui.allocate_space(vec2(total, height));
            }
        };
        if total > avail + 1.0 {
            egui::ScrollArea::horizontal().scroll_source(theme::scroll_source()).id_salt(("table", at.top)).show(ui, |ui| {
                draw(self, ui, actions, 0..t.rows.len());
                ui.add_space(12.0);
                keys::sideways(ui, Pane::Text);
            });
        } else {
            let table_top = ui.cursor().min;
            ui.scope(|ui| draw(self, ui, actions, 0..t.rows.len()));
            // A long table keeps its header rows at the top of the page area while it is
            // scrolled (MIL-STD-40051E A.5.1.7 c): they are drawn again over the rows that
            // have gone past, once the real ones have scrolled out of sight.
            let clip = ui.clip_rect();
            let bottom = ui.cursor().min.y;
            let head_h: f32 = key
                .map(|k| (0..t.head).filter_map(|ri| self.rows.get(&(k, ri)).copied()).sum())
                .unwrap_or(0.0);
            if t.head > 0 && head_h > 0.0 && table_top.y + head_h < clip.min.y && bottom > clip.min.y + head_h + 24.0 {
                let r = Rect::from_min_size(pos2(table_top.x, clip.min.y), vec2(total, head_h));
                ui.painter().rect_filled(r, 0, Color32::WHITE);
                let mut child = ui.new_child(
                    UiBuilder::new().max_rect(Rect::from_min_size(r.min, vec2(total, f32::INFINITY))).id_salt(("sticky", at.top)),
                );
                draw(self, &mut child, actions, 0..t.head);
                #[cfg(test)]
                {
                    self.sticky_head = true;
                }
            }
        }
    }

    // ---- text --------------------------------------------------------------

    /// Follows a link: shows a figure, goes to a line, opens another page or file, or a web address.
    fn follow(&mut self, env: &Env, link: &Link, new_tab: bool, actions: &mut Vec<Action>) {
        follow_noted(link_key(env.path, link));
        match link {
            Link::Figure(f) => self.show_figure(*f, 0),
            Link::Anchor(id) => self.go_to_id(id),
            Link::Url(u) => actions.push(Action::Url(u.clone())),
            Link::File(entry) => {
                let Some(e) = env.manual.pkg.entries.get(*entry) else { return };
                let manual = PathBuf::from(env.path);
                let page = env.manual.doc_by_path(&package::normalize(&e.path));
                let place = match page.and_then(|d| env.manual.index.docs.get(d as usize)) {
                    Some(d) => Place::Page { manual, doc: d.path.clone() },
                    None if !new_tab && self.sheet_of(*entry).is_some() => {
                        if let Some((f, s)) = self.sheet_of(*entry) {
                            self.open_in_pane(f, s);
                        }
                        return;
                    }
                    None if (package::extension(&e.path) == "pdf" || media::is_picture(&e.path))
                        && !new_tab =>
                    {
                        self.open_file(*entry);
                        return;
                    }
                    None => Place::File { manual, entry: *entry },
                };
                actions.push(if new_tab {
                    Action::NewTab(place, Jump::Top)
                } else {
                    Action::Go(place, Jump::Top)
                });
            }
            Link::Callout { figure, label } => {
                if let Some(f) = self.page.figures.iter().position(|f| &f.id == figure) {
                    let sheet = if f == self.figure { self.sheet } else { 0 };
                    self.show_figure(f, sheet);
                    self.callout = Some(label.clone());
                    return;
                }
                let doc = env.manual.refs.ids.get(figure).map(|i| i.doc);
                let Some(d) = doc.and_then(|d| env.manual.index.docs.get(d as usize)) else {
                    return;
                };
                let place = Place::Page { manual: PathBuf::from(env.path), doc: d.path.clone() };
                let jump = Jump::Callout { figure: figure.clone(), label: label.clone() };
                actions.push(if new_tab {
                    Action::NewTab(place, jump)
                } else {
                    Action::Go(place, jump)
                });
            }
            Link::Doc { doc, anchor } => {
                let Some(d) = env.manual.index.docs.get(*doc as usize) else { return };
                let place = Place::Page { manual: PathBuf::from(env.path), doc: d.path.clone() };
                let jump = anchor.clone().map(Jump::Anchor).unwrap_or(Jump::Top);
                actions.push(if new_tab {
                    Action::NewTab(place, jump)
                } else {
                    Action::Go(place, jump)
                });
            }
        }
    }

    /// Draws a paragraph of runs with links, highlights, wrapping and clicks.
    fn rich(
        &mut self,
        ui: &mut Ui,
        env: &Env,
        runs: &[Run],
        spec: TextSpec,
        width: f32,
        actions: &mut Vec<Action>,
    ) {
        self.rich_colored(ui, env, runs, spec, width, INK, actions);
    }

    /// Selectable, wrapped text with clickable links and search highlights.
    #[allow(clippy::too_many_arguments)]
    fn rich_colored(
        &mut self,
        ui: &mut Ui,
        env: &Env,
        runs: &[Run],
        spec: TextSpec,
        width: f32,
        color: Color32,
        actions: &mut Vec<Action>,
    ) {
        let text = doc::plain(runs);
        if text.is_empty() {
            return;
        }
        // "Find on this page" marks exactly what was typed, wherever it is;
        // otherwise the words of the manual search that led here are marked.
        let finding = self.find.word().filter(|_| self.find.open);
        let marks = match &finding {
            Some(word) => find_ranges(&text, word),
            None => env
                .marks
                .map(|(w, phrase)| search::highlight(&text, w, *phrase))
                .unwrap_or_default(),
        };
        // The match to bring into view: the one "find" is on, or the first of a
        // searched-for word that led into a long table.
        let wanted = self.find.pass(marks.len()).map(|i| marks[i].clone());
        let current = wanted.clone().filter(|_| finding.is_some());
        let mut job = LayoutJob::default();
        job.wrap.max_width = width;
        job.halign = if spec.center { Align::Center } else { Align::LEFT };
        let mut links: Vec<(usize, usize, &Link)> = Vec::new();
        let (mut byte, mut chars) = (0usize, 0usize);
        let line_height = Some((spec.size * LINE / SIZE).round());
        for run in runs {
            let end = byte + run.text.len();
            let font: FontId = if run.bold || spec.bold {
                theme::doc_bold(spec.size)
            } else {
                theme::doc_font(spec.size)
            };
            let format = TextFormat {
                font_id: font,
                color: match &run.link {
                    Some(l) => link_colour(env, &link_key(env.path, l)),
                    None => color,
                },
                italics: run.italic,
                line_height,
                underline: match &run.link {
                    Some(l) if env.standard_links => Stroke::new(1.0, link_colour(env, &link_key(env.path, l))),
                    _ => Stroke::NONE,
                },
                ..Default::default()
            };
            // Split the run where highlights start and end.
            let mut cuts = vec![byte, end];
            for m in &marks {
                for c in [m.start, m.end] {
                    if c > byte && c < end && text.is_char_boundary(c) {
                        cuts.push(c);
                    }
                }
            }
            cuts.sort_unstable();
            cuts.dedup();
            for pair in cuts.windows(2) {
                let mut f = format.clone();
                let inside = |m: &Range<usize>| pair[0] >= m.start && pair[1] <= m.end;
                if current.as_ref().is_some_and(inside) {
                    f.background = theme::MARK_CURRENT;
                } else if marks.iter().any(inside) {
                    f.background = theme::MARK;
                }
                job.append(&text[pair[0]..pair[1]], 0.0, f);
            }
            let count = run.text.chars().count();
            if let Some(l) = &run.link {
                links.push((chars, chars + count, l));
            }
            chars += count;
            byte = end;
        }
        let galley = ui.painter().layout_job(job);
        // On a touch screen a paragraph must not take the drag (it would stop the page
        // scrolling whenever a finger lands on a line); a press still taps and holds.
        let sense = if theme::touch() { Sense::CLICK } else { Sense::CLICK | Sense::DRAG };
        let (rect, response) = ui.allocate_exact_size(vec2(width, galley.size().y), sense);
        let origin = if spec.center { pos2(rect.center().x, rect.min.y) } else { rect.min };
        if let Some(m) = &wanted {
            let first = egui::text::CCursor::new(text[..m.start].chars().count());
            let spot = galley.pos_from_cursor(first).translate(origin.to_vec2());
            if self.find.scroll > 0 && !ui.clip_rect().contains_rect(spot) {
                ui.scroll_to_rect(spot, Some(Align::Center));
            }
            #[cfg(test)]
            {
                self.find.shown = Some((text[m.start..].to_string(), spot));
            }
        }
        if !ui.is_rect_visible(rect) {
            return;
        }
        #[cfg(test)]
        {
            let mut index = 0;
            for row in &galley.rows {
                for g in &row.row.glyphs {
                    if let Some(l) = links.iter().find(|l| index == l.0) {
                        let r = Rect::from_min_size(
                            origin + row.pos.to_vec2() + vec2(g.pos.x, 0.0),
                            vec2(g.advance_width, row.row.size.y),
                        );
                        self.link_spots.push((r, l.2.clone()));
                    }
                    index += 1;
                }
                index += usize::from(row.ends_with_newline);
            }
        }
        let under = |p: Pos2| -> Option<&Link> {
            let mut index = 0;
            for row in &galley.rows {
                for g in &row.row.glyphs {
                    let r = Rect::from_min_size(
                        origin + row.pos.to_vec2() + vec2(g.pos.x, 0.0),
                        vec2(g.advance_width, row.row.size.y),
                    );
                    if r.contains(p) {
                        return links.iter().find(|l| index >= l.0 && index < l.1).map(|l| l.2);
                    }
                    index += 1;
                }
                if row.ends_with_newline {
                    index += 1;
                }
            }
            None
        };
        let hovered = if links.is_empty() { None } else { response.hover_pos().and_then(under) };
        let clicked = (response.clicked() || response.middle_clicked())
            .then(|| response.interact_pointer_pos().and_then(under))
            .flatten()
            .cloned();
        // A finger drags to scroll, so on a touch screen a touch never selects the words
        // (holding a press opens the menu to copy them instead).
        // (That call is also what draws the words, so the touch layout draws them itself.)
        if theme::touch() {
            ui.painter().galley(origin, galley.clone(), color);
        } else {
            egui::text_selection::LabelSelectionState::label_text_selection(
                ui,
                &response,
                origin,
                galley.clone(),
                color,
                Stroke::NONE,
            );
        }
        // After the text selection, which would otherwise put the text cursor
        // back over a link.
        if hovered.is_some() {
            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        }
        // What the link is, then where it leads inside the manual.
        let tip = hovered.and_then(|l| {
            let head = match l {
                Link::Doc { doc, .. } => {
                    env.manual.index.docs.get(*doc as usize).map(|_| env.manual.heading(*doc))
                }
                Link::Url(u) => Some(u.clone()),
                Link::File(e) => env.manual.pkg.entries.get(*e).map(|e| {
                    if media::is_picture(&e.path) || package::extension(&e.path) == "pdf" {
                        "Show this in the side pane".to_string()
                    } else {
                        package::file_name(&e.path).to_string()
                    }
                }),
                Link::Callout { .. } => Some("Show this on the drawing".into()),
                Link::Figure(_) => Some("Show this drawing in the side pane".into()),
                Link::Anchor(_) => None,
            };
            let path = self.link_path(env, l);
            let tip = match (head, path) {
                (Some(h), Some(p)) => Some(format!("{h}\n{p}")),
                (h, p) => h.or(p),
            };
            // An abbreviation or defined term says what it means.
            match (self.meaning_of(env, l), tip) {
                (Some(m), Some(t)) => Some(format!("{m}\n\n{t}")),
                (m, t) => m.or(t),
            }
        });
        if let Some(t) = tip {
            response.clone().on_hover_text_at_pointer(t);
        }
        if response.secondary_clicked() {
            let at = response.interact_pointer_pos();
            let link = at.and_then(under).cloned();
            if let Some(at) = at {
                // A press held on a touch screen also works on the word under the finger.
                self.text_pick = theme::touch().then(|| {
                    let spot = galley.cursor_from_pos(at.to_vec2() - origin.to_vec2());
                    (word_at(&text, spot.index.0), text.to_string())
                });
                let file = link.as_ref().and_then(|l| self.file_of(env, l));
                self.offer(env, at, file, link);
            }
        }
        if let Some(link) = clicked {
            let new_tab = response.middle_clicked() || ui.input(|i| i.modifiers.command);
            self.follow(env, &link, new_tab, actions);
        }
        // Links can be reached with Tab and opened with Enter.
        for (n, &(from, to, link)) in links.iter().enumerate() {
            // Where the first line of the link was drawn.
            let mut area = Rect::NOTHING;
            let mut index = 0;
            for row in &galley.rows {
                for g in &row.row.glyphs {
                    if index >= from && index < to {
                        area = area.union(Rect::from_min_size(
                            origin + row.pos.to_vec2() + vec2(g.pos.x, 0.0),
                            vec2(g.advance_width, row.row.size.y),
                        ));
                    }
                    index += 1;
                }
                index += usize::from(row.ends_with_newline);
                if area.is_positive() {
                    break;
                }
            }
            if !area.is_positive() {
                continue;
            }
            // A file open beside the text has an arrow by its link.
            if self.file.as_ref().is_some_and(|f| matches!(link, Link::File(e) if *e == f.entry)) {
                self.file_mark = Some(area.center().y);
            }
            let spot = ui.interact(
                area,
                response.id.with(("link", n)),
                Sense::focusable_noninteractive(),
            );
            let words: String = text.chars().skip(from).take(to - from).collect();
            theme::named(&spot, egui::accesskit::Role::Link, &words);
            keys::keep_arrows(&spot);
            if spot.has_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                let new_tab = ui.input(|i| i.modifiers.command);
                self.follow(env, link, new_tab, actions);
            }
        }
    }
}

impl PageState {
    /// What a link to a defined term or abbreviation means, if it is one.
    fn meaning_of(&self, env: &Env, link: &Link) -> Option<String> {
        let (doc, id) = match link {
            Link::Doc { doc, anchor: Some(id) } => (*doc, id),
            Link::Anchor(id) => (self.doc, id),
            _ => return None,
        };
        let info = env.manual.refs.ids.get(id)?;
        if info.kind != IdKind::Other || info.num.is_empty() {
            return None;
        }
        env.manual.definition(doc, id)
    }
}

// ---- Helpers that need no page state ----

/// The word around the character at `index` of `text`: letters, digits and the hyphens
/// and apostrophes inside a word. Empty when the finger was between words.
fn word_at(text: &str, index: usize) -> String {
    let chars: Vec<char> = text.chars().collect();
    let part = |c: char| c.is_alphanumeric() || matches!(c, '-' | '_' | '\'' | '’');
    // A press on the space just after a word means that word.
    let at = if chars.get(index).is_some_and(|&c| part(c)) {
        index
    } else if index > 0 && chars.get(index - 1).is_some_and(|&c| part(c)) {
        index - 1
    } else {
        return String::new();
    };
    let mut from = at;
    while from > 0 && part(chars[from - 1]) {
        from -= 1;
    }
    let mut to = at;
    while to < chars.len() && part(chars[to]) {
        to += 1;
    }
    let word: String = chars[from..to].iter().collect();
    word.trim_matches(['-', '_', '\'', '’']).to_string()
}

/// How a paragraph is set: type size, bold, centred.
#[derive(Clone, Copy)]
struct TextSpec {
    size: f32,
    bold: bool,
    center: bool,
}

use crate::doc::indent_width;

/// The publication's watermark, large and pale across the page, under the words.
fn watermark(ui: &Ui, rect: Rect, text: &str) {
    let text = text.trim();
    if text.is_empty() {
        return;
    }
    // "REV 5 Prelims" breaks after the number, as in the original.
    let text = match text.rfind(' ') {
        Some(i) if text.len() > 9 => format!("{}\n{}", &text[..i], &text[i + 1..]),
        _ => text.to_string(),
    };
    let size = (rect.width() / 12.0).clamp(36.0, 130.0);
    let colour = Color32::from_rgba_unmultiplied(120, 120, 120, 90);
    let mut job = egui::text::LayoutJob::simple(text, theme::doc_font(size), colour, f32::INFINITY);
    job.halign = Align::Center;
    let galley = ui.painter().layout_job(job);
    let angle: f32 = -0.7;
    // Turned about its own middle, which is then put at the middle of the page.
    let middle = galley.rect.center().to_vec2();
    let (sin, cos) = angle.sin_cos();
    let turned = vec2(middle.x * cos - middle.y * sin, middle.x * sin + middle.y * cos);
    let mut shape = egui::epaint::TextShape::new(rect.center() - turned, galley, colour);
    shape.angle = angle;
    ui.painter().add(shape);
}

/// The small triangle that marks the line a link jumped to.
fn marker(ui: &Ui, at: Pos2) {
    ui.painter().add(Shape::convex_polygon(
        vec![at + vec2(-4.0, -7.0), at + vec2(6.0, 0.0), at + vec2(-4.0, 7.0)],
        theme::SERVICE,
        Stroke::NONE,
    ));
}

/// The black tag that marks where applicability begins and ends.
fn banner(ui: &mut Ui, label: &str, start: bool, s: f32) {
    let height = 20.0 * s;
    if start {
        let g = ui.painter().layout(
            label.to_uppercase(),
            theme::doc_bold(15.0 * s),
            Color32::from_rgb(255, 255, 0),
            (ui.available_width() - 30.0).max(60.0),
        );
        let size = vec2(g.size().x + 10.0, g.size().y.max(height));
        let (r, _) = ui.allocate_exact_size(size + vec2(12.0, 0.0), Sense::hover());
        let body = Rect::from_min_size(r.min, size);
        ui.painter().rect_filled(body, 0, Color32::BLACK);
        ui.painter().add(Shape::convex_polygon(
            vec![body.right_top(), pos2(body.max.x + 10.0, body.center().y), body.right_bottom()],
            Color32::BLACK,
            Stroke::NONE,
        ));
        ui.painter().galley(
            pos2(body.min.x + 5.0, body.center().y - g.size().y / 2.0),
            g,
            Color32::from_rgb(255, 255, 0),
        );
    } else {
        let (r, _) = ui.allocate_exact_size(vec2(48.0 * s, height), Sense::hover());
        ui.painter().add(Shape::convex_polygon(
            vec![
                pos2(r.min.x, r.center().y),
                pos2(r.min.x + 10.0 * s, r.min.y),
                r.right_top(),
                r.right_bottom(),
                pos2(r.min.x + 10.0 * s, r.max.y),
            ],
            Color32::BLACK,
            Stroke::NONE,
        ));
    }
}

/// Striped border of warnings and cautions, plain border of notes.
fn alert_frame(r: Rect, border: f32, colour: Color32, kind: AlertKind) -> Shape {
    let mut shapes = vec![Shape::rect_filled(r, 10, colour)];
    if kind != AlertKind::Note {
        let step = 40.0;
        let core = r.shrink(2.0);
        let mut x = core.min.x - core.height();
        while x < core.max.x {
            // A 45° stripe cut to the rectangle.
            let points = [
                pos2(x, core.max.y),
                pos2(x + core.height(), core.min.y),
                pos2(x + core.height() + step / 2.0, core.min.y),
                pos2(x + step / 2.0, core.max.y),
            ];
            let clipped = clip_x(&points, core.min.x, core.max.x);
            if clipped.len() >= 3 {
                shapes.push(Shape::convex_polygon(clipped, Color32::BLACK, Stroke::NONE));
            }
            x += step;
        }
    }
    shapes.push(Shape::rect_filled(r.shrink(border), 8, Color32::WHITE));
    Shape::Vec(shapes)
}

/// Clip a convex polygon to a vertical band.
fn clip_x(points: &[Pos2], min: f32, max: f32) -> Vec<Pos2> {
    let mut out = points.to_vec();
    for (limit, keep_above) in [(min, true), (max, false)] {
        let inside = |p: Pos2| if keep_above { p.x >= limit } else { p.x <= limit };
        let mut next = Vec::new();
        for i in 0..out.len() {
            let (a, b) = (out[i], out[(i + 1) % out.len()]);
            if inside(a) {
                next.push(a);
            }
            if inside(a) != inside(b) {
                let t = (limit - a.x) / (b.x - a.x);
                next.push(pos2(limit, a.y + (b.y - a.y) * t));
            }
        }
        out = next;
        if out.is_empty() {
            break;
        }
    }
    out
}

/// Records, for each element id, the block it comes before.
fn collect_anchors(b: &Block, top: usize, out: &mut HashMap<String, usize>) {
    match b {
        Block::Anchor(id) => {
            out.entry(id.clone()).or_insert(top);
        }
        Block::Alert { body, .. } | Block::Boxed(body) | Block::Gate { body, .. } => {
            body.iter().for_each(|b| collect_anchors(b, top, out))
        }
        Block::Test(t) => t
            .body
            .iter()
            .chain(t.answers.iter().flat_map(|a| &a.result))
            .for_each(|b| collect_anchors(b, top, out)),
        Block::Tracks { automated, manual, .. } => {
            automated.iter().chain(manual).for_each(|b| collect_anchors(b, top, out))
        }
        Block::Table(t) => t
            .rows
            .iter()
            .flatten()
            .flat_map(|c| &c.blocks)
            .for_each(|b| collect_anchors(b, top, out)),
        _ => {}
    }
}

/// All the words of a block.
/// Where `word` (lower-cased) is in `text`, even inside a longer word.
fn find_ranges(text: &str, word: &str) -> Vec<Range<usize>> {
    let lower = text.to_ascii_lowercase();
    lower.match_indices(word).map(|(at, m)| at..at + m.len()).collect()
}

/// How many matches a block shows. It goes through the text in the pieces and
/// the order they are drawn in, so that the nth counted is the nth drawn.
fn matches_in(page: &Page, b: &Block, folded: bool, word: &str) -> usize {
    let count = |text: &str| find_ranges(text, word).len();
    let all = |v: &[Block]| v.iter().map(|b| matches_in(page, b, folded, word)).sum();
    match b {
        Block::Title { runs, .. } | Block::Heading { runs, .. } | Block::Para { runs, .. } => {
            count(&doc::plain(runs))
        }
        Block::EndTask => count("END OF TASK"),
        Block::Alert { body, .. } | Block::Boxed(body) | Block::Gate { body, .. } => all(body),
        Block::Test(t) => {
            let said: usize = t.answers.iter().map(|a| all(&a.result)).sum();
            all(&t.body) + said
        }
        Block::Tracks { automated, manual, .. } => all(automated) + all(manual),
        Block::Ask(a) => count(&doc::plain(&a.prompt)),
        Block::Table(t) => t.rows.iter().flatten().map(|c| all(&c.blocks)).sum::<usize>(),
        Block::Part(p) => {
            let mut n = count(&p.smr) + count(&p.nsn) + count(&p.cagec) + count(&p.partno);
            n += count(&doc::plain(&p.runs));
            if !folded {
                if !p.uoc.is_empty() {
                    n += count(&format!("UOC: {}", p.uoc));
                }
                for (label, runs) in &p.more {
                    n += count(&format!("{label}: {}", doc::plain(runs)));
                }
            }
            n + count(&p.applic) + count(&p.qty)
        }
        Block::Figure(f) => page.figures.get(*f).map_or(0, |f| {
            count(&format!("Figure {}.  {}.", f.number, f.title.trim_end_matches('.')))
        }),
        _ => 0,
    }
}

/// The plain text of a block, for find-on-page and counting hits.
fn block_text(page: &Page, b: &Block) -> String {
    let join = |v: &[Block]| v.iter().map(|b| block_text(page, b)).collect::<Vec<_>>().join(" ");
    match b {
        Block::Title { runs, .. } | Block::Heading { runs, .. } | Block::Para { runs, .. } => {
            doc::plain(runs)
        }
        Block::Alert { body, .. } | Block::Boxed(body) | Block::Gate { body, .. } => join(body),
        Block::Test(t) => {
            let said: Vec<String> = t.answers.iter().map(|a| join(&a.result)).collect();
            format!("{} {}", join(&t.body), said.join(" "))
        }
        Block::Tracks { automated, manual, .. } => {
            format!("{} {}", join(automated), join(manual))
        }
        Block::Ask(a) => format!("{} {}", doc::plain(&a.prompt), a.choices.join(" ")),
        Block::Table(t) => t
            .rows
            .iter()
            .flatten()
            .map(|c| join(&c.blocks))
            .collect::<Vec<_>>()
            .join(" "),
        Block::Part(p) => format!(
            "{} NSN {} P/N {} CAGEC {} SMR {} UOC {} QTY {}",
            p.description, p.nsn, p.partno, p.cagec, p.smr, p.uoc, p.qty
        ),
        Block::Figure(f) => page
            .figures
            .get(*f)
            .map(|f| format!("Figure {}. {}", f.number, f.title))
            .unwrap_or_default(),
        _ => String::new(),
    }
}

/// Height of the title bar over a drawing in the touch layout.
const TOUCH_TITLE: f32 = 48.0;

/// What was done with the title bar of the drawing pane, and the room left under it.
struct TitleTaps {
    body: Rect,
    close: bool,
    expand: bool,
    /// Another sheet was chosen.
    sheet: bool,
}

/// The title bar over a drawing in the touch layout: Night Blue, the title,
/// "expand" (only while the drawing is half the page) and a close button, and
/// a strip for the sheet choice under it when there are several sheets.
fn touch_title_bar(
    ui: &mut Ui,
    rect: Rect,
    title: &str,
    full: bool,
    sheets: Option<(&mut usize, usize, &[String], &str)>,
) -> TitleTaps {
    let bar = Rect::from_min_size(rect.min, vec2(rect.width(), TOUCH_TITLE));
    ui.painter().rect_filled(bar, 0, theme::NIGHT);
    let button = |ui: &mut Ui, from_right: f32, icon: Icon, tip: &str| {
        let r = Rect::from_min_size(
            pos2(bar.max.x - 52.0 * (from_right + 1.0), bar.min.y),
            vec2(52.0, bar.height()),
        );
        ui.scope_builder(UiBuilder::new().max_rect(r).id_salt(("figure-bar", tip)), |ui| {
            theme::icon_button(ui, icon, r.size(), theme::TEXT_LIGHT, tip)
        })
        .inner
        .clicked()
    };
    let close = button(ui, 0.0, Icon::Close, "Close the drawing");
    let expand = !full && button(ui, 1.0, Icon::Expand, "Show the drawing full screen");
    let right = bar.max.x - 52.0 * if full { 1.0 } else { 2.0 };
    theme::elided(
        ui.painter(),
        pos2(bar.min.x + 16.0, bar.center().y),
        title,
        theme::ui_bold(16.0),
        theme::TEXT_LIGHT,
        right - bar.min.x - 24.0,
    );
    let mut body = Rect::from_min_max(bar.left_bottom(), rect.max);
    let mut changed = false;
    if let Some((sheet, count, labels, total)) = sheets.filter(|s| s.1 > 1) {
        let strip = Rect::from_min_size(bar.left_bottom(), vec2(rect.width(), 44.0));
        ui.painter().rect_filled(strip, 0, theme::MIST);
        ui.painter()
            .line_segment([strip.left_bottom(), strip.right_bottom()], Stroke::new(1.0, theme::SILVER));
        ui.scope_builder(UiBuilder::new().max_rect(strip.shrink2(vec2(8.0, 4.0))), |ui| {
            ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                changed = viewer::sheet_control(ui, sheet, count, labels, total);
            });
        });
        body.min.y = strip.max.y;
    }
    TitleTaps { body, close, expand, sheet: changed }
}

/// Every callout number the page says something about, for one figure.
fn callout_numbers(figure: &doc::Figure) -> Vec<String> {
    let mut all = figure.callouts.clone();
    all.extend(figure.rows.iter().map(|r| r.0.clone()));
    all
}

#[cfg(test)]
mod word_tests {
    use super::word_at;

    #[test]
    fn the_word_under_a_finger_is_found() {
        let text = "Remove the cut-out (see Step 3).";
        assert_eq!(word_at(text, 2), "Remove");
        // The end of a word and the space after it both mean that word.
        assert_eq!(word_at(text, 5), "Remove");
        assert_eq!(word_at(text, 6), "Remove");
        // Hyphens join, brackets and full stops do not.
        assert_eq!(word_at(text, 13), "cut-out");
        assert_eq!(word_at(text, 19), "");
        assert_eq!(word_at(text, 21), "see");
        assert_eq!(word_at(text, 29), "3");
        // Between two spaces there is no word.
        assert_eq!(word_at("a  b", 2), "");
        assert_eq!(word_at("", 0), "");
        assert_eq!(word_at("x", 1), "x");
        assert_eq!(word_at("x", 9), "");
    }
}
