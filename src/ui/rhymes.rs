//! Rhyme selection, optional search controls, and the replacement preview.
use super::*;
use egui::{Key, Modifiers};

const PAGE: usize = 100;

impl PoetApp {
    pub(super) fn rhyme_had_focus(&self, ctx: &egui::Context) -> bool {
        self.rhymes_visible()
            && ctx.memory(|m| {
                m.had_focus_last_frame("rhyme_anchor".into())
                    || self
                        .focused_rhyme_action
                        .is_some_and(|id| m.had_focus_last_frame(id))
                    || self
                        .focused_candidate
                        .is_some_and(|(id, _)| m.had_focus_last_frame(id))
            })
    }

    pub(super) fn rhyme_shortcuts(&mut self, ctx: &egui::Context) {
        let Some(editor) = self.poem_editor_id else {
            return;
        };
        if self.stress_selected.is_some() || ctx.memory(|m| m.any_popup_open()) {
            self.focus_rhyme = false;
            return;
        }
        let anchor = egui::Id::new("rhyme_anchor");
        if ctx.memory(|m| m.has_focus(editor))
            && ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::R))
        {
            let Some(cursor) =
                egui::TextEdit::load_state(ctx, editor).and_then(|state| state.cursor.char_range())
            else {
                return;
            };
            let byte = core::char_to_byte(&self.text, cursor.primary.index);
            let Some(at) = self
                .parsed
                .iter()
                .find(|line| line.span.start <= byte && byte <= line.span.end)
                .and_then(|line| line.last_word.as_ref())
                .map(|span| span.start)
            else {
                self.set_status(
                    "В этой строке нет слова для замены. Выберите строку стихотворения.",
                    true,
                );
                return;
            };
            self.select_word(at);
            ctx.memory_mut(|m| m.request_focus(anchor));
            self.focus_rhyme = !self.anchor.trim().is_empty();
            return;
        }
        // Escape clears egui focus before the frame starts. Restore the original
        // text cursor only if the key came from the anchor, its actions or a search result.
        if self.rhyme_had_focus(ctx)
            && ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape))
        {
            self.focus_rhyme = false;
            self.focused_candidate = None;
            self.chosen = None;
            ctx.memory_mut(|m| m.request_focus(editor));
            return;
        }
        self.focused_candidate = self
            .focused_candidate
            .filter(|(id, _)| ctx.memory(|m| m.has_focus(*id)));
        if !self.rhymes_visible() {
            self.focus_rhyme = false;
        } else if ctx.memory(|m| m.has_focus(anchor)) {
            if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter)) {
                self.focus_rhyme = !self.anchor.trim().is_empty();
            }
        } else if let Some((_, index)) = self.focused_candidate {
            let count = self.rhyme_mode.count(&self.candidates);
            let pressed = |key| ctx.input_mut(|i| i.consume_key(Modifiers::NONE, key));
            if index >= count {
                return;
            }
            let next = if pressed(Key::ArrowUp) {
                index.saturating_sub(1)
            } else if pressed(Key::ArrowDown) {
                (index + 1).min(count - 1)
            } else if pressed(Key::Enter) {
                if self.chosen == Some(index) {
                    self.apply_candidate();
                    return;
                }
                index
            } else {
                return;
            };
            self.chosen = Some(next);
            self.focus_rhyme = true;
        } else {
            self.focus_rhyme = false;
        }
    }

    pub(super) fn rhyme_panel(&mut self, ctx: &egui::Context) {
        let colors = colors_for(ctx);
        self.focused_rhyme_action = None;
        let left_slot = if !self.focus_mode.active && !self.outline_visible() {
            chrome::outline_slot(ctx)
        } else {
            0.0
        };
        let max_width = (ctx.available_rect().width() - left_slot - chrome::MIN_EDITOR_WIDTH)
            .clamp(290.0, 460.0);
        egui::SidePanel::right("rhymes")
            .default_width(335.0)
            .width_range(290.0..=max_width)
            .frame(egui::Frame::new().fill(colors.panel))
            .show(ctx, |ui| {
                let mut column = self.side_column(ui, chrome::Side::Right, 16.0);
                let ui = &mut column;
                if ui.available_height() < 610. {
                    ui.spacing_mut().item_spacing.y = 3.;
                }
                if self.focus_mode.active {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("Рифмы").font(fonts::heading(22.0)));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.button("Закрыть · Esc").clicked() {
                                self.close_focus_rhymes(ctx);
                            }
                        });
                    });
                    ui.separator();
                }
                if self.selection.is_none() {
                    self.empty_rhymes(ui);
                    return;
                }
                if self.focus_rhyme && self.rhyme_mode.count(&self.candidates) > 0 {
                    self.chosen.get_or_insert(self.rhyme_page * PAGE);
                    self.reveal_candidate = true;
                }
                // Keep the results and the replacement action reachable even if both
                // settings groups are expanded or the selected word wraps.
                let reserve = if self.chosen.is_some() { 340.0 } else { 205.0 };
                egui::ScrollArea::vertical()
                    .id_salt("rhyme_settings")
                    .max_height((ui.available_height() - reserve).max(120.0))
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = ui.spacing().item_spacing.y.min(4.0);
                        self.rhyme_settings(ui);
                    });
                ui.separator();
                // Keep result IDs stable as the empty-state button becomes a count.
                ui.push_id("rhyme_status", |ui| self.rhyme_status(ui));
                self.rhyme_results(ui, ctx);
            });
    }

    fn empty_rhymes(&mut self, ui: &mut egui::Ui) {
        let colors = palette(ui);
        if self.missing_dictionary_error().is_some() {
            ui.label("Для подбора рифм подключите словарь Rhymes 3.");
            if ui.button("Подключить словарь").clicked() {
                self.open_dictionary();
            }
        } else if self.editor_tab == EditorTab::Stress {
            ui.label(RichText::new("Для рифмы нажмите Ctrl+R в нужной строке. Щелчок по слову здесь открывает выбор ударения.").color(colors.muted));
            if ui.button("Открыть форматирование").clicked() {
                self.switch_tab(EditorTab::Format);
            }
        } else {
            ui.label(
                RichText::new("Нажмите на последнее слово строки или поставьте курсор в строку и нажмите Ctrl+R.")
                    .color(colors.muted),
            );
        }
    }

    fn rhyme_settings(&mut self, ui: &mut egui::Ui) {
        let colors = palette(ui);
        let Some(selection) = &self.selection else {
            return;
        };
        let line = selection.line;
        let numbers = core::verse_numbers(&self.text, &self.parsed);
        replacement_heading(ui, &selection.word);
        let syllables = self.parsed.get(line).map_or(0, |line| line.syllables);
        let location = core::line_label(&numbers, line);
        let word = core::syllables(&selection.word);
        let details = format!("{location}    Слоги в слове · {word}    в строке · {syllables}");
        let details = if ui
            .painter()
            .layout_no_wrap(details.clone(), FontId::proportional(12.0), colors.muted)
            .size()
            .x
            > ui.available_width()
        {
            format!("{location}\nСлогов в слове {word}, в строке {syllables}")
        } else {
            details
        };
        ui.label(RichText::new(details).color(colors.muted).size(12.0));
        ui.add_space(4.0);

        self.anchor_controls(ui);
        egui::CollapsingHeader::new("Строка и ударение")
            .show_unindented(ui, |ui| self.anchor_details(ui, &numbers, line));
        egui::CollapsingHeader::new("Фильтры").show_unindented(ui, |ui| self.rhyme_filters(ui));
        self.active_rhyme_filters(ui);
    }

    pub(super) fn anchor_controls(&mut self, ui: &mut egui::Ui) {
        let colors = palette(ui);
        let Some(selection) = &self.selection else {
            return;
        };
        let line = selection.line;
        let has_suggestion = selection.suggested_anchor.is_some();
        let can_restore = self.rhyme_links.iter().any(|link| link.target == line)
            || (self.anchor.trim().is_empty() && has_suggestion);
        let caption = RichText::new("Рифма к слову").text_style(egui::TextStyle::Button);
        let measure = |s: &str| {
            ui.painter()
                .layout_no_wrap(
                    s.into(),
                    egui::TextStyle::Button.resolve(ui.style()),
                    colors.ink,
                )
                .size()
                .x
        };
        let gap = ui.spacing().item_spacing.x;
        let padding = 2.0 * ui.spacing().button_padding.x;
        let reserved = padding
            + if can_restore {
                measure("Авто") + gap + padding
            } else {
                0.0
            };
        // Keep a usable text field next to Auto, even with a broad UI face.
        let stacked =
            reserved + measure("Рифма к слову") + gap + measure("спеша") > ui.available_width();
        let above = stacked.then(|| ui.label(caption.clone()));
        baseline::controls(ui, false, |ui| {
            let label = above.unwrap_or_else(|| ui.label(caption));
            let width = ui.available_width() - reserved;
            // TextEdit defaults to bottom alignment, while the adjacent controls use center.
            let mut layout = |ui: &egui::Ui, text: &str, _: f32| {
                let font = egui::TextStyle::Button.resolve(ui.style());
                let mut job =
                    egui::text::LayoutJob::simple_singleline(text.into(), font, colors.ink);
                job.sections[0].format.valign = egui::Align::Center;
                ui.painter().layout_job(job)
            };
            let field = singleline_input(ui, &mut self.anchor)
                .id("rhyme_anchor".into())
                .layouter(&mut layout)
                .desired_width(width)
                .hint_text(if width < 125.0 {
                    "Слово"
                } else {
                    "Например, спеша"
                })
                .show(ui);
            if field.response.gained_focus() {
                field.response.scroll_to_me(None);
            }
            if field.response.labelled_by(label.id).changed() {
                self.anchor_line = None;
                self.remember_anchor();
                self.schedule_search();
                if can_restore != (has_suggestion || !self.anchor.trim().is_empty()) {
                    ui.ctx()
                        .request_discard("Resize the input with its Auto button");
                }
            }
            // Overlay the accent without changing the editable buffer. Both the
            // lexicon and saved marks count vowels from zero, not characters.
            if let Some(glyph) = self.inferred_anchor_stress().and_then(|vowel| {
                field
                    .galley
                    .rows
                    .iter()
                    .flat_map(|row| &row.glyphs)
                    .filter(|g| stress::is_vowel(g.chr))
                    .nth(vowel)
            }) {
                let x = field.galley_pos.x + glyph.pos.x + glyph.advance_width * 0.5;
                let y = field.galley_pos.y + 4.0;
                ui.painter()
                    .with_clip_rect(field.text_clip_rect)
                    .line_segment(
                        [egui::pos2(x - 1.0, y), egui::pos2(x + 2.0, y - 3.0)],
                        Stroke::new(1.4_f32, colors.accent),
                    );
            }
            if can_restore {
                let auto = ui
                    .button("Авто")
                    .on_hover_text("Вернуть автоматический выбор опорного слова для этой строки");
                if auto.has_focus() {
                    self.focused_rhyme_action = Some(auto.id);
                }
                if auto.clicked() {
                    self.forget_anchor(line);
                    self.use_suggested_anchor();
                    self.schedule_search();
                    ui.memory_mut(|m| m.request_focus("rhyme_anchor".into()));
                    ui.ctx()
                        .request_discard("Restore the suggested anchor and input width");
                }
            }
        });
    }

    fn inferred_anchor_stress(&self) -> Option<usize> {
        let word = self.anchor.trim();
        if core::explicit_stress(word).is_some() || !stress::needs_mark(word) {
            return None;
        }
        saved_anchor_stress(&self.text, self.anchor_line, word, &self.stress_marks).or_else(|| {
            match self
                .lexicon
                .as_ref()?
                .stresses(&word.to_lowercase())
                .as_slice()
            {
                [vowel] if *vowel < core::syllables(word) => Some(*vowel),
                _ => None,
            }
        })
    }

    fn anchor_details(&mut self, ui: &mut egui::Ui, numbers: &[Option<usize>], target: usize) {
        let colors = palette(ui);
        let manual = self.rhyme_links.iter().any(|link| link.target == target);
        if manual {
            ui.label("Опора выбрана вручную");
        } else if self.anchor_line.is_some() {
            ui.label("Предложенная опора");
        }
        let mut anchor_choice = None;
        egui::ComboBox::from_id_salt("anchor_line")
            .width(ui.available_width() - 8.0)
            .selected_text(
                self.anchor_line
                    .map(|line| format!("Из {}", core::line_label(numbers, line)))
                    .unwrap_or_else(|| "Выбрать строку-опору".into()),
            )
            .show_ui(ui, |ui| {
                for line in self.parsed.iter() {
                    if line.index == target {
                        continue;
                    }
                    if let Some(span) = &line.last_word {
                        let word = &self.text[span.clone()];
                        let title = format!("{} · {}", core::line_label(numbers, line.index), word);
                        if ui
                            .selectable_label(self.anchor_line == Some(line.index), title)
                            .clicked()
                        {
                            anchor_choice = Some((line.index, word.to_owned()));
                        }
                    }
                }
            });
        if let Some((line, word)) = anchor_choice {
            self.anchor_line = Some(line);
            self.anchor = word;
            self.remember_anchor();
            self.schedule_search();
        }
        if let Some(line) = self.anchor_line.and_then(|index| self.parsed.get(index)) {
            ui.label(
                RichText::new(self.text[line.span.clone()].trim())
                    .small()
                    .color(colors.muted),
            );
        }
        let unaccented = stress::clean(&self.anchor);
        if stress::needs_mark(&unaccented) {
            let selected = core::explicit_stress(&self.anchor).or_else(|| {
                saved_anchor_stress(
                    &self.text,
                    self.anchor_line,
                    self.anchor.trim(),
                    &self.stress_marks,
                )
            });
            let known = stress::dictionary_choices(&unaccented, self.lexicon.as_deref());
            let suggested = dictionary_stress_row(ui, &unaccented, &known, selected);
            let (_, manual) = manual_stress_row(ui, &unaccented, selected);
            if let Some(stress) = manual.or(suggested) {
                self.anchor = core::with_stress(&unaccented, stress);
                self.remember_anchor();
                self.schedule_search();
            }
        }
    }

    fn rhyme_filters(&mut self, ui: &mut egui::Ui) {
        let mut filter_changed = false;
        baseline::controls(ui, false, |ui| {
            filter_changed |= panel_checkbox(ui, &mut self.match_syllables, "Слогов в слове")
                .on_hover_text(
                    "Число слогов в варианте замены. Изначально берётся из заменяемого слова.",
                )
                .changed();
            filter_changed |= ui
                .add_enabled(
                    self.match_syllables,
                    egui::DragValue::new(&mut self.syllable_count).range(1..=20),
                )
                .changed();
        });
        egui::ComboBox::from_id_salt("part_of_speech")
            .width(ui.available_width() - 8.0)
            .selected_text(if self.part_of_speech.is_empty() {
                "Любая часть речи"
            } else {
                &self.part_of_speech
            })
            .show_ui(ui, |ui| {
                filter_changed |= ui
                    .selectable_value(&mut self.part_of_speech, String::new(), "Любая часть речи")
                    .changed();
                for part in &self.parts_of_speech {
                    filter_changed |= ui
                        .selectable_value(&mut self.part_of_speech, part.clone(), part)
                        .changed();
                }
            });
        egui::ComboBox::from_id_salt("rhyme_quality")
            .width(ui.available_width() - 8.0)
            .selected_text(self.rhyme_mode.label())
            .show_ui(ui, |ui| {
                for mode in core::RhymeMode::MODES {
                    if ui.selectable_label(mode == self.rhyme_mode, mode.label()).clicked() {
                        self.set_rhyme_mode(mode);
                    }
                }
            })
            .response
            .on_hover_text(
                "«Наилучшие рифмы» показывают лучшие доступные созвучия. Если точных мало, добавляются богатые. При одинаковом качестве выше стоят более частые слова.",
            );
        if filter_changed {
            self.schedule_search();
        }
    }

    fn set_rhyme_mode(&mut self, mode: core::RhymeMode) {
        if self.rhyme_mode != mode {
            self.rhyme_mode = mode;
            self.chosen = None;
            self.rhyme_page = 0;
        }
    }

    fn active_rhyme_filters(&mut self, ui: &mut egui::Ui) {
        let colors = palette(ui);
        let mut labels = Vec::new();
        if self.match_syllables {
            labels.push(format!("{} сл.", self.syllable_count));
        }
        if !self.part_of_speech.is_empty() {
            labels.push(self.part_of_speech.clone());
        }
        if self.rhyme_mode != core::RhymeMode::Best {
            labels.push(self.rhyme_mode.label().to_owned());
        }
        if labels.is_empty() {
            return;
        }
        ui.horizontal_wrapped(|ui| {
            ui.label(
                RichText::new(labels.join(" · "))
                    .color(colors.accent)
                    .small(),
            );
            if ui
                .small_button("Сбросить")
                .on_hover_text("Сбросить фильтры рифм")
                .clicked()
            {
                self.set_rhyme_mode(core::RhymeMode::Best);
                if self.match_syllables || !self.part_of_speech.is_empty() {
                    self.match_syllables = false;
                    self.part_of_speech.clear();
                    self.schedule_search();
                }
            }
        });
    }

    fn rhyme_status(&mut self, ui: &mut egui::Ui) {
        let colors = palette(ui);
        let visible_count = self.rhyme_mode.count(&self.candidates);
        if self.dictionary_loading.is_some() && self.lexicon.is_none() {
            ui.horizontal_top(|ui| {
                ui.spinner();
                ui.add(egui::Label::new("Подготавливаем словарь Rhymes…").wrap());
            });
        } else if self.missing_dictionary_error().is_some() {
            ui.colored_label(colors.error, "Словарь не подключён");
            if ui.button("Подключить словарь").clicked() {
                self.open_dictionary();
            }
        } else if self.anchor.trim().is_empty() {
            ui.label(RichText::new("Выберите строку-опору или введите слово.").color(colors.muted));
        } else if self.search_loading || self.search_due.is_some() {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.add(egui::Label::new("Ищем созвучия…").wrap());
            });
        } else if self.candidates.is_empty() {
            let hint = if self.match_syllables || !self.part_of_speech.is_empty() {
                "По этим фильтрам рифм нет. Измените число слогов или часть речи."
            } else {
                "Созвучий нет. Проверьте ударение или выберите другое опорное слово."
            };
            ui.colored_label(colors.muted, hint);
        } else if visible_count == 0 {
            let message = match self.rhyme_mode {
                core::RhymeMode::Exact => "Точных рифм нет.",
                core::RhymeMode::Rich => "Точных и богатых рифм нет.",
                _ => "Рифм выбранного качества нет.",
            };
            ui.colored_label(colors.muted, message);
            let others = ui.button(format!(
                "Показать другие ({})",
                format_count(self.candidates.len())
            ));
            if std::mem::take(&mut self.focus_rhyme) {
                others.request_focus();
            }
            if others.has_focus() {
                self.focused_rhyme_action = Some(others.id);
            }
            if others.clicked() {
                self.set_rhyme_mode(core::RhymeMode::All);
                // Continue the Ctrl+R flow with a preview. Opening the list never edits the poem.
                if others.has_focus() {
                    self.chosen = Some(0);
                    self.reveal_candidate = true;
                    self.focus_rhyme = true;
                }
                ui.ctx()
                    .request_discard("Refresh quality filter and results");
            }
        } else {
            let exact = core::RhymeMode::Exact.count(&self.candidates);
            if rhyme_counts(ui, visible_count, exact, self.candidates.len()) {
                self.set_rhyme_mode(core::RhymeMode::All);
            }
        }
    }

    pub(super) fn rhyme_results(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let colors = palette(ui);
        let total = self.rhyme_mode.count(&self.candidates);
        if total == 0 {
            return;
        }
        let old_view = self.compact_rhymes;
        ui.horizontal(|ui| {
            ui.selectable_value(&mut self.compact_rhymes, false, "Список");
            ui.selectable_value(&mut self.compact_rhymes, true, "Компактно")
                .on_hover_text("Плотный массив слов с переносом по ширине панели");
        });
        if old_view != self.compact_rhymes {
            self.autosave_due = Some(Instant::now() + Duration::from_millis(800));
            self.reveal_candidate = true;
        }
        let pages = total.div_ceil(PAGE);
        if self.reveal_candidate {
            if let Some(i) = self.chosen {
                self.rhyme_page = i / PAGE;
            }
        }
        self.rhyme_page = self.rhyme_page.min(pages - 1);
        // Reserve the actual footer before drawing the scrollable result list.
        if pages > 1 || self.chosen.is_some() {
            egui::TopBottomPanel::bottom("rhyme_preview_footer")
                .resizable(false)
                .frame(
                    egui::Frame::new()
                        .fill(ui.visuals().panel_fill)
                        .inner_margin(egui::Margin::symmetric(0, 8)),
                )
                .show_separator_line(true)
                .show_inside(ui, |ui| {
                    if pages > 1 {
                        self.page_controls(ui, pages);
                    }
                    if let Some(preview) = self.rhyme_preview() {
                        if pages > 1 {
                            ui.separator();
                        }
                        let hint = if self.focus_rhyme || self.focused_candidate.is_some() {
                            "↑ ↓ выбрать · Enter заменить · Esc в текст"
                        } else {
                            "ПРЕДПРОСМОТР"
                        };
                        ui.label(RichText::new(hint).size(12.0).color(colors.muted));
                        // The footer initially has the height of the pager alone.
                        // Measure the whole preview up to its cap on that first
                        // pass, then shrink to the text's actual height.
                        const PREVIEW_LIMIT: f32 = 60.0;
                        egui::ScrollArea::vertical()
                            .id_salt("rhyme_preview_text")
                            .max_height(PREVIEW_LIMIT)
                            .min_scrolled_height(PREVIEW_LIMIT)
                            .auto_shrink([false, true])
                            .show(ui, |ui| {
                                ui.label(
                                    RichText::new(&preview)
                                        .font(fonts::verse_detail(17.0))
                                        .color(colors.accent),
                                );
                            });
                        if ui
                            .add_sized(
                                [ui.available_width(), baseline::button_height(ui)],
                                egui::Button::new("Заменить слово").fill(colors.replace_fill),
                            )
                            .clicked()
                        {
                            self.apply_candidate();
                        }
                    }
                });
        }
        if self.candidates.is_empty() {
            return;
        }
        let start = self.rhyme_page * PAGE;
        let end = (start + PAGE).min(total);
        let compact = self.compact_rhymes;
        // The measured preview can shrink the results viewport on the next
        // frame. Reposition once after resizing, then allow free scrolling.
        let viewport = ui.available_size();
        let key = ui.make_persistent_id("rhyme_results_viewport");
        let resized = ui.data_mut(|data| {
            let previous = data.get_temp::<egui::Vec2>(key);
            data.insert_temp(key, viewport);
            previous != Some(viewport)
        });
        let reveal = std::mem::take(&mut self.reveal_candidate) || resized;
        egui::ScrollArea::vertical()
            .id_salt((
                "rhyme_results",
                compact,
                self.rhyme_page,
                self.rhyme_mode.label(),
                self.search_ticket.load(Relaxed),
            ))
            .animated(false)
            .auto_shrink([false, false])
            .min_scrolled_height(0.0)
            .max_height(ui.available_height().max(1.0))
            .show(ui, |ui| {
                let mut render = |ui: &mut egui::Ui| {
                    for index in start..end {
                        let candidate = &self.candidates[index];
                        let selected = self.chosen == Some(index);
                        let response = rhyme_button(ui, candidate, compact, selected)
                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                            .on_hover_text(format!(
                                "{} · {} слогов · {}\n{} рифма · частотный код {} (0 — самые частые)",
                                candidate.stressed,
                                candidate.syllables,
                                candidate.part_of_speech,
                                core::Quality::of(candidate.score).label(),
                                candidate.frequency
                            ));
                        if selected && reveal {
                            if std::mem::take(&mut self.focus_rhyme) {
                                response.request_focus();
                            }
                            let clip = ui.clip_rect();
                            // In a two-row viewport, centering cuts both neighbours.
                            let align = if !compact && clip.height() < 3. * response.rect.height() {
                                egui::Align::TOP
                            } else {
                                egui::Align::Center
                            };
                            response.scroll_to_me(Some(align));
                            if !clip.contains_rect(response.rect) {
                                ctx.request_discard("Reveal the selected rhyme before painting");
                            }
                        }
                        if response.has_focus() {
                            self.focused_candidate = Some((response.id, index));
                            if response.gained_focus() {
                                ctx.request_discard("Install result navigation before the next key");
                                response.scroll_to_me(None);
                            }
                            ctx.memory_mut(|m| m.set_focus_lock_filter(response.id, egui::EventFilter {
                                vertical_arrows: true,
                                ..Default::default()
                            }));
                        }
                        ctx.accesskit_node_builder(response.id, |node| {
                            node.set_label(format!("{} · {} рифма · слогов {}", candidate.stressed,
                                core::Quality::of(candidate.score).label(), candidate.syllables));
                            node.set_toggled(if selected { egui::accesskit::Toggled::True } else { egui::accesskit::Toggled::False });
                            if selected {
                                if let Some(preview) = self.rhyme_preview() {
                                    node.set_description(format!("{preview}. Enter для замены, Esc для возврата в текст."));
                                }
                            }
                        });
                        if response.clicked() {
                            self.chosen = Some(index);
                            self.reveal_candidate = true;
                            ctx.request_repaint();
                        }
                    }
                };
                if compact {
                    ui.scope(|ui| {
                        ui.spacing_mut().item_spacing = egui::vec2(4.0, 4.0);
                        ui.horizontal_wrapped(&mut render);
                    });
                } else {
                    ui.spacing_mut().item_spacing.y = ui.spacing().item_spacing.y.min(3.);
                    ui.spacing_mut().button_padding.y = ui.spacing().button_padding.y.min(5.);
                    render(ui);
                }
            });
    }

    fn page_controls(&mut self, ui: &mut egui::Ui, pages: usize) {
        baseline::controls(ui, false, |ui| {
            if ui.available_width() < 300.0 {
                ui.spacing_mut().button_padding.x = 6.0;
                ui.spacing_mut().item_spacing.x = 4.0;
            }
            let mut page = self.rhyme_page + 1;
            if ui
                .add_enabled(page > 1, egui::Button::new("Назад"))
                .clicked()
            {
                page -= 1;
            }
            ui.add(egui::DragValue::new(&mut page).range(1..=pages))
                .on_hover_text("Номер страницы");
            ui.label(RichText::new(format!("из {pages}")).text_style(egui::TextStyle::Button));
            if ui
                .add_enabled(page < pages, egui::Button::new("Далее"))
                .clicked()
            {
                page += 1;
            }
            if page != self.rhyme_page + 1 {
                self.rhyme_page = page - 1;
                self.chosen = None;
            }
        });
    }

    fn rhyme_preview(&self) -> Option<String> {
        let candidate = self.candidates.get(self.chosen?)?;
        let selection = self.selection.as_ref()?;
        let line = &self.parsed.get(selection.line)?.span;
        let span = selection.span.start.checked_sub(line.start)?
            ..selection.span.end.checked_sub(line.start)?;
        core::replace_word(
            self.text.get(line.clone())?,
            span,
            replacement_spelling(&selection.word, candidate),
        )
        .ok()
        .map(|text| text.trim().to_owned())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inferred_stress_follows_the_anchor_occurrence_and_respects_manual_input() {
        let mut app = PoetApp::new(&egui::Context::default(), None);
        app.lexicon = Some(Arc::new(Lexicon::from_entries(
            [("кружки", 0), ("кружки", 1), ("спеша", 1)]
                .into_iter()
                .map(|(word, stress)| crate::lexicon::Entry {
                    word: word.into(),
                    stress,
                    part_of_speech: "",
                })
                .collect(),
            "fixture".into(),
        )));
        app.text = "Чая из кружки.\nТанцы и кружки.".into();
        app.stress_marks = vec![stress::Mark {
            start: app.text.find("кружки").unwrap(),
            word: "кружки".into(),
            vowel: Some(0),
        }];
        app.anchor = "кружки".into();
        app.anchor_line = Some(0);
        assert_eq!(app.inferred_anchor_stress(), Some(0));
        app.anchor_line = Some(1);
        assert_eq!(app.inferred_anchor_stress(), None);
        app.anchor_line = None;
        assert_eq!(app.inferred_anchor_stress(), None);
        app.anchor = "Спеша".into();
        assert_eq!(app.inferred_anchor_stress(), Some(1));
        app.anchor = "спе́ша".into();
        assert_eq!(app.inferred_anchor_stress(), None);
    }
}
