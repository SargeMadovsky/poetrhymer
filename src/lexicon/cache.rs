//! Local, disposable snapshot. Integers are little endian, independent of Rust's
//! struct layout. Bump MAGIC if import, normalization or ranking keys change.
use super::{Group, Lexicon, Row, Words, MAX_ENTRIES, PARTS_OF_SPEECH};
use sha2::{Digest, Sha256};
use std::{
    collections::HashMap,
    fs::{self, Metadata},
    io::{self, Read, Write},
    path::Path,
    time::UNIX_EPOCH,
};

const MAGIC: &[u8; 8] = b"PRDICT04";
const MAX_BYTES: usize = 256 * 1024 * 1024;
const HEADER: usize = MAGIC.len() + 32 + 32;
const ROW_BYTES: usize = 4 + 2 + 2 + 4;

// Do not open or hash the original file on a cache hit. An explicit reconnect
// bypasses this check even if somebody preserved all file timestamps.
pub(super) fn stamp(
    path: &Path,
    metadata: &Metadata,
    exceptions: &crate::phonetics::Exceptions,
) -> Option<[u8; 32]> {
    let modified = metadata.modified().ok()?.duration_since(UNIX_EPOCH).ok()?;
    let created = metadata
        .created()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .unwrap_or_default();
    let mut hash = Sha256::new();
    let mut rules: Vec<_> = exceptions.iter().collect();
    rules.sort_unstable();
    for (key, value) in rules {
        hash.update(key);
        hash.update([0]);
        hash.update(value);
        hash.update([0]);
    }
    Some(
        hash.chain_update(
            std::path::absolute(path)
                .ok()?
                .as_os_str()
                .as_encoded_bytes(),
        )
        .chain_update(metadata.len().to_le_bytes())
        .chain_update(modified.as_nanos().to_le_bytes())
        .chain_update(created.as_nanos().to_le_bytes())
        .finalize()
        .into(),
    )
}

pub(super) fn save(
    file: &Path,
    key: &[u8; 32],
    lex: &Lexicon,
    clauses: usize,
    shared: usize,
) -> io::Result<()> {
    let entries = &lex.entries;
    let text = entries.text.as_bytes();
    let limit = MAX_BYTES
        .checked_sub(HEADER + text.len())
        .ok_or_else(too_large)?;
    let needed = entries.len() * (ROW_BYTES + 4) + 20;
    if needed > limit {
        return Err(too_large());
    }
    let mut data = Vec::with_capacity(needed);
    for n in [
        entries.len(),
        clauses,
        shared,
        text.len(),
        lex.rhyme_index.len(),
    ] {
        data.extend_from_slice(&(n as u32).to_le_bytes());
    }
    for (row, &index) in entries.rows.iter().zip(&lex.word_index) {
        data.extend_from_slice(&row.end.to_le_bytes());
        data.extend_from_slice(&row.stress.to_le_bytes());
        data.push(row.part);
        data.push(row.frequency);
        data.extend_from_slice(&(index as u32).to_le_bytes());
    }
    for (tail, list) in &lex.rhyme_index {
        if data.len() + 8 + tail.len() + 4 * list.iter().map(|g| g.indices.len() + 1).sum::<usize>()
            > limit
        {
            return Err(too_large());
        }
        data.extend_from_slice(&(tail.len() as u32).to_le_bytes());
        data.extend_from_slice(tail.as_bytes());
        data.extend_from_slice(&(list.len() as u32).to_le_bytes());
        for group in list {
            data.extend_from_slice(&(group.indices.len() as u32).to_le_bytes());
            for &index in &group.indices {
                data.extend_from_slice(&(index as u32).to_le_bytes());
            }
        }
    }
    let checksum = Sha256::new()
        .chain_update(&data)
        .chain_update(text)
        .finalize();
    let parent = file.parent().unwrap_or(Path::new("."));
    fs::create_dir_all(parent)?;
    let mut tmp = tempfile::NamedTempFile::new_in(parent)?;
    tmp.write_all(MAGIC)?;
    tmp.write_all(key)?;
    tmp.write_all(&checksum)?;
    tmp.write_all(&data)?;
    tmp.write_all(text)?;
    tmp.persist(file)?;
    Ok(())
}

fn too_large() -> io::Error {
    io::Error::other("Кэш превышает 256 МиБ")
}

pub(super) fn read(file: &Path, key: &[u8; 32], source: &Path) -> Option<Lexicon> {
    let mut input = fs::File::open(file).ok()?;
    let size = usize::try_from(input.metadata().ok()?.len()).ok()?;
    if !(HEADER..=MAX_BYTES).contains(&size) {
        return None;
    }
    let mut header = [0; HEADER];
    input.read_exact(&mut header).ok()?;
    let header = header.strip_prefix(MAGIC)?.strip_prefix(key)?;
    let mut data = vec![0; size - HEADER];
    input.read_exact(&mut data).ok()?;
    if Sha256::digest(&data)[..] != *header {
        return None;
    }
    decode(&data, source)
}

fn number(data: &mut &[u8]) -> Option<usize> {
    Some(u32::from_le_bytes(data.split_off(..4)?.try_into().ok()?) as usize)
}

fn decode(mut data: &[u8], source: &Path) -> Option<Lexicon> {
    let count = number(&mut data)?;
    let clauses = number(&mut data)?;
    let shared = number(&mut data)?;
    let length = number(&mut data)?;
    let groups = number(&mut data)?;
    if !(1..=MAX_ENTRIES).contains(&count) || clauses > count || shared > clauses || groups > count
    {
        return None;
    }
    let text = std::str::from_utf8(data.split_off(data.len().checked_sub(length)?..)?).ok()?;
    let records = data.split_off(..count * ROW_BYTES)?;
    let mut rows = Vec::with_capacity(count);
    let mut parts = 0;
    let mut word_index = Vec::with_capacity(count);
    let mut start = 0;
    for record in records.as_chunks::<ROW_BYTES>().0 {
        let end = u32::from_le_bytes(record[..4].try_into().ok()?);
        let stress = u16::from_le_bytes(record[4..6].try_into().ok()?);
        let part = record[6];
        let frequency = record[7];
        let index = u32::from_le_bytes(record[8..].try_into().ok()?) as usize;
        if end <= start
            || !text.is_char_boundary(end as usize)
            || u32::from(stress) >= end - start
            || part as usize >= PARTS_OF_SPEECH.len()
            || frequency > 15
            || index >= count
        {
            return None;
        }
        rows.push(Row {
            end,
            stress,
            part,
            frequency,
        });
        parts |= 1 << part;
        word_index.push(index);
        start = end;
    }
    if start as usize != text.len() || groups > data.len() / 12 {
        return None;
    }
    let mut rhyme_index = HashMap::with_capacity(groups.min(500_000));
    let mut remaining = count;
    for _ in 0..groups {
        let n = number(&mut data)?;
        let tail = std::str::from_utf8(data.split_off(..n)?).ok()?;
        let len = number(&mut data)?;
        if len == 0 || len > remaining || len > data.len() / 8 {
            return None;
        }
        let mut list = Vec::with_capacity(len.min(500_000));
        for _ in 0..len {
            let length = number(&mut data)?;
            remaining = remaining.checked_sub(length)?;
            if length == 0 || length > data.len() / 4 {
                return None;
            }
            let mut indices = Vec::with_capacity(length);
            for _ in 0..length {
                let index = number(&mut data)?;
                if index >= count {
                    return None;
                }
                indices.push(index);
            }
            list.push(Group { indices });
        }
        if rhyme_index.insert(tail.to_owned(), list).is_some() {
            return None;
        }
    }
    if !data.is_empty() || remaining != 0 {
        return None;
    }
    Some(Lexicon {
        entries: Words {
            text: text.to_owned(),
            rows,
            parts,
        },
        source: source.display().to_string(),
        clauses,
        shared_lists: shared,
        cache_warning: None,
        cached: true,
        pronunciation: Default::default(),
        word_index,
        rhyme_index,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn invalid_utf8_boundaries_and_out_of_range_indices_are_rejected() {
        let mut words = Words::default();
        words.push("к", "от", 0, 0, 3).unwrap();
        let lex = Lexicon::index(words, String::new(), 0, 0, Default::default());
        let tmp = tempfile::tempdir().unwrap();
        let file = tmp.path().join("cache");
        save(&file, &[0; 32], &lex, 1, 0).unwrap();
        let bytes = fs::read(&file).unwrap();
        let body = &bytes[HEADER..];
        assert!(decode(body, &file).is_some());
        // Exercise the structural checks independently of the outer checksum.
        for (offset, value) in [
            (20, 1),
            (26, 255),
            (27, 16),
            (28, 1),
            (body.len() - 7, 5),
            (body.len() - 1, 255),
        ] {
            let mut bad = body.to_vec();
            bad[offset] = value;
            assert!(decode(&bad, &file).is_none());
        }
        for n in 0..body.len() {
            assert!(decode(&body[..n], &file).is_none());
        }
    }
}
