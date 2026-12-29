use super::*;
use std::{mem, path::Path};

// The active document lives in PoetApp. The other slots stay in visual order.
pub(super) struct Documents {
    others: Vec<Parked>,
    pub active: usize,
    pub focus: bool,
    reveal: bool,
}

struct Parked {
    draft: storage::Draft,
    saved_text: Option<String>,
    saved_cover: Option<storage::CoverFile>,
    saved_title: Option<String>,
    saved_at: Option<SystemTime>,
    confirm: bool,
    undo: Vec<DocumentState>,
    redo: Vec<DocumentState>,
    fallback: Option<PathBuf>,
    cursor: Option<usize>,
    find: crate::find::DocumentFind,
}

struct DraggedDocument(usize);

fn same_file(a: &Path, b: &Path) -> bool {
    a == b || matches!((a.canonicalize(), b.canonicalize()), (Ok(a), Ok(b)) if a == b)
}

impl Documents {
    pub fn restore(drafts: Vec<storage::Draft>, active: usize) -> Self {
        Self {
            active: active.min(drafts.len()),
            others: drafts
                .into_iter()
                .map(|mut draft| {
                    storage::restore_cover_side(
                        &mut draft.snapshot,
                        &mut draft.original,
                        &mut draft.right_chosen,
                    );
                    let path = draft.path.as_deref();
                    let mut saved_text =
                        storage::saved_text_after_recovery(&draft.snapshot.text, path);
                    let mut saved_cover =
                        storage::CoverFile::baseline(path, saved_text.as_deref(), None);
                    let matches = if let Some(file) = &saved_cover {
                        file.matches(&draft.snapshot.text, &draft.original, draft.right_chosen)
                    } else {
                        !draft.right_chosen && saved_text.as_ref() == Some(&draft.snapshot.text)
                    };
                    if draft.dirty && matches {
                        saved_text = None;
                        saved_cover = None;
                    }
                    let confirm = path.is_some() && (!matches || draft.dirty);
                    Parked {
                        saved_text,
                        saved_cover,
                        confirm,
                        saved_title: draft.snapshot.title.clone(),
                        saved_at: path.and_then(|p| p.metadata().ok()?.modified().ok()),
                        undo: vec![],
                        redo: vec![],
                        fallback: None,
                        cursor: Some(0),
                        find: Default::default(),
                        draft: storage::Draft {
                            dirty: confirm || draft.dirty,
                            ..draft
                        },
                    }
                })
                .collect(),
            reveal: true,
            focus: false,
        }
    }

    pub fn drafts(&self) -> Vec<storage::Draft> {
        self.others.iter().map(|p| p.draft.clone()).collect()
    }

    pub fn active_count(&self) -> usize {
        self.others.len() + 1
    }

    fn other(&self, index: usize) -> &Parked {
        &self.others[index - usize::from(index > self.active)]
    }

    pub fn contains(&self, path: &Path) -> Option<usize> {
        self.others
            .iter()
            .position(|p| {
                p.draft
                    .path
                    .as_deref()
                    .is_some_and(|other| same_file(other, path))
            })
            .map(|i| i + usize::from(i >= self.active))
    }
}

impl PoetApp {
    pub(super) fn activate_path(&mut self, path: &Path) -> bool {
        if self
            .file_path
            .as_deref()
            .is_some_and(|p| same_file(p, path))
        {
            self.tabs.reveal = true;
            self.tabs.focus = true;
            return true;
        }
        if let Some(index) = self.tabs.contains(path) {
            self.activate_tab(index);
            return true;
        }
        false
    }

    pub(super) fn reset_tab_view(&mut self) {
        self.tabs.reveal = true;
        self.tabs.focus = true;
        self.poem_editor_id = None;
        self.requested_scroll = None;
        self.visible_section = None;
        self.editor_scroll = 0.;
        self.stress_focus = false;
        self.stress_origin = None;
        self.secondary_active = false;
        self.meter_line = None;
        self.folded_pins = Default::default();
        self.auto_rhymes = None;
        self.focus_mode.rhymes = false;
        self.selection = None;
        self.anchor.clear();
        self.anchor_line = None;
        self.invalidate_search();
        self.last_typing = None;
        self.history_selected = None;
        self.history_preview = None;
        self.revision += 1;
        self.set_status("", false);
        self.autosave_due = Some(Instant::now());
    }

    pub(super) fn park_tab(&mut self) {
        self.flush_typing();
        let draft = storage::Draft {
            dirty: self.is_dirty(),
            id: mem::take(&mut self.document_id),
            path: self.file_path.take(),
            original: mem::take(&mut self.secondary_text),
            right_chosen: mem::take(&mut self.right_chosen),
            tools: self.tools,
            mode: self.editor_tab as usize,
            snapshot: DocumentState {
                text: mem::take(&mut self.text),
                title: self.document_title.take(),
                secondary_guard: None,
                secondary: mem::take(&mut self.secondary),
                stress_marks: mem::take(&mut self.stress_marks),
                meter_overrides: mem::take(&mut self.meter_overrides),
                rhyme_links: mem::take(&mut self.rhyme_links),
                cover_edit: None,
                cover_position: None,
            },
        };
        self.tabs.others.insert(
            self.tabs.active,
            Parked {
                draft,
                saved_text: self.saved_text.take(),
                saved_cover: self.saved_cover.take(),
                saved_title: self.saved_title.take(),
                saved_at: self.saved_at.take(),
                confirm: self.confirm_recovered,
                undo: mem::take(&mut self.undo),
                redo: mem::take(&mut self.redo),
                fallback: self.fallback_revision.take(),
                cursor: self.requested_cursor.take(),
                find: mem::take(&mut self.find),
            },
        );
        self.tabs.active = self.tabs.others.len();
        self.editor_tab = EditorTab::Solo;
        self.tools = storage::AnalysisOptions::new_document();
        self.reset_tab_view();
    }

    pub(super) fn activate_tab(&mut self, index: usize) {
        if index != self.tabs.active {
            self.park_tab();
            self.resume_tab(index);
        }
    }

    fn resume_tab(&mut self, index: usize) {
        let p = self.tabs.others.remove(index);
        self.tabs.active = index;
        self.document_id = p.draft.id;
        self.file_path = p.draft.path;
        self.secondary_text = p.draft.original;
        self.right_chosen = p.draft.right_chosen;
        self.tools = p.draft.tools;
        // Parked documents in old recovery files used indices 1 and 2
        // for the dedicated stress and meter editors.
        self.tools.stress |= p.draft.mode == 1;
        self.tools.meter |= p.draft.mode == 2;
        self.editor_tab = if p.draft.mode == 3 {
            EditorTab::Cover
        } else {
            EditorTab::Solo
        };
        self.saved_text = p.saved_text;
        self.saved_cover = p.saved_cover;
        self.saved_title = p.saved_title;
        self.saved_at = p.saved_at;
        self.confirm_recovered = p.confirm;
        self.undo = p.undo;
        self.redo = p.redo;
        self.fallback_revision = p.fallback;
        self.requested_cursor = p.cursor;
        self.find = p.find;
        self.restore_snapshot(p.draft.snapshot);
    }

    pub(super) fn close_tab(&mut self) {
        self.reset_tab_view();
        if self.tabs.others.is_empty() {
            self.secondary_text.clear();
            self.editor_tab = EditorTab::Solo;
            self.tools = storage::AnalysisOptions::new_document();
            self.replace_document(String::new(), None);
        } else {
            self.resume_tab(self.tabs.active.min(self.tabs.others.len() - 1));
            self.record_revision("После закрытия вкладки");
        }
    }

    fn tab_path(&self, index: usize) -> Option<&Path> {
        if index == self.tabs.active {
            self.file_path.as_deref()
        } else {
            self.tabs.other(index).draft.path.as_deref()
        }
    }

    pub(super) fn tab_name(&self, index: usize) -> String {
        if let Some(name) = self.tab_path(index).and_then(Path::file_name) {
            return name.to_string_lossy().into_owned();
        }
        let (title, text) = if index == self.tabs.active {
            (&self.document_title, &self.text)
        } else {
            let s = &self.tabs.other(index).draft.snapshot;
            (&s.title, &s.text)
        };
        formatter::draft_title(title.as_deref(), text)
            .map(|s| s.chars().take(60).collect())
            .unwrap_or_else(|| format!("Новый текст {}", index + 1))
    }

    pub(super) fn document_strip(&mut self, ctx: &egui::Context) {
        let c = colors_for(ctx);
        let count = self.tabs.active_count();
        let mut action = None;
        let mut moved = None;
        let reveal = mem::take(&mut self.tabs.reveal);
        egui::TopBottomPanel::top("documents")
            .frame(
                egui::Frame::NONE
                    .fill(c.canvas)
                    .inner_margin(egui::Margin::symmetric(10, 4)),
            )
            .exact_height(42.)
            .show(ctx, |ui| {
                ui.horizontal_centered(|ui| {
                    ui.spacing_mut().item_spacing.x = 4.;
                    let width = ui.available_width() - 46.;
                    let slot = (width / count as f32 - 4.).clamp(132., 320.);
                    egui::ScrollArea::horizontal()
                        .max_width(width)
                        .auto_shrink([true, false])
                        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
                        .show(ui, |ui| {
                            ui.horizontal_centered(|ui| {
                                for i in 0..count {
                                    let active = i == self.tabs.active;
                                    let dirty = if active {
                                        self.is_dirty()
                                    } else {
                                        self.tabs.other(i).draft.dirty
                                    };
                                    let name = self.tab_name(i);
                                    let (rect, _) = ui.allocate_exact_size(
                                        egui::vec2(slot, 32.),
                                        egui::Sense::hover(),
                                    );
                                    if active && reveal {
                                        ui.scroll_to_rect(rect, None);
                                    }
                                    let mut body = rect;
                                    body.max.x -= 30.;
                                    let tab = ui.interact(
                                        body,
                                        ui.id().with(("document", i)),
                                        egui::Sense::click_and_drag(),
                                    );
                                    let close = ui.interact(
                                        egui::Rect::from_min_max(body.right_top(), rect.max),
                                        ui.id().with(("close", i)),
                                        egui::Sense::click(),
                                    );
                                    let paint = ui.painter();
                                    tab.dnd_set_drag_payload(DraggedDocument(i));
                                    if let Some(source) = tab.dnd_hover_payload::<DraggedDocument>()
                                    {
                                        let x = if source.0 < i {
                                            rect.right()
                                        } else {
                                            rect.left()
                                        };
                                        paint.vline(
                                            x,
                                            rect.y_range(),
                                            Stroke::new(3.0_f32, c.accent),
                                        );
                                    }
                                    if let Some(source) =
                                        tab.dnd_release_payload::<DraggedDocument>()
                                    {
                                        moved = Some((source.0, i));
                                    }
                                    paint.rect_filled(
                                        rect,
                                        6.,
                                        if active {
                                            c.surface
                                        } else if tab.hovered() {
                                            c.hover
                                        } else {
                                            c.panel
                                        },
                                    );
                                    if active {
                                        paint.hline(
                                            rect.x_range().shrink(8.),
                                            rect.bottom() - 1.,
                                            Stroke::new(2.0_f32, c.accent),
                                        );
                                    }
                                    let mut left = body.left_center() + egui::vec2(10., 0.);
                                    if dirty {
                                        paint.circle_filled(
                                            left + egui::vec2(3., 0.),
                                            3.,
                                            c.accent,
                                        );
                                        left.x += 14.;
                                    }
                                    let font = egui::TextStyle::Button.resolve(ui.style());
                                    let mut job = egui::text::LayoutJob::simple_singleline(
                                        name.clone(),
                                        font,
                                        if active { c.ink } else { c.muted },
                                    );
                                    job.wrap.max_width = body.right() - left.x;
                                    job.wrap.max_rows = 1;
                                    job.wrap.break_anywhere = true;
                                    let label = paint.layout_job(job);
                                    paint.galley(
                                        left - egui::vec2(0., label.size().y / 2.),
                                        label,
                                        c.ink,
                                    );
                                    if close.hovered() || close.has_focus() {
                                        paint.rect_filled(close.rect.shrink(4.), 5., c.hover);
                                    }
                                    for y in [-4., 4.] {
                                        let d = egui::vec2(4., y);
                                        paint.line_segment(
                                            [close.rect.center() - d, close.rect.center() + d],
                                            Stroke::new(1.5_f32, c.ink),
                                        );
                                    }
                                    if tab.has_focus() {
                                        paint.rect_stroke(
                                            body,
                                            5.,
                                            Stroke::new(1.0_f32, c.accent),
                                            egui::StrokeKind::Inside,
                                        );
                                    }
                                    if close.clicked()
                                        || tab.middle_clicked()
                                        || close.middle_clicked()
                                    {
                                        action = Some((i, true));
                                    } else if tab.clicked() {
                                        action = Some((i, false));
                                    }
                                    tab.widget_info(|| {
                                        egui::WidgetInfo::selected(
                                            egui::WidgetType::SelectableLabel,
                                            true,
                                            active,
                                            &name,
                                        )
                                    });
                                    close.widget_info(|| {
                                        egui::WidgetInfo::labeled(
                                            egui::WidgetType::Button,
                                            true,
                                            format!("Закрыть {name}"),
                                        )
                                    });
                                    let mut hint =
                                        self.tab_path(i).map_or(name, |p| p.display().to_string());
                                    if dirty {
                                        hint.push_str("\nЕсть несохранённые изменения");
                                    }
                                    tab.on_hover_text(hint);
                                    close.on_hover_text("Закрыть вкладку (Ctrl+W)");
                                }
                            });
                        });
                    if ui
                        .add_sized(
                            [34., 32.],
                            egui::Button::new(RichText::new("+").size(23.)).frame(false),
                        )
                        .on_hover_text("Новая вкладка (Ctrl+T или Ctrl+N)")
                        .clicked()
                    {
                        action = Some((count, false));
                    }
                });
            });
        if let Some((source, destination)) = moved {
            if source < count && source != destination {
                self.activate_tab(source);
                // The parked documents retain their order. Move the active gap.
                self.tabs.active = destination;
                self.tabs.reveal = true;
                self.save_layout();
                ctx.request_repaint();
            }
        } else if let Some((i, close)) = action {
            if i == count {
                self.request_action(PendingAction::New, ctx);
            } else if close && i != self.tabs.active && !self.tabs.other(i).draft.dirty {
                self.tabs
                    .others
                    .remove(i - usize::from(i > self.tabs.active));
                self.tabs.active -= usize::from(i < self.tabs.active);
                self.record_revision("После закрытия вкладки");
                self.save_layout();
            } else {
                self.activate_tab(i);
                if close {
                    self.request_action(PendingAction::CloseTab, ctx);
                }
            }
            ctx.request_repaint();
        }
    }
}
