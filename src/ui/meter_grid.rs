//! Each text has a single editor. The scheme sits beside or below the text.
//! Both syllable views lay out the editor itself in editable syllable rows.
use super::{
    baseline, chrome, core, egui, formatter, meter, palette,
    storage::{AnalysisOptions, MeterView},
    stress, verse_font, Color32, FontId, PoetApp, RichText, Stroke,
};
use egui::{pos2, vec2, Align2, Rect, Shape};
use std::{borrow::Cow, sync::Arc};
mod columns;

const MISSED_BEAT: &str = "На сильной позиции безударный слог. В стихах это допустимо.";
const BAND: f32 = 31.;
const CELL_KEYS: &str = "Enter — перейти к слогу в тексте. Ctrl+Enter — выбрать ударение.";
const COUNTER: f32 = 44.;
const VIEWS: [(MeterView, &str, &str); 3] = [
    (MeterView::Scheme, "Схема", "Показать рисунок ударений рядом с текстом"),
    (MeterView::Syllables, "По слогам", "Разбить строки на слоги и редактировать текст прямо в них"),
    (MeterView::Columns, "Колонки", "Выровнять слоги по вертикали. Наведите на слог, чтобы сравнить эту позицию во всех строках."),
];

pub(super) fn focus_inset(tools: AnalysisOptions) -> f32 {
    12. + if tools.syllables { COUNTER } else { 0. }
}

#[derive(Clone, Copy)]
pub(super) struct Hit {
    pub cell: egui::Id,
    pub secondary: bool,
    pub line: usize,
    pub byte: usize,
    pub inspect_stress: bool,
}

/// Only the currently focused cell supplies a keyboard target. The editor,
/// search and other controls have independent focus IDs.
pub(super) fn focused_cell(ctx: &egui::Context) -> Option<Hit> {
    let id = ctx.memory(|m| m.focused())?;
    ctx.read_response(id)?;
    ctx.data(|data| data.get_temp::<Hit>(id))
}

#[cfg(test)]
pub(super) fn cell_id(ctx: &egui::Context, line: usize, column: usize) -> egui::Id {
    ctx.data(|data| data.get_temp::<egui::Id>("meter_grid_id".into()))
        .expect("draw the meter grid before addressing a cell")
        .with((line, column))
}

fn columns(line: &meter::Line, model: meter::Detection, feet: Option<usize>) -> usize {
    let required = match (model, feet) {
        (meter::Detection::Regular(m), Some(n)) => m.phase() + (n - 1) * m.period() + 1,
        _ => 0,
    };
    line.vowels.len().max(required)
}

fn caption(model: meter::Detection, feet: usize) -> String {
    match model {
        meter::Detection::Regular(m) => format!("{} · {}", m.name(), feet),
        _ => model.name().to_owned(),
    }
}

pub(super) struct Lane {
    pub text_width: f32,
    pub count_x: Option<f32>,
    x: f32,
    step: f32,
    grid: columns::Grid,
    per_row: usize,
    beside: bool,
    tools: AnalysisOptions,
}

impl Lane {
    pub fn solo(room: f32, longest: usize, tools: AnalysisOptions) -> Self {
        let room = room.max(120.);
        let beside = tools.meter && !tools.syllable_rows() && room >= 500.;
        let margin = if beside { (room * 0.42).floor() } else { 0. };
        let count = if tools.syllables {
            COUNTER
        } else if beside {
            16.
        } else {
            0.
        };
        let text_width = room - margin - count;
        let mut lane = Self::below(if beside { margin } else { text_width }, longest, tools);
        lane.text_width = text_width;
        lane.beside = beside;
        lane.x = if beside { text_width + count } else { 0. };
        let end = if tools.syllable_rows() {
            (lane.step * longest as f32).min(text_width)
        } else {
            text_width
        };
        lane.count_x = tools.syllables.then_some(end + count / 2.);
        lane
    }

    pub fn below(width: f32, longest: usize, tools: AnalysisOptions) -> Self {
        let (min, max) = match tools.view {
            MeterView::Scheme => (23., 54.),
            MeterView::Syllables | MeterView::Columns => (38., columns::MAX_STEP),
        };
        let slots = longest.clamp(1, ((width / min).floor() as usize).max(1));
        // A forced model can be longer than the longest typed line.
        let per_row = slots.max((width / max).floor() as usize);
        let step = (width / per_row as f32).min(max);
        Self {
            text_width: width,
            count_x: None,
            x: 0.,
            step,
            grid: columns::Grid::default(),
            per_row,
            beside: false,
            tools,
        }
    }

    fn extra(&self, cells: usize, rows: usize) -> f32 {
        let bands = cells.div_ceil(self.per_row);
        let shared = if self.beside { rows } else { 0 };
        bands.saturating_sub(shared) as f32 * BAND
    }

    // Reserve the same space while typing and waiting for dictionary results.
    // A forced model may add unfilled positions past the end of a short line.
    pub fn space(
        &self,
        ui: &egui::Ui,
        source: Arc<egui::Galley>,
        track: &Track<'_>,
    ) -> Arc<egui::Galley> {
        if self.tools.syllable_rows() {
            return columns::layout(ui, source, track, self, &[]);
        }
        let mut spaces = Vec::new();
        let mut line = 0;
        let mut rows = 0;
        if self.tools.meter {
            for (i, row) in source.rows.iter().enumerate() {
                rows += 1;
                if row.ends_with_newline || i + 1 == source.rows.len() {
                    let n = track
                        .meter
                        .and_then(|a| {
                            let verse = a.line(line)?;
                            let (model, feet) = a.row_model(verse, track.overrides);
                            Some(columns(verse, model, feet))
                        })
                        .unwrap_or_else(|| track.lines.get(line).map_or(0, |l| l.syllables));
                    let extra = self.extra(n, rows);
                    if extra > 0. {
                        spaces.push((i, extra));
                    }
                    rows = 0;
                    line += 1;
                }
            }
        }
        let id = ui.make_persistent_id(("rhythm_spacing", track.secondary));
        type Cached = (Arc<egui::Galley>, Vec<(usize, f32)>, Arc<egui::Galley>);
        if let Some((old, gaps, result)) = ui.data(|d| d.get_temp::<Cached>(id)) {
            if Arc::ptr_eq(&old, &source) && gaps == spaces {
                return result;
            }
        }
        let mut out = (*source).clone();
        // Let the font lay out glyphs, highlights and underlines at their
        // natural height. egui's fixed line_height pins glyphs to the top
        // and draws underlines at the bottom of the full line instead.
        let mut y = source.rect.top();
        let mut next = spaces.iter().peekable();
        out.mesh_bounds = Rect::NOTHING;
        let scale = source.pixels_per_point;
        for (i, row) in out.rows.iter_mut().enumerate() {
            let height = row.rect.height().max(40.);
            let shift = y + (height - row.rect.height()) * 0.5 - row.rect.top();
            let delta = vec2(0., (shift * scale).round() / scale);
            row.rect.min.y = y;
            y += height;
            row.rect.max.y = y;
            for glyph in &mut row.glyphs {
                glyph.pos += delta;
            }
            row.visuals.mesh.translate(delta);
            row.visuals.mesh_bounds = row.visuals.mesh_bounds.translate(delta);
            out.mesh_bounds = out.mesh_bounds.union(row.visuals.mesh_bounds);
            if let Some((_, height)) = next.next_if(|(at, _)| *at == i) {
                y += height;
            }
        }
        out.rect.max.y = y;
        let out = Arc::new(out);
        ui.data_mut(|d| d.insert_temp(id, (source, spaces, out.clone())));
        out
    }
}

#[derive(Clone, Copy)]
pub(super) struct Track<'a> {
    pub secondary: bool,
    pub lines: &'a [core::LineInfo],
    pub meter: Option<&'a meter::Analysis>,
    pub stress: Option<&'a stress::Analysis>,
    pub overrides: &'a [meter::Override],
    pub numbers: bool,
}

impl Track<'_> {
    fn cells(&self, line: &core::LineInfo) -> usize {
        if let Some(analysis) = self.meter.filter(|_| !self.overrides.is_empty()) {
            if let Some(verse) = analysis.line(line.index) {
                let (model, feet) = analysis.row_model(verse, self.overrides);
                return columns(verse, model, feet);
            }
        }
        line.syllables
    }

    pub fn longest(&self) -> usize {
        self.lines.iter().map(|l| self.cells(l)).max().unwrap_or(1)
    }
}

pub(super) struct Overlay {
    pub line: Option<usize>,
    pub secondary: bool,
    pub hit: Option<Hit>,
    pub count: Option<(bool, usize)>,
    pub stress: Option<(bool, usize, egui::Pos2)>,
    pub caret: Option<Rect>,
    pub pair: Option<[(std::ops::Range<usize>, Rect); 2]>,
    background: [egui::layers::ShapeIdx; 2],
    bands: columns::Bands,
}

impl Overlay {
    pub fn begin(ui: &egui::Ui, line: Option<usize>, secondary: bool) -> Self {
        Self {
            line,
            secondary,
            hit: None,
            count: None,
            stress: None,
            caret: None,
            pair: None,
            background: std::array::from_fn(|_| ui.painter().add(Shape::Noop)),
            bands: columns::Bands::begin(ui),
        }
    }

    pub fn show(
        &mut self,
        ui: &egui::Ui,
        output: &egui::text_edit::TextEditOutput,
        track: &Track<'_>,
        lane: &Lane,
    ) {
        let galley = &output.galley;
        let origin = output.galley_pos;
        let text = galley.text();
        let colors = palette(ui);
        let response = &output.response;
        if response.has_focus() || response.clicked() {
            self.secondary = track.secondary;
        }
        if self.secondary == track.secondary {
            let cursor = output.cursor_range.map(|r| r.primary).or_else(|| {
                output
                    .state
                    .cursor
                    .char_range()
                    .map(|r| galley.from_ccursor(r.primary))
            });
            if let Some(cursor) = cursor {
                let caret = galley.pos_from_cursor(&cursor).translate(origin.to_vec2());
                self.caret = Some(
                    if lane.tools.meter && !lane.beside && !lane.tools.syllable_rows() {
                        caret.with_max_y(caret.bottom() + BAND)
                    } else {
                        caret
                    },
                );
                let pc = cursor.pcursor;
                if response.has_focus() || self.line.is_none() {
                    self.line = Some(pc.paragraph);
                }
                let word = track
                    .lines
                    .get(pc.paragraph)
                    .filter(|l| !response.changed() && l.section.is_none())
                    .and_then(|l| text.get(l.span.clone()))
                    .and_then(|line| {
                        let at = core::char_to_byte(line, pc.offset);
                        stress::word_at(line, at).map(|span| &line[span])
                    })
                    .filter(|s| stress::needs_mark(s))
                    .map(stress::clean);
                ui.data_mut(|d| {
                    d.insert_temp(response.id.with("stress_anchor"), caret.left_top());
                    let id = response.id.with("stress_word");
                    if let Some(word) = word {
                        d.insert_temp(id, word);
                    } else {
                        d.remove::<String>(id);
                    }
                });
            }
        }
        let split = lane.tools.syllable_rows();
        let banded = lane.tools.columns();
        if lane.tools.stress && !split {
            super::written_accents(ui, galley, origin);
            if let Some(analysis) = track.stress.filter(|_| !response.changed()) {
                if let Some((start, _, pos)) =
                    super::paint_stresses(ui, galley, origin, response, analysis)
                {
                    if response.clicked() {
                        self.stress = Some((track.secondary, start, pos));
                    }
                }
            }
        }
        if response.changed() {
            if banded && !track.secondary {
                self.bands.finish(ui);
            }
            return;
        }
        let numbers = track
            .numbers
            .then(|| core::verse_numbers(text, track.lines));
        let counts = lane.count_x.map(|_| formatter::alignment::counts(text));
        let grid_id = response.id.with("inline_meter");
        #[cfg(test)]
        if !track.secondary {
            ui.data_mut(|d| d.insert_temp("meter_grid_id".into(), grid_id));
        }
        let clip = ui.clip_rect();
        let side = usize::from(track.secondary);
        let paired = self.pair.as_ref().map(|columns| &columns[side]);
        let widths = banded.then(|| columns::stanza_widths(track.lines));
        let mut highlight = Rect::NOTHING;
        let mut line = 0;
        let mut start = 0;
        for (end, last) in galley.rows.iter().enumerate() {
            if !last.ends_with_newline && end + 1 < galley.rows.len() {
                continue;
            }
            let first = &galley.rows[start];
            let index = line;
            start = end + 1;
            line += 1;
            let top = origin.y + first.rect.top();
            let bottom = origin.y
                + galley
                    .rows
                    .get(end + 1)
                    .map_or(galley.rect.bottom(), |r| r.rect.top());
            if top > clip.bottom() {
                break;
            }
            if bottom < clip.top() {
                continue;
            }
            let center = origin.y + first.rect.center().y;
            let active = paired.map_or(self.line == Some(index), |(rows, _)| rows.contains(&index));
            let ink = if active { colors.accent } else { colors.muted };
            if active
                && track
                    .lines
                    .get(index)
                    .is_some_and(|l| l.last_word.is_some())
            {
                let width = paired.map_or(clip, |(_, area)| *area).x_range();
                highlight = highlight.union(Rect::from_x_y_ranges(width, top..=bottom));
            }
            if let Some(number) = numbers
                .as_ref()
                .and_then(|v| v.get(index))
                .copied()
                .flatten()
            {
                let right = origin.x - 12.;
                let label =
                    ui.painter()
                        .layout_no_wrap(number.to_string(), FontId::proportional(12.), ink);
                let pos = pos2(
                    right - label.size().x,
                    origin.y + baseline::row_y(first) - baseline::ascent(&label),
                );
                if active {
                    ui.painter()
                        .circle_filled(pos2(pos.x - 5., center + 2.), 2., ink);
                }
                ui.painter().galley(pos, label, ink);
            }
            if let (Some(offset), Some(count)) = (
                lane.count_x,
                counts
                    .as_ref()
                    .and_then(|v| v.get(index))
                    .copied()
                    .flatten(),
            ) {
                let label = format!(
                    "{}{}",
                    if count.approximate { "≈" } else { "" },
                    count.value
                );
                let offset = if split && track.lines[index].syllables == 0 {
                    lane.text_width + COUNTER / 2.
                } else {
                    offset
                };
                let rect = Rect::from_center_size(
                    pos2(origin.x + offset, center),
                    vec2(COUNTER - 4., 29.),
                );
                let response =
                    ui.interact(rect, grid_id.with(("count", index)), egui::Sense::click());
                response.widget_info(|| {
                    egui::WidgetInfo::labeled(
                        egui::WidgetType::Button,
                        true,
                        format!("Строка {} · слогов {label}", index + 1),
                    )
                });
                if response.hovered() || response.has_focus() {
                    ui.painter().rect_filled(rect, 5., colors.hover);
                }
                ui.painter().text(
                    rect.center(),
                    Align2::CENTER_CENTER,
                    label,
                    FontId::proportional(14.),
                    ink,
                );
                if response
                    .on_hover_text(if count.approximate {
                        "Оценка по группам латинских гласных"
                    } else if split {
                        "Перейти к началу строки"
                    } else {
                        "Показать строку по слогам"
                    })
                    .clicked()
                {
                    self.count = Some((false, index));
                }
            }
            if let Some(widths) = &widths {
                let allocated = ((bottom - top) / columns::HEIGHT).round() as usize;
                self.bands.stanza_width = widths[index].min(lane.row_start(allocated));
            }
            self.bands.active = active;
            if let Some(analysis) = track.meter.filter(|_| lane.tools.meter) {
                if let Some(verse) = analysis.line(index) {
                    let y = if lane.beside || split {
                        center
                    } else {
                        origin.y + last.rect.bottom() + BAND / 2.
                    };
                    let point = pos2(origin.x + lane.x, y);
                    if let Some(hit) =
                        lane.paint(ui, point, (grid_id, galley), verse, track, &mut self.bands)
                    {
                        self.hit = Some(hit);
                    }
                }
            } else if banded && self.bands.stanza_width > 0 {
                let count = track.lines[index].syllables;
                for (band, cells) in lane.rows(self.bands.stanza_width).enumerate() {
                    let y = top + band as f32 * columns::HEIGHT;
                    for c in cells {
                        let slot = lane.slot(c);
                        let rect = Rect::from_min_size(
                            pos2(origin.x + slot.min + 1., y),
                            vec2(slot.span() - 2., columns::HEIGHT),
                        );
                        self.bands.add(
                            c,
                            rect,
                            if c < count {
                                colors.meter_weak
                            } else {
                                colors.meter_gap
                            },
                        );
                    }
                }
            }
        }
        if highlight.is_positive() {
            ui.painter().set(
                self.background[side],
                Shape::rect_filled(
                    highlight,
                    0.,
                    colors.canvas.lerp_to_gamma(colors.selection, 0.5),
                ),
            );
        }
        if banded && !track.secondary {
            self.bands.finish(ui);
        }
    }
}

fn syllable_layout(painter: &egui::Painter, text: &str, color: Color32) -> Arc<egui::Galley> {
    painter.layout_no_wrap(stress::clean(text), verse_font(), color)
}

fn paint_syllable(
    painter: &egui::Painter,
    rect: Rect,
    y: f32,
    text: &str,
    accent: Option<Stroke>,
    color: Color32,
) -> Rect {
    let mut mark = Rect::NOTHING;
    let layout = syllable_layout(painter, text, color);
    let origin = pos2(
        rect.center().x - layout.size().x * 0.5,
        y - baseline::ascent(&layout),
    );
    if let Some(stroke) = accent {
        if let Some(glyph) = layout
            .rows
            .iter()
            .flat_map(|row| &row.glyphs)
            .find(|g| stress::is_vowel(g.chr) && !matches!(g.chr, 'ё' | 'Ё'))
        {
            let start = pos2(
                origin.x + glyph.pos.x + glyph.advance_width * 0.48,
                origin.y + 3.0,
            );
            let end = start + vec2(2.4, -2.8);
            painter.line_segment([start, end], stroke);
            mark = Rect::from_center_size(start.lerp(end, 0.5), vec2(22., 14.));
        }
    }
    painter.galley(origin, layout, color);
    mark
}

// The same rhythm spacing is used in both cover columns. Wrap the cells rather
// than shrinking an entire song to fit its longest line.
impl Lane {
    fn paint(
        &self,
        ui: &egui::Ui,
        origin: egui::Pos2,
        grid: (egui::Id, &egui::Galley),
        line: &meter::Line,
        track: &Track<'_>,
        bands: &mut columns::Bands,
    ) -> Option<Hit> {
        let (grid_id, galley) = grid;
        let split = self.tools.syllable_rows();
        let banded = self.tools.columns();
        let height = if split { columns::HEIGHT } else { BAND };
        let colors = palette(ui);
        let (model, feet) = track.meter?.row_model(line, track.overrides);
        let count = columns(line, model, feet);
        let regular = match model {
            meter::Detection::Regular(m) => Some(m),
            _ => None,
        };
        let fit = match (regular, feet) {
            (Some(m), Some(_)) => Cow::Owned(meter::fit(line, m, feet)),
            (Some(m), None) => Cow::Borrowed(line.candidates.iter().find(|f| f.meter == m)?),
            (None, _) => Cow::Borrowed(line.candidates.first()?),
        };
        let text = galley.text();
        let label = caption(model, fit.feet);
        let body = ui.painter();
        let mut hit = None;
        for (band, cells) in self.rows(count.max(bands.stanza_width)).enumerate() {
            let y = origin.y + band as f32 * height;
            if y + height / 2. < ui.clip_rect().top() {
                continue;
            }
            if y - height / 2. > ui.clip_rect().bottom() {
                break;
            }
            let (first, end) = (cells.start, cells.end);
            let mut hovered_col = None;
            for c in first..end {
                let slot = self.slot(c);
                let point = pos2(origin.x + slot.center(), y);
                let rect = if split {
                    Rect::from_center_size(point, vec2(slot.span() - 2., height))
                } else {
                    Rect::from_center_size(point, vec2(slot.span() - 1., height - 2.))
                };
                if c >= count {
                    bands.add(c, rect, colors.meter_gap);
                    continue;
                }
                let expected = regular.is_some_and(|m| {
                    fit.expected
                        .get(c)
                        .copied()
                        .unwrap_or_else(|| m.strong(c, fit.feet))
                });
                let flexible = line.flexible(c);
                let actual = fit
                    .actual
                    .get(c)
                    .copied()
                    .flatten()
                    .filter(|_| !fit.uncertain[c]);
                let span = line.syllable_spans.get(c);
                let (color, meaning) = match (span, actual, expected, regular) {
                    (None, _, true, _) => (colors.accent, "Строка закончилась до сильной позиции"),
                    (None, _, _, _) => (colors.muted, "За концом строки"),
                    (_, _, _, _) if flexible => (
                        colors.muted,
                        "Односложное слово. Ударение зависит от чтения.",
                    ),
                    (_, None, _, _) => (colors.unresolved, "Ударение не определено"),
                    (_, Some(true), false, Some(_)) => (colors.extra, "Ударение на слабой позиции"),
                    (_, Some(false), true, _) => (colors.accent, MISSED_BEAT),
                    (_, Some(true), _, _) => (colors.beat, "Ударный слог"),
                    _ => (colors.muted, "Безударный слог"),
                };
                let response = ui.interact(
                    rect,
                    grid_id.with((line.index, c)),
                    if span.is_some() {
                        egui::Sense::click()
                    } else {
                        egui::Sense::hover()
                    },
                );
                if banded {
                    let fill = if color == colors.extra {
                        colors.meter_extra
                    } else if color == colors.accent {
                        colors.meter_missed
                    } else if expected || (regular.is_none() && actual == Some(true)) {
                        colors.meter_strong
                    } else {
                        colors.meter_weak
                    };
                    bands.add(c, rect, fill);
                    if response.hovered() || response.has_focus() {
                        bands.hovered = Some(c);
                        hovered_col = Some(c);
                    }
                }
                let syllable = span.map_or("", |s| text[s.clone()].trim());
                if let Some(span) = span {
                    let matches = search_match(galley, span, colors);
                    if let Some(active) = matches {
                        body.rect_filled(
                            rect,
                            4.,
                            if active {
                                colors.grid_match
                            } else {
                                colors.other_match
                            },
                        );
                        if active {
                            body.rect_stroke(
                                rect,
                                4.,
                                Stroke::new(1.0_f32, colors.grid_match_edge),
                                egui::StrokeKind::Inside,
                            );
                        }
                    } else if !banded && (response.hovered() || response.has_focus()) {
                        hovered_col = Some(c);
                        let fill = if color == colors.extra {
                            colors.meter_extra
                        } else if color == colors.accent {
                            colors.meter_missed
                        } else {
                            colors.meter_hover
                        };
                        body.rect_filled(rect, 4., fill);
                    }
                    response.widget_info(|| {
                        egui::WidgetInfo::labeled(
                            egui::WidgetType::Button,
                            ui.is_enabled(),
                            format!(
                                "Строка {} · {label} · слог {} · {syllable} · {meaning}",
                                line.index + 1,
                                c + 1
                            ),
                        )
                    });
                    ui.ctx().accesskit_node_builder(response.id, |node| {
                        node.set_description(if flexible {
                            "Enter — перейти к слогу в тексте."
                        } else {
                            CELL_KEYS
                        })
                    });
                    let target = Hit {
                        cell: response.id,
                        secondary: track.secondary,
                        line: line.index,
                        byte: line.vowels[c],
                        inspect_stress: response.secondary_clicked(),
                    };
                    if response.has_focus() {
                        ui.data_mut(|d| {
                            d.insert_temp(
                                response.id,
                                Hit {
                                    inspect_stress: true,
                                    ..target
                                },
                            )
                        });
                        body.rect_stroke(
                            rect,
                            4.,
                            Stroke::new(1.5_f32, colors.ink),
                            egui::StrokeKind::Inside,
                        );
                    }
                    if response.clicked() || response.secondary_clicked() {
                        hit = Some(target);
                    }
                }
                if banded && response.hovered() {
                    body.rect_stroke(
                        rect,
                        2.,
                        Stroke::new(1.0_f32, colors.beat),
                        egui::StrokeKind::Inside,
                    );
                }
                if span.is_none() {
                    body.circle_filled(point, 1.6, color);
                } else if self.tools.view == MeterView::Scheme {
                    beat(
                        body,
                        point,
                        if flexible { Some(expected) } else { actual },
                        color,
                    );
                } else {
                    let show_marks = self.tools.stress;
                    let token = track.stress.filter(|_| show_marks).and_then(|analysis| {
                        let byte = line.vowels[c];
                        let i = analysis.tokens.partition_point(|t| t.span.end <= byte);
                        analysis
                            .tokens
                            .get(i)
                            .filter(|t| t.span.contains(&byte) && t.vowels.len() > 1)
                    });
                    let accent = (actual == Some(true)).then(|| match token.map(|t| t.source) {
                        Some(stress::Source::Manual) => Stroke::new(1.8_f32, colors.manual),
                        Some(_) => Stroke::new(1.8_f32, colors.accent),
                        None => Stroke::new(1.3_f32, color),
                    });
                    let mut mark = paint_syllable(
                        &body.with_clip_rect(rect),
                        rect,
                        y + 5.,
                        syllable,
                        accent,
                        if color == colors.muted || (banded && color == colors.unresolved) {
                            colors.ink
                        } else {
                            color
                        },
                    );
                    if actual.is_none() && !flexible {
                        mark = body
                            .text(
                                rect.right_top() + vec2(-2., 0.),
                                Align2::RIGHT_TOP,
                                "?",
                                FontId::proportional(if show_marks { 12. } else { 10. }),
                                color,
                            )
                            .expand(3.);
                    }
                    if token
                        .is_some_and(|t| t.source == stress::Source::Manual && t.selected.is_none())
                    {
                        body.hline(
                            rect.x_range().shrink(6.),
                            y + 11.,
                            Stroke::new(1.5_f32, colors.manual),
                        );
                        mark =
                            Rect::from_center_size(point + vec2(0., 11.), vec2(rect.width(), 10.));
                    }
                    if token.is_some()
                        && response.clicked()
                        && response
                            .interact_pointer_pos()
                            .is_some_and(|p| mark.contains(p))
                    {
                        if let Some(target) = hit.as_mut() {
                            target.inspect_stress = true;
                        }
                    }
                }
                let missed = expected && (actual == Some(false) || span.is_none());
                if banded {
                    let strong = expected || (regular.is_none() && actual == Some(true));
                    if strong || color == colors.extra {
                        let x = rect.left() + 1.;
                        let marker = if missed {
                            colors.accent
                        } else if strong {
                            colors.beat
                        } else {
                            colors.extra
                        };
                        if missed {
                            body.circle_stroke(
                                pos2(x + 3., rect.top() + 6.),
                                2.5,
                                Stroke::new(1.4_f32, marker),
                            );
                        } else {
                            body.vline(x, rect.y_range().shrink(9.), Stroke::new(2.0_f32, marker));
                        }
                    }
                } else if missed {
                    body.circle_stroke(
                        point + vec2(0., if split { -13. } else { -10. }),
                        2.,
                        Stroke::new(1.2_f32, color),
                    );
                } else if regular.is_some() && !expected && actual == Some(true) {
                    let offset = if split {
                        vec2(-8., -13.)
                    } else {
                        vec2(0., -10.)
                    };
                    body.circle_filled(point + offset, 2., color);
                }
                let response = if span.is_some() {
                    response.on_hover_cursor(egui::CursorIcon::PointingHand)
                } else {
                    response
                };
                response.on_hover_ui(|ui| {
                    ui.label(format!(
                        "Строка {} · {} · слог {}  {}",
                        line.index + 1,
                        label,
                        c + 1,
                        syllable
                    ));
                    ui.label(meaning);
                    if span.is_some() {
                        ui.label("Щелчок или Enter — перейти к слогу");
                        if !flexible {
                            ui.label("Правый щелчок или Ctrl+Enter — ударение");
                        }
                    }
                });
            }
            if split {
                for word in line.word_columns(first..end) {
                    let hovered = hovered_col.is_some_and(|c| word.contains(&c));
                    if word.len() == 1 && !hovered {
                        continue;
                    }
                    let left = origin.x + self.slot(word.start.max(first)).min + 6.;
                    let right = origin.x + self.slot(word.end.min(end) - 1).max - 6.;
                    body.hline(
                        left..=right,
                        y + 14.,
                        Stroke::new(
                            1.3_f32,
                            if hovered {
                                colors.ink
                            } else {
                                colors.rhyme_line
                            },
                        ),
                    );
                }
            }
        }
        hit
    }
}

fn search_match(
    galley: &egui::Galley,
    span: &std::ops::Range<usize>,
    colors: &super::Palette,
) -> Option<bool> {
    let sections = &galley.job.sections;
    let start = sections.partition_point(|part| part.byte_range.end <= span.start);
    sections[start..]
        .iter()
        .take_while(|part| part.byte_range.start < span.end)
        .filter_map(|part| {
            let fill = part.format.background;
            (fill == colors.active_match || fill == colors.other_match)
                .then_some(fill == colors.active_match)
        })
        .max()
}

pub(super) fn beat(p: &egui::Painter, at: egui::Pos2, actual: Option<bool>, color: Color32) {
    match actual {
        Some(true) => {
            p.line_segment(
                [at - vec2(7., 0.), at + vec2(7., 0.)],
                Stroke::new(2.8_f32, color),
            );
        }
        Some(false) => {
            p.add(egui::epaint::CubicBezierShape::from_points_stroke(
                [
                    at + vec2(-6., -4.),
                    at + vec2(-6., 7.),
                    at + vec2(6., 7.),
                    at + vec2(6., -4.),
                ],
                false,
                Color32::TRANSPARENT,
                Stroke::new(1.4_f32, color),
            ));
        }
        None => {
            p.text(
                at,
                Align2::CENTER_CENTER,
                "?",
                FontId::proportional(15.),
                color,
            );
        }
    }
}

impl PoetApp {
    fn meter_caption(&self) -> Option<String> {
        let analysis = self.active_meter()?;
        let index = self.meter_line.unwrap_or(0);
        let verse = analysis
            .lines
            .iter()
            .find(|l| l.index >= index)
            .or_else(|| analysis.lines.last())?;
        let (model, feet) = analysis.row_model(verse, self.active_overrides());
        Some(match model {
            meter::Detection::Regular(m) => caption(
                model,
                feet.unwrap_or_else(|| {
                    verse
                        .candidates
                        .iter()
                        .find(|f| f.meter == m)
                        .map_or(0, |f| f.feet)
                }),
            ),
            meter::Detection::Mixed => "Смешанный".into(),
            meter::Detection::Insufficient => "Мало данных".into(),
            meter::Detection::Ambiguous => "Неоднозначно".into(),
        })
    }

    pub(super) fn analysis_width(&self, ui: &egui::Ui) -> f32 {
        let mut width = 0.;
        if self.editor_tab == super::EditorTab::Cover {
            width += self.cover_controls_width(ui);
        }
        if self.tools.meter {
            // Keep the model caption and the mode buttons steady while analyzing.
            width += 175.;
            width += chrome::button_width(ui, "Настройки размера");
            width += VIEWS
                .iter()
                .map(|(_, name, _)| chrome::button_width(ui, name))
                .sum::<f32>();
        }
        width
    }

    pub(super) fn analysis_controls(&mut self, ui: &mut egui::Ui, column: Rect) {
        let cover = self.editor_tab == super::EditorTab::Cover;
        let mut extra_row = cover;
        if self.tools.meter {
            let width = ui.available_width();
            let short = column.width() < 560.;
            let colors = palette(ui);
            let font = egui::TextStyle::Button.resolve(ui.style());
            let pad = ui.spacing().button_padding;
            let room = column.width() - super::LINE_NUMBER_GUTTER - pad.x - 12.;
            // Keep all three buttons in place when changing the presentation.
            let lane = Lane::solo(
                room,
                1,
                AnalysisOptions {
                    view: MeterView::Scheme,
                    ..self.tools
                },
            );
            baseline::controls(ui, false, |ui| {
                if short {
                    ui.spacing_mut().item_spacing.x = 4.;
                    ui.spacing_mut().button_padding.x = 5.;
                }
                let settings = if short {
                    "Настройки"
                } else {
                    "Настройки размера"
                };
                let modes = VIEWS
                    .iter()
                    .map(|(_, name, _)| chrome::button_width(ui, name))
                    .sum::<f32>();
                let required = modes + chrome::button_width(ui, settings);
                if cover && width >= self.cover_controls_width(ui) + required + 175. {
                    extra_row = false;
                    chrome::quiet_buttons(ui);
                    self.cover_controls(ui);
                    ui.add_space((ui.available_width() - required - 135.).max(8.));
                }
                if let Some(label) = self.meter_caption() {
                    let caption = RichText::new(&label).size(13.).color(colors.muted);
                    let w = ui
                        .painter()
                        .layout_no_wrap(label, FontId::proportional(13.), colors.muted)
                        .size()
                        .x;
                    if ui.available_width() >= required + w + 12. {
                        baseline::label(ui, caption, font.clone()).on_hover_text(
                            "Размер текущей строки. Настройте модель для строки или всей секции.",
                        );
                    }
                } else if self.stress_loading && ui.available_width() > required + 34. {
                    ui.spinner();
                }
                chrome::quiet_buttons(ui);
                ui.menu_button(settings, |ui| {
                    ui.spacing_mut().button_padding = pad;
                    self.meter_panel(ui);
                })
                .response
                .on_hover_text("Настройки размера");

                let mut left = ui.max_rect().right() - modes;
                if !cover && lane.beside {
                    let origin = column.left() + super::LINE_NUMBER_GUTTER;
                    left = left.min(origin + lane.x + 5.);
                    if let Some(x) = lane.count_x.filter(|_| !self.tools.syllable_rows()) {
                        let x = origin + x;
                        if x - 25. >= ui.cursor().left() && x + 21. <= left {
                            ui.painter().text(
                                pos2(x, ui.cursor().center().y),
                                Align2::CENTER_CENTER,
                                "Слоги",
                                FontId::proportional(12.),
                                colors.muted,
                            );
                        }
                    }
                }
                ui.add_space((left - ui.cursor().left()).max(0.));
                for (view, text, hint) in VIEWS {
                    let selected = self.tools.view == view;
                    let color = if selected { colors.ink } else { colors.muted };
                    let mut button = egui::Button::new(RichText::new(text).color(color))
                        .selected(selected)
                        .corner_radius(5.);
                    if selected {
                        button = button
                            .fill(colors.panel)
                            .stroke(Stroke::new(1.0_f32, colors.rule));
                    }
                    let response = ui.add(button).on_hover_text(hint);
                    if response.clicked() {
                        self.tools.view = view;
                        self.focus_mode.reveal_caret = true;
                        self.save_layout();
                        self.resume_typing(ui.ctx(), &response);
                    }
                }
            });
        }
        if extra_row {
            baseline::controls(ui, true, |ui| {
                super::chrome::quiet_buttons(ui);
                self.cover_controls(ui);
            });
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    fn test_context() -> egui::Context {
        let ctx = egui::Context::default();
        super::super::configure_style(&ctx);
        ctx
    }

    fn track<'a>(
        lines: &'a [core::LineInfo],
        meter: Option<&'a meter::Analysis>,
        overrides: &'a [meter::Override],
    ) -> Track<'a> {
        Track {
            lines,
            secondary: false,
            meter,
            overrides,
            stress: None,
            numbers: false,
        }
    }

    #[test]
    fn columns_preserve_glyphs_and_wrap_at_the_same_vowels_before_and_after_analysis() {
        let text = "[Куплет]\n  «Луна́, ещё луна́!»  \n\nДо реки\nAfter midnight\n";
        let lines = core::parse_lines(text);
        let analysis = meter::analyze(text, &stress::analyze(text, &[], None));
        let ctx = test_context();
        let _ = ctx.run(Default::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                let mut job = super::super::layout_poem(text, None, true);
                job.wrap.max_width = 128.;
                super::super::compact_written_accents(&mut job);
                let source = super::super::hanging::layout(ui, job);
                let lane = Lane::below(
                    128.,
                    6,
                    AnalysisOptions {
                        view: MeterView::Columns,
                        ..AnalysisOptions::new_document()
                    },
                );
                assert_eq!(lane.per_row, 3);
                let before = lane.space(ui, source.clone(), &track(&lines, None, &[]));
                let after = lane.space(ui, source, &track(&lines, Some(&analysis), &[]));
                for galley in [&before, &after] {
                    let mut raw = String::new();
                    for row in &galley.rows {
                        raw.extend(row.glyphs.iter().map(|g| g.chr));
                        if row.ends_with_newline {
                            raw.push('\n');
                        }
                    }
                    assert_eq!(raw, text);
                    assert_eq!(galley.text(), text);
                    for verse in &analysis.lines {
                        let mut y = 0.;
                        for (i, byte) in verse.vowels.iter().enumerate() {
                            let char_id = core::byte_to_char(text, *byte);
                            let caret = galley.pos_from_ccursor(egui::text::CCursor::new(char_id));
                            let left = lane.step * (i % 3) as f32;
                            if i == 0 {
                                y = caret.top();
                            }
                            assert_eq!(caret.top(), y + (i / 3) as f32 * columns::HEIGHT);
                            assert!(
                                (left..left + lane.step).contains(&caret.left()),
                                "{i}: {caret:?}"
                            );
                        }
                    }
                }
                for i in 0..=text.chars().count() {
                    let cc = egui::text::CCursor::new(i);
                    assert_eq!(before.pos_from_ccursor(cc), after.pos_from_ccursor(cc));
                }
            });
        });
    }

    #[test]
    fn syllable_views_keep_the_same_verse_metrics_before_and_after_analysis() {
        let text = "До реки";
        let lines = core::parse_lines(text);
        let analysis = meter::analyze(text, &stress::analyze(text, &[], None));
        let ctx = test_context();
        let _ = ctx.run(Default::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                let job = super::super::layout_poem(text, None, true);
                let source = super::super::hanging::layout(ui, job);
                for meter in [None, Some(&analysis)] {
                    for view in [MeterView::Columns, MeterView::Syllables, MeterView::Columns] {
                        let mut lane = lane(false);
                        lane.tools.view = view;
                        let g = lane.space(ui, source.clone(), &track(&lines, meter, &[]));
                        let expected =
                            ui.painter()
                                .layout_no_wrap("До".into(), verse_font(), palette(ui).ink);
                        let first = &g.rows[0].glyphs[0];
                        assert_eq!(
                            first.advance_width,
                            expected.rows[0].glyphs[0].advance_width
                        );
                        assert_eq!(first.pos.x, (lane.step - expected.size().x) * 0.5);
                    }
                }
            });
        });
    }

    fn lane(symbols: bool) -> Lane {
        Lane::below(
            480.,
            8,
            AnalysisOptions {
                view: if symbols {
                    MeterView::Scheme
                } else {
                    MeterView::Syllables
                },
                ..AnalysisOptions::new_document()
            },
        )
    }

    fn layout(
        ui: &egui::Ui,
        text: &str,
        analysis: Option<&meter::Analysis>,
        symbols: bool,
    ) -> Arc<egui::Galley> {
        let mut job = super::super::layout_poem(text, None, true);
        job.wrap.max_width = 480.;
        super::super::compact_written_accents(&mut job);
        let source = super::super::hanging::layout(ui, job);
        lane(symbols).space(ui, source, &track(&core::parse_lines(text), analysis, &[]))
    }

    fn draw_track(
        ui: &mut egui::Ui,
        text: &str,
        analysis: &meter::Analysis,
        overrides: &[meter::Override],
        symbols: bool,
    ) -> egui::Id {
        let mut view = Overlay::begin(ui, None, false);
        let mut value = text.to_owned();
        let mut layouter =
            |ui: &egui::Ui, value: &str, _: f32| layout(ui, value, Some(analysis), symbols);
        let output = super::super::multiline_input(ui, &mut value)
            .frame(false)
            .layouter(&mut layouter)
            .show(ui);
        view.show(
            ui,
            &output,
            &track(&core::parse_lines(text), Some(analysis), overrides),
            &lane(symbols),
        );
        output.response.id.with("inline_meter")
    }

    #[test]
    fn search_keeps_all_syllable_colors_legible_and_marks_only_the_active_match() {
        fn luminance(color: Color32) -> f32 {
            let linear = egui::Rgba::from(color);
            linear.r() * 0.2126 + linear.g() * 0.7152 + linear.b() * 0.0722
        }

        let text = "Ветром\nВетром";
        for light in [false, true] {
            let ctx = test_context();
            crate::ui::theme::apply(&ctx, light);
            let colors = crate::ui::colors_for(&ctx);
            let _ = ctx.run(Default::default(), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    let mut job = egui::text::LayoutJob::default();
                    for (word, background) in [
                        ("Ветром\n", colors.other_match),
                        ("Ветром", colors.active_match),
                    ] {
                        let format = egui::TextFormat {
                            line_height: Some(38.),
                            background,
                            color: colors.match_text,
                            ..Default::default()
                        };
                        job.append(word, 0.0, format);
                    }
                    let grid = ui.fonts(|f| f.layout_job(job));
                    for (i, fill) in [colors.other_match, colors.grid_match]
                        .into_iter()
                        .enumerate()
                    {
                        let span = if i == 0 {
                            0.."Вет".len()
                        } else {
                            text.rfind("Вет").unwrap()..text.len()
                        };
                        assert_eq!(search_match(&grid, &span, colors), Some(i == 1));
                        for color in [
                            colors.beat,
                            colors.extra,
                            colors.muted,
                            colors.accent,
                            colors.ink,
                        ] {
                            let x = luminance(color) + 0.05;
                            let y = luminance(fill) + 0.05;
                            let ratio = x.max(y) / x.min(y);
                            assert!(ratio >= 4.5, "{color:?} on {fill:?}: {ratio}");
                        }
                    }
                });
            });
        }
    }

    #[test]
    fn keyboard_target_follows_cell_focus_in_both_views() {
        let text = "[Куплет]\nМоя луна";
        let analysis = meter::analyze(text, &stress::analyze(text, &[], None));
        for symbols in [false, true] {
            let ctx = test_context();
            ctx.enable_accesskit();
            let draw = || {
                ctx.run(Default::default(), |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        draw_track(ui, text, &analysis, &[], symbols);
                    });
                })
            };
            let _ = draw();
            let id = cell_id(&ctx, 1, 2);
            ctx.memory_mut(|m| m.request_focus(id));
            let output = draw();
            let hit = focused_cell(&ctx).unwrap();
            assert_eq!((hit.line, hit.byte), (1, text.rfind('у').unwrap()));
            assert!(hit.inspect_stress);
            let tree = output.platform_output.accesskit_update.unwrap();
            assert!(tree
                .nodes
                .iter()
                .any(|(node_id, node)| *node_id == tree.focus
                    && node.description() == Some(CELL_KEYS)));
            ctx.memory_mut(|m| m.request_focus("rhyme_anchor".into()));
            assert!(focused_cell(&ctx).is_none());
        }
    }

    #[test]
    fn word_lines_span_their_own_cells_and_light_up_together() {
        let text = "И луна́ сия́ет";
        let analysis = meter::analyze(text, &stress::analyze(text, &[], None));
        let ctx = test_context();
        let mut cells = Vec::new();
        for hovered in [None, Some(1usize), Some(2usize)] {
            let mut input = egui::RawInput::default();
            if let Some(c) = hovered {
                input.events.push(egui::Event::PointerMoved(cells[c]));
            }
            let output = ctx.run(input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    let grid = draw_track(ui, text, &analysis, &[], false);
                    cells = (0..6usize)
                        .map(|c| {
                            ctx.read_response(grid.with((0usize, c)))
                                .unwrap()
                                .rect
                                .center()
                        })
                        .collect();
                });
            });
            let lines: Vec<_> = output
                .shapes
                .iter()
                .filter_map(|s| match &s.shape {
                    Shape::LineSegment {
                        points: [a, b],
                        stroke,
                    } if a.y == b.y => Some((a.x..=b.x, stroke.color)),
                    _ => None,
                })
                .collect();
            assert_eq!(lines.len(), 2);
            for (i, expected) in [1..3, 3..6].into_iter().enumerate() {
                for (col, center) in cells.iter().enumerate() {
                    assert_eq!(lines[i].0.contains(&center.x), expected.contains(&col));
                }
                assert_eq!(
                    lines[i].1 == crate::ui::theme::DARK.ink,
                    i == 0 && hovered.is_some()
                );
            }
        }
    }

    #[test]
    fn analysis_never_replaces_text_or_moves_the_caret_out_of_its_glyph() {
        let text = "[Куплет]\n«Моя́ луна́»\n\n---\nИ в шу́тку…";
        let analysis = meter::analyze(text, &stress::analyze(text, &[], None));
        let ctx = test_context();
        let _ = ctx.run(Default::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                let pending = layout(ui, text, None, false);
                let compact = layout(ui, text, Some(&analysis), false);
                let scheme = layout(ui, text, Some(&analysis), true);
                assert_eq!(compact.text(), text);
                assert_eq!(compact.rows.len(), 5);
                assert!(!compact.rows[0].visuals.glyph_vertex_range.is_empty());
                assert!(!compact.rows[3].visuals.glyph_vertex_range.is_empty());
                for line in &analysis.lines {
                    let i = line.index;
                    // The classified syllable painter draws the verse once. The editor
                    // retains all its logical glyphs for selection and hit testing.
                    assert!(compact.rows[i].visuals.glyph_vertex_range.is_empty());
                    assert_eq!(compact.rows[i].glyphs.len(), scheme.rows[i].glyphs.len());
                    assert!(!pending.rows[i].visuals.glyph_vertex_range.is_empty());
                    assert!(!scheme.rows[i].visuals.glyph_vertex_range.is_empty());
                    assert_eq!(pending.rows[i].rect, compact.rows[i].rect);
                    assert_eq!(compact.rows[i].rect.height(), columns::HEIGHT);
                    assert!(scheme.rows[i].rect.top() >= compact.rows[i].rect.top());
                    for &byte in &line.vowels {
                        let at = crate::core::byte_to_char(text, byte);
                        let cursor = compact.pos_from_ccursor(egui::text::CCursor::new(at));
                        assert_eq!(
                            cursor,
                            pending.pos_from_ccursor(egui::text::CCursor::new(at))
                        );
                        assert_eq!(
                            compact
                                .cursor_from_pos(cursor.center().to_vec2())
                                .ccursor
                                .index,
                            at
                        );
                    }
                }
            });
        });
    }

    #[test]
    fn forced_feet_wrap_inside_both_margins_and_columns() {
        let text = "Луна́";
        let lines = core::parse_lines(text);
        let analysis = meter::analyze(text, &stress::analyze(text, &[], None));
        let overrides = [meter::Override {
            scope: meter::Scope::Section,
            start: 0,
            guard: None,
            choice: meter::Choice::Regular(meter::Meter::Iamb),
            feet: Some(9),
        }];
        let track = track(&lines, Some(&analysis), &overrides);
        let ctx = test_context();
        let _ = ctx.run(Default::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                let mut job = super::super::layout_poem(text, None, true);
                super::super::compact_written_accents(&mut job);
                let source = super::super::hanging::layout(ui, job);
                for view in [MeterView::Scheme, MeterView::Syllables, MeterView::Columns] {
                    let tools = AnalysisOptions {
                        view,
                        ..AnalysisOptions::new_document()
                    };
                    for width in [109., 151.25, 305., 480., 648.] {
                        for (lane, total) in [
                            (Lane::below(width, 2, tools), width),
                            (Lane::solo(width + 500., 2, tools), width + 500.),
                        ] {
                            let room = if lane.beside {
                                total - lane.x
                            } else {
                                lane.text_width
                            };
                            assert!(lane.step * lane.per_row as f32 <= room + 0.001);
                            let layout = lane.space(ui, source.clone(), &track);
                            let rows = 18_usize.div_ceil(lane.per_row);
                            let expected_height = if tools.syllable_rows() {
                                columns::HEIGHT * rows as f32
                            } else {
                                layout.rows[0].rect.height()
                                    + BAND * (rows - usize::from(lane.beside)) as f32
                            };
                            assert_eq!(layout.rect.height(), expected_height);
                        }
                    }
                }
            });
        });
    }

    #[test]
    fn only_forced_models_extend_the_row_and_only_missed_beats_get_rings() {
        let text = "Луна́ луна́\nЛуна́\n\nМа́ма\n[Припев]\nЛуна́";
        let analysis = meter::analyze(text, &stress::analyze(text, &[], None));
        let iamb = meter::Override {
            scope: meter::Scope::Section,
            start: 0,
            guard: None,
            choice: meter::Choice::Regular(meter::Meter::Iamb),
            feet: None,
        };
        let chorus = meter::Override {
            start: text.find("[Припев]").unwrap(),
            guard: Some("[Припев]".into()),
            feet: Some(2),
            ..iamb.clone()
        };
        let overrides = [iamb, chorus];
        let ctx = test_context();
        let output = ctx.run(Default::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                let grid = draw_track(ui, text, &analysis, &overrides, false);
                assert!(ctx.read_response(grid.with((1usize, 3usize))).is_none());
                assert!(ctx.read_response(grid.with((5usize, 3usize))).is_some());
            });
        });
        // One unstressed beat in “Ма́ма” and one beyond the forced two-foot line.
        let gaps = output
            .shapes
            .iter()
            .filter(|s| matches!(&s.shape, Shape::Circle(circle) if circle.stroke.color == crate::ui::theme::DARK.accent))
            .count();
        assert_eq!(gaps, 2);
    }

    #[test]
    fn both_inline_views_focus_the_same_vowel_and_accept_typing() {
        for (symbols, secondary) in [(false, false), (true, false), (false, true)] {
            let original = "[Куплет]\n«Моя́ луна́»\nЕщё строка.";
            let mut text = original.to_owned();
            let analysis = meter::analyze(&text, &stress::analyze(&text, &[], None));
            let ctx = test_context();
            let expected = analysis.lines[0].vowels[2];
            let mut cell = egui::Pos2::ZERO;
            let mut clicked = None;
            let mut cursor = None;
            for step in 0..5 {
                let mut input = egui::RawInput::default();
                if step == 2 || step == 3 {
                    input.events.push(egui::Event::PointerMoved(cell));
                    input.events.push(egui::Event::PointerButton {
                        pos: cell,
                        button: if secondary {
                            egui::PointerButton::Secondary
                        } else {
                            egui::PointerButton::Primary
                        },
                        pressed: step == 2,
                        modifiers: egui::Modifiers::NONE,
                    });
                } else if step == 4 {
                    input.events.push(egui::Event::Text("ж".into()));
                }
                let _ = ctx.run(input, |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        let id = ui.make_persistent_id("poem_text");
                        if let Some(byte) = cursor.take() {
                            super::super::focus_poem_cursor(
                                ctx,
                                id,
                                crate::core::byte_to_char(&text, byte),
                            );
                        }
                        let mut layouter = |ui: &egui::Ui, value: &str, _: f32| {
                            layout(ui, value, (value == original).then_some(&analysis), symbols)
                        };
                        let mut view = Overlay::begin(ui, None, false);
                        let edit = super::super::multiline_input(ui, &mut text)
                            .id(id)
                            .layouter(&mut layouter)
                            .show(ui);
                        if !edit.response.changed() {
                            view.show(
                                ui,
                                &edit,
                                &track(&core::parse_lines(&text), Some(&analysis), &[]),
                                &lane(symbols),
                            );
                            if let Some(hit) = view.hit {
                                assert_eq!(hit.inspect_stress, secondary);
                                clicked = Some(hit.byte);
                                cursor = clicked;
                            }
                            let cell_id = cell_id(ctx, 1, 2);
                            cell = ctx.read_response(cell_id).unwrap().rect.center();
                        }
                    });
                });
            }
            assert_eq!(clicked, Some(expected));
            assert!(text[expected..].starts_with("жу"), "{text}");
        }
    }
}
