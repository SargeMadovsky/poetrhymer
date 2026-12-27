//! A deliberately small, line-preserving formatter for pasted lyric drafts.
//! It does not interpret list prefixes as markup: dashes may be dialogue.

pub(crate) mod alignment;
mod cover_insert;
mod repeats;

pub(crate) use cover_insert::paste_into_sections;

pub struct FormattedPaste {
    pub text: String,
    pub title: Option<String>,
}

pub(crate) fn heading(line: &str) -> Option<(usize, &str)> {
    let count = line.chars().take_while(|c| *c == '#').count();
    if !(1..=6).contains(&count) || !line[count..].starts_with(char::is_whitespace) {
        return None;
    }
    let mut text = line[count..].trim();
    let without_hashes = text.trim_end_matches('#');
    if without_hashes.ends_with(char::is_whitespace) {
        text = without_hashes.trim_end();
    }
    (!text.is_empty()).then_some((count, text))
}

pub(crate) fn bold_heading(line: &str) -> Option<&str> {
    let line = line.trim_end_matches(':').trim_end();
    for marker in ["***", "___", "**", "__"] {
        if let Some(inner) = line
            .strip_prefix(marker)
            .and_then(|s| s.strip_suffix(marker))
        {
            if !inner.trim().is_empty() && !inner.contains(marker) {
                return Some(inner.trim());
            }
        }
    }
    None
}

fn plain_inline(text: &str) -> String {
    let mut text = text.to_owned();
    for marker in ["***", "___", "**", "__", "*", "_", "`"] {
        let mut out = String::new();
        let mut cursor = 0;
        while let Some(relative) = text[cursor..].find(marker) {
            let start = cursor + relative;
            out.push_str(&text[cursor..start]);
            let body = start + marker.len();
            let valid = text[..start]
                .chars()
                .next_back()
                .is_none_or(|c| !c.is_alphanumeric() && c != '\\')
                && text[body..].find(marker).is_some_and(|relative_end| {
                    let end = body + relative_end;
                    end > body
                        && !text[body..end].starts_with(char::is_whitespace)
                        && !text[body..end].ends_with(char::is_whitespace)
                        && text[end + marker.len()..]
                            .chars()
                            .next()
                            .is_none_or(|c| !c.is_alphanumeric())
                });
            if valid {
                let end = body + text[body..].find(marker).unwrap();
                out.push_str(&text[body..end]);
                cursor = end + marker.len();
            } else {
                out.push_str(marker);
                cursor = body;
            }
        }
        out.push_str(&text[cursor..]);
        text = out;
    }
    text
}

fn section(text: &str) -> String {
    let clean = plain_inline(text);
    let clean = clean.trim().trim_end_matches(':').trim_end();
    if clean.starts_with('[') && clean.ends_with(']') {
        clean.to_owned()
    } else {
        format!("[{clean}]")
    }
}

pub fn format_inline(input: &str) -> String {
    plain_inline(input)
}

pub fn format_paste(input: &str, extract_title: bool) -> FormattedPaste {
    let normalized = input.replace("\r\n", "\n").replace('\r', "\n");
    let all_lines: Vec<&str> = normalized.split('\n').collect();
    let first = all_lines.iter().position(|line| !line.trim().is_empty());
    let last = all_lines.iter().rposition(|line| !line.trim().is_empty());
    let lines = match (first, last) {
        (Some(first), Some(last))
            if first < last
                && matches!(
                    all_lines[first].trim(),
                    "```" | "```md" | "```markdown" | "```text" | "```txt" | "```plaintext"
                )
                && all_lines[last].trim() == "```" =>
        {
            &all_lines[first + 1..last]
        }
        _ => &all_lines[..],
    };
    let mut title = None;
    let mut output = Vec::new();
    let mut seen_content = false;
    for line in lines {
        let mut line = line.trim_end();
        while let Some(quoted) = line.strip_prefix("> ") {
            line = quoted;
        }
        let trimmed = line.trim();
        if let Some((level, name)) = heading(trimmed) {
            if extract_title && !seen_content && level == 1 {
                title = Some(plain_inline(name));
                seen_content = true;
                continue;
            }
            output.push(section(name));
        } else if matches!(trimmed, "---" | "***" | "___") {
            output.push(String::new());
        } else if let Some(name) = bold_heading(trimmed) {
            output.push(section(name));
        } else {
            // A single trailing slash is a Markdown hard line break.
            let slash_count = line.chars().rev().take_while(|c| *c == '\\').count();
            if slash_count % 2 == 1 {
                line = &line[..line.len() - 1];
            }
            output.push(plain_inline(line));
        }
        seen_content |= !trimmed.is_empty();
    }
    let text = output.join("\n");
    let text = if title.is_some() {
        text.trim_start_matches('\n').to_owned()
    } else {
        text
    };
    FormattedPaste { text, title }
}

pub fn suggested_filename(title: Option<&str>) -> String {
    let cleaned: String = title
        .unwrap_or("Мой текст")
        .chars()
        .filter(|c| !c.is_control() && !"<>:\"/\\|?*".contains(*c))
        .take(100)
        .collect();
    let stem = cleaned.trim().trim_end_matches(['.', ' ']);
    let stem = if stem.is_empty() {
        "Мой текст"
    } else {
        stem
    };
    let reserved = stem.split('.').next().unwrap_or(stem).to_ascii_uppercase();
    let reserved = matches!(reserved.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || (reserved.len() == 4
            && (reserved.starts_with("COM") || reserved.starts_with("LPT"))
            && matches!(reserved.as_bytes()[3], b'1'..=b'9'));
    format!("{}{stem}.txt", if reserved { "_" } else { "" })
}

// Only whole lines can be song labels. A colon inside a lyric is ordinary punctuation.
pub(crate) fn song_label(line: &str) -> Option<(&str, Option<&str>)> {
    static LABEL: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        regex::Regex::new(r"(?ix)^
            (?:([0-9]+)(?:-?й|[-.]|\))?\s+)?
            (куплет|припев|предприпев|пре-припев|постприпев|бридж|проигрыш|вступление|интро|аутро|переход|рефрен|кода|финал|заключение|соло|verse|chorus|pre[-\s]?chorus|post[-\s]?chorus|bridge|intro|outro|refrain|interlude)
            (?:\s*№?\s*([0-9]+))?\s*[:：]?$
        ").unwrap()
    });
    let c = LABEL.captures(line.trim())?;
    let number = c.get(1).or_else(|| c.get(3)).map(|m| m.as_str());
    Some((c.get(2)?.as_str(), number))
}

pub(crate) fn bracketed(line: &str) -> Option<&str> {
    let name = line.trim().strip_prefix('[')?.strip_suffix(']')?.trim();
    (!name.is_empty() && !name.contains(['[', ']'])).then_some(name)
}

fn labeled_lines(text: &str) -> Vec<String> {
    text.split('\n')
        .map(|line| {
            let Some((name, number)) = song_label(line) else {
                return line.to_owned();
            };
            let name = name.to_lowercase();
            let mut chars = name.chars();
            let first = chars.next().unwrap().to_uppercase();
            let number = number.map(|n| format!(" {n}")).unwrap_or_default();
            format!("[{first}{}{number}]", chars.as_str())
        })
        .collect()
}

pub struct TaggedSong {
    pub lines: Vec<String>,
    pub title: Option<String>,
}

// Only the explicit tag command should infer structure. A paste can be
// a fragment. In the cover columns the title must stay in the text.
pub fn tag_song(input: &str, extract_title: bool) -> TaggedSong {
    let mut formatted = format_paste(input, extract_title);
    if formatted
        .title
        .as_deref()
        .is_some_and(|name| song_label(name).is_some() || bracketed(name).is_some())
    {
        formatted = format_paste(input, false);
    }
    TaggedSong {
        lines: infer_tags(labeled_lines(&formatted.text)),
        title: formatted.title,
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Tag {
    Verse(Option<u32>),
    Chorus,
    Other,
}

struct Stanza {
    start: usize,
    heading: Option<Tag>,
    // Each ID represents one complete normalized line. Keep one entry per
    // input row so that a match always maps back to the original lyrics.
    key: Vec<usize>,
}

impl Stanza {
    fn can_start_chorus(&self, offset: usize, marked: bool) -> bool {
        match self.heading {
            Some(Tag::Other) => false,
            // Two labelled quatrains may simply share an ending. Keep short
            // verses intact unless a chorus elsewhere confirms the split.
            Some(Tag::Verse(_)) => offset >= 2 && (marked || self.key.len() > 4),
            _ => true,
        }
    }

    fn parts<'a>(
        &'a self,
        pattern: &'a repeats::Pattern,
    ) -> impl Iterator<Item = (usize, &'a [usize], bool)> {
        let index = pattern.starts.partition_point(|&row| row < self.start);
        let mut starts = pattern.starts[index..].iter().copied().peekable();
        let mut pos = 0;
        std::iter::from_fn(move || {
            if pos == self.key.len() {
                return None;
            }
            let start = pos;
            let row = self.start + start;
            let chorus = starts.next_if_eq(&row).is_some();
            pos = if chorus {
                pos + pattern.len
            } else {
                starts.peek().map_or(self.key.len(), |&next| {
                    (next - self.start).min(self.key.len())
                })
            };
            Some((start, &self.key[start..pos], chorus))
        })
    }
}

fn infer_tags(lines: Vec<String>) -> Vec<String> {
    use std::collections::{HashMap, HashSet};

    let mut ids = HashMap::new();
    let mut words = vec![Vec::new()]; // ID 0 is reserved for punctuation-only rows.
                                      // A tag owns the first stanza after it, even across blank lines.
    let mut stanzas: Vec<Stanza> = Vec::new();
    let mut heading = None;
    let mut used = HashSet::<u32>::new();
    let mut english = false;
    let mut has_chorus = false;
    let mut new_stanza = true;
    for (i, line) in lines.iter().enumerate() {
        if let Some(name) = bracketed(line) {
            let (kind, number) = song_label(name).unwrap_or_default();
            let kind = kind.to_lowercase();
            english |= matches!(kind.as_str(), "verse" | "chorus" | "refrain");
            heading = Some(match kind.as_str() {
                "куплет" | "verse" => {
                    let number = number.and_then(|n| n.parse().ok());
                    used.extend(number);
                    Tag::Verse(number)
                }
                "припев" | "рефрен" | "chorus" | "refrain" => {
                    has_chorus = true;
                    Tag::Chorus
                }
                _ => Tag::Other,
            });
            new_stanza = true;
        } else if line.trim().is_empty() {
            new_stanza = true;
        } else {
            if new_stanza {
                stanzas.push(Stanza {
                    start: i,
                    heading: heading.take(),
                    key: Vec::new(),
                });
                new_stanza = false;
            }
            let normalized: String = line
                .chars()
                .filter(|c| c.is_alphanumeric())
                .flat_map(char::to_lowercase)
                .map(|c| if c == 'ё' { 'е' } else { c })
                .collect();
            let id = if normalized.is_empty() {
                0
            } else {
                *ids.entry(normalized).or_insert_with(|| {
                    let tokens = line.to_lowercase().replace('ё', "е").replace('\u{301}', "");
                    words.push(
                        tokens
                            .split(|c: char| !c.is_alphanumeric())
                            .filter(|s| !s.is_empty())
                            .map(str::to_owned)
                            .collect(),
                    );
                    words.len() - 1
                })
            };
            stanzas.last_mut().unwrap().key.push(id);
        }
    }

    let pattern = repeats::find(&stanzas, &words);
    let mut choruses = HashSet::new();
    for stanza in &stanzas {
        if stanza.heading == Some(Tag::Chorus) && stanza.key.len() >= 2 {
            choruses.insert(stanza.key.as_slice());
        }
    }
    if !has_chorus && pattern.starts.is_empty() {
        return lines;
    }

    let (verse, chorus) = if english {
        ("Verse", "Chorus")
    } else {
        ("Куплет", "Припев")
    };
    let mut next = 1u32;
    let mut start_verse = true;
    let mut additions = vec![None; lines.len()];
    for stanza in &stanzas {
        for (pos, part, matched) in stanza.parts(&pattern) {
            let heading = if pos == 0 { stanza.heading } else { None };
            let is_chorus = heading == Some(Tag::Chorus)
                || (heading.is_none() && (matched || choruses.contains(part)));
            if let Some(Tag::Verse(n)) = heading {
                next = n.unwrap_or(next).checked_add(1).unwrap_or(1);
            } else if heading.is_none() && is_chorus {
                additions[stanza.start + pos] = Some(format!("[{chorus}]"));
            } else if heading.is_none()
                && start_verse
                && part.iter().filter(|&&id| id != 0).nth(1).is_some()
            {
                while used.contains(&next) {
                    next = next.checked_add(1).unwrap_or(1);
                }
                additions[stanza.start + pos] = Some(format!("[{verse} {next}]"));
                used.insert(next);
            }
            start_verse = is_chorus;
        }
    }
    additions
        .into_iter()
        .zip(lines)
        .flat_map(|(tag, line)| tag.into_iter().chain([line]))
        .collect()
}

pub(crate) fn plain_label(line: &str) -> bool {
    song_label(line).is_some()
}

// A paste must not invent rows on the left. Recognize existing headings
// without running the repeated-stanza inference used by the tag command.
fn cover_template(original: &str) -> Vec<String> {
    let mut lines = labeled_lines(original);
    for line in &mut lines {
        let trimmed = line.trim();
        if let Some(title) = heading(trimmed)
            .map(|(_, title)| title)
            .or_else(|| bold_heading(trimmed))
        {
            *line = section(title);
        } else if trimmed.is_empty() {
            line.clear();
        }
    }
    lines
}

// A title, a section label or an unfinished bracketed tag is not a lyric.
pub(crate) fn has_lyrics(text: &str) -> bool {
    first_lyric(text.lines()).is_some()
}

fn first_lyric<'a>(lines: impl Iterator<Item = &'a str>) -> Option<&'a str> {
    lines.map(str::trim).find(|&s| {
        s.chars().any(char::is_alphanumeric)
            && bracketed(s).is_none()
            && !(s.starts_with('[') && !s.contains(']'))
            && heading(s).is_none()
            && bold_heading(s).is_none()
            && !plain_label(s)
    })
}

pub(crate) fn draft_title<'a>(title: Option<&'a str>, text: &'a str) -> Option<&'a str> {
    title.filter(|s| !s.trim().is_empty()).or_else(|| {
        first_lyric(text.lines().filter_map(|line| {
            let mut line = line.trim_start();
            while let Some(tag) = line.strip_prefix('[') {
                line = tag.split_once(']')?.1.trim_start();
            }
            Some(line)
        }))
    })
}

pub(crate) fn empty_cover_template(original: &str, draft: &str) -> bool {
    if draft.trim().is_empty() {
        return true;
    }
    if draft
        .lines()
        .any(|line| !line.trim().is_empty() && bracketed(line).is_none())
    {
        return false;
    }
    // Empty slots move when a long line is split into two. Compare the
    // headings themselves so a shifted but otherwise identical template
    // remains editable. Extra user headings are never disposable.
    let source = cover_template(original);
    let mut headers = source.iter().filter_map(|s| bracketed(s));
    draft
        .lines()
        .filter_map(bracketed)
        .all(|name| headers.any(|h| h == name))
}

pub(crate) fn cover_paste(original: &str, input: &str) -> String {
    let source = cover_template(original);
    let draft = labeled_lines(&format_paste(input, false).text);
    if original.trim().is_empty() {
        return draft.join("\n");
    }
    let aligned = align_cover(&source, &draft);
    // Missing lyrics at the end are already displayed as absent. Do not
    // leave the caret several empty lines below the last pasted word.
    if input.ends_with(['\n', '\r']) {
        aligned
    } else {
        aligned.trim_end_matches('\n').to_owned()
    }
}

pub fn format_cover(original: &str, draft: &str) -> (String, String) {
    let source = tag_song(original, false).lines;
    let is_tag = |s: &str| bracketed(s).is_some();
    if !source.iter().any(|line| is_tag(line)) {
        return (source.join("\n"), tag_song(draft, false).lines.join("\n"));
    }
    // The original already supplies the template, so don't infer competing
    // boundaries from the incomplete translation.
    let mut draft = labeled_lines(&format_paste(draft, false).text);
    cover_insert::repair_glued_template(&source, &mut draft);
    repair_boundary(&source, &mut draft);
    let aligned = align_cover(&source, &draft);
    (source.join("\n"), aligned)
}

pub(crate) fn paste_original(input: &str) -> (String, String) {
    let source = tag_song(input, false).lines.join("\n");
    let template = tag_template(&source);
    (source, template)
}

pub(crate) fn tag_template(source: &str) -> String {
    source
        .split('\n')
        .map(|line| if bracketed(line).is_some() { line } else { "" })
        .collect::<Vec<_>>()
        .join("\n")
}

fn section_key(line: &str) -> Option<(String, Option<String>)> {
    let line = line.trim();
    let name = bracketed(line)
        .or_else(|| bold_heading(line))
        .or_else(|| heading(line).map(|(_, s)| s));
    let Some((kind, number)) = song_label(name.unwrap_or(line)) else {
        return name.map(|s| (s.to_lowercase(), None));
    };
    let key = |s: &str| match s.to_lowercase().as_str() {
        "verse" => "куплет".to_owned(),
        "chorus" | "refrain" | "рефрен" => "припев".to_owned(),
        "prechorus" | "pre chorus" | "pre-chorus" | "пре-припев" => {
            "предприпев".to_owned()
        }
        "postchorus" | "post chorus" | "post-chorus" => "постприпев".to_owned(),
        "bridge" => "бридж".to_owned(),
        "intro" => "интро".to_owned(),
        "outro" => "аутро".to_owned(),
        other => other.to_owned(),
    };
    Some((key(kind), number.map(str::to_owned)))
}

// Pair repeated choruses in order. A missing heading must not consume
// the following verse, even if the two sections have different line counts.
pub(crate) fn section_pairs<L: AsRef<str>, R: AsRef<str>>(
    source: &[L],
    draft: &[R],
) -> Vec<(usize, usize)> {
    let headings: Vec<_> = source
        .iter()
        .enumerate()
        .filter_map(|(i, s)| section_key(s.as_ref()).map(|key| (i, key)))
        .collect();
    let mut pairs = Vec::new();
    let mut start = 0;
    for (j, s) in draft.iter().enumerate() {
        let Some((name, number)) = section_key(s.as_ref()) else {
            continue;
        };
        if let Some((k, (i, _))) =
            headings
                .iter()
                .enumerate()
                .skip(start)
                .find(|(_, (_, (candidate, n)))| {
                    *candidate == name && (number.is_none() || n.is_none() || *n == number)
                })
        {
            pairs.push((*i, j));
            start = k + 1;
        }
    }
    pairs
}

// A paste may contain just the first few sections, with labels on the
// choruses only. Use explicit headings as anchors and keep blank-separated
// stanzas together. Never spread the last chorus over the empty repeats.
fn align_stanzas(source: &[String], draft: &[String]) -> Option<String> {
    let headers: Vec<_> = source
        .iter()
        .enumerate()
        .filter_map(|(i, line)| bracketed(line).map(|_| i))
        .collect();
    if headers.first() != Some(&0) {
        return None;
    }
    let mut sections = vec![None; headers.len()];
    let mut explicit = vec![false; headers.len()];
    let mut next = 0;
    let mut pos = 0;
    let mut paired = section_pairs(source, draft).into_iter();
    while pos < draft.len() {
        if draft[pos].trim().is_empty() {
            pos += 1;
            continue;
        }
        if bracketed(&draft[pos]).is_some() {
            let (i, j) = paired.next()?;
            let target = headers.binary_search(&i).ok()?;
            if j != pos || target < next {
                return None;
            }
            next = target;
            explicit[next] = true;
            pos += 1;
            while pos < draft.len() && draft[pos].trim().is_empty() {
                pos += 1;
            }
        }
        let start = pos;
        while pos < draft.len() && !draft[pos].trim().is_empty() && bracketed(&draft[pos]).is_none()
        {
            pos += 1;
        }
        *sections.get_mut(next)? = Some(&draft[start..pos]);
        next += 1;
    }
    let mut out = Vec::new();
    for (k, &i) in headers.iter().enumerate() {
        let end = headers.get(k + 1).copied().unwrap_or(source.len());
        let rows = &source[i + 1..end];
        out.push(source[i].clone());
        let Some(lyrics) = sections[k].filter(|lines| !lines.is_empty()) else {
            out.extend(std::iter::repeat_n(String::new(), rows.len()));
            continue;
        };
        // An unbroken paste may span several sections. Fall back to the
        // syllable-based split if the remaining lines cannot fit this one.
        let gaps = rows
            .iter()
            .rev()
            .take_while(|s| s.trim().is_empty())
            .count();
        let body = &rows[..rows.len() - gaps];
        if sections.get(k + 1).is_some_and(Option::is_none)
            && !(explicit[k] && section_key(&source[i]) == section_key(&source[end]))
            && lyrics.len() > body.len()
            && alignment::groups(&lyric_counts(body), &lyric_counts(lyrics))
                .iter()
                .any(|&(l, _)| l == 0)
        {
            return None;
        }
        out.extend(align_block(body, lyrics).split('\n').map(str::to_owned));
        out.extend(std::iter::repeat_n(String::new(), gaps));
    }
    Some(out.join("\n"))
}

fn align_cover(source: &[String], draft: &[String]) -> String {
    if draft
        .iter()
        .all(|s| s.trim().is_empty() || (bracketed(s).is_some() && source.contains(s)))
    {
        return source
            .iter()
            .map(|s| {
                if bracketed(s).is_some() {
                    s.as_str()
                } else {
                    ""
                }
            })
            .collect::<Vec<_>>()
            .join("\n");
    }
    if let Some(text) = align_stanzas(source, draft) {
        return text;
    }
    let pairs = section_pairs(source, draft);
    if pairs.is_empty() {
        return align_block(source, draft);
    }
    let mut output = Vec::new();
    let (mut a, mut b) = (0, 0);
    for (i, j) in pairs.into_iter().chain([(source.len(), draft.len())]) {
        let block = &source[a..i];
        let mut lyrics = &draft[b..j];
        // The source owns the whitespace between sections. Keep every
        // extra lyric before the next heading, never in the next stanza.
        while lyrics.last().is_some_and(|s| s.trim().is_empty()) {
            lyrics = &lyrics[..lyrics.len() - 1];
        }
        let gaps = block
            .iter()
            .rev()
            .take_while(|s| s.trim().is_empty())
            .count();
        let body = &block[..block.len() - gaps];
        if body.is_empty() {
            output.extend(lyrics.iter().cloned());
        } else {
            let aligned = align_block(body, lyrics);
            if !aligned.is_empty() {
                output.extend(aligned.split('\n').map(str::to_owned));
            }
        }
        output.extend(std::iter::repeat_n(String::new(), gaps));
        if i < source.len() {
            output.push(source[i].clone());
            a = i + 1;
            b = j + 1;
        }
    }
    output.join("\n")
}

fn lyric_counts(lines: &[String]) -> Vec<Option<alignment::Count>> {
    alignment::counts(&lines.join("\n"))
        .into_iter()
        .filter(Option::is_some)
        .collect()
}

// Earlier versions placed the next heading after exactly N physical lines.
// Only repair that pattern on explicit retagging when the entire section
// matches in pairs and the next section has precisely the missing surplus.
fn repair_boundary(source: &[String], draft: &mut Vec<String>) {
    let mut anchors = section_pairs(source, draft);
    anchors.push((source.len(), draft.len()));
    for k in 1..anchors.len().saturating_sub(1) {
        let (a, b) = anchors[k - 1];
        let (i, j) = anchors[k];
        let (end, stop) = anchors[k + 1];
        let left = lyric_counts(&source[a + 1..i]);
        let n = left.len();
        if n < 2 || lyric_counts(&draft[b + 1..j]).len() != n {
            continue;
        }
        let next = lyric_counts(&source[i + 1..end]).len();
        let after = lyric_counts(&draft[j + 1..stop]).len();
        let target = if after == next + n {
            2 * n
        } else if n.is_multiple_of(2) && after + n / 2 == next {
            n / 2
        } else {
            continue;
        };
        let mut lines = draft[b + 1..stop].to_vec();
        lines.remove(j - b - 1);
        if lines.iter().any(|s| bracketed(s).is_some()) {
            continue;
        }
        let Some(last) = lines
            .iter()
            .enumerate()
            .filter(|(_, s)| !s.trim().is_empty())
            .nth(target - 1)
            .map(|(i, _)| i)
        else {
            continue;
        };
        let right = lyric_counts(&lines[..=last]);
        if right.len() != target || !alignment::consistent_pairs(&left, &right) {
            continue;
        }
        let tag = draft.remove(j);
        let pos = b
            + 2
            + last
            + lines[last + 1..]
                .iter()
                .take_while(|s| s.trim().is_empty())
                .count();
        draft.insert(pos, tag);
        anchors[k].1 = pos;
    }
}

fn align_block(source: &[String], draft: &[String]) -> String {
    let is_tag = |s: &str| bracketed(s).is_some();
    let lyric = |s: &&String| !s.trim().is_empty() && !is_tag(s);
    let words: Vec<_> = draft.iter().filter(lyric).collect();
    let left = lyric_counts(source);
    let right = lyric_counts(draft);
    if left.len() == source.iter().filter(lyric).count()
        && right.len() == words.len()
        && draft
            .iter()
            .filter(|s| is_tag(s))
            .all(|s| source.contains(s) || song_label(s.trim_matches(['[', ']'])).is_some())
    {
        let mut steps = alignment::groups(&left, &right).into_iter();
        let mut out = Vec::new();
        let mut pos = 0;
        let mut skip = false;
        for line in source {
            if !lyric(&line) {
                if is_tag(line) || pos < words.len() {
                    out.push(line.as_str());
                }
            } else if skip {
                skip = false;
            } else if let Some((l, r)) = steps.next() {
                skip = l == 2;
                out.extend(words[pos..pos + r].iter().map(|s| s.as_str()));
                pos += r;
            }
        }
        out.extend(words[pos..].iter().map(|s| s.as_str()));
        return out.join("\n");
    }
    // Preserve custom annotations verbatim.
    draft.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lyric_draft_becomes_plain_text_with_title_metadata() {
        let draft = "# «Тракторист Семён Петров»\r\n\r\n**Куплет 1**\r\nНад **полями**  \r\nВместе с *нами*\\\r\n\r\n***Припев:***\r\nПой!\r\n\r\n**[Бридж]**\r\n[Пауза.]";
        let result = format_paste(draft, true);
        assert_eq!(result.title.as_deref(), Some("«Тракторист Семён Петров»"));
        assert_eq!(
            result.text,
            "[Куплет 1]\nНад полями\nВместе с нами\n\n[Припев]\nПой!\n\n[Бридж]\n[Пауза.]"
        );
        let second = format_paste(&result.text, true);
        assert_eq!(second.text, result.text);
        assert!(second.title.is_none());
    }

    #[test]
    fn fragments_and_literal_punctuation_are_preserved() {
        let result = format_paste(
            "# Новая секция\n— Не трогай: 2 * 3!\nимя_файла\n  строка с отступом\n[Припев]\n",
            false,
        );
        assert!(result.title.is_none());
        assert_eq!(
            result.text,
            "[Новая секция]\n— Не трогай: 2 * 3!\nимя_файла\n  строка с отступом\n[Припев]\n"
        );
        assert_eq!(format_paste("***", true).text, "");
        assert_eq!(
            format_paste("## Припев\nСлова", true).text,
            "[Припев]\nСлова"
        );
        assert_eq!(
            format_paste("# Песня C#\nТекст", true).title.as_deref(),
            Some("Песня C#")
        );
    }

    #[test]
    fn outer_fences_are_removed_without_collapsing_verse_lines() {
        let result = format_paste(
            "```markdown\n# Песня\n\n__Куплет__\n> Строка\n> Другая строка\n```",
            true,
        );
        assert_eq!(result.title.as_deref(), Some("Песня"));
        assert_eq!(result.text, "[Куплет]\nСтрока\nДругая строка");
        assert_eq!(
            format_paste("обычный текст\nс новой строкой", true).text,
            "обычный текст\nс новой строкой"
        );
    }

    #[test]
    fn title_only_and_section_colons_are_handled() {
        let result = format_paste("# **Название**", true);
        assert_eq!(result.title.as_deref(), Some("Название"));
        assert!(result.text.is_empty());
        assert_eq!(
            format_paste("**Куплет 1**:\nСлова", true).text,
            "[Куплет 1]\nСлова"
        );
    }

    #[test]
    fn inline_paste_keeps_spaces_and_does_not_create_section_tags() {
        assert_eq!(format_inline("**тихими** "), "тихими ");
        assert_eq!(format_inline("*нами*"), "нами");
        assert_eq!(format_inline("имя_файла"), "имя_файла");
    }

    #[test]
    fn repeated_stanza_identifies_chorus_without_headings_only_on_command() {
        let text = "Первый снег\nЛёг на луг\n\nМы идём,\nМы поём!\n\nСнова свет\nВидим дом\n\nмы  идем\nМы поем.";
        let tagged = "[Куплет 1]\nПервый снег\nЛёг на луг\n\n[Припев]\nМы идём,\nМы поём!\n\n[Куплет 2]\nСнова свет\nВидим дом\n\n[Припев]\nмы  идем\nМы поем.";
        assert_eq!(format_paste(text, true).text, text);
        assert_eq!(tag_song(text, true).lines.join("\n"), tagged);
        assert_eq!(tag_song(tagged, true).lines.join("\n"), tagged);
        let (original, template) = format_cover(text, "");
        assert_eq!(original, tagged);
        assert_eq!(
            template,
            "[Куплет 1]\n\n\n\n[Припев]\n\n\n\n[Куплет 2]\n\n\n\n[Припев]\n\n"
        );
        assert_eq!(format_cover(&original, &template).1, template);
    }

    #[test]
    fn chorus_survives_a_rewritten_line_at_any_position_without_blank_lines() {
        let a = "Выйду на пустой вокзал\nПровожу последний поезд\nПоложу билет в карман\nИ вернусь домой пешком";
        let b = "Город зажигает свет\nНа мосту стоят трамваи\nВетер гонит первый снег\nНочь стучится в окна";
        let refrain = "Пусть горит маяк вдали\nПусть летят над морем птицы\nТы мне руку протяни\nБудем вместе до рассвета";
        for i in 0..4 {
            let mut variant = refrain.lines().collect::<Vec<_>>();
            variant[i] = "Кто-то тихо тронул струны";
            let variant = variant.join("\n");
            let source = format!("{a}\n{refrain}\n{b}\n{variant}");
            let expected = format!(
                "[Куплет 1]\n{a}\n[Припев]\n{refrain}\n[Куплет 2]\n{b}\n[Припев]\n{variant}"
            );
            assert_eq!(
                tag_song(&source, true).lines.join("\n"),
                expected,
                "line {i}"
            );
            assert_eq!(tag_song(&expected, true).lines.join("\n"), expected);
        }
    }

    #[test]
    fn chorus_with_two_word_edits_preserves_each_version() {
        let refrain =
            "Снова ветер над рекой\nЯ встречаю утро\nНад водой плывёт туман\nСкоро будет светло";
        for variant in [
            refrain
                .replace("ветер", "дождик")
                .replace("туман", "рассвет"),
            refrain
                .replace("ветер", "сильный ветер")
                .replace("будет ", ""),
            refrain.replace("встречаю утро", "увижу солнце"),
        ] {
            let source = format!("Лёд трещит\nГаснет фонарь\n\n{refrain}\n\nТеплеет воздух\nОткрыты окна\n\n{variant}");
            let expected = format!("[Куплет 1]\nЛёд трещит\nГаснет фонарь\n\n[Припев]\n{refrain}\n\n[Куплет 2]\nТеплеет воздух\nОткрыты окна\n\n[Припев]\n{variant}");
            assert_eq!(tag_song(&source, true).lines.join("\n"), expected);
        }
    }

    #[test]
    fn two_changed_lines_need_enough_matching_words() {
        let input = "Солнце село\nНочь пришла\n\nНас зовёт родной причал\nНас ведёт огонь вдали\n\nВышел месяц\nТишина\n\nНас зовёт пустой причал\nНас ведёт маяк вдали";
        let expected = "[Куплет 1]\nСолнце село\nНочь пришла\n\n[Припев]\nНас зовёт родной причал\nНас ведёт огонь вдали\n\n[Куплет 2]\nВышел месяц\nТишина\n\n[Припев]\nНас зовёт пустой причал\nНас ведёт маяк вдали";
        assert_eq!(tag_song(input, true).lines.join("\n"), expected);
        for verse in [
            "Светит луна\nШумит река\n\nСерый туман\nЗвёзды\n\nСветит огонь\nШумит листва",
            "Я иду вдоль реки\nВпереди маяк\nЗдесь шумит камыш\nТихо дремлет лес\n\nЯ иду вдоль реки\nЗа кормой вода\nТам высокие горы\nПо вершинам снег",
            "[Куплет 1]\nПервый день\nВторой день\nТретий день\nЧетвёртый день\n\n[Куплет 2]\nПервый день\nДругая строка\nТретий день\nЧетвёртый день",
        ] {
            assert_eq!(tag_song(verse, true).lines.join("\n"), verse);
        }
    }

    #[test]
    fn continuous_refrain_respects_partial_markup_and_keeps_lyrics() {
        let first = "[Куплет 3]\nШумит вокзал\nИдёт трамвай";
        let chorus = "Припев:\nЯ жду тебя!\nСреди огней\nУ самых дверей";
        let rest = "Проходит час\nВдали рассвет";
        let final_chorus = "Я жду тебя,\nСреди  огней\nу самых дверей.";
        let source = format!("{first}\n{chorus}\n{rest}\n{final_chorus}");
        let expected = format!(
            "{first}\n{}\n[Куплет 4]\n{rest}\n[Припев]\n{final_chorus}",
            chorus.replace("Припев:", "[Припев]")
        );
        assert_eq!(tag_song(&source, true).lines.join("\n"), expected);
        assert_eq!(tag_song(&expected, true).lines.join("\n"), expected);
    }

    #[test]
    fn continuous_song_can_start_with_chorus_and_end_with_verse() {
        let chorus = "Первая\nВторая\nТретья";
        let input = format!("{chorus}\nЧетвёртая\nПятая\n{chorus}\nШестая\nСедьмая");
        let expected = format!("[Припев]\n{chorus}\n[Куплет 1]\nЧетвёртая\nПятая\n[Припев]\n{chorus}\n[Куплет 2]\nШестая\nСедьмая");
        assert_eq!(tag_song(&input, true).lines.join("\n"), expected);
    }

    #[test]
    fn continuous_repetition_needs_more_than_an_echo_or_a_single_repeated_line() {
        for text in [
            "Свет\nТишина\nСвет\nДождь\nСвет\nЛуна",
            "День\nДень\nДень\nДень\nДень\nДень",
            "Я иду\nЧерез лес\nЯ иду\nЧерез лес",
            "Осень\nПадает лист\nШумит дождь\nТемнеет",
            "[Соло]\nА\nБ\nВ\nГ\nА\nБ",
        ] {
            assert_eq!(tag_song(text, true).lines.join("\n"), text);
        }
    }

    #[test]
    fn explicit_tags_win_and_numbering_continues() {
        let text = "[Куплет 4]\nСтрока\nДругая\n\nПРИПЕВ:\nСвет\nТень\n\nДым\nКамень\n\n[Мой финал]\nСвет\nТень";
        let expected = text
            .replace("ПРИПЕВ:", "[Припев]")
            .replace("Дым", "[Куплет 5]\nДым");
        assert_eq!(tag_song(text, true).lines.join("\n"), expected);
        let song = tag_song("# Припев\nРаз\nДва\n\nТри\nЧетыре", true);
        assert_eq!(song.title, None);
        assert_eq!(
            song.lines.join("\n"),
            "[Припев]\nРаз\nДва\n\n[Куплет 1]\nТри\nЧетыре"
        );
        assert_eq!(
            tag_song("One\nTwo\nChorus:\nThree", true).lines[0],
            "[Verse 1]"
        );
    }

    #[test]
    fn no_guess_from_one_line_adjacent_echoes_or_inline_mentions() {
        for text in [
            "Мой припев:\nПрипев: это слова\n\nЭта [строка] цела\nИ другая тоже",
            "Шаг\n\nВторая\nТретья\n\nШаг",
            "Ты и я\nДень и ночь\n\nТы и я\nДень и ночь",
            "[Мой куплет]\nТихий сад\nУтро\n\n[Припев]\nВстречай\nВесну",
        ] {
            assert_eq!(tag_song(text, true).lines.join("\n"), text);
        }
    }

    #[test]
    fn retagging_keeps_an_off_meter_pair_in_the_chorus() {
        let source="[Припев]\nаааааа аааааа\nаааааа аааааа\nаааааа аааааа\nаааааа аааа\n[Куплет 2]\nДом\nСад";
        let broken="[Припев]\nаааааа\nаааааа\nаааааа\nаааааа\n[Куплет 2]\nаааааа\nаааааа\nаааааааа\nаааа\n\nДом\nСад";
        let expected="[Припев]\nаааааа\nаааааа\nаааааа\nаааааа\nаааааа\nаааааа\nаааааааа\nаааа\n[Куплет 2]\nДом\nСад";
        assert_eq!(format_cover(source, broken).1, expected);
        assert_eq!(
            cover_paste(source, &expected.replace("[Куплет 2]\n", "")),
            expected
        );
    }

    #[test]
    fn cover_template_preserves_lyrics_and_ignores_sentences() {
        let source =
            "1-й куплет:\nЯ помню припев:\nПрипев: это слова\n\n**Припев:**\nДом\n## Бридж\nСвет";
        let (left, right) = format_cover(source, "");
        assert_eq!(
            left,
            "[Куплет 1]\nЯ помню припев:\nПрипев: это слова\n\n[Припев]\nДом\n[Бридж]\nСвет"
        );
        assert_eq!(right, "[Куплет 1]\n\n\n\n[Припев]\n\n[Бридж]\n");
        assert_eq!(format_cover(&left, &right), (left.clone(), right));
        let (_, right) = format_cover(&left, "А\nБ\n\n\n[Припев]\nВ\nГ");
        assert_eq!(right, "[Куплет 1]\nА\nБ\n\n[Припев]\nВ\n[Бридж]\nГ");
        assert_eq!(
            format_cover("Куплет 2:\nДом", "Свет\nХвост").1,
            "[Куплет 2]\nСвет\nХвост"
        );
    }

    #[test]
    fn filenames_keep_unicode_and_reject_windows_reserved_names() {
        assert_eq!(
            suggested_filename(Some("Песня: «Ночь»?")),
            "Песня «Ночь».txt"
        );
        assert_eq!(suggested_filename(Some("CON")), "_CON.txt");
        assert_eq!(suggested_filename(Some("../")), "Мой текст.txt");
    }
}
