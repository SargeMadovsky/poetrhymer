//! Keep the real edit position even if left and right neighbours are identical.
use super::*;
use egui::TextBuffer;

#[derive(Clone, Debug, PartialEq)]
pub(super) struct Edit {
    pub old: Range<usize>,
    pub end: usize,
}

pub(super) struct Buffer<'a> {
    pub text: &'a mut String,
    pub edit: &'a mut Option<Edit>,
}

impl Buffer<'_> {
    fn record(&mut self, range: Range<usize>, inserted: usize) {
        // Merge selection deletion and insertion (and IME events) in original coordinates.
        let mut edit = Edit {
            end: range.start + inserted,
            old: range.clone(),
        };
        if let Some(prev) = self.edit.take() {
            edit.old.start = prev.old.start.min(range.start);
            edit.old.end = prev.old.end + range.end.saturating_sub(prev.end);
            edit.end += prev.end.saturating_sub(range.end);
        }
        *self.edit = Some(edit);
    }
}
impl TextBuffer for Buffer<'_> {
    fn is_mutable(&self) -> bool {
        true
    }
    fn as_str(&self) -> &str {
        self.text
    }
    fn insert_text(&mut self, text: &str, char_index: usize) -> usize {
        let start = core::char_to_byte(self.text, char_index);
        self.record(start..start, text.len());
        self.text.insert_str(start, text);
        text.chars().count()
    }
    fn delete_char_range(&mut self, range: Range<usize>) {
        let bytes =
            core::char_to_byte(self.text, range.start)..core::char_to_byte(self.text, range.end);
        self.record(bytes.clone(), 0);
        self.text.replace_range(bytes, "");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn identical_insertions_deletions_and_replacements_keep_the_right_occurrence() {
        let original = "замок";
        let mut text = original.to_owned();
        let mut edit = None;
        let mut marks = vec![stress::Mark {
            start: 0,
            word: text.clone(),
            vowel: Some(1),
        }];
        let mut settings = vec![meter::Override {
            scope: meter::Scope::Line,
            start: 0,
            guard: Some(text.clone()),
            choice: meter::Choice::Free,
            feet: None,
        }];
        for inserting in [true, false] {
            let before = text.clone();
            let mut buffer = Buffer {
                text: &mut text,
                edit: &mut edit,
            };
            if inserting {
                buffer.insert_text("замок\n", 0);
            } else {
                buffer.delete_char_range(0..6);
            }
            let change = edit.take().unwrap();
            stress::rebase_edit(change.old.clone(), change.end, &mut marks);
            meter::rebase_at(
                &before,
                &text,
                &mut settings,
                Some((change.old, change.end)),
            );
            let expected = if inserting { "замок\n".len() } else { 0 };
            assert_eq!(marks[0].start, expected);
            assert_eq!(settings[0].start, expected);
        }
        let mut buffer = Buffer {
            text: &mut text,
            edit: &mut edit,
        };
        buffer.delete_char_range(0..5);
        buffer.insert_text("луна", 0);
        assert_eq!(
            edit.unwrap(),
            Edit {
                old: 0..original.len(),
                end: "луна".len()
            }
        );
    }
}
