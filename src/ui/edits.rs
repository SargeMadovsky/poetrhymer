//! Keep the real edit position even if left and right neighbours are identical.
use super::*;
use egui::text::CCursor;
use egui::TextBuffer;

impl PoetApp {
    // Tagging inserts several disjoint rows. Treating the whole range as one
    // replacement would discard manual edits on the lyrics between them.
    pub(super) fn replace_tagged_text(&mut self, text: String) {
        if self.text == text
            || (self.stress_marks.is_empty()
                && self.meter_overrides.is_empty()
                && self.rhyme_links.is_empty())
        {
            self.text = text;
            return;
        }
        remap_tags(
            &self.text,
            &self.parsed,
            &text,
            &mut self.stress_marks,
            &mut self.meter_overrides,
            &mut self.rhyme_links,
        );
        self.stress_text = text.clone();
        self.text = text;
    }
}

pub(super) fn remap_tags(
    before: &str,
    parsed: &[core::LineInfo],
    text: &str,
    marks: &mut Vec<stress::Mark>,
    overrides: &mut Vec<meter::Override>,
    links: &mut Vec<core::RhymeLink>,
) {
    // Lyrics stay in order, including identical copies of the chorus.
    // Only transfer exact lines with the same number of occurrences.
    let mut occurrences = std::collections::HashMap::<_, (Vec<_>, Vec<_>)>::new();
    for line in parsed.iter() {
        occurrences
            .entry(&before[line.span.clone()])
            .or_default()
            .0
            .push(line.index);
    }
    let lines = core::parse_lines(text);
    for line in &lines {
        if let Some((_, indices)) = occurrences.get_mut(&text[line.span.clone()]) {
            indices.push(line.index);
        }
    }
    let mut mapped = vec![None; parsed.len()];
    for (old, new) in occurrences.into_values() {
        if old.len() == new.len() {
            for (before, after) in old.into_iter().zip(new) {
                mapped[before] = Some(after);
            }
        }
    }
    let offset = |start| {
        let old = parsed
            .partition_point(|line| line.span.start <= start)
            .checked_sub(1)?;
        Some(lines[mapped[old]?].span.start + (start - parsed[old].span.start))
    };
    marks.retain_mut(|mark| {
        let Some(start) = offset(mark.start) else {
            return false;
        };
        mark.start = start;
        true
    });
    overrides.retain_mut(|item| {
        if item.guard.is_none() {
            if let Some(first) = lines.first().filter(|line| line.section.is_some()) {
                item.guard = Some(text[first.span.clone()].to_owned());
            }
            return true;
        }
        let Some(start) = offset(item.start) else {
            return false;
        };
        item.start = start;
        true
    });
    links.retain_mut(|link| {
        let Some(&Some(target)) = mapped.get(link.target) else {
            return false;
        };
        link.target = target;
        if let Some(old) = link.anchor {
            let Some(&Some(anchor)) = mapped.get(old) else {
                return false;
            };
            link.anchor = Some(anchor);
        }
        true
    });
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct Edit {
    pub old: Range<usize>,
    pub end: usize,
}

pub(super) struct Buffer<'a> {
    pub text: &'a mut String,
    pub edit: &'a mut Option<Edit>,
}

// Include one line ending, taking the preceding one for a final line.
pub(super) fn whole_line(text: &str, line: Range<usize>) -> Range<usize> {
    if line.end < text.len() {
        line.start..line.end + 1
    } else if text[..line.start].ends_with("\r\n") {
        line.start - 2..line.end
    } else {
        line.start.saturating_sub(1)..line.end
    }
}

impl Buffer<'_> {
    fn delete_char_or_tag(&mut self, index: usize) -> CCursor {
        let byte = core::char_to_byte(self.text, index);
        // A Windows line ending is a single edit from either direction.
        // Leaving a bare CR behind makes the next tag look indented.
        if self.text[byte..].starts_with("\r\n") {
            return self
                .delete_selected_ccursor_range([CCursor::new(index), CCursor::new(index + 2)]);
        }
        if self.text[..byte].ends_with('\r') && self.text[byte..].starts_with('\n') {
            return self
                .delete_selected_ccursor_range([CCursor::new(index - 1), CCursor::new(index + 1)]);
        }
        let start = self.text[..byte].rfind('\n').map_or(0, |i| i + 1);
        let end = self.text[byte..]
            .find('\n')
            .map_or(self.text.len(), |i| byte + i);
        let line = &self.text[start..end];
        let tag_start = start + line.len() - line.trim_start().len();
        let tag_end = start + line.trim_end().len();
        if (tag_start..tag_end).contains(&byte) && formatter::bracketed(line).is_some() {
            let range = whole_line(self.text, start..end);
            let first = index - self.text[range.start..byte].chars().count();
            let last = index + self.text[byte..range.end].chars().count();
            return self.delete_selected_ccursor_range([CCursor::new(first), CCursor::new(last)]);
        }
        self.delete_selected_ccursor_range([CCursor::new(index), CCursor::new(index + 1)])
    }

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
    fn delete_previous_char(&mut self, cursor: CCursor) -> CCursor {
        match cursor.index.checked_sub(1) {
            Some(index) => self.delete_char_or_tag(index),
            None => cursor,
        }
    }
    fn delete_next_char(&mut self, cursor: CCursor) -> CCursor {
        self.delete_char_or_tag(cursor.index)
    }
    fn is_mutable(&self) -> bool {
        true
    }
    fn as_str(&self) -> &str {
        self.text
    }
    fn insert_text(&mut self, text: &str, char_index: usize) -> usize {
        let start = core::char_to_byte(self.text, char_index);
        let text = if text == "\n"
            && (self.text[start..].starts_with("\r\n") || self.text[..start].ends_with("\r\n"))
        {
            "\r\n"
        } else {
            text
        };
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
    fn tag_deletion_removes_only_its_own_line() {
        for (source, expected, cursor) in [
            ("[Припев]\nСвет", "Свет", 0),
            ("Ночь\n[Припев]", "Ночь", 4),
            ("Ночь\r\n[Припев]", "Ночь", 4),
            ("[Припев]", "", 0),
            ("Ночь\n\n  [Припев]  \n\nСвет", "Ночь\n\n\nСвет", 6),
            ("Ночь\n[Припев]\n[Куплет]", "Ночь\n[Куплет]", 5),
        ] {
            let mut text = source.to_owned();
            let index = core::byte_to_char(source, source.find('[').unwrap());
            let result = Buffer {
                text: &mut text,
                edit: &mut None,
            }
            .delete_next_char(CCursor::new(index));
            assert_eq!(text, expected);
            assert_eq!(result.index, cursor);
        }
    }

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
