//! Align inline text using egui's measured glyph positions, including pixel rounding.
use eframe::egui::{self, epaint::text::Row, vec2, Align, FontId, Galley, Layout, TextStyle, Ui};

pub(super) fn row_y(row: &Row) -> f32 {
    row.glyphs
        .iter()
        .find(|g| !g.chr.is_whitespace())
        .map_or(row.rect.center().y, |g| g.pos.y)
}

pub(super) fn ascent(text: &Galley) -> f32 {
    text.rows.first().map_or(0.0, row_y)
}

// Use the same rounded metrics as the painted text, including at fractional DPI.
fn sample(ui: &Ui, font: FontId) -> std::sync::Arc<Galley> {
    // Widget text in a horizontal row uses Center. The painter defaults
    // to Bottom, which rounds the baseline differently for some font sizes.
    let mut job = egui::text::LayoutJob::simple_singleline("А".into(), font, egui::Color32::WHITE);
    job.sections[0].format.valign = Align::Center;
    ui.painter().layout_job(job)
}

pub(super) fn from_center(ui: &Ui, font: FontId) -> f32 {
    let line = sample(ui, font);
    ascent(&line) - line.size().y * 0.5
}

/// Place the caption on the baseline of the adjacent word or small button.
/// Reserve its full line height before egui places the next widget. This keeps
/// selection and hover bounds on the text and lets either widget wrap as a unit.
pub(super) fn label(
    ui: &mut Ui,
    text: impl Into<egui::WidgetText>,
    reference: FontId,
) -> egui::Response {
    let line = sample(ui, reference);
    let height = line.size().y.max(ui.cursor().height());
    let caption = text.into().into_galley(
        ui,
        Some(egui::TextWrapMode::Truncate),
        ui.available_width(),
        TextStyle::Body,
    );
    let offset = (height - line.size().y) * 0.5 + ascent(&line) - ascent(&caption);
    ui.allocate_ui_with_layout(
        vec2(caption.size().x, height),
        Layout::top_down(Align::Min),
        |ui| {
            ui.set_min_height(height);
            ui.add_space(offset);
            ui.label(caption)
        },
    )
    .inner
}

pub(super) fn right_buttons(ui: &mut Ui, reference: FontId, add: impl FnOnce(&mut Ui)) {
    let button = sample(ui, TextStyle::Button.resolve(ui.style()));
    let y = ui.cursor().center().y + from_center(ui, reference);
    let mut bounds = ui.available_rect_before_wrap();
    let pad = ui.spacing().button_padding.y;
    bounds.min.y = y - ascent(&button) - pad;
    bounds.max.y = bounds.min.y + button.size().y + 2.0 * pad;
    ui.scope_builder(
        egui::UiBuilder::new()
            .max_rect(bounds)
            .layout(Layout::right_to_left(Align::Center)),
        add,
    );
}

pub(super) fn button_height(ui: &Ui) -> f32 {
    sample(ui, TextStyle::Button.resolve(ui.style())).size().y + 2.0 * ui.spacing().button_padding.y
}

/// A checkbox or text field may precede a taller button. Reserve button
/// height from the start and use the same type metrics for all controls.
pub(crate) fn controls(ui: &mut Ui, wrap: bool, add: impl FnOnce(&mut Ui)) {
    ui.allocate_ui_with_layout(
        vec2(ui.available_width(), button_height(ui)),
        Layout::left_to_right(Align::Center).with_main_wrap(wrap),
        |ui| {
            ui.style_mut().drag_value_text_style = TextStyle::Button;
            add(ui);
        },
    );
}

#[cfg(test)]
mod tests {
    use super::super::{
        configure_style, dictionary_stress_row, manual_stress_row, replacement_heading, EditorTab,
        PoetApp,
    };
    use super::*;

    fn render(scale: f32, mut draw: impl FnMut(&mut Ui)) -> egui::FullOutput {
        let ctx = egui::Context::default();
        configure_style(&ctx);
        ctx.set_pixels_per_point(scale);
        ctx.run(Default::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| ui.scope(|ui| draw(ui)));
        })
    }

    // Read the final paint commands independently of the layout helpers.
    fn painted_y(output: &egui::FullOutput, text: &str) -> f32 {
        output
            .shapes
            .iter()
            .find_map(|shape| match &shape.shape {
                egui::Shape::Text(t) if t.galley.text() == text => {
                    Some((t.pos.y + t.galley.rows[0].glyphs[0].pos.y) * output.pixels_per_point)
                }
                _ => None,
            })
            .unwrap_or_else(|| panic!("missing {text}"))
    }

    fn text_rect(output: &egui::FullOutput, text: &str) -> egui::Rect {
        output
            .shapes
            .iter()
            .find_map(|s| match &s.shape {
                egui::Shape::Text(t) if t.galley.text() == text => {
                    Some(egui::Rect::from_min_size(t.pos, t.galley.size()))
                }
                _ => None,
            })
            .unwrap_or_else(|| panic!("missing {text}"))
    }

    fn assert_padding(output: &egui::FullOutput, text: &str) {
        // Inputs and combo boxes can reserve additional space on the right.
        let padded = text_rect(output, text).expand2(vec2(12.0, 7.0));
        assert!(
            output.shapes.iter().any(|s| matches!(&s.shape,
                egui::Shape::Rect(r) if r.rect.min.distance(padded.min) < 0.5
                    && r.rect.right() >= padded.right() - 0.5
                    && (r.rect.bottom() - padded.bottom()).abs() < 0.5
            )),
            "missing padding for {text} at {padded:?}"
        );
    }

    #[test]
    fn mixed_sizes_share_a_baseline_at_different_scales() {
        for scale in [1.0, 1.25, 1.5, 2.0] {
            let output = render(scale, |ui| {
                ui.scope(|ui| {
                    ui.horizontal(|ui| {
                        let logo = super::super::verse_font(28.0);
                        ui.label(egui::RichText::new("poetrhymer").font(logo.clone()));
                        label(ui, "Новый текст", logo.clone());
                        right_buttons(ui, logo, |ui| {
                            let _ = ui.button("История");
                        });
                    });
                    let mut find = crate::find::DocumentFind::default();
                    find.bar(ui, "пример", 0, None);
                });
                ui.scope(|ui| {
                    ui.set_width(303.0);
                    replacement_heading(ui, "фуража");
                    manual_stress_row(ui, "спеша", Some(1));
                    let mut app = PoetApp::new(ui.ctx(), None);
                    app.replace_document("Над полями\nВместе с нами".into(), None);
                    app.select_word(app.text.find("полями").unwrap());
                    app.anchor = "днями".into();
                    app.anchor_line = None;
                    app.remember_anchor();
                    app.anchor_controls(ui);
                    dictionary_stress_row(ui, "замок", &[0, 1], Some(0));
                    controls(ui, false, |ui| {
                        let _ = super::super::panel_checkbox(ui, &mut true, "Слогов в слове");
                        ui.add(egui::DragValue::new(&mut 3));
                    });
                });
            });
            assert_eq!(output.pixels_per_point, scale);
            for text in ["Найти в тексте", "Авто", "замок"] {
                assert_padding(&output, text);
            }
            for (caption, word) in [
                ("Новый текст", "poetrhymer"),
                ("История", "poetrhymer"),
                ("Найти в тексте", "Назад"),
                ("Подсветить все", "Назад"),
                ("ЗАМЕНИТЬ", "фуража"),
                ("Вручную: нажмите на гласную", "спеша"),
                ("Рифма к слову", "Авто"),
                ("днями", "Авто"),
                ("Ударение из словаря:", "замок"),
                ("Слогов в слове", "3"),
            ] {
                let a = painted_y(&output, caption);
                let b = painted_y(&output, word);
                assert!((a - b).abs() < 0.5, "{scale}: {caption} {a}, {word} {b}");
            }
        }
    }

    #[test]
    fn compact_results_and_fields_keep_their_insets_on_a_narrow_panel() {
        let ctx = egui::Context::default();
        let mut app = PoetApp::new(&ctx, None);
        app.compact_rhymes = true;
        let long = "достопримечательностями".repeat(2);
        for word in ["багажа", long.as_str()] {
            app.candidates.push(crate::core::Candidate {
                word: word.into(),
                stressed: word.into(),
                syllables: 3,
                part_of_speech: "",
                score: 120,
                frequency: 0,
            });
        }
        let output = ctx.run(Default::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                ui.scope(|ui| {
                    ui.set_width(258.0);
                    let right = ui.max_rect().right();
                    ui.add(super::super::singleline_input(
                        ui,
                        &mut "Словарь".to_owned(),
                    ));
                    ui.add(super::super::multiline_input(ui, &mut "Версия").desired_rows(1));
                    app.rhyme_results(ui, ctx);
                    assert!(ui.min_rect().right() <= right + 0.5);
                })
            });
        });
        for text in ["Словарь", "Версия", "багажа", &long] {
            assert_padding(&output, text);
        }
        assert!(text_rect(&output, &long).height() > text_rect(&output, "багажа").height());
    }

    #[test]
    fn meter_popup_restores_control_padding() {
        for (width, button) in [(980., "Настройки"), (1320., "Настройки размера")]
        {
            check_meter_popup(width, button);
        }
    }

    fn check_meter_popup(width: f32, button: &str) {
        let ctx = egui::Context::default();
        let mut app = PoetApp::new(&ctx, None);
        app.editor_tab = EditorTab::Meter;
        app.panels.pin_outline = true;
        app.panels.pin_rhymes = true;
        let stress = crate::stress::analyze(&app.text, &[], None);
        app.meter_analysis = Some(crate::meter::analyze(&app.text, &stress).into());
        let mut frame = |events| {
            ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(width, 760.),
                    )),
                    events,
                    ..Default::default()
                },
                |ctx| app.workspace(ctx),
            )
        };
        let pos = text_rect(&frame(vec![]), button).center();
        for pressed in [true, false] {
            frame(vec![
                egui::Event::PointerMoved(pos),
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: egui::Modifiers::NONE,
                },
            ]);
        }
        let menu = frame(vec![]);
        assert_padding(&menu, "Для секции");
        assert_padding(&menu, "Авто");
    }

    #[test]
    fn all_rhymes_button_keeps_padding_and_wraps_as_one_piece() {
        for width in [303.0, 258.0] {
            let output = render(1.5, |ui| {
                ui.set_width(width);
                super::super::rhyme_counts(ui, 1819, 25, 17825);
                assert!(ui.min_rect().width() <= width + 0.5);
            });
            let counts = painted_y(&output, "Вариантов · 1 819    Точных · 25");
            let button = painted_y(&output, "Все (17 825)");
            if width == 303.0 {
                assert!((counts - button).abs() < 0.5);
            }
            let text = output
                .shapes
                .iter()
                .find_map(|s| match &s.shape {
                    egui::Shape::Text(t) if t.galley.text() == "Все (17 825)" => Some(t),
                    _ => None,
                })
                .unwrap();
            assert_eq!(text.galley.rows.len(), 1);
            let padded =
                egui::Rect::from_min_size(text.pos, text.galley.size()).expand2(vec2(12.0, 7.0));
            assert!(output.shapes.iter().any(|s| matches!(&s.shape,
                egui::Shape::Rect(r) if r.rect.min.distance(padded.min) < 0.5
                    && r.rect.max.distance(padded.max) < 0.5
            )));
        }
    }

    #[test]
    fn long_words_move_below_the_hint_without_overflow() {
        let long = "достопримечательностями".repeat(2);
        let output = render(1.25, |ui| {
            ui.set_width(258.0);
            assert_eq!(ui.available_width(), 258.0);
            let right = ui.max_rect().right();
            replacement_heading(ui, &long);
            let (word, _) = manual_stress_row(ui, &long, Some(9));
            assert!(word.rect.right() <= right + 0.5);
            assert!(word.rect.bottom() < ui.label("Далее").rect.top());
            assert!(ui.min_rect().right() <= right + 0.5);
        });
        let words: Vec<_> = output
            .shapes
            .iter()
            .filter_map(|s| match &s.shape {
                egui::Shape::Text(t) if t.galley.text() == long => Some(t),
                _ => None,
            })
            .collect();
        assert_eq!(words.len(), 2);
        for (word, hint) in words
            .iter()
            .zip(["ЗАМЕНИТЬ", "Вручную: нажмите на гласную"])
        {
            assert!(word.galley.rows.len() > 1, "{:?}", word.galley.size());
            assert!(word.pos.y * output.pixels_per_point > painted_y(&output, hint));
        }
    }
}
