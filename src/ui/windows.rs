//! Keyboard priority for the floating tools above the document.
use super::*;
use egui::{Key, Modifiers};

pub(super) const HISTORY: &str = "История правок";
pub(super) const DICTIONARY: &str = "Локальный словарь";
pub(super) const FONTS: &str = "Шрифты";
pub(super) const UPDATES: &str = "Обновления Poetrhymer";
pub(super) const STRESS_ID: &str = "word_stress";

impl PoetApp {
    pub(super) fn tool_shortcuts(&mut self, ctx: &egui::Context) {
        if self.blocked() {
            return;
        }
        self.focus_shortcuts(ctx);
        if ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::F)) {
            self.find.show(ctx);
        }
        if !ctx.input(|i| i.key_pressed(Key::Escape)) || ctx.memory(|m| m.any_popup_open()) {
            return;
        }

        // Window::new uses its title as its id. Layers are in back-to-front order.
        // A closed window can still have a layer during its fade-out.
        let windows = [
            (DICTIONARY, self.show_dictionary),
            (FONTS, self.fonts.open),
            (UPDATES, self.show_updates),
            (HISTORY, self.show_history),
            (STRESS_ID, self.stress_selected.is_some()),
        ];
        let top = ctx.memory(|m| {
            windows
                .iter()
                .filter(|(_, open)| *open)
                .max_by_key(|(name, _)| {
                    m.layer_ids()
                        .position(|layer| layer.id == egui::Id::new(name))
                })
        });
        if let Some(&(name, _)) = top {
            // The stress chooser owns its cursor restoration and its Escape handler.
            if name == STRESS_ID || !ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape))
            {
                return;
            }
            match name {
                DICTIONARY => self.close_dictionary(),
                FONTS => self.fonts.open = false,
                HISTORY => self.show_history = false,
                UPDATES => self.show_updates = false,
                _ => unreachable!(),
            }
            if windows.iter().filter(|(_, open)| *open).count() == 1 {
                self.find.restore_focus(ctx);
            }
        } else if self.find.open
            && !self.rhyme_had_focus(ctx)
            && ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape))
        {
            self.find
                .close(ctx, self.poem_editor_id, &self.text, self.revision);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame(app: &mut PoetApp, ctx: &egui::Context, escape: bool) {
        let mut input = egui::RawInput::default();
        if escape {
            input
                .events
                .extend([true, false].map(|pressed| egui::Event::Key {
                    key: Key::Escape,
                    physical_key: None,
                    pressed,
                    repeat: false,
                    modifiers: Modifiers::NONE,
                }));
        }
        let _ = ctx.run(input, |ctx| {
            app.tool_shortcuts(ctx);
            app.workspace(ctx);
            app.dictionary_window(ctx);
            app.updates_window(ctx);
            app.history_window(ctx);
        });
    }

    #[test]
    fn escape_follows_visible_window_order_before_search_and_focus_mode() {
        let ctx = egui::Context::default();
        let mut app = PoetApp::new(&ctx, None);
        app.toggle_focus_mode(&ctx);
        app.find.show(&ctx);
        app.show_history = true;
        app.show_updates = true;
        app.open_dictionary();
        frame(&mut app, &ctx, false);
        // Bring the first rendered window to the top, as if clicked.
        ctx.move_to_top(egui::LayerId::new(
            egui::Order::Middle,
            egui::Id::new(DICTIONARY),
        ));
        frame(&mut app, &ctx, false);
        assert_eq!(ctx.top_layer_id().unwrap().id, egui::Id::new(DICTIONARY));
        frame(&mut app, &ctx, true);
        assert!(!app.show_dictionary && app.show_history && app.show_updates);
        assert!(app.find.open);
        frame(&mut app, &ctx, true);
        assert_ne!(app.show_history, app.show_updates);
        assert!(app.find.open);
        frame(&mut app, &ctx, true);
        assert!(!app.show_history && !app.show_updates);
        assert!(app.find.focused(&ctx));
        frame(&mut app, &ctx, true);
        assert!(!app.find.open && app.focus_mode.active);
        assert_eq!(ctx.memory(|m| m.focused()), app.poem_editor_id);
        frame(&mut app, &ctx, true);
        assert!(!app.focus_mode.active);
    }

    #[test]
    fn popup_and_save_prompt_have_priority_over_tools() {
        let ctx = egui::Context::default();
        let mut app = PoetApp::new(&ctx, None);
        app.show_updates = true;
        app.find.show(&ctx);
        frame(&mut app, &ctx, false);
        ctx.memory_mut(|m| m.open_popup(egui::Id::new(MORE_MENU)));
        frame(&mut app, &ctx, true);
        assert!(app.show_updates && app.find.open);
        ctx.memory_mut(|m| m.close_popup());
        app.pending_action = Some(PendingAction::Close);
        frame(&mut app, &ctx, true);
        assert!(app.show_updates && app.find.open);
    }
}
