#[derive(Clone, Copy, Default)]
pub(crate) struct Count {
    pub value: usize,
    index: usize,
    pub first: Option<usize>,
    pub approximate: bool,
}

pub(crate) fn counts(text: &str) -> Vec<Option<Count>> {
    crate::core::parse_lines(text)
        .into_iter()
        .map(|line| {
            let s = &text[line.span];
            if line.section.is_some() || s.trim().is_empty() || super::plain_label(s) {
                return None;
            }
            let mut count = Count {
                value: line.syllables,
                index: line.index,
                first: None,
                approximate: false,
            };
            // A Latin vowel group is only an estimate, especially for silent vowels.
            for word in s
                .split(|c: char| !c.is_ascii_alphabetic())
                .filter(|s| !s.is_empty())
            {
                count.approximate = true;
                let mut vowel = false;
                for c in word.bytes() {
                    let next = b"aeiouy".contains(&c.to_ascii_lowercase());
                    if next && !vowel {
                        count.value += 1;
                    }
                    vowel = next;
                }
            }
            Some(count)
        })
        .collect()
}

pub(crate) fn total(group: &[Option<Count>]) -> Option<Count> {
    let mut c = group.first().copied().flatten()?;
    if let [_, Some(next)] = group {
        c.first = Some(c.value);
        c.value += next.value;
        c.approximate |= next.approximate;
    }
    Some(c)
}

fn split_cost(long: usize, short: &[Option<Count>]) -> Option<usize> {
    let [Some(a), Some(b), ..] = short else {
        return None;
    };
    if a.index + 1 != b.index || a.value == 0 || b.value == 0 {
        return None;
    }
    let diff = long.abs_diff(a.value + b.value);
    if diff == 0 {
        Some(1)
    }
    // A slightly off-meter pair may still fit better than a missing line.
    // It stays red and is never counted as a syllable match.
    else if diff <= 2 && long > a.value.max(b.value) + 1 {
        Some(5)
    } else {
        None
    }
}

pub(super) fn consistent_pairs(a: &[Option<Count>], b: &[Option<Count>]) -> bool {
    let (long, short) = if a.len() < b.len() { (a, b) } else { (b, a) };
    let mut exact = 0;
    for (line, pair) in long.iter().zip(short.as_chunks::<2>().0) {
        match split_cost(line.unwrap().value, pair) {
            Some(1) => exact += 1,
            None => return false,
            _ => {}
        }
    }
    exact * 4 >= long.len() * 3
}

// Minimize mismatches in a section, preferring single lines on ties.
// Bound per-frame work for unusually large sections.
pub(crate) fn groups(a: &[Option<Count>], b: &[Option<Count>]) -> Vec<(usize, usize)> {
    let (n, m) = (a.len(), b.len());
    let stride = m + 1;
    let size = (n + 1).saturating_mul(stride);
    let choose = |i: usize, j: usize, plan: &[(usize, usize, usize)]| {
        let cost = |x: usize, y: usize| {
            if plan.is_empty() {
                (n - x).abs_diff(m - y) * 2
            } else if x == n || y == m {
                (n - x + m - y) * 5
            } else {
                plan[x * stride + y].0
            }
        };
        if let (Some(l), Some(r)) = (a[i], b[j]) {
            let mut best = (
                cost(i + 1, j + 1) + if l.value == r.value { 0 } else { 4 },
                1,
                1,
            );
            for (penalty, x, y) in [
                (split_cost(l.value, &b[j..]), 1, 2),
                (split_cost(r.value, &a[i..]), 2, 1),
            ] {
                if let Some(p) = penalty {
                    let candidate = cost(i + x, j + y) + p;
                    if candidate < best.0 {
                        best = (candidate, x, y);
                    }
                }
            }
            best
        } else if a[i].is_none() && b[j].is_some() && n - i > m - j {
            (cost(i + 1, j), 1, 0)
        } else if b[j].is_none() && a[i].is_some() && m - j > n - i {
            (cost(i, j + 1), 0, 1)
        } else {
            (cost(i + 1, j + 1), 1, 1)
        }
    };
    let mut plan = Vec::new();
    if size <= 100_000 && n > 0 && m > 0 {
        plan.resize(size, (0, 0, 0));
        for i in (0..n).rev() {
            for j in (0..m).rev() {
                plan[i * stride + j] = choose(i, j, &plan);
            }
        }
    }
    let mut steps = Vec::new();
    let (mut i, mut j) = (0, 0);
    while i < n || j < m {
        let (_, x, y) = if i == n {
            (0, 0, 1)
        } else if j == m {
            (0, 1, 0)
        } else if plan.is_empty() {
            choose(i, j, &plan)
        } else {
            plan[i * stride + j]
        };
        steps.push((x, y));
        i += x;
        j += y;
    }
    steps
}
