//! Only the structure is shared. Never copy lyrics or align by screen rows.
use super::{edits::Edit, formatter, tag_menu};
use std::ops::Range;

struct Tag<'a> {
    text: &'a str,
    bytes: Range<usize>,
    line: Range<usize>,
    gap: Range<usize>,
    blanks: usize,
    row: usize,
    rows: usize,
}

impl Tag<'_> {
    fn after_blanks(&self, text: &str, n: usize) -> usize {
        self.gap.start
            + text[self.gap.clone()]
                .split_inclusive('\n')
                .take(n)
                .map(str::len)
                .sum::<usize>()
    }
}

fn tags(text: &str) -> Vec<Tag<'_>> {
    let mut result = Vec::new();
    let (mut offset, mut gap, mut blanks) = (0, 0, 0);
    let mut section_start = 0;
    for (row, line) in text.split('\n').enumerate() {
        let start = offset;
        offset += line.len() + 1;
        let trimmed = line.trim();
        if trimmed.is_empty() {
            blanks += 1;
            continue;
        }
        if formatter::bracketed(trimmed).is_some() {
            let begin = start + line.len() - line.trim_start().len();
            result.push(Tag {
                text: trimmed,
                bytes: begin..begin + trimmed.len(),
                line: start..start + line.len(),
                gap: gap..start,
                blanks,
                row,
                rows: row - section_start,
            });
            section_start = row + 1;
        }
        blanks = 0;
        gap = offset;
    }
    result
}

// Equal structures may already have different names at a given position.
// With a missing section, only trust a match found from both directions.
fn pairs(a: &[Tag<'_>], b: &[Tag<'_>]) -> Vec<(usize, usize)> {
    if a.len() == b.len() {
        return (0..a.len()).map(|i| (i, i)).collect();
    }
    let mut left: Vec<_> = a.iter().map(|t| t.text).collect();
    let mut right: Vec<_> = b.iter().map(|t| t.text).collect();
    let mut matches = formatter::section_pairs(&left, &right);
    left.reverse();
    right.reverse();
    let reversed = formatter::section_pairs(&left, &right);
    matches.retain(|&(i, j)| {
        reversed
            .binary_search(&(a.len() - 1 - i, b.len() - 1 - j))
            .is_ok()
    });
    matches
}

fn counterpart(a: &[Tag<'_>], b: &[Tag<'_>], index: usize) -> Option<usize> {
    pairs(a, b)
        .into_iter()
        .find_map(|(i, j)| (i == index).then_some(j))
}

fn replace(text: &str, range: Range<usize>, value: &str) -> Option<String> {
    if &text[range.clone()] == value {
        return None;
    }
    let mut result = text.to_owned();
    result.replace_range(range, value);
    Some(result)
}

pub(super) fn rename(
    source: &str,
    range: &Range<usize>,
    other: &str,
    value: &str,
) -> Option<String> {
    let a = tags(source);
    let i = a.iter().position(|tag| tag.bytes == *range)?;
    let b = tags(other);
    let j = counterpart(&a, &b, i)?;
    replace(other, b[j].bytes.clone(), value).map(tag_menu::numbered)
}

// A single heading is a local edit, even with a trailing clipboard newline.
// Keep pasting a full song and pasting words inside a line on their usual paths.
pub(super) fn tag_paste(text: &str, range: &Range<usize>, input: &mut String) -> bool {
    if input.trim().contains(['\n', '\r']) {
        return false;
    }
    let selected = &text[range.clone()];
    if !selected.trim().is_empty() && formatter::bracketed(selected).is_none() {
        return false;
    }
    let before = text[..range.start].rsplit('\n').next().unwrap().trim();
    let after = text[range.end..].split('\n').next().unwrap().trim();
    if !before.is_empty() && !after.is_empty() {
        return false;
    }
    let tag = formatter::cover_paste("", input.trim());
    if formatter::bracketed(&tag).is_none() {
        return false;
    }
    let nl = newline(text);
    *input = if !before.is_empty() {
        format!("{nl}{tag}")
    } else if !after.is_empty() {
        format!("{tag}{nl}")
    } else {
        tag
    };
    true
}

fn newline(text: &str) -> &'static str {
    if text.contains("\r\n") {
        "\r\n"
    } else {
        "\n"
    }
}

// Join the closing bracket to the previous typing step only if removing
// this one heading would restore that step's exact starting text.
pub(super) fn typed_tag(previous: &str, after: &str, edit: Option<&Edit>) -> bool {
    let Some(edit) = edit else { return false };
    if !edit.old.is_empty() || after.get(edit.old.start..edit.end) != Some("]") {
        return false;
    }
    let prefix = &after[..edit.end];
    let tag = prefix.rsplit('\n').next().unwrap().trim_start();
    if formatter::bracketed(tag).is_none() {
        return false;
    }
    let start = prefix.len() - tag.len();
    let without_tag = previous.strip_prefix(&after[..start]) == Some(&after[edit.end..]);
    // Enter and the first letters may already share one undo step.
    let line_start = prefix.rfind('\n').map_or(0, |i| i + 1);
    let line_end = after[edit.end..]
        .find('\n')
        .map_or(after.len(), |i| edit.end + i);
    let line = super::edits::whole_line(after, line_start..line_end);
    without_tag || previous.strip_prefix(&after[..line.start]) == Some(&after[line.end..])
}

pub(super) fn mirror(before: &str, after: &str, other: &str, edit: &Edit) -> Option<String> {
    if other.is_empty() {
        return None;
    }
    let old = before.get(edit.old.clone())?;
    let new = after.get(edit.old.start..edit.end)?;
    if new.is_empty()
        && (old.contains('\n') || old == before)
        && formatter::bracketed(old).is_some()
    {
        // Backspace/Delete on a standalone tag removes its own line only.
        let a = tags(before);
        let i = a.iter().position(|t| {
            t.line.start >= edit.old.start && t.line.end <= edit.old.end && t.text == old.trim()
        })?;
        let b = tags(other);
        let j = counterpart(&a, &b, i)?;
        let line = b[j].line.clone();
        return replace(other, super::edits::whole_line(other, line), "").map(tag_menu::numbered);
    }
    if !old.contains('\n') && !new.contains('\n') {
        // Include a tag completed by typing its closing bracket. An incomplete
        // tag or a word edited inside a lyric must not disturb the other editor.
        let start = after[..edit.old.start].rfind('\n').map_or(0, |i| i + 1);
        let line = after[start..].split('\n').next()?;
        formatter::bracketed(line)?;
        let value = line.trim();
        let old_line = before[start..].split('\n').next()?;
        if old_line.trim() == value {
            return None;
        }
        if formatter::bracketed(old_line).is_some() {
            let old_pos = start + old_line.len() - old_line.trim_start().len();
            return rename(
                before,
                &(old_pos..old_pos + old_line.trim().len()),
                other,
                value,
            );
        }
        return mirror_insert(before, after, other, edit);
    }
    if !old.trim().is_empty() {
        return None;
    }
    if !new.trim().is_empty() {
        if !new.trim().contains(['\n', '\r']) && formatter::bracketed(new).is_some() {
            return mirror_insert(before, after, other, edit);
        }
        return None;
    }
    // Enter can turn "[Бридж]Слова" into a standalone tag and a lyric.
    if tag_menu::tags_changed(before, after) {
        return mirror_insert(before, after, other, edit);
    }
    mirror_spacing(before, after, other, edit.old.start)
}

fn mirror_insert(before: &str, after: &str, other: &str, edit: &Edit) -> Option<String> {
    let old = tags(before);
    let a = tags(after);
    let i = old.partition_point(|t| t.line.end <= edit.old.start);
    if a.len() != old.len() + 1
        || a[..i]
            .iter()
            .chain(&a[i + 1..])
            .map(|t| t.text)
            .ne(old.iter().map(|t| t.text))
    {
        return None;
    }
    let added = &a[i];
    let b = tags(other);
    // A selected verse temporarily disappears while its label is retyped.
    // The next verse may already have inherited its number. Prefer the
    // existing slot in that case, before matching by the temporary numbers.
    if a.len() == b.len()
        && added.rows == b[i].rows
        && before[..edit.old.start]
            .rsplit('\n')
            .next()?
            .trim_start()
            .starts_with('[')
        && !after[edit.old.start..edit.end].contains('\n')
    {
        return replace(other, b[i].bytes.clone(), added.text).map(tag_menu::numbered);
    }
    let source: Vec<_> = after.split('\n').collect();
    let peer: Vec<_> = other.split('\n').collect();
    // Use the surrounding paired headings, so an extra line in an earlier
    // chorus cannot shift the insertion into the next section.
    let matched = pairs(&old, &b);
    let (prev, next) = matched.split_at(matched.partition_point(|&(k, _)| k < i));
    let (x, y) = prev
        .last()
        .map_or((0, 0), |&(k, j)| (a[k].row + 1, b[j].row + 1));
    let (end, limit) = next.first().map_or((source.len(), peer.len()), |&(k, j)| {
        (a[k + 1].row, b[j].row)
    });
    let (relative, fill) = insertion_row(&source[x..end], added.row - x, &peer[y..limit]);
    let row = y + relative;
    // Retyping a selected tag temporarily removes it. Restore its partner
    // only at this boundary, never at another gap with the same ordinal.
    if row < limit {
        if let Some(existing) = b.iter().find(|tag| tag.row == row) {
            return replace(other, existing.bytes.clone(), added.text).map(tag_menu::numbered);
        }
    }
    let offset = other.split_inclusive('\n').take(row).map(str::len).sum();
    let nl = newline(other);
    let value = if row == peer.len() {
        format!("{nl}{}", added.text)
    } else if fill && peer[row].trim().is_empty() {
        added.text.to_owned()
    } else {
        format!("{}{nl}", added.text)
    };
    replace(other, offset..offset, &value).map(tag_menu::numbered)
}

// Match the same lyric groups as the syllable counters. The source includes
// the new tag at 'at'. A template's blank lyric slots still occupy real rows.
fn insertion_row(source: &[&str], at: usize, peer: &[&str]) -> (usize, bool) {
    use formatter::alignment::{counts, groups};
    let fill = source.len() <= peer.len();
    // In an incomplete verse, a blank opposite a lyric reserves its place.
    // Keep that slot when the user inserted a whole new line for the tag.
    if at < peer.len()
        && (source.len() == peer.len() || source.len() == peer.len() + 1)
        && source.iter().chain(peer).any(|line| line.trim().is_empty())
    {
        return (at, fill);
    }
    let left = counts(&source.join("\n"));
    let right = counts(&peer.join("\n"));
    let n = left[..at].iter().flatten().count();
    let blanks = source[..at]
        .iter()
        .rev()
        .take_while(|s| s.trim().is_empty())
        .count();
    let positions: Vec<_> = right
        .iter()
        .enumerate()
        .filter_map(|(i, c)| c.map(|_| i))
        .collect();
    let a: Vec<_> = left.into_iter().filter(Option::is_some).collect();
    let b: Vec<_> = right.into_iter().filter(Option::is_some).collect();
    if a.is_empty() || b.is_empty() {
        return (at.min(peer.len()), fill);
    }
    let mut taken = 0;
    let mut paired = 0;
    for (l, r) in groups(&a, &b) {
        if taken >= n {
            break;
        }
        taken += l;
        paired += r;
    }
    if n == a.len() {
        paired = b.len();
    }
    let start = paired.checked_sub(1).map_or(0, |i| positions[i] + 1);
    let end = positions.get(paired).copied().unwrap_or(peer.len());
    ((start + blanks).min(end), true)
}

fn mirror_spacing(before: &str, after: &str, other: &str, at: usize) -> Option<String> {
    let a = tags(before);
    let updated = tags(after);
    if a.len() != updated.len() {
        return None;
    }
    // An Enter immediately before CRLF can leave LF as the first
    // separator. Match the unchanged heading, not the line-ending bytes.
    let i = a
        .iter()
        .zip(&updated)
        .position(|(from, to)| from.blanks != to.blanks && from.text == to.text)?;
    let b = tags(other);
    let j = counterpart(&a, &b, i)?;
    let target = &b[j];
    let source = &a[i];
    if source.gap.start == 0 && target.gap.start == 0 {
        return None;
    }
    // Empty and partly written templates contain blank lyric slots. When
    // both sections occupy the same number of rows, the excess blanks on
    // the shorter side are still part of the verse, not a separator.
    let slots = if source.rows == target.rows {
        source.blanks.saturating_sub(target.blanks)
    } else {
        0
    };
    if slots > 0 && source.after_blanks(before, slots) > at {
        return None;
    }
    let n = if source.rows == source.blanks
        || target.rows == target.blanks
        || source.rows == target.rows
    {
        (target.blanks + updated[i].blanks).saturating_sub(source.blanks)
    } else {
        updated[i].blanks
    };
    // Keep existing whitespace, indentation and the peer's line endings.
    if n > target.blanks {
        let newline = if other[..target.line.start].ends_with("\r\n") {
            "\r\n"
        } else {
            "\n"
        };
        let at = target.line.start;
        replace(other, at..at, &newline.repeat(n - target.blanks))
    } else if n < target.blanks {
        let start = target.after_blanks(other, n);
        replace(other, start..target.line.start, "")
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unpaired_repeats_are_not_guessed_and_unique_sections_still_match() {
        let text = "[Припев]\nРаз\n[Припев]\nДва\n[Бридж]\nНочь";
        let peer = "[Припев]\nСвет\n  [Бридж]  \nДень";
        let headers = tags(text);
        for tag in &headers[..2] {
            assert_eq!(rename(text, &tag.bytes, peer, "[Соло]"), None);
        }
        assert_eq!(
            rename(text, &headers[2].bytes, peer, "[Соло]").unwrap(),
            "[Припев]\nСвет\n  [Соло]  \nДень"
        );
    }
}
