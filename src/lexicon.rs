//! Read-only importer for the local Rhymes 3 dictionary container.
//!
//! Imports explicit lists and the seven-slot LRU references used by Rhymes 3.
//! The cache is reset at each clause block. Counts, masks and references are
//! validated before reconstructed records are exposed to the editor.
use std::{collections::HashMap, fs, io::Read, path::Path};

use encoding_rs::WINDOWS_1251;
use flate2::read::ZlibDecoder;
mod cache;
mod pronunciation;

pub const RHYMES_FILE: &str = "rus_rhymes.dic";

#[derive(Clone, Debug)]
pub struct Entry<S = String> {
    pub word: S,
    /// Zero-based vowel index, not a UTF-8 byte offset.
    pub stress: usize,
    pub part_of_speech: &'static str,
}

// One contiguous UTF-8 buffer avoids millions of tiny heap allocations at startup.
#[derive(Debug, Default, PartialEq)]
pub struct Words {
    text: String,
    rows: Vec<Row>,
    parts: u16,
}

#[derive(Debug, PartialEq)]
struct Row {
    end: u32,
    stress: u16,
    part: u8,
    frequency: u8,
}

impl Words {
    pub fn len(&self) -> usize {
        self.rows.len()
    }

    pub fn frequency(&self, index: usize) -> u8 {
        self.rows[index].frequency
    }

    pub fn at(&self, i: usize) -> Entry<&str> {
        let start = if i == 0 {
            0
        } else {
            self.rows[i - 1].end as usize
        };
        let row = &self.rows[i];
        Entry {
            word: &self.text[start..row.end as usize],
            stress: row.stress as usize,
            part_of_speech: PARTS_OF_SPEECH
                .get(row.part as usize)
                .copied()
                .unwrap_or(""),
        }
    }

    pub fn iter(&self) -> impl Iterator<Item = Entry<&str>> {
        (0..self.len()).map(|i| self.at(i))
    }

    fn push(
        &mut self,
        prefix: &str,
        clause: &str,
        stress: usize,
        part: usize,
        frequency: u8,
    ) -> Result<(), String> {
        self.text.push_str(prefix);
        self.text.push_str(clause);
        let end = u32::try_from(self.text.len()).map_err(|_| "Словарь превышает 4 ГиБ")?;
        let stress = u16::try_from(stress).map_err(|_| "Слишком длинная основа слова")?;
        self.parts |= 1 << part;
        self.rows.push(Row {
            end,
            stress,
            part: part as u8,
            frequency,
        });
        Ok(())
    }
}

// Each group has one pronunciation from the onset of the stressed
// syllable onwards. Score it once, even if thousands of forms share it.
#[derive(Debug, PartialEq, Eq)]
pub struct Group {
    pub indices: Vec<usize>,
}

#[derive(Debug)]
pub struct Lexicon {
    pub entries: Words,
    pub source: String,
    pub clauses: usize,
    pub shared_lists: usize,
    pub cache_warning: Option<String>,
    pub cached: bool,
    pub pronunciation: crate::phonetics::Exceptions,
    word_index: Vec<usize>,
    rhyme_index: HashMap<String, Vec<Group>>,
}

const PARTS_OF_SPEECH: [&str; 10] = [
    "существительное",
    "имя собственное",
    "прилагательное",
    "местоимение",
    "глагол",
    "причастие",
    "деепричастие",
    "числительное",
    "наречие",
    "служебное",
];
const MAX_FILE: usize = 128 * 1024 * 1024;
const MAX_EXPANDED: usize = 256 * 1024 * 1024;
const MAX_ENTRIES: usize = 8_000_000;

impl Lexicon {
    #[cfg(test)]
    pub fn same_indices(&self, other: &Self) -> bool {
        self.word_index == other.word_index && self.rhyme_index == other.rhyme_index
    }

    #[cfg(test)]
    pub fn from_entries(entries: Vec<Entry>, source: String) -> Self {
        let mut words = Words::default();
        for entry in entries {
            let part = PARTS_OF_SPEECH
                .iter()
                .position(|&p| p == entry.part_of_speech)
                .unwrap_or(PARTS_OF_SPEECH.len());
            words.push("", &entry.word, entry.stress, part, 0).unwrap();
        }
        Self::index(words, source, 0, 0, Default::default())
    }

    pub fn parts_of_speech(&self) -> Vec<String> {
        let mut parts: Vec<_> = PARTS_OF_SPEECH
            .iter()
            .enumerate()
            .filter(|(i, _)| self.entries.parts & (1 << i) != 0)
            .map(|(_, p)| (*p).to_owned())
            .collect();
        parts.sort_unstable();
        parts
    }

    fn index(
        entries: Words,
        source: String,
        clauses: usize,
        shared_lists: usize,
        pronunciation: crate::phonetics::Exceptions,
    ) -> Self {
        let mut word_index: Vec<usize> = (0..entries.len()).collect();
        word_index.sort_by_cached_key(|index| entries.at(*index).word.to_lowercase());
        let mut groups = HashMap::<_, Vec<usize>>::new();
        for (index, entry) in entries.iter().enumerate() {
            let Some(sound) = crate::phonetics::transcribe(
                &entry.word.to_lowercase(),
                entry.stress,
                &pronunciation,
            ) else {
                continue;
            };
            let bucket = crate::phonetics::bucket(entry.word, entry.stress).unwrap();
            groups.entry((bucket, sound)).or_default().push(index);
        }
        let mut rhyme_index = HashMap::<String, Vec<Group>>::new();
        for ((bucket, _), indices) in groups {
            rhyme_index
                .entry(bucket)
                .or_default()
                .push(Group { indices });
        }
        for list in rhyme_index.values_mut() {
            list.sort_unstable_by_key(|group| group.indices[0]);
        }
        Self {
            entries,
            source,
            clauses,
            shared_lists,
            cache_warning: None,
            cached: false,
            pronunciation,
            word_index,
            rhyme_index,
        }
    }

    pub fn stresses(&self, word: &str) -> Vec<usize> {
        let compare = |index: usize| {
            self.entries
                .at(index)
                .word
                .chars()
                .flat_map(char::to_lowercase)
                .cmp(word.chars())
        };
        let start = self
            .word_index
            .partition_point(|index| compare(*index).is_lt());
        let mut stresses = Vec::new();
        for index in &self.word_index[start..] {
            let entry = self.entries.at(*index);
            if !compare(*index).is_eq() {
                break;
            }
            if !stresses.contains(&entry.stress) {
                stresses.push(entry.stress);
            }
        }
        stresses
    }

    pub fn rhyming_groups(&self, tail: &str) -> &[Group] {
        self.rhyme_index.get(tail).map_or(&[], Vec::as_slice)
    }

    #[cfg(any(test, feature = "smoke"))]
    pub fn load_rhymes(folder: &Path) -> Result<Self, String> {
        Self::load_cached(folder, None, false)
    }

    pub fn load_cached(folder: &Path, cache: Option<&Path>, refresh: bool) -> Result<Self, String> {
        #[cfg(test)]
        let override_path =
            std::env::var_os("POETRHYMER_TEST_DICTIONARY").map(std::path::PathBuf::from);
        #[cfg(test)]
        let folder = if folder == Path::new("Rhymes 3") {
            override_path.as_deref().unwrap_or(folder)
        } else {
            folder
        };
        let path = folder.join(RHYMES_FILE);
        let metadata = fs::metadata(&path).map_err(|e| {
            if e.kind() == std::io::ErrorKind::NotFound {
                format!("Файл {RHYMES_FILE} не найден в указанной папке.")
            } else {
                format!("Не удалось открыть {}: {e}", path.display())
            }
        })?;
        if metadata.len() > MAX_FILE as u64 {
            return Err("Словарь слишком большой для этого прототипа".into());
        }
        let pronunciation = pronunciation::read(folder).unwrap_or_default();
        let stamp = cache.and_then(|_| cache::stamp(&path, &metadata, &pronunciation));
        if !refresh {
            if let Some((file, key)) = cache.zip(stamp) {
                if let Some(mut lexicon) = cache::read(file, &key, &path) {
                    lexicon.pronunciation = pronunciation;
                    return Ok(lexicon);
                }
            }
        }
        let bytes = fs::read(&path).map_err(|e| format!("Ошибка чтения словаря: {e}"))?;
        let (prefix_data, clause_blocks, expected_forms) = unpack_container(&bytes)?;
        let prefixes = read_prefixes(&prefix_data)?;
        let (entries, shared_lists, clauses) = read_clauses(&clause_blocks, &prefixes)?;
        if entries.len() != expected_forms {
            return Err(format!(
                "Число словоформ не совпало с метаданными: {} вместо {expected_forms}",
                entries.len()
            ));
        }
        if entries.rows.is_empty() {
            return Err("В словаре не найдено поддерживаемых словоформ".into());
        }
        drop((prefix_data, clause_blocks, prefixes, bytes));
        let mut lexicon = Self::index(
            entries,
            path.display().to_string(),
            clauses,
            shared_lists,
            pronunciation,
        );
        if let Some((file, key)) = cache.zip(stamp) {
            // Never label a snapshot with the identity of a changing source.
            if fs::metadata(&path)
                .ok()
                .and_then(|m| cache::stamp(&path, &m, &lexicon.pronunciation))
                == Some(key)
            {
                if let Err(error) = cache::save(file, &key, &lexicon, clauses, shared_lists) {
                    lexicon.cache_warning = Some(format!("Не удалось сохранить кэш: {error}"));
                }
            }
        }
        Ok(lexicon)
    }
}

fn u16_at(data: &[u8], pos: usize) -> Result<u16, String> {
    let bytes = data
        .get(pos..pos + 2)
        .ok_or("Обрезанное 16-битное поле словаря")?;
    Ok(u16::from_le_bytes([bytes[0], bytes[1]]))
}

fn u32_at(data: &[u8], pos: usize) -> Result<u32, String> {
    let bytes = data
        .get(pos..pos + 4)
        .ok_or("Обрезанное 32-битное поле словаря")?;
    Ok(u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
}

/// The footer describes every compressed or raw block. Its last (20,20)
/// descriptor accounts for the file header, not another block of user data.
type UnpackedDictionary = (Vec<u8>, Vec<Vec<u8>>, usize);

fn unpack_container(data: &[u8]) -> Result<UnpackedDictionary, String> {
    if data.len() < 44 || data.get(..4) != Some(&[0x62, 0x1b, 0x93, 0x10]) {
        return Err("Неподдерживаемый формат rus_rhymes.dic (ожидается Rhymes 3)".into());
    }
    if u32_at(data, 4)? as usize != data.len() {
        return Err("Размер файла не совпадает с заголовком Rhymes".into());
    }
    let expected_expanded = u32_at(data, 8)? as usize;
    if expected_expanded > MAX_EXPANDED {
        return Err("Распакованный словарь превышает ограничение прототипа".into());
    }
    let footer_pos = (u32_at(data, 12)? as usize)
        .checked_sub(20)
        .ok_or("Повреждён адрес каталога словаря")?;
    let footer = data.get(footer_pos..).ok_or("Каталог блоков вне файла")?;
    if u32_at(footer, 0)? != 3 {
        return Err("Неизвестная версия каталога блоков Rhymes".into());
    }
    let mut groups = [0usize; 4];
    for (id, count) in groups.iter_mut().enumerate() {
        if u16_at(footer, 4 + id * 4)? as usize != id {
            return Err("Неизвестный порядок секций словаря".into());
        }
        *count = u16_at(footer, 6 + id * 4)? as usize;
    }
    let block_count = u32_at(footer, 20)? as usize;
    if groups[0] != 0
        || groups[1] != 1
        || groups[2] == 0
        || groups[3] == 0
        || block_count != groups.iter().sum::<usize>() + 1
        || footer.len() != 24 + block_count * 8
        || u32_at(footer, 24 + (block_count - 1) * 8)? != 20
        || u32_at(footer, 28 + (block_count - 1) * 8)? != 20
    {
        return Err("Некорректный каталог блоков словаря".into());
    }
    let mut prefix_data = Vec::new();
    let mut clause_blocks = Vec::new();
    let mut expected_forms = 0;
    let mut cursor = 20usize;
    let mut expanded_sum = footer.len();
    for block in 0..block_count - 1 {
        let expanded = u32_at(footer, 24 + block * 8)? as usize;
        let compressed = u32_at(footer, 28 + block * 8)? as usize;
        expanded_sum = expanded_sum
            .checked_add(expanded)
            .ok_or("Переполнение размера словаря")?;
        if expanded_sum > expected_expanded || compressed == 0 {
            return Err("Неверные размеры блоков словаря".into());
        }
        let end = cursor
            .checked_add(compressed)
            .ok_or("Переполнение смещения словаря")?;
        if end > footer_pos {
            return Err("Блок словаря пересекает каталог".into());
        }
        let encoded = data.get(cursor..end).ok_or("Обрезанный блок словаря")?;
        let decoded = if expanded == compressed {
            encoded.to_vec()
        } else {
            let decoder = ZlibDecoder::new(encoded);
            let mut out = Vec::with_capacity(expanded);
            decoder
                .take(expanded as u64 + 1)
                .read_to_end(&mut out)
                .map_err(|e| format!("Ошибка сжатого блока {block}: {e}"))?;
            if out.len() != expanded {
                return Err(format!("Неверный размер распакованного блока {block}"));
            }
            out
        };
        if block == 0 {
            if decoded.get(..7) != Some(&[3, 0, 0, 1, 0, 1, 0]) {
                return Err("Неподдерживаемая версия метаданных словаря Rhymes".into());
            }
            expected_forms = u32_at(&decoded, 11)? as usize;
            if expected_forms == 0 || expected_forms > MAX_ENTRIES {
                return Err("Неверное число словоформ в метаданных".into());
            }
        }
        if block >= groups[1] && block < groups[1] + groups[2] {
            prefix_data.extend(decoded);
        } else if block >= groups[1] + groups[2] {
            clause_blocks.push(decoded);
        }
        cursor = end;
    }
    if cursor != footer_pos || expanded_sum != expected_expanded {
        return Err("Размеры контейнера не прошли проверку".into());
    }
    Ok((prefix_data, clause_blocks, expected_forms))
}

/// One leading control byte copies a prefix; a second copies a suffix too.
/// Example: автомат-упак + [7,5,'а'] -> автомата-упак.
fn front_string(data: &[u8], cursor: &mut usize, previous: &[u8]) -> Result<Vec<u8>, String> {
    let rest = data.get(*cursor..).ok_or("Строка за пределами словаря")?;
    let len = rest
        .iter()
        .position(|b| *b == 0)
        .ok_or("Незавершённая строка словаря")?;
    let encoded = &rest[..len];
    *cursor += len + 1;
    if encoded.is_empty() {
        return Err("Пустая кодированная строка словаря".into());
    }
    let mut result = Vec::new();
    if encoded[0] < 32 {
        let prefix_len = encoded[0] as usize;
        let (suffix_len, literal_start) = if encoded.get(1).is_some_and(|b| *b < 32) {
            (encoded[1] as usize, 2)
        } else {
            (0, 1)
        };
        if prefix_len > previous.len() || suffix_len > previous.len() {
            return Err("Повреждённая ссылка сжатой строки".into());
        }
        result.extend_from_slice(&previous[..prefix_len]);
        result.extend_from_slice(&encoded[literal_start..]);
        result.extend_from_slice(&previous[previous.len() - suffix_len..]);
    } else {
        result.extend_from_slice(encoded);
    }
    if result.iter().any(|b| *b < 32) {
        return Err("Неизвестное кодирование строки словаря".into());
    }
    Ok(result)
}

fn decode_text(bytes: &[u8]) -> Result<String, String> {
    // These are dictionary fields, not standalone documents. FE FF is the
    // legitimate CP1251 sequence "юя", not a UTF-16 byte-order mark.
    let (value, errors) = WINDOWS_1251.decode_without_bom_handling(bytes);
    if errors {
        return Err("Некорректный Windows-1251 в словаре".into());
    }
    Ok(value.into_owned())
}

fn read_prefixes(data: &[u8]) -> Result<Vec<String>, String> {
    let count = u32_at(data, 4)? as usize;
    if count == 0 || count > 1_000_000 {
        return Err("Неверное число основ словаря".into());
    }
    let mut cursor = 8;
    let mut previous = Vec::new();
    let mut prefixes = Vec::with_capacity(count);
    for _ in 0..count {
        previous = front_string(data, &mut cursor, &previous)?;
        let prefix = decode_text(&previous)?;
        prefixes.push(if prefix == " " { String::new() } else { prefix });
    }
    if cursor != data.len() {
        return Err("Неожиданные данные после таблицы основ".into());
    }
    Ok(prefixes)
}

#[derive(Clone)]
struct Reference {
    prefix: usize,
    pos: usize,
    frequency: u8,
}

struct CachedList {
    mask: u16,
    references: Vec<Reference>,
}

fn read_clauses(blocks: &[Vec<u8>], prefixes: &[String]) -> Result<(Words, usize, usize), String> {
    let prefix_stress: Vec<usize> = prefixes.iter().map(|p| crate::core::syllables(p)).collect();
    let mut entries = Words::default();
    let mut shared_lists = 0;
    let mut clauses = 0;
    for data in blocks {
        let mut cursor = 0;
        let mut previous = Vec::new();
        let mut cache: [Option<CachedList>; 7] = std::array::from_fn(|_| None);
        // Front is most recent; a new explicit list replaces the back slot.
        let mut recency: Vec<usize> = (0..7).collect();
        while cursor < data.len() {
            previous = front_string(data, &mut cursor, &previous)?;
            let clause = decode_text(&previous)?;
            if !clause.chars().any(crate::core::is_vowel) {
                return Err(format!("Клаузула без ударной гласной: {clause:?}"));
            }
            let mask = u16_at(data, cursor)?;
            let count_flags = u16_at(data, cursor + 2)?;
            cursor += 4;
            if mask == 0 || mask & !0x3ff != 0 {
                return Err("Неизвестные части речи в словаре".into());
            }
            let count = (count_flags & 0x1fff) as usize;
            if count == 0 {
                return Err("Пустой список словоформ".into());
            }
            if entries.len() + count > MAX_ENTRIES {
                return Err("Число словоформ превышает ограничение импортёра".into());
            }
            let shared = (count_flags >> 13) as usize;
            let slot = if shared != 0 {
                let slot = shared - 1;
                let list = cache[slot]
                    .as_ref()
                    .ok_or("Ссылка на незаполненный слот кэша словаря")?;
                if list.mask != mask || list.references.len() != count {
                    return Err("Общий список не совпал по длине или частям речи".into());
                }
                let position = recency
                    .iter()
                    .position(|index| *index == slot)
                    .ok_or("Повреждена очередь кэша")?;
                recency.remove(position);
                shared_lists += 1;
                slot
            } else {
                let width = if mask.count_ones() > 1 { 4 } else { 3 };
                let encoded = data
                    .get(cursor..cursor + count * width)
                    .ok_or("Обрезанный список словоформ")?;
                let mut references = Vec::with_capacity(count);
                for reference in encoded.chunks_exact(width) {
                    let packed = reference[0] as usize
                        | (reference[1] as usize) << 8
                        | (reference[2] as usize) << 16;
                    let prefix = packed & 0xfffff;
                    let pos = if width == 4 {
                        reference[3] as usize
                    } else {
                        mask.trailing_zeros() as usize
                    };
                    if prefix >= prefixes.len() {
                        return Err("Ссылка на отсутствующую основу".into());
                    }
                    if pos >= PARTS_OF_SPEECH.len() || mask & (1 << pos) == 0 {
                        return Err("Некорректная часть речи словоформы".into());
                    }
                    references.push(Reference {
                        prefix,
                        pos,
                        frequency: (packed >> 20) as u8,
                    });
                }
                cursor += count * width;
                let slot = recency.pop().ok_or("Пустая очередь кэша")?;
                cache[slot] = Some(CachedList { mask, references });
                slot
            };
            recency.insert(0, slot);
            let list = cache[slot].as_ref().ok_or("Слот кэша не заполнен")?;
            for reference in &list.references {
                entries.push(
                    &prefixes[reference.prefix],
                    &clause,
                    prefix_stress[reference.prefix],
                    reference.pos,
                    reference.frequency,
                )?;
            }
            clauses += 1;
        }
    }
    Ok((entries, shared_lists, clauses))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn append_record(
        block: &mut Vec<u8>,
        clause: &str,
        mask: u16,
        count: u16,
        shared_slot: Option<u16>,
        references: &[(usize, usize)],
    ) {
        let (encoded, _, errors) = WINDOWS_1251.encode(clause);
        assert!(!errors);
        block.extend_from_slice(&encoded);
        block.push(0);
        block.extend_from_slice(&mask.to_le_bytes());
        let flags = count | shared_slot.map_or(0, |slot| (slot + 1) << 13);
        block.extend_from_slice(&flags.to_le_bytes());
        if shared_slot.is_none() {
            for (prefix, pos) in references {
                let packed = *prefix as u32 | 8 << 20;
                block.extend_from_slice(&packed.to_le_bytes()[..3]);
                if mask.count_ones() > 1 {
                    block.push(*pos as u8);
                }
            }
        }
    }

    #[test]
    fn shared_lists_preserve_recency_and_mixed_parts_of_speech() {
        let prefixes = vec!["".into(), "к".into(), "т".into()];
        let mut block = Vec::new();
        append_record(&mut block, "от", 1, 1, None, &[(1, 0)]); // slot 6
        append_record(&mut block, "ок", 1, 1, None, &[(2, 0)]); // slot 5
        append_record(&mut block, "отик", 1, 1, Some(6), &[]); // touch slot 6
        for clause in ["а", "ба", "ва", "га", "да", "жа"] {
            append_record(&mut block, clause, 1, 1, None, &[(2, 0)]);
        }
        // Touching slot 6 must protect it from the sixth subsequent insertion.
        append_record(&mut block, "ота", 1, 1, Some(6), &[]);
        let (entries, shared, clauses) = read_clauses(&[block], &prefixes).unwrap();
        assert_eq!(shared, 2);
        assert_eq!(clauses, 10);
        assert_eq!(entries.at(entries.len() - 1).word, "кота");
        assert_eq!(entries.at(2).word, "котик");
        assert_eq!(entries.frequency(2), 8);

        let mut block = Vec::new();
        append_record(&mut block, "от", 17, 2, None, &[(1, 0), (2, 4)]);
        append_record(&mut block, "ота", 17, 2, Some(6), &[]);
        let (entries, shared, _) = read_clauses(&[block], &prefixes).unwrap();
        assert_eq!(shared, 1);
        assert_eq!(entries.at(2).part_of_speech, "существительное");
        assert_eq!(entries.at(3).part_of_speech, "глагол");
    }

    #[test]
    fn quality_then_frequency_and_best_duplicate_win() {
        use crate::core::*;
        let mut words = Words::default();
        for (word, freq) in [
            ("борода", 4),
            ("еда", 7),
            ("езда", 1),
            ("борода", 0),
            ("суда", 2),
            ("черта", 5),
            ("луна", 0),
        ] {
            words.push("", word, syllables(word) - 1, 0, freq).unwrap();
        }
        let lex = Lexicon::index(words, String::new(), 0, 0, Default::default());
        let result = search_rhymes(&lex, "вода́", &SearchFilter::default(), usize::MAX);
        let order: Vec<_> = result
            .iter()
            .map(|r| (r.word.as_str(), r.frequency))
            .collect();
        assert_eq!(
            order,
            [
                ("борода", 0),
                ("езда", 1),
                ("суда", 2),
                ("еда", 7),
                ("черта", 5),
                ("луна", 0)
            ]
        );
        assert_eq!(RhymeMode::Exact.count(&result), 4);
        assert_eq!(RhymeMode::Rich.count(&result), 5);
        assert_eq!(RhymeMode::Best.count(&result), 5);
        assert_eq!(RhymeMode::All.count(&result), 6);
        assert_eq!(Quality::of(result[5].score), Quality::Rough);
    }

    #[test]
    fn shared_lists_reject_uninitialized_mismatched_and_cross_block_references() {
        let prefixes = vec!["".into()];
        let mut explicit = Vec::new();
        append_record(&mut explicit, "а", 1, 1, None, &[(0, 0)]);
        let mut shared = Vec::new();
        append_record(&mut shared, "я", 1, 1, Some(6), &[]);
        assert!(read_clauses(&[shared.clone()], &prefixes).is_err());
        assert!(read_clauses(&[explicit.clone(), shared], &prefixes).is_err());
        for (mask, count) in [(1, 2), (2, 1)] {
            let mut block = explicit.clone();
            append_record(&mut block, "я", mask, count, Some(6), &[]);
            assert!(read_clauses(&[block], &prefixes).is_err());
        }
        let mut invalid = Vec::new();
        append_record(&mut invalid, "а", 1, 1, None, &[(99, 0)]);
        assert!(read_clauses(&[invalid], &prefixes).is_err());
    }

    #[test]
    fn front_coding_copies_both_ends() {
        let (previous, _, _) = WINDOWS_1251.encode("автомат-упак");
        let next = front_string(&[7, 5, 0xe0, 0], &mut 0, &previous).unwrap();
        assert_eq!(decode_text(&next).unwrap(), "автомата-упак");
        assert!(front_string(&[31, b'a', 0], &mut 0, b"short").is_err());
    }

    // A complete single-word container made from three uncompressed blocks.
    fn write_fixture(folder: &Path, clause: &str) {
        let mut header = vec![3, 0, 0, 1, 0, 1, 0, 0, 0, 0, 0];
        header.extend_from_slice(&1u32.to_le_bytes());
        let prefixes = vec![0, 0, 0, 0, 1, 0, 0, 0, 0xe7, 0]; // з
        let mut clauses = Vec::new();
        append_record(&mut clauses, clause, 1, 1, None, &[(0, 0)]);
        let blocks = [header, prefixes, clauses];
        let mut data = vec![0; 20];
        for block in &blocks {
            data.extend_from_slice(block);
        }
        let footer = data.len() as u32 + 20;
        data.extend_from_slice(&3u32.to_le_bytes());
        for id in 0u16..4 {
            data.extend_from_slice(&id.to_le_bytes());
            data.extend_from_slice(&u16::from(id != 0).to_le_bytes());
        }
        data.extend_from_slice(&4u32.to_le_bytes());
        for length in blocks.iter().map(|b| b.len() as u32).chain([20]) {
            for _ in 0..2 {
                data.extend_from_slice(&length.to_le_bytes());
            }
        }
        let len = data.len() as u32;
        data[..4].copy_from_slice(&[0x62, 0x1b, 0x93, 0x10]);
        data[4..8].copy_from_slice(&len.to_le_bytes());
        data[8..12].copy_from_slice(&(len - 20).to_le_bytes());
        data[12..16].copy_from_slice(&footer.to_le_bytes());
        fs::write(folder.join(RHYMES_FILE), data).unwrap();
    }

    #[test]
    fn warm_cache_uses_only_source_metadata_and_can_be_refreshed() {
        let folder = tempfile::tempdir().unwrap();
        let dir = folder.path();
        let cache = dir.join("index");
        let source = dir.join(RHYMES_FILE);
        write_fixture(dir, "амок");
        let load = || Lexicon::load_cached(dir, Some(&cache), false).unwrap();
        let first = load();
        assert_eq!(first.stresses("замок"), vec![0]);
        assert_eq!(first.parts_of_speech(), ["существительное"]);
        #[cfg(windows)]
        let lock = {
            use std::os::windows::fs::OpenOptionsExt;
            let file = fs::OpenOptions::new()
                .read(true)
                .share_mode(0)
                .open(&source)
                .unwrap();
            assert!(fs::read(&source).is_err());
            file
        };
        let second = load();
        assert!(second.cached);
        assert_eq!(first.entries, second.entries);
        assert_eq!(second.entries.frequency(0), 8);
        assert_eq!(first.word_index, second.word_index);
        assert_eq!(first.rhyme_index, second.rhyme_index);
        #[cfg(windows)]
        drop(lock);
        assert!(
            !Lexicon::load_cached(dir, Some(&cache), true)
                .unwrap()
                .cached
        );
        fs::remove_file(source).unwrap();
        assert!(Lexicon::load_cached(dir, Some(&cache), false).is_err());
    }

    #[test]
    fn cache_rebuilds_on_change_damage_or_different_folder() {
        let folder = tempfile::tempdir().unwrap();
        let dir = folder.path();
        let cache = dir.join("index");
        let load = || Lexicon::load_cached(dir, Some(&cache), false).unwrap();
        write_fixture(dir, "амок");
        load();
        let valid = fs::read(&cache).unwrap();
        for i in [0, 10, valid.len() - 1] {
            let mut damaged = valid.clone();
            damaged[i] ^= 1;
            fs::write(&cache, damaged).unwrap();
            assert_eq!(load().stresses("замок"), [0]);
            assert!(load().cached);
        }
        fs::write(&cache, &valid[..60]).unwrap();
        assert_eq!(load().stresses("замок"), [0]);
        let other = tempfile::tempdir().unwrap();
        write_fixture(other.path(), "акон");
        assert_eq!(
            Lexicon::load_cached(other.path(), Some(&cache), false)
                .unwrap()
                .stresses("закон"),
            [0]
        );
        assert_eq!(load().stresses("замок"), [0]);
        write_fixture(dir, "акон");
        fs::File::options()
            .write(true)
            .open(dir.join(RHYMES_FILE))
            .unwrap()
            .set_modified(std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_500_000_000))
            .unwrap();
        assert_eq!(load().stresses("закон"), [0]);
        write_fixture(dir, "еркало");
        assert_eq!(load().stresses("зеркало"), [0]);
        let blocked = dir.join("blocked");
        fs::write(&blocked, b"file").unwrap();
        let lex = Lexicon::load_cached(dir, Some(&blocked.join("cache")), false).unwrap();
        assert_eq!(lex.stresses("зеркало"), [0]);
        assert!(lex
            .cache_warning
            .unwrap()
            .contains("Не удалось сохранить кэш"));
    }

    #[test]
    fn malformed_container_is_rejected() {
        assert!(unpack_container(&[]).is_err());
        assert!(unpack_container(&[0; 100]).is_err());
    }

    #[test]
    fn cp1251_fields_do_not_sniff_unicode_bom() {
        assert_eq!(decode_text(&[0xfe, 0xff]).unwrap(), "юя");
        assert_eq!(decode_text(&[0xff, 0xfe]).unwrap(), "яю");
    }

    #[test]
    #[ignore = "requires the user's local Rhymes installation; no dictionary is distributed"]
    fn local_dictionary_contains_required_forms_and_stresses() {
        let lexicon = Lexicon::load_rhymes(Path::new("Rhymes 3")).unwrap();
        if Path::new("Rhymes 3/rus_phonetic.dic").is_file()
            && std::env::var_os("POETRHYMER_TEST_DICTIONARY").is_none()
        {
            assert_eq!(
                lexicon.pronunciation.get("конечно").map(String::as_str),
                Some("конешно")
            );
            assert_eq!(
                lexicon.pronunciation.get("дорого").map(String::as_str),
                Some("дорого")
            );
        }
        let mut exit_stresses = lexicon.stresses("выходит");
        exit_stresses.sort_unstable();
        assert_eq!(exit_stresses, vec![0, 1]);
        assert_eq!(lexicon.shared_lists, 168_634);
        assert_eq!(lexicon.clauses, 303_190);
        assert_eq!(lexicon.entries.len(), 3_139_098);
        for (word, stress, pos) in [
            ("спеша", 1, "деепричастие"),
            ("фуража", 2, "существительное"),
            ("гаража", 2, "существительное"),
            ("замок", 0, "существительное"),
            ("замок", 1, "существительное"),
            ("Уайльд", 1, "имя собственное"),
        ] {
            assert!(
                lexicon
                    .entries
                    .iter()
                    .any(|e| e.word == word && e.stress == stress && e.part_of_speech == pos),
                "{word}/{stress}/{pos}"
            );
        }
        assert!(lexicon
            .entries
            .iter()
            .all(|e| !e.word.chars().any(char::is_control)
                && e.stress < crate::core::syllables(e.word)));
    }
}
