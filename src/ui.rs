pub(crate) mod baseline;
mod chrome;
mod cover;
mod cover_sync;
mod dictionary;
mod edits;
mod focus;
mod fonts;
mod hanging;
mod hints;
mod lyrics;
mod meter_grid;
mod revisions;
#[cfg(test)]
mod rhyme_tests;
mod rhymes;
mod safety;
#[cfg(feature = "smoke")]
mod smoke;
mod stress_keys;
mod tabs;
mod tag_menu;
mod theme;
mod verse_style;
mod windows;

pub(crate) use theme::Palette;
use theme::{colors_for, palette};

use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::{
    ops::Range,
    path::PathBuf,
    sync::{mpsc, Arc},
    time::{Duration, Instant, SystemTime},
};

use eframe::egui::{self, Color32, FontId, RichText, Stroke, TextFormat};
use revisions::{revision_date, save_date};

use crate::{
    core, formatter, history, history::Snapshot as DocumentState, lexicon::Lexicon, meter, restart,
    storage, stress,
};

const SAMPLE: &str = "[Куплет 1]\n«Где ты был, Семён Петрович?»\nТот ответил не спеша:\n«Поле было. Я работал.\nЗаготовил фуража».\n";
#[cfg(feature = "smoke")]
const FORMAT_DRAFT: &str = "# «Тракторист Семён Петров»\n\n**Куплет 1**\nНа рассвете над **полями**  \nИ выходит вместе с *нами*\\\n\n***Припев***\nПой!\n";
#[cfg(feature = "smoke")]
const FORMATTED_DRAFT: &str =
    "[Куплет 1]\nНа рассвете над полями\nИ выходит вместе с нами\n\n[Припев]\nПой!\n";
// Distance from the scroll area's left edge to the first letter, including input padding.
const LINE_NUMBER_GUTTER: f32 = 30.0;
const MENU_ARROW_WIDTH: f32 = 8.0;
const MORE_MENU: &str = "document_actions";

fn menu_arrow(ui: &egui::Ui, center: egui::Pos2) {
    let colors = palette(ui);
    ui.painter().add(egui::Shape::line(
        vec![
            center + egui::vec2(-MENU_ARROW_WIDTH * 0.5, -2.0),
            center + egui::vec2(0.0, 2.0),
            center + egui::vec2(MENU_ARROW_WIDTH * 0.5, -2.0),
        ],
        Stroke::new(1.5_f32, colors.ink),
    ));
}

pub(crate) fn singleline_input<'a>(ui: &egui::Ui, text: &'a mut String) -> egui::TextEdit<'a> {
    egui::TextEdit::singleline(text)
        .font(egui::TextStyle::Button)
        .margin(ui.spacing().button_padding)
}

// Keep the stronger outline local to the check box, including in borderless menus.
pub(crate) fn panel_checkbox(
    ui: &mut egui::Ui,
    value: &mut bool,
    label: impl Into<egui::WidgetText>,
) -> egui::Response {
    let colors = palette(ui);
    ui.scope(|ui| {
        let widgets = &mut ui.visuals_mut().widgets;
        widgets.inactive.bg_stroke = Stroke::new(1.0_f32, colors.muted);
        widgets.hovered.bg_stroke = Stroke::new(1.5_f32, colors.accent);
        widgets.active.bg_stroke = widgets.hovered.bg_stroke;
        ui.checkbox(value, label)
    })
    .inner
}

fn multiline_input<'a>(ui: &egui::Ui, text: &'a mut dyn egui::TextBuffer) -> egui::TextEdit<'a> {
    egui::TextEdit::multiline(text).margin(ui.spacing().button_padding)
}

fn verse_font(size: f32) -> FontId {
    FontId::new(size, egui::FontFamily::Name("verse".into()))
}

const RHYMES_WEBSITE: &str = "https://rifmovnik.ru/";
const RHYMES_DOWNLOAD: &str = "https://rifmovnik.ru/files/3/rhymes-3.7-setup.exe";

struct Selection {
    span: Range<usize>,
    word: String,
    line: usize,
    suggested_anchor: Option<usize>,
    revision: u64,
}

enum Background {
    Stress(u64, Arc<stress::Analysis>, Option<Arc<meter::Analysis>>),
    Dictionary(u64, Result<(Arc<Lexicon>, Vec<String>), String>),
    Search(u64, Vec<core::Candidate>),
    UpdateCheck(Result<Option<crate::updater::Manifest>, String>),
    UpdateInstalled(Result<(), String>),
}

enum PendingAction {
    CloseTab,
    New,
    Open(PathBuf),
    Close,
    Restart,
    CopyRevision(DocumentState),
}

enum RestartState {
    Preparing(mpsc::Receiver<Result<restart::Pending, String>>),
    Waiting(restart::Pending),
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum EditorTab {
    // Stable indices into the per-tab preferences in storage::Session.
    Format = 0,
    Stress = 1,
    Meter = 2,
    Cover = 3,
}

pub struct PoetApp {
    right_chosen: bool,
    tabs: tabs::Documents,
    // Secondary column: the draft template until the first lyric, then the original.
    secondary_text: String,
    lyrics: Option<lyrics::Search>,
    find: crate::find::DocumentFind,
    history: Option<history::History>,
    _history_temp: Option<tempfile::TempDir>,
    document_id: String,
    history_error: Option<String>,
    fallback_revision: Option<PathBuf>,
    show_history: bool,
    history_all: bool,
    history_limit: usize,
    history_entries: Vec<history::Summary>,
    history_selected: Option<String>,
    history_preview: Option<DocumentState>,
    history_reveal: bool,
    revision_layout: revisions::RevisionLayout,
    editor_tab: EditorTab,
    focus_mode: focus::FocusMode,
    light_theme: bool,
    fonts: fonts::Settings,
    panels: storage::PanelPreferences,
    folded_pins: chrome::FoldedPins,
    auto_rhymes: Option<EditorTab>,
    meter_scope: meter::Scope,
    meter_symbols: bool,
    meter_line: Option<usize>,
    meter_overrides: Vec<meter::Override>,
    meter_analysis: Option<Arc<meter::Analysis>>,
    stress_marks: Vec<stress::Mark>,
    stress_text: String,
    parsed: Arc<Vec<core::LineInfo>>,
    stress_analysis: Option<Arc<stress::Analysis>>,
    stress_ticket: Arc<AtomicU64>,
    stress_due: Option<Instant>,
    stress_loading: bool,
    stress_selected: Option<usize>,
    stress_popup_pos: egui::Pos2,
    poem_editor_id: Option<egui::Id>,
    stress_focus: bool,
    stress_origin: Option<stress_keys::GridOrigin>,
    text: String,
    // Exact disk contents for conflict detection, plus decoded columns for UI comparisons.
    saved_text: Option<String>,
    saved_cover: Option<storage::CoverFile>,
    saved_title: Option<String>,
    document_title: Option<String>,
    file_path: Option<PathBuf>,
    saved_at: Option<SystemTime>,
    last_document_folder: Option<PathBuf>,
    recent_files: Vec<PathBuf>,
    revision: u64,
    undo: Vec<DocumentState>,
    redo: Vec<DocumentState>,
    last_typing: Option<Instant>,
    selection: Option<Selection>,
    anchor: String,
    anchor_line: Option<usize>,
    rhyme_links: Vec<core::RhymeLink>,
    match_syllables: bool,
    rhyme_mode: core::RhymeMode,
    rhyme_page: usize,
    compact_rhymes: bool,
    reveal_candidate: bool,
    focus_rhyme: bool,
    focused_candidate: Option<(egui::Id, usize)>,
    focused_rhyme_action: Option<egui::Id>,
    syllable_count: usize,
    part_of_speech: String,
    candidates: Vec<core::Candidate>,
    chosen: Option<usize>,
    lexicon: Option<Arc<Lexicon>>,
    parts_of_speech: Vec<String>,
    // Only the successfully connected folder belongs in a session or restart payload.
    dictionary_folder: String,
    dictionary_draft: String,
    dictionary_error: Option<String>,
    dictionary_loading: Option<String>,
    dictionary_ticket: u64,
    show_dictionary: bool,
    search_ticket: Arc<AtomicU64>,
    search_loading: bool,
    search_due: Option<Instant>,
    tx: mpsc::Sender<Background>,
    rx: mpsc::Receiver<Background>,
    status: String,
    status_is_error: bool,
    autosave_due: Option<Instant>,
    typing_due: Option<Instant>,
    typing_started: Instant,
    recovery_choice: Option<(history::Summary, DocumentState)>,
    opening: Option<safety::Opening>,
    save_conflict: Option<(PathBuf, Option<String>)>,
    confirm_recovered: bool,
    exit_error: Option<String>,
    closing: Option<mpsc::Receiver<Result<(), String>>>,
    pending_action: Option<PendingAction>,
    allow_close: bool,
    requested_cursor: Option<usize>,
    requested_scroll: Option<usize>,
    editor_scroll: f32,
    visible_section: Option<usize>,
    restart_available: bool,
    restart_executable: Result<PathBuf, String>,
    restart_state: Option<RestartState>,
    restart_committed: bool,
    incoming_restart: Option<restart::Incoming>,
    update_busy: bool,
    update_available: Option<crate::updater::Manifest>,
    update_message: String,
    show_updates: bool,
    updates_button_rect: Option<egui::Rect>,
    smoke_test: bool,
    #[cfg(feature = "smoke")]
    smoke_stage: u8,
    #[cfg(feature = "smoke")]
    smoke_started: Instant,
}

impl PoetApp {
    pub fn new(ctx: &egui::Context, mut incoming: Option<restart::Incoming>) -> Self {
        theme::configure(ctx);
        let smoke_test = crate::smoke_test();
        let handoff = incoming
            .as_mut()
            .and_then(|incoming| incoming.payload.take());
        let recovery = if let Some(payload) = &handoff {
            Some(payload.session.clone())
        } else if smoke_test {
            None
        } else {
            storage::load_recovery()
        };
        let mut recovered = recovery.is_some();
        let default_folder = storage::default_dictionary_folder();
        let mut session = recovery.unwrap_or_else(|| storage::Session {
            active_document: None,
            other_tabs: Vec::new(),
            active_tab: 0,
            dirty: false,
            text: SAMPLE.to_owned(),
            document_title: None,
            dictionary_folder: default_folder.to_string_lossy().into_owned(),
            rhyme_links: Vec::new(),
            last_document_folder: None,
            recent_files: Vec::new(),
            file_path: None,
            compact_rhymes: false,
            light_theme: false,
            fonts: Default::default(),
            panels: Default::default(),
            stress_marks: Vec::new(),
            stress_mode: false,
            meter_mode: false,
            cover_mode: false,
            original: String::new(),
            right_chosen: false,
            meter_overrides: Vec::new(),
        });
        #[cfg(feature = "smoke")]
        if smoke_test && handoff.is_none() {
            session.light_theme = std::env::var_os("POETRHYMER_TEST_LIGHT").is_some();
            if let Ok(name) = std::env::var("POETRHYMER_TEST_VERSE_FONT") {
                session.fonts.verse = name;
            }
            if let Ok(name) = std::env::var("POETRHYMER_TEST_UI_FONT") {
                session.fonts.interface = name;
            }
            session.fonts.migrate_bundled_font(
                std::env::var_os("POETRHYMER_TEST_OD_VERSE").is_some(),
                std::env::var_os("POETRHYMER_TEST_OD_UI").is_some(),
            );
            for (i, key) in [
                "POETRHYMER_TEST_READING_VERSE",
                "POETRHYMER_TEST_READING_UI",
            ]
            .into_iter()
            .enumerate()
            {
                if let Ok(name) = std::env::var(key) {
                    if !session.fonts.reading_mode {
                        session.fonts.reading_fonts = [storage::ReadingFont::System; 2];
                    }
                    session.fonts.reading_mode = true;
                    session.fonts.reading_fonts[i] = storage::ReadingFont::SPECIAL
                        .into_iter()
                        .find(|f| f.name("") == name)
                        .expect("unknown reading font");
                }
            }
        }
        theme::apply(ctx, session.light_theme);
        let fonts = fonts::Settings::new(ctx, session.fonts);
        let history_temp =
            smoke_test.then(|| tempfile::tempdir().expect("smoke-test history directory"));
        let history_path = history_temp
            .as_ref()
            .map(|dir| dir.path().to_owned())
            .unwrap_or_else(|| storage::data_directory().join("history"));
        let repaint = ctx.clone();
        let mut recovery_choice = None;
        let fallback_path = session.file_path.clone();
        let mut conflicting_tab = None;
        let (history, document_id, file_path, history_error) =
            match history::History::open(history_path, move || repaint.request_repaint()) {
                Ok((history, previous, warning)) => {
                    let (document, path) = if let Some(payload) = &handoff {
                        (
                            payload.document_id.clone(),
                            payload.session.file_path.clone(),
                        )
                    } else if let Some((summary, snapshot)) = previous {
                        // Switching tabs is not an edit. The latest revision can
                        // belong to a background document, including after a crash.
                        if let Some((index, draft)) = session
                            .other_tabs
                            .iter()
                            .enumerate()
                            .find(|(_, draft)| draft.id == summary.document)
                        {
                            if draft.snapshot.text != snapshot.text
                                || draft.snapshot.title != snapshot.title
                                || draft.path != summary.path
                                || draft.snapshot.stress_marks != snapshot.stress_marks
                                || draft.snapshot.meter_overrides != snapshot.meter_overrides
                                || draft.snapshot.rhyme_links != snapshot.rhyme_links
                            {
                                conflicting_tab =
                                    Some(index + usize::from(index >= session.active_tab));
                                recovery_choice = Some((summary, snapshot));
                            }
                            (
                                session
                                    .active_document
                                    .clone()
                                    .unwrap_or_else(history::new_document),
                                fallback_path.clone(),
                            )
                        } else if recovered
                            && (session.text != snapshot.text
                                || session.document_title != snapshot.title
                                || session.file_path != summary.path
                                || session.stress_marks != snapshot.stress_marks
                                || session.meter_overrides != snapshot.meter_overrides
                                || session.rhyme_links != snapshot.rhyme_links)
                        {
                            recovery_choice = Some((summary, snapshot));
                            (history::new_document(), fallback_path.clone())
                        } else {
                            session.text = snapshot.text;
                            session.document_title = snapshot.title;
                            session.rhyme_links = snapshot.rhyme_links;
                            session.stress_marks = snapshot.stress_marks;
                            session.meter_overrides = snapshot.meter_overrides;
                            recovered = true;
                            (summary.document, summary.path)
                        }
                    } else {
                        (history::new_document(), fallback_path.clone())
                    };
                    (Some(history), document, path, warning)
                }
                Err(error) => (None, history::new_document(), fallback_path, Some(error)),
            };
        if session.dictionary_folder.trim().is_empty() {
            session.dictionary_folder = default_folder.to_string_lossy().into_owned();
        }
        let (tx, rx) = mpsc::channel();
        let mut app = Self {
            tabs: tabs::Documents::restore(session.other_tabs, session.active_tab),
            find: Default::default(),
            history,
            _history_temp: history_temp,
            document_id,
            history_error,
            fallback_revision: None,
            show_history: false,
            history_all: false,
            history_limit: 200,
            history_entries: Vec::new(),
            history_selected: None,
            history_preview: None,
            history_reveal: true,
            revision_layout: Default::default(),
            focus_mode: Default::default(),
            saved_text: Some(session.text.clone()),
            saved_cover: None,
            saved_title: session.document_title.clone(),
            document_title: session.document_title,
            right_chosen: session.right_chosen,
            secondary_text: session.original,
            lyrics: None,
            editor_tab: if session.cover_mode {
                EditorTab::Cover
            } else if session.meter_mode {
                EditorTab::Meter
            } else if session.stress_mode {
                EditorTab::Stress
            } else {
                EditorTab::Format
            },
            meter_scope: meter::Scope::Section,
            meter_symbols: false,
            meter_line: None,
            meter_overrides: session.meter_overrides,
            meter_analysis: None,
            stress_marks: session.stress_marks,
            parsed: Arc::new(core::parse_lines(&session.text)),
            stress_text: session.text.clone(),
            stress_analysis: None,
            stress_ticket: Default::default(),
            stress_due: None,
            stress_loading: false,
            stress_selected: None,
            stress_popup_pos: egui::pos2(350.0, 200.0),
            poem_editor_id: None,
            stress_focus: false,
            stress_origin: None,
            text: session.text,
            file_path: None,
            saved_at: None,
            last_document_folder: session.last_document_folder,
            recent_files: session.recent_files.into_iter().take(5).collect(),
            revision: 0,
            undo: Vec::new(),
            redo: Vec::new(),
            last_typing: None,
            selection: None,
            anchor: String::new(),
            anchor_line: None,
            rhyme_links: session.rhyme_links,
            match_syllables: false,
            rhyme_mode: Default::default(),
            rhyme_page: 0,
            compact_rhymes: session.compact_rhymes,
            light_theme: session.light_theme,
            fonts,
            panels: session.panels,
            folded_pins: Default::default(),
            auto_rhymes: None,
            reveal_candidate: false,
            focus_rhyme: false,
            focused_candidate: None,
            focused_rhyme_action: None,
            syllable_count: 3,
            part_of_speech: String::new(),
            candidates: Vec::new(),
            chosen: None,
            lexicon: None,
            parts_of_speech: Vec::new(),
            dictionary_folder: session.dictionary_folder,
            dictionary_draft: String::new(),
            dictionary_error: None,
            dictionary_loading: None,
            dictionary_ticket: 0,
            show_dictionary: false,
            search_ticket: Default::default(),
            search_loading: false,
            search_due: None,
            tx,
            rx,
            status: if recovered {
                "Восстановлен последний текст.".into()
            } else {
                String::new()
            },
            status_is_error: false,
            autosave_due: None,
            typing_due: None,
            typing_started: Instant::now(),
            opening: None,
            save_conflict: None,
            exit_error: None,
            closing: None,
            recovery_choice,
            confirm_recovered: false,
            pending_action: None,
            allow_close: false,
            requested_cursor: None,
            requested_scroll: None,
            editor_scroll: 0.0,
            visible_section: None,
            restart_available: false,
            restart_executable: std::env::current_exe().map_err(|e| e.to_string()),
            restart_state: None,
            restart_committed: false,
            incoming_restart: incoming,
            update_busy: false,
            update_available: None,
            update_message: String::new(),
            show_updates: false,
            updates_button_rect: None,
            smoke_test,
            #[cfg(feature = "smoke")]
            smoke_stage: 0,
            #[cfg(feature = "smoke")]
            smoke_started: Instant::now(),
        };
        if let Some(payload) = handoff {
            app.load_file_path(file_path);
            app.document_id = payload.document_id;
            app.saved_text = payload.saved_text;
            // Reading today's TXT during a live restart would silently
            // accept another editor's changes as our saved version.
            app.refresh_cover_baseline(payload.saved_original.as_deref());
            app.saved_title = payload.saved_title;
            app.undo = payload.undo;
            app.redo = payload.redo;
            app.requested_cursor = payload.cursor;
        } else if recovered {
            let mut state = app.snapshot();
            storage::restore_cover_side(&mut state, &mut app.secondary_text, &mut app.right_chosen);
            app.restore_recovered_document(state, file_path);
            if session.dirty && !app.is_dirty() {
                app.saved_text = None;
                app.saved_cover = None;
                app.confirm_recovered = app.file_path.is_some();
            }
        }
        if let Some(index) = conflicting_tab {
            app.activate_tab(index);
        }
        app.rhyme_links
            .retain(|link| link.matches_lines(&app.text, &app.parsed));
        stress::retain_valid(&app.text, &mut app.stress_marks);
        meter::retain_valid(&app.text, &mut app.meter_overrides);
        if cfg!(test) || app.incoming_restart.is_some() {
            return app;
        }
        if !recovered {
            app.record_revision("Начало сессии");
        }
        if smoke_test && std::env::args().any(|arg| arg == "--smoke-restart") {
            return app;
        }
        app.schedule_stress();
        if !recovered {
            if let Some(at) = app.text.find("фуража") {
                app.select_word(at);
            }
        }
        app.load_saved_dictionary(ctx);
        if !smoke_test {
            app.check_updates(ctx);
        }
        app
    }

    fn start_restart(&mut self, ctx: &egui::Context) {
        if self.restart_state.is_some() {
            return;
        }
        self.record_revision("Перед перезапуском");
        let preparation = (|| {
            let executable = self.restart_executable.clone()?;
            let checkpoint = self
                .history
                .as_ref()
                .map(|history| history.checkpoint())
                .transpose()?;
            let cursor = self
                .poem_editor_id
                .and_then(|id| egui::TextEdit::load_state(ctx, id))
                .and_then(|state| state.cursor.char_range())
                .map(|range| range.primary.index);
            let payload = restart::Payload {
                session: self.recovery_session(),
                document_id: self.document_id.clone(),
                saved_text: self.saved_text.clone(),
                saved_original: self.saved_cover.as_ref().map(|pair| pair.left.clone()),
                saved_title: self.saved_title.clone(),
                undo: self.undo.clone(),
                redo: self.redo.clone(),
                cursor,
            };
            let (tx, rx) = mpsc::channel();
            let repaint = ctx.clone();
            let smoke_test = self.smoke_test;
            std::thread::spawn(move || {
                let _ = tx.send(restart::prepare(
                    &executable,
                    payload,
                    checkpoint,
                    smoke_test,
                ));
                repaint.request_repaint();
            });
            Ok::<_, String>(RestartState::Preparing(rx))
        })();
        match preparation {
            Ok(state) => self.restart_state = Some(state),
            Err(error) => self.restart_error(error),
        }
        ctx.request_repaint();
    }

    fn restart_error(&mut self, error: String) {
        self.update_message =
            format!("Перезапуск не выполнен: {error}. Текст остаётся в этом окне.");
        self.set_status(self.update_message.clone(), true);
        self.show_updates = true;
    }

    // Freeze both editors until the new window acknowledges ownership of the session.
    fn restart_frame(&mut self, ctx: &egui::Context) -> bool {
        if self.restart_committed {
            return true;
        }
        if let Some(incoming) = &mut self.incoming_restart {
            match incoming.poll() {
                Ok(true) => {
                    self.incoming_restart = None;
                    if self.smoke_test && std::env::args().any(|arg| arg == "--smoke-restart-child")
                    {
                        return false;
                    }
                    self.record_revision("Перезапуск после обновления");
                    self.schedule_stress();
                    self.load_saved_dictionary(ctx);
                    if !self.smoke_test {
                        self.check_updates(ctx);
                    }
                    self.set_status(
                        "Редактор перезапущен. Текст и история восстановлены.",
                        false,
                    );
                    return false;
                }
                Err(_) => {
                    self.allow_close = true;
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                    return true;
                }
                Ok(false) => {}
            }
        } else if let Some(state) = self.restart_state.take() {
            let next = match state {
                RestartState::Preparing(rx) => match rx.try_recv() {
                    Ok(Ok(pending)) => Ok(Some(RestartState::Waiting(pending))),
                    Ok(Err(error)) => Err(error),
                    Err(mpsc::TryRecvError::Empty) => Ok(Some(RestartState::Preparing(rx))),
                    Err(_) => Err("Подготовка перезапуска прервана".into()),
                },
                RestartState::Waiting(mut pending) => match pending.poll() {
                    Ok(true) => {
                        self.restart_committed = true;
                        self.allow_close = true;
                        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                        Ok(None)
                    }
                    Ok(false) => Ok(Some(RestartState::Waiting(pending))),
                    Err(error) => Err(error),
                },
            };
            match next {
                Ok(state) => self.restart_state = state,
                Err(error) => {
                    self.restart_error(error);
                    return false;
                }
            }
        } else {
            return false;
        }
        if !self.allow_close && ctx.input(|input| input.viewport().close_requested()) {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
        }
        egui::CentralPanel::default().show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label("Перезапускаем Poetrhymer. Сохраняем историю и переносим текст…");
            });
        });
        ctx.request_repaint_after(Duration::from_millis(50));
        true
    }

    fn recovery_session(&self) -> storage::Session {
        storage::Session {
            active_document: Some(self.document_id.clone()),
            other_tabs: self.tabs.drafts(),
            active_tab: self.tabs.active,
            dirty: self.is_dirty(),
            text: self.text.clone(),
            document_title: self.document_title.clone(),
            dictionary_folder: self.dictionary_folder.clone(),
            rhyme_links: self.rhyme_links.clone(),
            last_document_folder: self.last_document_folder.clone(),
            recent_files: self.recent_files.clone(),
            file_path: self.file_path.clone(),
            compact_rhymes: self.compact_rhymes,
            light_theme: self.light_theme,
            fonts: self.fonts.preferences.clone(),
            panels: self.panels,
            stress_marks: self.stress_marks.clone(),
            stress_mode: self.editor_tab == EditorTab::Stress,
            meter_mode: self.editor_tab == EditorTab::Meter,
            cover_mode: self.editor_tab == EditorTab::Cover,
            original: self.secondary_text.clone(),
            right_chosen: self.right_chosen,
            meter_overrides: self.meter_overrides.clone(),
        }
    }

    fn record_revision(&mut self, reason: &str) {
        self.typing_due = None;
        let snapshot = self.snapshot();
        let error = if let Some(history) = &mut self.history {
            match history.record(&self.document_id, snapshot, self.file_path.clone(), reason) {
                Ok(()) => return,
                Err(error) => error,
            }
        } else {
            "История недоступна".to_owned()
        };
        // A large document or an offline history should not produce a new
        // 64+ MiB file on each keystroke. Rotate one emergency copy per draft.
        let result = if self.smoke_test {
            "Тестовая сессия".to_owned()
        } else {
            let session = self.recovery_session();
            let saved = if let Some(path) = &self.fallback_revision {
                serde_json::to_string(&session)
                    .map_err(|e| e.to_string())
                    .and_then(|text| storage::write_text(path, &text))
                    .map(|()| path.clone())
            } else {
                storage::archive_session(&session)
            };
            match saved {
                Ok(path) => {
                    let msg = format!("Копия: {}", path.display());
                    self.fallback_revision = Some(path);
                    msg
                }
                Err(e) => format!("Резервная запись не удалась: {e}"),
            }
        };
        self.history_error = Some(format!("{error}. {result}"));
        self.set_status(format!("{error}. {result}"), true);
    }

    fn receive_history(&mut self) {
        let events: Vec<_> = self
            .history
            .as_ref()
            .map(|history| history.rx.try_iter().collect())
            .unwrap_or_default();
        for event in events {
            match event {
                history::Event::Saved => {
                    if let Some(history) = &mut self.history {
                        history.pending = history.pending.saturating_sub(1);
                    }
                    if self
                        .history_error
                        .as_deref()
                        .is_some_and(|e| e.starts_with("Не удалось записать историю"))
                    {
                        self.history_error = None;
                    }
                }
                history::Event::Error(error) => self.history_error = Some(error),
                history::Event::Catalogue(entries) => {
                    self.history_entries = entries;
                    self.revision_layout = Default::default();
                    self.history_reveal = true;
                }
                history::Event::Preview(id, snapshot) => {
                    if self.history_selected.as_deref() == Some(&id) {
                        self.history_preview = Some(snapshot);
                    }
                }
            }
        }
    }

    fn history_window(&mut self, ctx: &egui::Context) {
        let colors = colors_for(ctx);
        if !self.show_history {
            self.history_reveal = true;
            return;
        }
        let mut open = true;
        let mut restore = None;
        egui::Window::new(windows::HISTORY)
            .open(&mut open)
            .default_size([830.0, 580.0])
            .default_pos(ctx.screen_rect().center() - egui::vec2(422.0, 302.0))
            .min_size([600.0, 360.0])
            .max_size(ctx.screen_rect().size() - egui::vec2(40.0, 40.0))
            .collapsible(false)
            .show(ctx, |ui| {
                ui.set_min_width((ctx.screen_rect().width() - 80.0).clamp(520.0, 800.0));
                ui.label(
                    "Версии хранятся на этом компьютере. Восстановление добавляет новую правку.",
                );
                if let Some(error) = &self.history_error {
                    ui.colored_label(colors.error, error);
                }
                baseline::controls(ui, false, |ui| {
                    if panel_checkbox(ui, &mut self.history_all, "Все документы и сеансы").changed()
                    {
                        self.history_limit = 200;
                        self.history_selected = None;
                        self.history_preview = None;
                    }
                    if ui.button("Обновить список").clicked() {
                        if let Some(history) = &self.history {
                            history.catalogue();
                        }
                    }
                    if self.history.as_ref().is_some_and(|h| h.pending > 0) {
                        ui.spinner();
                        ui.label(
                            RichText::new("Записываем правки…").text_style(egui::TextStyle::Button),
                        );
                    }
                });
                ui.separator();
                let mut selected_summary = None;
                let height = (ctx.screen_rect().height() - 290.0).clamp(160.0, 420.0);
                ui.horizontal_top(|ui| {
                    ui.allocate_ui_with_layout(
                        egui::vec2(280.0, height),
                        egui::Layout::top_down(egui::Align::LEFT),
                        |ui| {
                            selected_summary = self.revision_list(ui, height);
                        },
                    );
                    ui.allocate_ui_with_layout(
                        egui::vec2(ui.available_width().max(200.0), height),
                        egui::Layout::top_down(egui::Align::LEFT),
                        |ui| {
                            if let Some(summary) = &selected_summary {
                                self.revision_preview(ui, summary);
                            } else {
                                ui.label("Выберите версию для просмотра.");
                            }
                        },
                    );
                });
                ui.separator();
                let current = selected_summary
                    .as_ref()
                    .is_some_and(|s| s.document == self.document_id);
                if ui
                    .add_enabled(
                        selected_summary.is_some() && self.history_preview.is_some(),
                        egui::Button::new(if current {
                            "Восстановить эту версию"
                        } else {
                            "Открыть версию как новый текст"
                        }),
                    )
                    .clicked()
                {
                    restore = self
                        .history_preview
                        .clone()
                        .map(|snapshot| (current, snapshot));
                }
            });
        self.show_history = open;
        if let Some((current, snapshot)) = restore {
            if current {
                self.restore_version(snapshot);
            } else {
                self.request_action(PendingAction::CopyRevision(snapshot), ctx);
            }
            self.show_history = false;
        }
    }

    fn restore_version(&mut self, snapshot: DocumentState) {
        self.record_revision("Перед восстановлением");
        self.push_undo(self.snapshot());
        self.restore_snapshot(snapshot);
        self.last_typing = None;
        self.after_document_change("Восстановление версии");
        self.requested_cursor = Some(0);
        self.set_status(
            "Версия восстановлена. Ctrl+Z — отменить. Файл изменится после сохранения.",
            false,
        );
    }

    fn check_updates(&mut self, ctx: &egui::Context) {
        if self.update_busy {
            return;
        }
        self.update_busy = true;
        self.update_message = "Проверяем обновления…".into();
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(Background::UpdateCheck(crate::updater::check()));
            ctx.request_repaint();
        });
    }

    fn updates_window(&mut self, ctx: &egui::Context) {
        if !self.show_updates {
            return;
        }
        let mut open = true;
        let position = self
            .updates_button_rect
            .map(|rect| rect.right_bottom() + egui::vec2(0.0, 8.0))
            .unwrap_or_else(|| ctx.screen_rect().right_top() + egui::vec2(-20.0, 55.0));
        egui::Window::new(windows::UPDATES)
            .open(&mut open)
            .pivot(egui::Align2::RIGHT_TOP)
            .fixed_pos(position)
            .constrain_to(ctx.screen_rect())
            .default_width(300.0)
            .resizable(false)
            .collapsible(false)
            .show(ctx, |ui| {
            ui.label(format!("Текущая версия: {}", env!("CARGO_PKG_VERSION")));
            ui.label(&self.update_message);
            if self.restart_available && ui.button("Перезапустить Poetrhymer").clicked() {
                self.request_action(PendingAction::Restart, ctx);
            }
            if self.update_busy { ui.spinner(); }
            if let Some(manifest) = self.update_available.clone() {
                if ui.add_enabled(!self.update_busy, egui::Button::new("Скачать и установить")).clicked() {
                    self.update_busy = true;
                    self.update_message = "Загружаем и проверяем подпись…".into();
                    let tx = self.tx.clone(); let ctx = ctx.clone();
                    std::thread::spawn(move || { let _ = tx.send(Background::UpdateInstalled(crate::updater::install(&manifest))); ctx.request_repaint(); });
                }
                ui.label("Перед установкой проверяются подпись и контрольная сумма. После установки можно перезапустить редактор. Несохранённый текст и история будут восстановлены.");
            }
            if ui.add_enabled(!self.update_busy && !self.restart_available, egui::Button::new("Проверить обновления")).clicked() { self.check_updates(ctx); }
            ui.hyperlink_to("Страница выпусков", format!("{}/releases", crate::updater::REPOSITORY));
        });
        self.show_updates = open;
    }

    fn set_status(&mut self, message: impl Into<String>, error: bool) {
        self.status = message.into();
        self.status_is_error = error;
        if self.focus_mode.active {
            self.focus_mode.feedback_until = Some(Instant::now() + Duration::from_secs(3));
        }
    }

    fn refresh_cover_baseline(&mut self, saved_original: Option<&str>) {
        self.saved_cover = storage::CoverFile::baseline(
            self.file_path.as_deref(),
            self.saved_text.as_deref(),
            saved_original,
        );
    }

    fn is_dirty(&self) -> bool {
        if let Some(file) = &self.saved_cover {
            return !file.matches(&self.text, &self.secondary_text, self.right_chosen)
                || self.document_title != self.saved_title;
        }
        let (original, draft) = self.cover_texts();
        (self.right_chosen && formatter::has_lyrics(draft))
            || self.saved_text.as_deref() != Some(original)
            || self.document_title != self.saved_title
    }

    fn invalidate_search(&mut self) {
        self.focused_candidate = None;
        self.focus_rhyme = false;
        self.search_ticket.fetch_add(1, Relaxed);
        self.search_loading = false;
        self.search_due = None;
        self.candidates.clear();
        self.rhyme_page = 0;
        self.reveal_candidate = false;
        self.chosen = None;
    }

    fn schedule_search(&mut self) {
        self.invalidate_search();
        if self.selection.is_some() && !self.anchor.trim().is_empty() {
            self.search_due = Some(Instant::now() + Duration::from_millis(50));
        }
    }

    fn start_search(&mut self, ctx: &egui::Context) {
        self.search_due = None;
        let Some(lexicon) = self.lexicon.clone() else {
            return;
        };
        if self.selection.is_none() || self.anchor.trim().is_empty() {
            return;
        }
        let generation = self.search_ticket.clone();
        let ticket = generation.load(Relaxed);
        let obsolete = move || generation.load(Relaxed) != ticket;
        let anchor = self.anchor.trim();
        let anchor = saved_anchor_stress(&self.text, self.anchor_line, anchor, &self.stress_marks)
            .map_or_else(
                || anchor.to_owned(),
                |vowel| core::with_stress(anchor, vowel),
            );
        let filter = core::SearchFilter {
            syllables: self.match_syllables.then_some(self.syllable_count),
            part_of_speech: (!self.part_of_speech.is_empty()).then(|| self.part_of_speech.clone()),
        };
        let original = self
            .selection
            .as_ref()
            .map(|s| stress::clean(&s.word).to_lowercase());
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        self.search_loading = true;
        std::thread::spawn(move || {
            let mut candidates =
                core::cancellable_search(&lexicon, &anchor, &filter, usize::MAX, &obsolete);
            if let Some(original) = original {
                candidates.retain(|candidate| candidate.word.to_lowercase() != original);
            }
            if obsolete() {
                return;
            }
            let _ = tx.send(Background::Search(ticket, candidates));
            ctx.request_repaint();
        });
    }

    fn receive_background(&mut self) {
        while let Ok(message) = self.rx.try_recv() {
            match message {
                Background::Stress(ticket, analysis, metrical)
                    if ticket == self.stress_ticket.load(Relaxed) =>
                {
                    self.meter_analysis = metrical;
                    self.stress_loading = false;
                    self.stress_analysis = Some(analysis);
                }
                Background::Dictionary(ticket, result) if ticket == self.dictionary_ticket => {
                    self.finish_dictionary_load(result);
                }
                Background::Search(ticket, candidates)
                    if ticket == self.search_ticket.load(Relaxed) =>
                {
                    self.search_loading = false;
                    self.candidates = candidates;
                    self.chosen = None;
                }
                Background::UpdateCheck(result) => {
                    self.update_busy = false;
                    match result {
                        Ok(Some(manifest)) => {
                            self.update_message = format!("Доступна версия {}", manifest.version);
                            self.update_available = Some(manifest);
                            self.show_updates = true;
                        }
                        Ok(None) => {
                            self.update_available = None;
                            self.update_message = "Установлена актуальная версия".into();
                        }
                        Err(error) => self.update_message = format!("Проверка недоступна: {error}"),
                    }
                }
                Background::UpdateInstalled(result) => {
                    self.update_busy = false;
                    self.update_message = match result {
                        Ok(()) => {
                            self.update_available = None;
                            self.restart_available = true;
                            "Обновление установлено.".into()
                        }
                        Err(error) => format!("Ошибка обновления: {error}"),
                    };
                }
                _ => {}
            }
        }
    }

    fn select_word(&mut self, at: usize) {
        let lines = self.parsed.clone();
        let Some(line) = lines.iter().find(|line| {
            line.last_word
                .as_ref()
                .is_some_and(|span| at >= span.start && at <= span.end)
        }) else {
            return;
        };
        let span = line.last_word.clone().unwrap();
        let word = self.text[span.clone()].to_owned();
        self.syllable_count = core::syllables(&word).max(1);
        if self.focus_mode.active {
            self.focus_mode.rhymes = true;
        } else {
            self.auto_rhymes = Some(self.editor_tab);
            self.folded_pins.rhymes = false;
        }
        self.selection = Some(Selection {
            span,
            word,
            line: line.index,
            suggested_anchor: core::suggest_anchor_in(&self.text, &lines, line.index),
            revision: self.revision,
        });
        if let Some(link) = self
            .rhyme_links
            .iter()
            .find(|link| link.target == line.index && link.matches_lines(&self.text, &lines))
        {
            self.anchor = link.word.clone();
            self.anchor_line = link.anchor;
        } else {
            self.use_suggested_anchor();
        }
        self.schedule_search();
    }

    fn use_suggested_anchor(&mut self) {
        self.anchor_line = self.selection.as_ref().and_then(|s| s.suggested_anchor);
        self.anchor = self
            .anchor_line
            .and_then(|i| self.parsed.get(i)?.last_word.clone())
            .map(|span| self.text[span].to_owned())
            .unwrap_or_default();
    }

    fn forget_anchor(&mut self, target: usize) {
        let before = self.rhyme_links.len();
        self.rhyme_links.retain(|link| link.target != target);
        if before != self.rhyme_links.len() {
            self.autosave_due = Some(Instant::now() + Duration::from_millis(800));
            self.record_revision("Автоматическая опора");
        }
    }

    fn remember_anchor(&mut self) {
        let Some(selection) = &self.selection else {
            return;
        };
        let target = selection.line;
        // Keep an empty draft editable, but never let it override the next suggestion.
        if self.anchor.trim().is_empty() {
            self.forget_anchor(target);
            return;
        }
        self.rhyme_links.retain(|link| link.target != target);
        if let Some(link) =
            core::RhymeLink::new(&self.text, target, self.anchor_line, self.anchor.clone())
        {
            self.rhyme_links.push(link);
        }
        self.autosave_due = Some(Instant::now() + Duration::from_millis(800));
        self.record_revision("Опора рифмы");
    }

    fn after_document_change(&mut self, reason: &str) {
        self.after_document_edit(reason, None, None);
    }

    fn after_document_edit(
        &mut self,
        reason: &str,
        imported: Option<stress::ImportedPaste>,
        edit: Option<edits::Edit>,
    ) {
        self.rebase_document_edit(imported, edit);
        self.finish_document_edit(reason);
    }

    fn rebase_document_edit(
        &mut self,
        imported: Option<stress::ImportedPaste>,
        edit: Option<edits::Edit>,
    ) {
        let exact = imported
            .as_ref()
            .map(stress::ImportedPaste::range)
            .or_else(|| edit.map(|e| (e.old, e.end)));
        if let Some(imported) = imported {
            imported.apply(&self.text, &mut self.stress_marks);
        } else if let Some((old, end)) = &exact {
            stress::rebase_edit(old.clone(), *end, &mut self.stress_marks);
            stress::retain_valid(&self.text, &mut self.stress_marks);
        } else {
            stress::rebase(&self.stress_text, &self.text, &mut self.stress_marks);
        }
        meter::rebase_at(
            &self.stress_text,
            &self.text,
            &mut self.meter_overrides,
            exact,
        );
    }

    fn finish_document_edit(&mut self, reason: &str) {
        self.parsed = Arc::new(core::parse_lines(&self.text));
        self.stress_text = self.text.clone();
        self.stress_selected = None;
        self.schedule_stress();
        self.rhyme_links
            .retain(|link| link.matches_lines(&self.text, &self.parsed));
        self.revision += 1;
        self.selection = None;
        self.focus_mode.rhymes = false;
        self.anchor_line = None;
        self.invalidate_search();
        self.autosave_due = Some(Instant::now() + Duration::from_millis(800));
        if reason == "Набор / вставка" && self.last_typing.is_some() {
            let now = Instant::now();
            if self.typing_due.is_none() {
                self.typing_started = now;
            }
            self.typing_due = Some(
                (now + Duration::from_millis(450))
                    .min(self.typing_started + Duration::from_secs(2)),
            );
        } else if reason != "Открытие / новый документ" || self.file_path.is_none()
        {
            self.record_revision(reason);
        }
    }

    fn snapshot(&self) -> DocumentState {
        DocumentState {
            cover_edit: None,
            cover_position: None,
            text: self.text.clone(),
            title: self.document_title.clone(),
            rhyme_links: self.rhyme_links.clone(),
            stress_marks: self.stress_marks.clone(),
            meter_overrides: self.meter_overrides.clone(),
        }
    }

    fn restore_snapshot(&mut self, state: DocumentState) {
        self.text = state.text;
        self.document_title = state.title;
        self.rhyme_links = state.rhyme_links;
        self.stress_marks = state.stress_marks;
        self.meter_overrides = state.meter_overrides;
        meter::retain_valid(&self.text, &mut self.meter_overrides);
        self.parsed = Arc::new(core::parse_lines(&self.text));
        self.stress_text = self.text.clone();
        stress::retain_valid(&self.text, &mut self.stress_marks);
        self.stress_selected = None;
        self.schedule_stress();
    }

    fn load_file_path(&mut self, path: Option<PathBuf>) {
        self.saved_at = path
            .as_ref()
            .and_then(|p| p.metadata().ok()?.modified().ok());
        self.file_path = path;
    }

    fn restore_recovered_document(&mut self, state: DocumentState, path: Option<PathBuf>) {
        self.restore_snapshot(state);
        self.load_file_path(path);
        self.saved_text = storage::saved_text_after_recovery(&self.text, self.file_path.as_deref());
        self.saved_title = self.document_title.clone();
        self.refresh_cover_baseline(None);
        self.confirm_recovered = self.file_path.is_some() && self.is_dirty();
    }

    fn format_document(&mut self) {
        let (original, text, title, main_right) = if self.editor_tab == EditorTab::Cover {
            let (left, right) = self.cover_texts();
            let (source, draft) = formatter::format_cover(left, right);
            if formatter::has_lyrics(&draft) {
                (Some(source), draft, None, true)
            } else {
                (Some(draft), source, None, false)
            }
        } else {
            let song = formatter::tag_song(&self.text, true);
            (None, song.lines.join("\n"), song.title, self.right_chosen)
        };
        let title = title.or_else(|| self.document_title.clone());
        let text = tag_menu::numbered(text);
        let original = original
            .map(tag_menu::numbered)
            .filter(|source| source != &self.secondary_text);
        if original.is_none()
            && text == self.text
            && title == self.document_title
            && main_right == self.right_chosen
        {
            let message = if self.parsed.iter().any(|line| line.section.is_some()) {
                "Новых секций не найдено"
            } else {
                "Не удалось определить припев. Укажите «Припев:» на отдельной строке."
            };
            self.set_status(message, false);
            return;
        }
        let mut previous = self.snapshot();
        if main_right != self.right_chosen {
            previous.cover_position = Some(self.right_chosen);
            self.right_chosen = main_right;
        }
        if let Some(original) = original {
            self.set_secondary(&mut previous, original);
        }
        self.replace_tagged_text(text);
        self.document_title = title;
        self.push_undo(previous);
        self.last_typing = None;
        self.after_document_change("Расстановка тегов");
        if self.editor_tab != EditorTab::Cover {
            self.requested_cursor = Some(0);
        }
        let sections = self
            .parsed
            .iter()
            .filter(|line| line.section.is_some())
            .count();
        self.set_status(
            format!("Секций в тексте — {sections}. Ctrl+Z — отменить."),
            false,
        );
    }

    fn push_undo(&mut self, previous: DocumentState) {
        self.undo.push(previous);
        if self.undo.len() > 150 {
            self.undo.remove(0);
        }
        self.redo.clear();
    }

    fn swap_undo_state(&mut self, mut state: DocumentState) -> DocumentState {
        let mut current = self.snapshot();
        if let Some(position) = state.cover_position.take() {
            current.cover_position = Some(self.right_chosen);
            self.right_chosen = position;
        }
        if let Some((before, after)) = state.cover_edit.take() {
            // Never overwrite a new original pasted since the paired edit.
            if self.secondary_text == after {
                self.secondary_text = before.clone();
                current.cover_edit = Some((after, before));
            }
        }
        self.restore_snapshot(state);
        current
    }

    fn undo(&mut self) {
        if let Some(previous) = self.undo.pop() {
            let current = self.swap_undo_state(previous);
            self.redo.push(current);
            self.last_typing = None;
            self.after_document_change("Отмена");
            self.set_status("Изменение отменено", false);
        }
    }

    fn redo(&mut self) {
        if let Some(next) = self.redo.pop() {
            let current = self.swap_undo_state(next);
            self.undo.push(current);
            self.last_typing = None;
            self.after_document_change("Повтор");
            self.set_status("Изменение повторено", false);
        }
    }

    fn apply_candidate(&mut self) {
        let Some(selection) = &self.selection else {
            return;
        };
        let Some(candidate) = self.chosen.and_then(|index| self.candidates.get(index)) else {
            return;
        };
        if selection.revision != self.revision
            || self.text.get(selection.span.clone()) != Some(selection.word.as_str())
        {
            self.set_status("Строка изменилась. Выберите последнее слово ещё раз.", true);
            self.selection = None;
            return;
        }
        let target_start = selection.span.start;
        let was_manual = self
            .rhyme_links
            .iter()
            .any(|link| link.target == selection.line);
        let old_word = selection.word.clone();
        let new_word = replacement_spelling(&selection.word, candidate).to_owned();
        let chosen_vowel = core::explicit_stress(&candidate.stressed);
        let old_span = selection.span.clone();
        let anchor = self.anchor.clone();
        let anchor_line = self.anchor_line;
        match core::replace_word(&self.text, selection.span.clone(), &new_word) {
            Ok(text) => {
                let previous = self.snapshot();
                self.text = text;
                self.push_undo(previous);
                self.last_typing = None;
                let end = text_end_after_replacement(&self.stress_text, &self.text, &old_span);
                stress::rebase_edit(old_span.clone(), end, &mut self.stress_marks);
                if let Some(vowel) = chosen_vowel {
                    self.stress_marks.push(stress::Mark {
                        start: target_start,
                        word: self.text[target_start..end].to_owned(),
                        vowel: Some(vowel),
                    });
                }
                meter::rebase_at(
                    &self.stress_text,
                    &self.text,
                    &mut self.meter_overrides,
                    Some((old_span, end)),
                );
                self.stress_text = self.text.clone();
                self.after_document_change("Замена рифмы");
                self.requested_cursor = Some(core::byte_to_char(&self.text, target_start));
                self.select_word(target_start);
                self.focus_mode.rhymes = false;
                self.anchor = anchor;
                self.anchor_line = anchor_line;
                if was_manual {
                    self.remember_anchor();
                }
                self.schedule_search();
                self.set_status(
                    format!("«{old_word}» → «{new_word}». Ctrl+Z — отменить."),
                    false,
                );
            }
            Err(error) => self.set_status(error, true),
        }
    }

    fn saving_cover(&self) -> bool {
        // Keep existing projects editable even if the author clears the draft.
        self.file_path.as_deref().is_some_and(storage::is_cover)
            || (self.right_chosen && formatter::has_lyrics(&self.text))
    }

    fn cover_file(&self) -> storage::CoverFile {
        let (left, right) = self.cover_texts();
        storage::CoverFile {
            left: left.into(),
            right: right.into(),
            title: self.document_title.clone(),
            primary_left: self.original_is_primary(),
        }
    }

    fn save_dialog_name(&self, cover: bool) -> PathBuf {
        let mut name = self
            .file_path
            .as_deref()
            .and_then(|p| p.file_name())
            .map(PathBuf::from)
            .unwrap_or_else(|| {
                let title = formatter::draft_title(self.document_title.as_deref(), &self.text);
                formatter::suggested_filename(title).into()
            });
        if cover {
            name.set_extension("cover");
        }
        name
    }

    fn save(&mut self, save_as: bool) -> bool {
        let cover = self.saving_cover();
        let path = if save_as || self.file_path.is_none() {
            let name = self.save_dialog_name(cover);
            let dialog = if cover {
                rfd::FileDialog::new()
                    .set_title(if self.cover_texts().0.trim().is_empty() {
                        "Сохранить кавер"
                    } else {
                        "Сохранить кавер и оригинал TXT рядом"
                    })
                    .add_filter("Кавер Poetrhymer", &["cover"])
            } else {
                rfd::FileDialog::new()
                    .set_title("Сохранить текст")
                    .add_filter("Текст UTF-8", &["txt"])
            };
            dialog
                .set_directory(
                    self.file_path
                        .as_deref()
                        .and_then(std::path::Path::parent)
                        .map(PathBuf::from)
                        .or_else(|| self.last_document_folder.clone())
                        .filter(|path| path.is_dir())
                        .unwrap_or_else(storage::documents_directory),
                )
                .set_file_name(name.to_string_lossy())
                .save_file()
        } else {
            self.file_path.clone()
        };
        let Some(mut path) = path else { return false };
        if !cover
            && path.extension().is_none()
            && (self.editor_tab == EditorTab::Cover || !self.secondary_text.is_empty())
        {
            path.set_extension("txt");
        }
        self.save_to(path)
    }

    fn save_to(&mut self, mut path: PathBuf) -> bool {
        if self.saving_cover() && !storage::is_cover(&path) {
            if path
                .extension()
                .is_some_and(|s| s.eq_ignore_ascii_case("txt") || s.eq_ignore_ascii_case("md"))
            {
                path.set_extension("cover");
            } else {
                path.as_mut_os_string().push(".cover");
            }
        }
        if self.tabs.contains(&path).is_some() {
            self.set_status(
                "Этот файл открыт в другой вкладке. Выберите другое имя.",
                true,
            );
            return false;
        }
        let current = self.file_path.as_ref() == Some(&path);
        if self.confirm_recovered && current {
            self.save_conflict = Some((path, self.saved_text.clone()));
            return false;
        }
        let expected = if current {
            self.saved_text.clone()
        } else {
            None
        };
        self.save_checked(path, expected.as_deref())
    }

    fn save_checked(&mut self, path: PathBuf, expected: Option<&str>) -> bool {
        let cover = storage::is_cover(&path);
        if self.saving_cover() && !cover {
            self.set_status("Выберите имя файла кавера с расширением .cover", true);
            return false;
        }
        let file = cover.then(|| self.cover_file());
        let raw = match &file {
            Some(data) => data.right.clone(),
            None => self.cover_texts().0.to_owned(),
        };
        let result = if let Some(data) = &file {
            let txt = path.with_extension("txt");
            let previous = if self.file_path.as_ref() == Some(&path) {
                self.saved_cover.as_ref().map(|file| file.left.as_str())
            } else if self.file_path.as_ref() == Some(&txt) && !self.confirm_recovered {
                self.saved_text.as_deref()
            } else {
                None
            };
            storage::save_cover_pair(
                &path,
                data,
                expected,
                previous,
                self.tabs.contains(&txt).is_some(),
            )
        } else {
            storage::save_document(&path, &raw, expected)
        };
        match result {
            Ok(()) => {
                self.last_document_folder = path.parent().map(std::path::Path::to_owned);
                self.file_path = Some(path);
                self.saved_at = Some(SystemTime::now());
                self.confirm_recovered = false;
                self.saved_text = Some(raw);
                self.saved_cover = file;
                self.saved_title = self.document_title.clone();
                self.record_revision("Сохранение файла");
                self.autosave_due = Some(Instant::now() + Duration::from_millis(800));
                self.set_status(
                    if cover && !self.cover_texts().0.trim().is_empty() {
                        "Оригинал сохранён в .txt, кавер — рядом в .cover"
                    } else if cover {
                        "Кавер сохранён в .cover"
                    } else {
                        "Текст сохранён"
                    },
                    false,
                );
                true
            }
            Err(storage::SaveError::Changed(disk)) => {
                self.save_conflict = Some((path, disk));
                false
            }
            Err(storage::SaveError::Io(error)) => {
                self.set_status(error, true);
                false
            }
        }
    }

    fn request_action(&mut self, action: PendingAction, ctx: &egui::Context) {
        if self.is_dirty()
            && matches!(
                action,
                PendingAction::CloseTab | PendingAction::Close | PendingAction::Restart
            )
        {
            self.pending_action = Some(action);
        } else {
            self.execute_action(action, ctx);
        }
    }

    fn execute_action(&mut self, action: PendingAction, ctx: &egui::Context) {
        self.flush_typing();
        match action {
            PendingAction::Restart => self.start_restart(ctx),
            PendingAction::Close => self.finish_close(ctx),
            PendingAction::CloseTab => self.close_tab(),
            PendingAction::New => {
                self.park_tab();
                self.replace_document(String::new(), None);
            }
            PendingAction::CopyRevision(snapshot) => {
                self.park_tab();
                self.replace_document(snapshot.text.clone(), None);
                self.restore_snapshot(snapshot);
                self.saved_text = None;
                self.saved_title = None;
                self.after_document_change("Копия версии");
                self.set_status(
                    "Версия открыта как новый текст. Исходная история сохранена.",
                    false,
                );
            }
            PendingAction::Open(path) if self.activate_path(&path) => {
                if storage::is_cover(&path) {
                    self.switch_tab(EditorTab::Cover);
                }
            }
            PendingAction::Open(path) => match storage::read_text(&path) {
                Ok(text) => self.begin_open(path, text),
                Err(error) => self.set_status(error, true),
            },
        }
    }

    fn replace_document(&mut self, text: String, path: Option<PathBuf>) {
        self.saved_cover = None;
        self.right_chosen = false;
        self.auto_rhymes = None;
        self.confirm_recovered = false;
        self.fallback_revision = None;
        self.find = Default::default();
        self.stress_marks.clear();
        self.meter_overrides.clear();
        self.meter_line = None;
        self.stress_text = text.clone();
        self.document_id = history::new_document();
        self.rhyme_links.clear();
        self.document_title = None;
        self.saved_title = None;
        self.text = text;
        self.saved_text = Some(self.text.clone());
        if let Some(parent) = path.as_deref().and_then(std::path::Path::parent) {
            self.last_document_folder = Some(parent.to_owned());
        }
        self.load_file_path(path);
        self.undo.clear();
        self.redo.clear();
        self.last_typing = None;
        self.after_document_change("Открытие / новый документ");
        self.requested_cursor = Some(0);
        self.set_status("", false);
    }

    fn open(&mut self, ctx: &egui::Context) {
        if let Some(path) = rfd::FileDialog::new()
            .add_filter("Тексты и каверы", &["txt", "md", "cover"])
            .add_filter("Кавер Poetrhymer", &["cover"])
            .pick_file()
        {
            self.request_action(PendingAction::Open(path), ctx);
        }
    }

    fn toolbar(&mut self, ctx: &egui::Context) {
        let colors = colors_for(ctx);
        egui::TopBottomPanel::top("toolbar")
            .exact_height(65.0)
            .show(ctx, |ui| {
                let saved = self.saved_at.and_then(save_date);
                // Keep the buttons centered at the same height with or without a second line.
                let extra_height = if saved.is_some() {
                    ui.text_style_height(&egui::TextStyle::Small)
                } else {
                    0.0
                };
                ui.add_space(10.0 - extra_height * 0.5);
                ui.horizontal(|ui| {
                    ui.add_space(12.0);
                    let title_font = fonts::heading(28.0);
                    let draft_title = self.document_title.as_deref().unwrap_or("Новый текст");
                    let name = self
                        .file_path
                        .as_deref()
                        .and_then(std::path::Path::file_name)
                        .map(|name| name.to_string_lossy())
                        .unwrap_or_else(|| draft_title.into());
                    let buttons = ui.painter().layout_no_wrap(
                        "ОткрытьСохранитьЕщё".into(),
                        egui::TextStyle::Button.resolve(ui.style()),
                        colors.ink,
                    );
                    let reserve = (buttons.size().x + 166.0).max(330.0);
                    let title_width = (ui.available_width() - reserve).max(50.0);
                    ui.allocate_ui_with_layout(
                        egui::vec2(title_width, ui.cursor().height()),
                        egui::Layout::top_down(egui::Align::Min),
                        |ui| {
                            ui.spacing_mut().item_spacing.y = 0.0;
                            ui.horizontal(|ui| {
                                let title = RichText::new(name)
                                    .font(title_font.clone())
                                    .color(colors.ink);
                                if self.right_chosen {
                                    ui.label(RichText::new("КАВЕР").size(12.).strong().color(colors.accent))
                                        .on_hover_text("Основной текст — ваша версия. Оригинал доступен в режиме «Кавер».");
                                }
                                toolbar_title(ui, title, self.file_path.as_deref(), extra_height);
                                if self.is_dirty() {
                                    ui.label(RichText::new("•").color(colors.accent));
                                }
                            });
                            if let Some(date) = saved {
                                let caption =
                                    RichText::new(format!("Последнее сохранение — {date}"))
                                        .small()
                                        .color(colors.muted);
                                ui.add(egui::Label::new(caption).truncate());
                            }
                        },
                    );
                    baseline::right_buttons(ui, title_font, |ui| {
                        ui.add_space(12.0);
                        self.more_menu(ui);
                        if ui
                            .add(
                                egui::Button::new(RichText::new("Сохранить").color(colors.canvas))
                                    .fill(colors.accent),
                            )
                            .on_hover_text("Ctrl+S · Сохранить как… Ctrl+Shift+S")
                            .clicked()
                        {
                            self.save(false);
                        }
                        let spacing = ui.spacing().item_spacing.x;
                        ui.spacing_mut().item_spacing.x = 0.0;
                        let arrow = ui
                            .add(
                                egui::Button::new("")
                                    .min_size(egui::vec2(
                                        MENU_ARROW_WIDTH + 2.0 * ui.spacing().button_padding.x,
                                        baseline::button_height(ui),
                                    ))
                                    .corner_radius(egui::CornerRadius {
                                        nw: 0,
                                        sw: 0,
                                        ne: 6,
                                        se: 6,
                                    }),
                            )
                            .on_hover_text("Последние открытые файлы");
                        ui.spacing_mut().item_spacing.x = spacing;
                        let open = ui
                            .add(
                                egui::Button::new("Открыть")
                                    .min_size(egui::vec2(0.0, arrow.rect.height()))
                                    .corner_radius(egui::CornerRadius {
                                        nw: 6,
                                        sw: 6,
                                        ne: 0,
                                        se: 0,
                                    }),
                            )
                            .on_hover_text("Ctrl+O");
                        self.recent_files_menu(ui, &arrow);
                        if open.clicked() {
                            self.open(ctx);
                        }
                    });
                });
            });
    }

    fn recent_files_menu(&mut self, ui: &egui::Ui, arrow: &egui::Response) {
        arrow.widget_info(|| {
            egui::WidgetInfo::labeled(
                egui::WidgetType::Button,
                ui.is_enabled(),
                "Последние открытые файлы",
            )
        });
        menu_arrow(ui, arrow.rect.center());

        let id = arrow.id.with("recent_files");
        if arrow.clicked() {
            ui.memory_mut(|memory| memory.toggle_popup(id));
        }
        if !ui.memory(|memory| memory.is_popup_open(id)) {
            return;
        }
        let popup = recent_files_popup(ui.ctx(), id, arrow.rect, &self.recent_files);
        if popup.inner.is_some()
            || ui.input(|input| input.key_pressed(egui::Key::Escape))
            || (arrow.clicked_elsewhere() && popup.response.clicked_elsewhere())
        {
            ui.memory_mut(|memory| memory.close_popup());
        }
        if let Some(path) = popup.inner {
            self.request_action(PendingAction::Open(path), ui.ctx());
        }
    }

    fn navigate_to(&mut self, byte: usize) {
        self.requested_cursor = Some(core::byte_to_char(&self.text, byte));
        self.requested_scroll = self.requested_cursor;
    }

    fn outline(&mut self, ctx: &egui::Context) {
        let colors = colors_for(ctx);
        egui::SidePanel::left("outline")
            .default_width(chrome::OUTLINE_WIDTH)
            .width_range(chrome::OUTLINE_RANGE)
            .frame(egui::Frame::new().fill(colors.panel))
            .show(ctx, |ui| {
                let mut column = self.side_column(ui, chrome::Side::Left, 12.0);
                let ui = &mut column;
                ui.add_space(4.0);
                let lines = self.parsed.clone();
                let sections: Vec<_> = lines
                    .iter()
                    .filter_map(|line| {
                        line.section
                            .as_ref()
                            .map(|title| (title, line.span.start, line.index + 1))
                    })
                    .collect();
                if sections.is_empty() {
                    ui.label(
                        RichText::new(
                            "Заголовки: [Куплет], **Припев** или # Название отдельной строкой.",
                        )
                        .color(colors.muted)
                        .size(13.0),
                    );
                }
                egui::ScrollArea::vertical()
                    .id_salt("section_navigation")
                    .max_height(ui.available_height())
                    .show(ui, |ui| {
                        for (title, start, line) in sections {
                            let active = self.visible_section == Some(start);
                            let response = ui
                                .push_id(start, |ui| outline_link(ui, title, active, line))
                                .inner;
                            if response.has_focus() {
                                response.scroll_to_me(None);
                            }
                            if response.clicked() {
                                self.navigate_to(start);
                            }
                        }
                    });
            });
    }

    fn schedule_stress(&mut self) {
        self.stress_ticket.fetch_add(1, Relaxed);
        self.stress_analysis = None;
        self.meter_analysis = None;
        self.stress_loading = false;
        self.stress_due = matches!(self.editor_tab, EditorTab::Stress | EditorTab::Meter)
            .then(|| Instant::now() + Duration::from_millis(80));
    }

    fn start_stress(&mut self, ctx: &egui::Context) {
        self.stress_due = None;
        let generation = self.stress_ticket.clone();
        let ticket = generation.load(Relaxed);
        let obsolete = move || generation.load(Relaxed) != ticket;
        let text = self.text.clone();
        let lines = self.parsed.clone();
        let marks = self.stress_marks.clone();
        let need_meter = self.editor_tab == EditorTab::Meter;
        let lexicon = self.lexicon.clone();
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        self.stress_loading = true;
        std::thread::spawn(move || {
            let analysis =
                stress::analyze_until(&text, &lines, &marks, lexicon.as_deref(), &obsolete);
            if obsolete() {
                return;
            }
            let metrical = need_meter
                .then(|| Arc::new(meter::analyze_until(&text, &lines, &analysis, &obsolete)));
            if obsolete() {
                return;
            }
            let _ = tx.send(Background::Stress(ticket, Arc::new(analysis), metrical));
            ctx.request_repaint();
        });
    }

    fn set_word_stress(&mut self, start: usize, vowel: Option<usize>) {
        let Some(token) = self
            .stress_analysis
            .as_ref()
            .and_then(|analysis| {
                analysis
                    .tokens
                    .iter()
                    .find(|token| token.span.start == start)
            })
            .cloned()
        else {
            return;
        };
        if self.text.get(token.span.clone()) != Some(token.word.as_str())
            || vowel.is_some_and(|v| v >= token.vowels.len())
        {
            return;
        }
        if self
            .stress_marks
            .iter()
            .any(|mark| mark.start == start && mark.word == token.word && mark.vowel == vowel)
        {
            return;
        }
        let previous = self.snapshot();
        self.stress_marks.retain(|mark| mark.start != start);
        let mut word = token.word.clone();
        // An accent already present in the source must be replaced, not drawn twice.
        if word.contains('\u{301}') {
            word = vowel.map_or_else(|| stress::clean(&word), |v| stress::accented(&word, v));
            self.text.replace_range(token.span, &word);
            stress::rebase(&self.stress_text, &self.text, &mut self.stress_marks);
            meter::rebase(&self.stress_text, &self.text, &mut self.meter_overrides);
            self.parsed = Arc::new(core::parse_lines(&self.text));
            self.stress_text = self.text.clone();
        }
        self.stress_marks.push(stress::Mark { start, word, vowel });
        let text_changed = previous.text != self.text;
        self.push_undo(previous);
        self.last_typing = None;
        if text_changed {
            self.after_document_change("Изменение ударения в тексте");
        } else {
            self.schedule_stress();
            self.schedule_search();
            self.autosave_due = Some(Instant::now() + Duration::from_millis(800));
            self.record_revision("Ручное ударение");
        }
        self.stress_selected = Some(start);
        self.set_status("Ударение сохранено в разметке. Ctrl+Z — отменить.", false);
    }

    fn reset_word_stress(&mut self, start: usize) {
        if !self.stress_marks.iter().any(|mark| mark.start == start) {
            return;
        }
        self.push_undo(self.snapshot());
        self.stress_marks.retain(|mark| mark.start != start);
        self.last_typing = None;
        self.schedule_stress();
        self.schedule_search();
        self.autosave_due = Some(Instant::now() + Duration::from_millis(800));
        self.record_revision("Автоматическое ударение");
    }

    fn open_stress_at_cursor(&mut self, ctx: &egui::Context) {
        let Some(id) = self.poem_editor_id else {
            return;
        };
        let Some(range) =
            egui::TextEdit::load_state(ctx, id).and_then(|state| state.cursor.char_range())
        else {
            return;
        };
        let byte = core::char_to_byte(&self.text, range.primary.index);
        self.open_stress_at_byte(ctx, byte, None);
    }

    fn word_stress_options(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &egui::Context,
        token: &stress::Token,
        vowels: &[usize],
    ) {
        ui.horizontal_wrapped(|ui| {
            for &vowel in vowels {
                let response = stress_option(
                    ui,
                    &token.word,
                    vowel,
                    token.selected == Some(vowel),
                    token.choices.contains(&vowel),
                    FontId::proportional(18.0),
                );
                if response.clicked() {
                    self.set_word_stress(token.span.start, Some(vowel));
                    self.close_stress_popup(ctx);
                }
            }
        });
    }

    fn close_stress_popup(&mut self, ctx: &egui::Context) {
        self.stress_selected = None;
        self.stress_focus = false;
        if let Some(id) = self.poem_editor_id {
            ctx.memory_mut(|memory| memory.request_focus(id));
        }
        self.restore_meter_focus(ctx);
    }

    fn stress_window(&mut self, ctx: &egui::Context) {
        let colors = colors_for(ctx);
        let Some(start) = self
            .stress_selected
            .filter(|_| matches!(self.editor_tab, EditorTab::Stress | EditorTab::Meter))
        else {
            return;
        };
        if self.pending_action.is_some() {
            return;
        }
        let token = self
            .stress_analysis
            .as_ref()
            .and_then(|analysis| {
                analysis
                    .tokens
                    .iter()
                    .find(|token| token.span.start == start)
            })
            .cloned();
        let mut open =
            !ctx.input_mut(|input| input.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
        egui::Window::new("Ударение в слове")
            .id(egui::Id::new(windows::STRESS_ID))
            .open(&mut open)
            .fixed_pos(self.stress_popup_pos)
            .constrain_to(ctx.screen_rect())
            .default_width(310.0)
            .resizable(false)
            .collapsible(false)
            .show(ctx, |ui| {
                let Some(token) = token else {
                    // Do not insert a newline in the poem while the chooser is loading.
                    if let Some(id) = self.poem_editor_id {
                        ctx.memory_mut(|memory| memory.surrender_focus(id));
                    }
                    ui.spinner();
                    ui.label("Обновляем разметку…");
                    return;
                };
                let (_, manual_choice) = manual_stress_word(
                    ui,
                    &token.word,
                    token.selected,
                    std::mem::take(&mut self.stress_focus),
                    self.stress_origin.as_ref().map(|origin| origin.vowel),
                );
                if let Some(vowel) = manual_choice {
                    self.set_word_stress(start, Some(vowel));
                    self.close_stress_popup(ctx);
                }
                ui.label(match token.source {
                    stress::Source::Manual => "Выбрано вручную",
                    stress::Source::Dictionary => "Ударение из словаря",
                    stress::Source::Text => "Ударение уже записано в тексте",
                    stress::Source::Single => "Один слог. В строке слово может быть безударным.",
                    stress::Source::Yo => "Подсказка по букве ё — проверьте составные слова",
                    stress::Source::Ambiguous => "Несколько вариантов — выберите по смыслу",
                    stress::Source::Unknown => "Нет в словаре — выберите ударную гласную",
                });
                if token.word.contains('\u{301}') {
                    ui.label(
                        RichText::new("Выбор другой гласной заменит знак в исходном слове.")
                            .small()
                            .color(colors.muted),
                    );
                }
                if token.choices.is_empty() && token.source != stress::Source::Unknown {
                    ui.label("Словарных вариантов нет.");
                } else if !token.choices.is_empty() {
                    ui.label("Из словаря Rhymes:");
                    self.word_stress_options(ui, ctx, &token, &token.choices);
                    if token
                        .selected
                        .is_some_and(|vowel| !token.choices.contains(&vowel))
                    {
                        ui.label("Текущий ручной выбор отсутствует в словаре.");
                    }
                }
                ui.horizontal(|ui| {
                    if ui.button("Без ударения").clicked() {
                        self.set_word_stress(start, None);
                        self.close_stress_popup(ctx);
                    }
                    if ui
                        .add_enabled(
                            self.stress_marks.iter().any(|mark| mark.start == start),
                            egui::Button::new("Авто"),
                        )
                        .clicked()
                    {
                        self.reset_word_stress(start);
                        self.close_stress_popup(ctx);
                    }
                });
                ui.label(
                    RichText::new(
                        "Выберите гласную мышью или стрелками ← →\n\
                         Enter — применить · Tab — далее · Esc — закрыть",
                    )
                    .small()
                    .color(colors.muted),
                );
            });
        if !open {
            self.close_stress_popup(ctx);
        }
    }

    fn copy_stress(&mut self, ctx: &egui::Context) {
        let analyzed;
        let analysis = match self.stress_analysis.as_deref() {
            Some(analysis) => analysis,
            None => {
                analyzed = stress::analyze(&self.text, &self.stress_marks, self.lexicon.as_deref());
                &analyzed
            }
        };
        let selected = self
            .poem_editor_id
            .and_then(|id| egui::TextEdit::load_state(ctx, id))
            .and_then(|state| state.cursor.char_range())
            .filter(|range| range.primary.index != range.secondary.index)
            .map(|range| {
                core::char_to_byte(&self.text, range.primary.index.min(range.secondary.index))
                    ..core::char_to_byte(&self.text, range.primary.index.max(range.secondary.index))
            });
        let fragment = selected.is_some();
        let range = selected.unwrap_or(0..self.text.len());
        let text = stress::export_range(&self.text, analysis, range.clone());
        let unresolved = analysis
            .tokens
            .iter()
            .filter(|token| {
                token.span.start < range.end
                    && token.span.end > range.start
                    && stress::needs_mark(&token.word)
                    && matches!(
                        token.source,
                        stress::Source::Unknown | stress::Source::Ambiguous
                    )
            })
            .count();
        ctx.copy_text(text);
        let subject = if fragment {
            "Фрагмент"
        } else {
            "Текст"
        };
        self.set_status(
            if unresolved == 0 {
                format!("{subject} с ударениями скопирован.")
            } else {
                format!(
                    "{subject} скопирован. Осталось выбрать ударение в {} словах.",
                    unresolved
                )
            },
            false,
        );
    }

    fn set_meter_override(&mut self, index: usize, choice: meter::Choice, feet: Option<usize>) {
        let Some((start, guard)) = meter::anchor(&self.text, index, self.meter_scope) else {
            return;
        };
        let feet = if matches!(choice, meter::Choice::Regular(_)) {
            feet.map(|n| n.clamp(1, 32))
        } else {
            None
        };
        let old = self.meter_overrides.iter().find(|item| {
            item.scope == self.meter_scope && item.start == start && item.guard == guard
        });
        if old.is_none() && choice == meter::Choice::Auto {
            return;
        }
        if old.is_some_and(|item| item.choice == choice && item.feet == feet) {
            return;
        }
        self.push_undo(self.snapshot());
        self.last_typing = None;
        self.meter_overrides.retain(|item| {
            !(item.scope == self.meter_scope && item.start == start && item.guard == guard)
        });
        if choice != meter::Choice::Auto {
            self.meter_overrides.push(meter::Override {
                scope: self.meter_scope,
                start,
                guard,
                choice,
                feet,
            });
        }
        self.autosave_due = Some(Instant::now() + Duration::from_millis(800));
        self.record_revision("Ручная модель размера");
        self.set_status("Модель размера обновлена. Ctrl+Z — отменить.", false);
    }

    fn meter_panel(&mut self, ui: &mut egui::Ui) {
        let Some(analysis) = self.meter_analysis.clone() else {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label("Анализируем размер…");
            });
            return;
        };
        let Some(line) = self
            .meter_line
            .and_then(|index| {
                analysis
                    .line(index)
                    .or_else(|| analysis.lines.iter().find(|line| line.index >= index))
                    .or_else(|| analysis.lines.last())
            })
            .or_else(|| analysis.lines.first())
        else {
            ui.label("Добавьте стихотворные строки для анализа размера.");
            return;
        };
        let own = meter::anchor(&self.text, line.index, self.meter_scope)
            .and_then(|(start, guard)| {
                self.meter_overrides.iter().find(|item| {
                    item.scope == self.meter_scope && item.start == start && item.guard == guard
                })
            })
            .cloned();
        let mut choice = own.as_ref().map_or(meter::Choice::Auto, |item| item.choice);
        let mut feet = own.as_ref().and_then(|item| item.feet);
        let old = (choice, feet);
        baseline::controls(ui, true, |ui| {
            baseline::label(
                ui,
                RichText::new(format!("Размер · строка {}", line.index + 1)).strong(),
                egui::TextStyle::Button.resolve(ui.style()),
            );
            egui::ComboBox::from_id_salt("meter_scope")
                .width(110.0)
                .selected_text(if self.meter_scope == meter::Scope::Section {
                    "Для секции"
                } else {
                    "Для строки"
                })
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut self.meter_scope, meter::Scope::Section, "Для секции");
                    ui.selectable_value(&mut self.meter_scope, meter::Scope::Line, "Для строки");
                });
            egui::ComboBox::from_id_salt("meter_model")
                .width(170.0)
                .selected_text(choice.name())
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut choice, meter::Choice::Auto, "Авто");
                    for model in meter::Meter::ALL {
                        ui.selectable_value(
                            &mut choice,
                            meter::Choice::Regular(model),
                            format!("{}  {}", model.name(), model.pattern()),
                        );
                    }
                    ui.selectable_value(&mut choice, meter::Choice::Free, "Свободный / смешанный");
                });
            if let meter::Choice::Regular(model) = choice {
                let mut custom = feet.is_some();
                let mut count = feet
                    .unwrap_or_else(|| meter::fit(line, model, None).feet)
                    .clamp(1, 32);
                let toggled = panel_checkbox(ui, &mut custom, "Стоп")
                    .on_hover_text("Задать число стоп для выбранной области")
                    .changed();
                let changed = ui
                    .add_enabled(custom, egui::DragValue::new(&mut count).range(1..=32))
                    .changed();
                if toggled || changed {
                    feet = custom.then_some(count);
                }
            } else {
                feet = None;
            }
        });
        if (choice, feet) != old {
            self.set_meter_override(line.index, choice, feet);
        }
        egui::CollapsingHeader::new(format!("Разбор строки {}", line.index + 1))
            .id_salt("meter_line_details")
            .show(ui, |ui| self.meter_line_details(ui, &analysis, line));
    }

    fn meter_line_details(
        &mut self,
        ui: &mut egui::Ui,
        analysis: &meter::Analysis,
        line: &meter::Line,
    ) {
        let colors = palette(ui);
        let section = &analysis.sections[line.section];
        let (detected, feet) = analysis.row_model(line, &self.meter_overrides);
        let manual = meter::resolve(&self.text, line.index, &self.meter_overrides);
        let provenance = manual.map_or(
            if matches!(section.detected, meter::Detection::Regular(_)) {
                "авто секции"
            } else {
                "авто строки"
            },
            |item| {
                if item.scope == meter::Scope::Line {
                    "задано для строки"
                } else {
                    "задано для секции"
                }
            },
        );
        ui.label(
            RichText::new(format!(
                "Авто: секция «{}» — {} · строка — {}",
                section.name,
                section.detected.name(),
                line.detected.name()
            ))
            .small()
            .color(colors.muted),
        )
        .on_hover_text(format!(
            "Заголовок секции: позиция {}. Автоматические оценки не переписывают ударения.",
            section.start
        ));
        let selected = if let meter::Detection::Regular(model) = detected {
            Some(meter::fit(line, model, feet))
        } else {
            None
        };
        if let Some(fit) = &selected {
            let estimate = if line.coverage < 0.55 || line.anchors < 2 {
                "недостаточно подтверждённых ударений"
            } else if line.uncertain_words > 0 {
                "есть неоднозначные слова"
            } else if fit.score >= 0.95 && line.anchors >= 3 {
                "хорошее соответствие"
            } else if fit.score >= 0.82 {
                "возможный вариант"
            } else {
                "заметные отклонения"
            };
            ui.label(
                RichText::new(format!(
                    "{} · стоп: {} · {} · {}",
                    fit.meter.name(),
                    fit.feet,
                    provenance,
                    estimate
                ))
                .color(colors.accent),
            );
            ui.label(RichText::new(format!("Вне схемы: {} · пропущенных сильных позиций: {} · неподтверждённых слов: {}{}",fit.extra.len(),fit.missing.len(),line.uncertain_words,if fit.length_mismatch {" · длина не соответствует числу стоп"}else{""})).small().color(colors.muted))
                .on_hover_text("Пропуски сильных позиций бывают допустимым ритмическим вариантом. Совпадение с моделью — эвристическая оценка, не вероятность правильного ответа.");
        } else {
            ui.label(
                RichText::new(format!("{} · {}", detected.name(), provenance)).color(colors.accent),
            );
        }
        egui::CollapsingHeader::new("Другие модели").id_salt("meter_alternatives").show(ui,|ui| {
            ui.horizontal_wrapped(|ui| { for fit in &line.candidates {
                let label=if line.coverage>=0.55 && line.anchors>=2 {format!("{} · {}%",fit.meter.name(),(fit.score*100.0).round())}else{fit.meter.name().into()};
                if ui.button(label).on_hover_text("Сравнение с моделью для этой строки; нажмите, чтобы выбрать её для указанной области").clicked() {self.set_meter_override(line.index,meter::Choice::Regular(fit.meter),None);}
            }});
        });
    }

    fn workspace(&mut self, ctx: &egui::Context) {
        self.stress_shortcuts(ctx);
        if self.focus_mode.active {
            self.focus_feedback(ctx);
        } else {
            self.document_strip(ctx);
            if self.blocked() {
                ctx.request_repaint();
                return;
            }
            self.toolbar(ctx);
            if self.blocked() || self.allow_close || self.focus_mode.active {
                ctx.request_repaint();
                return;
            }
            self.status_bar(ctx);
        }
        self.rhyme_shortcuts(ctx);
        let outline = self.outline_visible();
        let rhymes = self.rhymes_visible();
        if outline {
            self.outline(ctx);
        }
        if rhymes {
            self.rhyme_panel(ctx);
        }
        if !self.focus_mode.active {
            self.work_bar(ctx, outline, rhymes);
            // A tab can have different panel preferences. Rebuild the columns
            // before presenting the new tab, without a frame of stale geometry.
            if outline != self.outline_visible() || rhymes != self.rhymes_visible() {
                ctx.request_discard("Reflow side panels");
            }
        }
        #[cfg(feature = "smoke")]
        if self.smoke_test && matches!(self.smoke_stage, 22 | 23) {
            ctx.input_mut(|input| input.events.push(egui::Event::Copy));
        }
        self.editor(ctx);
        self.restore_meter_focus(ctx);
    }

    fn editor(&mut self, ctx: &egui::Context) {
        let colors = colors_for(ctx);
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(colors.canvas).inner_margin(22.0))
            .show(ctx, |root| {
                let mut column = self.editor_column(root);
                let ui = &mut column;
                if self.find.open {
                    if let Some(offset) =
                        self.find
                            .bar(ui, &self.text, self.revision, self.poem_editor_id)
                    {
                        self.requested_scroll = Some(core::byte_to_char(&self.text, offset));
                    }
                }
                if self.editor_tab == EditorTab::Stress && !self.focus_mode.active {
                    self.stress_summary(ui);
                }
                let caption_slot = if self.editor_tab == EditorTab::Meter && !self.focus_mode.active
                {
                    meter_grid::legend(ui, self.meter_symbols)
                } else {
                    None
                };
                if self.editor_tab == EditorTab::Cover {
                    self.cover_controls(ui);
                }
                if ui.cursor().top() > ui.max_rect().top() {
                    ui.add_space(16.0);
                }
                let editor_id = ui.make_persistent_id(("poem_text", &self.document_id));
                if self.tabs.focus {
                    self.tabs.focus = false;
                    ctx.memory_mut(|m| m.request_focus(editor_id));
                }
                self.poem_editor_id = Some(editor_id);
                if let Some(cursor) = self.requested_cursor.take() {
                    focus_poem_cursor(ctx, editor_id, cursor);
                }
                if self.editor_tab == EditorTab::Cover {
                    self.paste_original(ctx, editor_id);
                }
                let previous_title = self.document_title.clone();
                #[cfg(feature = "smoke")]
                if self.smoke_test && matches!(self.smoke_stage, 6 | 8 | 10) {
                    let mut state = egui::TextEdit::load_state(ctx, editor_id).unwrap_or_default();
                    let count = self.text.chars().count();
                    let range = if self.smoke_stage == 6 {
                        egui::text::CCursorRange::two(
                            egui::text::CCursor::new(0),
                            egui::text::CCursor::new(count),
                        )
                    } else {
                        let at = if self.smoke_stage == 10 {
                            core::byte_to_char(&self.text, self.text.find("полями").unwrap())
                        } else {
                            count
                        };
                        egui::text::CCursorRange::one(egui::text::CCursor::new(at))
                    };
                    state.cursor.set_char_range(Some(range));
                    state.store(ctx, editor_id);
                    ui.memory_mut(|memory| memory.request_focus(editor_id));
                    let draft = if self.smoke_stage == 6 {
                        FORMAT_DRAFT
                    } else if self.smoke_stage == 8 {
                        "\n# Бридж\nТихо\n"
                    } else {
                        "**ти́хими** "
                    };
                    ctx.input_mut(|input| input.events.push(egui::Event::Paste(draft.into())));
                    self.smoke_stage += 1;
                }
                let editor_focused = ui.memory(|memory| memory.has_focus(editor_id));
                let copy_with_stress = self.editor_tab == EditorTab::Stress
                    && editor_focused
                    && self.pending_action.is_none()
                    && ctx.input_mut(|input| {
                        let previous_len = input.events.len();
                        input
                            .events
                            .retain(|event| !matches!(event, egui::Event::Copy));
                        input.events.len() < previous_len
                    });
                let mut pasted =
                    self.editor_tab == EditorTab::Cover && self.prepare_cover_paste(ctx, editor_id);
                let mut pasted_accents = false;
                let mut paste_bytes = None;
                if editor_focused
                    && self.editor_tab != EditorTab::Cover
                    && ctx.input(|input| {
                        input
                            .events
                            .iter()
                            .any(|e| matches!(e, egui::Event::Paste(_)))
                    })
                {
                    let range = egui::TextEdit::load_state(ctx, editor_id)
                        .and_then(|state| state.cursor.char_range())
                        .map(|range| {
                            range.primary.index.min(range.secondary.index)
                                ..range.primary.index.max(range.secondary.index)
                        });
                    let replaces_all = self.text.trim().is_empty()
                        || range.as_ref().is_some_and(|range| {
                            range.start == 0 && range.end == self.text.chars().count()
                        });
                    let inline_position = range.as_ref().is_some_and(|range| {
                        let start = core::char_to_byte(&self.text, range.start);
                        let end = core::char_to_byte(&self.text, range.end);
                        !self.text[..start]
                            .rsplit('\n')
                            .next()
                            .unwrap_or("")
                            .trim()
                            .is_empty()
                            || !self.text[end..]
                                .split('\n')
                                .next()
                                .unwrap_or("")
                                .trim()
                                .is_empty()
                    });
                    let mut title = None;
                    ctx.input_mut(|input| {
                        for event in &mut input.events {
                            if let egui::Event::Paste(contents) = event {
                                let formatted =
                                    if inline_position && !contents.contains(['\n', '\r']) {
                                        formatter::FormattedPaste {
                                            text: formatter::format_inline(contents),
                                            title: None,
                                        }
                                    } else {
                                        formatter::format_paste(
                                            contents,
                                            replaces_all && title.is_none(),
                                        )
                                    };
                                *contents = formatted.text;
                                pasted_accents |= contents.contains('\u{301}');
                                paste_bytes = (!pasted).then_some(contents.len());
                                if formatted.title.is_some() {
                                    title = formatted.title;
                                }
                                pasted = true;
                            }
                        }
                    });
                    if let Some(title) = title {
                        self.document_title = Some(title);
                    }
                }
                let tab = self.editor_tab;
                let selected = self
                    .selection
                    .as_ref()
                    .filter(|_| {
                        (!self.focus_mode.active && tab != EditorTab::Stress)
                            || self.rhymes_visible()
                    })
                    .map(|selection| selection.span.clone());
                let stress_highlights = self
                    .stress_analysis
                    .clone()
                    .filter(|_| self.editor_tab == EditorTab::Stress);
                let analyzed_text = &self.stress_text;
                let find = &self.find;
                let inline_meter = self.editor_tab == EditorTab::Meter;
                let syllables = inline_meter && !self.meter_symbols;
                let hide_accents = self.editor_tab == EditorTab::Format;
                let hover_id = editor_id.with("hovered_rhyme");
                let hovered = ui.data(|data| data.get_temp::<usize>(hover_id));
                let mut layouter = |ui: &egui::Ui, text: &str, wrap_width: f32| {
                    let mut job = if text == analyzed_text {
                        layout_parsed(text, selected.as_ref(), tab, hovered, &self.parsed, colors)
                    } else {
                        // The cached byte ranges refer to the text before this edit.
                        layout_parsed(text, None, tab, None, &core::parse_lines(text), colors)
                    };
                    for part in &mut job.sections {
                        if part.format.font_id.size == 21.0 {
                            part.format.font_id = verse_font(21.0);
                        } else if part.format.font_id.size == 17.0 {
                            part.format.font_id = fonts::verse_detail(17.0);
                        }
                    }
                    if text == analyzed_text {
                        if let Some(analysis) = &stress_highlights {
                            highlight_unresolved(&mut job, analysis, colors);
                        }
                        find.highlight(&mut job, colors);
                    }
                    // Only an analyzed grid requires one row per verse. Keep the
                    // temporary editable text visible while the analysis runs.
                    let grid = self
                        .meter_analysis
                        .as_deref()
                        .filter(|_| text == analyzed_text);
                    job.wrap.max_width = if inline_meter && grid.is_some() {
                        f32::INFINITY
                    } else {
                        wrap_width
                    };
                    compact_written_accents(&mut job);
                    if syllables {
                        meter_grid::layout_syllables(ui, job, grid)
                    } else {
                        hanging::layout(ui, job)
                    }
                };
                let mut clicked_position = None;
                let mut stress_hit = None;
                let mut changed = false;
                let mut edit = None;
                let padding = ui.spacing().button_padding;
                let cover = tab == EditorTab::Cover;
                let show_numbers = !cover && (!self.focus_mode.active || inline_meter);
                let gutter = if show_numbers {
                    (LINE_NUMBER_GUTTER - padding.x).max(0.0)
                } else {
                    0.0
                };
                let preview = cover && self.original_is_primary();
                let mut secondary_edit = None;
                let mut tag_change = None;
                let pair = cover.then(|| {
                    let before = self.panels.cover_columns;
                    let pair = cover::Pair::new(
                        ui,
                        &self.text,
                        &self.secondary_text,
                        if preview {
                            cover::Column::Original
                        } else {
                            cover::Column::Cover
                        },
                        self.panels.cover_first,
                        &mut self.panels.cover_columns,
                        &mut layouter,
                    );
                    if self.panels.cover_columns != before {
                        self.autosave_due = Some(Instant::now() + Duration::from_millis(800));
                    }
                    pair
                });
                let mut layouter = |ui: &egui::Ui, text: &str, width: f32| {
                    if let Some(pair) = &pair {
                        if pair.primary.text() == text {
                            return pair.primary.clone();
                        }
                    }
                    layouter(ui, text, width)
                };
                let editor_width = (ui.available_width() - gutter - 2.0 * padding.x).max(80.0);
                // Keep blank space clickable without scrolling a short poem past its last line.
                let editor_height = ui.available_height().floor();
                let mut meter_hit = None;
                let scroll_output = egui::ScrollArea::new([inline_meter, true])
                    .id_salt(("poem_scroll", &self.document_id))
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        ui.horizontal_top(|ui| {
                            if let Some(pair) = &pair {
                                secondary_edit = pair.show_secondary(
                                    ui,
                                    &mut self.secondary_text,
                                    editor_height,
                                    &self.document_id,
                                    &mut tag_change,
                                );
                            } else {
                                ui.add_space(gutter);
                            }
                            let command_start = ctx.output(|output| output.commands.len());
                            let meter_view = inline_meter
                                .then(|| meter_grid::View::begin(ui, self.meter_symbols));
                            tag_menu::prepare_delete(ctx, editor_id, &self.text);
                            let output = multiline_input(
                                ui,
                                &mut edits::Buffer {
                                    text: &mut self.text,
                                    edit: &mut edit,
                                },
                            )
                            .id(editor_id)
                            .font(verse_font(21.0))
                            .desired_width(if let Some(pair) = &pair {
                                pair.width
                            } else if inline_meter {
                                editor_width
                            } else {
                                f32::INFINITY
                            })
                            .desired_rows(1)
                            .min_size(egui::vec2(0.0, editor_height))
                            .frame(false)
                            .hint_text(if preview {
                                "Вставьте оригинал…"
                            } else if cover {
                                "Напишите свою версию…"
                            } else {
                                "[Куплет 1]\nНачните писать или вставьте заготовку…"
                            })
                            .layouter(&mut layouter)
                            .show(ui);
                            ctx.accesskit_node_builder(editor_id, |node| {
                                node.set_label("Текст стихотворения");
                            });
                            let over = output
                                .response
                                .hover_pos()
                                .filter(|_| {
                                    !output.response.changed()
                                        && tab != EditorTab::Stress
                                        && !syllables
                                })
                                .and_then(|pos| {
                                    verse_style::hovered_word(
                                        &output.galley,
                                        pos - output.galley_pos,
                                        &self.parsed,
                                    )
                                });
                            if over != hovered {
                                ui.data_mut(|data| match over {
                                    Some(start) => data.insert_temp(hover_id, start),
                                    None => data.remove::<usize>(hover_id),
                                });
                                ctx.request_repaint();
                            }
                            if hide_accents {
                                ctx.output_mut(|output| {
                                    for command in &mut output.commands[command_start..] {
                                        if let egui::OutputCommand::CopyText(text) = command {
                                            *text = stress::clean(text);
                                        }
                                    }
                                });
                            }
                            for row in output.galley.rows.iter().filter(|_| !hide_accents) {
                                if row.visuals.glyph_vertex_range.is_empty() {
                                    continue;
                                }
                                if !ui
                                    .clip_rect()
                                    .intersects(row.rect.translate(output.galley_pos.to_vec2()))
                                {
                                    continue;
                                }
                                for pair in row.glyphs.windows(2) {
                                    if pair[1].chr == '\u{301}' && stress::is_vowel(pair[0].chr) {
                                        let vowel = &pair[0];
                                        let x = output.galley_pos.x
                                            + vowel.pos.x
                                            + vowel.advance_width * 0.55;
                                        let y = output.galley_pos.y + vowel.pos.y
                                            - vowel.font_ascent
                                            + 3.0;
                                        let color = output.galley.job.sections
                                            [vowel.section_index as usize]
                                            .format
                                            .color;
                                        ui.painter().line_segment(
                                            [egui::pos2(x - 1.2, y), egui::pos2(x + 1.8, y - 3.0)],
                                            Stroke::new(1.4_f32, color),
                                        );
                                    }
                                }
                            }
                            if self.editor_tab == EditorTab::Stress && !output.response.changed() {
                                if let Some(analysis) = &self.stress_analysis {
                                    stress_hit = paint_stresses(
                                        ui,
                                        &output.galley,
                                        output.galley_pos,
                                        &output.response,
                                        analysis,
                                    );
                                }
                            }
                            let lines = if self.text == self.stress_text {
                                self.parsed.clone()
                            } else {
                                Arc::new(core::parse_lines(&self.text))
                            };
                            if let Some(range) = output.cursor_range {
                                let byte =
                                    core::char_to_byte(&self.text, range.primary.ccursor.index);
                                if let Some(line) = lines
                                    .iter()
                                    .find(|line| line.span.start <= byte && byte <= line.span.end)
                                {
                                    if self.meter_line != Some(line.index) {
                                        self.meter_line = Some(line.index);
                                        ctx.request_repaint();
                                    }
                                }
                            }
                            let numbers = core::verse_numbers(&self.text, &lines);
                            // Track the section at the top reading edge, including wrapped lines.
                            // Include the first line's height: the scroll clip can start
                            // above the text padding even when its heading is at the top.
                            let reading_y = ui.clip_rect().top().max(output.galley_pos.y) + 32.0;
                            let cursor = output
                                .galley
                                .cursor_from_pos(egui::vec2(0.0, reading_y - output.galley_pos.y));
                            let byte = core::char_to_byte(&self.text, cursor.ccursor.index);
                            let section = lines
                                .iter()
                                .take_while(|line| line.span.start <= byte)
                                .filter(|line| line.section.is_some())
                                .last()
                                .map(|line| line.span.start);
                            if section != self.visible_section {
                                self.visible_section = section;
                                ctx.request_repaint();
                            }
                            let mut line = 0;
                            let mut first_row = true;
                            for row in &output.galley.rows {
                                if show_numbers && first_row {
                                    if let Some(number) = numbers.get(line).copied().flatten() {
                                        let number = if self.editor_tab == EditorTab::Meter {
                                            line + 1
                                        } else {
                                            number
                                        };
                                        let color = if self.editor_tab == EditorTab::Meter
                                            && self.meter_line == Some(line)
                                        {
                                            colors.accent
                                        } else {
                                            colors.muted
                                        };
                                        let label = ui.painter().layout_no_wrap(
                                            number.to_string(),
                                            FontId::proportional(12.0),
                                            color,
                                        );
                                        let pos = output.galley_pos
                                            + egui::vec2(
                                                -16.0 - label.size().x,
                                                baseline::row_y(row) - baseline::ascent(&label),
                                            );
                                        ui.painter().galley(pos, label, color);
                                    }
                                }
                                first_row = row.ends_with_newline;
                                if row.ends_with_newline {
                                    line += 1;
                                }
                            }
                            if !output.response.changed() {
                                if let (Some(view), Some(analysis)) =
                                    (meter_view, &self.meter_analysis)
                                {
                                    meter_hit = meter_grid::show(
                                        ui,
                                        &output.galley,
                                        output.galley_pos,
                                        &self.text,
                                        analysis,
                                        &self.meter_overrides,
                                        view,
                                    );
                                    if let Some(mut slot) = caption_slot {
                                        meter_grid::compact_caption(
                                            &mut slot,
                                            ui,
                                            analysis,
                                            &self.meter_overrides,
                                            self.meter_line,
                                        );
                                    }
                                }
                            }
                            let reveal_caret = std::mem::take(&mut self.focus_mode.reveal_caret);
                            if let Some(cursor) = self.requested_scroll.take() {
                                let mut rect = output
                                    .galley
                                    .pos_from_ccursor(egui::text::CCursor::new(cursor))
                                    .translate(output.galley_pos.to_vec2());
                                if inline_meter && !self.meter_symbols {
                                    // Align::TOP also aligns the left edge. Keep the first columns in view.
                                    rect.min.x -= ui.clip_rect().width() * 0.5;
                                }
                                ui.scroll_to_rect(rect, Some(egui::Align::TOP));
                            } else if reveal_caret {
                                if let Some(range) = output.cursor_range {
                                    let rect = output
                                        .galley
                                        .pos_from_cursor(&range.primary)
                                        .translate(output.galley_pos.to_vec2());
                                    ui.scroll_to_rect(rect.expand(4.0), None);
                                }
                            }
                            changed = output.response.changed();
                            if tag_menu::show(ui, &output, &self.text, &mut tag_change) {
                                self.last_typing = None;
                                self.stress_selected = None;
                            } else if output.response.clicked() && !output.response.double_clicked()
                            {
                                if let Some(pos) = output.response.interact_pointer_pos() {
                                    let cursor =
                                        output.galley.cursor_from_pos(pos - output.galley_pos);
                                    clicked_position = Some(cursor.ccursor.index);
                                }
                            }
                        });
                    });
                if let Some(hit) = meter_hit {
                    self.meter_line = Some(hit.line);
                    let cursor = core::byte_to_char(&self.text, hit.byte);
                    if hit.inspect_stress {
                        // Move the caret before the chooser takes focus, never on its next frame.
                        focus_poem_cursor(ctx, editor_id, cursor);
                        self.open_stress_at_byte(ctx, hit.byte, None);
                    } else {
                        self.requested_cursor = Some(cursor);
                    }
                    clicked_position = if syllables && !hit.inspect_stress {
                        self.requested_cursor
                    } else {
                        None
                    };
                    ctx.request_repaint();
                }
                self.editor_scroll = scroll_output.state.offset.y;
                if changed || self.document_title != previous_title {
                    let now = Instant::now();
                    let tags_changed = tag_menu::tags_changed(&self.stress_text, &self.text);
                    let mirrored = if cover && changed {
                        edit.as_ref().and_then(|edit| {
                            cover_sync::mirror(
                                &self.stress_text,
                                &self.text,
                                &self.secondary_text,
                                edit,
                            )
                        })
                    } else {
                        None
                    };
                    let separate = pasted || mirrored.is_some() || (cover && tags_changed);
                    let coalesce = !separate
                        && self.undo.last().is_some_and(|s| s.cover_edit.is_none())
                        && self.last_typing.is_some_and(|last| {
                            now.duration_since(last) < Duration::from_millis(650)
                        });
                    if !coalesce {
                        // stress_text still holds the pre-edit text until after_document_edit.
                        let mut previous = DocumentState {
                            cover_edit: None,
                            cover_position: None,
                            text: self.stress_text.clone(),
                            title: previous_title,
                            rhyme_links: self.rhyme_links.clone(),
                            stress_marks: self.stress_marks.clone(),
                            meter_overrides: self.meter_overrides.clone(),
                        };
                        if cover
                            && tags_changed
                            && self.last_typing.is_some()
                            && self.undo.last().is_some_and(|s| {
                                s.cover_edit.is_none()
                                    && cover_sync::typed_tag(&s.text, &self.text, edit.as_ref())
                            })
                        {
                            previous = self.undo.pop().unwrap();
                        }
                        if let Some(peer) = mirrored.or_else(|| {
                            if tags_changed {
                                self.missing_cover_template()
                            } else {
                                None
                            }
                        }) {
                            self.set_secondary(&mut previous, peer);
                        }
                        self.push_undo(previous);
                    } else {
                        self.redo.clear();
                    }
                    self.last_typing = (!separate).then_some(now);
                    let imported = if changed && pasted_accents {
                        let mut state =
                            egui::TextEdit::load_state(ctx, editor_id).unwrap_or_default();
                        let range = state.cursor.char_range();
                        let inserted = paste_bytes.zip(range).and_then(|(bytes, range)| {
                            let end = core::char_to_byte(&self.text, range.primary.index);
                            Some(end.checked_sub(bytes)?..end)
                        });
                        let imported =
                            stress::import_paste(&self.stress_text, &mut self.text, inserted);
                        if let Some(imported) = &imported {
                            if let Some(mut range) = range {
                                range.primary.index = imported.cursor_index(range.primary.index);
                                range.secondary.index =
                                    imported.cursor_index(range.secondary.index);
                                state.cursor.set_char_range(Some(range));
                                state.store(ctx, editor_id);
                            }
                            clicked_position =
                                clicked_position.map(|index| imported.cursor_index(index));
                            ctx.request_repaint();
                        }
                        imported
                    } else {
                        None
                    };
                    self.rebase_document_edit(imported, edit);
                    if tags_changed {
                        self.number_verses(ctx, editor_id);
                    }
                    self.finish_document_edit("Набор / вставка");
                }
                if let Some(change) = secondary_edit {
                    self.edit_secondary(ctx, change);
                }
                if let Some(change) = tag_change {
                    self.change_tag(ctx, change, editor_id);
                }
                if copy_with_stress {
                    self.copy_stress(ctx);
                }
                if let Some(character) = clicked_position {
                    self.last_typing = None;
                    if self.editor_tab == EditorTab::Stress {
                        if let Some((start, _vowel, pos)) = stress_hit {
                            self.stress_origin = None;
                            self.stress_popup_pos = pos;
                            self.stress_selected = Some(start);
                            self.stress_focus = true;
                        } else {
                            self.stress_selected = None;
                        }
                    } else {
                        self.select_word(core::char_to_byte(&self.text, character));
                    }
                }
            });
    }

    fn auxiliary_focused(&self, ctx: &egui::Context) -> bool {
        self.find.focused(ctx)
            || self.fonts.search_focused(ctx)
            || ctx.memory(|m| {
                m.has_focus("rhyme_anchor".into()) || m.has_focus("dictionary_path".into())
            })
    }

    fn pending_window(&mut self, ctx: &egui::Context) {
        let colors = colors_for(ctx);
        if self.pending_action.is_none() {
            return;
        }
        let mut decision = 0;
        egui::Modal::new("save_changes".into()).show(ctx,|ui| {
                ui.heading("Сохранить изменения?");
                if self.status_is_error {ui.colored_label(colors.error,&self.status);}
                ui.label(self.tab_name(self.tabs.active));
                if self.saving_cover() && !self.cover_texts().0.trim().is_empty() {
                    ui.label("Оригинал сохранится в .txt, а текст кавера — в .cover рядом с ним.");
                }
                if !matches!(self.pending_action, Some(PendingAction::CloseTab)) && self.tabs.active_count() > 1 {
                    ui.label("Все открытые вкладки останутся в локальной сессии.");
                }
                if matches!(self.pending_action, Some(PendingAction::Restart)) {
                    ui.label("Без сохранения файл не изменится; текущие правки будут перенесены в новую копию редактора.");
                }
                ui.add_space(12.0);
                ui.horizontal(|ui| {
                    if ui.button("Сохранить").clicked() {
                        decision = 1;
                    }
                    if ui.button("Продолжить без сохранения").clicked() {
                        decision = 2;
                    }
                    if ui.button("Отмена").clicked() {
                        decision = 3;
                    }
                });
            });
        if decision == 1 && self.save(false) || decision == 2 {
            if let Some(action) = self.pending_action.take() {
                self.execute_action(action, ctx);
            }
        } else if decision == 3 || ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.pending_action = None;
        }
    }
}

impl eframe::App for PoetApp {
    fn raw_input_hook(&mut self, ctx: &egui::Context, input: &mut egui::RawInput) {
        #[cfg(feature = "smoke")]
        if self.smoke_test {
            self.smoke_keyboard(input);
        }
        if self.lyrics.is_none() {
            self.tab_shortcuts(ctx, input);
        }
    }

    fn persist_egui_memory(&self) -> bool {
        false
    }

    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        if self.restart_frame(ctx) {
            return;
        }
        #[cfg(feature = "smoke")]
        if self.smoke_test
            && std::env::args()
                .any(|arg| arg == "--smoke-restart" || arg == "--smoke-restart-child")
        {
            self.smoke_restart(ctx);
            return;
        }
        self.receive_background();
        self.receive_history();
        if self.allow_close {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            return;
        }
        if !self.smoke_test && ctx.input(|i| i.viewport().close_requested()) {
            if self.recovery_choice.is_some() {
                self.allow_close = true;
                return;
            }
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            if !self.blocked() {
                self.request_action(PendingAction::Close, ctx);
            }
        }
        if self.allow_close {
            return;
        }
        if self.blocked() {
            self.decision_frame(ctx);
            return;
        }
        if self.typing_due.is_some_and(|due| Instant::now() >= due) {
            self.flush_typing();
        }
        if !self.smoke_test && self.autosave_due.is_some_and(|due| Instant::now() >= due) {
            self.autosave_due = None;
            if let Err(error) = storage::save_recovery(&self.recovery_session()) {
                self.set_status(
                    format!("Не удалось сохранить восстановление: {error}"),
                    true,
                );
            }
        }
        if self.lyrics.is_some() {
            if self.typing_due.is_some() || self.autosave_due.is_some() {
                ctx.request_repaint_after(Duration::from_millis(100));
            }
            self.lyrics_frame(ctx);
            return;
        }
        self.tool_shortcuts(ctx);
        let auxiliary_focused = self.auxiliary_focused(ctx);
        if self.stress_due.is_some_and(|due| Instant::now() >= due) {
            self.start_stress(ctx);
        }
        let shortcuts = ctx.input_mut(|input| document_shortcuts(input, auxiliary_focused));
        if self.pending_action.is_none() {
            if shortcuts.undo {
                self.undo();
            }
            if shortcuts.redo {
                self.redo();
            }
            if shortcuts.save || shortcuts.save_as {
                self.save(shortcuts.save_as);
            }
            if shortcuts.open {
                self.open(ctx);
            }
        }
        if self.search_due.is_some_and(|due| Instant::now() >= due) {
            self.start_search(ctx);
        }
        if self.blocked() {
            self.decision_frame(ctx);
            return;
        }
        self.workspace(ctx);
        if self.blocked() || self.allow_close {
            return;
        }
        self.dictionary_window(ctx);
        self.font_window(ctx);
        self.updates_window(ctx);
        if self.restart_state.is_some() {
            ctx.request_repaint();
            return;
        }
        self.history_window(ctx);
        self.stress_window(ctx);
        if self.blocked() {
            ctx.request_repaint();
            return;
        }
        #[cfg(feature = "smoke")]
        if self.smoke_test {
            self.smoke_update(ctx);
        }
        if self.typing_due.is_some()
            || self.stress_due.is_some()
            || self.stress_loading
            || self.search_due.is_some()
            || self.autosave_due.is_some()
            || self.dictionary_loading.is_some()
            || self.search_loading
        {
            ctx.request_repaint_after(Duration::from_millis(if self.search_due.is_some() {
                25
            } else {
                80
            }));
        }
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.flush_typing();
        if let Some(history) = &mut self.history {
            history.shutdown();
        }
        if self.smoke_test || self.restart_committed || self.incoming_restart.is_some() {
            return;
        }
        if !self.allow_close && self.recovery_choice.is_none() {
            if let Err(e) = storage::save_recovery(&self.recovery_session()) {
                eprintln!("{e}");
            }
        }
    }
}

#[derive(Default, Debug, PartialEq)]
struct DocumentShortcuts {
    undo: bool,
    redo: bool,
    save: bool,
    save_as: bool,
    open: bool,
}

fn document_shortcuts(input: &mut egui::InputState, find_focused: bool) -> DocumentShortcuts {
    use egui::{Key, Modifiers};
    // egui permits extra Shift on a plain command. Consume specific chords first.
    let shifted = Modifiers::COMMAND | Modifiers::SHIFT;
    DocumentShortcuts {
        redo: !find_focused
            && (input.consume_key(shifted, Key::Z)
                || input.consume_key(Modifiers::COMMAND, Key::Y)),
        undo: !find_focused && input.consume_key(Modifiers::COMMAND, Key::Z),
        save_as: input.consume_key(shifted, Key::S),
        save: input.consume_key(Modifiers::COMMAND, Key::S),
        open: input.consume_key(Modifiers::COMMAND, Key::O),
    }
}

fn focus_poem_cursor(ctx: &egui::Context, id: egui::Id, index: usize) {
    let mut state = egui::TextEdit::load_state(ctx, id).unwrap_or_default();
    state
        .cursor
        .set_char_range(Some(egui::text::CCursorRange::one(
            egui::text::CCursor::new(index),
        )));
    state.store(ctx, id);
    ctx.memory_mut(|m| m.request_focus(id));
}

fn text_end_after_replacement(before: &str, after: &str, old: &Range<usize>) -> usize {
    after.len() - (before.len() - old.end)
}

fn replacement_spelling<'a>(original: &str, candidate: &'a core::Candidate) -> &'a str {
    if core::explicit_stress(original).is_some() {
        &candidate.stressed
    } else {
        &candidate.word
    }
}

fn saved_anchor_stress(
    text: &str,
    line: Option<usize>,
    anchor: &str,
    marks: &[stress::Mark],
) -> Option<usize> {
    let line = line?;
    if marks.is_empty() || core::explicit_stress(anchor).is_some() {
        return None;
    }
    let lines = core::parse_lines(text);
    let span = lines.get(line)?.last_word.as_ref()?;
    if &text[span.clone()] != anchor {
        return None;
    }
    marks
        .iter()
        .find(|mark| mark.start == span.start && mark.word == anchor)
        .and_then(|mark| mark.vowel)
        .filter(|vowel| *vowel < core::syllables(anchor))
}

fn dictionary_stress_row(
    ui: &mut egui::Ui,
    word: &str,
    known: &[usize],
    selected: Option<usize>,
) -> Option<usize> {
    let colors = palette(ui);
    if known.is_empty() {
        return None;
    }
    let mut choice = None;
    baseline::controls(ui, true, |ui| {
        let font = egui::TextStyle::Button.resolve(ui.style());
        let label = RichText::new("Ударение из словаря:")
            .small()
            .color(colors.muted);
        baseline::label(ui, label, font.clone());
        for &index in known {
            if stress_option(ui, word, index, selected == Some(index), true, font.clone()).clicked()
            {
                choice = Some(index);
            }
        }
    });
    choice
}

fn rhyme_counts(ui: &mut egui::Ui, visible: usize, exact: usize, total: usize) -> bool {
    let colors = palette(ui);
    let visible_label = format!("Вариантов · {}", format_count(visible));
    let exact_label = format!("Точных · {}", format_count(exact));
    let full = format!("{visible_label}    {exact_label}");
    let fits = |s: &str| {
        ui.painter()
            .layout_no_wrap(s.into(), FontId::proportional(12.0), colors.muted)
            .size()
            .x
            <= ui.available_width()
    };
    let counts = if fits(&full) {
        full
    } else {
        let compact = format!(
            "Вариантов {}  Точных {}",
            format_count(visible),
            format_count(exact)
        );
        if fits(&compact) {
            compact
        } else {
            format!("{visible_label}\n{exact_label}")
        }
    };
    let multiline = counts.contains('\n');
    let counts = RichText::new(counts).size(12.0).color(colors.muted);
    if visible >= total {
        ui.label(counts);
        return false;
    }
    let mut show_all = false;
    baseline::controls(ui, true, |ui| {
        if multiline {
            ui.vertical(|ui| {
                ui.label(counts);
            });
        } else {
            baseline::label(ui, counts, egui::TextStyle::Button.resolve(ui.style()));
        }
        let button = egui::Button::new(format!("Все ({})", format_count(total)))
            .wrap_mode(egui::TextWrapMode::Extend);
        show_all = ui.add(button).clicked();
    });
    show_all
}

fn replacement_heading(ui: &mut egui::Ui, word: &str) {
    let colors = palette(ui);
    ui.horizontal_wrapped(|ui| {
        let font = FontId::proportional(18.0);
        baseline::label(
            ui,
            RichText::new("ЗАМЕНИТЬ").size(12.0).color(colors.muted),
            font.clone(),
        );
        let word =
            egui::WidgetText::from(RichText::new(word).font(font).color(colors.accent).strong())
                .into_galley(
                    ui,
                    Some(egui::TextWrapMode::Wrap),
                    ui.available_width(),
                    egui::TextStyle::Body,
                );
        ui.label(word);
    });
}

const MANUAL_STRESS_SIZE: f32 = 20.0;

fn manual_stress_row(
    ui: &mut egui::Ui,
    word: &str,
    selected: Option<usize>,
) -> (egui::Response, Option<usize>) {
    let colors = palette(ui);
    ui.horizontal_wrapped(|ui| {
        baseline::label(
            ui,
            RichText::new("Вручную: нажмите на гласную")
                .small()
                .color(colors.muted),
            FontId::proportional(MANUAL_STRESS_SIZE),
        );
        manual_stress_word(ui, word, selected, false, None)
    })
    .inner
}

// Keep the word intact while making each vowel a separate click target.
fn manual_stress_word(
    ui: &mut egui::Ui,
    word: &str,
    selected: Option<usize>,
    request_focus: bool,
    initial_vowel: Option<usize>,
) -> (egui::Response, Option<usize>) {
    let colors = palette(ui);
    let clean = stress::clean(word);
    let galley = egui::WidgetText::from(
        RichText::new(clean)
            .size(MANUAL_STRESS_SIZE)
            .color(colors.ink),
    )
    .into_galley(
        ui,
        Some(egui::TextWrapMode::Wrap),
        ui.available_width(),
        egui::TextStyle::Body,
    );
    let (rect, mut response) = ui.allocate_exact_size(galley.size(), egui::Sense::click());
    let current = stress_keys::vowel_focus(
        ui,
        &mut response,
        word,
        initial_vowel.or(selected),
        request_focus,
    );
    let focused = current.filter(|_| response.has_focus());
    ui.painter().galley(rect.min, galley.clone(), colors.ink);
    let pointer = response.hover_pos();
    let click = response
        .interact_pointer_pos()
        .filter(|_| response.clicked_by(egui::PointerButton::Primary));
    let mut vowel = 0;
    let mut choice = current.filter(|_| response.clicked() && click.is_none());
    for row in &galley.rows {
        for glyph in &row.glyphs {
            if !stress::is_vowel(glyph.chr) {
                continue;
            }
            let bounds = glyph.logical_rect().translate(rect.min.to_vec2());
            if focused == Some(vowel) {
                ui.painter().rect_stroke(
                    bounds.expand(1.0),
                    2.0,
                    Stroke::new(1.5_f32, colors.accent),
                    egui::StrokeKind::Outside,
                );
            }
            if selected == Some(vowel) {
                let x = bounds.center().x;
                let y = rect.top() + row.rect.top();
                ui.painter().line_segment(
                    [egui::pos2(x - 1.0, y + 5.0), egui::pos2(x + 2.0, y + 1.0)],
                    Stroke::new(1.5_f32, colors.accent),
                );
            }
            if pointer.is_some_and(|point| bounds.contains(point)) {
                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                let underline = bounds.bottom() - 1.0;
                ui.painter().line_segment(
                    [
                        egui::pos2(bounds.left(), underline),
                        egui::pos2(bounds.right(), underline),
                    ],
                    Stroke::new(2.0_f32, colors.accent),
                );
            }
            if click.is_some_and(|point| bounds.contains(point)) {
                choice = Some(vowel);
            }
            vowel += 1;
        }
    }
    (response, choice)
}

// egui does not shape combining accents consistently in all fonts. Render the
// clean word and draw the accent over its vowel, as in the poem itself.
fn rhyme_button(
    ui: &mut egui::Ui,
    candidate: &core::Candidate,
    compact: bool,
    selected: bool,
) -> egui::Response {
    let colors = palette(ui);
    let available = (ui.available_width() - 2.0 * ui.spacing().button_padding.x).max(1.0);
    let size = if compact { 15. } else { 17. };
    let galley = ui.fonts(|f| {
        f.layout(
            candidate.word.clone(),
            FontId::proportional(size),
            match core::Quality::of(candidate.score) {
                core::Quality::Exact => colors.accent,
                core::Quality::Rich => colors.ink,
                core::Quality::Medium => colors.rhyme_medium,
                core::Quality::Rough => colors.muted,
            },
            available,
        )
    });
    let mut button = egui::Button::new(galley.clone()).selected(selected);
    if !compact {
        button = button.min_size(egui::vec2(ui.available_width(), 0.0));
    }
    let response = ui.add(button);
    if let Some(vowel) = core::explicit_stress(&candidate.stressed) {
        let origin = ui
            .layout()
            .align_size_within_rect(
                galley.size(),
                response.rect.shrink2(ui.spacing().button_padding),
            )
            .min;
        if let Some((row, glyph)) = galley
            .rows
            .iter()
            .flat_map(|row| row.glyphs.iter().map(move |glyph| (row, glyph)))
            .filter(|(_, glyph)| stress::is_vowel(glyph.chr))
            .nth(vowel)
        {
            if !matches!(glyph.chr, 'ё' | 'Ё') {
                let x = origin.x + glyph.pos.x + glyph.advance_width * 0.5;
                let y = origin.y + row.rect.top() + 5.;
                ui.painter().line_segment(
                    [egui::pos2(x - 1., y), egui::pos2(x + 2., y - 3.)],
                    Stroke::new(1.4_f32, colors.accent),
                );
            }
        }
    }
    response
}

fn stress_option(
    ui: &mut egui::Ui,
    word: &str,
    vowel: usize,
    selected: bool,
    dictionary: bool,
    font: FontId,
) -> egui::Response {
    let clean = stress::clean(word);
    let color = ui.visuals().text_color();
    let mut job = egui::text::LayoutJob::default();
    job.append(
        &clean,
        0.0,
        TextFormat {
            font_id: font,
            color,
            valign: egui::Align::Center,
            underline: if dictionary {
                Stroke::new(1.0_f32, color)
            } else {
                Stroke::NONE
            },
            ..Default::default()
        },
    );
    job.wrap.max_width = (ui.available_width() - 2.0 * ui.spacing().button_padding.x).max(1.0);
    let galley = ui.fonts(|fonts| fonts.layout_job(job));
    let response = ui.add(egui::Button::new(galley.clone()).selected(selected));
    if let Some((row, glyph)) = galley
        .rows
        .iter()
        .flat_map(|row| row.glyphs.iter().map(move |glyph| (row, glyph)))
        .filter(|(_, glyph)| stress::is_vowel(glyph.chr))
        .nth(vowel)
    {
        let origin = response.rect.center() - galley.size() * 0.5;
        let x = origin.x + glyph.pos.x + glyph.advance_width * 0.5;
        let y = origin.y + row.rect.top();
        ui.painter().line_segment(
            [egui::pos2(x - 1.0, y + 5.0), egui::pos2(x + 2.0, y + 1.0)],
            Stroke::new(1.5_f32, color),
        );
    }
    response.widget_info(|| {
        egui::WidgetInfo::selected(
            egui::WidgetType::Button,
            ui.is_enabled(),
            selected,
            stress::accented(word, vowel),
        )
    });
    response.on_hover_text(format!("Ударение на {}-й слог", vowel + 1))
}

fn paint_stresses(
    ui: &egui::Ui,
    galley: &egui::Galley,
    origin: egui::Pos2,
    response: &egui::Response,
    analysis: &stress::Analysis,
) -> Option<(usize, Option<usize>, egui::Pos2)> {
    let colors = palette(ui);
    let manual = colors.manual;
    let pointer = ui
        .ctx()
        .input(|input| input.pointer.hover_pos())
        .filter(|_| response.hovered());
    let mut hit = None;
    let mut byte = 0;
    let mut token_index = 0;
    for row in &galley.rows {
        if !ui
            .clip_rect()
            .intersects(row.rect.translate(origin.to_vec2()))
        {
            byte += row
                .glyphs
                .iter()
                .map(|glyph| glyph.chr.len_utf8())
                .sum::<usize>()
                + usize::from(row.ends_with_newline);
            continue;
        }
        for glyph in &row.glyphs {
            while analysis
                .tokens
                .get(token_index)
                .is_some_and(|token| token.span.end <= byte)
            {
                token_index += 1;
            }
            if let Some(token) = analysis.tokens.get(token_index).filter(|token| {
                token.span.contains(&byte)
                    && token.vowels.len() > 1
                    && !token.word.contains(['ё', 'Ё'])
            }) {
                let rect = glyph.logical_rect().translate(origin.to_vec2());
                let vowel = token.vowels.binary_search(&(byte - token.span.start)).ok();
                let x = origin.x + glyph.pos.x + glyph.advance_width * 0.5;
                if vowel.is_some()
                    && vowel == token.selected
                    && !token.word.contains('\u{301}')
                    && !matches!(glyph.chr, 'ё' | 'Ё')
                {
                    let y = origin.y + row.rect.top();
                    let color = if token.source == stress::Source::Manual {
                        manual
                    } else {
                        colors.accent
                    };
                    ui.painter().line_segment(
                        [egui::pos2(x - 1.0, y + 6.0), egui::pos2(x + 2.0, y + 2.0)],
                        Stroke::new(1.5_f32, color),
                    );
                }
                let y = origin.y + row.rect.bottom() - 3.0;
                if token.source == stress::Source::Manual && token.selected.is_none() {
                    ui.painter().line_segment(
                        [egui::pos2(rect.left(), y), egui::pos2(rect.right(), y)],
                        Stroke::new(1.0_f32, manual),
                    );
                }
                if pointer.is_some_and(|pos| rect.contains(pos)) {
                    hit = Some((
                        token.span.start,
                        if matches!(
                            token.source,
                            stress::Source::Unknown | stress::Source::Ambiguous
                        ) {
                            None
                        } else {
                            vowel
                        },
                        rect.left_bottom() + egui::vec2(-40.0, 10.0),
                    ));
                    ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                    response
                        .clone()
                        .on_hover_text("Нажмите, чтобы выбрать вариант ударения");
                }
            }
            byte += glyph.chr.len_utf8();
        }
        byte += usize::from(row.ends_with_newline);
    }
    hit
}

fn toolbar_title(
    ui: &mut egui::Ui,
    title: RichText,
    path: Option<&std::path::Path>,
    caption_height: f32,
) {
    let colors = palette(ui);
    let label = egui::Label::new(title).truncate();
    let Some(path) = path else {
        ui.add(label);
        return;
    };

    // A truncated egui Label adds its own filename tooltip. Keep selection
    // and paint the layout directly so we show just one tooltip.
    let (pos, galley, mut response) = label.selectable(true).layout_in_ui(ui);
    response.widget_info(|| {
        egui::WidgetInfo::labeled(egui::WidgetType::Label, ui.is_enabled(), galley.text())
    });
    egui::text_selection::LabelSelectionState::label_text_selection(
        ui,
        &response,
        pos,
        galley,
        colors.ink,
        Stroke::NONE,
    );
    // Anchor the tooltip below both lines without extending the filename's hit area.
    response.rect.max.y += caption_height;
    response.on_hover_ui(|ui| {
        let full_path = std::path::absolute(path).unwrap_or_else(|_| path.to_owned());
        ui.set_max_width(ui.spacing().tooltip_width);
        ui.add(egui::Label::new(full_path.to_string_lossy()).wrap());
    });
}

fn recent_files_popup(
    ctx: &egui::Context,
    id: egui::Id,
    anchor: egui::Rect,
    paths: &[PathBuf],
) -> egui::InnerResponse<Option<PathBuf>> {
    let colors = colors_for(ctx);
    egui::Area::new(id)
        .kind(egui::UiKind::Popup)
        .order(egui::Order::Foreground)
        .pivot(egui::Align2::RIGHT_TOP)
        .fixed_pos(anchor.right_bottom() + egui::vec2(0.0, 2.0))
        .show(ctx, |ui| {
            let frame = egui::Frame::popup(ui.style());
            let padding = ui.spacing().button_padding;
            let text_limit = (anchor.right()
                - ctx.screen_rect().left()
                - frame.total_margin().sum().x
                - 2.0 * padding.x)
                .clamp(1.0, 380.0);
            let layout = |text: egui::WidgetText| {
                text.into_galley(
                    ui,
                    Some(egui::TextWrapMode::Truncate),
                    text_limit,
                    egui::TextStyle::Button,
                )
            };
            let empty = paths.is_empty().then(|| layout("Список пока пуст".into()));
            let rows: Vec<_> = paths
                .iter()
                .map(|path| {
                    let name = path
                        .file_name()
                        .unwrap_or(path.as_os_str())
                        .to_string_lossy();
                    let galley = layout(name.as_ref().into());
                    (path, name, galley)
                })
                .collect();
            let width = rows
                .iter()
                .map(|(_, _, galley)| galley.size().x)
                .chain(empty.iter().map(|galley| galley.size().x))
                .fold(0.0, f32::max)
                + 2.0 * padding.x;
            let row_size =
                |galley: &egui::Galley| egui::vec2(width, galley.size().y + 2.0 * padding.y);
            frame
                .show(ui, |ui| {
                    ui.set_width(width);
                    ui.spacing_mut().item_spacing.y = 0.0;
                    if let Some(galley) = empty {
                        let (rect, _) =
                            ui.allocate_exact_size(row_size(&galley), egui::Sense::hover());
                        let pos =
                            rect.right_top() + egui::vec2(-padding.x - galley.size().x, padding.y);
                        ui.painter().galley(pos, galley, colors.muted);
                    }
                    let mut chosen = None;
                    for (index, (path, name, galley)) in rows.into_iter().enumerate() {
                        if index > 0 {
                            ui.separator();
                        }
                        let (rect, row) =
                            ui.allocate_exact_size(row_size(&galley), egui::Sense::click());
                        row.widget_info(|| {
                            egui::WidgetInfo::labeled(
                                egui::WidgetType::Button,
                                ui.is_enabled(),
                                name.as_ref(),
                            )
                        });
                        if row.hovered() || row.has_focus() {
                            ui.painter().rect_filled(
                                rect,
                                4.0,
                                ui.visuals().widgets.hovered.weak_bg_fill,
                            );
                        }
                        let pos =
                            rect.right_top() + egui::vec2(-padding.x - galley.size().x, padding.y);
                        ui.painter().galley(pos, galley, colors.ink);
                        if row
                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                            .on_hover_text(path.display().to_string())
                            .clicked()
                        {
                            chosen = Some(path.clone());
                        }
                    }
                    chosen
                })
                .inner
        })
}

fn selection_marker(ui: &egui::Ui, row: egui::Rect) {
    let rect = egui::Rect::from_min_max(
        row.left_top() + egui::vec2(1.0, 5.0),
        row.left_bottom() + egui::vec2(4.0, -5.0),
    );
    ui.painter().rect_filled(rect, 1.0, palette(ui).accent);
}

fn outline_link(ui: &mut egui::Ui, title: &str, active: bool, line: usize) -> egui::Response {
    let colors = palette(ui);
    let response = ui
        .scope(|ui| {
            let visuals = ui.visuals_mut();
            visuals.widgets.inactive.weak_bg_fill = Color32::TRANSPARENT;
            visuals.widgets.inactive.bg_stroke = Stroke::NONE;
            visuals.widgets.hovered.weak_bg_fill = colors.surface;
            visuals.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, colors.outline_hover);
            visuals.widgets.active.weak_bg_fill = colors.outline_pressed;
            visuals.selection.bg_fill = colors.outline_selected;
            visuals.selection.stroke = Stroke::NONE;
            let text = RichText::new(title).color(if active { colors.accent } else { colors.ink });
            let text = if active { text.strong() } else { text };
            ui.add_sized(
                [ui.available_width(), baseline::button_height(ui)],
                egui::Button::new(text).wrap().selected(active),
            )
        })
        .inner
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(format!("Перейти к секции «{title}» · строка {line}"));
    response.widget_info(|| {
        egui::WidgetInfo::selected(
            egui::WidgetType::Button,
            ui.is_enabled(),
            active,
            format!("{title}, строка {line}"),
        )
    });
    if active {
        selection_marker(ui, response.rect);
    }
    if response.has_focus() {
        ui.painter().rect_stroke(
            response.rect.shrink(1.0),
            4.0,
            Stroke::new(2.0_f32, colors.accent),
            egui::StrokeKind::Inside,
        );
    }
    response
}

// Preserve every character for selection and editing. The accent itself is
// painted over its vowel because egui lays combining glyphs out separately.
fn compact_written_accents(job: &mut egui::text::LayoutJob) {
    if !job.text.contains('\u{301}') {
        return;
    }
    for section in std::mem::take(&mut job.sections) {
        let mut start = section.byte_range.start;
        for (relative, _) in job.text[section.byte_range.clone()].match_indices('\u{301}') {
            let at = section.byte_range.start + relative;
            if !job.text[..at]
                .chars()
                .next_back()
                .is_some_and(stress::is_vowel)
            {
                continue;
            }
            if start < at {
                let mut before = section.clone();
                before.byte_range = start..at;
                job.sections.push(before);
            }
            start = at + '\u{301}'.len_utf8();
            let mut mark = section.clone();
            mark.byte_range = at..start;
            mark.format.font_id.size = 1.0;
            mark.format.color = Color32::TRANSPARENT;
            job.sections.push(mark);
        }
        if start < section.byte_range.end {
            let mut tail = section;
            tail.byte_range.start = start;
            job.sections.push(tail);
        }
    }
}

#[cfg(test)]
fn configure_style(ctx: &egui::Context) {
    theme::configure(ctx);
    fonts::Settings::new(ctx, Default::default());
}

// Split existing text formats so unresolved words are marked even at line endings.
// Token/section ranges stay in original UTF-8 coordinates and are traversed in order.
fn highlight_unresolved(
    job: &mut egui::text::LayoutJob,
    analysis: &stress::Analysis,
    colors: &Palette,
) {
    let unresolved: Vec<_> = analysis
        .tokens
        .iter()
        .filter(|token| {
            stress::needs_mark(&token.word)
                && matches!(
                    token.source,
                    stress::Source::Unknown | stress::Source::Ambiguous
                )
        })
        .collect();
    let mut index = 0;
    for section in std::mem::take(&mut job.sections) {
        let mut at = section.byte_range.start;
        while at < section.byte_range.end {
            while unresolved
                .get(index)
                .is_some_and(|token| token.span.end <= at)
            {
                index += 1;
            }
            let token = unresolved
                .get(index)
                .filter(|token| token.span.start < section.byte_range.end);
            let (end, marked) = match token {
                Some(token) if at < token.span.start => (token.span.start, false),
                Some(token) => (token.span.end.min(section.byte_range.end), true),
                None => (section.byte_range.end, false),
            };
            let mut fragment = section.clone();
            fragment.byte_range = at..end;
            if marked {
                fragment.format.color = colors.unresolved;
                fragment.format.background = colors.unresolved_fill;
                fragment.format.underline = Stroke::new(1.0_f32, colors.unresolved_line);
            }
            job.sections.push(fragment);
            at = end;
        }
    }
}

#[cfg(test)]
fn layout_poem(
    text: &str,
    selected: Option<&Range<usize>>,
    inline_meter: bool,
) -> egui::text::LayoutJob {
    let tab = if inline_meter {
        EditorTab::Meter
    } else {
        EditorTab::Format
    };
    layout_parsed(
        text,
        selected,
        tab,
        None,
        &core::parse_lines(text),
        &theme::DARK,
    )
}

fn layout_parsed(
    text: &str,
    selected: Option<&Range<usize>>,
    tab: EditorTab,
    hovered: Option<usize>,
    lines: &[core::LineInfo],
    colors: &Palette,
) -> egui::text::LayoutJob {
    let mut highlights = Vec::new();
    for line in lines {
        if line.section.is_some() {
            highlights.push((line.span.clone(), true));
        } else if let Some(span) = &line.last_word {
            highlights.push((span.clone(), false));
        }
    }
    let normal = TextFormat {
        font_id: FontId::proportional(21.0),
        color: colors.ink,
        line_height: Some(32.0),
        ..Default::default()
    };
    let mut job = egui::text::LayoutJob::default();
    let mut at = 0;
    for (span, header) in highlights {
        if span.start < at || span.end > text.len() {
            continue;
        }
        job.append(&text[at..span.start], 0.0, normal.clone());
        let mut format = normal.clone();
        if header {
            format.color = colors.section;
            format.font_id = FontId::proportional(17.0);
        } else {
            verse_style::ending(
                &mut format,
                tab,
                selected == Some(&span),
                hovered == Some(span.start),
                colors,
            );
        }
        job.append(&text[span.clone()], 0.0, format);
        at = span.end;
    }
    job.append(&text[at..], 0.0, normal);
    if tab == EditorTab::Meter {
        let mut i = 0;
        for part in std::mem::take(&mut job.sections) {
            let mut start = part.byte_range.start;
            while start < part.byte_range.end {
                while i + 1 < lines.len() && lines[i + 1].span.start <= start {
                    i += 1;
                }
                let end = part.byte_range.end.min(lines[i].span.end + 1);
                let mut piece = part.clone();
                piece.byte_range = start..end;
                if lines[i].syllables > 0 {
                    piece.format.line_height = Some(meter_grid::VERSE_HEIGHT);
                    piece.format.underline = Stroke::NONE;
                }
                job.sections.push(piece);
                start = end;
            }
        }
    }
    job
}

fn format_count(value: usize) -> String {
    let digits = value.to_string();
    let mut out = String::new();
    for (index, ch) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index).is_multiple_of(3) {
            out.push(' ');
        }
        out.push(ch);
    }
    out
}

#[cfg(test)]
mod navigation_tests {
    use super::*;

    #[test]
    fn only_a_successful_file_save_advances_the_timestamp() {
        let ctx = egui::Context::default();
        let mut app = PoetApp::new(&ctx, None);
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("Стихи.txt");
        let previous = SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000);
        std::fs::File::create(&path)
            .unwrap()
            .set_modified(previous)
            .unwrap();
        app.finish_open(path.clone(), String::new(), None);
        assert_eq!(app.saved_at, Some(previous));
        app.text.push_str("Новая строка");
        app.after_document_change("Правка");
        storage::save_recovery(&app.recovery_session()).unwrap();
        assert!(!app.save_to(path.join("недоступно.txt")));
        assert_eq!(app.saved_at, Some(previous));

        assert!(app.save(false));
        assert!(app.saved_at.unwrap() > previous);
        app.restore_recovered_document(app.snapshot(), Some(path.clone()));
        let modified = path.metadata().unwrap().modified().unwrap();
        assert_eq!(app.saved_at, Some(modified));
        app.replace_document(String::new(), None);
        assert_eq!(app.saved_at, None);
    }

    #[test]
    fn toolbar_shows_save_time_below_the_filename_and_only_the_path_on_hover() {
        let ctx = egui::Context::default();
        let mut app = PoetApp::new(&ctx, None);
        let dir = tempfile::tempdir().unwrap();
        app.document_title = Some("Название песни".into());
        let mut time = 0.0;
        for (name, truncated) in [
            ("Первая версия.txt", false),
            ("Очень длинное имя новой версии песни с куплетами, припевом и последними правками.md", true),
        ] {
            let path = dir.path().join(name);
            assert!(app.save_to(path.clone()));
            let date = save_date(app.saved_at.unwrap()).unwrap();
            let saved = format!("Последнее сохранение — {date}");
            let mut frame = |events| {
                time += 0.6;
                ctx.run(
                    egui::RawInput {
                        screen_rect: Some(egui::Rect::from_min_size(
                            egui::Pos2::ZERO,
                            egui::vec2(980.0, 760.0),
                        )),
                        time: Some(time),
                        events,
                        ..Default::default()
                    },
                    |ctx| app.toolbar(ctx),
                )
            };
            let output = frame(vec![egui::Event::PointerGone]);
            let titles: Vec<_> = output
                .shapes
                .iter()
                .filter_map(|shape| match &shape.shape {
                    egui::Shape::Text(t) if t.galley.text() == name => Some(t),
                    _ => None,
                })
                .collect();
            assert_eq!(titles.len(), 1);
            let title = titles[0];
            assert_eq!(title.galley.job.sections[0].format.color, theme::DARK.ink);
            assert_eq!(title.galley.elided, truncated);
            let caption = output
                .shapes
                .iter()
                .find_map(|shape| match &shape.shape {
                    egui::Shape::Text(t) if t.galley.text() == saved => Some(t),
                    _ => None,
                })
                .expect("save time visible without hovering");
            assert!((caption.pos.x - title.pos.x).abs() < 0.5);
            assert!(caption.pos.y >= title.pos.y + title.galley.size().y - 0.5);
            assert!(caption.pos.y + caption.galley.size().y <= 65.0);
            assert!(!caption.galley.elided);
            let pos = title.pos + title.galley.size() * 0.5;
            frame(vec![egui::Event::PointerMoved(pos)]);
            frame(vec![]); // tooltip delay and initial sizing
            let hovered = frame(vec![]);
            let full_path = path.to_string_lossy();
            let labels: Vec<_> = hovered
                .shapes
                .iter()
                .filter_map(|shape| match &shape.shape {
                    egui::Shape::Text(t) => Some((t.galley.text(), t.pos.y)),
                    _ => None,
                })
                .collect();
            assert!(labels.iter().any(|&(text, y)| {
                text == full_path && y >= caption.pos.y + caption.galley.size().y
            }));
            for label in [name, saved.as_str(), full_path.as_ref()] {
                assert_eq!(labels.iter().filter(|(text, _)| *text == label).count(), 1);
            }
        }
    }

    #[test]
    fn shifted_document_shortcuts_never_trigger_the_plain_command() {
        use egui::{Key, Modifiers};
        for (key, shift, expected) in [
            (
                Key::Z,
                true,
                DocumentShortcuts {
                    redo: true,
                    ..Default::default()
                },
            ),
            (
                Key::Z,
                false,
                DocumentShortcuts {
                    undo: true,
                    ..Default::default()
                },
            ),
            (
                Key::Y,
                false,
                DocumentShortcuts {
                    redo: true,
                    ..Default::default()
                },
            ),
            (
                Key::S,
                true,
                DocumentShortcuts {
                    save_as: true,
                    ..Default::default()
                },
            ),
            (
                Key::S,
                false,
                DocumentShortcuts {
                    save: true,
                    ..Default::default()
                },
            ),
        ] {
            let mut input = egui::InputState::default();
            input.events.push(egui::Event::Key {
                key,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Modifiers {
                    shift,
                    ..Modifiers::COMMAND
                },
            });
            assert_eq!(document_shortcuts(&mut input, false), expected);
        }
    }

    #[test]
    fn auxiliary_inputs_keep_undo_redo_while_buttons_do_not() {
        let ctx = egui::Context::default();
        let app = PoetApp::new(&ctx, None);
        for name in ["dictionary_path", "rhyme_anchor", "some_button"] {
            ctx.memory_mut(|m| m.request_focus(name.into()));
            for key in [egui::Key::Z, egui::Key::Y] {
                let mut input = egui::InputState::default();
                input.events.push(egui::Event::Key {
                    key,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: egui::Modifiers::COMMAND,
                });
                let commands = document_shortcuts(&mut input, app.auxiliary_focused(&ctx));
                assert_eq!(commands.undo || commands.redo, name == "some_button");
                assert_eq!(input.events.is_empty(), name == "some_button");
            }
        }
    }

    #[test]
    fn rhyme_search_uses_the_saved_stress_of_the_anchor_occurrence() {
        let text = "Я пил из кружки.\nМастер ведёт кружки.\nИ две старушки.";
        let marks = [stress::Mark {
            start: text.find("кружки").unwrap(),
            word: "кружки".into(),
            vowel: Some(0),
        }];
        let lexicon = Lexicon::from_entries(
            [("кружки", 0), ("кружки", 1), ("ватрушки", 1), ("береги", 2)]
                .into_iter()
                .map(|(word, stress)| crate::lexicon::Entry {
                    word: word.into(),
                    stress,
                    part_of_speech: "",
                })
                .collect(),
            "fixture".into(),
        );
        let vowel = saved_anchor_stress(text, Some(0), "кружки", &marks).unwrap();
        let anchor = core::with_stress("кружки", vowel);
        let candidates = core::search_rhymes(&lexicon, &anchor, &core::SearchFilter::default(), 10);
        assert_eq!(candidates.len(), 1);
        assert_eq!(candidates[0].word, "ватрушки");

        assert_eq!(saved_anchor_stress(text, Some(1), "кружки", &marks), None);
        assert_eq!(saved_anchor_stress(text, None, "кружки", &marks), None);
        assert_eq!(saved_anchor_stress(text, Some(0), "кружки́", &marks), None);
    }

    #[test]
    fn manual_stress_uses_a_single_click_on_a_vowel() {
        for (character, expected) in [(1, Some(0)), (3, Some(1)), (5, Some(2)), (2, None)] {
            let ctx = egui::Context::default();
            configure_style(&ctx);
            let mut time = 0.0;
            let mut run = |events: Vec<egui::Event>| {
                time += 0.016;
                let mut target = egui::Pos2::ZERO;
                let mut choice = None;
                let output = ctx.run(
                    egui::RawInput {
                        time: Some(time),
                        events,
                        screen_rect: Some(egui::Rect::from_min_size(
                            egui::Pos2::ZERO,
                            egui::vec2(500.0, 300.0),
                        )),
                        ..Default::default()
                    },
                    |ctx| {
                        egui::CentralPanel::default().show(ctx, |ui| {
                            // Force the word onto a new row after the hint.
                            let (response, selected) = ui
                                .scope(|ui| {
                                    ui.set_width(195.0);
                                    let top = ui.cursor().top();
                                    let result = manual_stress_row(ui, "выходит", None);
                                    assert!(
                                        result.0.rect.top() >= top + ui.spacing().interact_size.y
                                    );
                                    result
                                })
                                .inner;
                            choice = selected;
                            let galley = ui.fonts(|fonts| {
                                fonts.layout_no_wrap(
                                    "выходит".into(),
                                    FontId::proportional(20.0),
                                    theme::DARK.ink,
                                )
                            });
                            target = galley.rows[0].glyphs[character].logical_rect().center()
                                + response.rect.min.to_vec2();
                        });
                    },
                );
                (target, choice, output.platform_output.cursor_icon)
            };
            run(vec![]);
            let (target, _, _) = run(vec![]);
            let (_, choice, cursor) = run(vec![egui::Event::PointerMoved(target)]);
            assert!(choice.is_none());
            assert_eq!(cursor == egui::CursorIcon::PointingHand, expected.is_some());
            for pressed in [true, false] {
                let (_, choice, _) = run(vec![egui::Event::PointerButton {
                    pos: target,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: egui::Modifiers::NONE,
                }]);
                assert_eq!(choice, if pressed { None } else { expected });
            }
        }
    }

    #[test]
    fn unresolved_highlights_preserve_unicode_and_cover_line_endings() {
        let text = "[Куплет]\nЗамок и Фыжобряк\nЁлочка дом\n";
        let analysis = stress::analyze(text, &[], None);
        let mut job = layout_poem(text, None, false);
        highlight_unresolved(&mut job, &analysis, &theme::DARK);
        assert_eq!(job.text, text);
        let rebuilt: String = job
            .sections
            .iter()
            .map(|section| &text[section.byte_range.clone()])
            .collect();
        assert_eq!(rebuilt, text);
        for word in ["Замок", "Фыжобряк"] {
            let start = text.find(word).unwrap();
            assert!(job
                .sections
                .iter()
                .any(|section| section.byte_range.contains(&start)
                    && section.format.background == Color32::from_rgb(61, 38, 43)));
        }
        for word in ["Ёлочка", "дом", "и"] {
            let start = text.find(word).unwrap();
            assert!(!job
                .sections
                .iter()
                .any(|section| section.byte_range.contains(&start)
                    && section.format.background == Color32::from_rgb(61, 38, 43)));
        }
    }

    #[test]
    fn stress_hit_test_matches_wrapped_cyrillic_vowel_coordinates() {
        let ctx = egui::Context::default();
        let original = "[Куплет]\n— Эта длинная строка переносится: за́мок и «замок».";
        let mut text = original.to_owned();
        let analysis = stress::analyze(&text, &[], None);
        let start = text.rfind("замок").unwrap();
        let vowel_byte = start + "зам".len();
        let character = core::byte_to_char(&text, vowel_byte);
        let mut run = |events: Vec<egui::Event>| {
            let mut hit = None;
            let mut clicked = false;
            let mut target = egui::Pos2::ZERO;
            let output = ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(230.0, 400.0),
                    )),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        let mut layouter = |ui: &egui::Ui, text: &str, width: f32| {
                            let mut job = layout_poem(text, None, false);
                            job.wrap.max_width = width;
                            compact_written_accents(&mut job);
                            hanging::layout(ui, job)
                        };
                        let output = multiline_input(ui, &mut text)
                            .id(egui::Id::new("stress_test"))
                            .desired_width(190.0)
                            .layouter(&mut layouter)
                            .show(ui);
                        let cursor = output
                            .galley
                            .pos_from_ccursor(egui::text::CCursor::new(character))
                            .translate(output.galley_pos.to_vec2());
                        target = cursor.center() + egui::vec2(3.0, 0.0);
                        hit = paint_stresses(
                            ui,
                            &output.galley,
                            output.galley_pos,
                            &output.response,
                            &analysis,
                        );
                        clicked = output.response.clicked();
                    });
                },
            );
            (target, hit, clicked, output.platform_output.cursor_icon)
        };
        let (target, _, _, _) = run(vec![]);
        let (_, hit, _, cursor) = run(vec![egui::Event::PointerMoved(target)]);
        assert_eq!(hit.map(|hit| (hit.0, hit.1)), Some((start, None)));
        assert_eq!(cursor, egui::CursorIcon::PointingHand);
        for pressed in [true, false] {
            let (_, hit, clicked, _) = run(vec![egui::Event::PointerButton {
                pos: target,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            }]);
            if !pressed {
                assert!(clicked);
                assert_eq!(hit.unwrap().1, None);
            }
        }
        drop(run);
        assert_eq!(text, original);
    }

    #[test]
    fn recent_files_popup_stays_compact_and_selects_across_the_row() {
        let ctx = egui::Context::default();
        configure_style(&ctx);
        let paths: Vec<_> = [
            "Первый.txt",
            "Второй.txt",
            "Третий.txt",
            "Четвёртый.txt",
            "Очень длинное название файла с несколькими словами и описанием черновика.txt",
        ]
        .into_iter()
        .map(PathBuf::from)
        .collect();
        let id = egui::Id::new("recent_files_test");
        let anchor = egui::Rect::from_min_size(egui::pos2(660.0, 20.0), egui::vec2(30.0, 32.0));
        for height in [760.0, 1368.0] {
            let run = |events, files: &[PathBuf]| {
                let mut bounds = egui::Rect::NOTHING;
                let mut chosen = None;
                let output = ctx.run(
                    egui::RawInput {
                        screen_rect: Some(egui::Rect::from_min_size(
                            egui::Pos2::ZERO,
                            egui::vec2(1000.0, height),
                        )),
                        events,
                        ..Default::default()
                    },
                    |ctx| {
                        let popup = recent_files_popup(ctx, id, anchor, files);
                        bounds = popup.response.rect;
                        chosen = popup.inner;
                    },
                );
                (bounds, chosen, output)
            };
            run(vec![], &paths);
            let (bounds, _, output) = run(vec![], &paths);
            assert!((160.0..230.0).contains(&bounds.height()), "{bounds:?}");
            assert!((bounds.right() - anchor.right()).abs() <= 1.0, "{bounds:?}");
            let rows: Vec<_> = output
                .shapes
                .iter()
                .filter_map(|shape| {
                    if let egui::Shape::Text(text) = &shape.shape {
                        Some((
                            text.pos.x + text.galley.size().x,
                            text.pos.y + text.galley.size().y * 0.5,
                            text.galley.size().y,
                        ))
                    } else {
                        None
                    }
                })
                .collect();
            assert_eq!(rows.len(), paths.len());
            assert!(rows
                .windows(2)
                .all(|pair| (pair[1].0 - pair[0].0).abs() <= 1.0));
            let pos = egui::pos2(bounds.left() + 12.0, rows[0].1);
            let (_, _, hovered) = run(vec![egui::Event::PointerMoved(pos)], &paths);
            assert!(hovered.shapes.iter().any(|shape| {
                matches!(&shape.shape, egui::Shape::Rect(row)
                    if row.rect.contains(pos) && row.rect.width() >= bounds.width() - 20.0
                        && (row.rect.height() - rows[0].2 - 14.0).abs() < 0.5
                        && (row.rect.right() - rows[0].0 - 12.0).abs() < 0.5)
            }));
            for pressed in [true, false] {
                let (_, chosen, _) = run(
                    vec![
                        egui::Event::PointerMoved(pos),
                        egui::Event::PointerButton {
                            pos,
                            button: egui::PointerButton::Primary,
                            pressed,
                            modifiers: egui::Modifiers::NONE,
                        },
                    ],
                    &paths,
                );
                if !pressed {
                    assert_eq!(chosen.as_ref(), Some(&paths[0]));
                }
            }
            run(vec![], &paths[..1]);
            let (short, _, _) = run(vec![], &paths[..1]);
            assert!(short.width() + 100.0 < bounds.width(), "{short:?}");
            assert!((short.right() - anchor.right()).abs() <= 1.0);
        }
    }

    #[test]
    fn outline_links_have_pointer_and_native_keyboard_activation() {
        let ctx = egui::Context::default();
        let mut bounds = egui::Rect::NOTHING;
        let mut id = egui::Id::NULL;
        let mut run = |events: Vec<egui::Event>, focus: bool| {
            let mut clicked = false;
            let output = ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(175.0, 240.0),
                    )),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        let response =
                            outline_link(ui, "Бридж — торжественно, почти патриотически, с инструментальным вступлением и долгой паузой", false, 17);
                        bounds = response.rect;
                        id = response.id;
                        if focus {
                            response.request_focus();
                        }
                        clicked = response.clicked();
                    });
                },
            );
            (output, clicked, bounds, id)
        };
        let (_, _, rect, _) = run(vec![], false);
        assert!(
            rect.height() > 36.0,
            "long section names must wrap without clipping: {rect:?}"
        );
        let (output, clicked, _, id) = run(vec![egui::Event::PointerMoved(rect.center())], true);
        assert!(!clicked);
        assert_eq!(
            output.platform_output.cursor_icon,
            egui::CursorIcon::PointingHand
        );
        assert!(ctx.memory(|memory| memory.has_focus(id)));
        for key in [egui::Key::Enter, egui::Key::Space] {
            let (_, clicked, _, _) = run(
                vec![egui::Event::Key {
                    key,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: egui::Modifiers::NONE,
                }],
                false,
            );
            assert!(clicked, "section must activate from {key:?}");
            run(
                vec![egui::Event::Key {
                    key,
                    physical_key: None,
                    pressed: false,
                    repeat: false,
                    modifiers: egui::Modifiers::NONE,
                }],
                false,
            );
        }
    }
}
