//! DirectWrite resolves the current user's installed families, including TTC
//! faces and fonts outside the Windows Fonts directory. Persist names, not paths.
use super::egui::FontData;
use ::windows::{
    core::{w, Interface, HSTRING},
    Win32::{Foundation::BOOL, Graphics::DirectWrite::*},
};
use std::{ffi::OsString, os::windows::ffi::OsStringExt, path::PathBuf};

// Optional fixture for a separate diagnostic profile. Never install fonts or
// redistribute Adys with either build.
#[cfg(feature = "smoke")]
fn test_adys() -> Option<PathBuf> {
    let file = PathBuf::from(std::env::var_os("POETRHYMER_TEST_ADYS")?);
    (std::env::args().any(|arg| arg == "--smoke-test") && file.is_file()).then_some(file)
}

fn collection(refresh: bool) -> Option<IDWriteFontCollection> {
    // SAFETY: The out parameter starts empty. All COM objects are owned by
    // the generated bindings and live through their last method call.
    unsafe {
        let factory: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED).ok()?;
        let mut collection = None;
        factory
            .GetSystemFontCollection(&mut collection, refresh)
            .ok()?;
        collection
    }
}

// Use the same regular face to decide both eligibility and what to load.
fn text_face(family: &IDWriteFontFamily) -> Option<IDWriteFont> {
    // SAFETY: DirectWrite owns the family and returns an owned face binding.
    unsafe {
        let regular = family
            .GetFirstMatchingFont(
                DWRITE_FONT_WEIGHT_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                DWRITE_FONT_STYLE_NORMAL,
            )
            .ok()?;
        if regular.IsSymbolFont().as_bool() {
            return None;
        }
        Some(regular)
    }
}

pub(super) fn families() -> Vec<String> {
    let Some(collection) = collection(true) else {
        return Vec::new();
    };
    // SAFETY: Only valid indices from this snapshot are used. GetString
    // receives a UTF-16 buffer with one extra unit for the null terminator.
    unsafe {
        let families = (0..collection.GetFontFamilyCount()).filter_map(|i| {
            let family = collection.GetFontFamily(i).ok()?;
            text_face(&family)?;
            let names = family.GetFamilyNames().ok()?;
            let mut index = 0;
            let mut found = BOOL::default();
            names
                .FindLocaleName(w!("en-us"), &mut index, &mut found)
                .ok()?;
            if !found.as_bool() {
                index = 0;
            }
            let len = names.GetStringLength(index).ok()? as usize;
            let mut text = vec![0; len + 1];
            names.GetString(index, &mut text).ok()?;
            String::from_utf16(&text[..len]).ok()
        });
        #[cfg(feature = "smoke")]
        let families = families.chain(test_adys().map(|_| "ADYS".to_string()));
        families.collect()
    }
}

pub(super) fn load(name: &str) -> Option<FontData> {
    #[cfg(feature = "smoke")]
    if name.eq_ignore_ascii_case("Adys") {
        if let Some(file) = test_adys() {
            return Some(FontData::from_owned(std::fs::read(file).ok()?));
        }
    }
    let collection = collection(false)?;
    // SAFETY: Out parameters are initialized. The reference key is borrowed
    // from the live file object only while obtaining its local filesystem path.
    let (path, index) = unsafe {
        let mut index = 0;
        let mut found = BOOL::default();
        collection
            .FindFamilyName(&HSTRING::from(name), &mut index, &mut found)
            .ok()?;
        if !found.as_bool() {
            return None;
        }
        let family = collection.GetFontFamily(index).ok()?;
        let regular = text_face(&family)?;
        let face = regular.CreateFontFace().ok()?;
        let mut count = 0;
        face.GetFiles(&mut count, None).ok()?;
        if count != 1 {
            return None;
        }
        let mut file = None;
        face.GetFiles(&mut count, Some(&mut file)).ok()?;
        let file = file?;
        let loader: IDWriteLocalFontFileLoader = file.GetLoader().ok()?.cast().ok()?;
        let mut key = std::ptr::null_mut();
        let mut size = 0;
        file.GetReferenceKey(&mut key, &mut size).ok()?;
        let len = loader.GetFilePathLengthFromKey(key, size).ok()? as usize;
        let mut path = vec![0; len + 1];
        loader.GetFilePathFromKey(key, size, &mut path).ok()?;
        (
            PathBuf::from(OsString::from_wide(&path[..len])),
            face.GetIndex(),
        )
    };
    let mut font = FontData::from_owned(std::fs::read(path).ok()?);
    font.index = index;
    Some(font)
}
