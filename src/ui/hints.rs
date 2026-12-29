//! Keep editing instructions out of the poem and report only actionable stress marks.
use super::*;

const HELP_TITLE: &str = "Справка по ударениям";
const HELP_TEXT: &str = "Знак вопроса над словом означает, что ударение нужно уточнить. Янтарный штрих показывает словарное ударение, бирюзовый — ваш выбор.\n\nНажмите знак над словом или поставьте курсор в слово и нажмите Ctrl+Enter. Выберите гласную стрелками и нажмите Enter. Esc закрывает окно без изменений.\n\nCtrl+C копирует текст с ударениями, пока подсказки включены.";

fn counts(analysis: &stress::Analysis) -> Option<String> {
    let mut ambiguous = 0;
    let mut unknown = 0;
    for token in &analysis.tokens {
        match token.source {
            stress::Source::Ambiguous if stress::needs_mark(&token.word) => ambiguous += 1,
            stress::Source::Unknown if stress::needs_mark(&token.word) => unknown += 1,
            _ => {}
        }
    }
    Some(match (ambiguous, unknown) {
        (0, 0) => return None,
        (n, 0) => format!("Неоднозначно: {n}"),
        (0, n) => format!("Нет в словаре: {n}"),
        (a, u) => format!("Неоднозначно: {a} · нет в словаре: {u}"),
    })
}

fn help_contents(ui: &mut egui::Ui) {
    // The toolbar popup justifies its controls. Keep the help text left aligned.
    ui.with_layout(egui::Layout::top_down(egui::Align::LEFT), |ui| {
        ui.set_width(300.0);
        ui.strong(HELP_TITLE);
        ui.label(HELP_TEXT);
    });
}

impl PoetApp {
    pub(super) fn stress_summary(&self, ui: &mut egui::Ui) {
        let colors = palette(ui);
        // Keep the text at its previous height during re-analysis. A resolved poem
        // has no summary row, including between successive keystrokes.
        let id = ui.make_persistent_id(("stress_summary_height", &self.document_id));
        if let Some(analysis) = self.active_stress() {
            let height = counts(analysis).map_or(0.0, |text| {
                ui.add(
                    egui::Label::new(RichText::new(text).small().color(colors.accent)).truncate(),
                )
                .rect
                .height()
            });
            ui.data_mut(|data| data.insert_temp(id, height));
        } else if let Some(height) = ui
            .data(|data| data.get_temp::<f32>(id))
            .filter(|h| *h > 0.0)
        {
            ui.add(egui::Spinner::new().size(height));
        }
    }

    pub(super) fn stress_help(&self, ui: &mut egui::Ui) {
        let colors = palette(ui);
        let popup = egui::Id::new("stress_help_popup");
        if !self.tools.stress {
            if ui.memory(|m| m.is_popup_open(popup)) {
                ui.memory_mut(|m| m.close_popup());
            }
            return;
        }
        let (rect, response) = ui.allocate_exact_size(egui::vec2(20.0, 32.0), egui::Sense::click());
        if response.clicked() {
            ui.memory_mut(|m| m.toggle_popup(popup));
        }
        let open = ui.memory(|m| m.is_popup_open(popup));
        response
            .widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, HELP_TITLE));
        ui.ctx().accesskit_node_builder(response.id, |node| {
            node.set_expanded(open);
            node.set_description(HELP_TEXT);
        });
        let active = open || response.hovered() || response.has_focus();
        let color = if active { colors.accent } else { colors.muted };
        let stroke = Stroke::new(if active { 1.8_f32 } else { 1.0_f32 }, color);
        ui.painter().circle_stroke(rect.center(), 8.5, stroke);
        ui.painter().text(
            rect.center(),
            egui::Align2::CENTER_CENTER,
            "?",
            FontId::proportional(14.0),
            color,
        );
        let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
        if open {
            egui::popup_below_widget(
                ui,
                popup,
                &response,
                egui::PopupCloseBehavior::CloseOnClickOutside,
                |ui| {
                    self.stress_summary(ui);
                    help_contents(ui);
                },
            );
            if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                response.request_focus();
            }
        } else {
            response.on_hover_ui(help_contents);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counters_follow_highlighted_words_and_omit_zeros() {
        let summary = |text| counts(&stress::analyze(text, &[], None));
        assert_eq!(summary("[Куплет]\nОн нёс фла́ги"), None);
        assert_eq!(summary("мо́ре́").as_deref(), Some("Неоднозначно: 1"));
        assert_eq!(summary("Фыжобряк").as_deref(), Some("Нет в словаре: 1"));
        assert_eq!(
            summary("мо́ре́ Фыжобряк").as_deref(),
            Some("Неоднозначно: 1 · нет в словаре: 1")
        );
    }

    #[test]
    fn a_resolved_poem_does_not_reserve_a_summary_row() {
        let ctx = egui::Context::default();
        let mut app = PoetApp::new(&ctx, None);
        let mut height = |text: Option<&str>| {
            app.stress_analysis = text.map(|s| Arc::new(stress::analyze(s, &[], None)));
            let mut used = 0.0;
            let _ = ctx.run(egui::RawInput::default(), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    let start = ui.cursor().top();
                    app.stress_summary(ui);
                    used = ui.cursor().top() - start;
                });
            });
            used
        };
        let before = height(Some("Фыжобряк"));
        assert!(before > 0.0);
        assert_eq!(height(None), before);
        assert_eq!(height(Some("Фыжо́бряк")), 0.0);
        assert_eq!(height(None), 0.0);
    }

    #[test]
    fn stress_help_is_keyboard_accessible_and_does_not_leave_stale_instructions() {
        use egui::Key;
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let mut app = PoetApp::new(&ctx, None);
        app.replace_document("Фыжобряк".into(), None);
        app.tools.stress = true;
        assert!(app.status.is_empty());
        let frame = |app: &PoetApp, key: Option<Key>| {
            let input = egui::RawInput {
                events: key
                    .into_iter()
                    .map(|key| egui::Event::Key {
                        key,
                        physical_key: None,
                        pressed: true,
                        repeat: false,
                        modifiers: egui::Modifiers::NONE,
                    })
                    .collect(),
                ..Default::default()
            };
            ctx.run(input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    let previous = ui.button("Предыдущая кнопка");
                    if key.is_none() {
                        previous.request_focus();
                    }
                    app.stress_help(ui);
                });
            })
        };
        frame(&app, None);
        let tree = frame(&app, Some(Key::Tab))
            .platform_output
            .accesskit_update
            .unwrap();
        assert!(tree
            .nodes
            .iter()
            .any(|(id, n)| *id == tree.focus && n.label() == Some(HELP_TITLE)));
        frame(&app, Some(Key::Enter));
        assert!(ctx.memory(|m| m.any_popup_open()));
        frame(&app, Some(Key::Escape));
        assert!(!ctx.memory(|m| m.any_popup_open()));
        frame(&app, Some(Key::Enter));
        assert!(ctx.memory(|m| m.any_popup_open()));
        app.tools.stress = false;
        frame(&app, None);
        assert!(!ctx.memory(|m| m.any_popup_open()));
    }
}
