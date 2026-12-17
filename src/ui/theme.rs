//! Colours, fonts and hand-drawn icons, matching the look of the original reader.

use std::sync::Arc;

use eframe::egui::{
    self, pos2, vec2, Align2, Color32, FontData, FontDefinitions, FontFamily, FontId, Painter,
    Pos2, Rect, Response, Sense, Shape, Stroke, StrokeKind, Ui, Vec2,
};

// ---- Colours ----

/// The NexTM brand colours.
pub const NIGHT: Color32 = Color32::from_rgb(0x07, 0x1E, 0x4A);
pub const SERVICE: Color32 = Color32::from_rgb(0x0B, 0x3A, 0x8C);
pub const SIGNAL: Color32 = Color32::from_rgb(0xC8, 0x10, 0x2E);
pub const SILVER: Color32 = Color32::from_rgb(0xC5, 0xCB, 0xD3);
pub const MIST: Color32 = Color32::from_rgb(0xEE, 0xF1, 0xF5);
/// The lighter red the brand uses on dark backgrounds.
pub const SIGNAL_ON_DARK: Color32 = Color32::from_rgb(0xFF, 0x4D, 0x5E);

// The bars and bands of the window.
pub const TITLE_BAR: Color32 = NIGHT;
pub const TOOLBAR_TOP: Color32 = Color32::from_rgb(0x0C, 0x28, 0x60);
pub const TOOLBAR_BOTTOM: Color32 = NIGHT;
pub const STATUS_BAR: Color32 = NIGHT;
pub const TAB_STRIP: Color32 = Color32::from_rgb(0x1A, 0x2E, 0x59);
pub const TAB_OFF: Color32 = NIGHT;
pub const BAND_TOP: Color32 = SERVICE;
pub const BAND_BOTTOM: Color32 = Color32::from_rgb(0x1A, 0x4C, 0xA2);
/// Writing on the dark bars.
pub const TEXT_LIGHT: Color32 = Color32::from_rgb(0xF2, 0xF4, 0xF8);
pub const TEXT_FOLDER: Color32 = Color32::from_rgb(0xC0, 0xCA, 0xE0);
pub const TEXT_DIM: Color32 = Color32::from_rgb(0x6F, 0x80, 0xA8);
/// The side panel and what is written on it.
pub const PANEL: Color32 = MIST;
pub const PANEL_EDGE: Color32 = SILVER;
pub const PANEL_TEXT: Color32 = NIGHT;
pub const PANEL_SOFT: Color32 = Color32::from_rgb(0x34, 0x46, 0x6E);
pub const PANEL_DIM: Color32 = Color32::from_rgb(0x6A, 0x74, 0x89);
pub const GROUP: Color32 = SERVICE;
/// A wash under the pointer on light surfaces.
pub const HOVER: Color32 = Color32::from_rgba_premultiplied(1, 5, 13, 24);
/// The bar beside the current entry.
pub const CURRENT: Color32 = SIGNAL;
pub const LINK: Color32 = SERVICE;
/// A link that has been followed (purple, MIL-STD-40051E A.5.1.8).
pub const VISITED: Color32 = Color32::from_rgb(0x6A, 0x2C, 0x91);
pub const BLUE: Color32 = SERVICE;
pub const WARNING: Color32 = Color32::from_rgb(0xCD, 0x00, 0x00);
pub const CAUTION: Color32 = Color32::from_rgb(0xEE, 0xC9, 0x00);
pub const NOTE: Color32 = Color32::from_rgb(0x36, 0x64, 0x8B);
pub const MARK: Color32 = Color32::from_rgb(255, 232, 110);
/// The one match, of those marked, that "find on this page" is on.
pub const MARK_CURRENT: Color32 = Color32::from_rgb(255, 150, 40);
/// The progress bars of the "Preparing this manual" screen.
pub const TRACK: Color32 = SILVER;
pub const BUSY: Color32 = SIGNAL;
pub const DONE: Color32 = SERVICE;
/// The purple of the "CUI" control marking.
pub const CUI: Color32 = Color32::from_rgb(61, 30, 90);
/// Places on a drawing: lime to click, orange under the pointer, blue when it
/// is the one asked for, each three tenths solid (see MECHANICS.md).
pub const SPOT: Color32 = Color32::from_rgba_premultiplied(0, 77, 0, 77);
pub const SPOT_HOVER: Color32 = Color32::from_rgba_premultiplied(77, 50, 0, 77);
pub const SPOT_CHOSEN: Color32 = Color32::from_rgba_premultiplied(0, 0, 77, 77);

// ---- The touch interface ----

/// Writing on light surfaces (the brand's near-black navy).
pub const INK: Color32 = Color32::from_rgb(0x0A, 0x16, 0x30);
/// What the page is dimmed with behind a drawer or sheet (Night Blue, half solid).
pub const DIMMING: Color32 = Color32::from_rgba_premultiplied(0x04, 0x0F, 0x25, 0x80);
/// The search field in the top bar.
pub const PILL: Color32 = Color32::WHITE;
/// Cards and rows that lie on Mist.
pub const CARD: Color32 = Color32::WHITE;
/// The chosen callout of a drawing in the touch interface: Service Blue, a third
/// solid, inside a Service Blue edge.
pub const SPOT_CHOSEN_TOUCH: Color32 = Color32::from_rgba_premultiplied(4, 19, 47, 0x55);
pub const SPOT_CHOSEN_EDGE: Color32 = SERVICE;
/// The swoop on the Home header: silver under red.
pub const SWOOP_RED: Color32 = SIGNAL;
pub const SWOOP_SILVER: Color32 = SILVER;

thread_local! {
    /// Set while the touch layout is drawn: a few shared drawing routines (the
    /// callout colour of a drawing, the height of list rows) look different in
    /// it. The window is drawn on one thread, so each thread (and each test) has
    /// its own.
    static TOUCH: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Tells the shared drawing routines whether the touch layout is on.
pub fn set_touch(on: bool) {
    TOUCH.with(|t| t.set(on));
}

/// True while the touch layout is on.
pub fn touch() -> bool {
    TOUCH.with(|t| t.get())
}

/// How a list or page may be scrolled. In the touch layout a finger drag always scrolls:
/// egui only turns drag-scrolling on after it has seen a touch, which made the very first
/// drag of a session do nothing.
pub fn scroll_source() -> egui::scroll_area::ScrollSource {
    if touch() {
        egui::scroll_area::ScrollSource { drag: egui::scroll_area::DragScroll::Always, ..Default::default() }
    } else {
        egui::scroll_area::ScrollSource::default()
    }
}

// ---- Fonts ----

/// The font for menus, buttons and other program text.
pub fn ui_font(size: f32) -> FontId {
    FontId::new(size, FontFamily::Proportional)
}
/// The bold form of the program font.
pub fn ui_bold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("ui-bold".into()))
}
/// The font for manual text (the face the original uses for pages).
pub fn doc_font(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("doc".into()))
}
/// The bold form of the manual font.
pub fn doc_bold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("doc-bold".into()))
}

/// Use the system's own fonts where present, with egui's built-in fonts behind.
pub fn install_fonts(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    let fallback = fonts.families[&FontFamily::Proportional].clone();
    // The system's regular and bold sans-serif fonts, found once (on Android by
    // searching the font folders, since makers name the files differently). A
    // bold that cannot be found is made from the regular.
    let regular = crate::media::system_font(false);
    let bold = crate::media::system_font(true).or_else(|| regular.clone());
    let mut add = |name: &str, first: &[&str], system: &Option<Vec<u8>>, family: FontFamily| {
        let mut chain = Vec::new();
        // A font of the system's own look (Segoe UI) comes first where there is one.
        let own = first.iter().find_map(|p| std::fs::read(p).ok());
        if let Some(bytes) = own.or_else(|| system.clone()) {
            fonts.font_data.insert(name.to_string(), Arc::new(FontData::from_owned(bytes)));
            chain.push(name.to_string());
        }
        chain.extend(fallback.clone());
        fonts.families.insert(family, chain);
    };
    add("ui", &["C:/Windows/Fonts/segoeui.ttf"], &regular, FontFamily::Proportional);
    add("ui-bold", &["C:/Windows/Fonts/segoeuib.ttf"], &bold, FontFamily::Name("ui-bold".into()));
    add("doc", &[], &regular, FontFamily::Name("doc".into()));
    add("doc-bold", &[], &bold, FontFamily::Name("doc-bold".into()));
    ctx.set_fonts(fonts);
}

/// A scroll bar at rest, and under the mouse.
pub const SCROLL_SLIM: f32 = 8.0;
pub const SCROLL_WIDE: f32 = 17.0;

// ---- Pop-up lists ----

/// Makes the list in a pop-up (right-click menus, the tab list) compact and tidy:
/// smaller words, snug padding, rows tall enough to touch, and no wrapping of a
/// choice into a narrow column when the pop-up opens near the window's right edge.
pub fn compact_menu(ui: &mut Ui) {
    let style = ui.style_mut();
    style.wrap_mode = Some(egui::TextWrapMode::Extend);
    style.text_styles.insert(egui::TextStyle::Button, ui_font(14.0));
    style.spacing.button_padding = vec2(8.0, 3.0);
    style.spacing.item_spacing = vec2(6.0, 1.0);
    style.spacing.interact_size.y = 26.0;
    ui.set_min_width(150.0);
}

// ---- Overall look of the widgets ----

/// Sets egui's look to match the original: light theme, our colours, sizes, scroll bars and spacing.
pub fn apply_style(ctx: &egui::Context) {
    ctx.set_theme(egui::Theme::Light);
    ctx.all_styles_mut(|style| {
        use egui::TextStyle;
        style.text_styles.insert(TextStyle::Body, ui_font(15.0));
        style.text_styles.insert(TextStyle::Button, ui_font(15.0));
        style.text_styles.insert(TextStyle::Small, ui_font(12.5));
        style.text_styles.insert(TextStyle::Heading, ui_bold(19.0));
        style.spacing.item_spacing = vec2(6.0, 4.0);
        style.spacing.button_padding = vec2(10.0, 4.0);
        // Slim until the mouse is on it, then wide enough to grab.
        style.spacing.scroll = egui::style::ScrollStyle {
            floating: true,
            bar_width: SCROLL_WIDE,
            floating_width: SCROLL_SLIM,
            floating_allocated_width: SCROLL_SLIM,
            bar_inner_margin: 2.0,
            bar_outer_margin: 0.0,
            handle_min_length: 28.0,
            foreground_color: false,
            dormant_background_opacity: 0.45,
            active_background_opacity: 0.45,
            interact_background_opacity: 0.8,
            dormant_handle_opacity: 1.0,
            active_handle_opacity: 1.0,
            interact_handle_opacity: 1.0,
            ..egui::style::ScrollStyle::solid()
        };
        style.visuals.selection.bg_fill = Color32::from_rgb(0xC6, 0xD4, 0xF0);
        style.visuals.selection.stroke.color = NIGHT;
        style.visuals.hyperlink_color = SERVICE;
        style.visuals.panel_fill = MIST;
        style.visuals.widgets.hovered.bg_stroke.color = SERVICE;
        style.visuals.widgets.active.bg_stroke.color = SERVICE;
    });
}

/// A vertical two-colour fill.
pub fn gradient(painter: &Painter, rect: Rect, top: Color32, bottom: Color32) {
    let mut mesh = egui::Mesh::default();
    mesh.colored_vertex(rect.left_top(), top);
    mesh.colored_vertex(rect.right_top(), top);
    mesh.colored_vertex(rect.right_bottom(), bottom);
    mesh.colored_vertex(rect.left_bottom(), bottom);
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(0, 2, 3);
    painter.add(Shape::mesh(mesh));
}

// ---- Icons ----

/// Every hand-drawn icon the program uses (see `paint_icon`).
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Icon {
    Back,
    Forward,
    Toc,
    History,
    Notes,
    Search,
    Print,
    Exit,
    Help,
    Close,
    Grid,
    List,
    Rotate,
    ZoomIn,
    ZoomOut,
    BoxZoom,
    Pan,
    Fit,
    Prev,
    Next,
    Up,
    DownSide,
    Collapse,
    Swap,
    NoteCard,
    Ring,
    Pdf,
    Sheet,
    Plus,
    Minus,
    Cart,
    Higher,
    Down,
    Play,
    Pause,
    Folder,
    Pin,
    Unpinned,
    TabBack,
    TabNext,
    TabList,
    Share,
    Tray,
    /// An arrow pointing left: back out of a page.
    Left,
    /// Three lines: opens the drawer.
    Menu,
    Home,
    Gear,
    /// Books on a shelf: the library.
    Library,
    /// Corners pointing outwards: show a drawing full screen.
    Expand,
    /// Three dots: the sheet of page actions.
    More,
    /// Two squares, one behind the other: the open tabs.
    Tabs,
}

/// Draws an arc of a circle as a polyline.
fn arc(painter: &Painter, c: Pos2, r: f32, from: f32, to: f32, stroke: Stroke) {
    let points = (0..=20)
        .map(|i| {
            let a = from + (to - from) * i as f32 / 20.0;
            c + vec2(a.cos(), a.sin()) * r
        })
        .collect::<Vec<_>>();
    painter.add(Shape::line(points, stroke));
}

/// Draw an icon centred in `rect`.
pub fn paint_icon(p: &Painter, icon: Icon, rect: Rect, color: Color32) {
    let c = rect.center();
    let s = rect.width().min(rect.height()) / 24.0;
    let st = Stroke::new(2.0 * s, color);
    let at = |x: f32, y: f32| c + vec2(x, y) * s;
    let line = |a: Pos2, b: Pos2| {
        p.line_segment([a, b], st);
    };
    let poly = |pts: Vec<Pos2>| {
        p.add(Shape::line(pts, st));
    };
    let boxed = |a: Pos2, b: Pos2, r: u8| {
        p.rect_stroke(Rect::from_two_pos(a, b), r, st, StrokeKind::Middle);
    };
    let fill = |pts: Vec<Pos2>| {
        p.add(Shape::convex_polygon(pts, color, Stroke::NONE));
    };
    match icon {
        Icon::TabBack => fill(vec![at(-5.0, 0.0), at(4.0, -7.0), at(4.0, 7.0)]),
        Icon::TabNext => fill(vec![at(5.0, 0.0), at(-4.0, 7.0), at(-4.0, -7.0)]),
        Icon::TabList => {
            boxed(at(-7.0, -6.0), at(7.0, 7.0), 0);
            line(at(-7.0, -2.0), at(7.0, -2.0));
        }
        Icon::Share => {
            for (x, y) in [(-6.0, 0.0), (6.0, -7.0), (6.0, 7.0)] {
                p.circle_filled(at(x, y), 3.6 * s, color);
            }
            line(at(-6.0, 0.0), at(6.0, -7.0));
            line(at(-6.0, 0.0), at(6.0, 7.0));
        }
        Icon::Pin => {
            boxed(at(-4.0, -9.0), at(4.0, 2.0), 0);
            line(at(2.0, -9.0), at(2.0, 2.0));
            line(at(-8.0, 2.0), at(8.0, 2.0));
            line(at(0.0, 2.0), at(0.0, 10.0));
        }
        Icon::Unpinned => {
            boxed(at(-2.0, -4.0), at(9.0, 4.0), 0);
            line(at(-2.0, 2.0), at(9.0, 2.0));
            line(at(-2.0, -8.0), at(-2.0, 8.0));
            line(at(-10.0, 0.0), at(-2.0, 0.0));
        }
        Icon::Back | Icon::Forward => {
            let d = if icon == Icon::Back { 1.0 } else { -1.0 };
            p.circle_stroke(c, 10.0 * s, st);
            line(at(-5.0 * d, 0.0), at(5.5 * d, 0.0));
            poly(vec![at(0.0, -5.0), at(-5.0 * d, 0.0), at(0.0, 5.0)]);
        }
        Icon::Toc => {
            boxed(at(-11.0, -11.0), at(11.0, 11.0), 1);
            line(at(-6.0, -5.0), at(6.0, -5.0));
            line(at(-2.0, 0.0), at(6.0, 0.0));
            line(at(-2.0, 5.0), at(6.0, 5.0));
            line(at(-6.0, -5.0), at(-6.0, 5.0));
        }
        Icon::History => {
            arc(p, c, 10.0 * s, -2.6, 3.0, st);
            poly(vec![at(-11.5, -8.0), at(-8.8, -4.8), at(-5.0, -6.5)]);
            poly(vec![at(0.0, -5.5), at(0.0, 0.5), at(4.5, 3.0)]);
        }
        Icon::Exit => {
            poly(vec![at(0.0, -9.0), at(10.0, -9.0), at(10.0, 9.0), at(0.0, 9.0)]);
            line(at(-10.0, 0.0), at(4.0, 0.0));
            poly(vec![at(0.0, -5.0), at(5.0, 0.0), at(0.0, 5.0)]);
        }
        Icon::Notes => {
            poly(vec![
                at(-9.0, -10.0),
                at(3.0, -10.0),
                at(10.0, -3.0),
                at(10.0, 10.0),
                at(-9.0, 10.0),
                at(-9.0, -10.0),
            ]);
            poly(vec![at(3.0, -10.0), at(3.0, -3.0), at(10.0, -3.0)]);
        }
        Icon::Search => {
            p.circle_stroke(at(-3.0, -3.0), 7.0 * s, Stroke::new(2.6 * s, color));
            p.line_segment([at(2.5, 2.5), at(10.0, 10.0)], Stroke::new(3.2 * s, color));
        }
        Icon::Print => {
            boxed(at(-6.0, -11.0), at(6.0, -5.0), 0);
            p.rect_filled(Rect::from_two_pos(at(-11.0, -4.0), at(11.0, 6.0)), 2, color);
            boxed(at(-6.0, 3.0), at(6.0, 11.0), 0);
        }
        Icon::Help => {
            p.circle_stroke(c, 10.0 * s, st);
            p.text(at(0.0, 0.5), Align2::CENTER_CENTER, "?", ui_bold(15.0 * s), color);
        }
        Icon::Close => {
            line(at(-6.0, -6.0), at(6.0, 6.0));
            line(at(-6.0, 6.0), at(6.0, -6.0));
        }
        Icon::Grid => {
            for x in [-8.0, 0.0, 8.0] {
                for y in [-8.0, 0.0, 8.0] {
                    p.rect_filled(Rect::from_center_size(at(x, y), Vec2::splat(6.5 * s)), 0, color);
                }
            }
        }
        Icon::List => {
            for y in [-9.0, -3.0, 3.0, 9.0] {
                p.rect_filled(Rect::from_two_pos(at(-11.0, y - 2.0), at(11.0, y + 2.0)), 0, color);
            }
        }
        Icon::Rotate => {
            // A circle open at the upper right, its arrow head on the end and
            // pointing the way it turns.
            let end = 5.35f32;
            let r = 8.5;
            arc(p, c, r * s, 0.0, end, Stroke::new(2.4 * s, color));
            let (sin, cos) = end.sin_cos();
            let tip = at(cos * r - sin * 5.5, sin * r + cos * 5.5);
            let out = at(cos * (r + 4.5), sin * (r + 4.5));
            let within = at(cos * (r - 4.5), sin * (r - 4.5));
            fill(vec![out, tip, within]);
        }
        Icon::ZoomIn | Icon::ZoomOut => {
            p.circle_stroke(at(-3.0, -3.0), 7.0 * s, st);
            p.line_segment([at(2.5, 2.5), at(10.0, 10.0)], Stroke::new(3.0 * s, color));
            line(at(-6.5, -3.0), at(0.5, -3.0));
            if icon == Icon::ZoomIn {
                line(at(-3.0, -6.5), at(-3.0, 0.5));
            }
        }
        Icon::BoxZoom => {
            boxed(at(-11.0, -10.0), at(7.0, 5.0), 0);
            p.circle_stroke(at(3.0, 2.0), 5.0 * s, st);
            line(at(6.5, 5.5), at(11.0, 10.0));
        }
        Icon::Pan => {
            line(at(-10.0, 0.0), at(10.0, 0.0));
            line(at(0.0, -10.0), at(0.0, 10.0));
            fill(vec![at(-12.0, 0.0), at(-7.0, -4.0), at(-7.0, 4.0)]);
            fill(vec![at(12.0, 0.0), at(7.0, 4.0), at(7.0, -4.0)]);
            fill(vec![at(0.0, -12.0), at(4.0, -7.0), at(-4.0, -7.0)]);
            fill(vec![at(0.0, 12.0), at(-4.0, 7.0), at(4.0, 7.0)]);
        }
        Icon::Fit => {
            for (x, y) in [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
                poly(vec![at(9.0 * x, 3.0 * y), at(9.0 * x, 9.0 * y), at(3.0 * x, 9.0 * y)]);
            }
        }
        Icon::Prev | Icon::Next | Icon::Up | Icon::DownSide | Icon::Collapse | Icon::Swap => {
            boxed(at(-10.0, -10.0), at(10.0, 10.0), 0);
            match icon {
                Icon::Up => {
                    poly(vec![at(-5.0, 0.0), at(0.0, -5.0), at(5.0, 0.0)]);
                    poly(vec![at(-5.0, 6.0), at(0.0, 1.0), at(5.0, 6.0)]);
                }
                Icon::DownSide => {
                    poly(vec![at(-5.0, -6.0), at(0.0, -1.0), at(5.0, -6.0)]);
                    poly(vec![at(-5.0, 0.0), at(0.0, 5.0), at(5.0, 0.0)]);
                }
                Icon::Prev => {
                    poly(vec![at(0.0, -5.0), at(-5.0, 0.0), at(0.0, 5.0)]);
                    poly(vec![at(6.0, -5.0), at(1.0, 0.0), at(6.0, 5.0)]);
                }
                Icon::Next => {
                    poly(vec![at(-6.0, -5.0), at(-1.0, 0.0), at(-6.0, 5.0)]);
                    poly(vec![at(0.0, -5.0), at(5.0, 0.0), at(0.0, 5.0)]);
                }
                Icon::Collapse => line(at(-6.0, 0.0), at(6.0, 0.0)),
                _ => {
                    line(at(-6.0, -3.0), at(6.0, -3.0));
                    poly(vec![at(2.0, -7.0), at(6.0, -3.0)]);
                    line(at(-6.0, 3.0), at(6.0, 3.0));
                    poly(vec![at(-2.0, 7.0), at(-6.0, 3.0)]);
                }
            }
        }
        Icon::NoteCard => {
            boxed(at(-11.0, -9.0), at(11.0, 9.0), 1);
            p.rect_filled(Rect::from_two_pos(at(-8.0, -5.0), at(-2.0, 2.0)), 0, color);
            line(at(1.0, -4.0), at(8.0, -4.0));
            line(at(1.0, 0.0), at(8.0, 0.0));
            line(at(-8.0, 5.0), at(8.0, 5.0));
        }
        // A page with its side tray.
        Icon::Tray => {
            boxed(at(-11.0, -9.0), at(11.0, 9.0), 1);
            p.rect_filled(Rect::from_two_pos(at(3.0, -7.0), at(9.0, 7.0)), 0, color);
        }
        Icon::Ring => {
            p.circle_stroke(c, 9.5 * s, Stroke::new(4.0 * s, color));
            p.circle_filled(c, 2.5 * s, color);
        }
        Icon::Pdf | Icon::Sheet => {
            let base = if icon == Icon::Pdf { WARNING } else { Color32::from_rgb(33, 125, 70) };
            let page = Rect::from_two_pos(at(-10.0, -12.0), at(10.0, 12.0));
            p.rect_filled(page, 2, Color32::from_rgb(244, 244, 244));
            let band = Rect::from_two_pos(at(-11.0, 2.0), at(11.0, 11.0));
            p.rect_filled(band, 1, base);
            let label = if icon == Icon::Pdf { "PDF" } else { "CSV" };
            p.text(
                band.center(),
                Align2::CENTER_CENTER,
                label,
                ui_bold(8.0 * s),
                Color32::WHITE,
            );
            poly(vec![at(-5.0, -2.0), at(0.0, -8.0), at(5.0, -2.0)]);
        }
        Icon::Plus => {
            p.circle_stroke(c, 9.5 * s, st);
            line(at(-5.0, 0.0), at(5.0, 0.0));
            line(at(0.0, -5.0), at(0.0, 5.0));
        }
        Icon::Minus => {
            p.circle_stroke(c, 9.5 * s, st);
            line(at(-5.0, 0.0), at(5.0, 0.0));
        }
        Icon::Cart => {
            poly(vec![at(-11.0, -9.0), at(-7.0, -9.0), at(-3.0, 4.0), at(8.0, 4.0), at(10.0, -3.0)]);
            p.circle_filled(at(-2.0, 9.0), 2.0 * s, color);
            p.circle_filled(at(7.0, 9.0), 2.0 * s, color);
            line(at(3.0, -10.0), at(3.0, -2.0));
            line(at(-1.0, -6.0), at(7.0, -6.0));
        }
        Icon::Higher => {
            p.line_segment([at(0.0, 9.0), at(0.0, -5.0)], Stroke::new(3.5 * s, color));
            fill(vec![at(-7.0, -1.0), at(0.0, -10.0), at(7.0, -1.0)]);
        }
        Icon::Down => {
            p.line_segment([at(0.0, -9.0), at(0.0, 5.0)], Stroke::new(3.5 * s, color));
            fill(vec![at(-7.0, 1.0), at(7.0, 1.0), at(0.0, 10.0)]);
        }
        Icon::Play => fill(vec![at(-6.0, -9.0), at(10.0, 0.0), at(-6.0, 9.0)]),
        Icon::Pause => {
            p.rect_filled(Rect::from_two_pos(at(-7.0, -9.0), at(-2.0, 9.0)), 0, color);
            p.rect_filled(Rect::from_two_pos(at(2.0, -9.0), at(7.0, 9.0)), 0, color);
        }
        Icon::Left => {
            line(at(-9.0, 0.0), at(10.0, 0.0));
            poly(vec![at(-1.0, -8.0), at(-9.0, 0.0), at(-1.0, 8.0)]);
        }
        Icon::Menu => {
            for y in [-7.0, 0.0, 7.0] {
                line(at(-9.0, y), at(9.0, y));
            }
        }
        Icon::Home => {
            poly(vec![at(-10.0, 0.0), at(0.0, -9.0), at(10.0, 0.0)]);
            poly(vec![at(-7.0, -2.0), at(-7.0, 9.0), at(7.0, 9.0), at(7.0, -2.0)]);
            line(at(-2.5, 9.0), at(-2.5, 3.0));
            line(at(2.5, 9.0), at(2.5, 3.0));
            line(at(-2.5, 3.0), at(2.5, 3.0));
        }
        Icon::Gear => {
            p.circle_stroke(c, 4.0 * s, st);
            for i in 0..8 {
                let a = i as f32 * std::f32::consts::FRAC_PI_4;
                let d = vec2(a.cos(), a.sin());
                p.line_segment([c + d * 7.5 * s, c + d * 11.0 * s], Stroke::new(3.2 * s, color));
            }
            p.circle_stroke(c, 7.5 * s, st);
        }
        Icon::Library => {
            boxed(at(-10.0, -9.0), at(-4.0, 9.0), 0);
            boxed(at(-3.0, -9.0), at(3.0, 9.0), 0);
            poly(vec![at(5.0, -8.0), at(10.5, -6.5), at(6.0, 9.0), at(0.5, 7.5)]);
        }
        Icon::Expand => {
            for (sx, sy) in [(-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)] {
                poly(vec![at(sx * 4.0, sy * 10.0), at(sx * 10.0, sy * 10.0), at(sx * 10.0, sy * 4.0)]);
            }
        }
        Icon::More => {
            for x in [-7.0, 0.0, 7.0] {
                p.circle_filled(at(x, 0.0), 2.2 * s, color);
            }
        }
        Icon::Tabs => {
            boxed(at(-9.0, -5.0), at(5.0, 9.0), 1);
            poly(vec![at(-5.0, -9.0), at(9.0, -9.0), at(9.0, 5.0)]);
        }
        Icon::Folder => {
            poly(vec![
                at(-11.0, -7.0),
                at(-3.0, -7.0),
                at(0.0, -4.0),
                at(11.0, -4.0),
                at(11.0, 9.0),
                at(-11.0, 9.0),
                at(-11.0, -7.0),
            ]);
        }
    }
}

/// Gives a hand-drawn control its name and kind, so screen readers can find it.
pub fn named(response: &Response, role: egui::accesskit::Role, name: &str) {
    super::keys::reached(response);
    let enabled = response.enabled();
    response.widget_info(|| egui::WidgetInfo::labeled(role, enabled, name));
}

/// A flat clickable icon.
pub fn icon_button(ui: &mut Ui, icon: Icon, size: Vec2, color: Color32, tip: &str) -> Response {
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    // A light icon sits on a dark bar, a dark one on a light surface.
    let on_dark = u32::from(color.r()) + u32::from(color.g()) + u32::from(color.b()) > 360;
    if response.hovered() && ui.is_enabled() {
        let wash = if on_dark { Color32::from_white_alpha(28) } else { HOVER };
        ui.painter().rect_filled(rect, 3, wash);
    }
    let color = match (ui.is_enabled(), on_dark) {
        (true, _) => color,
        (false, true) => TEXT_DIM,
        (false, false) => PANEL_DIM,
    };
    if response.hovered() && ui.is_enabled() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    let side = size.x.min(size.y).min(30.0) - 4.0;
    paint_icon(ui.painter(), icon, Rect::from_center_size(rect.center(), Vec2::splat(side)), color);
    named(&response, egui::accesskit::Role::Button, tip);
    if tip.is_empty() {
        response
    } else {
        response.on_hover_text(tip)
    }
}

/// The outlined button used at the top of side panels.
pub fn panel_button(ui: &mut Ui, text: &str, width: f32, enabled: bool) -> Response {
    let height = if touch() { 40.0 } else { 32.0 };
    let (rect, response) = ui.allocate_exact_size(vec2(width, height), Sense::click());
    let hover = enabled && response.hovered();
    // "Next" is the action button; the others are outlined.
    let (fill, edge, ink) = match (enabled, text == "Next") {
        (false, _) => (Color32::TRANSPARENT, SILVER, PANEL_DIM),
        (true, true) if hover => (Color32::from_rgb(0xA6, 0x0D, 0x26), SIGNAL, Color32::WHITE),
        (true, true) => (SIGNAL, SIGNAL, Color32::WHITE),
        (true, false) if hover => (SERVICE, SERVICE, Color32::WHITE),
        (true, false) => (Color32::WHITE, SERVICE, SERVICE),
    };
    ui.painter().rect(rect, 0, fill, Stroke::new(1.0, edge), StrokeKind::Inside);
    ui.painter().text(rect.center(), Align2::CENTER_CENTER, text, ui_font(14.0), ink);
    if hover {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    named(&response, egui::accesskit::Role::Button, text);
    response
}

/// Text on one line, cut with an ellipsis to fit `width`.
pub fn elided(p: &Painter, pos: Pos2, text: &str, font: FontId, color: Color32, width: f32) {
    let mut job = egui::text::LayoutJob::simple_singleline(text.to_string(), font, color);
    job.wrap = egui::text::TextWrapping::truncate_at_width(width.max(1.0));
    let galley = p.layout_job(job);
    p.galley(pos2(pos.x, pos.y - galley.size().y / 2.0), galley, color);
}
