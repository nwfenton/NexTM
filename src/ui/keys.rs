//! Using the reader from a keyboard alone, with the keys Windows, Linux and
//! Android keyboards already use for these things.
//!
//! The window is split into panes. The scrolling keys act on the pane in use:
//! the one last clicked, reached with Tab, or chosen with F6. Tab, Shift+Tab,
//! Enter and Escape work as they do everywhere.

use eframe::egui::{self, Context, Id, Key, Modifiers, Rect, Response, Stroke, StrokeKind, Ui};

use super::theme;

/// The parts of the window that can have the keyboard focus.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Pane {
    /// The table of contents, search, history or notes list at the left.
    Side,
    Figure,
    #[default]
    Text,
    /// The notes tray beside a page.
    Notes,
    /// A window that has taken over until it is closed.
    Dialog,
}

/// How far one press of an arrow key moves.
const LINE: f32 = 40.0;

/// The keyboard state kept between frames: the active pane and where the panes are.
#[derive(Clone, Default)]
struct State {
    active: Pane,
    /// The panes on screen, as of this frame and the one before.
    seen: Vec<(Pane, Rect)>,
    before: Vec<(Pane, Rect)>,
    drawing: Option<Pane>,
    modal: bool,
    /// A pane F6 has gone to, whose first entry is to take the focus.
    first: Option<Pane>,
    /// A menu has been opened by keyboard: its first entry takes the focus.
    menu: bool,
    /// A focused thing which leaves the arrow keys to scrolling.
    locked: Option<Id>,
    /// Outline the pane in use (after F6, until the mouse is used).
    outline: bool,
}

/// The key under which the keyboard state is stored in egui's memory.
fn id() -> Id {
    Id::unique("keyboard")
}

/// Reads the keyboard state.
fn read(ctx: &Context) -> State {
    ctx.data(|d| d.get_temp::<State>(id())).unwrap_or_default()
}

/// Changes the keyboard state.
fn change<R>(ctx: &Context, f: impl FnOnce(&mut State) -> R) -> R {
    ctx.data_mut(|d| f(d.get_temp_mut_or_default::<State>(id())))
}

/// Call once at the start of every frame.
pub fn begin(ctx: &Context, modal: bool) {
    let pressed = ctx.input(|i| {
        i.pointer.any_pressed().then(|| i.pointer.interact_pos()).flatten()
    });
    let step = ctx.input_mut(|i| {
        if i.consume_key(Modifiers::SHIFT, Key::F6) {
            -1
        } else if i.consume_key(Modifiers::NONE, Key::F6) {
            1
        } else {
            0
        }
    });
    // A focused widget says which pane is in use.
    let focus = ctx
        .memory(|m| m.focused())
        .and_then(|f| ctx.read_response(f))
        .map(|r| r.rect.center());
    let moved = change(ctx, |s| {
        s.modal = modal;
        s.drawing = None;
        s.before = std::mem::take(&mut s.seen);
        s.before.sort_by_key(|p| p.0 as u8);
        s.before.dedup_by_key(|p| p.0);
        let holding = |at: egui::Pos2, s: &State| s.before.iter().find(|p| p.1.contains(at)).map(|p| p.0);
        if let Some(pane) = focus.and_then(|at| holding(at, s)) {
            s.active = pane;
        }
        if let Some(at) = pressed {
            s.outline = false;
            s.first = None;
            if let Some(pane) = holding(at, s) {
                s.active = pane;
            }
        }
        let n = s.before.len() as i32;
        if step != 0 && n > 0 && !modal {
            let at = s.before.iter().position(|p| p.0 == s.active).map_or(0, |i| i as i32);
            s.active = s.before[(at + step).rem_euclid(n) as usize].0;
            s.first = matches!(s.active, Pane::Side | Pane::Notes).then_some(s.active);
            s.outline = true;
            return true;
        }
        if !s.before.is_empty() && !s.before.iter().any(|p| p.0 == s.active) {
            s.active = Pane::Text;
        }
        false
    });
    if moved {
        if let Some(f) = ctx.memory(|m| m.focused()) {
            ctx.memory_mut(|m| m.surrender_focus(f));
        }
    }
}

/// What is drawn from here on belongs to `pane`, which covers `rect`.
pub fn pane(ctx: &Context, pane: Pane, rect: Rect) {
    change(ctx, |s| {
        s.seen.push((pane, rect));
        s.drawing = Some(pane);
    });
}

/// Whether a dialog has taken over the window.
pub fn modal(ctx: &Context) -> bool {
    read(ctx).modal
}

/// Make `pane` the one the keys act on.
pub fn use_pane(ctx: &Context, pane: Pane) {
    change(ctx, |s| s.active = pane);
}

/// Whether the keys are for this pane just now.
pub fn is_active(ctx: &Context, pane: Pane) -> bool {
    let s = read(ctx);
    if egui::Popup::is_any_open(ctx) {
        return false;
    }
    if s.modal {
        pane == Pane::Dialog
    } else {
        s.active == pane
    }
}

/// F6 has just gone to this pane: its list should take the focus.
pub fn arriving(ctx: &Context, pane: Pane) -> bool {
    change(ctx, |s| {
        let here = s.first == Some(pane);
        if here {
            s.first = None;
        }
        here
    })
}

/// Open a menu or list of choices ready for the arrow keys.
pub fn menu_opened(ctx: &Context) {
    change(ctx, |s| s.menu = true);
}

/// For the entries of a menu: the first one drawn takes the focus.
pub fn menu_entry(response: &Response) {
    if response.enabled() && change(&response.ctx, |s| std::mem::take(&mut s.menu)) {
        response.request_focus();
    }
}

/// Every clickable thing passes through here: bring it into view when the
/// keyboard reaches it, and let F6 land on it.
pub fn reached(response: &Response) {
    if response.gained_focus() {
        response.scroll_to_me(None);
    }
    let here = change(&response.ctx, |s| {
        let here = s.first.is_some() && s.first == s.drawing && response.enabled();
        if here {
            s.first = None;
        }
        here
    });
    if here {
        response.request_focus();
    }
}

/// While `response` has the focus, leave the arrow keys to the caller instead
/// of moving the focus with them.
pub fn keep_arrows(response: &Response) {
    if response.has_focus() {
        response.ctx.memory_mut(|m| {
            m.set_focus_lock_filter(
                response.id,
                egui::EventFilter {
                    vertical_arrows: true,
                    horizontal_arrows: true,
                    tab: false,
                    escape: false,
                },
            )
        });
        change(&response.ctx, |s| s.locked = Some(response.id));
    }
}

/// A movement asked for with the keyboard.
#[derive(Clone, Copy, Default)]
pub struct Moves {
    /// Lines down (negative: up) and right.
    pub down: i32,
    pub right: i32,
    /// Screenfuls down.
    pub pages: i32,
    /// Home (-1) or End (1).
    pub end: i32,
}

impl Moves {
    /// True if any scroll movement was asked for.
    pub fn any(self) -> bool {
        self.down != 0 || self.right != 0 || self.pages != 0 || self.end != 0
    }
}

/// The movement keys pressed for `pane`, taken so that nothing else acts.
pub fn moves(ctx: &Context, pane: Pane) -> Moves {
    if !is_active(ctx, pane) {
        return Moves::default();
    }
    moves_here(ctx)
}

/// The same for a window of its own, which has no panes: it only hears the
/// keys while it is in front.
pub fn moves_here(ctx: &Context) -> Moves {
    let typing = ctx.text_edit_focused();
    let focused = ctx.memory(|m| m.focused());
    // A focused button uses the arrows and the space bar itself.
    let arrows = focused.is_none() || focused == read(ctx).locked;
    let space = focused.is_none();
    let taken = ctx.input_mut(|i| {
        let mut n = |m: Modifiers, k: Key| i.count_and_consume_key(m, k) as i32;
        let mut out = Moves::default();
        out.pages = n(Modifiers::NONE, Key::PageDown) - n(Modifiers::NONE, Key::PageUp);
        if !typing {
            // With or without Ctrl, which documents commonly want for these.
            let top = n(Modifiers::COMMAND, Key::Home) + n(Modifiers::NONE, Key::Home);
            let bottom = n(Modifiers::COMMAND, Key::End) + n(Modifiers::NONE, Key::End);
            out.end = (bottom - top).signum();
        }
        if arrows && !typing {
            out.down = n(Modifiers::NONE, Key::ArrowDown) - n(Modifiers::NONE, Key::ArrowUp);
            out.right = n(Modifiers::NONE, Key::ArrowRight) - n(Modifiers::NONE, Key::ArrowLeft);
        }
        if space && !typing {
            // The shifted one first: a plain match would swallow it.
            let back = n(Modifiers::SHIFT, Key::Space);
            out.pages += n(Modifiers::NONE, Key::Space) - back;
        }
        out
    });
    // An arrow used here must not also move the focus.
    if taken.any() {
        ctx.memory_mut(|m| m.move_focus(egui::FocusDirection::None));
    }
    taken
}

/// Scroll the surrounding scroll area from the keyboard. Call it after the
/// area's contents, so that nothing inside takes the movement instead.
pub fn scroll(ui: &Ui, pane: Pane) {
    let m = moves(ui.ctx(), pane);
    if !m.any() {
        return;
    }
    let page = (ui.clip_rect().height() - LINE).max(LINE);
    let mut down = m.down as f32 * LINE + m.pages as f32 * page;
    down += m.end as f32 * 1.0e7;
    ui.scroll_with_delta_animation(
        egui::vec2(-(m.right as f32) * LINE, -down),
        egui::style::ScrollAnimation::none(),
    );
}

/// Outline whatever has the focus. Call once, after everything is drawn.
pub fn outline(ctx: &Context) {
    let s = read(ctx);
    let focused = ctx.memory(|m| m.focused()).filter(|_| !ctx.text_edit_focused());
    if let Some(r) = focused.and_then(|f| ctx.read_response(f)) {
        ctx.layer_painter(r.layer_id)
            .with_clip_rect(r.interact_rect.expand(3.0))
            .rect_stroke(r.rect, 2, Stroke::new(2.0, theme::SIGNAL), StrokeKind::Outside);
    } else if s.outline && !s.modal {
        if let Some((_, rect)) = s.seen.iter().find(|p| p.0 == s.active) {
            ctx.layer_painter(egui::LayerId::background()).rect_stroke(
                *rect,
                0,
                Stroke::new(2.0, theme::SIGNAL),
                StrokeKind::Inside,
            );
        }
    }
}

/// Left and right for something wider than its place, such as a big table.
pub fn sideways(ui: &Ui, pane: Pane) {
    if ui.min_rect().width() <= ui.clip_rect().width() + 1.0 || !is_active(ui.ctx(), pane) {
        return;
    }
    let ctx = ui.ctx();
    let focused = ctx.memory(|m| m.focused());
    if ctx.text_edit_focused() || (focused.is_some() && focused != read(ctx).locked) {
        return;
    }
    let right = ctx.input_mut(|i| {
        let mut n = |k: Key| i.count_and_consume_key(Modifiers::NONE, k) as i32;
        n(Key::ArrowRight) - n(Key::ArrowLeft)
    });
    if right != 0 {
        ui.scroll_with_delta_animation(
            egui::vec2(-(right as f32) * LINE * 2.0, 0.0),
            egui::style::ScrollAnimation::none(),
        );
    }
}
