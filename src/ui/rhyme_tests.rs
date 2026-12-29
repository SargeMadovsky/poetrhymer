use super::*;
use egui::containers::panel::PanelState;
use egui::{Event, FullOutput, Rect};

mod lyrics_sources;
mod rhythm;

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
        app.tools = storage::AnalysisOptions::default();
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
        self.frame_after(events, 0.2)
    }

    fn frame_after(&mut self, events: Vec<Event>, seconds: f64) -> FullOutput {
        self.app.wait_for_metadata().unwrap();
        let mut input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, self.size)),
            time: Some(self.ctx.input(|i| i.time) + seconds),
            events,
            ..Default::default()
        };
        self.app.tab_shortcuts(&self.ctx, &mut input);
        self.ctx.run(input, |ctx| {
            if self.app.lyrics.is_some() {
                self.app.lyrics_frame(ctx);
                return;
            }
            self.app.tool_shortcuts(ctx);
            self.app.workspace(ctx);
            self.app.stress_window(ctx);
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

#[test]
fn document_tabs_accept_clicks_typing_and_shortcuts() {
    use egui::{Key, Modifiers};
    let mut panel = Panel::new(1.);
    panel.app.replace_document("Начало".into(), None);
    panel.frame(vec![]);
    panel.frame(vec![Event::Text("До ".into())]);
    assert_eq!(panel.app.text, "До Начало");
    let id = panel.app.poem_editor_id.unwrap();
    panel.click("+");
    assert!(panel.app.text.is_empty());
    assert_ne!(panel.app.poem_editor_id.unwrap(), id);
    panel.frame(vec![Event::Text("Вторая".into())]);
    panel.click("До Начало");
    assert_eq!(panel.app.text, "До Начало");
    panel.frame(vec![Event::Text("! ".into())]);
    assert_eq!(panel.app.text, "До ! Начало");
    panel.press(Key::Tab, Modifiers::COMMAND);
    assert_eq!(panel.app.text, "Вторая");
    panel.app.undo();
    assert!(panel.app.text.is_empty());
    panel.app.redo();
    assert_eq!(panel.app.text, "Вторая");
    panel.press(Key::W, Modifiers::COMMAND);
    assert!(matches!(
        panel.app.pending_action,
        Some(PendingAction::CloseTab)
    ));
    let pending = panel.app.pending_action.take().unwrap();
    panel.app.execute_action(pending, &panel.ctx);
    assert_eq!(panel.app.text, "До ! Начало");
    panel.press(Key::T, Modifiers::COMMAND);
    assert_eq!(panel.app.tabs.active_count(), 2);
    panel.press(Key::Tab, Modifiers::COMMAND | Modifiers::SHIFT);
    assert_eq!(panel.app.text, "До ! Начало");
}

#[test]
fn song_names_follow_the_first_lyric_in_tabs_and_save_dialog() {
    let mut panel = Panel::new(1.);
    panel.app.replace_document(
        "[Интро]\n[Куплет 1]\n\nПрипев:\n [Verse] [Solo] Где ты?  \nДальше".into(),
        None,
    );
    let frame = panel.frame(vec![]);
    label(&frame, "Где ты?");
    assert_eq!(panel.app.tab_name(0), "Где ты?");
    assert_eq!(
        panel.app.save_dialog_name(false),
        PathBuf::from("Где ты.txt")
    );
    panel.click("+");
    assert_eq!(panel.app.tab_name(0), "Где ты?");
    panel.app.replace_document("[Intro]\n[Куплет".into(), None);
    assert_eq!(panel.app.tab_name(1), "Новый текст 2");
    assert_eq!(
        panel.app.save_dialog_name(false),
        PathBuf::from("Мой текст.txt")
    );
    panel.app.apply_columns(
        "[Куплет 1]\nОригинал".into(),
        "[Куплет 1]\nЯ в тайнике нашел шотган".into(),
        true,
    );
    assert_eq!(panel.app.tab_name(1), "Я в тайнике нашел шотган");
    assert_eq!(
        panel.app.save_dialog_name(panel.app.saving_cover()),
        PathBuf::from("Я в тайнике нашел шотган.cover")
    );
    panel.app.document_title = Some("Моя песня".into());
    assert_eq!(panel.app.tab_name(1), "Моя песня");
    assert_eq!(
        panel.app.save_dialog_name(true),
        PathBuf::from("Моя песня.cover")
    );
    panel.app.file_path = Some("Проект.cover".into());
    assert_eq!(panel.app.tab_name(1), "Проект.cover");
    assert_eq!(
        panel.app.save_dialog_name(true),
        PathBuf::from("Проект.cover")
    );
}

#[test]
fn document_drag_moves_the_selected_text_and_close_targets_its_neighbor() {
    let mut panel = Panel::new(1.);
    panel.app.replace_document("Первый".into(), None);
    panel.click("+");
    panel.app.replace_document("Второй".into(), None);
    let frame = panel.frame(vec![]);
    let from = label(&frame, "Первый").center();
    let to = label(&frame, "Второй").center();
    let press = |pos, pressed| Event::PointerButton {
        pos,
        pressed,
        button: egui::PointerButton::Primary,
        modifiers: egui::Modifiers::NONE,
    };
    panel.frame(vec![Event::PointerMoved(from), press(from, true)]);
    panel.frame(vec![Event::PointerMoved(from + egui::vec2(16., 0.))]);
    panel.frame(vec![Event::PointerMoved(to)]);
    panel.frame(vec![press(to, false)]);
    assert_eq!(panel.app.text, "Первый");
    assert_eq!(panel.app.tabs.active, 1);
    assert_eq!(panel.app.tab_name(0), "Второй");
    let frame = panel.frame(vec![Event::PointerGone]);
    let left = label(&frame, "Второй");
    let right = label(&frame, "Первый");
    assert!(left.left() < right.left());
    panel.click_at(egui::pos2(right.left() - 29., left.center().y));
    assert_eq!(panel.app.tabs.active_count(), 1);
    assert_eq!(panel.app.text, "Первый");
}

#[test]
fn document_overflow_keeps_the_add_button_visible() {
    let mut panel = Panel::new(1.25);
    for _ in 0..10 {
        panel.click("+");
    }
    assert_eq!(panel.app.tabs.active_count(), 11);
    let frame = panel.frame(vec![]);
    assert!(label(&frame, "+").right() < panel.size.x);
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

fn count_header(frame: &FullOutput) -> Rect {
    let y = label(frame, "Оригинал").center().y;
    visible(frame)
        .find(|(s, r)| *s == "Слоги" && (r.center().y - y).abs() < 3.)
        .unwrap()
        .1
}

fn editing_views() -> [(EditorTab, bool, bool); 6] {
    [
        (EditorTab::Solo, false, false),
        (EditorTab::Solo, true, false),
        (EditorTab::Solo, false, true),
        (EditorTab::Solo, true, true),
        (EditorTab::Cover, false, false),
        (EditorTab::Cover, true, true),
    ]
}

fn assert_columns(panel: &Panel, frame: &FullOutput) -> [Rect; 2] {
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
        &[
            "Структура",
            "Соло",
            "Кавер",
            "Ударения",
            "Слоги",
            "Размер",
            "Рифмы",
        ][..],
    ] {
        let mut previous = label(frame, names[0]);
        for name in &names[1..] {
            let current = label(frame, name);
            assert!(current.left() >= previous.right() && current.right() <= panel.size.x);
            assert!((previous.center().y - current.center().y).abs() < 6.);
            previous = current;
        }
    }
    let mut actions = vec![label(frame, "Расставить теги")];
    if panel.app.tools.stress {
        let button = visible(frame)
            .find(|(s, _)| matches!(*s, "Копировать" | "Скопировать с ударениями"))
            .expect("stress copy");
        actions.extend([button.1, control_bounds(frame, "Справка по ударениям")]);
    }
    for name in ["Ударения", "Слоги", "Размер"] {
        assert!(tabs.expand(0.5).contains_rect(control_bounds(frame, name)));
    }
    if panel.app.tools.meter {
        let mode = label(frame, "Схема");
        let words = label(frame, "По слогам");
        let settings = visible(frame)
            .find(|(s, _)| matches!(*s, "Настройки" | "Настройки размера"))
            .unwrap()
            .1;
        assert!(
            settings.right() <= mode.left() && mode.right() <= words.left(),
            "{settings:?} {mode:?} {words:?}"
        );
    }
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
    ["Соло", "Кавер"].map(|name| {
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
                for (tab, stress, meter) in editing_views() {
                    panel.app.tools.stress = stress;
                    panel.app.tools.meter = meter;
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
        let current = ["Соло", "Кавер"].map(|tab| control_bounds(&output, tab));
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
    assert_eq!(tabs.len(), 2);
    assert!(tabs.iter().all(|(id, _)| group.children().contains(id)));
    assert!(tree
        .nodes
        .iter()
        .any(|(_, n)| n.label() == Some("Текст стихотворения")));
    assert!(tabs
        .iter()
        .any(|(_, n)| n.label() == Some("Соло") && n.is_selected() == Some(true)));
    let frame = panel.press(egui::Key::Tab, egui::Modifiers::COMMAND);
    assert!(panel.app.editor_tab == EditorTab::Cover);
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
    assert!(panel.app.editor_tab == EditorTab::Solo);
    let target = tabs
        .iter()
        .find(|(_, n)| n.label() == Some("Кавер"))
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
    assert!(panel.app.editor_tab == EditorTab::Cover);
}

#[test]
fn keyboard_rhymes_wait_for_results_preview_cancel_apply_and_undo() {
    use egui::{Key, Modifiers};
    for (stress, meter, compact) in [
        (false, false, false),
        (true, false, true),
        (false, true, false),
        (true, true, true),
    ] {
        let mut panel = Panel::new(1.);
        panel.ctx.enable_accesskit();
        panel.app.tools.stress = stress;
        panel.app.tools.meter = meter;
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
    let text = "[Куплет]\n\nОдна строка.";
    panel.app.replace_document(text.to_owned(), None);
    panel.frame(vec![]);
    let editor = panel.app.poem_editor_id.unwrap();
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
    let tabs = |frame: &FullOutput| ["Соло", "Кавер"].map(|name| control_bounds(frame, name));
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
        for name in ["Кавер", "Соло"] {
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
    assert!(!panel.app.rhymes_visible() && !panel.app.outline_visible());
    panel.click("Кавер");
    assert!(!panel.app.rhymes_visible() && panel.app.outline_visible());
    panel.click("Ещё");
    panel.click("Закрепить рифмы");
    assert!(panel.app.panels.pin_rhymes);
    panel.click("Ещё");
    panel.click("Размер");
    assert!(panel.app.rhymes_visible());
    let output = panel.click("Соло");
    assert!(!panel.app.outline_visible());
    assert_eq!(panel.app.chosen, Some(0));
    label(&output, "Заменить слово");
    panel.click("Рифмы");
    assert!(!panel.app.rhymes_visible());
    assert!(panel.app.recovery_session().panels.pin_rhymes);
    assert!(panel.app.recovery_session().panels.outline_hidden[EditorTab::Solo as usize]);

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
    panel.app.switch_tab(EditorTab::Solo);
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
fn tag_button_fills_missing_verses_in_the_outline_and_keeps_lyric_edits() {
    let mut panel = Panel::new(1.);
    let first = "Я в тайнике нашел шотган\nТайник открыт мной был случайно\nА в это время звездолет\nОт нашей станции отчалил\nИ закружил меня вдруг варп\nМеня он закачал\nИ в криогенный сон я вдруг\nБез задних ног упал";
    let chorus = "[Припев]\nАх! Верный мой шотган,\nОтдачи гулкий бас.";
    let second = "А звездолет по варпу шел,\nРевела плазма за кормой,";
    let draft = format!("{first}\n\n{chorus}\n\n{second}\n\n{chorus}");
    panel.app.replace_document(draft.clone(), None);
    panel.app.switch_tab(EditorTab::Solo);
    panel.app.panels.pin_outline = true;
    panel.app.stress_marks.push(stress::Mark {
        start: draft.find("тайнике").unwrap(),
        word: "тайнике".into(),
        vowel: Some(2),
    });
    panel
        .app
        .rhyme_links
        .push(core::RhymeLink::new(&draft, 3, Some(1), "случайно".into()).unwrap());
    panel.app.meter_overrides.push(meter::Override {
        scope: meter::Scope::Line,
        start: draft.find(second).unwrap(),
        guard: Some(second.lines().next().unwrap().into()),
        choice: meter::Choice::Free,
        feet: None,
    });
    let frame = panel.click("Расставить теги");
    let tagged = format!("[Куплет 1]\n{first}\n\n{chorus}\n\n[Куплет 2]\n{second}\n\n{chorus}");
    assert_eq!(panel.app.text, tagged);
    label(&frame, "Куплет 1");
    label(&frame, "Куплет 2");
    assert_eq!(visible(&frame).filter(|(s, _)| *s == "Припев").count(), 2);
    assert_eq!(
        panel.app.stress_marks[0].start,
        tagged.find("тайнике").unwrap()
    );
    assert_eq!(
        panel.app.meter_overrides[0].start,
        tagged.find(second).unwrap()
    );
    assert_eq!(panel.app.rhyme_links[0].target, 4);
    assert_eq!(panel.app.rhyme_links[0].anchor, Some(2));
    panel.click("Расставить теги");
    assert_eq!(panel.app.text, tagged);
    panel.app.undo();
    assert_eq!(panel.app.text, draft);
    panel.app.redo();
    assert_eq!(panel.app.text, tagged);
}

#[test]
fn tag_button_splits_continuous_lyrics_and_consecutive_choruses_on_both_tabs() {
    let first = (1..=8)
        .map(|n| format!("Первая строфа, строка {n}"))
        .collect::<Vec<_>>()
        .join("\n");
    let second = (1..=8)
        .map(|n| format!("Вторая строфа, строка {n}"))
        .collect::<Vec<_>>()
        .join("\n");
    let chorus = "Над рекой белеет дымка,\nПод мостами гулкий звон.\nНад рекой мелькают блики,\nИ качается понтон.";
    let clean = [first.as_str(), chorus, &second, chorus, chorus, chorus].join("\n");
    let draft = clean.replace('\n', "\\\r\n");
    let expected = format!(
        "[Куплет 1]\n{first}\n[Припев]\n{chorus}\n[Куплет 2]\n{second}{}",
        format!("\n[Припев]\n{chorus}").repeat(3)
    );
    assert_tagging_on_both_tabs(&draft, &clean, &expected);
}

fn assert_tagging_on_both_tabs(draft: &str, original: &str, expected: &str) {
    let mut panel = Panel::new(1.);
    for tab in [EditorTab::Solo, EditorTab::Cover] {
        panel.app.replace_document(draft.into(), None);
        panel.app.switch_tab(tab);
        if tab == EditorTab::Cover {
            panel.app.right_chosen = true;
            panel.app.secondary_text = original.into();
        }
        panel.click("Расставить теги");
        assert_eq!(panel.app.text, expected);
        if tab == EditorTab::Cover {
            assert_eq!(panel.app.secondary_text, expected);
        }
        panel.click("Расставить теги");
        assert_eq!(panel.app.text, expected);
        panel.app.undo();
        assert_eq!(panel.app.text, draft);
        if tab == EditorTab::Cover {
            assert_eq!(panel.app.secondary_text, original);
        }
    }
}

#[test]
fn tag_button_keeps_different_consecutive_choruses_on_both_tabs() {
    let first = "Умолкают голоса\nГаснут окна за рекой\nСкоро полночь на часах\nСнова я иду домой";
    let second =
        "Снова в городе весна\nИ на улицах светло\nУ раскрытого окна\nСтынет старое стекло";
    let chorus = "Пусть звучат колокола\nПусть летит над полем ветер\nПусть дорога будет светлой\nИ вернёт меня домой";
    let words = chorus.replace("звучат", "звенят").replace("полем", "морем");
    let line = chorus.replace("Пусть дорога будет светлой", "Завтра мы с тобой уедем");
    let source = format!("{first}\n{chorus}\n{second}\n{words}\n{line}\n{chorus}");
    let expected = format!("[Куплет 1]\n{first}\n[Припев]\n{chorus}\n[Куплет 2]\n{second}\n[Припев]\n{words}\n[Припев]\n{line}\n[Припев]\n{chorus}");
    assert_tagging_on_both_tabs(&source, &source, &expected);
}

#[test]
fn same_tag_command_on_format_and_cover_recognizes_plain_labels_and_missing_verses() {
    let source = "За рекою свет\nНа дороге след\n\nПрипев:\nДень за днём\nМы идём\n\n2-й куплет:\nДалеко рассвет\nНо сомнений нет\n\nДень за днем!\nМы идём.";
    let expected = "[Куплет 1]\nЗа рекою свет\nНа дороге след\n\n[Припев]\nДень за днём\nМы идём\n\n[Куплет 2]\nДалеко рассвет\nНо сомнений нет\n\n[Припев]\nДень за днем!\nМы идём.";
    let mut panel = Panel::new(1.);
    panel.app.replace_document(source.into(), None);
    panel.app.switch_tab(EditorTab::Solo);
    panel.click("Расставить теги");
    assert_eq!(panel.app.text, expected);
    panel.app.undo();
    assert_eq!(panel.app.text, source);

    panel.app.right_chosen = true;
    panel.app.secondary_text = source.into();
    panel.app.switch_tab(EditorTab::Cover);
    panel.click("Расставить теги");
    assert_eq!(panel.app.secondary_text, expected);
    assert_eq!(panel.app.text, expected);
    panel.click("Расставить теги");
    panel.app.undo();
    assert_eq!(panel.app.secondary_text, source);
    assert_eq!(panel.app.text, source);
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
    let names = ["Соло", "Кавер"];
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
                    panel.app.panels.outline_hidden = [!outline; 4];
                    panel.app.panels.rhymes_open = [rhymes; 4];
                    for tab in [EditorTab::Solo, EditorTab::Cover] {
                        panel.app.switch_tab(tab);
                        let frame = panel.frame(vec![]);
                        let tabs = names.map(|name| control_bounds(&frame, name));
                        assert_eq!(*previous.get_or_insert(tabs), tabs);
                        let active = tabs[usize::from(tab == EditorTab::Cover)];
                        let commands = panel_rect(&panel, "editor_commands");
                        let y = commands.top() - 1.0 / frame.pixels_per_point;
                        let close = |a: f32, b: f32| (a - b).abs() < 0.5;
                        let complete = frame.shapes.iter().any(|shape| {
                            let egui::Shape::LineSegment {
                                points: [start, end],
                                ..
                            } = &shape.shape
                            else {
                                return false;
                            };
                            close(start.x, commands.left())
                                && close(end.x, commands.right())
                                && close(start.y, y)
                                && close(end.y, y)
                                && shape.clip_rect.contains(*start)
                                && shape.clip_rect.contains(*end)
                        });
                        assert!(
                            complete,
                            "missing full-width divider at {size:?} and {scale}"
                        );
                        let underline = frame.shapes.iter().any(|shape| {
                            let egui::Shape::Rect(rect) = &shape.shape else {
                                return false;
                            };
                            rect.fill == colors_for(&panel.ctx).accent
                                && close(rect.rect.bottom(), y)
                                && close(rect.rect.center().x, active.center().x)
                                && rect.rect.width() >= active.width() - 7.
                        });
                        assert!(underline, "missing active tab underline {active:?}");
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
            panel.app.tools.meter = true;
            panel.app.tools.view = storage::MeterView::Syllables;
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
                        verse_font().family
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

#[test]
fn cover_compares_pasted_lines_and_preserves_the_document() {
    let mut panel = Panel::new(1.);
    panel.app.replace_document(String::new(), None);
    panel.frame(vec![]);
    panel.click("Кавер");
    let frame = panel.frame(vec![]);
    let left = label(&frame, "Оригинал");
    let right = label(&frame, "Ваш кавер");
    let middle = count_header(&frame);
    assert!(left.right() < middle.left() && middle.right() < right.left());
    panel.click_at(left.center() + egui::vec2(0., 45.));
    let original = "[Куплет]\nЁжик\n\nМолоко\nДом";
    panel.frame(vec![Event::Paste(original.into())]);
    let original = "[Куплет 1]\nЁжик\n\nМолоко\nДом";
    assert_eq!(panel.app.cover_texts(), (original, "[Куплет 1]\n\n\n\n"));
    assert_eq!(panel.app.text, original);
    panel.click_at(right.center() + egui::vec2(0., 45.));
    let draft = "[Куплет]\nВе́тер\n\nЗима";
    panel.frame(vec![Event::Paste(draft.into())]);
    let draft = "[Куплет 1]\nВе́тер\n\nЗима";
    let frame = panel.frame(vec![]);
    assert_eq!(panel.app.text, draft);
    label(&frame, "Совпало 1/3");
    for pair in ["2 / 2", "3 / 2", "1 / –"] {
        assert!((label(&frame, pair).center().x - middle.center().x).abs() < 3.);
    }
    panel.click("Соло");
    assert_eq!(panel.app.text, draft);
    panel.click("Кавер");
    assert_eq!(panel.app.recovery_session().original, original);
    assert!(panel.app.recovery_session().cover_mode);
}

#[test]
fn cover_wraps_independently_and_marks_estimates_at_the_draft() {
    let mut panel = Panel::new(1.);
    panel.app.replace_document("Лист\nВода".into(), None);
    panel.app.right_chosen = true;
    panel.app.secondary_text = format!("{}\nwater", "Очень длинная строка ".repeat(4));
    panel.app.switch_tab(EditorTab::Cover);
    panel.frame(vec![]);
    let frame = panel.frame(vec![]);
    label(&frame, "≈ Совпало 1/2");
    let y = label(&frame, "≈2 / 2").center().y;
    for text in [&panel.app.secondary_text, &panel.app.text] {
        let shape = frame
            .shapes
            .iter()
            .find_map(|shape| match &shape.shape {
                egui::Shape::Text(t) if t.galley.text() == text => Some(t),
                _ => None,
            })
            .unwrap();
        if text == &panel.app.secondary_text {
            assert!(shape.galley.rows.len() > 2);
        }
        let row = shape.galley.rows.last().unwrap();
        let row_y = shape.pos.y + row.rect.center().y;
        if text == &panel.app.text {
            assert!((row_y - y).abs() < 2.);
        } else {
            assert!(row_y - y > 20.);
        }
        for rows in shape.galley.rows.windows(2) {
            assert!((rows[0].rect.bottom() - rows[1].rect.top()).abs() < 1.);
        }
    }
}

#[test]
fn adding_a_verse_renumbers_following_tags_and_keeps_the_caret() {
    for (tab, stress, meter) in editing_views() {
        let mut panel = Panel::new(1.);
        let before = "\n[Припев 7]\n[Куплет 1]\nЗима";
        panel.app.replace_document(before.into(), None);
        panel.app.right_chosen = true;
        panel.app.tools.stress = stress;
        panel.app.tools.meter = meter;
        panel.app.switch_tab(tab);
        panel.frame(vec![]);
        let id = panel.app.poem_editor_id.unwrap();
        panel.app.stress_marks.push(stress::Mark {
            start: before.find("Зима").unwrap(),
            word: "Зима".into(),
            vowel: Some(1),
        });
        panel.app.meter_overrides.push(meter::Override {
            scope: meter::Scope::Line,
            start: before.find("Зима").unwrap(),
            guard: Some("Зима".into()),
            choice: meter::Choice::Free,
            feet: None,
        });
        focus_poem_cursor(&panel.ctx, id, 0);
        panel.frame(vec![Event::Text("[Куплет]".into())]);
        let expected = "[Куплет 1]\n[Припев]\n[Куплет 2]\nЗима";
        assert_eq!(panel.app.text, expected);
        let winter = expected.find("Зима").unwrap();
        assert_eq!(panel.app.stress_marks[0].start, winter);
        assert_eq!(panel.app.meter_overrides[0].start, winter);
        let cursor = egui::TextEdit::load_state(&panel.ctx, id)
            .unwrap()
            .cursor
            .char_range()
            .unwrap();
        assert_eq!(cursor.primary.index, 10);
        panel.app.undo();
        assert_eq!(panel.app.text, before);
        panel.app.redo();
        assert_eq!(panel.app.text, expected);
    }
}

#[test]
fn click_tag_in_every_editor() {
    const SOURCE: &str = "Ночь\n[Куплет 1]\nСвет\n[Куплет 2]\nДом";
    const OTHER: &str = "Слова\n[Припев]\nДом";
    for (tab, secondary, stress, meter) in [
        (EditorTab::Solo, false, false, false),
        (EditorTab::Solo, false, true, false),
        (EditorTab::Solo, false, false, true),
        (EditorTab::Cover, false, true, true),
        (EditorTab::Cover, true, true, true),
    ] {
        let mut panel = Panel::new(1.);
        panel
            .app
            .replace_document(if secondary { OTHER } else { SOURCE }.into(), None);
        panel.app.right_chosen = true;
        panel.app.secondary_text = if secondary { SOURCE } else { OTHER }.into();
        panel.app.tools.stress = stress;
        panel.app.tools.meter = meter;
        panel.app.switch_tab(tab);
        panel.frame(vec![]);
        let id = if secondary {
            cover::original_id(&panel.app.document_id)
        } else {
            panel.app.poem_editor_id.unwrap()
        };
        let click = |panel: &mut Panel| {
            let frame = panel.frame(vec![]);
            let pos = frame
                .shapes
                .iter()
                .find_map(|shape| match &shape.shape {
                    egui::Shape::Text(t) if t.galley.text() == SOURCE => {
                        Some(t.pos + t.galley.rows[1].rect.center().to_vec2())
                    }
                    _ => None,
                })
                .unwrap();
            let frame = panel.click_at(pos);
            label(&frame, "Тип тега");
            let range = egui::TextEdit::load_state(&panel.ctx, id)
                .unwrap()
                .cursor
                .char_range()
                .unwrap();
            assert_eq!(
                range.sorted().map(|c| c.index),
                [5, 15],
                "secondary={secondary}, stress={stress}, meter={meter}"
            );
        };
        click(&mut panel);
        panel.click("Бридж");
        assert!(!panel.ctx.memory(|m| m.is_popup_open(id.with("tag_type"))));
        let check = |panel: &Panel, expected: &str| {
            if secondary {
                assert_eq!(panel.app.secondary_text, expected);
                assert_eq!(panel.app.text, OTHER);
            } else {
                assert_eq!(panel.app.text, expected);
                assert_eq!(panel.app.secondary_text, OTHER);
            }
        };
        check(&panel, "Ночь\n[Бридж]\nСвет\n[Куплет 1]\nДом");
        panel.app.undo();
        check(&panel, SOURCE);
        click(&mut panel);
        let key = if secondary || meter {
            egui::Key::Delete
        } else {
            egui::Key::Backspace
        };
        panel.press(key, egui::Modifiers::NONE);
        check(&panel, "Ночь\nСвет\n[Куплет 1]\nДом");
    }
}

#[test]
fn delete_whole_tag_in_every_editor() {
    use egui::{Key, Modifiers};
    let source = "Ночь\n[Припев]\nСвет";
    for (tab, secondary, stress, meter) in [
        (EditorTab::Solo, false, false, false),
        (EditorTab::Solo, false, true, false),
        (EditorTab::Solo, false, false, true),
        (EditorTab::Cover, false, true, true),
        (EditorTab::Cover, true, true, true),
    ] {
        for (key, index) in [(Key::Backspace, 13), (Key::Delete, 5), (Key::Backspace, 8)] {
            let mut panel = Panel::new(1.);
            panel.app.replace_document(source.into(), None);
            panel.app.right_chosen = true;
            panel.app.secondary_text = source.into();
            panel.app.tools.stress = stress;
            panel.app.tools.meter = meter;
            panel.app.switch_tab(tab);
            panel.frame(vec![]);
            let id = if secondary {
                cover::original_id(&panel.app.document_id)
            } else {
                panel.app.poem_editor_id.unwrap()
            };
            focus_poem_cursor(&panel.ctx, id, index);
            panel.press(key, Modifiers::NONE);
            let current = |app: &PoetApp| {
                if secondary {
                    app.secondary_text.clone()
                } else {
                    app.text.clone()
                }
            };
            assert_eq!(
                current(&panel.app),
                "Ночь\nСвет",
                "{} {secondary} {key:?}",
                tab as usize
            );
            panel.frame(vec![Event::Text("Я".into())]);
            assert_eq!(current(&panel.app), "Ночь\nЯСвет");
            panel.press(Key::Backspace, Modifiers::NONE);
            assert_eq!(current(&panel.app), "Ночь\nСвет");
        }
    }
}

fn cover_fixture(original: &str, draft: &str) -> Panel {
    let mut panel = Panel::new(1.);
    panel.size = egui::vec2(1500., 1100.);
    panel.app.replace_document(original.into(), None);
    panel.app.apply_columns(original.into(), draft.into(), true);
    panel.app.switch_tab(EditorTab::Cover);
    panel.frame(vec![]);
    panel
}

fn click_cover_tag(panel: &mut Panel, text: &str, index: usize) {
    let frame = panel.frame(vec![]);
    let row = text
        .lines()
        .enumerate()
        .filter(|(_, line)| formatter::bracketed(line).is_some())
        .nth(index)
        .unwrap()
        .0;
    let pos = frame
        .shapes
        .iter()
        .find_map(|shape| match &shape.shape {
            egui::Shape::Text(t) if t.galley.text() == text => {
                Some(t.pos + t.galley.rows[row].rect.center().to_vec2())
            }
            _ => None,
        })
        .unwrap();
    label(&panel.click_at(pos), "Тип тега");
}

fn focus_cover_line(panel: &mut Panel, original: bool, needle: &str) {
    let id = if original == panel.app.original_is_primary() {
        panel.app.poem_editor_id.unwrap()
    } else if original {
        cover::original_id(&panel.app.document_id)
    } else {
        cover::draft_id(&panel.app.document_id)
    };
    let (a, b) = panel.app.cover_texts();
    let text = if original { a } else { b };
    focus_poem_cursor(
        &panel.ctx,
        id,
        core::byte_to_char(text, text.find(needle).unwrap()),
    );
}

#[test]
fn cover_mirrors_only_the_middle_tag_and_renumbers_both_columns() {
    let original =
        "[Куплет 1]\nСнег\n[Припев]\nКруг\n\n[Припев]\nЛес\n[Припев]\nДом\n[Куплет 2]\nЗима";
    let draft="[Куплет 1]\nСвет\nТень\n[Припев]\nДень\n[Проигрыш]\nРека\nЛуна\n[Припев]\nСад\n[Куплет 2]\nМороз";
    for original_first in [true, false] {
        let mut panel = cover_fixture(original, draft);
        if !original_first {
            panel.click("Поменять местами");
        }
        click_cover_tag(&mut panel, if original_first { original } else { draft }, 2);
        panel.click("Бридж");
        let a = original.replace("[Припев]\nЛес", "[Бридж]\nЛес");
        let b = draft.replace("[Проигрыш]", "[Бридж]");
        assert_eq!(panel.app.cover_texts(), (a.as_str(), b.as_str()));
        assert!(!panel.app.auxiliary_focused(&panel.ctx));
        panel.app.undo();
        assert_eq!(panel.app.cover_texts(), (original, draft));
        panel.app.redo();
        assert_eq!(panel.app.cover_texts(), (a.as_str(), b.as_str()));
        click_cover_tag(&mut panel, if original_first { &b } else { &a }, 2);
        panel.click("Куплет");
        let numbered = |s: &str| {
            s.replace("[Куплет 2]", "[Куплет 3]")
                .replace("[Бридж]", "[Куплет 2]")
        };
        assert_eq!(
            panel.app.cover_texts(),
            (numbered(&a).as_str(), numbered(&b).as_str())
        );
        assert!(panel.app.right_chosen);
    }
}

#[test]
fn cover_manual_tag_replacement_and_deletion_preserve_lyrics_and_undo() {
    let original = "[Куплет 1]\nСвет\n[Припев]\nВетер";
    let draft = "[Куплет 1]\nДень\nНочь\n[Припев]\nЛуна";
    for from_original in [true, false] {
        let mut panel = cover_fixture(original, draft);
        click_cover_tag(&mut panel, if from_original { original } else { draft }, 1);
        panel.frame(vec![Event::Paste(
            if from_original {
                "Проигрыш:\r\n"
            } else {
                "[Проигрыш]\n"
            }
            .into(),
        )]);
        let a = original.replace("[Припев]", "[Проигрыш]");
        let b = draft.replace("[Припев]", "[Проигрыш]");
        assert_eq!(panel.app.cover_texts(), (a.as_str(), b.as_str()));
        panel.app.undo();
        assert_eq!(panel.app.cover_texts(), (original, draft));
        click_cover_tag(&mut panel, if from_original { original } else { draft }, 1);
        panel.press(egui::Key::Delete, egui::Modifiers::NONE);
        assert_eq!(
            panel.app.cover_texts(),
            ("[Куплет 1]\nСвет\nВетер", "[Куплет 1]\nДень\nНочь\nЛуна")
        );
        panel.app.undo();
        assert_eq!(panel.app.cover_texts(), (original, draft));
    }
}

#[test]
fn cover_only_mirrors_blank_lines_at_section_boundaries() {
    let original = "[Куплет 1]\nСвет\n[Припев]\nВетер";
    let draft = "[Куплет 1]\nДень\nНочь\n[Припев]\nЛуна";
    for from_original in [true, false] {
        let mut panel = cover_fixture(original, draft);
        focus_cover_line(&mut panel, from_original, "[Припев]");
        panel.press(egui::Key::Enter, egui::Modifiers::NONE);
        let a = original.replace("[Припев]", "\n[Припев]");
        let b = draft.replace("[Припев]", "\n[Припев]");
        assert_eq!(panel.app.cover_texts(), (a.as_str(), b.as_str()));
        panel.app.undo();
        assert_eq!(panel.app.cover_texts(), (original, draft));
        panel.app.redo();
        assert_eq!(panel.app.cover_texts(), (a.as_str(), b.as_str()));
        focus_cover_line(&mut panel, !from_original, "[Припев]");
        panel.press(egui::Key::Backspace, egui::Modifiers::NONE);
        assert_eq!(panel.app.cover_texts(), (original, draft));
        focus_cover_line(&mut panel, false, "Ночь");
        panel.press(egui::Key::Enter, egui::Modifiers::NONE);
        assert_eq!(
            panel.app.cover_texts(),
            (original, draft.replace("Ночь", "\nНочь").as_str())
        );
        focus_cover_line(&mut panel, true, "ет\n[Припев]");
        panel.press(egui::Key::Enter, egui::Modifiers::NONE);
        assert_eq!(
            panel.app.cover_texts(),
            (
                original.replace("Свет", "Св\nет").as_str(),
                draft.replace("Ночь", "\nНочь").as_str()
            )
        );
    }
}

#[test]
fn cover_template_keeps_empty_lyric_slots_on_paired_edits() {
    let original = "[Куплет 1]\nНочь\nСвет\n[Припев]\nДом";
    let draft = "[Куплет 1]\n\n\n[Припев]\n";
    for from_original in [true, false] {
        let mut panel = cover_fixture(original, draft);
        focus_cover_line(&mut panel, from_original, "[Припев]");
        panel.press(egui::Key::Enter, egui::Modifiers::NONE);
        let a = original.replace("[Припев]", "\n[Припев]");
        let b = draft.replace("[Припев]", "\n[Припев]");
        assert_eq!(panel.app.cover_texts(), (a.as_str(), b.as_str()));
        focus_cover_line(&mut panel, !from_original, "[Припев]");
        panel.press(egui::Key::Backspace, egui::Modifiers::NONE);
        assert_eq!(panel.app.cover_texts(), (original, draft));
        click_cover_tag(&mut panel, if from_original { original } else { draft }, 1);
        panel.click("Проигрыш");
        let a = original.replace("[Припев]", "[Проигрыш]");
        let b = draft.replace("[Припев]", "[Проигрыш]");
        assert_eq!(panel.app.cover_texts(), (a.as_str(), b.as_str()));
        assert!(panel.app.original_is_primary());
        assert!(!panel.app.saving_cover());
        panel.app.undo();
        assert_eq!(panel.app.cover_texts(), (original, draft));
    }
}

#[test]
fn cover_gaps_in_a_half_written_verse_keep_the_lyric_slots_and_survive_save() {
    let original = "[Куплет 1]\nСвет\nНочь\nЗвезда\n[Припев]\nЛуна";
    let draft = "[Куплет 1]\nДень\n\n\n[Припев]\n";
    for from_original in [true, false] {
        let mut panel = cover_fixture(original, draft);
        panel.click("Поменять местами");
        focus_cover_line(&mut panel, from_original, "[Припев]");
        panel.press(egui::Key::Enter, egui::Modifiers::NONE);
        let a = original.replace("[Припев]", "\n[Припев]");
        let b = draft.replace("[Припев]", "\n[Припев]");
        assert_eq!(panel.app.cover_texts(), (a.as_str(), b.as_str()));
        focus_cover_line(&mut panel, !from_original, "[Припев]");
        panel.press(egui::Key::Backspace, egui::Modifiers::NONE);
        assert_eq!(panel.app.cover_texts(), (original, draft));
        panel.app.undo();
        click_cover_tag(&mut panel, &a, 1);
        panel.click("Проигрыш");
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("Песня.cover");
        assert!(panel.app.save_to(file.clone()));
        let a = a.replace("[Припев]", "[Проигрыш]");
        let b = b.replace("[Припев]", "[Проигрыш]");
        assert_eq!(storage::read_text(&file.with_extension("txt")).unwrap(), a);
        assert_eq!(storage::read_text(&file).unwrap(), b);
        let mut fresh = Panel::new(1.);
        fresh
            .app
            .request_action(PendingAction::Open(file), &fresh.ctx);
        fresh.app.wait_for_metadata().unwrap();
        assert_eq!(fresh.app.cover_texts(), (a.as_str(), b.as_str()));
    }
}

#[test]
fn cover_reselecting_existing_tag_repairs_mismatched_template() {
    let original = "[Припев]\nСвет\n[Припев]\nНочь\n[Припев]\nДом";
    let draft = "[Припев]\n\n[Проигрыш]\n\n[Припев]\n";
    let mut panel = cover_fixture(original, draft);
    click_cover_tag(&mut panel, original, 1);
    let frame = panel.frame(vec![]);
    let menu = visible(&frame)
        .find(|(label, rect)| *label == "Припев" && rect.left() > 175.)
        .unwrap()
        .1;
    panel.click_at(menu.center());
    assert_eq!(
        panel.app.cover_texts(),
        (original, draft.replace("Проигрыш", "Припев").as_str())
    );
    panel.app.undo();
    assert_eq!(panel.app.cover_texts(), (original, draft));
}

#[test]
fn cover_tag_edit_creates_an_absent_draft_but_never_a_fake_original() {
    let source = "[Куплет 1]\nСвет\nНочь\n[Припев]\nЛуна";
    for original in [true, false] {
        let mut panel = Panel::new(1.);
        panel.app.replace_document(source.into(), None);
        panel.app.right_chosen = !original;
        panel.app.switch_tab(EditorTab::Cover);
        panel.frame(vec![]);
        click_cover_tag(&mut panel, source, 1);
        panel.click("Проигрыш");
        assert_eq!(panel.app.text, source.replace("[Припев]", "[Проигрыш]"));
        assert_eq!(
            panel.app.secondary_text,
            if original {
                "[Куплет 1]\n\n\n[Проигрыш]\n"
            } else {
                ""
            }
        );
        panel.app.undo();
        assert_eq!(panel.app.text, source);
        assert!(panel.app.secondary_text.is_empty());
    }
}

#[test]
fn cover_tag_typing_preserves_accents_and_only_propagates_complete_labels() {
    let original = "[Куплет 1]\nСвет\n[Припев]\nДень";
    let draft = "[Куплет 1]\nВода\n[Припев]\nЗима";
    let mut panel = cover_fixture(original, draft);
    panel.app.stress_marks.push(stress::Mark {
        start: draft.find("Зима").unwrap(),
        word: "Зима".into(),
        vowel: Some(1),
    });
    click_cover_tag(&mut panel, original, 1);
    for c in "[Соло".chars() {
        panel.frame(vec![Event::Text(c.to_string())]);
        assert_eq!(panel.app.text, draft);
    }
    panel.frame(vec![Event::Text("]".into())]);
    let a = original.replace("[Припев]", "[Соло]");
    let b = draft.replace("[Припев]", "[Соло]");
    assert_eq!(panel.app.cover_texts(), (a.as_str(), b.as_str()));
    assert_eq!(panel.app.stress_marks[0].start, b.find("Зима").unwrap());
    focus_cover_line(&mut panel, true, "[Соло]");
    panel.press(egui::Key::Enter, egui::Modifiers::NONE);
    assert_eq!(panel.app.stress_marks[0].start, b.find("Зима").unwrap() + 1);
}

#[test]
fn cover_sync_preserves_windows_line_endings_and_indentation() {
    let source = "[Куплет 1]\r\nДень\r\n\r\n  [Припев]\r\nНочь";
    let draft = "[Куплет 1]\r\nСвет\r\n\r\n[Припев]\r\nВода";
    let mut panel = cover_fixture(source, draft);
    focus_cover_line(&mut panel, true, "  [Припев]");
    panel.press(egui::Key::Backspace, egui::Modifiers::NONE);
    let a = source.replace("\r\n\r\n", "\r\n");
    let b = draft.replace("\r\n\r\n", "\r\n");
    assert_eq!(panel.app.cover_texts(), (a.as_str(), b.as_str()));
    focus_cover_line(&mut panel, false, "\r\n[Припев]");
    panel.press(egui::Key::Enter, egui::Modifiers::NONE);
    assert_eq!(panel.app.cover_texts(), (source, draft));
    focus_cover_line(&mut panel, false, "\r\n\r\n[Припев]");
    panel.press(egui::Key::Delete, egui::Modifiers::NONE);
    assert_eq!(panel.app.cover_texts(), (a.as_str(), b.as_str()));
    panel.app.undo();
    assert_eq!(panel.app.cover_texts(), (source, draft));
    panel.app.undo();
    assert_eq!(panel.app.cover_texts(), (a.as_str(), b.as_str()));
}

#[test]
fn cover_new_tag_paste_follows_syllable_groups_in_either_direction() {
    let original = "[Куплет 1]\nДень\n[Припев]\nЛуна и вода\nТишина\n[Куплет 2]\nДом";
    let draft = "[Куплет 1]\nСвет\nОгонь\n[Припев]\nЗима\nДорога\nТеплота\n[Куплет 2]\nНочь";
    for from_original in [true, false] {
        let mut panel = cover_fixture(original, draft);
        if !from_original {
            panel.click("Поменять местами");
        }
        focus_cover_line(
            &mut panel,
            from_original,
            if from_original {
                "Тишина"
            } else {
                "Теплота"
            },
        );
        panel.frame(vec![Event::Paste("Бридж:\r\n".into())]);
        let a = original.replace("Тишина", "[Бридж]\nТишина");
        let b = draft.replace("Теплота", "[Бридж]\nТеплота");
        assert_eq!(panel.app.cover_texts(), (a.as_str(), b.as_str()));
        panel.app.undo();
        assert_eq!(panel.app.cover_texts(), (original, draft));
        panel.app.redo();
        assert_eq!(panel.app.cover_texts(), (a.as_str(), b.as_str()));

        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("Мост.cover");
        assert!(panel.app.save_to(file.clone()));
        assert_eq!(storage::read_text(&file.with_extension("txt")).unwrap(), a);
        assert_eq!(storage::read_text(&file).unwrap(), b);
        let mut fresh = Panel::new(1.);
        fresh
            .app
            .request_action(PendingAction::Open(file), &fresh.ctx);
        fresh.app.wait_for_metadata().unwrap();
        assert_eq!(fresh.app.cover_texts(), (a.as_str(), b.as_str()));
    }
}

#[test]
fn cover_new_tag_typed_into_a_shared_gap_fills_it_once() {
    let original = "[Куплет 1]\nДень\n[Припев]\nЗима";
    let draft = "[Куплет 1]\nСвет\nОгонь\n[Припев]\nВесна";
    for from_original in [true, false] {
        let mut panel = cover_fixture(original, draft);
        focus_cover_line(&mut panel, from_original, "[Припев]");
        panel.press(egui::Key::Enter, egui::Modifiers::NONE);
        panel.press(egui::Key::ArrowUp, egui::Modifiers::NONE);
        for c in "[Соло".chars() {
            panel.frame(vec![Event::Text(c.to_string())]);
            let (a, b) = panel.app.cover_texts();
            assert!(!if from_original { b } else { a }.contains("[С"));
        }
        panel.frame(vec![Event::Text("]".into())]);
        let a = original.replace("[Припев]", "[Соло]\n[Припев]");
        let b = draft.replace("[Припев]", "[Соло]\n[Припев]");
        assert_eq!(panel.app.cover_texts(), (a.as_str(), b.as_str()));
        panel.app.undo();
        let gap_a = original.replace("[Припев]", "\n[Припев]");
        let gap_b = draft.replace("[Припев]", "\n[Припев]");
        assert_eq!(panel.app.cover_texts(), (gap_a.as_str(), gap_b.as_str()));
        panel.app.redo();
        assert_eq!(panel.app.cover_texts(), (a.as_str(), b.as_str()));
    }
}

#[test]
fn cover_typed_tag_on_a_new_line_undo_leaves_no_partial_heading() {
    for from_original in [true, false] {
        let mut panel = cover_fixture("День\nСвет", "Сад\nДом");
        focus_cover_line(
            &mut panel,
            from_original,
            if from_original { "Свет" } else { "Дом" },
        );
        panel.press(egui::Key::Enter, egui::Modifiers::NONE);
        panel.press(egui::Key::ArrowUp, egui::Modifiers::NONE);
        for c in "[Куплет]".chars() {
            panel.frame(vec![Event::Text(c.to_string())]);
        }
        let tagged = ("День\n[Куплет 1]\nСвет", "Сад\n[Куплет 1]\nДом");
        assert_eq!(panel.app.cover_texts(), tagged);
        panel.app.undo();
        assert_eq!(panel.app.cover_texts(), ("День\nСвет", "Сад\nДом"));
        panel.app.redo();
        assert_eq!(panel.app.cover_texts(), tagged);
    }
}

#[test]
fn cover_new_verse_renumbers_both_and_keeps_template_lyric_slots() {
    let original = "[Куплет 1]\nДень\nЛуна\n[Куплет 2]\nДом";
    let draft = "[Куплет 1]\n\n\n[Куплет 2]\n";
    let mut panel = cover_fixture(original, draft);
    focus_cover_line(&mut panel, true, "Луна");
    panel.frame(vec![Event::Paste("[Куплет]".into())]);
    assert_eq!(
        panel.app.cover_texts(),
        (
            "[Куплет 1]\nДень\n[Куплет 2]\nЛуна\n[Куплет 3]\nДом",
            "[Куплет 1]\n\n[Куплет 2]\n\n[Куплет 3]\n"
        )
    );
    assert!(panel.app.original_is_primary());
    panel.app.undo();
    assert_eq!(panel.app.cover_texts(), (original, draft));
}

#[test]
fn cover_new_tag_from_empty_draft_does_not_promote_it() {
    let original = "[Куплет 1]\nДень\n\nЛуна\n[Припев]\nДом";
    let draft = "[Куплет 1]\n\n\n\n[Припев]\n";
    let mut panel = cover_fixture(original, draft);
    focus_cover_line(&mut panel, false, "\n\n[Припев]");
    panel.frame(vec![Event::Text("[Пауза]".into())]);
    let a = original.replace("День\n\n", "День\n[Пауза]\n");
    let b = draft.replace("\n\n\n\n", "\n\n[Пауза]\n\n");
    assert_eq!(panel.app.cover_texts(), (a.as_str(), b.as_str()));
    assert!(panel.app.original_is_primary());
    panel.app.undo();
    assert_eq!(panel.app.cover_texts(), (original, draft));
}

#[test]
fn cover_new_tag_preserves_slots_in_a_partly_written_verse() {
    let original = "[Куплет 1]\nСвет\nЛуна\nДом\n[Припев]\nДень";
    let draft = "[Куплет 1]\nНочь\n\n\n[Припев]\nВетер";
    let a = original.replace("Дом", "[Соло]\nДом");
    let b = draft.replace("\n\n\n", "\n\n[Соло]\n\n");
    let mut panel = cover_fixture(original, draft);
    focus_cover_line(&mut panel, true, "Дом");
    panel.frame(vec![Event::Paste("[Соло]".into())]);
    assert_eq!(panel.app.cover_texts(), (a.as_str(), b.as_str()));
    panel.app.undo();
    assert_eq!(panel.app.cover_texts(), (original, draft));
    focus_cover_line(&mut panel, false, "\n[Припев]");
    panel.press(egui::Key::Enter, egui::Modifiers::NONE);
    panel.press(egui::Key::ArrowUp, egui::Modifiers::NONE);
    panel.frame(vec![Event::Text("[Соло]".into())]);
    assert_eq!(panel.app.cover_texts(), (a.as_str(), b.as_str()));
}

#[test]
fn cover_retyping_a_numbered_heading_keeps_only_one_partner() {
    let original = "[Куплет 1]\nСвет\n[Куплет 2]\nДень";
    let draft = "[Куплет 1]\nСад\n[Куплет 2]\nДом";
    let mut panel = cover_fixture(original, draft);
    click_cover_tag(&mut panel, original, 0);
    for c in "[Интро]".chars() {
        panel.frame(vec![Event::Text(c.to_string())]);
    }
    assert_eq!(
        panel.app.cover_texts(),
        (
            "[Интро]\nСвет\n[Куплет 1]\nДень",
            "[Интро]\nСад\n[Куплет 1]\nДом"
        )
    );
}

#[test]
fn cover_new_tag_does_not_replace_an_unrelated_unpaired_heading() {
    let original = "День\nСвет";
    let draft = "[Интро]\nДом\nСад";
    let mut panel = cover_fixture(original, draft);
    focus_cover_line(&mut panel, true, "Свет");
    panel.frame(vec![Event::Paste("[Припев]".into())]);
    assert_eq!(
        panel.app.cover_texts(),
        ("День\n[Припев]\nСвет", "[Интро]\nДом\n[Припев]\nСад")
    );
}

#[test]
fn cover_splitting_header_from_lyrics_creates_its_partner() {
    let mut panel = cover_fixture("День\nСвет", "Дом\nСад");
    focus_cover_line(&mut panel, true, "Свет");
    panel.frame(vec![Event::Text("[Припев]".into())]);
    assert_eq!(panel.app.cover_texts(), ("День\n[Припев]Свет", "Дом\nСад"));
    panel.press(egui::Key::Enter, egui::Modifiers::NONE);
    assert_eq!(
        panel.app.cover_texts(),
        ("День\n[Припев]\nСвет", "Дом\n[Припев]\nСад")
    );
}

#[test]
fn cover_new_tag_at_first_and_last_line_keeps_windows_endings() {
    let original = "Луна\r\nСвет";
    let draft = "Ночь\r\nДом";
    let mut panel = cover_fixture(original, draft);
    focus_cover_line(&mut panel, true, "Луна");
    panel.frame(vec![Event::Paste("[Интро]".into())]);
    assert_eq!(
        panel.app.cover_texts(),
        ("[Интро]\r\nЛуна\r\nСвет", "[Интро]\r\nНочь\r\nДом")
    );
    focus_cover_line(&mut panel, false, "Дом");
    panel.press(egui::Key::End, egui::Modifiers::NONE);
    panel.frame(vec![Event::Paste("[Финал]\r\n".into())]);
    assert_eq!(
        panel.app.cover_texts(),
        (
            "[Интро]\r\nЛуна\r\nСвет\r\n[Финал]",
            "[Интро]\r\nНочь\r\nДом\r\n[Финал]"
        )
    );
}

#[test]
fn cover_tags_insert_before_lyrics_and_undo_together() {
    let mut panel = Panel::new(1.);
    let source = "День\n\nПрипев:\nЗвёзды\n\nПРИПЕВ:\nНочь";
    let draft = "Свет\n\nСолнце\n\nТень";
    panel.app.replace_document(draft.into(), None);
    panel.app.right_chosen = true;
    panel.app.secondary_text = source.into();
    panel.app.switch_tab(EditorTab::Cover);
    panel.frame(vec![]);
    panel.click("Расставить теги");
    let formatted = "Свет\n\n[Припев]\nСолнце\n\n[Припев]\nТень";
    assert_eq!(panel.app.text, formatted);
    assert_eq!(
        panel.app.secondary_text,
        "День\n\n[Припев]\nЗвёзды\n\n[Припев]\nНочь"
    );
    label(&panel.frame(vec![]), "Совпало 3/3");
    panel.click("Расставить теги");
    panel.app.undo();
    assert_eq!(panel.app.secondary_text, source);
    assert_eq!(panel.app.text, draft);
    panel.app.redo();
    assert_eq!(panel.app.text, formatted);
    assert!(panel.app.secondary_text.contains("[Припев]"));
}

#[test]
fn cover_keeps_short_original_close_to_counts_on_wide_screens() {
    let mut panel = Panel::new(1.);
    panel
        .app
        .replace_document("Тихо светится река".into(), None);
    panel.app.right_chosen = true;
    panel.app.secondary_text = "По волнам плывут огни".into();
    panel.app.switch_tab(EditorTab::Cover);
    for width in [1500., 1920., 980.] {
        panel.size.x = width;
        panel.frame(vec![]);
        let frame = panel.frame(vec![]);
        let original = label(&frame, &panel.app.secondary_text);
        // The document tab can repeat the first line of the draft.
        let strip = panel_rect(&panel, "documents");
        let draft = visible(&frame)
            .find(|(s, rect)| *s == panel.app.text && rect.top() >= strip.bottom())
            .expect("missing draft in the cover editor")
            .1;
        let counts = label(&frame, "7 / 7");
        let space = counts.left() - original.right();
        assert!((8.0..90.0).contains(&space), "{width} {space}");
        assert!(counts.right() < draft.left());
        for (name, x) in [("Оригинал", original.left()), ("Ваш кавер", draft.left())]
        {
            assert!((label(&frame, name).left() - x).abs() < 3.);
        }
        assert!((count_header(&frame).center().x - counts.center().x).abs() < 3.);
    }
}

#[test]
fn cover_dividers_drag_resize_and_reset() {
    let mut panel = Panel::new(1.);
    panel.size.x = 1500.;
    panel
        .app
        .replace_document("Тихо светится река".into(), None);
    panel.app.right_chosen = true;
    panel.app.secondary_text = "По волнам плывут огни".into();
    panel.app.switch_tab(EditorTab::Cover);
    panel.frame(vec![]);
    let initial = panel.frame(vec![]);
    let center = count_header(&initial).center();
    let draft = label(&initial, "Ваш кавер").left();
    let press = |pos, pressed| Event::PointerButton {
        pos,
        pressed,
        button: egui::PointerButton::Primary,
        modifiers: egui::Modifiers::NONE,
    };
    let drag = |panel: &mut Panel, from: egui::Pos2, dx: f32| {
        let to = from + egui::vec2(dx, 0.);
        panel.frame(vec![Event::PointerMoved(from), press(from, true)]);
        panel.frame(vec![Event::PointerMoved(to)]);
        panel.frame(vec![press(to, false)]);
        panel.frame(vec![Event::PointerGone])
    };
    let moved = drag(&mut panel, center - egui::vec2(cover::GAP * 0.5, 0.), -60.);
    assert!((count_header(&moved).center().x - center.x + 30.).abs() < 2.);
    assert!((label(&moved, "Ваш кавер").left() - draft).abs() < 2.);
    let moved = drag(&mut panel, center + egui::vec2(cover::GAP * 0.5, 55.), 80.);
    assert!((label(&moved, "Ваш кавер").left() - draft - 80.).abs() < 2.);
    assert!((label(&moved, "7 / 7").center().x - center.x - 10.).abs() < 2.);
    let saved = panel.app.recovery_session().panels.cover_columns.unwrap();
    panel.size.x = 980.;
    let resized = panel.frame(vec![]);
    assert!(label(&resized, "Оригинал").right() < count_header(&resized).left());
    assert!(count_header(&resized).right() < label(&resized, "Ваш кавер").left());
    assert_eq!(panel.app.panels.cover_columns, Some(saved));
    panel.size.x = 1500.;
    panel.frame(vec![]);
    let at = center + egui::vec2(cover::GAP * 0.5 + 80., 0.);
    for _ in 0..2 {
        panel.frame(vec![
            Event::PointerMoved(at),
            press(at, true),
            press(at, false),
        ]);
    }
    assert!(panel.app.panels.cover_columns.is_none());
    assert_eq!(count_header(&panel.frame(vec![])).center(), center);
    assert_eq!(panel.app.text, "Тихо светится река");
    assert_eq!(panel.app.secondary_text, "По волнам плывут огни");
}

#[test]
fn cover_opened_file_starts_left_and_can_move_or_copy() {
    let mut panel = Panel::new(1.);
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("Открытый.txt");
    let source = "На улице светло";
    std::fs::write(&file, source).unwrap();
    panel
        .app
        .finish_open(file.clone(), storage::read_text(&file).unwrap(), None);
    panel.frame(vec![]);
    panel.click("Кавер");
    let frame = panel.frame(vec![]);
    assert!(label(&frame, source).right() < count_header(&frame).left());
    assert_eq!(panel.app.cover_texts(), (source, ""));
    assert!(!panel.app.is_dirty());
    panel.click("Соло");
    assert_eq!(panel.app.text, source);
    panel.click("Кавер");
    panel.click("Переместить вправо");
    assert_eq!(panel.app.cover_texts(), ("", source));
    panel.click("Соло");
    panel.click("Кавер");
    let frame = panel.frame(vec![]);
    assert!(label(&frame, source).left() > count_header(&frame).right());
    assert!(panel.app.recovery_session().right_chosen);
    let active = panel.app.tabs.active;
    panel.app.activate_tab(0);
    assert!(panel
        .app
        .recovery_session()
        .other_tabs
        .iter()
        .any(|tab| tab.right_chosen && tab.snapshot.text == source));
    panel.app.activate_tab(active);
    assert_eq!(panel.app.cover_texts(), ("", source));
    panel.app.undo();
    assert_eq!(panel.app.cover_texts(), (source, ""));
    panel.app.redo();
    assert_eq!(panel.app.cover_texts(), ("", source));
    panel.click("Поменять местами");
    assert_eq!(panel.app.cover_texts(), ("", source));
    panel.app.undo();
    assert_eq!(panel.app.cover_texts(), (source, ""));
    panel.click("Копировать влево");
    assert_eq!(panel.app.cover_texts(), (source, source));
    assert_eq!(storage::read_text(&file).unwrap(), source);
    // The source file has only one copy. The paired document still needs saving.
    assert!(panel.app.is_dirty());
}

#[test]
fn cover_pasted_text_stays_left_while_writing_then_swaps() {
    let mut panel = Panel::new(1.);
    panel.app.replace_document(String::new(), None);
    panel.frame(vec![]);
    panel.frame(vec![Event::Paste("Старый текст".into())]);
    panel.click("Кавер");
    assert_eq!(panel.app.cover_texts(), ("Старый текст", ""));
    let frame = panel.frame(vec![]);
    panel.click_at(label(&frame, "Ваш кавер").center() + egui::vec2(0., 45.));
    panel.frame(vec![Event::Paste("Новый".into())]);
    panel.frame(vec![Event::Text(" текст".into())]);
    assert_eq!(panel.app.cover_texts(), ("Старый текст", "Новый текст"));
    let filled = panel.frame(vec![]);
    assert!(!visible(&filled).any(|(s, _)| matches!(s, "Копировать вправо" | "Переместить вправо")));
    assert_eq!(panel.app.cover_texts(), ("Старый текст", "Новый текст"));
    let revision = panel.app.revision;
    let undo = panel.app.undo.len();
    panel.click("Поменять местами");
    assert_eq!(panel.app.cover_texts(), ("Старый текст", "Новый текст"));
    assert_eq!(panel.app.revision, revision);
    assert_eq!(panel.app.undo.len(), undo);
    let frame = panel.frame(vec![]);
    assert!(label(&frame, "Ваш кавер").right() < count_header(&frame).left());
    assert!(label(&frame, "Оригинал").left() > count_header(&frame).right());
    assert!(panel.app.recovery_session().panels.cover_first);
    panel.click("Соло");
    assert_eq!(panel.app.text, "Новый текст");
    panel.click("Кавер");
    assert_eq!(panel.app.cover_texts(), ("Старый текст", "Новый текст"));
}

#[test]
fn cover_pair_opens_without_local_session_and_copy_alone_is_only_the_draft() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("Песня.cover");
    let source_file = dir.path().join("Песня.txt");
    let left = "[Куплет]\nЁжик\n\n[Припев]\nСве́т\n";
    let right = "[Куплет]\nВетер\n\n[Припев]\n«День»\n";
    std::fs::write(&source_file, left).unwrap();
    let mut panel = Panel::new(1.);
    panel
        .app
        .finish_open(source_file.clone(), left.into(), None);
    panel.app.switch_tab(EditorTab::Cover);
    panel.app.apply_columns(left.into(), right.into(), true);
    panel.app.document_title = Some("Песня".into());
    assert!(panel.app.save_to(path.clone()));
    assert!(!panel.app.is_dirty());
    assert_eq!(storage::read_text(&source_file).unwrap(), left);
    assert_eq!(std::fs::read(&path).unwrap(), right.as_bytes());
    let copy = dir.path().join("Копия.COVER");
    std::fs::copy(&path, &copy).unwrap();
    let mut fresh = Panel::new(1.);
    fresh
        .app
        .request_action(PendingAction::Open(copy.clone()), &fresh.ctx);
    fresh.app.wait_for_metadata().unwrap();
    assert!(fresh.app.editor_tab == EditorTab::Cover);
    assert_eq!(fresh.app.cover_texts(), ("", right));
    assert!(fresh.app.document_title.is_none());
    assert!(!fresh.app.is_dirty());
    std::fs::copy(&source_file, copy.with_extension("txt")).unwrap();
    let mut fresh = Panel::new(1.);
    fresh
        .app
        .request_action(PendingAction::Open(copy.clone()), &fresh.ctx);
    fresh.app.wait_for_metadata().unwrap();
    assert_eq!(fresh.app.cover_texts(), (left, right));
    assert!(!fresh.app.is_dirty());
    fresh.frame(vec![]);
    let frame = fresh.frame(vec![]);
    assert!(label(&frame, left).right() < count_header(&frame).left());
    assert!(label(&frame, right).left() > count_header(&frame).right());
    fresh.app.secondary_text.push_str("Новая строка");
    assert!(fresh.app.is_dirty());
    fresh.app.switch_tab(EditorTab::Solo);
    assert!(fresh.app.save(false));
    assert!(!fresh.app.is_dirty());
    let raw = storage::read_text(&copy).unwrap();
    assert_eq!(raw, right);
    assert_eq!(
        storage::read_text(&copy.with_extension("txt")).unwrap(),
        format!("{left}Новая строка")
    );
    fresh
        .app
        .request_action(PendingAction::Open(copy.clone()), &fresh.ctx);
    fresh.app.wait_for_metadata().unwrap();
    assert!(fresh.app.editor_tab == EditorTab::Cover);
    fresh.app.activate_tab(0);
    fresh.app.activate_tab(1);
    assert!(!fresh.app.is_dirty());
    fresh
        .app
        .restore_recovered_document(fresh.app.snapshot(), Some(copy.clone()));
    assert!(!fresh.app.is_dirty());
    std::fs::write(&copy, "повреждено").unwrap();
    fresh.app.secondary_text.push('!');
    assert!(!fresh.app.save(false));
    assert!(fresh.app.save_conflict.is_some());
    assert_eq!(storage::read_text(&copy).unwrap(), "повреждено");
}

#[test]
fn cover_file_keeps_one_sided_drafts_and_rejects_bad_input() {
    let dir = tempfile::tempdir().unwrap();
    let mut panel = Panel::new(1.);
    for (i, right) in [false, true].into_iter().enumerate() {
        let path = dir.path().join(format!("{i}.cover"));
        panel.app.replace_document("Строка".into(), None);
        panel.app.editor_tab = EditorTab::Cover;
        panel.app.right_chosen = right;
        assert!(panel.app.save_to(path.clone()));
        let mut other = Panel::new(1.);
        other
            .app
            .request_action(PendingAction::Open(path), &other.ctx);
        other.app.wait_for_metadata().unwrap();
        assert_eq!(other.app.cover_texts(), panel.app.cover_texts());
        assert!(!other.app.is_dirty());
    }
    let bad = dir.path().join("bad.cover");
    std::fs::write(&bad, r#"{"version":1,"left":"#).unwrap();
    let id = panel.app.document_id.clone();
    panel
        .app
        .request_action(PendingAction::Open(bad), &panel.ctx);
    panel.app.wait_for_metadata().unwrap();
    assert_eq!(id, panel.app.document_id);
    assert!(panel.app.status_is_error);
}

#[test]
fn cover_counts_and_pointer_follow_the_draft_after_an_unequal_chorus() {
    let mut panel = Panel::new(1.);
    panel.size = egui::vec2(1500., 1000.);
    let source =
        "[Припев]\nМама мыла раму, мама мыла раму\nМама мыла раму, у окна я\n[Куплет 2]\nЛуна";
    let draft =
        "[Припев]\nБелая берёза\nСветлая дорога\nЗолотая, голубая\nУ окна я\n[Куплет 2]\nВода";
    panel.app.replace_document(source.into(), None);
    panel.app.apply_columns(source.into(), draft.into(), true);
    panel.app.switch_tab(EditorTab::Cover);
    panel.frame(vec![]);
    let last = |frame: &FullOutput, text: &str| {
        frame
            .shapes
            .iter()
            .find_map(|shape| match &shape.shape {
                egui::Shape::Text(t) if t.galley.text() == text => {
                    assert_eq!(t.galley.rows.len(), text.lines().count());
                    for rows in t.galley.rows.windows(2) {
                        assert!((rows[0].rect.bottom() - rows[1].rect.top()).abs() < 1.);
                    }
                    Some(
                        t.galley
                            .rows
                            .last()
                            .unwrap()
                            .rect
                            .translate(t.pos.to_vec2()),
                    )
                }
                _ => None,
            })
            .unwrap()
    };
    for (swapped, counter) in [(false, "10 / 8+4"), (true, "8+4 / 10")] {
        if swapped {
            panel.click("Поменять местами");
        }
        let frame = panel.frame(vec![]);
        let end = last(&frame, draft);
        assert!(last(&frame, source).bottom() + 50. < end.bottom());
        assert!((end.center().y - label(&frame, "2 / 2").center().y).abs() < 2.);
        label(&frame, "Совпало 2/3");
        let pos = label(&frame, counter).center();
        // egui requires three samples within 100 ms to recognize motion
        // after a click and allow the next hover tooltip.
        for dx in [40., 20., 0.] {
            panel.frame_after(
                vec![Event::PointerMoved(pos - egui::vec2(dx, 0.))],
                1. / 60.,
            );
        }
        for _ in 0..5 {
            panel.frame(vec![]);
        }
        let hover = panel.frame(vec![]);
        label(&hover, "Мама мыла раму, у окна я");
        label(&hover, "Золотая, голубая\nУ окна я");
        assert_eq!(panel.app.cover_texts(), (source, draft));
    }
    let end = last(&panel.frame(vec![]), draft);
    panel.click_at(end.right_center() + egui::vec2(3., 0.));
    panel.frame(vec![Event::Text("!".into())]);
    assert_eq!(
        panel.app.cover_texts(),
        (source, format!("{draft}!").as_str())
    );
    panel.app.undo();
    assert_eq!(panel.app.cover_texts(), (source, draft));
}

#[test]
fn cover_pairs_short_lines_in_either_column_before_next_verse() {
    let long="Мама мыла раму, мама мыла раму\nМама мыла раму, светлая дорога\nМама мыла раму, белая берёза\nМама мыла раму, у окна я";
    let short="Мама мыла раму\nМама мыла раму\nМама мыла раму\nСветлая дорога\nМама мыла раму\nБелая берёза\nМама мыла раму\nУ окна я";
    let verse = "Дом\nСвет\nСад\nЛес\nРека";
    for (a, b, counter) in [(long, short, "12 / 6+6"), (short, long, "6+6 / 12")] {
        let source = format!("[Припев]\n{a}\n[Куплет 2]\n{verse}");
        let expected = format!("[Припев]\n{b}\n[Куплет 2]\n{verse}");
        let input = format!("{b}\n{verse}");
        let mut panel = Panel::new(1.);
        panel.app.replace_document(source.clone(), None);
        panel.app.switch_tab(EditorTab::Cover);
        panel.frame(vec![]);
        let frame = panel.frame(vec![]);
        panel.click_at(label(&frame, "Ваш кавер").center() + egui::vec2(0., 45.));
        panel.frame(vec![Event::Paste(input.clone())]);
        let frame = panel.frame(vec![]);
        assert_eq!(
            panel.app.cover_texts(),
            (
                source.as_str(),
                expected.replace("[Куплет 2]", "[Куплет 1]").as_str()
            )
        );
        label(&frame, "Совпало 9/9");
        label(&frame, counter);
        let mut old: Vec<_> = input.lines().collect();
        old.insert(a.lines().count(), "[Куплет 2]");
        let broken = format!("[Припев]\n{}", old.join("\n"));
        assert_eq!(formatter::format_cover(&source, &broken).1, expected);
        assert_eq!(formatter::format_cover(&source, &expected).1, expected);
    }
}

#[test]
fn cover_right_paste_uses_left_structure_and_undo_in_both_editors() {
    let source = "[Куплет 1]\nСвет\nДом\n\n[Припев]\nЗаря\nРека";
    let expected = "[Куплет 1]\nДень\nНочь\n\n[Припев]\nВода\nЛуна";
    for (preview, template, input) in [
        (true, false, "День\nНочь\nВода\nЛуна"),
        (
            false,
            false,
            "Verse 1:\r\nДень\r\nНочь\r\n**Chorus:**\r\nВода\r\nЛуна",
        ),
        (false, true, "Куплет:\nДень\nНочь\n\nПрипев:\nВода\nЛуна"),
    ] {
        let mut panel = Panel::new(1.);
        panel.app.replace_document(
            if preview {
                source.into()
            } else {
                String::new()
            },
            None,
        );
        if !preview {
            panel.app.right_chosen = true;
            panel.app.secondary_text = source.into();
        }
        panel.app.switch_tab(EditorTab::Cover);
        if template {
            panel.app.format_document();
        }
        let before = panel.app.cover_texts().1.to_owned();
        panel.frame(vec![]);
        let frame = panel.frame(vec![]);
        panel.click_at(label(&frame, "Ваш кавер").center() + egui::vec2(0., 45.));
        panel.frame(vec![Event::Paste(input.into())]);
        let frame = panel.frame(vec![]);
        assert_eq!(panel.app.cover_texts(), (source, expected), "{input}");
        label(&frame, "Совпало 4/4");
        panel.app.undo();
        assert_eq!(panel.app.cover_texts(), (source, before.as_str()));
        panel.app.redo();
        assert_eq!(panel.app.cover_texts(), (source, expected));
    }
}

#[test]
fn cover_paste_around_first_tag_uses_stanzas_and_keeps_unfilled_choruses() {
    // Six source sections, four pasted stanzas, only choruses are marked.
    // Preserve the 8 short lines per stanza even when the original has 4 or 6.
    let lines = |counts: &[usize]| {
        counts
            .iter()
            .enumerate()
            .map(|(i, n)| format!("{} {}", i + 1, "а".repeat(*n)))
            .collect::<Vec<_>>()
            .join("\n")
    };
    let verse = lines(&[8, 9, 8, 9, 14, 14]);
    let chorus = lines(&[12, 12, 12, 10]);
    let tail = format!("[Припев]\n{chorus}\n\n[Припев]\n{chorus}");
    let source = format!("[Куплет 1]\n{verse}\n\n[Припев]\n{chorus}\n\n[Куплет 2]\n{verse}\n\n[Припев]\n{chorus}\n\n{tail}");
    let first = lines(&[8, 9, 8, 9, 8, 6, 8, 6]);
    let second = lines(&[8, 9, 8, 8, 8, 8, 8, 8]);
    let chorus = lines(&[6, 6, 6, 6, 6, 6, 8, 4]);
    let input = format!("{first}\n\n[Припев]\n{chorus}\n\n{second}\n\n[Припев]\n{chorus}");
    let filled = format!(
        "[Куплет 1]\n{first}\n\n[Припев]\n{chorus}\n\n[Куплет 2]\n{second}\n\n[Припев]\n{chorus}"
    );
    let expected = format!("{filled}\n\n{}", formatter::tag_template(&tail));
    let template = formatter::tag_template(&source);
    let shifted = template.replacen("\n\n[Припев]", "\n[Припев]", 1);
    let tag = "[Куплет 1]";
    let end = tag.chars().count();
    for (before, cursor) in [
        (shifted.as_str(), Some(end)),
        (&shifted, Some(0)),
        (&template, Some(end - 1)),
        (&template, Some(0)),
        (&template, Some(end)),
        (&template, Some(end + 1)),
        (&template, None),
        (tag, Some(end)),
        ("", Some(0)),
    ] {
        let mut panel = cover_fixture(&source, before);
        if let Some(at) = cursor {
            focus_poem_cursor(&panel.ctx, cover::draft_id(&panel.app.document_id), at);
        } else {
            click_cover_tag(&mut panel, before, 0);
        }
        panel.frame(vec![Event::Paste(input.replace('\n', "\r\n"))]);
        assert_eq!(panel.app.cover_texts().0, source);
        assert_eq!(
            panel.app.cover_texts().1,
            expected,
            "cursor {cursor:?}, template {before:?}"
        );
        assert!(panel.app.right_chosen);
        panel.frame(vec![]);
        let state =
            egui::TextEdit::load_state(&panel.ctx, panel.app.poem_editor_id.unwrap()).unwrap();
        assert_eq!(
            state.cursor.char_range().unwrap().primary.index,
            filled.chars().count()
        );
        panel.app.undo();
        assert_eq!(panel.app.cover_texts(), (source.as_str(), before));
        panel.app.redo();
        assert_eq!(
            panel.app.cover_texts(),
            (source.as_str(), expected.as_str())
        );
    }
}

#[test]
fn cover_paste_on_later_tag_fills_only_this_section_and_protects_lyrics() {
    let source = "[Куплет 1]\nСвет\nВетер\n\n[Припев]\nДом\nРека\n\n[Куплет 2]\nЗима";
    let draft = "[Куплет 1]\nДень\nСолнце\n\n[Припев]\n\n\n\n[Куплет 2]\nЛуна";
    for after in [false, true] {
        let mut panel = cover_fixture(source, draft);
        focus_cover_line(
            &mut panel,
            false,
            if after {
                "\n\n\n\n[Куплет 2]"
            } else {
                "[Припев]"
            },
        );
        panel.frame(vec![Event::Paste("Chorus:\r\nСад\r\nВода\r\n".into())]);
        let expected = draft.replace("[Припев]\n\n\n", "[Припев]\nСад\nВода\n");
        assert_eq!(panel.app.cover_texts(), (source, expected.as_str()));
        panel.app.undo();
        assert_eq!(panel.app.cover_texts(), (source, draft));
    }
}

#[test]
fn cover_paste_in_occupied_sections_keeps_words_marks_and_line_endings() {
    let source = "[Куплет 1]\nДом\nТрава\n\n[Припев]\nРечка\nЛуна";
    let draft = "[Куплет 1]\r\nВода\r\n\r\n[Припев]\r\n\r\nГора";
    let mut panel = cover_fixture(source, draft);
    panel.app.stress_marks.push(stress::Mark {
        start: draft.find("Гора").unwrap(),
        word: "Гора".into(),
        vowel: Some(1),
    });
    panel.click("Поменять местами");
    focus_cover_line(&mut panel, false, "[Куплет 1]");
    panel.frame(vec![Event::Paste("Verse 1:\nЛес\n\nChorus:\nВетер".into())]);
    let expected = "[Куплет 1]\r\nЛес\r\nВода\r\n\r\n[Припев]\r\nВетер\r\nГора";
    assert_eq!(panel.app.cover_texts(), (source, expected));
    assert_eq!(
        panel.app.stress_marks[0].start,
        expected.find("Гора").unwrap()
    );
    panel.app.undo();
    assert_eq!(panel.app.cover_texts(), (source, draft));
    panel.app.redo();
    assert_eq!(panel.app.cover_texts(), (source, expected));
}

#[test]
fn cover_paste_keeps_shorter_verse_and_does_not_spill_a_long_chorus() {
    let source =
        "[Куплет 1]\nСвет\nДень\nСад\nМир\n\n[Припев]\nВесна\nЗима\n\n[Припев]\nВесна\nЗима";
    let draft = formatter::tag_template(source);
    let mut panel = cover_fixture(source, &draft);
    focus_cover_line(&mut panel, false, "[Куплет 1]");
    panel.frame(vec![Event::Paste(
        "Дождь и\nСнег тает\n\nПрипев:\nРаз\nДва\nТри\nИ ещё одна строка".into(),
    )]);
    let expected = "[Куплет 1]\nДождь и\nСнег тает\n\n[Припев]\nРаз\nДва\nТри\nИ ещё одна строка\n\n[Припев]\n\n";
    assert_eq!(panel.app.cover_texts(), (source, expected));
}

#[test]
fn cover_retag_repairs_a_glued_paste_only_with_the_unused_template() {
    let source =
        "[Куплет 1]\nСвет\nПесня\n\n[Припев]\nТрава\n\n[Куплет 2]\nРека\nСнег\n\n[Припев]\nТрава";
    let input = "День\nМоре\n\n[Припев]\nВода\n\nЗима\nДом\n\n[Припев]\nВода";
    let tail = formatter::tag_template(source)
        .strip_prefix("[Куплет 1]")
        .unwrap()
        .replace("[Куплет 2]", "[Куплет 1]");
    let expected =
        "[Куплет 1]\nДень\nМоре\n\n[Припев]\nВода\n\n[Куплет 2]\nЗима\nДом\n\n[Припев]\nВода";
    for broken in [
        format!("[Куплет 1]{input}{tail}"),
        format!("{input}[Куплет 1]{tail}"),
    ] {
        let mut panel = cover_fixture(source, &broken);
        panel.click("Расставить теги");
        assert_eq!(panel.app.cover_texts(), (source, expected));
        panel.click("Расставить теги");
        panel.app.undo();
        assert_eq!(panel.app.cover_texts(), (source, broken.as_str()));
    }
}

#[test]
fn cover_paste_at_compact_tag_roundtrips_with_unfinished_repeat() {
    let source = "[Куплет1]\nЗима\nЛуна\n\n[Припев]\nНа небе свет\n\n[Куплет2]\nВода\nСады\n\n[Припев]\nНа небе свет";
    let template = formatter::tag_template(source);
    let expected =
        "[Куплет1]\nВесна\nЗаря\n\n[Припев]\nМосты\nОгни\n\n[Куплет2]\nЛеса\nПоля\n\n[Припев]\n";
    let mut panel = cover_fixture(source, &template);
    focus_cover_line(&mut panel, false, "\n\n\n\n[Припев]");
    panel.frame(vec![Event::Paste(
        "Весна\nЗаря\n\nПрипев:\nМосты\nОгни\n\nЛеса\nПоля".into(),
    )]);
    assert_eq!(panel.app.cover_texts(), (source, expected));
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("Черновик.cover");
    assert!(panel.app.save_to(file.clone()));
    assert_eq!(
        storage::read_text(&file.with_extension("txt")).unwrap(),
        source
    );
    assert_eq!(storage::read_text(&file).unwrap(), expected);
    let mut fresh = Panel::new(1.);
    fresh
        .app
        .request_action(PendingAction::Open(file), &fresh.ctx);
    fresh.app.wait_for_metadata().unwrap();
    assert_eq!(fresh.app.cover_texts(), (source, expected));
}

#[test]
fn cover_right_paste_replaces_selection_without_touching_other_lyrics() {
    let mut panel = Panel::new(1.);
    let source = "[Куплет]\nСвет\n\n[Припев]\nРека";
    panel.app.replace_document("Черновик".into(), None);
    panel.app.right_chosen = true;
    panel.app.secondary_text = source.into();
    panel.app.switch_tab(EditorTab::Cover);
    panel.frame(vec![]);
    let id = panel.app.poem_editor_id.unwrap();
    let select = |start, end| {
        let mut state = egui::TextEdit::load_state(&panel.ctx, id).unwrap();
        state
            .cursor
            .set_char_range(Some(egui::text::CCursorRange::two(
                egui::text::CCursor::new(start),
                egui::text::CCursor::new(end),
            )));
        state.store(&panel.ctx, id);
        panel.ctx.memory_mut(|m| m.request_focus(id));
    };
    select(0, 8);
    panel.frame(vec![Event::Paste("День\nЛуна".into())]);
    assert_eq!(panel.app.text, "[Куплет 1]\nДень\n\n[Припев]\nЛуна");
    focus_poem_cursor(&panel.ctx, id, 11);
    panel.frame(vec![Event::Paste("Наш ".into())]);
    assert_eq!(panel.app.text, "[Куплет 1]\nНаш День\n\n[Припев]\nЛуна");
    assert_eq!(panel.app.secondary_text, source);
}

#[test]
fn cover_right_paste_fills_empty_rows_between_existing_lyrics() {
    let mut panel = Panel::new(1.);
    let prefix = "[Куплет]\nСвет\n\n[Припев]\n";
    let suffix = "\n\n[Бридж]\nДом";
    let before = format!("{prefix}\n{suffix}");
    panel.app.replace_document(before.clone(), None);
    panel.app.right_chosen = true;
    panel.app.secondary_text = format!("{prefix}Вода\nЛуна{suffix}");
    panel.app.switch_tab(EditorTab::Cover);
    panel.frame(vec![]);
    focus_poem_cursor(
        &panel.ctx,
        panel.app.poem_editor_id.unwrap(),
        prefix.chars().count(),
    );
    panel.frame(vec![Event::Paste("Заря\nРека".into())]);
    assert_eq!(panel.app.text, format!("{prefix}Заря\nРека{suffix}"));
    panel.app.undo();
    assert_eq!(panel.app.text, before);
}

#[test]
fn cover_left_paste_tags_repeats_and_builds_editable_template() {
    let mut panel = Panel::new(1.);
    panel.app.replace_document(String::new(), None);
    panel.app.switch_tab(EditorTab::Cover);
    panel.frame(vec![]);
    let frame = panel.frame(vec![]);
    panel.click_at(label(&frame, "Оригинал").center() + egui::vec2(0., 45.));
    let raw = "Первый снег\nЛёг на луг\n\nМы идём,\nМы поём!\n\nСнова свет\nВидим дом\n\nмы  идем\nМы поем.";
    panel.frame(vec![Event::Paste(raw.into())]);
    let source = "[Куплет 1]\nПервый снег\nЛёг на луг\n\n[Припев]\nМы идём,\nМы поём!\n\n[Куплет 2]\nСнова свет\nВидим дом\n\n[Припев]\nмы  идем\nМы поем.";
    let template = "[Куплет 1]\n\n\n\n[Припев]\n\n\n\n[Куплет 2]\n\n\n\n[Припев]\n\n";
    assert_eq!(panel.app.cover_texts(), (source, template));
    panel.app.undo();
    assert_eq!(panel.app.cover_texts(), ("", ""));
    panel.app.redo();
    assert_eq!(panel.app.cover_texts(), (source, template));
    panel.click("Копировать вправо");
    assert_eq!(panel.app.cover_texts(), (source, source));
}

#[test]
fn cover_left_paste_keeps_unequal_choruses_and_headings_in_natural_flow() {
    let mut panel = Panel::new(1.);
    panel.size = egui::vec2(1500., 1030.);
    let draft = "[Куплет 1]\nДом\n\n[Припев]\nВода\nЛуна\nЗима\nГора\nТрава\nВесна\nРека\nЗвезда\n[Куплет 2]\nЗаря";
    panel.app.replace_document(draft.into(), None);
    panel.app.switch_tab(EditorTab::Cover);
    panel.frame(vec![]);
    panel.click("Переместить вправо");
    let frame = panel.frame(vec![]);
    panel.click_at(label(&frame, "Оригинал").center() + egui::vec2(0., 45.));
    panel.frame(vec![Event::Paste(
        "1-й куплет:\nСвет\nПрипев:\nВетер\nМоре\nПесня\nСолнце\nКуплет 2:\nТуман".into(),
    )]);
    let source = "[Куплет 1]\nСвет\n[Припев]\nВетер\nМоре\nПесня\nСолнце\n[Куплет 2]\nТуман";
    assert_eq!(panel.app.cover_texts(), (source, draft));
    let frame = panel.frame(vec![]);
    let row_y = |text: &str, row: usize| {
        frame
            .shapes
            .iter()
            .find_map(|shape| match &shape.shape {
                egui::Shape::Text(t) if t.galley.text() == text => {
                    Some(t.pos.y + t.galley.rows[row].rect.center().y)
                }
                _ => None,
            })
            .unwrap()
    };
    // A real blank line and four additional lyrics stay on the draft side.
    // Neither heading is pushed down to meet its counterpart.
    assert!(row_y(source, 2) < row_y(draft, 3) - 20.);
    assert!(row_y(source, 7) < row_y(draft, 12) - 120.);
    for text in [source, draft] {
        let step = row_y(text, 1) - row_y(text, 0);
        for i in 1..text.lines().count() {
            assert!((row_y(text, i) - row_y(text, i - 1) - step).abs() < 1.);
        }
    }
    label(&frame, "Совпало 6/10");
    let normalized = draft.replace("Дом\n\n", "Дом\n");
    assert_eq!(formatter::cover_paste(source, draft), normalized);
    let untagged = "Дом\n\nВода\nЛуна\nЗима\nГора\nТрава\nВесна\nРека\nЗвезда\n\nЗаря";
    assert_eq!(formatter::cover_paste(source, untagged), normalized);
    assert_eq!(formatter::format_cover(source, draft).1, normalized);
}

#[test]
fn cover_template_keeps_original_primary_until_first_word() {
    let mut panel = Panel::new(1.);
    let dir = tempfile::tempdir().unwrap();
    let txt = dir.path().join("Песня.txt");
    let data = "[Куплет 1]\nДом\n\n[Припев]\nЛуна";
    let template = "[Куплет 1]\n\n\n[Припев]\n";
    std::fs::write(&txt, data).unwrap();
    panel.app.finish_open(txt.clone(), data.into(), None);
    panel.frame(vec![]);
    panel.click("Кавер");
    panel.click("Расставить теги");
    assert_eq!(panel.app.cover_texts(), (data, template));
    assert!(!panel.app.right_chosen);
    for tab in ["Соло", "Ударения", "Размер", "Кавер"] {
        panel.click(tab);
        assert_eq!(panel.app.text, data);
        assert_eq!(panel.app.snapshot().text, data);
    }
    let project = dir.path().join("Песня.cover");
    assert!(panel.app.save_to(project.clone()));
    let mut reopened = Panel::new(1.);
    reopened
        .app
        .request_action(PendingAction::Open(project.clone()), &reopened.ctx);
    reopened.app.wait_for_metadata().unwrap();
    assert_eq!(reopened.app.cover_texts(), (data, template));
    assert_eq!(reopened.app.text, data);
    assert!(!reopened.app.is_dirty());
    reopened.frame(vec![]);
    let id = cover::draft_id(&reopened.app.document_id);
    focus_poem_cursor(&reopened.ctx, id, "[Куплет 1]\n".chars().count());
    reopened.frame(vec![Event::Text(" ".into())]);
    assert!(!reopened.app.right_chosen);
    reopened.frame(vec![Event::Text("Свет".into())]);
    let draft = "[Куплет 1]\n Свет\n\n[Припев]\n";
    assert_eq!(reopened.app.cover_texts(), (data, draft));
    assert_eq!(reopened.app.snapshot().text, draft);
    assert!(reopened.app.status.contains("Кавер стал основным текстом"));
    label(&reopened.frame(vec![]), "Ваш кавер");
    reopened.app.undo();
    assert_eq!(reopened.app.text, data);
    assert!(!reopened.app.right_chosen);
    reopened.app.redo();
    reopened.click("Соло");
    assert_eq!(reopened.app.text, draft);
    label(&reopened.frame(vec![]), "Ваш кавер");
    assert!(reopened.app.save(false));
    assert_eq!(storage::read_text(&txt).unwrap(), data);
    assert_eq!(std::fs::read(&project).unwrap(), draft.as_bytes());
    assert!(!reopened.app.original_is_primary());
}

#[test]
fn cover_tag_only_paste_does_not_promote_or_replace_the_original() {
    let mut panel = Panel::new(1.);
    panel.app.replace_document("Старый текст".into(), None);
    panel.app.switch_tab(EditorTab::Cover);
    panel.frame(vec![]);
    let frame = panel.frame(vec![]);
    panel.click_at(label(&frame, "Ваш кавер").center() + egui::vec2(0., 45.));
    panel.frame(vec![Event::Paste("[Припев]\n\n[Бридж]".into())]);
    assert!(!panel.app.right_chosen);
    assert_eq!(panel.app.text, "Старый текст");
    panel.click("Соло");
    assert_eq!(panel.app.text, "Старый текст");
    assert!(!formatter::has_lyrics(
        "\n Припев:\n## Куплет 2\n[Пауза]\n**Бридж**\n—"
    ));
}

#[test]
fn cover_save_adds_sibling_only_after_first_lyric() {
    let mut panel = Panel::new(1.);
    let dir = tempfile::tempdir().unwrap();
    let txt = dir.path().join("Песня.первая.txt");
    let project = txt.with_extension("cover");
    let source = "[Куплет]\nСвет\n\n[Припев]\nЛуна";
    panel.app.replace_document(source.into(), None);
    panel.app.switch_tab(EditorTab::Cover);
    panel.app.format_document();
    assert!(!panel.app.saving_cover());
    let source = "[Куплет 1]\nСвет\n\n[Припев]\nЛуна";
    assert!(panel.app.save_to(txt.clone()));
    assert_eq!(storage::read_text(&txt).unwrap(), source);
    assert!(!project.exists());
    assert!(!panel.app.is_dirty());
    let draft = "[Куплет]\nДом\n\n[Припев]\nВода";
    panel.app.apply_columns(source.into(), draft.into(), true);
    assert!(panel.app.save(false));
    assert_eq!(panel.app.file_path.as_ref(), Some(&project));
    assert!(!txt.with_extension("txt.bak").exists());
    assert!(!panel.app.is_dirty());
    assert_eq!(std::fs::read(&project).unwrap(), draft.as_bytes());
    assert_eq!(std::fs::read(&txt).unwrap(), source.as_bytes());
    panel.app.secondary_text.push('!');
    assert!(panel.app.save(false));
    assert_eq!(storage::read_text(&txt).unwrap(), format!("{source}!"));
    assert_eq!(
        storage::read_text(&txt.with_extension("txt.bak")).unwrap(),
        source
    );
    let other = dir.path().join("Копия.cover");
    assert!(panel.app.save_to(other.clone()));
    assert_eq!(
        storage::read_text(&other.with_extension("txt")).unwrap(),
        format!("{source}!")
    );
    assert!(other.exists());
}

#[test]
fn cover_save_does_not_overwrite_unrelated_siblings() {
    let mut panel = Panel::new(1.);
    let dir = tempfile::tempdir().unwrap();
    let txt = dir.path().join("Песня.txt");
    let project = txt.with_extension("cover");
    std::fs::write(&txt, "Оригинал").unwrap();
    panel.app.finish_open(txt.clone(), "Оригинал".into(), None);
    panel.app.switch_tab(EditorTab::Cover);
    panel
        .app
        .apply_columns("Оригинал с правками".into(), "Версия".into(), true);
    std::fs::write(&project, "Другой проект").unwrap();
    assert!(!panel.app.save(false));
    assert_eq!(panel.app.save_conflict.take().unwrap().0, project);
    assert_eq!(storage::read_text(&txt).unwrap(), "Оригинал");
    assert_eq!(storage::read_text(&project).unwrap(), "Другой проект");
    let other = dir.path().join("Другая.txt");
    std::fs::write(&other, "Чужой текст").unwrap();
    assert!(!panel.app.save_to(other.clone()));
    assert_eq!(storage::read_text(&other).unwrap(), "Чужой текст");
    assert!(!other.with_extension("cover").exists());
    assert!(panel.app.is_dirty());
    let solo = dir.path().join("Только кавер.cover");
    panel
        .app
        .apply_columns(String::new(), "Версия".into(), true);
    assert!(panel.app.save_to(solo.clone()));
    assert!(!solo.with_extension("txt").exists());
}

#[test]
fn txt_loads_sibling_only_on_entering_cover_and_keeps_edits() {
    let dir = tempfile::tempdir().unwrap();
    let txt = dir.path().join("Новая.песня.txt");
    let project = txt.with_extension("cover");
    let source = "[Куплет]\nДом";
    let draft = "[Куплет]\nСвет";
    let mut writer = Panel::new(1.);
    writer.app.apply_columns(source.into(), draft.into(), true);
    assert!(writer.app.save_to(project.clone()));
    let mut panel = Panel::new(1.);
    panel
        .app
        .finish_open(txt.clone(), storage::read_text(&txt).unwrap(), None);
    let tabs = panel.app.tabs.active_count();
    panel.frame(vec![]);
    assert!(panel.app.editor_tab == EditorTab::Solo);
    assert_eq!(panel.app.cover_texts(), (source, ""));
    assert_eq!(panel.app.file_path.as_ref(), Some(&txt));
    panel.click("Кавер");
    let frame = panel.frame(vec![]);
    assert!(label(&frame, source).right() < count_header(&frame).left());
    assert!(label(&frame, draft).left() > count_header(&frame).right());
    assert_eq!(panel.app.file_path.as_ref(), Some(&project));
    assert_eq!(panel.app.tabs.active_count(), tabs);
    assert!(!panel.app.is_dirty());
    focus_poem_cursor(
        &panel.ctx,
        panel.app.poem_editor_id.unwrap(),
        draft.chars().count(),
    );
    panel.frame(vec![Event::Text("!".into())]);
    panel.click("Соло");
    panel.click("Кавер");
    assert_eq!(panel.app.cover_texts(), (source, "[Куплет]\nСвет!"));
    assert!(panel.app.save(false));
    assert_eq!(storage::read_text(&txt).unwrap(), source);
    assert_eq!(storage::read_text(&project).unwrap(), "[Куплет]\nСвет!");
}

#[test]
fn txt_cover_lookup_preserves_live_original_and_reuses_open_project() {
    let dir = tempfile::tempdir().unwrap();
    let txt = dir.path().join("Оригинал.txt");
    let project = txt.with_extension("cover");
    let mut panel = Panel::new(1.);
    panel.app.finish_open(txt.clone(), "Оригинал".into(), None);
    panel.app.switch_tab(EditorTab::Cover);
    assert_eq!(panel.app.cover_texts(), ("Оригинал", ""));
    panel.app.switch_tab(EditorTab::Solo);
    std::fs::write(&project, r#"{"version":1,"left":"#).unwrap();
    panel.app.switch_tab(EditorTab::Cover);
    assert!(panel.app.status_is_error);
    assert_eq!(panel.app.file_path.as_ref(), Some(&txt));
    assert_eq!(panel.app.cover_texts(), ("Оригинал", ""));
    panel.app.switch_tab(EditorTab::Solo);
    panel.app.text.push('!');
    panel.app.after_document_change("Правка");
    std::fs::write(
        &project,
        r#"{"version":1,"left":"Оригинал","right":"Перевод","primary_left":false,"title":null}"#,
    )
    .unwrap();
    panel.press(egui::Key::PageUp, egui::Modifiers::COMMAND);
    panel.app.wait_for_metadata().unwrap();
    assert_eq!(panel.app.cover_texts(), ("Оригинал!", "Перевод"));
    assert!(panel.app.is_dirty());
    panel.app.text.push('?');
    panel.app.after_document_change("Правка");
    panel.app.finish_open(txt, "Оригинал".into(), None);
    let tabs = panel.app.tabs.active_count();
    panel.app.switch_tab(EditorTab::Cover);
    assert_eq!(panel.app.tabs.active_count(), tabs);
    assert_eq!(panel.app.cover_texts(), ("Оригинал!", "Перевод?"));
}

#[test]
fn cover_legacy_file_migrates_on_save_only_and_preserves_the_old_backup() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("Старый.cover");
    let txt = path.with_extension("txt");
    let json = r#"{"version":1,"left":"[Куплет]\nЗвезда","right":"[Куплет]\nВода\nЛуна\n","primary_left":false,"title":"Заголовок"}"#;
    std::fs::write(&path, json).unwrap();
    let mut panel = Panel::new(1.);
    panel
        .app
        .request_action(PendingAction::Open(path.clone()), &panel.ctx);
    panel.app.wait_for_metadata().unwrap();
    let (source, draft) = ("[Куплет]\nЗвезда", "[Куплет]\nВода\nЛуна\n");
    assert_eq!(panel.app.cover_texts(), (source, draft));
    assert_eq!(panel.app.document_title.as_deref(), Some("Заголовок"));
    assert!(!panel.app.is_dirty());
    assert!(!txt.exists());
    assert_eq!(storage::read_text(&path).unwrap(), json);
    assert!(panel.app.save(false));
    assert_eq!(storage::read_text(&path).unwrap(), draft);
    assert_eq!(storage::read_text(&txt).unwrap(), source);
    assert_eq!(
        storage::read_text(&path.with_extension("cover.bak")).unwrap(),
        json
    );
    assert!(!panel.app.is_dirty());
}

#[test]
fn cover_does_not_adopt_an_external_txt_edit_as_its_saved_baseline() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("Пара.cover");
    let txt = path.with_extension("txt");
    for scenario in ["parked", "restart", "from_txt"] {
        std::fs::write(&path, "Кавер").unwrap();
        std::fs::write(&txt, "Исходный текст").unwrap();
        let mut panel = Panel::new(1.);
        if scenario != "from_txt" {
            panel
                .app
                .request_action(PendingAction::Open(path.clone()), &panel.ctx);
            panel.app.wait_for_metadata().unwrap();
            if scenario == "parked" {
                panel.app.request_action(PendingAction::New, &panel.ctx);
            }
        } else {
            panel
                .app
                .finish_open(txt.clone(), "Исходный текст".into(), None);
        }
        std::fs::write(&txt, "Правка в другом редакторе").unwrap();
        if scenario == "parked" {
            panel.app.activate_tab(1);
        } else if scenario == "restart" {
            let old = panel.app.saved_cover.take().unwrap();
            panel.app.refresh_cover_baseline(Some(&old.left));
        } else {
            panel.app.switch_tab(EditorTab::Cover);
            panel.app.wait_for_metadata().unwrap();
        }
        assert_eq!(panel.app.cover_texts(), ("Исходный текст", "Кавер"));
        panel.app.text.push('!');
        assert!(!panel.app.save(false));
        assert_eq!(storage::read_text(&path).unwrap(), "Кавер");
        assert_eq!(
            storage::read_text(&txt).unwrap(),
            "Правка в другом редакторе"
        );
    }
}

#[test]
fn cover_reordering_preserves_roles_for_paste_analysis_and_both_files() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("Песня.cover");
    let mut panel = Panel::new(1.);
    panel.size.x = 1400.;
    let original = "[Куплет]\nСвет\n[Припев]\nВода";
    let draft = "[Куплет 1]\nЛуна\n[Припев]\nДом";
    panel.app.replace_document(original.into(), None);
    panel.app.switch_tab(EditorTab::Cover);
    panel.frame(vec![]);
    panel.click("Поменять местами");
    let frame = panel.frame(vec![]);
    let mid = count_header(&frame);
    assert!(label(&frame, original).left() > mid.right());
    panel.click_at(label(&frame, "Ваш кавер").center() + egui::vec2(0., 45.));
    panel.frame(vec![Event::Paste("Луна\nДом".into())]);
    let frame = panel.frame(vec![]);
    assert_eq!(panel.app.cover_texts(), (original, draft));
    assert!(label(&frame, draft).right() < mid.left());
    assert!(label(&frame, original).left() > mid.right());
    assert!(label(&frame, "2 / 1").center().y < label(&frame, "1 / 2").center().y);
    for mode in ["Соло", "Ударения", "Размер", "Кавер"] {
        panel.click(mode);
        assert_eq!(panel.app.text, draft);
        assert_eq!(panel.app.snapshot().text, draft);
    }
    assert!(panel.app.save_to(path.clone()));
    assert_eq!(
        storage::read_text(&path.with_extension("txt")).unwrap(),
        original
    );
    assert_eq!(std::fs::read(&path).unwrap(), draft.as_bytes());
    panel.click("Поменять местами");
    assert!(!panel.app.is_dirty());
    let frame = panel.frame(vec![]);
    assert!(label(&frame, draft).left() > mid.right());
    assert!(label(&frame, original).right() < mid.left());
}

#[test]
fn lyrics_import_preserves_draft_and_undo() {
    let mut panel = Panel::new(1.);
    panel.app.editor_tab = EditorTab::Cover;
    panel
        .app
        .apply_columns("Исходник".into(), "Мой кавер".into(), true);
    panel.click("Найти песню");
    panel.frame(vec![Event::Text("Кино".into())]);
    panel.app.lyrics.as_mut().unwrap().results_fixture();
    let frame = panel.click("1");
    let preview = label(&frame, "[Куплет 1]\nСиний фонарь\nНа снегу");
    assert!(preview.left() > label(&frame, "3:40").right());
    label(&frame, "Одинаковый текст · 2 записей");
    assert_eq!(visible(&frame).filter(|(s, _)| *s == "3:40").count(), 1);
    let expanded = panel.click("Версии · 2");
    assert_eq!(visible(&expanded).filter(|(s, _)| *s == "3:40").count(), 2);
    let second = panel.click("1.2");
    label(&second, "Другая версия");
    assert!(!visible(&second).any(|(s, _)| s.contains("Синий фонарь")));
    assert_eq!(panel.app.cover_texts(), ("Исходник", "Мой кавер"));
    panel.click("1.1");
    panel.click("Заменить оригинал");
    let (original, draft) = panel.app.cover_texts();
    assert!(original.contains("Синий фонарь\nНа снегу"));
    assert_eq!(draft, "Мой кавер");
    panel.app.undo();
    assert_eq!(panel.app.cover_texts(), ("Исходник", "Мой кавер"));
    panel.app.apply_columns(String::new(), String::new(), false);
    panel.click("Найти песню");
    panel.app.lyrics.as_mut().unwrap().results_fixture();
    panel.click("1");
    panel.click("Импортировать в оригинал");
    let (original, draft) = panel.app.cover_texts();
    assert!(original.contains("Синий фонарь"));
    assert!(draft.contains("[Куплет 1]"));
    assert!(!formatter::has_lyrics(draft));
}

#[test]
fn lyrics_results_align_at_wide_and_compact_widths() {
    let mut panel = Panel::new(1.);
    panel.app.editor_tab = EditorTab::Cover;
    panel.click("Найти песню");
    panel.app.lyrics.as_mut().unwrap().results_fixture();
    panel.click("Версии · 2");
    for width in [1500., 1300., 820., 490.] {
        panel.size.x = width;
        panel.frame(vec![]);
        let frame = panel.frame(vec![]);
        let times: Vec<_> = visible(&frame)
            .filter(|(s, _)| *s == "3:40")
            .map(|(_, r)| r)
            .collect();
        assert_eq!(times.len(), 2);
        assert_eq!(times[0].right(), times[1].right());
        assert!(times[0].right() < width);
        let title = label(&frame, "Белый теплоход");
        if width >= 1300. {
            let artist = label(&frame, "Синяя птица");
            let album = label(&frame, "Попурри");
            assert!(title.right() < artist.left() && artist.right() < album.left());
            assert!(album.right() < times[0].left());
            assert!((album.left() - label(&frame, "Альбом").left()).abs() < 1.);
        } else {
            let detail = label(&frame, "Синяя птица  ·  Попурри");
            assert!(detail.top() >= title.bottom());
            assert!(detail.right() < times[0].left());
        }
        let long = frame
            .shapes
            .iter()
            .find_map(|shape| match &shape.shape {
                egui::Shape::Text(t) if t.galley.text().contains("Очень длинный") => {
                    Some(t)
                }
                _ => None,
            })
            .unwrap();
        assert!(long.galley.elided);
        assert!(long.pos.x + long.galley.size().x < times[1].left());
    }
}

#[test]
fn lyrics_selection_keeps_scroll_and_discards_late_reply() {
    let mut panel = Panel::new(1.);
    panel.app.editor_tab = EditorTab::Cover;
    panel.click("Найти песню");
    let late = panel.app.lyrics.as_mut().unwrap().delayed_fixture();
    let frame = panel.frame(vec![]);
    label(&frame, "Загрузка…");
    panel.frame(vec![Event::Text("Новый запрос".into())]);
    late();
    panel.app.lyrics.as_mut().unwrap().long_fixture();
    let pos = label(&panel.frame(vec![]), "Песня 0").center();
    panel.frame(vec![
        Event::PointerMoved(pos),
        Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: egui::vec2(0., -2200.),
            modifiers: egui::Modifiers::NONE,
        },
    ]);
    for _ in 0..20 {
        panel.frame(vec![]);
    }
    let before = label(&panel.frame(vec![]), "Песня 21");
    let after = panel.click_at(before.center());
    label(&after, "Другая версия");
    let positions: Vec<_> = visible(&after)
        .filter(|(t, _)| *t == "Песня 21")
        .map(|(_, rect)| rect)
        .collect();

    assert!(positions.contains(&before), "{before:?} -> {positions:?}");
    panel.press(egui::Key::Escape, egui::Modifiers::NONE);
    assert!(panel.app.lyrics.is_none());
}

#[test]
fn lyrics_import_focus_exists_in_each_accesskit_frame() {
    for row in ["1", "1.2"] {
        let mut panel = Panel::new(1.);
        panel.ctx.enable_accesskit();
        panel.size = egui::vec2(1500., 1004.);
        panel.app.replace_document(String::new(), None);
        panel.app.editor_tab = EditorTab::Cover;
        panel.click("Найти песню");
        panel.app.lyrics.as_mut().unwrap().results_fixture();
        if row == "1.2" {
            panel.click("Версии · 2");
        }
        let preview = panel.click(row);
        let pos = label(&preview, "Импортировать в оригинал").center();
        // Inspect the release frame itself. Panel::click skips to the next screen.
        for pressed in [true, false] {
            let frame = panel.frame(vec![
                Event::PointerMoved(pos),
                Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: egui::Modifiers::NONE,
                },
            ]);
            let update = frame.platform_output.accesskit_update.unwrap();
            assert!(update.nodes.iter().any(|(id, _)| *id == update.focus));
        }
        assert!(panel.app.lyrics.is_none());
        let editor = panel.frame(vec![Event::PointerGone]);
        let update = editor.platform_output.accesskit_update.unwrap();
        assert!(update.nodes.iter().any(|(id, _)| *id == update.focus));
        let draft = cover::draft_id(&panel.app.document_id);
        assert!(panel.ctx.memory(|m| m.has_focus(draft)));
        let original = panel.app.cover_texts().0.to_owned();
        assert!(!original.is_empty());
        panel.frame(vec![Event::Text("Мой текст".into())]);
        assert_eq!(panel.app.cover_texts().0, original);
        assert!(panel.app.cover_texts().1.contains("Мой текст"));
    }
}

#[test]
fn lyrics_collapsing_preserves_selected_version_for_import() {
    let mut panel = Panel::new(1.);
    panel.app.replace_document(String::new(), None);
    panel.app.editor_tab = EditorTab::Cover;
    panel.click("Найти песню");
    panel.app.lyrics.as_mut().unwrap().results_fixture();
    panel.click("Версии · 2");
    panel.click("1.2");
    let frame = panel.click("Свернуть");
    label(&frame, "Другая версия");
    assert_eq!(visible(&frame).filter(|(s, _)| *s == "3:40").count(), 1);
    panel.click("Импортировать в оригинал");
    assert_eq!(panel.app.cover_texts().0, "Другая версия");
}
