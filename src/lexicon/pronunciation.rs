//! Optional pronunciation overrides shipped alongside the user dictionary.
//! Unknown container versions leave the general transcription rules active.
use super::{decode_text, u32_at};
use crate::phonetics::Exceptions;
use flate2::read::ZlibDecoder;
use std::{io::Read, path::Path};

pub(super) fn read(folder: &Path) -> Option<Exceptions> {
    let path = folder.join("rus_phonetic.dic");
    let mut bytes = Vec::new();
    std::fs::File::open(path)
        .ok()?
        .take(1024 * 1024)
        .read_to_end(&mut bytes)
        .ok()?;
    if bytes.get(..4)? != [0x62, 0x1b, 0x93, 7] || u32_at(&bytes, 4).ok()? as usize != bytes.len() {
        return None;
    }
    // This variant ends with a 44-byte directory, following the second zlib stream.
    let footer = bytes.len().checked_sub(44)?;
    let n = |offset| u32_at(&bytes, footer + offset).ok().map(|v| v as usize);
    if n(0)? != 2 || n(16)? != 3 {
        return None;
    }
    let start = 20usize.checked_add(n(24)?)?;
    let size = n(28)?;
    if start.checked_add(n(32)?)? != footer || size > 2_000_000 {
        return None;
    }
    let mut data = Vec::new();
    ZlibDecoder::new(bytes.get(start..footer)?)
        .take(size as u64 + 1)
        .read_to_end(&mut data)
        .ok()?;
    if data.len() != size {
        return None;
    }
    let mut result = Exceptions::new();
    for item in data.strip_suffix(&[0])?.split(|&b| b == 0) {
        let (name, spec) = item.split_at(item.iter().position(|&c| c == b'+')?);
        let mut value = name.to_vec();
        if let [_, offset, replacement @ ..] = spec {
            let start = offset.checked_sub(b'A')? as usize;
            value
                .get_mut(start..start + replacement.len())?
                .copy_from_slice(replacement);
        }
        let word = decode_text(name).ok()?;
        let pronunciation = decode_text(&value).ok()?;
        if !word
            .chars()
            .zip(pronunciation.chars())
            .all(|(a, b)| a == b || matches!((a, b), ('е', 'э') | ('ч', 'ш')))
        {
            continue;
        }
        if let (Some(w), Some(v)) = (
            word.strip_suffix("(ся)"),
            pronunciation.strip_suffix("(ся)"),
        ) {
            result.insert(w.into(), v.into());
            result.insert(format!("{w}ся"), format!("{v}ся"));
        } else {
            result.insert(word, pronunciation);
        }
    }
    Some(result)
}
