use super::{egui, meter, stress, Color32, FontId, RichText, Stroke, ACCENT, INK, MUTED};
use egui::{pos2, vec2, Align2, Rect};
use std::borrow::Cow;

const BEAT: Color32 = Color32::from_rgb(131, 210, 199);
const EXTRA: Color32 = Color32::from_rgb(255, 157, 147);
pub(super) const VERSE_HEIGHT: f32 = 72.0;
const ROW: f32 = 32.0;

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

fn paint_syllable(painter: &egui::Painter, rect: Rect, text: &str, stressed: bool, color: Color32) {
    let clean = stress::clean(text);
    let mut layout = painter.layout_no_wrap(clean, FontId::proportional(16.0), color);
    if layout.size().x > rect.width() - 6.0 {
        let font_size = (16.0 * (rect.width() - 6.0) / layout.size().x).max(11.0);
        let mut job = egui::text::LayoutJob::simple_singleline(
            layout.text().into(),
            FontId::proportional(font_size),
            color,
        );
        job.wrap.max_width = rect.width() - 5.0;
        job.wrap.max_rows = 1;
        layout = painter.layout_job(job);
    }
    let origin = rect.center() - layout.size() * 0.5 + vec2(0.0, 1.0);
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

/// The text editor reserves the lower part of each verse row for these cells.
pub(super) fn show(
    ui: &mut egui::Ui,
    galley: &egui::Galley,
    origin: egui::Pos2,
    text: &str,
    analysis: &meter::Analysis,
    overrides: &[meter::Override],
    symbols: bool,
) -> Option<Hit> {
    let width = if symbols { 34.0 } else { 60.0 };
    let body_clip = ui.clip_rect();
    let body = ui.painter().clone();
    let grid_id = ui.make_persistent_id("inline_meter");
    let first_col = ((body_clip.left() - origin.x) / width).floor().max(0.0) as usize;
    let end_col = ((body_clip.right() - origin.x) / width).ceil().max(0.0) as usize;
    let mut hit = None;
    let mut right = origin.x;
    for line in &analysis.lines {
        let Some(row) = galley.rows.get(line.index) else {
            continue;
        };
        let (model, feet) = analysis.row_model(line, overrides);
        let count = columns(line, model, feet);
        right = right.max(origin.x + count as f32 * width);
        let top = origin.y + row.rect.top();
        if top > body_clip.bottom() || top + VERSE_HEIGHT < body_clip.top() {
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
        body.text(
            pos2(origin.x + row.rect.right() + 16.0, top + 11.0),
            Align2::LEFT_CENTER,
            label,
            FontId::proportional(12.0),
            MUTED,
        );
        for c in first_col..end_col.min(count) {
            let rect = Rect::from_min_size(
                pos2(origin.x + c as f32 * width, top + 27.0),
                vec2(width, ROW),
            )
            .shrink2(vec2(1.0, 1.5));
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
                (_, Some(false), true, _) => ("∪", ACCENT, "Пропуск сильной позиции"),
                (_, Some(true), _, _) => ("—", BEAT, "Ударный слог"),
                _ => ("∪", INK, "Безударный слог"),
            };
            let response = ui.interact(
                rect.intersect(body_clip),
                grid_id.with((line.index, c)),
                if span.is_some() {
                    egui::Sense::click()
                } else {
                    egui::Sense::hover()
                },
            );
            let fill = if response.hovered() {
                Color32::from_rgb(57, 71, 84)
            } else if color == EXTRA {
                Color32::from_rgb(68, 45, 50)
            } else if color == ACCENT {
                Color32::from_rgb(65, 54, 40)
            } else if strong {
                Color32::from_rgb(35, 61, 66)
            } else {
                Color32::from_rgb(34, 45, 60)
            };
            body.rect_filled(rect, 3.0, fill);
            if strong {
                body.hline(
                    rect.x_range().shrink(3.0),
                    rect.top() + 1.0,
                    Stroke::new(2.0_f32, BEAT),
                );
            }
            if regular.is_some_and(|m| c > 0 && c % m.period() == 0 && c < fit.feet * m.period()) {
                body.vline(
                    rect.left() - 1.0,
                    rect.y_range().shrink(2.0),
                    Stroke::new(1.0_f32, MUTED),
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
                paint_syllable(
                    &body.with_clip_rect(rect),
                    rect,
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
            let response = response.on_hover_text(format!(
                "Строка {} · слог {}  {}\n{}\nЩелчок — курсор в тексте · правый щелчок — ударение",
                line.index + 1,
                c + 1,
                syllable,
                meaning
            ));
            if span.is_some() && (response.clicked() || response.secondary_clicked()) {
                hit = Some(Hit {
                    line: line.index,
                    byte: line.vowels[c],
                    inspect_stress: response.secondary_clicked(),
                });
            }
        }
    }
    ui.expand_to_include_rect(Rect::from_min_max(origin, pos2(right, origin.y)));
    hit
}

pub(super) fn legend(ui: &mut egui::Ui) {
    ui.horizontal_wrapped(|ui| {
        for (label, color) in [
            ("Сильная позиция", BEAT),
            ("Ударение вне схемы", EXTRA),
            ("Пропуск", ACCENT),
            ("?  Неизвестно", MUTED),
        ] {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                let (swatch, _) = ui.allocate_exact_size(vec2(8.0, 4.0), egui::Sense::hover());
                ui.painter().rect_filled(swatch, 1.0, color);
                ui.label(RichText::new(label).size(12.0).color(INK));
            });
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_inline_views_focus_the_same_vowel_and_accept_typing() {
        for symbols in [false, true] {
            let mut text = "[Куплет]\nМоя́ луна́\nЕщё строка.".to_owned();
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
                        button: egui::PointerButton::Primary,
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
                        let mut layout = |ui: &egui::Ui, value: &str, _: f32| {
                            ui.fonts(|f| f.layout_job(super::super::layout_poem(value, None, true)))
                        };
                        let edit = egui::TextEdit::multiline(&mut text)
                            .id(id)
                            .layouter(&mut layout)
                            .show(ui);
                        if !edit.response.changed() {
                            if let Some(hit) = show(
                                ui,
                                &edit.galley,
                                edit.galley_pos,
                                &text,
                                &analysis,
                                &[],
                                symbols,
                            ) {
                                assert!(!hit.inspect_stress);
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
