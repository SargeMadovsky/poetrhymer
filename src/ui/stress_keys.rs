use super::{core, egui, meter_grid, stress, EditorTab, PoetApp};

pub(super) struct GridOrigin {
    cell: egui::Id,
    pub(super) vowel: usize,
}

impl PoetApp {
    // Handle Ctrl+Enter before either TextEdit or a focused grid button can consume Enter.
    pub(super) fn stress_shortcuts(&mut self, ctx: &egui::Context) {
        use egui::{Key, Modifiers};
        if self.blocked() || ctx.memory(|m| m.any_popup_open()) {
            return;
        }
        if self.stress_selected.is_some() {
            if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
                self.close_stress_popup(ctx);
            }
            return;
        }
        if self.stress_origin.is_some()
            && ctx.input(|i| {
                i.pointer.any_pressed()
                    || i.events.iter().any(|event| {
                        matches!(
                            event,
                            egui::Event::Key { pressed: true, .. } | egui::Event::Text(_)
                        )
                    })
            })
        {
            self.stress_origin = None;
        }
        if !ctx.input(|i| i.key_pressed(Key::Enter)) || self.auxiliary_focused(ctx) {
            return;
        }
        let focused = ctx.memory(|m| m.focused());
        let grid = if self.tools.meter && self.meter_analysis.is_some() {
            meter_grid::focused_cell(ctx)
        } else {
            None
        };
        if self.editor_tab == EditorTab::Cover && focused == Some(self.secondary_editor_id()) {
            self.secondary_active = true;
        } else if focused.is_some() && focused == self.poem_editor_id {
            self.secondary_active = false;
        }
        if focused.is_some() && focused != self.active_editor_id() && grid.is_none() {
            return;
        }
        if !ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::Enter)) {
            return;
        }
        if let Some(hit) = grid {
            self.secondary_active = hit.secondary;
            self.meter_line = Some(hit.line);
            self.open_stress_at_byte(ctx, hit.byte, focused);
        } else {
            self.open_stress_at_cursor(ctx);
        }
    }

    pub(super) fn open_stress_at_byte(
        &mut self,
        ctx: &egui::Context,
        byte: usize,
        cell: Option<egui::Id>,
    ) {
        let Some(span) = stress::word_at(self.active_text(), byte) else {
            return;
        };
        if !self.active_text().is_char_boundary(byte)
            || !stress::needs_mark(&self.active_text()[span.clone()])
        {
            return;
        }
        self.stress_origin = cell.map(|cell| GridOrigin {
            cell,
            vowel: core::syllables(&self.active_text()[span.start..byte]),
        });
        self.stress_selected = Some(span.start);
        self.stress_popup_pos = cell
            .and_then(|id| ctx.read_response(id).map(|r| r.rect.center_top()))
            .or_else(|| {
                self.active_editor_id()
                    .and_then(|id| ctx.data(|d| d.get_temp::<egui::Pos2>(id.with("stress_anchor"))))
            })
            .unwrap_or_else(|| ctx.screen_rect().center());
        self.stress_focus = true;
    }

    // A confirmed mark invalidates the grid until the background analysis finishes.
    // Only return to the originating cell if the user hasn't moved elsewhere.
    pub(super) fn restore_meter_focus(&mut self, ctx: &egui::Context) {
        if self.stress_selected.is_some() {
            return;
        }
        let Some(origin) = &self.stress_origin else {
            return;
        };
        if !self.tools.meter || ctx.memory(|m| m.focused()) != self.active_editor_id() {
            self.stress_origin = None;
            return;
        }
        if self.active_meter().is_none() {
            return;
        }
        if ctx.read_response(origin.cell).is_some() {
            ctx.memory_mut(|m| m.request_focus(origin.cell));
            ctx.request_repaint();
        }
        self.stress_origin = None;
    }
}

/// Keep one tab stop for the whole word. Moving the cursor between vowels
/// previews a choice without writing a mark or changing the undo history.
pub(super) fn vowel_focus(
    ui: &egui::Ui,
    response: &mut egui::Response,
    word: &str,
    selected: Option<usize>,
    request_focus: bool,
) -> Option<usize> {
    let count = core::syllables(word);
    if count == 0 {
        return None;
    }
    if request_focus {
        response.request_focus();
    }
    let id = response.id.with(word);
    let mut current = selected.unwrap_or(0).min(count - 1);
    if response.has_focus() {
        // egui installs the arrow-key filter only after one focused pass.
        if response.gained_focus() {
            ui.ctx().request_discard("Focus the vowel selector");
        }
        ui.memory_mut(|memory| {
            memory.set_focus_lock_filter(
                response.id,
                egui::EventFilter {
                    horizontal_arrows: true,
                    ..Default::default()
                },
            );
        });
        if !request_focus && !response.gained_focus() {
            current = ui
                .data(|data| data.get_temp::<usize>(id))
                .unwrap_or(current);
        }
        let next = ui.input_mut(|input| {
            if input.consume_key(egui::Modifiers::NONE, egui::Key::ArrowRight) {
                (current + 1) % count
            } else if input.consume_key(egui::Modifiers::NONE, egui::Key::ArrowLeft) {
                (current + count - 1) % count
            } else {
                current
            }
        });
        if next != current {
            current = next;
            response.mark_changed();
        }
        ui.data_mut(|data| data.insert_temp(id, current));
    }
    response.widget_info(|| {
        egui::WidgetInfo::labeled(
            egui::WidgetType::Button,
            ui.is_enabled(),
            format!(
                "{}. Ударение на слог {} из {count}",
                stress::accented(word, current),
                current + 1,
            ),
        )
    });
    ui.ctx().accesskit_node_builder(response.id, |node| {
        node.set_description("Стрелки влево и вправо для выбора гласной, Enter для применения.");
        node.set_live(egui::accesskit::Live::Polite);
    });
    Some(current)
}

#[cfg(test)]
mod tests {
    use super::super::PoetApp;
    use super::*;
    use egui::Key;

    fn meter_frame(
        app: &mut PoetApp,
        ctx: &egui::Context,
        key: Option<(Key, egui::Modifiers)>,
    ) -> egui::FullOutput {
        let input = egui::RawInput {
            events: key
                .into_iter()
                .map(|(key, modifiers)| egui::Event::Key {
                    key,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers,
                })
                .collect(),
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(980., 760.),
            )),
            ..Default::default()
        };
        ctx.run(input, |ctx| {
            app.workspace(ctx);
            app.stress_window(ctx);
        })
    }

    fn analyze_meter(app: &mut PoetApp) {
        let marks = stress::analyze(&app.text, &app.stress_marks, None);
        app.meter_analysis = Some(crate::meter::analyze(&app.text, &marks).into());
        app.stress_analysis = Some(marks.into());
        app.stress_due = None;
    }

    #[test]
    fn resizing_workspace_keeps_one_readable_caption_for_the_current_line() {
        let ctx = egui::Context::default();
        let mut app = PoetApp::new(&ctx, None);
        app.replace_document("Луна́ луна́ луна́ луна́ луна́ луна́".into(), None);
        app.tools.meter = true;
        app.panels.pin_outline = true;
        app.panels.pin_rhymes = true;
        app.meter_line = Some(0);
        app.meter_overrides = vec![crate::meter::Override {
            scope: crate::meter::Scope::Section,
            start: 0,
            guard: None,
            choice: crate::meter::Choice::Regular(crate::meter::Meter::Iamb),
            feet: Some(6),
        }];
        analyze_meter(&mut app);
        for width in (980..=1440).step_by(7) {
            let output = ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(width as f32, 760.),
                    )),
                    ..Default::default()
                },
                |ctx| app.workspace(ctx),
            );
            let count = output
                .shapes
                .iter()
                .filter(|shape| match &shape.shape {
                    egui::Shape::Text(t) if t.galley.text().ends_with("Ямб · 6") => shape
                        .clip_rect
                        .contains_rect(egui::Rect::from_min_size(t.pos, t.galley.size())),
                    _ => false,
                })
                .count();
            assert_eq!(count, 1, "window width {width}");
        }
    }

    #[test]
    fn meter_cell_shortcut_previews_its_vowel_and_restores_grid_focus() {
        use crate::storage::MeterView;
        use egui::Modifiers;
        for view in [MeterView::Scheme, MeterView::Syllables, MeterView::Columns] {
            let ctx = egui::Context::default();
            let mut app = PoetApp::new(&ctx, None);
            ctx.enable_accesskit();
            let poem = "[Куплет]\nШумозвон тихонько дышит.";
            app.replace_document(poem.into(), None);
            app.tools.meter = true;
            app.tools.view = view;
            analyze_meter(&mut app);
            meter_frame(&mut app, &ctx, None);
            let cell = meter_grid::cell_id(&ctx, 1, 1);
            ctx.memory_mut(|m| m.request_focus(cell));
            for confirm in [false, true] {
                meter_frame(&mut app, &ctx, None);
                let open = meter_frame(&mut app, &ctx, Some((Key::Enter, Modifiers::COMMAND)));
                assert_eq!(app.stress_selected, poem.find("Шумозвон"));
                let tree = open.platform_output.accesskit_update.unwrap();
                let focused = tree.nodes.iter().find(|(id, _)| *id == tree.focus).unwrap();
                assert!(focused.1.label().unwrap().contains("слог 2 из 3"));
                assert!(app.stress_marks.is_empty());
                meter_frame(&mut app, &ctx, Some((Key::ArrowRight, Modifiers::NONE)));
                if confirm {
                    meter_frame(&mut app, &ctx, Some((Key::Enter, Modifiers::NONE)));
                    assert_eq!(app.stress_marks.len(), 1);
                    assert_eq!(app.stress_marks[0].vowel, Some(2));
                    assert!(app.meter_analysis.is_none());
                    meter_frame(&mut app, &ctx, None);
                    analyze_meter(&mut app);
                    meter_frame(&mut app, &ctx, None);
                } else {
                    meter_frame(&mut app, &ctx, Some((Key::Escape, Modifiers::NONE)));
                    assert!(app.stress_marks.is_empty());
                }
                assert_eq!(app.text, poem);
                assert!(app.stress_selected.is_none());
                assert_eq!(
                    ctx.memory(|m| m.focused()),
                    Some(cell),
                    "view {view:?}, confirm {confirm}"
                );
            }
            app.undo();
            assert!(app.stress_marks.is_empty());
        }
    }

    #[test]
    fn meter_cursor_shortcut_preserves_the_caret_and_ignores_other_inputs() {
        use egui::Modifiers;
        let ctx = egui::Context::default();
        let mut app = PoetApp::new(&ctx, None);
        let poem = "Здесь шумозвон.";
        app.replace_document(poem.into(), None);
        app.tools.meter = true;
        analyze_meter(&mut app);
        app.requested_cursor = Some(8);
        meter_frame(&mut app, &ctx, None);
        let editor = app.poem_editor_id.unwrap();
        let shortcut = Some((Key::Enter, Modifiers::COMMAND));
        meter_frame(&mut app, &ctx, shortcut);
        assert_eq!(app.stress_selected, poem.find("шумозвон"));
        meter_frame(&mut app, &ctx, Some((Key::Escape, Modifiers::NONE)));
        assert_eq!(ctx.memory(|m| m.focused()), Some(editor));
        let cursor = egui::TextEdit::load_state(&ctx, editor)
            .unwrap()
            .cursor
            .char_range()
            .unwrap();
        assert_eq!(cursor.primary.index, 8);
        for field in ["document_find_query", "dictionary_path", "rhyme_anchor"] {
            app.find.open = field == "document_find_query";
            ctx.memory_mut(|m| m.request_focus(field.into()));
            meter_frame(&mut app, &ctx, shortcut);
            assert!(app.stress_selected.is_none(), "{field}");
        }
        assert_eq!(app.text, poem);
    }

    fn frame(
        app: &mut PoetApp,
        ctx: &egui::Context,
        key: Option<Key>,
        open: bool,
    ) -> egui::FullOutput {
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
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(980., 760.),
            )),
            ..Default::default()
        };
        ctx.run(input, |ctx| {
            app.editor(ctx, false);
            if open && app.stress_selected.is_none() {
                app.open_stress_at_cursor(ctx);
            }
            app.stress_window(ctx);
        })
    }

    #[test]
    fn keyboard_stress_for_unknown_word_previews_cancels_and_applies() {
        let ctx = egui::Context::default();
        let mut app = PoetApp::new(&ctx, None);
        ctx.enable_accesskit();
        let word = "шумозвон";
        app.replace_document(word.to_owned(), None);
        app.tools.stress = true;
        app.requested_cursor = Some(2);
        let analysis = stress::analyze(word, &[], None);
        assert_eq!(analysis.tokens[0].source, stress::Source::Unknown);
        assert!(analysis.tokens[0].choices.is_empty());
        app.stress_analysis = Some(analysis.into());

        frame(&mut app, &ctx, None, true);
        let editor = app.poem_editor_id.unwrap();
        assert_eq!(app.stress_selected, Some(0));
        let preview = frame(&mut app, &ctx, Some(Key::ArrowLeft), false);
        let tree = preview.platform_output.accesskit_update.unwrap();
        let (_, node) = tree.nodes.iter().find(|(id, _)| *id == tree.focus).unwrap();
        assert!(node.label().unwrap().contains("слог 3 из 3"));
        frame(&mut app, &ctx, Some(Key::Escape), false);
        assert!(app.stress_marks.is_empty());
        assert!(app.stress_selected.is_none());
        assert!(ctx.memory(|memory| memory.has_focus(editor)));

        frame(&mut app, &ctx, None, true);
        frame(&mut app, &ctx, Some(Key::ArrowRight), false);
        assert!(app.stress_marks.is_empty());
        frame(&mut app, &ctx, Some(Key::Enter), false);
        assert_eq!(app.stress_marks.len(), 1);
        assert_eq!(app.stress_marks[0].vowel, Some(1));
        assert_eq!(app.text, word);
        assert!(app.stress_selected.is_none());
        assert!(ctx.memory(|memory| memory.has_focus(editor)));
    }

    #[test]
    fn tab_moves_from_manual_stress_to_dictionary_options() {
        let ctx = egui::Context::default();
        let mut app = PoetApp::new(&ctx, None);
        app.replace_document("замок".to_owned(), None);
        app.tools.stress = true;
        let mut analysis = stress::analyze(&app.text, &[], None);
        analysis.tokens[0].source = stress::Source::Ambiguous;
        analysis.tokens[0].choices = vec![0, 1];
        app.stress_analysis = Some(analysis.into());
        frame(&mut app, &ctx, None, true);
        frame(&mut app, &ctx, Some(Key::Tab), false);
        frame(&mut app, &ctx, Some(Key::Tab), false);
        frame(&mut app, &ctx, Some(Key::Enter), false);
        assert_eq!(app.stress_marks.len(), 1);
        assert_eq!(app.stress_marks[0].vowel, Some(1));
        assert!(app.stress_selected.is_none());
    }
}
