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
    long: bool,
}

#[derive(Debug, Hash, PartialEq, Eq)]
pub struct Rhyme {
    onset: Option<Phone>,
    initial: bool,
    preceding_vowel: Option<char>,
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
                .chain(['ц', 'ц', 'а'])
                .collect();
        }
        return pronunciation.chars().collect();
    }
    // Zero ending in the genitive plural of loanwords such as диета.
    // Inherit only an attested hiatus, without changing ordinary -ие-.
    if word.ends_with('т') && word.contains("ие") {
        if let Some(stem) = exceptions
            .get(&format!("{word}а"))
            .and_then(|p| p.strip_suffix('а'))
            .filter(|s| s.contains("иэ"))
        {
            return stem.chars().collect();
        }
    }
    // In loanwords with a hard consonant before е the inflected stem
    // retains the pronunciation of the dictionary headword (кратер).
    if let Some(stem) = word.strip_suffix('а').filter(|w| w.ends_with("ер")) {
        if let Some(p) = exceptions.get(stem).filter(|p| p.ends_with("эр")) {
            return p.chars().chain(['а']).collect();
        }
    }
    // Carry over explicit overrides for the adjectival -овый / -ового pair.
    // As for the headword, it takes precedence over automatic г -> в.
    if let Some(stem) = word
        .strip_suffix("ого")
        .filter(|w| w.ends_with("ов") && w.contains('е'))
    {
        if let Some(p) = exceptions
            .get(&format!("{stem}ый"))
            .and_then(|p| p.strip_suffix("ый"))
        {
            return p.chars().chain(['о', 'г', 'о']).collect();
        }
    }
    let mut chars: Vec<_> = word.chars().collect();
    if (word.ends_with("ого") || word.ends_with("его") || word.ends_with("о-го"))
        && !word.ends_with("строго")
        && !matches!(
            word,
            "много"
                | "немного"
                | "намного"
                | "ого"
                | "дорого"
                | "убого"
                | "отлого"
                | "полого"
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
                // The affricate is long, just as in -тца and -дца.
                chars[out] = 'ц';
                chars[out + 1] = 'ц';
                out += 2;
                ('а', k)
            }
            ['н', 'д' | 'т', 'с', 'к', ..] => ('н', 2),
            ['т' | 'д', 'с', 'ч', ..] => ('щ', 3),
            ['д' | 'т', 'ц', ..] | ['т' | 'д', 'ч', ..] => {
                chars[out] = chars[i + 1];
                out += 1;
                (chars[i + 1], 2)
            }
            ['д' | 'т', 'с', ..] if i + 2 < chars.len() && is_vowel(chars[i + 2]) => ('с', 2),
            ['д' | 'т', 'с', ..] => ('ц', 2),
            ['с', 'ч', ..] if i == 2 && (word.starts_with("бес") || word.starts_with("рас")) => {
                ('ч', 2)
            }
            ['з' | 'ж', 'ч', ..] => ('ч', 2),
            ['с', 'ч', ..] | ['с' | 'з', 'щ', ..] => ('щ', 2),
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
    let mut chars = substitutions(word, exceptions);
    // A hyphen before a single final vowel can separate letter names.
    if chars.len() >= 3 && chars.ends_with(&['-', 'ю']) {
        chars.remove(chars.len() - 2);
    }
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
            if (matches!(c, 'и' | 'о') && prev == Some('ь'))
                || ("еяёю".contains(c) && prev.is_none_or(|p| is_vowel(p) || "ьъ-".contains(p)))
            {
                let glide = Phone {
                    sound: 'й',
                    soft: true,
                    long: false,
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
                    'и' if i + 1 < chars.len() && matches!(prev, Some('ч' | 'щ')) => 'а',
                    'е' if i + 1 < chars.len() && prev.is_some_and(|p| "жшцчщ".contains(p)) => {
                        'а'
                    }
                    'е' | 'и' if hard => 'ы',
                    'э' if i + 1 < chars.len() && prev.is_some_and(|p| !is_vowel(p)) => 'а',
                    'е' | 'я' | 'э' => 'и',
                    _ if c == 'ы' => 'ы',
                    _ => nucleus(c),
                }
            };
            tail.push(Phone {
                sound: v,
                soft: false,
                long: false,
            });
        } else if "бвгджзйклмнпрстфхцчшщ".contains(c) {
            let next = chars.get(i + 1).copied();
            let soft = "чщй".contains(c)
                || (!"жшц".contains(c) && next.is_some_and(|x| "еёиюяь".contains(x)));
            let phone = Phone {
                sound: c,
                soft,
                long: false,
            };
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
    // Track length inside the ending without charging for an extra sound.
    // Final doubles (e.g. -етт) are normally pronounced short.
    let mut end = 1;
    let length = tail.len();
    for i in 1..length {
        let p = tail[i];
        let prev = &mut tail[end - 1];
        if p.sound == prev.sound && !is_vowel(p.sound) {
            prev.soft = p.soft;
            prev.long = i + 1 < length && p.sound != 'р';
        } else {
            tail[end] = p;
            end += 1;
        }
    }
    tail.truncate(end);
    Some(Rhyme {
        onset,
        initial: at == 0,
        preceding_vowel: at
            .checked_sub(1)
            .map(|i| chars[i])
            .filter(|&p| is_vowel(p))
            .map(|p| match p {
                'о' | 'а' => 'а',
                'е' | 'и' | 'я' => 'и',
                _ => nucleus(p),
            }),
        tail,
    })
}

fn difference(a: Phone, b: Phone) -> u32 {
    if a == b {
        return 0;
    }
    if a.sound == b.sound {
        return if a.soft == b.soft { 1 } else { 2 };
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

// Rhyme support is strongest before an open stressed vowel. With two or
// more following syllables it is the ending that carries the rhyme.
fn support(a: &Rhyme, b: &Rhyme, syllables: usize) -> u32 {
    match (a.onset, b.onset) {
        (Some(x), Some(y)) => {
            let soft = u32::from(x.soft != y.soft);
            if syllables >= 2 {
                return soft;
            }
            if a.tail.len() == 1 && b.tail.len() == 1 {
                return u32::from(x != y);
            }
            // A soft hushing consonant may have a hard counterpart.
            let hissing = |c| "шщ".contains(c);
            let other =
                devoiced(x.sound) != devoiced(y.sound) && !(hissing(x.sound) && hissing(y.sound));
            soft + u32::from(other)
        }
        (None, None) if a.initial == b.initial => u32::from(
            a.tail.len() == 1 && b.tail.len() == 1 && a.preceding_vowel != b.preceding_vowel,
        ),
        _ if syllables >= 2 => {
            let soft = |r: &Rhyme| {
                r.onset
                    .map_or(matches!(r.tail[0].sound, 'и' | 'э'), |p| p.soft)
            };
            u32::from(soft(a) != soft(b))
        }
        _ if a.tail.len() == 1 && b.tail.len() == 1 => 2,
        _ => 1,
    }
}

fn labial(p: Phone) -> bool {
    "бпмвф".contains(p.sound)
}

fn sonorant(p: Phone) -> bool {
    "лмнрй".contains(p.sound)
}

// Compare consonant clusters between corresponding vowels. A missing
// consonant and a change of voicing are different from a lost syllable.
#[derive(Default)]
struct Ending {
    changes: usize,
    gaps: usize,
    sonority: bool,
    shared_labial: bool,
    glide: bool,
    voicing: bool,
    length: bool,
    soft: bool,
    final_cluster: bool,
    vowels: usize,
    consonant_cost: u32,
}

impl Ending {
    fn compare(x: &[Phone], y: &[Phone], syllables: usize) -> Self {
        let mut diff = Self::default();
        let split = |p: &Phone| is_vowel(p.sound);
        diff.vowels = x
            .iter()
            .filter(|p| split(p))
            .zip(y.iter().filter(|p| split(p)))
            .filter(|(p, q)| p != q)
            .count();
        for (i, (a, b)) in x.split(split).zip(y.split(split)).enumerate() {
            if a == b {
                continue;
            }
            diff.changes += 1;
            diff.final_cluster |= i == syllables;
            diff.gaps += a.len().abs_diff(b.len());
            // More than two separate changes or a gap of several
            // consonants cannot be a single local substitution.
            if diff.gaps > 1 || diff.changes > 2 {
                break;
            }
            let count =
                |s: &[Phone], f: fn(Phone) -> bool| s.iter().copied().filter(|&p| f(p)).count();
            let differs = |f| count(a, f) != count(b, f);
            diff.sonority |= differs(sonorant);
            diff.glide |= differs(|p| p.sound == 'й');
            diff.shared_labial |= a
                .iter()
                .copied()
                .zip(b.iter().copied())
                .any(|(p, q)| p.sound != q.sound && labial(p) && labial(q));
            diff.voicing |= differs(|p| {
                voicing(p.sound).is_none_or(|(v, _)| p.sound == v) && !"цчщх".contains(p.sound)
            });
            diff.length |= differs(|p| p.long);
            diff.soft |= differs(|p| p.soft);
            diff.consonant_cost += distance(a, b);
        }
        diff
    }

    fn medium(&self, onset: u32, syllables: usize, initial: bool) -> bool {
        if self.consonant_cost <= 3 {
            if self.soft && onset > 0 && (self.vowels > 1 || (self.vowels > 0 && syllables == 1)) {
                return false;
            }
            return true;
        }
        if self.final_cluster || (self.length && self.gaps == 0) {
            return false;
        }
        if onset != 0 {
            // A single omitted unvoiced consonant is less significant
            // in a long ending or when one word starts with the vowel.
            return self.consonant_cost == 7
                && self.gaps == 1
                && self.vowels == 0
                && !self.voicing
                && !self.sonority
                && (syllables >= 2 || initial);
        }
        if self.sonority {
            return self.vowels == 0
                && (self.glide && self.gaps == 1
                    || (!self.length && (self.consonant_cost <= 7 || self.shared_labial)));
        }
        if self.length && (self.voicing || self.vowels > 0) {
            return false;
        }
        self.vowels == 0 || (self.gaps == 1 && !self.voicing)
    }
}

pub fn score(a: &Rhyme, b: &Rhyme) -> u32 {
    let x = &a.tail[1..];
    let y = &b.tail[1..];
    let syllables = x.iter().filter(|p| is_vowel(p.sound)).count();
    let onset = support(a, b, syllables);
    let vowel = a.tail[0] != b.tail[0];
    let supports = a.onset.zip(b.onset);
    if x == y {
        if x.is_empty() {
            // With no coda or following syllables, the stressed vowel
            // alone cannot make a rich rhyme.
            if supports.is_some_and(|(p, q)| devoiced(p.sound) != devoiced(q.sound)) {
                return 46;
            }
            if vowel && a.initial && b.initial {
                return 88;
            }
            if supports.is_some_and(|(p, q)| p.sound == q.sound) && !vowel && a.tail[0].sound == 'э'
            {
                return 120;
            }
        }
        return match onset.max(u32::from(vowel)) {
            0 => 120,
            1 => 100,
            _ => 88,
        };
    }
    if syllables == 0 {
        let d = distance(x, y);
        if x.is_empty() || y.is_empty() {
            if d > 7 {
                return 0;
            }
            if let Some((p, q)) = supports {
                if p.sound != q.sound && !("чщ".contains(p.sound) && "чщ".contains(q.sound)) {
                    return 0;
                }
            }
            return 44;
        }
        if d <= 2 && onset == 0 && !vowel {
            return 80;
        }
        // Distinct terminal consonants need support from the onset or
        // the same place of articulation.
        if d > 9 {
            return 0;
        }
        if let Some((p, q)) = supports.filter(|_| onset != 0) {
            // Avoid compounding an onset change with a second change of
            // softness, except within the hushing consonants.
            if d == 5
                && !matches!((x[0].sound, y[0].sound), ('ш', 'щ') | ('щ', 'ш'))
                && (x[0].soft != y[0].soft || p.soft != q.soft)
            {
                return 0;
            }
            // -нт / -н keeps the shared cluster even with another onset.
            if d == 7 {
                if !x.starts_with(y) && !y.starts_with(x) {
                    return 0;
                }
            } else if d > 5 && !(labial(x[0]) && labial(y[0])) {
                return 0;
            }
        }
        return 64 - d - onset;
    }
    let diff = Ending::compare(x, y, syllables);
    if diff.gaps > 1 || diff.changes > 2 {
        return 0;
    }
    let penalty = diff.consonant_cost + 3 * diff.vowels as u32;
    if penalty > 16 {
        return 0;
    }
    if syllables >= 2 {
        // Long endings allow two local changes, but a replacement in
        // each cluster requires strong support and matching vowels.
        if diff.final_cluster && diff.consonant_cost > 7 {
            return 0;
        }
        if diff.changes == 2 && diff.gaps == 0 && diff.sonority && diff.vowels > 0 {
            return 0;
        }
        if diff.changes == 2
            && diff.consonant_cost >= 9
            && (diff.vowels > 1 || (onset != 0 && (diff.gaps == 0 || diff.vowels != 0)))
        {
            return 0;
        }
    }
    // A short ending cannot absorb two independent losses of support.
    // A shared cluster (e.g. -рн- / -рд-) can still carry the rhyme.
    if syllables == 1 && diff.consonant_cost > 3 {
        if diff.final_cluster
            && (penalty > 9 || (diff.vowels != 0 && (onset != 0 || diff.consonant_cost > 5)))
        {
            return 0;
        }
        if onset != 0 && !a.initial && !b.initial {
            if diff.changes != 1
                || diff.consonant_cost > 10
                || (onset > 1 && diff.consonant_cost > 7)
                || (diff.consonant_cost > 9 && (diff.gaps == 0 || diff.vowels > 0))
            {
                return 0;
            }
            let shared = x
                .iter()
                .filter(|p| !is_vowel(p.sound))
                .any(|p| y.iter().any(|q| p.sound == q.sound));
            if diff.vowels > 0 && x.last() != y.last() && !shared {
                return 0;
            }
            if diff.consonant_cost == 9
                && diff.gaps == 0
                && !diff.shared_labial
                && !shared
                && diff.sonority
            {
                return 0;
            }
        }
    }
    // A single hushing substitution in a shared cluster (шн / чн)
    // can preserve a strong rhyme despite the palatalisation change.
    if syllables == 1
        && onset <= 1
        && diff.consonant_cost == 5
        && diff.vowels == 0
        && x.len() >= 3
        && x[1..] == y[1..]
        && !is_vowel(x[1].sound)
        && matches!((x[0].sound, y[0].sound), ('ш', 'ч') | ('ч', 'ш'))
    {
        return 100;
    }
    let related = supports.is_none_or(|(p, q)| {
        p.sound == q.sound
            || (p.soft == q.soft && (sonorant(p) == sonorant(q) || (labial(p) && labial(q))))
            || ("шщ".contains(p.sound) && "шщ".contains(q.sound))
    });
    // A change of length or voicing costs less than replacing the
    // consonant itself. More syllables can compensate for a weak onset.
    let close =
        diff.consonant_cost <= 3 || (syllables >= 2 && diff.length && diff.consonant_cost == 4);
    if !diff.soft
        && close
        && (syllables >= 2 || related || onset == 0)
        && (diff.changes == 0
            || diff.vowels == 0
            || onset == 0
            || syllables >= 2
            || ((diff.length || diff.voicing) && (a.initial || b.initial)))
    {
        return 100;
    }
    // With a weak onset, length can tip a borderline rhyme into the
    // rough tier, particularly after stressed э or a second vowel change.
    if !(onset == 2 && diff.length && (a.tail[0].sound == 'э' || diff.vowels > 0))
        && diff.medium(onset, syllables, a.initial || b.initial)
    {
        96 - penalty.min(12) * 2 - onset
    } else {
        65 - penalty - onset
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
    fn support_and_length_change_quality_without_losing_weak_rhymes() {
        use crate::core::Quality::{self, *};
        for (a, b, quality) in [
            ("до́м", "то́м", Exact),
            ("поэ́т", "дуэ́т", Exact),
            ("бра́ться", "бра́тца", Exact),
            ("бра́ться", "абза́ца", Medium),
            ("вода́", "альта́", Rich),
            ("вода́", "луна́", Rough),
            ("любо́вь", "бобо́в", Medium),
            ("любо́вь", "авиамаяко́в", Rough),
            ("морде́нт", "анте́нн", Rough),
            ("ещё́", "отсчё́т", Rough),
            ("и́", "ы́", Medium),
            ("ко́шка", "него́же", Rough),
            ("мо́ре", "бо́рю", Rich),
            ("радиокомпара́тора", "генера́тора", Exact),
        ] {
            let score = compare(a, b);
            assert_ne!(score, 0, "{a} / {b}");
            assert_eq!(Quality::of(score), quality, "{a} / {b}");
            assert_eq!(score, compare(b, a), "{a} / {b}");
        }
        assert_eq!(compare("вода́", "ма́к"), 0);
        assert_eq!(compare("мо́ре", "ско́льзкость"), 0);
        assert_eq!(compare("поэ́т", "те́кст"), 0);
    }

    #[test]
    fn inflections_inherit_only_recognized_pronunciations() {
        let mut exceptions = Exceptions::from([
            ("диета".into(), "диэта".into()),
            ("кратер".into(), "кратэр".into()),
        ]);
        fn rhyme(w: &str, stress: usize, rules: &Exceptions) -> Rhyme {
            transcribe(w, stress, rules).unwrap()
        }
        let poet = rhyme("поэт", 1, &exceptions);
        assert_eq!(score(&poet, &rhyme("диет", 1, &exceptions)), 120);
        assert_eq!(
            score(
                &rhyme("генератора", 2, &exceptions),
                &rhyme("кратера", 0, &exceptions)
            ),
            120
        );
        exceptions.insert("диет".into(), "диет".into());
        assert_ne!(score(&poet, &rhyme("диет", 1, &exceptions)), 120);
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
        assert_eq!(compare("поэ́т", "дуэ́т"), 120);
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
