//! Interactive coverage for the two views and independent analysis controls.
use super::*;
use egui::{Key, Modifiers};

fn panel() -> Panel {
    let mut panel = Panel::new(1.);
    panel.size = egui::vec2(1320., 900.);
    panel
        .app
        .replace_document("Замок\nДо первых птиц".into(), None);
    panel.app.right_chosen = true;
    panel.app.secondary_text = "Замок\nЗа рекой рассвет".into();
    panel.app.panels.outline_hidden = [true; 4];
    panel.frame(vec![]);
    panel
}

fn read(panel: &mut Panel) {
    panel.app.start_stress(&panel.ctx);
    let deadline = Instant::now() + Duration::from_secs(5);
    while panel.app.stress_loading {
        panel.app.receive_background();
        assert!(Instant::now() < deadline, "analysis did not finish");
        std::thread::yield_now();
    }
    panel.frame(vec![]);
}

fn cursor(ctx: &egui::Context, id: egui::Id) -> usize {
    egui::TextEdit::load_state(ctx, id)
        .unwrap()
        .cursor
        .char_range()
        .unwrap()
        .primary
        .index
}

#[test]
fn toggles_do_not_edit_text_or_steal_the_cursor_in_either_view() {
    let mut p = panel();
    let id = p.app.poem_editor_id.unwrap();
    focus_poem_cursor(&p.ctx, id, 3);
    let before = p.app.snapshot();
    let initial = p.app.tools;
    for view in ["Кавер", "Соло"] {
        p.click(view);
        for tool in ["Ударения", "Размер", "Слоги"] {
            p.click(tool);
            assert_eq!(cursor(&p.ctx, id), 3);
            assert_eq!(p.app.text, before.text);
            assert!(p.app.undo.is_empty());
            assert_eq!(p.app.editor_tab == EditorTab::Cover, view == "Кавер");
        }
        if view == "Кавер" {
            assert!(p.app.tools.meter && p.app.tools.stress && !p.app.tools.syllables);
            read(&mut p);
            assert!(p.app.secondary_analysis.as_ref().unwrap().meter.is_some());
        }
    }
    assert_eq!(p.app.tools, initial);
    p.frame(vec![Event::Text("!".into())]);
    assert_eq!(p.app.text, "Зам!ок\nДо первых птиц");
}

#[test]
fn ctrl_enter_edits_only_the_chosen_occurrence_even_without_overlays() {
    let mut p = panel();
    p.click("Кавер");
    p.click("Слоги");
    let other = p.app.secondary_editor_id();
    focus_poem_cursor(&p.ctx, other, 1);
    p.press(Key::Enter, Modifiers::COMMAND);
    assert_eq!(p.app.stress_selected, Some(0));
    p.press(Key::ArrowRight, Modifiers::NONE);
    p.press(Key::Enter, Modifiers::NONE);
    assert_eq!(p.app.secondary.stress_marks[0].vowel, Some(1));
    assert!(p.app.stress_marks.is_empty());
    assert_eq!(cursor(&p.ctx, other), 1);
    assert!(p.ctx.memory(|m| m.has_focus(other)));
    p.click("Поменять местами");
    let main = p.app.poem_editor_id.unwrap();
    focus_poem_cursor(&p.ctx, main, 2);
    p.press(Key::Enter, Modifiers::COMMAND);
    p.press(Key::Enter, Modifiers::NONE);
    assert_eq!(p.app.stress_marks[0].vowel, Some(0));
    assert_eq!(p.app.secondary.stress_marks[0].vowel, Some(1));
    p.app.undo();
    assert!(p.app.stress_marks.is_empty());
    assert_eq!(p.app.secondary.stress_marks.len(), 1);
    p.app.undo();
    assert!(p.app.secondary.stress_marks.is_empty());
    p.app.redo();
    p.app.redo();
    assert_eq!(p.app.secondary.stress_marks[0].vowel, Some(1));
    assert_eq!(p.app.stress_marks[0].vowel, Some(0));
}

#[test]
fn paired_counts_follow_the_draft_when_swapped_and_open_its_syllables() {
    for swap in [false, true] {
        let mut p = panel();
        p.click("Кавер");
        if swap {
            p.click("Поменять местами");
        }
        let frame = p.frame(vec![]);
        label(&frame, "−1");
        let counter = label(&frame, if swap { "4 / 5" } else { "5 / 4" });
        p.click_at(counter.center());
        assert!(p.app.tools.meter && p.app.tools.view == storage::MeterView::Syllables);
        assert!(!p.app.secondary_active);
        assert_eq!(p.app.meter_line, Some(1));
        read(&mut p);
        let source = p.app.secondary_editor_id();
        let main = p.app.poem_editor_id.unwrap();
        let cell = |id: egui::Id| {
            p.ctx
                .read_response(id.with("inline_meter").with((1usize, 2usize)))
                .unwrap()
                .rect
        };
        let (a, b) = (cell(source), cell(main));
        let scale = p.ctx.pixels_per_point();
        assert!((a.width() - b.width()).abs() < 0.001);
        assert_eq!((a.width() * scale).round(), (b.width() * scale).round());
        assert_eq!(a.top(), b.top());
        assert_eq!(a.left() > b.left(), swap);
        p.click_at(a.center());
        assert!(p.app.secondary_active);
        p.frame(vec![Event::Text("!".into())]);
        assert_eq!(p.app.secondary_text, "Замок\nЗа рек!ой рассвет");
        assert_eq!(p.app.text, "Замок\nДо первых птиц");
    }
}

#[test]
fn changing_an_original_letter_rebases_only_its_marks_and_undo_restores_them() {
    let mut p = panel();
    p.click("Кавер");
    p.app.secondary_active = true;
    p.app.set_word_stress(0, Some(1));
    p.app
        .set_meter_override(0, meter::Choice::Regular(meter::Meter::Iamb), Some(2));
    let old = p.app.secondary.clone();
    let id = p.app.secondary_editor_id();
    focus_poem_cursor(&p.ctx, id, 0);
    p.frame(vec![Event::Text("И ".into())]);
    assert_eq!(p.app.secondary.stress_marks[0].start, "И ".len());
    assert!(p.app.stress_marks.is_empty() && p.app.meter_overrides.is_empty());
    p.app.undo();
    assert_eq!(p.app.secondary, old);
    assert_eq!(p.app.secondary_text, "Замок\nЗа рекой рассвет");
    p.app.redo();
    assert_eq!(p.app.secondary.stress_marks[0].start, "И ".len());
}

#[test]
fn annotations_roundtrip_with_the_cover_and_never_enter_the_plain_files() {
    let mut p = panel();
    p.click("Кавер");
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("Пара.cover");
    let txt = path.with_extension("txt");
    let original = p.app.secondary_text.clone();
    let draft = p.app.text.clone();
    p.app.set_word_stress(0, Some(0));
    p.app.secondary_active = true;
    p.app.set_word_stress(0, Some(1));
    p.app.set_meter_override(0, meter::Choice::Free, None);
    let notes = p.app.secondary.clone();
    assert!(p.app.save_to(path.clone()));
    assert_eq!(std::fs::read(&txt).unwrap(), original.as_bytes());
    assert_eq!(std::fs::read(&path).unwrap(), draft.as_bytes());
    p.app.replace_document(String::new(), None);
    p.app.begin_open(path.clone(), draft.clone());
    p.app.wait_for_metadata().unwrap();
    assert_eq!(p.app.secondary, notes);
    assert_eq!(p.app.stress_marks[0].vowel, Some(0));
    assert!(!p.app.is_dirty());
    std::fs::write(&txt, "Замок\nЧужой текст").unwrap();
    p.app.replace_document(String::new(), None);
    p.app.begin_open(path, draft);
    p.app.wait_for_metadata().unwrap();
    assert_eq!(p.app.secondary, history::Annotations::default());
    assert_eq!(p.app.stress_marks[0].vowel, Some(0));
}

#[test]
fn original_annotations_follow_first_draft_undo_and_document_switches() {
    let mut p = panel();
    p.app.right_chosen = false;
    p.app.secondary_text.clear();
    p.app.set_word_stress(0, Some(1));
    p.click("Кавер");
    p.click("Ударения");
    let original = p.app.text.clone();
    p.app
        .apply_columns(original.clone(), "Замок здесь".into(), true);
    assert!(p.app.stress_marks.is_empty());
    assert_eq!(p.app.secondary.stress_marks[0].vowel, Some(1));
    p.app.undo();
    assert!(p.app.secondary.stress_marks.is_empty());
    assert_eq!(p.app.stress_marks[0].vowel, Some(1));
    p.app.redo();
    let previous = p.app.tabs.active;
    p.click("+");
    assert!(!p.app.tools.stress);
    p.app.activate_tab(previous);
    assert!(p.app.tools.stress && p.app.editor_tab == EditorTab::Cover);
    assert_eq!(p.app.secondary_text, original);
    assert_eq!(p.app.secondary.stress_marks[0].vowel, Some(1));
    let session: storage::Session =
        serde_json::from_slice(&serde_json::to_vec(&p.app.recovery_session()).unwrap()).unwrap();
    assert_eq!(session.secondary, p.app.secondary);
    assert_eq!(session.tools, p.app.tools);
}

#[test]
fn legacy_background_tabs_reopen_in_the_right_view_with_their_own_tools() {
    for mode in [0, 1, 2, 3] {
        let mut p = panel();
        p.click("+");
        let mut legacy = serde_json::to_value(&p.app.tabs.drafts()[0]).unwrap();
        legacy["mode"] = mode.into();
        legacy.as_object_mut().unwrap().remove("tools");
        let draft = serde_json::from_value(legacy).unwrap();
        p.app.tabs = tabs::Documents::restore(vec![draft], 1);
        p.app.activate_tab(0);
        assert_eq!(p.app.text, "Замок\nДо первых птиц");
        assert_eq!(p.app.editor_tab == EditorTab::Cover, mode == 3);
        assert_eq!(p.app.tools.stress, mode == 1);
        assert_eq!(p.app.tools.meter, mode == 2);
        assert!(p.app.tools.syllables);
    }
}

#[test]
fn clicking_an_accent_and_clicking_the_word_are_distinct_actions() {
    let mut p = panel();
    p.ctx.enable_accesskit();
    p.click("Ударения");
    read(&mut p);
    let mut analysis = stress::analyze(&p.app.text, &[], None);
    analysis.tokens[0].source = stress::Source::Ambiguous;
    analysis.tokens[0].choices = vec![0, 1];
    p.app.stress_analysis = Some(analysis.into());
    p.frame(vec![]);
    let frame = p.frame(vec![]);
    let word = frame
        .shapes
        .iter()
        .find_map(|s| match &s.shape {
            egui::Shape::Text(t) if t.galley.text() == p.app.text => {
                Some(t.galley.rows[0].rect.translate(t.pos.to_vec2()))
            }
            _ => None,
        })
        .unwrap();
    let question = visible(&frame)
        .find(|(name, r)| *name == "?" && word.contains(r.center()))
        .unwrap()
        .1;
    let frame = p.click_at(question.center());
    assert_eq!(p.app.stress_selected, Some(0));
    assert!(p.app.selection.is_none());
    let choice = control_bounds(&frame, "Замо́к");
    assert!(!choice.intersects(word), "{choice:?} covers {word:?}");
    p.click_at(choice.center());
    assert_eq!(p.app.stress_marks[0].vowel, Some(1));
    assert!(p.app.stress_selected.is_none());
    read(&mut p);
    p.click_at(word.center());
    assert!(p.app.stress_selected.is_none());
    assert_eq!(p.app.selection.as_ref().unwrap().word, "Замок");
    assert!(p.app.rhymes_visible());
}

#[test]
fn footer_describes_the_active_line_and_targets_the_active_column() {
    let mut p = panel();
    p.click("Кавер");
    let other = p.app.secondary_editor_id();
    focus_poem_cursor(&p.ctx, other, "Замок\nЗа ре".chars().count());
    p.app.set_status("", false);
    p.frame(vec![]);
    let frame = p.frame(vec![]);
    label(&frame, "В кавере на 1 слог меньше");
    p.click_at(label(&frame, "Ударение в «рекой»   Ctrl+Enter").center());
    assert_eq!(p.app.stress_selected, p.app.secondary_text.find("рекой"));
    assert!(p.app.secondary_active);
    p.press(Key::Escape, Modifiers::NONE);
    assert!(p.ctx.memory(|m| m.has_focus(other)));
    assert!(p.app.secondary.stress_marks.is_empty());
}

#[test]
fn wide_reading_fonts_keep_the_syllable_difference_clear_of_counts_and_history() {
    let mut p = panel();
    p.size = egui::vec2(980., 760.);
    p.app.fonts = fonts::Settings::new(
        &p.ctx,
        storage::FontPreferences {
            reading_mode: true,
            ..Default::default()
        },
    );
    p.click("Кавер");
    let id = p.app.poem_editor_id.unwrap();
    focus_poem_cursor(&p.ctx, id, "Замок\nДо пе".chars().count());
    p.app.set_status("", false);
    p.frame(vec![]);
    let frame = p.frame(vec![]);
    let status = visible(&frame)
        .find(|(s, _)| matches!(*s, "История сохранена" | "Запись истории…"))
        .unwrap()
        .1;
    let difference = label(&frame, "В кавере на 1 слог меньше");
    assert!(
        difference.right() + 12. <= status.left(),
        "{difference:?} {status:?}"
    );
    let counts = label(&frame, "5 / 4");
    let delta = label(&frame, "−1");
    assert!(!counts.intersects(delta), "{counts:?} {delta:?}");
}

#[test]
fn right_click_on_a_syllable_opens_the_correct_vowel_in_either_column() {
    for (secondary, view) in [
        (false, "Схема"),
        (true, "Схема"),
        (false, "По слогам"),
        (true, "По слогам"),
        (false, "Колонки"),
        (true, "Колонки"),
    ] {
        let mut p = panel();
        p.click("Кавер");
        p.click("Размер");
        if view != "Схема" {
            p.click(view);
        }
        read(&mut p);
        let editor = if secondary {
            p.app.secondary_editor_id()
        } else {
            p.app.poem_editor_id.unwrap()
        };
        let id = editor.with("inline_meter").with((0usize, 1usize));
        let rect = p.ctx.read_response(id).unwrap().rect;
        for pressed in [true, false] {
            p.frame(vec![
                Event::PointerMoved(rect.center()),
                Event::PointerButton {
                    pos: rect.center(),
                    button: egui::PointerButton::Secondary,
                    pressed,
                    modifiers: Modifiers::NONE,
                },
            ]);
        }
        p.frame(vec![Event::PointerGone]);
        assert_eq!(p.app.secondary_active, secondary);
        assert_eq!(p.app.stress_selected, Some(0));
        assert_eq!(p.app.stress_popup_pos, rect.center_top());
        p.press(Key::Enter, Modifiers::NONE);
        assert_eq!(p.app.active_marks()[0].vowel, Some(1));
        assert_eq!(p.app.secondary.stress_marks.is_empty(), !secondary);
        assert_eq!(p.app.stress_marks.is_empty(), secondary);
    }
}

#[test]
fn clicking_a_count_keeps_the_same_line_in_view_after_reflow() {
    let mut p = panel();
    let row = 37;
    let poem = "В тишине рассвета золотого\n".repeat(80);
    p.app.replace_document(poem.clone(), None);
    p.app.panels.pin_outline = true;
    p.app.panels.pin_rhymes = true;
    p.size.x = 980.;
    p.frame(vec![]);
    p.app.navigate_to(p.app.parsed[row].span.start);
    for _ in 0..6 {
        p.frame(vec![]);
    }
    let editor = p.app.poem_editor_id.unwrap();
    let grid = editor.with("inline_meter");
    let counter = p.ctx.read_response(grid.with(("count", row))).unwrap();
    assert!(counter.interact_rect.is_positive());
    p.click_at(counter.rect.center());
    read(&mut p);
    for _ in 0..6 {
        p.frame(vec![]);
    }
    assert_eq!(p.app.meter_line, Some(row));
    assert_eq!(p.app.text, poem);
    assert!(p.app.tools.meter && p.app.tools.view == storage::MeterView::Syllables);
    assert!(p
        .ctx
        .read_response(grid.with((row, 0usize)))
        .unwrap()
        .interact_rect
        .is_positive());
}

#[test]
fn restoring_a_draft_revision_respects_later_edits_to_the_original() {
    let mut p = panel();
    p.click("Кавер");
    p.app.secondary_active = true;
    p.app.set_word_stress(0, Some(1));
    let mut revision = p.app.snapshot();
    revision.secondary_guard = Some(history::text_id(&p.app.secondary_text));
    p.app.secondary_text.push_str("\nДругая строка");
    p.app.set_word_stress(0, Some(0));
    p.app.restore_version(revision.clone());
    assert_eq!(p.app.secondary.stress_marks[0].vowel, Some(0));
    p.app.secondary_text = "Замок\nЗа рекой рассвет".to_owned();
    p.app.restore_version(revision);
    assert_eq!(p.app.secondary.stress_marks[0].vowel, Some(1));
}

#[test]
fn cover_highlights_each_compared_line_at_its_own_vertical_position() {
    let mut p = panel();
    p.size = egui::vec2(980., 1160.);
    p.app.panels.pin_outline = true;
    p.app.panels.pin_rhymes = true;
    let draft = "Дождь дождь дождь дождь\nЗамок\nПоле";
    let source = "А а а а\nЗамок\nЛето";
    p.app.replace_document(draft.into(), None);
    p.app.right_chosen = true;
    p.app.secondary_text = source.into();
    p.app.tools.meter = true;
    p.app.switch_tab(EditorTab::Cover);
    read(&mut p);
    let id = p.app.poem_editor_id.unwrap();
    focus_poem_cursor(
        &p.ctx,
        id,
        core::byte_to_char(draft, draft.find("Замок").unwrap()),
    );
    for swap in [false, true] {
        if swap {
            p.click("Поменять местами");
        }
        p.frame(vec![]);
        let frame = p.frame(vec![]);
        let colors = colors_for(&p.ctx);
        let color = colors.canvas.lerp_to_gamma(colors.selection, 0.5);
        let bands: Vec<_> = frame
            .shapes
            .iter()
            .filter_map(|s| match &s.shape {
                egui::Shape::Rect(r) if r.fill == color => Some(r.rect),
                _ => None,
            })
            .collect();
        let point = |s: &str, phrase: &str| {
            frame
                .shapes
                .iter()
                .find_map(|item| match &item.shape {
                    egui::Shape::Text(t) if t.galley.text() == s => {
                        let cc = egui::text::CCursor::new(
                            core::byte_to_char(s, s.find(phrase).unwrap()) + 1,
                        );
                        Some(t.pos + t.galley.pos_from_ccursor(cc).center().to_vec2())
                    }
                    _ => None,
                })
                .unwrap()
        };
        assert!(point(draft, "Замок").y > point(source, "Замок").y + 25.);
        for s in [source, draft] {
            assert!(
                bands.iter().any(|b| b.contains(point(s, "Замок"))),
                "{bands:?}"
            );
            assert!(!bands
                .iter()
                .any(|b| b.contains(point(s, s.lines().last().unwrap()))));
        }
    }
}

fn grid_cell(p: &Panel, editor: egui::Id, line: usize, syllable: usize) -> egui::Rect {
    p.ctx
        .read_response(editor.with("inline_meter").with((line, syllable)))
        .unwrap()
        .rect
}

#[test]
fn editor_views_share_the_selected_font_and_full_size_even_for_wide_syllables() {
    use storage::MeterView::{Columns, Scheme, Syllables};

    let mut p = panel();
    let draft = "[Куплет 1]\nДо зари, до первых птиц\nЯ оставил пару строк,";
    let source = "[Куплет 1]\nЗа рекой встаёт рассвет\nНа бумаге пара строк,";
    p.app.replace_document(draft.into(), None);
    p.app.right_chosen = true;
    p.app.secondary_text = source.into();
    p.app.panels.pin_outline = true;
    p.app.panels.pin_rhymes = true;
    let expected = FontId::new(18., egui::FontFamily::Name("verse".into()));
    for cover in [false, true] {
        if cover {
            p.click("Кавер");
        }
        let mut previous = None;
        for (meter, view) in [
            (false, Scheme),
            (true, Scheme),
            (true, Syllables),
            (true, Columns),
        ] {
            p.app.tools.meter = meter;
            p.app.tools.view = view;
            p.app.tools.stress = true;
            read(&mut p);
            let frame = p.frame(vec![]);
            let split = p.app.tools.syllable_rows();
            let mut rects = Vec::new();
            for item in &frame.shapes {
                let egui::Shape::Text(t) = &item.shape else {
                    continue;
                };
                let text = t.galley.text();
                if !(if split {
                    text == "строк,"
                } else {
                    text == draft || text == source
                }) {
                    continue;
                }
                assert!(!t.galley.elided);
                for section in &t.galley.job.sections {
                    assert_eq!(section.format.font_id, expected, "{view:?} / {text}");
                }
                let bounds = t.galley.mesh_bounds.translate(t.pos.to_vec2());
                assert!(
                    item.clip_rect.expand(1.).contains_rect(bounds),
                    "{view:?}: {bounds:?}"
                );
                rects.push(bounds);
            }
            assert_eq!(rects.len(), if cover { 2 } else { 1 }, "{view:?}");
            if view == Syllables {
                previous = Some(rects);
            } else if view == Columns {
                assert_eq!(previous.as_ref(), Some(&rects));
            }
        }
    }
}

#[test]
fn syllable_view_shows_each_verse_once_in_both_editors_and_after_swapping() {
    let mut p = panel();
    let original = p.app.snapshot();
    p.click("Размер");
    p.click("По слогам");
    let main = p.app.poem_editor_id.unwrap();
    for mode in ["Соло", "Кавер", "Поменять местами"] {
        if mode != "Соло" {
            p.click(mode);
        }
        read(&mut p);
        let frame = p.frame(vec![]);
        let check = |id: egui::Id, text: &str| {
            let first = grid_cell(&p, id, 0, 0);
            let second = grid_cell(&p, id, 1, 0);
            assert_eq!(first.bottom(), second.top(), "extra line in {mode}");
            let painted: Vec<_> = frame
                .shapes
                .iter()
                .filter_map(|item| {
                    let egui::Shape::Text(t) = &item.shape else {
                        return None;
                    };
                    let center = t.pos + t.galley.rect.center().to_vec2();
                    (first.contains(center)
                        && t.galley.text() != "?"
                        && !t.galley.rows[0].visuals.glyph_vertex_range.is_empty())
                    .then_some(t.galley.text())
                })
                .collect();
            assert_eq!(
                painted,
                ["За"],
                "first syllable must be painted exactly once"
            );
            for item in &frame.shapes {
                match &item.shape {
                    egui::Shape::Text(t) if t.galley.text() == text => {
                        assert!(t
                            .galley
                            .rows
                            .iter()
                            .all(|row| row.visuals.glyph_vertex_range.is_empty()));
                    }
                    egui::Shape::Vec(shapes) => {
                        assert!(!shapes
                            .iter()
                            .any(|s| matches!(s, egui::Shape::Rect(r) if r.rect == first)));
                    }
                    _ => {}
                }
            }
        };
        check(main, &p.app.text);
        if mode != "Соло" {
            check(p.app.secondary_editor_id(), &p.app.secondary_text);
        }
        assert_eq!(p.app.text, original.text);
        assert_eq!(p.app.secondary_text, "Замок\nЗа рекой рассвет");
        assert!(p.app.undo.is_empty());
    }
    let target = grid_cell(&p, main, 0, 1);
    p.click_at(target.center());
    assert_eq!(cursor(&p.ctx, main), 3);
    p.frame(vec![Event::Text("!".into())]);
    assert_eq!(p.app.text, "Зам!ок\nДо первых птиц");
    assert_eq!(p.app.secondary_text, "Замок\nЗа рекой рассвет");
    p.app.undo();
    assert_eq!(p.app.text, original.text);
    p.click("Размер");
    let frame = p.frame(vec![]);
    assert!(frame.shapes.iter().any(|s| matches!(&s.shape, egui::Shape::Text(t)
        if t.galley.text() == original.text && !t.galley.rows[0].visuals.glyph_vertex_range.is_empty())));
    assert!(p
        .ctx
        .read_response(main.with("inline_meter").with((0usize, 1usize)))
        .is_none());
}

fn slot_fill(frame: &egui::FullOutput, cell: egui::Rect) -> egui::Color32 {
    frame
        .shapes
        .iter()
        .find_map(|item| match &item.shape {
            egui::Shape::Vec(shapes) => shapes.iter().find_map(|s| match s {
                egui::Shape::Rect(r) if r.rect == cell => Some(r.fill),
                _ => None,
            }),
            _ => None,
        })
        .expect("missing vertical syllable band")
}

#[test]
fn columns_highlight_the_same_syllable_in_both_texts_and_keep_them_editable() {
    let mut p = panel();
    p.click("Размер");
    p.click("Колонки");
    read(&mut p);
    let main = p.app.poem_editor_id.unwrap();
    let first = grid_cell(&p, main, 0, 1);
    let second = grid_cell(&p, main, 1, 1);
    assert_eq!(first.left(), second.left());
    assert_eq!(first.bottom(), second.top());
    p.click("Кавер");
    read(&mut p);
    let source = p.app.secondary_editor_id();
    for swapped in [false, true] {
        if swapped {
            p.click("Поменять местами");
        }
        let before = p.frame(vec![Event::PointerGone]);
        let a = grid_cell(&p, source, 0, 1);
        let b = grid_cell(&p, main, 0, 1);
        assert_eq!(a.left() > b.left(), swapped);
        let target = if swapped { b } else { a };
        p.frame(vec![Event::PointerMoved(target.center())]);
        let hovered = p.frame(vec![]);
        for id in [source, main] {
            for line in [0, 1] {
                let same = grid_cell(&p, id, line, 1);
                let adjacent = grid_cell(&p, id, line, 0);
                assert_ne!(slot_fill(&before, same), slot_fill(&hovered, same));
                assert_eq!(slot_fill(&before, adjacent), slot_fill(&hovered, adjacent));
            }
        }
        let counts = label(&hovered, if swapped { "4 / 5" } else { "5 / 4" });
        p.click_at(counts.center());
        assert!(p.app.tools.columns());
        assert_eq!(p.app.meter_line, Some(1));
    }
    let other = grid_cell(&p, source, 0, 1);
    p.click_at(other.center());
    assert_eq!(cursor(&p.ctx, source), 3);
    p.frame(vec![Event::Text("!".into())]);
    assert_eq!(p.app.secondary_text, "Зам!ок\nЗа рекой рассвет");
    assert_eq!(p.app.text, "Замок\nДо первых птиц");
    p.app.undo();
    assert_eq!(p.app.secondary_text, "Замок\nЗа рекой рассвет");
}

#[test]
fn syllable_views_keep_compared_lines_level_after_a_wrap_in_one_text() {
    for view in [storage::MeterView::Columns, storage::MeterView::Syllables] {
        let mut p = panel();
        p.size = egui::vec2(980., 1160.);
        p.app.panels.pin_outline = true;
        p.app.panels.pin_rhymes = true;
        p.app
            .replace_document("И погасли огни.\nЗамок".into(), None);
        p.app.right_chosen = true;
        p.app.secondary_text = "Догорают фонари.\nЗамок".into();
        p.app.tools.meter = true;
        p.app.tools.view = view;
        p.app.switch_tab(EditorTab::Cover);
        read(&mut p);
        let main = p.app.poem_editor_id.unwrap();
        let source = p.app.secondary_editor_id();
        for swap in [false, true] {
            if swap {
                p.click("Поменять местами");
            }
            p.frame(vec![]);
            let shorter = grid_cell(&p, main, 0, 5);
            let longer = grid_cell(&p, source, 0, 6);
            assert!(longer.top() > shorter.top());
            let next = grid_cell(&p, main, 1, 0);
            assert_eq!(next.top(), grid_cell(&p, source, 1, 0).top());
            assert_eq!(next.top(), longer.bottom());
        }
        let cell = grid_cell(&p, main, 0, 5);
        p.click_at(cell.center());
        assert_eq!(cursor(&p.ctx, main), "И погасли огн".chars().count());
        p.frame(vec![Event::Text("!".into())]);
        assert_eq!(p.app.text, "И погасли огн!и.\nЗамок");
    }
}

#[test]
fn columns_distinguish_stanza_padding_from_an_actual_missing_beat() {
    let mut p = panel();
    let text = "Луна́ луна́\nЛуна́\n\nМа́ма\n[Припев]\nЛуна́";
    p.app.replace_document(text.into(), None);
    p.app.tools.meter = true;
    p.app.tools.view = storage::MeterView::Columns;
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
    p.app.meter_overrides = vec![iamb, chorus];
    read(&mut p);
    let id = p.app.poem_editor_id.unwrap();
    focus_poem_cursor(&p.ctx, id, 0);
    p.frame(vec![]);
    let frame = p.frame(vec![]);
    let first = grid_cell(&p, id, 0, 3);
    let second = grid_cell(&p, id, 1, 1);
    let empty = first.translate(egui::vec2(0., second.top() - first.top()));
    let colors = colors_for(&p.ctx);
    assert_eq!(slot_fill(&frame, empty), colors.meter_gap);
    assert_eq!(slot_fill(&frame, second), colors.meter_strong);
    assert_eq!(
        slot_fill(&frame, grid_cell(&p, id, 1, 0)),
        colors.meter_weak
    );
    assert_eq!(
        slot_fill(&frame, grid_cell(&p, id, 3, 0)),
        colors.meter_extra
    );
    assert_eq!(
        slot_fill(&frame, grid_cell(&p, id, 3, 1)),
        colors.meter_missed
    );
    assert_eq!(
        slot_fill(&frame, grid_cell(&p, id, 5, 3)),
        colors.meter_missed
    );
    for line in [1usize, 2, 3, 4] {
        assert!(p
            .ctx
            .read_response(id.with("inline_meter").with((line, 3usize)))
            .is_none());
    }
    let bands = frame
        .shapes
        .iter()
        .filter_map(|s| match &s.shape {
            egui::Shape::Vec(v)
                if v.iter()
                    .any(|s| matches!(s, egui::Shape::Rect(r) if r.rect == empty)) =>
            {
                Some(v.len())
            }
            _ => None,
        })
        .sum::<usize>();
    assert_eq!(bands, 4 + 4 + 2 + 4);
    let count = p
        .ctx
        .read_response(id.with("inline_meter").with(("count", 0usize)))
        .unwrap();
    assert!((0.0..=8.).contains(&(count.rect.left() - first.right())));
    p.click_at(count.rect.center());
    assert!(p.app.tools.columns());
    assert_eq!(p.app.text, text);
}

#[test]
fn syllable_stress_marks_open_the_picker_but_text_places_the_caret() {
    for (view, other) in [("Колонки", "По слогам"), ("По слогам", "Колонки")]
    {
        let mut p = panel();
        p.click("Размер");
        p.click(view);
        p.click("Ударения");
        read(&mut p);
        let id = p.app.poem_editor_id.unwrap();
        let cell = grid_cell(&p, id, 0, 1);
        let frame = p.frame(vec![]);
        let question = visible(&frame)
            .find(|(s, r)| *s == "?" && cell.contains(r.center()))
            .unwrap()
            .1;
        p.click_at(question.center());
        assert_eq!(p.app.stress_selected, Some(0));
        p.press(Key::Enter, Modifiers::NONE);
        assert_eq!(p.app.stress_marks[0].vowel, Some(1));
        read(&mut p);
        p.click_at(cell.center());
        assert_eq!(cursor(&p.ctx, id), 3);
        assert!(p.app.stress_selected.is_none());
        assert_eq!(p.app.text, "Замок\nДо первых птиц");
        p.click(other);
        assert_eq!(cursor(&p.ctx, id), 3);
        p.click("Схема");
        assert_eq!(cursor(&p.ctx, id), 3);
    }
}
