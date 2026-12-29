//! End-to-end fixtures. Only built with --features smoke.
use super::*;

const METER_VERSE: &str = "[Куплет 1]\nМой дя́дя са́мых че́стных пра́вил,\nКогда́ не в шу́тку занемо́г,\nОн уважа́ть себя́ заста́вил\nИ лу́чше вы́думать не мог.\n[Припев]\nМа́ма ма́ма ма́ма ма́ма\n";
const FOCUS_VERSE: &str = "[Куплет 1]\nЗа окном дрожит вода.\nТы спросил меня однажды, сколько капель нужно, чтобы разбудить весь город.\nЯ считала до рассвета.\nА потом сбилась со счёта.\n\n[Припев]\nСлышишь?\nТише, тише.\nДождь идёт по нашей крыше.\n";
const STRESS_VERSE: &str = "[Куплет 1]\nПо́здний ве́чер. Го́род спит.\nТо́лько ветер ше́лестит.\nПод окно́м шумя́т кашта́ны,\nИ вдали́ река́ блести́т.\n\n[Припев]\nСлы́шишь ка́пли по стеклу́?\nЯ совсе́м не сплю.\n";
const COVER_SOURCE: &str = "[Куплет 1]\nГорят в окнах огни,\nНа крыше тает снег.\n\n[Припев]\nСветлая дорога, белая берёза,\nСолнце на ладони, утро в окне.\n\n[Куплет 2]\nПлывут по небу тени,\nГудит ночной трамвай.\n\n[Припев]\nСветлая дорога, белая берёза,\nСолнце на ладони, утро в окне.\n\n[Припев]\nСветлая дорога, белая берёза,\nСолнце на ладони, утро в окне.";
const COVER_INPUT: &str = "Светает за окном,\nВстаёт с реки туман.\n\n[Припев]\nДальний берег манит,\nВетер в поле дышит,\nЧайка над водою,\nСвет на реке.\n\nВдали белеет парус,\nИ берег всё видней.\n\n[Припев]\nДальний берег манит,\nВетер в поле дышит,\nЧайка над водою,\nСвет на реке.";
const FIND_VERSE: &str = "[Куплет 1]\nЗа ветром гналась листва,\nЗа ветром спешили слова.\n";

#[derive(Clone, Copy, PartialEq)]
enum FindWindow {
    Dictionary,
    History,
}

fn find_window() -> Option<FindWindow> {
    std::env::args().find_map(|arg| match arg.as_str() {
        "--smoke-find-dictionary" => Some(FindWindow::Dictionary),
        "--smoke-find-history" => Some(FindWindow::History),
        _ => None,
    })
}

#[derive(Clone, Copy, PartialEq)]
enum Fixture {
    Plain,
    Stress,
    Meter,
}

impl Fixture {
    fn tools(self) -> storage::AnalysisOptions {
        storage::AnalysisOptions {
            stress: self == Self::Stress,
            meter: self == Self::Meter,
            view: if self == Self::Meter {
                storage::MeterView::Syllables
            } else {
                storage::MeterView::Scheme
            },
            ..Default::default()
        }
    }
}

impl PoetApp {
    fn fixture(&mut self, fixture: Fixture) {
        self.switch_tab(EditorTab::Solo);
        self.tools = fixture.tools();
        self.schedule_stress();
    }
}

fn quiet_fixture() -> Option<(Fixture, &'static str, bool)> {
    std::env::args().find_map(|arg| match arg.as_str() {
        "--smoke-focus" => Some((Fixture::Plain, FOCUS_VERSE, true)),
        "--smoke-focus-stress" => Some((Fixture::Stress, STRESS_VERSE, true)),
        "--smoke-focus-meter" => Some((Fixture::Meter, METER_VERSE, true)),
        "--smoke-stress-clean" | "--smoke-stress-help" => {
            Some((Fixture::Stress, STRESS_VERSE, false))
        }
        _ => None,
    })
}

#[derive(Clone, Copy)]
enum Columns {
    Tab(Fixture),
    Wide,
    PinnedMenu,
    NoExact,
    ManualAnchor,
}

impl Columns {
    fn tab(self) -> Fixture {
        match self {
            Self::Tab(tab) => tab,
            _ => Fixture::Plain,
        }
    }
}

fn columns_fixture() -> Option<Columns> {
    std::env::args().find_map(|arg| match arg.as_str() {
        "--smoke-columns-stress" => Some(Columns::Tab(Fixture::Stress)),
        "--smoke-columns-meter" => Some(Columns::Tab(Fixture::Meter)),
        "--smoke-columns-wide" => Some(Columns::Wide),
        "--smoke-menu-pinned" => Some(Columns::PinnedMenu),
        "--smoke-rhymes-no-exact" => Some(Columns::NoExact),
        "--smoke-rhymes-manual" => Some(Columns::ManualAnchor),
        _ => None,
    })
}

fn panel_width(ctx: &egui::Context, name: &str, width: f32) {
    let rect = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(width, 1.0));
    ctx.data_mut(|data| {
        data.insert_persisted(
            egui::Id::new(name),
            egui::containers::panel::PanelState { rect },
        );
    });
}

// Inspect the painted label, including its clip, before requesting the GPU frame.
fn visible_label(
    ctx: &egui::Context,
    layer: egui::LayerId,
    label: &str,
) -> Result<egui::Rect, String> {
    ctx.graphics(|layers| {
        layers.get(layer)?.all_entries().find_map(|entry| {
            let egui::Shape::Text(text) = &entry.shape else {
                return None;
            };
            let rect = text.galley.rect.translate(text.pos.to_vec2());
            (text.galley.text() == label && entry.clip_rect.expand(1.0).contains_rect(rect))
                .then_some(rect)
        })
    })
    .ok_or_else(|| format!("missing or clipped label: {label}"))
}

// Rows at the vertical scroll boundary can be partially visible by design.
// Catch horizontal overflow in the actual painted layers, including popups.
fn check_text_edges(ctx: &egui::Context) -> Result<(), String> {
    let ids = ctx.memory(|m| m.layer_ids().collect::<Vec<_>>());
    let screen = ctx.screen_rect();
    ctx.graphics(|layers| {
        for id in ids {
            let Some(layer) = layers.get(id) else {
                continue;
            };
            for entry in layer.all_entries() {
                let egui::Shape::Text(t) = &entry.shape else {
                    continue;
                };
                let clip = entry.clip_rect.intersect(screen).expand(1.);
                let bounds = t.galley.rect.translate(t.pos.to_vec2());
                let ink = t.galley.mesh_bounds.translate(t.pos.to_vec2());
                if clip.intersects(bounds)
                    && (t.galley.elided
                        || bounds.right().min(ink.right()) > clip.right()
                        || bounds.left().max(ink.left()) < clip.left())
                {
                    return Err(format!(
                        "clipped text {:?} at {bounds:?} in {clip:?}",
                        t.galley.text()
                    ));
                }
            }
        }
        Ok(())
    })
}

fn check_syllable_rows(ctx: &egui::Context, app: &PoetApp) -> Result<(), String> {
    let cell = |id: egui::Id, line: usize, col: usize| {
        ctx.read_response(id.with("inline_meter").with((line, col)))
            .map(|r| r.rect)
            .ok_or_else(|| {
                let active = ctx.read_response(id.with("inline_meter").with((2usize, 4usize)));
                format!(
                    "missing syllable slot {line}/{col}, scroll {}, active {:?}",
                    app.editor_scroll,
                    active.map(|r| r.rect)
                )
            })
    };
    let id = app.poem_editor_id.ok_or("no editor for syllable grid")?;
    let first = cell(id, 1, 0)?;
    let next = cell(id, 2, 0)?;
    if first.left() != next.left() || first.width() != next.width() || next.top() <= first.top() {
        return Err(format!("misaligned syllables {first:?} / {next:?}"));
    }
    let painted = ctx.graphics(|layers| {
        let Some(layer) = layers.get(egui::LayerId::background()) else { return false; };
        layer.all_entries().any(|entry| matches!(&entry.shape,
            egui::Shape::Vec(shapes) if shapes.iter().any(|s| matches!(s, egui::Shape::Rect(r) if r.rect == first && r.fill != egui::Color32::TRANSPARENT))
        ))
    });
    if painted != app.tools.columns() {
        return Err(format!(
            "unexpected syllable background in {:?}",
            app.tools.view
        ));
    }
    // The seven-syllable opening line may wrap, but the next line must
    // immediately follow its final syllable, with no extra plain text row.
    let check_rows = |editor| -> Result<(), String> {
        let last = cell(editor, 1, 6)?;
        let second = cell(editor, 2, 0)?;
        if (last.bottom() - second.top()).abs() > 0.5 {
            return Err(format!(
                "extra row between syllables {last:?} and {second:?}"
            ));
        }
        Ok(())
    };
    check_rows(id)?;
    if app.editor_tab == EditorTab::Cover {
        let source = app.secondary_editor_id();
        check_rows(source)?;
        let wide = std::env::args()
            .any(|arg| arg.starts_with("--smoke-rhythm-cover-") && arg.ends_with("-wide"));
        if wide {
            for editor in [id, source] {
                let last = cell(editor, 5, 13)?;
                let next = cell(editor, 6, 0)?;
                if (last.bottom() - next.top()).abs() > 0.5 {
                    return Err(format!("extra row after long line {last:?} / {next:?}"));
                }
            }
        }
        let last_line = if wide { 6 } else { 3 };
        for line in 1..=last_line {
            let a = cell(id, line, 0)?;
            let b = cell(source, line, 0)?;
            if (a.top() - b.top()).abs() > 0.5
                || (a.width() - b.width()).abs() > 0.01
                || a.intersects(b)
            {
                return Err(format!("unequal cover slots at line {line}: {a:?} / {b:?}"));
            }
        }
    }
    Ok(())
}

fn check_columns(ctx: &egui::Context, app: &PoetApp, case: Columns) -> Result<(), String> {
    let bounds = |name: &str| {
        egui::containers::panel::PanelState::load(ctx, egui::Id::new(name))
            .map(|state| state.rect)
            .ok_or_else(|| format!("missing panel {name}"))
    };
    let left = bounds("outline")?;
    let right = bounds("rhymes")?;
    let tabs = bounds("editor_tools")?;
    let commands = bounds("editor_commands")?;
    let aligned = |a: f32, b: f32| (a - b).abs() <= 1.0;
    if !aligned(left.top(), tabs.top())
        || !aligned(right.top(), tabs.top())
        || !aligned(commands.top(), tabs.bottom())
        || [tabs, commands]
            .iter()
            .any(|bar| !aligned(bar.left(), left.right()) || !aligned(bar.right(), right.left()))
    {
        return Err(format!(
            "misaligned columns: {left:?} {tabs:?} {commands:?} {right:?}"
        ));
    }
    let panel = egui::LayerId::background();
    match case {
        Columns::PinnedMenu => {
            let id = egui::Id::new(MORE_MENU);
            if !app.panels.pin_outline
                || !app.panels.pin_rhymes
                || !ctx.memory(|m| m.is_popup_open(id))
            {
                return Err("expected both panels pinned and More menu open".into());
            }
            let popup = egui::LayerId::new(egui::Order::Foreground, id);
            visible_label(ctx, popup, "Закрепить структуру")?;
            visible_label(ctx, popup, "Закрепить рифмы")?;
        }
        Columns::NoExact => {
            if app.rhyme_mode != core::RhymeMode::Exact
                || app.rhyme_mode.count(&app.candidates) != 0
            {
                return Err("expected no exact rhymes".into());
            }
            visible_label(ctx, panel, "Точных рифм нет.")?;
            visible_label(
                ctx,
                panel,
                &format!("Показать другие ({})", format_count(app.candidates.len())),
            )?;
        }
        Columns::ManualAnchor => {
            let field = ctx
                .read_response("rhyme_anchor".into())
                .ok_or("missing anchor input")?
                .interact_rect;
            let auto = visible_label(ctx, panel, "Авто")?;
            if app.anchor != "душа"
                || app.anchor_line.is_some()
                || !aligned(right.width(), 290.0)
                || !right.contains_rect(auto)
                || field.right() > auto.left()
                || !field.y_range().contains(auto.center().y)
            {
                return Err(format!(
                    "manual anchor layout: {right:?} {field:?} {auto:?}"
                ));
            }
        }
        _ => {}
    }
    Ok(())
}

impl PoetApp {
    pub(super) fn smoke_input(&self, ctx: &egui::Context, input: &mut egui::RawInput) {
        if self.tools.columns()
            && std::env::args().any(|arg| arg == "--smoke-rhythm-cover-columns-hover")
        {
            // Drive egui's virtual pointer only. Leave the desktop mouse in place.
            if self.smoke_stage == 2 && self.smoke_started.elapsed() > Duration::from_millis(260) {
                if let Some(cell) = self.poem_editor_id.and_then(|id| {
                    ctx.read_response(id.with("inline_meter").with((3usize, 2usize)))
                }) {
                    input
                        .events
                        .push(egui::Event::PointerMoved(cell.rect.center()));
                }
            } else {
                input.events.push(egui::Event::PointerGone);
            }
            return;
        }
        if columns_fixture().is_some() {
            input.events.push(egui::Event::PointerGone);
            return;
        }
        // Hidden smoke windows do not receive OS keyboard focus.
        if quiet_fixture().is_none()
            && find_window().is_none()
            && !std::env::args().any(|arg| {
                matches!(
                    arg.as_str(),
                    "--smoke-rhymes-keyboard"
                        | "--smoke-cover"
                        | "--smoke-stress-keyboard"
                        | "--smoke-meter-keyboard"
                        | "--smoke-find-keyboard"
                )
            })
        {
            return;
        }
        input.focused = true;
        let (key, modifiers) = match self.smoke_stage {
            26 => (egui::Key::R, egui::Modifiers::COMMAND),
            28 => (egui::Key::ArrowDown, egui::Modifiers::NONE),
            29 | 38 => (egui::Key::Enter, egui::Modifiers::COMMAND),
            30 => (egui::Key::ArrowRight, egui::Modifiers::NONE),
            33..=35 => (egui::Key::F11, egui::Modifiers::NONE),
            36 => (egui::Key::F, egui::Modifiers::COMMAND),
            37 => {
                input.events.push(egui::Event::Text("ветром".into()));
                return;
            }
            39 => (egui::Key::Enter, egui::Modifiers::NONE),
            41 if find_window() == Some(FindWindow::Dictionary) => {
                input.events.push(egui::Event::Text("черновик".into()));
                return;
            }
            42 | 43 => (egui::Key::Escape, egui::Modifiers::NONE),
            45 => (egui::Key::Enter, egui::Modifiers::NONE),
            46 | 50 | 54 => (egui::Key::Z, egui::Modifiers::COMMAND),
            47 | 51 => (egui::Key::Y, egui::Modifiers::COMMAND),
            48 => {
                input.events.push(egui::Event::Paste("[Проигрыш]".into()));
                return;
            }
            49 => {
                input.events.push(egui::Event::Paste("Бридж:\r\n".into()));
                return;
            }
            53 | 55 => {
                input
                    .events
                    .push(egui::Event::Paste(COVER_INPUT.replace('\n', "\r\n")));
                return;
            }
            _ => return,
        };
        input.events.push(egui::Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers,
        });
        if matches!(key, egui::Key::F11 | egui::Key::Escape) {
            // Release between consecutive key presses.
            input.events.push(egui::Event::Key {
                key,
                physical_key: None,
                pressed: false,
                repeat: false,
                modifiers,
            });
        }
    }

    fn smoke_find_window(&mut self, ctx: &egui::Context) -> Result<(), String> {
        let dictionary = find_window() == Some(FindWindow::Dictionary);
        let start = FIND_VERSE.rfind("ветром").unwrap();
        let hit = start..start + "ветром".len();
        if self.text != FIND_VERSE {
            return Err("input escaped to the poem".into());
        }
        if self.smoke_stage < 43 && self.find.active() != Some(&hit) {
            return Err("search lost its second match".into());
        }
        match self.smoke_stage {
            39 => {
                // Opening an auxiliary window from the menu takes focus off the query.
                ctx.memory_mut(|m| m.stop_text_input());
                if dictionary {
                    self.open_dictionary();
                } else {
                    self.show_history = true;
                    self.history.as_ref().ok_or("missing history")?.catalogue();
                }
            }
            40 => {
                if dictionary {
                    ctx.read_response("dictionary_path".into())
                        .ok_or("missing dictionary field")?
                        .request_focus();
                }
            }
            41 => {
                if self.find.focused(ctx) || !(self.show_dictionary || self.show_history) {
                    return Err("expected window above inactive search".into());
                }
                if !dictionary {
                    visible_label(
                        ctx,
                        egui::LayerId::new(egui::Order::Middle, windows::HISTORY.into()),
                        "Обновить список",
                    )?;
                } else if !self.dictionary_draft.contains("черновик")
                    || self.recovery_session().dictionary_folder
                        != storage::default_dictionary_folder().to_string_lossy()
                {
                    return Err("dictionary draft not edited or saved before connection".into());
                }
            }
            42 => {
                if self.show_dictionary || self.show_history || !self.find.focused(ctx) {
                    return Err("first Esc did not return to the search field".into());
                }
                visible_label(ctx, egui::LayerId::background(), "2 из 2")?;
            }
            43 => {
                let id = self.poem_editor_id.ok_or("missing editor")?;
                let selection = egui::TextEdit::load_state(ctx, id)
                    .and_then(|state| state.cursor.char_range())
                    .ok_or("missing selection after Esc")?;
                if self.find.open
                    || !ctx.memory(|m| m.has_focus(id))
                    || selection.secondary.index != core::byte_to_char(FIND_VERSE, hit.start)
                    || selection.primary.index != core::byte_to_char(FIND_VERSE, hit.end)
                {
                    return Err("second Esc did not select the second match in the editor".into());
                }
                if dictionary {
                    self.open_dictionary();
                    if self.dictionary_draft
                        != storage::default_dictionary_folder().to_string_lossy()
                    {
                        return Err("cancelled dictionary path returned on reopening".into());
                    }
                }
                self.smoke_started = Instant::now();
                self.smoke_stage = 2;
                return Ok(());
            }
            _ => unreachable!(),
        }
        self.smoke_stage += 1;
        ctx.request_repaint();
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
                    || (ctx.theme() == egui::Theme::Light) != expected.session.light_theme
                    || self.saved_text != expected.saved_text
                    || self.saved_cover.as_ref().map(|pair| &pair.left)
                        != expected.saved_original.as_ref()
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
                        saved_original: self.saved_cover.as_ref().map(|pair| pair.left.clone()),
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
                self.tools.meter = true;
                self.compact_rhymes = true;
                self.panels.outline_hidden[EditorTab::Solo as usize] = true;
                self.panels.pin_rhymes = true;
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
                    saved_original: self.saved_cover.as_ref().map(|pair| pair.left.clone()),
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
        if (26..=55).contains(&self.smoke_stage) && ctx.will_discard() {
            return;
        }
        let directory = storage::app_directory().join("tmp/smoke-test");
        let finish = |ctx: &egui::Context, result: Result<(), String>| {
            let _ = std::fs::create_dir_all(&directory);
            let report = match result {
                Ok(()) => {
                    if std::env::args().any(|arg| arg.starts_with("--smoke-rhythm")) {
                        "PASS: editable text, shared analysis controls, meter and screenshot".into()
                    } else if std::env::args().any(|arg| arg == "--smoke-cover") {
                        "PASS: separate UTF-8 files, reopened cover, paired gaps, tag change, new tag across 1:2 lyrics, undo/redo, paste before/after verse tag and screenshot".into()
                    } else if std::env::args().any(|arg| arg == "--smoke-files") {
                        "PASS: opened/recovered file saving, save-as, repeated save and failed write handling".into()
                    } else if std::env::args().any(|arg| arg == "--smoke-dictionary-cache") {
                        "PASS: loaded complete cached dictionary on second launch, search and replace".into()
                    } else if columns_fixture().is_some() {
                        "PASS: three columns, tabs and commands aligned with editor, rhyme results and screenshot".into()
                    } else if let Some(window) = find_window() {
                        let action = match window {
                            FindWindow::Dictionary => "cancel dictionary path and reopen",
                            FindWindow::History => "close history",
                        };
                        format!("PASS: {action}, Esc returns to search, second Esc selects second match")
                    } else if std::env::args().any(|arg| arg == "--smoke-find-keyboard") {
                        "PASS: Ctrl+F, search match, highlight checkbox and Ctrl+Enter in search"
                            .into()
                    } else if std::env::args().any(|arg| {
                        matches!(
                            arg.as_str(),
                            "--smoke-stress-keyboard" | "--smoke-meter-keyboard"
                        )
                    }) {
                        "PASS: Ctrl+Enter, keyboard stress preview without editing and screenshot"
                            .into()
                    } else if let Some((_, _, focus)) = quiet_fixture() {
                        if focus {
                            "PASS: F11 enter, restore, re-enter, pinned panels, tab, text, cursor and screenshot".into()
                        } else {
                            "PASS: manual stress, no unresolved words and screenshot".into()
                        }
                    } else {
                        "PASS: import, search, replace, undo, redo, preview and screenshot".into()
                    }
                }
                Err(e) => format!("FAIL: {e}"),
            };
            let _ = std::fs::write(directory.join("result.txt"), report);
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        };
        if self.light_theme != std::env::var_os("POETRHYMER_TEST_LIGHT").is_some()
            || self.light_theme != (ctx.theme() == egui::Theme::Light)
            || self.light_theme == ctx.style().visuals.dark_mode
        {
            finish(ctx, Err("wrong editor appearance".into()));
            return;
        }
        if self.fonts.warnings.iter().any(Option::is_some) {
            finish(
                ctx,
                Err(format!("font fallback: {:?}", self.fonts.preferences)),
            );
            return;
        }
        if self.smoke_started.elapsed() > Duration::from_secs(60) {
            finish(ctx, Err("test timed out".into()));
            return;
        }
        if self.smoke_stage == 0 && std::env::args().any(|arg| arg == "--smoke-cover") {
            let result = (|| -> Result<(), String> {
                let dir = tempfile::tempdir().map_err(|e| e.to_string())?;
                let txt = dir.path().join("Утренний свет.txt");
                let path = txt.with_extension("cover");
                let original="[Куплет 1]\nГорят в окнах огни,\nНа крыше тает снег.\n[Припев]\nСветлая дорога, белая берёза,\nСолнце на ладони, утро в окне.\n[Куплет 2]\nПлывут по небу тени,\nГудит ночной трамвай.";
                let draft="[Куплет 1]\nСветает за окном,\nВстаёт с реки туман.\n[Припев]\nДальний берег манит,\nВетер в поле дышит,\nЧайка над водою,\nСвет на реке.\n[Куплет 2]\nВдали белеет парус,\nИ берег всё видней.";
                self.replace_document(original.into(), None);
                self.apply_columns(original.into(), draft.into(), true);
                if !self.save_to(txt.clone())
                    || storage::read_text(&txt)? != original
                    || storage::read_text(&path)? != draft
                {
                    return Err("cover files do not match their respective columns".into());
                }
                self.replace_document(String::new(), None);
                self.begin_open(path.clone(), storage::read_text(&path)?);
                self.wait_for_metadata()?;
                if self.cover_texts() != (original, draft)
                    || self.editor_tab != EditorTab::Cover
                    || self.is_dirty()
                {
                    return Err("cover did not reopen both columns".into());
                }
                Ok(())
            })();
            if let Err(error) = result {
                finish(ctx, Err(error));
                return;
            }
            self.smoke_stage = 44;
            ctx.request_repaint();
            return;
        }
        if (44..=51).contains(&self.smoke_stage) {
            // The original is the secondary TextEdit here. Its keyboard
            // shortcuts must undo/redo the entire edit, not just its own gap.
            let (source, draft) = self.cover_texts();
            if self.smoke_stage == 44 {
                let at = core::byte_to_char(source, source.find("[Припев]").unwrap());
                focus_poem_cursor(ctx, cover::original_id(&self.document_id), at);
            } else {
                let tag = if self.smoke_stage >= 48 {
                    "[Проигрыш]"
                } else {
                    "[Припев]"
                };
                let gap = format!("\n\n{tag}");
                if ![source, draft].iter().all(|text| {
                    text.contains(tag) && text.contains(&gap) == (self.smoke_stage != 46)
                }) {
                    finish(
                        ctx,
                        Err(format!(
                            "cover synchronization at stage {}: {source:?} / {draft:?}",
                            self.smoke_stage
                        )),
                    );
                    return;
                }
                if self.smoke_stage == 47 {
                    let at = core::byte_to_char(draft, draft.find(tag).unwrap());
                    tag_menu::select(ctx, self.poem_editor_id.unwrap(), at, tag.chars().count());
                } else if self.smoke_stage == 48 {
                    let at = core::byte_to_char(source, source.find("Солнце на ладони").unwrap());
                    focus_poem_cursor(ctx, cover::original_id(&self.document_id), at);
                } else if self.smoke_stage >= 49 {
                    // The first long line in the original matches two in the cover.
                    let inserted = self.smoke_stage != 50;
                    for (text, lyric) in [(source, "Солнце на ладони"), (draft, "Чайка над водою")]
                    {
                        if text.matches("[Бридж]").count() != usize::from(inserted)
                            || text.contains(&format!("\n[Бридж]\n{lyric}")) != inserted
                        {
                            finish(
                                ctx,
                                Err(format!("new tag at stage {}: {text:?}", self.smoke_stage)),
                            );
                            return;
                        }
                    }
                }
            }
            if self.smoke_stage == 51 {
                let template =
                    formatter::tag_template(COVER_SOURCE).replacen("\n\n[Припев]", "\n[Припев]", 1);
                self.apply_columns(COVER_SOURCE.into(), template, true);
            }
            self.smoke_stage += 1;
            ctx.request_repaint();
            return;
        }
        if (52..=55).contains(&self.smoke_stage) {
            let (original, draft) = self.cover_texts();
            if self.smoke_stage == 52 || self.smoke_stage == 54 {
                if !self.original_is_primary() || formatter::has_lyrics(draft) {
                    finish(ctx, Err("template or undo after paste is incorrect".into()));
                    return;
                }
                let cursor = if self.smoke_stage == 52 {
                    "[Куплет 1]".chars().count()
                } else {
                    0
                };
                focus_poem_cursor(ctx, cover::draft_id(&self.document_id), cursor);
            } else {
                let expected = format!(
                    "[Куплет 1]\n{}\n\n[Припев]\n\n",
                    COVER_INPUT.replace("\n\nВдали", "\n\n[Куплет 2]\nВдали")
                );
                if original != COVER_SOURCE || draft != expected || !self.right_chosen {
                    finish(
                        ctx,
                        Err(format!("paste at stage {}: {draft:?}", self.smoke_stage)),
                    );
                    return;
                }
            }
            if self.smoke_stage == 55 {
                self.smoke_stage = 2;
                self.smoke_started = Instant::now();
            } else {
                self.smoke_stage += 1;
            }
            ctx.request_repaint();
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
            if let Some(mode) = std::env::args().find(|arg| arg.starts_with("--smoke-rhythm")) {
                let draft = "[Куплет 1]\nНа двери висит замок,\nИ погасли огни.\nЯ оставил пару строк,\nТы их утром перечти.\n\n[Припев]\nДо зари, до первых птиц,\nДо последнего огня,\nНе листай пустых страниц,\nПросто выслушай меня.";
                let source = "[Куплет 1]\nУ причала спит паром,\nДогорают фонари.\nМы с тобой ещё поём\nЗа минуту до зари.\n\n[Припев]\nЗа рекой встаёт рассвет,\nУплывают облака.\nТы помашешь мне в ответ\nС незнакомого мостка.";
                let wide = mode.ends_with("-wide");
                if wide {
                    ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(egui::vec2(
                        1810., 1092.,
                    )));
                    let insert = |text: &str, extra: &str| {
                        text.replacen("\n\n", &format!("\n{extra}\n\n"), 1)
                    };
                    self.replace_document(insert(draft, "До зари, до первых птиц я оставил пару строк.\nНе листай пустых страниц, лучше выслушай меня."), None);
                    self.secondary_text = insert(source, "Ветер трогает стекло, за рекой встаёт рассвет.\nСтарый город тихо спит, догорают фонари.");
                } else {
                    self.replace_document(draft.into(), None);
                    self.secondary_text = source.into();
                }
                self.right_chosen = true;
                self.document_title = Some("До зари".into());
                self.saved_title.clone_from(&self.document_title);
                self.tools = storage::AnalysisOptions {
                    stress: mode.contains("stress") || mode.contains("popup"),
                    view: if mode.contains("columns") {
                        storage::MeterView::Columns
                    } else if mode.contains("words") {
                        storage::MeterView::Syllables
                    } else {
                        storage::MeterView::Scheme
                    },
                    ..storage::AnalysisOptions::new_document()
                };
                self.panels.outline_hidden = [true; 4];
                self.panels.rhymes_open = [false; 4];
                self.panels.pin_outline = wide || mode.contains("narrow");
                self.panels.pin_rhymes = wide || mode.contains("narrow");
                if mode.contains("cover") {
                    self.switch_tab(EditorTab::Cover);
                }
                self.requested_cursor = Some(
                    core::byte_to_char(
                        draft,
                        draft
                            .find(if mode.contains("popup") {
                                "замок"
                            } else {
                                "огни"
                            })
                            .unwrap(),
                    ) + 1,
                );
                self.schedule_stress();
                self.smoke_stage = 56;
                ctx.request_repaint();
                return;
            }
            if let Some(case) = columns_fixture() {
                self.fixture(case.tab());
                self.panels.pin_outline = true;
                self.panels.pin_rhymes = true;
                self.chosen = None;
                self.navigate_to(0);
                match case {
                    Columns::Wide => {
                        // Request both maximum widths, even on a narrow screen.
                        panel_width(ctx, "outline", 250.0);
                        panel_width(ctx, "rhymes", 460.0);
                    }
                    Columns::PinnedMenu => {
                        ctx.memory_mut(|m| m.open_popup(egui::Id::new(MORE_MENU)));
                    }
                    Columns::NoExact => {
                        // Keep the real dictionary's lower tiers to simulate an empty exact tier.
                        self.rhyme_mode = core::RhymeMode::Exact;
                        let exact = self.rhyme_mode.count(&self.candidates);
                        self.candidates.drain(..exact);
                    }
                    Columns::ManualAnchor => {
                        panel_width(ctx, "rhymes", 290.0);
                        self.anchor = "душа".into();
                        self.anchor_line = None;
                        self.remember_anchor();
                        self.select_word(self.text.find("фуража").unwrap());
                    }
                    Columns::Tab(_) => {}
                }
                self.set_status("", false);
                self.smoke_started = Instant::now();
                self.smoke_stage = 2;
                ctx.request_repaint();
                return;
            }
            if let Some((tab, verse, focus)) = quiet_fixture() {
                self.replace_document(verse.into(), None);
                self.fixture(tab);
                self.panels.pin_outline = focus;
                self.panels.pin_rhymes = focus;
                if tab == Fixture::Stress {
                    self.stress_marks.push(stress::Mark {
                        start: verse.find("ветер").unwrap(),
                        word: "ветер".into(),
                        vowel: Some(0),
                    });
                }
                self.requested_cursor = Some(15);
                self.smoke_stage = 32;
                ctx.request_repaint();
                return;
            }
            if std::env::args().any(|arg| arg == "--smoke-rhymes-keyboard") {
                let at = core::byte_to_char(&self.text, self.text.find("Заготовил").unwrap());
                focus_poem_cursor(ctx, self.poem_editor_id.unwrap(), at);
                self.auto_rhymes = None;
                self.smoke_stage = 26;
                ctx.request_repaint();
                return;
            }
            if find_window().is_some() {
                self.replace_document(FIND_VERSE.into(), None);
                self.smoke_stage = 31;
                ctx.request_repaint();
                return;
            }
            let meter_keys = std::env::args().any(|arg| {
                matches!(
                    arg.as_str(),
                    "--smoke-meter-keyboard" | "--smoke-find-keyboard"
                )
            });
            if meter_keys || std::env::args().any(|arg| arg == "--smoke-stress-keyboard") {
                self.replace_document(
                    "[Куплет 1]\n…Фыжобряк тихонько дышит,\nОблачённый ветром слышит.\n".into(),
                    None,
                );
                self.fixture(if meter_keys {
                    Fixture::Meter
                } else {
                    Fixture::Stress
                });
                self.navigate_to(self.text.find("Фыжобряк").unwrap());
                self.smoke_stage = 31;
                return;
            }
            if std::env::args().any(|arg| arg == "--smoke-meter") {
                let verse = METER_VERSE;
                self.replace_document(verse.into(), None);
                self.tools.view = if std::env::args().any(|arg| arg == "--smoke-meter-symbols") {
                    storage::MeterView::Scheme
                } else {
                    storage::MeterView::Syllables
                };
                self.tools.meter = true;
                self.meter_line = Some(1);
                self.navigate_to(self.text.find("Когда́").unwrap());
                self.schedule_stress();
                self.smoke_stage = 21;
                return;
            }
            if std::env::args().any(|arg| arg == "--smoke-stress-dictionary") {
                self.replace_document("[Куплет 1]\nИ выходит вместе с нами\n".into(), None);
                self.tools = Fixture::Stress.tools();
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
                self.tools = Fixture::Stress.tools();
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
            if std::env::args().any(|arg| arg == "--smoke-rhymes-loading") {
                self.chosen = None;
                self.candidates.clear();
                self.lexicon = None;
                self.dictionary_loading = Some("Rhymes".into());
                panel_width(ctx, "rhymes", 290.);
            }
            if std::env::args().any(|arg| arg == "--smoke-dictionary-cache") {
                if !self.lexicon.as_ref().is_some_and(|lex| lex.cached) {
                    finish(
                        ctx,
                        Err("expected warm dictionary after first launch".into()),
                    );
                    return;
                }
                self.open_dictionary();
            }
            if std::env::args().any(|arg| arg == "--smoke-updates") {
                self.show_updates = true;
                self.restart_available = true;
                self.update_message = "Обновление установлено.".into();
            }
            if std::env::args().any(|arg| arg == "--smoke-menu") {
                ctx.memory_mut(|m| m.open_popup(egui::Id::new(MORE_MENU)));
            }
            if std::env::args()
                .any(|arg| matches!(arg.as_str(), "--smoke-fonts" | "--smoke-font-list"))
            {
                self.fonts.toggle(ctx);
            }
            self.set_status("Проверено: словарь, поиск, замена, отмена и повтор.", false);
            self.smoke_started = Instant::now();
            self.smoke_stage = 2;
        } else if self.smoke_stage == 56 {
            if self.meter_analysis.is_none()
                || self.history.as_ref().is_some_and(|h| h.pending > 0)
                || (self.editor_tab == EditorTab::Cover
                    && self
                        .secondary_analysis
                        .as_ref()
                        .and_then(|a| a.meter.as_ref())
                        .is_none())
            {
                ctx.request_repaint_after(Duration::from_millis(40));
                return;
            }
            let mut labels = vec![
                "Соло",
                "Кавер",
                "Ударения",
                "Слоги",
                "Размер",
                "Схема",
                "Колонки",
                "По слогам",
            ];
            if self.tools.syllable_rows() {
                labels.push("На");
                if let Err(error) = check_syllable_rows(ctx, self) {
                    finish(ctx, Err(error));
                    return;
                }
            }
            if self.editor_tab == EditorTab::Cover {
                labels.extend(["Оригинал", "Ваш кавер", "7 / 6", "−1"]);
            }
            for label in labels {
                if let Err(error) = visible_label(ctx, egui::LayerId::background(), label) {
                    finish(ctx, Err(error));
                    return;
                }
            }
            if self.editor_tab == EditorTab::Cover {
                let bounds = |title| visible_label(ctx, egui::LayerId::background(), title);
                let check = || -> Result<(), String> {
                    let count = bounds("7 / 6")?;
                    let delta = bounds("−1")?;
                    let difference = bounds("В кавере на 1 слог меньше")?;
                    let history = bounds("История сохранена")?;
                    if count.intersects(delta) || difference.right() + 12. > history.left() {
                        return Err(format!("overlapping counts or status: {count:?} {delta:?} {difference:?} {history:?}"));
                    }
                    Ok(())
                };
                if let Err(error) = check() {
                    finish(ctx, Err(error));
                    return;
                }
            }
            if let Err(error) = check_text_edges(ctx) {
                finish(ctx, Err(error));
                return;
            }
            if std::env::args().any(|arg| arg.contains("rhythm-popup")) {
                self.open_stress_at_cursor(ctx);
            }
            self.smoke_started = Instant::now();
            self.smoke_stage = 2;
            ctx.request_repaint();
        } else if (32..=35).contains(&self.smoke_stage) {
            let (tab, verse, focus) = quiet_fixture().unwrap();
            let active = matches!(self.smoke_stage, 33 | 35);
            let cursor = self
                .poem_editor_id
                .and_then(|id| egui::TextEdit::load_state(ctx, id))
                .and_then(|state| state.cursor.char_range());
            if self.editor_tab != EditorTab::Solo
                || self.tools != tab.tools()
                || self.text != verse
                || self.focus_mode.active != active
                || !cursor
                    .is_some_and(|range| range.primary.index == 15 && range.secondary.index == 15)
                || (focus
                    && (self.outline_visible() == active
                        || self.rhymes_visible() == active
                        || !self.panels.pin_outline
                        || !self.panels.pin_rhymes))
            {
                finish(
                    ctx,
                    Err(format!(
                        "unexpected editor state at stage {}",
                        self.smoke_stage
                    )),
                );
                return;
            }
            if (tab == Fixture::Stress && self.stress_analysis.is_none())
                || (tab == Fixture::Meter && self.meter_analysis.is_none())
            {
                ctx.request_repaint_after(Duration::from_millis(50));
                return;
            }
            if tab == Fixture::Stress {
                let tokens = &self.stress_analysis.as_ref().unwrap().tokens;
                if !tokens.iter().any(|t| t.source == stress::Source::Manual)
                    || tokens.iter().any(|t| {
                        stress::needs_mark(&t.word)
                            && matches!(
                                t.source,
                                stress::Source::Unknown | stress::Source::Ambiguous
                            )
                    })
                {
                    finish(
                        ctx,
                        Err("expected a manual mark and no unresolved words".into()),
                    );
                    return;
                }
            }
            if focus && self.smoke_stage < 35 {
                self.smoke_stage += 1;
            } else {
                if std::env::args().any(|arg| arg == "--smoke-stress-help") {
                    ctx.memory_mut(|m| m.open_popup(egui::Id::new("stress_help_popup")));
                }
                self.smoke_started = Instant::now();
                self.smoke_stage = 2;
            }
        } else if self.smoke_stage == 26 {
            if !self.rhymes_visible() || !self.focus_rhyme {
                finish(ctx, Err("Ctrl+R did not start a search".into()));
                return;
            }
            self.smoke_stage = 27;
        } else if self.smoke_stage == 27 && !self.search_loading && self.search_due.is_none() {
            if self.chosen != Some(0) || self.focused_candidate.is_none() {
                finish(ctx, Err("missing initial keyboard preview".into()));
                return;
            }
            self.smoke_stage = 28;
            ctx.request_repaint();
        } else if self.smoke_stage == 28 {
            if self.chosen != Some(1) || self.text != SAMPLE {
                finish(ctx, Err("ArrowDown did not preview without editing".into()));
                return;
            }
            self.smoke_started = Instant::now();
            self.smoke_stage = 2;
        } else if self.smoke_stage == 31 && find_window().is_some() {
            // Let replace_document place the caret before Ctrl+F takes the focus.
            self.smoke_stage = 36;
            ctx.request_repaint();
        } else if self.smoke_stage == 31
            && self.stress_analysis.is_some()
            && (!self.tools.meter || self.meter_analysis.is_some())
        {
            self.smoke_stage = if std::env::args().any(|arg| arg == "--smoke-find-keyboard") {
                36
            } else {
                29
            };
            ctx.request_repaint();
        } else if matches!(self.smoke_stage, 36 | 37) {
            if !self.find.focused(ctx) {
                finish(ctx, Err("Ctrl+F did not focus search".into()));
                return;
            }
            self.smoke_stage = if self.smoke_stage == 37 && find_window().is_some() {
                39
            } else {
                self.smoke_stage + 1
            };
            ctx.request_repaint();
        } else if (39..=43).contains(&self.smoke_stage) {
            if let Err(error) = self.smoke_find_window(ctx) {
                finish(ctx, Err(error));
                return;
            }
        } else if self.smoke_stage == 38 {
            if self.stress_selected.is_some()
                || !self.tools.meter
                || self
                    .find
                    .active()
                    .and_then(|span| self.text.get(span.clone()))
                    != Some("ветром")
            {
                finish(
                    ctx,
                    Err("Ctrl+Enter interfered with document search".into()),
                );
                return;
            }
            if let Err(error) = visible_label(ctx, egui::LayerId::background(), "Подсветить все")
            {
                finish(ctx, Err(error));
                return;
            }
            self.smoke_started = Instant::now();
            self.smoke_stage = 2;
        } else if self.smoke_stage == 29 {
            if self.stress_selected != self.text.find("Фыжобряк")
                || (std::env::args().any(|arg| arg == "--smoke-meter-keyboard")
                    && !self.tools.meter)
            {
                finish(ctx, Err("Ctrl+Enter missed unknown word".into()));
                return;
            }
            self.smoke_stage = 30;
            ctx.request_repaint();
        } else if self.smoke_stage == 30 {
            let preview = ctx
                .memory(|m| m.focused())
                .and_then(|id| ctx.data(|data| data.get_temp::<usize>(id.with("Фыжобряк"))));
            if preview != Some(1) || self.stress_selected.is_none() || !self.stress_marks.is_empty()
            {
                finish(ctx, Err("ArrowRight should only preview stress".into()));
                return;
            }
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
            if session.meter_overrides != self.meter_overrides || !session.tools.meter {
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
            if session.stress_marks != self.stress_marks || !session.tools.stress {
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
                cover_edit: None,
                cover_position: None,
                secondary_guard: None,
                secondary: Default::default(),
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
            && (!self.tools.stress || self.stress_analysis.is_some())
            && self.smoke_started.elapsed() > Duration::from_millis(400)
        {
            if let Some(case) = columns_fixture() {
                let tab = case.tab();
                if self.search_loading
                    || self.search_due.is_some()
                    || (tab == Fixture::Meter && self.meter_analysis.is_none())
                    || self.editor_scroll > 1.0
                {
                    ctx.request_repaint_after(Duration::from_millis(50));
                    return;
                }
                if self.editor_tab != EditorTab::Solo
                    || self.tools != tab.tools()
                    || !self.outline_visible()
                    || !self.rhymes_visible()
                    || self.candidates.is_empty()
                    || !self
                        .selection
                        .as_ref()
                        .is_some_and(|word| word.word == "фуража")
                {
                    finish(ctx, Err("missing column or rhyme results".into()));
                    return;
                }
                if let Err(error) = check_columns(ctx, self, case) {
                    finish(ctx, Err(error));
                    return;
                }
            }
            if std::env::args().any(|arg| arg == "--smoke-rhymes-loading") {
                if let Err(e) = visible_label(
                    ctx,
                    egui::LayerId::background(),
                    "Подготавливаем словарь Rhymes…",
                ) {
                    finish(ctx, Err(e));
                    return;
                }
            }
            if std::env::args().any(|arg| arg == "--smoke-font-list") {
                if self.fonts.families().is_empty() {
                    ctx.request_repaint_after(Duration::from_millis(20));
                    return;
                }
                if !self.fonts.samples_ready() {
                    ctx.request_repaint_after(Duration::from_millis(20));
                    return;
                }
                if self.fonts.families().iter().any(|s| {
                    s.eq_ignore_ascii_case(storage::OPEN_DYSLEXIC)
                        || matches!(s.as_str(), "Symbol" | "Wingdings" | "Webdings")
                }) {
                    finish(ctx, Err("invalid system font list".into()));
                    return;
                }
                let Some(popup) = ctx.memory(|m| {
                    m.layer_ids().find(|layer| {
                        layer.order == egui::Order::Foreground && m.is_popup_open(layer.id)
                    })
                }) else {
                    finish(ctx, Err("missing font popup".into()));
                    return;
                };
                let prefs = &self.fonts.preferences;
                let search_visible = visible_label(ctx, popup, "Найти шрифт").is_ok();
                if self.fonts.search_focused(ctx) == prefs.reading_mode
                    || search_visible == prefs.reading_mode
                {
                    finish(
                        ctx,
                        Err("font search visibility or focus does not match the mode".into()),
                    );
                    return;
                }
                if prefs.reading_mode {
                    let normal = if std::env::var_os("POETRHYMER_TEST_UI_PICKER").is_some() {
                        &prefs.interface
                    } else {
                        &prefs.verse
                    };
                    let footer = format!("Обычный шрифт · {normal}");
                    for label in storage::ReadingFont::SPECIAL
                        .map(|font| font.name(""))
                        .into_iter()
                        .chain([footer.as_str()])
                    {
                        if let Err(e) = visible_label(ctx, popup, label) {
                            finish(ctx, Err(e));
                            return;
                        }
                    }
                }
            }
            if std::env::args().any(|arg| arg == "--smoke-fonts") {
                if !self.fonts.samples_ready() {
                    ctx.request_repaint_after(Duration::from_millis(20));
                    return;
                }
                let window = egui::LayerId::new(egui::Order::Middle, windows::FONTS.into());
                let prefs = &self.fonts.preferences;
                for label in [
                    "У меня дислексия",
                    "Для стихов",
                    "Для интерфейса",
                    "По умолчанию",
                    "Готово",
                    prefs.verse_face(),
                    prefs.interface_face(),
                ] {
                    if let Err(error) = visible_label(ctx, window, label) {
                        finish(ctx, Err(error));
                        return;
                    }
                }
            }
            if ctx.will_discard() {
                return;
            }
            if std::env::args().any(|arg| arg == "--smoke-preview") {
                if let Err(e) = visible_label(ctx, egui::LayerId::background(), "багажа") {
                    finish(ctx, Err(e));
                    return;
                }
            }
            if let Err(e) = check_text_edges(ctx) {
                finish(ctx, Err(e));
                return;
            }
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
