use super::{
    baseline, egui, meter, stress, Color32, FontId, RichText, Stroke, ACCENT, CANVAS, INK, MUTED,
};
use egui::{pos2, vec2, Align2, Rect, Shape};
use std::{borrow::Cow, sync::Arc};

const BEAT: Color32 = Color32::from_rgb(131, 210, 199);
const EXTRA: Color32 = Color32::from_rgb(255, 157, 147);
const MISSED_BEAT: &str = "По размеру здесь ожидается ударение, но слог безударный.";
pub(super) const VERSE_HEIGHT: f32 = 72.0;
const SYLLABLE_HEIGHT: f32 = 38.0;
const SYLLABLE_SIZE: f32 = 16.0;
const ROW: f32 = 32.0;

pub(super) enum View {
    Symbols,
    Syllables(egui::layers::ShapeIdx),
}

impl View {
    // Reserve space behind the editor so the bands never tint text, selections or the caret.
    pub(super) fn begin(ui: &egui::Ui, symbols: bool) -> Self {
        if symbols {
            Self::Symbols
        } else {
            Self::Syllables(ui.painter().add(Shape::Noop))
        }
    }
}

fn column_width(ui: &egui::Ui) -> f32 {
    // Reserve the line numbers and try to fit nine syllables at a readable size.
    ((ui.clip_rect().width() - super::LINE_NUMBER_GUTTER - ui.spacing().button_padding.x) / 9.0)
        .floor()
        .clamp(42.0, 60.0)
}

/// Keep TextEdit's original character indices, but place its caret and selection
/// in the cells. Only analyzed rows get their lettering from paint_syllable.
pub(super) fn layout_syllables(
    ui: &egui::Ui,
    mut job: egui::text::LayoutJob,
    analysis: Option<&meter::Analysis>,
) -> Arc<egui::Galley> {
    for part in &mut job.sections {
        if part.format.line_height == Some(VERSE_HEIGHT) {
            part.format.line_height = Some(SYLLABLE_HEIGHT);
            if analysis.is_some() && part.format.color != Color32::TRANSPARENT {
                part.format.font_id = FontId::proportional(SYLLABLE_SIZE);
            }
        }
    }
    let source = super::hanging::layout(ui, job);
    // While a new edit is being analyzed, keep one editable line at the same height.
    let Some(analysis) = analysis else {
        return source;
    };
    let width = column_width(ui);
    let id = ui.make_persistent_id("syllable_layout");
    type Cached = (Arc<egui::Galley>, f32, Arc<egui::Galley>);
    if let Some((previous, w, result)) = ui.data(|data| data.get_temp::<Cached>(id)) {
        if w == width && Arc::ptr_eq(&source, &previous) {
            return result;
        }
    }
    let mut result = (*source).clone();
    // The hidden editor glyphs, gutter, caption and even shrunken syllables
    // share the baseline of a full-size syllable centered in the cell.
    let offset = baseline::from_center(ui, FontId::proportional(SYLLABLE_SIZE)) + 1.0;
    for line in &analysis.lines {
        let row = &mut result.rows[line.index];
        let y = row.rect.center().y + offset;
        row.visuals = Default::default();
        let mut first = 0;
        for (col, span) in line.syllable_spans.iter().enumerate() {
            let raw = &source.text()[span.clone()];
            let end = first + raw.chars().count();
            let letters = &mut row.glyphs[first..end];
            first = end;
            let start = letters.iter().position(|g| !g.chr.is_whitespace()).unwrap();
            let last = letters
                .iter()
                .rposition(|g| !g.chr.is_whitespace())
                .unwrap();
            let x = letters[start].pos.x;
            let length = letters[last].max_x() - x;
            let scale = ((width - 10.0) / length).min(1.0);
            let left = col as f32 * width;
            let offset = left + (width - length * scale) * 0.5;
            for glyph in letters {
                glyph.pos.y = y;
                glyph.pos.x = (offset + (glyph.pos.x - x) * scale).clamp(left, left + width);
                glyph.advance_width *= scale;
                // Preserve search matches and the selected rhyme behind the new lettering.
                let bg = source.job.sections[glyph.section_index as usize]
                    .format
                    .background;
                if bg != Color32::TRANSPARENT {
                    let highlight =
                        Rect::from_x_y_ranges(glyph.pos.x..=glyph.max_x(), row.rect.y_range());
                    row.visuals.mesh.add_colored_rect(highlight, bg);
                }
            }
        }
        row.rect.min.x = row.glyphs[0].pos.x;
        row.rect.max.x = row.glyphs.last().unwrap().max_x();
        row.visuals.glyph_index_start = row.visuals.mesh.indices.len();
        row.visuals.mesh_bounds = row.visuals.mesh.calc_bounds();
    }
    result.rect.max.x = result
        .rows
        .iter()
        .map(|r| r.rect.right())
        .fold(0.0, f32::max);
    result.mesh_bounds = result.rows.iter().fold(Rect::NOTHING, |bounds, row| {
        bounds.union(row.visuals.mesh_bounds)
    });
    result.num_vertices = result
        .rows
        .iter()
        .map(|r| r.visuals.mesh.vertices.len())
        .sum();
    result.num_indices = result
        .rows
        .iter()
        .map(|r| r.visuals.mesh.indices.len())
        .sum();
    let result = Arc::new(result);
    ui.data_mut(|data| data.insert_temp(id, (source, width, result.clone())));
    result
}

pub(super) struct Hit {
    pub line: usize,
    pub byte: usize,
    pub inspect_stress: bool,
}

fn columns(line: &meter::Line, model: meter::Detection, feet: Option<usize>) -> usize {
    let required = match (model, feet) {
        (meter::Detection::Regular(m), Some(n)) => m.phase() + (n - 1) * m.period() + 1,
        _ => 0,
    };
    line.vowels.len().max(required)
}

fn paint_marker(body: &egui::Painter, rect: Rect, color: Color32) {
    let rail = Rect::from_min_size(rect.min, vec2(3.0, rect.height()));
    if color == ACCENT {
        let center = rail.center();
        body.rect_filled(rail.with_max_y(center.y - 6.0), 0.0, ACCENT);
        body.rect_filled(rail.with_min_y(center.y + 6.0), 0.0, ACCENT);
        body.circle_stroke(center, 3.0, Stroke::new(1.5_f32, ACCENT));
    } else {
        body.rect_filled(rail, 0.0, color);
    }
}

fn paint_syllable(
    painter: &egui::Painter,
    rect: Rect,
    y: f32,
    text: &str,
    stressed: bool,
    color: Color32,
) {
    let clean = stress::clean(text);
    let mut layout = painter.layout_no_wrap(clean, FontId::proportional(SYLLABLE_SIZE), color);
    if layout.size().x > rect.width() - 6.0 {
        let font_size = (SYLLABLE_SIZE * (rect.width() - 6.0) / layout.size().x).max(11.0);
        let mut job = egui::text::LayoutJob::simple_singleline(
            layout.text().into(),
            FontId::proportional(font_size),
            color,
        );
        // Leave room for rounding after shrinking, especially for spans like “в шут”.
        job.wrap.max_width = rect.width() - 2.0;
        job.wrap.break_anywhere = true;
        job.wrap.max_rows = 1;
        layout = painter.layout_job(job);
    }
    let origin = pos2(
        rect.center().x - layout.size().x * 0.5,
        y - baseline::ascent(&layout),
    );
    if stressed {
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
            painter.line_segment(
                [start, start + vec2(2.4, -2.8)],
                Stroke::new(1.3_f32, color),
            );
        }
    }
    painter.galley(origin, layout, color);
}

/// Syllables occupy the verse row itself. Symbols still sit below the poem.
pub(super) fn show(
    ui: &mut egui::Ui,
    galley: &egui::Galley,
    origin: egui::Pos2,
    text: &str,
    analysis: &meter::Analysis,
    overrides: &[meter::Override],
    view: View,
) -> Option<Hit> {
    let symbols = matches!(view, View::Symbols);
    let mut bands = Vec::new();
    let left = if symbols {
        origin.x + super::hanging::left_margin(galley, f32::INFINITY)
    } else {
        origin.x
    };
    let body_clip = ui.clip_rect();
    let width = if symbols { 34.0 } else { column_width(ui) };
    let body = ui.painter().clone();
    let grid_id = ui.make_persistent_id("inline_meter");
    let first_col = ((body_clip.left() - left) / width).floor().max(0.0) as usize;
    let end_col = ((body_clip.right() - left) / width).ceil().max(0.0) as usize;
    let mut hit = None;
    let mut right = origin.x;
    // Stop the stripes at headings and blank lines.
    let rows = analysis
        .lines
        .chunk_by(|a, b| a.index + 1 == b.index)
        .flat_map(|stanza| {
            let cols = if symbols {
                0
            } else {
                stanza
                    .iter()
                    .map(|line| line.vowels.len())
                    .max()
                    .unwrap_or(0)
            };
            stanza.iter().map(move |line| (line, cols))
        });
    for (line, stanza_width) in rows {
        let Some(row) = galley.rows.get(line.index) else {
            continue;
        };
        let (model, feet) = analysis.row_model(line, overrides);
        let count = columns(line, model, feet);
        right = right.max(left + count as f32 * width);
        let top = origin.y + row.rect.top();
        let bottom = origin.y + row.rect.bottom();
        if top > body_clip.bottom() || bottom < body_clip.top() {
            continue;
        }
        let regular = if let meter::Detection::Regular(m) = model {
            Some(m)
        } else {
            None
        };
        let fit = match (regular, feet) {
            (Some(m), Some(_)) => Cow::Owned(meter::fit(line, m, feet)),
            (Some(m), None) => {
                Cow::Borrowed(line.candidates.iter().find(|f| f.meter == m).unwrap())
            }
            (None, _) => Cow::Borrowed(&line.candidates[0]),
        };
        let label = match model {
            meter::Detection::Regular(m) => format!("{} · {}", m.name(), fit.feet),
            _ => model.name().to_owned(),
        };
        let y = origin.y + baseline::row_y(row);
        let label_x = if symbols {
            origin.x + row.rect.right() + 16.0
        } else {
            left + count.max(stanza_width) as f32 * width + 12.0
        };
        let caption = body.layout_no_wrap(label.clone(), FontId::proportional(12.0), MUTED);
        let room = body_clip.width() - (label_x - ui.min_rect().left()) - 6.0;
        if symbols || caption.size().x <= room {
            let pos = pos2(label_x, y - baseline::ascent(&caption));
            body.galley(pos, caption, MUTED);
        }
        let mut hovered_col = None;
        for c in first_col..end_col.min(count.max(stanza_width)) {
            let foot_start =
                regular.is_some_and(|m| c > 0 && c % m.period() == 0 && c < fit.feet * m.period());
            let x = left + c as f32 * width;
            let band = Rect::from_x_y_ranges(x + 1.0..=x + width - 1.0, top..=bottom);
            let rect = if symbols {
                Rect::from_min_size(pos2(x, top + 27.0), vec2(width, ROW)).shrink2(vec2(1.0, 1.5))
            } else {
                band
            };
            if c >= count {
                // A shorter line leaves empty space without a warning or a click target.
                bands.push(Shape::rect_filled(band, 0.0, Color32::from_rgb(28, 35, 40)));
                continue;
            }
            let strong = regular.is_some_and(|m| {
                fit.expected
                    .get(c)
                    .copied()
                    .unwrap_or_else(|| m.strong(c, fit.feet))
            });
            let actual = fit
                .actual
                .get(c)
                .copied()
                .flatten()
                .filter(|_| !fit.uncertain[c]);
            let span = line.syllable_spans.get(c);
            let (symbol, color, meaning) = match (span, actual, strong, regular) {
                (None, _, true, _) => ("·", ACCENT, "Строка закончилась до сильной позиции"),
                (None, _, _, _) => ("·", MUTED, "За концом строки"),
                (_, None, _, _) => ("?", MUTED, "Ударение не определено"),
                (_, Some(true), false, Some(_)) => ("—", EXTRA, "Ударение на слабой позиции"),
                (_, Some(false), true, _) => ("∪", ACCENT, MISSED_BEAT),
                (_, Some(true), _, _) => ("—", BEAT, "Ударный слог"),
                _ => ("∪", INK, "Безударный слог"),
            };
            let response = ui.interact(
                // Include the entire ring on the leading edge of a missed beat.
                if !symbols && color == ACCENT {
                    rect.with_min_x(x - 1.0)
                } else {
                    rect
                }
                .intersect(body_clip),
                grid_id.with((line.index, c)),
                if span.is_some() {
                    egui::Sense::click()
                } else {
                    egui::Sense::hover()
                },
            );
            let fill = if color == EXTRA {
                Color32::from_rgb(68, 45, 50)
            } else if color == ACCENT {
                Color32::from_rgb(65, 54, 40)
            } else if strong {
                Color32::from_rgb(35, 61, 66)
            } else {
                Color32::from_rgb(34, 45, 60)
            };
            let marked = !symbols && (strong || color == EXTRA);
            if symbols {
                let fill = if response.hovered() {
                    Color32::from_rgb(57, 71, 84)
                } else {
                    fill
                };
                body.rect_filled(rect, 3.0, fill);
                if strong {
                    body.hline(
                        rect.x_range().shrink(3.0),
                        rect.top() + 1.0,
                        Stroke::new(2.0_f32, BEAT),
                    );
                }
            } else {
                let tint = if response.hovered() {
                    hovered_col = Some(c);
                    fill.lerp_to_gamma(INK, 0.13)
                } else {
                    fill.lerp_to_gamma(CANVAS, 0.1)
                };
                bands.push(Shape::rect_filled(band, 0.0, tint));
                if marked {
                    paint_marker(
                        &body,
                        rect.shrink2(vec2(0.0, 6.0)),
                        if color == MUTED { BEAT } else { color },
                    );
                }
            }
            if foot_start && !marked {
                let divider = if symbols {
                    MUTED
                } else {
                    MUTED.gamma_multiply(0.4)
                };
                body.vline(
                    rect.left() - 1.0,
                    rect.y_range().shrink(2.0),
                    Stroke::new(1.0_f32, divider),
                );
            }
            let syllable = span.map_or("", |s| text[s.clone()].trim());
            if symbols || span.is_none() {
                body.text(
                    rect.center(),
                    Align2::CENTER_CENTER,
                    symbol,
                    FontId::monospace(16.0),
                    color,
                );
            } else {
                let content = rect.shrink2(vec2(1.5, 0.0));
                paint_syllable(
                    &body.with_clip_rect(content),
                    content,
                    y,
                    syllable,
                    actual == Some(true),
                    color,
                );
            }
            if !symbols && actual.is_none() && span.is_some() {
                body.text(
                    rect.right_top() + vec2(-3.0, 1.0),
                    Align2::RIGHT_TOP,
                    "?",
                    FontId::monospace(9.0),
                    MUTED,
                );
            }
            let response = if span.is_some() {
                response.on_hover_cursor(egui::CursorIcon::PointingHand)
            } else {
                response
            };
            let response = response.on_hover_ui(|ui| {
                ui.label(format!(
                    "Строка {} · {} · слог {}  {}",
                    line.index + 1,
                    label,
                    c + 1,
                    syllable
                ));
                ui.label(meaning);
                if span.is_some() {
                    ui.label("Щелчок — курсор в тексте · правый щелчок — ударение");
                }
            });
            if span.is_some() && (response.clicked() || response.secondary_clicked()) {
                hit = Some(Hit {
                    line: line.index,
                    byte: line.vowels[c],
                    inspect_stress: response.secondary_clicked(),
                });
            }
        }
        if !symbols {
            // The gap between strokes marks the word break without shifting any column.
            let inset = width * 0.25;
            for word in line.word_columns(first_col..end_col) {
                let hovered = hovered_col.is_some_and(|c| word.contains(&c));
                if word.len() == 1 && !hovered {
                    continue;
                }
                let start = left + word.start as f32 * width + inset;
                let end = left + word.end as f32 * width - inset;
                let color = if hovered {
                    INK
                } else {
                    MUTED.gamma_multiply(0.72)
                };
                body.hline(start..=end, bottom - 4.0, Stroke::new(1.5_f32, color));
            }
        }
    }
    if let View::Syllables(background) = view {
        body.set(background, Shape::Vec(bands));
    }
    ui.expand_to_include_rect(Rect::from_min_max(origin, pos2(right, origin.y)));
    hit
}

pub(super) fn legend(ui: &mut egui::Ui, symbols: bool) {
    ui.horizontal_wrapped(|ui| {
        if !symbols {
            ui.spacing_mut().item_spacing.x = 13.0;
        }
        for (label, color) in [
            ("Сильная позиция", BEAT),
            ("Ударение вне схемы", EXTRA),
            ("Пропуск", ACCENT),
            ("?  Неизвестно", MUTED),
        ] {
            let item = ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                let size = if symbols {
                    vec2(8.0, 4.0)
                } else {
                    vec2(8.0, 13.0)
                };
                let (swatch, _) = ui.allocate_exact_size(size, egui::Sense::hover());
                if !symbols && color == ACCENT {
                    ui.painter()
                        .circle_stroke(swatch.center(), 3.0, Stroke::new(1.5_f32, color));
                } else {
                    let swatch = if symbols {
                        swatch
                    } else {
                        swatch.shrink2(vec2(2.0, 0.0))
                    };
                    ui.painter().rect_filled(swatch, 1.0, color);
                }
                ui.label(RichText::new(label).size(12.0).color(INK));
            });
            if color == ACCENT {
                item.response
                    .on_hover_text("Пропуск ударения на сильной позиции. В стихах это допустимо.");
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn layout(
        ui: &egui::Ui,
        text: &str,
        analysis: Option<&meter::Analysis>,
        symbols: bool,
    ) -> Arc<egui::Galley> {
        let mut job = super::super::layout_poem(text, None, true);
        super::super::compact_written_accents(&mut job);
        if symbols {
            super::super::hanging::layout(ui, job)
        } else {
            layout_syllables(ui, job, analysis)
        }
    }

    #[test]
    fn word_lines_span_their_own_cells_and_light_up_together() {
        let text = "И луна́ сия́ет";
        let analysis = meter::analyze(text, &stress::analyze(text, &[], None));
        let ctx = egui::Context::default();
        let mut cells = Vec::new();
        for hovered in [None, Some(1usize), Some(2usize)] {
            let mut input = egui::RawInput::default();
            if let Some(c) = hovered {
                input.events.push(egui::Event::PointerMoved(cells[c]));
            }
            let output = ctx.run(input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    let galley = layout(ui, text, Some(&analysis), false);
                    let view = View::begin(ui, false);
                    show(ui, &galley, pos2(24.0, 24.0), text, &analysis, &[], view);
                    let grid = ui.make_persistent_id("inline_meter");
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
                assert_eq!(lines[i].1 == INK, i == 0 && hovered.is_some());
            }
        }
    }

    #[test]
    fn only_analyzed_verses_are_replaced_and_carets_track_the_cells() {
        let text = "[Куплет]\n«Моя́ луна́»\n\n---\nИ в шу́тку…";
        let analysis = meter::analyze(text, &stress::analyze(text, &[], None));
        let ctx = egui::Context::default();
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
                    assert!(compact.rows[i].visuals.glyph_vertex_range.is_empty());
                    assert!(!pending.rows[i].visuals.glyph_vertex_range.is_empty());
                    assert!(!scheme.rows[i].visuals.glyph_vertex_range.is_empty());
                    assert_eq!(compact.rows[i].height(), SYLLABLE_HEIGHT);
                    assert_eq!(pending.rows[i].height(), SYLLABLE_HEIGHT);
                    assert_eq!(scheme.rows[i].height(), VERSE_HEIGHT);
                    for (c, &byte) in line.vowels.iter().enumerate() {
                        let at = crate::core::byte_to_char(text, byte);
                        let cursor = compact.pos_from_ccursor(egui::text::CCursor::new(at));
                        let left = column_width(ui) * c as f32;
                        assert!((left..left + column_width(ui)).contains(&cursor.left()));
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
    fn bands_join_adjacent_lines_and_only_mark_expected_gaps() {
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
        let ctx = egui::Context::default();
        let output = ctx.run(Default::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                let galley = layout(ui, text, Some(&analysis), false);
                let view = View::begin(ui, false);
                show(
                    ui,
                    &galley,
                    pos2(24.0, 24.0),
                    text,
                    &analysis,
                    &overrides,
                    view,
                );
                let grid = ui.make_persistent_id("inline_meter");
                assert!(ctx.read_response(grid.with((1usize, 3usize))).is_none());
                assert!(ctx.read_response(grid.with((5usize, 3usize))).is_some());
            });
        });
        let bands: Vec<_> = output
            .shapes
            .iter()
            .filter_map(|s| match &s.shape {
                Shape::Vec(shapes) => Some(shapes),
                _ => None,
            })
            .flatten()
            .filter_map(|s| match s {
                Shape::Rect(r) => Some(r.rect),
                _ => None,
            })
            .collect();
        assert_eq!(bands.len(), 4 + 4 + 2 + 4);
        for col in 0..4 {
            assert_eq!(bands[col].x_range(), bands[col + 4].x_range());
            assert_eq!(bands[col].bottom(), bands[col + 4].top());
        }
        assert!(bands[7].bottom() < bands[8].top());
        assert!(bands[9].bottom() < bands[10].top());
        // One unstressed beat in “Ма́ма” and one beyond the forced two-foot line.
        let gaps = output
            .shapes
            .iter()
            .filter(|s| matches!(&s.shape, Shape::Circle(circle) if circle.stroke.color == ACCENT))
            .count();
        assert_eq!(gaps, 2);
    }

    #[test]
    fn both_inline_views_focus_the_same_vowel_and_accept_typing() {
        for (symbols, secondary) in [(false, false), (true, false), (false, true)] {
            let original = "[Куплет]\n«Моя́ луна́»\nЕщё строка.";
            let mut text = original.to_owned();
            let analysis = meter::analyze(&text, &stress::analyze(&text, &[], None));
            let ctx = egui::Context::default();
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
                        let view = View::begin(ui, symbols);
                        let edit = super::super::multiline_input(ui, &mut text)
                            .id(id)
                            .layouter(&mut layouter)
                            .show(ui);
                        if !edit.response.changed() {
                            if let Some(hit) = show(
                                ui,
                                &edit.galley,
                                edit.galley_pos,
                                &text,
                                &analysis,
                                &[],
                                view,
                            ) {
                                assert_eq!(hit.inspect_stress, secondary);
                                clicked = Some(hit.byte);
                                cursor = clicked;
                            }
                            let cell_id =
                                ui.make_persistent_id("inline_meter").with((1usize, 2usize));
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
