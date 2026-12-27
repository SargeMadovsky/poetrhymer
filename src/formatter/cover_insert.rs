//! Paste into the existing cover headings without replacing authored lyrics.
use super::{
    align_cover, bracketed, cover_template, format_paste, has_lyrics, labeled_lines, section_key,
    section_pairs,
};
use std::ops::Range;

// Verse numbers can be reset by the editor (e.g. when a fragment starts
// at verse 2). The order and kinds still identify the same template.
fn kind(s: &str) -> Option<String> {
    section_key(s).map(|(name, _)| name)
}

fn headings(lines: &[&str]) -> Vec<usize> {
    lines
        .iter()
        .enumerate()
        .filter_map(|(i, line)| bracketed(line).map(|_| i))
        .collect()
}

// A caret on either side of a tag, a selected tag and the first blank row
// below it all address the same section. Keep normal text selections native.
fn target(draft: &str, lines: &[&str], selection: &Range<usize>, multiline: bool) -> Option<usize> {
    let row = draft[..selection.start].matches('\n').count();
    let line = lines[row].trim();
    if !selection.is_empty() && draft[selection.clone()].trim() != line {
        return None;
    }
    if bracketed(line).is_some() {
        return Some(row);
    }
    if !line.is_empty() || !selection.is_empty() || !multiline {
        return None;
    }
    let previous = lines[..row].iter().rposition(|s| !s.trim().is_empty())?;
    if previous + 1 != row && has_lyrics(draft) {
        return None;
    }
    bracketed(lines[previous]).map(|_| previous)
}

// Return the assembled draft and the caret after the last pasted lyric.
// Only the tag order matters. Blank slots in a recovered draft may have
// moved relative to the original, especially after a 1:2 line pairing.
pub(crate) fn paste_into_sections(
    original: &str,
    draft: &str,
    selection: &Range<usize>,
    input: &str,
) -> Option<(String, usize)> {
    let lines: Vec<_> = draft
        .split('\n')
        .map(|s| s.trim_end_matches('\r'))
        .collect();
    let start = target(
        draft,
        &lines,
        selection,
        input.trim().contains(['\n', '\r']),
    )?;
    let raw = format_paste(input, false).text;
    if !has_lyrics(&raw) {
        return None;
    }
    let pasted = labeled_lines(raw.trim_matches('\n'));
    let source = cover_template(original);
    let first = section_pairs(&source, &lines)
        .into_iter()
        .find_map(|(i, j)| (j == start).then_some(i))
        .or_else(|| {
            let ordinal = lines[..start]
                .iter()
                .filter(|s| bracketed(s).is_some())
                .count();
            source
                .iter()
                .enumerate()
                .filter(|(_, s)| bracketed(s).is_some())
                .nth(ordinal)
                .and_then(|(i, s)| (kind(s) == kind(lines[start])).then_some(i))
        });
    let template = &lines[start..];
    let aligned = if let Some(i) = first {
        align_cover(&source[i..], &pasted)
    } else {
        // A custom heading can be present on just one side.
        let skip = usize::from(!section_pairs(&template[..1], &pasted[..1]).is_empty());
        format!("{}\n{}", template[0], pasted[skip..].join("\n"))
    };
    let rows: Vec<_> = aligned.split('\n').collect();
    let mut here = headings(template);
    let mut incoming = headings(&rows);
    if here.len() < incoming.len()
        && section_pairs(template, &rows).len() == here.len()
        && template
            .iter()
            .all(|line| line.trim().is_empty() || bracketed(line).is_some())
    {
        // A partial template may contain just the first verse heading.
        let mut result = lines[..start].to_vec();
        result.extend_from_slice(&rows);
        let last = result
            .iter()
            .rposition(|line| !line.trim().is_empty() && bracketed(line).is_none())?;
        return Some(assemble(draft, result, last + 1));
    }
    // A foreign or additional label is user data too. Do not consume any
    // existing section on an uncertain match.
    if here
        .iter()
        .map(|&i| kind(template[i]))
        .ne(incoming.iter().map(|&i| kind(rows[i])))
    {
        let skip = usize::from(!section_pairs(&template[..1], &pasted[..1]).is_empty());
        let mut result = lines[..=start].to_vec();
        result.extend(pasted[skip..].iter().map(String::as_str));
        let cursor = result.len();
        result.extend_from_slice(&lines[start + 1..]);
        return Some(assemble(draft, result, cursor));
    }
    here.push(template.len());
    incoming.push(rows.len());
    let mut result = lines[..start].to_vec();
    let mut cursor = None;
    for (a, b) in here.windows(2).zip(incoming.windows(2)) {
        result.push(template[a[0]]);
        let existing = &template[a[0] + 1..a[1]];
        let block = &rows[b[0] + 1..b[1]];
        let Some(last) = block.iter().rposition(|s| !s.trim().is_empty()) else {
            result.extend_from_slice(existing);
            continue;
        };
        result.extend_from_slice(&block[..=last]);
        cursor = Some(result.len());
        let vacant = existing.iter().take_while(|s| s.trim().is_empty()).count();
        if vacant == existing.len() && pasted.len() > 1 {
            // A short cover can express two source lines in one. Keep only
            // real inter-section separators, not the leftover template rows.
            if a[1] < template.len() {
                result.extend_from_slice(&block[last + 1..]);
            }
        } else {
            // Insert before the first existing lyric. Never select it, even
            // if the clipboard contains more lines than the available slots.
            result.extend_from_slice(&existing[vacant.min(last + 1)..]);
        }
    }
    Some(assemble(draft, result, cursor?))
}

fn assemble(draft: &str, lines: Vec<&str>, cursor: usize) -> (String, usize) {
    let nl = if draft.contains("\r\n") { "\r\n" } else { "\n" };
    let at = lines[..cursor]
        .iter()
        .map(|s| s.chars().count())
        .sum::<usize>()
        + (cursor - 1) * nl.len();
    (lines.join(nl), at)
}

// Legacy pastes could glue the first heading to either end of the clipboard,
// leaving the rest of the unused template after the lyrics. Only repair this
// on explicit retagging and only when the entire trailing skeleton matches.
pub(super) fn repair_glued_template(source: &[String], draft: &mut Vec<String>) {
    let mut headers = source
        .iter()
        .map(|s| s.trim())
        .filter(|s| bracketed(s).is_some());
    let Some(tag) = headers.next() else { return };
    let Some(first) = draft.iter().position(|s| !s.trim().is_empty()) else {
        return;
    };
    let Some(last) = draft
        .iter()
        .rposition(|s| !s.trim().is_empty() && bracketed(s).is_none())
    else {
        return;
    };
    let suffix = draft[last + 1..]
        .iter()
        .map(|s| s.trim())
        .filter(|s| !s.is_empty());
    // Verse numbers can change as soon as the first tag stops being a tag.
    if suffix.clone().next().is_none() || !headers.map(kind).eq(suffix.map(kind)) {
        return;
    }
    if draft[first]
        .strip_prefix(tag)
        .is_some_and(|s| !s.is_empty() && !s.starts_with(char::is_whitespace))
    {
        draft[first].replace_range(..tag.len(), "");
    } else if draft[last]
        .strip_suffix(tag)
        .is_some_and(|s| !s.is_empty() && !s.ends_with(char::is_whitespace))
    {
        let end = draft[last].len() - tag.len();
        draft[last].truncate(end);
    } else {
        return;
    }
    draft.truncate(last + 1);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn repair_leaves_unrelated_brackets_and_incomplete_tails_alone() {
        let source = cover_template("[Куплет 1]\nСвет\n[Припев]\nСад\n[Бридж]\nДом");
        for raw in [
            "[Куплет 1]Свет\n\n[Припев]\n",
            "[Куплет 1]Свет\n\n[Припев]\n\n[Пауза]",
            "[Куплет 1] внутри строки\n[Припев]\n[Бридж]",
            "[Пауза]Свет\n[Припев]\n[Бридж]",
        ] {
            let mut lines = labeled_lines(raw);
            repair_glued_template(&source, &mut lines);
            assert_eq!(lines.join("\n"), raw);
        }
    }
}
