//! A path in the picker is a draft. Only a successful load replaces the live dictionary.
use super::*;

fn connected_dictionary(ui: &mut egui::Ui, lexicon: &Lexicon) {
    let colors = palette(ui);
    ui.colored_label(
        colors.success,
        format!(
            "Подключено {} словоформ",
            format_count(lexicon.entries.len())
        ),
    );
    ui.add(egui::Label::new(RichText::new(&lexicon.source).small().color(colors.muted)).wrap());
    if let Some(warning) = &lexicon.cache_warning {
        ui.colored_label(colors.error, warning);
    }
    ui.collapsing("Подробности загрузки", |ui| {
        let origin = if lexicon.cached {
            "из кэша"
        } else {
            "из файла"
        };
        ui.label(format!(
            "Rhymes 3 · {origin} · {} клаузул · {} общих списков",
            format_count(lexicon.clauses),
            format_count(lexicon.shared_lists)
        ));
        if lexicon.cached {
            ui.label("Чтобы перечитать файл, нажмите «Подключить».");
        }
    });
}

impl PoetApp {
    pub(super) fn open_dictionary(&mut self) {
        if !self.show_dictionary {
            self.dictionary_draft = self
                .dictionary_loading
                .as_ref()
                .unwrap_or(&self.dictionary_folder)
                .clone();
            self.show_dictionary = true;
        }
    }

    pub(super) fn close_dictionary(&mut self) {
        self.show_dictionary = false;
        self.dictionary_draft.clear();
        self.dictionary_error = None;
    }

    pub(super) fn missing_dictionary_error(&self) -> Option<&str> {
        if self.lexicon.is_some() || self.dictionary_loading.is_some() {
            return None;
        }
        // A dismissed error leaves the connection unavailable. Before the
        // first load there is no failure to report.
        self.dictionary_error
            .as_deref()
            .or_else(|| (self.dictionary_ticket > 0).then_some("Подключите словарь Rhymes 3."))
    }

    pub(super) fn load_saved_dictionary(&mut self, ctx: &egui::Context) {
        let preferred = PathBuf::from(self.dictionary_folder.trim());
        let folder = storage::find_dictionary_folder(&preferred).unwrap_or(preferred);
        self.load_dictionary(ctx, folder, false);
    }

    fn load_dictionary(&mut self, ctx: &egui::Context, folder: PathBuf, refresh: bool) {
        if folder.as_os_str().is_empty() {
            self.dictionary_error = Some("Укажите папку с файлом rus_rhymes.dic.".into());
            return;
        }
        self.dictionary_ticket += 1;
        let path = folder.to_string_lossy().into_owned();
        if self.show_dictionary {
            self.dictionary_draft.clone_from(&path);
        }
        self.dictionary_loading = Some(path);
        self.dictionary_error = None;
        let ticket = self.dictionary_ticket;
        let cache = storage::dictionary_cache();
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let result = Lexicon::load_cached(&folder, Some(&cache), refresh).map(|lexicon| {
                let parts = lexicon.parts_of_speech();
                (Arc::new(lexicon), parts)
            });
            let _ = tx.send(Background::Dictionary(ticket, result));
            ctx.request_repaint();
        });
    }

    pub(super) fn finish_dictionary_load(
        &mut self,
        result: Result<(Arc<Lexicon>, Vec<String>), String>,
    ) {
        // The field may have changed again while the worker was reading the file.
        let Some(folder) = self.dictionary_loading.take() else {
            return;
        };
        match result {
            Ok((lexicon, parts)) => {
                self.dictionary_folder = folder;
                self.lexicon = Some(lexicon);
                self.parts_of_speech = parts;
                self.dictionary_error = None;
                let pending_focus = self.focus_rhyme;
                self.schedule_search();
                self.focus_rhyme = pending_focus;
                self.schedule_stress();
                self.autosave_due = Some(Instant::now() + Duration::from_secs(1));
            }
            Err(error) => {
                if !self.show_dictionary {
                    if self.lexicon.is_some() {
                        self.set_status(format!("{error} Используется прежний словарь."), true);
                        return;
                    }
                    self.show_dictionary = true;
                    self.dictionary_draft.clone_from(&folder);
                }
                self.dictionary_error = Some(if self.dictionary_draft.trim() == folder {
                    error
                } else {
                    format!("{folder} — {error}")
                });
            }
        }
    }

    pub(super) fn dictionary_window(&mut self, ctx: &egui::Context) {
        let colors = colors_for(ctx);
        if !self.show_dictionary {
            return;
        }
        let mut open = true;
        egui::Window::new(windows::DICTIONARY).open(&mut open).default_width(520.0).collapsible(false).show(ctx, |ui| {
            if self.lexicon.is_none() && self.dictionary_loading.is_none() {
                ui.label("Rhymes 3 даёт редактору словарь рифм и ударений. Скачайте и установите Rhymes 3, затем нажмите «Найти словарь».");
                ui.horizontal_wrapped(|ui| {
                    ui.hyperlink_to("Скачать Rhymes 3 для Windows", RHYMES_DOWNLOAD);
                    ui.hyperlink_to("Официальный сайт", RHYMES_WEBSITE);
                });
                if ui.button("Найти словарь").clicked() {
                    let preferred = std::path::Path::new(self.dictionary_draft.trim());
                    if let Some(folder) = storage::find_dictionary_folder(preferred) {
                        self.load_dictionary(ctx, folder, false);
                    } else {
                        self.dictionary_error = Some("Файл rus_rhymes.dic не найден в обычных папках установки.".into());
                    }
                }
                ui.add_space(8.0);
                ui.separator();
            }
            ui.label("Для подключения вручную выберите папку с файлом rus_rhymes.dic и нажмите «Подключить».");
            ui.add_space(12.0);
            let folder = ui.add(singleline_input(ui, &mut self.dictionary_draft)
                .id("dictionary_path".into())
                .desired_width(f32::INFINITY)
                .hint_text("Папка с файлом rus_rhymes.dic"));
            ctx.accesskit_node_builder(folder.id, |node| node.set_label("Папка словаря"));
            if folder.changed() {
                self.dictionary_error = None;
            }
            ui.horizontal(|ui| {
                if ui.button("Выбрать папку…").clicked() {
                    if let Some(folder) = rfd::FileDialog::new().pick_folder() {
                        self.dictionary_draft = folder.to_string_lossy().into_owned();
                        self.dictionary_error = None;
                    }
                }
                if ui.add_enabled(self.dictionary_loading.is_none(), egui::Button::new("Подключить"))
                    .on_hover_text("Прочитать словарь заново и обновить кэш").clicked() {
                    self.load_dictionary(ctx, PathBuf::from(self.dictionary_draft.trim()), true);
                }
            });
            ui.add_space(12.0);
            if self.dictionary_loading.is_some() {
                ui.horizontal(|ui| { ui.spinner(); ui.add(egui::Label::new("Подготавливаем словарь…").wrap()); });
            } else if let Some(error) = &self.dictionary_error {
                ui.colored_label(colors.error, error);
            }
            if let Some(lexicon) = &self.lexicon {
                connected_dictionary(ui, lexicon);
            }
            ui.add_space(12.0);
            ui.label(RichText::new("Источник словарных данных: Rhymes / Rifmovnik.ru. Исходные файлы остаются без изменений.").small().color(colors.muted));
            ui.collapsing("Лицензии словаря переносов", |ui| {
                egui::ScrollArea::vertical().max_height(190.0).show(ui, |ui| {
                    ui.label(concat!(include_str!("../../assets/hyphenation/NOTICE.txt"), "\n",
                        include_str!("../../assets/hyphenation/LICENSE-MIT"), "\n",
                        include_str!("../../assets/hyphenation/LICENSE-fst"), "\n",
                        include_str!("../../assets/hyphenation/LICENSE-bincode"), "\n",
                        include_str!("../../assets/hyphenation/LPPL-1.3c.txt")));
                });
            });
        });
        if !open {
            self.close_dictionary();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn count_path_and_cache_warning_remain_visible_when_details_are_folded() {
        for light in [false, true] {
            let ctx = egui::Context::default();
            configure_style(&ctx);
            theme::apply(&ctx, light);
            let mut lexicon =
                Lexicon::from_entries(vec![], r"C:\Словари\Rhymes 3\rus_rhymes.dic".to_owned());
            lexicon.clauses = 303_190;
            lexicon.shared_lists = 168_634;
            lexicon.cache_warning = Some("Не удалось сохранить кэш".into());
            let render = |events| {
                let output = ctx.run(
                    egui::RawInput {
                        events,
                        time: Some(ctx.input(|i| i.time) + 0.25),
                        ..Default::default()
                    },
                    |ctx| {
                        egui::CentralPanel::default().show(ctx, |ui| {
                            ui.set_width(520.);
                            connected_dictionary(ui, &lexicon);
                        });
                    },
                );
                output
                    .shapes
                    .into_iter()
                    .filter_map(|s| match s.shape {
                        egui::Shape::Text(t) => {
                            Some((t.galley.text().to_string(), t.pos + t.galley.size() * 0.5))
                        }
                        _ => None,
                    })
                    .collect::<Vec<_>>()
            };
            let folded = render(vec![]);
            let pos = folded
                .iter()
                .find(|(s, _)| s == "Подробности загрузки")
                .unwrap()
                .1;
            assert!(folded.iter().all(|(s, _)| !s.contains("клаузул")));
            for pressed in [true, false] {
                render(vec![
                    egui::Event::PointerMoved(pos),
                    egui::Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: egui::Modifiers::NONE,
                    },
                ]);
            }
            let expanded = render(vec![]);
            assert!(
                expanded
                    .iter()
                    .any(|(s, _)| s.contains("303 190 клаузул")
                        && s.contains("168 634 общих списков"))
            );
            for frame in [folded, expanded] {
                assert_eq!(
                    frame
                        .iter()
                        .filter(|(s, _)| s.contains("словоформ"))
                        .count(),
                    1
                );
                assert!(frame.iter().any(|(s, _)| s == &lexicon.source));
                assert!(frame.iter().any(|(s, _)| s == "Не удалось сохранить кэш"));
            }
        }
    }

    fn with_dictionary(ctx: &egui::Context) -> PoetApp {
        let mut app = PoetApp::new(ctx, None);
        app.dictionary_folder = r"C:\Словари\Первый".into();
        app.lexicon = Some(Arc::new(Lexicon::from_entries(
            vec![],
            app.dictionary_folder.clone(),
        )));
        app.open_dictionary();
        app
    }

    fn wait_for_dictionary(app: &mut PoetApp) {
        let deadline = Instant::now() + Duration::from_secs(60);
        while app.dictionary_loading.is_some() {
            assert!(Instant::now() < deadline, "dictionary load timed out");
            std::thread::sleep(Duration::from_millis(5));
            app.receive_background();
        }
    }

    #[test]
    fn cancelling_or_saving_during_folder_edit_keeps_the_connected_path() {
        let ctx = egui::Context::default();
        let mut app = with_dictionary(&ctx);
        let connected = app.dictionary_folder.clone();
        app.dictionary_draft = r"C:\Словари\Черновик".into();
        storage::save_recovery(&app.recovery_session()).unwrap();
        app.close_dictionary();
        app.open_dictionary();
        assert_eq!(app.dictionary_draft, connected);
        drop(app);
        assert_eq!(PoetApp::new(&ctx, None).dictionary_folder, connected);
    }

    #[test]
    fn invalid_folder_does_not_interrupt_the_current_dictionary_or_search() {
        let ctx = egui::Context::default();
        let mut app = with_dictionary(&ctx);
        let active = app.lexicon.clone().unwrap();
        let generation = app.search_ticket.load(Relaxed);
        let corrupt = tempfile::tempdir().unwrap();
        std::fs::write(corrupt.path().join(crate::lexicon::RHYMES_FILE), b"broken").unwrap();
        for path in [PathBuf::new(), corrupt.path().to_owned()] {
            app.load_dictionary(&ctx, path, true);
            assert_eq!(app.recovery_session().dictionary_folder, active.source);
            wait_for_dictionary(&mut app);
            assert!(app.dictionary_error.is_some());
            assert!(app.missing_dictionary_error().is_none());
            assert!(Arc::ptr_eq(app.lexicon.as_ref().unwrap(), &active));
            assert_eq!(app.search_ticket.load(Relaxed), generation);
            assert_eq!(app.recovery_session().dictionary_folder, active.source);
        }
        app.close_dictionary();
        assert!(app.dictionary_error.is_none());
    }

    #[test]
    fn failed_first_connection_never_attaches_a_draft_error_to_the_default_path() {
        let ctx = egui::Context::default();
        let mut app = PoetApp::new(&ctx, None);
        let original = app.dictionary_folder.clone();
        let empty = tempfile::tempdir().unwrap();
        app.load_dictionary(&ctx, empty.path().to_owned(), false);
        wait_for_dictionary(&mut app);
        assert!(app.show_dictionary);
        assert_eq!(app.dictionary_draft, empty.path().to_string_lossy());
        assert!(app.dictionary_error.is_some());
        app.close_dictionary();
        assert!(app.missing_dictionary_error().is_some());
        app.open_dictionary();
        assert_eq!(app.dictionary_draft, original);
        assert!(app.dictionary_error.is_none());
    }

    #[test]
    fn only_the_latest_successful_request_can_replace_the_saved_folder() {
        let ctx = egui::Context::default();
        let mut app = with_dictionary(&ctx);
        let old = app.dictionary_folder.clone();
        app.dictionary_ticket = 2;
        app.dictionary_loading = Some("Подключаем".into());
        app.dictionary_draft = "Следующий выбор".into();
        for (ticket, name) in [(1, "Устарел"), (2, "Подключаем")] {
            let lexicon = Arc::new(Lexicon::from_entries(vec![], name.into()));
            app.tx
                .send(Background::Dictionary(ticket, Ok((lexicon, vec![]))))
                .unwrap();
            app.receive_background();
            let expected = if ticket == 1 { &old } else { name };
            assert_eq!(app.recovery_session().dictionary_folder, expected);
            assert_eq!(app.lexicon.as_ref().unwrap().source, expected);
            assert_eq!(app.dictionary_draft, "Следующий выбор");
        }
        assert!(app.autosave_due.is_some());
    }

    #[test]
    #[ignore = "uses the local Rhymes 3 dictionary"]
    fn local_dictionary_connection_survives_restart_and_cache_reload() {
        let ctx = egui::Context::default();
        let mut app = with_dictionary(&ctx);
        let folder = std::env::var_os("POETRHYMER_TEST_DICTIONARY")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("Rhymes 3"))
            .canonicalize()
            .unwrap();
        let path = folder.to_string_lossy().into_owned();
        app.load_dictionary(&ctx, folder, true);
        app.close_dictionary();
        assert_ne!(app.recovery_session().dictionary_folder, path);
        wait_for_dictionary(&mut app);
        assert_eq!(app.dictionary_folder, path);
        let count = app.lexicon.as_ref().unwrap().entries.len();
        assert!(count > 0);
        storage::save_recovery(&app.recovery_session()).unwrap();
        drop(app);

        let mut restored = PoetApp::new(&ctx, None);
        assert_eq!(restored.dictionary_folder, path);
        restored.load_saved_dictionary(&ctx);
        wait_for_dictionary(&mut restored);
        let reloaded = restored.lexicon.unwrap();
        assert!(reloaded.cached);
        assert_eq!(reloaded.entries.len(), count);
        assert_eq!(restored.dictionary_folder, path);
    }
}
