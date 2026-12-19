//! Drawing/picture viewer, PDF pages and the video player.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver};
use std::sync::Arc;

use eframe::egui::{
    self, pos2, vec2, Color32, ColorImage, CursorIcon, Rect, Sense, Stroke, StrokeKind,
    TextureHandle, TextureOptions, Ui, Vec2,
};
use crate::manual::{Manual, Target};
use crate::media::spots::{self, Spot};
use crate::media::{self, video::Player, Pdf, Picture};

use super::keys::{self, Pane};
use super::theme::{self, Icon};
use super::{Action, Jump, Place};

// ---- Pictures in a pane ----

/// Converts a decoded image into the form egui turns into a texture.
fn color_image(img: &image::RgbaImage) -> ColorImage {
    ColorImage::from_rgba_unmultiplied(
        [img.width() as usize, img.height() as usize],
        img.as_raw(),
    )
}

/// The two mouse tools on a drawing: drag a zoom box, or drag to pan.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Tool {
    Box,
    Pan,
}

/// Words found inside a drawing, with their places, so searches can light them.
pub type Words = Vec<(String, [f32; 4])>;
/// What loading a picture in the background gives back: the picture, its words and its hot spots.
type Loaded = Result<(Arc<Picture>, Words, Vec<Spot>), String>;

/// What was clicked on a drawing.
#[derive(Debug, Clone, PartialEq)]
pub enum Hit {
    /// A numbered callout the page knows about.
    Callout(String),
    /// A link the drawing carries.
    Link(String),
}

/// A place on a drawing: one the file carries, or a box round a callout number.
pub struct Area {
    spot: Spot,
    /// For a callout box, the numbers it stands for.
    callouts: Vec<String>,
}

impl Area {
    /// True if this area is the one the page asked for (by id or by callout number).
    fn is(&self, chosen: Option<&str>) -> bool {
        chosen.is_some_and(|c| {
            self.spot.id == c
                || self.callouts.iter().any(|n| spots::trim_zeros(n) == spots::trim_zeros(c))
        })
    }

    /// True if clicking it does something.
    fn clickable(&self) -> bool {
        !self.spot.links.is_empty() || !self.callouts.is_empty()
    }

    /// The links the area carries, as (label, target) pairs.
    pub fn links(&self) -> Vec<(String, String)> {
        self.spot.links.clone()
    }

    /// What a click on the area means: a callout, or the one link it has.
    pub fn hit(&self) -> Option<Hit> {
        match (self.callouts.first(), self.spot.links.as_slice()) {
            (Some(c), _) => Some(Hit::Callout(c.clone())),
            (None, [one]) => Some(Hit::Link(one.1.clone())),
            _ => None,
        }
    }
}

/// A box round words in a drawing, a little roomier than the words themselves.
fn boxed(b: &[f32; 4], callouts: Vec<String>) -> Area {
    let (w, h) = ((b[2] - b[0]) * 0.2, (b[3] - b[1]) * 0.1);
    let points =
        vec![[b[0] - w, b[1] - h], [b[2] + w, b[1] - h], [b[2] + w, b[3] + h], [b[0] - w, b[3] + h]];
    Area { spot: Spot { points, ..Default::default() }, callouts }
}

/// Everything on a drawing that can be clicked or pointed to.
pub fn areas(
    spots: &[Spot],
    words: &Words,
    callouts: &[String],
    chosen: Option<&str>,
) -> Vec<Area> {
    let mut out: Vec<Area> =
        spots.iter().map(|s| Area { spot: s.clone(), callouts: Vec::new() }).collect();
    for (word, b) in words {
        let here: Vec<String> =
            callouts.iter().filter(|c| spots::is_callout(word, c)).cloned().collect();
        if !here.is_empty() {
            out.push(boxed(b, here));
        }
    }
    // Something asked for that has no area of its own is looked for in the words.
    if let Some(c) = chosen {
        if !out.iter().any(|a| a.is(chosen)) {
            for (_, b) in words.iter().filter(|w| spots::is_callout(&w.0, c)) {
                out.push(boxed(b, vec![c.to_string()]));
            }
        }
    }
    out
}

/// A place on the drawing after quarter turns clockwise.
fn turned(p: [f32; 2], turns: u8) -> [f32; 2] {
    match turns % 4 {
        1 => [1.0 - p[1], p[0]],
        2 => [1.0 - p[0], 1.0 - p[1]],
        3 => [p[1], 1.0 - p[0]],
        _ => p,
    }
}

/// Turns a position in the picture (0 to 1) into a screen position, allowing for turns.
fn on_screen(p: [f32; 2], image: Rect, turns: u8) -> egui::Pos2 {
    let p = turned(p, turns);
    image.min + vec2(p[0], p[1]) * image.size()
}

/// The area a click at `at` would act on: the smallest, when they overlap.
pub fn under(areas: &[Area], image: Rect, turns: u8, at: egui::Pos2) -> Option<usize> {
    let p = (at - image.min) / image.size();
    let p = turned([p.x, p.y], 4 - turns % 4);
    let size = |a: &Area| {
        let b = a.spot.bounds();
        (b[2] - b[0]) * (b[3] - b[1])
    };
    (0..areas.len())
        .filter(|&i| areas[i].clickable() && areas[i].spot.contains(p))
        .min_by(|&a, &b| size(&areas[a]).total_cmp(&size(&areas[b])))
}

/// Paints the clickable areas of a drawing over it, with the colours for plain, hovered and chosen.
pub fn paint_areas(
    painter: &egui::Painter,
    image: Rect,
    turns: u8,
    areas: &[Area],
    chosen: Option<&str>,
    hovered: Option<usize>,
) {
    for (i, a) in areas.iter().enumerate() {
        let fill = if a.is(chosen) && theme::touch() {
            theme::SPOT_CHOSEN_TOUCH
        } else if a.is(chosen) {
            theme::SPOT_CHOSEN
        } else if a.spot.region {
            continue;
        } else if hovered == Some(i) {
            theme::SPOT_HOVER
        } else {
            theme::SPOT
        };
        let points: Vec<egui::Pos2> =
            a.spot.points.iter().map(|&p| on_screen(p, image, turns)).collect();
        let edge = if a.is(chosen) && theme::touch() {
            Stroke::new(2.5, theme::SPOT_CHOSEN_EDGE)
        } else {
            Stroke::new((image.width() * 0.0025).clamp(1.0, 3.0), fill)
        };
        if a.spot.region {
            // A named region is only outlined, so the drawing stays readable.
            painter.add(egui::Shape::closed_line(points, Stroke::new(2.0, theme::BLUE)));
        } else {
            painter.add(egui::Shape::convex_polygon(points, fill, edge));
        }
    }
}

/// What the person asked to do with the file a viewer shows.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Wish {
    Window,
    Properties,
}

/// The open list of choices of a place that leads to more than one thing.
pub struct Menu {
    at: egui::Pos2,
    links: Vec<(String, String)>,
    /// The click that opened it must not also close it.
    new: bool,
}

impl Menu {
    /// A pop-up list of links, for an area that carries several.
    pub fn new(at: egui::Pos2, links: Vec<(String, String)>) -> Menu {
        Menu { at, links, new: true }
    }
}

/// Shows the pop-up list and returns the link chosen, if any.
pub fn choose(ctx: &egui::Context, menu: &mut Option<Menu>) -> Option<Hit> {
    let Menu { at, links, new } = menu.as_mut()?;
    let opened = std::mem::take(new);
    let mut picked = None;
    let shown = egui::Area::new(egui::Id::unique("drawing-menu"))
        .order(egui::Order::Foreground)
        .fixed_pos(*at)
        .constrain(true)
        .show(ctx, |ui| {
            egui::Frame::popup(ui.style()).show(ui, |ui| {
                theme::compact_menu(ui);
                // An item can be on dozens of sheets: the list then scrolls.
                let room = (ui.ctx().content_rect().height() * 0.5).max(120.0);
                egui::ScrollArea::vertical().max_height(room).show(ui, |ui| {
                    for (label, href) in links.iter() {
                        let label = if label.is_empty() { href } else { label };
                        let button = ui.button(label);
                        keys::menu_entry(&button);
                        theme::named(&button, egui::accesskit::Role::Button, label);
                        if button.clicked() {
                            picked = Some(Hit::Link(href.clone()));
                        }
                    }
                });
            });
        });
    let dismissed = !opened
        && (shown.response.clicked_elsewhere() || ctx.input(|i| i.key_pressed(egui::Key::Escape)));
    if picked.is_some() || dismissed {
        *menu = None;
    }
    picked
}

/// Drawing zoom: 1.0 fills the window; the top is 1.2 to the tenth power.
const MIN_ZOOM: f32 = 1.0;
const MAX_ZOOM: f32 = 6.191_736;
const ZOOM_STEP: f32 = 1.2;
/// A zoom box must be larger than this each way to count.
const MIN_BOX: f32 = 10.0;

/// Pictures are never drawn larger than this, nor than the graphics chip holds.
const MAX_SIDE: f32 = 4096.0;

/// The width to draw a `w` by `h` picture at, so that neither side is too long.
pub fn within(ctx: &egui::Context, want: f32, w: f32, h: f32) -> f32 {
    let side = MAX_SIDE.min(ctx.input(|i| i.max_texture_side) as f32);
    want.min(side).min(side * w / h.max(1.0))
}

/// A pane that shows one picture: loading it in the background, zoom, pan, turn, tools and clicks.
pub struct Viewer {
    entry: Option<usize>,
    loading: Option<Receiver<Loaded>>,
    picture: Option<Arc<Picture>>,
    words: Words,
    spots: Vec<Spot>,
    /// The id or callout number to light up.
    pub chosen: Option<String>,
    /// The one last brought into view.
    shown_chosen: Option<String>,
    menu: Option<Menu>,
    error: String,
    texture: Option<(TextureHandle, u32, u8)>,
    rendering: Option<Receiver<(ColorImage, u32, u8)>>,
    zoom: f32,
    pan: Vec2,
    turns: u8,
    tool: Tool,
    drag_from: Option<egui::Pos2>,
    /// The right-click list also offers to move the file somewhere else.
    pub file_menu: bool,
    /// What the person chose from it; taken by whoever shows the viewer.
    pub wish: Option<Wish>,
    /// Where the drawing was last shown.
    #[cfg(test)]
    shown_at: Rect,
    /// Where each clickable place was last drawn, and what it does.
    #[cfg(test)]
    pub placed: Vec<(Rect, Option<Hit>)>,
}

impl Viewer {
    /// The size the drawing has as it is turned now, and whether it is a vector
    /// drawing (one that can be set at any size), once it has been read.
    pub fn natural_size(&self) -> Option<(Vec2, bool)> {
        let picture = self.picture.as_ref()?;
        let (w, h) = picture.size();
        let (w, h) = if self.turns % 2 == 1 { (h, w) } else { (w, h) };
        Some((vec2(w, h), picture.is_vector()))
    }
}

impl Default for Viewer {
    /// A viewer with nothing loaded.
    fn default() -> Self {
        Viewer {
            entry: None,
            loading: None,
            picture: None,
            words: Vec::new(),
            spots: Vec::new(),
            chosen: None,
            shown_chosen: None,
            menu: None,
            error: String::new(),
            texture: None,
            rendering: None,
            zoom: 1.0,
            pan: Vec2::ZERO,
            turns: 0,
            tool: Tool::Box,
            drag_from: None,
            file_menu: false,
            wish: None,
            #[cfg(test)]
            shown_at: Rect::NOTHING,
            #[cfg(test)]
            placed: Vec::new(),
        }
    }
}

impl Viewer {
    /// True while the picture is loading or drawing, so the program keeps redrawing.
    pub fn busy(&self) -> bool {
        self.loading.is_some() || self.rendering.is_some()
    }

    /// Shows another entry of the package (starts loading it unless it is already shown).
    pub fn show_entry(&mut self, ctx: &egui::Context, manual: &Arc<Manual>, entry: Option<usize>) {
        if self.entry == entry && (self.picture.is_some() || self.loading.is_some()) {
            return;
        }
        if self.entry == entry && !self.error.is_empty() {
            return;
        }
        let tool = self.tool;
        *self = Viewer { entry, tool, ..Default::default() };
        let Some(i) = entry else {
            self.error = "This figure's graphic is not in the package.".into();
            return;
        };
        let (tx, rx) = channel();
        let manual = manual.clone();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let result = media::load_entry(&manual.pkg, i).map(|p| {
                let words = p.words();
                (Arc::new(p), words, media::load_spots(&manual.pkg, i))
            });
            let _ = tx.send(result);
            ctx.request_repaint();
        });
        self.loading = Some(rx);
    }

    /// Zoom, shift and quarter turns, and where the drawing is on screen.
    #[cfg(test)]
    pub fn state(&self) -> ((f32, Vec2, u8), Rect) {
        ((self.zoom, self.pan, self.turns), self.shown_at)
    }

    /// Back to the fitted view.
    pub fn reset(&mut self) {
        self.zoom = 1.0;
        self.pan = Vec2::ZERO;
    }

    /// The drawing's keys: + and − zoom, 0 fits, R turns, the arrows move a
    /// zoomed drawing. Returns the sheet asked for with Page Up and Down,
    /// Home, End, or the left and right arrows on a fitted drawing.
    /// `pane` is `None` in a window of its own.
    pub fn keys(
        &mut self,
        ctx: &egui::Context,
        pane: Option<Pane>,
        sheet: usize,
        count: usize,
    ) -> usize {
        if pane.is_some_and(|p| !keys::is_active(ctx, p)) || ctx.text_edit_focused() {
            return sheet;
        }
        let (into, out, fit, turn) = ctx.input_mut(|i| {
            let mut p = |k: egui::Key| i.consume_key(egui::Modifiers::NONE, k);
            use egui::Key;
            (p(Key::Plus) | p(Key::Equals), p(Key::Minus), p(Key::Num0), p(Key::R))
        });
        if into {
            self.zoom_in();
        }
        if out {
            self.zoom_out();
        }
        if fit {
            self.reset();
        }
        if turn {
            self.rotate();
        }
        let m = pane.map_or_else(|| keys::moves_here(ctx), |p| keys::moves(ctx, p));
        let mut step = i64::from(m.pages);
        if self.zoom > MIN_ZOOM + 0.001 {
            self.pan -= vec2(m.right as f32, m.down as f32) * 60.0;
        } else {
            step += i64::from(m.right + m.down);
        }
        let last = count.saturating_sub(1);
        match m.end {
            -1 => 0,
            1 => last,
            _ => (sheet as i64 + step).clamp(0, last as i64) as usize,
        }
    }

    /// One press of a zoom button: ten presses from fitted to the largest.
    fn zoom_in(&mut self) {
        self.zoom_to((self.zoom * ZOOM_STEP).min(MAX_ZOOM));
    }

    /// One zoom step out, stopping at the smallest zoom.
    fn zoom_out(&mut self) {
        let new = self.zoom / ZOOM_STEP;
        self.zoom_to(if new < MIN_ZOOM + 0.01 { MIN_ZOOM } else { new });
    }

    /// Turns the picture a quarter turn clockwise and fits it again.
    fn rotate(&mut self) {
        self.turns = (self.turns + 1) % 4;
        self.reset();
    }

    /// The row of tool icons shown above a drawing. True when the person asked
    /// for the drawing in its own window.
    pub fn tools(&mut self, ui: &mut Ui, can_pop_out: bool) -> bool {
        let ink = theme::NIGHT;
        let size = vec2(34.0, 34.0);
        // Laid out right to left.
        let pop_out = can_pop_out
            && theme::icon_button(ui, Icon::Fit, size, ink, "Open in its own window").clicked();
        for (tool, icon, tip) in [
            (Tool::Pan, Icon::Pan, "Drag to move"),
            (Tool::Box, Icon::BoxZoom, "Drag a box to zoom"),
        ] {
            let r = theme::icon_button(ui, icon, size, ink, tip);
            if self.tool == tool {
                ui.painter().rect_filled(r.rect, 0, Color32::from_rgba_unmultiplied(0x0B, 0x3A, 0x8C, 70));
            }
            if r.clicked() {
                self.tool = tool;
            }
        }
        let out = ui.add_enabled_ui(self.zoom > MIN_ZOOM + 0.001, |ui| {
            theme::icon_button(ui, Icon::ZoomOut, size, ink, "Zoom out")
        });
        if out.inner.clicked() {
            self.zoom_out();
        }
        let zoom_in = ui.add_enabled_ui(self.zoom < MAX_ZOOM - 0.001, |ui| {
            theme::icon_button(ui, Icon::ZoomIn, size, ink, "Zoom in")
        });
        if zoom_in.inner.clicked() {
            self.zoom_in();
        }
        if theme::icon_button(ui, Icon::Rotate, size, ink, "Rotate").clicked() {
            self.rotate();
        }
        pop_out
    }

    /// Change the zoom about the middle of the view.
    fn zoom_to(&mut self, new: f32) {
        self.pan *= new / self.zoom;
        self.zoom = new;
        if new <= MIN_ZOOM + 0.001 {
            self.pan = Vec2::ZERO;
        }
    }

    /// Checks whether the background load has finished and takes the result.
    fn poll(&mut self, ctx: &egui::Context) {
        if let Some(rx) = &self.loading {
            if let Ok(result) = rx.try_recv() {
                self.loading = None;
                match result {
                    Ok((p, w, s)) => {
                        self.picture = Some(p);
                        self.words = w;
                        self.spots = s;
                    }
                    Err(e) => self.error = e,
                }
            }
        }
        if let Some(rx) = &self.rendering {
            match rx.try_recv() {
                Ok((img, width, turns)) => {
                    self.rendering = None;
                    let tex = ctx.load_texture("figure", img, TextureOptions::LINEAR);
                    self.texture = Some((tex, width, turns));
                }
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    self.rendering = None;
                    self.error = "Could not draw this graphic.".into();
                }
                Err(_) => {}
            }
        }
    }

    /// Draw into `rect`. `callouts` are the numbers the page knows about.
    pub fn ui(&mut self, ui: &mut Ui, rect: Rect, callouts: &[String]) -> Option<Hit> {
        #[cfg(test)]
        {
            self.shown_at = rect;
        }
        self.poll(ui.ctx());
        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, 0, Color32::WHITE);
        let note = |text: &str| {
            painter.text(
                rect.center(),
                egui::Align2::CENTER_CENTER,
                text,
                theme::ui_font(15.0),
                Color32::GRAY,
            );
        };
        if !self.error.is_empty() {
            note(&self.error);
            return None;
        }
        let Some(picture) = self.picture.clone() else {
            note("Loading drawing…");
            return None;
        };
        let (pw, ph) = picture.size();
        let (w, h) = if self.turns % 2 == 1 { (ph, pw) } else { (pw, ph) };
        let fit = ((rect.width() - 16.0) / w).min((rect.height() - 16.0) / h).max(0.001);
        // Small raster pictures are not blown up past their own size at first.
        let fit = if picture.is_vector() { fit } else { fit.min(1.5) };

        let response = ui.interact(rect, ui.scope_id().with("viewer"), Sense::CLICK | Sense::DRAG);
        // Two fingers on the drawing pinch it, even though neither is "hovering".
        let fingers = ui
            .input(|i| i.multi_touch())
            .filter(|t| rect.contains(t.start_pos))
            .map(|t| t.center_pos);
        if response.hovered() || fingers.is_some() {
            let (scroll, pinch) = ui.input(|i| (i.smooth_scroll_delta().y, i.zoom_delta()));
            let factor = pinch * (scroll * 0.004).exp();
            if (factor - 1.0).abs() > 0.001 {
                let at = fingers.or(response.hover_pos()).unwrap_or(rect.center()) - rect.center();
                let new = (self.zoom * factor).clamp(MIN_ZOOM, MAX_ZOOM);
                let k = new / self.zoom;
                self.pan = at - (at - self.pan) * k;
                self.zoom = new;
                if new <= 1.001 {
                    self.pan = Vec2::ZERO;
                }
                ui.input_mut(|i| i.smooth_scroll_delta = Vec2::ZERO);
            }
        }
        if response.double_clicked() {
            self.reset();
        }
        response.context_menu(|ui| {
            theme::compact_menu(ui);
            if ui.button("Reset").clicked() {
                self.turns = 0;
                self.reset();
                ui.close();
            }
            if ui.button("Zoom in").clicked() {
                self.zoom_in();
            }
            if ui.button("Zoom out").clicked() {
                self.zoom_out();
            }
            if ui.button("Rotate").clicked() {
                self.rotate();
            }
            ui.separator();
            for (tool, label) in [(Tool::Box, "Zoom mode"), (Tool::Pan, "Drag/Pan mode")] {
                // Touch has the one mode: drag to move, pinch to zoom.
                if !theme::touch() && ui.radio(self.tool == tool, label).clicked() {
                    self.tool = tool;
                    ui.close();
                }
            }
            if self.file_menu {
                ui.separator();
                for (wish, label) in [
                    (Wish::Window, "Open in a new pop-out window"),
                    (Wish::Properties, "Properties…"),
                ] {
                    if ui.button(label).clicked() {
                        self.wish = Some(wish);
                        ui.close();
                    }
                }
            }
        });
        let size = vec2(w, h) * fit * self.zoom;
        let areas = areas(&self.spots, &self.words, callouts, self.chosen.as_deref());
        // Something newly asked for is brought into view if it is off screen.
        if self.chosen != self.shown_chosen {
            if let Some(a) = areas.iter().find(|a| a.is(self.chosen.as_deref())) {
                let b = a.spot.bounds();
                let middle = [(b[0] + b[2]) / 2.0, (b[1] + b[3]) / 2.0];
                let at = on_screen(middle, Rect::from_center_size(rect.center() + self.pan, size), self.turns);
                if !rect.shrink(30.0).contains(at) {
                    self.pan -= at - rect.center();
                }
                self.shown_chosen = self.chosen.clone();
            }
        }
        let image_rect = Rect::from_center_size(rect.center() + self.pan, size);

        // Draw the picture at the resolution it is shown.
        let ppp = ui.ctx().pixels_per_point();
        let mut want = within(ui.ctx(), pw * fit * self.zoom * ppp, pw, ph);
        if !picture.is_vector() {
            want = want.min(pw);
        }
        let want = (want.max(32.0)) as u32;
        let stale = match &self.texture {
            Some((_, have, turns)) => {
                *turns != self.turns || (*have as f32 / want as f32 - 1.0).abs() > 0.15
            }
            None => true,
        };
        if stale && self.rendering.is_none() {
            let (tx, rx) = channel();
            let p = picture.clone();
            let turns = self.turns;
            let ctx = ui.ctx().clone();
            std::thread::spawn(move || {
                if let Some(img) = p.render(want, turns) {
                    let _ = tx.send((color_image(&img), want, turns));
                }
                ctx.request_repaint();
            });
            self.rendering = Some(rx);
        }
        if let Some((tex, _, turns)) = &self.texture {
            if *turns == self.turns {
                painter.image(
                    tex.id(),
                    image_rect,
                    Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
                    Color32::WHITE,
                );
            }
        } else {
            note("Drawing…");
        }

        // Each clickable place can be reached with Tab and pressed with Enter.
        let mut focused = None;
        let mut pressed = None;
        for (i, a) in areas.iter().enumerate() {
            let mut around = Rect::NOTHING;
            for &p in &a.spot.points {
                around.extend_with(on_screen(p, image_rect, self.turns));
            }
            let shown = around.intersect(rect);
            if !shown.is_positive() {
                continue;
            }
            let id = ui.scope_id().with(("place", i));
            let r = ui.interact(shown, id, Sense::focusable_noninteractive());
            if r.has_focus() {
                focused = Some(i);
                if ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                    pressed = Some((i, shown.center()));
                }
            }
        }
        let pointed = response
            .hover_pos()
            .and_then(|p| under(&areas, image_rect, self.turns, p));
        let hovered = pointed.or(focused);
        paint_areas(&painter, image_rect, self.turns, &areas, self.chosen.as_deref(), hovered);
        #[cfg(test)]
        {
            self.placed = areas
                .iter()
                .map(|a| {
                    let corners = a.spot.points.iter().map(|&p| on_screen(p, image_rect, self.turns));
                    let mut around = Rect::NOTHING;
                    corners.for_each(|c| around.extend_with(c));
                    (around, a.hit())
                })
                .collect();
        }
        let mut clicked = None;
        if let Some(at) = response.interact_pointer_pos().filter(|_| response.clicked()) {
            if let Some(i) = under(&areas, image_rect, self.turns, at) {
                clicked = areas[i].hit();
                if clicked.is_none() {
                    self.menu = Some(Menu::new(at, areas[i].links()));
                }
            }
        }
        if let Some((i, at)) = pressed {
            clicked = areas[i].hit();
            if clicked.is_none() {
                self.menu = Some(Menu::new(at, areas[i].links()));
                keys::menu_opened(ui.ctx());
            }
        }
        let clicked = clicked.or_else(|| choose(ui.ctx(), &mut self.menu));

        // On a touch screen a drawing is only ever moved by dragging and zoomed by pinching.
        let tool = if theme::touch() { Tool::Pan } else { self.tool };
        match tool {
            Tool::Pan => {
                if response.hovered() {
                    ui.ctx().set_cursor_icon(CursorIcon::Grab);
                }
                if response.dragged() {
                    self.pan += response.drag_delta();
                }
            }
            Tool::Box => {
                if response.hovered() {
                    ui.ctx().set_cursor_icon(CursorIcon::Crosshair);
                }
                if response.drag_started() {
                    self.drag_from = response.interact_pointer_pos();
                }
                if let (Some(a), Some(b)) = (self.drag_from, response.interact_pointer_pos()) {
                    let sel = Rect::from_two_pos(a, b);
                    painter.rect(
                        sel,
                        0,
                        Color32::from_rgba_unmultiplied(0x0B, 0x3A, 0x8C, 40),
                        Stroke::new(1.0, theme::BLUE),
                        StrokeKind::Inside,
                    );
                    if response.drag_stopped() {
                        self.drag_from = None;
                        if sel.width() > MIN_BOX && sel.height() > MIN_BOX {
                            let k = (rect.width() / sel.width()).min(rect.height() / sel.height());
                            let new = (self.zoom * k).clamp(MIN_ZOOM, MAX_ZOOM);
                            let k = new / self.zoom;
                            self.pan = (self.pan - (sel.center() - rect.center())) * k;
                            self.zoom = new;
                        }
                    }
                }
            }
        }
        // A place to click shows as one, whichever tool is chosen.
        if pointed.is_some() {
            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        }
        clicked
    }
}

// ---- a drawing in its own window --------------------------------------------

/// The page a drawing was taken out of, so its callouts still work.
#[derive(Debug, Clone)]
pub struct PopFrom {
    pub doc: String,
    pub figure: String,
    pub callouts: Vec<String>,
    /// The package entry of each sheet of the figure.
    pub sheets: Vec<Option<usize>>,
    /// The manual's own number for each sheet (empty where it gives none).
    pub labels: Vec<String>,
    /// How many sheets the manual says there are (empty where it does not say).
    pub total: String,
}

/// "‹ Sheet 17 of 30 ›", laid out from the right. True once another is chosen.
/// Sheets read by the manual's own numbers, not by their place in the list.
pub fn sheet_control(
    ui: &mut Ui,
    sheet: &mut usize,
    count: usize,
    labels: &[String],
    total: &str,
) -> bool {
    if count < 2 {
        return false;
    }
    let before = *sheet;
    ui.add_space(8.0);
    let next = ui.small_button(egui::RichText::new("›").size(20.0));
    theme::named(&next, egui::accesskit::Role::Button, "Next sheet");
    if next.on_hover_text("Next sheet").clicked() {
        *sheet = (*sheet + 1) % count;
    }
    ui.label(format!("Sheet {}", crate::doc::sheet_of_total(labels, total, count, *sheet)));
    let previous = ui.small_button(egui::RichText::new("‹").size(20.0));
    theme::named(&previous, egui::accesskit::Role::Button, "Previous sheet");
    if previous.on_hover_text("Previous sheet").clicked() {
        *sheet = (*sheet + count - 1) % count;
    }
    before != *sheet
}

/// The size for a drawing's window, in the room there is, so that the window's
/// edge is close around the picture: its own size scaled to fit, with the room
/// the title bar and the tool bar take.
fn fit_window(natural: (Vec2, bool), room: Rect) -> Vec2 {
    let (size, vector) = natural;
    // What the window adds around the picture: its frame and title, our tool bar and margin.
    let (extra_w, extra_h) = (12.0 + 16.0, 32.0 + 40.0 + 16.0);
    let most = (room.size() - vec2(extra_w, extra_h)).max(vec2(60.0, 60.0));
    let mut scale = (most.x / size.x.max(1.0)).min(most.y / size.y.max(1.0));
    if !vector {
        scale = scale.min(1.5);
    }
    let want = size * scale + vec2(extra_w - 12.0, extra_h - 32.0);
    want.max(vec2(440.0, 260.0)).min(room.size())
}

/// A drawing taken out of the page into a window of its own.
pub struct Popout {
    number: u64,
    manual: PathBuf,
    entry: usize,
    title: String,
    from: Option<PopFrom>,
    /// Which sheet of the figure is on screen.
    sheet: usize,
    chosen: Option<String>,
    viewer: Viewer,
}

/// Room kept free around a drawing's window where it is drawn inside the app's own,
/// so that its edges and corners can be reached with a finger.
const POPOUT_EDGE: f32 = 20.0;

/// Whether a drawing's window is drawn inside the app's own window (Android has no
/// second window to open) rather than as a window of the system.
fn popouts_are_inside(ctx: &egui::Context) -> bool {
    cfg!(any(target_os = "android", test)) || ctx.embed_viewports()
}

impl Popout {
    /// The id of the window the drawing is shown in, inside the app, once it is sized to the drawing.
    #[cfg(test)]
    pub fn window_id(&self) -> egui::Id {
        egui::Id::unique(("figure-window", self.number, 1u8))
    }

    /// Opens a window for a picture, remembering the page it came from so sheets can be turned.
    pub fn new(
        number: u64,
        manual: PathBuf,
        entry: usize,
        title: String,
        from: Option<PopFrom>,
    ) -> Popout {
        let sheet = from
            .as_ref()
            .and_then(|f| f.sheets.iter().position(|s| *s == Some(entry)))
            .unwrap_or(0);
        Popout { number, manual, entry, title, from, sheet, chosen: None, viewer: Viewer::default() }
    }

    /// Draw the window. False once it has been closed.
    pub fn show(
        &mut self,
        ctx: &egui::Context,
        manuals: &HashMap<PathBuf, Arc<Manual>>,
        actions: &mut Vec<Action>,
    ) -> bool {
        let Some(manual) = manuals.get(&self.manual) else { return false };
        let id = egui::ViewportId::from_hash_of(("figure", self.number));
        let builder = egui::ViewportBuilder::default()
            .with_title(format!("{} - NexTM", self.title))
            .with_icon(super::window_icon())
            .with_inner_size([900.0, 700.0])
            .with_min_inner_size([460.0, 260.0]);
        let mut open = true;
        let mut hit = None;
        let inside = popouts_are_inside(ctx);
        // Inside the app the window is sized to the drawing, once it is known.
        let fit = if inside {
            self.viewer.show_entry(ctx, manual, Some(self.entry));
            self.viewer.natural_size().map(|n| fit_window(n, ctx.content_rect().shrink(POPOUT_EDGE)))
        } else {
            None
        };
        let mut body = |ui: &mut egui::Ui, class: egui::ViewportClass| {
            if ui.input(|i| i.viewport().close_requested()) {
                open = false;
            }
            self.viewer.show_entry(ui.ctx(), manual, Some(self.entry));
            // A window of its own takes the keys while it is in front.
            if class != egui::ViewportClass::EmbeddedWindow {
                let close = ui.input_mut(|i| {
                    i.consume_key(egui::Modifiers::COMMAND, egui::Key::W)
                        || i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)
                        || i.consume_key(egui::Modifiers::NONE, egui::Key::BrowserBack)
                });
                if close {
                    open = false;
                }
                let count = self.from.as_ref().map_or(1, |f| f.sheets.len());
                let sheet = self.viewer.keys(ui.ctx(), None, self.sheet, count);
                let to = self.from.as_ref().and_then(|f| f.sheets.get(sheet).copied().flatten());
                if let (true, Some(entry)) = (sheet != self.sheet, to) {
                    self.sheet = sheet;
                    self.entry = entry;
                    self.chosen = None;
                    ui.ctx().request_repaint();
                }
            }
            let embedded = class == egui::ViewportClass::EmbeddedWindow;
            // Where it is only a panel over the page, Esc or Back puts it away.
            if embedded && ui.memory(|m| m.focused().is_none()) {
                let away = ui.input_mut(|i| {
                    i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)
                        || i.consume_key(egui::Modifiers::NONE, egui::Key::BrowserBack)
                });
                if away {
                    open = false;
                }
            }
            if embedded {
                // Phones have no second window: this one sits over the page.
                // The window follows what its contents take up, so they take all there is.
                ui.set_min_size(ui.max_rect().size().max(vec2(440.0, 260.0)));
            }
            let full = ui.max_rect();
            let bar = Rect::from_min_size(full.min, vec2(full.width(), 40.0));
            ui.painter().rect_filled(bar, 0, theme::MIST);
            let mut title_right = bar.max.x;
            ui.scope_builder(egui::UiBuilder::new().max_rect(bar.shrink2(vec2(4.0, 3.0))), |ui| {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if embedded && ui.button("Close").clicked() {
                        open = false;
                    }
                    self.viewer.tools(ui, false);
                    if let Some(from) = &self.from {
                        if sheet_control(
                            ui,
                            &mut self.sheet,
                            from.sheets.len(),
                            &from.labels,
                            &from.total,
                        ) {
                            if let Some(entry) = from.sheets[self.sheet] {
                                self.entry = entry;
                                self.chosen = None;
                                ui.ctx().request_repaint();
                            }
                        }
                    }
                    title_right = ui.min_rect().min.x;
                });
            });
            theme::elided(
                ui.painter(),
                pos2(bar.min.x + 12.0, bar.center().y),
                &self.title,
                theme::ui_font(15.0),
                Color32::BLACK,
                title_right - bar.min.x - 20.0,
            );
            self.viewer.chosen = self.chosen.clone();
            let callouts = self.from.as_ref().map_or(&[][..], |f| &f.callouts);
            hit = self.viewer.ui(ui, Rect::from_min_max(bar.left_bottom(), full.max), callouts);
        };
        if inside {
            let room = ctx.content_rect().shrink(POPOUT_EDGE);
            // The edges and corners that resize it are wide enough for a finger.
            if ctx.global_style().interaction.resize_grab_radius_corner < 20.0 {
                ctx.all_styles_mut(|s| {
                    s.interaction.resize_grab_radius_corner = 24.0;
                    s.interaction.resize_grab_radius_side = 14.0;
                });
            }
            // The window is made again, at the drawing's size, when the drawing is known.
            let stage = u8::from(fit.is_some());
            let size = fit.unwrap_or(vec2(460.0, 320.0).min(room.size()));
            egui::Window::new(format!("{} - NexTM", self.title))
                .id(egui::Id::unique(("figure-window", self.number, stage)))
                .collapsible(false)
                .resizable(true)
                .constrain_to(room)
                .min_size(vec2(440.0, 260.0).min(room.size()))
                .max_size(room.size())
                .default_size(size)
                .default_pos(room.center() - size / 2.0)
                .show(ctx, |ui| body(ui, egui::ViewportClass::EmbeddedWindow));
        } else {
            ctx.show_viewport_immediate(id, builder, body);
        }
        match hit {
            // Another drawing takes this window; anything else goes to the
            // main one.
            Some(Hit::Link(href)) => match manual.drawing_link(self.entry, &href) {
                Some(Target::Drawing(entry, spot)) => {
                    if entry != self.entry {
                        self.entry = entry;
                        let sheet = self
                            .from
                            .as_ref()
                            .and_then(|f| f.sheets.iter().position(|s| *s == Some(entry)));
                        match sheet {
                            Some(sheet) => self.sheet = sheet,
                            None => {
                                self.from = None;
                                let path = &manual.pkg.entries[entry].path;
                                self.title = crate::package::file_name(path).to_string();
                            }
                        }
                    }
                    self.chosen = spot;
                    ctx.request_repaint();
                }
                Some(target) => {
                    actions.push(super::drawing_action(manual, &self.manual, target));
                    ctx.send_viewport_cmd_to(egui::ViewportId::ROOT, egui::ViewportCommand::Focus);
                }
                None => actions.push(Action::Message(super::MISSING_LINK.into())),
            },
            Some(Hit::Callout(label)) => {
                self.chosen = Some(label.clone());
                if let Some(from) = &self.from {
                    let place = Place::Page { manual: self.manual.clone(), doc: from.doc.clone() };
                    let jump = Jump::Callout { figure: from.figure.clone(), label };
                    actions.push(Action::Go(place, jump));
                    ctx.send_viewport_cmd_to(egui::ViewportId::ROOT, egui::ViewportCommand::Focus);
                }
            }
            None => {}
        }
        open
    }
}

// ---- PDF -------------------------------------------------------------------

/// Hand a file in the package to the program the system opens it with.
pub fn open_outside(manual: &Manual, entry: usize) -> Result<(), String> {
    let bytes = manual.pkg.read(entry).map_err(|e| e.to_string())?;
    let name = crate::package::file_name(&manual.pkg.entries[entry].path);
    let file = crate::export::hand_over(name, &bytes).map_err(|e| e.to_string())?;
    crate::export::carry_mark(&manual.pkg.file, &file);
    // Android cannot open one app's file in another: leave a copy where the person's
    // own apps can reach it and say where.
    if cfg!(target_os = "android") {
        let saved = crate::export::share_copy(&file)?;
        return Err(format!("A copy was saved as {}. Open it from your Files app.", saved.display()));
    }
    open::that_detached(file).map_err(|e| e.to_string())
}

/// A PDF in a pane: opened in the background, then drawn page by page.
pub struct PdfView {
    manual: Arc<Manual>,
    entry: usize,
    /// What went wrong the last time the file was handed over.
    note: String,
    loading: Option<Receiver<Result<Arc<Pdf>, String>>>,
    pdf: Option<Arc<Pdf>>,
    error: String,
    pages: HashMap<usize, (TextureHandle, u32)>,
    rendering: Option<(usize, Receiver<(ColorImage, u32)>)>,
    zoom: f32,
}

impl PdfView {
    /// Starts opening a PDF.
    pub fn open(ctx: &egui::Context, manual: &Arc<Manual>, entry: usize) -> PdfView {
        let (tx, rx) = channel();
        let kept = manual.clone();
        let manual = manual.clone();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let r = manual
                .pkg
                .read(entry)
                .map_err(|e| e.to_string())
                .and_then(Pdf::open)
                .map(Arc::new);
            let _ = tx.send(r);
            ctx.request_repaint();
        });
        PdfView {
            manual: kept,
            entry,
            note: String::new(),
            loading: Some(rx),
            pdf: None,
            error: String::new(),
            pages: HashMap::new(),
            rendering: None,
            zoom: 1.0,
        }
    }

    /// True while it is opening or drawing.
    pub fn busy(&self) -> bool {
        self.loading.is_some() || self.rendering.is_some()
    }

    /// Draws the PDF with its tools and scrolling.
    pub fn ui(&mut self, ui: &mut Ui, pane: Pane) {
        if let Some(rx) = &self.loading {
            if let Ok(r) = rx.try_recv() {
                self.loading = None;
                match r {
                    Ok(p) => self.pdf = Some(p),
                    Err(e) => self.error = e,
                }
            }
        }
        if let Some((page, rx)) = &self.rendering {
            match rx.try_recv() {
                Ok((img, width)) => {
                    let tex = ui.ctx().load_texture("pdf", img, TextureOptions::LINEAR);
                    self.pages.insert(*page, (tex, width));
                    self.rendering = None;
                }
                Err(std::sync::mpsc::TryRecvError::Disconnected) => self.rendering = None,
                Err(_) => {}
            }
        }
        let Some(pdf) = self.pdf.clone() else {
            ui.centered_and_justified(|ui| {
                ui.label(if self.error.is_empty() { "Opening PDF…" } else { &self.error });
            });
            return;
        };
        if keys::is_active(ui.ctx(), pane) {
            let (into, out, fit) = ui.input_mut(|i| {
                let mut p = |k: egui::Key| i.consume_key(egui::Modifiers::NONE, k);
                use egui::Key;
                (p(Key::Plus) | p(Key::Equals), p(Key::Minus), p(Key::Num0))
            });
            if into {
                self.zoom = (self.zoom * 1.25).min(4.0);
            }
            if out {
                self.zoom = (self.zoom / 1.25).max(0.4);
            }
            if fit {
                self.zoom = 1.0;
            }
        }
        ui.horizontal_wrapped(|ui| {
            ui.add_space(8.0);
            ui.label(format!("{} page(s)", pdf.pages.len()));
            if ui.button("Zoom out").clicked() {
                self.zoom = (self.zoom / 1.25).max(0.4);
            }
            if ui.button("Zoom in").clicked() {
                self.zoom = (self.zoom * 1.25).min(4.0);
            }
            if ui
                .button("Open in external viewer")
                .on_hover_text("Open a copy of this file in your PDF reader")
                .clicked()
            {
                self.note = open_outside(&self.manual, self.entry).err().unwrap_or_default();
            }
        });
        if !self.note.is_empty() {
            ui.colored_label(theme::SIGNAL, format!("It could not be opened: {}", self.note));
        }
        egui::ScrollArea::both().auto_shrink(false).show_viewport(ui, |ui, view| {
            let base = (ui.available_width() - 24.0).clamp(300.0, 900.0) * self.zoom;
            let mut y = 0.0;
            let mut wanted = None;
            let origin = ui.cursor().min;
            let width = base.max(view.width());
            for (i, (w, h)) in pdf.pages.iter().enumerate() {
                let size = vec2(base, base * h / w.max(1.0));
                let top = y;
                y += size.y + 12.0;
                if y < view.min.y - 200.0 || top > view.max.y + 200.0 {
                    continue;
                }
                let r = Rect::from_min_size(origin + vec2((width - base) / 2.0, top), size);
                ui.painter().rect_filled(r, 0, Color32::WHITE);
                ui.painter().rect_stroke(r, 0, Stroke::new(1.0, Color32::GRAY), StrokeKind::Outside);
                let px = (base * ui.ctx().pixels_per_point()).min(2400.0);
                let px = within(ui.ctx(), px, *w, *h) as u32;
                match self.pages.get(&i) {
                    Some((tex, have)) => {
                        ui.painter().image(
                            tex.id(),
                            r,
                            Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
                            Color32::WHITE,
                        );
                        if (*have as f32 / px as f32 - 1.0).abs() > 0.2 {
                            wanted.get_or_insert((i, px, *w));
                        }
                    }
                    None => {
                        wanted.get_or_insert((i, px, *w));
                    }
                }
            }
            ui.allocate_space(vec2(width, y));
            if self.pages.len() > 24 {
                self.pages.clear();
            }
            if let (Some((i, px, w)), None) = (wanted, &self.rendering) {
                let (tx, rx) = channel();
                let pdf = pdf.clone();
                let ctx = ui.ctx().clone();
                std::thread::spawn(move || {
                    if let Some(img) = pdf.render(i, px as f32 / w.max(1.0)) {
                        let _ = tx.send((color_image(&img), px));
                    }
                    ctx.request_repaint();
                });
                self.rendering = Some((i, rx));
            }
            keys::scroll(ui, pane);
        });
    }
}

// ---- video ------------------------------------------------------------------

/// A video in a pane: opened in the background, then played with its controls.
pub struct VideoView {
    loading: Option<Receiver<Result<Player, String>>>,
    player: Option<Player>,
    error: String,
    texture: Option<TextureHandle>,
    entry: usize,
    manual: Arc<Manual>,
}

impl VideoView {
    /// Starts opening a video.
    pub fn open(ctx: &egui::Context, manual: &Arc<Manual>, entry: usize) -> VideoView {
        let (tx, rx) = channel();
        let m = manual.clone();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let r = m.pkg.read(entry).map_err(|e| e.to_string()).and_then(Player::open);
            let _ = tx.send(r);
            ctx.request_repaint();
        });
        VideoView {
            loading: Some(rx),
            player: None,
            error: String::new(),
            texture: None,
            entry,
            manual: manual.clone(),
        }
    }

    /// True while it is opening.
    pub fn busy(&self) -> bool {
        self.loading.is_some()
    }

    /// Hand the video to the system's player (which also plays its sound).
    fn open_outside(&self) -> Result<(), String> {
        open_outside(&self.manual, self.entry)
    }

    /// Draws the video and its controls.
    pub fn ui(&mut self, ui: &mut Ui) {
        if let Some(rx) = &self.loading {
            if let Ok(r) = rx.try_recv() {
                self.loading = None;
                match r {
                    Ok(p) => self.player = Some(p),
                    Err(e) => self.error = e,
                }
            }
        }
        let full = ui.available_rect_before_wrap();
        ui.painter().rect_filled(full, 0, Color32::from_rgb(18, 18, 18));
        let bar = Rect::from_min_max(pos2(full.min.x, full.max.y - 52.0), full.max);
        let screen = Rect::from_min_max(full.min, pos2(full.max.x, bar.min.y)).shrink(12.0);
        let mut outside = false;
        if let Some(player) = &mut self.player {
            // Space plays and pauses, the arrows skip five seconds.
            if keys::is_active(ui.ctx(), Pane::Text) {
                let idle = ui.memory(|m| m.focused().is_none());
                if idle && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Space)) {
                    player.toggle();
                }
                let m = keys::moves(ui.ctx(), Pane::Text);
                if m.right != 0 {
                    player.seek(player.position() + 5.0 * f64::from(m.right));
                }
                if m.end != 0 {
                    player.seek(if m.end < 0 { 0.0 } else { player.duration });
                }
            }
            if let Some(p) = player.due() {
                let img = ColorImage::from_rgb([p.width, p.height], &p.rgb);
                match &mut self.texture {
                    Some(t) => t.set(img, TextureOptions::LINEAR),
                    None => {
                        self.texture =
                            Some(ui.ctx().load_texture("video", img, TextureOptions::LINEAR))
                    }
                }
            }
            if let Some(t) = &self.texture {
                let s = t.resolution_vec2();
                let k = (screen.width() / s.x).min(screen.height() / s.y).min(2.0);
                let r = Rect::from_center_size(screen.center(), s * k);
                ui.painter().image(
                    t.id(),
                    r,
                    Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
                    Color32::WHITE,
                );
                if ui.interact(r, ui.scope_id().with("screen"), Sense::click()).clicked() {
                    player.toggle();
                }
            }
            ui.scope_builder(egui::UiBuilder::new().max_rect(bar.shrink(8.0)), |ui| {
                ui.horizontal_centered(|ui| {
                    let icon = if player.playing { Icon::Pause } else { Icon::Play };
                    if theme::icon_button(ui, icon, vec2(36.0, 32.0), Color32::WHITE, "Play or pause")
                        .clicked()
                    {
                        player.toggle();
                    }
                    let fmt = |t: f64| format!("{}:{:02}", t as u64 / 60, t as u64 % 60);
                    let mut pos = player.position();
                    ui.colored_label(
                        Color32::WHITE,
                        format!("{} / {}", fmt(pos), fmt(player.duration)),
                    );
                    ui.spacing_mut().slider_width = (ui.available_width() - 260.0).max(120.0);
                    let slider = ui.add(
                        egui::Slider::new(&mut pos, 0.0..=player.duration).show_value(false),
                    );
                    if slider.drag_stopped() || (slider.changed() && !slider.dragged()) {
                        player.seek(pos);
                    }
                    outside = ui.button("Play with sound (system player)").clicked();
                });
            });
            if player.playing {
                ui.ctx().request_repaint_after(std::time::Duration::from_millis(15));
            } else if self.texture.is_none() {
                ui.ctx().request_repaint_after(std::time::Duration::from_millis(60));
            }
        } else {
            let text = if self.error.is_empty() { "Loading video…" } else { &self.error };
            ui.painter().text(
                screen.center(),
                egui::Align2::CENTER_CENTER,
                text,
                theme::ui_font(16.0),
                Color32::WHITE,
            );
            if !self.error.is_empty() {
                ui.scope_builder(egui::UiBuilder::new().max_rect(bar.shrink(8.0)), |ui| {
                    outside = ui.button("Open in system player").clicked();
                });
            }
        }
        if outside {
            if let Some(p) = &mut self.player {
                if p.playing {
                    p.toggle();
                }
            }
            if let Err(e) = self.open_outside() {
                self.error = e;
            }
        }
        ui.allocate_rect(full, Sense::hover());
    }
}
