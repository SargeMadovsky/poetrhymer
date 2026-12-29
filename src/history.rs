//! Append-only, compressed revisions. Only completed, flushed files are visible.
use std::{
    collections::VecDeque,
    fs::{self, File},
    io::{BufRead, BufReader, BufWriter, Read, Write},
    path::{Path, PathBuf},
    sync::mpsc::{self, Receiver, Sender},
    thread::JoinHandle,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use flate2::{read::ZlibDecoder, write::ZlibEncoder, Compression};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Annotations {
    pub stress_marks: Vec<crate::stress::Mark>,
    pub meter_overrides: Vec<crate::meter::Override>,
}

impl Annotations {
    pub fn validate(&mut self, text: &str) {
        crate::stress::retain_valid(text, &mut self.stress_marks);
        crate::meter::retain_valid(text, &mut self.meter_overrides);
    }
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Snapshot {
    // Only populated on undo/redo entries for a paired cover edit.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cover_edit: Option<(String, String)>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cover_position: Option<bool>,
    pub text: String,
    pub title: Option<String>,
    pub rhyme_links: Vec<crate::core::RhymeLink>,
    #[serde(default)]
    pub stress_marks: Vec<crate::stress::Mark>,
    #[serde(default)]
    pub meter_overrides: Vec<crate::meter::Override>,
    #[serde(default)]
    pub secondary: Annotations,
    // A .cover and its companion TXT can change independently on disk.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub secondary_guard: Option<[u8; 32]>,
}

impl Snapshot {
    // Undo entries carry their paired edit in memory. Persisted revisions
    // need a matching companion before they can replace its annotations.
    pub fn matches_secondary(&self, text: &str) -> bool {
        self.secondary_guard
            .is_none_or(|guard| guard == text_id(text))
    }
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Summary {
    pub id: String,
    pub document: String,
    pub title: String,
    pub path: Option<PathBuf>,
    pub reason: String,
    pub time: u64,
    pub chars: usize,
    hash: String,
    #[serde(default)]
    text_hash: Option<String>,
}

pub enum Event {
    Saved,
    Error(String),
    Catalogue(Vec<Summary>),
    Preview(String, Box<Snapshot>),
}

enum Command {
    Record(String, Box<Snapshot>, Option<PathBuf>, String, usize),
    Catalogue,
    Checkpoint(Sender<Result<(), String>>),
    Preview(String),
    FileMetadata(PathBuf, String, Sender<Metadata>),
    Stop,
}

pub struct History {
    tx: Sender<Command>,
    pub rx: Receiver<Event>,
    worker: Option<JoinHandle<()>>,
    pub pending: usize,
    queued_bytes: std::sync::Arc<std::sync::atomic::AtomicUsize>,
}

pub fn text_id(text: &str) -> [u8; 32] {
    Sha256::digest(text.as_bytes()).into()
}

pub fn new_document() -> String {
    static COUNTER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    format!(
        "{}-{}-{}",
        micros(),
        std::process::id(),
        COUNTER.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    )
}

fn micros() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_micros() as u64
}

fn header(path: &Path) -> Result<Summary, String> {
    let mut reader = BufReader::new(File::open(path).map_err(|e| e.to_string())?);
    read_header(&mut reader)
}

fn read_header(reader: &mut impl BufRead) -> Result<Summary, String> {
    let mut line = String::new();
    reader
        .take(1024 * 1024)
        .read_line(&mut line)
        .map_err(|e| e.to_string())?;
    if !line.ends_with('\n') {
        return Err("Заголовок ревизии обрезан или слишком велик".into());
    }
    let summary: Summary = serde_json::from_str(&line).map_err(|e| e.to_string())?;
    if summary.id.len() != 20
        || !summary.id.bytes().all(|b| b.is_ascii_digit())
        || summary.id.parse::<u64>().is_err()
    {
        return Err("Некорректный номер ревизии".into());
    }
    Ok(summary)
}

fn read_revision(root: &Path, id: &str) -> Result<Snapshot, String> {
    if id.is_empty() || !id.bytes().all(|b| b.is_ascii_digit()) {
        return Err("Некорректный номер ревизии".into());
    }
    let mut reader =
        BufReader::new(File::open(root.join(format!("{id}.rev"))).map_err(|e| e.to_string())?);
    let summary = read_header(&mut reader)?;
    if summary.id != id {
        return Err("Номер ревизии не совпадает с именем файла".into());
    }
    let mut bytes = Vec::new();
    ZlibDecoder::new(reader)
        .take(64 * 1024 * 1024 + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    if bytes.len() > 64 * 1024 * 1024 || hex::encode(Sha256::digest(&bytes)) != summary.hash {
        return Err("Повреждена ревизия: контрольная сумма не совпадает".into());
    }
    let mut snapshot: Snapshot = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
    // Unpaired revisions (including those from before column annotations)
    // must not clear notes on an original added later. In-memory undo states
    // instead restore the companion and its annotations together.
    snapshot.secondary_guard.get_or_insert_with(|| text_id(""));
    Ok(snapshot)
}

const MAX_REVISION: usize = 64 * 1024 * 1024;
const MAX_PENDING: usize = 256;
use std::sync::atomic::Ordering::Relaxed;

struct Size(usize);
impl Write for Size {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.0 = self.0.saturating_add(bytes.len());
        if self.0 > MAX_REVISION {
            return Err(std::io::Error::other("Снимок больше 64 МиБ"));
        }
        Ok(bytes.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

fn valid_header(path: &Path) -> Result<Summary, String> {
    let summary = header(path)?;
    if path.file_stem().and_then(|s| s.to_str()) != Some(&summary.id) {
        return Err("Некорректное имя файла ревизии".into());
    }
    Ok(summary)
}

pub type Metadata = Result<Option<Snapshot>, String>;
type Recovery = Option<(Summary, Snapshot)>;

impl History {
    pub fn open(
        root: PathBuf,
        repaint: impl Fn() + Send + 'static,
    ) -> Result<(Self, Recovery, Option<String>), String> {
        fs::create_dir_all(&root).map_err(|e| e.to_string())?;
        let mut paths = Vec::new();
        let mut warning = None;
        for entry in fs::read_dir(&root).map_err(|e| e.to_string())? {
            let path = entry.map_err(|e| e.to_string())?.path();
            if path.extension().is_some_and(|ext| ext == "rev") {
                paths.push(path);
            }
        }
        // Filenames are zero-padded monotonic IDs. Read only enough for recovery.
        paths.sort_unstable_by(|a, b| b.cmp(a));
        let mut recovered = None;
        let mut next = 0;
        for path in &paths {
            if let Ok(summary) = valid_header(path) {
                next = next.max(summary.id.parse::<u64>().unwrap());
                if let Ok(snapshot) = read_revision(&root, &summary.id) {
                    recovered = Some((summary, snapshot));
                    break;
                }
            }
            warning = Some("Последняя ревизия повреждена. Исходные файлы сохранены.".into());
        }
        let queued_bytes = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let reserved = queued_bytes.clone();
        let (tx, commands) = mpsc::channel();
        let (events, rx) = mpsc::channel();
        let worker = std::thread::spawn(move || {
            let mut catalogue = VecDeque::new();
            let mut queue = VecDeque::new();
            let mut last_error = String::new();
            let mut stopping = false;
            loop {
                let command = commands.recv_timeout(Duration::from_millis(500));
                if matches!(command, Ok(Command::Catalogue | Command::FileMetadata(..))) {
                    let mut retry = Vec::new();
                    let loading = !paths.is_empty();
                    for path in paths.drain(..) {
                        match valid_header(&path) {
                            Ok(summary) => catalogue.push_back(summary),
                            Err(_) => {
                                // A temporarily locked or moved file can contain the newest
                                // annotation. Only skip headers that are readable but corrupt.
                                if File::open(&path).is_err() {
                                    retry.push(path);
                                }
                                let _ = events.send(Event::Error(
                                    "Часть истории недоступна. Файлы сохранены.".into(),
                                ));
                            }
                        }
                    }
                    if loading {
                        catalogue
                            .make_contiguous()
                            .sort_unstable_by(|a, b| b.id.cmp(&a.id));
                    }
                    paths = retry;
                }
                match command {
                    Ok(Command::Record(document, snapshot, path, reason, size)) => {
                        queue.push_back((document, *snapshot, path, reason, size))
                    }
                    Ok(Command::Checkpoint(reply)) => {
                        let result = if queue.is_empty() {
                            Ok(())
                        } else {
                            Err(format!("Не удалось записать историю: {last_error}"))
                        };
                        let _ = reply.send(result);
                    }
                    Ok(Command::Catalogue) => {
                        let _ = events.send(Event::Catalogue(catalogue.iter().cloned().collect()));
                        repaint();
                    }
                    Ok(Command::Preview(id)) => {
                        let event = match read_revision(&root, &id) {
                            Ok(snapshot) => Event::Preview(id, Box::new(snapshot)),
                            Err(e) => Event::Error(format!("Не удалось прочитать ревизию: {e}")),
                        };
                        let _ = events.send(event);
                        repaint();
                    }
                    Ok(Command::FileMetadata(path, text, reply)) => {
                        if !paths.is_empty() {
                            let _ = reply.send(Err(
                                "История временно недоступна. Повторите открытие.".into(),
                            ));
                            repaint();
                            continue;
                        }
                        let digest = hex::encode(Sha256::digest(text.as_bytes()));
                        let snapshot = match queue
                            .iter()
                            .rev()
                            .find(|(_, s, p, _, _)| p.as_ref() == Some(&path) && s.text == text)
                        {
                            Some((_, s, _, _, _)) => Ok(Some(s.clone())),
                            None => catalogue
                                .iter()
                                .find(|entry| {
                                    entry.path.as_ref() == Some(&path)
                                        && entry.text_hash.as_ref() == Some(&digest)
                                })
                                .map(|entry| {
                                    let snapshot = read_revision(&root, &entry.id)?;
                                    if snapshot.text != text {
                                        return Err("Содержимое ревизии изменилось".into());
                                    }
                                    Ok(snapshot)
                                })
                                .transpose(),
                        };
                        let _ = reply.send(snapshot);
                        repaint();
                    }
                    Ok(Command::Stop) | Err(mpsc::RecvTimeoutError::Disconnected) => {
                        stopping = true
                    }
                    Err(mpsc::RecvTimeoutError::Timeout) => {}
                }
                while let Some((document, snapshot, path, reason, size)) = queue.front() {
                    next = micros().max(next.saturating_add(1));
                    match append(&root, next, document, snapshot, path.clone(), reason) {
                        Ok(summary) => {
                            catalogue.push_front(summary);
                            reserved.fetch_sub(*size, Relaxed);
                            queue.pop_front();
                            last_error.clear();
                            let _ = events.send(Event::Saved);
                            repaint();
                        }
                        Err(e) => {
                            if e != last_error {
                                let _ = events.send(Event::Error(format!(
                                    "Не удалось записать историю (повторим попытку): {e}"
                                )));
                                repaint();
                                last_error = e;
                            }
                            break;
                        }
                    }
                }
                if stopping {
                    break;
                }
            }
        });
        Ok((
            Self {
                tx,
                rx,
                worker: Some(worker),
                pending: 0,
                queued_bytes,
            },
            recovered,
            warning,
        ))
    }

    pub fn record(
        &mut self,
        document: &str,
        snapshot: Snapshot,
        path: Option<PathBuf>,
        reason: &str,
    ) -> Result<(), String> {
        // Account for records both in transit and awaiting a retry. Oversized
        // snapshots never reach the retry queue and cannot block later edits.
        let mut size = Size(0);
        serde_json::to_writer(&mut size, &snapshot).map_err(|e| e.to_string())?;
        if self.pending >= MAX_PENDING || self.queued_bytes.load(Relaxed) + size.0 > MAX_REVISION {
            return Err("Очередь истории заполнена".into());
        }
        self.queued_bytes.fetch_add(size.0, Relaxed);
        if self
            .tx
            .send(Command::Record(
                document.into(),
                Box::new(snapshot),
                path,
                reason.into(),
                size.0,
            ))
            .is_err()
        {
            self.queued_bytes.fetch_sub(size.0, Relaxed);
            return Err("Запись истории остановлена".into());
        }
        self.pending += 1;
        Ok(())
    }

    pub fn checkpoint(&self) -> Result<Receiver<Result<(), String>>, String> {
        let (tx, rx) = mpsc::channel();
        self.tx
            .send(Command::Checkpoint(tx))
            .map_err(|e| e.to_string())?;
        Ok(rx)
    }

    pub fn catalogue(&self) {
        let _ = self.tx.send(Command::Catalogue);
    }
    pub fn preview(&self, id: &str) {
        let _ = self.tx.send(Command::Preview(id.into()));
    }

    pub fn request_metadata(
        &self,
        path: PathBuf,
        text: String,
    ) -> Result<Receiver<Metadata>, String> {
        let (tx, rx) = mpsc::channel();
        self.tx
            .send(Command::FileMetadata(path, text, tx))
            .map_err(|e| e.to_string())?;
        Ok(rx)
    }

    #[cfg(test)]
    fn file_metadata(&self, path: PathBuf, text: String) -> Result<Option<Snapshot>, String> {
        self.request_metadata(path, text)?
            .recv_timeout(Duration::from_secs(3))
            .map_err(|e| e.to_string())?
    }

    pub fn shutdown(&mut self) {
        if let Some(worker) = self.worker.take() {
            let _ = self.tx.send(Command::Stop);
            let _ = worker.join();
        }
    }
}

impl Drop for History {
    fn drop(&mut self) {
        self.shutdown();
    }
}

fn append(
    root: &Path,
    id: u64,
    document: &str,
    snapshot: &Snapshot,
    path: Option<PathBuf>,
    reason: &str,
) -> Result<Summary, String> {
    let bytes = serde_json::to_vec(snapshot).map_err(|e| e.to_string())?;
    if bytes.len() > 64 * 1024 * 1024 {
        return Err("Слишком большая ревизия (более 64 МБ)".into());
    }
    let summary = Summary {
        id: format!("{id:020}"),
        document: document.into(),
        title: snapshot
            .title
            .as_deref()
            // Only the catalogue label is abbreviated. The snapshot keeps the full title.
            .map(|title| title.chars().take(256).collect::<String>())
            .or_else(|| {
                path.as_ref()
                    .and_then(|p| p.file_name())
                    .map(|n| n.to_string_lossy().into_owned())
            })
            .unwrap_or_else(|| "Новый текст".into()),
        path,
        reason: reason.into(),
        time: id / 1_000_000,
        chars: snapshot.text.chars().count(),
        hash: hex::encode(Sha256::digest(&bytes)),
        text_hash: Some(hex::encode(Sha256::digest(snapshot.text.as_bytes()))),
    };
    let temp = tempfile::NamedTempFile::new_in(root).map_err(|e| e.to_string())?;
    // Buffer the JSON fields and compressed payload together. Flush errors
    // must reach the checkpoint before the synced revision becomes visible.
    let mut temp = BufWriter::new(temp);
    serde_json::to_writer(&mut temp, &summary).map_err(|e| e.to_string())?;
    temp.write_all(b"\n").map_err(|e| e.to_string())?;
    let mut encoder = ZlibEncoder::new(temp, Compression::fast());
    encoder.write_all(&bytes).map_err(|e| e.to_string())?;
    let temp = encoder.finish().map_err(|e| e.to_string())?;
    let temp = temp.into_inner().map_err(|e| e.to_string())?;
    temp.as_file().sync_all().map_err(|e| e.to_string())?;
    temp.persist_noclobber(root.join(format!("{}.rev", summary.id)))
        .map_err(|e| e.to_string())?;
    Ok(summary)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn snapshot(text: &str) -> Snapshot {
        Snapshot {
            cover_edit: None,
            cover_position: None,
            text: text.into(),
            title: Some("Песня".into()),
            rhyme_links: vec![],
            stress_marks: vec![],
            secondary_guard: None,
            secondary: Annotations::default(),
            meter_overrides: vec![],
        }
    }

    #[test]
    fn long_title_roundtrips_without_overflowing_the_catalogue_header() {
        let dir = tempfile::tempdir().unwrap();
        let mut state = snapshot("Текст");
        state.title = Some("я".repeat(524_288));
        let entry = append(dir.path(), 1, "doc", &state, None, "Набор").unwrap();
        let path = dir.path().join(format!("{}.rev", entry.id));
        assert_eq!(header(&path).unwrap().title.chars().count(), 256);
        assert_eq!(
            read_revision(dir.path(), &entry.id).unwrap().title,
            state.title
        );
        let wrong_id = "00000000000000000002";
        fs::rename(path, dir.path().join(format!("{wrong_id}.rev"))).unwrap();
        assert!(read_revision(dir.path(), wrong_id).is_err());
    }

    #[test]
    fn queue_capacity_and_permanent_errors_do_not_block_later_edits() {
        let dir = tempfile::tempdir().unwrap();
        let (mut history, _, _) = History::open(dir.path().into(), || {}).unwrap();
        let mut count = Size(MAX_REVISION);
        assert!(count.write_all(b"x").is_err());
        history.queued_bytes.store(MAX_REVISION, Relaxed);
        assert!(history
            .record("doc", snapshot("error"), None, "test")
            .is_err());
        assert_eq!(history.pending, 0);
        history.queued_bytes.store(0, Relaxed);
        history.record("doc", snapshot("ok"), None, "test").unwrap();
        history.shutdown();
        assert_eq!(
            History::open(dir.path().into(), || {})
                .unwrap()
                .1
                .unwrap()
                .1
                .text,
            "ok"
        );
    }

    #[test]
    fn all_edits_survive_restart_and_documents_stay_separate() {
        let dir = tempfile::tempdir().unwrap();
        let (mut history, recovered, _) = History::open(dir.path().into(), || {}).unwrap();
        assert!(recovered.is_none());
        for n in 0..175 {
            history
                .record("first", snapshot(&format!("Строка {n}")), None, "Набор")
                .unwrap();
        }
        history
            .record("second", snapshot("Другая песня"), None, "Новый документ")
            .unwrap();
        history
            .checkpoint()
            .unwrap()
            .recv_timeout(Duration::from_secs(3))
            .unwrap()
            .unwrap();
        history.shutdown();
        let (mut history, recovered, warning) = History::open(dir.path().into(), || {}).unwrap();
        assert!(warning.is_none());
        let (summary, state) = recovered.unwrap();
        assert_eq!(summary.document, "second");
        assert_eq!(state.text, "Другая песня");
        assert_eq!(state.title.as_deref(), Some("Песня"));
        history.catalogue();
        let Event::Catalogue(entries) = history.rx.recv().unwrap() else {
            panic!()
        };
        assert_eq!(entries.len(), 176);
        let old = read_revision(dir.path(), &entries[175].id).unwrap();
        history
            .record("first", old, None, "Восстановление")
            .unwrap();
        history.shutdown();
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 177);
        assert_eq!(
            read_revision(dir.path(), &entries[1].id).unwrap().text,
            "Строка 174"
        );
    }

    #[test]
    fn incomplete_and_corrupt_revisions_do_not_replace_valid_recovery() {
        let dir = tempfile::tempdir().unwrap();
        append(dir.path(), 1, "doc", &snapshot("Сохранено"), None, "Набор").unwrap();
        append(dir.path(), 2, "doc", &snapshot("Повреждено"), None, "Набор").unwrap();
        let path = dir.path().join("00000000000000000002.rev");
        let mut bytes = fs::read(&path).unwrap();
        bytes.truncate(bytes.len() - 8);
        fs::write(path, bytes).unwrap();
        fs::write(dir.path().join("unfinished.tmp"), b"partial write").unwrap();
        let (_history, recovered, warning) = History::open(dir.path().into(), || {}).unwrap();
        assert!(warning.is_some());
        assert_eq!(recovered.unwrap().1.text, "Сохранено");
        assert!(read_revision(dir.path(), "../outside").is_err());
    }

    #[test]
    fn manual_links_and_file_path_survive() {
        let dir = tempfile::tempdir().unwrap();
        let mut state = snapshot("Не спеша\nФуража");
        state
            .rhyme_links
            .push(crate::core::RhymeLink::new(&state.text, 1, Some(0), "спеша".into()).unwrap());
        state.stress_marks.push(crate::stress::Mark {
            start: state.text.find("Фуража").unwrap(),
            word: "Фуража".into(),
            vowel: Some(2),
        });
        let path = PathBuf::from("C:/lyrics/песня.txt");
        let summary = append(
            dir.path(),
            42,
            "doc",
            &state,
            Some(path.clone()),
            "Сохранение",
        )
        .unwrap();
        assert_eq!(
            header(&dir.path().join(format!("{}.rev", summary.id)))
                .unwrap()
                .path,
            Some(path)
        );
        let state = read_revision(dir.path(), &summary.id).unwrap();
        assert!(state.rhyme_links[0].is_valid(&state.text));
        assert_eq!(state.stress_marks.len(), 1);
        assert_eq!(state.stress_marks[0].vowel, Some(2));
    }

    #[test]
    fn unpaired_revisions_cannot_clear_a_later_originals_marks() {
        let dir = tempfile::tempdir().unwrap();
        let state = snapshot("Черновик");
        let entry = append(dir.path(), 1, "doc", &state, None, "Набор").unwrap();
        let revision = read_revision(dir.path(), &entry.id).unwrap();
        assert!(revision.matches_secondary(""));
        assert!(!revision.matches_secondary("Оригинал"));
    }

    #[test]
    fn reopening_a_file_restores_only_metadata_for_matching_text() {
        let dir = tempfile::tempdir().unwrap();
        let path = PathBuf::from("C:/lyrics/замок.txt");
        let (mut history, _, _) = History::open(dir.path().into(), || {}).unwrap();
        let mut state = snapshot("Замок");
        state.stress_marks.push(crate::stress::Mark {
            start: 0,
            word: "Замок".into(),
            vowel: Some(1),
        });
        state.meter_overrides.push(crate::meter::Override {
            scope: crate::meter::Scope::Line,
            start: 0,
            guard: Some("Замок".into()),
            choice: crate::meter::Choice::Regular(crate::meter::Meter::Iamb),
            feet: Some(2),
        });
        history
            .record("first", state, Some(path.clone()), "Ручное ударение")
            .unwrap();
        history.shutdown();
        let (history, _, _) = History::open(dir.path().into(), || {}).unwrap();
        let metadata = history
            .file_metadata(path.clone(), "Замок".into())
            .unwrap()
            .unwrap();
        assert_eq!(metadata.stress_marks[0].vowel, Some(1));
        assert_eq!(metadata.meter_overrides[0].feet, Some(2));
        assert!(history
            .file_metadata(path, "Новый замок".into())
            .unwrap()
            .is_none());
        assert!(history
            .file_metadata(PathBuf::from("C:/other/замок.txt"), "Замок".into())
            .unwrap()
            .is_none());
    }

    #[test]
    fn temporarily_unavailable_headers_are_retried_on_reopen() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().to_owned();
        let path = PathBuf::from("poem.txt");
        let (mut history, _, _) = History::open(root.clone(), || {}).unwrap();
        history
            .record("doc", snapshot("Замок"), Some(path.clone()), "Правка")
            .unwrap();
        history.shutdown();
        let (history, _, _) = History::open(root.clone(), || {}).unwrap();
        let rev = fs::read_dir(&root).unwrap().next().unwrap().unwrap().path();
        let offline = root.join("offline");
        fs::rename(&rev, &offline).unwrap();
        assert!(history.file_metadata(path.clone(), "Замок".into()).is_err());
        fs::rename(&offline, &rev).unwrap();
        assert!(history
            .file_metadata(path, "Замок".into())
            .unwrap()
            .is_some());
    }

    #[test]
    fn matching_but_unreadable_revision_does_not_mean_no_metadata() {
        let dir = tempfile::tempdir().unwrap();
        let path = PathBuf::from("poem.txt");
        let (mut history, _, _) = History::open(dir.path().to_owned(), || {}).unwrap();
        history
            .record("doc", snapshot("Замок"), Some(path.clone()), "Правка")
            .unwrap();
        history.checkpoint().unwrap().recv().unwrap().unwrap();
        let rev = fs::read_dir(dir.path())
            .unwrap()
            .next()
            .unwrap()
            .unwrap()
            .path();
        fs::write(rev, b"incomplete").unwrap();
        assert!(history.file_metadata(path, "Замок".into()).is_err());
    }

    #[test]
    #[ignore = "local disk and parsing workload"]
    fn long_editing_session() {
        let dir = tempfile::tempdir().unwrap();
        let (mut history, _, _) = History::open(dir.path().to_owned(), || {}).unwrap();
        let too_big = snapshot(&"a".repeat(MAX_REVISION));
        assert!(history
            .record("doc", too_big, None, "Большой файл")
            .is_err());
        assert_eq!(history.pending, 0);
        let mut document = (0..1000)
            .map(|i| format!("Над рекой горит закат {i}\n"))
            .collect::<String>();
        let start = std::time::Instant::now();
        for _ in 0..200 {
            document.push('я');
            history
                .record("doc", snapshot(&document), None, "Набор")
                .unwrap();
        }
        history.checkpoint().unwrap().recv().unwrap().unwrap();
        history.shutdown();
        let bytes: u64 = fs::read_dir(dir.path())
            .unwrap()
            .map(|e| e.unwrap().metadata().unwrap().len())
            .sum();
        println!(
            "200 snapshots, {} final bytes: {} bytes on disk in {:?}",
            document.len(),
            bytes,
            start.elapsed()
        );
        let start = std::time::Instant::now();
        let (_history, recovered, _) = History::open(dir.path().to_owned(), || {}).unwrap();
        println!("Reopen {:?}", start.elapsed());
        assert_eq!(recovered.unwrap().1.text, document);
        for passes in [3, 1] {
            let start = std::time::Instant::now();
            for _ in 0..100 {
                for _ in 0..passes {
                    std::hint::black_box(crate::core::parse_lines(&document));
                }
            }
            println!("100 frames x {passes} parses: {:?}", start.elapsed());
        }
    }

    #[test]
    fn failed_writes_are_reported_and_retried_in_order() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("history");
        let offline = dir.path().join("offline");
        let (mut history, _, _) = History::open(root.clone(), || {}).unwrap();
        fs::rename(&root, &offline).unwrap();
        fs::write(&root, b"not a directory").unwrap();
        history
            .record("doc", snapshot("Первая правка"), None, "Набор")
            .unwrap();
        assert!(matches!(
            history.rx.recv_timeout(Duration::from_secs(3)).unwrap(),
            Event::Error(_)
        ));
        assert!(history
            .checkpoint()
            .unwrap()
            .recv_timeout(Duration::from_secs(3))
            .unwrap()
            .is_err());
        history
            .record("doc", snapshot("Вторая правка"), None, "Набор")
            .unwrap();
        fs::remove_file(&root).unwrap();
        fs::rename(&offline, &root).unwrap();
        let mut saved = 0;
        let deadline = std::time::Instant::now() + Duration::from_secs(3);
        while saved < 2 {
            match history
                .rx
                .recv_timeout(deadline.saturating_duration_since(std::time::Instant::now()))
                .unwrap()
            {
                Event::Saved => saved += 1,
                Event::Error(_) => {} // The directory is briefly absent while it is moved back.
                _ => panic!("unexpected history event"),
            }
        }
        history
            .checkpoint()
            .unwrap()
            .recv_timeout(Duration::from_secs(3))
            .unwrap()
            .unwrap();
        history.shutdown();
        let (_history, recovered, _) = History::open(root.clone(), || {}).unwrap();
        assert_eq!(recovered.unwrap().1.text, "Вторая правка");
        assert_eq!(fs::read_dir(root).unwrap().count(), 2);
    }
}
