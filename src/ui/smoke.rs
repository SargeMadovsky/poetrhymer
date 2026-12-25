//! End-to-end fixtures. Only built with --features smoke.
use super::*;
impl PoetApp {
    fn wait_for_metadata(&mut self) -> Result<(), String> {
        if let Some(pending) = self.opening.take() {
            let snapshot = pending
                .reply
                .recv_timeout(Duration::from_secs(10))
                .map_err(|e| e.to_string())??;
            self.finish_open(pending.path, pending.text, snapshot);
        }
        Ok(())
    }
    pub(super) fn smoke_restart(&mut self, ctx: &egui::Context) {
        if self.smoke_stage == 2 {
            return;
        }
        let directory = storage::app_directory();
        let result = (|| -> Result<(), String> {
            if std::env::args().any(|arg| arg == "--smoke-restart-child") {
                let expected: restart::Payload = serde_json::from_slice(
                    &std::fs::read(directory.join("expected.json")).map_err(|e| e.to_string())?,
                )
                .map_err(|e| e.to_string())?;
                if serde_json::to_value(self.recovery_session()).unwrap()
                    != serde_json::to_value(&expected.session).unwrap()
                    || self.saved_text != expected.saved_text
                    || self.saved_title != expected.saved_title
                    || self.document_id != expected.document_id
                    || self.requested_cursor != expected.cursor
                    || serde_json::to_value(&self.undo).unwrap()
                        != serde_json::to_value(&expected.undo).unwrap()
                    || serde_json::to_value(&self.redo).unwrap()
                        != serde_json::to_value(&expected.redo).unwrap()
                    || !self.is_dirty()
                {
                    let actual = restart::Payload {
                        session: self.recovery_session(),
                        document_id: self.document_id.clone(),
                        saved_text: self.saved_text.clone(),
                        saved_title: self.saved_title.clone(),
                        undo: self.undo.clone(),
                        redo: self.redo.clone(),
                        cursor: self.requested_cursor,
                    };
                    let _ = std::fs::write(
                        directory.join("actual.json"),
                        serde_json::to_vec(&actual).unwrap(),
                    );
                    return Err(
                        "session/baseline/undo/cursor transfer mismatch (see actual.json)".into(),
                    );
                }
                if storage::read_text(self.file_path.as_ref().unwrap())? != "Оригинал\n" {
                    return Err("restart saved the document without consent".into());
                }
                // Ensure the child can still save to the original path, only on explicit Save.
                if !self.save(false) || self.is_dirty() {
                    return Err("explicit save after restart failed".into());
                }
                if storage::read_text(self.file_path.as_ref().unwrap())? != self.text {
                    return Err("explicit save wrote the wrong file".into());
                }
                Ok(())
            } else {
                if self.smoke_stage != 0 {
                    return Err(self.update_message.clone());
                }
                let original = directory.join("original.txt");
                storage::write_text(&original, "Оригинал\n")?;
                self.replace_document("Оригинал\n".into(), Some(original));
                self.text = "Не спеша\nФуража\n".into();
                self.document_title = Some("Несохранённая песня".into());
                self.after_document_change("Правка до перезапуска");
                self.rhyme_links
                    .push(core::RhymeLink::new(&self.text, 1, Some(0), "спеша".into()).unwrap());
                self.stress_marks.push(stress::Mark {
                    start: self.text.find("Фуража").unwrap(),
                    word: "Фуража".into(),
                    vowel: Some(2),
                });
                self.meter_overrides.push(meter::Override {
                    scope: meter::Scope::Line,
                    start: 0,
                    guard: Some("Не спеша".into()),
                    choice: meter::Choice::Regular(meter::Meter::Iamb),
                    feet: Some(2),
                });
                self.editor_tab = EditorTab::Meter;
                self.compact_rhymes = true;
                self.undo = vec![self.snapshot()];
                self.redo = vec![self.snapshot()];
                self.record_revision("Разметка до перезапуска");
                self.request_action(PendingAction::Restart, ctx);
                if !matches!(self.pending_action, Some(PendingAction::Restart))
                    || self.restart_state.is_some()
                {
                    return Err("dirty restart did not ask to save".into());
                }
                self.pending_action = None; // Cancel leaves the editor intact.
                if !self.is_dirty() {
                    return Err("cancel cleared dirty state".into());
                }
                // Simulate self-replace, which relocates the running EXE on Windows.
                let executable = self.restart_executable.clone()?;
                let replacement = directory.join("replacement.exe");
                std::fs::copy(&executable, &replacement).map_err(|e| e.to_string())?;
                self_replace::self_replace(&replacement).map_err(|e| e.to_string())?;
                let cursor_id = egui::Id::new("restart-test-cursor");
                let mut cursor_state =
                    egui::TextEdit::load_state(ctx, cursor_id).unwrap_or_default();
                cursor_state
                    .cursor
                    .set_char_range(Some(egui::text::CCursorRange::one(
                        egui::text::CCursor::new(5),
                    )));
                cursor_state.store(ctx, cursor_id);
                self.poem_editor_id = Some(cursor_id);
                let expected = restart::Payload {
                    session: self.recovery_session(),
                    document_id: self.document_id.clone(),
                    saved_text: self.saved_text.clone(),
                    saved_title: self.saved_title.clone(),
                    undo: self.undo.clone(),
                    redo: self.redo.clone(),
                    cursor: Some(5),
                };
                std::fs::write(
                    directory.join("expected.json"),
                    serde_json::to_vec(&expected).unwrap(),
                )
                .map_err(|e| e.to_string())?;
                self.request_action(PendingAction::Restart, ctx);
                let action = self
                    .pending_action
                    .take()
                    .ok_or("second save prompt missing")?;
                self.execute_action(action, ctx); // Continue without saving.
                self.smoke_stage = 1;
                Ok(())
            }
        })();
        if std::env::args().any(|arg| arg == "--smoke-restart-child") || result.is_err() {
            let report = match result { Ok(()) => "PASS: restart after self-replace, unsaved UTF-8 text/title/annotations/baseline/undo/redo, save prompt/cancel, explicit save to original".into(), Err(e) => format!("FAIL: {e}") };
            let _ = std::fs::write(directory.join("restart-result.txt"), report);
            self.smoke_stage = 2;
            self.allow_close = true;
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
        ctx.request_repaint_after(Duration::from_millis(50));
    }

    pub(super) fn smoke_file_saving(&mut self, ctx: &egui::Context) -> Result<(), String> {
        fn check(ok: bool, message: &str) -> Result<(), String> {
            if ok {
                Ok(())
            } else {
                Err(message.into())
            }
        }
        let dir = tempfile::tempdir().map_err(|e| e.to_string())?;
        let original = dir.path().join("исходник.txt");
        storage::write_text(&original, "Первая строка\n")?;
        self.execute_action(PendingAction::Open(original.clone()), ctx);
        self.wait_for_metadata()?;
        check(!self.is_dirty(), "opening a file marked it dirty")?;
        check(
            self.file_path.as_ref() == Some(&original),
            "opening lost the file path",
        )?;
        self.text.push_str("Правка\n");
        self.after_document_change("Проверка сохранения");
        check(self.is_dirty(), "edit was not marked dirty")?;
        check(self.save(false), "saving the opened file failed")?;
        check(
            storage::read_text(&original)? == self.text,
            "save did not overwrite the opened file",
        )?;
        self.document_title = Some("Название песни".into());
        check(self.save(false), "saving title metadata failed")?;

        let clean = self.snapshot();
        let session: storage::Session = serde_json::from_slice(
            &serde_json::to_vec(&self.recovery_session()).map_err(|e| e.to_string())?,
        )
        .map_err(|e| e.to_string())?;
        check(
            session.file_path.as_ref() == Some(&original),
            "fallback recovery lost file path",
        )?;
        self.restore_recovered_document(clean.clone(), session.file_path);
        check(!self.is_dirty(), "unchanged recovered file marked dirty")?;
        let mut draft = clean.clone();
        draft.text.push_str("Восстановленная правка\n");
        self.restore_recovered_document(draft, Some(original.clone()));
        check(self.is_dirty(), "real unsaved recovery edit was hidden")?;
        check(
            !self.save(false) && self.save_conflict.is_some(),
            "recovered file overwritten without confirmation",
        )?;
        let (target, expected) = self.save_conflict.take().unwrap();
        storage::write_text(&target, "Другая программа")?;
        check(
            !self.save_checked(target, expected.as_deref()),
            "stale confirmation accepted",
        )?;
        let (target, expected) = self.save_conflict.take().unwrap();
        check(
            expected.as_deref() == Some("Другая программа"),
            "missing external changes",
        )?;
        check(
            self.save_checked(target, expected.as_deref()),
            "saving recovered file failed",
        )?;
        check(
            storage::read_text(&original.with_extension("txt.bak"))? == "Другая программа",
            "lost external backup",
        )?;
        check(
            self.file_path.as_ref() == Some(&original),
            "recovered save changed the target",
        )?;
        check(
            storage::read_text(&original)? == self.text,
            "recovered save did not update original",
        )?;

        let original_text = self.text.clone();
        let copy = dir.path().join("копия.txt");
        check(self.save_to(copy.clone()), "save as failed")?;
        self.text.push_str("Правка копии\n");
        self.after_document_change("Проверка копии");
        check(self.save(false), "subsequent save of copy failed")?;
        check(
            self.file_path.as_ref() == Some(&copy),
            "save as target was not remembered",
        )?;
        check(storage::read_text(&copy)? == self.text, "copy not updated")?;
        check(
            storage::read_text(&original)? == original_text,
            "copy save overwrote original",
        )?;
        let blocked = dir.path().join("blocked");
        std::fs::write(&blocked, b"not a directory").map_err(|e| e.to_string())?;
        self.text.push_str("Несохранённая правка\n");
        check(
            !self.save_to(blocked.join("poem.txt")),
            "invalid save unexpectedly succeeded",
        )?;
        check(
            self.file_path.as_ref() == Some(&copy) && self.is_dirty(),
            "failed save changed target or cleared dirty state",
        )?;

        self.restore_recovered_document(clean.clone(), None);
        check(!self.is_dirty(), "recovered untitled draft marked dirty")?;
        self.text.push_str("Новая правка\n");
        check(self.is_dirty(), "new edit to recovered draft was hidden")?;
        let draft_path = dir.path().join("черновик.txt");
        check(
            self.save_to(draft_path.clone()),
            "first save of draft failed",
        )?;
        self.text.push_str("Ещё правка\n");
        check(self.save(false), "repeat save of draft failed")?;
        check(
            storage::read_text(&draft_path)? == self.text,
            "repeat save did not update draft file",
        )?;
        self.restore_recovered_document(clean, Some(dir.path().join("missing.txt")));
        check(self.is_dirty(), "missing file incorrectly marked saved")?;
        for source in ["Пустой мешок", "Пустой мешо́к"] {
            self.replace_document(source.to_owned(), None);
            self.select_word(source.find("меш").unwrap());
            self.candidates = vec![core::Candidate {
                word: "замок".into(),
                stressed: "замо́к".into(),
                syllables: 2,
                part_of_speech: "",
                score: 120,
                frequency: 0,
            }];
            self.chosen = Some(0);
            self.apply_candidate();
            check(
                self.text
                    == if source.ends_with("о́к") {
                        "Пустой замо́к"
                    } else {
                        "Пустой замок"
                    },
                "wrong literal accent",
            )?;
            check(self.stress_marks.len() == 1, "missing accent metadata")?;
            self.undo();
            check(
                self.text == source && self.stress_marks.is_empty(),
                "candidate undo lost original",
            )?;
        }
        Ok(())
    }

    // Developer-only end-to-end command test. It uses a separate fixture,
    // never restores or writes the user's recovery file, and captures the GPU frame.
    pub(super) fn smoke_update(&mut self, ctx: &egui::Context) {
        let directory = storage::app_directory().join("tmp/smoke-test");
        let finish = |ctx: &egui::Context, result: Result<(), String>| {
            let _ = std::fs::create_dir_all(&directory);
            let report = match result {
                Ok(()) => {
                    if std::env::args().any(|arg| arg == "--smoke-files") {
                        "PASS: opened/recovered file saving, save-as, repeated save and failed write handling".into()
                    } else if std::env::args().any(|arg| arg == "--smoke-dictionary-cache") {
                        "PASS: loaded complete cached dictionary on second launch, search and replace".into()
                    } else {
                        "PASS: import, search, replace, undo, redo, preview and screenshot".into()
                    }
                }
                Err(e) => format!("FAIL: {e}"),
            };
            let _ = std::fs::write(directory.join("result.txt"), report);
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        };
        if self.smoke_started.elapsed() > Duration::from_secs(60) {
            finish(ctx, Err("test timed out".into()));
            return;
        }
        if let Some(error) = &self.dictionary_error {
            finish(ctx, Err(error.clone()));
            return;
        }
        if self.smoke_stage == 0
            && self.lexicon.is_some()
            && !self.search_loading
            && self.search_due.is_none()
        {
            if let Some(index) = self.candidates.iter().position(|c| c.word == "багажа") {
                let before = self.text.clone();
                self.chosen = Some(index);
                self.apply_candidate();
                let replaced = before.replace("фуража", "багажа");
                if self.text != replaced {
                    finish(ctx, Err("replacement changed unexpected text".into()));
                    return;
                }
                self.undo();
                if self.text != before {
                    finish(ctx, Err("undo mismatch".into()));
                    return;
                }
                self.redo();
                if self.text != replaced {
                    finish(ctx, Err("redo mismatch".into()));
                    return;
                }
                self.undo();
                self.saved_text = Some(self.text.clone());
                self.select_word(self.text.find("фуража").unwrap());
                self.smoke_stage = 1;
            } else {
                finish(ctx, Err("багажа missing from candidates".into()));
            }
        } else if self.smoke_stage == 1 && !self.search_loading && self.search_due.is_none() {
            if std::env::args().any(|arg| arg == "--smoke-meter") {
                let verse = "[Куплет 1]\nМой дя́дя са́мых че́стных пра́вил,\nКогда́ не в шу́тку занемо́г,\nОн уважа́ть себя́ заста́вил\nИ лу́чше вы́думать не мог.\n[Припев]\nМа́ма ма́ма ма́ма ма́ма\n";
                self.replace_document(verse.into(), None);
                self.meter_symbols = std::env::args().any(|arg| arg == "--smoke-meter-symbols");
                self.editor_tab = EditorTab::Meter;
                self.meter_line = Some(1);
                self.navigate_to(self.text.find("Когда́").unwrap());
                self.schedule_stress();
                self.smoke_stage = 21;
                return;
            }
            if std::env::args().any(|arg| arg == "--smoke-stress-dictionary") {
                self.replace_document("[Куплет 1]\nИ выходит вместе с нами\n".into(), None);
                self.editor_tab = EditorTab::Stress;
                let start = self.text.find("выходит").unwrap();
                let analysis = stress::analyze(&self.text, &[], self.lexicon.as_deref());
                if analysis
                    .tokens
                    .iter()
                    .find(|token| token.span.start == start)
                    .unwrap()
                    .choices
                    != vec![0, 1]
                {
                    finish(
                        ctx,
                        Err("unexpected dictionary variants for выходит".into()),
                    );
                    return;
                }
                self.stress_analysis = Some(Arc::new(analysis));
                self.stress_selected = Some(start);
                self.stress_popup_pos = egui::pos2(530.0, 390.0);
                self.smoke_started = Instant::now();
                self.smoke_stage = 2;
                return;
            }
            if std::env::args().any(|arg| arg == "--smoke-stress") {
                self.replace_document("[Куплет 1]\n— «Старый замок на горе,\nЁжик прячется в траве».\n…Фыжобряк тихонько дышит,\nОблачённый ветром слышит.\n".into(), None);
                self.editor_tab = EditorTab::Stress;
                self.schedule_stress();
                self.smoke_stage = 18;
                return;
            }

            if std::env::args().any(|arg| arg == "--smoke-rhymes-syllables") {
                self.replace_document("[Куплет 1]\nНе министр, не учёный,\nНе артист и не пилот —\nВ серый ватник облачённый\nТракторист Семён Петров.\n".into(), None);
                self.select_word(self.text.find("облачённый").unwrap());
                let line = self.selection.as_ref().unwrap().line;
                if self.syllable_count != 4 || core::parse_lines(&self.text)[line].syllables != 8 {
                    finish(ctx, Err("word and line syllable counts mismatch".into()));
                    return;
                }
                self.compact_rhymes = std::env::args().any(|arg| arg == "--smoke-rhymes-compact");
                self.smoke_stage = 5;
                return;
            }
            if std::env::args().any(|arg| arg == "--smoke-files") {
                let result = self.smoke_file_saving(ctx);
                finish(ctx, result);
                self.smoke_stage = 4;
                return;
            }
            if std::env::args().any(|arg| arg == "--smoke-navigation") {
                let text = format!("[Начало]\n{}\n[Проверка перехода]\nДлинная строка {}\nВторая строка\nТретья строка\nЧетвёртая строка\n\n{}", "Строка до секции\n".repeat(80), "со словами ".repeat(25), "Строка после секции\n".repeat(80));
                self.replace_document(text, None);
                self.navigate_to(self.text.find("[Проверка перехода]").unwrap());
                self.smoke_started = Instant::now();
                self.smoke_stage = 15;
                return;
            }
            if std::env::args().any(|arg| arg == "--smoke-history") {
                if let Some(history) = &self.history {
                    history.catalogue();
                }
                self.smoke_stage = 12;
                return;
            }
            if std::env::args().any(|arg| arg == "--smoke-formatter") {
                self.replace_document(FORMAT_DRAFT.into(), None);
                self.format_document();
                if self.text != FORMATTED_DRAFT
                    || self.document_title.as_deref() != Some("«Тракторист Семён Петров»")
                {
                    finish(ctx, Err("format button mismatch".into()));
                    return;
                }
                self.undo();
                if self.text != FORMAT_DRAFT || self.document_title.is_some() {
                    finish(ctx, Err("format button undo mismatch".into()));
                    return;
                }
                self.replace_document("Старый текст".into(), None);
                self.smoke_stage = 6;
                return;
            }
            if std::env::args().any(|arg| arg == "--smoke-stanzas") {
                self.replace_document("# Тракторист Семён Петров\n\n**Куплет 1**\nНа рассвете над полями\nПоднимается туман,\nИ выходит вместе с нами\nНа работу ветеран.\n\n[Припев]\nЗдесь другая строка\n".into(), None);
                let target = self.text.find("полями").unwrap();
                self.select_word(target);
                if self.anchor != "нами" {
                    finish(ctx, Err("wrong stanza partner".into()));
                    return;
                }
                self.anchor = "ветеран".into();
                self.anchor_line = Some(6);
                self.remember_anchor();
                self.select_word(self.text.find("туман").unwrap());
                self.select_word(target);
                if self.anchor != "ветеран" {
                    finish(ctx, Err("manual partner lost".into()));
                    return;
                }
                self.rhyme_links.clear();
                self.select_word(target);
                if self.anchor != "нами" {
                    finish(ctx, Err("auto partner not restored".into()));
                    return;
                }
                self.smoke_stage = 5;
                return;
            }
            if std::env::args().any(|arg| arg == "--smoke-rhymes-pages") {
                self.rhyme_mode = core::RhymeMode::All;
                if self.candidates.len() <= 200 {
                    finish(ctx, Err("expected at least three pages".into()));
                    return;
                }
                self.chosen = Some(200);
                self.reveal_candidate = true;
                self.smoke_stage = 24;
                return;
            }
            self.chosen = self.candidates.iter().position(|c| c.word == "багажа");
            if self
                .chosen
                .is_some_and(|i| i >= self.rhyme_mode.count(&self.candidates))
                && !std::env::args().any(|arg| arg == "--smoke-rhymes-list")
            {
                self.rhyme_mode = core::RhymeMode::All;
            }
            self.reveal_candidate = true;
            if std::env::args().any(|arg| arg == "--smoke-rhymes-compact") {
                self.compact_rhymes = true;
            }
            if std::env::args().any(|arg| arg == "--smoke-rhymes-list") {
                self.chosen = None;
            }
            if std::env::args().any(|arg| arg == "--smoke-dictionary-cache") {
                if !self.lexicon.as_ref().is_some_and(|lex| lex.cached) {
                    finish(
                        ctx,
                        Err("expected warm dictionary after first launch".into()),
                    );
                    return;
                }
                self.show_dictionary = true;
            }
            if std::env::args().any(|arg| arg == "--smoke-updates") {
                self.show_updates = true;
                self.restart_available = true;
                self.update_message = "Обновление установлено.".into();
            }
            self.set_status("Проверено: словарь, поиск, замена, отмена и повтор.", false);
            self.smoke_started = Instant::now();
            self.smoke_stage = 2;
        } else if self.smoke_stage == 24 {
            if self.rhyme_page != 2 || self.chosen != Some(200) {
                finish(ctx, Err("failed to reveal page three".into()));
                return;
            }
            let before = self.text.clone();
            let word = self.candidates[200].word.clone();
            self.apply_candidate();
            if self.text != before.replace("фуража", &word) {
                finish(ctx, Err("wrong replacement beyond the old limit".into()));
                return;
            }
            self.undo();
            if self.text != before {
                finish(ctx, Err("undo on page three".into()));
                return;
            }
            self.select_word(self.text.find("фуража").unwrap());
            self.smoke_stage = 25;
        } else if self.smoke_stage == 25 && !self.search_loading && self.search_due.is_none() {
            self.rhyme_page = 2;
            self.smoke_started = Instant::now();
            self.smoke_stage = 2;
        } else if self.smoke_stage == 21 && self.meter_analysis.is_some() {
            let analysis = self.meter_analysis.clone().unwrap();
            if analysis.line(1).unwrap().detected != meter::Detection::Regular(meter::Meter::Iamb)
                || analysis.line(6).unwrap().detected
                    != meter::Detection::Regular(meter::Meter::Trochee)
            {
                finish(ctx, Err("meter auto classification mismatch".into()));
                return;
            }
            let before = self.text.clone();
            self.meter_scope = meter::Scope::Section;
            self.set_meter_override(2, meter::Choice::Regular(meter::Meter::Amphibrach), Some(3));
            self.meter_scope = meter::Scope::Line;
            self.set_meter_override(2, meter::Choice::Regular(meter::Meter::Iamb), Some(4));
            if analysis.model(2, &self.meter_overrides).0
                != meter::Detection::Regular(meter::Meter::Iamb)
            {
                finish(ctx, Err("line override did not take priority".into()));
                return;
            }
            self.undo();
            if analysis.model(2, &self.meter_overrides).0
                != meter::Detection::Regular(meter::Meter::Amphibrach)
            {
                finish(ctx, Err("meter undo did not restore section model".into()));
                return;
            }
            self.redo();
            if self.text != before || self.meter_overrides.len() != 2 {
                finish(ctx, Err("meter redo changed text or lost overrides".into()));
                return;
            }
            let session: storage::Session =
                serde_json::from_slice(&serde_json::to_vec(&self.recovery_session()).unwrap())
                    .unwrap();
            if session.meter_overrides != self.meter_overrides || !session.meter_mode {
                finish(ctx, Err("meter recovery roundtrip failed".into()));
                return;
            }
            self.stress_analysis = Some(Arc::new(stress::analyze(
                &self.text,
                &self.stress_marks,
                self.lexicon.as_deref(),
            )));
            self.meter_analysis = Some(Arc::new(meter::analyze(
                &self.text,
                self.stress_analysis.as_deref().unwrap(),
            )));
            self.meter_line = Some(2);
            self.requested_scroll = Some(0);
            self.set_status(
                "Проверено: размер, секции, приоритет строки, отмена/повтор и восстановление.",
                false,
            );
            self.smoke_started = Instant::now();
            self.smoke_stage = 2;
        } else if self.smoke_stage == 18 && self.stress_analysis.is_some() {
            let start = self.text.find("замок").unwrap();
            let before = self.text.clone();
            self.set_word_stress(start, Some(1));
            if self.text != before || self.stress_marks.len() != 1 {
                finish(ctx, Err("manual stress changed plain text".into()));
                return;
            }
            self.undo();
            if !self.stress_marks.is_empty() {
                finish(ctx, Err("stress undo failed".into()));
                return;
            }
            self.redo();
            if self.stress_marks.len() != 1 || self.stress_marks[0].vowel != Some(1) {
                finish(ctx, Err("stress redo failed".into()));
                return;
            }
            let session: storage::Session =
                serde_json::from_slice(&serde_json::to_vec(&self.recovery_session()).unwrap())
                    .unwrap();
            if session.stress_marks != self.stress_marks || !session.stress_mode {
                finish(ctx, Err("stress recovery roundtrip failed".into()));
                return;
            }
            self.history.as_ref().unwrap().catalogue();
            self.smoke_stage = 19;
        } else if self.smoke_stage == 19
            && self.stress_analysis.is_some()
            && !self.history_entries.is_empty()
        {
            let before_copy = self.text.clone();
            let before_path = self.file_path.clone();
            let before_dirty = self.is_dirty();
            self.copy_stress(ctx);
            let copied = ctx.output_mut(|output| {
                let index = output
                    .commands
                    .iter()
                    .position(|command| matches!(command, egui::OutputCommand::CopyText(_)))?;
                match output.commands.remove(index) {
                    egui::OutputCommand::CopyText(text) => Some(text),
                    _ => None,
                }
            });
            let exported = stress::export(&self.text, self.stress_analysis.as_deref().unwrap());
            if copied.as_deref() != Some(exported.as_str())
                || self.text != before_copy
                || self.file_path != before_path
                || self.is_dirty() != before_dirty
            {
                finish(
                    ctx,
                    Err("copy command changed document or copied wrong text".into()),
                );
                return;
            }
            let editor = self.poem_editor_id.unwrap();
            let original_state = egui::TextEdit::load_state(ctx, editor).unwrap();
            let start = core::byte_to_char(&self.text, self.text.find("замок").unwrap());
            let end = core::byte_to_char(
                &self.text,
                self.text.find("Фыжобряк").unwrap() + "Фыжобряк".len(),
            );
            for (a, b) in [(start, end), (end, start), (start, start)] {
                let mut state = original_state.clone();
                state
                    .cursor
                    .set_char_range(Some(egui::text::CCursorRange::two(
                        egui::text::CCursor::new(a),
                        egui::text::CCursor::new(b),
                    )));
                state.store(ctx, editor);
                self.copy_stress(ctx);
                let copied = ctx.output_mut(|output| {
                    let index = output
                        .commands
                        .iter()
                        .position(|command| matches!(command, egui::OutputCommand::CopyText(_)))?;
                    match output.commands.remove(index) {
                        egui::OutputCommand::CopyText(text) => Some(text),
                        _ => None,
                    }
                });
                let expected = if a == b {
                    exported.clone()
                } else {
                    stress::export_range(
                        &self.text,
                        self.stress_analysis.as_deref().unwrap(),
                        core::char_to_byte(&self.text, start)..core::char_to_byte(&self.text, end),
                    )
                };
                if copied.as_deref() != Some(expected.as_str())
                    || self.text != before_copy
                    || self.file_path != before_path
                    || self.is_dirty() != before_dirty
                {
                    finish(
                        ctx,
                        Err("selected/reverse/empty selection copy mismatch".into()),
                    );
                    return;
                }
            }
            if !exported.contains("замо́к") || self.text.contains('\u{301}') {
                finish(ctx, Err("stress export/source mismatch".into()));
                return;
            }
            let mut state = original_state;
            state
                .cursor
                .set_char_range(Some(egui::text::CCursorRange::two(
                    egui::text::CCursor::new(start),
                    egui::text::CCursor::new(start + "замок".chars().count()),
                )));
            state.store(ctx, editor);
            ctx.memory_mut(|memory| memory.request_focus(editor));
            self.smoke_stage = 22;
        } else if matches!(self.smoke_stage, 22 | 23) {
            let mut copied = Vec::new();
            ctx.output_mut(|output| {
                output.commands.retain(|command| {
                    if let egui::OutputCommand::CopyText(text) = command {
                        copied.push(text.clone());
                        return false;
                    }
                    true
                });
            });
            let expected = if self.smoke_stage == 22 {
                "замо́к".to_owned()
            } else {
                stress::export(&self.text, self.stress_analysis.as_deref().unwrap())
            };
            if copied != [expected] {
                finish(
                    ctx,
                    Err("Ctrl+C with stresses copied the wrong text".into()),
                );
                return;
            }
            if self.smoke_stage == 22 {
                self.requested_cursor = Some(0);
                self.smoke_stage = 23;
                ctx.request_repaint();
                return;
            }
            let Some(entry) = self.history_entries.iter().find(|entry| {
                entry.document == self.document_id && entry.reason == "Ручное ударение"
            }) else {
                return;
            };
            self.history_selected = Some(entry.id.clone());
            self.history.as_ref().unwrap().preview(&entry.id);
            self.smoke_stage = 20;
        } else if self.smoke_stage == 20 && self.history_preview.is_some() {
            if self.history_preview.as_ref().unwrap().stress_marks != self.stress_marks {
                finish(ctx, Err("revision lost stress marks".into()));
                return;
            }
            let before = self.snapshot();
            let path = self
                ._history_temp
                .as_ref()
                .unwrap()
                .path()
                .join("stress-fixture.txt");
            if !self.save_to(path.clone()) {
                finish(ctx, Err("saving stress fixture failed".into()));
                return;
            }
            self.execute_action(PendingAction::Open(path), ctx);
            if let Err(e) = self.wait_for_metadata() {
                finish(ctx, Err(e));
                return;
            }
            if self.stress_marks != before.stress_marks || self.is_dirty() {
                finish(
                    ctx,
                    Err("reopening lost stress marks or marked file dirty".into()),
                );
                return;
            }
            self.restore_snapshot(DocumentState {
                text: "За́мок и сосед".into(),
                title: None,
                rhyme_links: vec![],
                stress_marks: vec![],
                meter_overrides: vec![],
            });
            self.stress_analysis = Some(Arc::new(stress::analyze(
                &self.text,
                &[],
                self.lexicon.as_deref(),
            )));
            self.set_word_stress(0, Some(1));
            if self.text != "Замо́к и сосед" {
                finish(ctx, Err("existing accent correction failed".into()));
                return;
            }
            self.undo();
            if self.text != "За́мок и сосед" || !self.stress_marks.is_empty() {
                finish(ctx, Err("existing accent undo failed".into()));
                return;
            }
            self.redo();
            self.text.insert_str(0, "И ");
            self.after_document_change("Проверка смещения метки");
            if self.stress_marks.first().map(|mark| mark.start) != Some("И ".len()) {
                finish(ctx, Err("stress mark did not shift after insertion".into()));
                return;
            }
            let mark = self.stress_marks[0].clone();
            self.text
                .replace_range(mark.start..mark.start + mark.word.len(), "Домок");
            self.after_document_change("Проверка сброса метки");
            if !self.stress_marks.is_empty() {
                finish(ctx, Err("changed word retained manual stress".into()));
                return;
            }
            self.restore_recovered_document(before, self.file_path.clone());
            self.undo.clear();
            self.redo.clear();
            let start = self.text.find("замок").unwrap();
            let editor = self.poem_editor_id.unwrap();
            let mut state = egui::TextEdit::load_state(ctx, editor).unwrap();
            state
                .cursor
                .set_char_range(Some(egui::text::CCursorRange::one(
                    egui::text::CCursor::new(core::byte_to_char(&self.text, start)),
                )));
            state.store(ctx, editor);
            self.open_stress_at_cursor(ctx);
            if self.stress_selected != Some(start) {
                finish(ctx, Err("keyboard stress selection failed".into()));
                return;
            }
            self.stress_popup_pos = egui::pos2(530.0, 440.0);
            self.set_status(
                "Проверено: ударения, ручной выбор, отмена, повтор, ревизии и копирование.",
                false,
            );
            self.smoke_started = Instant::now();
            self.smoke_stage = 2;
        } else if self.smoke_stage == 15
            && self.smoke_started.elapsed() > Duration::from_millis(700)
        {
            if self.editor_scroll < 1500.0 {
                finish(
                    ctx,
                    Err(format!(
                        "section navigation did not scroll: {}",
                        self.editor_scroll
                    )),
                );
                return;
            }
            self.navigate_to(0);
            self.smoke_started = Instant::now();
            self.smoke_stage = 16;
        } else if self.smoke_stage == 16
            && self.smoke_started.elapsed() > Duration::from_millis(700)
        {
            if self.editor_scroll > 1.0 {
                finish(
                    ctx,
                    Err(format!("navigation to top failed: {}", self.editor_scroll)),
                );
                return;
            }
            self.navigate_to(self.text.find("[Проверка перехода]").unwrap());
            self.smoke_started = Instant::now();
            self.smoke_stage = 17;
        } else if self.smoke_stage == 17
            && self.smoke_started.elapsed() > Duration::from_millis(700)
        {
            if self.editor_scroll < 1500.0 {
                finish(ctx, Err("second section navigation failed".into()));
                return;
            }
            if self.visible_section != self.text.find("[Проверка перехода]") {
                finish(
                    ctx,
                    Err(format!(
                        "visible section indicator: actual {:?}, expected {:?}, scroll {}",
                        self.visible_section,
                        self.text.find("[Проверка перехода]"),
                        self.editor_scroll
                    )),
                );
                return;
            }
            self.set_status(
                "Проверено: переход к секции, возврат наверх, номера строк и переносы.",
                false,
            );
            self.smoke_started = Instant::now();
            self.smoke_stage = 2;
        } else if self.smoke_stage == 12 && !self.history_entries.is_empty() {
            let Some(entry) = self
                .history_entries
                .iter()
                .find(|entry| entry.reason == "Замена рифмы")
            else {
                finish(ctx, Err("rhyme replacement missing from history".into()));
                return;
            };
            self.history_selected = Some(entry.id.clone());
            self.history.as_ref().unwrap().preview(&entry.id);
            self.smoke_stage = 13;
        } else if self.smoke_stage == 13 && self.history_preview.is_some() {
            let before = self.text.clone();
            self.restore_version(self.history_preview.clone().unwrap());
            if !self.text.contains("багажа") {
                finish(ctx, Err("revision restore mismatch".into()));
                return;
            }
            self.undo();
            if self.text != before {
                finish(ctx, Err("revision restore undo mismatch".into()));
                return;
            }
            self.redo();
            if !self.text.contains("багажа") {
                finish(ctx, Err("revision restore redo mismatch".into()));
                return;
            }
            self.history.as_ref().unwrap().catalogue();
            self.show_history = true;
            self.smoke_started = Instant::now();
            self.smoke_stage = 2;
        } else if self.smoke_stage == 7 {
            if self.text != FORMATTED_DRAFT
                || self.document_title.as_deref() != Some("«Тракторист Семён Петров»")
                || self.undo.len() != 1
            {
                finish(ctx, Err("paste formatting/title/history mismatch".into()));
                return;
            }
            self.undo();
            if self.text != "Старый текст" || self.document_title.is_some() {
                finish(ctx, Err("paste undo did not restore document title".into()));
                return;
            }
            self.redo();
            if self.text != FORMATTED_DRAFT
                || self.document_title.as_deref() != Some("«Тракторист Семён Петров»")
            {
                finish(ctx, Err("paste redo mismatch".into()));
                return;
            }
            let session = self.recovery_session();
            let restored: storage::Session =
                serde_json::from_str(&serde_json::to_string(&session).unwrap()).unwrap();
            if restored.text != self.text || restored.document_title != self.document_title {
                finish(ctx, Err("title recovery mismatch".into()));
                return;
            }
            self.requested_cursor = Some(self.text.chars().count());
            self.smoke_stage = 8;
        } else if self.smoke_stage == 9 {
            if !self.text.ends_with("\n[Бридж]\nТихо\n")
                || self.document_title.as_deref() != Some("«Тракторист Семён Петров»")
            {
                finish(
                    ctx,
                    Err("fragment paste renamed the document or retained Markdown".into()),
                );
                return;
            }
            self.undo();
            if self.text != FORMATTED_DRAFT {
                finish(ctx, Err("fragment paste was not one undo action".into()));
                return;
            }
            self.smoke_stage = 10;
        } else if self.smoke_stage == 11 {
            if !self.text.contains("над тихими полями")
                || self.text.contains("[тихими]")
                || self.document_title.as_deref() != Some("«Тракторист Семён Петров»")
            {
                finish(ctx, Err("inline paste was treated as a section".into()));
                return;
            }
            let expected = stress::Mark {
                start: self.text.find("тихими").unwrap(),
                word: "тихими".into(),
                vowel: Some(0),
            };
            let caret = self
                .poem_editor_id
                .and_then(|id| egui::TextEdit::load_state(ctx, id))
                .and_then(|state| state.cursor.char_range())
                .map(|range| core::char_to_byte(&self.text, range.primary.index));
            if self.stress_marks.as_slice() != [expected.clone()]
                || caret != self.text.find("полями")
            {
                finish(
                    ctx,
                    Err("accented paste lost stress or moved the caret".into()),
                );
                return;
            }
            self.undo();
            if self.text != FORMATTED_DRAFT || !self.stress_marks.is_empty() {
                finish(ctx, Err("accented paste undo mismatch".into()));
                return;
            }
            self.redo();
            if self.stress_marks.as_slice() != [expected] {
                finish(ctx, Err("accented paste redo lost the stress".into()));
                return;
            }
            self.undo();
            if self.text != FORMATTED_DRAFT {
                finish(ctx, Err("inline paste undo mismatch".into()));
                return;
            }
            self.select_word(self.text.find("полями").unwrap());
            self.smoke_stage = 5;
        } else if self.smoke_stage == 5 && !self.search_loading && self.search_due.is_none() {
            self.set_status(
                "Проверено: Markdown, строфы, опора «нами», ручной выбор и возврат в авто.",
                false,
            );
            if std::env::args().any(|arg| arg == "--smoke-formatter") {
                self.set_status(
                    "Проверено: вставка Markdown, название документа, отмена и повтор.",
                    false,
                );
            }
            self.smoke_started = Instant::now();
            self.smoke_stage = 2;
        } else if self.smoke_stage == 2
            && (self.editor_tab != EditorTab::Stress || self.stress_analysis.is_some())
            && self.smoke_started.elapsed() > Duration::from_millis(400)
        {
            ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::default()));
            self.smoke_stage = 3;
        } else if self.smoke_stage == 3 {
            let screenshot = ctx.input(|input| {
                input.events.iter().find_map(|event| {
                    if let egui::Event::Screenshot { image, .. } = event {
                        Some(image.clone())
                    } else {
                        None
                    }
                })
            });
            if let Some(screenshot) = screenshot {
                let _ = std::fs::create_dir_all(&directory);
                let pixels: Vec<u8> = screenshot
                    .pixels
                    .iter()
                    .flat_map(|pixel| pixel.to_array())
                    .collect();
                let result = image::save_buffer(
                    directory.join("prototype.png"),
                    &pixels,
                    screenshot.size[0] as u32,
                    screenshot.size[1] as u32,
                    image::ColorType::Rgba8,
                )
                .map_err(|e| e.to_string());
                finish(ctx, result);
                self.smoke_stage = 4;
            }
        }
        ctx.request_repaint_after(Duration::from_millis(50));
    }
}
