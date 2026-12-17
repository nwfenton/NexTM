//! The touch interface: the layout the Android build starts in.
//!
//! It is a second way of arranging the window, not a second program. The open
//! manual, the tabs, the history, the search, the notes and the parts cart all
//! live in `App`, and both layouts draw them with the same code; this file only
//! decides where things go and how big they are. A top bar (menu, title, search,
//! tabs), the page, a bottom bar (back, forward, next, more), a drawer that slides
//! over the page, a page of tabs, a sheet of page actions, and a settings page.
//!
//! All colour comes from `theme.rs`.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use eframe::egui::{
    self, pos2, vec2, Align2, Color32, Id, Order, Rect, Sense, Stroke, StrokeKind, TextureHandle,
    TextureOptions, Ui, UiBuilder,
};

use crate::store::{APP_SIZES, SIZE_NAMES, TEXT_SIZES};

use super::library::{self, Pick};
use super::theme::{self, Icon};
use super::{dialogs, panels, App, Dialog, Jump, Panel, Place, Tab, View};

// ---- Sizes (in points, which on a tablet are dp) ----

/// Height of the top bar.
const TOP_BAR: f32 = 64.0;
/// Height of the bottom bar.
const BOTTOM_BAR: f32 = 48.0;
/// Width of the strip of section buttons at the left of the drawer.
const RAIL: f32 = 60.0;
/// Width of the drawer's panel beside the rail.
const DRAWER: f32 = 340.0;
/// The smallest thing a finger is asked to hit.
const TARGET: f32 = 48.0;
/// How long after a page opens before its picture is taken for the tab page.
const SETTLE: Duration = Duration::from_millis(1200);

// ---- State ----

/// A section of the drawer. Home and Library are pages, not sections.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Section {
    /// Contents, History, Search or Notes: the same panels as the Desktop layout.
    Panel(Panel),
    /// The list of help pages.
    Help,
}

/// What the middle of the window shows.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Screen {
    Home,
    Library,
    Tabs,
    Settings,
    Reading,
}

/// A picture of a tab's page, on its way from the screen to a texture.
struct Taken {
    tab: u64,
    area: Rect,
    scale: f32,
    image: Arc<egui::ColorImage>,
}

/// Everything the touch layout remembers that is not the person's data: which
/// part of it is open, and the little pictures of the tabs. None of it is saved.
pub struct TouchState {
    /// The open section of the drawer.
    pub drawer: Option<Section>,
    /// The sheet of page actions ("...") is up.
    pub sheet: bool,
    /// The page of tabs is showing.
    pub tabs: bool,
    /// The settings page is showing.
    pub settings: bool,
    /// Place::Library shows the library, not the start page.
    pub library: bool,
    /// The note on the start page was put away.
    about_closed: bool,
    /// The section the menu button opens.
    last: Section,
    /// Little pictures of tabs, held in memory only and never written anywhere.
    thumbs: HashMap<u64, TextureHandle>,
    taken: Arc<Mutex<Vec<Taken>>>,
    /// The tab page opens when its picture is in, or after a moment.
    opening: Option<Instant>,
    /// The tab, page and time of the last picture asked for.
    stamp: Option<(u64, Option<Place>, Instant, bool)>,
    /// Where the page is on screen, for pictures of it.
    page_area: Rect,
    /// How tall the keyboard is, in points.
    pub keyboard: f32,
    /// A pinch on the page text, added up until it is big enough for a size step.
    pinch: f32,
    /// Whether a menu was open last frame (to tick when a long press opens one).
    popup_open: bool,
    /// The page's notes drawer, pulled out from the edge of the page.
    pub notes_open: bool,
    /// The app's icon, for the start page.
    icon: Option<TextureHandle>,
}

impl Default for TouchState {
    /// Nothing open; the menu button opens the contents.
    fn default() -> Self {
        TouchState {
            drawer: None,
            sheet: false,
            tabs: false,
            settings: false,
            library: false,
            about_closed: false,
            last: Section::Panel(Panel::Toc),
            thumbs: HashMap::new(),
            taken: Arc::new(Mutex::new(Vec::new())),
            opening: None,
            stamp: None,
            page_area: Rect::NOTHING,
            keyboard: 0.0,
            pinch: 1.0,
            popup_open: false,
            notes_open: false,
            icon: None,
        }
    }
}

impl TouchState {
    /// Puts away everything that floats over the page.
    pub fn close_all(&mut self) {
        self.drawer = None;
        self.notes_open = false;
        self.sheet = false;
        self.tabs = false;
        self.settings = false;
        self.opening = None;
    }
}

impl App {
    /// True if the touch layout is the one being drawn.
    pub fn is_touch(&self) -> bool {
        // Android and `--touch` start on Touch; a computer starts on Desktop until the
        // person picks Touch. Every version offers the switch.
        !self.store.desktop_interface
            && (cfg!(target_os = "android") || self.force_touch || self.store.interface_chosen)
    }
}

/// Changes the layout now, keeping everything that is open.
pub fn set_interface(app: &mut App, ctx: &egui::Context, desktop: bool) {
    if app.is_touch() == !desktop {
        return;
    }
    app.store.desktop_interface = desktop;
    app.store.interface_chosen = true;
    app.dirty = true;
    app.touch.close_all();
    app.panel = if !desktop {
        None
    } else if app.current_manual().is_some() {
        Some(Panel::Toc)
    } else {
        Some(Panel::History)
    };
    ctx.request_repaint();
}

// ---- Small drawing helpers ----

/// An invisible button over `rect`, named for screen readers.
fn tap(ui: &mut Ui, rect: Rect, id: &str, name: &str) -> egui::Response {
    // The place is part of the id: the same words appear in several groups.
    let at = (rect.min.x as i32, rect.min.y as i32);
    let r = ui.interact(rect, ui.scope_id().with((id, at)), Sense::click());
    theme::named(&r, egui::accesskit::Role::Button, name);
    if r.is_pointer_button_down_on() {
        ui.painter().rect_filled(rect, 24, Color32::from_white_alpha(28));
    }
    r
}

/// A square button with an icon, a finger wide.
fn icon_tap(ui: &mut Ui, rect: Rect, id: &str, icon: Icon, color: Color32, name: &str) -> egui::Response {
    let r = tap(ui, rect, id, name);
    let side = 26.0;
    theme::paint_icon(ui.painter(), icon, Rect::from_center_size(rect.center(), vec2(side, side)), color);
    // An icon alone says what it does when it is hovered or held.
    r.on_hover_text(name)
}

/// A white card with a Silver edge on Mist.
fn card(ui: &Ui, rect: Rect) {
    ui.painter().rect(rect, 10, theme::CARD, Stroke::new(1.0, theme::SILVER), StrokeKind::Inside);
}

/// Writing in the largest of the sizes that fits `width`, cut with an ellipsis.
fn line(ui: &Ui, at: egui::Pos2, text: &str, font: egui::FontId, color: Color32, width: f32) {
    theme::elided(ui.painter(), at, text, font, color, width);
}

/// A ribbon between two curves, as a strip of triangles.
fn ribbon(painter: &egui::Painter, top: &[egui::Pos2], bottom: &[egui::Pos2], color: Color32) {
    let mut mesh = egui::Mesh::default();
    for (a, b) in top.iter().zip(bottom) {
        mesh.colored_vertex(*a, color);
        mesh.colored_vertex(*b, color);
    }
    for i in 0..top.len().saturating_sub(1) as u32 {
        let k = i * 2;
        mesh.add_triangle(k, k + 1, k + 2);
        mesh.add_triangle(k + 1, k + 3, k + 2);
    }
    painter.add(egui::Shape::mesh(mesh));
}

/// The swoop of the brand: a silver and a red ribbon rising from left to right.
/// Only the start page and the splash have it, never a manual's page.
fn swoop(painter: &egui::Painter, area: Rect) {
    // A centre line that is low on the left and climbs as it goes right, and
    // a ribbon along it that starts as a point and widens.
    let centre = |t: f32, lift: f32| {
        let y = area.max.y - lift - area.height() * 0.58 * (t * t * (3.0 - 2.0 * t));
        pos2(area.min.x + area.width() * t, y)
    };
    let along = |lift: f32, thick: f32| -> (Vec<egui::Pos2>, Vec<egui::Pos2>) {
        (0..=40)
            .map(|i| {
                let t = i as f32 / 40.0;
                let half = thick * t.powf(0.7) / 2.0;
                let c = centre(t, lift);
                (c - vec2(0.0, half), c + vec2(0.0, half))
            })
            .unzip()
    };
    let h = area.height();
    let (top, bottom) = along(h * 0.10, h * 0.34);
    ribbon(painter, &top, &bottom, theme::SWOOP_SILVER);
    let (top, bottom) = along(h * 0.24, h * 0.30);
    ribbon(painter, &top, &bottom, theme::SWOOP_RED);
}

// ---- The frame ----

/// Draws the whole window in the touch layout: bars, page and overlays.
pub fn frame(app: &mut App, root: &mut Ui) {
    let ctx = root.ctx().clone();
    // Something asked for a panel (a key, "Search within this section", a new
    // note): show it in the drawer. A panel that put itself away closes the drawer.
    match (app.touch.drawer, app.panel) {
        (_, Some(p)) => app.touch.drawer = Some(Section::Panel(p)),
        (Some(Section::Panel(_)), None) => app.touch.drawer = None,
        _ => {}
    }
    let screen = screen_of(app);
    receive_pictures(app, &ctx);
    keep_keyboard(app, &ctx);
    feel_long_press(app, &ctx);

    let bare = |fill: Color32| egui::Frame::new().fill(fill);
    if app.top_inset > 0.0 {
        egui::Panel::top("top-inset")
            .exact_size(app.top_inset)
            .show_separator_line(false)
            .frame(bare(theme::NIGHT))
            .show(root, |_| {});
    }
    egui::Panel::top("touch-top")
        .exact_size(TOP_BAR)
        .show_separator_line(false)
        .frame(bare(theme::NIGHT))
        .show(root, |ui| top_bar(app, ui, screen));

    // Under the bottom bar, the room the keyboard takes (it does not shrink the window).
    let finding = matches!(&app.tabs[app.active].view, View::Page(p) if p.find_open());
    if finding && app.touch.keyboard > 0.0 {
        egui::Panel::bottom("touch-keyboard")
            .exact_size(app.touch.keyboard)
            .show_separator_line(false)
            .frame(bare(theme::MIST))
            .show(root, |_| {});
    }
    match screen {
        Screen::Reading => {
            egui::Panel::bottom("touch-bottom")
                .exact_size(BOTTOM_BAR)
                .show_separator_line(false)
                .frame(bare(theme::NIGHT))
                .show(root, |ui| bottom_bar(app, ui));
        }
        Screen::Tabs => {
            egui::Panel::bottom("touch-tabs-bar")
                .exact_size(BOTTOM_BAR + 4.0)
                .show_separator_line(false)
                .frame(bare(theme::NIGHT))
                .show(root, |ui| tabs_bar(app, ui));
        }
        _ => {}
    }
    let fill = if screen == Screen::Reading { Color32::WHITE } else { theme::MIST };
    egui::CentralPanel::default().frame(bare(fill)).show(root, |ui| match screen {
        Screen::Reading => {
            app.touch.page_area = ui.max_rect();
            // A finger drags to scroll, so the text is not selected by dragging;
            // two fingers change the text size.
            ui.style_mut().interaction.selectable_labels = false;
            pinch_text(app, ui);
            app.content(ui);
        }
        Screen::Home => {
            app.touch.page_area = ui.max_rect();
            home(app, ui);
        }
        Screen::Library => {
            app.touch.page_area = ui.max_rect();
            library_page(app, ui);
        }
        Screen::Tabs => tab_grid(app, ui),
        Screen::Settings => settings(app, ui),
    });

    if matches!(screen, Screen::Reading | Screen::Home | Screen::Library) {
        note_picture_wanted(app, &ctx);
    }
    notes_tray(app, &ctx, screen);
    drawer(app, &ctx);
    sheet(app, &ctx);
}

/// How wide the strip at the page's right edge is, where the notes tab sits.
pub const NOTES_EDGE: f32 = 30.0;

/// The page's notes: a yellow tab at the edge of the page with the number of notes, which a
/// tap or a drag across the page pulls out as a drawer (from the right on a wide screen,
/// from the bottom on a tall one). Tap the dimmed page, drag the drawer back, or press Back
/// to put it away.
fn notes_tray(app: &mut App, ctx: &egui::Context, screen: Screen) {
    if screen != Screen::Reading || app.touch.drawer.is_some() || app.touch.sheet {
        app.touch.notes_open = false;
        return;
    }
    // Only a page of a manual has notes; other views just leave the tray as it was.
    if !matches!(app.tabs[app.active].view, View::Page(_)) {
        return;
    }
    let area = app.touch.page_area;
    let count = app.notes_on_page().len();
    let bottom = area.width() < area.height();
    let t = ctx.animate_bool_with_time(Id::unique("touch-notes"), app.touch.notes_open, 0.16);
    let depth = if bottom { (area.height() * 0.5).clamp(240.0, 460.0) } else { (area.width() * 0.34).clamp(320.0, 400.0) };
    let slide = depth * t;
    let paper = Color32::from_rgb(244, 229, 130);
    let edge = Color32::from_rgb(168, 148, 48);
    let screen_rect = ctx.content_rect();
    let mut open = app.touch.notes_open;
    egui::Area::new(Id::unique("touch-notes-area"))
        .order(Order::Foreground)
        .fixed_pos(screen_rect.min)
        .constrain(false)
        .show(ctx, |ui| {
            ui.set_clip_rect(screen_rect);
            // The strip the tab stands in, kept clear of the text on a wide screen.
            if !bottom {
                let strip = Rect::from_min_max(pos2(area.max.x - NOTES_EDGE, area.min.y), area.max);
                ui.painter().rect_filled(strip, 0, theme::MIST);
                ui.painter().line_segment([strip.left_top(), strip.left_bottom()], Stroke::new(1.0, theme::SILVER));
            }
            if t > 0.0 {
                let dim = Color32::from_black_alpha((70.0 * t) as u8);
                ui.painter().rect_filled(area, 0, dim);
                let outside = ui.interact(area, Id::unique("touch-notes-dim"), Sense::click());
                if outside.clicked() {
                    open = false;
                }
                let drawer = if bottom {
                    Rect::from_min_max(pos2(area.min.x, area.max.y - slide), area.max)
                } else {
                    Rect::from_min_max(pos2(area.max.x - slide, area.min.y), area.max)
                };
                ui.interact(drawer, Id::unique("touch-notes-body"), Sense::click_and_drag());
                // While it is still sliding out there is not room to draw the notes in.
                if slide > 200.0 {
                    ui.scope_builder(UiBuilder::new().max_rect(drawer).id_salt("touch-notes-drawer"), |ui| {
                        ui.set_clip_rect(drawer.intersect(screen_rect));
                        if panels::touch_page_notes(app, ui) {
                            open = false;
                        }
                    });
                } else {
                    ui.painter().rect_filled(drawer, 0, theme::MIST);
                }
            }
            // The tab rides on the drawer's edge.
            let tab = if bottom {
                let x = area.center().x;
                Rect::from_min_max(pos2(x - 70.0, area.max.y - slide - 34.0), pos2(x + 70.0, area.max.y - slide))
            } else {
                let y = area.min.y + (area.height() * 0.3).min(220.0);
                Rect::from_min_max(pos2(area.max.x - slide - NOTES_EDGE, y - 60.0), pos2(area.max.x - slide, y + 60.0))
            };
            let hit = tab.expand2(if bottom { vec2(0.0, 8.0) } else { vec2(8.0, 0.0) });
            let resp = ui.interact(hit, Id::unique("touch-notes-tab"), Sense::click_and_drag());
            let name = if open {
                "Hide the notes".to_string()
            } else {
                format!("Show the notes of this page ({count} note{})", if count == 1 { "" } else { "s" })
            };
            theme::named(&resp, egui::accesskit::Role::Button, &name);
            let round = if bottom {
                egui::CornerRadius { nw: 16, ne: 16, sw: 0, se: 0 }
            } else {
                egui::CornerRadius { nw: 16, sw: 16, ne: 0, se: 0 }
            };
            let fill = if resp.is_pointer_button_down_on() { Color32::from_rgb(252, 240, 160) } else { paper };
            ui.painter().rect(tab, round, fill, Stroke::new(1.0, edge), StrokeKind::Inside);
            let label = if count == 0 { "+".to_string() } else { count.to_string() };
            let arrow = match (bottom, open) {
                (false, false) => "‹",
                (false, true) => "›",
                (true, false) => "˄",
                (true, true) => "˅",
            };
            let (a, b) = if bottom { (vec2(-18.0, 0.0), vec2(14.0, 0.0)) } else { (vec2(0.0, -16.0), vec2(0.0, 16.0)) };
            ui.painter().text(tab.center() + a, Align2::CENTER_CENTER, arrow, theme::ui_bold(26.0), Color32::BLACK);
            ui.painter().text(tab.center() + b, Align2::CENTER_CENTER, label, theme::ui_bold(19.0), Color32::BLACK);
            // A tap toggles it; a drag across the page pulls it out, and back pushes it in.
            let pull = resp.drag_delta();
            let along = if bottom { pull.y } else { pull.x };
            if resp.clicked() {
                open = !open;
            } else if along < -4.0 {
                open = true;
            } else if along > 4.0 {
                open = false;
            }
        });
    app.touch.notes_open = open;
    if t > 0.0 && t < 1.0 {
        ctx.request_repaint();
    }
}

/// Two fingers on the text of a page change the page text size one step at a
/// time. Over a drawing they zoom the drawing instead (the viewer does that).
fn pinch_text(app: &mut App, ui: &Ui) {
    let area = app.touch.page_area;
    let split = match &app.tabs[app.active].view {
        View::Page(p) => p.touch_text_from(area),
        View::Text { .. } => area.min.x,
        _ => return,
    };
    let Some(touch) = ui.input(|i| i.multi_touch()) else {
        app.touch.pinch = 1.0;
        return;
    };
    if touch.start_pos.x < split || !area.contains(touch.start_pos) {
        return;
    }
    // `zoom_delta` is this frame's change; add them up until a step is reached.
    app.touch.pinch *= touch.zoom_delta;
    if app.touch.pinch > 1.18 {
        app.touch.pinch = 1.0;
        app.scale_text(1);
    } else if app.touch.pinch < 0.85 {
        app.touch.pinch = 1.0;
        app.scale_text(-1);
    }
}

/// What the middle of the window shows now.
fn screen_of(app: &App) -> Screen {
    if app.touch.settings {
        Screen::Settings
    } else if app.touch.tabs {
        Screen::Tabs
    } else if app.tab().place == Place::Library {
        if app.touch.library {
            Screen::Library
        } else {
            Screen::Home
        }
    } else {
        Screen::Reading
    }
}

/// Gives the tick Android gives when a held press opens a menu. A menu that opens while the
/// finger is still down was opened by holding; one opened by a tap opens as it lifts.
fn feel_long_press(app: &mut App, ctx: &egui::Context) {
    let open = egui::Popup::is_any_open(ctx);
    let held = ctx.input(|i| i.pointer.any_down());
    if open && !app.touch.popup_open && held {
        #[cfg(target_os = "android")]
        crate::android::tick();
    }
    app.touch.popup_open = open;
}

/// Asks Android how tall the keyboard is, while something is being typed that
/// the keyboard could cover.
fn keep_keyboard(app: &mut App, ctx: &egui::Context) {
    #[cfg(target_os = "android")]
    {
        let typing = app.dialog.is_some()
            || matches!(&app.tabs[app.active].view, View::Page(p) if p.find_open());
        let pixels = if typing { crate::android::keyboard_height() } else { 0.0 };
        app.touch.keyboard = pixels / ctx.pixels_per_point();
    }
    #[cfg(not(target_os = "android"))]
    {
        let _ = (app, ctx);
    }
}

// ---- Top bar ----

/// The number after "WP" of the page being read, if it has one.
fn wp_of(app: &App) -> Option<String> {
    let (_, manual, doc) = app.current_doc()?;
    let wp = manual.index.docs[doc as usize].wp.clone();
    Some(wp).filter(|w| !w.is_empty())
}

/// The two lines at the left of the top bar: what is open, and its work package.
fn titles(app: &App, screen: Screen) -> (String, String) {
    match screen {
        Screen::Home => ("NexTM".into(), "Start Here".into()),
        Screen::Library => ("Library".into(), "Select a dataset".into()),
        Screen::Settings => ("Settings".into(), String::new()),
        Screen::Tabs => ("Select a tab".into(), wp_of(app).unwrap_or_default()),
        Screen::Reading => {
            let title = match &app.tab().place {
                Place::Page { manual, doc } => app.manuals.get(manual).and_then(|m| {
                    let d = m.doc_by_path(doc).or(doc.is_empty().then_some(0))?;
                    Some(if d == 0 {
                        m.dataset.id.clone()
                    } else {
                        m.index.docs[d as usize].title.clone()
                    })
                }),
                _ => None,
            };
            (title.unwrap_or_else(|| app.tab_title(app.tab())), wp_of(app).unwrap_or_default())
        }
    }
}

/// The top bar: menu button, the title and work package, a search field, and the tabs button.
fn top_bar(app: &mut App, ui: &mut Ui, screen: Screen) {
    let ctx = ui.ctx().clone();
    let r = ui.max_rect();
    let mid = r.center().y;
    let first = Rect::from_min_size(pos2(r.min.x + 4.0, mid - TARGET / 2.0), vec2(TARGET + 4.0, TARGET));
    // On the settings page the first button goes back, not to the menu.
    if screen == Screen::Settings {
        if icon_tap(ui, first, "settings-back", Icon::Left, theme::TEXT_LIGHT, "Back").clicked() {
            app.touch.settings = false;
        }
    } else if icon_tap(ui, first, "menu", Icon::Menu, theme::TEXT_LIGHT, "Menu").clicked() {
        let section = app.touch.last;
        open_section(app, Some(section));
    }
    let mut right = r.max.x - 8.0;
    if screen != Screen::Settings {
        let count = Rect::from_min_size(pos2(right - TARGET, mid - TARGET / 2.0), vec2(TARGET, TARGET));
        let tabs_open = screen == Screen::Tabs;
        if tap(ui, count, "tab-count", "Tabs").clicked() {
            if tabs_open {
                app.touch.tabs = false;
            } else {
                open_tabs(app, &ctx);
            }
        }
        theme::paint_icon(
            ui.painter(),
            Icon::Tabs,
            Rect::from_center_size(count.center(), vec2(34.0, 34.0)),
            theme::TEXT_LIGHT,
        );
        ui.painter().text(
            count.center() + vec2(-2.0, 2.0),
            Align2::CENTER_CENTER,
            app.tabs.len().to_string(),
            theme::ui_bold(14.0),
            theme::TEXT_LIGHT,
        );
        right = count.min.x - 12.0;
        // The search field opens the Search section of the drawer.
        let width = 300.0f32.min((r.width() - 260.0).max(120.0));
        let pill = Rect::from_min_size(pos2(right - width, mid - 20.0), vec2(width, 40.0));
        ui.painter().rect_filled(pill, 10, theme::PILL);
        theme::paint_icon(
            ui.painter(),
            Icon::Search,
            Rect::from_center_size(pos2(pill.min.x + 24.0, mid), vec2(22.0, 22.0)),
            theme::PANEL_SOFT,
        );
        let typed = app.search.text.trim().to_string();
        let (shown, ink) = if typed.is_empty() {
            ("Search".to_string(), theme::PANEL_DIM)
        } else {
            (typed, theme::INK)
        };
        line(ui, pos2(pill.min.x + 46.0, mid), &shown, theme::ui_font(16.0), ink, width - 56.0);
        if tap(ui, pill, "search", "Search").clicked() {
            app.open_search();
        }
        right = pill.min.x - 12.0;
    }
    let (title, sub) = titles(app, screen);
    let left = first.max.x + 8.0;
    let room = (right - left).max(40.0);
    if sub.is_empty() {
        line(ui, pos2(left, mid), &title, theme::ui_bold(19.0), theme::TEXT_LIGHT, room);
    } else {
        line(ui, pos2(left, mid - 10.0), &title, theme::ui_bold(18.0), theme::TEXT_LIGHT, room);
        line(ui, pos2(left, mid + 14.0), &sub, theme::ui_font(13.0), theme::TEXT_LIGHT, room);
    }
}

/// Opens a section of the drawer (or puts the drawer away).
fn open_section(app: &mut App, section: Option<Section>) {
    app.touch.sheet = false;
    app.touch.drawer = section;
    match section {
        Some(Section::Panel(p)) => {
            app.panel = Some(p);
            app.touch.last = Section::Panel(p);
            app.toc.reveal = true;
            app.toc.take_keys = true;
            if p == Panel::Search {
                app.search.focus = true;
            }
        }
        Some(Section::Help) => app.panel = None,
        None => app.panel = None,
    }
}

// ---- Bottom bar ----

/// The bottom bar of a page: back, forward, the next page, and "...".
/// While "find on this page" is open, that takes the place of all this.
fn bottom_bar(app: &mut App, ui: &mut Ui) {
    let ctx = ui.ctx().clone();
    let r = ui.max_rect();
    let i = app.active;
    if let View::Page(p) = &mut app.tabs[i].view {
        if p.find_open() {
            p.touch_find_bar(ui, r);
            return;
        }
    }
    let mid = r.center().y;
    let (can_back, can_forward) = {
        let t = app.tab();
        (!t.back.is_empty(), !t.forward.is_empty())
    };
    for (n, (icon, enabled, name)) in
        [(Icon::Back, can_back, "Back"), (Icon::Forward, can_forward, "Forward")].into_iter().enumerate()
    {
        let rect = Rect::from_min_size(pos2(r.min.x + 8.0 + 60.0 * n as f32, mid - 24.0), vec2(52.0, 48.0));
        let color = if enabled { theme::TEXT_LIGHT } else { theme::TEXT_DIM };
        let resp = icon_tap(ui, rect, name, icon, color, name);
        if enabled && resp.clicked() {
            app.step_history(&ctx, n == 1);
        }
    }
    // "Next: <title [WP]>" in the middle, a link.
    if let (Some(Place::Page { manual, doc }), Some((_, m, _))) =
        (app.neighbour(true), app.current_doc())
    {
        let label = m.doc_by_path(&doc).map(|d| m.heading(d)).unwrap_or_default();
        let width = r.width() - 2.0 * 140.0;
        let font = theme::ui_font(16.0);
        let head = ui.painter().layout_no_wrap("Next: ".into(), font.clone(), theme::TEXT_LIGHT);
        let link_width = (width - head.size().x).max(40.0);
        let mut job = egui::text::LayoutJob::simple_singleline(label, font.clone(), theme::TEXT_LIGHT);
        job.wrap = egui::text::TextWrapping::truncate_at_width(link_width);
        job.sections[0].format.underline = Stroke::new(1.0, theme::TEXT_LIGHT);
        let galley = ui.painter().layout_job(job);
        let total = head.size().x + galley.size().x;
        let x = r.center().x - total / 2.0;
        let link = Rect::from_min_size(pos2(x, mid - 24.0), vec2(total, 48.0));
        let resp = ui.interact(link, ui.scope_id().with("next"), Sense::click());
        theme::named(&resp, egui::accesskit::Role::Link, "Next page");
        ui.painter().galley(pos2(x, mid - head.size().y / 2.0), head.clone(), theme::TEXT_LIGHT);
        ui.painter().galley(
            pos2(x + head.size().x, mid - galley.size().y / 2.0),
            galley,
            theme::TEXT_LIGHT,
        );
        if resp.clicked() {
            app.go(&ctx, Place::Page { manual, doc }, Jump::Top);
        }
    }
    let more = Rect::from_min_size(pos2(r.max.x - 64.0, mid - 24.0), vec2(56.0, 48.0));
    if icon_tap(ui, more, "more", Icon::More, theme::TEXT_LIGHT, "More").clicked() {
        app.touch.sheet = true;
        app.touch.drawer = None;
        app.panel = None;
    }
}

// ---- Tabs ----

/// Goes to the page of tabs, after a fresh picture of the page being left.
fn open_tabs(app: &mut App, ctx: &egui::Context) {
    app.touch.sheet = false;
    app.touch.drawer = None;
    app.panel = None;
    if app.touch.page_area.is_positive() {
        take_picture(app, ctx);
        app.touch.opening = Some(Instant::now());
    } else {
        app.touch.tabs = true;
    }
}

/// Asks for a picture of the page area; it arrives a frame or two later.
fn take_picture(app: &App, ctx: &egui::Context) {
    let (tab, area, scale) = (app.tab().id, app.touch.page_area, ctx.pixels_per_point());
    let slot = app.touch.taken.clone();
    ctx.request_screenshot(move |image| {
        if let Ok(mut list) = slot.lock() {
            list.push(Taken { tab, area, scale, image });
        }
    });
}

/// Turns the pictures that have arrived into little textures, and opens the
/// page of tabs once the one it waits for is in.
fn receive_pictures(app: &mut App, ctx: &egui::Context) {
    let arrived: Vec<Taken> = match app.touch.taken.lock() {
        Ok(mut list) => std::mem::take(&mut *list),
        Err(_) => Vec::new(),
    };
    for shot in arrived {
        let page = shot.image.region(&shot.area, Some(shot.scale));
        let [w, h] = page.resolution();
        if w < 8 || h < 8 {
            continue;
        }
        // About 640 across is plenty for a card.
        let step = (w / 640).max(1);
        let (tw, th) = (w / step, h / step);
        let mut pixels = Vec::with_capacity(tw * th);
        for y in 0..th {
            for x in 0..tw {
                pixels.push(page.pixels()[(y * step) * w + x * step]);
            }
        }
        let small = egui::ColorImage::new([tw, th], pixels);
        let tex = ctx.load_texture("tab-picture", small, TextureOptions::LINEAR);
        app.touch.thumbs.insert(shot.tab, tex);
        if app.touch.opening.take().is_some() {
            app.touch.tabs = true;
        }
    }
    if app.touch.opening.is_some_and(|t| t.elapsed() > Duration::from_millis(700)) {
        app.touch.opening = None;
        app.touch.tabs = true;
    }
    // Pictures of tabs that are closed are let go.
    let ids: Vec<u64> = app.tabs.iter().map(|t| t.id).collect();
    app.touch.thumbs.retain(|id, _| ids.contains(id));
}

/// Takes a picture of a page that has been showing a moment, so that the page
/// of tabs has one for every tab, not only for the one being left.
fn note_picture_wanted(app: &mut App, ctx: &egui::Context) {
    let overlays = app.touch.sheet || app.touch.drawer.is_some() || app.dialog.is_some();
    let now = (app.tab().id, Some(app.tab().place.clone()));
    let waiting = match &mut app.touch.stamp {
        Some(s) if (s.0, s.1.clone()) == now => s,
        other => {
            *other = Some((now.0, now.1, Instant::now(), false));
            return;
        }
    };
    if waiting.3 || overlays || waiting.2.elapsed() < SETTLE {
        ctx.request_repaint_after(SETTLE);
        return;
    }
    waiting.3 = true;
    if !app.busy() {
        take_picture(app, ctx);
    }
}

/// The page of tabs: a card for each, with a picture of its page.
fn tab_grid(app: &mut App, ui: &mut Ui) {
    let full = ui.max_rect();
    let gap = 16.0;
    let columns = (((full.width() - gap) / (380.0 + gap)).floor() as usize).max(1);
    let width = (full.width() - gap * (columns as f32 + 1.0)) / columns as f32;
    let height = width * 0.66 + 48.0;
    let mut close = None;
    let mut choose = None;
    egui::ScrollArea::vertical().scroll_source(theme::scroll_source()).auto_shrink(false).show(ui, |ui| {
        let top = ui.max_rect().min;
        let rows = app.tabs.len().div_ceil(columns);
        ui.allocate_space(vec2(full.width(), gap + rows as f32 * (height + gap)));
        for (i, tab) in app.tabs.iter().enumerate() {
            let (row, col) = (i / columns, i % columns);
            let rect = Rect::from_min_size(
                pos2(top.x + gap + col as f32 * (width + gap), top.y + gap + row as f32 * (height + gap)),
                vec2(width, height),
            );
            let current = i == app.active;
            let (head_fill, edge, ink) = if current {
                (theme::SERVICE, theme::SERVICE, Color32::WHITE)
            } else {
                (theme::CARD, theme::SILVER, theme::INK)
            };
            ui.painter().rect(rect, 10, head_fill, Stroke::new(2.0, edge), StrokeKind::Inside);
            let head = Rect::from_min_size(rect.min, vec2(width, 48.0));
            let (title, wp) = tab_words(app, tab);
            line(ui, pos2(head.min.x + 14.0, head.center().y), &title, theme::ui_bold(16.0), ink, width - 150.0);
            ui.painter().text(
                pos2(head.max.x - 58.0, head.center().y),
                Align2::RIGHT_CENTER,
                wp,
                theme::ui_font(14.0),
                ink,
                );
            let x = Rect::from_min_size(pos2(head.max.x - 52.0, head.min.y), vec2(52.0, 48.0));
            let body = Rect::from_min_max(pos2(rect.min.x + 4.0, head.max.y), rect.max - vec2(4.0, 4.0));
            ui.painter().rect_filled(body, 6, Color32::WHITE);
            match app.touch.thumbs.get(&tab.id) {
                Some(tex) => {
                    // The top of the page, with its control marking, fills the card.
                    let size = tex.resolution_vec2();
                    let shown = (body.width() / size.x).max(body.height() / size.y);
                    let crop = vec2(body.width() / shown / size.x, body.height() / shown / size.y);
                    ui.painter().image(
                        tex.id(),
                        body,
                        Rect::from_min_size(pos2(0.0, 0.0), crop.min(vec2(1.0, 1.0))),
                        Color32::WHITE,
                    );
                }
                None => {
                    ui.painter().text(body.center(), Align2::CENTER_CENTER, "No picture yet", theme::ui_font(14.0), theme::PANEL_DIM);
                }
            }
            let open = ui.interact(rect, ui.scope_id().with(("tab", tab.id)), Sense::click());
            theme::named(&open, egui::accesskit::Role::Button, &format!("Tab: {}", tab_words(app, tab).0));
            // The close button is on top of the card, so it is asked second.
            let shut = ui.interact(x, ui.scope_id().with(("tab-x", tab.id)), Sense::click());
            theme::named(&shut, egui::accesskit::Role::Button, "Close tab");
            let shut = shut.on_hover_text("Close tab");
            theme::paint_icon(ui.painter(), Icon::Close, Rect::from_center_size(x.center(), vec2(22.0, 22.0)), ink);
            if shut.clicked() {
                close = Some(i);
            } else if open.clicked() {
                choose = Some(i);
            }
        }
    });
    if let Some(i) = close {
        app.close_tab(i);
    } else if let Some(i) = choose {
        app.active = i;
        app.touch.tabs = false;
        app.toc.reveal = true;
    }
}

/// A tab's name and work package, for its card.
fn tab_words(app: &App, tab: &Tab) -> (String, String) {
    let wp = match &tab.place {
        Place::Page { manual, doc } => app
            .manuals
            .get(manual)
            .and_then(|m| Some(m.index.docs[m.doc_by_path(doc)? as usize].wp.clone()))
            .unwrap_or_default(),
        _ => String::new(),
    };
    let title = match &tab.place {
        Place::Library => "NexTM".to_string(),
        _ => app.tab_title(tab),
    };
    (title.split(" [").next().unwrap_or("").to_string(), wp)
}

/// The bar under the page of tabs: Close All, a red "+", and Done.
fn tabs_bar(app: &mut App, ui: &mut Ui) {
    let ctx = ui.ctx().clone();
    let r = ui.max_rect();
    let mid = r.center().y;
    let all = Rect::from_min_size(pos2(r.min.x + 8.0, r.min.y), vec2(130.0, r.height()));
    ui.painter().text(
        pos2(all.min.x + 12.0, mid),
        Align2::LEFT_CENTER,
        "Close All",
        theme::ui_bold(17.0),
        theme::TEXT_LIGHT,
    );
    if tap(ui, all, "close-all", "Close all tabs").clicked() {
        app.tabs.clear();
        app.tabs.push(Tab::new(Place::Library));
        app.active = 0;
        app.touch.tabs = false;
    }
    let plus = Rect::from_center_size(pos2(r.center().x, mid), vec2(52.0, 52.0));
    ui.painter().circle_filled(plus.center(), 22.0, theme::SIGNAL);
    let arm = Stroke::new(3.0, Color32::WHITE);
    ui.painter().line_segment([plus.center() - vec2(10.0, 0.0), plus.center() + vec2(10.0, 0.0)], arm);
    ui.painter().line_segment([plus.center() - vec2(0.0, 10.0), plus.center() + vec2(0.0, 10.0)], arm);
    if tap(ui, plus, "new-tab", "New tab").clicked() {
        app.new_tab(&ctx, Place::Library, Jump::Top);
        app.touch.library = false;
        app.touch.tabs = false;
    }
    let done = Rect::from_min_size(pos2(r.max.x - 108.0, r.min.y), vec2(100.0, r.height()));
    ui.painter().text(
        pos2(done.max.x - 12.0, mid),
        Align2::RIGHT_CENTER,
        "Done",
        theme::ui_bold(17.0),
        theme::TEXT_LIGHT,
    );
    if tap(ui, done, "done", "Done").clicked() {
        app.touch.tabs = false;
    }
}

// ---- Drawer ----

/// The rail's buttons, top to bottom.
const RAIL_TOP: [(&str, Icon); 6] = [
    ("Home", Icon::Home),
    ("Library", Icon::Library),
    ("Table of Contents", Icon::Toc),
    ("History", Icon::History),
    ("Search", Icon::Search),
    ("Notes", Icon::Notes),
];

/// The drawer: a strip of section buttons and the open section, over a dimmed page.
fn drawer(app: &mut App, ctx: &egui::Context) {
    let open = app.touch.drawer.is_some();
    let t = ctx.animate_bool_with_time(Id::unique("touch-drawer"), open, 0.16);
    if t <= 0.0 {
        return;
    }
    let screen = ctx.content_rect();
    let top = app.top_inset;
    let panel_width = match app.touch.drawer {
        Some(Section::Panel(Panel::Search)) => DRAWER + 60.0,
        _ => DRAWER,
    }
    .min(screen.width() - RAIL - 40.0);
    let total = RAIL + panel_width;
    let x0 = screen.min.x - (1.0 - t) * total;
    let body = Rect::from_min_max(pos2(x0, screen.min.y + top), pos2(x0 + total, screen.max.y));
    let mut close = false;
    egui::Area::new(Id::unique("touch-drawer-area"))
        .order(Order::Foreground)
        .fixed_pos(screen.min)
        .constrain(false)
        .show(ctx, |ui| {
            ui.set_clip_rect(screen);
            let dim = Color32::from_rgba_premultiplied(
                (theme::DIMMING.r() as f32 * t) as u8,
                (theme::DIMMING.g() as f32 * t) as u8,
                (theme::DIMMING.b() as f32 * t) as u8,
                (theme::DIMMING.a() as f32 * t) as u8,
            );
            ui.painter().rect_filled(screen, 0, dim);
            // Tapping the dimmed page, or swiping the drawer to the left, puts it away.
            let outside = ui.interact(screen, Id::unique("touch-drawer-dim"), Sense::click_and_drag());
            if outside.clicked() || outside.drag_delta().x < -6.0 {
                close = true;
            }
            let rail = Rect::from_min_size(body.min, vec2(RAIL, body.height()));
            let panel = Rect::from_min_max(pos2(rail.max.x, body.min.y), body.max);
            ui.painter().rect_filled(rail, 0, theme::NIGHT);
            ui.painter().rect_filled(panel, 0, theme::MIST);
            // The panel and the rail take their own taps, not the dimming's.
            ui.interact(body, Id::unique("touch-drawer-body"), Sense::click_and_drag());
            let section = app.touch.drawer;
            rail_buttons(app, ui, rail, section);
            // A tap on the rail changed the section this frame: its panel is drawn
            // next frame (drawing the old one would put the old section back).
            let section = if app.touch.drawer == section { section } else { None };
            ui.scope_builder(UiBuilder::new().max_rect(panel).id_salt("touch-drawer-panel"), |ui| {
                ui.set_clip_rect(panel.intersect(screen));
                // While the drawer slides shut there is nothing to draw in it.
                match section {
                    Some(Section::Panel(p)) => {
                        app.panel = Some(p);
                        panels::show(app, ui, p);
                    }
                    Some(Section::Help) => help_list(app, ui),
                    None => {}
                }
            });
        });
    if close {
        open_section(app, None);
    }
    if t < 1.0 {
        ctx.request_repaint();
    }
}

/// The strip of section buttons, with the red marker at the edge of the open one.
fn rail_buttons(app: &mut App, ui: &mut Ui, rail: Rect, section: Option<Section>) {
    let ctx = ui.ctx().clone();
    let cell = |n: usize| Rect::from_min_size(rail.min + vec2(0.0, 6.0 + n as f32 * RAIL), vec2(RAIL, RAIL));
    for (n, (name, icon)) in RAIL_TOP.into_iter().enumerate() {
        let r = cell(n);
        let panel = match n {
            2 => Some(Panel::Toc),
            3 => Some(Panel::History),
            4 => Some(Panel::Search),
            5 => Some(Panel::Notes),
            _ => None,
        };
        let on = panel.is_some() && section == panel.map(Section::Panel);
        if on {
            ui.painter().rect_filled(
                Rect::from_min_size(pos2(rail.min.x, r.center().y - 20.0), vec2(5.0, 40.0)),
                2,
                theme::SIGNAL_ON_DARK,
            );
        }
        let color = if on { Color32::WHITE } else { theme::TEXT_FOLDER };
        if icon_tap(ui, r, name, icon, color, name).clicked() {
            match (n, panel) {
                (0, _) => go_start(app, &ctx, false),
                (1, _) => go_start(app, &ctx, true),
                (_, Some(p)) => open_section(app, Some(Section::Panel(p))),
                _ => {}
            }
        }
    }
    // Settings and Help are kept at the bottom.
    for (n, (name, icon, help)) in [("Help", Icon::Help, true), ("Settings", Icon::Gear, false)]
        .into_iter()
        .enumerate()
    {
        let r = Rect::from_min_size(pos2(rail.min.x, rail.max.y - 6.0 - RAIL * (n as f32 + 1.0)), vec2(RAIL, RAIL));
        let on = help && section == Some(Section::Help);
        if on {
            ui.painter().rect_filled(
                Rect::from_min_size(pos2(rail.min.x, r.center().y - 20.0), vec2(5.0, 40.0)),
                2,
                theme::SIGNAL_ON_DARK,
            );
        }
        let color = if on { Color32::WHITE } else { theme::TEXT_FOLDER };
        if icon_tap(ui, r, name, icon, color, name).clicked() {
            if help {
                open_section(app, Some(Section::Help));
            } else {
                open_section(app, None);
                app.touch.settings = true;
            }
        }
    }
}

/// Goes to the start page or the library in the tab being read.
fn go_start(app: &mut App, ctx: &egui::Context, library: bool) {
    open_section(app, None);
    app.touch.library = library;
    app.touch.tabs = false;
    app.go(ctx, Place::Library, Jump::Top);
}

/// The Help section: a list of the places help is kept.
fn help_list(app: &mut App, ui: &mut Ui) {
    let r = ui.max_rect();
    ui.painter().text(
        pos2(r.center().x, r.min.y + 28.0),
        Align2::CENTER_CENTER,
        "Help",
        theme::ui_bold(20.0),
        theme::INK,
    );
    let items = [
        ("How to use this reader", Dialog::Help),
        ("User Manual", Dialog::Manual { jump: None }),
        ("About NexTM", Dialog::About),
        ("License", Dialog::License),
        ("Release Notes", Dialog::ReleaseNotes),
    ];
    for (n, (name, dialog)) in items.into_iter().enumerate() {
        let row = Rect::from_min_size(pos2(r.min.x + 10.0, r.min.y + 64.0 + n as f32 * 60.0), vec2(r.width() - 20.0, 54.0));
        card(ui, row);
        line(ui, pos2(row.min.x + 16.0, row.center().y), name, theme::ui_font(17.0), theme::INK, row.width() - 32.0);
        if tap(ui, row, name, name).clicked() {
            app.dialog = Some(dialog);
            open_section(app, None);
        }
    }
}

// ---- The sheet of page actions ----

/// What the dataset is called, and when it was published, for the sheet's heading.
fn sheet_title(app: &App) -> String {
    match app.current_manual() {
        Some((_, m)) => {
            let d = &m.dataset;
            [d.weapon_system.as_str(), d.id.as_str(), d.pub_date.as_str()]
                .into_iter()
                .filter(|s| !s.is_empty())
                .collect::<Vec<_>>()
                .join("  ")
        }
        None => String::new(),
    }
}

/// The words of the Active Configuration link, as the status bar shows them.
fn configuration_words(app: &App) -> Option<String> {
    let (path, m) = app.current_manual()?;
    Some(match app.active_config(&path) {
        None => "Show All".to_string(),
        Some(set) => {
            let mut names: Vec<&str> =
                m.labels.iter().filter(|(k, _)| set.contains(k)).map(|(_, v)| v.as_str()).collect();
            names.dedup();
            names.join(", ")
        }
    })
}

/// A large rounded button of the sheet. True when tapped.
fn sheet_button(ui: &mut Ui, rect: Rect, icon: Icon, text: &str, enabled: bool) -> bool {
    card(ui, rect);
    let ink = if enabled { theme::INK } else { theme::PANEL_DIM };
    theme::paint_icon(
        ui.painter(),
        icon,
        Rect::from_center_size(pos2(rect.min.x + 34.0, rect.center().y), vec2(28.0, 28.0)),
        if enabled { theme::SERVICE } else { theme::PANEL_DIM },
    );
    line(ui, pos2(rect.min.x + 64.0, rect.center().y), text, theme::ui_font(17.0), ink, rect.width() - 76.0);
    let r = tap(ui, rect, text, text);
    enabled && r.clicked()
}

/// The sheet that comes up from the bottom: the page actions and the way to the settings.
fn sheet(app: &mut App, ctx: &egui::Context) {
    let open = app.touch.sheet;
    let t = ctx.animate_bool_with_time(Id::unique("touch-sheet"), open, 0.16);
    if t <= 0.0 {
        return;
    }
    let screen = ctx.content_rect();
    let in_page = app.current_doc().is_some();
    let parts = matches!(&app.tabs[app.active].view, View::Page(p) if p.has_parts());
    let cart = app.store.cart.len();
    let extras: Vec<&str> = [
        (cart > 0).then_some("Parts cart"),
        parts.then_some("Parts list (spreadsheet)"),
        app.current_manual().is_some().then_some("All files in this package"),
        Some("Print options"),
        Some("Print screen"),
        Some("Restore initial view"),
    ]
    .into_iter()
    .flatten()
    .collect();
    // The small items wrap onto more rows when one will not hold them.
    let rows = chip_rows(&extras, screen.width() - 24.0 - 150.0);
    let height = 330.0 + 64.0 * rows.last().map_or(0, |r| r + 1) as f32;
    let top = screen.max.y - height * t;
    let area = Rect::from_min_max(pos2(screen.min.x, top), screen.max);
    let mut close = false;
    let mut then: Option<Box<dyn FnOnce(&mut App, &egui::Context)>> = None;
    egui::Area::new(Id::unique("touch-sheet-area"))
        .order(Order::Foreground)
        .fixed_pos(screen.min)
        .constrain(false)
        .show(ctx, |ui| {
            ui.set_clip_rect(screen);
            let dim = Color32::from_rgba_premultiplied(
                (theme::DIMMING.r() as f32 * t) as u8,
                (theme::DIMMING.g() as f32 * t) as u8,
                (theme::DIMMING.b() as f32 * t) as u8,
                (theme::DIMMING.a() as f32 * t) as u8,
            );
            ui.painter().rect_filled(screen, 0, dim);
            if ui.interact(screen, Id::unique("touch-sheet-dim"), Sense::click()).clicked() {
                close = true;
            }
            let round = egui::CornerRadius { nw: 16, ne: 16, sw: 0, se: 0 };
            ui.painter().rect_filled(area, round, theme::MIST);
            let drag = ui.interact(area, Id::unique("touch-sheet-body"), Sense::click_and_drag());
            if drag.drag_delta().y > 8.0 {
                close = true;
            }
            // The handle to pull down, and what the manual is.
            ui.painter().rect_filled(
                Rect::from_center_size(pos2(area.center().x, area.min.y + 12.0), vec2(48.0, 5.0)),
                3,
                theme::SILVER,
            );
            ui.painter().text(
                pos2(area.center().x, area.min.y + 36.0),
                Align2::CENTER_CENTER,
                sheet_title(app),
                theme::ui_font(14.0),
                theme::PANEL_SOFT,
            );
            let pad = 14.0;
            let col = (area.width() - pad * 3.0) / 2.0;
            let cell = |c: f32, r: f32| {
                Rect::from_min_size(
                    pos2(area.min.x + pad + c * (col + pad), area.min.y + 54.0 + r * 66.0),
                    vec2(col, 58.0),
                )
            };
            if sheet_button(ui, cell(0.0, 0.0), Icon::Search, "Find on page", in_page || app.current_manual().is_some()) {
                close = true;
                then = Some(Box::new(|app, _| app.start_find()));
            }
            if sheet_button(ui, cell(1.0, 0.0), Icon::Notes, "Create a new note", in_page) {
                close = true;
                then = Some(Box::new(|app, _| app.dialog = Dialog::new_note(app)));
            }
            if sheet_button(ui, cell(0.0, 1.0), Icon::Toc, "Change current configuration", app.current_manual().is_some()) {
                close = true;
                then = Some(Box::new(|app, _| app.open_configuration()));
            }
            if sheet_button(ui, cell(1.0, 1.0), Icon::Pdf, "Make a PDF of this page", app.can_print()) {
                close = true;
                then = Some(Box::new(|app, _| app.print_page()));
            }
            // "Active Configuration: Show All"
            let words = configuration_words(app);
            let base = area.min.y + 54.0 + 2.0 * 66.0 + 4.0;
            if let Some(words) = words {
                let head = ui.painter().layout_no_wrap(
                    "Active Configuration: ".into(),
                    theme::ui_font(16.0),
                    theme::INK,
                );
                let at = pos2(area.min.x + pad, base + 22.0);
                ui.painter().galley(pos2(at.x, at.y - head.size().y / 2.0), head.clone(), theme::INK);
                let mut job = egui::text::LayoutJob::simple_singleline(words, theme::ui_font(16.0), theme::SERVICE);
                job.sections[0].format.underline = Stroke::new(1.0, theme::SERVICE);
                job.wrap = egui::text::TextWrapping::truncate_at_width(area.width() * 0.5);
                let g = ui.painter().layout_job(job);
                let link = Rect::from_min_size(pos2(at.x + head.size().x, base), vec2(g.size().x, 44.0));
                ui.painter().galley(pos2(link.min.x, at.y - g.size().y / 2.0), g, theme::SERVICE);
                if tap(ui, link, "active-config", "Active Configuration").clicked() {
                    close = true;
                    then = Some(Box::new(|app, _| app.open_configuration()));
                }
            }
            // Features that have no button of their own in the reference.
            let mut x = area.min.x + pad;
            let mut row = 0;
            for (name, &chip_row) in extras.iter().zip(&rows) {
                if chip_row != row {
                    row = chip_row;
                    x = area.min.x + pad;
                }
                let y = base + 52.0 + 56.0 * row as f32;
                let chip = Rect::from_min_size(pos2(x, y), vec2(chip_width(name), 48.0));
                card(ui, chip);
                line(ui, pos2(chip.min.x + 16.0, chip.center().y), name, theme::ui_font(15.0), theme::INK, chip.width());
                if tap(ui, chip, name, name).clicked() {
                    close = true;
                    let name = name.to_string();
                    then = Some(Box::new(move |app, ctx| extra(app, ctx, &name)));
                }
                x += chip.width() + 10.0;
            }
            // Settings at the right.
            let gear = Rect::from_min_size(pos2(area.max.x - 112.0, area.max.y - 74.0), vec2(104.0, 66.0));
            theme::paint_icon(ui.painter(), Icon::Gear, Rect::from_center_size(pos2(gear.center().x, gear.min.y + 20.0), vec2(26.0, 26.0)), theme::INK);
            ui.painter().text(pos2(gear.center().x, gear.max.y - 12.0), Align2::CENTER_CENTER, "Settings", theme::ui_font(15.0), theme::INK);
            if tap(ui, gear, "sheet-settings", "Settings").clicked() {
                close = true;
                then = Some(Box::new(|app, _| app.touch.settings = true));
            }
        });
    if close {
        app.touch.sheet = false;
    }
    if let Some(f) = then {
        f(app, ctx);
    }
    if t < 1.0 {
        ctx.request_repaint();
    }
}

/// How wide the sheet's small item `name` is (an estimate that does not need a font).
fn chip_width(name: &str) -> f32 {
    32.0 + 8.4 * name.chars().count() as f32
}

/// Which row each of the sheet's small items goes on, so a row never runs under the Settings
/// button: `room` is the width one row may fill.
fn chip_rows(names: &[&str], room: f32) -> Vec<usize> {
    let (mut row, mut used) = (0, 0.0);
    names
        .iter()
        .map(|n| {
            let w = chip_width(n) + 10.0;
            if used > 0.0 && used + w > room {
                row += 1;
                used = 0.0;
            }
            used += w;
            row
        })
        .collect()
}

/// The sheet's smaller items.
fn extra(app: &mut App, ctx: &egui::Context, name: &str) {
    match name {
        "Restore initial view" => app.restore_initial_view(ctx),
        "Print screen" => app.print_screen(ctx),
        "Parts cart" => app.dialog = Some(Dialog::Cart),
        "Parts list (spreadsheet)" => app.export_parts(),
        "All files in this package" => {
            if let Some((path, _)) = app.current_manual() {
                app.go(ctx, Place::Files { manual: path }, Jump::Top);
            }
        }
        "Print options" => app.dialog = Some(Dialog::PrintOptions),
        _ => {}
    }
}

// ---- Start page and library ----

/// A little column's heading.
fn heading(ui: &Ui, at: egui::Pos2, text: &str) {
    ui.painter().text(at, Align2::LEFT_CENTER, text, theme::ui_bold(19.0), theme::INK);
}

/// The start page: a note about NexTM, a way to open a dataset, the library and recent pages.
fn home(app: &mut App, ui: &mut Ui) {
    let ctx = ui.ctx().clone();
    let full = ui.max_rect();
    // The header: the name, the swoop, and the app's own icon.
    let head = Rect::from_min_size(full.min, vec2(full.width(), 96.0));
    ui.painter().rect_filled(head, 0, theme::NIGHT);
    swoop(&ui.painter().with_clip_rect(head), Rect::from_min_max(pos2(head.center().x, head.min.y), head.max));
    if app.touch.icon.is_none() {
        let png = include_bytes!("../../assets/icon-256.png");
        if let Ok(img) = image::load_from_memory(png) {
            let img = img.to_rgba8();
            let size = [img.width() as usize, img.height() as usize];
            let color = egui::ColorImage::from_rgba_unmultiplied(size, img.as_raw());
            app.touch.icon = Some(ctx.load_texture("nextm-icon", color, TextureOptions::LINEAR));
        }
    }
    if let Some(icon) = &app.touch.icon {
        ui.painter().image(
            icon.id(),
            Rect::from_min_size(pos2(head.min.x + 24.0, head.min.y + 18.0), vec2(60.0, 60.0)),
            Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
            Color32::WHITE,
        );
    }
    ui.painter().text(
        pos2(head.min.x + 100.0, head.min.y + 38.0),
        Align2::LEFT_CENTER,
        "NexTM",
        theme::ui_bold(30.0),
        theme::TEXT_LIGHT,
    );
    ui.painter().text(
        pos2(head.min.x + 102.0, head.min.y + 68.0),
        Align2::LEFT_CENTER,
        "Technical manuals, ready to read and search",
        theme::ui_font(15.0),
        theme::TEXT_FOLDER,
    );
    let body = Rect::from_min_max(pos2(full.min.x, head.max.y), full.max);
    let width = (body.width() - 48.0).min(960.0);
    let left = body.center().x - width / 2.0;
    ui.scope_builder(UiBuilder::new().max_rect(body), |ui| {
        egui::ScrollArea::vertical().scroll_source(theme::scroll_source()).auto_shrink(false).show(ui, |ui| {
            // Measured from the top of what scrolls, so that it moves with it.
            let origin = pos2(left, ui.max_rect().min.y);
            let mut y = 22.0;
            if !app.touch.about_closed {
                heading(ui, origin + vec2(4.0, y + 14.0), "About NexTM");
                y += 36.0;
                let note = Rect::from_min_size(origin + vec2(0.0, y), vec2(width, 124.0));
                card(ui, note);
                ui.painter().rect_filled(
                    Rect::from_min_size(note.min + vec2(0.0, 10.0), vec2(5.0, note.height() - 20.0)),
                    2,
                    theme::SERVICE,
                );
                let text = "NexTM reads technical manuals delivered as .iads files: their pages, \
                            drawings, PDFs and videos. It searches a whole manual in moments and \
                            lets you narrow the search first. Your manuals are only read; nothing \
                            is sent anywhere. Copyright © 2026 Nathan Fenton, under the MIT \
                            License (Help, License).";
                let mut job = egui::text::LayoutJob::simple(
                    text.to_string(),
                    theme::ui_font(16.0),
                    theme::INK,
                    width - 80.0,
                );
                job.wrap.max_rows = 5;
                let g = ui.painter().layout_job(job);
                ui.painter().galley(note.min + vec2(24.0, 16.0), g, theme::INK);
                let x = Rect::from_min_size(pos2(note.max.x - 52.0, note.min.y), vec2(52.0, 52.0));
                theme::paint_icon(ui.painter(), Icon::Close, Rect::from_center_size(x.center(), vec2(20.0, 20.0)), theme::INK);
                if tap(ui, x, "about-x", "Put this note away").clicked() {
                    app.touch.about_closed = true;
                }
                y += 124.0 + 30.0;
            }
            heading(ui, origin + vec2(4.0, y + 14.0), "Open a dataset");
            y += 36.0;
            let browse = Rect::from_min_size(origin + vec2(0.0, y), vec2(width, 72.0));
            card(ui, browse);
            theme::paint_icon(ui.painter(), Icon::Folder, Rect::from_center_size(browse.min + vec2(40.0, 36.0), vec2(30.0, 30.0)), theme::SERVICE);
            ui.painter().text(browse.min + vec2(76.0, 36.0), Align2::LEFT_CENTER, "Browse...", theme::ui_font(19.0), theme::INK);
            if tap(ui, browse, "browse", "Browse for a dataset").clicked() {
                dialogs::pick_manual(app, &ctx);
            }
            y += 72.0 + 36.0;

            // Two columns: the library, and the pages read lately.
            let column = (width - 40.0) / 2.0;
            heading(ui, origin + vec2(4.0, y + 14.0), "Library");
            heading(ui, origin + vec2(column + 44.0, y + 14.0), "Recent Files");
            y += 40.0;
            let mut pick = None;
            let mut items = app.store.library.clone();
            items.sort_by_cached_key(|m| (!m.favorite, m.id.to_lowercase()));
            let card_w = (column - 16.0) / 2.0;
            for (i, item) in items.iter().enumerate() {
                let at = origin + vec2((i % 2) as f32 * (card_w + 16.0), y + (i / 2) as f32 * 236.0);
                manual_card(app, ui, &ctx, Rect::from_min_size(at, vec2(card_w, 220.0)), item, &mut pick);
            }
            let rows = items.len().div_ceil(2) as f32 * 236.0;
            let recent = recent_pages(app);
            if recent.is_empty() {
                line(
                    ui,
                    origin + vec2(column + 44.0, y + 20.0),
                    "Pages you read are listed here.",
                    theme::ui_font(16.0),
                    theme::PANEL_SOFT,
                    column,
                );
            }
            for (i, (mark, when)) in recent.iter().enumerate() {
                let row = Rect::from_min_size(origin + vec2(column + 40.0, y + i as f32 * 84.0), vec2(column, 76.0));
                card(ui, row);
                theme::paint_icon(ui.painter(), Icon::History, Rect::from_center_size(row.min + vec2(34.0, 38.0), vec2(30.0, 30.0)), theme::SERVICE);
                line(ui, row.min + vec2(66.0, 26.0), &mark.title, theme::ui_bold(16.0), theme::INK, row.width() - 160.0);
                let manual = app
                    .store
                    .library
                    .iter()
                    .find(|m| m.path == mark.manual)
                    .map(|m| format!("{} - {}", m.description, m.id))
                    .unwrap_or_default();
                line(ui, row.min + vec2(66.0, 52.0), &manual, theme::ui_font(14.0), theme::PANEL_SOFT, row.width() - 80.0);
                ui.painter().text(row.right_top() + vec2(-14.0, 18.0), Align2::RIGHT_CENTER, when, theme::ui_font(13.0), theme::PANEL_SOFT);
                if tap(ui, row, &format!("recent-{i}"), &mark.title).clicked() {
                    if mark.manual.exists() {
                        app.go(&ctx, Place::Page { manual: mark.manual.clone(), doc: mark.doc.clone() }, Jump::Top);
                    } else {
                        app.message("That manual file is no longer where it was.");
                    }
                }
            }
            let rows = rows.max(recent.len() as f32 * 84.0);
            ui.allocate_space(vec2(full.width(), y + rows + 30.0));
            if let Some(pick) = pick {
                library::apply_pick(app, &ctx, pick);
            }
        });
    });
}

/// The last pages read, one for each page, newest first, with the day they were read.
fn recent_pages(app: &App) -> Vec<(crate::store::PageMark, String)> {
    let mut seen: Vec<(std::path::PathBuf, String)> = Vec::new();
    let mut out = Vec::new();
    for m in &app.store.history {
        let key = (m.manual.clone(), m.doc.clone());
        if seen.contains(&key) || out.len() >= 5 {
            continue;
        }
        seen.push(key);
        let when = crate::store::local_day(m.time).format("%a %m/%d").to_string();
        out.push((m.clone(), when));
    }
    out
}

/// A manual's card: its cover, name and dates. A long press offers the menu.
fn manual_card(
    app: &mut App,
    ui: &mut Ui,
    ctx: &egui::Context,
    rect: Rect,
    item: &crate::store::LibraryItem,
    pick: &mut Option<Pick>,
) {
    card(ui, rect);
    let cover = Rect::from_min_size(rect.min + vec2(6.0, 6.0), vec2(rect.width() - 12.0, rect.height() - 92.0));
    let tex = library::thumbnail(app, ctx, item);
    ui.painter().rect_filled(cover, 6, Color32::WHITE);
    library::picture(ui, cover.shrink(4.0), tex.as_ref());
    let band = Rect::from_min_max(pos2(rect.min.x + 1.0, rect.max.y - 80.0), rect.max - vec2(1.0, 1.0));
    ui.painter().rect_filled(band, egui::CornerRadius { nw: 0, ne: 0, sw: 9, se: 9 }, theme::MIST);
    line(ui, band.min + vec2(12.0, 18.0), &item.id, theme::ui_bold(16.0), theme::INK, band.width() - 24.0);
    line(ui, band.min + vec2(12.0, 40.0), &item.description, theme::ui_font(13.0), theme::PANEL_SOFT, band.width() - 24.0);
    let dates = [format!("Revision {}", item.revision), item.pub_date.clone()]
        .into_iter()
        .filter(|s| !s.trim().ends_with(' ') && !s.trim().is_empty() && s.trim() != "Revision")
        .collect::<Vec<_>>()
        .join(" · ");
    line(ui, band.min + vec2(12.0, 60.0), &dates, theme::ui_font(13.0), theme::PANEL_SOFT, band.width() - 24.0);
    let resp = ui.interact(rect, ui.scope_id().with(("manual", &item.path)), Sense::click());
    theme::named(&resp, egui::accesskit::Role::Button, &item.id);
    library::row_menu(&resp, &item.path, pick);
    if resp.clicked() {
        if item.path.exists() {
            *pick = Some(Pick::Open(item.path.clone()));
        } else {
            app.message(format!("File not found: {}", item.path.display()));
        }
    }
}

/// The library: a card for each manual, and a red "+" to add one.
fn library_page(app: &mut App, ui: &mut Ui) {
    let ctx = ui.ctx().clone();
    let full = ui.max_rect();
    let mut items = app.store.library.clone();
    items.sort_by_cached_key(|m| (!m.favorite, m.id.to_lowercase()));
    let gap = 18.0;
    let columns = (((full.width() - gap) / (270.0 + gap)).floor() as usize).max(1);
    let card_w = (full.width() - gap * (columns as f32 + 1.0)) / columns as f32;
    let mut pick = None;
    if items.is_empty() {
        ui.painter().text(
            full.center() - vec2(0.0, 30.0),
            Align2::CENTER_CENTER,
            "No manuals yet",
            theme::ui_bold(24.0),
            theme::INK,
        );
        ui.painter().text(
            full.center() + vec2(0.0, 6.0),
            Align2::CENTER_CENTER,
            "Tap + to add a .iads technical manual.",
            theme::ui_font(16.0),
            theme::PANEL_SOFT,
        );
    }
    egui::ScrollArea::vertical().scroll_source(theme::scroll_source()).auto_shrink(false).show(ui, |ui| {
        let top = ui.max_rect().min;
        let rows = items.len().div_ceil(columns);
        ui.allocate_space(vec2(full.width(), gap + rows as f32 * (250.0 + gap) + 90.0));
        for (i, item) in items.iter().enumerate() {
            let at = top + vec2(gap + (i % columns) as f32 * (card_w + gap), gap + (i / columns) as f32 * (250.0 + gap));
            manual_card(app, ui, &ctx, Rect::from_min_size(at, vec2(card_w, 250.0)), item, &mut pick);
        }
    });
    // The red plus, over the lower right corner.
    let plus = Rect::from_center_size(full.max - vec2(52.0, 52.0), vec2(64.0, 64.0));
    ui.painter().circle_filled(plus.center() + vec2(0.0, 2.0), 30.0, Color32::from_black_alpha(40));
    ui.painter().circle_filled(plus.center(), 30.0, theme::SIGNAL);
    let arm = Stroke::new(3.5, Color32::WHITE);
    ui.painter().line_segment([plus.center() - vec2(13.0, 0.0), plus.center() + vec2(13.0, 0.0)], arm);
    ui.painter().line_segment([plus.center() - vec2(0.0, 13.0), plus.center() + vec2(0.0, 13.0)], arm);
    if tap(ui, plus, "add-manual", "Add a manual").clicked() {
        dialogs::pick_manual(app, &ctx);
    }
    if let Some(pick) = pick {
        library::apply_pick(app, &ctx, pick);
    }
}

// ---- Settings ----

/// A heading above a group of settings.
fn group(ui: &Ui, at: egui::Pos2, text: &str) {
    ui.painter().text(at, Align2::LEFT_CENTER, text, theme::ui_bold(17.0), theme::SERVICE);
}

/// A row with a round button at its right. True when tapped.
fn radio_row(ui: &mut Ui, rect: Rect, text: &str, chosen: bool) -> bool {
    line(ui, pos2(rect.min.x + 20.0, rect.center().y), text, theme::ui_font(17.0), theme::INK, rect.width() - 90.0);
    let c = pos2(rect.max.x - 34.0, rect.center().y);
    ui.painter().circle_stroke(c, 11.0, Stroke::new(2.0, if chosen { theme::SERVICE } else { theme::PANEL_DIM }));
    if chosen {
        ui.painter().circle_filled(c, 6.0, theme::SERVICE);
    }
    tap(ui, rect, text, text).clicked()
}

/// The settings page: grouped cards of choices, as the reference shows them.
fn settings(app: &mut App, ui: &mut Ui) {
    let ctx = ui.ctx().clone();
    let full = ui.max_rect();
    let width = (full.width() - 32.0).min(760.0);
    let left = full.center().x - width / 2.0;
    egui::ScrollArea::vertical().scroll_source(theme::scroll_source()).auto_shrink(false).show(ui, |ui| {
        let origin = pos2(left, ui.max_rect().min.y);
        let mut y = 12.0;
        let cardrow = |ui: &mut Ui, y: &mut f32, rows: usize| -> Vec<Rect> {
            let all = Rect::from_min_size(origin + vec2(0.0, *y), vec2(width, rows as f32 * 56.0));
            card(ui, all);
            let out = (0..rows)
                .map(|i| Rect::from_min_size(all.min + vec2(0.0, i as f32 * 56.0), vec2(width, 56.0)))
                .collect();
            for i in 1..rows {
                ui.painter().hline(
                    (all.min.x + 16.0)..=(all.max.x - 16.0),
                    all.min.y + i as f32 * 56.0,
                    Stroke::new(1.0, theme::SILVER),
                );
            }
            *y += rows as f32 * 56.0 + 28.0;
            out
        };

        group(ui, origin + vec2(6.0, y + 12.0), "Interface");
        y += 30.0;
        let rows = cardrow(ui, &mut y, 2);
        let desktop = !app.is_touch();
        if radio_row(ui, rows[0], "Touch (large buttons and a drawer)", !desktop) {
            set_interface(app, &ctx, false);
        }
        if radio_row(ui, rows[1], "Desktop (menus, toolbar and panels)", desktop) {
            set_interface(app, &ctx, true);
        }

        group(ui, origin + vec2(6.0, y + 12.0), "Display graphics");
        y += 30.0;
        let rows = cardrow(ui, &mut y, 2);
        let inline = app.store.figures_inline;
        if radio_row(ui, rows[0], "Beside the text, in a pane", !inline) {
            app.store.figures_inline = false;
            app.dirty = true;
        }
        if radio_row(ui, rows[1], "In the text, where the figure is mentioned", inline) {
            app.store.figures_inline = true;
            app.dirty = true;
        }

        group(ui, origin + vec2(6.0, y + 12.0), "Page text size");
        y += 30.0;
        let rows = cardrow(ui, &mut y, TEXT_SIZES.len());
        for (i, (name, size)) in SIZE_NAMES.into_iter().zip(TEXT_SIZES).enumerate() {
            if radio_row(ui, rows[i], name, app.store.text_scale == size) {
                app.store.text_scale = size;
                app.dirty = true;
            }
        }

        group(ui, origin + vec2(6.0, y + 12.0), "Size of buttons and lists");
        y += 30.0;
        let rows = cardrow(ui, &mut y, APP_SIZES.len());
        for (i, (name, size)) in SIZE_NAMES.into_iter().zip(APP_SIZES).enumerate() {
            if radio_row(ui, rows[i], name, app.store.app_scale == size) {
                app.store.app_scale = size;
                app.dirty = true;
            }
        }

        group(ui, origin + vec2(6.0, y + 12.0), "History");
        y += 30.0;
        let rows = cardrow(ui, &mut y, 2);
        line(ui, rows[0].min + vec2(20.0, 28.0), "Days to keep the pages you read", theme::ui_font(17.0), theme::INK, width - 200.0);
        let field = Rect::from_center_size(rows[0].right_center() - vec2(70.0, 0.0), vec2(100.0, 40.0));
        let mut days = app.store.history_days;
        ui.scope_builder(UiBuilder::new().max_rect(field), |ui| {
            ui.add_sized(
                field.size(),
                egui::DragValue::new(&mut days).range(1..=3650).speed(1.0),
            );
        });
        if days != app.store.history_days {
            app.store.history_days = days;
            app.store.trim_history();
            app.dirty = true;
        }
        line(ui, rows[1].min + vec2(20.0, 28.0), "Clear History...", theme::ui_font(17.0), theme::SIGNAL, width - 60.0);
        if tap(ui, rows[1], "clear-history", "Clear History").clicked() {
            app.dialog = Some(Dialog::ClearHistory);
        }

        group(ui, origin + vec2(6.0, y + 12.0), "More");
        y += 30.0;
        let rows = cardrow(ui, &mut y, 3);
        for (row, (name, dialog)) in rows.into_iter().zip([
            ("Your name on notes and other settings...", Dialog::Settings),
            ("Print options...", Dialog::PrintOptions),
            ("User Manual", Dialog::Manual { jump: None }),
        ]) {
            line(ui, row.min + vec2(20.0, 28.0), name, theme::ui_font(17.0), theme::INK, width - 60.0);
            if tap(ui, row, name, name).clicked() {
                app.dialog = Some(dialog);
            }
        }
        ui.allocate_space(vec2(full.width(), y + 20.0));
    });
}

// ---- Android's Back key ----

/// Goes back one step: first what floats over the page (the sheet, the drawer),
/// then the find bar, a full-screen drawing, the drawing beside the text, and
/// last a page back in this tab. True if it did anything.
pub fn back(app: &mut App, ctx: &egui::Context) -> bool {
    if app.touch.notes_open {
        app.touch.notes_open = false;
    } else if app.touch.sheet {
        app.touch.sheet = false;
    } else if app.touch.drawer.is_some() {
        open_section(app, None);
    } else if app.touch.settings {
        app.touch.settings = false;
    } else if app.touch.tabs {
        app.touch.tabs = false;
    } else {
        let handled = match &mut app.tabs[app.active].view {
            View::Page(p) => p.touch_back(),
            _ => false,
        };
        if !handled {
            app.step_history(ctx, false);
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nothing_is_open_when_the_touch_layout_starts() {
        let state = TouchState::default();
        assert!(state.drawer.is_none() && !state.sheet && !state.tabs && !state.settings);
    }
}
