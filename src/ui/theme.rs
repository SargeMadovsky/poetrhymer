//! Both appearances use the same metrics. All custom painters read the palette of their UI.
use super::*;

pub(crate) struct Palette {
    pub ink: Color32,
    pub muted: Color32,
    pub canvas: Color32,
    pub panel: Color32,
    pub surface: Color32,
    pub rule: Color32,
    pub accent: Color32,
    pub selection: Color32,
    pub hover: Color32,
    pub pressed: Color32,
    pub open: Color32,
    pub error: Color32,
    pub success: Color32,
    pub section: Color32,
    pub manual: Color32,
    pub unresolved: Color32,
    pub rhyme_fill: Color32,
    pub rhyme_line: Color32,
    pub rhyme_medium: Color32,
    pub replace_fill: Color32,
    pub outline_hover: Color32,
    pub outline_pressed: Color32,
    pub outline_selected: Color32,
    pub beat: Color32,
    pub extra: Color32,
    pub meter_extra: Color32,
    pub meter_missed: Color32,
    pub meter_strong: Color32,
    pub meter_weak: Color32,
    pub meter_gap: Color32,
    pub meter_hover: Color32,
    pub grid_match: Color32,
    pub grid_match_edge: Color32,
    pub active_match: Color32,
    pub other_match: Color32,
    pub match_text: Color32,
}

pub(super) const DARK: Palette = Palette {
    ink: Color32::from_rgb(235, 235, 227),
    muted: Color32::from_rgb(165, 178, 177),
    canvas: Color32::from_rgb(23, 29, 32),
    panel: Color32::from_rgb(30, 38, 41),
    surface: Color32::from_rgb(40, 49, 51),
    rule: Color32::from_rgb(61, 72, 73),
    accent: Color32::from_rgb(236, 188, 129),
    selection: Color32::from_rgb(69, 60, 49),
    hover: Color32::from_rgb(53, 66, 67),
    pressed: Color32::from_rgb(61, 76, 77),
    open: Color32::from_rgb(54, 67, 68),
    error: Color32::from_rgb(255, 128, 128),
    success: Color32::from_rgb(127, 201, 173),
    section: Color32::from_rgb(131, 185, 185),
    manual: Color32::from_rgb(113, 216, 199),
    unresolved: Color32::from_rgb(250, 166, 151),
    rhyme_fill: Color32::from_rgb(69, 57, 42),
    rhyme_line: Color32::from_rgb(88, 101, 102),
    rhyme_medium: Color32::from_rgb(191, 193, 204),
    replace_fill: Color32::from_rgb(85, 66, 40),
    outline_hover: Color32::from_rgb(113, 140, 171),
    outline_pressed: Color32::from_rgb(58, 77, 100),
    outline_selected: Color32::from_rgb(64, 53, 40),
    beat: Color32::from_rgb(131, 210, 199),
    extra: Color32::from_rgb(255, 157, 147),
    meter_extra: Color32::from_rgb(68, 45, 50),
    meter_missed: Color32::from_rgb(65, 54, 40),
    meter_strong: Color32::from_rgb(35, 61, 66),
    meter_weak: Color32::from_rgb(34, 45, 60),
    meter_gap: Color32::from_rgb(28, 35, 40),
    meter_hover: Color32::from_rgb(54, 68, 80),
    grid_match: Color32::from_rgb(86, 38, 140),
    grid_match_edge: Color32::from_rgb(202, 167, 242),
    active_match: Color32::from_rgb(112, 70, 160),
    other_match: Color32::from_rgb(66, 47, 94),
    match_text: Color32::from_rgb(255, 255, 255),
};

pub(super) const LIGHT: Palette = Palette {
    ink: Color32::from_rgb(32, 48, 51),
    muted: Color32::from_rgb(70, 87, 83),
    canvas: Color32::from_rgb(255, 253, 248),
    panel: Color32::from_rgb(239, 242, 238),
    surface: Color32::from_rgb(250, 251, 248),
    rule: Color32::from_rgb(185, 198, 192),
    accent: Color32::from_rgb(129, 68, 7),
    selection: Color32::from_rgb(249, 227, 191),
    hover: Color32::from_rgb(224, 233, 228),
    pressed: Color32::from_rgb(208, 224, 219),
    open: Color32::from_rgb(223, 233, 228),
    error: Color32::from_rgb(161, 45, 41),
    success: Color32::from_rgb(23, 99, 73),
    section: Color32::from_rgb(39, 102, 105),
    manual: Color32::from_rgb(7, 96, 91),
    unresolved: Color32::from_rgb(152, 46, 37),
    rhyme_fill: Color32::from_rgb(250, 230, 199),
    rhyme_line: Color32::from_rgb(164, 179, 172),
    rhyme_medium: Color32::from_rgb(68, 84, 110),
    replace_fill: Color32::from_rgb(244, 218, 177),
    outline_hover: Color32::from_rgb(99, 127, 150),
    outline_pressed: Color32::from_rgb(211, 225, 237),
    outline_selected: Color32::from_rgb(248, 228, 197),
    beat: Color32::from_rgb(0, 89, 83),
    extra: Color32::from_rgb(146, 44, 36),
    meter_extra: Color32::from_rgb(251, 228, 224),
    meter_missed: Color32::from_rgb(249, 234, 212),
    meter_strong: Color32::from_rgb(220, 239, 235),
    meter_weak: Color32::from_rgb(232, 238, 245),
    meter_gap: Color32::from_rgb(244, 244, 239),
    meter_hover: Color32::from_rgb(211, 224, 231),
    grid_match: Color32::from_rgb(227, 213, 255),
    grid_match_edge: Color32::from_rgb(105, 65, 152),
    active_match: Color32::from_rgb(216, 197, 254),
    other_match: Color32::from_rgb(241, 234, 254),
    match_text: Color32::from_rgb(57, 33, 87),
};

impl Palette {
    pub(super) fn meter_band(&self, mut base: Color32, active: bool, hovered: bool) -> Color32 {
        if active {
            base = base.lerp_to_gamma(self.selection, 0.24);
        }
        if hovered {
            base = base.lerp_to_gamma(self.beat, 0.13);
        }
        base
    }
}

pub(super) fn palette(ui: &egui::Ui) -> &'static Palette {
    if ui.visuals().dark_mode {
        &DARK
    } else {
        &LIGHT
    }
}

pub(super) fn colors_for(ctx: &egui::Context) -> &'static Palette {
    match ctx.theme() {
        egui::Theme::Dark => &DARK,
        egui::Theme::Light => &LIGHT,
    }
}

pub(super) fn apply(ctx: &egui::Context, light: bool) {
    let (theme, native) = if light {
        (egui::Theme::Light, egui::SystemTheme::Light)
    } else {
        (egui::Theme::Dark, egui::SystemTheme::Dark)
    };
    ctx.set_theme(theme);
    ctx.send_viewport_cmd(egui::ViewportCommand::SetTheme(native));
}

pub(super) fn configure(ctx: &egui::Context) {
    for (theme, colors) in [(egui::Theme::Dark, &DARK), (egui::Theme::Light, &LIGHT)] {
        let mut visuals = theme.default_visuals();
        visuals.panel_fill = colors.panel;
        visuals.window_fill = colors.panel;
        visuals.extreme_bg_color = colors.canvas;
        visuals.faint_bg_color = colors.surface;
        visuals.override_text_color = Some(colors.ink);
        visuals.selection.bg_fill = colors.selection;
        visuals.selection.stroke = Stroke::new(1.0_f32, colors.accent);
        visuals.window_stroke = Stroke::new(1.0_f32, colors.rule);
        visuals.window_corner_radius = 10.into();
        visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, colors.rule);
        if theme == egui::Theme::Light {
            visuals.hyperlink_color = colors.section;
            visuals.error_fg_color = colors.error;
            visuals.warn_fg_color = colors.accent;
            visuals.text_cursor.stroke.color = colors.accent;
        }
        for (widget, fill) in [
            (&mut visuals.widgets.inactive, colors.surface),
            (&mut visuals.widgets.hovered, colors.hover),
            (&mut visuals.widgets.active, colors.pressed),
            (&mut visuals.widgets.open, colors.open),
        ] {
            widget.bg_fill = fill;
            widget.weak_bg_fill = fill;
            widget.bg_stroke = Stroke::new(1.0_f32, colors.rule);
            widget.corner_radius = 6.into();
            widget.expansion = 0.0;
        }
        ctx.style_mut_of(theme, |style| {
            style.visuals = visuals;
            style
                .text_styles
                .insert(egui::TextStyle::Small, FontId::proportional(13.0));
            style.spacing.item_spacing = egui::vec2(8.0, 7.0);
            style.spacing.button_padding = egui::vec2(12.0, 7.0);
            style
                .text_styles
                .insert(egui::TextStyle::Body, FontId::proportional(15.0));
            style
                .text_styles
                .insert(egui::TextStyle::Button, FontId::proportional(14.0));
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_and_search_annotations_are_readable_in_both_appearances() {
        fn luminance(color: Color32) -> f32 {
            let c = egui::Rgba::from(color);
            0.2126 * c.r() + 0.7152 * c.g() + 0.0722 * c.b()
        }
        let check = |foreground, background, minimum| {
            let a = luminance(foreground) + 0.05;
            let b = luminance(background) + 0.05;
            let contrast = a.max(b) / a.min(b);
            assert!(
                contrast >= minimum,
                "{foreground:?} on {background:?} = {contrast}"
            );
        };
        for p in [DARK, LIGHT] {
            for bg in [p.panel, p.canvas, p.surface, p.selection, p.rhyme_fill] {
                for fg in [p.ink, p.muted, p.accent] {
                    check(fg, bg, 4.5);
                }
            }
            for fg in [p.manual, p.section, p.error] {
                check(fg, p.canvas, 4.5);
            }
            check(p.success, p.panel, 4.5);
            check(p.error, p.panel, 4.5);
            check(p.unresolved, p.canvas, 4.5);
            check(p.grid_match_edge, p.grid_match, 3.);
            for bg in [p.active_match, p.other_match] {
                check(p.match_text, bg, 4.5);
                // Accent strokes are drawn over the search background.
                check(p.manual, bg, 3.);
                check(p.accent, bg, 3.);
            }
            for bg in [
                p.meter_hover,
                p.meter_strong,
                p.meter_weak,
                p.meter_gap,
                p.meter_extra,
                p.meter_missed,
            ] {
                for fg in [p.ink, p.beat, p.accent, p.extra, p.muted] {
                    check(fg, bg, 4.5);
                }
            }
            for (base, fg) in [
                (p.meter_weak, p.ink),
                (p.meter_strong, p.beat),
                (p.meter_extra, p.extra),
                (p.meter_missed, p.accent),
                (p.meter_weak, p.unresolved),
                (p.meter_strong, p.unresolved),
            ] {
                for active in [false, true] {
                    for hover in [false, true] {
                        check(fg, p.meter_band(base, active, hover), 4.5);
                    }
                }
            }
        }
    }
}
