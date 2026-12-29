//! Keep the poem's text neutral until an ending is being inspected.
use super::*;

pub(super) fn ending(
    format: &mut TextFormat,
    current_line: bool,
    selected: bool,
    hovered: bool,
    colors: &Palette,
) {
    let active = selected || hovered;
    if active {
        format.color = colors.accent;
    }
    if selected {
        format.background = colors.rhyme_fill;
    }
    if current_line || active {
        format.underline = Stroke::new(1.0_f32, if active { colors.accent } else { colors.muted });
    }
}

/// The nearest caret also covers punctuation and all empty space after a line.
/// Check the actual glyph, then map the wrapped row back to the original line.
pub(super) fn hovered_word(
    galley: &egui::Galley,
    pos: egui::Vec2,
    lines: &[core::LineInfo],
) -> Option<usize> {
    let cursor = galley.cursor_from_pos(pos);
    let line = lines.get(cursor.pcursor.paragraph)?;
    let word = line.last_word.as_ref()?;
    let row = galley.rows.get(cursor.rcursor.row)?;
    let column = row
        .glyphs
        .iter()
        .position(|glyph| glyph.logical_rect().contains(pos.to_pos2()))?;
    let index = cursor.pcursor.offset - cursor.rcursor.column + column;
    let byte = line.span.start + core::char_to_byte(galley.text().get(line.span.clone())?, index);
    word.contains(&byte).then_some(word.start)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_interactive_endings_get_a_rhyme_underline() {
        let text = "Заготовил фуража».";
        let lines = core::parse_lines(text);
        let word = lines[0].last_word.as_ref().unwrap();
        let style = |tab, selected, hovered| {
            let job = layout_parsed(text, selected, tab, hovered, &lines, &theme::DARK);
            job.sections
                .into_iter()
                .find(|section| section.byte_range == *word)
                .unwrap()
                .format
        };
        let normal = style(None, None, None);
        assert_eq!(normal.color, theme::DARK.ink);
        assert_eq!(normal.underline, Stroke::NONE);
        let current = style(Some(0), None, None);
        assert_eq!(current.underline.color, theme::DARK.muted);
        let hover = style(None, None, Some(word.start));
        assert_eq!(hover.color, theme::DARK.accent);
        assert_eq!(hover.background, Color32::TRANSPARENT);
        let selected = style(None, Some(word), None);
        assert_eq!(selected.color, theme::DARK.accent);
        assert_ne!(selected.background, Color32::TRANSPARENT);
    }

    #[test]
    fn hover_respects_wrapping_unicode_and_trailing_punctuation() {
        let text = "[Куплет]\n— «Ещё одна долгая строка, за́мок и фуража».";
        let lines = core::parse_lines(text);
        let word = lines[1].last_word.as_ref().unwrap();
        let ctx = egui::Context::default();
        configure_style(&ctx);
        let _ = ctx.run(Default::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                let mut job = layout_parsed(text, None, None, None, &lines, &theme::DARK);
                job.wrap.max_width = 174.0;
                compact_written_accents(&mut job);
                let galley = hanging::layout(ui, job);
                assert!(galley.rows.len() > 2);
                let mut byte = 0;
                for row in &galley.rows {
                    for glyph in &row.glyphs {
                        if glyph.chr != '\u{301}' {
                            let pos = glyph.logical_rect().center().to_vec2();
                            assert_eq!(
                                hovered_word(&galley, pos, &lines),
                                word.contains(&byte).then_some(word.start),
                                "glyph {} at byte {byte}",
                                glyph.chr
                            );
                        }
                        byte += glyph.chr.len_utf8();
                    }
                    byte += usize::from(row.ends_with_newline);
                    let blank = row.rect.right_center().to_vec2() + egui::vec2(50.0, 0.0);
                    assert_eq!(hovered_word(&galley, blank, &lines), None);
                }
                assert_eq!(byte, text.len());
            });
        });
    }
}
