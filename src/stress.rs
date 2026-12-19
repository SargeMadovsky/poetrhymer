//! Word stress metadata and analysis; all offsets refer to the original UTF-8 text.
use crate::{core, lexicon::Lexicon};
use serde::{Deserialize, Serialize};
use std::{collections::HashMap, ops::Range};

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Mark {
    pub start: usize,
    pub word: String,
    /// None deliberately marks a word as unstressed (e.g. a clitic).
    pub vowel: Option<usize>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Source {
    Dictionary,
    Text,
    Manual,
    Single,
    Yo,
    Ambiguous,
    Unknown,
}

#[derive(Clone, Debug)]
pub struct Token {
    pub span: Range<usize>,
    pub word: String,
    pub vowels: Vec<usize>,
    pub choices: Vec<usize>,
    pub selected: Option<usize>,
    pub source: Source,
}

#[derive(Default)]
pub struct Analysis {
    pub tokens: Vec<Token>,
    pub ambiguous: usize,
    pub unknown: usize,
}

pub use core::is_vowel;
/// Visible accent marks are unnecessary on monosyllables and words containing ё.
pub fn needs_mark(word: &str) -> bool {
    core::syllables(word) > 1 && !word.contains(['ё', 'Ё'])
}

pub fn clean(word: &str) -> String {
    word.chars().filter(|c| *c != '\u{301}').collect()
}

fn word_spans(text: &str) -> Vec<Range<usize>> {
    parsed_word_spans(text, &core::parse_lines(text), &|| false)
}

fn parsed_word_spans(
    text: &str,
    lines: &[core::LineInfo],
    stop: &dyn Fn() -> bool,
) -> Vec<Range<usize>> {
    let mut spans = Vec::new();
    for line in lines {
        if stop() {
            return Vec::new();
        }
        if line.section.is_some() {
            continue;
        }
        let mut start = None;
        for (offset, c) in text[line.span.clone()]
            .char_indices()
            .chain(std::iter::once((line.span.len(), ' ')))
        {
            let byte = line.span.start + offset;
            if c.is_alphabetic() || c == '\u{301}' || c == '-' {
                if start.is_none() && c.is_alphabetic() {
                    start = Some(byte);
                }
            } else if let Some(begin) = start.take() {
                let end = text[begin..byte].trim_end_matches('-').len() + begin;
                if text[begin..end].chars().any(is_vowel) {
                    spans.push(begin..end);
                }
            }
        }
    }
    spans
}

pub fn word_at(text: &str, byte: usize) -> Option<Range<usize>> {
    let spans = word_spans(text);
    spans
        .iter()
        .find(|span| span.contains(&byte))
        .or_else(|| spans.iter().find(|span| span.end == byte))
        .cloned()
}

pub fn dictionary_choices(word: &str, lexicon: Option<&Lexicon>) -> Vec<usize> {
    let Some(lexicon) = lexicon else {
        return vec![];
    };
    let normalized = clean(word).to_lowercase();
    let mut choices = lexicon.stresses(&normalized);
    // Omitted ё is common in pasted lyrics. Only a written ё restricts the spelling.
    if !normalized.contains('ё') {
        for (offset, c) in normalized.char_indices() {
            if c == 'е' {
                let mut variant = normalized.clone();
                variant.replace_range(offset..offset + c.len_utf8(), "ё");
                choices.extend(lexicon.stresses(&variant));
            }
        }
    }
    let syllables = core::syllables(word);
    choices.retain(|stress| *stress < syllables);
    choices.sort_unstable();
    choices.dedup();
    choices
}

pub fn analyze(text: &str, marks: &[Mark], lexicon: Option<&Lexicon>) -> Analysis {
    analyze_until(text, &core::parse_lines(text), marks, lexicon, &|| false)
}

pub fn analyze_until(
    text: &str,
    lines: &[core::LineInfo],
    marks: &[Mark],
    lexicon: Option<&Lexicon>,
    stop: &dyn Fn() -> bool,
) -> Analysis {
    let mut cache = HashMap::new();
    let by_start: HashMap<_, _> = marks.iter().map(|mark| (mark.start, mark)).collect();
    let mut analysis = Analysis::default();
    for span in parsed_word_spans(text, lines, stop) {
        if stop() {
            return Analysis::default();
        }
        let word = &text[span.clone()];
        let mut vowels = Vec::new();
        let mut explicit = Vec::new();
        let mut last_vowel = None;
        for (offset, c) in word.char_indices() {
            if is_vowel(c) {
                last_vowel = Some(vowels.len());
                vowels.push(offset);
            } else if c == '\u{301}' {
                if let Some(vowel) = last_vowel.take() {
                    explicit.push(vowel);
                }
            } else {
                last_vowel = None;
            }
        }
        let choices = cache
            .entry(clean(word).to_lowercase())
            .or_insert_with(|| dictionary_choices(word, lexicon))
            .clone();
        let mark = by_start
            .get(&span.start)
            .filter(|mark| mark.word == word && mark.vowel.is_none_or(|v| v < vowels.len()));
        let (selected, source) = if let Some(mark) = mark {
            (mark.vowel, Source::Manual)
        } else if explicit.len() == 1 {
            (Some(explicit[0]), Source::Text)
        } else if explicit.len() > 1 {
            (None, Source::Ambiguous)
        } else if choices.len() == 1 {
            (Some(choices[0]), Source::Dictionary)
        } else if choices.len() > 1 {
            (None, Source::Ambiguous)
        } else if vowels.len() == 1 {
            (Some(0), Source::Single)
        } else if !word.contains('-')
            && word.chars().filter(|c| matches!(c, 'ё' | 'Ё')).count() == 1
        {
            (
                word.char_indices()
                    .find(|(_, c)| matches!(c, 'ё' | 'Ё'))
                    .and_then(|(offset, _)| vowels.iter().position(|v| *v == offset)),
                Source::Yo,
            )
        } else {
            (None, Source::Unknown)
        };
        analysis.ambiguous += usize::from(source == Source::Ambiguous);
        analysis.unknown += usize::from(source == Source::Unknown);
        analysis.tokens.push(Token {
            span,
            word: word.into(),
            vowels,
            choices,
            selected,
            source,
        });
    }
    analysis
}

pub fn retain_valid(text: &str, marks: &mut Vec<Mark>) {
    if marks.is_empty() {
        return;
    }
    let spans = word_spans(text);
    marks.retain(|mark| {
        spans
            .binary_search_by_key(&mark.start, |span| span.start)
            .ok()
            .is_some_and(|index| {
                text[spans[index].clone()] == mark.word
                    && mark.vowel.is_none_or(|v| v < core::syllables(&mark.word))
            })
    });
}

/// Shift intact words across one edit; touching a word invalidates its mark.
pub fn rebase(before: &str, after: &str, marks: &mut Vec<Mark>) {
    if !marks.is_empty() && before != after {
        let (old, new) = edit_ranges(before, after);
        rebase_edit(old, new.end, marks);
    }
    retain_valid(after, marks);
}

pub(crate) fn edit_ranges(before: &str, after: &str) -> (Range<usize>, Range<usize>) {
    let mut prefix = before
        .bytes()
        .zip(after.bytes())
        .take_while(|(a, b)| a == b)
        .count();
    while !before.is_char_boundary(prefix) || !after.is_char_boundary(prefix) {
        prefix -= 1;
    }
    let mut suffix = before[prefix..]
        .bytes()
        .rev()
        .zip(after[prefix..].bytes().rev())
        .take_while(|(a, b)| a == b)
        .count();
    while !before.is_char_boundary(before.len() - suffix)
        || !after.is_char_boundary(after.len() - suffix)
    {
        suffix -= 1;
    }
    (prefix..before.len() - suffix, prefix..after.len() - suffix)
}

pub(crate) fn rebase_edit(old: Range<usize>, new_end: usize, marks: &mut Vec<Mark>) {
    marks.retain_mut(|mark| {
        if mark.start + mark.word.len() <= old.start {
            true
        } else if mark.start >= old.end {
            mark.start = mark.start - old.end + new_end;
            true
        } else {
            false
        }
    });
}

pub struct ImportedPaste {
    old: Range<usize>,
    new_end: usize,
    marks: Vec<Mark>,
    removed_chars: Vec<usize>,
}

impl ImportedPaste {
    pub fn range(&self) -> (Range<usize>, usize) {
        (self.old.clone(), self.new_end)
    }

    pub fn cursor_index(&self, index: usize) -> usize {
        index - self.removed_chars.partition_point(|&at| at < index)
    }

    pub fn apply(self, text: &str, marks: &mut Vec<Mark>) {
        rebase_edit(self.old, self.new_end, marks);
        marks.retain(|mark| {
            self.marks
                .binary_search_by_key(&mark.start, |imported| imported.start)
                .is_err()
        });
        retain_valid(text, marks);
        marks.extend(self.marks);
    }
}

/// Convert unambiguous accents within a paste into ordinary stress marks.
pub fn import_paste(
    before: &str,
    text: &mut String,
    inserted: Option<Range<usize>>,
) -> Option<ImportedPaste> {
    // The paste position disambiguates edits beside identical words.
    let exact = inserted.and_then(|new| {
        text.get(new.clone())?;
        let old_end = before.len().checked_sub(text.len() - new.end)?;
        let old = new.start..old_end;
        (before.get(old.clone()).is_some()
            && text.get(..new.start) == before.get(..old.start)
            && text.get(new.end..) == before.get(old.end..))
        .then_some((old, new))
    });
    let (old, new) = exact.unwrap_or_else(|| edit_ranges(before, text));
    if !text[new.clone()].contains('\u{301}') {
        return None;
    }

    let mut plain = String::with_capacity(text.len());
    let mut marks = Vec::new();
    let mut removed_chars = Vec::new();
    let mut cursor = 0;
    let mut chars = 0;
    for span in word_spans(text) {
        if span.start >= new.end {
            break;
        }
        let word = &text[span.clone()];
        let mut accents = word.match_indices('\u{301}');
        let Some((offset, accent)) = accents.next() else {
            continue;
        };
        let at = span.start + offset;
        let stem = &word[..offset];
        if !new.contains(&at) || accents.next().is_some() || !stem.ends_with(is_vowel) {
            continue;
        }
        let end = at + accent.len();
        chars += text[cursor..at].chars().count();
        removed_chars.push(chars);
        chars += 1;
        let start = plain.len() + span.start - cursor;
        plain.push_str(&text[cursor..at]);
        marks.push(Mark {
            start,
            word: clean(word),
            vowel: Some(core::syllables(stem) - 1),
        });
        cursor = end;
    }
    if marks.is_empty() {
        return None;
    }
    plain.push_str(&text[cursor..]);
    *text = plain;
    Some(ImportedPaste {
        old,
        new_end: new.end - removed_chars.len() * '\u{301}'.len_utf8(),
        marks,
        removed_chars,
    })
}

pub fn accented(word: &str, vowel: usize) -> String {
    let word = clean(word);
    if word
        .chars()
        .filter(|c| is_vowel(*c))
        .nth(vowel)
        .is_some_and(|c| matches!(c, 'ё' | 'Ё'))
    {
        word
    } else {
        core::with_stress(&word, vowel)
    }
}

#[cfg(any(test, feature = "smoke"))]
pub fn export(text: &str, analysis: &Analysis) -> String {
    export_range(text, analysis, 0..text.len())
}

/// Copy an original UTF-8 range, adding marks only to vowels inside it.
/// Keep whole-word analysis so selecting part of a word doesn't change its stress.
pub fn export_range(text: &str, analysis: &Analysis, range: Range<usize>) -> String {
    if text.get(range.clone()).is_none() {
        return String::new();
    }
    let mut out = String::new();
    let mut cursor = range.start;
    for token in &analysis.tokens {
        if token.span.start >= range.end {
            break;
        }
        if token.span.end <= range.start
            || text.get(token.span.clone()) != Some(token.word.as_str())
            || !needs_mark(&token.word)
            || token.word.contains('\u{301}')
        {
            continue;
        }
        let Some(vowel) = token.selected else {
            continue;
        };
        let Some((offset, letter)) = token
            .word
            .char_indices()
            .filter(|(_, c)| is_vowel(*c))
            .nth(vowel)
        else {
            continue;
        };
        let start = token.span.start + offset;
        let end = start + letter.len_utf8();
        if start >= range.start && end <= range.end && end > cursor {
            out.push_str(&text[cursor..end]);
            out.push('\u{301}');
            cursor = end;
        }
    }
    out.push_str(&text[cursor..range.end]);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lexicon::Entry;
    fn lexicon() -> Lexicon {
        Lexicon::from_entries(
            vec![("замок", 0), ("замок", 1), ("облачённый", 2), ("ёлочка", 0)]
                .into_iter()
                .map(|(word, stress)| Entry {
                    word: word.into(),
                    stress,
                    part_of_speech: "",
                })
                .collect(),
            "test".into(),
        )
    }
    #[test]
    fn ambiguity_yo_unknown_sections_and_export_preserve_original() {
        let text = "[Куплет 1]\nЗАМОК, облаченный!\nЁлочка и абракадабра.\n";
        let analysis = analyze(text, &[], Some(&lexicon()));
        assert_eq!(analysis.ambiguous, 1);
        assert_eq!(analysis.unknown, 1);
        assert_eq!(analysis.tokens[0].source, Source::Ambiguous);
        assert_eq!(analysis.tokens[1].selected, Some(2));
        assert_eq!(
            export(text, &analysis),
            "[Куплет 1]\nЗАМОК, облаче́нный!\nЁлочка и абракадабра.\n"
        );
        assert!(text.contains("облаченный"));
    }
    #[test]
    fn manual_override_unstressed_and_unicode_acute() {
        let text = "за́мок замок и всё-таки́";
        let marks = vec![
            Mark {
                start: "за́мок ".len(),
                word: "замок".into(),
                vowel: Some(1),
            },
            Mark {
                start: "за́мок замок ".len(),
                word: "и".into(),
                vowel: None,
            },
        ];
        let analysis = analyze(text, &marks, Some(&lexicon()));
        assert_eq!(analysis.tokens[0].source, Source::Text);
        assert_eq!(analysis.tokens[1].source, Source::Manual);
        assert_eq!(export(text, &analysis), "за́мок замо́к и всё-таки́");
        assert_eq!(accented("ЁЛОЧКА", 0), "ЁЛОЧКА");
    }
    #[test]
    fn unrelated_edits_shift_marks_and_touched_words_reset() {
        let original = "[Куплет]\nЗамок\nЗамок";
        let mut marks = vec![Mark {
            start: original.rfind("Замок").unwrap(),
            word: "Замок".into(),
            vowel: Some(1),
        }];
        let shifted = format!("Вступление\n{original}");
        rebase(original, &shifted, &mut marks);
        assert_eq!(marks[0].start, shifted.rfind("Замок").unwrap());
        let changed = format!("{shifted}а");
        rebase(&shifted, &changed, &mut marks);
        assert!(marks.is_empty());
    }

    #[test]
    fn pasted_lyrics_keep_their_stresses_after_markdown_formatting() {
        let pasted = "Я не геро́й, я обры́в тишины́\\\n\
Тень убежа́вшая с пра́здника сме́рти и войны́\\\n\
Моя́ побе́да в том, что я про́сто дышу́\\\n\
В том, что я бо́льше никого́ не прошу́\\\n\
Нажа́ть на куро́к, преврати́ться в грани́т\\\n\
Пусть меня́ прокляну́т, но пусть се́рдце стучи́т\\\n\
Я дезерти́р, из а́да в никуда́\\\n\
Где вме́сто сла́вы — го́рькая вода́";
        let formatted = crate::formatter::format_paste(pasted, false).text;
        let mut text = formatted.clone();
        let imported = import_paste("", &mut text, Some(0..formatted.len())).unwrap();
        assert_eq!(text, clean(&formatted));
        assert!(!text.contains('\\'));
        assert_eq!(
            imported.cursor_index(formatted.chars().count()),
            text.chars().count()
        );
        let mut marks = Vec::new();
        imported.apply(&text, &mut marks);
        assert_eq!(marks.len(), formatted.matches('\u{301}').count());
        assert_eq!(export(&text, &analyze(&text, &marks, None)), formatted);
    }

    #[test]
    fn pasted_stress_keeps_existing_marks_on_identical_neighboring_words() {
        let before = "замок и сосе́д";
        let fragment = "за́мок ";
        let mut text = format!("{fragment}{before}");
        let mut marks = vec![Mark {
            start: 0,
            word: "замок".into(),
            vowel: Some(1),
        }];
        let imported = import_paste(before, &mut text, Some(0..fragment.len())).unwrap();
        assert_eq!(text, "замок замок и сосе́д");
        assert_eq!(
            imported.cursor_index(fragment.chars().count()),
            "замок ".chars().count()
        );
        imported.apply(&text, &mut marks);
        assert_eq!(
            export(&text, &analyze(&text, &marks, None)),
            "за́мок замо́к и сосе́д"
        );
    }
    #[test]
    fn copied_ranges_keep_word_stress_and_only_selected_characters() {
        let text = "Начало\nЗамок и ёлочка\nФиниш";
        let start = text.find("Замок").unwrap();
        let marks = [Mark {
            start,
            word: "Замок".into(),
            vowel: Some(1),
        }];
        let analysis = analyze(text, &marks, None);
        let end = text.find("Финиш").unwrap() + "Ф".len();
        assert_eq!(
            export_range(text, &analysis, start + "З".len()..end),
            "амо́к и ёлочка\nФ"
        );
        let vowel = start + "Зам".len();
        assert_eq!(export_range(text, &analysis, vowel..vowel + "о".len()), "о́");
        assert_eq!(export_range(text, &analysis, start..vowel), "Зам");
        assert_eq!(
            export_range(text, &analysis, vowel + "о".len()..start + "Замок".len()),
            "к"
        );
        assert_eq!(export_range(text, &analysis, start..start), "");
        assert_eq!(export_range(text, &analysis, 1..text.len()), ""); // UTF-8 boundary
        assert_eq!(export(text, &analysis), "Начало\nЗамо́к и ёлочка\nФиниш");
        let changed = text.replace("Замок", "Домок");
        assert_eq!(
            export_range(&changed, &analysis, start..start + "Домок".len()),
            "Домок"
        );
        let explicit = "За́мок и дом";
        let analysis = analyze(explicit, &[], None);
        assert_eq!(export_range(explicit, &analysis, 0.."За́мок".len()), "За́мок");
    }

    #[test]
    fn dictionary_choices_are_not_all_vowels_or_manual_overrides() {
        let lexicon = Lexicon::from_entries(
            vec![0, 1]
                .into_iter()
                .map(|stress| Entry {
                    word: "выходит".into(),
                    stress,
                    part_of_speech: "глагол",
                })
                .collect(),
            "fixture".into(),
        );
        let analysis = analyze(
            "Выходит",
            &[Mark {
                start: 0,
                word: "Выходит".into(),
                vowel: Some(2),
            }],
            Some(&lexicon),
        );
        let token = &analysis.tokens[0];
        assert_eq!(token.choices, vec![0, 1]);
        assert_eq!(token.selected, Some(2));
        assert_eq!(token.source, Source::Manual);
        assert!(dictionary_choices("абракадабра", Some(&lexicon)).is_empty());
    }

    #[test]
    fn copying_omits_unnecessary_marks_but_keeps_user_written_accents() {
        let text = "Дом и ёлочка, ВСЁ, за́мок, замок и фыжобряк.";
        let analysis = analyze(text, &[], Some(&lexicon()));
        assert_eq!(export(text, &analysis), text);
        assert!(!needs_mark("Дом"));
        assert!(!needs_mark("ёлочка"));
        assert!(!needs_mark("ВСЁ"));
        assert!(needs_mark("за́мок"));
        let manual = analyze(
            "И замок",
            &[Mark {
                start: "И ".len(),
                word: "замок".into(),
                vowel: Some(1),
            }],
            None,
        );
        assert_eq!(export("И замок", &manual), "И замо́к");
    }

    #[test]
    fn malformed_marks_and_heading_marks_are_rejected() {
        let text = "[Замок]\nЗамок";
        let mut marks = vec![
            Mark {
                start: 1,
                word: "Замок".into(),
                vowel: Some(0),
            },
            Mark {
                start: 9,
                word: "Замок".into(),
                vowel: Some(99),
            },
        ];
        retain_valid(text, &mut marks);
        assert!(marks.is_empty());
        let old: crate::history::Snapshot =
            serde_json::from_str(r#"{"text":"Замок","title":null,"rhyme_links":[]}"#).unwrap();
        assert!(old.stress_marks.is_empty());
    }
}
