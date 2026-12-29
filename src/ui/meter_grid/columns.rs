//! One slot per syllable. Keep the original text and character indices in
//! TextEdit, including whitespace, combining accents and soft wraps.
use super::*;
use egui::epaint::text::{Glyph, Row};
use std::ops::Range;

pub(super) const HEIGHT: f32 = 40.;

// Each syllable index has one position across all lines and both cover editors.
// A long syllable on a later wrap should not make the first columns wider.
#[derive(Clone, Default, PartialEq)]
pub(super) struct Grid {
    slots: Vec<egui::Rangef>,
    ends: Vec<usize>,
}

impl Grid {
    fn fit(&mut self, widths: &[f32], room: f32, limit: usize) {
        let mut sorted = Vec::new();
        while self.slots.len() < widths.len() {
            let rest = &widths[self.slots.len()..];
            let mut used = 0.;
            let mut count = 0;
            for &width in rest.iter().take(limit) {
                if count > 0 && used + width > room {
                    break;
                }
                used += width;
                count += 1;
            }
            // Avoid leaving one short syllable alone at the end of a long line.
            if count > 2 && count + 1 == rest.len() && rest[count - 1] + rest[count] <= room {
                count -= 1;
            }
            // Distribute spare space evenly after reserving the widest cells.
            sorted.clear();
            sorted.extend_from_slice(&rest[..count]);
            sorted.sort_unstable_by(|a, b| b.total_cmp(a));
            let mut remaining = room;
            let mut step = 0.;
            for (i, &width) in sorted.iter().enumerate() {
                step = (remaining / (count - i) as f32).min(MAX_STEP);
                if width <= step {
                    break;
                }
                remaining -= width;
            }
            let mut left = 0.;
            for &width in &rest[..count] {
                let right = (left + width.max(step)).min(room);
                self.slots.push(egui::Rangef::new(left, right));
                left = right;
            }
            self.ends.push(self.slots.len());
        }
    }
}

pub(super) const MAX_STEP: f32 = 64.;

#[derive(Clone)]
struct Cache {
    source: Arc<egui::Galley>,
    grid: Grid,
    step: f32,
    per_row: usize,
    ready: bool,
    extra: Vec<(usize, usize)>,
    result: Arc<egui::Galley>,
}

// Retain syllable boundaries while the dictionary worker is catching up
// with keystrokes. The key is line content, so edits above it cost no work.
fn pending_spans(ui: &egui::Ui, text: &str) -> Arc<Vec<Range<usize>>> {
    let key = egui::Id::new(("syllables_pending", text));
    if let Some(spans) = ui.data(|d| d.get_temp(key)) {
        return spans;
    }
    let vowels = text
        .char_indices()
        .filter_map(|(i, c)| stress::is_vowel(c).then_some(i))
        .collect::<Vec<_>>();
    let spans = Arc::new(meter::syllable_spans(text, 0..text.len(), &vowels));
    ui.data_mut(|d| d.insert_temp(key, spans.clone()));
    spans
}

impl Lane {
    pub(super) fn row_start(&self, row: usize) -> usize {
        if row == 0 {
            return 0;
        }
        self.grid
            .ends
            .get(row - 1)
            .copied()
            .unwrap_or_else(|| self.grid.slots.len() + (row - self.grid.ends.len()) * self.per_row)
    }

    fn row_count(&self, cells: usize) -> usize {
        if cells == 0 {
            return 0;
        }
        if cells <= self.grid.slots.len() {
            return self.grid.ends.partition_point(|&end| end < cells) + 1;
        }
        self.grid.ends.len() + (cells - self.grid.slots.len()).div_ceil(self.per_row)
    }

    pub(super) fn rows(&self, cells: usize) -> impl Iterator<Item = Range<usize>> + '_ {
        (0..self.row_count(cells)).map(move |i| self.row_start(i)..self.row_start(i + 1).min(cells))
    }

    pub(super) fn slot(&self, column: usize) -> egui::Rangef {
        self.grid.slots.get(column).copied().unwrap_or_else(|| {
            let col = (column - self.grid.slots.len()) % self.per_row;
            let left = col as f32 * self.step;
            egui::Rangef::new(left, left + self.step)
        })
    }

    // The same column boundaries drive the editor, marks and hover bands in both texts.
    // Use spare room from shorter syllables before wrapping a whole group of cells.
    pub fn fit_syllables<'a>(
        &mut self,
        ui: &egui::Ui,
        tracks: impl IntoIterator<Item = (&'a str, Track<'a>)>,
    ) {
        if !self.tools.syllable_rows() {
            return;
        }
        // A font or DPI change replaces the witness galley. While typing only the
        // edited line needs a fresh measurement, even if its byte offset changes.
        let measure = |s: &str| syllable_layout(ui.painter(), s, Color32::WHITE);
        let font = measure("а");
        type Measured = (Arc<egui::Galley>, Arc<[f32]>);
        let mut required = Vec::<f32>::new();
        for (text, track) in tracks {
            for line in track.lines.iter().filter(|l| l.syllables != 0) {
                let cells = track.cells(line);
                if cells > required.len() {
                    required.resize(cells, 28.);
                }
                let raw = &text[line.span.clone()];
                let key = egui::Id::new(("syllable_widths", raw));
                let cached = ui.data(|d| d.get_temp::<Measured>(key));
                let widths = if let Some((_, w)) = cached.filter(|(f, _)| Arc::ptr_eq(f, &font)) {
                    w
                } else {
                    let pending;
                    let (value, spans) =
                        if let Some(verse) = track.meter.and_then(|a| a.line(line.index)) {
                            (text, verse.syllable_spans.as_slice())
                        } else {
                            pending = pending_spans(ui, raw);
                            (raw, pending.as_slice())
                        };
                    let w: Arc<[f32]> = spans
                        .iter()
                        .map(|s| measure(value[s.clone()].trim()).size().x)
                        .collect();
                    ui.data_mut(|d| d.insert_temp(key, (font.clone(), w.clone())));
                    w
                };
                for (slot, width) in required.iter_mut().zip(widths.iter()) {
                    // Leave room for the beat marker on the left and for the cell edges.
                    *slot = slot.max(width.ceil() + 8.);
                }
            }
        }
        if required.iter().all(|&width| width <= self.step) {
            return;
        }
        self.grid.fit(&required, self.text_width, self.per_row);
        if self.count_x.is_some() {
            let end = self.grid.slots.iter().map(|s| s.max).fold(0., f32::max);
            self.count_x = Some(end + COUNTER / 2.);
        }
    }

    // Both syllable views align matched phrases across the cover and source.
    // Reserve whole wraps without inserting editable newlines.
    pub fn space_pair(
        &self,
        ui: &egui::Ui,
        main: (Arc<egui::Galley>, Track<'_>),
        other: (Arc<egui::Galley>, Track<'_>),
        pairs: impl Iterator<Item = (Range<usize>, Range<usize>)>,
    ) -> (Arc<egui::Galley>, Arc<egui::Galley>) {
        let ((a, left), (b, right)) = (main, other);
        if !self.tools.syllable_rows() {
            return (self.space(ui, a, &left), self.space(ui, b, &right));
        }
        let heights = |g: &egui::Galley, track: &Track<'_>| {
            g.rows
                .split_inclusive(|r| r.ends_with_newline)
                .zip(track.lines)
                .map(|(rows, line)| {
                    if line.syllables == 0 {
                        rows.len()
                    } else {
                        self.row_count(track.cells(line))
                    }
                })
                .collect::<Vec<_>>()
        };
        let mut ah = heights(&a, &left);
        let mut bh = heights(&b, &right);
        for (x, y) in pairs {
            if x.is_empty() || y.is_empty() {
                continue;
            }
            let ax = ah[x.clone()].iter().sum::<usize>();
            let by = bh[y.clone()].iter().sum::<usize>();
            ah[x.end - 1] += by.saturating_sub(ax);
            bh[y.end - 1] += ax.saturating_sub(by);
        }
        (
            layout(ui, a, &left, self, &ah),
            layout(ui, b, &right, self, &bh),
        )
    }
}

pub(super) fn layout(
    ui: &egui::Ui,
    source: Arc<egui::Galley>,
    track: &Track<'_>,
    lane: &Lane,
    heights: &[usize],
) -> Arc<egui::Galley> {
    let ready = track.meter.is_some();
    let key = ui.make_persistent_id(("syllable_columns", track.secondary));
    let mut extra = Vec::new();
    if !heights.is_empty() || !track.overrides.is_empty() {
        for (index, rows) in source
            .rows
            .split_inclusive(|r| r.ends_with_newline)
            .enumerate()
        {
            let line = &track.lines[index];
            let actual = if line.syllables == 0 {
                rows.len()
            } else {
                lane.row_count(line.syllables)
            };
            let required = heights
                .get(index)
                .copied()
                .unwrap_or_else(|| lane.row_count(track.cells(line)));
            if required > actual {
                extra.push((index, required - actual));
            }
        }
    }
    if let Some(old) = ui.data(|d| d.get_temp::<Cache>(key)) {
        if Arc::ptr_eq(&source, &old.source)
            && old.grid == lane.grid
            && old.step == lane.step
            && old.per_row == lane.per_row
            && old.ready == ready
            && old.extra == extra
        {
            return old.result;
        }
    }
    let mut result = egui::Galley {
        job: source.job.clone(),
        rows: Vec::with_capacity(track.lines.len()),
        rect: Rect::ZERO,
        mesh_bounds: Rect::NOTHING,
        num_vertices: 0,
        num_indices: 0,
        pixels_per_point: source.pixels_per_point,
        elided: false,
    };
    let mut next_extra = extra.iter().peekable();
    for (index, rows) in source
        .rows
        .split_inclusive(|row| row.ends_with_newline)
        .enumerate()
    {
        let line = track.lines.get(index);
        if let Some(line) = line.filter(|l| l.syllables > 0) {
            let pending;
            let (text, spans) = if let Some(verse) = track.meter.and_then(|a| a.line(index)) {
                (source.text(), verse.syllable_spans.as_slice())
            } else {
                let text = &source.text()[line.span.clone()];
                pending = pending_spans(ui, text);
                (text, pending.as_slice())
            };
            let mut glyphs = rows.iter().flat_map(|r| r.glyphs.iter().copied());
            for cells in lane.rows(spans.len()) {
                let mut row = Row {
                    section_index_at_start: rows[0].section_index_at_start,
                    glyphs: Vec::new(),
                    visuals: Default::default(),
                    rect: Rect::from_min_size(pos2(0., result.rect.bottom()), vec2(0., HEIGHT)),
                    ends_with_newline: cells.end == spans.len()
                        && rows.last().unwrap().ends_with_newline,
                };
                for c in cells {
                    let raw = &text[spans[c].clone()];
                    let first = row.glyphs.len();
                    row.glyphs.extend(glyphs.by_ref().take(raw.chars().count()));
                    place_cell(ui, &mut row, first, lane.slot(c).center(), raw, ready);
                }
                if let Some(first) = row.glyphs.first() {
                    row.section_index_at_start = first.section_index;
                    row.rect.min.x = first.pos.x;
                    row.rect.max.x = row.glyphs.last().unwrap().max_x();
                }
                row.visuals.glyph_vertex_range = 0..row.visuals.mesh.vertices.len();
                row.visuals.mesh_bounds = row.visuals.mesh.calc_bounds();
                push(&mut result, row);
            }
        } else {
            // Tags, blank paragraphs and text without Russian vowels still
            // use their normal shapes, line breaks and hit testing.
            for mut row in rows.iter().cloned() {
                let top = result.rect.bottom();
                let h = row.rect.height().max(HEIGHT);
                let dy = top + h * 0.5 - row.rect.center().y;
                let delta = vec2(
                    0.,
                    (dy * result.pixels_per_point).round() / result.pixels_per_point,
                );
                row.rect.min.y = top;
                row.rect.max.y = top + h;
                for glyph in &mut row.glyphs {
                    glyph.pos += delta;
                }
                row.visuals.mesh.translate(delta);
                row.visuals.mesh_bounds = row.visuals.mesh_bounds.translate(delta);
                push(&mut result, row);
            }
        }
        if let Some((_, bands)) = next_extra.next_if(|(at, _)| *at == index) {
            result.rect.max.y += *bands as f32 * HEIGHT;
        }
    }
    let result = Arc::new(result);
    ui.data_mut(|d| {
        d.insert_temp(
            key,
            Cache {
                source,
                grid: lane.grid.clone(),
                step: lane.step,
                per_row: lane.per_row,
                ready,
                extra,
                result: result.clone(),
            },
        )
    });
    result
}

fn push(result: &mut egui::Galley, row: Row) {
    result.rect = result.rect.union(row.rect);
    result.mesh_bounds = result.mesh_bounds.union(row.visuals.mesh_bounds);
    result.num_vertices += row.visuals.mesh.vertices.len();
    result.num_indices += row.visuals.mesh.indices.len();
    result.rows.push(row);
}

fn place_cell(ui: &egui::Ui, row: &mut Row, first: usize, x: f32, raw: &str, ready: bool) {
    let layout = syllable_layout(ui.painter(), raw.trim(), palette(ui).ink);
    let left = x - layout.size().x * 0.5;
    let y = row.rect.center().y + 5.;
    let origin = vec2(left, y - baseline::ascent(&layout));
    let mut letters = layout.rows.iter().flat_map(|r| &r.glyphs);
    let mut at = left;
    let leading = raw.chars().take_while(|ch| ch.is_whitespace()).count();
    for (i, g) in row.glyphs[first..].iter_mut().enumerate() {
        let glyph = if i < leading || g.chr == '\u{301}' {
            None
        } else {
            letters.next()
        };
        if let Some(shaped) = glyph {
            let section = g.section_index;
            let chr = g.chr;
            *g = Glyph {
                chr,
                section_index: section,
                pos: shaped.pos + origin,
                ..*shaped
            };
            at = g.max_x();
        } else {
            g.pos = pos2(at, y);
            g.advance_width = 0.;
        }
    }
    // Once analysis arrives, the usual meter painter draws the classified
    // syllables. Until then show neutral text in exactly the same positions.
    if !ready {
        for part in &layout.rows {
            let mut mesh = part.visuals.mesh.clone();
            mesh.translate(origin);
            row.visuals.mesh.append(mesh);
        }
    }
}

// Stanza gaps stop at a heading or a blank verse. Short lines get neutral,
// noninteractive slots only as far as the longest line in this stanza.
pub(super) fn stanza_widths(lines: &[core::LineInfo]) -> Vec<usize> {
    let mut widths = vec![0; lines.len()];
    for lines in lines.chunk_by(|a, b| a.syllables != 0 && b.syllables != 0) {
        let width = lines.iter().map(|l| l.syllables).max().unwrap_or(0);
        for line in lines {
            widths[line.index] = width;
        }
    }
    widths
}

struct Band {
    column: usize,
    rect: Rect,
    fill: Color32,
    active: bool,
}

pub(super) struct Bands {
    background: egui::layers::ShapeIdx,
    cells: Vec<Band>,
    pub hovered: Option<usize>,
    pub stanza_width: usize,
    pub active: bool,
}

impl Bands {
    pub fn begin(ui: &egui::Ui) -> Self {
        Self {
            background: ui.painter().add(Shape::Noop),
            cells: vec![],
            hovered: None,
            stanza_width: 0,
            active: false,
        }
    }

    pub fn add(&mut self, column: usize, rect: Rect, fill: Color32) {
        self.cells.push(Band {
            column,
            rect,
            fill,
            active: self.active,
        });
    }

    // Paint under both editors after hit-testing the last column. A pointer
    // in either text highlights matching syllable numbers in both of them.
    pub fn finish(&mut self, ui: &egui::Ui) {
        let colors = palette(ui);
        let mut shapes = Vec::with_capacity(self.cells.len());
        for cell in self.cells.drain(..) {
            let fill = colors.meter_band(cell.fill, cell.active, self.hovered == Some(cell.column));
            shapes.push(Shape::rect_filled(cell.rect, 0., fill));
        }
        ui.painter().set(self.background, Shape::Vec(shapes));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_wide_syllable_only_takes_space_on_its_own_wrap() {
        let widths = [38., 36., 44., 58., 64., 46., 60.];
        let mut lane = Lane::below(
            124.,
            widths.len(),
            AnalysisOptions {
                view: MeterView::Columns,
                ..AnalysisOptions::new_document()
            },
        );
        lane.grid.fit(&widths, lane.text_width, lane.per_row);
        assert_eq!(lane.rows(7).collect::<Vec<_>>(), [0..3, 3..5, 5..7]);
        assert_eq!(lane.rows(6).collect::<Vec<_>>(), [0..3, 3..5, 5..6]);
        assert_eq!(lane.row_count(0), 0);
        for row in lane.rows(widths.len()) {
            let mut left = 0.;
            for index in row {
                let slot = lane.slot(index);
                assert!(slot.min >= left && slot.max <= lane.text_width);
                assert!(slot.span() >= widths[index]);
                left = slot.max;
            }
        }
    }
}
