//! The user manual shown inside the program (Help → User Manual).
//!
//! The text is `docs/USER_MANUAL.md`, built into the program so it is always
//! there, with no file to lose. Only the small part of Markdown that file uses
//! is understood: headings, paragraphs, bullet and numbered lists, tables, and
//! **bold** and `code` inside text.

use eframe::egui::{self, text::LayoutJob, Align, Color32, FontId, TextFormat, Ui};

use super::theme;

/// The manual's text, as written in `docs/USER_MANUAL.md`.
pub const TEXT: &str = include_str!("../../docs/USER_MANUAL.md");

/// The manual read into pieces, once, the first time it is wanted.
pub fn pieces() -> &'static [Piece] {
    static READ: std::sync::OnceLock<Vec<Piece>> = std::sync::OnceLock::new();
    READ.get_or_init(|| parse(TEXT))
}

// ---- Reading the text ----

/// One piece of the manual, in the order it is written.
#[derive(Debug, Clone, PartialEq)]
pub enum Piece {
    /// `# Title`: the manual's title.
    Title(String),
    /// `## Chapter`: listed in the chapter list at the left.
    Chapter(String),
    /// `### Section` inside a chapter.
    Section(String),
    /// A paragraph of running text.
    Para(String),
    /// A bullet (`*` or `-`) or numbered (`1.`) item: its marker and its text.
    Item(String, String),
    /// A table: its first row is the heading row.
    Table(Vec<Vec<String>>),
}

/// Splits Markdown text into pieces.
pub fn parse(text: &str) -> Vec<Piece> {
    let mut out: Vec<Piece> = Vec::new();
    let lines: Vec<&str> = text.lines().collect();
    let mut i = 0;
    while i < lines.len() {
        let line = lines[i];
        let trimmed = line.trim();
        if trimmed.is_empty() {
            i += 1;
        } else if let Some(t) = trimmed.strip_prefix("### ") {
            out.push(Piece::Section(t.to_string()));
            i += 1;
        } else if let Some(t) = trimmed.strip_prefix("## ") {
            out.push(Piece::Chapter(t.to_string()));
            i += 1;
        } else if let Some(t) = trimmed.strip_prefix("# ") {
            out.push(Piece::Title(t.to_string()));
            i += 1;
        } else if trimmed.starts_with('|') {
            // A table runs while the lines start with a bar; the line of dashes is skipped.
            let mut rows = Vec::new();
            while i < lines.len() && lines[i].trim().starts_with('|') {
                let row = lines[i].trim().trim_matches('|');
                if !row.chars().all(|c| matches!(c, '-' | '|' | ' ' | ':')) {
                    rows.push(row.split('|').map(|c| c.trim().to_string()).collect());
                }
                i += 1;
            }
            out.push(Piece::Table(rows));
        } else if let Some((marker, rest)) = item_start(trimmed) {
            // The item goes on over the following indented lines.
            let mut text = rest.to_string();
            i += 1;
            while i < lines.len() && lines[i].starts_with("  ") && !lines[i].trim().is_empty() {
                text.push(' ');
                text.push_str(lines[i].trim());
                i += 1;
            }
            out.push(Piece::Item(marker, text));
        } else {
            // A paragraph runs to the next blank line or to a line that starts something else.
            let mut text = trimmed.to_string();
            i += 1;
            while i < lines.len() {
                let next = lines[i].trim();
                if next.is_empty()
                    || next.starts_with('#')
                    || next.starts_with('|')
                    || item_start(next).is_some()
                {
                    break;
                }
                text.push(' ');
                text.push_str(next);
                i += 1;
            }
            out.push(Piece::Para(text));
        }
    }
    out
}

/// If the line starts a list item, its marker ("•" or "3.") and the rest.
fn item_start(line: &str) -> Option<(String, &str)> {
    if let Some(rest) = line.strip_prefix("* ").or_else(|| line.strip_prefix("- ")) {
        return Some(("•".to_string(), rest));
    }
    let digits = line.chars().take_while(char::is_ascii_digit).count();
    if digits > 0 && line[digits..].starts_with(". ") {
        return Some((line[..=digits].to_string(), &line[digits + 2..]));
    }
    None
}

/// The chapter titles, in order, for the list at the left.
pub fn chapters(pieces: &[Piece]) -> Vec<&str> {
    pieces
        .iter()
        .filter_map(|p| match p {
            Piece::Chapter(t) => Some(t.as_str()),
            _ => None,
        })
        .collect()
}

// ---- Drawing the text ----

/// Text with bold (between double stars) and `code` (between backticks) made into one laid-out paragraph.
fn styled(ui: &Ui, text: &str, size: f32, bold_all: bool) -> LayoutJob {
    let colour = theme::PANEL_TEXT;
    let mut job = LayoutJob::default();
    job.wrap.max_width = ui.available_width();
    let (mut bold, mut code) = (bold_all, false);
    let mut rest = text;
    let push = |job: &mut LayoutJob, piece: &str, bold: bool, code: bool| {
        if piece.is_empty() {
            return;
        }
        let font = if code {
            FontId::monospace(size * 0.95)
        } else if bold {
            theme::doc_bold(size)
        } else {
            theme::doc_font(size)
        };
        let background = if code { Color32::from_gray(228) } else { Color32::TRANSPARENT };
        job.append(piece, 0.0, TextFormat { font_id: font, color: colour, background, ..Default::default() });
    };
    while !rest.is_empty() {
        // The next mark that changes the look: ** for bold, a backtick for code.
        let star = if code { None } else { rest.find("**") };
        let tick = rest.find('`');
        match (star, tick) {
            (Some(s), t) if t.is_none_or(|t| s < t) => {
                push(&mut job, &rest[..s], bold, code);
                bold = bold_all || !bold;
                rest = &rest[s + 2..];
            }
            (_, Some(t)) => {
                push(&mut job, &rest[..t], bold, code);
                code = !code;
                rest = &rest[t + 1..];
            }
            _ => {
                push(&mut job, rest, bold, code);
                rest = "";
            }
        }
    }
    job
}

/// Draws the pieces. `jump` names a chapter to scroll to; it is cleared once reached.
pub fn show(ui: &mut Ui, pieces: &[Piece], jump: &mut Option<usize>) {
    let mut chapter = 0usize;
    for (n, piece) in pieces.iter().enumerate() {
        match piece {
            Piece::Title(t) => {
                ui.add_space(4.0);
                ui.label(egui::RichText::new(t).font(theme::doc_bold(30.0)).color(theme::NIGHT));
                ui.add_space(6.0);
            }
            Piece::Chapter(t) => {
                ui.add_space(18.0);
                let r = ui.label(egui::RichText::new(t).font(theme::doc_bold(23.0)).color(theme::SERVICE));
                if *jump == Some(chapter) {
                    r.scroll_to_me(Some(Align::TOP));
                    *jump = None;
                }
                chapter += 1;
                let line = ui.available_rect_before_wrap();
                ui.painter().hline(line.x_range(), ui.cursor().min.y, egui::Stroke::new(1.0, theme::SILVER));
                ui.add_space(6.0);
            }
            Piece::Section(t) => {
                ui.add_space(10.0);
                ui.label(egui::RichText::new(t).font(theme::doc_bold(18.0)).color(theme::PANEL_TEXT));
                ui.add_space(2.0);
            }
            Piece::Para(t) => {
                ui.add(egui::Label::new(styled(ui, t, 16.0, false)).wrap());
                ui.add_space(6.0);
            }
            Piece::Item(marker, t) => {
                ui.horizontal_top(|ui| {
                    ui.add_space(14.0);
                    ui.label(egui::RichText::new(marker).font(theme::doc_font(16.0)).color(theme::PANEL_TEXT));
                    ui.add(egui::Label::new(styled(ui, t, 16.0, false)).wrap());
                });
                // A little more room after the last item of a list.
                if !matches!(pieces.get(n + 1), Some(Piece::Item(..))) {
                    ui.add_space(6.0);
                }
            }
            Piece::Table(rows) => {
                table(ui, rows, n);
                ui.add_space(8.0);
            }
        }
    }
}

/// Draws a table: the first row in bold, a line under it, columns sized by how much they hold.
fn table(ui: &mut Ui, rows: &[Vec<String>], id: usize) {
    let columns = rows.iter().map(Vec::len).max().unwrap_or(0);
    if columns == 0 {
        return;
    }
    let width = ui.available_width() - 8.0 * columns as f32;
    // A column's share of the width follows the longest text in it, within limits.
    let longest: Vec<f32> = (0..columns)
        .map(|c| {
            let most = rows.iter().filter_map(|r| r.get(c)).map(|t| t.chars().count()).max().unwrap_or(1);
            (most as f32).clamp(8.0, 48.0)
        })
        .collect();
    let total: f32 = longest.iter().sum();
    for (r, row) in rows.iter().enumerate() {
        ui.push_id((id, r), |ui| {
            ui.horizontal_top(|ui| {
                for c in 0..columns {
                    let w = width * longest[c] / total;
                    ui.allocate_ui_with_layout(
                        egui::vec2(w, 0.0),
                        egui::Layout::top_down(Align::LEFT),
                        |ui| {
                            ui.set_width(w);
                            let text = row.get(c).map(String::as_str).unwrap_or("");
                            ui.add(egui::Label::new(styled(ui, text, 15.0, r == 0)).wrap());
                        },
                    );
                }
            });
        });
        if r == 0 {
            let line = ui.available_rect_before_wrap();
            ui.painter().hline(line.x_range(), ui.cursor().min.y, egui::Stroke::new(1.0, theme::PANEL_DIM));
        }
        ui.add_space(3.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_manual_text_reads_into_chapters_and_tables() {
        let pieces = parse(TEXT);
        assert!(matches!(pieces.first(), Some(Piece::Title(t)) if t.contains("User Manual")));
        let names = chapters(&pieces);
        assert!(names.len() >= 10, "{names:?}");
        assert!(names[0].starts_with("1."));
        assert!(pieces.iter().any(|p| matches!(p, Piece::Table(rows) if rows.len() > 3)));
    }

    #[test]
    fn markdown_lines_become_pieces() {
        let text = "# T\n\nOne\ntwo.\n\n* a\n  more\n1. first\n\n| H | I |\n|---|---|\n| x | y |\n";
        let pieces = parse(text);
        assert_eq!(pieces[0], Piece::Title("T".into()));
        assert_eq!(pieces[1], Piece::Para("One two.".into()));
        assert_eq!(pieces[2], Piece::Item("•".into(), "a more".into()));
        assert_eq!(pieces[3], Piece::Item("1.".into(), "first".into()));
        assert_eq!(
            pieces[4],
            Piece::Table(vec![vec!["H".into(), "I".into()], vec!["x".into(), "y".into()]])
        );
    }
}
