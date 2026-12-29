//! Distraction-free editing. Keep session panel preferences and native window state untouched.
use super::*;
use egui::{Key, Modifiers};

#[derive(Default)]
pub(super) struct FocusMode {
    pub(super) active: bool,
    pub(super) rhymes: bool,
    pub(super) reveal_caret: bool,
    pub(super) feedback_until: Option<Instant>,
}

impl PoetApp {
    pub(super) fn toggle_focus_mode(&mut self, ctx: &egui::Context) {
        self.focus_mode = FocusMode {
            active: !self.focus_mode.active,
            reveal_caret: true,
            ..Default::default()
        };
        self.focus_rhyme = false;
        self.focused_candidate = None;
        if !self.find.focused(ctx) && self.stress_selected.is_none() {
            self.focus_poem(ctx);
        }
        ctx.request_repaint();
    }

    fn focus_poem(&self, ctx: &egui::Context) {
        if let Some(id) = self.active_editor_id() {
            // Leave both ends of the TextEdit selection and the caret affinity intact.
            ctx.memory_mut(|m| m.request_focus(id));
        }
    }

    pub(super) fn close_focus_rhymes(&mut self, ctx: &egui::Context) {
        self.focus_mode.rhymes = false;
        self.focus_mode.reveal_caret = true;
        self.focus_rhyme = false;
        self.focused_candidate = None;
        self.chosen = None;
        self.focus_poem(ctx);
        ctx.request_repaint();
    }

    pub(super) fn focus_shortcuts(&mut self, ctx: &egui::Context) {
        if self.blocked() || ctx.memory(|m| m.any_popup_open()) {
            return;
        }
        if ctx.input(|i| {
            i.events.iter().any(|event| {
                matches!(event,
                    egui::Event::Key { key: Key::F11, pressed: true, repeat: false, modifiers, .. }
                    if modifiers.is_none()
                )
            })
        }) {
            ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::F11));
            self.toggle_focus_mode(ctx);
            return;
        }
        if !self.focus_mode.active
            || self.stress_selected.is_some()
            || self.show_history
            || self.show_dictionary
            || self.fonts.open
            || self.show_updates
        {
            return;
        }
        // Popups and text search own Escape before the underlying workspace does.
        if self.find.open && !self.rhyme_had_focus(ctx) {
            return;
        }
        if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
            if self.rhymes_visible() {
                self.close_focus_rhymes(ctx);
            } else {
                self.toggle_focus_mode(ctx);
            }
        }
    }

    pub(super) fn editor_column(&mut self, root: &mut egui::Ui) -> egui::Ui {
        let colors = palette(root);
        let mut rect = root.max_rect();
        if self.focus_mode.active {
            let exit = egui::Rect::from_min_size(
                rect.right_top() - egui::vec2(144.0, 10.0),
                egui::vec2(144.0, 34.0),
            );
            let button = root.interact(
                exit,
                root.make_persistent_id("exit_focus"),
                egui::Sense::click(),
            );
            button.widget_info(|| {
                egui::WidgetInfo::labeled(
                    egui::WidgetType::Button,
                    true,
                    "Выйти из режима концентрации · F11",
                )
            });
            // A mouse user can bring back the exit control at the top edge.
            if button.has_focus()
                || root.input(|i| {
                    i.pointer
                        .hover_pos()
                        .is_some_and(|p| p.y <= exit.bottom() + 8.0)
                })
            {
                let hot = button.has_focus() || button.hovered();
                if hot {
                    root.painter().rect_filled(exit, 6.0, colors.surface);
                }
                root.painter().text(
                    exit.center(),
                    egui::Align2::CENTER_CENTER,
                    "Выйти · F11",
                    egui::TextStyle::Button.resolve(root.style()),
                    if hot { colors.ink } else { colors.muted },
                );
            }
            if button
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .clicked()
            {
                self.toggle_focus_mode(root.ctx());
                root.ctx().request_discard("Restore editor controls");
            }
            // The grid needs room for syllable columns and the meter of each line.
            let width = if self.tools.meter || self.editor_tab == EditorTab::Cover {
                840.0
            } else {
                660.0 + 2. * meter_grid::focus_inset(self.tools)
            };
            rect = rect.shrink2(egui::vec2(((rect.width() - width) * 0.5).max(0.0), 0.0));
            rect.min.y += (rect.height() * 0.055).clamp(32.0, 64.0);
            rect.max.y -= 14.0;
        }
        // The same parent ID in either layout preserves editor, find and scroll state.
        root.new_child(
            egui::UiBuilder::new()
                .id_salt("writing_column")
                .max_rect(rect),
        )
    }

    pub(super) fn focus_feedback(&self, ctx: &egui::Context) {
        let colors = colors_for(ctx);
        let remaining = self
            .focus_mode
            .feedback_until
            .and_then(|until| until.checked_duration_since(Instant::now()));
        let error = self.status_is_error || self.history_error.is_some();
        if !error && remaining.is_none() {
            return;
        }
        let message = if self.status_is_error {
            &self.status
        } else {
            self.history_error.as_ref().unwrap_or(&self.status)
        };
        if message.is_empty() {
            return;
        }
        if let Some(remaining) = remaining {
            ctx.request_repaint_after(remaining);
        }
        egui::Area::new(egui::Id::new("focus_feedback"))
            .order(egui::Order::Foreground)
            .anchor(egui::Align2::CENTER_BOTTOM, [0.0, -8.0])
            .interactable(false)
            .show(ctx, |ui| {
                ui.set_max_width((ctx.screen_rect().width() - 64.0).min(660.0));
                egui::Frame::new()
                    .fill(colors.canvas)
                    .inner_margin(4)
                    .show(ui, |ui| {
                        let feedback = ui.label(RichText::new(message).small().color(if error {
                            colors.error
                        } else {
                            colors.muted
                        }));
                        ctx.accesskit_node_builder(feedback.id, |node| {
                            node.set_live(egui::accesskit::Live::Polite)
                        });
                    });
            });
    }
}
