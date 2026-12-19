//! The left side panels: contents, history, notes and search.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use eframe::egui::{
    self, pos2, text::LayoutJob, vec2, Align2, Color32, Rect, Sense, Stroke, StrokeKind,
    TextFormat, Ui, UiBuilder,
};

use crate::dataset::{Category, Dataset};
use crate::manual::{kind, Manual};
use crate::package;
use crate::search::{self, Mode, Query, Results};
use crate::store::PageMark;

use super::keys::{self, Pane};
use super::theme::{self, Icon};
use super::{dialogs, App, Dialog, Jump, Panel, Place};

const ROW: f32 = 22.5;

/// The height of a row in the contents list: a finger's height in the touch layout.
fn row_height() -> f32 {
    if theme::touch() {
        48.0
    } else {
        ROW
    }
}

/// A row of a list in the touch layout: a white card with a Silver edge, or
/// Service Blue when it is the current one.
/// While a finger rests on it (and has not started to scroll) the card takes a shade, as
/// Android's own lists do.
fn touch_card(ui: &Ui, row: Rect, current: bool, resp: &egui::Response) {
    let card = row.shrink2(vec2(6.0, 2.0));
    let (fill, edge) = if current {
        (theme::SERVICE, theme::SERVICE)
    } else {
        (theme::CARD, theme::SILVER)
    };
    ui.painter().rect(card, 8, fill, Stroke::new(1.0, edge), StrokeKind::Inside);
    if resp.is_pointer_button_down_on() && !ui.input(|i| i.pointer.is_decidedly_dragging()) {
        let shade = if current { Color32::from_white_alpha(36) } else { Color32::from_black_alpha(22) };
        ui.painter().rect_filled(card, 8, shade);
    }
}

// ---- State of the side panels ----

/// State of the table-of-contents panel: which folds are open and whether to scroll to the current page.
#[derive(Default)]
pub struct TocState {
    open: HashMap<PathBuf, HashSet<usize>>,
    /// Open and scroll to the current page's entry.
    pub reveal: bool,
    /// Put the keyboard on the current entry.
    pub take_keys: bool,
    /// The entry the arrow keys are moving to.
    want: Option<usize>,
}

/// State of the notes panel: the selected note and the category shown.
#[derive(Default)]
pub struct NotesState {
    pub selected: Option<usize>,
    /// `None` shows every category.
    category: Option<String>,
}

/// What a search covers: the whole manual, or one section of it.
#[derive(Clone, PartialEq, Eq, Default)]
enum Scope {
    #[default]
    Manual,
    Section(PathBuf, usize),
    Page,
    All,
}

/// Everything the search panel remembers: the text, the mode, limits, results and progress.
pub struct SearchState {
    pub text: String,
    mode: Mode,
    scope: Scope,
    categories: u16,
    level: String,
    kinds: u16,
    use_config: bool,
    results: Vec<(PathBuf, Results)>,
    /// (result set, hit) in order of relevance.
    order: Vec<(usize, usize)>,
    by_category: [u32; 9],
    elapsed: f64,
    dirty: bool,
    changed_at: Option<Instant>,
    pub focus: bool,
    shown: usize,
    waiting: usize,
    context: (Option<PathBuf>, String),
}

impl Default for SearchState {
    /// The starting search settings: all words, no limits.
    fn default() -> Self {
        SearchState {
            text: String::new(),
            mode: Mode::AllWords,
            scope: Scope::Manual,
            categories: 0,
            level: String::new(),
            kinds: 0,
            use_config: true,
            results: Vec::new(),
            order: Vec::new(),
            by_category: [0; 9],
            elapsed: 0.0,
            dirty: false,
            changed_at: None,
            focus: false,
            shown: 60,
            waiting: 0,
            context: (None, String::new()),
        }
    }
}

impl SearchState {
    /// Sets the search text and marks the results out of date.
    pub fn set_text(&mut self, text: &str) {
        self.text = text.to_string();
        self.invalidate();
    }

    /// Typing: wait a moment before searching.
    pub fn changed(&mut self) {
        self.dirty = true;
        self.changed_at = Some(Instant::now());
        self.shown = 60;
    }

    /// Search the whole open manual for these words, as if they had been typed.
    pub fn look_for(&mut self, words: String) {
        self.text = words;
        self.scope = Scope::Manual;
        self.invalidate();
    }

    /// A filter or the data changed: search again now.
    pub fn invalidate(&mut self) {
        self.dirty = true;
        self.changed_at = None;
        self.shown = 60;
    }

    /// True while a search is waiting to start or running.
    pub fn pending(&self) -> bool {
        self.dirty || self.waiting > 0
    }

    /// True if any limit (type, section, level, kind) narrows the search.
    fn filtered(&self) -> bool {
        self.categories != 0 || !self.level.is_empty() || self.kinds != 0 || self.scope != Scope::Manual
    }
}

/// Runs once a frame: starts a new search when the text or limits changed, and collects results
/// from the search thread as they arrive.
pub fn run_search(app: &mut App, ctx: &egui::Context) {
    // Follow the page: some limits depend on it.
    let here = app.tab().place.manual().cloned();
    let page = match &app.tab().place {
        Place::Page { doc, .. } if app.search.scope == Scope::Page => doc.clone(),
        _ => String::new(),
    };
    if app.search.context != (here.clone(), page.clone()) {
        if matches!(&app.search.scope, Scope::Section(p, _) if Some(p) != here.as_ref()) {
            app.search.scope = Scope::Manual;
        }
        app.search.context = (here.clone(), page);
        app.search.invalidate();
    }
    if !app.search.dirty || app.panel != Some(Panel::Search) {
        return;
    }
    if let Some(at) = app.search.changed_at {
        let wait = Duration::from_millis(90);
        if at.elapsed() < wait {
            ctx.request_repaint_after(wait - at.elapsed());
            return;
        }
    }
    app.search.dirty = false;
    app.search.results.clear();
    app.search.order.clear();
    app.search.by_category = [0; 9];
    app.search.elapsed = 0.0;
    app.search.waiting = 0;

    let all = app.search.scope == Scope::All || here.is_none();
    let targets: Vec<PathBuf> = if all {
        app.store
            .library
            .iter()
            .map(|m| m.path.clone())
            .filter(|p| p.exists())
            .collect()
    } else {
        here.into_iter().collect()
    };
    if app.search.text.trim().is_empty() {
        return;
    }
    for path in targets {
        app.load(ctx, &path);
        let Some(manual) = app.manuals.get(&path).cloned() else {
            if app.loading_state(&path).is_some() {
                app.search.waiting += 1;
            }
            continue;
        };
        let mut docs: Option<HashSet<u32>> = match &app.search.scope {
            Scope::Section(_, node) if !all => Some(manual.docs_under(*node)),
            Scope::Page if !all => app.current_doc().map(|d| HashSet::from([d.2])),
            _ => None,
        };
        if let (true, Some(active)) = (app.search.use_config, app.active_config(&path)) {
            let applies = |d: &u32| {
                let toc = manual.index.docs[*d as usize].toc;
                toc == u32::MAX || manual.toc_applies(toc as usize, Some(&active))
            };
            docs = Some(match docs {
                Some(set) => set.into_iter().filter(applies).collect(),
                None => (0..manual.index.docs.len() as u32).filter(applies).collect(),
            });
        }
        let query = Query {
            text: app.search.text.clone(),
            mode: app.search.mode,
            kinds: app.search.kinds,
            categories: app.search.categories,
            level: app.search.level.clone(),
            docs,
        };
        let started = Instant::now();
        let results = search::run(&manual.index, &query);
        app.search.elapsed += started.elapsed().as_secs_f64() * 1000.0;
        for (total, n) in app.search.by_category.iter_mut().zip(results.by_category) {
            *total += n;
        }
        app.search.results.push((path, results));
    }
    let mut order: Vec<(usize, usize)> = app
        .search
        .results
        .iter()
        .enumerate()
        .flat_map(|(r, (_, res))| (0..res.hits.len()).map(move |h| (r, h)))
        .collect();
    if app.search.results.len() > 1 {
        order.sort_by_key(|&(r, h)| std::cmp::Reverse(app.search.results[r].1.hits[h].score));
    }
    app.search.order = order;
}

// ---- Drawing the panels ----

/// The title of a drawer section in the touch layout: centred, with Share and
/// a red "+" for notes.
fn touch_header(app: &mut App, ui: &mut Ui, title: &str) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 56.0), Sense::hover());
    ui.painter().text(
        r.center(),
        Align2::CENTER_CENTER,
        title,
        theme::ui_bold(20.0),
        theme::INK,
    );
    if app.panel == Some(Panel::Notes) {
        let share = Rect::from_center_size(pos2(r.max.x - 76.0, r.center().y), vec2(48.0, 48.0));
        let button = ui
            .scope_builder(UiBuilder::new().max_rect(share), |ui| {
                theme::icon_button(ui, Icon::Share, share.size(), theme::PANEL_SOFT, "Share notes")
            })
            .inner;
        share_menu(app, &button);
        let plus = Rect::from_center_size(pos2(r.max.x - 28.0, r.center().y), vec2(48.0, 48.0));
        let tap = ui.interact(plus, ui.scope_id().with("new-note"), Sense::click());
        let enabled = app.current_doc().is_some();
        let fill = if enabled { theme::SIGNAL } else { theme::SILVER };
        ui.painter().circle_filled(plus.center(), 18.0, fill);
        let arm = Stroke::new(2.5, Color32::WHITE);
        ui.painter().line_segment([plus.center() - vec2(8.0, 0.0), plus.center() + vec2(8.0, 0.0)], arm);
        ui.painter().line_segment([plus.center() - vec2(0.0, 8.0), plus.center() + vec2(0.0, 8.0)], arm);
        theme::named(&tap, egui::accesskit::Role::Button, "New note");
        if tap.clicked() && enabled {
            app.dialog = Dialog::new_note(app);
        }
    }
}

/// The title strip at the top of a panel.
fn header(app: &mut App, ui: &mut Ui, title: &str) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 42.0), Sense::hover());
    ui.painter().text(
        pos2(r.min.x + 10.0, r.center().y),
        Align2::LEFT_CENTER,
        title,
        theme::ui_font(15.0),
        theme::PANEL_TEXT,
    );
    // Notes are shared as a spreadsheet.
    if app.panel == Some(Panel::Notes) {
        let share = Rect::from_center_size(pos2(r.max.x - 95.0, r.center().y), vec2(26.0, 26.0));
        let button = ui
            .scope_builder(UiBuilder::new().max_rect(share), |ui| {
                theme::icon_button(ui, Icon::Share, share.size(), theme::PANEL_SOFT, "Share notes")
            })
            .inner;
        share_menu(app, &button);
    }
    let pin = Rect::from_center_size(pos2(r.max.x - 58.0, r.center().y), vec2(26.0, 26.0));
    let pinned = !app.store.panel_unpinned;
    let (icon, tip) = if pinned {
        (Icon::Pin, "Unpin: close this panel after opening a page")
    } else {
        (Icon::Unpinned, "Pin: keep this panel open")
    };
    let toggle = ui
        .scope_builder(UiBuilder::new().max_rect(pin), |ui| {
            theme::icon_button(ui, icon, pin.size(), theme::PANEL_SOFT, tip)
        })
        .inner;
    theme::named(&toggle, egui::accesskit::Role::Button, "Pin panel");
    if toggle.clicked() {
        app.store.panel_unpinned = pinned;
        app.dirty = true;
    }
    let x = Rect::from_center_size(pos2(r.max.x - 17.0, r.center().y), vec2(22.0, 22.0));
    let close = ui
        .scope_builder(UiBuilder::new().max_rect(x), |ui| {
            theme::icon_button(ui, Icon::Close, x.size(), theme::PANEL_SOFT, "Close panel")
        })
        .inner;
    if close.clicked() {
        app.panel = None;
    }
    ui.painter().line_segment(
        [r.left_bottom(), r.right_bottom()],
        Stroke::new(1.0, theme::SILVER),
    );
}

/// Draws whichever panel is chosen (contents, history, notes or search) in the left column.
pub fn show(app: &mut App, ui: &mut Ui, panel: Panel) {
    let full = ui.max_rect();
    let touch = theme::touch();
    // The touch layout's drawer has no resizing edge.
    let edge_width = if touch { 0.0 } else { 6.0 };
    ui.painter().rect_filled(full, 0, theme::PANEL);
    ui.painter().rect_filled(
        Rect::from_min_max(pos2(full.max.x - edge_width, full.min.y), full.max),
        0,
        theme::PANEL_EDGE,
    );
    ui.set_clip_rect(full);
    // Widgets on the pale panel.
    {
        let v = &mut ui.style_mut().visuals;
        *v = egui::Visuals::light();
        v.selection.bg_fill = theme::SERVICE;
        v.selection.stroke = Stroke::new(1.0, Color32::WHITE);
        v.hyperlink_color = theme::SERVICE;
        v.extreme_bg_color = Color32::WHITE;
        v.widgets.noninteractive.fg_stroke.color = theme::PANEL_TEXT;
        v.widgets.noninteractive.bg_stroke.color = theme::SILVER;
        v.widgets.inactive.fg_stroke.color = theme::PANEL_TEXT;
        v.widgets.inactive.bg_stroke = Stroke::new(1.0, theme::SILVER);
        v.widgets.inactive.weak_bg_fill = Color32::WHITE;
        v.widgets.hovered.bg_stroke = Stroke::new(1.0, theme::SERVICE);
    }
    ui.spacing_mut().item_spacing = vec2(6.0, 4.0);
    let inner = Rect::from_min_max(full.min, pos2(full.max.x - edge_width, full.max.y));
    let before = (app.active, app.tabs[app.active].place.clone());
    ui.scope_builder(UiBuilder::new().max_rect(inner), |ui| {
        ui.set_clip_rect(inner);
        let title = match panel {
            Panel::Toc => "Table of Contents",
            Panel::History => "History",
            Panel::Notes => "Notes",
            Panel::Search => "Search",
        };
        if touch {
            touch_header(app, ui, title);
        } else {
            header(app, ui, title);
        }
        keys::pane(ui.ctx(), Pane::Side, full);
        match panel {
            Panel::Toc => toc(app, ui),
            Panel::History => history(app, ui),
            Panel::Notes => notes(app, ui),
            Panel::Search => search_panel(app, ui),
        }
    });
    // The touch layout's drawer always closes once a page is chosen.
    let leaves = app.store.panel_unpinned || touch;
    if leaves && (app.active, &app.tabs[app.active].place) != (before.0, &before.1) {
        app.panel = None;
    }
    if touch {
        ui.expand_to_include_rect(full);
        return;
    }
    // The dark right edge drags to resize.
    let edge = Rect::from_min_max(pos2(full.max.x - 8.0, full.min.y), full.max);
    let drag = ui.interact(edge, ui.scope_id().with("panel_edge"), Sense::DRAG);
    if drag.hovered() || drag.dragged() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
    }
    if let (true, Some(p)) = (drag.dragged(), drag.interact_pointer_pos()) {
        app.panel_width[usize::from(panel == Panel::Search)] = (p.x - full.min.x).clamp(220.0, 900.0);
    }
    ui.expand_to_include_rect(full);
}

/// A line of grey help text.
fn hint(ui: &mut Ui, text: &str) {
    egui::Frame::new().inner_margin(egui::Margin::symmetric(10, 14)).show(ui, |ui| {
        ui.label(egui::RichText::new(text).color(theme::PANEL_SOFT));
    });
}

// ---- table of contents ------------------------------------------------------

/// The last fold-out of the document at `node` that the reader has got to.
fn reached(ds: &Dataset, node: usize, page: &super::page::PageState) -> usize {
    let mut best = (node, 0);
    let mut stack: Vec<usize> = ds.toc[node].children.iter().rev().copied().collect();
    while let Some(n) = stack.pop() {
        let part = &ds.toc[n];
        if !part.sub {
            continue;
        }
        if let Some(block) = page.part_block(&part.anchor, &part.title) {
            if block <= page.top_block + 2 && block >= best.1 {
                best = (n, block);
            }
        }
        stack.extend(part.children.iter().rev());
    }
    best.0
}

/// The widths of the contents panel's top buttons: all four controls (Previous, Next,
/// Collapse all, the package files icon) fit one line in the default panel width.
const PREVIOUS_W: f32 = 74.0;
const NEXT_W: f32 = 56.0;
const COLLAPSE_W: f32 = 94.0;
const FILES_W: f32 = 30.0;
const GAP: f32 = 8.0;
/// Room the whole top line needs: edge, three buttons, the icon, the gaps and the right edge.
const TOP_LINE: f32 = 6.0 + PREVIOUS_W + NEXT_W + COLLAPSE_W + FILES_W + 3.0 * GAP + 8.0;

/// The "Collapse all" button of the contents panel.
fn collapse_button(ui: &mut Ui) -> bool {
    theme::panel_button(ui, "Collapse all", COLLAPSE_W, true)
        .on_hover_text("Close every fold-out in the table of contents")
        .clicked()
}

/// Where the "a finger is sliding a heading" flag of the contents list is kept.
fn heading_slide_id(ui: &Ui) -> egui::Id {
    ui.scope_id().with("toc-heading-slide")
}

/// The sideways offset of a heading after the finger moved `dx` (to the left is negative),
/// held between 0 and `overflow`, the part of the text that does not fit.
fn slide_heading(offset: f32, overflow: f32, dx: f32) -> f32 {
    (offset - dx).clamp(0.0, overflow.max(0.0))
}

/// A contents heading on a touch screen. A heading that fits is drawn plain. One that is too
/// long ends in an ellipsis until a finger drags sideways inside its row; then the text
/// slides to show the rest. Up-and-down drags, taps and long presses are left to the list.
#[allow(clippy::too_many_arguments)]
fn heading_label(
    ui: &mut Ui,
    r: Rect,
    n: usize,
    at: egui::Pos2,
    text: &str,
    font: egui::FontId,
    color: Color32,
    room: f32,
) {
    let mut job = egui::text::LayoutJob::simple_singleline(text.to_string(), font.clone(), color);
    job.wrap = egui::text::TextWrapping::no_max_width();
    let galley = ui.painter().layout_job(job);
    let overflow = (galley.size().x - room).max(0.0);
    let id = ui.scope_id().with(("toc-heading-offset", n));
    let mut offset: f32 = ui.data(|d| d.get_temp(id)).unwrap_or(0.0);
    if overflow > 0.0 {
        let slide = heading_slide_id(ui);
        let (down, origin, latest, step) = ui.input(|i| {
            (i.pointer.any_down(), i.pointer.press_origin(), i.pointer.latest_pos(), i.pointer.delta())
        });
        // The first movement of a press decides what the press is: sideways on this
        // heading slides it; anything else belongs to the list.
        let mine = ui.data(|d| d.get_temp::<usize>(slide.with("row"))) == Some(n);
        if down && origin.is_some_and(|o| r.contains(o)) {
            let gone = latest.zip(origin).map_or(egui::Vec2::ZERO, |(l, o)| l - o);
            let undecided = ui.data(|d| d.get_temp::<bool>(slide.with("decided"))).is_none();
            if undecided && gone.length() > 8.0 {
                ui.data_mut(|d| {
                    d.insert_temp(slide.with("decided"), true);
                    if gone.x.abs() > gone.y.abs() {
                        d.insert_temp(slide, true);
                        d.insert_temp(slide.with("row"), n);
                    }
                });
            }
        }
        if down && mine {
            offset = slide_heading(offset, overflow, step.x);
            ui.data_mut(|d| d.insert_temp(id, offset));
            ui.ctx().request_repaint();
        }
        if !down {
            ui.data_mut(|d| {
                d.remove::<bool>(slide);
                d.remove::<bool>(slide.with("decided"));
                d.remove::<usize>(slide.with("row"));
            });
        }
    }
    let shown = ui.painter().with_clip_rect(Rect::from_min_max(
        pos2(at.x, r.min.y),
        pos2(at.x + room, r.max.y),
    ));
    if overflow > 0.0 && offset <= 0.0 {
        theme::elided(&shown, at, text, font, color, room);
    } else {
        let top = pos2(at.x - offset, at.y - galley.size().y / 2.0);
        shown.galley(top, galley, color);
    }
}

/// Draws the table of contents as a tree with fold-outs, the current page marked, and
/// Previous and Next buttons.
fn toc(app: &mut App, ui: &mut Ui) {
    let ctx = ui.ctx().clone();
    let row = row_height();
    let touch = theme::touch();
    let Some((path, manual)) = app.current_manual() else {
        hint(ui, "Open a manual to see its table of contents.");
        return;
    };
    let current = app.current_doc().and_then(|(_, m, d)| {
        let node = m.index.docs[d as usize].toc;
        if node == u32::MAX {
            return None;
        }
        Some(match &app.tabs[app.active].view {
            super::View::Page(p) => reached(&m.dataset, node as usize, p),
            _ => node as usize,
        })
    });
    let (previous, next) = (app.neighbour(false), app.neighbour(true));
    let mut collapse = false;
    let arriving = keys::arriving(&ctx, Pane::Side) | std::mem::take(&mut app.toc.take_keys);
    ui.add_space(10.0);
    ui.horizontal(|ui| {
        ui.add_space(6.0);
        ui.spacing_mut().item_spacing.x = GAP;
        if theme::panel_button(ui, "Previous", PREVIOUS_W, previous.is_some()).clicked() {
            if let Some(p) = previous.clone() {
                app.go(&ctx, p, Jump::Top);
            }
        }
        if theme::panel_button(ui, "Next", NEXT_W, next.is_some()).clicked() {
            if let Some(p) = next.clone() {
                app.go(&ctx, p, Jump::Top);
            }
        }
        // On a very narrow panel (a phone) this goes on a line of its own.
        if ui.max_rect().width() >= TOP_LINE {
            collapse |= collapse_button(ui);
        }
        // PDFs, videos and graphics carried inside the package.
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.add_space(8.0);
            let tip = "All files in this package";
            if theme::icon_button(ui, Icon::Folder, vec2(FILES_W, 30.0), theme::PANEL_SOFT, tip)
                .clicked()
            {
                app.go(&ctx, Place::Files { manual: path.clone() }, Jump::Top);
            }
        });
    });
    // The line above was too full to take it.
    if ui.max_rect().width() < TOP_LINE {
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.add_space(6.0);
            collapse |= collapse_button(ui);
        });
    }
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        ui.add_space(6.0);
        let wide = (ui.max_rect().width() - 12.0).max(80.0);
        if theme::panel_button(ui, "Figures and tables", wide, true).clicked() {
            app.dialog = Some(Dialog::Lists { tables: false });
        }
    });
    ui.add_space(6.0);

    let ds = &manual.dataset;
    let reveal = std::mem::take(&mut app.toc.reveal);
    let first_visit = !app.toc.open.contains_key(&path);
    let open = app.toc.open.entry(path.clone()).or_default();
    if first_visit || collapse {
        // As the original starts: shut, unless the manual has one top entry.
        open.clear();
        if ds.roots.len() == 1 {
            open.extend(ds.roots.iter().copied());
        }
    }
    if collapse {
        app.toc.want = None;
    }
    if reveal {
        let mut node = current;
        while let Some(p) = node.and_then(|n| ds.toc[n].parent) {
            open.insert(p);
            node = Some(p);
        }
    }
    let active = app.active_config(&path);
    let open = &app.toc.open[&path];
    // The marker sits on the current entry, or on the fold-out that hides it.
    let mut marked = current;
    let mut up = current;
    while let Some(p) = up.and_then(|n| ds.toc[n].parent) {
        if !open.contains(&p) {
            marked = Some(p);
        }
        up = Some(p);
    }
    // The rows that are visible with the current folding.
    let mut rows: Vec<(usize, usize)> = Vec::new();
    let mut stack: Vec<(usize, usize)> = ds.roots.iter().rev().map(|&n| (n, 0)).collect();
    while let Some((n, depth)) = stack.pop() {
        if !manual.toc_applies(n, active.as_ref()) {
            continue;
        }
        rows.push((n, depth));
        if open.contains(&n) {
            stack.extend(ds.toc[n].children.iter().rev().map(|&c| (c, depth + 1)));
        }
    }

    // The keyboard moves from the entry with the focus, kept from last frame.
    let focus_id = ui.scope_id().with("toc-focus");
    let focus: Option<(egui::Id, usize)> = ui.data(|d| d.get_temp(focus_id));
    let at_focus = focus
        .filter(|f| ui.memory(|m| m.has_focus(f.0)))
        .and_then(|f| rows.iter().position(|r| r.0 == f.1));
    let idle = ui.memory(|m| m.focused().is_none());
    if at_focus.is_some() || idle {
        let m = keys::moves(&ctx, Pane::Side);
        if m.any() && !rows.is_empty() {
            let from = at_focus
                .or_else(|| marked.and_then(|c| rows.iter().position(|r| r.0 == c)))
                .unwrap_or(0);
            let (n, _) = rows[from];
            let folder = !ds.toc[n].children.is_empty();
            let unfolded = open.contains(&n);
            let screen = ((ui.available_height() / row) as i64 - 1).max(1);
            let mut to = from as i64 + i64::from(m.down) + i64::from(m.pages) * screen;
            // Right opens a fold-out and goes into it; left closes it and
            // goes back out.
            let mut flip = false;
            if m.right > 0 && folder {
                if unfolded {
                    to += 1;
                } else {
                    flip = true;
                }
            } else if m.right < 0 {
                if folder && unfolded {
                    flip = true;
                } else if let Some(p) = ds.toc[n].parent {
                    to = rows.iter().position(|r| r.0 == p).map_or(to, |i| i as i64);
                }
            }
            to = match m.end {
                -1 => 0,
                1 => rows.len() as i64 - 1,
                _ => to.clamp(0, rows.len() as i64 - 1),
            };
            app.toc.want = Some(rows[to as usize].0);
            if flip {
                let set = app.toc.open.entry(path.clone()).or_default();
                if !set.remove(&n) {
                    set.insert(n);
                }
                ctx.request_repaint();
            }
        }
    }
    if arriving {
        app.toc.want = marked.or_else(|| rows.first().map(|r| r.0));
    }
    let want = app.toc.want;
    let open = &app.toc.open[&path];

    let mut area = egui::ScrollArea::both().scroll_source(theme::scroll_source())
        .id_salt(("toc", &path))
        .auto_shrink(false);
    // While a finger slides a long heading sideways the list must not slide up or down.
    if touch && ui.data(|d| d.get_temp::<bool>(heading_slide_id(ui))).unwrap_or(false) {
        area = area.scroll_source(egui::scroll_area::ScrollSource {
            drag: egui::scroll_area::DragScroll::Never,
            ..Default::default()
        });
    }
    if collapse {
        area = area.vertical_scroll_offset(0.0);
    }
    let seek = want.or(if reveal { marked } else { None });
    if reveal || want.is_some() {
        if let Some(at) = seek.and_then(|c| rows.iter().position(|r| r.0 == c)) {
            let view = ui.available_height();
            let y = at as f32 * row;
            let id = ui.make_persistent_id(egui::IdSalt::new(("toc", &path)));
            let old = egui::scroll_area::State::load(&ctx, id).map(|s| s.clamped_offset().y).unwrap_or(0.0);
            // Only move when the entry is out of sight.
            if want.is_some() {
                // One step at a time follows the focus line by line.
                if y < old {
                    area = area.vertical_scroll_offset(y);
                } else if y + row > old + view - 4.0 {
                    area = area.vertical_scroll_offset(y + row - view + 4.0);
                }
            } else if y < old || y > old + view - row * 3.0 {
                area = area.vertical_scroll_offset((y - view * 0.35).max(0.0));
            }
        }
    }
    let mut toggle = None;
    let mut open_node = None;
    let mut within = None;
    let mut got = false;
    ui.spacing_mut().item_spacing.y = 0.0;
    area.show_rows(ui, row, rows.len(), |ui, range| {
        let deepest = rows[range.clone()].iter().map(|r| r.1).max().unwrap_or(0);
        let width = if touch {
            ui.available_width()
        } else {
            ui.available_width().max(deepest as f32 * 40.0 + 300.0)
        };
        for &(n, depth) in &rows[range] {
            let node = &ds.toc[n];
            let (r, resp) = ui.allocate_exact_size(vec2(width, row), Sense::click());
            let here = marked == Some(n);
            let folder = !node.children.is_empty();
            let unfolded = open.contains(&n);
            let x = r.min.x + 29.0 + depth as f32 * if touch { 20.0 } else { 40.0 };
            // The current entry is filled blue with white writing.
            if touch {
                touch_card(ui, r, here, &resp);
            } else if here {
                ui.painter().rect_filled(r, 0, theme::SERVICE);
            } else if resp.hovered() {
                ui.painter().rect_filled(r, 0, theme::HOVER);
            }
            let mark = if here { Color32::WHITE } else { theme::PANEL_SOFT };
            let arrow = Rect::from_center_size(pos2(x, r.center().y), vec2(20.0, row));
            if folder {
                let c = arrow.center();
                let shape = if unfolded {
                    egui::Shape::convex_polygon(
                        vec![c + vec2(5.0, -5.0), c + vec2(5.0, 5.0), c + vec2(-5.0, 5.0)],
                        mark,
                        Stroke::NONE,
                    )
                } else {
                    egui::Shape::closed_line(
                        vec![c + vec2(-3.0, -5.5), c + vec2(4.0, 0.0), c + vec2(-3.0, 5.5)],
                        Stroke::new(1.3, mark),
                    )
                };
                ui.painter().add(shape);
            }
            if here && !touch {
                ui.painter().rect_filled(
                    Rect::from_min_size(pos2(x - 27.0, r.min.y), vec2(5.0, row)),
                    0,
                    theme::CURRENT,
                );
            }
            let mut label = manual.toc_label(n);
            if let Some(wp) = manual.toc_number(n) {
                label = format!("{label}  [{wp}]");
            }
            theme::named(&resp, egui::accesskit::Role::TreeItem, &label);
            if want == Some(n) {
                resp.request_focus();
                got = true;
            }
            if resp.has_focus() || want == Some(n) {
                ui.data_mut(|d| d.insert_temp(focus_id, (resp.id, n)));
                keys::keep_arrows(&resp);
                let menu = ui.input_mut(|i| {
                    i.consume_key(egui::Modifiers::SHIFT, egui::Key::F10)
                });
                if menu {
                    within = Some(n);
                }
            }
            let color = match (here, folder) {
                (true, _) => Color32::WHITE,
                (false, true) => theme::PANEL_SOFT,
                (false, false) => theme::PANEL_TEXT,
            };
            let size = if touch { 17.0 } else { 15.0 };
            let font = if here { theme::ui_bold(size) } else { theme::ui_font(size) };
            if touch {
                heading_label(ui, r, n, pos2(x + 15.0, r.center().y), &label, font, color,
                    r.max.x - x - 24.0 - 15.0);
            } else {
                ui.painter().text(
                    pos2(x + 15.0, r.center().y),
                    Align2::LEFT_CENTER,
                    &label,
                    font,
                    color,
                );
            }
            resp.context_menu(|ui| {
                theme::compact_menu(ui);
                // A heading with no page of its own has nothing to open.
                if node.path.is_some() && ui.button("Open in new tab").clicked() {
                    open_node = Some((n, true));
                    ui.close();
                }
                if ui.button("Search within this section").clicked() {
                    within = Some(n);
                    ui.close();
                }
            });
            if resp.clicked() || resp.middle_clicked() {
                let on_arrow = resp
                    .interact_pointer_pos()
                    .is_some_and(|p| folder && p.x < x + 12.0);
                if on_arrow || node.path.is_none() {
                    toggle = Some(n);
                } else {
                    // As with search results, Ctrl or the middle button
                    // goes straight to a new tab.
                    let new_tab = resp.middle_clicked() || ctx.input(|i| i.modifiers.command);
                    open_node = Some((n, new_tab));
                }
            }
        }
    });
    if got {
        app.toc.want = None;
        ctx.request_repaint();
    }
    if let Some(n) = toggle {
        let set = app.toc.open.entry(path.clone()).or_default();
        if !set.remove(&n) {
            set.insert(n);
        }
    }
    if let Some((n, new_tab)) = open_node {
        app.toc.open.entry(path.clone()).or_default().insert(n);
        let node = &ds.toc[n];
        if let Some(p) = node.path.clone() {
            let jump = if node.sub {
                Jump::Part { anchor: node.anchor.clone(), title: node.title.clone() }
            } else {
                Jump::Top
            };
            let reading = app
                .current_doc()
                .is_some_and(|(_, m, d)| m.index.docs[d as usize].path == p);
            if new_tab {
                app.new_tab(&ctx, Place::Page { manual: path.clone(), doc: p }, jump);
            } else if node.sub && reading {
                let tab = &mut app.tabs[app.active];
                tab.marks = None;
                tab.jump = jump;
            } else {
                app.go(&ctx, Place::Page { manual: path.clone(), doc: p }, jump);
            }
            app.toc.reveal = false;
        }
    }
    if let Some(n) = within {
        app.search.scope = Scope::Section(path, n);
        app.search.invalidate();
        app.search.focus = true;
        app.panel = Some(Panel::Search);
    }
}

// ---- history ----------------------------------------------------------------

/// A page entry: title, with the manual's number when it differs.
fn mark_row(app: &App, ui: &mut Ui, mark: &PageMark, selected: bool) -> egui::Response {
    let touch = theme::touch();
    let height = if touch { 48.0 } else { 31.0 };
    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::click());
    if touch {
        touch_card(ui, r, selected, &resp);
    } else if selected {
        ui.painter().rect_filled(r, 0, theme::SERVICE);
        ui.painter()
            .rect_filled(Rect::from_min_size(r.min, vec2(4.0, r.height())), 0, theme::CURRENT);
    } else if resp.hovered() {
        ui.painter().rect_filled(r, 0, theme::HOVER);
    }
    theme::elided(
        ui.painter(),
        pos2(r.min.x + 13.0, r.center().y),
        &mark.title,
        // The original lists pages in Arial.
        theme::doc_font(if touch { 17.0 } else { 15.0 }),
        if selected { Color32::WHITE } else { theme::PANEL_TEXT },
        r.width() - 28.0,
    );
    let manual = app
        .store
        .library
        .iter()
        .find(|m| m.path == mark.manual)
        .map(|m| m.id.clone())
        .unwrap_or_else(|| package::file_name(&mark.manual.to_string_lossy()).to_string());
    theme::named(&resp, egui::accesskit::Role::Link, &mark.title);
    resp.clone().on_hover_text(format!("{}\n{manual}", mark.title));
    resp
}

/// Opens the page a history entry points at, or says so if its manual has moved.
fn open_mark(app: &mut App, ctx: &egui::Context, mark: &PageMark) {
    if !mark.manual.exists() {
        app.message("That manual file is no longer where it was.");
        return;
    }
    app.go(ctx, Place::Page { manual: mark.manual.clone(), doc: mark.doc.clone() }, Jump::Top);
}

/// A dark bar that folds a group of entries (such as "Today") open and shut.
fn group_header(ui: &mut Ui, text: &str, id: egui::Id) -> bool {
    let mut open = ui.data_mut(|d| *d.get_temp_mut_or(id, true));
    // The touch layout shows a group as a heading in Service Blue with a fold arrow.
    if theme::touch() {
        let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 44.0), Sense::click());
        ui.painter().text(
            pos2(r.min.x + 12.0, r.center().y),
            Align2::LEFT_CENTER,
            text,
            theme::ui_bold(17.0),
            theme::SERVICE,
        );
        let c = pos2(r.max.x - 24.0, r.center().y);
        let d = if open { -1.0 } else { 1.0 };
        ui.painter().add(egui::Shape::convex_polygon(
            vec![c + vec2(-6.0, -3.0 * d), c + vec2(6.0, -3.0 * d), c + vec2(0.0, 4.0 * d)],
            theme::SERVICE,
            Stroke::NONE,
        ));
        theme::named(&resp, egui::accesskit::Role::Button, text);
        if resp.clicked() {
            open = !open;
            ui.data_mut(|d| d.insert_temp(id, open));
        }
        return open;
    }
    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width() - 14.0, 38.0), Sense::click());
    ui.painter().rect_filled(r, 0, theme::GROUP);
    ui.painter().text(
        pos2(r.min.x + 12.0, r.center().y),
        Align2::LEFT_CENTER,
        text,
        theme::ui_bold(15.0),
        Color32::WHITE,
    );
    let c = pos2(r.max.x - 22.0, r.center().y);
    ui.painter().circle_stroke(c, 12.0, Stroke::new(1.2, Color32::WHITE));
    let d = if open { -1.0 } else { 1.0 };
    ui.painter().add(egui::Shape::convex_polygon(
        vec![c + vec2(-5.0, -2.5 * d), c + vec2(5.0, -2.5 * d), c + vec2(0.0, 4.0 * d)],
        Color32::WHITE,
        Stroke::NONE,
    ));
    theme::named(&resp, egui::accesskit::Role::Button, text);
    if resp.clicked() {
        open = !open;
        ui.data_mut(|d| d.insert_temp(id, open));
    }
    open
}

/// Draws the history list, grouped by day, with Clear History.
fn history(app: &mut App, ui: &mut Ui) {
    let ctx = ui.ctx().clone();
    ui.add_space(10.0);
    ui.horizontal(|ui| {
        ui.add_space(6.0);
        if theme::panel_button(ui, "Clear History", 118.0, !app.store.history.is_empty()).clicked() {
            app.dialog = Some(Dialog::ClearHistory);
        }
    });
    if app.store.history.is_empty() {
        hint(ui, "Pages you open are listed here.");
        return;
    }
    // How long pages are kept is chosen under Edit, User Settings.
    ui.add_space(14.0);
    let today = crate::store::local_day(crate::store::now());
    let mut chosen = None;
    egui::ScrollArea::vertical().scroll_source(theme::scroll_source()).auto_shrink(false).show(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        // The history is newest first, so each heading's pages sit together.
        let mut groups: Vec<(String, Vec<&PageMark>)> = Vec::new();
        for m in &app.store.history {
            let label = crate::store::age_label(crate::store::local_day(m.time), today);
            match groups.last_mut() {
                Some((last, list)) if *last == label => list.push(m),
                _ => groups.push((label, vec![m])),
            }
        }
        for (label, group) in &groups {
            let text = format!("{label} ({})", group.len());
            if group_header(ui, &text, ui.scope_id().with(label)) {
                for (i, m) in group.iter().enumerate() {
                    ui.push_id((label, i), |ui| {
                        if mark_row(app, ui, m, false).clicked() {
                            chosen = Some((*m).clone());
                        }
                    });
                }
            }
            ui.add_space(14.0);
        }
        keys::scroll(ui, Pane::Side);
    });
    if let Some(m) = chosen {
        open_mark(app, &ctx, &m);
    }
}

// ---- notes ------------------------------------------------------------------

/// The categories in use among these notes, sorted, blank first.
fn categories_of(app: &App, list: &[usize]) -> Vec<String> {
    let mut out: Vec<String> = list.iter().map(|&i| app.store.notes[i].category.clone()).collect();
    out.sort();
    out.dedup();
    out
}

/// The share button's menu: import a spreadsheet, or export one category.
fn share_menu(app: &mut App, button: &egui::Response) {
    egui::Popup::menu(button).show(|ui| {
        ui.set_min_width(120.0);
        if ui.button("Import").clicked() {
            ui.close();
            dialogs::pick_notes(app);
        }
        let list = app.notes_here();
        ui.add_enabled_ui(!list.is_empty(), |ui| {
            let mut chosen: Option<Option<String>> = None;
            ui.menu_button("Export", |ui| {
                if ui.button("All categories").clicked() {
                    chosen = Some(None);
                    ui.close();
                }
                for c in categories_of(app, &list) {
                    let name = if c.is_empty() { "(no category)" } else { &c };
                    if ui.button(name).clicked() {
                        chosen = Some(Some(c.clone()));
                        ui.close();
                    }
                }
            });
            if let Some(category) = chosen {
                app.export_notes(category.as_deref());
            }
        });
    });
}

/// Draws the notes list for the current manual, with categories and note actions.
fn notes(app: &mut App, ui: &mut Ui) {
    let ctx = ui.ctx().clone();
    ui.add_space(10.0);
    let here = app.notes_here();
    let selected = app.notes.selected.filter(|i| here.contains(i));
    ui.horizontal(|ui| {
        ui.add_space(6.0);
        ui.spacing_mut().item_spacing.x = 12.0;
        if theme::panel_button(ui, "Add", 88.0, app.current_doc().is_some()).clicked() {
            app.dialog = Dialog::new_note(app);
        }
        if theme::panel_button(ui, "Edit", 88.0, selected.is_some()).clicked() {
            if let Some(i) = selected {
                app.dialog = Dialog::edit_note(app, i);
            }
        }
        if theme::panel_button(ui, "Remove", 88.0, selected.is_some()).clicked() {
            if let Some(i) = selected {
                app.dialog = Some(Dialog::RemoveNote(i));
            }
        }
    });
    ui.add_space(6.0);
    let categories = categories_of(app, &here);
    ui.horizontal(|ui| {
        ui.add_space(8.0);
        ui.label("Filter by Category:");
        let shown = app.notes.category.clone().unwrap_or_else(|| "All".into());
        egui::ComboBox::from_id_salt("note_filter")
            .selected_text(shown)
            .width(140.0)
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut app.notes.category, None, "All");
                for c in categories.iter().filter(|c| !c.is_empty()) {
                    ui.selectable_value(&mut app.notes.category, Some(c.clone()), c);
                }
            });
    });
    ui.add_space(8.0);
    if app.current_manual().is_none() {
        hint(ui, "Open a manual to see its notes.");
        return;
    }
    let mut list = here;
    list.retain(|&i| {
        app.notes.category.as_ref().is_none_or(|c| app.store.notes[i].category == *c)
    });
    let mut chosen = None;
    egui::ScrollArea::vertical().scroll_source(theme::scroll_source()).auto_shrink(false).show(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        let heading = format!("Public Notes ({})", list.len());
        if !group_header(ui, &heading, ui.scope_id().with("notes")) {
            return;
        }
        for &i in &list {
            let n = &app.store.notes[i];
            let height = if theme::touch() { 60.0 } else { 48.0 };
            let (r, resp) =
                ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::click());
            let on = selected == Some(i);
            if !ui.is_rect_visible(r) {
                keys::reached(&resp);
                continue;
            }
            if theme::touch() {
                touch_card(ui, r, on, &resp);
            } else if on {
                ui.painter().rect_filled(r, 0, theme::SERVICE);
            } else if resp.hovered() {
                ui.painter().rect_filled(r, 0, theme::HOVER);
            }
            if on && !theme::touch() {
                ui.painter().rect_filled(
                    Rect::from_min_size(r.min + vec2(2.0, 3.0), vec2(4.0, r.height() - 6.0)),
                    0,
                    theme::CURRENT,
                );
            }
            theme::elided(
                ui.painter(),
                pos2(r.min.x + 16.0, r.min.y + if theme::touch() { 18.0 } else { 14.0 }),
                &n.title,
                if on { theme::ui_bold(15.0) } else { theme::ui_font(15.0) },
                if on { Color32::WHITE } else { theme::PANEL_TEXT },
                r.width() - 20.0,
            );
            theme::elided(
                ui.painter(),
                pos2(r.min.x + 16.0, r.min.y + if theme::touch() { 42.0 } else { 34.0 }),
                &n.text.replace('\n', " "),
                theme::ui_font(14.0),
                if on { theme::TEXT_FOLDER } else { theme::PANEL_SOFT },
                r.width() - 20.0,
            );
            let name = format!("{}: {}", n.title, n.text);
            theme::named(&resp, egui::accesskit::Role::Link, &name);
            if resp.clicked() {
                chosen = Some(i);
            }
        }
        keys::scroll(ui, Pane::Side);
    });
    if let Some(i) = chosen {
        app.notes.selected = Some(i);
        app.open_note(&ctx, i);
    }
}

/// How tall the touch notes drawer needs to be, `width` wide, to show every note of the page
/// and the Add note button: the title row, the note cards and the button row.
pub fn touch_page_notes_height(app: &App, painter: &egui::Painter, width: f32) -> f32 {
    let wrap = (width - 20.0 - 26.0).max(60.0);
    let font = theme::ui_font(16.0);
    let list = app.notes_on_page();
    let mut body = 0.0;
    if list.is_empty() {
        let hint = painter.layout(
            "No notes on this page yet. Tap Add note to make one.".into(),
            font.clone(),
            theme::INK,
            wrap,
        );
        body += 8.0 + hint.size().y + 8.0;
    }
    for &i in &list {
        let text = painter.layout(app.store.notes[i].text.clone(), font.clone(), theme::INK, wrap);
        // The card, the author line under it, and the space between cards.
        body += text.size().y.max(36.0) + 24.0 + 22.0 + 8.0;
    }
    64.0 + body + 70.0
}

/// What the touch layout's notes drawer holds: the page's notes as cards to tap, and an Add
/// note button. True when its close button was tapped.
pub fn touch_page_notes(app: &mut App, ui: &mut Ui) -> bool {
    let full = ui.max_rect();
    let paper = Color32::from_rgb(244, 229, 130);
    // Rounded on the side that faces the page, with a thin edge.
    let shape = egui::CornerRadius { nw: 14, sw: 14, ne: 0, se: 0 };
    ui.painter().rect(full, shape, theme::MIST, Stroke::new(1.0, theme::SILVER), egui::StrokeKind::Inside);
    ui.painter().text(
        pos2(full.min.x + 16.0, full.min.y + 28.0),
        Align2::LEFT_CENTER,
        "Notes on this page",
        theme::ui_bold(18.0),
        theme::INK,
    );
    // The close button, a finger wide.
    let close = Rect::from_center_size(pos2(full.max.x - 30.0, full.min.y + 28.0), vec2(48.0, 48.0));
    let resp = ui.interact(close, ui.scope_id().with("touch-notes-close"), Sense::click());
    theme::named(&resp, egui::accesskit::Role::Button, "Close the notes");
    theme::paint_icon(ui.painter(), Icon::Close, Rect::from_center_size(close.center(), vec2(20.0, 20.0)), theme::INK);
    let closed = resp.on_hover_text("Close the notes").clicked();
    let list = app.notes_on_page();
    let mut edit = None;
    let body = Rect::from_min_max(pos2(full.min.x + 10.0, full.min.y + 64.0), pos2(full.max.x - 10.0, full.max.y - 70.0));
    ui.scope_builder(UiBuilder::new().max_rect(body), |ui| {
        ui.visuals_mut().override_text_color = Some(theme::INK);
        egui::ScrollArea::vertical().scroll_source(theme::scroll_source()).auto_shrink(false).show(ui, |ui| {
            if list.is_empty() {
                ui.add_space(8.0);
                ui.label("No notes on this page yet. Tap Add note to make one.");
            }
            for &i in &list {
                let n = &app.store.notes[i];
                let shown = egui::Frame::new()
                    .fill(paper)
                    .stroke(Stroke::new(1.0, Color32::from_rgb(200, 180, 80)))
                    .corner_radius(8)
                    .inner_margin(12)
                    .show(ui, |ui| {
                        ui.set_width(body.width() - 26.0);
                        ui.set_min_height(36.0);
                        ui.label(egui::RichText::new(&n.text).font(theme::ui_font(16.0)));
                    })
                    .response;
                let card = shown.interact(Sense::click());
                theme::named(&card, egui::accesskit::Role::Button, &format!("Edit note: {}", n.text));
                if card.clicked() {
                    edit = Some(i);
                }
                ui.label(egui::RichText::new(&n.author).small().color(Color32::DARK_GRAY));
                ui.add_space(8.0);
            }
        });
    });
    // Adding a note sits at the bottom, where a thumb reaches it.
    let add = Rect::from_min_size(pos2(full.min.x + 10.0, full.max.y - 60.0), vec2(full.width() - 20.0, 48.0));
    let resp = ui.interact(add, ui.scope_id().with("touch-notes-add"), Sense::click());
    ui.painter().rect_filled(add, 8, if resp.is_pointer_button_down_on() { theme::NIGHT } else { theme::SERVICE });
    ui.painter().text(add.center(), Align2::CENTER_CENTER, "Add note", theme::ui_bold(17.0), Color32::WHITE);
    theme::named(&resp, egui::accesskit::Role::Button, "Add note");
    if resp.clicked() {
        app.dialog = Dialog::new_note(app);
    }
    if let Some(i) = edit {
        app.notes.selected = Some(i);
        app.dialog = Dialog::edit_note(app, i);
    }
    closed
}

/// The yellow notes beside the page they belong to.
pub fn page_notes(app: &mut App, ui: &mut Ui) {
    let full = ui.max_rect();
    theme::gradient(ui.painter(), full, theme::MIST, theme::SILVER);
    ui.painter().line_segment(
        [full.left_top(), full.left_bottom()],
        Stroke::new(1.0, theme::SILVER),
    );
    ui.painter().text(
        pos2(full.min.x + 7.0, full.min.y + 20.0),
        Align2::LEFT_CENTER,
        "User Notes:",
        theme::ui_font(15.0),
        Color32::BLACK,
    );
    // ">>" puts the tray away.
    let close = Rect::from_center_size(pos2(full.max.x - 18.0, full.min.y + 20.0), vec2(22.0, 22.0));
    let resp = ui.interact(close, ui.scope_id().with("close-tray"), Sense::click());
    ui.painter().rect(
        close,
        2,
        if resp.hovered() { Color32::WHITE } else { Color32::TRANSPARENT },
        Stroke::new(1.5, Color32::from_gray(40)),
        StrokeKind::Inside,
    );
    ui.painter().text(
        close.center() - vec2(0.0, 1.5),
        Align2::CENTER_CENTER,
        "»",
        theme::ui_bold(18.0),
        Color32::BLACK,
    );
    theme::named(&resp, egui::accesskit::Role::Button, "Close the notes tray");
    if resp.on_hover_text("Close the notes tray").clicked() {
        app.store.notes_tray_closed = true;
        app.dirty = true;
    }
    let list = app.notes_on_page();
    let body = Rect::from_min_max(pos2(full.min.x + 8.0, full.min.y + 42.0), full.max);
    let mut edit = None;
    ui.scope_builder(UiBuilder::new().max_rect(body), |ui| {
        ui.visuals_mut().override_text_color = Some(Color32::BLACK);
        egui::ScrollArea::vertical().scroll_source(theme::scroll_source()).auto_shrink(false).show(ui, |ui| {
            for &i in &list {
                let n = &app.store.notes[i];
                let resp = egui::Frame::new()
                    .fill(Color32::from_rgb(244, 229, 130))
                    .stroke(Stroke::new(1.0, Color32::from_rgb(200, 180, 80)))
                    .corner_radius(6)
                    .inner_margin(8)
                    .show(ui, |ui| {
                        ui.set_width(body.width() - 26.0);
                        ui.label(egui::RichText::new("Note").font(theme::ui_bold(15.0)));
                        ui.label(&n.text);
                    })
                    .response;
                let card = resp.interact(Sense::click()).on_hover_text("Click to edit");
                theme::named(&card, egui::accesskit::Role::Button, &format!("Edit note: {}", n.text));
                if card.clicked() {
                    edit = Some(i);
                }
                ui.label(egui::RichText::new(&n.author).small().color(Color32::DARK_GRAY));
                ui.add_space(8.0);
            }
            keys::scroll(ui, Pane::Notes);
        });
    });
    if let Some(i) = edit {
        app.notes.selected = Some(i);
        app.dialog = Dialog::edit_note(app, i);
    }
}

// ---- search -----------------------------------------------------------------

/// A small pill-shaped button that is lit when its limit is on.
fn chip(ui: &mut Ui, on: bool, text: &str) -> egui::Response {
    let ink = if on { Color32::WHITE } else { theme::PANEL_TEXT };
    let g = ui.painter().layout_no_wrap(text.to_string(), theme::ui_font(13.5), ink);
    let (r, resp) = ui.allocate_exact_size(vec2(g.size().x + 18.0, 26.0), Sense::click());
    let fill = if on {
        theme::BLUE
    } else if resp.hovered() {
        Color32::from_rgb(0xDD, 0xE4, 0xF3)
    } else {
        Color32::WHITE
    };
    ui.painter().rect(
        r,
        13,
        fill,
        Stroke::new(1.0, if on { theme::BLUE } else { theme::SILVER }),
        StrokeKind::Inside,
    );
    ui.painter()
        .galley(pos2(r.min.x + 9.0, r.center().y - g.size().y / 2.0), g, ink);
    theme::named(&resp, egui::accesskit::Role::Button, text);
    resp
}

/// A level name made readable ("maintenance_level" to "Maintenance level").
fn level_label(level: &str) -> String {
    let mut c = level.replace('_', " ");
    if let Some(first) = c.get_mut(0..1) {
        first.make_ascii_uppercase();
    }
    c
}

/// Draws the search limits (work package type, section, level, kind, more filters); true if one changed.
fn filters(app: &mut App, ui: &mut Ui, manual: Option<&(PathBuf, Arc<Manual>)>) -> bool {
    let mut changed = false;
    let s = &mut app.search;
    ui.horizontal_wrapped(|ui| {
        ui.add_space(8.0);
        for (mode, label, tip) in [
            (Mode::AllWords, "All words", "Pages that contain every word"),
            (Mode::AnyWord, "Any word", "Pages that contain at least one word (how IADS searched)"),
            (Mode::Phrase, "Exact phrase", "The words together, in this order"),
        ] {
            if chip(ui, s.mode == mode, label).on_hover_text(tip).clicked() {
                s.mode = mode;
                changed = true;
            }
        }
    });
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        ui.add_space(8.0);
        ui.label("Look in:");
        let current = match &s.scope {
            Scope::Manual if manual.is_none() => "All my manuals".to_string(),
            Scope::Manual => "This manual".into(),
            Scope::Section(p, n) => app
                .manuals
                .get(p)
                .map(|m| m.toc_label(*n))
                .unwrap_or_else(|| "Section".into()),
            Scope::Page => "This work package".into(),
            Scope::All => "All my manuals".into(),
        };
        egui::ComboBox::from_id_salt("scope")
            .selected_text(current)
            .width((ui.available_width() - 14.0).max(120.0))
            .truncate()
            .height(420.0)
            .show_ui(ui, |ui| {
                let mut choose = |ui: &mut Ui, value: Scope, label: &str| {
                    if ui.selectable_label(s.scope == value, label).clicked() {
                        s.scope = value;
                        changed = true;
                    }
                };
                if let Some((path, m)) = manual {
                    choose(ui, Scope::Manual, "This manual");
                    choose(ui, Scope::Page, "This work package");
                    choose(ui, Scope::All, "All my manuals");
                    ui.separator();
                    ui.label(egui::RichText::new("One section").small());
                    for n in m.sections() {
                        choose(ui, Scope::Section(path.clone(), n), &m.toc_label(n));
                        for &c in &m.dataset.toc[n].children {
                            if !m.dataset.toc[c].children.is_empty() {
                                let label = format!("      {}", m.toc_label(c));
                                choose(ui, Scope::Section(path.clone(), c), &label);
                            }
                        }
                    }
                } else {
                    choose(ui, Scope::All, "All my manuals");
                }
            });
    });
    ui.add_space(4.0);
    // Work-package types, with how many pages match in each.
    let mut present = [false; 9];
    if let Some((_, m)) = manual {
        for d in &m.index.docs {
            present[(d.category as usize).min(8)] = true;
        }
    } else {
        present = [true; 9];
    }
    let counted = !s.text.trim().is_empty();
    egui::Frame::new().inner_margin(egui::Margin::symmetric(8, 0)).show(ui, |ui| {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(5.0, 5.0);
            for (i, c) in Category::ALL.iter().enumerate() {
                let on = s.categories & (1 << i) != 0;
                let n = s.by_category[i];
                if !present[i] || (counted && n == 0 && !on) {
                    continue;
                }
                let label =
                    if counted { format!("{}  {n}", c.label()) } else { c.label().to_string() };
                if chip(ui, on, &label).on_hover_text("Limit to this type of work package").clicked()
                {
                    s.categories ^= 1 << i;
                    changed = true;
                }
            }
        });
    });
    ui.add_space(2.0);
    ui.horizontal(|ui| {
        ui.add_space(8.0);
        egui::CollapsingHeader::new("More filters")
            .id_salt("more_filters")
            .show(ui, |ui| {
                if let Some((_, m)) = manual {
                    let mut levels: Vec<String> = m
                        .index
                        .docs
                        .iter()
                        .filter(|d| !d.level.is_empty())
                        .map(|d| d.level.clone())
                        .collect();
                    levels.sort();
                    levels.dedup();
                    if !levels.is_empty() {
                        ui.horizontal(|ui| {
                            ui.label("Maintenance level:");
                            let shown = if s.level.is_empty() {
                                "Any".into()
                            } else {
                                level_label(&s.level)
                            };
                            egui::ComboBox::from_id_salt("level")
                                .selected_text(shown)
                                .show_ui(ui, |ui| {
                                    changed |= ui
                                        .selectable_value(&mut s.level, String::new(), "Any")
                                        .changed();
                                    for l in levels {
                                        let label = level_label(&l);
                                        changed |=
                                            ui.selectable_value(&mut s.level, l, label).changed();
                                    }
                                });
                        });
                    }
                }
                ui.label("Only look at:");
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = vec2(5.0, 5.0);
                    for (i, label) in kind::LABELS.iter().enumerate() {
                        if chip(ui, s.kinds & (1 << i) != 0, label).clicked() {
                            s.kinds ^= 1 << i;
                            changed = true;
                        }
                    }
                });
                changed |= ui
                    .checkbox(&mut s.use_config, "Follow the active configuration")
                    .changed();
            });
    });
    if s.filtered() {
        ui.horizontal(|ui| {
            ui.add_space(8.0);
            if ui.link("Clear all limits").clicked() {
                s.categories = 0;
                s.kinds = 0;
                s.level.clear();
                s.scope = Scope::Manual;
                changed = true;
            }
        });
    }
    changed
}

/// Draws the search box, its mode and limits, and the list of results.
fn search_panel(app: &mut App, ui: &mut Ui) {
    let ctx = ui.ctx().clone();
    let manual = app.current_manual();
    ui.add_space(8.0);
    let mut enter = false;
    ui.horizontal(|ui| {
        ui.add_space(8.0);
        let edit = egui::TextEdit::singleline(&mut app.search.text)
            .id_salt("search_box")
            .hint_text("Words, \"a phrase\", part number or NSN")
            .desired_width(ui.available_width() - 14.0)
            .margin(vec2(8.0, 7.0))
            .font(theme::ui_font(16.0));
        let r = ui.add(edit);
        if std::mem::take(&mut app.search.focus) | keys::arriving(ui.ctx(), Pane::Side) {
            r.request_focus();
        }
        if r.changed() {
            app.search.changed();
        }
        enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
    });
    ui.add_space(6.0);
    if filters(app, ui, manual.as_ref()) {
        app.search.invalidate();
        ctx.request_repaint();
    }
    ui.add_space(4.0);
    let (line, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover());
    ui.painter().rect_filled(line, 0, theme::SILVER);

    if app.search.text.trim().is_empty() {
        let key = manual.as_ref().map(|m| m.0.to_string_lossy().to_string());
        let recent = key
            .as_ref()
            .and_then(|k| app.store.searches.get(k))
            .cloned()
            .unwrap_or_default();
        if recent.is_empty() {
            hint(ui, "Results appear as you type. Narrow them with the filters above.");
            return;
        }
        ui.add_space(8.0);
        let mut again = None;
        let mut clear = false;
        ui.horizontal(|ui| {
            ui.add_space(10.0);
            ui.label(egui::RichText::new("Recent searches").color(theme::PANEL_SOFT));
            clear = ui.small_button("Clear").clicked();
        });
        egui::ScrollArea::vertical().scroll_source(theme::scroll_source()).id_salt("recent").auto_shrink(false).show(ui, |ui| {
            for t in &recent {
                ui.horizontal(|ui| {
                    ui.add_space(10.0);
                    let link = ui.link(t);
                    theme::named(&link, egui::accesskit::Role::Link, t);
                    if link.clicked() {
                        again = Some(t.clone());
                    }
                });
            }
            keys::scroll(ui, Pane::Side);
        });
        if let Some(t) = again {
            app.search.set_text(&t);
        }
        if let (true, Some(k)) = (clear, key) {
            app.store.searches.remove(&k);
            app.dirty = true;
        }
        return;
    }

    let found = app.search.order.len();
    ui.horizontal_wrapped(|ui| {
        ui.add_space(10.0);
        let time = if app.search.elapsed < 10.0 {
            format!("{:.1} ms", app.search.elapsed)
        } else {
            format!("{:.0} ms", app.search.elapsed)
        };
        ui.label(
            egui::RichText::new(format!(
                "{found} page{} found in {time}",
                if found == 1 { "" } else { "s" }
            ))
            .color(theme::PANEL_SOFT),
        );
        if app.search.waiting > 0 {
            ui.spinner();
            ui.label(format!("preparing {} more manual(s)…", app.search.waiting));
        }
    });

    // The result, the place on its page, and whether to open it in a new tab.
    let mut chosen: Option<(usize, usize, Option<u32>, bool)> = None;
    if enter && found > 0 {
        let (r, h) = app.search.order[0];
        let block = app.search.results[r].1.hits[h].snippets.first().map(|s| s.block);
        chosen = Some((r, h, block, false));
    }
    let many = app.search.results.len() > 1;
    egui::ScrollArea::vertical().scroll_source(theme::scroll_source()).id_salt("results").auto_shrink(false).show(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 2.0;
        let width = ui.available_width() - 24.0;
        for (n, &(r, h)) in app.search.order.iter().take(app.search.shown).enumerate() {
            let (path, results) = &app.search.results[r];
            let hit = &results.hits[h];
            let Some(m) = app.manuals.get(path) else { continue };
            ui.push_id(n, |ui| {
                ui.add_space(6.0);
                let title = text_row(ui, width, &m.heading(hit.doc), &[], theme::ui_bold(15.5), theme::SERVICE, 2);
                let d = &m.index.docs[hit.doc as usize];
                let mut place = Category::from_index(d.category).label().to_string();
                let crumb = m.breadcrumb(hit.doc);
                if !crumb.is_empty() {
                    place = format!("{place}  ·  {crumb}");
                }
                if many {
                    place = format!("{}  ·  {place}", m.dataset.id);
                }
                text_row(ui, width, &place, &[], theme::ui_font(13.5), theme::PANEL_DIM, 1);
                if let Some(new_tab) = result_pick(&title) {
                    chosen = Some((r, h, hit.snippets.first().map(|s| s.block), new_tab));
                }
                // Long result lists stay readable: a few previews until asked.
                let all_id = ui.scope_id().with("all_previews");
                let all = ui.data(|d| d.get_temp::<bool>(all_id)).unwrap_or(false);
                let shown = if all { hit.snippets.len() } else { PREVIEWS_FOLDED };
                for (i, s) in hit.snippets.iter().take(shown).enumerate() {
                    let label = match s.kind {
                        kind::TEXT | kind::HEADING => String::new(),
                        k => format!("{}: ", kind::LABELS[k as usize]),
                    };
                    let text = format!("{label}{}", s.text);
                    let marks: Vec<_> = s
                        .marks
                        .iter()
                        .map(|m| m.start + label.len()..m.end + label.len())
                        .collect();
                    let row = ui
                        .push_id(i, |ui| {
                            text_row(ui, width, &text, &marks, theme::ui_font(15.0), theme::PANEL_SOFT, 3)
                        })
                        .inner;
                    if let Some(new_tab) = result_pick(&row) {
                        chosen = Some((r, h, Some(s.block), new_tab));
                    }
                }
                if hit.snippets.len() > PREVIEWS_FOLDED {
                    let text = if all {
                        "Show fewer".to_string()
                    } else {
                        format!("{} more from this page", hit.snippets.len() - PREVIEWS_FOLDED)
                    };
                    ui.horizontal(|ui| {
                        ui.add_space(10.0);
                        if ui.link(egui::RichText::new(text).size(13.5)).clicked() {
                            ui.data_mut(|d| d.insert_temp(all_id, !all));
                        }
                    });
                }
                ui.add_space(4.0);
                let (line, _) = ui.allocate_exact_size(vec2(width + 20.0, 1.0), Sense::hover());
                ui.painter().rect_filled(line, 0, theme::SILVER);
            });
        }
        if found > app.search.shown {
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                ui.add_space(10.0);
                if ui.button(format!("Show more ({} left)", found - app.search.shown)).clicked() {
                    app.search.shown += 100;
                }
            });
        }
        if found == 0 && app.search.waiting == 0 && !app.search.dirty {
            hint(ui, "Nothing matches. Try \"Any word\", fewer words, or clear the limits.");
        }
        ui.add_space(20.0);
        keys::scroll(ui, Pane::Side);
    });

    if let Some((r, h, block, new_tab)) = chosen {
        let (path, results) = &app.search.results[r];
        let doc = results.hits[h].doc;
        let Some(m) = app.manuals.get(path) else { return };
        let path: &Path = path;
        let place = Place::Page {
            manual: path.to_path_buf(),
            doc: m.index.docs[doc as usize].path.clone(),
        };
        let words = search::terms(&app.search.text, app.search.mode);
        let text = app.search.text.clone();
        let jump = block.map(Jump::Block).unwrap_or(Jump::Top);
        // Keep "this manual" results in place while reading them.
        if new_tab {
            app.new_tab(&ctx, place, jump);
        } else {
            app.go(&ctx, place, jump);
        }
        app.tabs[app.active].marks = Some(words);
        if let Place::Page { manual, .. } = &app.tabs[app.active].place {
            let manual = manual.clone();
            app.store.record_search(&manual, &text);
        }
        app.dirty = true;
        if ctx.content_rect().width() < 760.0 {
            app.panel = None;
        }
    }
}

/// Previews shown for a result before "more from this page".
const PREVIEWS_FOLDED: usize = 3;

/// A click on a line of a search result: `Some(true)` to open it in a new tab.
/// The right button offers both; a middle or Ctrl click goes straight to a tab.
fn result_pick(row: &egui::Response) -> Option<bool> {
    let mut pick = None;
    row.context_menu(|ui| {
        theme::compact_menu(ui);
        if ui.button("Open").clicked() {
            pick = Some(false);
            ui.close();
        }
        if ui.button("Open in new tab").clicked() {
            pick = Some(true);
            ui.close();
        }
    });
    if row.middle_clicked() {
        pick = Some(true);
    } else if row.clicked() {
        pick = Some(row.ctx.input(|i| i.modifiers.command));
    }
    pick
}

/// A clickable, wrapped result line with highlighted matches.
fn text_row(
    ui: &mut Ui,
    width: f32,
    text: &str,
    marks: &[std::ops::Range<usize>],
    font: egui::FontId,
    color: Color32,
    rows: usize,
) -> egui::Response {
    let mut job = LayoutJob::default();
    let plain = TextFormat { font_id: font.clone(), color, ..Default::default() };
    let marked = TextFormat {
        font_id: font,
        color: Color32::BLACK,
        background: theme::MARK,
        ..Default::default()
    };
    let mut at = 0;
    for m in marks {
        if m.start >= at && m.end <= text.len() {
            job.append(&text[at..m.start], 0.0, plain.clone());
            job.append(&text[m.start..m.end], 0.0, marked.clone());
            at = m.end;
        }
    }
    job.append(&text[at..], 0.0, plain);
    job.wrap.max_width = width;
    job.wrap.max_rows = rows;
    let g = ui.painter().layout_job(job);
    let (r, resp) = ui.allocate_exact_size(vec2(width + 20.0, g.size().y + 2.0), Sense::click());
    if resp.hovered() {
        ui.painter().rect_filled(r, 0, theme::HOVER);
    }
    ui.painter().galley(r.min + vec2(10.0, 1.0), g, color);
    theme::named(&resp, egui::accesskit::Role::Link, text);
    resp
}

#[cfg(test)]
mod heading_tests {
    use super::slide_heading;

    #[test]
    fn a_heading_slides_with_the_finger_and_stops_at_both_ends() {
        // A finger moving left (negative) shows more of the end of the text.
        assert_eq!(slide_heading(0.0, 80.0, -30.0), 30.0);
        assert_eq!(slide_heading(70.0, 80.0, -30.0), 80.0);
        // And moving right brings the start back, but never past it.
        assert_eq!(slide_heading(30.0, 80.0, 20.0), 10.0);
        assert_eq!(slide_heading(5.0, 80.0, 20.0), 0.0);
        // Text that fits has nothing to slide.
        assert_eq!(slide_heading(0.0, 0.0, -30.0), 0.0);
    }
}
