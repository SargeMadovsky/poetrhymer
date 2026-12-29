use super::*;
use egui::text::{CCursor, CCursorRange};

fn tags(text: &str) -> impl Iterator<Item = &str> {
    text.lines().filter_map(formatter::bracketed)
}

pub(super) fn tags_changed(before: &str, after: &str) -> bool {
    tags(before).ne(tags(after))
}

// Work backwards so the ranges of earlier headings remain valid. Keep the
// original spelling and indentation, including English section names.
fn renumber(
    text: &mut String,
    editor: Option<(&egui::Context, egui::Id)>,
    marks: &mut Vec<stress::Mark>,
    overrides: &mut Vec<meter::Override>,
) {
    let mut number = 0;
    let mut offset = 0;
    let mut changes = Vec::new();
    for line in text.split('\n') {
        let start = offset + line.len() - line.trim_start().len();
        offset += line.len() + 1;
        let Some(name) = formatter::bracketed(line) else {
            continue;
        };
        let (kind, old) = formatter::song_label(name).unwrap_or_else(|| {
            // Custom labels such as [Пауза 2] are not verses either.
            name.rsplit_once(char::is_whitespace)
                .filter(|(_, n)| n.bytes().all(|b| b.is_ascii_digit()))
                .map(|(label, n)| (label.trim_end(), Some(n)))
                .unwrap_or((name, None))
        });
        let replacement = if matches!(kind.to_lowercase().as_str(), "куплет" | "verse") {
            number += 1;
            format!("[{kind} {number}]")
        } else if old.is_some() {
            format!("[{kind}]")
        } else {
            continue;
        };
        if replacement != line.trim() {
            changes.push((start..start + line.trim().len(), replacement));
        }
    }
    if changes.is_empty() {
        return;
    }
    let mut state = editor.and_then(|(ctx, id)| egui::TextEdit::load_state(ctx, id));
    let mut selection = state.as_ref().and_then(|s| s.cursor.char_range());
    for (range, replacement) in changes.into_iter().rev() {
        if let Some(sel) = &mut selection {
            let start = core::byte_to_char(text, range.start);
            let end = start + text[range.clone()].chars().count();
            let new_end = start + replacement.chars().count();
            for cursor in [&mut sel.primary, &mut sel.secondary] {
                if cursor.index >= end {
                    cursor.index = cursor.index - end + new_end;
                } else if cursor.index > start {
                    cursor.index = cursor.index.min(new_end - 1);
                }
            }
        }
        let end = range.start + replacement.len();
        let before = (!overrides.is_empty()).then(|| text.clone());
        text.replace_range(range.clone(), &replacement);
        stress::rebase_edit(range.clone(), end, marks);
        if let Some(before) = before {
            meter::rebase_at(&before, text, overrides, Some((range, end)));
        }
    }
    if let (Some((ctx, id)), Some(state), Some(selection)) = (editor, &mut state, selection) {
        state.cursor.set_char_range(Some(selection));
        state.clone().store(ctx, id);
        ctx.request_repaint();
    }
}

pub(super) fn numbered(mut text: String) -> String {
    renumber(&mut text, None, &mut vec![], &mut vec![]);
    text
}

pub(super) fn number_secondary(ctx: &egui::Context, id: egui::Id, text: &mut String) {
    renumber(text, Some((ctx, id)), &mut vec![], &mut vec![]);
}

const TYPES: &[&str] = &[
    "Куплет",
    "Припев",
    "Бридж",
    "Предприпев",
    "Постприпев",
    "Проигрыш",
    "Интро",
    "Аутро",
    "Вступление",
    "Заключение",
    "Переход",
    "Рефрен",
    "Соло",
    "Кода",
    "Пауза",
    "Финал",
];

pub(super) struct Change {
    editor: egui::Id,
    bytes: Range<usize>,
    replacement: String,
}

impl PoetApp {
    pub(super) fn number_verses(&mut self, ctx: &egui::Context, id: egui::Id) {
        renumber(
            &mut self.text,
            Some((ctx, id)),
            &mut self.stress_marks,
            &mut self.meter_overrides,
        );
    }

    pub(super) fn change_tag(&mut self, ctx: &egui::Context, change: Change, primary: egui::Id) {
        let Change {
            editor,
            bytes,
            replacement,
        } = change;
        let (source, other) = if editor == primary {
            (&self.text, &self.secondary_text)
        } else {
            (&self.secondary_text, &self.text)
        };
        let mirrored = if self.editor_tab == EditorTab::Cover {
            cover_sync::rename(source, &bytes, other, &replacement)
        } else {
            None
        };
        let changed = source[bytes.clone()] != replacement;
        if !changed && mirrored.is_none() {
            return;
        }
        let mut previous = self.snapshot();
        if editor == primary {
            if changed {
                self.text.replace_range(bytes.clone(), &replacement);
                self.rebase_document_edit(
                    None,
                    Some(edits::Edit {
                        end: bytes.start + replacement.len(),
                        old: bytes,
                    }),
                );
                self.number_verses(ctx, editor);
            }
            if let Some(text) = mirrored.or_else(|| self.missing_cover_template()) {
                self.set_secondary(&mut previous, text);
            }
        } else {
            if changed {
                let mut text = self.secondary_text.clone();
                text.replace_range(bytes, &replacement);
                number_secondary(ctx, editor, &mut text);
                self.set_secondary(&mut previous, text);
            }
            if let Some(text) = mirrored {
                self.replace_tagged_text(text);
            }
        }
        self.push_undo(previous);
        self.last_typing = None;
        ctx.request_repaint();
        self.finish_document_edit("Смена типа тега");
    }
}

fn tag_at(text: &str, index: usize) -> Option<Range<usize>> {
    let byte = core::char_to_byte(text, index);
    let start = text[..byte].rfind('\n').map_or(0, |i| i + 1);
    let line = text[start..].split('\n').next()?;
    formatter::bracketed(line)?;
    Some(start + line.len() - line.trim_start().len()..start + line.trim_end().len())
}

// Route a selected tag through the same whole-line deletion as a caret inside it.
// Typing and pasting still replace just the selected characters.
pub(super) fn prepare_delete(ctx: &egui::Context, id: egui::Id, text: &str) {
    if !ctx.memory(|m| m.has_focus(id)) {
        return;
    }
    let (back, delete) = ctx.input(|i| {
        (
            i.key_pressed(egui::Key::Backspace),
            i.key_pressed(egui::Key::Delete),
        )
    });
    if !back && !delete {
        return;
    }
    let Some(state) = egui::TextEdit::load_state(ctx, id) else {
        return;
    };
    let Some(range) = state.cursor.char_range() else {
        return;
    };
    let [a, b] = range.sorted();
    if a.index != b.index
        && tag_at(text, a.index)
            == Some(core::char_to_byte(text, a.index)..core::char_to_byte(text, b.index))
    {
        focus_poem_cursor(ctx, id, if back { b.index } else { a.index });
    }
}

pub(super) fn select(ctx: &egui::Context, id: egui::Id, start: usize, len: usize) {
    let mut state = egui::TextEdit::load_state(ctx, id).unwrap_or_default();
    state.cursor.set_char_range(Some(CCursorRange::two(
        CCursor::new(start),
        CCursor::new(start + len),
    )));
    state.store(ctx, id);
    ctx.memory_mut(|m| m.request_focus(id));
    ctx.request_repaint();
}

pub(super) fn show(
    ui: &egui::Ui,
    output: &egui::text_edit::TextEditOutput,
    text: &str,
    change: &mut Option<Change>,
) -> bool {
    let ctx = ui.ctx();
    let response = &output.response;
    let id = response.id;
    let popup = id.with("tag_type");
    let clicked = response.clicked() && !ctx.input(|i| i.modifiers.shift);
    let open = ctx.memory(|m| m.is_popup_open(popup));
    if open && response.clicked() {
        ctx.memory_mut(|m| m.close_popup());
        if !clicked {
            return false;
        }
    }
    if response.changed() || (!clicked && !open) {
        if open {
            ctx.memory_mut(|m| m.close_popup());
        }
        return false;
    }
    let index = if clicked {
        let Some(pos) = response.interact_pointer_pos() else {
            return false;
        };
        let local = pos - output.galley_pos;
        let cursor = output.galley.cursor_from_pos(local);
        let Some(row) = output.galley.rows.get(cursor.rcursor.row) else {
            return false;
        };
        if !row.rect.contains(local.to_pos2()) {
            return false;
        }
        cursor.ccursor.index
    } else {
        let Some(index) = ctx.data(|d| d.get_temp::<usize>(popup)) else {
            return false;
        };
        index
    };
    let Some(bytes) = tag_at(text, index) else {
        if open {
            ctx.memory_mut(|m| m.close_popup());
        }
        return false;
    };
    let start = core::byte_to_char(text, bytes.start);
    let len = text[bytes.clone()].chars().count();
    let caret = |i| {
        output
            .galley
            .pos_from_ccursor(CCursor::new(i))
            .translate(output.galley_pos.to_vec2())
    };
    let first = caret(start);
    let last = caret(start + len);
    let rect = first.union(last);
    if clicked {
        let pos = response.interact_pointer_pos().unwrap();
        if !(start..=start + len).contains(&index)
            || (first.y_range().contains(pos.y) && pos.x < first.left())
            || (last.y_range().contains(pos.y) && pos.x > last.right())
        {
            return false;
        }
        select(ctx, id, start, len);
        ctx.data_mut(|d| d.insert_temp(popup, start));
        ctx.memory_mut(|m| m.open_popup(popup));
    } else if !ui.clip_rect().intersects(rect)
        || ctx.input(|i| {
            i.events
                .iter()
                .any(|e| matches!(e, egui::Event::Key { pressed: true, .. }))
        })
    {
        ctx.memory_mut(|m| m.close_popup());
        return false;
    }
    let name = formatter::bracketed(&text[bytes.clone()]).unwrap();
    let (kind, _) = formatter::song_label(name).unwrap_or((name, None));
    let mut anchor = response.clone();
    anchor.rect = rect;
    anchor.rect.set_width(240.);
    let side = if ctx.screen_rect().bottom() - rect.bottom() < 240. {
        egui::AboveOrBelow::Above
    } else {
        egui::AboveOrBelow::Below
    };
    egui::popup_above_or_below_widget(
        ui,
        popup,
        &anchor,
        side,
        egui::PopupCloseBehavior::CloseOnClick,
        |ui| {
            ui.strong("Тип тега");
            ui.separator();
            egui::Grid::new(popup.with("types"))
                .num_columns(2)
                .show(ui, |ui| {
                    for row in TYPES.chunks(2) {
                        for &label in row {
                            let current = kind.to_lowercase() == label.to_lowercase();
                            if ui.selectable_label(current, label).clicked() {
                                // Selecting the current type can fix an older mismatched pair.
                                let replacement = if current {
                                    text[bytes.clone()].to_owned()
                                } else {
                                    format!("[{label}]")
                                };
                                // A vertically constrained menu can overlap its own anchor.
                                // Close explicitly so it cannot intercept the next editor click.
                                ctx.memory_mut(|m| m.close_popup());
                                select(ctx, id, start, replacement.chars().count());
                                *change = Some(Change {
                                    editor: id,
                                    bytes: bytes.clone(),
                                    replacement,
                                });
                            }
                        }
                        ui.end_row();
                    }
                });
        },
    );
    clicked
}
