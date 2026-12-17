//! The menu bar, entry for entry as the original lays it out (see
//! MECHANICS.md). Entries for things this reader cannot do are left out.

use eframe::egui::{
    self, containers::menu::MenuConfig, containers::menu::SubMenuButton, pos2, vec2, Color32, Rect,
    Response, Stroke, Ui,
};

use crate::store::{APP_SIZES, SIZE_NAMES, TEXT_SIZES};

use super::theme::{self, Icon};
use super::{dialogs, keys, App, Dialog, Jump, Panel, Place};

/// Room at the left of every entry for a tick or a picture.
const GUTTER: f32 = 28.0;
/// Pages listed under "Recent".
const RECENT: usize = 10;

/// The original's dark drop-down menus.
fn dark(style: &mut egui::Style) {
    let mut v = egui::Visuals::dark();
    v.window_fill = theme::NIGHT;
    v.window_stroke = Stroke::new(1.0, Color32::from_rgb(0x4A, 0x63, 0x9C));
    v.override_text_color = None;
    v.menu_corner_radius = egui::CornerRadius::ZERO;
    v.popup_shadow = egui::Shadow::NONE;
    for w in [&mut v.widgets.inactive, &mut v.widgets.hovered, &mut v.widgets.active, &mut v.widgets.open] {
        w.corner_radius = egui::CornerRadius::ZERO;
    }
    v.widgets.noninteractive.fg_stroke.color = theme::TEXT_LIGHT;
    v.widgets.inactive.fg_stroke.color = theme::TEXT_LIGHT;
    v.widgets.inactive.weak_bg_fill = Color32::TRANSPARENT;
    v.widgets.inactive.bg_stroke = Stroke::NONE;
    for w in [&mut v.widgets.hovered, &mut v.widgets.active, &mut v.widgets.open] {
        w.weak_bg_fill = theme::SERVICE;
        w.bg_fill = theme::SERVICE;
        w.bg_stroke = Stroke::NONE;
        w.fg_stroke.color = Color32::WHITE;
        w.expansion = 0.0;
    }
    style.visuals = v;
    style.spacing.button_padding = vec2(GUTTER, 1.0);
    style.spacing.item_spacing = vec2(6.0, 1.0);
    style.spacing.interact_size.y = 20.0;
}

/// The square a menu entry's icon sits in.
fn gutter(response: &Response) -> Rect {
    Rect::from_center_size(
        pos2(response.rect.min.x + GUTTER / 2.0, response.rect.center().y),
        vec2(16.0, 16.0),
    )
}

/// One entry: its words and, at the right, the keys that do the same.
fn entry(ui: &mut Ui, enabled: bool, text: &str, keys: &str) -> Response {
    let mut button = egui::Button::new(text);
    if !keys.is_empty() {
        button = button.shortcut_text(keys);
    }
    let response = ui.add_enabled(enabled, button);
    keys::menu_entry(&response);
    theme::named(&response, egui::accesskit::Role::Button, text);
    if response.clicked() {
        ui.close();
    }
    response
}

/// A menu entry with an icon.
fn pictured(ui: &mut Ui, enabled: bool, icon: Icon, text: &str, keys: &str) -> Response {
    let response = entry(ui, enabled, text, keys);
    let colour = if enabled { theme::TEXT_LIGHT } else { theme::TEXT_DIM };
    theme::paint_icon(ui.painter(), icon, gutter(&response), colour);
    response
}

/// A tick drawn beside the chosen entry.
fn ticked(ui: &mut Ui, on: bool, text: &str, keys: &str) -> Response {
    let response = entry(ui, true, text, keys);
    if on {
        let c = gutter(&response).center();
        ui.painter().add(egui::Shape::line(
            vec![c + vec2(-4.0, 0.0), c + vec2(-1.0, 3.5), c + vec2(5.0, -4.0)],
            Stroke::new(1.6, theme::TEXT_LIGHT),
        ));
    }
    response
}

/// A menu entry that opens a submenu.
fn submenu(ui: &mut Ui, text: &str, add: impl FnOnce(&mut Ui)) {
    let (response, _) = SubMenuButton::new(text).ui(ui, add);
    theme::named(&response, egui::accesskit::Role::Button, text);
}

/// A menu's name in the bar, with its first letter underlined while Alt is held.
fn label(name: &str, underline: bool) -> egui::text::LayoutJob {
    let plain = egui::TextFormat {
        font_id: theme::ui_font(15.0),
        color: theme::TEXT_LIGHT,
        ..Default::default()
    };
    let mut first = plain.clone();
    if underline {
        first.underline = Stroke::new(1.0, theme::TEXT_LIGHT);
    }
    let split = name.chars().next().map_or(0, char::len_utf8);
    let mut job = egui::text::LayoutJob::default();
    job.append(&name[..split], 0.0, first);
    job.append(&name[split..], 0.0, plain);
    job
}

/// True if the window is full screen.
fn is_full_screen(ctx: &egui::Context) -> bool {
    ctx.input(|i| i.viewport().fullscreen.unwrap_or(false))
}

impl App {
    /// Draws the menu bar (File, Edit, View, Help) and handles Alt+letter keys.
    pub(super) fn menu(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        // Alt and a menu's first letter opens it, as in the original. Holding
        // Alt underlines the letters.
        let alt = ctx.input(|i| i.modifiers.alt);
        let chosen = [egui::Key::F, egui::Key::E, egui::Key::V, egui::Key::H]
            .map(|key| ctx.input_mut(|i| i.consume_key(egui::Modifiers::ALT, key)));
        let bar = egui::MenuBar::new().config(MenuConfig::new().style(dark as fn(&mut egui::Style)));
        bar.ui(ui, |ui| {
            ui.spacing_mut().button_padding = vec2(12.0, 1.0);
            ui.spacing_mut().item_spacing.x = 1.0;
            let file = ui.menu_button(label("File", alt), |ui| self.file_menu(ui));
            let edit = ui.menu_button(label("Edit", alt), |ui| self.edit_menu(ui));
            let view = ui.menu_button(label("View", alt), |ui| self.view_menu(ui));
            let help = ui.menu_button(label("Help", alt), |ui| self.help_menu(ui));
            // Pressing outside the page lets go of the text selected there, so
            // it is copied as the Edit menu opens, ready for "Copy".
            let pressed = edit.response.is_pointer_button_down_on()
                && ctx.input(|i| i.pointer.any_pressed());
            if pressed || chosen[1] {
                let selected = ctx
                    .plugin::<egui::text_selection::LabelSelectionState>()
                    .lock()
                    .has_selection();
                if selected {
                    ctx.input_mut(|i| i.events.push(egui::Event::Copy));
                }
                self.copy_ready = selected;
            }
            let menus = [(file, "File"), (edit, "Edit"), (view, "View"), (help, "Help")];
            for (n, ((menu, name), open)) in menus.into_iter().zip(chosen).enumerate() {
                theme::named(&menu.response, egui::accesskit::Role::MenuItem, name);
                if n == 0 && std::mem::take(&mut self.focus_menu) {
                    menu.response.request_focus();
                }
                // Enter, Space or the down arrow on a menu's name opens it with
                // its first entry ready.
                let by_key = menu.response.has_focus()
                    && ctx.input(|i| {
                        [egui::Key::Enter, egui::Key::Space, egui::Key::ArrowDown]
                            .iter()
                            .any(|&k| i.key_pressed(k))
                    });
                if open || by_key {
                    keys::menu_opened(&ctx);
                }
                if open || by_key || self.held_menu.as_deref() == Some(name) {
                    egui::Popup::open_id(&ctx, egui::Popup::default_response_id(&menu.response));
                }
            }
        });
    }

    /// The File menu.
    fn file_menu(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        ui.set_min_width(214.0);
        if entry(ui, true, "Open", "Ctrl+O").clicked() {
            dialogs::pick_manual(self, &ctx);
        }
        let mut recent: Vec<(std::path::PathBuf, String)> = Vec::new();
        for h in &self.store.history {
            let page = (h.manual.clone(), h.doc.clone());
            if recent.len() < RECENT && !recent.contains(&page) {
                recent.push(page);
            }
        }
        if !recent.is_empty() {
            submenu(ui, "Recent", |ui| {
                for (manual, doc) in recent {
                    let text = format!("package:///{doc}");
                    if entry(ui, true, &text, "").clicked() {
                        if manual.exists() {
                            self.go(&ctx, Place::Page { manual, doc }, Jump::Top);
                        } else {
                            self.message("That manual file is no longer where it was.");
                        }
                    }
                }
            });
        }
        ui.separator();
        if entry(ui, true, "Select Dataset", "Ctrl+D").clicked() {
            self.go(&ctx, Place::Library, Jump::Top);
        }
        let open = self.current_manual().is_some();
        if entry(ui, open, "Select Configuration", "").clicked() {
            self.open_configuration();
        }
        ui.separator();
        let page = self.can_print();
        if pictured(ui, page, Icon::Print, "Print", "Ctrl+P").clicked() {
            self.print_page();
        }
        if pictured(ui, true, Icon::Print, "Print Screen", "").clicked() {
            self.print_screen(&ctx);
        }
        if pictured(ui, true, Icon::Print, "Print Options...", "").clicked() {
            self.dialog = Some(Dialog::PrintOptions);
        }
        ui.separator();
        if pictured(ui, true, Icon::Exit, "Exit", "").clicked() {
            self.quit = true;
        }
    }

    /// The Edit menu.
    fn edit_menu(&mut self, ui: &mut Ui) {
        ui.set_min_width(214.0);
        if entry(ui, self.copy_ready, "Copy", "Ctrl+C").clicked() {
            self.message("Copied.");
        }
        if entry(ui, true, "User Settings", "").clicked() {
            self.dialog = Some(Dialog::Settings);
        }
        submenu(ui, "Configure Workspace", |ui| {
            if entry(ui, true, "For current user", "").clicked() {
                dialogs::pick_workspace(self, false);
            }
            if entry(ui, true, "For all users", "")
                .on_hover_text("May need administrator rights")
                .clicked()
            {
                dialogs::pick_workspace(self, true);
            }
        });
    }

    /// The View menu.
    fn view_menu(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        ui.set_min_width(234.0);
        let full = is_full_screen(&ctx);
        if ticked(ui, !full, "Normal", "").clicked() {
            ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(false));
        }
        if ticked(ui, full, "Full Screen", "F11").clicked() {
            ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(true));
        }
        ui.separator();
        for (text, shortcut, panel) in [
            ("Table of Contents", "Ctrl+Shift+T", Panel::Toc),
            ("History", "Ctrl+Shift+H", Panel::History),
            ("Search", "Ctrl+Shift+F", Panel::Search),
            ("Notes", "Ctrl+Shift+N", Panel::Notes),
        ] {
            if entry(ui, true, text, shortcut).clicked() {
                if panel == Panel::Search {
                    self.open_search();
                } else {
                    self.panel = Some(panel);
                    self.toc.reveal = true;
                }
            }
        }
        if entry(ui, true, "Lists of Figures and Tables", "")
            .on_hover_text("Every numbered figure and table of the manual; each one opens where it is")
            .clicked()
        {
            self.dialog = Some(Dialog::Lists { tables: false });
        }
        if entry(ui, true, "Restore Initial View", "")
            .on_hover_text("Panels, widths, the drawing pane and its zoom go back to how they start")
            .clicked()
        {
            self.restore_initial_view(&ctx);
        }
        ui.separator();
        submenu(ui, "Interface", |ui| {
            ui.set_min_width(112.0);
            for (name, desktop) in [("Touch", false), ("Desktop", true)] {
                if ticked(ui, self.is_touch() != desktop, name, "").clicked() {
                    super::touch::set_interface(self, &ctx, desktop);
                }
            }
        });
        ui.separator();
        submenu(ui, "Document Font Size", |ui| {
            ui.set_min_width(112.0);
            for (name, size) in SIZE_NAMES.into_iter().zip(TEXT_SIZES) {
                if ticked(ui, self.store.text_scale == size, name, "").clicked() {
                    self.store.text_scale = size;
                    self.dirty = true;
                }
            }
        });
        submenu(ui, "Application Font Size", |ui| {
            ui.set_min_width(112.0);
            for (name, size) in SIZE_NAMES.into_iter().zip(APP_SIZES) {
                if ticked(ui, self.store.app_scale == size, name, "").clicked() {
                    self.store.app_scale = size;
                    self.dirty = true;
                }
            }
        });
    }

    /// The Help menu.
    fn help_menu(&mut self, ui: &mut Ui) {
        ui.set_min_width(180.0);
        if pictured(ui, true, Icon::Help, "Show Help", "").clicked() {
            self.dialog = Some(Dialog::Help);
        }
        if entry(ui, true, "User Manual", "").clicked() {
            self.dialog = Some(Dialog::Manual { jump: None });
        }
        if entry(ui, true, "About NexTM", "").clicked() {
            self.dialog = Some(Dialog::About);
        }
        if entry(ui, true, "License", "").clicked() {
            self.dialog = Some(Dialog::License);
        }
        if entry(ui, true, "Release Notes", "").clicked() {
            self.dialog = Some(Dialog::ReleaseNotes);
        }
    }

    /// Shortcuts shown beside menu entries.
    pub(super) fn menu_keys(&mut self, ctx: &egui::Context) {
        use egui::{Key, Modifiers};
        let press = |m: Modifiers, k: Key| ctx.input_mut(|i| i.consume_key(m, k));
        if press(Modifiers::COMMAND, Key::O) {
            dialogs::pick_manual(self, ctx);
        }
        if press(Modifiers::COMMAND, Key::D) {
            self.go(ctx, Place::Library, Jump::Top);
        }
        if press(Modifiers::COMMAND, Key::P) {
            self.print_page();
        }
        if press(Modifiers::NONE, Key::F11) {
            ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(!is_full_screen(ctx)));
        }
    }
}
