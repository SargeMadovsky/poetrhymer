use crate::lexicon::Lexicon;
use std::{collections::HashSet, ops::Range};

#[derive(Clone, Debug)]
pub struct LineInfo {
    pub index: usize,
    pub span: Range<usize>,
    pub last_word: Option<Range<usize>>,
    /// Some only for standalone square-bracket or Markdown headings.
    pub section: Option<String>,
    pub syllables: usize,
}

pub fn syllables(text: &str) -> usize {
    text.chars().filter(|c| is_vowel(*c)).count()
}

pub fn is_vowel(c: char) -> bool {
    "аеёиоуыэюяАЕЁИОУЫЭЮЯ".contains(c)
}

fn is_word_char(c: char) -> bool {
    c.is_alphabetic() || c == '\u{301}' || c == '-'
}

fn heading_title(line: &str) -> Option<String> {
    let line = line.trim();
    let title = if let Some(title) = line.strip_prefix('[').and_then(|s| s.strip_suffix(']')) {
        (!title.contains(['[', ']'])).then_some(title)?
    } else if let Some(title) = crate::formatter::bold_heading(line) {
        title
    } else {
        crate::formatter::heading(line)?.1
    };
    (!title.trim().is_empty()).then(|| title.trim().to_owned())
}

pub fn parse_lines(text: &str) -> Vec<LineInfo> {
    let mut offset = 0;
    text.split('\n')
        .enumerate()
        .map(|(index, line)| {
            let section = heading_title(line);
            let mut end = None;
            let mut start = 0;
            if section.is_none() {
                for (i, c) in line.char_indices().rev() {
                    if end.is_none() {
                        if c.is_alphabetic() || c == '\u{301}' {
                            end = Some(i + c.len_utf8());
                            start = i;
                        }
                    } else if is_word_char(c) {
                        start = i;
                    } else {
                        break;
                    }
                }
            }
            let result = LineInfo {
                index,
                span: offset..offset + line.len(),
                last_word: end.and_then(|end| {
                    let first = line[start..end].find(char::is_alphabetic)?;
                    Some(offset + start + first..offset + end)
                }),
                syllables: if section.is_some() {
                    0
                } else {
                    syllables(line)
                },
                section,
            };
            offset += line.len() + 1;
            result
        })
        .collect()
}

/// Visual positions in groups of four; absolute line indices remain stable IDs.
pub fn verse_numbers(text: &str, lines: &[LineInfo]) -> Vec<Option<usize>> {
    let mut next = 0;
    lines
        .iter()
        .map(|line| {
            if line.section.is_some() || text[line.span.clone()].trim().is_empty() {
                next = 0;
                None
            } else if line.last_word.is_some() {
                let number = next % 4 + 1;
                next += 1;
                Some(number)
            } else {
                None
            }
        })
        .collect()
}

pub fn line_label(numbers: &[Option<usize>], index: usize) -> String {
    match numbers.get(index).copied().flatten() {
        Some(number) => format!("{number} · строка {}", index + 1),
        None => format!("строка {}", index + 1),
    }
}

#[cfg(test)]
mod numbering_tests {
    #[test]
    fn numbering_restarts_at_stanzas_sections_and_after_four_lines() {
        let text = "[Куплет]\nРаз\nДва\nТри\nЧетыре\nПять\n\nСнова\n[Припев]\nЁж\n";
        let numbers = super::verse_numbers(text, &super::parse_lines(text));
        assert_eq!(
            numbers,
            vec![
                None,
                Some(1),
                Some(2),
                Some(3),
                Some(4),
                Some(1),
                None,
                Some(1),
                None,
                Some(1),
                None
            ]
        );
        assert_eq!(super::line_label(&numbers, 9), "1 · строка 10");
        assert_eq!(text.lines().nth(9), Some("Ёж"));
    }
}

/// Suggest a partner only within the current stanza. This lightweight suffix
/// heuristic is a visible suggestion, not an inferred mandatory rhyme scheme.
#[cfg(test)]
fn suggest_anchor(text: &str, selected: usize) -> Option<usize> {
    suggest_anchor_in(text, &parse_lines(text), selected)
}

pub fn suggest_anchor_in(text: &str, lines: &[LineInfo], selected: usize) -> Option<usize> {
    let line = lines.get(selected)?;
    let target = text.get(line.last_word.clone()?)?;
    let start = (0..selected)
        .rev()
        .find(|i| lines[*i].last_word.is_none())
        .map_or(0, |i| i + 1);
    let end = (selected + 1..lines.len())
        .find(|i| lines[*i].last_word.is_none())
        .unwrap_or(lines.len());
    let ending = |word: &str| {
        normalized(word)
            .chars()
            .filter(|c| *c != 'ь' && *c != 'ъ')
            .map(crate::phonetics::devoiced)
            .rev()
            .collect::<Vec<_>>()
    };
    let target_end = ending(target);
    (start..end)
        .filter(|i| *i != selected)
        .filter_map(|i| {
            let word = &text[lines[i].last_word.clone()?];
            let suffix = target_end
                .iter()
                .zip(ending(word))
                .take_while(|(a, b)| **a == *b)
                .count();
            (suffix >= 2).then_some((
                suffix,
                std::cmp::Reverse(i.abs_diff(selected)),
                std::cmp::Reverse(i),
                i,
            ))
        })
        .max()
        .map(|(_, _, _, index)| index)
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct RhymeLink {
    pub target: usize,
    pub anchor: Option<usize>,
    pub word: String,
    target_text: String,
    anchor_text: Option<String>,
}

impl RhymeLink {
    pub fn new(text: &str, target: usize, anchor: Option<usize>, word: String) -> Option<Self> {
        if word.trim().is_empty() {
            return None;
        }
        let lines = parse_lines(text);
        let target_line = lines.get(target)?;
        target_line.last_word.as_ref()?;
        let anchor_text = match anchor {
            Some(index) => {
                let line = lines.get(index)?;
                line.last_word.as_ref()?;
                Some(text[line.span.clone()].to_owned())
            }
            None => None,
        };
        Some(Self {
            target,
            anchor,
            word,
            target_text: text[target_line.span.clone()].to_owned(),
            anchor_text,
        })
    }

    #[cfg(test)]
    pub(crate) fn is_valid(&self, text: &str) -> bool {
        self.matches_lines(text, &parse_lines(text))
    }

    pub fn matches_lines(&self, text: &str, lines: &[LineInfo]) -> bool {
        let matches = |index: usize, expected: &str| {
            lines.get(index).is_some_and(|line| {
                line.last_word.is_some() && &text[line.span.clone()] == expected
            })
        };
        // Older sessions could store a cleared text field as a manual link.
        !self.word.trim().is_empty()
            && matches(self.target, &self.target_text)
            && match (self.anchor, &self.anchor_text) {
                (Some(index), Some(expected)) => index != self.target && matches(index, expected),
                (None, None) => true,
                _ => false,
            }
    }
}

pub fn char_to_byte(text: &str, index: usize) -> usize {
    text.char_indices()
        .nth(index)
        .map_or(text.len(), |(i, _)| i)
}

pub fn byte_to_char(text: &str, index: usize) -> usize {
    text.char_indices().take_while(|(i, _)| *i < index).count()
}

pub fn replace_word(text: &str, span: Range<usize>, replacement: &str) -> Result<String, String> {
    let original = text.get(span.clone()).ok_or("Выделение устарело")?;
    if original.is_empty() || replacement.trim().is_empty() || replacement.contains(['\n', '\r']) {
        return Err("Нельзя заменить слово пустой строкой или переносом".into());
    }
    let replacement = if original
        .chars()
        .filter(|c| c.is_alphabetic())
        .all(char::is_uppercase)
    {
        replacement.to_uppercase()
    } else if original.chars().next().is_some_and(char::is_uppercase) {
        let mut chars = replacement.chars();
        chars
            .next()
            .map(|c| c.to_uppercase().collect::<String>() + chars.as_str())
            .unwrap_or_default()
    } else {
        replacement.to_owned()
    };
    let mut updated = text.to_owned();
    updated.replace_range(span, &replacement);
    Ok(updated)
}

#[derive(Clone, Debug, Default)]
pub struct SearchFilter {
    pub syllables: Option<usize>,
    pub part_of_speech: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Candidate {
    pub word: String,
    pub stressed: String,
    pub syllables: usize,
    pub part_of_speech: &'static str,
    pub score: u32,
    pub frequency: u8,
}

fn normalized(word: &str) -> String {
    word.chars()
        .filter(|c| *c != '\u{301}')
        .flat_map(char::to_lowercase)
        .collect()
}

pub(crate) fn explicit_stress(word: &str) -> Option<usize> {
    let mut count = 0usize;
    for c in word.chars() {
        if is_vowel(c) {
            count += 1;
        }
        if c == '\u{301}' {
            return count.checked_sub(1);
        }
    }
    None
}

pub fn with_stress(word: &str, stress: usize) -> String {
    let mut result = String::new();
    let mut vowel_index = 0;
    for c in word.chars() {
        result.push(c);
        if is_vowel(c) {
            if vowel_index == stress {
                result.push('\u{301}');
            }
            vowel_index += 1;
        }
    }
    result
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Quality {
    Exact,
    Rich,
    Medium,
    Rough,
}
impl Quality {
    pub fn label(self) -> &'static str {
        match self {
            Self::Exact => "Точная",
            Self::Rich => "Богатая",
            Self::Medium => "Средняя",
            Self::Rough => "Грубая",
        }
    }
    pub fn of(score: u32) -> Self {
        match score {
            120.. => Self::Exact,
            100.. => Self::Rich,
            68.. => Self::Medium,
            _ => Self::Rough,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub enum RhymeMode {
    #[default]
    Best,
    Exact,
    Rich,
    Medium,
    All,
}
impl RhymeMode {
    pub const MODES: [Self; 5] = [Self::All, Self::Best, Self::Exact, Self::Rich, Self::Medium];
    pub fn label(self) -> &'static str {
        match self {
            Self::Best => "Наилучшие рифмы",
            Self::Exact => "Только точные",
            Self::Rich => "Точные и богатые",
            Self::Medium => "До средних включительно",
            Self::All => "Все рифмы",
        }
    }
    pub fn count(self, results: &[Candidate]) -> usize {
        let threshold = match self {
            Self::Best => {
                // Show the strongest available tier. Only a sparse exact
                // tier is extended with rich rhymes.
                match results.first().map(|r| Quality::of(r.score)) {
                    Some(Quality::Exact) if enough_exact(results) => 120,
                    Some(Quality::Exact | Quality::Rich) => 100,
                    Some(Quality::Medium) => 68,
                    _ => 0,
                }
            }
            Self::Exact => 120,
            Self::Rich => 100,
            Self::Medium => 68,
            Self::All => 0,
        };
        results.partition_point(|r| r.score >= threshold)
    }
}

// Count distinct spellings within a common ending. Reduction can make
// several written endings exact (-ий/-ей, -га/-го). Mixing small groups
// should not crowd the rich tier out of Best.
fn enough_exact(results: &[Candidate]) -> bool {
    const MIN_EXACT: usize = 50;
    if !results.get(MIN_EXACT - 1).is_some_and(|r| r.score >= 120) {
        return false;
    }
    let mut forms = HashSet::with_capacity(MIN_EXACT);
    let mut endings = std::collections::HashMap::new();
    for row in results.iter().take_while(|r| r.score >= 120) {
        let word = row.stressed.to_lowercase();
        let ending = word
            .rsplit_once('́')
            .and_then(|(_, tail)| tail.chars().rev().find(|&c| is_vowel(c)));
        if forms.insert(word) {
            let count = endings.entry(ending).or_insert(0usize);
            *count += 1;
            if *count == MIN_EXACT {
                return true;
            }
        }
    }
    false
}

#[cfg(test)]
pub fn search_rhymes(
    lexicon: &Lexicon,
    anchor: &str,
    filter: &SearchFilter,
    limit: usize,
) -> Vec<Candidate> {
    search_rhymes_impl(lexicon, anchor, filter, limit, true, &|| false)
}

pub fn cancellable_search(
    lexicon: &Lexicon,
    anchor: &str,
    filter: &SearchFilter,
    limit: usize,
    stop: &dyn Fn() -> bool,
) -> Vec<Candidate> {
    search_rhymes_impl(lexicon, anchor, filter, limit, true, stop)
}

fn search_rhymes_impl(
    lexicon: &Lexicon,
    anchor: &str,
    filter: &SearchFilter,
    limit: usize,
    indexed: bool,
    stop: &dyn Fn() -> bool,
) -> Vec<Candidate> {
    if limit == 0 {
        return Vec::new();
    }
    let clean = normalized(anchor.trim());
    let stresses: HashSet<usize> = if let Some(stress) = explicit_stress(anchor) {
        [stress].into_iter().collect()
    } else if indexed {
        lexicon.stresses(&clean).into_iter().collect()
    } else {
        lexicon
            .entries
            .iter()
            .filter(|e| e.word.to_lowercase() == clean)
            .map(|e| e.stress)
            .collect()
    };
    // No invented stress for an unknown word. The UI can ask for an explicit accent.
    let anchors: Vec<_> = stresses
        .into_iter()
        .filter_map(|stress| {
            Some((
                crate::phonetics::bucket(&clean, stress)?,
                crate::phonetics::transcribe(&clean, stress, &lexicon.pronunciation)?,
            ))
        })
        .collect();
    if anchors.is_empty() || stop() {
        return vec![];
    }
    let mut candidates = Vec::new();
    for (bucket, anchor) in anchors {
        let mut add_group = |indices: &[usize]| {
            let entry = lexicon.entries.at(indices[0]);
            let Some(sound) = crate::phonetics::transcribe(
                &entry.word.to_lowercase(),
                entry.stress,
                &lexicon.pronunciation,
            ) else {
                return;
            };
            let score = crate::phonetics::score(&anchor, &sound);
            if score == 0 {
                return;
            }
            for &index in indices {
                let entry = lexicon.entries.at(index);
                if filter
                    .part_of_speech
                    .as_ref()
                    .is_some_and(|p| *p != entry.part_of_speech)
                {
                    continue;
                }
                let syllables = syllables(entry.word);
                if filter
                    .syllables
                    .is_some_and(|expected| expected != syllables)
                {
                    continue;
                }
                let word = entry.word.to_lowercase();
                if word == clean {
                    continue;
                }
                candidates.push((
                    std::cmp::Reverse(score),
                    lexicon.entries.frequency(index),
                    syllables,
                    word,
                    index,
                ));
            }
        };
        if indexed {
            for (offset, group) in lexicon.rhyming_groups(&bucket).iter().enumerate() {
                if offset % 128 == 0 && stop() {
                    return vec![];
                }
                add_group(&group.indices);
            }
        } else {
            for (index, entry) in lexicon.entries.iter().enumerate() {
                if crate::phonetics::bucket(entry.word, entry.stress).as_ref() == Some(&bucket) {
                    add_group(&[index]);
                }
            }
        }
    }
    if stop() {
        return vec![];
    }
    candidates.sort_unstable();
    let mut seen = HashSet::new();
    candidates
        .into_iter()
        .filter_map(
            |(std::cmp::Reverse(score), frequency, syllables, word, index)| {
                let entry = lexicon.entries.at(index);
                if !seen.insert((word, entry.stress, entry.part_of_speech)) {
                    return None;
                }
                Some(Candidate {
                    word: entry.word.to_owned(),
                    stressed: with_stress(entry.word, entry.stress),
                    syllables,
                    part_of_speech: entry.part_of_speech,
                    score,
                    frequency,
                })
            },
        )
        .take(limit)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lexicon::Entry;

    #[test]
    fn best_uses_distinct_exact_forms_and_the_strongest_available_tier() {
        let candidate = |i: usize, score| Candidate {
            word: format!("форма{i}"),
            stressed: format!("фо́рма{i}"),
            syllables: 2,
            part_of_speech: "существительное",
            score,
            frequency: 0,
        };
        let mut rows: Vec<_> = (0..49).map(|i| candidate(i, 120)).collect();
        let mut duplicate = candidate(1, 120);
        duplicate.stressed = duplicate.stressed.to_uppercase();
        duplicate.part_of_speech = "имя собственное";
        rows.extend([
            duplicate,
            candidate(51, 100),
            candidate(52, 88),
            candidate(53, 45),
        ]);
        assert_eq!(RhymeMode::Best.count(&rows), 51);
        assert_eq!(RhymeMode::Best.count(&rows[50..]), 1);
        assert_eq!(RhymeMode::Best.count(&rows[51..]), 1);
        assert_eq!(RhymeMode::Best.count(&rows[52..]), 1);
        assert_eq!(RhymeMode::Best.count(&[]), 0);
        rows[49] = candidate(49, 120);
        rows[49].stressed = "фо́рмо".into();
        assert_eq!(RhymeMode::Best.count(&rows), 51);
        rows[49] = candidate(49, 120);
        assert_eq!(RhymeMode::Best.count(&rows), 50);
    }

    #[test]
    fn distinguish_initial_vowels_hiatus_and_consonant_support() {
        let lex = Lexicon::from_entries(
            [("ол", 0), ("аол", 1), ("стол", 0), ("тол", 0)]
                .into_iter()
                .map(|(word, stress)| Entry {
                    word: word.into(),
                    stress,
                    part_of_speech: "",
                })
                .collect(),
            "fixture".into(),
        );
        for (anchor, score) in [("о́л", 100), ("яао́л", 120), ("то́л", 120)] {
            let result = search_rhymes(&lex, anchor, &SearchFilter::default(), 10);
            assert_eq!(result[0].score, score, "{anchor}");
            if anchor == "яао́л" {
                assert_eq!(result[0].word, "аол");
                assert_eq!(result.iter().find(|r| r.word == "ол").unwrap().score, 100);
            }
        }
        assert!(cancellable_search(&lex, "то́л", &SearchFilter::default(), 10, &|| true).is_empty());
    }

    #[test]
    fn indexed_search_matches_full_scan_for_variants_filters_and_limits() {
        let entries = [
            ("спеша", 1, "деепричастие"),
            ("фуража", 2, "существительное"),
            ("Фуража", 2, "существительное"),
            ("багажа", 2, "существительное"),
            ("гаража", 2, "существительное"),
            ("душа", 1, "существительное"),
            ("душа", 0, "деепричастие"),
            ("замок", 0, "существительное"),
            ("замок", 1, "существительное"),
            ("замок", 1, "глагол"),
            ("станок", 1, "существительное"),
            ("рамок", 0, "существительное"),
            ("ёжа", 1, "существительное"),
            ("каша", 0, "существительное"),
        ]
        .into_iter()
        .map(|(word, stress, pos)| Entry {
            word: word.into(),
            stress,
            part_of_speech: pos,
        })
        .collect();
        let lexicon = Lexicon::from_entries(entries, "fixture".into());
        for anchor in [
            "спеша",
            "СПЕША",
            "душа",
            "ду́ша",
            "душа́",
            "замок",
            "ёжа",
            "камыша́",
            "неизвестно",
            "ка́мыша",
            "",
            "x",
        ] {
            for syllables in [None, Some(2), Some(3), Some(9)] {
                for pos in [
                    None,
                    Some("существительное".to_owned()),
                    Some("деепричастие".to_owned()),
                ] {
                    let filter = SearchFilter {
                        syllables,
                        part_of_speech: pos,
                    };
                    for limit in [0, 1, 3, 150] {
                        assert_eq!(
                            search_rhymes(&lexicon, anchor, &filter, limit),
                            search_rhymes_impl(&lexicon, anchor, &filter, limit, false, &|| false),
                            "{anchor}/{filter:?}/{limit}"
                        );
                    }
                }
            }
        }
        let empty = Lexicon::from_entries(Vec::new(), "empty".into());
        assert!(search_rhymes(&empty, "спеша́", &SearchFilter::default(), 150).is_empty());
    }

    #[test]
    #[ignore = "requires the user's local Rhymes installation; compares old and indexed search"]
    fn local_index_matches_scan_and_reports_timings() {
        let started = std::time::Instant::now();
        let dir = tempfile::tempdir().unwrap();
        let cache = dir.path().join("index");
        let load =
            || Lexicon::load_cached(std::path::Path::new("Rhymes 3"), Some(&cache), false).unwrap();
        let lexicon = load();
        println!(
            "Import and index: {:?}, cache {} bytes",
            started.elapsed(),
            cache.metadata().unwrap().len()
        );
        let original = lexicon;
        let started = std::time::Instant::now();
        let lexicon = load();
        println!("Warm import: {:?}", started.elapsed());
        assert!(lexicon.cached);
        assert_eq!(original.pronunciation, lexicon.pronunciation);
        assert!(original.same_indices(&lexicon));
        assert_eq!(lexicon.entries.len(), 3_139_098);
        assert!(original.entries == lexicon.entries);
        assert_eq!(original.parts_of_speech(), lexicon.parts_of_speech());
        drop(original);
        for (anchor, word) in [
            ("бра́ться", "братца"),
            ("бра́ться", "ленинградца"),
            ("бра́ться", "петроградца"),
            ("со́лнце", "саксонце"),
            ("у́тро", "утра"),
            ("вода́", "города"),
            ("вода́", "холода"),
            ("вода́", "провода"),
        ] {
            let list = search_rhymes(&lexicon, anchor, &SearchFilter::default(), usize::MAX);
            assert!(
                list.iter().any(|c| c.word == word && c.score == 120),
                "{anchor}/{word}"
            );
            assert!(list.windows(2).all(|p| p[0].score > p[1].score
                || p[0].score == p[1].score && p[0].frequency <= p[1].frequency));
        }
        for anchor in [
            "спеша",
            "нами",
            "замок",
            "ду́ша",
            "Петров",
            "снег",
            "неизвестно",
            "а́",
        ] {
            let filter = SearchFilter::default();
            let started = std::time::Instant::now();
            let baseline = search_rhymes_impl(&lexicon, anchor, &filter, 150, false, &|| false);
            let baseline_time = started.elapsed();
            let started = std::time::Instant::now();
            let indexed = search_rhymes(&lexicon, anchor, &filter, 150);
            let indexed_time = started.elapsed();
            println!(
                "{anchor}: scan {baseline_time:?}, index {indexed_time:?}, {} results",
                indexed.len()
            );
            assert_eq!(indexed, baseline, "{anchor}");
        }
    }

    #[test]
    fn heading_detection_respects_markdown_and_literal_hashes() {
        let lines = parse_lines("# Песня C#\n__Куплет__\n***Припев***:\nОбычная строка");
        for (line, title) in lines.iter().zip(["Песня C#", "Куплет", "Припев"]) {
            assert_eq!(line.section.as_deref(), Some(title));
            assert!(line.last_word.is_none());
        }
        assert!(lines[3].section.is_none());
    }

    #[test]
    fn replacement_keeps_dialogue_dash_and_ignores_stray_accent() {
        let text = "-Всё-таки́!\n\u{301}";
        let lines = parse_lines(text);
        let span = lines[0].last_word.clone().unwrap();
        assert_eq!(&text[span.clone()], "Всё-таки́");
        assert_eq!(
            replace_word(text, span, "снова").unwrap(),
            "-Снова!\n\u{301}"
        );
        assert!(lines[1].last_word.is_none());
    }

    #[test]
    fn markdown_headings_are_not_verse_lines() {
        let text = "# Название\n\n**Куплет 1**\nНад полями\n## Припев\n[Бридж]\n#метка внутри строки\nСлово **внутри** строки";
        let lines = parse_lines(text);
        for index in [0, 2, 4, 5] {
            assert!(lines[index].section.is_some());
            assert!(lines[index].last_word.is_none());
            assert_eq!(lines[index].syllables, 0);
        }
        assert_eq!(lines[2].section.as_deref(), Some("Куплет 1"));
        assert!(lines[6].section.is_none());
        assert!(lines[7].section.is_none());
    }

    #[test]
    fn anchor_stays_in_stanza_and_finds_following_partner() {
        let text = "# Тракторист Семён Петров\n\n**Куплет 1**\nНад полями\nПоднимается туман\nВместе с нами\nНа работу ветеран\n\n[Припев]\nНовая строка";
        assert_eq!(suggest_anchor(text, 3), Some(5));
        assert_eq!(suggest_anchor(text, 5), Some(3));
        assert_eq!(suggest_anchor(text, 4), Some(6));
        assert_eq!(suggest_anchor(text, 9), None);
        assert_eq!(
            suggest_anchor("[Куплет]\nЗаготовил фуража\n\n[Припев]\nНе спеша", 1),
            None
        );
        assert_eq!(
            suggest_anchor("Петрович\nНе спеша\nРаботал\nФуража", 3),
            Some(1)
        );
        assert_eq!(
            suggest_anchor("Петрович\nНе спеша\nРаботал\nФуража", 0),
            None
        );
    }

    #[test]
    fn suggestions_allow_adjacent_alternating_and_enclosed_pairs() {
        for (text, expected) in [
            ("кот\nплот\nлуна\nструна", [1, 0, 3, 2]),
            ("кот\nлуна\nплот\nструна", [2, 3, 0, 1]),
            ("кот\nлуна\nструна\nплот", [3, 2, 1, 0]),
        ] {
            for (index, anchor) in expected.into_iter().enumerate() {
                assert_eq!(suggest_anchor(text, index), Some(anchor));
            }
        }
    }

    #[test]
    fn empty_anchors_cannot_mask_an_automatic_suggestion() {
        let text = "Над полями\nВместе с нами";
        let mut old = RhymeLink::new(text, 0, None, "днями".into()).unwrap();
        for word in ["", "  ", "\u{a0}"] {
            assert!(RhymeLink::new(text, 0, None, word.into()).is_none());
            old.word = word.into();
            assert!(!old.is_valid(text));
        }
    }

    #[test]
    fn manual_link_roundtrips_and_rejects_stale_lines() {
        let text = "Над полями\nВместе с нами";
        let link = RhymeLink::new(text, 0, Some(1), "нами".into()).unwrap();
        let json = serde_json::to_string(&link).unwrap();
        let restored: RhymeLink = serde_json::from_str(&json).unwrap();
        assert!(restored.is_valid(text));
        assert!(!restored.is_valid("Над полями\nВместе с вами"));
        assert!(!restored.is_valid("Название\nНад полями\nВместе с нами"));
        assert!(restored.is_valid("Над полями\nВместе с нами\nНовая строка"));
    }

    #[test]
    fn section_and_word_spans_preserve_unicode_and_punctuation() {
        let text = "[Куплет 1]\r\n«Заготовил фуража».\n[Это] внутри строки\n";
        let lines = parse_lines(text);
        assert_eq!(lines[0].section.as_deref(), Some("Куплет 1"));
        assert!(lines[0].last_word.is_none());
        let span = lines[1].last_word.clone().unwrap();
        assert_eq!(&text[span.clone()], "фуража");
        assert_eq!(
            replace_word(text, span, "багажа").unwrap(),
            "[Куплет 1]\r\n«Заготовил багажа».\n[Это] внутри строки\n"
        );
        assert!(lines[2].section.is_none());
        assert!(lines[3].last_word.is_none());
    }

    #[test]
    fn stress_and_hyphen_are_inside_word() {
        let text = "Ёжик, всё-таки́!»";
        let line = &parse_lines(text)[0];
        assert_eq!(&text[line.last_word.clone().unwrap()], "всё-таки́");
        assert_eq!(line.syllables, 5);
        for (byte, _) in text.char_indices() {
            assert_eq!(char_to_byte(text, byte_to_char(text, byte)), byte);
        }
    }

    #[test]
    fn search_uses_anchor_stress_and_target_syllable_filter() {
        let entries = [
            ("спеша", 1),
            ("фуража", 2),
            ("багажа", 2),
            ("душа", 1),
            ("каша", 0),
        ]
        .into_iter()
        .map(|(w, s)| Entry {
            word: w.into(),
            stress: s,
            part_of_speech: "существительное",
        })
        .collect();
        let dictionary = Lexicon::from_entries(entries, "test fixture".into());
        let results = search_rhymes(
            &dictionary,
            "спеша",
            &SearchFilter {
                syllables: Some(3),
                part_of_speech: None,
            },
            20,
        );
        assert_eq!(results.len(), 2);
        assert!(results.iter().all(|c| c.stressed.ends_with("жа́")));
        assert!(search_rhymes(&dictionary, "неизвестно", &SearchFilter::default(), 20).is_empty());
        assert!(
            !search_rhymes(&dictionary, "шалашá", &SearchFilter::default(), 20)
                .iter()
                .any(|c| c.word == "каша")
        );
        assert!(!search_rhymes(&dictionary, "камыша́", &SearchFilter::default(), 20).is_empty());
    }

    #[test]
    fn replacement_preserves_case_and_rejects_invalid_ranges() {
        assert_eq!(replace_word("СЛОВО!", 0..10, "рифма").unwrap(), "РИФМА!");
        assert_eq!(replace_word("Слово!", 0..10, "рифма").unwrap(), "Рифма!");
        assert!(replace_word("ёж", 1..3, "кот").is_err());
    }

    #[test]
    #[ignore = "requires a local Rhymes installation"]
    fn local_dictionary_search_replaces_only_the_target_word() {
        let begin = std::time::Instant::now();
        let dictionary = Lexicon::load_rhymes(std::path::Path::new("Rhymes 3")).unwrap();
        println!("Import: {:?}; {}", begin.elapsed(), dictionary.source);
        let begin = std::time::Instant::now();
        let candidates = search_rhymes(
            &dictionary,
            "спеша",
            &SearchFilter {
                syllables: Some(3),
                part_of_speech: Some("существительное".into()),
            },
            150,
        );
        println!(
            "Search: {:?}; first {:?}",
            begin.elapsed(),
            candidates
                .iter()
                .take(12)
                .map(|c| &c.stressed)
                .collect::<Vec<_>>()
        );
        assert!(candidates
            .iter()
            .any(|candidate| candidate.word == "гаража"));
        let text = "Заготовил фуража».";
        let span = parse_lines(text)[0].last_word.clone().unwrap();
        let replacement = candidates
            .iter()
            .find(|candidate| candidate.word == "гаража")
            .unwrap();
        assert_eq!(
            replace_word(text, span, &replacement.word).unwrap(),
            "Заготовил гаража»."
        );
    }
}
