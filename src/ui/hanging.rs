use std::{ops::Range, sync::Arc};

use eframe::egui::{
    self,
    epaint::text::{Fonts, Glyph, LayoutJob, Row},
    Galley, Rect,
};

// Both margins must be inside TextEdit's clip and pointer target.
const MAX_LEFT: f32 = 42.0;
const RIGHT: f32 = 28.0;

/// Number of leading marks (including a dialogue space) and their advance.
fn opening(glyphs: &[Glyph]) -> (usize, f32) {
    let mut i = 0;
    while let Some(g) = glyphs.get(i) {
        if g.pos.x - glyphs[0].pos.x > MAX_LEFT {
            break;
        }
        match g.chr {
            '«' | '‹' | '„' | '“' | '‚' | '‘' | '"' | '\'' | '(' | '{' | '…' => i += 1,
            '—' | '–' | '-' => {
                let space = glyphs
                    .get(i + 1)
                    .is_some_and(|g| matches!(g.chr, ' ' | '\u{a0}' | '\u{202f}'));
                if !space && g.chr == '-' {
                    break;
                }
                i += 1 + usize::from(space);
            }
            '.' if glyphs[i..].iter().take(3).map(|g| g.chr).eq("...".chars()) => i += 3,
            _ => break,
        }
    }
    // Keep explicit indentation, headings and standalone punctuation in place.
    match glyphs.get(i) {
        Some(g) if i > 0 && g.chr.is_alphanumeric() => {
            (i, (g.pos.x - glyphs[0].pos.x).min(MAX_LEFT))
        }
        _ => (0, 0.0),
    }
}

// Only long lines can expose another opening mark after a soft wrap.
pub(super) fn left_margin(galley: &Galley, width: f32) -> f32 {
    let mut margin = 0.0_f32;
    for row in &galley.rows {
        margin = margin.max(opening(&row.glyphs).1);
        if row.rect.width() > width - MAX_LEFT - RIGHT {
            for (i, g) in row.glyphs.iter().enumerate() {
                if g.chr.is_whitespace() {
                    margin = margin.max(opening(&row.glyphs[i + 1..]).1);
                }
            }
        }
    }
    margin
}

fn closing(c: char) -> bool {
    ".,:;!?…»›”’“\"')]}—–".contains(c)
}

/// Prefer a word boundary. Only the final punctuation and its following
/// space may occupy the right margin. Measure using the actual shaped glyphs.
fn row_len(glyphs: &[Glyph], available: f32, prefix: usize) -> usize {
    let edge = glyphs[0].pos.x + available;
    let mut space = None;
    let mut hyphen = None;
    for (i, g) in glyphs.iter().enumerate().skip(prefix) {
        let separator = g.chr.is_whitespace() && !matches!(g.chr, '\u{a0}' | '\u{202f}');
        if g.max_x() > edge && g.chr != '\u{301}' {
            let in_margin = g.max_x() <= edge + RIGHT && (closing(g.chr) || separator);
            if !in_margin {
                return space.or(hyphen).unwrap_or(i.max(prefix + 1));
            }
        }
        if separator {
            space = Some(i + 1);
        } else if g.chr == '-' {
            hyphen = Some(i + 1);
        }
    }
    glyphs.len()
}

/// Ask egui to paint a soft-wrapped fragment, including its original
/// backgrounds and underlines. Restore indices into the document's formats.
fn fragment(fonts: &Fonts, job: &LayoutJob, bytes: Range<usize>) -> Row {
    let first = job
        .sections
        .partition_point(|s| s.byte_range.end <= bytes.start);
    let mut part = LayoutJob::default();
    for section in &job.sections[first..] {
        if section.byte_range.start >= bytes.end {
            break;
        }
        let start = section.byte_range.start.max(bytes.start);
        let end = section.byte_range.end.min(bytes.end);
        part.append(&job.text[start..end], 0.0, section.format.clone());
    }
    let mut row = fonts.layout_job(part).rows[0].clone();
    row.section_index_at_start += first as u32;
    for glyph in &mut row.glyphs {
        glyph.section_index += first as u32;
    }
    row
}

fn place(out: &mut Galley, mut row: Row, indent: f32) {
    // Move hit boxes, caret positions and the rendered mesh together.
    let delta = egui::vec2(indent, out.rect.bottom() - row.rect.top());
    row.rect = row.rect.translate(delta);
    for glyph in &mut row.glyphs {
        glyph.pos += delta;
    }
    row.visuals.mesh.translate(delta);
    row.visuals.mesh_bounds = row.visuals.mesh_bounds.translate(delta);
    out.rect = out.rect.union(row.rect);
    out.mesh_bounds = out.mesh_bounds.union(row.visuals.mesh_bounds);
    out.num_vertices += row.visuals.mesh.vertices.len();
    out.num_indices += row.visuals.mesh.indices.len();
    out.rows.push(row);
}

fn reflow(fonts: &Fonts, source: &Arc<Galley>, width: f32) -> Arc<Galley> {
    let margin = left_margin(source, width);
    if margin == 0.0 && source.rect.width() <= width - RIGHT {
        return source.clone();
    }
    let mut out = Galley {
        job: source.job.clone(),
        rows: Vec::with_capacity(source.rows.len()),
        rect: Rect::ZERO,
        mesh_bounds: Rect::NOTHING,
        num_vertices: 0,
        num_indices: 0,
        pixels_per_point: source.pixels_per_point,
        elided: false,
    };
    let mut byte = 0;
    for row in &source.rows {
        let mut rest = row.glyphs.as_slice();
        loop {
            let (prefix, hang) = opening(rest);
            let indent = (margin - hang).max(0.0);
            let available = (width - indent - RIGHT).max(1.0);
            let n = if rest.is_empty() || row.rect.width() <= available {
                rest.len()
            } else {
                row_len(rest, available, prefix)
            };
            let start = byte;
            byte += rest[..n].iter().map(|g| g.chr.len_utf8()).sum::<usize>();
            if n == row.glyphs.len() {
                place(&mut out, row.clone(), indent);
                break;
            }
            let mut piece = fragment(fonts, &source.job, start..byte);
            rest = &rest[n..];
            piece.ends_with_newline = rest.is_empty() && row.ends_with_newline;
            place(&mut out, piece, indent);
            if rest.is_empty() {
                break;
            }
        }
        byte += usize::from(row.ends_with_newline);
    }
    Arc::new(out)
}

pub(super) fn layout(ui: &egui::Ui, mut job: LayoutJob) -> Arc<Galley> {
    let width = job.wrap.max_width;
    job.wrap.max_width = f32::INFINITY;
    let source = ui.fonts(|fonts| fonts.layout_job(job));
    // egui reuses this Arc until the text, styles or font atlas change.
    // Keep only the most recent reflow for this editor.
    let id = ui.make_persistent_id("hanging_punctuation");
    type Cached = (Arc<Galley>, f32, Arc<Galley>);
    if let Some((previous, w, result)) = ui.data(|data| data.get_temp::<Cached>(id)) {
        if w == width && Arc::ptr_eq(&previous, &source) {
            return result;
        }
    }
    let result = ui.fonts(|fonts| reflow(fonts, &source, width));
    ui.data_mut(|data| data.insert_temp(id, (source, width, result.clone())));
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::{compact_written_accents, configure_style, layout_poem, verse_font};

    fn with_ui(scale: f32, mut test: impl FnMut(&egui::Ui)) {
        let ctx = egui::Context::default();
        configure_style(&ctx);
        ctx.set_pixels_per_point(scale);
        let _ = ctx.run(Default::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| test(ui));
        });
    }

    fn poem(text: &str, width: f32) -> LayoutJob {
        let mut job = layout_poem(text, None, false);
        for section in &mut job.sections {
            if section.format.font_id.size == 21.0 {
                section.format.font_id = verse_font(21.0);
            }
        }
        compact_written_accents(&mut job);
        job.wrap.max_width = width;
        job
    }

    #[test]
    fn aligns_initial_letters_without_moving_titles_or_explicit_indents() {
        let text =
            "[Куплет]\nЛес\n«Лес»\n— Лес\n—\u{a0}«Лес!»\n(Лес)\n…Лес\n...Лес\n„Лес“\n  Лес\n—\n\n";
        for scale in [1.0, 1.25, 1.5] {
            with_ui(scale, |ui| {
                let galley = layout(ui, poem(text, 400.0));
                let left = galley.rows[1].rect.left();
                assert!(left > 0.0);
                assert_eq!(galley.text(), text);
                assert_eq!(galley.rows.len(), text.split('\n').count());
                for (i, row) in galley.rows.iter().enumerate() {
                    assert!(row.rect.left() >= 0.0);
                    if (1..=8).contains(&i) {
                        let letter = row.glyphs.iter().find(|g| g.chr == 'Л').unwrap();
                        assert!((letter.pos.x - left).abs() < 0.1, "{}", row.text());
                    } else {
                        assert_eq!(row.rect.left(), left, "{}", row.text());
                    }
                }
            });
        }
    }

    #[test]
    fn margins_follow_the_document_and_keep_dialogue_with_the_first_word() {
        with_ui(1.0, |ui| {
            let plain = layout(ui, poem("Свет\nТень", 400.0));
            assert_eq!(plain.rows[0].rect.left(), 0.0);
            let quoted = layout(ui, poem("«Свет»\nТень", 400.0));
            assert_eq!(quoted.rows[0].rect.left(), 0.0);
            assert_eq!(quoted.rows[0].glyphs[1].pos.x, quoted.rows[1].rect.left());
            let text = "— Длинноедлинноеслово";
            let narrow = layout(ui, poem(text, 120.0));
            assert!(narrow.rows.len() > 1);
            assert!(narrow.rows[0].text().starts_with("— Д"));
            assert!(narrow.rows.iter().all(|row| row.rect.right() <= 120.0));
            assert_eq!(narrow.rows.iter().map(Row::text).collect::<String>(), text);
        });
    }

    #[test]
    fn punctuation_can_overhang_but_letters_wrap_with_their_word() {
        with_ui(1.0, |ui| {
            let text = "Вот лес! «До́м».\nВот леса\n«Да»";
            let wide = layout(ui, poem(text, f32::INFINITY));
            let edge = wide.rows[0].glyphs[6].max_x();
            let width = edge + RIGHT;
            let galley = layout(ui, poem(text, width));
            assert_eq!(galley.rows[0].text(), "Вот лес! ");
            assert!(galley.rows[0].glyphs[7].max_x() > edge);
            assert!(!galley.rows[0].ends_with_newline);
            assert_eq!(galley.rows[1].text(), "«До́м».");
            assert!(galley.rows[1].ends_with_newline);
            assert_eq!(galley.rows[1].glyphs[1].pos.x, galley.rows[0].rect.left());
            assert_eq!(galley.rows[2].text(), "Вот ");
            assert_eq!(galley.rows[3].text(), "леса");
            assert!(galley.rect.right() <= width);
            assert_eq!(galley.text(), text);
            let mut index = 0;
            let mut byte = 0;
            for row in &galley.rows {
                for g in &row.glyphs {
                    let section = &galley.job.sections[g.section_index as usize];
                    assert!(section.byte_range.contains(&byte));
                    if g.advance_width > 1.0 {
                        let pos = egui::vec2(g.pos.x + 0.5, row.rect.center().y);
                        let cursor = galley.cursor_from_pos(pos);
                        assert_eq!(cursor.ccursor.index, index);
                        assert_eq!(galley.pos_from_cursor(&cursor).left(), g.pos.x);
                    }
                    index += 1;
                    byte += g.chr.len_utf8();
                }
                index += usize::from(row.ends_with_newline);
                byte += usize::from(row.ends_with_newline);
            }
            assert_eq!(byte, text.len());
            assert_eq!(index, text.chars().count());
        });
    }
}
