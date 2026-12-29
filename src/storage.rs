use serde::{Deserialize, Serialize};
use std::{
    fs,
    path::{Path, PathBuf},
};

/// Panel visibility is independent of the poem and of its undo history.
#[derive(Clone, Copy, Default, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PanelPreferences {
    #[serde(deserialize_with = "tab_flags")]
    pub outline_hidden: [bool; 4],
    #[serde(deserialize_with = "tab_flags")]
    pub rhymes_open: [bool; 4],
    pub pin_outline: bool,
    pub pin_rhymes: bool,
    /// Original inset and both dividers, in ten-thousandths of the editor width.
    #[serde(default)]
    pub cover_columns: Option<[u16; 3]>,
    #[serde(default)]
    pub cover_first: bool,
}

// Older sessions have three tabs.
fn tab_flags<'de, D: serde::Deserializer<'de>>(d: D) -> Result<[bool; 4], D::Error> {
    let mut result = [false; 4];
    for (slot, flag) in result.iter_mut().zip(Vec::<bool>::deserialize(d)?) {
        *slot = flag;
    }
    Ok(result)
}

pub const DEFAULT_VERSE_FONT: &str = "Georgia";
pub const DEFAULT_UI_FONT: &str = "Segoe UI";
pub const OPEN_DYSLEXIC: &str = "OpenDyslexic";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum ReadingFont {
    #[default]
    OpenDyslexic,
    Adys,
    // Both retired Latin faces already used Cadman for Russian text.
    #[serde(alias = "Lexend", alias = "DyslexicLogic")]
    Cadman,
    EvenTypeSans,
    EvenTypeFocus,
    EvenTypeSteady,
    Andika,
    #[serde(other)]
    System,
}

impl ReadingFont {
    // Alphabetical display order for both pickers and the license list.
    pub const SPECIAL: [Self; 7] = [
        Self::Adys,
        Self::Andika,
        Self::Cadman,
        Self::EvenTypeFocus,
        Self::EvenTypeSans,
        Self::EvenTypeSteady,
        Self::OpenDyslexic,
    ];

    pub fn name(self, system: &str) -> &str {
        match self {
            Self::OpenDyslexic => OPEN_DYSLEXIC,
            Self::Adys => "Adys",
            Self::Cadman => "Cadman",
            Self::EvenTypeSans => "Even Type Sans",
            Self::EvenTypeFocus => "Even Type Focus",
            Self::EvenTypeSteady => "Even Type Steady",
            Self::Andika => "Andika",
            Self::System => system,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(from = "SavedFonts")]
pub struct FontPreferences {
    pub verse: String,
    pub interface: String,
    pub reading_mode: bool,
    pub reading_fonts: [ReadingFont; 2],
}

impl Default for FontPreferences {
    fn default() -> Self {
        Self {
            verse: DEFAULT_VERSE_FONT.into(),
            interface: DEFAULT_UI_FONT.into(),
            reading_mode: false,
            reading_fonts: [ReadingFont::OpenDyslexic; 2],
        }
    }
}

// Accept both previous formats: a bundled name in a system field, or
// independent checkboxes. Only the current format is written back.
#[derive(Default, Deserialize)]
#[serde(default)]
struct SavedFonts {
    verse: Option<String>,
    interface: Option<String>,
    dyslexic_verse: bool,
    dyslexic_interface: bool,
    reading_mode: bool,
    reading_fonts: [ReadingFont; 2],
}

impl From<SavedFonts> for FontPreferences {
    fn from(saved: SavedFonts) -> Self {
        let mut fonts = Self {
            verse: saved.verse.unwrap_or_else(|| DEFAULT_VERSE_FONT.into()),
            interface: saved.interface.unwrap_or_else(|| DEFAULT_UI_FONT.into()),
            reading_mode: saved.reading_mode,
            reading_fonts: saved.reading_fonts,
        };
        fonts.migrate_bundled_font(saved.dyslexic_verse, saved.dyslexic_interface);
        fonts
    }
}

impl FontPreferences {
    pub fn migrate_bundled_font(&mut self, mut verse: bool, mut interface: bool) {
        if self.verse.eq_ignore_ascii_case(OPEN_DYSLEXIC) {
            self.verse = DEFAULT_VERSE_FONT.into();
            verse = true;
        }
        if self.interface.eq_ignore_ascii_case(OPEN_DYSLEXIC) {
            self.interface = DEFAULT_UI_FONT.into();
            interface = true;
        }
        if verse || interface {
            self.reading_mode = true;
            self.reading_fonts = [verse, interface].map(|on| {
                if on {
                    ReadingFont::OpenDyslexic
                } else {
                    ReadingFont::System
                }
            });
        }
    }

    pub fn active(&self, role: usize) -> ReadingFont {
        if self.reading_mode {
            self.reading_fonts[role]
        } else {
            ReadingFont::System
        }
    }

    pub fn verse_face(&self) -> &str {
        self.active(0).name(&self.verse)
    }

    pub fn interface_face(&self) -> &str {
        self.active(1).name(&self.interface)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(from = "SavedMeterView", into = "SavedMeterView")]
pub enum MeterView {
    #[default]
    Scheme,
    Syllables,
    Columns,
}

// The old symbols flag is also understood by builds without column view.
#[derive(Serialize, Deserialize)]
struct SavedMeterView {
    symbols: Option<bool>,
    #[serde(default)]
    syllable_columns: bool,
}

impl From<SavedMeterView> for MeterView {
    fn from(saved: SavedMeterView) -> Self {
        if saved.syllable_columns {
            Self::Columns
        } else if saved.symbols == Some(false) {
            Self::Syllables
        } else {
            Self::Scheme
        }
    }
}

impl From<MeterView> for SavedMeterView {
    fn from(view: MeterView) -> Self {
        Self {
            symbols: Some(view == MeterView::Scheme),
            syllable_columns: view == MeterView::Columns,
        }
    }
}

// Keep the two legacy session keys readable by earlier releases as well.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AnalysisOptions {
    #[serde(rename = "stress_mode")]
    pub stress: bool,
    #[serde(rename = "meter_mode")]
    pub meter: bool,
    pub syllables: bool,
    #[serde(flatten)]
    pub view: MeterView,
}

impl Default for AnalysisOptions {
    fn default() -> Self {
        Self {
            stress: false,
            meter: false,
            syllables: true,
            view: MeterView::Scheme,
        }
    }
}

impl AnalysisOptions {
    /// The text editor itself is split into syllables in both word views.
    pub fn syllable_rows(self) -> bool {
        self.meter && matches!(self.view, MeterView::Syllables | MeterView::Columns)
    }

    pub fn columns(self) -> bool {
        self.meter && self.view == MeterView::Columns
    }

    pub fn new_document() -> Self {
        Self {
            meter: true,
            ..Self::default()
        }
    }
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Draft {
    pub id: String,
    pub snapshot: crate::history::Snapshot,
    pub path: Option<PathBuf>,
    pub original: String,
    #[serde(default)]
    pub right_chosen: bool,
    pub mode: usize,
    #[serde(default)]
    pub tools: AnalysisOptions,
    pub dirty: bool,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Session {
    #[serde(default)]
    pub active_document: Option<String>,
    #[serde(default)]
    pub other_tabs: Vec<Draft>,
    #[serde(default)]
    pub active_tab: usize,
    #[serde(default)]
    pub dirty: bool,
    pub text: String,
    #[serde(default)]
    pub document_title: Option<String>,
    pub dictionary_folder: String,
    #[serde(default)]
    pub rhyme_links: Vec<crate::core::RhymeLink>,
    #[serde(default)]
    pub last_document_folder: Option<PathBuf>,
    #[serde(default)]
    pub recent_files: Vec<PathBuf>,
    #[serde(default)]
    pub file_path: Option<PathBuf>,
    #[serde(default)]
    pub compact_rhymes: bool,
    #[serde(default)]
    pub panels: PanelPreferences,
    #[serde(default)]
    pub light_theme: bool,
    #[serde(default)]
    pub fonts: FontPreferences,
    #[serde(default)]
    pub stress_marks: Vec<crate::stress::Mark>,
    #[serde(default)]
    pub meter_overrides: Vec<crate::meter::Override>,
    #[serde(default)]
    pub secondary: crate::history::Annotations,
    #[serde(flatten)]
    pub tools: AnalysisOptions,
    #[serde(default)]
    pub cover_mode: bool,
    #[serde(default)]
    pub original: String,
    #[serde(default)]
    pub right_chosen: bool,
}

/// A recovered draft is already safe in local recovery. For a named file,
/// compare with its actual contents so genuine unsaved edits remain visible.
pub fn saved_text_after_recovery(text: &str, file_path: Option<&Path>) -> Option<String> {
    match file_path {
        Some(path) => read_text(path).ok(),
        None => Some(text.to_owned()),
    }
}

pub fn documents_directory() -> PathBuf {
    #[cfg(windows)]
    unsafe {
        use windows_sys::Win32::{
            System::Com::CoTaskMemFree,
            UI::Shell::{FOLDERID_Documents, SHGetKnownFolderPath},
        };
        let mut value = std::ptr::null_mut();
        if SHGetKnownFolderPath(&FOLDERID_Documents, 0, std::ptr::null_mut(), &mut value) >= 0
            && !value.is_null()
        {
            let mut len = 0;
            while *value.add(len) != 0 {
                len += 1;
            }
            use std::os::windows::ffi::OsStringExt;
            let path = PathBuf::from(std::ffi::OsString::from_wide(std::slice::from_raw_parts(
                value, len,
            )));
            CoTaskMemFree(value.cast());
            return path;
        }
    }
    std::env::var_os("USERPROFILE")
        .or_else(|| std::env::var_os("HOME"))
        .map(PathBuf::from)
        .map(|path| path.join("Documents"))
        .unwrap_or_else(|| PathBuf::from("."))
}

pub fn default_dictionary_folder() -> PathBuf {
    #[cfg(feature = "smoke")]
    if crate::smoke_test() {
        if let Some(folder) = std::env::var_os("POETRHYMER_TEST_DICTIONARY") {
            return PathBuf::from(folder);
        }
    }
    std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(app_directory)
        .join("Rhymes 3")
}

pub fn find_dictionary_folder(preferred: &Path) -> Option<PathBuf> {
    let installed_folders = ["ProgramFiles", "ProgramFiles(x86)", "ProgramW6432"]
        .into_iter()
        .filter_map(std::env::var_os)
        .filter(|root| !root.is_empty())
        .map(|root| PathBuf::from(root).join("Rhymes 3"));
    [
        preferred.to_owned(),
        default_dictionary_folder(),
        app_directory().join("Rhymes 3"),
    ]
    .into_iter()
    .chain(installed_folders)
    .find(|folder| {
        !folder.as_os_str().is_empty() && folder.join(crate::lexicon::RHYMES_FILE).is_file()
    })
}

pub fn app_directory() -> PathBuf {
    let executable = std::env::current_exe().ok();
    if let Some(parent) = executable.as_deref().and_then(Path::parent) {
        if matches!(
            parent.file_name().and_then(|name| name.to_str()),
            Some("debug" | "release")
        ) && parent
            .parent()
            .and_then(Path::file_name)
            .is_some_and(|name| name == "target")
        {
            return parent
                .parent()
                .and_then(Path::parent)
                .unwrap_or(parent)
                .to_owned();
        }
        return parent.to_owned();
    }
    std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."))
}

fn storage_root() -> PathBuf {
    #[cfg(feature = "smoke")]
    if crate::smoke_test() {
        return app_directory().join("tmp/smoke-test");
    }
    #[cfg(test)]
    {
        // A separate, self-cleaning profile for each test thread.
        thread_local! {static TEST_ROOT:tempfile::TempDir=tempfile::tempdir().unwrap();}
        if cfg!(test) {
            return TEST_ROOT.with(|root| root.path().to_path_buf());
        }
    }
    std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(app_directory)
        .join("Poetrhymer")
}

fn data_root() -> PathBuf {
    storage_root().join("data")
}

struct Profile {
    slot: u32,
    path: PathBuf,
    _lease: fs::File,
}

static PROFILE: std::sync::OnceLock<Profile> = std::sync::OnceLock::new();

fn lock_file(path: &Path) -> std::io::Result<fs::File> {
    fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(path)
}

fn acquire_profile(root: &Path, handoff: Option<u32>) -> std::io::Result<Profile> {
    fs::create_dir_all(root)?;
    let allocation = lock_file(&root.join("profiles.lock"))?;
    allocation.lock()?;
    for slot in handoff.unwrap_or(0)..=u32::MAX {
        let path = if slot == 0 {
            root.to_owned()
        } else {
            root.join(format!("windows/{slot}"))
        };
        fs::create_dir_all(&path)?;
        let lease = lock_file(&path.join("active.lock"))?;
        // During a two-phase restart both processes briefly share the same lease.
        if handoff.is_none() {
            match lease.try_lock() {
                Ok(()) => lease.unlock()?,
                Err(fs::TryLockError::WouldBlock) => continue,
                Err(fs::TryLockError::Error(e)) => return Err(e),
            }
        }
        lease.lock_shared()?;
        return Ok(Profile {
            slot,
            path,
            _lease: lease,
        });
    }
    Err(std::io::Error::other("Нет свободного профиля"))
}

pub fn init_profile(restarting: bool) -> std::io::Result<()> {
    let handoff = restarting
        .then(|| std::env::var("POETRHYMER_SLOT").ok()?.parse().ok())
        .flatten();
    let profile = acquire_profile(&data_root(), handoff)?;
    let _ = PROFILE.set(profile);
    Ok(())
}

pub fn slot() -> u32 {
    PROFILE.get().map_or(0, |p| p.slot)
}

// All windows can reuse the same read-only dictionary snapshot.
pub fn dictionary_cache() -> PathBuf {
    storage_root().join("cache/rhymes-v4.cache")
}

pub fn data_directory() -> PathBuf {
    PROFILE
        .get()
        .map_or_else(data_root, |profile| profile.path.clone())
}

fn recovery_path() -> PathBuf {
    data_directory().join("recovery.json")
}

pub fn load_recovery() -> Option<Session> {
    let path = recovery_path();
    let read = |p: &Path| {
        fs::read(p)
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
    };
    read(&path)
        .or_else(|| read(&path.with_extension("json.bak")))
        .or_else(|| {
            (!cfg!(test) && slot() == 0)
                .then(|| {
                    let previous = app_directory().join("local-data/recovery.json");
                    read(&previous).or_else(|| read(&previous.with_extension("json.bak")))
                })
                .flatten()
        })
}

pub fn archive_session(session: &Session) -> Result<PathBuf, String> {
    let path = data_directory()
        .join("conflicts")
        .join(format!("{}.json", crate::history::new_document()));
    save_checked(
        &data_root(),
        &path,
        &serde_json::to_string(session).map_err(|e| e.to_string())?,
        None,
    )
    .map_err(|e| match e {
        SaveError::Changed(_) => "Файл архива уже существует".to_owned(),
        SaveError::Io(e) => e,
    })?;
    Ok(path)
}

pub fn save_recovery(session: &Session) -> Result<(), String> {
    let content = serde_json::to_string_pretty(session).map_err(|e| e.to_string())?;
    write_text(&recovery_path(), &content)
}

// Migrate sessions that used to make an empty, auto-tagged template
// the main document. Session "original" stores the non-primary column.
pub fn restore_cover_side(
    state: &mut crate::history::Snapshot,
    secondary: &mut String,
    right_chosen: &mut bool,
) {
    if *right_chosen && !secondary.is_empty() && !crate::formatter::has_lyrics(&state.text) {
        std::mem::swap(&mut state.text, secondary);
        *right_chosen = false;
        state.rhyme_links.clear();
        state.stress_marks = std::mem::take(&mut state.secondary.stress_marks);
        state.meter_overrides = std::mem::take(&mut state.secondary.meter_overrides);
    }
}

pub fn is_cover(path: &Path) -> bool {
    path.extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("cover"))
}

// In-memory comparison snapshot. Only the cover text belongs in .cover.
// The original is a separate .txt even when the columns change places.
pub struct CoverFile {
    pub left: String,
    pub right: String,
    pub title: Option<String>,
    pub primary_left: bool,
}

#[derive(Deserialize)]
struct LegacyCover {
    version: u32,
    left: String,
    right: String,
    title: Option<String>,
    primary_left: bool,
}

impl CoverFile {
    pub fn load(path: &Path, raw: &str, opened_txt: Option<&str>) -> Result<Self, String> {
        // Detect the previous JSON envelope, not arbitrary braces in lyrics.
        let legacy = raw.trim_start().strip_prefix('{').is_some_and(|body| {
            body.trim_start().starts_with("\"version\"")
                || (body.contains("\"primary_left\"")
                    && body.contains("\"left\"")
                    && body.contains("\"right\""))
        });
        let (left, right, title) = if legacy {
            let file: LegacyCover = serde_json::from_str(raw).map_err(|_| {
                "Не удалось прочитать файл кавера. Проверьте содержимое файла.".to_owned()
            })?;
            if file.version != 1 {
                return Err("Эта версия формата кавера не поддерживается.".into());
            }
            if file.primary_left && crate::formatter::has_lyrics(&file.right) {
                return Err("В файле кавера неверно указана основная колонка.".into());
            }
            (
                opened_txt.map(str::to_owned).unwrap_or(file.left),
                file.right,
                file.title,
            )
        } else {
            let txt = path.with_extension("txt");
            let left = match opened_txt {
                Some(text) => text.to_owned(),
                None if txt
                    .try_exists()
                    .map_err(|e| format!("Не удалось проверить оригинал TXT: {e}"))? =>
                {
                    read_text(&txt)?
                }
                None => String::new(),
            };
            (left, raw.to_owned(), None)
        };
        let primary_left = !crate::formatter::has_lyrics(&right);
        Ok(Self {
            left,
            right,
            title,
            primary_left,
        })
    }

    pub fn baseline(
        path: Option<&Path>,
        raw: Option<&str>,
        saved_original: Option<&str>,
    ) -> Option<Self> {
        let path = path.filter(|p| is_cover(p))?;
        Self::load(path, raw?, saved_original).ok()
    }

    pub fn matches(&self, text: &str, original: &str, right_chosen: bool) -> bool {
        let (left, right) = if right_chosen {
            (original, text)
        } else {
            (text, original)
        };
        self.left == left && self.right == right
    }

    pub fn comparison(&self) -> String {
        format!("Оригинал\n{}\n\nВаш кавер\n{}", self.left, self.right)
    }
}

pub fn read_text(path: &Path) -> Result<String, String> {
    let bytes = fs::read(path).map_err(|e| format!("Не удалось открыть файл: {e}"))?;
    String::from_utf8(bytes)
        .map(|mut s| {
            if s.starts_with('\u{feff}') {
                s.drain(..'\u{feff}'.len_utf8());
            }
            s
        })
        .map_err(|_| "Файл должен быть в кодировке UTF-8".into())
}

#[derive(Debug, PartialEq)]
pub enum SaveError {
    Changed(Option<String>),
    Io(String),
}

// Serialize the compare-and-replace step across all Poetrhymer windows, including
// secondary profiles. A missing destination must still be missing at commit.
pub fn save_document(path: &Path, text: &str, expected: Option<&str>) -> Result<(), SaveError> {
    save_checked(&data_root(), path, text, expected)
}

fn save_checked(
    root: &Path,
    path: &Path,
    text: &str,
    expected: Option<&str>,
) -> Result<(), SaveError> {
    let _lock = save_lock(root)?;
    let disk = disk_text(path)?;
    if disk.as_deref() != expected {
        return Err(SaveError::Changed(disk));
    }
    write_document(path, text, expected)
}

fn save_lock(root: &Path) -> Result<fs::File, SaveError> {
    let io = |e: std::io::Error| SaveError::Io(e.to_string());
    fs::create_dir_all(root).map_err(io)?;
    let lock = lock_file(&root.join("save.lock")).map_err(io)?;
    lock.try_lock()
        .map_err(|_| SaveError::Io("Идёт другое сохранение. Повторите попытку.".into()))?;
    Ok(lock)
}

fn disk_text(path: &Path) -> Result<Option<String>, SaveError> {
    if path
        .try_exists()
        .map_err(|e| SaveError::Io(e.to_string()))?
    {
        read_text(path).map(Some).map_err(SaveError::Io)
    } else {
        Ok(None)
    }
}

// Compare both files before touching either. Confirming a change to
// the cover never authorizes overwriting a different sibling TXT.
pub fn save_cover_pair(
    path: &Path,
    pair: &CoverFile,
    expected: Option<&str>,
    previous: Option<&str>,
    original_open: bool,
) -> Result<(), SaveError> {
    let _lock = save_lock(&data_root())?;
    let disk = disk_text(path)?;
    if disk.as_deref() != expected {
        return Err(SaveError::Changed(disk));
    }
    let original = pair.left.as_str();
    if !original.trim().is_empty() {
        let txt = path.with_extension("txt");
        let old = disk_text(&txt)?;
        if old.as_deref() != Some(original) {
            if original_open || (old.is_some() && old.as_deref() != previous) {
                return Err(SaveError::Io(format!(
                    "Файл «{}» изменён или открыт в другой вкладке. Выберите другое имя через Ctrl+Shift+S.",
                    txt.display()
                )));
            }
            write_document(&txt, original, old.as_deref())?;
        }
    }
    write_document(path, &pair.right, expected)
}

fn write_document(path: &Path, text: &str, expected: Option<&str>) -> Result<(), SaveError> {
    let io = |e: std::io::Error| SaveError::Io(e.to_string());
    if expected.is_none() {
        use std::io::Write;
        let parent = path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        fs::create_dir_all(parent).map_err(io)?;
        let mut file = tempfile::NamedTempFile::new_in(parent).map_err(io)?;
        file.write_all(text.as_bytes()).map_err(io)?;
        file.as_file().sync_all().map_err(io)?;
        file.persist_noclobber(path).map_err(|e| io(e.error))?;
        return Ok(());
    }
    write_impl(path, text, expected).map_err(SaveError::Io)
}

pub fn write_text(path: &Path, text: &str) -> Result<(), String> {
    write_impl(path, text, None)
}

fn write_impl(path: &Path, text: &str, expected: Option<&str>) -> Result<(), String> {
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    fs::create_dir_all(parent).map_err(|e| format!("Не удалось создать папку: {e}"))?;
    let mut backup_name = path.as_os_str().to_os_string();
    backup_name.push(".bak");
    let backup = PathBuf::from(backup_name);
    let save = || -> std::io::Result<()> {
        use std::io::Write;
        // Use unique sibling files. A failed copy must not truncate the last good backup.
        let mut file = tempfile::NamedTempFile::new_in(parent)?;
        file.write_all(text.as_bytes())?;
        file.as_file().sync_all()?;
        if path.try_exists()? {
            let mut previous = tempfile::NamedTempFile::new_in(parent)?;
            std::io::copy(&mut fs::File::open(path)?, &mut previous)?;
            previous.as_file().sync_all()?;
            if let Some(expected) = expected {
                if read_text(previous.path()).as_deref() != Ok(expected)
                    || read_text(path).as_deref() != Ok(expected)
                {
                    return Err(std::io::Error::other(
                        "Файл изменён во время записи. Повторите сохранение.",
                    ));
                }
            }
            previous.persist(&backup)?;
        } else if expected.is_some() {
            return Err(std::io::Error::other("Файл удалён во время записи."));
        }
        file.persist(path)?;
        Ok(())
    };
    save().map_err(|e| format!("Не удалось сохранить файл: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn independent_windows_keep_their_slots_until_restart_finishes() {
        let dir = tempfile::tempdir().unwrap();
        let first = acquire_profile(dir.path(), None).unwrap();
        let second = acquire_profile(dir.path(), None).unwrap();
        assert_ne!(first.path, second.path);
        let child = acquire_profile(dir.path(), Some(first.slot)).unwrap();
        drop(first);
        assert_eq!(acquire_profile(dir.path(), None).unwrap().slot, 2);
        drop(child);
        assert_eq!(acquire_profile(dir.path(), None).unwrap().slot, 0);
    }

    #[test]
    fn two_windows_and_external_deletion_cannot_clobber_disk_or_backup() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("стих.txt");
        let save =
            |text: &str, expected: Option<&str>| save_checked(dir.path(), &path, text, expected);
        save("old", None).unwrap();
        save("first", Some("old")).unwrap();
        assert_eq!(
            save("second", Some("old")),
            Err(SaveError::Changed(Some("first".into())))
        );
        assert_eq!(read_text(&path).unwrap(), "first");
        assert_eq!(read_text(&path.with_extension("txt.bak")).unwrap(), "old");
        fs::remove_file(&path).unwrap();
        assert_eq!(save("second", Some("first")), Err(SaveError::Changed(None)));
        assert!(!path.exists());
    }

    #[test]
    fn older_recovery_files_load_without_rhyme_links() {
        let session: Session =
            serde_json::from_str(r#"{"text":"строка","dictionary_folder":"Rhymes 3"}"#).unwrap();
        assert!(session.rhyme_links.is_empty());
        assert!(session.document_title.is_none());
        assert!(session.file_path.is_none());
        assert!(!session.compact_rhymes);
        assert_eq!(session.panels, PanelPreferences::default());
        assert_eq!(session.tools, AnalysisOptions::default());
        let old: Session = serde_json::from_str(
            r#"{"text":"строка","dictionary_folder":"","stress_mode":true,"meter_mode":false}"#,
        )
        .unwrap();
        assert!(old.tools.stress && old.tools.syllables && old.tools.view == MeterView::Scheme);
        assert!(!old.tools.meter);
        assert!(!session.light_theme);
        assert!(session.meter_overrides.is_empty());
        assert!(session.stress_marks.is_empty());
    }
    #[test]
    fn column_view_roundtrips_and_preserves_both_older_displays() {
        for (symbols, prior) in [(true, MeterView::Scheme), (false, MeterView::Syllables)] {
            let mut session: Session = serde_json::from_value(serde_json::json!({
                "text": "Слово", "dictionary_folder": "", "meter_mode": true, "symbols": symbols,
            }))
            .unwrap();
            assert_eq!(session.tools.view, prior);
            session.tools.view = MeterView::Columns;
            let saved = serde_json::to_value(&session).unwrap();
            assert_eq!(saved["symbols"], false);
            assert_eq!(saved["syllable_columns"], true);
            let loaded: Session = serde_json::from_value(saved).unwrap();
            assert_eq!(loaded.tools, session.tools);
            assert!(loaded.tools.columns());
        }
    }

    #[test]
    fn recovered_named_file_uses_disk_baseline_and_roundtrips_path() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("Песня.txt");
        write_text(&path, "\u{feff}Первая строка\r\nЁж").unwrap();
        let session = Session {
            active_document: None,
            other_tabs: Vec::new(),
            active_tab: 0,
            dirty: false,
            text: "Первая строка\r\nЁж".into(),
            document_title: Some("Песня".into()),
            dictionary_folder: String::new(),
            rhyme_links: vec![],
            last_document_folder: Some(dir.path().into()),
            recent_files: vec![path.clone()],
            file_path: Some(path.clone()),
            compact_rhymes: true,
            light_theme: true,
            fonts: FontPreferences::default(),
            panels: PanelPreferences {
                outline_hidden: [false, false, true, false],
                rhymes_open: [true, false, false, false],
                pin_rhymes: true,
                cover_columns: Some([500, 3500, 6000]),
                cover_first: true,
                ..Default::default()
            },
            stress_marks: vec![crate::stress::Mark {
                start: 0,
                word: "Первая".into(),
                vowel: Some(0),
            }],
            secondary: Default::default(),
            tools: AnalysisOptions {
                stress: true,
                meter: true,
                view: MeterView::Syllables,
                syllables: false,
            },
            cover_mode: false,
            original: "Идёт дождь".into(),
            right_chosen: true,
            meter_overrides: vec![crate::meter::Override {
                scope: crate::meter::Scope::Line,
                start: 0,
                guard: Some("Первая строка\r".into()),
                choice: crate::meter::Choice::Regular(crate::meter::Meter::Trochee),
                feet: Some(3),
            }],
        };
        let restored: Session =
            serde_json::from_slice(&serde_json::to_vec(&session).unwrap()).unwrap();
        assert!(restored.light_theme);
        assert_eq!(restored.file_path, Some(path.clone()));
        assert!(restored.compact_rhymes);
        assert_eq!(restored.panels, session.panels);
        assert_eq!(restored.tools, session.tools);
        assert_eq!(restored.original, "Идёт дождь");
        assert!(restored.right_chosen);
        assert_eq!(restored.meter_overrides, session.meter_overrides);
        assert_eq!(restored.stress_marks, session.stress_marks);
        let baseline = saved_text_after_recovery(&restored.text, restored.file_path.as_deref());
        assert_eq!(baseline.as_deref(), Some(restored.text.as_str()));
        assert_ne!(baseline.as_deref(), Some("Новая правка"));
        assert_eq!(
            saved_text_after_recovery("", Some(&dir.path().join("missing.txt"))),
            None
        );
        assert_eq!(
            saved_text_after_recovery("Автосохранённый черновик", None).as_deref(),
            Some("Автосохранённый черновик")
        );
    }
    #[test]
    fn saving_preserves_unrelated_temp_file() {
        let dir = tempfile::tempdir().unwrap();
        let other = dir.path().join("poem.txt.poetrhymer-tmp");
        fs::write(&other, "other").unwrap();
        write_text(&dir.path().join("poem.txt"), "text").unwrap();
        assert_eq!(read_text(&other).unwrap(), "other");
    }

    #[test]
    fn failed_backup_keeps_original_and_cleans_up() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("poem.txt");
        fs::write(&path, "original").unwrap();
        fs::create_dir(dir.path().join("poem.txt.bak")).unwrap();
        assert!(write_text(&path, "replacement").is_err());
        assert_eq!(read_text(&path).unwrap(), "original");
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 2);
    }

    #[test]
    fn save_twice_preserves_previous_file_and_utf8() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("poem.txt");
        write_text(&path, "Первая строка\r\nЁж").unwrap();
        write_text(&path, "Вторая строка").unwrap();
        assert_eq!(read_text(&path).unwrap(), "Вторая строка");
        assert_eq!(
            read_text(&dir.path().join("poem.txt.bak")).unwrap(),
            "Первая строка\r\nЁж"
        );
    }
}
