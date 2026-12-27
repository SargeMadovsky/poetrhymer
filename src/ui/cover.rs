use super::*;

pub(super) fn original_id(document: &str) -> egui::Id {
    egui::Id::new(("cover_original", document))
}

use formatter::alignment::{counts, groups, total, Count};
use std::ops::Range;

// Pair logical lines for the counters only. Each editor lays out its own text.
struct Comparison {
    left: Range<usize>,
    right: Range<usize>,
    counts: (Option<Count>, Option<Count>),
}

fn comparisons(a: &str, b: &str) -> Vec<Comparison> {
    let left: Vec<_> = a.split('\n').collect();
    let right: Vec<_> = b.split('\n').collect();
    let (ac, bc) = (counts(a), counts(b));
    let mut rows = Vec::new();
    let (mut x, mut y) = (0, 0);
    for (i, j) in formatter::section_pairs(&left, &right)
        .into_iter()
        .chain([(left.len(), right.len())])
    {
        for (l, r) in groups(&ac[x..i], &bc[y..j]) {
            rows.push(Comparison {
                left: x..x + l,
                right: y..y + r,
                counts: (total(&ac[x..x + l]), total(&bc[y..y + r])),
            });
            x += l;
            y += r;
        }
        if i < left.len() {
            rows.push(Comparison {
                left: i..i + 1,
                right: j..j + 1,
                counts: (None, None),
            });
            x = i + 1;
            y = j + 1;
        }
    }
    rows
}

fn matched(a: Option<Count>, b: Option<Count>) -> bool {
    matches!((a,b), (Some(x), Some(y)) if x.value > 0 && x.value == y.value)
}

pub(super) fn summary(ui: &mut egui::Ui, original: &str, text: &str, compact: bool) {
    let mut total = 0;
    let mut same = 0;
    let mut approx = false;
    for row in comparisons(original, text) {
        let (a, b) = row.counts;
        if a.is_some() || b.is_some() {
            total += 1;
        }
        if matched(a, b) {
            same += 1;
        }
        approx |= a.unwrap_or_default().approximate || b.unwrap_or_default().approximate;
    }
    let prefix = if approx { "≈ " } else { "" };
    let color = if total > 0 && total == same {
        palette(ui).success
    } else {
        palette(ui).muted
    };
    let caption = if compact { "" } else { "Совпало " };
    ui.colored_label(color, format!("{prefix}{caption}{same}/{total}"))
        .on_hover_text("Счётчики идут по строкам кавера. Наведите на число, чтобы увидеть обе фразы. Две короткие строки могут соответствовать одной длинной. Знак ≈ означает оценку по группам латинских гласных.\nОригинал сохраняется в .txt, текст кавера — в .cover.");
}

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Column {
    Original,
    Cover,
}

impl Column {
    fn other(self) -> Self {
        match self {
            Self::Original => Self::Cover,
            Self::Cover => Self::Original,
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Original => "Оригинал",
            Self::Cover => "Ваш кавер",
        }
    }

    fn editor_id(self, document: &str) -> egui::Id {
        match self {
            Self::Original => original_id(document),
            Self::Cover => draft_id(document),
        }
    }
}

pub(super) struct Pair {
    primary_on_left: bool,
    secondary_role: Column,
    pub width: f32,
    left_inset: f32,
    secondary_width: f32,
    gap: f32,
    secondary: Arc<egui::Galley>,
    pub primary: Arc<egui::Galley>,
    counters: Vec<(f32, Comparison)>,
}

// Use the first rendered row of each logical line. Soft wrapping in one
// editor must never move a line, selection or caret in the other editor.
fn line_centers(galley: &egui::Galley) -> Vec<f32> {
    let mut centers = Vec::new();
    let mut first = true;
    for row in &galley.rows {
        if first {
            centers.push(row.rect.center().y);
        }
        first = row.ends_with_newline;
    }
    centers
}

fn counters(original: &egui::Galley, draft: &egui::Galley) -> Vec<(f32, Comparison)> {
    let source_y = line_centers(original);
    let draft_y = line_centers(draft);
    let mut result = Vec::new();
    for pair in comparisons(original.text(), draft.text()) {
        if matches!(pair.counts, (None, None)) {
            continue;
        }
        let y = if !pair.right.is_empty() {
            // Center a grouped count between the two short cover lines.
            (draft_y[pair.right.start] + draft_y[pair.right.end - 1]) / 2.
        } else {
            // A missing cover line has no anchor. Only use free space
            // below the draft, never paint over a later verse or tag.
            let y = source_y[pair.left.start];
            if !draft.text().is_empty() && draft_y.last().is_some_and(|last| y < last + 18.) {
                continue;
            }
            y
        };
        result.push((y, pair));
    }
    result
}

fn original_layout(ui: &egui::Ui, text: &str, width: f32) -> Arc<egui::Galley> {
    let lines = core::parse_lines(text);
    let mut job = layout_parsed(text, None, EditorTab::Cover, None, &lines, palette(ui));
    job.wrap.max_width = width;
    for part in &mut job.sections {
        part.format.font_id = if part.format.font_id.size == 17. {
            fonts::verse_detail(17.)
        } else {
            verse_font(21.)
        };
    }
    compact_written_accents(&mut job);
    ui.fonts(|fonts| fonts.layout_job(job))
}

const GAP: f32 = 68.;

fn dividers(
    ui: &mut egui::Ui,
    header: egui::Rect,
    total: f32,
    auto_inset: f32,
    saved: &mut Option<[u16; 3]>,
) -> [f32; 3] {
    let half = (total - GAP) / 2.;
    let auto = [auto_inset, half, half + GAP];
    let min_side = half.clamp(0., 132.);
    let [mut inset, mut left, mut right] = saved
        .map(|values| values.map(|v| (v as f32 * total / 10000.).round()))
        .unwrap_or(auto);
    left = left.clamp(min_side, (total - min_side - GAP).max(min_side));
    right = right.clamp(left + GAP, (total - min_side).max(left + GAP));
    inset = inset.min(left - min_side);
    let colors = palette(ui);
    for (i, offset) in [left, right].into_iter().enumerate() {
        let x = header.left() + offset;
        let rect = egui::Rect::from_min_max(
            egui::pos2(x - 6., header.top()),
            egui::pos2(x + 6., ui.max_rect().bottom()),
        );
        let handle = ui
            .interact(
                rect,
                ui.make_persistent_id(("cover_divider", i)),
                egui::Sense::click_and_drag(),
            )
            .on_hover_and_drag_cursor(egui::CursorIcon::ResizeHorizontal);
        if handle.double_clicked() {
            *saved = None;
            ui.ctx().request_repaint();
            return auto;
        }
        if handle.dragged() {
            if let Some(pos) = handle.interact_pointer_pos() {
                let target = pos.x - header.left();
                if i == 0 {
                    left = target.clamp(min_side, (total - min_side - GAP).max(min_side));
                    right = right.max(left + GAP);
                } else {
                    right = target.clamp(min_side + GAP, (total - min_side).max(min_side + GAP));
                    left = left.min(right - GAP);
                }
                inset = inset.min(left - min_side);
                *saved = Some([inset, left, right].map(|x| (x * 10000. / total).round() as u16));
            }
        }
        let hot = handle.hovered() || handle.dragged();
        let x = header.left() + if i == 0 { left } else { right };
        let color = if hot { colors.accent } else { colors.rule };
        ui.painter()
            .vline(x, rect.y_range(), Stroke::new(1.0_f32, color));
        ui.painter().vline(
            x,
            header.y_range().shrink(5.),
            Stroke::new(3.0_f32, if hot { color } else { colors.muted }),
        );
        handle.on_hover_text("Потяните, чтобы изменить ширину. Двойной щелчок вернёт автоширину.");
    }
    [inset, left, right]
}

impl Pair {
    pub fn new(
        ui: &mut egui::Ui,
        primary: &str,
        secondary: &str,
        primary_role: Column,
        cover_first: bool,
        saved: &mut Option<[u16; 3]>,
        layout: &mut impl FnMut(&egui::Ui, &str, f32) -> Arc<egui::Galley>,
    ) -> Self {
        let left_role = if cover_first {
            Column::Cover
        } else {
            Column::Original
        };
        let primary_on_left = primary_role == left_role;
        let (left_text, right_text) = if primary_on_left {
            (primary, secondary)
        } else {
            (secondary, primary)
        };
        let total = (ui.available_width() - 12.).max(240.);
        let padding = 2. * ui.spacing().button_padding.x;
        let width = (total - GAP) / 2. - padding;
        // Keep the counts and draft steady while bringing short originals
        // closer. Reserve a little typing room and grow in small steps.
        let auto = saved
            .is_none()
            .then(|| original_layout(ui, left_text, width));
        let left_inset = auto.as_ref().map_or(0., |galley| {
            let longest = galley
                .rows
                .iter()
                .map(|row| row.rect.width())
                .fold(0.0, f32::max);
            let preferred = ((longest + 8.) / 32.).ceil() * 32.;
            (width - preferred.max(224.)).max(0.)
        });
        let colors = palette(ui);
        let (header, _) =
            ui.allocate_exact_size(egui::vec2(ui.available_width(), 28.), egui::Sense::hover());
        let [left_inset, start, end] = dividers(ui, header, total, left_inset, saved);
        let gap = end - start;
        let left_width = start - left_inset - padding;
        let width = total - end - padding;
        let mut left = auto
            .filter(|_| saved.is_none())
            .unwrap_or_else(|| original_layout(ui, left_text, left_width));
        for (x, label) in [
            (left_inset, left_role.label()),
            (end, left_role.other().label()),
        ] {
            ui.painter().text(
                header.left_center() + egui::vec2(x + ui.spacing().button_padding.x, 0.),
                egui::Align2::LEFT_CENTER,
                label,
                FontId::proportional(16.),
                colors.ink,
            );
        }
        ui.painter().text(
            header.left_center() + egui::vec2(start + gap / 2., 0.),
            egui::Align2::CENTER_CENTER,
            "Слоги",
            FontId::proportional(13.),
            colors.muted,
        );
        ui.separator();
        let mut right = if primary_on_left {
            left = layout(ui, left_text, left_width);
            original_layout(ui, right_text, width)
        } else {
            layout(ui, right_text, width)
        };
        let counters = if cover_first {
            counters(&right, &left)
        } else {
            counters(&left, &right)
        };
        // Return galleys by editor role. Only the view uses physical coordinates.
        if primary_on_left {
            std::mem::swap(&mut left, &mut right);
        }
        Self {
            primary_on_left,
            secondary_role: primary_role.other(),
            width: if primary_on_left { left_width } else { width },
            left_inset,
            secondary_width: if primary_on_left { width } else { left_width },
            gap,
            secondary: left,
            primary: right,
            counters,
        }
    }

    pub fn show_secondary(
        &self,
        ui: &mut egui::Ui,
        text: &mut String,
        height: f32,
        document: &str,
        tag_change: &mut Option<tag_menu::Change>,
    ) -> Option<usize> {
        ui.spacing_mut().item_spacing.x = 0.;
        ui.add_space(self.left_inset);
        let padding = ui.spacing().button_padding;
        let start = ui.cursor().left_top();
        let left_width = if self.primary_on_left {
            self.width
        } else {
            self.secondary_width
        };
        let edge = start.x + left_width + 2. * padding.x;
        let x = if self.primary_on_left {
            edge + self.gap
        } else {
            start.x
        };
        let rect = egui::Rect::from_min_size(
            egui::pos2(x, start.y),
            egui::vec2(self.secondary_width + 2. * padding.x, height),
        );
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect));
        let mut layout = |ui: &egui::Ui, text: &str, width: f32| {
            if self.secondary.text() == text {
                self.secondary.clone()
            } else {
                original_layout(ui, text, width)
            }
        };
        let id = self.secondary_role.editor_id(document);
        tag_menu::prepare_delete(ui.ctx(), id, text);
        let output = multiline_input(
            &child,
            &mut edits::Buffer {
                text,
                edit: &mut None,
            },
        )
        .id(id)
        .layouter(&mut layout)
        .font(verse_font(21.))
        .desired_width(self.secondary_width)
        .desired_rows(1)
        .min_size(egui::vec2(0., height))
        .frame(false)
        .hint_text(match self.secondary_role {
            Column::Original => "Вставьте оригинал…",
            Column::Cover => "Напишите свою версию…",
        })
        .show(&mut child);
        tag_menu::show(&child, &output, text, tag_change);
        if output.response.changed() && tag_menu::tags_changed(self.secondary.text(), text) {
            tag_menu::number_secondary(ui.ctx(), id, text);
        }
        ui.ctx()
            .accesskit_node_builder(id, |node| node.set_label(self.secondary_role.label()));
        ui.set_min_height(output.response.rect.height());
        self.paint_counts(ui, edge + self.gap / 2., output.galley_pos.y);
        if !self.primary_on_left {
            ui.add_space(left_width + 2. * padding.x + self.gap);
        }
        output.response.changed().then(|| {
            egui::TextEdit::load_state(ui.ctx(), id)
                .and_then(|state| state.cursor.char_range())
                .map_or_else(|| text.chars().count(), |range| range.primary.index)
        })
    }

    fn paint_counts(&self, ui: &egui::Ui, x: f32, y: f32) {
        let colors = palette(ui);
        let (original, draft) = if self.secondary_role == Column::Original {
            (&self.secondary, &self.primary)
        } else {
            (&self.primary, &self.secondary)
        };
        let cover_first = self.primary_on_left == (self.secondary_role == Column::Original);
        for (i, (center, pair)) in self.counters.iter().enumerate() {
            let (a, b) = if cover_first {
                (pair.counts.1, pair.counts.0)
            } else {
                pair.counts
            };
            let pos = egui::pos2(x, y + center);
            if !ui.clip_rect().expand(20.).contains(pos) {
                continue;
            }
            let color = if matched(a, b) {
                colors.success
            } else {
                colors.error
            };
            let label = |v: Option<Count>| match v {
                None => "–".to_owned(),
                Some(Count {
                    first: Some(first),
                    value,
                    approximate,
                    ..
                }) => format!(
                    "{}{first}+{}",
                    if approximate { "≈" } else { "" },
                    value - first
                ),
                Some(c) if c.approximate => format!("≈{}", c.value),
                Some(c) => c.value.to_string(),
            };
            let text = format!("{} / {}", label(a), label(b));
            let width = ui
                .painter()
                .layout_no_wrap(text.clone(), FontId::proportional(14.), color)
                .size()
                .x;
            let rect = ui.painter().text(
                pos,
                egui::Align2::CENTER_CENTER,
                text,
                FontId::proportional(14. * ((self.gap - 4.) / width).min(1.)),
                color,
            );
            ui.interact(
                rect.expand2(egui::vec2(1., 4.)),
                ui.make_persistent_id(("cover_count", i)),
                egui::Sense::hover(),
            )
            .on_hover_ui(|ui| {
                for (name, galley, range) in [
                    ("Оригинал", original, &pair.left),
                    ("Ваш кавер", draft, &pair.right),
                ] {
                    let phrase = galley
                        .text()
                        .split('\n')
                        .skip(range.start)
                        .take(range.len())
                        .collect::<Vec<_>>()
                        .join("\n");
                    ui.strong(name);
                    ui.label(if phrase.trim().is_empty() {
                        "—"
                    } else {
                        &phrase
                    });
                }
            });
        }
    }
}

pub(super) fn draft_id(document: &str) -> egui::Id {
    egui::Id::new(("cover_first_draft", document))
}

impl PoetApp {
    pub(super) fn paste_original(&mut self, ctx: &egui::Context, editor: egui::Id) {
        let id = if self.original_is_primary() {
            editor
        } else {
            original_id(&self.document_id)
        };
        if !ctx.memory(|m| m.has_focus(id))
            || !ctx.input(|i| i.events.iter().any(|e| matches!(e, egui::Event::Paste(_))))
        {
            return;
        }
        let (left, right) = self.cover_texts();
        let range = egui::TextEdit::load_state(ctx, id)
            .and_then(|s| s.cursor.char_range())
            .map(|r| {
                let (a, b) = (r.primary.index, r.secondary.index);
                core::char_to_byte(left, a.min(b))..core::char_to_byte(left, a.max(b))
            })
            .unwrap_or(left.len()..left.len());
        let before = &left[..range.start];
        let after = &left[range.end..];
        let inline = !before.rsplit('\n').next().unwrap_or("").trim().is_empty()
            || !after.split('\n').next().unwrap_or("").trim().is_empty();
        let Some(input) = ctx.input_mut(|i| {
            let index = i.events.iter().position(|e| {
                matches!(e,egui::Event::Paste(s)
                if !s.trim().is_empty() && (!inline || s.contains(['\n','\r'])))
            })?;
            let egui::Event::Paste(s) = i.events.remove(index) else {
                unreachable!()
            };
            Some(s)
        }) else {
            return;
        };
        let (source, template) = formatter::paste_original(&format!("{before}{input}{after}"));
        let source = tag_menu::numbered(source);
        let template = tag_menu::numbered(template);
        let empty = formatter::empty_cover_template(left, right);
        let draft = if empty { template } else { right.to_owned() };
        self.apply_columns(source, draft, true);
        if empty {
            // Begin typing on the first lyric row, not inside its heading.
            let mut cursor = 0;
            for line in self.secondary_text.split('\n') {
                if !line.trim().is_empty() && formatter::bracketed(line).is_none() {
                    break;
                }
                cursor += line.chars().count() + 1;
            }
            // Empty lyric rows have no characters in the template.
            self.requested_cursor = None;
            focus_poem_cursor(
                ctx,
                draft_id(&self.document_id),
                cursor.min(self.secondary_text.chars().count()),
            );
        }
        ctx.request_repaint();
    }

    // Transform only the focused cover paste before TextEdit consumes
    // it, so selection replacement, caret placement and undo stay native.
    pub(super) fn prepare_cover_paste(&self, ctx: &egui::Context, editor: egui::Id) -> bool {
        let first = self.original_is_primary();
        let id = if first {
            draft_id(&self.document_id)
        } else {
            editor
        };
        if !ctx.memory(|m| m.has_focus(id))
            || !ctx.input(|i| i.events.iter().any(|e| matches!(e, egui::Event::Paste(_))))
        {
            return false;
        }
        let (original, draft) = self.cover_texts();
        let mut state = egui::TextEdit::load_state(ctx, id).unwrap_or_default();
        let range = state
            .cursor
            .char_range()
            .map(|r| {
                let a = r.primary.index;
                let b = r.secondary.index;
                core::char_to_byte(draft, a.min(b))..core::char_to_byte(draft, a.max(b))
            })
            .unwrap_or(draft.len()..draft.len());
        let whole = range == (0..draft.len());
        let before = &draft[..range.start];
        let after = &draft[range.end..];
        let inline = !before.rsplit('\n').next().unwrap_or("").trim().is_empty()
            || !after.split('\n').next().unwrap_or("").trim().is_empty();
        let mut replacement = None;
        ctx.input_mut(|i| {
            for event in &mut i.events {
                let egui::Event::Paste(contents) = event else {
                    continue;
                };
                if contents.trim().is_empty() {
                    continue;
                }
                let multiline = contents.trim_end().contains(['\n', '\r']);
                if whole {
                    *contents = formatter::cover_paste(original, contents);
                // Clicking a template tag selects it. A multiline paste still
                // fills the empty template instead of leaving its rows behind.
                } else if (range.is_empty()
                    || (multiline && formatter::bracketed(&draft[range.clone()]).is_some()))
                    && (multiline || draft.trim().is_empty() || range.start == 0)
                    && formatter::empty_cover_template(original, draft)
                {
                    replacement = Some(0..draft.len());
                    *contents = formatter::cover_paste(original, contents);
                } else if !inline && multiline {
                    let start = before.matches('\n').count();
                    let mut count = draft[range.clone()].matches('\n').count() + 1;
                    // Fill vacant rows in an unfinished stanza rather than
                    // pushing subsequent sections down. Never select lyrics.
                    if range.is_empty() {
                        let vacant = after.split('\n').take_while(|line| line.is_empty()).count();
                        count = vacant.min(contents.lines().count()).max(1);
                        if count > 1 {
                            replacement = Some(range.start..range.start + count - 1);
                        }
                    }
                    let rows = original
                        .split('\n')
                        .skip(start)
                        .take(count)
                        .collect::<Vec<_>>()
                        .join("\n");
                    *contents = formatter::cover_paste(&rows, contents);
                } else if !inline {
                    *contents = formatter::cover_paste("", contents);
                }
            }
        });
        if let Some(bytes) = replacement {
            state
                .cursor
                .set_char_range(Some(egui::text::CCursorRange::two(
                    egui::text::CCursor::new(core::byte_to_char(draft, bytes.start)),
                    egui::text::CCursor::new(core::byte_to_char(draft, bytes.end)),
                )));
            state.store(ctx, id);
        }
        true
    }

    pub(super) fn original_is_primary(&self) -> bool {
        !self.right_chosen
    }

    pub(super) fn cover_texts(&self) -> (&str, &str) {
        if self.original_is_primary() {
            (&self.text, &self.secondary_text)
        } else {
            (&self.secondary_text, &self.text)
        }
    }

    pub(super) fn apply_columns(&mut self, original: String, text: String, right_chosen: bool) {
        let (original, text, right_chosen) = if right_chosen && !formatter::has_lyrics(&text) {
            (text, original, false)
        } else {
            (original, text, right_chosen)
        };
        let promoted = !self.right_chosen && right_chosen;
        let mut previous = self.snapshot();
        previous.cover_position = Some(self.right_chosen);
        self.right_chosen = right_chosen;
        if original != self.secondary_text {
            let before = std::mem::replace(&mut self.secondary_text, original);
            previous.cover_edit = Some((before, self.secondary_text.clone()));
        }
        self.push_undo(previous);
        self.last_typing = None;
        self.replace_tagged_text(text);
        self.after_document_change("Колонки кавера");
        if promoted && !self.status_is_error {
            self.set_status(
                if self.secondary_text.is_empty() {
                    "Кавер стал основным текстом."
                } else {
                    "Кавер стал основным текстом. Оригинал доступен в режиме «Кавер»."
                },
                false,
            );
        }
        self.requested_cursor = Some(0);
    }

    pub(super) fn cover_controls(&mut self, ui: &mut egui::Ui) {
        let (original, draft) = self.cover_texts();
        let can_transfer = !original.is_empty() && formatter::empty_cover_template(original, draft);
        let hint = if original.is_empty() {
            "Сначала добавьте оригинал."
        } else {
            "В кавере уже есть текст."
        };
        let (copy_label, move_label) = if self.panels.cover_first {
            ("Копировать влево", "Переместить влево")
        } else {
            ("Копировать вправо", "Переместить вправо")
        };
        let (copy, transfer, swap) = ui
            .horizontal_wrapped(|ui| {
                let copy = ui
                    .add_enabled(can_transfer, egui::Button::new(copy_label))
                    .on_disabled_hover_text(hint)
                    .clicked();
                let transfer = ui
                    .add_enabled(can_transfer, egui::Button::new(move_label))
                    .on_disabled_hover_text(hint)
                    .clicked();
                let swap = ui
                    .button("Поменять местами")
                    .on_hover_text("Изменить порядок колонок. Оригинал и кавер сохранят свои роли.")
                    .clicked();
                (copy, transfer, swap)
            })
            .inner;
        if swap {
            self.panels.cover_first = !self.panels.cover_first;
            self.save_layout();
        } else if copy || transfer {
            self.apply_columns(
                if copy { original.into() } else { String::new() },
                original.into(),
                true,
            );
        }
    }
}
