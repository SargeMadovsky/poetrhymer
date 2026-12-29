//! File transitions. No document can be edited beneath a pending decision.
use super::*;

pub(super) struct Opening {
    pub path: PathBuf,
    pub text: String,
    cover: Option<(storage::CoverFile, bool)>,
    pub reply: mpsc::Receiver<history::Metadata>,
}

fn compare(ui: &mut egui::Ui, versions: [(&str, &str); 2]) {
    ui.set_width((ui.ctx().screen_rect().width() - 120.).clamp(360., 820.));
    ui.columns(2, |cols| {
        for (i, (name, text)) in versions.into_iter().enumerate() {
            cols[i].strong(name);
            egui::ScrollArea::vertical()
                .id_salt(("compare", i))
                .max_height(300.)
                .show(&mut cols[i], |ui| {
                    ui.label(text);
                });
        }
    });
}

impl PoetApp {
    pub(super) fn flush_typing(&mut self) {
        if self.typing_due.take().is_some() {
            self.record_revision("Набор / вставка");
        }
    }

    pub(super) fn finish_open(
        &mut self,
        path: PathBuf,
        text: String,
        state: Option<DocumentState>,
    ) {
        self.recent_files.retain(|p| p != &path);
        self.recent_files.insert(0, path.clone());
        self.recent_files.truncate(5);
        self.park_tab();
        self.replace_document(text, Some(path));
        if let Some(state) = state {
            self.restore_snapshot(state);
            self.saved_title = self.document_title.clone();
        }
        self.record_revision("Открытие файла");
    }

    pub(super) fn load_sibling_cover(&mut self) {
        // Never replace an in-progress draft, even if a project appeared
        // on disk after the user started writing.
        if self.right_chosen || !self.secondary_text.is_empty() {
            return;
        }
        let Some(txt) = self.file_path.as_deref().filter(|p| {
            p.extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("txt"))
        }) else {
            return;
        };
        let path = txt.with_extension("cover");
        if self.activate_path(&path) {
            return;
        }
        match path.try_exists() {
            Ok(false) => return,
            Err(error) => {
                self.set_status(format!("Не удалось проверить файл кавера: {error}"), true);
                return;
            }
            Ok(true) => {}
        }
        match storage::read_text(&path) {
            Ok(raw) => self.open_cover(path, raw, true),
            Err(error) => self.set_status(error, true),
        }
    }

    fn open_cover(&mut self, path: PathBuf, raw: String, from_txt: bool) {
        // Decode before switching documents so a broken sibling leaves
        // the TXT and its undo history intact.
        // On switching from TXT, compare against the version originally
        // opened, never a newer disk version that could mask an external edit.
        let opened_txt = if from_txt {
            self.saved_text.as_deref()
        } else {
            None
        };
        let file = match storage::CoverFile::load(&path, &raw, opened_txt) {
            Ok(file) => file,
            Err(error) => {
                self.set_status(error, true);
                return;
            }
        };
        self.read_annotations(path, raw, Some((file, from_txt)));
    }

    fn finish_cover(
        &mut self,
        path: PathBuf,
        raw: String,
        file: storage::CoverFile,
        from_txt: bool,
        snapshot: Option<DocumentState>,
    ) {
        if from_txt {
            self.flush_typing();
        }
        let original = from_txt.then(|| history::Annotations {
            stress_marks: std::mem::take(&mut self.stress_marks),
            meter_overrides: std::mem::take(&mut self.meter_overrides),
        });
        let (left, title) = if from_txt {
            self.reset_tab_view();
            (
                std::mem::take(&mut self.text),
                self.document_title.clone().or_else(|| file.title.clone()),
            )
        } else {
            self.recent_files.retain(|p| p != &path);
            self.recent_files.insert(0, path.clone());
            self.recent_files.truncate(5);
            self.park_tab();
            (file.left.clone(), file.title.clone())
        };
        let different = left != file.left;
        let (main, secondary) = if file.primary_left {
            (left, file.right.clone())
        } else {
            (file.right.clone(), left)
        };
        let primary_left = file.primary_left;
        self.replace_document(main, Some(path));
        self.secondary_text = secondary;
        self.right_chosen = !primary_left;
        if let Some(state) = snapshot {
            if state.text == self.text {
                self.stress_marks = state.stress_marks;
                self.meter_overrides = state.meter_overrides;
                self.rhyme_links = state.rhyme_links;
                if state.secondary_guard == Some(history::text_id(&self.secondary_text)) {
                    self.secondary = state.secondary;
                }
            }
        }
        if let Some(notes) = original {
            if primary_left {
                self.stress_marks = notes.stress_marks;
                self.meter_overrides = notes.meter_overrides;
            } else if different || notes != history::Annotations::default() {
                self.secondary = notes;
            }
        }
        self.secondary.validate(&self.secondary_text);
        self.document_title = title;
        self.saved_title.clone_from(&self.document_title);
        self.saved_text = Some(raw);
        self.saved_cover = Some(file);
        self.editor_tab = EditorTab::Cover;
        self.schedule_stress();
        self.record_revision("Открытие кавера");
        self.set_status(
            if different {
                "Кавер загружен. В оригинале сохранены ваши правки из открытого TXT."
            } else if from_txt {
                "Загружен одноимённый кавер."
            } else {
                "Кавер открыт"
            },
            false,
        );
    }

    pub(super) fn begin_open(&mut self, path: PathBuf, text: String) {
        if storage::is_cover(&path) {
            self.open_cover(path, text, false);
        } else {
            self.read_annotations(path, text, None);
        }
    }

    fn read_annotations(
        &mut self,
        path: PathBuf,
        text: String,
        cover: Option<(storage::CoverFile, bool)>,
    ) {
        if let Some(h) = &self.history {
            let primary = cover.as_ref().map_or(&text, |(file, _)| {
                if file.primary_left {
                    &file.left
                } else {
                    &file.right
                }
            });
            match h.request_metadata(path.clone(), primary.clone()) {
                Ok(reply) => {
                    self.opening = Some(Opening {
                        path,
                        text,
                        cover,
                        reply,
                    })
                }
                Err(e) => self.set_status(format!("Ошибка чтения разметки: {e}"), true),
            }
        } else {
            if let Some((file, from_txt)) = cover {
                self.finish_cover(path, text, file, from_txt, None);
            } else {
                self.finish_open(path, text, None);
            }
            self.set_status(
                "История недоступна. Файл открыт без локальной разметки.",
                true,
            );
        }
    }

    fn complete_open(&mut self, opening: Opening, state: Option<DocumentState>) {
        if let Some((file, from_txt)) = opening.cover {
            self.finish_cover(opening.path, opening.text, file, from_txt, state);
        } else {
            self.finish_open(opening.path, opening.text, state);
        }
    }

    #[cfg(any(test, feature = "smoke"))]
    pub(super) fn wait_for_metadata(&mut self) -> Result<(), String> {
        if let Some(pending) = self.opening.take() {
            let snapshot = pending
                .reply
                .recv_timeout(Duration::from_secs(10))
                .map_err(|e| e.to_string())??;
            self.complete_open(pending, snapshot);
        }
        Ok(())
    }

    fn choose_recovery(&mut self, history: bool) {
        match storage::archive_session(&self.recovery_session()) {
            Ok(path) => {
                let (summary, snapshot) = self.recovery_choice.take().unwrap();
                if history {
                    self.document_id = summary.document;
                    self.restore_recovered_document(snapshot, summary.path);
                }
                self.record_revision("Выбор версии при восстановлении");
                self.autosave_due = Some(Instant::now());
                self.set_status(format!("Копия автосохранения: {}", path.display()), false);
            }
            Err(e) => self.set_status(e, true),
        }
    }

    pub(super) fn finish_close(&mut self, ctx: &egui::Context) {
        self.flush_typing();
        if !self.smoke_test {
            if let Err(e) = storage::save_recovery(&self.recovery_session()) {
                self.exit_error = Some(e);
                return;
            }
        }
        if let Some(history) = &self.history {
            match history.checkpoint() {
                Ok(reply) => self.closing = Some(reply),
                Err(e) => self.exit_error = Some(e),
            }
            ctx.request_repaint();
            return;
        }
        self.allow_close = true;
        ctx.request_repaint();
        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
    }

    pub(super) fn blocked(&self) -> bool {
        self.closing.is_some()
            || self.pending_action.is_some()
            || self.opening.is_some()
            || self.save_conflict.is_some()
            || self.recovery_choice.is_some()
            || self.exit_error.is_some()
    }

    pub(super) fn decision_frame(&mut self, ctx: &egui::Context) {
        let colors = colors_for(ctx);
        egui::CentralPanel::default().show(ctx, |ui| {
            ui.add(egui::Label::new(&self.text).truncate());
        });
        if let Some(reply) = self.closing.take() {
            match reply.try_recv() {
                Ok(Ok(())) => {
                    self.allow_close = true;
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
                Ok(Err(e)) => {
                    self.exit_error = Some(format!(
                        "Последняя сессия сохранена. Часть ревизий может быть потеряна. {e}"
                    ))
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.exit_error =
                        Some("Поток истории завершился до подтверждения записи".into())
                }
                Err(mpsc::TryRecvError::Empty) => {
                    egui::Modal::new("closing".into()).show(ctx, |ui| {
                        ui.spinner();
                        ui.label("Завершаем запись истории…");
                        if !ui.button("Вернуться к тексту").clicked() {
                            self.closing = Some(reply);
                        }
                    });
                    ctx.request_repaint_after(Duration::from_millis(100));
                }
            }
            if self.closing.is_none() {
                ctx.request_repaint();
            }
        } else if let Some(opening) = self.opening.take() {
            match opening.reply.try_recv() {
                Ok(Err(e)) => self.set_status(
                    format!("Не удалось прочитать разметку. Файл не открыт. {e}"),
                    true,
                ),
                Ok(Ok(snapshot)) => self.complete_open(opening, snapshot),
                Err(mpsc::TryRecvError::Disconnected) => self.set_status(
                    "Не удалось прочитать разметку. Исходный документ остаётся открытым.",
                    true,
                ),
                Err(mpsc::TryRecvError::Empty) => {
                    egui::Modal::new("metadata".into()).show(ctx, |ui| {
                        ui.spinner();
                        ui.label("Ищем разметку в истории…");
                        if !ui.button("Отмена").clicked()
                            && !ui.input(|i| i.key_pressed(egui::Key::Escape))
                        {
                            self.opening = Some(opening);
                        }
                    });
                    ctx.request_repaint_after(Duration::from_millis(100));
                }
            }
        } else if let Some((summary, snapshot)) = &self.recovery_choice {
            let mut choice = None;
            egui::Modal::new("recovery".into()).show(ctx, |ui| {
                ui.heading("Найдены две разные версии");
                ui.label("Выберите текст для работы. Обе версии сохранятся.");
                compare(
                    ui,
                    [("Автосохранение", &self.text), ("История", &snapshot.text)],
                );
                ui.label(format!(
                    "Автосохранение — {} · ударений {} · настроек размера {} · опор {}",
                    self.document_title.as_deref().unwrap_or("Без названия"),
                    self.stress_marks.len(),
                    self.meter_overrides.len(),
                    self.rhyme_links.len()
                ));
                ui.label(format!(
                    "История — {} · ударений {} · настроек размера {} · опор {}",
                    snapshot.title.as_deref().unwrap_or("Без названия"),
                    snapshot.stress_marks.len(),
                    snapshot.meter_overrides.len(),
                    snapshot.rhyme_links.len()
                ));
                if self.file_path != summary.path {
                    for path in [&self.file_path, &summary.path] {
                        ui.label(
                            path.as_ref().map_or_else(
                                || "Без файла".to_owned(),
                                |p| p.display().to_string(),
                            ),
                        );
                    }
                }
                ui.label(format!(
                    "В истории — {} · {}",
                    summary.title,
                    revision_date(summary.time)
                ));
                if self.status_is_error {
                    ui.colored_label(colors.error, &self.status);
                }
                ui.horizontal(|ui| {
                    if ui.button("Открыть автосохранение").clicked() {
                        choice = Some(false);
                    }
                    if ui.button("Открыть из истории").clicked() {
                        choice = Some(true);
                    }
                });
            });
            if let Some(history) = choice {
                self.choose_recovery(history);
            }
        } else if let Some((path, expected)) = self.save_conflict.take() {
            let mut choice = 0;
            egui::Modal::new("external_change".into()).show(ctx, |ui| {
                ui.heading("Подтвердите версию файла");
                ui.label(path.display().to_string());
                let disk = storage::CoverFile::baseline(Some(&path), expected.as_deref(), None)
                    .map(|file| file.comparison());
                let current = storage::is_cover(&path).then(|| self.cover_file().comparison());
                compare(
                    ui,
                    [
                        ("В редакторе", current.as_deref().unwrap_or(&self.text)),
                        (
                            "На диске",
                            disk.as_deref()
                                .or(expected.as_deref())
                                .unwrap_or("Файл удалён"),
                        ),
                    ],
                );
                ui.horizontal(|ui| {
                    if ui.button("Сохранить копию…").clicked() {
                        choice = 1;
                    }
                    if ui
                        .button(if expected.is_some() {
                            "Перезаписать"
                        } else {
                            "Создать заново"
                        })
                        .clicked()
                    {
                        choice = 2;
                    }
                    if ui.button("Отмена").clicked()
                        || ui.input(|i| i.key_pressed(egui::Key::Escape))
                    {
                        choice = 3;
                    }
                });
            });
            let saved = match choice {
                1 => self.save(true),
                2 => self.save_checked(path, expected.as_deref()),
                3 => {
                    self.pending_action = None;
                    false
                }
                _ => {
                    self.save_conflict = Some((path, expected));
                    false
                }
            };
            if saved {
                if let Some(action) = self.pending_action.take() {
                    self.execute_action(action, ctx);
                }
            }
        } else if let Some(error) = self.exit_error.take() {
            egui::Modal::new("save_error".into()).show(ctx, |ui| {
                ui.heading("Ошибка при завершении записи");
                ui.label(&error);
                ui.horizontal(|ui| {
                    if ui.button("Повторить").clicked() {
                        self.finish_close(ctx);
                    } else if ui.button("Вернуться к тексту").clicked() {
                    } else if ui.button("Закрыть несмотря на ошибку").clicked()
                    {
                        self.allow_close = true;
                        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                    } else {
                        self.exit_error = Some(error);
                    }
                });
            });
        } else {
            self.pending_window(ctx);
        }
        if !self.blocked() {
            ctx.request_repaint();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn document_session_preserves_order_active_tab_and_each_draft() {
        let ctx = egui::Context::default();
        let mut app = PoetApp::new(&ctx, None);
        app.replace_document(String::new(), None);
        app.text = "Черновик".into();
        app.secondary_text = "Оригинал".into();
        app.editor_tab = EditorTab::Cover;
        app.after_document_change("Правка");
        let id = app.document_id.clone();
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("стих.txt");
        fs::write(&file, "На диске").unwrap();
        app.finish_open(file.clone(), "На диске".into(), None);
        assert!(app.secondary_text.is_empty());
        app.text = "Изменено".into();
        app.after_document_change("Правка");
        app.request_action(PendingAction::New, &ctx);
        assert!(!app.save_to(file.clone()));
        assert_eq!(fs::read_to_string(&file).unwrap(), "На диске");
        app.request_action(PendingAction::Open(file.clone()), &ctx);
        assert_eq!(app.tabs.active_count(), 3);
        assert_eq!(app.tabs.active, 1);
        assert_eq!(app.text, "Изменено");
        app.finish_close(&ctx);
        app.closing.take().unwrap().recv().unwrap().unwrap();
        drop(app);
        let mut app = PoetApp::new(&ctx, None);
        assert!(!app.blocked());
        assert_eq!(app.tabs.active, 1);
        assert_eq!(app.text, "Изменено");
        assert!(app.is_dirty() && app.confirm_recovered);
        app.activate_tab(0);
        assert_eq!(app.document_id, id);
        assert_eq!(app.text, "Черновик");
        assert_eq!(app.secondary_text, "Оригинал");
        assert!(app.editor_tab == EditorTab::Cover && app.is_dirty());
        app.activate_tab(2);
        assert!(app.text.is_empty() && !app.is_dirty());
        app.request_action(PendingAction::CloseTab, &ctx);
        assert_eq!(app.text, "Изменено");
        app.request_action(PendingAction::CloseTab, &ctx);
        let mut input = egui::RawInput::default();
        input.events.push(egui::Event::Key {
            key: egui::Key::Escape,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        });
        let _ = ctx.run(input, |ctx| app.decision_frame(ctx));
        assert!(!app.blocked());
        assert_eq!(app.tabs.active_count(), 2);
        assert_eq!(app.text, "Изменено");
        assert_eq!(fs::read_to_string(file).unwrap(), "На диске");
    }

    #[test]
    fn interrupted_history_and_recovery_keep_both_versions_and_require_a_choice() {
        let ctx = egui::Context::default();
        let root = storage::data_directory();
        let mut app = PoetApp::new(&ctx, None);
        app.replace_document("старая версия".into(), None);
        app.history
            .as_ref()
            .unwrap()
            .checkpoint()
            .unwrap()
            .recv()
            .unwrap()
            .unwrap();
        let history = root.join("history");
        let offline = root.join("offline");
        fs::rename(&history, &offline).unwrap();
        fs::write(&history, b"offline").unwrap();
        app.text = "новая версия".into();
        app.after_document_change("Правка");
        app.finish_close(&ctx);
        assert!(app.closing.take().unwrap().recv().unwrap().is_err());
        assert!(!app.allow_close);
        assert_eq!(storage::load_recovery().unwrap().text, "новая версия");
        drop(app);
        fs::remove_file(&history).unwrap();
        fs::rename(&offline, &history).unwrap();
        let mut app = PoetApp::new(&ctx, None);
        assert!(app.blocked());
        assert_eq!(app.text, "новая версия");
        assert_eq!(
            app.recovery_choice.as_ref().unwrap().1.text,
            "старая версия"
        );
        app.choose_recovery(true);
        assert_eq!(app.text, "старая версия");
        let archive = fs::read_dir(root.join("conflicts"))
            .unwrap()
            .next()
            .unwrap()
            .unwrap()
            .path();
        let backup: storage::Session = serde_json::from_slice(&fs::read(archive).unwrap()).unwrap();
        assert_eq!(backup.text, "новая версия");
        drop(app);
        let mut app = PoetApp::new(&ctx, None);
        app.choose_recovery(false);
        assert_eq!(app.text, "новая версия");
        assert!(!app.blocked());
        app.finish_close(&ctx);
        app.closing.take().unwrap().recv().unwrap().unwrap();
        drop(app);
        assert!(!PoetApp::new(&ctx, None).blocked());
    }

    #[test]
    fn offline_edits_rotate_backups_without_overwriting_another_document() {
        let mut app = PoetApp::new(&egui::Context::default(), None);
        app.history = None;
        app.replace_document("первая".into(), None);
        for edit in ["вторая", "третья"] {
            app.text = edit.into();
            app.after_document_change("Правка");
        }
        let first = app.fallback_revision.clone().unwrap();
        app.replace_document("новый документ".into(), None);
        assert_ne!(app.fallback_revision.as_ref(), Some(&first));
        let read = |p: PathBuf| {
            serde_json::from_slice::<storage::Session>(&fs::read(p).unwrap())
                .unwrap()
                .text
        };
        assert_eq!(read(first.with_extension("json.bak")), "вторая");
        assert_eq!(read(first), "третья");
    }

    #[test]
    #[ignore = "local typing and cancellation workload"]
    fn rapid_edits_share_lines_and_flush_one_revision() {
        let mut app = PoetApp::new(&egui::Context::default(), None);
        app.replace_document("Я помню чудное мгновенье\n".repeat(1000), None);
        let start = Instant::now();
        for _ in 0..100 {
            let at = app.text.len();
            app.text.push('а');
            app.last_typing = Some(Instant::now());
            app.after_document_edit(
                "Набор / вставка",
                None,
                Some(edits::Edit {
                    old: at..at,
                    end: app.text.len(),
                }),
            );
        }
        println!(
            "100 rapid edits + invalidation on 1,000 lines: {:?}",
            start.elapsed()
        );
        assert_eq!(app.parsed.len(), 1001);
        let start = Instant::now();
        for _ in 0..100 {
            assert!(
                stress::analyze_until(&app.text, &app.parsed, &[], None, &|| true)
                    .tokens
                    .is_empty()
            );
            assert!(
                meter::analyze_until(&app.text, &app.parsed, &Default::default(), &|| true)
                    .sections
                    .is_empty()
            );
        }
        println!(
            "100 obsolete stress and meter requests: {:?}",
            start.elapsed()
        );
        app.flush_typing();
        app.history
            .as_ref()
            .unwrap()
            .checkpoint()
            .unwrap()
            .recv()
            .unwrap()
            .unwrap();
        assert_eq!(
            fs::read_dir(storage::data_directory().join("history"))
                .unwrap()
                .count(),
            2
        );
    }

    #[test]
    fn failed_exit_and_cancelled_open_preserve_the_active_document() {
        let ctx = egui::Context::default();
        let mut app = PoetApp::new(&ctx, None);
        app.replace_document("первый".into(), None);
        let blocked = storage::data_directory().join("recovery.json");
        fs::create_dir(&blocked).unwrap();
        app.finish_close(&ctx);
        assert!(app.exit_error.is_some() && !app.allow_close);
        app.exit_error = None;
        fs::remove_dir(blocked).unwrap();
        let (send, reply) = mpsc::channel();
        app.opening = Some(Opening {
            path: "second.txt".into(),
            text: "второй".into(),
            cover: None,
            reply,
        });
        let mut input = egui::RawInput::default();
        input.events.push(egui::Event::Key {
            key: egui::Key::Escape,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        });
        let _ = ctx.run(input, |ctx| app.decision_frame(ctx));
        assert!(!app.blocked());
        assert!(send.send(Ok(None)).is_err());
        assert_eq!(app.text, "первый");
        app.finish_close(&ctx);
        app.closing.take().unwrap().recv().unwrap().unwrap();
        assert_eq!(storage::load_recovery().unwrap().text, "первый");
    }
}
