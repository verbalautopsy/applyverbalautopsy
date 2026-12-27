//! The data table. Only the cells in view are drawn, across and down, so a file with 500 columns
//! and 100,000 rows scrolls as easily as a small one.

use std::cmp::Ordering;
use std::collections::BTreeMap;

use eframe::egui::{
    Align2, Color32, FontId, Id, Key, Modal, Rect, RichText, ScrollArea, Sense, Shape, Stroke,
    TextEdit, TextStyle, Ui, Vec2, pos2, vec2,
};
use rayon::prelude::*;

use ava_intake::Sheet;

use crate::guide::help;
use crate::look;

const ROW: f32 = 24.0;
const NUMBER: f32 = 56.0;
const PAD: f32 = 8.0;

/// What the user is looking at: the rows and columns that match the two searches.
#[derive(Default)]
pub struct TableView {
    pub find_column: String,
    pub find_row: String,
    /// A search changed, so the rows and columns must be chosen again.
    pub refresh_needed: bool,
    /// The column the rows are sorted by, and whether the largest comes first.
    sort: Option<(usize, bool)>,
    /// The user's changes, by row and column of the sheet.
    pub edits: BTreeMap<(usize, usize), String>,
    /// The user changed a cell since this was last asked.
    pub changed: bool,
    /// The cell being changed, and its text so far.
    editing: Option<(usize, usize, String)>,
    /// The window for a cell has just opened.
    opened: bool,
    columns: Vec<usize>,
    rows: Vec<usize>,
    /// The left edge of each shown column, and the right edge of the last.
    edges: Vec<f32>,
}

impl TableView {
    pub fn new(sheet: &Sheet) -> Self {
        let mut view = Self::default();
        view.refresh(sheet);
        view
    }

    /// Applies the searches. Call when a search or the sheet changes.
    pub fn refresh(&mut self, sheet: &Sheet) {
        let column = self.find_column.trim().to_lowercase();
        let row = self.find_row.trim().to_lowercase();
        self.columns = (0..sheet.headers.len())
            .filter(|&c| column.is_empty() || sheet.headers[c].to_lowercase().contains(&column))
            .collect();
        let holds = |text: &str| !text.is_empty() && text.to_lowercase().contains(&row);
        self.rows = (0..sheet.rows.len())
            .into_par_iter()
            .filter(|&r| {
                row.is_empty()
                    || (0..sheet.rows[r].len().max(sheet.headers.len()))
                        .any(|c| holds(self.text(sheet, r, c)))
            })
            .collect();
        if let Some((c, down)) = self.sort {
            // Cells without a value stay last, whichever way the rest goes.
            let cell = |r: &usize| {
                self.edits
                    .get(&(*r, c))
                    .map_or(sheet.cell(*r, c), |v| v)
                    .trim()
            };
            self.rows.sort_by(|a, b| {
                let (a, b) = (cell(a), cell(b));
                let empty = a.is_empty().cmp(&b.is_empty());
                let order = compare(a, b);
                empty.then(if down { order.reverse() } else { order })
            });
        }
        self.edges = std::iter::once(0.0)
            .chain(self.columns.iter().scan(0.0, |x, &c| {
                let longest = (0..sheet.rows.len().min(200))
                    .map(|r| first_line(sheet.cell(r, c)))
                    .chain([short_name(&sheet.headers[c])])
                    .map(|text| text.chars().count())
                    .max();
                let letters = longest.unwrap_or(0).clamp(7, 30) as f32;
                *x += letters * 8.2 + 2.0 * PAD;
                Some(*x)
            }))
            .collect();
    }

    pub fn shown(&self) -> (usize, usize) {
        (self.rows.len(), self.columns.len())
    }

    /// Sorts by a column: smallest first, then largest first, then as in the file.
    pub fn sort_by(&mut self, column: usize, sheet: &Sheet) {
        self.sort = match self.sort {
            Some((c, false)) if c == column => Some((c, true)),
            Some((c, true)) if c == column => None,
            _ => Some((column, false)),
        };
        self.refresh(sheet);
    }

    /// Changes a cell. A change back to what the file says is none.
    pub fn edit(&mut self, row: usize, column: usize, value: &str, sheet: &Sheet) {
        self.changed = true;
        if sheet.cell(row, column) == value {
            self.edits.remove(&(row, column));
        } else {
            self.edits.insert((row, column), value.to_owned());
        }
    }

    /// The table to look at only.
    pub fn show(&mut self, ui: &mut Ui, sheet: &Sheet) {
        self.table(ui, sheet, false);
    }

    /// The table, whose cells open for a change with a double click.
    pub fn show_and_edit(&mut self, ui: &mut Ui, sheet: &Sheet) {
        self.table(ui, sheet, true);
        self.window(ui, sheet);
    }

    /// Opens a cell for a change.
    pub fn open(&mut self, row: usize, column: usize, sheet: &Sheet) {
        self.editing = Some((row, column, self.text(sheet, row, column).to_owned()));
        self.opened = true;
    }

    /// A cell's text, with the user's change if there is one.
    fn text<'a>(&'a self, sheet: &'a Sheet, row: usize, column: usize) -> &'a str {
        let changed = self.edits.get(&(row, column));
        changed.map_or_else(|| sheet.cell(row, column), String::as_str)
    }

    fn window(&mut self, ui: &mut Ui, sheet: &Sheet) {
        let Some((row, column, mut value)) = self.editing.take() else {
            return;
        };
        let (mut change, mut close) = (false, false);
        let shown = Modal::new(Id::unique("cell")).show(ui.ctx(), |ui| {
            ui.set_width(420.0);
            let title = format!(
                "Row {}, {}",
                sheet.number(row),
                short_name(&sheet.headers[column])
            );
            ui.label(RichText::new(title).family(look::strong()));
            let was = sheet.cell(row, column);
            ui.weak(if was.is_empty() {
                "Empty in the file.".to_owned()
            } else {
                format!("In the file: {was}")
            });
            let label = ui.label("New value");
            let field = TextEdit::singleline(&mut value).desired_width(400.0);
            let field = ui.add(field).labelled_by(label.id);
            help(field.clone(), "New value");
            // So that the user can type at once.
            if std::mem::take(&mut self.opened) {
                field.request_focus();
            }
            if field.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                change = true;
            }
            ui.horizontal(|ui| {
                change |= help(ui.button("Change it"), "Change it").clicked();
                close = help(ui.button("Leave it"), "Leave it").clicked();
            });
        });
        if change {
            self.edit(row, column, &value, sheet);
        } else if !close && !shown.should_close() {
            self.editing = Some((row, column, value));
        }
    }

    fn table(&mut self, ui: &mut Ui, sheet: &Sheet, edit: bool) {
        let width = NUMBER + self.edges.last().copied().unwrap_or(0.0);
        let height = ROW * (self.rows.len() + 1) as f32;
        ScrollArea::both()
            .auto_shrink(false)
            .show_viewport(ui, |ui, view| {
                let (area, response) =
                    ui.allocate_exact_size(vec2(width, height).max(view.size()), Sense::click());
                self.paint(ui, sheet, area, view);
                look::page_keys(ui);
                let Some(p) = response.hover_pos() else {
                    return;
                };
                let at = self.place(p - area.min, view);
                let double = response.double_clicked();
                match at {
                    Some((None, c)) if response.clicked() => self.sort_by(c, sheet),
                    Some((Some(r), c)) if edit && double => self.open(r, c, sheet),
                    _ => {}
                }
                if let Some(text) = at.and_then(|at| self.told(sheet, at)) {
                    response.on_hover_text_at_pointer(text);
                }
            });
    }

    fn paint(&self, ui: &Ui, sheet: &Sheet, area: Rect, view: Rect) {
        let font = TextStyle::Body.resolve(ui.style());
        let small = FontId::proportional(font.size - 1.0);
        let visuals = ui.visuals();
        let (ink, soft) = (visuals.text_color(), visuals.weak_text_color());
        let line = Stroke::new(1.0, visuals.widgets.noninteractive.bg_stroke.color);
        let seen = Rect::from_min_size(area.min + view.min.to_vec2(), view.size());
        let first_row = (view.top() / ROW) as usize;
        let last_row = ((view.bottom() / ROW) as usize + 1).min(self.rows.len());
        let columns = self.columns_in(view);

        let body = ui
            .painter()
            .with_clip_rect(ui.clip_rect().intersect(Rect::from_min_max(
                pos2(seen.left() + NUMBER, seen.top() + ROW),
                seen.max,
            )));
        let across = ui
            .painter()
            .with_clip_rect(ui.clip_rect().intersect(Rect::from_min_max(
                pos2(seen.left() + NUMBER, seen.top()),
                seen.max,
            )));
        for r in first_row..last_row {
            let top = area.top() + ROW * (r + 1) as f32;
            if r % 2 == 1 {
                let stripe = Rect::from_min_size(pos2(seen.left(), top), vec2(seen.width(), ROW));
                ui.painter()
                    .rect_filled(stripe, 0.0, visuals.faint_bg_color);
            }
        }
        for c in columns {
            let left = area.left() + NUMBER + self.edges[c];
            let cell_width = self.edges[c + 1] - self.edges[c];
            for r in first_row..last_row {
                let top = area.top() + ROW * (r + 1) as f32;
                let cell = (self.rows[r], self.columns[c]);
                let text = self.text(sheet, cell.0, cell.1);
                if self.edits.contains_key(&cell) {
                    let at = pos2(left + 1.0, top + 1.0);
                    let all = Rect::from_min_size(at, vec2(cell_width - 1.0, ROW - 2.0));
                    let mark = if visuals.dark_mode {
                        Color32::from_rgb(0x5A, 0x46, 0x10)
                    } else {
                        Color32::from_rgb(0xFF, 0xE8, 0xAE)
                    };
                    body.rect_filled(all, 0.0, mark);
                }
                if !text.is_empty() {
                    let cell =
                        Rect::from_min_size(pos2(left, top), Vec2::new(cell_width - PAD, ROW));
                    let clip = body.with_clip_rect(body.clip_rect().intersect(cell));
                    clip.text(
                        pos2(left + PAD, top + ROW / 2.0),
                        Align2::LEFT_CENTER,
                        first_line(text),
                        font.clone(),
                        ink,
                    );
                }
            }
        }
        // The headings and the row numbers stay in place while the rest scrolls under them.
        let heading = Rect::from_min_size(seen.min, vec2(seen.width(), ROW));
        ui.painter()
            .rect_filled(heading, 0.0, visuals.widgets.inactive.weak_bg_fill);
        for c in self.columns_in(view) {
            let left = area.left() + NUMBER + self.edges[c];
            let cell = Rect::from_min_size(
                pos2(left, seen.top()),
                vec2(self.edges[c + 1] - self.edges[c] - PAD, ROW),
            );
            let clip = across.with_clip_rect(across.clip_rect().intersect(cell));
            let sorted = match self.sort {
                Some((by, down)) if by == self.columns[c] => Some(down),
                _ => None,
            };
            let name = short_name(&sheet.headers[self.columns[c]]);
            let size = FontId::new(font.size, look::strong());
            let ink = visuals.strong_text_color();
            clip.text(
                pos2(left + PAD, seen.top() + ROW / 2.0),
                Align2::LEFT_CENTER,
                name,
                size,
                ink,
            );
            if let Some(down) = sorted {
                // A small triangle, up for smallest first.
                let (x, y) = (cell.right() - 6.0, cell.center().y);
                let d = if down { 3.0 } else { -3.0 };
                let points = vec![pos2(x - 4.0, y - d), pos2(x + 4.0, y - d), pos2(x, y + d)];
                let shape = Shape::convex_polygon(points, ink, Stroke::NONE);
                across.add(shape);
            }
            across.vline(left, seen.y_range(), line);
        }
        let numbers = ui
            .painter()
            .with_clip_rect(ui.clip_rect().intersect(Rect::from_min_max(
                pos2(seen.left(), seen.top() + ROW),
                seen.max,
            )));
        for (r, row) in self.rows.iter().enumerate().take(last_row).skip(first_row) {
            numbers.text(
                pos2(
                    seen.left() + NUMBER - PAD,
                    area.top() + ROW * (r as f32 + 1.5),
                ),
                Align2::RIGHT_CENTER,
                sheet.number(*row),
                small.clone(),
                soft,
            );
        }
        ui.painter().hline(seen.x_range(), seen.top() + ROW, line);
    }

    fn columns_in(&self, view: Rect) -> std::ops::Range<usize> {
        let last = self.columns.len();
        let start = self
            .edges
            .partition_point(|&x| x <= view.left())
            .saturating_sub(1);
        let end = self.edges.partition_point(|&x| x < view.right());
        start.min(last)..end.min(last)
    }

    /// The row (none for the heading) and the column under the pointer.
    fn place(&self, at: Vec2, view: Rect) -> Option<(Option<usize>, usize)> {
        let x = at.x - NUMBER;
        if at.x - view.left() < NUMBER {
            return None;
        }
        let c = self.edges.partition_point(|&e| e <= x).checked_sub(1)?;
        let column = *self.columns.get(c)?;
        if at.y - view.top() < ROW {
            return Some((None, column));
        }
        let row = *self.rows.get(((at.y / ROW) as usize).checked_sub(1)?)?;
        Some((Some(row), column))
    }

    /// The whole text of a heading or a cell.
    fn told(&self, sheet: &Sheet, (row, column): (Option<usize>, usize)) -> Option<String> {
        let name = &sheet.headers[column];
        let Some(row) = row else {
            return Some(format!("{name}\nClick to sort."));
        };
        let text = self.text(sheet, row, column);
        let mut out = format!("{}\n{text}", short_name(name));
        if self.edits.contains_key(&(row, column)) {
            out += &format!("\nYou changed it. In the file: {}", sheet.cell(row, column));
        } else if text.is_empty() {
            return None;
        }
        Some(out)
    }
}

/// Numbers by size and before any text; text by its letters.
fn compare(a: &str, b: &str) -> Ordering {
    match (a.parse::<f64>(), b.parse::<f64>()) {
        (Ok(a), Ok(b)) => a.total_cmp(&b),
        (Ok(_), Err(_)) => Ordering::Less,
        (Err(_), Ok(_)) => Ordering::Greater,
        (Err(_), Err(_)) => a.to_lowercase().cmp(&b.to_lowercase()),
    }
}

/// ODK puts the names of the question's groups before its own; the last part is the question.
fn short_name(header: &str) -> &str {
    header.rsplit(['-', ':', '/']).next().unwrap_or(header)
}

fn first_line(text: &str) -> &str {
    text.lines().next().unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use ava_intake::read_bytes;

    use super::*;

    #[test]
    fn searches_choose_rows_and_columns() {
        let s = read_bytes("x", b"g-Id1,g-Id2\nyes,no\nNo,no\nYES,\n").unwrap();
        let mut v = TableView::new(&s);
        assert_eq!(v.shown(), (3, 2));
        v.find_row = "yes".into();
        v.find_column = "id2".into();
        v.refresh(&s);
        assert_eq!(v.shown(), (2, 1));
    }

    #[test]
    fn sorting_puts_numbers_in_order_and_empty_cells_last() {
        let s = read_bytes("x", b"id,n\na,10\nb,9\nc,\nd,x\n").unwrap();
        let mut v = TableView::new(&s);
        v.sort_by(1, &s);
        assert_eq!(v.rows, [1, 0, 3, 2]);
        v.sort_by(1, &s);
        assert_eq!(v.rows, [3, 0, 1, 2]);
        v.sort_by(1, &s);
        assert_eq!(v.rows, [0, 1, 2, 3]);
    }

    #[test]
    fn a_change_back_is_no_change() {
        let s = read_bytes("x", b"id,n\na,10\n").unwrap();
        let mut v = TableView::new(&s);
        v.edit(0, 1, "11", &s);
        assert_eq!(v.text(&s, 0, 1), "11");
        assert_eq!(s.edited(&v.edits).cell(0, 1), "11");
        v.edit(0, 1, "10", &s);
        assert!(v.edits.is_empty());
    }

    #[test]
    fn only_columns_in_view_are_drawn() {
        let names: Vec<String> = (0..500).map(|i| format!("column{i:03}")).collect();
        let s = read_bytes("x", names.join(",").as_bytes()).unwrap();
        let v = TableView::new(&s);
        let seen = v.columns_in(Rect::from_min_size(pos2(5000.0, 0.0), vec2(900.0, 400.0)));
        assert!(seen.len() < 15 && seen.start > 40, "{seen:?}");
    }

    #[test]
    fn group_prefixes_are_dropped_from_headings() {
        assert_eq!(short_name("consented-info-Id10019"), "Id10019");
        assert_eq!(short_name("i019a"), "i019a");
    }
}
