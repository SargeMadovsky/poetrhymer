//! A rhyme is compared from its stressed vowel, including the onset as a
//! separate feature. The index is deliberately coarser than the scoring rules.
use crate::core::is_vowel;
use std::collections::HashMap;

pub type Exceptions = HashMap<String, String>;

fn nucleus(v: char) -> char {
    match v {
        'я' => 'а',
        'е' => 'э',
        'ё' => 'о',
        'ю' => 'у',
        'ы' => 'и',
        x => x,
    }
}

// и/ы share the retrieval bucket, but differ in the phonetic comparison.
pub fn bucket(word: &str, stress: usize) -> Option<String> {
    let mut vowels = word.chars().filter(|&c| is_vowel(c));
    let v = vowels.nth(stress)?.to_lowercase().next()?;
    Some(format!("{}{}", nucleus(v), vowels.count()))
}

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
struct Phone {
    sound: char,
    soft: bool,
}

#[derive(Debug, Hash, PartialEq, Eq)]
pub struct Rhyme {
    onset: Option<Phone>,
    initial: bool,
    tail: Vec<Phone>,
}

fn voicing(c: char) -> Option<(char, char)> {
    match c {
        'б' | 'п' => Some(('б', 'п')),
        'в' | 'ф' => Some(('в', 'ф')),
        'г' | 'к' => Some(('г', 'к')),
        'д' | 'т' => Some(('д', 'т')),
        'ж' | 'ш' => Some(('ж', 'ш')),
        'з' | 'с' => Some(('з', 'с')),
        _ => None,
    }
}

fn substitutions(word: &str, exceptions: &Exceptions) -> Vec<char> {
    if let Some(pronunciation) = exceptions.get(word) {
        // An empty patch explicitly suppresses automatic substitutions. An
        // override inside a stem still permits a regular reflexive ending.
        if word != pronunciation && pronunciation.ends_with("ться") {
            return pronunciation
                .trim_end_matches("ться")
                .chars()
                .chain(['ц', 'а'])
                .collect();
        }
        return pronunciation.chars().collect();
    }
    let mut chars: Vec<_> = word.chars().collect();
    if (word.ends_with("ого") || word.ends_with("его"))
        && !matches!(
            word,
            "много" | "немного" | "намного" | "строго" | "дорого" | "убого"
        )
    {
        let n = chars.len();
        chars[n - 2] = 'в';
    } else if word.starts_with("сегодня") {
        chars[2] = 'в';
    }
    let mut i = 0;
    let mut out = 0;
    while i < chars.len() {
        let (ch, step) = match &chars[i..] {
            ['т', 'ь', 'с', 'я', ..] | ['т', 'с', 'я', ..] => {
                let k = if chars[i + 1] == 'ь' { 4 } else { 3 };
                chars[out] = 'ц';
                out += 1;
                ('а', k)
            }
            ['д' | 'т', 'с', ..] if i + 2 < chars.len() && is_vowel(chars[i + 2]) => ('с', 2),
            ['д' | 'т', 'ц' | 'с', ..] => ('ц', 2),
            ['с' | 'з' | 'ж', 'ч', ..] | ['с' | 'з', 'щ', ..] => ('щ', 2),
            ['т' | 'д', 'ч', ..] => ('ч', 2),
            ['с' | 'з', 'ш', ..] => ('ш', 2),
            ['с' | 'з', 'ж', ..] => ('ж', 2),
            ['л', 'н', 'ц', ..] => {
                i += 1;
                continue;
            }
            ['с', 'т', 'н' | 'л' | 'с', ..] => ('с', 2),
            ['з', 'д', 'н', ..] => ('з', 2),
            ['р', 'д', 'ц' | 'ч', ..] => ('р', 2),
            ['в', 'с', 'т', 'в', ..] => {
                i += 1;
                continue;
            }
            ['ч', 'т', 'о', ..] if i == 0 => ('ш', 1),
            ['ч', 'н', ..]
                if word.starts_with("скучн") || word == "конечно" || word == "нарочно" =>
            {
                ('ш', 1)
            }
            [c, ..] => (*c, 1),
            [] => break,
        };
        chars[out] = ch;
        out += 1;
        i += step;
    }
    chars.truncate(out);
    chars
}

pub fn transcribe(word: &str, stress: usize, exceptions: &Exceptions) -> Option<Rhyme> {
    let chars = substitutions(word, exceptions);
    let at = chars
        .iter()
        .enumerate()
        .filter(|(_, v)| is_vowel(**v))
        .nth(stress)?
        .0;
    let mut onset = None;
    let mut tail = Vec::with_capacity(chars.len() - at);
    for i in at.saturating_sub(1)..chars.len() {
        let c = chars[i];
        let prev = i.checked_sub(1).map(|j| chars[j]);
        if is_vowel(c) {
            if i < at {
                continue;
            }
            if (c == 'и' && prev == Some('ь'))
                || ("еяёю".contains(c) && prev.is_none_or(|p| is_vowel(p) || "ьъ-".contains(p)))
            {
                let glide = Phone {
                    sound: 'й',
                    soft: true,
                };
                if i == at {
                    onset = Some(glide)
                } else {
                    tail.push(glide)
                }
            }
            let hard = prev.is_some_and(|p| "жшц".contains(p));
            let v = if i == at {
                if c == 'ы' || (c == 'и' && hard) {
                    'ы'
                } else {
                    nucleus(c)
                }
            } else {
                match c {
                    'а' | 'о' => 'а',
                    'я' if i + 1 == chars.len() => 'а',
                    'е' | 'и' if hard => 'ы',
                    'е' | 'я' | 'э' => 'и',
                    _ if c == 'ы' => 'ы',
                    _ => nucleus(c),
                }
            };
            tail.push(Phone {
                sound: v,
                soft: false,
            });
        } else if "бвгджзйклмнпрстфхцчшщ".contains(c) {
            let next = chars.get(i + 1).copied();
            let soft = "чщй".contains(c)
                || (!"жшц".contains(c) && next.is_some_and(|x| "еёиюяь".contains(x)));
            let phone = Phone { sound: c, soft };
            if i < at {
                onset = Some(phone)
            } else {
                tail.push(phone)
            }
        }
    }
    // Final devoicing and regressive assimilation. В does not voice the
    // previous consonant before a vowel or a sonorant.
    let mut voice = Some(false);
    for p in tail.iter_mut().rev() {
        if let Some((voiced, unvoiced)) = voicing(p.sound) {
            if let Some(v) = voice {
                p.sound = if v { voiced } else { unvoiced };
            }
            if p.sound != 'в' {
                voice = Some(p.sound == voiced)
            }
        } else {
            voice = "хцчщ".contains(p.sound).then_some(false);
        }
    }
    tail.dedup_by(|a, b| a == b && !is_vowel(a.sound));
    Some(Rhyme {
        onset,
        initial: at == 0,
        tail,
    })
}

fn difference(a: Phone, b: Phone) -> u32 {
    if a == b {
        return 0;
    }
    if a.sound == b.sound {
        return 2;
    }
    if is_vowel(a.sound) && is_vowel(b.sound) {
        return 3;
    }
    if voicing(a.sound).is_some() && voicing(a.sound) == voicing(b.sound) {
        return 3;
    }
    for family in [
        "сзшжщцч",
        "мн",
        "рл",
        "бпфв",
        "тдцч",
        "гкх",
        "мнлрй",
        "пткбдг",
        "шжсзфвх",
    ] {
        if family.contains(a.sound) && family.contains(b.sound) {
            return 5;
        }
    }
    9
}

// Weighted alignment of the post-tonic sounds. Bound the work even for
// arbitrary text pasted into the anchor field.
fn distance(mut a: &[Phone], mut b: &[Phone]) -> u32 {
    while !a.is_empty() && a.first() == b.first() {
        a = &a[1..];
        b = &b[1..]
    }
    if a == b {
        return 0;
    }
    if a.len().abs_diff(b.len()) > 2 || a.len().max(b.len()) > 64 {
        return 100;
    }
    let mut row = [0u32; 65];
    for (j, n) in row.iter_mut().enumerate().take(b.len() + 1) {
        *n = j as u32 * 7
    }
    for &x in a {
        let mut prev = row[0];
        row[0] += 7;
        for (j, &y) in b.iter().enumerate() {
            let old = row[j + 1];
            row[j + 1] = (prev + difference(x, y)).min(7 + old.min(row[j]));
            prev = old;
        }
    }
    row[b.len()]
}

pub fn score(a: &Rhyme, b: &Rhyme) -> u32 {
    let vowel = if a.tail[0] == b.tail[0] { 0 } else { 4 };
    let onset = match (a.onset, b.onset) {
        (Some(x), Some(y)) => difference(x, y).min(6),
        (None, None) if a.initial && b.initial => 0,
        _ => 6,
    };
    let d = distance(&a.tail[1..], &b.tail[1..]) + vowel;
    if d == 0 {
        return if onset == 0 {
            120
        } else if onset <= 3 {
            110
        } else {
            100
        };
    }
    // A different coda is more significant than a voicing or softness change.
    // Do not treat every closed syllable as a loose rhyme for an open one.
    let open_closed = (a.tail.len() == 1) != (b.tail.len() == 1);
    // In loose rhymes the stressed vowel may carry a single differing
    // consonant even if the two onsets are unrelated. Keep the onset as
    // a tie-breaker, not a second full consonant substitution.
    let penalty = d + onset.div_ceil(2) + if open_closed { 5 } else { 0 };
    if penalty > 14 {
        0
    } else {
        100 - penalty * 4
    }
}

pub fn devoiced(c: char) -> char {
    voicing(c).map_or(c, |(_, unvoiced)| unvoiced)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn compare(a: &str, b: &str) -> u32 {
        let parse = |w: &str| {
            transcribe(
                &w.replace('́', ""),
                crate::core::explicit_stress(w).unwrap(),
                &Exceptions::new(),
            )
            .unwrap()
        };
        score(&parse(a), &parse(b))
    }

    #[test]
    fn transcription_pairs() {
        for (a, b) in [
            ("бра́ться", "бра́тца"),
            ("бра́ться", "ленингра́дца"),
            ("бра́ться", "петрогра́дца"),
            ("со́лнце", "саксо́нце"),
            ("у́тро", "у́тра"),
            ("са́д", "детса́д"),
            ("ме́стный", "совме́стный"),
            ("пло́д", "пло́т"),
            ("ле́стный", "преле́стный"),
        ] {
            assert_eq!(compare(a, b), 120, "{a} / {b}");
        }
        // Equal tails with different preceding consonants belong to the rich tier.
        assert_eq!(compare("ме́стный", "че́стный"), 100);
        assert_eq!(compare("поэ́т", "дуэ́т"), 100);
        assert!(compare("ро́за", "про́за") > compare("ро́за", "ро́са"));
        assert!(compare("ко́н", "со́н") > compare("ко́н", "со́нь"));
        assert!(compare("лу́к", "лю́к") > compare("лу́к", "чу́жд"));
        assert!(compare("стра́нного", "да́нного") >= 100);
        for (a, b) in [
            ("ко́шка", "подгото́вка"),
            ("пла́тье", "по-ба́бьи"),
            ("у́тро", "мину́тна"),
            ("мо́ре", "автодро́ме"),
            ("сне́г", "бале́т"),
        ] {
            let score = compare(a, b);
            assert!(score > 0 && score < 100);
        }
        assert_eq!(bucket("полет", 1), bucket("поэт", 1));
        assert_eq!(bucket("мёд", 0), bucket("ход", 0));
        assert_ne!(bucket("замок", 0), bucket("замок", 1));
    }
}
