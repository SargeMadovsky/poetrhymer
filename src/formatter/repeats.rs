//! Match whole lyric lines in order. The comparison never rewrites the lyrics.
use super::{Stanza, Tag};
use std::collections::{HashMap, HashSet};

// At most two word insertions, deletions or substitutions. Skip common runs
// without allocating a distance matrix for long lines pasted from the web.
fn edits(a: &[String], b: &[String], budget: usize) -> Option<usize> {
    let same = a.iter().zip(b).take_while(|(x, y)| x == y).count();
    let (a, b) = (&a[same..], &b[same..]);
    if a.len().abs_diff(b.len()) > budget {
        return None;
    }
    if a.is_empty() || b.is_empty() {
        return Some(a.len() + b.len());
    }
    let left = budget.checked_sub(1)?;
    [
        edits(&a[1..], &b[1..], left),
        edits(&a[1..], b, left),
        edits(a, &b[1..], left),
    ]
    .into_iter()
    .flatten()
    .min()
    .map(|cost| cost + 1)
}

// A word edit costs one quarter of a line. A replacement line needs
// independent support from the remaining lines, not just repeated filler.
fn difference(a: &[usize], b: &[usize], words: &[Vec<String>], whole: bool) -> Option<usize> {
    let mut changed = 0;
    let mut cost = Some(0);
    let mut word_count = 0;
    let mut edge = false;
    let mut anchor = None;
    let mut distinct = false;
    for (i, (&x, &y)) in a.iter().zip(b).enumerate() {
        let (left, right) = (&words[x], &words[y]);
        word_count += left.len().max(right.len());
        if x == y {
            distinct |= anchor.is_some_and(|id| id != x);
            anchor = Some(x);
            continue;
        }
        changed += 1;
        if changed > 2 {
            return None;
        }
        edge |= i == 0 || i + 1 == a.len();
        cost = cost.and_then(|used| {
            let count = edits(left, right, 2 - used)?;
            // An unrelated one-word line is still a whole rewritten line.
            (count < left.len().max(right.len())).then_some(used + count)
        });
    }
    if let Some(n) = cost {
        if word_count >= 3 * n && (a.len() > 2 || whole) {
            return Some(n);
        }
    }
    // A mismatch at an edge might just belong to the neighbouring verse.
    // Extend an exact fragment only to a stanza boundary or a full quatrain.
    if changed == 1 && distinct && (whole || (a.len() >= 4 && (!edge || a.len().is_multiple_of(4))))
    {
        return Some(4);
    }
    None
}

#[derive(Clone, Copy)]
struct Occurrence {
    row: usize,
    lyric: usize,
    marked: bool,
    boundaries: usize,
}

#[derive(Default, PartialEq)]
pub(super) struct Pattern {
    pub len: usize,
    pub starts: Vec<usize>,
}

type Score = (usize, usize, usize);

fn rank(
    hits: &mut [(Occurrence, usize)],
    len: usize,
    total: usize,
    marked: bool,
) -> Option<(Score, Pattern)> {
    hits.sort_unstable_by_key(|(hit, _)| hit.row);
    let mut starts = Vec::new();
    let mut end = 0;
    let mut separated = false;
    let mut has_label = false;
    let mut edges = 0;
    let mut penalty = 0;
    let mut orphan = false;
    for &(hit, cost) in hits.iter() {
        if hit.lyric < end {
            continue;
        }
        separated |= end > 0 && hit.lyric > end;
        orphan |= hit.lyric - end == 1;
        end = hit.lyric + len;
        has_label |= hit.marked;
        edges += hit.boundaries;
        penalty += cost;
        starts.push(hit.row);
    }
    let count = starts.len();
    if count < 2 || (marked && !has_label) {
        return None;
    }
    let covered = count * len;
    if !has_label && !separated && len == 2 && (covered == total || count == 2) {
        return None;
    }
    // Don't absorb a line from a short neighbouring verse just to
    // make an otherwise exact match longer.
    orphan |= total - end == 1;
    if penalty > 0 && orphan && edges < count {
        return None;
    }
    let score = (4 * covered - penalty, edges, count);
    Some((score, Pattern { len, starts }))
}

// Group exact copies cheaply first. A variant differing in at most two
// lines shares at least one of the first three line IDs with its prototype.
// Compare to that prototype directly, never chain A ~ B ~ C into A ~ C.
pub(super) fn find(stanzas: &[Stanza], words: &[Vec<String>]) -> Pattern {
    let marked = stanzas.iter().any(|s| s.heading == Some(Tag::Chorus));
    let total: usize = stanzas.iter().map(|s| s.key.len()).sum();
    let mut best = Pattern::default();
    let mut score = (0, 0, 0);
    const MAX_WINDOW: usize = 32;
    for len in 2..=MAX_WINDOW.min(total / 2) {
        let mut groups = HashMap::<&[usize], Vec<Occurrence>>::new();
        let mut anchors = HashMap::<(usize, usize), Vec<&[usize]>>::new();
        let mut base = 0;
        for stanza in stanzas {
            let whole =
                (len == 2 && stanza.key.len() > MAX_WINDOW).then_some((0, stanza.key.as_slice()));
            for (offset, key) in stanza.key.windows(len).enumerate().chain(whole) {
                if !stanza.can_start_chorus(offset, marked) || key.contains(&0) {
                    continue;
                }
                let edges =
                    usize::from(offset == 0) + usize::from(offset + key.len() == stanza.key.len());
                let hits = groups.entry(key).or_default();
                hits.push(Occurrence {
                    row: stanza.start + offset,
                    lyric: base + offset,
                    marked: offset == 0 && stanza.heading == Some(Tag::Chorus),
                    boundaries: edges,
                });
            }
            base += stanza.key.len();
        }

        for (&key, exact) in &groups {
            if key.len() == len {
                for anchor in key.iter().take(3).copied().enumerate() {
                    anchors.entry(anchor).or_default().push(key);
                }
                // When both lines of a couplet change, the blank lines
                // delimiting it are the only remaining structural cue.
                if len == 2 && exact.iter().any(|hit| hit.boundaries == 2) {
                    anchors.entry((2, 0)).or_default().push(key);
                }
            }
        }
        let mut repeated = false;
        let mut seen = HashSet::new();
        let mut hits = Vec::new();
        for (&key, exact) in &groups {
            if key.iter().all(|id| *id == key[0]) {
                continue;
            }
            hits.clear();
            hits.extend(exact.iter().map(|&hit| (hit, 0)));
            if key.len() == len {
                seen.clear();
                let complete = exact.iter().any(|h| h.boundaries == 2);
                let couplet = (len == 2 && complete).then_some((2, 0));
                for anchor in key.iter().take(3).copied().enumerate().chain(couplet) {
                    let candidates = &anchors[&anchor];
                    // A ubiquitous line is a poor anchor and can turn a
                    // long document into an all-pairs comparison.
                    if candidates.len() > 64 {
                        continue;
                    }
                    for &other in candidates {
                        if other == key || !seen.insert(other) {
                            continue;
                        }
                        let variants = &groups[other];
                        let whole = complete && variants.iter().any(|h| h.boundaries == 2);
                        if let Some(cost) = difference(key, other, words, whole) {
                            hits.extend(variants.iter().map(|&hit| (hit, cost)));
                        }
                    }
                }
            }
            if hits.len() < 2 {
                continue;
            }
            repeated = true;
            let Some((rank, candidate)) = rank(&mut hits, key.len(), total, marked) else {
                continue;
            };
            if rank > score {
                best = candidate;
                score = rank;
            } else if rank == score && best != candidate {
                best = Pattern::default();
            }
        }
        if len >= 4 && !repeated {
            break;
        }
    }
    best
}
