use std::ops::Range;

use eframe::egui::{self, text::CCursor, text::CCursorRange, Color32, Key, Modifiers, TextEdit};

#[derive(Default)]
pub struct DocumentFind {
    pub open: bool,
    query: String,
    matches: Vec<Range<usize>>,
    current: usize,
    revision: Option<u64>,
}

impl DocumentFind {
    fn field_id() -> egui::Id {
        egui::Id::new("document_find_query")
    }

    pub fn focused(&self, ctx: &egui::Context) -> bool {
        self.open && ctx.memory(|memory| memory.has_focus(Self::field_id()))
    }

    pub fn show(&mut self, ctx: &egui::Context) {
        if !self.open {
            self.revision = None;
        }
        self.open = true;
        let id = Self::field_id();
        let mut state = TextEdit::load_state(ctx, id).unwrap_or_default();
        state.cursor.set_char_range(Some(CCursorRange::two(
            CCursor::new(0),
            CCursor::new(self.query.chars().count()),
        )));
        state.store(ctx, id);
        ctx.memory_mut(|memory| memory.request_focus(id));
    }

    pub fn active(&self) -> Option<&Range<usize>> {
        self.matches.get(self.current).filter(|_| self.open)
    }

    pub fn close(
        &mut self,
        ctx: &egui::Context,
        editor: Option<egui::Id>,
        text: &str,
        revision: u64,
    ) {
        if let Some(id) = editor {
            if let Some(span) = self.active().filter(|_| self.revision == Some(revision)) {
                let mut state = TextEdit::load_state(ctx, id).unwrap_or_default();
                let start = crate::core::byte_to_char(text, span.start);
                let end = start + text[span.clone()].chars().count();
                state.cursor.set_char_range(Some(CCursorRange::two(
                    CCursor::new(start),
                    CCursor::new(end),
                )));
                state.store(ctx, id);
            }
            ctx.memory_mut(|memory| memory.request_focus(id));
        }
        self.open = false;
    }

    fn refresh(&mut self, text: &str) {
        self.matches.clear();
        self.current = 0;
        if self.query.is_empty() {
            return;
        }
        if let Ok(pattern) = regex::RegexBuilder::new(&regex::escape(&self.query))
            .case_insensitive(true)
            .build()
        {
            self.matches
                .extend(pattern.find_iter(text).map(|m| m.range()));
        }
    }

    /// Returns the byte offset to reveal when the user changes the query or navigates.
    pub fn bar(
        &mut self,
        ui: &mut egui::Ui,
        text: &str,
        revision: u64,
        editor: Option<egui::Id>,
    ) -> Option<usize> {
        let focused = self.focused(ui.ctx());
        let back = focused && ui.input_mut(|i| i.consume_key(Modifiers::SHIFT, Key::Enter));
        let forward = focused && ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter));
        let mut reveal = false;
        ui.horizontal_wrapped(|ui| {
            let field = ui.add(
                TextEdit::singleline(&mut self.query)
                    .id(Self::field_id())
                    .hint_text("Найти в тексте")
                    .desired_width(150.0),
            );
            if field.changed() || self.revision != Some(revision) {
                self.refresh(text);
                self.revision = Some(revision);
                reveal = field.changed() || focused;
            }
            let count = self.matches.len();
            let prev = ui
                .add_enabled(count > 0, egui::Button::new("Назад"))
                .on_hover_text("Предыдущее совпадение · Shift+Enter")
                .clicked();
            let next = ui
                .add_enabled(count > 0, egui::Button::new("Далее"))
                .on_hover_text("Следующее совпадение · Enter")
                .clicked();
            if count > 0 && (prev || next || back || forward) {
                self.current = if prev || back {
                    (self.current + count - 1) % count
                } else {
                    (self.current + 1) % count
                };
                field.request_focus();
                reveal = true;
            }
            if count > 0 {
                ui.label(format!("{} из {count}", self.current + 1));
            } else if !self.query.is_empty() {
                ui.label("Ничего не найдено");
            }
            if ui.button("Закрыть").on_hover_text("Esc").clicked() {
                self.close(ui.ctx(), editor, text, revision);
            }
        });
        self.active().filter(|_| reveal).map(|span| span.start)
    }
}

pub fn highlight(job: &mut egui::text::LayoutJob, span: &Range<usize>) {
    for section in std::mem::take(&mut job.sections) {
        let range = section.byte_range.clone();
        let intersection = range.start.max(span.start)..range.end.min(span.end);
        if intersection.is_empty() {
            job.sections.push(section);
            continue;
        }
        for part in [
            range.start..intersection.start,
            intersection.clone(),
            intersection.end..range.end,
        ] {
            if !part.is_empty() {
                let mut fragment = section.clone();
                if part == intersection {
                    fragment.format.background = Color32::from_rgb(103, 78, 32);
                    fragment.format.color = Color32::WHITE;
                }
                fragment.byte_range = part;
                job.sections.push(fragment);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn search_preserves_original_byte_offsets_and_matches_literal_punctuation() {
        let text = "🙂 Ёж?\nёж? ёж!";
        let mut find = DocumentFind {
            query: "ёж?".into(),
            ..Default::default()
        };
        find.refresh(text);
        let hits: Vec<_> = find
            .matches
            .iter()
            .map(|span| &text[span.clone()])
            .collect();
        assert_eq!(hits, ["Ёж?", "ёж?"]);
        find.query.clear();
        find.refresh(text);
        assert!(find.matches.is_empty());
    }

    #[test]
    fn typing_and_enter_navigate_without_leaving_the_find_field() {
        let ctx = egui::Context::default();
        let mut find = DocumentFind::default();
        find.show(&ctx);
        let mut frame = |events, text: &str, revision| {
            let mut result = None;
            let _ = ctx.run(
                egui::RawInput {
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        result = find.bar(ui, text, revision, None);
                    });
                },
            );
            assert!(find.focused(&ctx));
            result
        };
        let enter = |modifiers| egui::Event::Key {
            key: Key::Enter,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers,
        };
        let poem = "Лес и лес";
        assert_eq!(
            frame(vec![egui::Event::Text("лес".into())], poem, 0),
            Some(0)
        );
        assert_eq!(
            frame(vec![enter(Modifiers::NONE)], poem, 0),
            poem.rfind("лес")
        );
        assert_eq!(frame(vec![enter(Modifiers::NONE)], poem, 0), Some(0));
        assert_eq!(
            frame(vec![enter(Modifiers::SHIFT)], poem, 0),
            poem.rfind("лес")
        );
        assert_eq!(frame(vec![], "Поле", 1), None);
        assert!(find.active().is_none());
    }
}
