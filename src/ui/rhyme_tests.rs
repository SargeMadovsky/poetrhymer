use super::*;
use egui::containers::panel::PanelState;
use egui::{Event, FullOutput, Rect};

struct Panel {
    ctx: egui::Context,
    app: PoetApp,
    size: egui::Vec2,
}

impl Panel {
    fn new(scale: f32) -> Self {
        let ctx = egui::Context::default();
        let mut app = PoetApp::new(&ctx, None);
        ctx.set_pixels_per_point(scale);
        // Consecutive DPI cases share the test thread's local history.
        app.replace_document(SAMPLE.to_owned(), None);
        app.select_word(app.text.find("фуража").unwrap());
        app.search_due = None;
        app.candidates = (0..215)
            .map(|i| {
                let word = if i == 0 {
                    "багажа".into()
                } else {
                    format!("рифма-{i}")
                };
                core::Candidate {
                    stressed: word.clone(),
                    word,
                    syllables: 3,
                    part_of_speech: "",
                    score: if i < 200 { 120 } else { 40 },
                    frequency: 0,
                }
            })
            .collect();
        let mut panel = Self {
            ctx,
            app,
            size: egui::vec2(980., 760.),
        };
        panel.frame(vec![]); // apply the zoom change before setting the logical size
        panel
    }

    fn frame(&mut self, events: Vec<Event>) -> FullOutput {
        let mut input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, self.size)),
            time: Some(self.ctx.input(|i| i.time) + 0.2),
            events,
            ..Default::default()
        };
        self.app.tab_shortcuts(&self.ctx, &mut input);
        self.ctx.run(input, |ctx| {
            self.app.tool_shortcuts(ctx);
            self.app.workspace(ctx);
            self.app.font_window(ctx);
        })
    }

    fn click(&mut self, text: &str) -> FullOutput {
        let pos = label(&self.frame(vec![]), text).center();
        self.click_at(pos)
    }

    fn press(&mut self, key: egui::Key, modifiers: egui::Modifiers) -> FullOutput {
        self.frame(vec![Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers,
        }])
    }

    fn f11(&mut self) -> FullOutput {
        self.frame(
            [true, false]
                .map(|pressed| Event::Key {
                    key: egui::Key::F11,
                    physical_key: None,
                    pressed,
                    repeat: false,
                    modifiers: egui::Modifiers::NONE,
                })
                .to_vec(),
        )
    }

    fn click_at(&mut self, pos: egui::Pos2) -> FullOutput {
        for pressed in [true, false] {
            self.frame(vec![
                Event::PointerMoved(pos),
                Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: egui::Modifiers::NONE,
                },
            ]);
        }
        self.frame(vec![Event::PointerGone]);
        self.frame(vec![])
    }
}

fn visible(frame: &FullOutput) -> impl Iterator<Item = (&str, Rect)> {
    frame.shapes.iter().filter_map(|s| {
        let egui::Shape::Text(t) = &s.shape else {
            return None;
        };
        let text = t.galley.text();
        let rect = t.galley.rect.translate(t.pos.to_vec2());
        // Count complete result buttons, excluding partially visible rows at the scroll edge.
        let bounds = if text == "багажа" || text.starts_with("рифма-") {
            rect.expand2(egui::vec2(0., 7.))
        } else {
            rect
        };
        s.clip_rect.contains_rect(bounds).then_some((text, rect))
    })
}

fn label(frame: &FullOutput, text: &str) -> Rect {
    visible(frame)
        .find(|(s, _)| *s == text)
        .unwrap_or_else(|| panic!("missing or clipped label: {text}"))
        .1
}

#[test]
fn hover_changes_only_the_pointed_ending_and_leaves_the_selection_in_place() {
    let mut panel = Panel::new(1.);
    let editor = |frame: &FullOutput| {
        frame
            .shapes
            .iter()
            .find_map(|s| match &s.shape {
                egui::Shape::Text(t) if t.galley.text() == SAMPLE => {
                    Some((t.pos, t.galley.clone()))
                }
                _ => None,
            })
            .unwrap()
    };
    let (origin, text) = editor(&panel.frame(vec![]));
    let hovered = SAMPLE.find("спеша").unwrap();
    let selected = SAMPLE.find("фуража").unwrap();
    let color = |text: &egui::Galley, byte| {
        text.job
            .sections
            .iter()
            .find(|s| s.byte_range.contains(&byte))
            .unwrap()
            .format
            .color
    };
    let cursor = egui::text::CCursor::new(core::byte_to_char(SAMPLE, hovered) + 2);
    let point = origin + text.pos_from_ccursor(cursor).center().to_vec2();
    assert_eq!(color(&text, hovered), crate::ui::theme::DARK.ink);
    assert_eq!(color(&text, selected), crate::ui::theme::DARK.accent);
    panel.frame(vec![Event::PointerMoved(point)]);
    let (_, words) = editor(&panel.frame(vec![]));
    assert_eq!(color(&words, hovered), crate::ui::theme::DARK.accent);
    assert_eq!(color(&words, selected), crate::ui::theme::DARK.accent);
    assert_eq!(
        color(&words, SAMPLE.find("Петрович").unwrap()),
        crate::ui::theme::DARK.ink
    );
    panel.frame(vec![Event::PointerGone]);
    let (_, words) = editor(&panel.frame(vec![]));
    assert_eq!(color(&words, hovered), crate::ui::theme::DARK.ink);
    assert_eq!(panel.app.selection.as_ref().unwrap().span.start, selected);
}

#[test]
fn focus_keeps_selection_and_panel_preferences_across_window_sizes() {
    use egui::text::{CCursor, CCursorRange};
    let mut panel = Panel::new(1.);
    panel.app.panels.pin_outline = true;
    panel.app.panels.pin_rhymes = true;
    let editor = panel.app.poem_editor_id.unwrap();
    let mut state = egui::TextEdit::load_state(&panel.ctx, editor).unwrap();
    state
        .cursor
        .set_char_range(Some(CCursorRange::two(CCursor::new(15), CCursor::new(25))));
    state.store(&panel.ctx, editor);
    panel.ctx.memory_mut(|m| m.request_focus(editor));
    panel.ctx.enable_accesskit();
    panel.f11();
    for (w, h) in [(980., 760.), (1320., 860.), (1920., 1080.), (980., 760.)] {
        panel.size = egui::vec2(w, h);
        let frame = panel.frame(vec![]);
        assert!(panel.app.focus_mode.active);
        assert!(!panel.app.rhymes_visible() && !panel.app.outline_visible());
        let output = frame.platform_output.accesskit_update.unwrap();
        assert!(output
            .nodes
            .iter()
            .all(|(_, n)| n.role() != egui::accesskit::Role::Tab));
        let field = output
            .nodes
            .iter()
            .find(|(id, _)| *id == editor.value().into())
            .unwrap()
            .1
            .bounds()
            .unwrap();
        assert!(
            (field.x0 + field.x1 - f64::from(w)).abs() < 5.0,
            "{field:?}"
        );
        assert!(field.width() <= 661.0 && field.width() >= 610.0);
        assert!(panel.ctx.memory(|m| m.has_focus(editor)));
    }
    let frame = panel.f11();
    assert!(!panel.app.focus_mode.active);
    assert!(panel.app.panels.pin_rhymes && panel.app.panels.pin_outline);
    assert!(panel.app.rhymes_visible() && panel.app.outline_visible());
    assert_eq!(panel.app.poem_editor_id, Some(editor));
    let range = egui::TextEdit::load_state(&panel.ctx, editor)
        .unwrap()
        .cursor
        .char_range()
        .unwrap();
    assert_eq!((range.secondary.index, range.primary.index), (15, 25));
    label(&frame, "Открыть");
    label(&frame, "Рифмы");
    assert_eq!(panel.app.text, SAMPLE);
}

#[test]
fn focus_menu_mouse_exit_and_typing_share_one_document() {
    let mut panel = Panel::new(1.);
    let editor = panel.app.poem_editor_id.unwrap();
    focus_poem_cursor(&panel.ctx, editor, 11);
    panel.click("Ещё");
    panel.click("Концентрация");
    assert!(panel.app.focus_mode.active);
    panel.frame(vec![Event::Text("Тут ".into())]);
    assert_eq!(panel.app.text, SAMPLE.replacen("«Где", "Тут «Где", 1));
    let pos = egui::pos2(panel.size.x - 80., 24.);
    let frame = panel.frame(vec![Event::PointerMoved(pos)]);
    let exit = label(&frame, "Выйти · F11");
    panel.click_at(exit.center());
    assert!(!panel.app.focus_mode.active);
    assert!(panel.ctx.memory(|m| m.has_focus(editor)));
    let range = egui::TextEdit::load_state(&panel.ctx, editor)
        .unwrap()
        .cursor
        .char_range()
        .unwrap();
    assert_eq!(range.primary.index, 15);
    panel.app.undo();
    assert_eq!(panel.app.text, SAMPLE);
}

#[test]
fn temporary_rhymes_in_focus_close_before_escape_exits_the_mode() {
    use egui::{Key, Modifiers};
    let mut panel = Panel::new(1.);
    panel.click("Рифмы");
    assert!(!panel.app.rhymes_visible());
    let editor = panel.app.poem_editor_id.unwrap();
    focus_poem_cursor(
        &panel.ctx,
        editor,
        core::byte_to_char(SAMPLE, SAMPLE.find("фуража").unwrap()),
    );
    panel.f11();
    panel.press(Key::R, Modifiers::COMMAND);
    assert!(panel.app.rhymes_visible());
    panel.press(Key::Escape, Modifiers::NONE);
    assert!(panel.app.focus_mode.active && !panel.app.rhymes_visible());
    assert!(panel.ctx.memory(|m| m.has_focus(editor)));
    panel.press(Key::Escape, Modifiers::NONE);
    assert!(!panel.app.focus_mode.active && !panel.app.rhymes_visible());
    assert_eq!(panel.app.text, SAMPLE);
}

fn panel_rect(panel: &Panel, id: &str) -> Rect {
    PanelState::load(&panel.ctx, egui::Id::new(id))
        .unwrap()
        .rect
}

// Test hit targets as well as the painted labels, including the two icon-only arrows.
fn control_bounds(frame: &FullOutput, name: &str) -> Rect {
    let bounds = frame
        .platform_output
        .accesskit_update
        .as_ref()
        .unwrap()
        .nodes
        .iter()
        .find(|(_, node)| node.label() == Some(name))
        .unwrap_or_else(|| panic!("missing control: {name}"))
        .1
        .bounds()
        .unwrap();
    Rect::from_min_max(
        egui::pos2(bounds.x0 as f32, bounds.y0 as f32),
        egui::pos2(bounds.x1 as f32, bounds.y1 as f32),
    )
}

fn assert_columns(panel: &Panel, frame: &FullOutput) -> [Rect; 3] {
    let tabs = panel_rect(panel, "editor_tools");
    let commands = panel_rect(panel, "editor_commands");
    let left = panel_rect(panel, "outline");
    let right = panel_rect(panel, "rhymes");
    assert!(left.contains_rect(label(frame, "Структура")));
    assert!(right.contains_rect(label(frame, "Рифмы")));
    for row in [tabs, commands] {
        assert!((row.left() - left.right()).abs() < 1., "{left:?} {row:?}");
        assert!((row.right() - right.left()).abs() < 1., "{right:?} {row:?}");
        assert!(row.width() >= 429.9, "{row:?}");
    }
    assert!((tabs.top() - left.top()).abs() < 1. && (tabs.top() - right.top()).abs() < 1.);
    assert!((tabs.bottom() - commands.top()).abs() < 1.);
    for names in [
        &["Новый текст", "Открыть", "Сохранить", "Ещё"][..],
        &["Структура", "Форматирование", "Ударения", "Размер", "Рифмы"][..],
    ] {
        let mut previous = label(frame, names[0]);
        for name in &names[1..] {
            let current = label(frame, name);
            assert!(current.left() >= previous.right() && current.right() <= panel.size.x);
            assert!((previous.center().y - current.center().y).abs() < 6.);
            previous = current;
        }
    }
    let mut actions = match panel.app.editor_tab {
        EditorTab::Format => vec![label(frame, "Расставить теги")],
        EditorTab::Stress => vec![label(frame, "Скопировать с ударениями"), label(frame, "?")],
        EditorTab::Meter => vec![
            label(frame, "По слогам"),
            label(frame, "Схема"),
            visible(frame)
                .find(|(s, _)| matches!(*s, "Настройки" | "Настройки размера"))
                .expect("missing meter settings")
                .1,
        ],
    };
    actions.extend(["Отменить", "Повторить", "Найти"].map(|name| control_bounds(frame, name)));
    label(frame, "Найти");
    for rect in &actions {
        assert!(
            commands.expand(0.5).contains_rect(*rect),
            "{commands:?} {rect:?}"
        );
    }
    assert!(
        actions
            .windows(2)
            .all(|pair| pair[0].right() <= pair[1].left()),
        "{actions:?}"
    );
    ["Форматирование", "Ударения", "Размер"].map(|name| {
        let rect = control_bounds(frame, name);
        assert!(tabs.expand(0.5).contains_rect(rect), "{tabs:?} {rect:?}");
        rect
    })
}

#[test]
fn long_status_wraps_beside_history_then_restores_the_editor_height() {
    let mut panel = Panel::new(1.);
    panel.app.fonts = fonts::Settings::new(
        &panel.ctx,
        storage::FontPreferences {
            reading_mode: true,
            reading_fonts: [
                storage::ReadingFont::System,
                storage::ReadingFont::OpenDyslexic,
            ],
            ..Default::default()
        },
    );
    panel.app.dictionary_loading = Some("Rhymes".into());
    let message = "Проверяем сохранение правок и восстановление текста после обновления приложения. Словарь загружается в фоне.";
    panel.app.set_status(message, false);
    let frame = panel.frame(vec![]);
    let wrapped = label(&frame, message);
    assert!(wrapped.height() > 34.);
    check_text_widths(&frame);
    panel.app.set_status("", false);
    panel.frame(vec![]);
    assert!((panel_rect(&panel, "status").height() - 34.).abs() < 1.);
}

#[test]
fn selected_rhyme_survives_preview_expansion_and_resizing() {
    for scale in [1., 1.25, 1.5] {
        let mut panel = Panel::new(scale);
        panel.app.fonts = fonts::Settings::new(
            &panel.ctx,
            storage::FontPreferences {
                reading_mode: true,
                ..Default::default()
            },
        );
        panel.app.rhyme_mode = core::RhymeMode::All;
        panel.size = egui::vec2(1320., 860.);
        panel.frame(vec![]);
        panel.app.chosen = Some(150);
        panel.app.reveal_candidate = true;
        for size in [(1320., 860.), (980., 760.), (1320., 860.)] {
            panel.size = egui::vec2(size.0, size.1);
            for _ in 0..4 {
                panel.frame(vec![]);
            }
            let frame = panel.frame(vec![]);
            label(&frame, "рифма-150");
            label(&frame, "Заменить слово");
            assert_eq!(panel.app.chosen, Some(150));
        }
    }
}

#[test]
fn loading_and_controls_stay_inside_the_narrow_rhyme_panel() {
    for scale in [1., 1.25, 1.5] {
        for light in [false, true] {
            let mut panel = Panel::new(scale);
            panel.app.light_theme = light;
            theme::apply(&panel.ctx, light);
            panel.app.fonts = fonts::Settings::new(
                &panel.ctx,
                storage::FontPreferences {
                    reading_mode: true,
                    ..Default::default()
                },
            );
            panel.app.candidates.clear();
            panel.app.lexicon = None;
            panel.app.dictionary_loading = Some("Rhymes".into());
            for width in [290., 335., 400.] {
                let rect = Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(width, 760.));
                panel
                    .ctx
                    .data_mut(|data| data.insert_persisted("rhymes".into(), PanelState { rect }));
                panel.frame(vec![]);
                let frame = panel.frame(vec![]);
                let column = panel_rect(&panel, "rhymes");
                let text = label(&frame, "Подготавливаем словарь Rhymes…");
                assert!(
                    column.shrink2(egui::vec2(15., 0.)).contains_rect(text),
                    "{column:?} {text:?}"
                );
                for section in ["Строка и ударение", "Фильтры"] {
                    panel.click(section);
                    let open = panel.frame(vec![]);
                    check_text_widths(&open);
                    panel.click(section);
                }
            }
        }
    }
}

fn check_text_widths(frame: &FullOutput) {
    for shape in &frame.shapes {
        let egui::Shape::Text(t) = &shape.shape else {
            continue;
        };
        let clip = shape.clip_rect.expand(1.);
        let rect = t.galley.rect.translate(t.pos.to_vec2());
        if clip.intersects(rect) {
            assert!(
                clip.left() <= rect.left() && rect.right() <= clip.right(),
                "clipped {:?} at {rect:?} by {clip:?}",
                t.galley.text()
            );
        }
    }
}

#[test]
fn three_columns_and_context_commands_fit_when_resizing_the_window() {
    check_resizing(Default::default());
}

#[test]
fn open_dyslexic_keeps_all_tab_controls_reachable() {
    for (dyslexic_verse, dyslexic_interface) in [(true, true), (true, false), (false, true)] {
        let mut prefs = storage::FontPreferences::default();
        prefs.migrate_bundled_font(dyslexic_verse, dyslexic_interface);
        check_resizing(prefs);
    }
}

#[cfg(windows)]
#[test]
fn installed_ui_and_verse_faces_fit_at_every_supported_scale() {
    check_resizing(storage::FontPreferences {
        verse: "Times New Roman".into(),
        interface: "Verdana".into(),
        ..Default::default()
    });
}

fn check_resizing(preferences: storage::FontPreferences) {
    for light in [false, true] {
        for scale in [1., 1.25, 1.5] {
            let mut panel = Panel::new(scale);
            panel.app.fonts = fonts::Settings::new(&panel.ctx, preferences.clone());
            panel.app.light_theme = light;
            theme::apply(&panel.ctx, light);
            panel.ctx.enable_accesskit();
            panel.app.panels.pin_outline = true;
            panel.app.panels.pin_rhymes = true;
            for (w, h) in [
                (980., 760.),
                (1083., 760.),
                (1084., 760.),
                (1088., 768.),
                (1320., 860.),
                (1920., 1080.),
                (980., 760.),
            ] {
                panel.size = egui::vec2(w, h);
                let mut previous = None;
                for tab in [EditorTab::Format, EditorTab::Stress, EditorTab::Meter] {
                    panel.app.switch_tab(tab);
                    let output = panel.frame(vec![]);
                    check_text_widths(&output);
                    let targets = assert_columns(&panel, &output);
                    if let Some(before) = previous {
                        assert_eq!(before, targets, "tabs moved at {w}×{h}, scale {scale}");
                    }
                    previous = Some(targets);
                }
            }
        }
    }
}

#[test]
fn wide_sidebars_shrink_for_the_editor_and_collapsing_them_keeps_tabs_in_place() {
    let mut panel = Panel::new(1.);
    panel.ctx.enable_accesskit();
    panel.size = egui::vec2(1920., 1080.);
    // Reproduce a window resized after the user dragged both dividers out to their limits.
    for (id, width) in [("outline", 250.), ("rhymes", 460.)] {
        let rect = Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(width, 900.));
        panel
            .ctx
            .data_mut(|data| data.insert_persisted(egui::Id::new(id), PanelState { rect }));
    }
    let wide = panel.frame(vec![]);
    assert_columns(&panel, &wide);
    assert_eq!(panel_rect(&panel, "outline").width(), 250.);
    assert_eq!(panel_rect(&panel, "rhymes").width(), 460.);
    panel.size = egui::vec2(980., 760.);
    let narrow = panel.frame(vec![]);
    let targets = assert_columns(&panel, &narrow);
    let original_width = panel_rect(&panel, "editor_commands").width();
    for name in ["Структура", "Рифмы", "Рифмы", "Структура"] {
        let output = panel.click(name);
        let current =
            ["Форматирование", "Ударения", "Размер"].map(|tab| control_bounds(&output, tab));
        assert_eq!(current, targets, "tabs shifted after toggling {name}");
        if !panel.app.outline_visible() || !panel.app.rhymes_visible() {
            assert!(panel_rect(&panel, "editor_commands").width() > original_width);
        } else {
            assert_columns(&panel, &output);
        }
    }
    assert!(panel.app.outline_visible() && panel.app.rhymes_visible());
}

#[test]
fn accessible_tabs_have_one_selection_and_preserve_the_editor_cursor() {
    use egui::accesskit::{Action, ActionRequest, Role};
    let mut panel = Panel::new(1.);
    panel.ctx.enable_accesskit();
    let id = panel.app.poem_editor_id.unwrap();
    focus_poem_cursor(&panel.ctx, id, 13);
    let tree = panel
        .frame(vec![])
        .platform_output
        .accesskit_update
        .unwrap();
    let (_, group) = tree
        .nodes
        .iter()
        .find(|(_, n)| n.role() == Role::TabList)
        .unwrap();
    let tabs: Vec<_> = tree
        .nodes
        .iter()
        .filter(|(_, n)| n.role() == Role::Tab)
        .collect();
    assert_eq!(tabs.len(), 3);
    assert!(tabs.iter().all(|(id, _)| group.children().contains(id)));
    assert!(tree
        .nodes
        .iter()
        .any(|(_, n)| n.label() == Some("Текст стихотворения")));
    assert!(tabs
        .iter()
        .any(|(_, n)| n.label() == Some("Форматирование") && n.is_selected() == Some(true)));
    let frame = panel.press(egui::Key::Tab, egui::Modifiers::COMMAND);
    assert!(panel.app.editor_tab == EditorTab::Stress);
    let tree = frame.platform_output.accesskit_update.unwrap();
    assert_eq!(tree.focus, id.value().into());
    let cursor = egui::TextEdit::load_state(&panel.ctx, id)
        .unwrap()
        .cursor
        .char_range()
        .unwrap();
    assert_eq!(cursor.primary.index, 13);
    panel.press(
        egui::Key::Tab,
        egui::Modifiers::COMMAND | egui::Modifiers::SHIFT,
    );
    assert!(panel.app.editor_tab == EditorTab::Format);
    let target = tabs
        .iter()
        .find(|(_, n)| n.label() == Some("Размер"))
        .unwrap()
        .0;
    let frame = panel.frame(vec![Event::AccessKitActionRequest(ActionRequest {
        action: Action::Click,
        target,
        data: None,
    })]);
    let tree = frame.platform_output.accesskit_update.unwrap();
    let selected: Vec<_> = tree
        .nodes
        .iter()
        .filter(|(_, n)| n.role() == Role::Tab && n.is_selected() == Some(true))
        .collect();
    assert_eq!(selected.len(), 1);
    assert_eq!(selected[0].0, target);
    assert!(panel.app.editor_tab == EditorTab::Meter);
}

#[test]
fn keyboard_rhymes_wait_for_results_preview_cancel_apply_and_undo() {
    use egui::{Key, Modifiers};
    for (tab, compact) in [
        (EditorTab::Format, false),
        (EditorTab::Stress, true),
        (EditorTab::Meter, false),
    ] {
        let mut panel = Panel::new(1.);
        panel.ctx.enable_accesskit();
        panel.app.switch_tab(tab);
        panel.app.compact_rhymes = compact;
        let editor = panel.app.poem_editor_id.unwrap();
        let index = core::byte_to_char(SAMPLE, SAMPLE.find("Заготовил").unwrap());
        focus_poem_cursor(&panel.ctx, editor, index);
        for cancel in [true, false] {
            let candidates = std::mem::take(&mut panel.app.candidates);
            panel.press(Key::R, Modifiers::COMMAND);
            assert!(panel.app.rhymes_visible() && panel.app.search_due.is_some());
            assert_eq!(panel.app.selection.as_ref().unwrap().word, "фуража");
            assert!(panel.ctx.memory(|m| m.has_focus("rhyme_anchor".into())));
            panel.app.search_due = None;
            panel.app.candidates = candidates;
            panel.frame(vec![]);
            assert_eq!(panel.app.chosen, Some(0));
            panel.press(Key::ArrowDown, Modifiers::NONE);
            let output = panel.frame(vec![]);
            assert_eq!(panel.app.chosen, Some(1));
            let tree = output.platform_output.accesskit_update.unwrap();
            assert!(tree.nodes.iter().any(
                |(id, n)| *id == tree.focus && n.label().is_some_and(|s| s.contains("рифма-1"))
            ));
            panel.press(Key::ArrowUp, Modifiers::NONE);
            assert_eq!(panel.app.chosen, Some(0));
            assert_eq!(panel.app.text, SAMPLE);
            if cancel {
                panel.press(Key::Escape, Modifiers::NONE);
                assert!(panel.app.chosen.is_none());
                assert_eq!(panel.app.text, SAMPLE);
            } else {
                panel.press(Key::Enter, Modifiers::NONE);
                assert_eq!(panel.app.text, SAMPLE.replace("фуража", "багажа"));
                panel.app.undo();
                assert_eq!(panel.app.text, SAMPLE);
            }
            assert!(panel.ctx.memory(|m| m.has_focus(editor)));
        }
    }
}

#[test]
fn keyboard_rhymes_ignore_headings_and_allow_a_manual_anchor() {
    use egui::{Key, Modifiers};
    let mut panel = Panel::new(1.);
    let candidates = std::mem::take(&mut panel.app.candidates);
    let editor = panel.app.poem_editor_id.unwrap();
    let text = "[Куплет]\n\nОдна строка.";
    panel.app.replace_document(text.to_owned(), None);
    panel.frame(vec![]);
    for cursor in [2, 9] {
        focus_poem_cursor(&panel.ctx, editor, cursor);
        panel.press(Key::R, Modifiers::COMMAND);
        assert!(panel.app.selection.is_none() && panel.app.status_is_error);
        assert!(panel.ctx.memory(|m| m.has_focus(editor)));
    }
    focus_poem_cursor(&panel.ctx, editor, text.chars().count());
    panel.press(Key::R, Modifiers::COMMAND);
    assert_eq!(panel.app.selection.as_ref().unwrap().word, "строка");
    assert!(panel.app.anchor.is_empty());
    panel.frame(vec![Event::Text("спеша".into())]);
    assert_eq!(panel.app.anchor, "спеша");
    panel.app.candidates = candidates;
    panel.app.search_due = None;
    panel.frame(vec![]);
    assert!(panel.app.chosen.is_none());
    panel.press(Key::Enter, Modifiers::NONE);
    assert_eq!(panel.app.chosen, Some(0));
    panel.press(Key::Escape, Modifiers::NONE);
    assert!(panel.ctx.memory(|m| m.has_focus(editor)));
    assert_eq!(panel.app.text, text);
}

#[test]
fn keyboard_preview_crosses_pages_and_returns_without_changing_text() {
    use egui::{Key, Modifiers};
    let mut panel = Panel::new(1.25);
    panel.app.chosen = Some(99);
    panel.app.focus_rhyme = true;
    panel
        .ctx
        .memory_mut(|m| m.request_focus("rhyme_anchor".into()));
    panel.frame(vec![]);
    panel.press(Key::ArrowDown, Modifiers::NONE);
    assert_eq!((panel.app.chosen, panel.app.rhyme_page), (Some(100), 1));
    label(&panel.frame(vec![]), "рифма-100");
    panel.press(Key::ArrowUp, Modifiers::NONE);
    assert_eq!((panel.app.chosen, panel.app.rhyme_page), (Some(99), 0));
    label(&panel.frame(vec![]), "рифма-99");
    assert_eq!(panel.app.text, SAMPLE);
}

#[test]
fn pinning_and_temporary_folding_keep_tab_positions_and_restore_preferences() {
    let tabs = |frame: &FullOutput| {
        ["Форматирование", "Ударения", "Размер"].map(|name| control_bounds(frame, name))
    };
    for scale in [1., 1.25, 1.5] {
        let mut panel = Panel::new(scale);
        panel.ctx.enable_accesskit();
        let initial = tabs(&panel.frame(vec![]));
        panel.click("Структура");
        panel.click("Рифмы");
        let preferences = panel.app.panels;
        assert!(!panel.app.outline_visible() && !panel.app.rhymes_visible());
        panel.click("Ещё");
        panel.click("Закрепить структуру");
        panel.click("Закрепить рифмы");
        let opened = panel.click("Ещё");
        assert_eq!(assert_columns(&panel, &opened), initial);
        panel.click("Структура");
        let folded = panel.click("Рифмы");
        assert!(!panel.app.outline_visible() && !panel.app.rhymes_visible());
        assert_eq!(tabs(&folded), initial);
        let saved = panel.app.recovery_session().panels;
        assert!(saved.pin_outline && saved.pin_rhymes);
        assert_eq!(saved.outline_hidden, preferences.outline_hidden);
        assert_eq!(saved.rhymes_open, preferences.rhymes_open);
        for (frame, open) in [(&opened, true), (&folded, false)] {
            for name in ["Структура", "Рифмы"] {
                let header = &frame
                    .platform_output
                    .accesskit_update
                    .as_ref()
                    .unwrap()
                    .nodes
                    .iter()
                    .find(|(_, node)| node.label() == Some(name))
                    .unwrap()
                    .1;
                assert_eq!(header.is_expanded(), Some(open));
                assert!(header.description().unwrap().contains("закреплена"));
            }
        }
        panel.f11();
        panel.f11();
        assert!(!panel.app.outline_visible() && !panel.app.rhymes_visible());
        for name in ["Ударения", "Форматирование"] {
            let restored = panel.click(name);
            assert!(panel.app.outline_visible() && panel.app.rhymes_visible());
            assert_eq!(assert_columns(&panel, &restored), initial);
        }
        panel.click("Ещё");
        panel.click("Закрепить структуру");
        panel.click("Закрепить рифмы");
        panel.click("Ещё");
        assert_eq!(panel.app.panels, preferences);
        assert!(!panel.app.outline_visible() && !panel.app.rhymes_visible());
    }
}

#[test]
fn panel_controls_keep_tab_preferences_and_selected_rhyme() {
    let mut panel = Panel::new(1.);
    panel.click("багажа");
    panel.click("Структура");
    panel.click("Рифмы");
    assert!(!panel.app.rhymes_visible() && !panel.app.outline_visible());
    panel.click("Ударения");
    assert!(!panel.app.rhymes_visible() && panel.app.outline_visible());
    panel.click("Ещё");
    panel.click("Закрепить рифмы");
    assert!(panel.app.panels.pin_rhymes);
    panel.click("Ещё");
    panel.click("Размер");
    assert!(panel.app.rhymes_visible());
    let output = panel.click("Форматирование");
    assert!(!panel.app.outline_visible());
    assert_eq!(panel.app.chosen, Some(0));
    label(&output, "Заменить слово");
    panel.click("Рифмы");
    assert!(!panel.app.rhymes_visible());
    assert!(panel.app.recovery_session().panels.pin_rhymes);
    assert!(panel.app.recovery_session().panels.outline_hidden[EditorTab::Format as usize]);

    // A click inside the final word must reopen the sidebar and leave the caret in the poem.
    let frame = panel.frame(vec![]);
    let pos = frame
        .shapes
        .iter()
        .find_map(|shape| match &shape.shape {
            egui::Shape::Text(t) if t.galley.text() == SAMPLE => {
                let offset = SAMPLE[..SAMPLE.find("фуража").unwrap()].chars().count() + 2;
                let cursor = t.galley.from_ccursor(egui::text::CCursor::new(offset));
                Some(t.pos + t.galley.pos_from_cursor(&cursor).center().to_vec2())
            }
            _ => None,
        })
        .unwrap();
    panel.click_at(pos);
    assert!(panel.app.rhymes_visible());
    assert!(panel
        .ctx
        .memory(|m| m.has_focus(panel.app.poem_editor_id.unwrap())));
}

#[test]
fn tag_button_converts_markdown_headings_and_supports_undo() {
    let mut panel = Panel::new(1.);
    let draft = "# Песня\n**Куплет 1**\nПервая строка\n## Припев\nВторая *строка*";
    panel.app.replace_document(draft.to_owned(), None);
    panel.app.switch_tab(EditorTab::Format);
    panel.click("Расставить теги");
    assert_eq!(panel.app.document_title.as_deref(), Some("Песня"));
    assert_eq!(
        panel.app.text,
        "[Куплет 1]\nПервая строка\n[Припев]\nВторая строка"
    );
    panel.app.undo();
    assert_eq!(panel.app.text, draft);
    assert!(panel.app.document_title.is_none());
}

#[test]
fn menu_actions_and_document_search_remain_accessible() {
    let mut panel = Panel::new(1.);
    for item in ["История", "Словарь", "Обновления", "Новый"] {
        panel.click("Ещё");
        panel.click(item);
        assert!(!panel.ctx.memory(|m| m.any_popup_open()));
    }
    assert!(panel.app.show_history && panel.app.show_dictionary && panel.app.show_updates);
    assert!(panel.app.text.is_empty());
    assert!(!panel.app.rhymes_visible());
    panel.click("Найти");
    assert!(panel.app.find.open);
}

#[test]
fn collapsed_filters_keep_their_effect_and_offer_reset() {
    let mut panel = Panel::new(1.);
    let frame = panel.frame(vec![]);
    assert!(!visible(&frame).any(|(s, _)| s == "Слогов в слове"));
    panel.click("Фильтры");
    panel.click("Слогов в слове");
    assert!(panel.app.match_syllables);
    assert!(panel.app.search_due.is_some());
    let frame = panel.click("Фильтры");
    assert!(!visible(&frame).any(|(s, _)| s == "Слогов в слове"));
    label(&frame, "3 сл.");
    assert!(panel.app.match_syllables);
    panel.app.search_due = None;
    panel.click("Сбросить");
    assert!(!panel.app.match_syllables);
    assert!(panel.app.search_due.is_some());
}

#[test]
fn results_fit_above_the_pager_and_preview_at_minimum_window_size() {
    for scale in [1., 1.25, 1.5] {
        let mut panel = Panel::new(scale);
        let frame = panel.frame(vec![]);
        let pager = label(&frame, "Далее");
        assert!(label(&frame, "рифма-5").bottom() < pager.top());
        let second = panel.click("Далее");
        assert_eq!(panel.app.rhyme_page, 1);
        label(&second, "рифма-100");
        panel.click("Назад");
        let preview = panel.click("багажа");
        assert_eq!(panel.app.chosen, Some(0));
        assert_eq!(panel.app.text, SAMPLE);
        let pager = label(&preview, "Далее");
        assert!(label(&preview, "рифма-1").bottom() < pager.top());
        assert!(pager.bottom() < label(&preview, "Заменить слово").top());
        label(&preview, "Заготовил багажа».");
        panel.click("Заменить слово");
        assert_eq!(panel.app.text, SAMPLE.replace("фуража", "багажа"));
    }
}

#[test]
fn exact_only_offers_existing_rhymes_without_resetting_other_filters() {
    let mut panel = Panel::new(1.);
    panel.app.rhyme_mode = core::RhymeMode::Exact;
    panel.app.match_syllables = true;
    panel.app.syllable_count = 3;
    panel.app.part_of_speech = "существительное".into();
    panel.app.candidates.truncate(2);
    for candidate in &mut panel.app.candidates {
        candidate.score = 100;
        candidate.part_of_speech = "существительное";
    }
    let frame = panel.frame(vec![]);
    label(&frame, "Точных рифм нет.");
    assert!(!visible(&frame).any(|(s, _)| s == "багажа"));
    let frame = panel.click("Показать другие (2)");
    assert!(panel.app.rhyme_mode == core::RhymeMode::All);
    assert!(panel.app.match_syllables && panel.app.syllable_count == 3);
    assert_eq!(panel.app.part_of_speech, "существительное");
    assert!(panel.app.search_due.is_none());
    label(&frame, "багажа");
    label(&frame, "рифма-1");

    panel.app.rhyme_mode = core::RhymeMode::Exact;
    panel.app.candidates.clear();
    let empty = panel.frame(vec![]);
    assert!(visible(&empty).any(|(s, _)| s.starts_with("По этим фильтрам рифм нет.")));
    assert!(!visible(&empty).any(|(s, _)| s.starts_with("Показать другие")));
}

#[test]
fn keyboard_can_reveal_other_rhymes_preview_and_cancel() {
    use egui::{Key, Modifiers};
    let mut panel = Panel::new(1.);
    panel.ctx.enable_accesskit();
    let editor = panel.app.poem_editor_id.unwrap();
    let index = core::byte_to_char(SAMPLE, SAMPLE.find("Заготовил").unwrap());
    for cancel in [true, false] {
        panel.app.rhyme_mode = core::RhymeMode::Exact;
        let mut results = std::mem::take(&mut panel.app.candidates);
        results.truncate(2);
        for candidate in &mut results {
            candidate.score = 100;
        }
        focus_poem_cursor(&panel.ctx, editor, index);
        panel.press(Key::R, Modifiers::COMMAND);
        panel.app.search_due = None;
        panel.app.candidates = results;
        panel.frame(vec![]);
        let tree = panel
            .frame(vec![])
            .platform_output
            .accesskit_update
            .unwrap();
        assert!(tree
            .nodes
            .iter()
            .any(|(id, node)| *id == tree.focus && node.label() == Some("Показать другие (2)")));
        if !cancel {
            panel.press(Key::Enter, Modifiers::NONE);
            assert!(panel.app.rhyme_mode == core::RhymeMode::All);
            assert_eq!(panel.app.chosen, Some(0));
            let (id, _) = panel.app.focused_candidate.expect("missing preview focus");
            assert_eq!(panel.ctx.memory(|m| m.focused()), Some(id));
            panel.press(Key::ArrowDown, Modifiers::NONE);
            assert_eq!(panel.app.chosen, Some(1));
        }
        panel.press(Key::Escape, Modifiers::NONE);
        assert!(panel.ctx.memory(|m| m.has_focus(editor)));
        assert!(panel.app.chosen.is_none());
        assert_eq!(panel.app.text, SAMPLE);
    }
}

fn type_manual_anchor(panel: &mut Panel) {
    panel.click("спеша");
    assert!(panel.ctx.memory(|m| m.has_focus("rhyme_anchor".into())));
    panel.press(egui::Key::A, egui::Modifiers::COMMAND);
    panel.frame(vec![Event::Text("луна".into())]);
    assert_eq!(panel.app.anchor, "луна");
    assert_eq!(panel.app.rhyme_links.len(), 1);
    assert_eq!(panel.app.rhyme_links[0].word, "луна");
}

#[test]
fn clearing_an_anchor_never_saves_an_empty_override_on_return_to_the_line() {
    use egui::{Key, Modifiers};
    for spaces in [false, true] {
        let mut panel = Panel::new(1.);
        let automatic = panel.app.anchor_line.unwrap();
        type_manual_anchor(&mut panel);
        panel.press(Key::A, Modifiers::COMMAND);
        if spaces {
            panel.frame(vec![Event::Text("   ".into())]);
        } else {
            panel.press(Key::Backspace, Modifiers::NONE);
        }
        assert!(panel.app.anchor.trim().is_empty());
        assert!(panel.app.recovery_session().rhyme_links.is_empty());
        label(&panel.frame(vec![]), "Авто");

        let editor = panel.app.poem_editor_id.unwrap();
        for word in ["работал", "фуража"] {
            let cursor = core::byte_to_char(SAMPLE, SAMPLE.find(word).unwrap());
            focus_poem_cursor(&panel.ctx, editor, cursor);
            panel.press(Key::R, Modifiers::COMMAND);
            assert_eq!(panel.app.selection.as_ref().unwrap().word, word);
        }
        assert_eq!(panel.app.anchor, "спеша");
        assert_eq!(panel.app.anchor_line, Some(automatic));
        assert_eq!(panel.app.text, SAMPLE);
    }
}

#[test]
fn auto_button_fits_next_to_the_field_and_restores_the_suggestion() {
    for (scale, clear) in [(1., false), (1.25, true), (1.5, false)] {
        let mut panel = Panel::new(scale);
        panel.ctx.enable_accesskit();
        let rect = Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(290., 760.));
        panel.ctx.data_mut(|data| {
            data.insert_persisted("rhymes".into(), PanelState { rect });
        });
        let automatic = panel.app.anchor_line.unwrap();
        type_manual_anchor(&mut panel);
        if clear {
            panel.press(egui::Key::A, egui::Modifiers::COMMAND);
            panel.press(egui::Key::Backspace, egui::Modifiers::NONE);
            assert!(panel.app.anchor.is_empty());
        }
        let frame = panel.frame(vec![]);
        let column = panel_rect(&panel, "rhymes");
        assert!((column.width() - 290.).abs() <= 1.);
        let field = panel.ctx.read_response("rhyme_anchor".into()).unwrap().rect;
        let button = control_bounds(&frame, "Авто");
        assert!(column.contains_rect(field) && column.contains_rect(button));
        assert!(
            field.right() <= button.left() && field.y_range().contains(button.center().y),
            "scale {scale} field {field:?} button {button:?} column {column:?}"
        );
        label(&frame, "Рифма к слову");
        label(&frame, "Авто");
        panel.click_at(button.center());
        assert_eq!(panel.app.anchor, "спеша");
        assert_eq!(panel.app.anchor_line, Some(automatic));
        assert!(panel.app.recovery_session().rhyme_links.is_empty());
        assert!(panel.app.search_due.is_some());
        assert_eq!(panel.app.text, SAMPLE);
    }
}

#[test]
fn tab_outline_spans_the_editor_even_under_folded_panel_controls() {
    let names = ["Форматирование", "Ударения", "Размер"];
    for light in [false, true] {
        for scale in [1., 1.25, 1.5] {
            let mut panel = Panel::new(scale);
            panel.app.light_theme = light;
            theme::apply(&panel.ctx, light);
            panel.ctx.enable_accesskit();
            panel.app.auto_rhymes = None;
            for size in [egui::vec2(980., 760.), egui::vec2(1320., 860.)] {
                panel.size = size;
                let mut previous = None;
                for (outline, rhymes) in
                    [(true, true), (true, false), (false, false), (false, true)]
                {
                    panel.app.panels.outline_hidden = [!outline; 3];
                    panel.app.panels.rhymes_open = [rhymes; 3];
                    for tab in [EditorTab::Format, EditorTab::Stress, EditorTab::Meter] {
                        panel.app.switch_tab(tab);
                        let frame = panel.frame(vec![]);
                        let tabs = names.map(|name| control_bounds(&frame, name));
                        assert_eq!(*previous.get_or_insert(tabs), tabs);
                        let active = tabs[tab as usize];
                        let commands = panel_rect(&panel, "editor_commands");
                        let y = commands.top() - 1.0 / frame.pixels_per_point;
                        let close = |a: f32, b: f32| (a - b).abs() < 0.5;
                        // Inspect the actual drawn path and its clip. A narrower tab layout
                        // must not stop the line short of the command row on either side.
                        let complete = frame.shapes.iter().any(|shape| {
                            let egui::Shape::Path(path) = &shape.shape else {
                                return false;
                            };
                            let points = &path.points;
                            if points.len() < 4 || path.closed {
                                return false;
                            }
                            let start = points[0];
                            let end = points[points.len() - 1];
                            close(start.x, commands.left())
                                && close(end.x, commands.right())
                                && close(start.y, y)
                                && close(end.y, y)
                                && shape.clip_rect.contains(start)
                                && shape.clip_rect.contains(end)
                                && points
                                    .iter()
                                    .any(|p| active.contains(*p) && close(p.y, active.top()))
                                && !points
                                    .iter()
                                    .any(|p| active.x_range().contains(p.x) && close(p.y, y))
                        });
                        assert!(complete, "incomplete tab outline at {size:?}, scale {scale}, outline {outline}, rhymes {rhymes}, active {active:?}");
                    }
                }
            }
        }
    }
}

fn assert_named_input(frame: &FullOutput, label: &str, value: &str) {
    let tree = frame.platform_output.accesskit_update.as_ref().unwrap();
    let input = tree
        .nodes
        .iter()
        .map(|(_, node)| node)
        .find(|node| node.role() == egui::accesskit::Role::TextInput && node.label() == Some(label))
        .unwrap_or_else(|| panic!("missing accessible input: {label}"));
    assert_eq!(input.value().unwrap_or_default(), value);
}

#[test]
fn find_keeps_its_accessible_name_when_typing_replaces_the_hint() {
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    let mut find = crate::find::DocumentFind::default();
    find.show(&ctx);
    let mut render = |events| {
        let input = egui::RawInput {
            events,
            ..Default::default()
        };
        ctx.run(input, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                find.bar(ui, SAMPLE, 0, None);
            });
        })
    };
    assert_named_input(&render(vec![]), "Найти в тексте", "");
    let filled = render(vec![Event::Text("фуража".into())]);
    assert_named_input(&filled, "Найти в тексте", "фуража");
    assert!(find.active().is_some());
}

#[test]
fn dictionary_path_has_an_accessible_name_with_and_without_a_value() {
    let ctx = egui::Context::default();
    let mut app = PoetApp::new(&ctx, None);
    ctx.enable_accesskit();
    app.open_dictionary();
    app.dictionary_draft.clear();
    // Let egui finish its initial window sizing pass before inspecting the fields.
    let _ = ctx.run(Default::default(), |ctx| app.dictionary_window(ctx));
    for path in ["", r"C:\Словари\Rhymes 3"] {
        app.dictionary_draft = path.into();
        let frame = ctx.run(Default::default(), |ctx| app.dictionary_window(ctx));
        assert_named_input(&frame, "Папка словаря", path);
    }
}

#[cfg(windows)]
fn open_system_fonts(panel: &mut Panel) -> FullOutput {
    panel.click("Ещё");
    panel.click("Шрифты");
    let deadline = Instant::now() + Duration::from_secs(5);
    while panel.app.fonts.families().is_empty() {
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(2));
        panel.frame(vec![]);
    }
    panel.frame(vec![])
}

#[cfg(windows)]
#[test]
fn reading_mode_replaces_both_lists_and_remembers_both_pairs() {
    use storage::ReadingFont::*;
    for light in [true, false] {
        let mut panel = Panel::new(1.25);
        panel.ctx.enable_accesskit();
        panel.app.light_theme = light;
        theme::apply(&panel.ctx, light);
        panel.app.fonts = fonts::Settings::new(
            &panel.ctx,
            storage::FontPreferences {
                verse: "Times New Roman".into(),
                interface: "Verdana".into(),
                ..Default::default()
            },
        );
        open_system_fonts(&mut panel);
        panel.click("У меня дислексия");
        let frame = panel.frame(vec![]);
        let tree = frame.platform_output.accesskit_update.as_ref().unwrap();
        for role in ["Для стихов", "Для интерфейса"] {
            let name = format!("{role} · OpenDyslexic");
            assert!(tree
                .nodes
                .iter()
                .any(|(_, node)| node.label() == Some(&*name) && !node.is_disabled()));
        }
        assert!(!visible(&frame).any(|(s, _)| matches!(s, "Times New Roman" | "Verdana")));
        for (role, font) in [("Для стихов", Cadman), ("Для интерфейса", Cadman)]
        {
            let frame = panel.frame(vec![]);
            let center = control_bounds(&frame, &format!("{role} · OpenDyslexic")).center();
            let menu = panel.click_at(center);
            for choice in storage::ReadingFont::SPECIAL {
                label(&menu, choice.name(""));
            }
            assert!(!visible(&menu).any(|(s, _)| matches!(s, "Lexend" | "Dyslexic Logic Font")));
            let row = visible(&menu)
                .filter(|(s, _)| *s == font.name(""))
                .last()
                .unwrap()
                .1;
            panel.click_at(row.center());
            panel.frame(vec![]);
        }
        assert_eq!(panel.app.fonts.preferences.reading_fonts, [Cadman, Cadman]);
        let restored: storage::FontPreferences =
            serde_json::from_slice(&serde_json::to_vec(&panel.app.fonts.preferences).unwrap())
                .unwrap();
        assert_eq!(restored.verse_face(), "Cadman");
        assert_eq!(restored.interface_face(), "Cadman");
        panel.click("У меня дислексия");
        assert_eq!(panel.app.fonts.preferences.verse_face(), "Times New Roman");
        assert_eq!(panel.app.fonts.preferences.interface_face(), "Verdana");
        panel.click("У меня дислексия");
        assert_eq!(panel.app.fonts.preferences, restored);
        let frame = panel.frame(vec![]);
        panel.click_at(control_bounds(&frame, "Для стихов · Cadman").center());
        panel.click("Обычный шрифт · Times New Roman");
        assert_eq!(panel.app.fonts.preferences.verse_face(), "Times New Roman");
        assert_eq!(panel.app.fonts.preferences.interface_face(), "Cadman");
    }
}

#[cfg(windows)]
#[test]
fn special_list_uses_keyboard_focus_without_search() {
    let mut panel = Panel::new(1.0);
    panel.ctx.enable_accesskit();
    open_system_fonts(&mut panel);
    let frame = panel.click("У меня дислексия");
    let center = control_bounds(&frame, "Для интерфейса · OpenDyslexic").center();
    panel.click_at(center);
    let all = panel.frame(vec![Event::Text("cadm".into())]);
    label(&all, "Cadman");
    label(&all, "Adys");
    assert!(!panel.app.fonts.search_focused(&panel.ctx));
    for expected in [
        "Even Type Steady",
        "Even Type Sans",
        "Even Type Focus",
        "Cadman",
        "Andika",
    ] {
        panel.press(egui::Key::ArrowUp, egui::Modifiers::NONE);
        let frame = panel.frame(vec![]);
        let tree = frame.platform_output.accesskit_update.as_ref().unwrap();
        let focus = tree.nodes.iter().find(|(id, _)| *id == tree.focus).unwrap();
        assert_eq!(focus.1.role(), egui::accesskit::Role::ListBox);
        let active = focus.1.active_descendant().unwrap();
        let item = tree.nodes.iter().find(|(id, _)| *id == active).unwrap();
        assert_eq!(item.1.label(), Some(expected));
    }
    panel.press(egui::Key::ArrowDown, egui::Modifiers::NONE);
    panel.press(egui::Key::Enter, egui::Modifiers::NONE);
    assert_eq!(panel.app.fonts.preferences.interface_face(), "Cadman");
    assert_eq!(panel.app.fonts.preferences.verse_face(), "OpenDyslexic");
    panel.click("Лицензии");
    let frame = panel.frame(vec![]);
    check_text_widths(&frame);
    let button = label(&frame, "Готово");
    assert!(button.bottom() < panel.size.y);
}

#[cfg(windows)]
#[test]
fn uninstalled_fonts_offer_the_authors_page_without_replacing_the_active_face() {
    for scale in [1., 1.25, 1.5] {
        let mut panel = Panel::new(scale);
        panel.ctx.enable_accesskit();
        open_system_fonts(&mut panel);
        panel.click("У меня дислексия");
        {
            let name = "Adys";
            let frame = panel.frame(vec![]);
            let center = control_bounds(&frame, "Для интерфейса · OpenDyslexic").center();
            panel.click_at(center);
            panel.click(name);
            let frame = panel.frame(vec![]);
            check_text_widths(&frame);
            if panel.app.fonts.preferences.interface_face() == name {
                let center = control_bounds(&frame, &format!("Для интерфейса · {name}")).center();
                let menu = panel.click_at(center);
                let row = visible(&menu)
                    .filter(|(s, _)| *s == "OpenDyslexic")
                    .last()
                    .unwrap()
                    .1;
                panel.click_at(row.center());
            } else {
                label(&frame, &format!("Скачать {name} ↗"));
                label(&frame, "Обновить");
                label(&frame, "Готово");
            }
            assert_eq!(panel.app.fonts.preferences.interface_face(), "OpenDyslexic");
        }
    }
}

#[test]
fn cadman_and_open_dyslexic_keep_tab_controls_reachable() {
    use storage::ReadingFont::*;
    for reading_fonts in [
        [Cadman, OpenDyslexic],
        [OpenDyslexic, Cadman],
        [Cadman, Cadman],
    ] {
        check_resizing(storage::FontPreferences {
            reading_mode: true,
            reading_fonts,
            ..Default::default()
        });
    }
}

#[test]
fn syllable_with_closing_punctuation_is_not_elided() {
    for scale in [1., 1.25, 1.5] {
        for font in storage::ReadingFont::SPECIAL {
            if font == storage::ReadingFont::Adys {
                continue;
            }
            let mut panel = Panel::new(scale);
            panel.app.fonts = fonts::Settings::new(
                &panel.ctx,
                storage::FontPreferences {
                    reading_mode: true,
                    reading_fonts: [font; 2],
                    ..Default::default()
                },
            );
            panel.app.panels.pin_outline = true;
            panel.app.panels.pin_rhymes = true;
            panel.app.switch_tab(EditorTab::Meter);
            let analysis = stress::analyze(&panel.app.text, &[], None);
            panel.app.meter_analysis = Some(Arc::new(meter::analyze(&panel.app.text, &analysis)));
            panel.app.stress_analysis = Some(Arc::new(analysis));
            panel.frame(vec![]);
            let frame = panel.frame(vec![]);
            let cell = frame
                .shapes
                .iter()
                .find_map(|entry| match &entry.shape {
                    egui::Shape::Text(t) if t.galley.text() == "вич?»" => Some(t),
                    _ => None,
                })
                .expect("last syllable in the grid");
            assert!(!cell.galley.elided, "{font:?} at {scale}");
        }
    }
}

#[test]
fn new_reading_fonts_keep_tab_controls_reachable() {
    use storage::ReadingFont::*;
    for verse in storage::ReadingFont::SPECIAL {
        if verse == Adys {
            continue;
        }
        for ui in storage::ReadingFont::SPECIAL {
            if ui == Adys
                || ([verse, ui]
                    .iter()
                    .all(|face| matches!(face, OpenDyslexic | Cadman)))
            {
                continue;
            }
            check_resizing(storage::FontPreferences {
                reading_mode: true,
                reading_fonts: [verse, ui],
                ..Default::default()
            });
        }
    }
}

#[cfg(windows)]
#[test]
fn all_special_names_fit_in_both_menus_and_selection_uses_the_actual_face() {
    use storage::ReadingFont::*;
    for scale in [1., 1.25, 1.5] {
        for light in [true, false] {
            let mut panel = Panel::new(scale);
            panel.ctx.enable_accesskit();
            panel.app.light_theme = light;
            theme::apply(&panel.ctx, light);
            open_system_fonts(&mut panel);
            panel.click("У меня дислексия");
            for (role, index, chosen) in [
                ("Для интерфейса", 1, EvenTypeSans),
                ("Для стихов", 0, EvenTypeFocus),
                ("Для интерфейса", 1, EvenTypeSteady),
                ("Для стихов", 0, Andika),
            ] {
                let frame = panel.frame(vec![]);
                let prefs = &panel.app.fonts.preferences;
                let current = prefs.reading_fonts[index];
                let center =
                    control_bounds(&frame, &format!("{role} · {}", current.name(""))).center();
                panel.click_at(center);
                let deadline = Instant::now() + Duration::from_secs(5);
                let menu = loop {
                    let frame = panel.frame(vec![]);
                    if panel.app.fonts.samples_ready() {
                        break frame;
                    }
                    assert!(Instant::now() < deadline);
                    std::thread::sleep(Duration::from_millis(3));
                };
                check_text_widths(&menu);
                let tree = menu.platform_output.accesskit_update.as_ref().unwrap();
                assert!(!tree
                    .nodes
                    .iter()
                    .any(|(_, n)| n.label() == Some("Найти шрифт")));
                assert!(!visible(&menu).any(|(s, _)| s == "Найти шрифт"));
                let fonts = storage::ReadingFont::SPECIAL;
                for (position, item) in fonts.into_iter().enumerate() {
                    let name = item.name("");
                    let option = &tree
                        .nodes
                        .iter()
                        .find(|(_, n)| {
                            n.role() == egui::accesskit::Role::ListBoxOption
                                && n.label() == Some(name)
                        })
                        .unwrap()
                        .1;
                    assert_eq!(option.position_in_set(), Some(position + 1));
                    let option = option.bounds().unwrap();
                    let row = menu
                        .shapes
                        .iter()
                        .find_map(|s| match &s.shape {
                            egui::Shape::Text(t)
                                if t.galley.text() == name
                                    && f64::from(t.pos.y) >= option.y0 - 1.
                                    && f64::from(t.pos.y) <= option.y1 + 1. =>
                            {
                                Some(t)
                            }
                            _ => None,
                        })
                        .unwrap_or_else(|| panic!("missing row {name} at {scale}"));
                    assert!(!row.galley.elided);
                    label(&menu, name);
                    if item != Adys {
                        assert_eq!(
                            row.galley.job.sections[0].format.font_id.family,
                            egui::FontFamily::Name(format!("sample:{name}").into())
                        );
                    }
                }
                label(
                    &menu,
                    if index == 0 {
                        "Обычный шрифт · Georgia"
                    } else {
                        "Обычный шрифт · Segoe UI"
                    },
                );
                let index_of = |font| fonts.iter().position(|f| *f == font).unwrap();
                let (from, to) = (index_of(current), index_of(chosen));
                let direction = if from < to {
                    egui::Key::ArrowDown
                } else {
                    egui::Key::ArrowUp
                };
                for _ in 0..from.abs_diff(to) {
                    panel.press(direction, egui::Modifiers::NONE);
                }
                panel.press(egui::Key::Enter, egui::Modifiers::NONE);
                panel.frame(vec![]);
                assert_eq!(panel.app.fonts.preferences.active(index), chosen);
                panel.ctx.fonts(|f| {
                    let guard = f.lock();
                    let family = if index == 0 {
                        verse_font(21.).family
                    } else {
                        egui::FontFamily::Proportional
                    };
                    assert_eq!(
                        guard.fonts.definitions().families[&family][0],
                        format!("reading:{}", chosen.name(""))
                    );
                });
            }
        }
    }
}

#[cfg(windows)]
#[test]
fn licenses_follow_the_selected_reading_font_without_changing_preferences() {
    for light in [false, true] {
        let mut panel = Panel::new(1.5);
        panel.ctx.enable_accesskit();
        panel.app.light_theme = light;
        theme::apply(&panel.ctx, light);
        open_system_fonts(&mut panel);
        panel.click("У меня дислексия");
        let prior = panel.app.fonts.preferences.clone();
        panel.click("Лицензии");
        let mut current = storage::ReadingFont::OpenDyslexic;
        for font in storage::ReadingFont::SPECIAL.into_iter().rev() {
            let frame = panel.frame(vec![]);
            let button = control_bounds(&frame, &format!("Лицензия · {}", current.name("")));
            panel.click_at(button.center());
            let menu = panel.frame(vec![]);
            let choice = visible(&menu)
                .filter(|(text, _)| *text == font.name(""))
                .last()
                .unwrap()
                .1;
            panel.click_at(choice.center());
            let frame = panel.frame(vec![]);
            check_text_widths(&frame);
            control_bounds(&frame, &format!("Лицензия · {}", font.name("")));
            let credit = match font {
                storage::ReadingFont::Andika => "SIL Global",
                storage::ReadingFont::Adys => "Kristina Kostova",
                storage::ReadingFont::Cadman => "Paul James Miller",
                storage::ReadingFont::OpenDyslexic => "Abbie Gonzalez",
                _ => "Andrzej Marczewski",
            };
            assert!(
                frame.shapes.iter().any(|entry| matches!(&entry.shape,
                egui::Shape::Text(t) if t.galley.text().contains(credit))),
                "{font:?}"
            );
            assert_eq!(panel.app.fonts.preferences, prior);
            current = font;
        }
    }
}

#[cfg(windows)]
#[test]
fn system_font_rows_show_their_own_faces_at_all_scales() {
    for scale in [1., 1.25, 1.5] {
        let mut panel = Panel::new(scale);
        open_system_fonts(&mut panel);
        panel.click("Georgia");
        for scroll in [0, 12] {
            for _ in 0..scroll {
                panel.press(egui::Key::ArrowDown, egui::Modifiers::NONE);
            }
            let deadline = Instant::now() + Duration::from_secs(5);
            loop {
                let frame = panel.frame(vec![]);
                if panel.app.fonts.samples_ready() {
                    let mut rows = Vec::new();
                    for entry in &frame.shapes {
                        let egui::Shape::Text(t) = &entry.shape else {
                            continue;
                        };
                        let name = t.galley.text();
                        let rect = t.galley.rect.translate(t.pos.to_vec2());
                        if !entry.clip_rect.contains_rect(rect)
                            || !panel.app.fonts.families().iter().any(|n| n == name)
                        {
                            continue;
                        }
                        assert!(!t.galley.elided);
                        let family = egui::FontFamily::Name(format!("sample:{name}").into());
                        assert_eq!(t.galley.job.sections[0].format.font_id.family, family);
                        panel.ctx.fonts(|f| {
                            let lock = f.lock();
                            let defs = lock.fonts.definitions();
                            let key = &defs.families[&family][0];
                            assert!(
                                key == &format!("sample:{name}")
                                    || key == &format!("family:{name}")
                            );
                        });
                        rows.push(rect);
                    }
                    // Two selectors precede the five foreground list rows.
                    assert_eq!(rows.len(), 7, "{rows:?}");
                    let rows = &rows[2..];
                    assert!(rows.windows(2).all(|r| r[0].bottom() < r[1].top()));
                    break;
                }
                assert!(Instant::now() < deadline);
                std::thread::sleep(Duration::from_millis(5));
            }
        }
        panel.press(egui::Key::Escape, egui::Modifiers::NONE);
        panel.click("Лицензии");
        let frame = panel.frame(vec![]);
        check_text_widths(&frame);
        label(&frame, "Готово");
        assert!(frame
            .shapes
            .iter()
            .any(|entry| matches!(&entry.shape, egui::Shape::Text(t)
            if t.galley.text() == include_str!("../../assets/fonts/OFL.txt"))));
    }
}

#[cfg(windows)]
#[test]
fn font_search_tracks_the_live_option_through_navigation_filtering_and_scrolling() {
    use egui::accesskit::{Live, Role};
    let mut panel = Panel::new(1.25);
    panel.ctx.enable_accesskit();
    open_system_fonts(&mut panel);
    let active = |frame: &FullOutput, position| {
        let tree = frame.platform_output.accesskit_update.as_ref().unwrap();
        let node = |id| &tree.nodes.iter().find(|(n, _)| *n == id).unwrap().1;
        let search = node(tree.focus);
        assert_eq!(search.label(), Some("Найти шрифт"));
        assert_eq!(node(search.controls()[0]).role(), Role::ListBox);
        let item = node(search.active_descendant().unwrap());
        assert_eq!(item.role(), Role::ListBoxOption);
        assert_eq!(item.position_in_set(), Some(position));
        assert_eq!(item.live(), Some(Live::Polite));
        assert!(item.size_of_set().is_some_and(|count| count >= position));
        let name = item.label().unwrap();
        label(frame, name);
        name.to_owned()
    };
    let results = panel.click("Georgia");
    assert_named_input(&results, "Найти шрифт", "");
    let names = panel.app.fonts.families().to_vec();
    assert!(names
        .windows(2)
        .all(|pair| pair[0].to_lowercase() <= pair[1].to_lowercase()));
    let georgia = names.iter().position(|name| name == "Georgia").unwrap();
    assert_eq!(active(&results, georgia + 1), "Georgia");
    assert!(
        visible(&results)
            .filter(|(s, _)| panel.app.fonts.families().iter().any(|n| n == s))
            .count()
            >= 5
    );
    for (index, name) in names.iter().enumerate().skip(georgia + 1).take(13) {
        let frame = panel.press(egui::Key::ArrowDown, egui::Modifiers::NONE);
        assert_eq!(active(&frame, index + 1), *name);
    }
    assert_eq!(panel.app.fonts.preferences.verse, "Georgia");
    let empty = panel.frame(vec![Event::Text("OpenDyslexic".into())]);
    label(&empty, "Шрифты не найдены");
    assert!(!empty
        .platform_output
        .accesskit_update
        .unwrap()
        .nodes
        .iter()
        .any(|(_, n)| n.active_descendant().is_some()));
    panel.press(egui::Key::A, egui::Modifiers::COMMAND);
    panel.press(egui::Key::Backspace, egui::Modifiers::NONE);
    let restored = panel.frame(vec![]);
    assert_eq!(active(&restored, georgia + 1), "Georgia");
    let top = georgia.saturating_sub(2).min(names.len().saturating_sub(5));
    for name in names.iter().skip(top).take(5) {
        label(&restored, name);
    }
    let filtered = panel.frame(vec![Event::Text("arial".into())]);
    assert_eq!(active(&filtered, 1), "Arial");
    panel.press(egui::Key::Enter, egui::Modifiers::NONE);
    assert_eq!(panel.app.fonts.preferences.verse, "Arial");
}

#[cfg(windows)]
#[test]
fn font_picker_search_selection_reset_and_escape_preserve_unsaved_work() {
    let mut panel = Panel::new(1.25);
    panel.ctx.enable_accesskit();
    panel.click("багажа");
    panel.app.saved_text = None;
    let revision = panel.app.revision;
    let chosen = panel.app.chosen;
    assert!(chosen.is_some() && panel.app.is_dirty());
    let frame = open_system_fonts(&mut panel);
    assert!(panel.app.fonts.open);
    label(&frame, "Для стихов");
    label(&frame, "Для интерфейса");
    let results = panel.click("Georgia");
    label(&results, "Найти шрифт");
    assert_named_input(&results, "Найти шрифт", "");
    assert!(!panel
        .app
        .fonts
        .families()
        .iter()
        .any(|s| s.eq_ignore_ascii_case("OpenDyslexic")));
    assert!(panel.app.fonts.search_focused(&panel.ctx));
    let empty = panel.frame(vec![Event::Text("not-a-family".into())]);
    label(&empty, "Шрифты не найдены");
    panel.press(egui::Key::Escape, egui::Modifiers::NONE);
    assert!(panel.app.fonts.open);
    panel.click("Georgia");
    panel.frame(vec![Event::Text("Times New Roman".into())]);
    panel.press(egui::Key::Enter, egui::Modifiers::NONE);
    panel.frame(vec![]);
    assert_eq!(panel.app.fonts.preferences.verse, "Times New Roman");
    assert_eq!(panel.app.fonts.preferences.interface, "Segoe UI");
    panel.click("Segoe UI");
    panel.frame(vec![Event::Text("verda".into())]);
    panel.click("Verdana");
    let original = panel.app.fonts.preferences.clone();
    assert_eq!(original.interface, "Verdana");
    let both = panel.click("У меня дислексия");
    let tree = both.platform_output.accesskit_update.as_ref().unwrap();
    assert!(tree
        .nodes
        .iter()
        .any(|(_, n)| n.label() == Some("У меня дислексия")
            && n.role() == egui::accesskit::Role::CheckBox
            && n.toggled() == Some(egui::accesskit::Toggled::True)));
    assert_eq!(panel.app.fonts.preferences.verse_face(), "OpenDyslexic");
    assert_eq!(panel.app.fonts.preferences.interface_face(), "OpenDyslexic");
    assert_eq!(panel.app.fonts.preferences.verse, original.verse);
    assert_eq!(panel.app.fonts.preferences.interface, original.interface);
    assert!(panel.app.fonts.warnings.iter().all(Option::is_none));
    let session: storage::Session =
        serde_json::from_slice(&serde_json::to_vec(&panel.app.recovery_session()).unwrap())
            .unwrap();
    assert_eq!(session.fonts, panel.app.fonts.preferences);
    panel.click("У меня дислексия");
    assert_eq!(panel.app.fonts.preferences, original);
    panel.click("У меня дислексия");
    panel.click("По умолчанию");
    assert_eq!(
        panel.app.fonts.preferences,
        storage::FontPreferences::default()
    );
    panel.click("Segoe UI");
    panel.frame(vec![Event::Text("arial".into())]);
    panel.click("Arial");
    assert_eq!(panel.app.fonts.preferences.interface, "Arial");
    assert_eq!(panel.app.fonts.preferences.verse, "Georgia");
    panel.press(egui::Key::Escape, egui::Modifiers::NONE);
    assert!(!panel.app.fonts.open);
    assert_eq!(panel.app.text, SAMPLE);
    assert_eq!(panel.app.chosen, chosen);
    assert_eq!(panel.app.revision, revision);
    assert!(panel.app.is_dirty());
}

#[test]
fn light_theme_switch_repaints_without_moving_tabs_or_losing_document_state() {
    let mut panel = Panel::new(1.25);
    panel.ctx.enable_accesskit();
    panel.app.panels.pin_outline = true;
    panel.app.panels.pin_rhymes = true;
    panel.click("багажа");
    let before = panel.frame(vec![]);
    let tabs = assert_columns(&panel, &before);
    let editor = panel.app.poem_editor_id.unwrap();
    let cursor = || {
        egui::text::CCursorRange::two(egui::text::CCursor::new(12), egui::text::CCursor::new(20))
    };
    let mut state = egui::TextEdit::load_state(&panel.ctx, editor).unwrap();
    state.cursor.set_char_range(Some(cursor()));
    state.store(&panel.ctx, editor);
    let preferences = panel.app.panels;
    let dirty = panel.app.is_dirty();
    let revision = panel.app.revision;
    let chosen = panel.app.chosen;
    assert!(chosen.is_some());
    panel.click("Ещё");
    for (light, colors) in [(true, &theme::LIGHT), (false, &theme::DARK)] {
        let frame = panel.click("Светлая тема");
        assert_eq!(panel.app.light_theme, light);
        assert_eq!(panel.ctx.theme() == egui::Theme::Light, light);
        assert_eq!(panel.ctx.style().visuals.panel_fill, colors.panel);
        assert_eq!(panel.app.panels, preferences);
        assert_eq!(panel.app.is_dirty(), dirty);
        assert_eq!(panel.app.text, SAMPLE);
        assert_eq!(panel.app.revision, revision);
        assert_eq!(panel.app.chosen, chosen);
        assert_eq!(
            egui::TextEdit::load_state(&panel.ctx, editor)
                .unwrap()
                .cursor
                .char_range()
                .unwrap(),
            cursor()
        );
        let poem = frame
            .shapes
            .iter()
            .find_map(|s| match &s.shape {
                egui::Shape::Text(t) if t.galley.text() == SAMPLE => Some(&t.galley.job),
                _ => None,
            })
            .unwrap();
        assert!(poem.sections.iter().any(|s| s.format.color == colors.ink));
        assert!(poem
            .sections
            .iter()
            .any(|s| s.format.background == colors.rhyme_fill));
        let tree = frame.platform_output.accesskit_update.unwrap();
        assert!(tree
            .nodes
            .iter()
            .any(|(_, n)| n.role() == egui::accesskit::Role::CheckBox
                && n.label() == Some("Светлая тема")
                && n.toggled()
                    == Some(if light {
                        egui::accesskit::Toggled::True
                    } else {
                        egui::accesskit::Toggled::False
                    })));
        let session = panel.app.recovery_session();
        assert_eq!(session.light_theme, light);
        storage::save_recovery(&session).unwrap();
        assert_eq!(storage::load_recovery().unwrap().light_theme, light);
        panel.click("Ещё");
        let frame = panel.frame(vec![]);
        assert_eq!(tabs, assert_columns(&panel, &frame));
        if light {
            panel.click("Ещё");
        }
    }
}
