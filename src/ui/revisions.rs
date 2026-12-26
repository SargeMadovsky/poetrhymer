//! Revision selection, preview and a shared local-time convention for the editor.
use super::*;
use time::{OffsetDateTime, UtcOffset};

fn format_date(utc: OffsetDateTime, offset: Option<UtcOffset>, seconds: bool) -> String {
    let local = offset.and_then(|zone| utc.checked_to_offset(zone));
    let date = local.unwrap_or(utc);
    let mut label = format!(
        "{:02}.{:02}.{:04}, {:02}:{:02}",
        date.day(),
        u8::from(date.month()),
        date.year(),
        date.hour(),
        date.minute()
    );
    if seconds {
        label.push_str(&format!(":{:02}", date.second()));
    }
    if local.is_none() {
        label.push_str(" UTC");
    }
    label
}

fn local_date(nanos: i128, seconds: bool) -> Option<String> {
    let utc = OffsetDateTime::from_unix_timestamp_nanos(nanos).ok()?;
    Some(format_date(
        utc,
        UtcOffset::local_offset_at(utc).ok(),
        seconds,
    ))
}

pub(super) fn save_date(stamp: SystemTime) -> Option<String> {
    let nanos = match stamp.duration_since(SystemTime::UNIX_EPOCH) {
        Ok(d) => d.as_nanos() as i128,
        Err(e) => -(e.duration().as_nanos() as i128),
    };
    local_date(nanos, false)
}

pub(super) fn revision_date(seconds: u64) -> String {
    local_date(i128::from(seconds) * 1_000_000_000, true)
        .unwrap_or_else(|| "Дата неизвестна".to_owned())
}

// Avoid repeated OS queries for the time zone of each revision on every repaint.
#[derive(Default)]
struct RevisionDate;

impl egui::cache::ComputerMut<u64, String> for RevisionDate {
    fn compute(&mut self, seconds: u64) -> String {
        revision_date(seconds)
    }
}

fn cached_date(ui: &egui::Ui, seconds: u64) -> String {
    type Dates = egui::cache::FrameCache<String, RevisionDate>;
    ui.memory_mut(|m| m.caches.cache::<Dates>().get(seconds))
}

/// Cumulative heights include the gap after each row. Wrapped titles make a
/// fixed-height show_rows list unsuitable. Measure once per catalogue and width.
#[derive(Default)]
pub(super) struct RevisionLayout {
    width: f32,
    scale: f32,
    document: Option<String>,
    ends: Vec<f32>,
}

fn revision_label(ui: &egui::Ui, entry: &history::Summary) -> String {
    format!(
        "{} · {}\n{} · {} знаков",
        cached_date(ui, entry.time),
        entry.title,
        entry.reason,
        format_count(entry.chars)
    )
}

impl RevisionLayout {
    fn top(&self, index: usize) -> f32 {
        if index == 0 {
            0.0
        } else {
            self.ends[index - 1]
        }
    }

    fn measure(&mut self, ui: &egui::Ui, rows: &[&history::Summary]) {
        let padding = ui.spacing().button_padding * 2.0;
        let width = ui.available_width() - padding.x;
        let scale = ui.ctx().pixels_per_point();
        if self.width != width || self.scale != scale {
            self.ends.clear();
            self.width = width;
            self.scale = scale;
        }
        self.ends.truncate(rows.len());
        for entry in &rows[self.ends.len()..] {
            let text = egui::WidgetText::from(revision_label(ui, entry));
            let galley = text.into_galley(ui, None, width, egui::TextStyle::Button);
            let height = (galley.size().y + padding.y).max(ui.spacing().interact_size.y);
            self.ends
                .push(self.top(self.ends.len()) + height + ui.spacing().item_spacing.y);
        }
    }

    fn visible(&self, viewport: egui::Rect) -> Range<usize> {
        // Leave a focusable neighbour on either side for Tab and Shift+Tab.
        let start = self
            .ends
            .partition_point(|&y| y <= viewport.top())
            .saturating_sub(1);
        let end = self.ends.partition_point(|&y| y < viewport.bottom()) + 2;
        start..end.min(self.ends.len())
    }
}

impl PoetApp {
    pub(super) fn revision_list(
        &mut self,
        ui: &mut egui::Ui,
        height: f32,
    ) -> Option<history::Summary> {
        let reveal = std::mem::take(&mut self.history_reveal);
        let document = (!self.history_all).then_some(self.document_id.as_str());
        let layout = &mut self.revision_layout;
        if layout.document.as_deref() != document {
            layout.ends.clear();
            layout.document = document.map(str::to_owned);
        }
        let entries = self
            .history_entries
            .iter()
            .filter(|entry| document.is_none_or(|id| entry.document == id));
        // A refreshed catalogue can push a selection beyond the last loaded batch.
        if reveal {
            if let Some(id) = &self.history_selected {
                if let Some(index) = entries.clone().position(|entry| &entry.id == id) {
                    self.history_limit = self.history_limit.max((index / 200 + 1) * 200);
                }
            }
        }
        let entries: Vec<_> = entries.take(self.history_limit + 1).collect();
        let mut selected = self
            .history_selected
            .as_ref()
            .and_then(|id| entries.iter().position(|entry| &entry.id == id));
        if selected.is_none() {
            self.history_selected = None;
            self.history_preview = None;
        }
        let rows = &entries[..self.history_limit.min(entries.len())];
        egui::ScrollArea::vertical()
            .id_salt("revision_list")
            .max_height(height)
            .animated(false)
            .show_viewport(ui, |ui, viewport| {
                if rows.is_empty() {
                    ui.label("Список пока пуст. Обновите после записи правок.");
                    return;
                }
                layout.measure(ui, rows);
                let top = ui.cursor().top();
                if let Some(index) = selected.filter(|_| reveal) {
                    let rect = egui::Rect::from_x_y_ranges(
                        ui.max_rect().x_range(),
                        top + layout.top(index)
                            ..=top + layout.ends[index] - ui.spacing().item_spacing.y,
                    );
                    ui.scroll_to_rect(rect, None);
                }

                let visible = layout.visible(viewport);
                ui.add_space(layout.top(visible.start));
                ui.skip_ahead_auto_ids(visible.start);
                for index in visible.clone() {
                    let entry = rows[index];
                    let active = selected == Some(index);
                    let label = revision_label(ui, entry);
                    let response = ui
                        .push_id(&entry.id, |ui| ui.selectable_label(active, label))
                        .inner;
                    if active {
                        selection_marker(ui, response.rect);
                    }
                    if response.clicked() && (!active || self.history_preview.is_none()) {
                        selected = Some(index);
                        self.history_selected = Some(entry.id.clone());
                        self.history_preview = None;
                        if let Some(history) = &self.history {
                            history.preview(&entry.id);
                        }
                    }
                    if response.clicked() || response.gained_focus() {
                        response.scroll_to_me(None);
                    }
                }

                let total = layout.top(rows.len());
                if rows.len() < entries.len() {
                    ui.skip_ahead_auto_ids(rows.len() - visible.end);
                    ui.add_space((total - (ui.cursor().top() - top)).max(0.0));
                    if ui.button("Показать ещё 200").clicked() {
                        self.history_limit += 200;
                    }
                } else {
                    ui.set_min_height(total - ui.spacing().item_spacing.y);
                }
            });
        selected.map(|index| entries[index].clone())
    }

    pub(super) fn revision_preview(&self, ui: &mut egui::Ui, summary: &history::Summary) {
        let colors = palette(ui);
        ui.add(egui::Label::new(RichText::new(&summary.title).size(17.0).strong()).truncate());
        ui.label(
            RichText::new(format!(
                "{} · {}",
                cached_date(ui, summary.time),
                summary.reason
            ))
            .color(colors.accent),
        );
        let Some(snapshot) = &self.history_preview else {
            if self.history_error.is_none() {
                ui.spinner();
            }
            return;
        };
        if !snapshot.stress_marks.is_empty() {
            ui.label(
                RichText::new(format!(
                    "Ручных отметок ударения: {}",
                    snapshot.stress_marks.len()
                ))
                .small()
                .color(colors.muted),
            );
        }
        if let Some(path) = &summary.path {
            ui.add(
                egui::Label::new(
                    RichText::new(path.display().to_string())
                        .small()
                        .color(colors.muted),
                )
                .truncate(),
            );
        }
        egui::ScrollArea::both()
            .id_salt(("revision_preview", &summary.id))
            .max_height(ui.available_height().max(1.0))
            .show(ui, |ui| {
                let mut text = snapshot.text.as_str();
                ui.add(
                    multiline_input(ui, &mut text)
                        .desired_width(ui.available_width())
                        .font(
                            if self.fonts.preferences.verse_face() == storage::DEFAULT_VERSE_FONT {
                                egui::TextStyle::Monospace.resolve(ui.style())
                            } else {
                                verse_font(15.0)
                            },
                        ),
                );
            });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entries(document: &str, count: usize) -> Vec<history::Summary> {
        (0..count).map(|i| {
                let title = if i % 4 == 0 {
                    "За окном метель стихает и едва качаются деревья"
                } else {
                    "Новый текст"
                };
                serde_json::from_value(serde_json::json!({
                    "id": i.to_string(), "document": document, "title": title,
                    "reason": format!("Правка {i}"), "time": 1_700_000_000 - i, "chars": 235, "hash": ""
                })).unwrap()
            }).collect()
    }

    #[test]
    fn offscreen_preview_and_wrapped_history_rows_survive_scrolling_and_resizing() {
        let ctx = egui::Context::default();
        let mut app = PoetApp::new(&ctx, None);
        app.history_entries = entries(&app.document_id, 2_000);
        app.history_selected = Some("1999".into());
        app.history_preview = Some(app.snapshot());
        let frame = |app: &mut PoetApp, width, scroll| {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(980., 760.),
                )),
                time: Some(ctx.input(|i| i.time) + 0.2),
                events: vec![
                    egui::Event::PointerMoved(egui::pos2(100., 100.)),
                    egui::Event::MouseWheel {
                        unit: egui::MouseWheelUnit::Point,
                        delta: egui::vec2(0., scroll),
                        modifiers: egui::Modifiers::NONE,
                    },
                ],
                ..Default::default()
            };
            ctx.run(input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    ui.set_width(width);
                    let selected = app.revision_list(ui, 420.);
                    assert_eq!(selected.unwrap().id, "1999");
                    assert!(app.history_preview.is_some());
                });
            })
        };
        let visible = |output: &egui::FullOutput, text: &str| {
            output.shapes.iter().any(|shape| {
                matches!(&shape.shape, egui::Shape::Text(t)
                if t.galley.text().contains(text)
                && shape.clip_rect.contains_rect(egui::Rect::from_min_size(t.pos, t.galley.size())))
            })
        };
        for (light, scale, width) in [(false, 1., 280.), (true, 1.25, 230.), (false, 1.5, 310.)] {
            theme::apply(&ctx, light);
            ctx.set_pixels_per_point(scale);
            frame(&mut app, width, 0.);
            app.history_reveal = true;
            frame(&mut app, width, 0.);
            let bottom = frame(&mut app, width, 0.);
            assert!(visible(&bottom, "Правка 1999 ·"), "{scale}, {width}");
            assert!(
                app.revision_layout
                    .visible(egui::Rect::from_min_max(
                        egui::pos2(0., 500.),
                        egui::pos2(width, 920.)
                    ))
                    .len()
                    < 15
            );
            for _ in 0..4 {
                frame(&mut app, width, 300.);
            }
            let scrolled = frame(&mut app, width, 0.);
            assert!(!visible(&scrolled, "Правка 1999 ·"));
            assert!(visible(&scrolled, "За окном метель"));
        }
    }

    // Same 280-point column, wrapped titles, viewport and wheel motion at both sizes.
    // Report the CPU cost of the UI pass, not GPU frame rates or history I/O.
    #[test]
    #[ignore = "local revision-list scrolling benchmark"]
    fn history_scroll_cost() {
        for count in [200, 2_000] {
            let ctx = egui::Context::default();
            let mut app = PoetApp::new(&ctx, None);
            app.history_limit = count;
            app.history_entries = entries(&app.document_id, count);
            let mut timings = Vec::new();
            for i in 0..70 {
                let input = egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(980., 760.),
                    )),
                    time: Some(i as f64 / 60.),
                    events: vec![
                        egui::Event::PointerMoved(egui::pos2(100., 200.)),
                        egui::Event::MouseWheel {
                            unit: egui::MouseWheelUnit::Point,
                            delta: egui::vec2(0., -36.),
                            modifiers: egui::Modifiers::NONE,
                        },
                    ],
                    ..Default::default()
                };
                let start = Instant::now();
                let frame = ctx.run(input, |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        ui.set_width(280.);
                        app.revision_list(ui, 420.);
                    });
                });
                let elapsed = start.elapsed();
                if i >= 10 {
                    timings.push(elapsed);
                }
                if i == 69 {
                    assert!(frame.shapes.iter().any(|shape| matches!(
                        &shape.shape, egui::Shape::Text(t) if t.galley.text().contains("Правка ")
                        && !t.galley.text().contains("Правка 0 ") && t.pos.y < 420.
                    )));
                    assert!(!frame.shapes.iter().any(|shape| matches!(
                        &shape.shape, egui::Shape::Text(t) if t.galley.text().contains("Правка 0 ·")
                    )));
                }
            }
            timings.sort();
            println!(
                "{count} revisions: median {:?}, p95 {:?}",
                timings[30], timings[56]
            );
        }
    }

    #[test]
    fn revisions_and_file_caption_share_local_date_and_utc_fallback() {
        let utc = OffsetDateTime::from_unix_timestamp(86_399).unwrap();
        let zone = Some(UtcOffset::from_hms(3, 0, 0).unwrap());
        assert_eq!(format_date(utc, zone, false), "02.01.1970, 02:59");
        assert_eq!(format_date(utc, zone, true), "02.01.1970, 02:59:59");
        assert_eq!(format_date(utc, None, false), "01.01.1970, 23:59 UTC");
        assert_eq!(format_date(utc, None, true), "01.01.1970, 23:59:59 UTC");
        assert_eq!(revision_date(u64::MAX), "Дата неизвестна");
    }

    #[test]
    fn history_reveals_the_selected_row_and_clears_a_stale_preview() {
        let ctx = egui::Context::default();
        let mut app = PoetApp::new(&ctx, None);
        app.show_history = true;
        app.history_limit = 10;
        app.history_entries = (0..24)
            .map(|i| {
                serde_json::from_value(serde_json::json!({
                    "id": i.to_string(), "document": &app.document_id, "title": "Стих",
                    "reason": format!("Правка {i}"), "time": 1_700_000_000, "chars": 20, "hash": ""
                }))
                .unwrap()
            })
            .collect();
        app.history_selected = Some("23".into());
        app.history_preview = Some(app.snapshot());
        let render = |app: &mut PoetApp| {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(980., 760.),
                )),
                time: Some(ctx.input(|i| i.time) + 0.2),
                ..Default::default()
            };
            ctx.run(input, |ctx| app.history_window(ctx))
        };
        for _ in 0..3 {
            render(&mut app);
        }
        let frame = render(&mut app);
        let visible = |needle: &str| {
            frame.shapes.iter().any(|shape| match &shape.shape {
                egui::Shape::Text(t) => {
                    t.galley.text().contains(needle)
                        && shape
                            .clip_rect
                            .contains_rect(egui::Rect::from_min_size(t.pos, t.galley.size()))
                }
                _ => false,
            })
        };
        assert!(visible("Правка 23 · 20 знаков"));
        let markers = frame.shapes.iter().filter(|shape| {
            matches!(
                &shape.shape, egui::Shape::Rect(rect) if rect.fill == colors_for(&ctx).accent
                    && (rect.rect.width() - 3.0).abs() < 0.1
                    && shape.clip_rect.contains_rect(rect.rect)
            )
        });
        assert_eq!(markers.count(), 1, "only the selected row has a marker");
        assert!(visible(&format!(
            "{} · Правка 23",
            revision_date(1_700_000_000)
        )));
        assert!(visible("Восстановить эту версию"));
        assert!(!app.history_reveal);

        app.history_entries.pop();
        render(&mut app);
        assert!(app.history_selected.is_none());
        assert!(app.history_preview.is_none());
    }
}
