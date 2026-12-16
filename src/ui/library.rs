//! The "Select a dataset" screen and the list of files inside a package.

use std::path::{Path, PathBuf};

use eframe::egui::{
    self, pos2, vec2, Align2, Color32, FontId, Rect, Sense, Stroke, StrokeKind, TextureHandle,
    TextureOptions, Ui, UiBuilder,
};

use crate::manual::Manual;
use crate::package;
use crate::store::LibraryItem;

use super::keys::{self, Pane};
use super::theme::{self, Icon};
use super::{dialogs, Action, App, Jump, Place};

const INK: Color32 = Color32::from_rgb(25, 25, 25);
const LINE: Color32 = theme::SILVER;
/// A manual under the pointer.
const HOVERED: Color32 = Color32::from_rgb(0xE2, 0xE8, 0xF5);

/// The cover picture of a library entry, loaded once and kept as a texture.
pub(super) fn thumbnail(
    app: &mut App,
    ctx: &egui::Context,
    item: &LibraryItem,
) -> Option<TextureHandle> {
    let file = item.image.clone()?;
    app.thumbs
        .entry(file.clone())
        .or_insert_with(|| {
            let img = image::open(&file).ok()?.thumbnail(320, 240).to_rgba8();
            let size = [img.width() as usize, img.height() as usize];
            let color = egui::ColorImage::from_rgba_unmultiplied(size, img.as_raw());
            Some(ctx.load_texture("thumb", color, TextureOptions::LINEAR))
        })
        .clone()
}

/// A manual's picture, or a plain placeholder when it has none.
pub(super) fn picture(ui: &Ui, rect: Rect, tex: Option<&TextureHandle>) {
    match tex {
        Some(t) => {
            let s = t.resolution_vec2();
            let k = (rect.width() / s.x).min(rect.height() / s.y);
            ui.painter().image(
                t.id(),
                Rect::from_center_size(rect.center(), s * k),
                Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
                Color32::WHITE,
            );
        }
        None => {
            theme::gradient(
                ui.painter(),
                rect,
                theme::SERVICE,
                theme::NIGHT,
            );
            ui.painter().text(
                rect.center(),
                Align2::CENTER_CENTER,
                "TM",
                theme::ui_bold(24.0),
                Color32::WHITE,
            );
        }
    }
}

/// Wrapped text, vertically centred in a table cell.
fn cell(ui: &Ui, rect: Rect, text: &str, font: FontId) {
    let mut job = egui::text::LayoutJob::simple(
        text.to_string(),
        font,
        INK,
        (rect.width() - 14.0).max(20.0),
    );
    job.wrap.max_rows = 5;
    let g = ui.painter().layout_job(job);
    ui.painter_at(rect)
        .galley(pos2(rect.min.x + 7.0, rect.center().y - g.size().y / 2.0), g, INK);
}

/// Draws the favourite star for a library row.
fn star(ui: &Ui, center: egui::Pos2, on: bool) {
    let gold = Color32::from_rgb(245, 200, 30);
    let color = if on { gold } else { Color32::from_gray(200) };
    draw_star(ui, center, 12.0, color, on);
}

/// Draws a five-pointed star, filled when `on`.
fn draw_star(ui: &Ui, center: egui::Pos2, size: f32, color: Color32, on: bool) {
    let points: Vec<egui::Pos2> = (0..10)
        .map(|i| {
            let a = -std::f32::consts::FRAC_PI_2 + i as f32 * std::f32::consts::PI / 5.0;
            let r = if i % 2 == 0 { size } else { size * 0.42 };
            center + vec2(a.cos(), a.sin()) * r
        })
        .collect();
    if on {
        // A star is not convex: draw its centre and five points.
        let inner: Vec<egui::Pos2> = points.iter().skip(1).step_by(2).copied().collect();
        ui.painter()
            .add(egui::Shape::convex_polygon(inner, color, Stroke::NONE));
        for i in (0..10).step_by(2) {
            ui.painter().add(egui::Shape::convex_polygon(
                vec![points[(i + 9) % 10], points[i], points[(i + 1) % 10]],
                color,
                Stroke::NONE,
            ));
        }
    }
    ui.painter()
        .add(egui::Shape::closed_line(points, Stroke::new(1.3, color)));
}

/// What the person chose in the library list.
pub(super) enum Pick {
    Open(PathBuf),
    NewTab(PathBuf),
    Favorite(PathBuf),
    Remove(PathBuf),
}

/// Draws the library: the list or tile view of manuals, and the add and drop prompt.
pub fn show(app: &mut App, ui: &mut Ui) {
    let full = ui.max_rect();
    let ctx = ui.ctx().clone();
    keys::pane(&ctx, Pane::Text, full);
    let head = Rect::from_min_size(full.min, vec2(full.width(), 49.0));
    theme::gradient(ui.painter(), head, theme::BAND_TOP, theme::BAND_BOTTOM);
    ui.painter().text(
        pos2(head.min.x + 18.0, head.center().y),
        Align2::LEFT_CENTER,
        "Select a dataset",
        theme::ui_font(23.0),
        Color32::WHITE,
    );
    for (i, (icon, grid, tip)) in [(Icon::List, false, "List"), (Icon::Grid, true, "Tiles")]
        .into_iter()
        .enumerate()
    {
        let r = Rect::from_min_size(
            pos2(head.max.x - 46.0 - 44.0 * i as f32, head.min.y + 5.0),
            vec2(40.0, 39.0),
        );
        if app.store.grid_view == grid {
            ui.painter().rect_filled(r, 2, Color32::from_black_alpha(50));
        }
        let clicked = ui
            .scope_builder(UiBuilder::new().max_rect(r), |ui| {
                theme::icon_button(ui, icon, r.size(), theme::TEXT_LIGHT, tip)
            })
            .inner
            .clicked();
        if clicked {
            app.store.grid_view = grid;
            app.dirty = true;
        }
    }

    let bar = Rect::from_min_size(head.left_bottom(), vec2(full.width(), 36.0));
    ui.painter().rect_filled(bar, 0, theme::MIST);
    ui.scope_builder(UiBuilder::new().max_rect(bar.shrink2(vec2(10.0, 3.0))), |ui| {
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui.button("Add a manual…").clicked() {
                dialogs::pick_manual(app, &ctx);
            }
            ui.label("or drop .iads files onto this window");
        });
    });

    let body = Rect::from_min_max(pos2(full.min.x, bar.max.y), full.max);
    theme::gradient(
        ui.painter(),
        Rect::from_min_max(pos2(body.min.x, body.center().y), body.max),
        Color32::WHITE,
        theme::MIST,
    );
    let mut items = app.store.library.clone();
    // Favorites first, then by manual ID.
    items.sort_by_cached_key(|m| (!m.favorite, m.id.to_lowercase()));
    let mut pick = None;

    ui.scope_builder(UiBuilder::new().max_rect(body), |ui| {
        ui.set_clip_rect(body);
        let as_table = !app.store.grid_view && body.width() >= 900.0;
        if items.is_empty() {
            // The table headings are there before any manual is.
            if as_table {
                column_headings(ui);
            }
            ui.vertical_centered(|ui| {
                ui.add_space(90.0);
                ui.label(egui::RichText::new("No manuals yet").size(24.0).color(INK));
                ui.add_space(8.0);
                ui.label("Add a .iads technical manual to start reading and searching.");
                ui.add_space(16.0);
                if ui.add(egui::Button::new("Add a manual…").min_size(vec2(180.0, 40.0))).clicked() {
                    dialogs::pick_manual(app, &ctx);
                }
            });
            return;
        }
        if as_table {
            table(app, ui, &items, &mut pick);
        } else {
            tiles(app, ui, &items, &mut pick);
        }
    });

    if let Some(pick) = pick {
        apply_pick(app, &ctx, pick);
    }
}

/// Does what was chosen in the library: open, open in a new tab, favourite or remove.
pub(super) fn apply_pick(app: &mut App, ctx: &egui::Context, pick: Pick) {
    match pick {
        Pick::Open(p) => app.open_manual(ctx, &p),
        Pick::NewTab(p) => {
            app.new_tab(ctx, Place::Page { manual: p, doc: String::new() }, Jump::Top)
        }
        Pick::Favorite(p) => {
            if let Some(m) = app.store.library.iter_mut().find(|m| m.path == p) {
                m.favorite = !m.favorite;
                app.dirty = true;
            }
        }
        // Only the list entry is removed; the file itself is left alone.
        Pick::Remove(p) => app.dialog = Some(super::Dialog::RemoveManual(p)),
    }
}

/// The right-click menu of a library row (open, open in a new tab, favourite, remove, properties).
pub(super) fn row_menu(resp: &egui::Response, path: &Path, pick: &mut Option<Pick>) {
    resp.context_menu(|ui| {
        theme::compact_menu(ui);
        if ui.button("Open").clicked() {
            *pick = Some(Pick::Open(path.to_path_buf()));
            ui.close();
        }
        if ui.button("Open in a new tab").clicked() {
            *pick = Some(Pick::NewTab(path.to_path_buf()));
            ui.close();
        }
        if ui.button("Remove from this list").clicked() {
            *pick = Some(Pick::Remove(path.to_path_buf()));
            ui.close();
        }
    });
}

/// The widths of the library columns for a window width; the three text columns share what is left.
fn column_widths(width: f32) -> [f32; 8] {
    let flex = ((width - 44.0 - 125.0 - 178.0 - 76.0 - 49.0) / 3.0).max(120.0);
    [44.0, 125.0, flex, flex, flex, 178.0, 76.0, 49.0]
}

/// Draws the column headings of the list view.
fn column_headings(ui: &mut Ui) {
    let width = ui.max_rect().width();
    let widths = column_widths(width);
    let titles = ["", "", "Weapon System", "ID", "Description", "Publication Date", "Revision", ""];

    let (head, _) = ui.allocate_exact_size(vec2(width, 31.0), Sense::hover());
    ui.painter().rect_filled(head, 0, Color32::WHITE);
    let mut x = head.min.x;
    for (i, (w, t)) in widths.iter().zip(titles).enumerate() {
        let r = Rect::from_min_size(pos2(x, head.min.y), vec2(*w, head.height()));
        let at = pos2(r.min.x + 7.0, r.center().y);
        ui.painter().text(at, Align2::LEFT_CENTER, t, theme::ui_font(15.0), INK);
        ui.painter().line_segment([r.right_top(), r.right_bottom()], Stroke::new(1.0, LINE));
        // The first column's heading is the star drawn below.
        let name = if i == 0 { "★" } else { t };
        if !name.is_empty() {
            let resp = ui.interact(r, ui.scope_id().with(("column", i)), Sense::hover());
            theme::named(&resp, egui::accesskit::Role::ColumnHeader, name);
        }
        x += w;
    }
    ui.painter().line_segment([head.left_bottom(), head.right_bottom()], Stroke::new(1.0, LINE));
    draw_star(ui, pos2(head.min.x + 22.0, head.center().y), 7.0, INK, true);
}

/// Draws the list view (one row per manual).
fn table(app: &mut App, ui: &mut Ui, items: &[LibraryItem], pick: &mut Option<Pick>) {
    let ctx = ui.ctx().clone();
    let width = ui.max_rect().width();
    let widths = column_widths(width);
    column_headings(ui);

    egui::ScrollArea::vertical().scroll_source(theme::scroll_source()).auto_shrink(false).show(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        for item in items {
            let (row, resp) = ui.allocate_exact_size(vec2(width, 96.0), Sense::click());
            if !ui.is_rect_visible(row) {
                keys::reached(&resp);
                continue;
            }
            let fill = if resp.hovered() { HOVERED } else { Color32::WHITE };
            ui.painter().rect_filled(row, 0, fill);
            // Just inside the row, so that the next row does not paint over it.
            ui.painter().hline(row.x_range(), row.max.y - 1.0, Stroke::new(1.0, LINE));
            let mut x = row.min.x;
            let mut cols = [Rect::NOTHING; 8];
            for (i, w) in widths.iter().enumerate() {
                cols[i] = Rect::from_min_size(pos2(x, row.min.y), vec2(*w, row.height()));
                x += w;
            }
            let fav = ui.interact(cols[0], resp.id.with("fav"), Sense::click());
            star(ui, cols[0].center(), item.favorite);
            let tex = thumbnail(app, &ctx, item);
            picture(ui, Rect::from_center_size(cols[1].center(), vec2(113.0, 84.0)), tex.as_ref());
            cell(ui, cols[2], &item.weapon_system, theme::ui_font(15.0));
            cell(ui, cols[3], &item.id, theme::ui_bold(15.0));
            let missing = !item.path.exists();
            let description = if missing {
                format!("File not found: {}", item.path.display())
            } else {
                item.description.clone()
            };
            cell(ui, cols[4], &description, theme::ui_font(15.0));
            cell(ui, cols[5], &item.pub_date, theme::ui_font(15.0));
            cell(ui, cols[6], &item.revision, theme::ui_font(15.0));
            let del = ui.interact(cols[7], resp.id.with("del"), Sense::click());
            theme::paint_icon(
                ui.painter(),
                Icon::Close,
                Rect::from_center_size(cols[7].center(), vec2(22.0, 22.0)),
                if del.hovered() { theme::SIGNAL } else { theme::PANEL_DIM },
            );
            row_menu(&resp, &item.path, pick);
            theme::named(&resp, egui::accesskit::Role::Button, &item.id);
            theme::named(&fav, egui::accesskit::Role::Button, "Favorite");
            theme::named(&del, egui::accesskit::Role::Link, "Remove");
            if fav.on_hover_text("Favorite").clicked() {
                *pick = Some(Pick::Favorite(item.path.clone()));
            } else if del.on_hover_text("Remove from this list").clicked() {
                *pick = Some(Pick::Remove(item.path.clone()));
            } else if resp.clicked() {
                *pick = Some(Pick::Open(item.path.clone()));
            }
        }
        keys::scroll(ui, Pane::Text);
    });
}

/// Draws the tile view (a cover and name per manual).
fn tiles(app: &mut App, ui: &mut Ui, items: &[LibraryItem], pick: &mut Option<Pick>) {
    let ctx = ui.ctx().clone();
    egui::ScrollArea::vertical().scroll_source(theme::scroll_source()).auto_shrink(false).show(ui, |ui| {
        ui.add_space(12.0);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(14.0, 14.0);
            ui.add_space(14.0);
            for item in items {
                let (r, resp) = ui.allocate_exact_size(vec2(260.0, 270.0), Sense::click());
                let fill = if resp.hovered() { HOVERED } else { Color32::WHITE };
                ui.painter().rect(r, 4, fill, Stroke::new(1.0, LINE), StrokeKind::Inside);
                let tex = thumbnail(app, &ctx, item);
                let pic = Rect::from_min_size(r.min + vec2(10.0, 10.0), vec2(240.0, 140.0));
                picture(ui, pic, tex.as_ref());
                let id = Rect::from_min_size(pos2(r.min.x + 4.0, pic.max.y + 4.0), vec2(252.0, 28.0));
                cell(ui, id, &item.id, theme::ui_bold(15.0));
                let ws = Rect::from_min_size(id.left_bottom(), vec2(252.0, 40.0));
                cell(ui, ws, &item.weapon_system, theme::ui_font(14.0));
                let date = Rect::from_min_size(ws.left_bottom(), vec2(212.0, 34.0));
                let text = format!("{}  ·  Rev {}", item.pub_date, item.revision);
                cell(ui, date, &text, theme::ui_font(13.0));
                let at = pos2(r.max.x - 22.0, date.center().y);
                let fav = ui.interact(
                    Rect::from_center_size(at, vec2(28.0, 28.0)),
                    resp.id.with("fav"),
                    Sense::click(),
                );
                star(ui, at, item.favorite);
                row_menu(&resp, &item.path, pick);
                theme::named(&resp, egui::accesskit::Role::Button, &item.id);
                theme::named(&fav, egui::accesskit::Role::Button, "Favorite");
                if fav.clicked() {
                    *pick = Some(Pick::Favorite(item.path.clone()));
                } else if resp.clicked() {
                    *pick = Some(Pick::Open(item.path.clone()));
                }
            }
        });
        keys::scroll(ui, Pane::Text);
    });
}

/// Every file stored in the package: XML, PDF, drawings, pictures, videos.
pub fn files(
    ui: &mut Ui,
    manual: &Manual,
    path: &Path,
    filter: &mut String,
    actions: &mut Vec<Action>,
) {
    egui::Frame::new().inner_margin(12).show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.add(
                egui::TextEdit::singleline(filter)
                    .hint_text("Filter by file name")
                    .desired_width(320.0),
            );
            for (label, ext) in [
                ("All", ""),
                ("PDF", ".pdf"),
                ("Videos", ".mp4"),
                ("Vector drawings", ".cgm"),
                ("SVG", ".svg"),
                ("PNG", ".png"),
                ("JPEG", ".jpg"),
                ("XML", ".xml"),
            ] {
                if ui.selectable_label(filter == ext, label).clicked() {
                    *filter = ext.to_string();
                }
            }
        });
    });
    let want = filter.to_lowercase();
    let found: Vec<usize> = (0..manual.pkg.entries.len())
        .filter(|&i| {
            want.is_empty() || manual.pkg.entries[i].path.to_lowercase().contains(&want)
        })
        .collect();
    ui.horizontal(|ui| {
        ui.add_space(12.0);
        ui.label(format!("{} of {} files", found.len(), manual.pkg.entries.len()));
    });
    ui.add_space(4.0);
    egui::ScrollArea::vertical().scroll_source(theme::scroll_source())
        .auto_shrink(false)
        .show_rows(ui, 24.0, found.len(), |ui, range| {
            for &i in &found[range] {
                let e = &manual.pkg.entries[i];
                let (r, resp) =
                    ui.allocate_exact_size(vec2(ui.available_width(), 24.0), Sense::click());
                if resp.hovered() {
                    ui.painter().rect_filled(r, 0, theme::MIST);
                }
                theme::elided(
                    ui.painter(),
                    pos2(r.min.x + 14.0, r.center().y),
                    &e.path,
                    theme::ui_font(14.5),
                    theme::LINK,
                    r.width() - 140.0,
                );
                ui.painter().text(
                    pos2(r.max.x - 16.0, r.center().y),
                    Align2::RIGHT_CENTER,
                    size_label(e.uncompressed.max(e.compressed)),
                    theme::ui_font(13.0),
                    Color32::GRAY,
                );
                theme::named(&resp, egui::accesskit::Role::Link, &e.path);
                if resp.clicked() {
                    let p = package::normalize(&e.path);
                    let place = if manual.doc_by_path(&p).is_some() {
                        Place::Page { manual: path.to_path_buf(), doc: p }
                    } else {
                        Place::File { manual: path.to_path_buf(), entry: i }
                    };
                    actions.push(Action::Go(place, Jump::Top));
                }
            }
            keys::scroll(ui, Pane::Text);
        });
}

/// A file size in B, KB, MB or GB.
fn size_label(bytes: u64) -> String {
    match bytes {
        0..=1023 => format!("{bytes} B"),
        1024..=1_048_575 => format!("{} KB", bytes / 1024),
        _ => format!("{:.1} MB", bytes as f64 / 1_048_576.0),
    }
}
