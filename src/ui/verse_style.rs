//! Keep the poem's text neutral until an ending is being inspected.
use super::*;

pub(super) fn ending(
    format: &mut TextFormat,
    tab: EditorTab,
    selected: bool,
    hovered: bool,
    colors: &Palette,
) {
    let active = selected || (hovered && tab != EditorTab::Stress);
    if active {
        format.color = colors.accent;
    }
    if selected {
        format.background = colors.rhyme_fill;
    }
    if tab == EditorTab::Format {
        let color = if active {
            colors.accent
        } else {
            colors.rhyme_line
        };
        format.underline = Stroke::new(1.0_f32, color);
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
        let normal = style(EditorTab::Format, None, None);
        assert_eq!(normal.color, crate::ui::theme::DARK.ink);
        assert_ne!(normal.underline, Stroke::NONE);
        assert_ne!(normal.underline.color, crate::ui::theme::DARK.accent);
        let hover = style(EditorTab::Format, None, Some(word.start));
        assert_eq!(hover.color, crate::ui::theme::DARK.accent);
        assert_eq!(hover.background, Color32::TRANSPARENT);
        let active = style(EditorTab::Format, Some(word), None);
        assert_eq!(active.color, crate::ui::theme::DARK.accent);
        assert_ne!(active.background, Color32::TRANSPARENT);
        let stress = style(EditorTab::Stress, None, Some(word.start));
        assert_eq!(stress.color, crate::ui::theme::DARK.ink);
        assert_eq!(stress.underline, Stroke::NONE);
        let meter = style(EditorTab::Meter, None, None);
        assert_eq!(meter.underline, Stroke::NONE);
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
                let mut job =
                    layout_parsed(text, None, EditorTab::Format, None, &lines, &theme::DARK);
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
