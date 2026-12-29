//! Analysis is attached to a document column, independent of the visible tools.
use super::*;

impl PoetApp {
    pub(super) fn secondary_editor_id(&self) -> egui::Id {
        if self.right_chosen {
            cover::original_id(&self.document_id)
        } else {
            cover::draft_id(&self.document_id)
        }
    }

    pub(super) fn active_editor_id(&self) -> Option<egui::Id> {
        if self.secondary_active {
            Some(self.secondary_editor_id())
        } else {
            self.poem_editor_id
        }
    }

    pub(super) fn active_text(&self) -> &str {
        if self.secondary_active {
            &self.secondary_text
        } else {
            &self.text
        }
    }

    pub(super) fn active_marks(&self) -> &[stress::Mark] {
        if self.secondary_active {
            &self.secondary.stress_marks
        } else {
            &self.stress_marks
        }
    }

    pub(super) fn active_stress(&self) -> Option<&stress::Analysis> {
        if self.secondary_active {
            Some(&self.secondary_analysis.as_ref()?.stress)
        } else {
            self.stress_analysis.as_deref()
        }
    }

    pub(super) fn active_meter(&self) -> Option<&Arc<meter::Analysis>> {
        if self.secondary_active {
            self.secondary_analysis.as_ref()?.meter.as_ref()
        } else {
            self.meter_analysis.as_ref()
        }
    }

    pub(super) fn active_overrides(&self) -> &[meter::Override] {
        if self.secondary_active {
            &self.secondary.meter_overrides
        } else {
            &self.meter_overrides
        }
    }

    // Ctrl+Enter works with the overlays hidden, including during the debounce
    // after a keystroke. Only analyze the chosen word synchronously.
    pub(super) fn active_token(&self, start: usize) -> Option<stress::Token> {
        if let Some(analysis) = self.active_stress() {
            let index = analysis
                .tokens
                .binary_search_by_key(&start, |t| t.span.start)
                .ok()?;
            return Some(analysis.tokens[index].clone());
        }
        let text = self.active_text();
        let span = stress::word_at(text, start)?;
        if span.start != start {
            return None;
        }
        let mark = self
            .active_marks()
            .iter()
            .find(|m| m.start == start)
            .cloned()
            .map(|mut m| {
                m.start = 0;
                m
            });
        let mut token = stress::analyze(
            &text[span.clone()],
            mark.as_slice(),
            self.lexicon.as_deref(),
        )
        .tokens
        .pop()?;
        token.span = span;
        Some(token)
    }

    pub(super) fn set_word_stress(&mut self, start: usize, vowel: Option<usize>) {
        let Some(token) = self.active_token(start) else {
            return;
        };
        if self.active_text().get(token.span.clone()) != Some(token.word.as_str())
            || vowel.is_some_and(|v| v >= token.vowels.len())
            || self
                .active_marks()
                .iter()
                .any(|mark| mark.start == start && mark.word == token.word && mark.vowel == vowel)
        {
            return;
        }
        let mut previous = self.snapshot();
        let (text, marks, overrides) = if self.secondary_active {
            (
                &mut self.secondary_text,
                &mut self.secondary.stress_marks,
                &mut self.secondary.meter_overrides,
            )
        } else {
            (
                &mut self.text,
                &mut self.stress_marks,
                &mut self.meter_overrides,
            )
        };
        marks.retain(|mark| mark.start != start);
        let mut word = token.word;
        // Replace an explicit accent in the source instead of doubling it.
        if word.contains('\u{301}') {
            let before = text.clone();
            word = vowel.map_or_else(|| stress::clean(&word), |v| stress::accented(&word, v));
            text.replace_range(token.span.clone(), &word);
            stress::rebase_edit(token.span.clone(), start + word.len(), marks);
            meter::rebase_at(
                &before,
                text,
                overrides,
                Some((token.span, start + word.len())),
            );
            if self.secondary_active {
                previous.cover_edit = Some((before, text.clone()));
            } else {
                self.stress_text.clone_from(text);
            }
        }
        marks.push(stress::Mark { start, word, vowel });
        let text_changed = previous.text != self.text;
        self.push_undo(previous);
        self.last_typing = None;
        if text_changed {
            self.finish_document_edit("Изменение ударения в тексте");
        } else {
            self.refresh_annotations("Ручное ударение");
        }
        self.set_status("Ударение сохранено. Ctrl+Z — отменить.", false);
    }

    fn refresh_annotations(&mut self, reason: &str) {
        self.schedule_stress();
        if !self.secondary_active {
            self.schedule_search();
        }
        self.save_layout();
        self.record_revision(reason);
    }

    pub(super) fn reset_word_stress(&mut self, start: usize) {
        if !self.active_marks().iter().any(|mark| mark.start == start) {
            return;
        }
        self.push_undo(self.snapshot());
        let marks = if self.secondary_active {
            &mut self.secondary.stress_marks
        } else {
            &mut self.stress_marks
        };
        marks.retain(|mark| mark.start != start);
        self.last_typing = None;
        self.refresh_annotations("Автоматическое ударение");
    }
}
