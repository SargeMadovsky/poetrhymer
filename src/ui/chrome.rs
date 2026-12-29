//! Window-wide controls stay reachable even when both sidebars are collapsed.
use super::*;
use egui::containers::panel::PanelState;
pub(super) use egui::containers::panel::Side;

pub(super) const OUTLINE_WIDTH: f32 = 175.0;
pub(super) const OUTLINE_RANGE: std::ops::RangeInclusive<f32> = 150.0..=250.0;
pub(super) const MIN_EDITOR_WIDTH: f32 = 430.0;
const HEADER_HEIGHT: f32 = 52.0;
const INSET: f32 = 14.0;

// A folded pin applies to this visit to the tab only. Never persist it over
// the user's per-tab visibility settings or the pin itself.
#[derive(Default)]
pub(super) struct FoldedPins {
    outline: bool,
    pub(super) rhymes: bool,
}

pub(super) fn outline_slot(ctx: &egui::Context) -> f32 {
    PanelState::load(ctx, egui::Id::new("outline"))
        .map_or(OUTLINE_WIDTH, |panel| panel.rect.width())
        .clamp(*OUTLINE_RANGE.start(), *OUTLINE_RANGE.end())
}

const MODES: [(EditorTab, &str); 2] = [(EditorTab::Solo, "Соло"), (EditorTab::Cover, "Кавер")];

impl PoetApp {
    // Capture Ctrl+Tab before egui treats Tab as a focus traversal request.
    pub(super) fn tab_shortcuts(&mut self, ctx: &egui::Context, input: &mut egui::RawInput) {
        if self.blocked() || self.stress_selected.is_some() || ctx.memory(|m| m.any_popup_open()) {
            return;
        }
        input.events.retain(|event| {
            if let egui::Event::Key {
                key,
                pressed: true,
                repeat,
                modifiers,
                ..
            } = event
            {
                if modifiers.command
                    && !modifiers.alt
                    && !self.blocked()
                    && self.restart_state.is_none()
                {
                    use egui::Key;
                    let count = self.tabs.active_count();
                    match key {
                        Key::W | Key::T | Key::N if *repeat => return false,
                        Key::T | Key::N if !modifiers.shift => {
                            self.request_action(PendingAction::New, ctx)
                        }
                        Key::W if !modifiers.shift => {
                            self.request_action(PendingAction::CloseTab, ctx)
                        }
                        Key::Tab if count > 1 => {
                            let step = if modifiers.shift { count - 1 } else { 1 };
                            self.activate_tab((self.tabs.active + step) % count);
                        }
                        Key::Tab | Key::PageUp | Key::PageDown => {
                            self.switch_tab(match self.editor_tab {
                                EditorTab::Solo => EditorTab::Cover,
                                EditorTab::Cover => EditorTab::Solo,
                            });
                        }
                        _ => return true,
                    }
                    return false;
                }
            }
            true
        });
    }

    pub(super) fn save_layout(&mut self) {
        self.autosave_due = Some(Instant::now() + Duration::from_millis(800));
    }

    pub(super) fn switch_tab(&mut self, tab: EditorTab) {
        if self.editor_tab != tab {
            if tab == EditorTab::Cover {
                self.load_sibling_cover();
                if self.opening.is_some() {
                    return;
                }
            }
            self.editor_tab = tab;
            if self.secondary_active {
                self.tabs.focus = true;
            }
            self.focus_mode.reveal_caret = true;
            self.secondary_active = false;
            self.stress_origin = None;
            self.folded_pins = FoldedPins::default();
            self.stress_selected = None;
            self.schedule_stress();
            if self.selection.is_none() {
                self.auto_rhymes = None;
            }
            self.save_layout();
        }
    }

    pub(super) fn outline_visible(&self) -> bool {
        if self.focus_mode.active {
            return false;
        }
        if self.panels.pin_outline {
            return !self.folded_pins.outline;
        }
        !self.panels.outline_hidden[self.editor_tab as usize]
    }

    pub(super) fn rhymes_visible(&self) -> bool {
        if self.focus_mode.active {
            return self.focus_mode.rhymes && self.selection.is_some();
        }
        if self.panels.pin_rhymes {
            return !self.folded_pins.rhymes;
        }
        self.panels.rhymes_open[self.editor_tab as usize]
            || self.auto_rhymes == Some(self.editor_tab)
    }

    pub(super) fn more_menu(&mut self, ui: &mut egui::Ui) {
        let colors = palette(ui);
        let pad = ui.spacing().button_padding.x;
        let font = egui::TextStyle::Button.resolve(ui.style());
        let label = ui.painter().layout_no_wrap("Ещё".into(), font, colors.ink);
        let width = label.size().x + MENU_ARROW_WIDTH + 3.0 * pad;
        let button =
            ui.add(egui::Button::new("").min_size(egui::vec2(width, baseline::button_height(ui))));
        button.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, "Ещё"));
        ui.painter().galley(
            button.rect.left_center() + egui::vec2(pad, -label.size().y * 0.5),
            label,
            colors.ink,
        );
        menu_arrow(
            ui,
            button.rect.right_center() - egui::vec2(pad + MENU_ARROW_WIDTH * 0.5, 0.0),
        );
        self.updates_button_rect = Some(button.rect);
        let id = egui::Id::new(MORE_MENU);
        if button.clicked() {
            ui.memory_mut(|m| m.toggle_popup(id));
        }
        if !ui.memory(|m| m.is_popup_open(id)) {
            return;
        }
        let popup = egui::Area::new(id)
            .kind(egui::UiKind::Popup)
            .order(egui::Order::Foreground)
            .pivot(egui::Align2::RIGHT_TOP)
            .fixed_pos(button.rect.right_bottom() + egui::vec2(0.0, 4.0))
            .show(ui.ctx(), |ui| {
                egui::Frame::popup(ui.style()).show(ui, |ui| {
                    let label = ui.painter().layout_no_wrap(
                        "Закрепить структуру".into(),
                        egui::TextStyle::Button.resolve(ui.style()),
                        colors.ink,
                    );
                    ui.set_width(215.0_f32.max(label.size().x + 32.0));
                    ui.with_layout(egui::Layout::top_down_justified(egui::Align::LEFT), |ui| {
                        self.menu_items(ui);
                    });
                });
            });
        if ui.input(|input| input.key_pressed(egui::Key::Escape))
            || (button.clicked_elsewhere() && popup.response.clicked_elsewhere())
        {
            ui.memory_mut(|m| m.close_popup());
        }
    }

    fn menu_items(&mut self, ui: &mut egui::Ui) {
        let colors = palette(ui);
        quiet_buttons(ui);
        ui.spacing_mut().item_spacing.y = 2.0;
        ui.spacing_mut().interact_size.y = 30.0;
        let mut item = |title| {
            let clicked = ui.button(title).clicked();
            if clicked {
                ui.memory_mut(|m| m.close_popup());
            }
            clicked
        };
        if item("Новый") {
            self.request_action(PendingAction::New, ui.ctx());
        } else if item("История") {
            self.show_history = !self.show_history;
            if let Some(history) = &self.history {
                history.catalogue();
            }
        } else if item("Словарь") {
            if self.show_dictionary {
                self.close_dictionary();
            } else {
                self.open_dictionary();
            }
        } else if item(windows::FONTS) {
            self.fonts.toggle(ui.ctx());
        } else if item("Обновления") {
            self.show_updates = !self.show_updates;
        }
        ui.separator();
        if ui
            .add(egui::Button::new("Концентрация").shortcut_text("F11"))
            .clicked()
        {
            ui.memory_mut(|m| m.close_popup());
            self.toggle_focus_mode(ui.ctx());
            ui.ctx().request_discard("Hide document toolbar");
        }
        if panel_checkbox(ui, &mut self.light_theme, "Светлая тема").changed() {
            theme::apply(ui.ctx(), self.light_theme);
            self.save_layout();
            ui.ctx()
                .request_discard("Apply the new appearance to the whole window");
        }
        ui.separator();
        ui.label(
            RichText::new("На всех вкладках")
                .small()
                .color(colors.muted),
        );
        let hint = "Закреплённая панель открывается при смене вкладки. Снимите флажок, чтобы вернуть настройки каждой вкладки.";
        let left = super::panel_checkbox(ui, &mut self.panels.pin_outline, "Закрепить структуру")
            .on_hover_text(hint);
        let right = super::panel_checkbox(ui, &mut self.panels.pin_rhymes, "Закрепить рифмы")
            .on_hover_text(hint);
        if left.changed() {
            self.folded_pins.outline = false;
        }
        if right.changed() {
            self.folded_pins.rhymes = false;
        }
        if left.changed() || right.changed() {
            self.save_layout();
        }
    }

    fn analysis_status(&mut self, ui: &mut egui::Ui) {
        let colors = palette(ui);
        let active_word = self
            .active_editor_id()
            .and_then(|id| ui.data(|d| d.get_temp::<String>(id.with("stress_word"))));
        let title = active_word
            .as_deref()
            .filter(|s| s.chars().count() <= 24)
            .map_or_else(
                || "Ударение в слове".to_owned(),
                |s| format!("Ударение в «{s}»"),
            );
        let title = format!("{title}   Ctrl+Enter");
        let button = ui.add_enabled(
            active_word.is_some(),
            egui::Button::new(RichText::new(title).size(12.).color(colors.muted)).frame(false),
        );
        if button
            .on_hover_text("Выбрать ударение в слове под курсором.")
            .on_disabled_hover_text("Поставьте курсор в многосложное слово.")
            .clicked()
        {
            self.open_stress_at_cursor(ui.ctx());
        }
        let difference = self
            .poem_editor_id
            .and_then(|id| ui.data(|d| d.get_temp::<isize>(id.with("cover_difference"))));
        let caption = |text: &str, color| {
            ui.painter()
                .layout_no_wrap(text.into(), FontId::proportional(12.), color)
        };
        let room = ui.available_width();
        // Leave a clear gutter before history (and the dictionary indicator)
        // even for reading fonts with very wide letters and word spaces.
        let gutter = 24.;
        if let Some(n) =
            difference.filter(|_| self.editor_tab == EditorTab::Cover && self.tools.syllables)
        {
            let label = caption(&cover::difference_text(n), colors.accent);
            let free = room - label.size().x - gutter;
            if free >= 8. {
                ui.add_space(free);
                ui.label(label);
            }
        } else if self.tools.columns() {
            let legend = [
                (colors.meter_strong, colors.beat, "сильная позиция"),
                (colors.meter_missed, colors.accent, "пропуск ударения"),
                (
                    colors.meter_extra,
                    colors.extra,
                    "ударение на слабой позиции",
                ),
            ]
            .map(|(bg, ink, label)| (bg, ink, caption(label, colors.muted)));
            let width = legend
                .iter()
                .map(|(_, _, text)| 16. + text.size().x + 2. * ui.spacing().item_spacing.x + 4.)
                .sum::<f32>();
            if room >= width + gutter + 8. {
                ui.add_space(room - width - gutter);
                for (bg, ink, label) in legend {
                    let (rect, _) =
                        ui.allocate_exact_size(egui::vec2(16., 18.), egui::Sense::hover());
                    ui.painter().rect_filled(rect, 2., bg);
                    if ink == colors.accent {
                        ui.painter()
                            .circle_stroke(rect.center(), 3., Stroke::new(1.4_f32, ink));
                    } else {
                        ui.painter().vline(
                            rect.center().x,
                            rect.y_range().shrink(3.),
                            Stroke::new(2.0_f32, ink),
                        );
                    }
                    ui.label(label);
                    ui.add_space(4.);
                }
            }
        } else if self.tools.meter {
            let legend = [
                (Some(true), colors.beat, "ударный"),
                (Some(false), colors.muted, "безударный"),
                (None, colors.unresolved, "уточнить"),
            ]
            .map(|(state, color, text)| (state, color, caption(text, colors.muted)));
            let width = legend
                .iter()
                .map(|(_, _, label)| 16. + label.size().x + 2. * ui.spacing().item_spacing.x + 4.)
                .sum::<f32>();
            let free = room - width - gutter;
            if free >= 8. {
                ui.add_space(free);
                for (state, color, label) in legend {
                    let (rect, _) =
                        ui.allocate_exact_size(egui::vec2(16., 18.), egui::Sense::hover());
                    meter_grid::beat(ui.painter(), rect.center(), state, color);
                    ui.label(label);
                    ui.add_space(4.);
                }
            }
        }
    }

    pub(super) fn status_bar(&mut self, ctx: &egui::Context) {
        let colors = colors_for(ctx);
        let history_status = if self.history_error.is_some() {
            "Ошибка истории"
        } else if self.history.as_ref().is_some_and(|h| h.pending > 0) {
            "Запись истории…"
        } else {
            "История сохранена"
        };
        let feedback = Duration::from_secs(6).saturating_sub(self.status_since.elapsed());
        let show_message = !self.status.is_empty() && (self.status_is_error || !feedback.is_zero());
        if show_message && !self.status_is_error {
            ctx.request_repaint_after(feedback);
        }
        // Reserve history and dictionary controls before laying out long messages.
        let spacing = &ctx.style().spacing;
        let panel_width = ctx.available_rect().width();
        let message = ctx.fonts(|fonts| {
            let font = FontId::proportional(12.);
            let width = |text: &str| {
                fonts
                    .layout_no_wrap(text.into(), font.clone(), colors.muted)
                    .size()
                    .x
            };
            let dictionary = if self.dictionary_loading.is_some() {
                spacing.interact_size.y.max(24.)
            } else if self.missing_dictionary_error().is_some() {
                width("Словарь не подключён") + 2. * spacing.button_padding.x
            } else {
                0.
            };
            let reserved = width(history_status) + dictionary + 4. * spacing.item_spacing.x + 40.;
            let available = (panel_width - reserved).max(80.);
            let color = if self.status_is_error {
                colors.error
            } else {
                colors.muted
            };
            fonts.layout(
                if show_message {
                    self.status.clone()
                } else {
                    String::new()
                },
                font,
                color,
                available,
            )
        });
        let height = (message.size().y + 10.).clamp(34., 106.);
        egui::TopBottomPanel::bottom("status")
            .exact_height(height)
            .show(ctx, |ui| {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.add_space(10.0);
                    ui.label(RichText::new(history_status).size(12.0).color(
                        if self.history_error.is_some() {
                            colors.error
                        } else {
                            colors.muted
                        },
                    ))
                    .on_hover_text(
                        self.history_error
                            .as_deref()
                            .unwrap_or("Локальные ревизии · «Ещё» → «История»"),
                    );
                    if self.dictionary_loading.is_some() {
                        ui.spinner();
                    } else if let Some(error) = self.missing_dictionary_error() {
                        if ui
                            .add(
                                egui::Button::new(
                                    RichText::new("Словарь не подключён")
                                        .size(12.0)
                                        .color(colors.error),
                                )
                                .frame(false),
                            )
                            .on_hover_text(error)
                            .clicked()
                        {
                            self.open_dictionary();
                        }
                    }
                    ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                        ui.add_space(10.0);
                        if !show_message {
                            self.analysis_status(ui);
                        } else if message.size().y <= ui.available_height() {
                            ui.label(message);
                        } else {
                            egui::ScrollArea::vertical()
                                .id_salt("status_text")
                                .show(ui, |ui| {
                                    ui.label(message);
                                });
                        }
                    });
                });
            });
    }

    // Use the panel's actual rectangle for both its header and its scrollable body.
    // A long label in a child cannot resize its parent or move the tab strip.
    pub(super) fn side_column(&mut self, ui: &mut egui::Ui, side: Side, padding: f32) -> egui::Ui {
        let mut body = ui.max_rect();
        ui.set_width(body.width());
        if !self.focus_mode.active {
            let header = body.with_max_y(body.top() + HEADER_HEIGHT);
            self.side_header(ui, header, side, true);
            body.min.y = header.bottom();
        }
        let mut content = ui.new_child(
            egui::UiBuilder::new()
                .id_salt("panel_content")
                .max_rect(body.shrink(padding)),
        );
        content.shrink_clip_rect(body);
        content
    }

    fn side_header(&mut self, ui: &mut egui::Ui, rect: egui::Rect, side: Side, open: bool) {
        let left = side == Side::Left;
        let layout = if left {
            egui::Layout::left_to_right(egui::Align::Center)
        } else {
            egui::Layout::right_to_left(egui::Align::Center)
        };
        let mut cell = ui.new_child(
            egui::UiBuilder::new()
                .id_salt(("panel_header", left))
                .max_rect(rect.shrink2(egui::vec2(12.0, 0.0)))
                .layout(layout),
        );
        cell.shrink_clip_rect(rect);
        let (title, pinned) = if left {
            ("Структура", self.panels.pin_outline)
        } else {
            ("Рифмы", self.panels.pin_rhymes)
        };
        if panel_toggle(&mut cell, title, left, open, pinned) {
            if !left && open {
                self.auto_rhymes = None;
            }
            if pinned {
                if left {
                    self.folded_pins.outline = open;
                } else {
                    self.folded_pins.rhymes = open;
                }
                return;
            }
            if left {
                self.panels.outline_hidden[self.editor_tab as usize] = open;
            } else {
                self.panels.rhymes_open[self.editor_tab as usize] = !open;
            }
            self.save_layout();
        }
    }

    pub(super) fn work_bar(&mut self, ctx: &egui::Context, outline: bool, rhymes: bool) -> bool {
        let colors = colors_for(ctx);
        egui::TopBottomPanel::top("editor_tools")
            .exact_height(HEADER_HEIGHT)
            .frame(egui::Frame::new().fill(colors.panel))
            .show_separator_line(false)
            .show(ctx, |ui| {
                let header = ui.max_rect();
                let mut strip = header;
                // Only the header keeps a slot for a collapsed panel. This anchors
                // every tab without taking any width away from the poem below.
                if !outline {
                    let width = outline_slot(ctx);
                    let left = strip.with_max_x(strip.left() + width);
                    self.side_header(ui, left, Side::Left, false);
                    strip.min.x = left.right();
                }
                if !rhymes {
                    let right = strip.with_min_x(strip.right() - 124.0);
                    self.side_header(ui, right, Side::Right, false);
                    strip.max.x = right.left();
                }
                let mut row = ui.new_child(
                    egui::UiBuilder::new()
                        .id_salt("tab_strip")
                        .max_rect(strip.shrink2(egui::vec2(INSET, 0.0)))
                        .layout(egui::Layout::left_to_right(egui::Align::Center)),
                );
                // Collapsed controls reserve tab space, but the tab outline spans the editor.
                row.shrink_clip_rect(header);
                self.tabs(&mut row, strip.bottom() - 1.0 / ctx.pixels_per_point());
            });
        let column = ctx
            .available_rect()
            .shrink2(egui::vec2(EDITOR_PADDING as f32, 0.));
        egui::TopBottomPanel::top("editor_commands")
            .exact_height(48.0)
            .frame(
                egui::Frame::new()
                    .fill(colors.canvas)
                    .inner_margin(egui::Margin::symmetric(INSET as i8, 7)),
            )
            .show_separator_line(true)
            .show(ctx, |ui| {
                ui.horizontal_centered(|ui| self.edit_controls(ui, column))
                    .inner
            })
            .inner
    }

    fn tabs(&mut self, ui: &mut egui::Ui, baseline: f32) {
        let colors = palette(ui);
        let ctx = ui.ctx().clone();
        let group = ui.make_persistent_id("editor_modes");
        ctx.accesskit_node_builder(group, |node| {
            node.set_role(egui::accesskit::Role::TabList);
            node.set_label("Вид текста");
        });
        let strip = ui.max_rect();
        ui.painter().hline(
            ui.clip_rect().x_range(),
            baseline,
            Stroke::new(1.0_f32, colors.rule),
        );
        let tools = [
            ("Ударения", self.tools.stress, "Показать ударения. Нажмите знак над словом или Ctrl+Enter, чтобы уточнить его. Ctrl+C копирует текст с ударениями."),
            ("Слоги", self.tools.syllables, "Считать слоги в каждой строке. Нажмите на число для разбора по слогам."),
            ("Размер", self.tools.meter, "Показать ритм и стихотворный размер рядом с текстом."),
        ];
        let measure = |title: &str, size| {
            ui.painter().layout_no_wrap(
                title.into(),
                FontId::proportional(size),
                Color32::PLACEHOLDER,
            )
        };
        let budget = strip.width().min(MIN_EDITOR_WIDTH - INSET * 2.);
        let titles = ["Соло", "Кавер", "Ударения", "Слоги", "Размер"];
        let mut labels = titles.map(|s| measure(s, 15.));
        let total = |labels: &[Arc<egui::Galley>]| labels.iter().map(|l| l.size().x).sum::<f32>();
        let padding = 48.;
        if total(&labels) + padding + 44. > budget {
            labels = titles.map(|s| {
                measure(
                    s,
                    (15. * (budget - padding - 44.) / total(&labels)).min(14.),
                )
            });
        }
        let spare = (strip.width() - total(&labels) - 44.).max(0.);
        let tab_inset = ((budget - total(&labels) - 44. - 18.) / 10.).clamp(3., 9.);
        let tool_room = spare - tab_inset * 4. - 18.;
        let icons = tool_room >= 104.;
        let icon_space = if icons { 22. } else { 0. };
        let inset = (tool_room / 6. - icon_space * 0.5).clamp(2., 11.);
        let mid = strip.center().y;
        let mut x = strip.left();
        ctx.with_accessibility_parent(group, || {
            for (index, (tab, title)) in MODES.into_iter().enumerate() {
                let label = &labels[index];
                let width = label.size().x + 22. + tab_inset * 2.;
                let rect = egui::Rect::from_min_max(
                    egui::pos2(x, mid - 20.),
                    egui::pos2(x + width, baseline),
                );
                let response = ui.interact(rect, group.with(tab as usize), egui::Sense::click());
                if response.clicked() {
                    self.switch_tab(tab);
                    self.resume_typing(&ctx, &response);
                }
                let active = self.editor_tab == tab;
                response.widget_info(|| {
                    egui::WidgetInfo::labeled(egui::WidgetType::Button, true, title)
                });
                ctx.accesskit_node_builder(response.id, |node| {
                    node.set_role(egui::accesskit::Role::Tab);
                    node.set_selected(active);
                });
                let p = ui.painter();
                let color = if active {
                    colors.accent
                } else if response.hovered() {
                    colors.ink
                } else {
                    colors.muted
                };
                if active {
                    p.rect_filled(
                        rect.shrink2(egui::vec2(3., 0.)).with_min_y(baseline - 2.),
                        0.,
                        color,
                    );
                }
                if response.has_focus() {
                    p.rect_stroke(
                        rect.shrink(3.),
                        5.,
                        Stroke::new(1.5_f32, colors.accent),
                        egui::StrokeKind::Inside,
                    );
                }
                strip_icon(p, egui::pos2(x + tab_inset + 7., mid), index, color);
                p.galley(
                    egui::pos2(x + tab_inset + 22., mid - label.size().y * 0.5),
                    label.clone(),
                    color,
                );
                response.on_hover_text("Сменить вид · Ctrl+PageUp / Ctrl+PageDown");
                x += width + 4.;
            }
        });
        x = strip.right() - total(&labels[2..]) - 3. * (2. * inset + icon_space) - 8.;
        for (index, (title, enabled, hint)) in tools.into_iter().enumerate() {
            let label = &labels[index + 2];
            let width = label.size().x + 2. * inset + icon_space;
            let rect = egui::Rect::from_min_size(egui::pos2(x, mid - 17.), egui::vec2(width, 34.));
            let mut response = ui.interact(rect, group.with(title), egui::Sense::click());
            let mut active = enabled;
            if response.clicked() {
                active = !active;
                match index {
                    0 => self.tools.stress = active,
                    1 => self.tools.syllables = active,
                    _ => self.tools.meter = active,
                }
                self.stress_selected = None;
                self.stress_origin = None;
                if index == 2 || (index == 0 && !self.tools.meter) {
                    self.schedule_stress();
                }
                if index != 0 {
                    self.focus_mode.reveal_caret = true;
                }
                self.save_layout();
                self.resume_typing(&ctx, &response);
                response.mark_changed();
            }
            response.widget_info(|| {
                egui::WidgetInfo::selected(egui::WidgetType::Checkbox, true, active, title)
            });
            let p = ui.painter();
            let color = if active {
                colors.beat
            } else if response.hovered() {
                colors.ink
            } else {
                colors.muted
            };
            if active || response.hovered() {
                p.rect_filled(
                    rect,
                    6.,
                    if active {
                        colors.meter_strong
                    } else {
                        colors.hover
                    },
                );
            }
            if response.has_focus() || (active && response.hovered()) {
                p.rect_stroke(
                    rect,
                    6.,
                    Stroke::new(1.0_f32, color),
                    egui::StrokeKind::Inside,
                );
            }
            if icons {
                strip_icon(p, egui::pos2(x + inset + 7., mid), index + 2, color);
            }
            p.galley(
                egui::pos2(x + inset + icon_space, mid - label.size().y * 0.5),
                label.clone(),
                color,
            );
            response.on_hover_text(hint);
            x += width + 4.;
        }
    }

    pub(super) fn resume_typing(&self, ctx: &egui::Context, button: &egui::Response) {
        if button.interact_pointer_pos().is_some() && !self.blocked() {
            if let Some(id) = self.active_editor_id() {
                ctx.memory_mut(|m| m.request_focus(id));
            }
        }
    }

    fn edit_controls(&mut self, ui: &mut egui::Ui, column: egui::Rect) -> bool {
        let available = ui.available_width();
        let compact = available < 660.;
        let cover = self.editor_tab == EditorTab::Cover;
        ui.spacing_mut().item_spacing.x = if compact { 4. } else { 8. };
        ui.spacing_mut().button_padding.x = if compact { 6. } else { 10. };
        let font = egui::TextStyle::Button.resolve(ui.style());
        let copy = if compact {
            "Копировать"
        } else {
            "Скопировать с ударениями"
        };
        let mut names = "Расставить тегиНайти".to_owned();
        if self.tools.stress {
            names.push_str(copy);
        }
        let natural = ui
            .painter()
            .layout_no_wrap(names, font.clone(), Color32::PLACEHOLDER)
            .size()
            .x;
        let fixed = 68.
            + if self.tools.stress { 20. } else { 0. }
            + ui.spacing().button_padding.x * if self.tools.stress { 6. } else { 4. }
            + ui.spacing().item_spacing.x * 7.;
        if fixed + natural > available {
            let size = (font.size * (available - fixed) / natural).floor().max(11.);
            ui.style_mut()
                .text_styles
                .insert(egui::TextStyle::Button, FontId::proportional(size));
        }
        quiet_buttons(ui);
        let hint = if cover {
            "Найти припевы и перенести структуру оригинала в ваш текст."
        } else {
            "Найти припевы и разметить куплеты. Вынести название песни и убрать разметку Markdown."
        };
        if ui.button("Расставить теги").on_hover_text(hint).clicked() {
            self.format_document();
        }
        if self.tools.stress {
            let response = ui.button(copy).on_hover_text(
                "Скопировать с ударениями выделенный фрагмент или весь текст активной колонки · Ctrl+C",
            );
            if response.clicked() {
                self.copy_stress(ui.ctx());
            }
        }
        self.stress_help(ui);
        if cover && self.tools.syllables && ui.available_width() > 255. {
            let (left, right) = self.cover_texts();
            cover::summary(ui, left, right, ui.available_width() < 340.);
        }
        // Leave room for undo, redo and search, even at wider font settings.
        // Move the complete analysis group down together if it won't fit.
        let actions = ui
            .painter()
            .layout_no_wrap("Найти".into(), font, colors_for(ui.ctx()).ink)
            .size()
            .x
            + 2. * ui.spacing().button_padding.x
            + 68.
            + 5. * ui.spacing().item_spacing.x;
        let mut slot = ui.available_rect_before_wrap();
        slot.max.x -= actions;
        let inline = column.width() > 850.
            && (cover || self.tools.meter)
            && slot.width() >= self.analysis_width(ui);
        if inline {
            let mut row = ui.new_child(
                egui::UiBuilder::new()
                    .id_salt("inline_analysis")
                    .max_rect(slot)
                    .layout(egui::Layout::top_down(egui::Align::Min)),
            );
            self.analysis_controls(&mut row, column);
            ui.advance_cursor_after_rect(slot);
        } else if self.tools.stress && ui.available_width() > 550. {
            self.stress_summary(ui);
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            quiet_buttons(ui);
            if ui
                .button("Найти")
                .on_hover_text("Найти в тексте · Ctrl+F")
                .clicked()
            {
                self.find.show(ui.ctx());
            }
            if history_arrow(ui, true, !self.redo.is_empty()) {
                self.redo();
            }
            if history_arrow(ui, false, !self.undo.is_empty()) {
                self.undo();
            }
        });
        inline
    }
}

// Simple outline icons keep their alignment with any installed interface font.
fn strip_icon(p: &egui::Painter, center: egui::Pos2, icon: usize, color: Color32) {
    let at = |x, y| center + egui::vec2(x, y);
    let stroke = Stroke::new(1.4_f32, color);
    let line = |x, y, u, v| p.line_segment([at(x, y), at(u, v)], stroke);
    match icon {
        0 | 1 => {
            let w = if icon == 0 { 5.5 } else { 7.5 };
            p.rect_stroke(
                egui::Rect::from_center_size(center, egui::vec2(2. * w, 13.)),
                1.,
                stroke,
                egui::StrokeKind::Middle,
            );
            if icon == 1 {
                line(0., -6., 0., 6.);
                for x in [-5.5, 2.] {
                    line(x, -2., x + 3.5, -2.);
                    line(x, 1., x + 3., 1.);
                }
            } else {
                line(-3.5, -2., 3.5, -2.);
                line(-3.5, 1., 1.5, 1.);
            }
        }
        2 => {
            line(-5., 6., 0., -4.);
            line(0., -4., 5., 6.);
            line(-3., 2., 3., 2.);
            line(0., -6., 3., -9.);
        }
        3 => {
            for (y, split) in [(-3., -1.), (1., 1.), (5., -3.)] {
                line(-7., y, split - 1., y);
                line(split + 1., y, 7., y);
            }
        }
        _ => {
            p.add(egui::epaint::CubicBezierShape::from_points_stroke(
                [at(-8., -3.), at(-8., 5.), at(-1., 5.), at(-1., -3.)],
                false,
                Color32::TRANSPARENT,
                stroke,
            ));
            line(2., 0., 8., 0.);
        }
    }
}

// Measure with the font, padding and spacing of this row. Reserve the
// same space when deciding to wrap a group and when laying out its buttons.
pub(super) fn button_width(ui: &egui::Ui, label: &str) -> f32 {
    let font = egui::TextStyle::Button.resolve(ui.style());
    ui.painter()
        .layout_no_wrap(label.into(), font, Color32::PLACEHOLDER)
        .size()
        .x
        + 2. * ui.spacing().button_padding.x
        + ui.spacing().item_spacing.x
        + 2.
}

// Keep the hit area and keyboard focus border even when there is no fill at rest.
pub(super) fn quiet_buttons(ui: &mut egui::Ui) {
    let inactive = &mut ui.visuals_mut().widgets.inactive;
    inactive.weak_bg_fill = Color32::TRANSPARENT;
    inactive.bg_stroke = Stroke::NONE;
}

fn panel_toggle(ui: &mut egui::Ui, title: &str, left: bool, open: bool, pinned: bool) -> bool {
    let colors = palette(ui);
    let font = egui::TextStyle::Button.resolve(ui.style());
    let label = ui.painter().layout_no_wrap(
        title.into(),
        font,
        if open { colors.ink } else { colors.muted },
    );
    let size = egui::vec2(
        (label.size().x + 45.0).min(ui.available_width() + 8.0),
        baseline::button_height(ui),
    );
    let inset = ((size.x - label.size().x - 24.0) * 0.5).clamp(3.0, 10.0);
    let (rect, response) = ui.allocate_exact_size(size, egui::Sense::click());
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::WidgetType::SelectableLabel, true, open, title)
    });
    let pin_hint = if pinned {
        "Панель закреплена. При смене вкладки откроется снова. Открепить можно в меню «Ещё»."
    } else {
        "Закрепить на всех вкладках можно в меню «Ещё»."
    };
    ui.ctx().accesskit_node_builder(response.id, |node| {
        node.set_expanded(open);
        node.set_description(pin_hint);
    });
    let visuals = ui.style().interact(&response);
    if open || response.hovered() || response.has_focus() {
        ui.painter().rect(
            rect,
            6.0,
            visuals.weak_bg_fill,
            if response.has_focus() {
                Stroke::new(1.5_f32, colors.accent)
            } else {
                visuals.bg_stroke
            },
            egui::StrokeKind::Inside,
        );
    }
    let icon = egui::Rect::from_center_size(
        egui::pos2(rect.left() + inset + 8.0, rect.center().y),
        egui::vec2(16.0, 14.0),
    );
    let color = if open { colors.accent } else { colors.muted };
    let stroke = Stroke::new(1.3_f32, color);
    if pinned {
        // Keep the same icon slot even at the narrowest sidebar width.
        let p = |x, y| icon.center() + egui::vec2(x, y);
        ui.painter().line_segment([p(-4., -6.), p(4., -6.)], stroke);
        ui.painter().add(egui::Shape::line(
            vec![
                p(-3., -6.),
                p(-3., -1.),
                p(-6., 2.),
                p(6., 2.),
                p(3., -1.),
                p(3., -6.),
            ],
            stroke,
        ));
        ui.painter().line_segment([p(0., 2.), p(0., 7.)], stroke);
    } else {
        ui.painter()
            .rect_stroke(icon, 2.0, stroke, egui::StrokeKind::Inside);
        let x = if left {
            icon.left() + 5.0
        } else {
            icon.right() - 5.0
        };
        ui.painter().vline(x, icon.y_range(), stroke);
    }
    ui.painter().galley(
        egui::pos2(
            rect.left() + inset + 24.0,
            rect.center().y - label.size().y * 0.5,
        ),
        label,
        colors.ink,
    );
    let action = if open {
        "Свернуть"
    } else {
        "Показать"
    };
    let hint = if left {
        ""
    } else {
        "\nПодобрать рифму для текущей строки · Ctrl+R"
    };
    response
        .on_hover_text(format!("{action} панель «{title}»{hint}\n{pin_hint}"))
        .clicked()
}

// Draw the same arrows at every DPI, including systems without the corresponding glyphs.
fn history_arrow(ui: &mut egui::Ui, redo: bool, enabled: bool) -> bool {
    let colors = palette(ui);
    let (label, hint) = if redo {
        (
            "Повторить",
            "Повторить отменённую правку · Ctrl+Y / Ctrl+Shift+Z",
        )
    } else {
        ("Отменить", "Отменить последнюю правку · Ctrl+Z")
    };
    let button = egui::Button::new("").min_size(egui::vec2(34.0, 34.0));
    let response = ui.add_enabled(enabled, button);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, enabled, label));
    let dir: f32 = if redo { -1.0 } else { 1.0 };
    let p = |x, y| response.rect.center() + egui::vec2(dir * x, y);
    let stroke = Stroke::new(
        1.7_f32,
        if enabled {
            colors.ink
        } else {
            colors.muted.gamma_multiply(0.45)
        },
    );
    ui.painter()
        .add(egui::epaint::CubicBezierShape::from_points_stroke(
            [p(-7.0, -3.0), p(2.0, -3.0), p(7.0, -4.0), p(7.0, 6.0)],
            false,
            Color32::TRANSPARENT,
            stroke,
        ));
    ui.painter().add(egui::Shape::line(
        vec![p(-2.0, -8.0), p(-7.0, -3.0), p(-2.0, 2.0)],
        stroke,
    ));
    response
        .on_hover_text(hint)
        .on_disabled_hover_text(hint)
        .clicked()
}
