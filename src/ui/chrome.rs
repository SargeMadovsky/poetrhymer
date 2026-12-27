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

const MODES: [(EditorTab, &str); 4] = [
    (EditorTab::Format, "Форматирование"),
    (EditorTab::Stress, "Ударения"),
    (EditorTab::Meter, "Размер"),
    (EditorTab::Cover, "Кавер"),
];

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
                            let back = *key == Key::PageUp || (*key == Key::Tab && modifiers.shift);
                            let step = if back { MODES.len() - 1 } else { 1 };
                            self.switch_tab(
                                MODES[(self.editor_tab as usize + step) % MODES.len()].0,
                            );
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
            }
            self.editor_tab = tab;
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

    pub(super) fn status_bar(&mut self, ctx: &egui::Context) {
        let colors = colors_for(ctx);
        let history_status = if self.history_error.is_some() {
            "Ошибка истории"
        } else if self.history.as_ref().is_some_and(|h| h.pending > 0) {
            "Запись истории…"
        } else {
            "История сохранена"
        };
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
            fonts.layout(self.status.clone(), font, color, available)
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
                        if message.size().y <= ui.available_height() {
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

    pub(super) fn work_bar(&mut self, ctx: &egui::Context, outline: bool, rhymes: bool) {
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
        egui::TopBottomPanel::top("editor_commands")
            .exact_height(48.0)
            .frame(
                egui::Frame::new()
                    .fill(colors.canvas)
                    .inner_margin(egui::Margin::symmetric(INSET as i8, 7)),
            )
            .show_separator_line(true)
            .show(ctx, |ui| {
                ui.horizontal_centered(|ui| self.edit_controls(ui));
            });
    }

    fn tabs(&mut self, ui: &mut egui::Ui, baseline: f32) {
        let colors = palette(ui);
        let ctx = ui.ctx().clone();
        let group = ui.make_persistent_id("editor_modes");
        ctx.accesskit_node_builder(group, |node| {
            node.set_role(egui::accesskit::Role::TabList);
            node.set_label("Режим редактирования");
        });
        ui.spacing_mut().item_spacing.x = 0.0;
        // Base spacing on the narrowest editor, so folding a sidebar never
        // shifts the tabs. Wide typefaces spend the extra padding first.
        let measure = |size| {
            MODES.map(|(_, title)| {
                ui.painter().layout_no_wrap(
                    title.into(),
                    FontId::proportional(size),
                    Color32::PLACEHOLDER,
                )
            })
        };
        let mut labels = measure(16.0);
        let budget = MIN_EDITOR_WIDTH - 2.0 * INSET - 3.0;
        let width = |labels: &[Arc<egui::Galley>]| labels.iter().map(|l| l.size().x).sum::<f32>();
        if width(&labels) > budget - 48.0 {
            labels = measure(16.0 * (budget - 48.0) / width(&labels));
        }
        let gap = ((budget - width(&labels)) / MODES.len() as f32).clamp(12.0, 40.0);
        let mut labels = labels.into_iter();
        let tabs = ctx.with_accessibility_parent(group, || {
            MODES.map(|(tab, title)| {
                let label = labels.next().unwrap();
                let width = label.size().x + gap;
                let (rect, _) =
                    ui.allocate_exact_size(egui::vec2(width, 36.0), egui::Sense::hover());
                let rect = rect.with_max_y(baseline);
                let response = ui.interact(rect, group.with(tab as usize), egui::Sense::click());
                if response.clicked() {
                    self.switch_tab(tab);
                }
                (tab, title, label, response)
            })
        });
        for (index, (tab, title, label, response)) in tabs.into_iter().enumerate() {
            let active = self.editor_tab == tab;
            response
                .widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, title));
            ctx.accesskit_node_builder(response.id, |node| {
                node.set_role(egui::accesskit::Role::Tab);
                node.set_selected(active);
            });
            let rect = response.rect;
            let painter = ui.painter();
            if active {
                paint_active_tab(painter, rect, colors);
            } else {
                if index > 0 && self.editor_tab != MODES[index - 1].0 {
                    painter.vline(
                        rect.left(),
                        rect.y_range().shrink(13.0),
                        Stroke::new(1.0_f32, colors.rule),
                    );
                }
                if response.hovered() {
                    painter.rect_filled(rect.shrink(4.0), 6.0, colors.surface);
                }
            }
            if response.has_focus() {
                painter.rect_stroke(
                    rect.shrink(3.0),
                    7.0,
                    Stroke::new(1.5_f32, colors.accent),
                    egui::StrokeKind::Inside,
                );
            }
            painter.galley(
                rect.center() - label.size() * 0.5 - egui::vec2(0.0, 2.0),
                label,
                if active { colors.accent } else { colors.ink },
            );
            response.on_hover_text("Сменить вкладку · Ctrl+Tab / Ctrl+Shift+Tab");
        }
    }

    fn edit_controls(&mut self, ui: &mut egui::Ui) {
        const FORMAT_LABEL: &str = "Расставить теги";
        let available = ui.available_width();
        let measure = |label: &str| {
            ui.painter()
                .layout_no_wrap(
                    label.into(),
                    egui::TextStyle::Button.resolve(ui.style()),
                    Color32::PLACEHOLDER,
                )
                .size()
                .x
        };
        let find = measure("Найти");
        let meter = measure("По слогам") + measure("Схема");
        let commands = (measure("Скопировать с ударениями") + 20.0)
            .max(measure(FORMAT_LABEL))
            .max(meter + measure("Настройки") + 32.0);
        let compact =
            available < 510.0 || meter + measure("Настройки размера") + find + 212.0 > available;
        let padding = ui.spacing().button_padding;
        if compact {
            ui.spacing_mut().item_spacing.x = 4.0;
            ui.spacing_mut().button_padding.x = 8.0;
            // Leave the two 34 pt undo controls, help and search intact.
            if commands + find + 122.0 > available {
                ui.spacing_mut().button_padding.x = 5.0;
                let size = (14.0 * (available - 112.0) / (commands + find))
                    .floor()
                    .clamp(11.0, 14.0);
                ui.style_mut()
                    .text_styles
                    .insert(egui::TextStyle::Button, FontId::proportional(size));
            }
        }
        match self.editor_tab {
            EditorTab::Format | EditorTab::Cover => {
                let cover = self.editor_tab == EditorTab::Cover;
                let detail = if cover {
                    "Перенести структуру оригинала в ваш текст."
                } else {
                    "Вынести название песни и убрать разметку Markdown."
                };
                let hint = format!(
                    "Найти припевы и разметить куплеты даже без пустых строк.\n\
                     В припеве могут отличаться пара слов или целая строка.\n{detail}"
                );
                if ui.button(FORMAT_LABEL).on_hover_text(hint).clicked() {
                    self.format_document();
                }
                if cover {
                    let (left, right) = self.cover_texts();
                    cover::summary(ui, left, right, compact);
                }
            }
            EditorTab::Stress => {
                if ui
                    .add_enabled(
                        self.stress_analysis.is_some(),
                        egui::Button::new("Скопировать с ударениями"),
                    )
                    .on_hover_text("Скопировать выделенный фрагмент или весь текст · Ctrl+C")
                    .clicked()
                {
                    self.copy_stress(ui.ctx());
                }
            }
            EditorTab::Meter => {
                ui.selectable_value(&mut self.meter_symbols, false, "По слогам");
                ui.selectable_value(&mut self.meter_symbols, true, "Схема");
                let settings = if compact {
                    "Настройки"
                } else {
                    "Настройки размера"
                };
                ui.menu_button(settings, |ui| {
                    ui.spacing_mut().button_padding = padding;
                    self.meter_panel(ui);
                })
                .response
                .on_hover_text("Настройки размера");
            }
        }
        self.stress_help(ui);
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
    }
}
// A strip between mirrored curves fills the concave feet without seams at fractional DPI.
fn paint_active_tab(painter: &egui::Painter, rect: egui::Rect, colors: &Palette) {
    let mut mesh = egui::Mesh::default();
    let mut left = Vec::new();
    let mut right = Vec::new();
    for top in [true, false] {
        for step in 0..=8 {
            let (s, c) = (std::f32::consts::FRAC_PI_2 * step as f32 / 8.0).sin_cos();
            let (inset, y) = if top {
                (10.0 * (1.0 - s), rect.top() + 10.0 * (1.0 - c))
            } else {
                (-8.0 * (1.0 - c), rect.bottom() - 8.0 * (1.0 - s))
            };
            let a = egui::pos2(rect.left() + inset, y);
            let b = egui::pos2(rect.right() - inset, y);
            let i = mesh.vertices.len() as u32;
            mesh.colored_vertex(a, colors.canvas);
            mesh.colored_vertex(b, colors.canvas);
            if i >= 2 {
                mesh.add_triangle(i - 2, i - 1, i);
                mesh.add_triangle(i, i - 1, i + 1);
            }
            left.push(a);
            right.push(b);
        }
    }
    // Carry the separator around the active tab, leaving its bottom open to the editor.
    let edge = painter.clip_rect();
    left.push(egui::pos2(edge.left(), rect.bottom()));
    right.push(egui::pos2(edge.right(), rect.bottom()));
    mesh.add_colored_rect(
        egui::Rect::from_min_max(
            rect.left_bottom(),
            rect.right_bottom() + egui::vec2(0.0, 1.0 / painter.pixels_per_point()),
        ),
        colors.canvas,
    );
    painter.add(mesh);
    left.reverse();
    left.extend(right);
    painter.add(egui::Shape::line(left, Stroke::new(1.0_f32, colors.rule)));
}

// Keep the hit area and keyboard focus border even when there is no fill at rest.
fn quiet_buttons(ui: &mut egui::Ui) {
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
