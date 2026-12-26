//! Independent document and UI fonts, with lazy samples for the visible families.
//! All typography preferences belong to the session, never to a poem or revision.
use super::*;
use ab_glyph::{Font, FontRef};
use egui::{FontData, FontDefinitions, FontFamily};
use storage::{FontPreferences, ReadingFont, OPEN_DYSLEXIC as OPEN};

#[cfg(windows)]
mod installed;
#[cfg(not(windows))]
mod installed {
    pub(super) fn families() -> Vec<String> {
        vec![]
    }
    pub(super) fn load(_: &str) -> Option<super::FontData> {
        None
    }
}

const OPEN_DATA: &[u8] = include_bytes!("../../assets/fonts/OpenDyslexic-Regular.otf");
const SEARCH: &str = "font_search";

pub(super) fn verse_detail(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("verse_detail".into()))
}

pub(super) fn heading(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("heading".into()))
}

const MODE_LABEL: &str = "У меня дислексия";

fn source(font: ReadingFont) -> Option<(&'static [&'static str], &'static str)> {
    match font {
        ReadingFont::Adys => Some((
            &["Adys", "Adys Regular", "Adys-Regular"],
            "https://adysfont.com/en/produkt/adys-font-free-package/",
        )),
        _ => None,
    }
}

fn bundled_face(kind: ReadingFont) -> Option<(&'static [u8], &'static str)> {
    use ReadingFont::*;
    const EVEN_LICENSE: &str = concat!(
        include_str!("../../assets/fonts/EvenType-OFL.txt"),
        "\n",
        include_str!("../../assets/fonts/Inter-OFL.txt")
    );
    Some(match kind {
        OpenDyslexic => (OPEN_DATA, include_str!("../../assets/fonts/OFL.txt")),
        Cadman => (
            include_bytes!("../../assets/fonts/Cadman-Regular.ttf"),
            include_str!("../../assets/fonts/Cadman-OFL.txt"),
        ),
        EvenTypeSans => (
            include_bytes!("../../assets/fonts/EvenTypeSans-Regular.ttf"),
            EVEN_LICENSE,
        ),
        EvenTypeFocus => (
            include_bytes!("../../assets/fonts/EvenTypeFocus-Regular.ttf"),
            EVEN_LICENSE,
        ),
        EvenTypeSteady => (
            include_bytes!("../../assets/fonts/EvenTypeSteady-Regular.ttf"),
            EVEN_LICENSE,
        ),
        Andika => (
            include_bytes!("../../assets/fonts/Andika-Regular.ttf"),
            include_str!("../../assets/fonts/Andika-OFL.txt"),
        ),
        System | Adys => return None,
    })
}

fn load_face(name: &str, kind: ReadingFont) -> Option<FontData> {
    let data = match kind {
        ReadingFont::System => installed::load(name)?,
        ReadingFont::Adys => source(kind)?
            .0
            .iter()
            .find_map(|family| installed::load(family))?,
        _ => FontData::from_static(bundled_face(kind)?.0),
    };
    // Validate with egui's own rasterizer before passing in system files.
    let face = FontRef::try_from_slice_and_index(&data.font, data.index).ok()?;
    let height = face.height_unscaled() / face.units_per_em()?;
    if !(0.5..=3.0).contains(&height) {
        return None;
    }
    Some(data)
}

fn add_face(defs: &mut FontDefinitions, name: &str, kind: ReadingFont) -> Option<String> {
    let key = if kind == ReadingFont::System {
        format!("family:{name}")
    } else {
        format!("reading:{name}")
    };
    if !defs.font_data.contains_key(&key) {
        defs.font_data
            .insert(key.clone(), load_face(name, kind)?.into());
    }
    Some(key)
}

fn with_fallback(first: Option<String>, fallback: &[String]) -> Vec<String> {
    let mut names = fallback.to_vec();
    if let Some(key) = first {
        names.retain(|item| item != &key);
        names.insert(0, key);
    }
    names
}

fn warning(defs: &FontDefinitions, key: Option<&str>) -> Option<&'static str> {
    let Some(key) = key else {
        return Some("Шрифт недоступен. Используется стандартный.");
    };
    let data = &defs.font_data[key];
    let face = FontRef::try_from_slice_and_index(&data.font, data.index).ok()?;
    (!('А'..='я')
        .chain(['Ё', 'ё'])
        .all(|c| face.glyph_id(c).0 != 0))
    .then_some("Для недостающих русских букв используется стандартный шрифт.")
}

fn apply(ctx: &egui::Context, selection: &FontPreferences) -> [Option<&'static str>; 2] {
    let mut defs = FontDefinitions::default();
    let sans = add_face(&mut defs, storage::DEFAULT_UI_FONT, ReadingFont::System);
    let serif = add_face(&mut defs, storage::DEFAULT_VERSE_FONT, ReadingFont::System);
    let faces = [selection.verse_face(), selection.interface_face()];
    let [verse, interface] = [0, 1].map(|i| add_face(&mut defs, faces[i], selection.active(i)));
    let fallback = with_fallback(sans, &defs.families[&FontFamily::Proportional]);
    defs.families.insert(sample_family(""), fallback.clone());
    for (name, key) in faces.into_iter().zip([&verse, &interface]) {
        if key.is_some() {
            defs.families
                .insert(sample_family(name), with_fallback(key.clone(), &fallback));
        }
    }
    let warnings = [
        warning(&defs, verse.as_deref()),
        warning(&defs, interface.as_deref()),
    ];
    let heading = with_fallback(serif, &fallback);
    let poem = with_fallback(verse.clone(), &heading);
    // Keep the original sans-serif section labels, previews and grid by default.
    let grid = if selection.verse_face() == storage::DEFAULT_VERSE_FONT {
        fallback.clone()
    } else {
        with_fallback(verse, &fallback)
    };
    // Tall faces such as OpenDyslexic need less vertical padding in 34 pt controls.
    let height = interface
        .as_ref()
        .and_then(|key| {
            let data = &defs.font_data[key];
            let font = FontRef::try_from_slice_and_index(&data.font, data.index).ok()?;
            Some(14.0 * (font.height_unscaled() + font.line_gap_unscaled()) / font.units_per_em()?)
        })
        .unwrap_or(19.0);
    for theme in [egui::Theme::Light, egui::Theme::Dark] {
        ctx.style_mut_of(theme, |style| {
            style.spacing.button_padding.y = ((33.0 - height) * 0.5).clamp(2.0, 7.0).round();
        });
    }
    defs.families.insert(
        FontFamily::Proportional,
        with_fallback(interface, &fallback),
    );
    for (name, faces) in [
        ("verse", poem),
        ("heading", heading),
        ("verse_detail", grid),
    ] {
        defs.families.insert(FontFamily::Name(name.into()), faces);
    }
    ctx.set_fonts(defs);
    warnings
}

#[derive(Default)]
struct Catalogue {
    names: Vec<String>,
    pending: Option<mpsc::Receiver<Vec<String>>>,
    failed: bool,
}

impl Catalogue {
    fn refresh(&mut self, ctx: &egui::Context) {
        self.poll();
        if self.pending.is_some() {
            return;
        }
        let (tx, rx) = mpsc::channel();
        let ctx = ctx.clone();
        self.pending = Some(rx);
        std::thread::spawn(move || {
            let mut names = installed::families();
            names.retain(|name| !name.is_empty() && !name.eq_ignore_ascii_case(OPEN));
            names.sort_by_cached_key(|name| name.to_lowercase());
            names.dedup_by(|a, b| a.eq_ignore_ascii_case(b));
            if tx.send(names).is_ok() {
                ctx.request_repaint();
            }
        });
    }

    fn poll(&mut self) {
        let Some(rx) = &self.pending else { return };
        match rx.try_recv() {
            Err(mpsc::TryRecvError::Empty) => return,
            Ok(names) if !names.is_empty() => {
                self.names = names;
                self.failed = false;
            }
            _ => self.failed = true, // Retain the previous snapshot on failure.
        }
        self.pending = None;
    }
}

pub(super) struct Settings {
    pub(super) preferences: FontPreferences,
    pub(super) open: bool,
    catalogue: Catalogue,
    pub(super) warnings: [Option<&'static str>; 2],
    filter: Filter,
    samples: Samples,
    show_license: bool,
    license: ReadingFont,
    install: Option<ReadingFont>,
}

impl Settings {
    pub(super) fn new(ctx: &egui::Context, preferences: FontPreferences) -> Self {
        Self {
            warnings: apply(ctx, &preferences),
            preferences,
            open: false,
            catalogue: Catalogue::default(),
            filter: Filter::default(),
            samples: Samples::default(),
            show_license: false,
            license: ReadingFont::OpenDyslexic,
            install: None,
        }
    }

    pub(super) fn search_focused(&self, ctx: &egui::Context) -> bool {
        self.open && ctx.memory(|m| m.has_focus(SEARCH.into()))
    }

    pub(super) fn toggle(&mut self, ctx: &egui::Context) {
        self.open = !self.open;
        if self.open {
            self.catalogue.refresh(ctx);
            self.filter = Filter::default();
            self.show_license = false;
            self.install = None;
            self.samples = Samples::default();
        }
    }

    #[cfg(any(test, feature = "smoke"))]
    pub(super) fn families(&self) -> &[String] {
        &self.catalogue.names
    }

    #[cfg(any(test, feature = "smoke"))]
    pub(super) fn samples_ready(&self) -> bool {
        self.samples.ready && self.samples.pending.is_none()
    }
}

fn sample_family(name: &str) -> FontFamily {
    FontFamily::Name(format!("sample:{name}").into())
}

type SampleBatch = Vec<(String, Option<FontData>)>;

// Load just the visible rows and the two selectors. Keep one batch in flight,
// even when dragging the scrollbar through a large Windows font collection.
#[derive(Default)]
struct Samples {
    wanted: Vec<String>,
    pending: Option<mpsc::Receiver<SampleBatch>>,
    unavailable: Vec<String>,
    ready: bool,
}

impl Samples {
    fn label(&mut self, ui: &egui::Ui, name: &str, width: f32, height: f32) -> RichText {
        let family = sample_family(name);
        if !self.wanted.iter().any(|n| n == name) {
            self.wanted.push(name.to_owned());
        }
        let ready = ui.fonts(|f| f.lock().fonts.definitions().families.contains_key(&family));
        let mut font = FontId::new(15., if ready { family } else { sample_family("") });
        let size = ui
            .painter()
            .layout_no_wrap(name.into(), font.clone(), Color32::WHITE)
            .size();
        font.size *= (width / size.x).min(height / size.y).clamp(0.5, 1.);
        RichText::new(name).font(font)
    }

    fn update(&mut self, ctx: &egui::Context, reading: bool) {
        let wanted = std::mem::take(&mut self.wanted);
        self.ready = false;
        if let Some(rx) = &self.pending {
            let batch = match rx.try_recv() {
                Err(mpsc::TryRecvError::Empty) => return,
                Err(_) => Vec::new(),
                Ok(batch) => batch,
            };
            self.pending = None;
            let mut defs = ctx.fonts(|f| f.lock().fonts.definitions().clone());
            // Drop old sample files, without touching the editor's own faces.
            let keep = |key: &str| {
                !key.starts_with("sample:")
                    || key == "sample:"
                    || wanted
                        .iter()
                        .any(|n| key.strip_prefix("sample:") == Some(n))
            };
            defs.font_data.retain(|key, _| keep(key));
            defs.families
                .retain(|family, _| !matches!(family, FontFamily::Name(key) if !keep(key)));
            for (name, data) in batch {
                let Some(data) = data else {
                    self.unavailable.push(name);
                    continue;
                };
                if wanted.contains(&name) {
                    let key = format!("sample:{name}");
                    defs.font_data.insert(key.clone(), data.into());
                    let faces = with_fallback(Some(key), &defs.families[&sample_family("")]);
                    defs.families.insert(sample_family(&name), faces);
                }
            }
            ctx.set_fonts(defs);
            ctx.request_repaint();
            return;
        }
        let missing = ctx.fonts(|f| {
            let fonts = f.lock();
            wanted
                .into_iter()
                .filter(|name| {
                    !self.unavailable.contains(name)
                        && !fonts
                            .fonts
                            .definitions()
                            .families
                            .contains_key(&sample_family(name))
                })
                .collect::<Vec<_>>()
        });
        if missing.is_empty() {
            self.ready = true;
            return;
        }
        let (tx, rx) = mpsc::channel();
        self.pending = Some(rx);
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let batch = missing
                .into_iter()
                .map(|name| {
                    let kind = if reading {
                        reading_kind(&name)
                    } else {
                        ReadingFont::System
                    };
                    let data = load_face(&name, kind);
                    (name, data)
                })
                .collect();
            if tx.send(batch).is_ok() {
                ctx.request_repaint();
            }
        });
    }
}

fn reading_kind(name: &str) -> ReadingFont {
    ReadingFont::SPECIAL
        .into_iter()
        .find(|font| font.name("") == name)
        .unwrap_or(ReadingFont::System)
}

fn needs_install(font: ReadingFont, catalogue: &Catalogue) -> bool {
    source(font).is_some_and(|(aliases, _)| {
        !catalogue
            .names
            .iter()
            .any(|n| aliases.iter().any(|a| n.eq_ignore_ascii_case(a)))
    })
}

enum Choice {
    Ordinary,
    Named(String),
}

#[derive(Default)]
struct Filter {
    role: Option<&'static str>,
    query: String,
    cursor: Option<usize>,
}

impl Filter {
    fn option(
        ui: &mut egui::Ui,
        samples: &mut Samples,
        name: &str,
        selected: bool,
        active_parent: Option<egui::Id>,
        (position, total): (usize, usize),
        note: Option<&str>,
    ) -> egui::Response {
        let label = samples.label(
            ui,
            name,
            ui.available_width() - if note.is_some() { 158. } else { 32. },
            ui.spacing().interact_size.y - 2.,
        );
        let response = ui
            .push_id(name, |ui| {
                ui.spacing_mut().interact_size.x = ui.available_width();
                ui.selectable_label(selected, label)
            })
            .inner;
        if let Some(note) = note {
            ui.painter().text(
                response.rect.right_center() - egui::vec2(10., 0.),
                egui::Align2::RIGHT_CENTER,
                note,
                FontId::proportional(12.),
                palette(ui).muted,
            );
        }
        ui.ctx().accesskit_node_builder(response.id, |node| {
            node.set_role(egui::accesskit::Role::ListBoxOption);
            node.set_label(name);
            if let Some(note) = note {
                node.set_description(note);
            }
            node.set_selected(selected);
            node.set_position_in_set(position);
            node.set_size_of_set(total);
            // Announce the active option while focus stays on the list or search.
            if active_parent.is_some() {
                node.set_live(egui::accesskit::Live::Polite);
            }
        });
        if selected {
            selection_marker(ui, response.rect);
        }
        if let Some(parent) = active_parent {
            ui.ctx().accesskit_node_builder(parent, |node| {
                node.set_active_descendant(response.id.value().into());
            });
            ui.painter().rect_stroke(
                response.rect.shrink(1.0),
                4.0,
                Stroke::new(1.0_f32, palette(ui).accent),
                egui::StrokeKind::Inside,
            );
        }
        response
    }

    fn picker(
        &mut self,
        ui: &mut egui::Ui,
        role: &'static str,
        current: &str,
        catalogue: &Catalogue,
        samples: &mut Samples,
        system: Option<&str>,
    ) -> Option<Choice> {
        let mut selected = None;
        ui.spacing_mut().interact_size.y = baseline::button_height(ui);
        let caption = samples.label(
            ui,
            current,
            ui.available_width() - 52.,
            ui.text_style_height(&egui::TextStyle::Button),
        );
        let opened = egui::ComboBox::from_id_salt(role)
            .selected_text(caption)
            .width(ui.available_width())
            .truncate()
            .height(if system.is_some() { 360.0 } else { 246.0 })
            .close_behavior(egui::popup::PopupCloseBehavior::CloseOnClickOutside)
            .show_ui(ui, |ui| {
                let height = baseline::button_height(ui).max(ui.spacing().interact_size.y);
                let gap = 2.0;
                let rows = if system.is_some() {
                    ReadingFont::SPECIAL.len()
                } else {
                    5
                };
                let list_height = rows as f32 * (height + gap) - gap;
                // ComboBox remembers the popup height. Keep room for the ordinary
                // font button or the system search even when no results are loaded.
                let extra = if system.is_some() {
                    12.
                } else {
                    ui.spacing().item_spacing.y
                };
                ui.set_min_height(list_height + height + extra);
                let first = self.role != Some(role);
                if first {
                    *self = Self {
                        role: Some(role),
                        ..Default::default()
                    };
                }
                let list_id = ui.make_persistent_id(("font_matches", role));
                let focus_id = if system.is_some() {
                    list_id
                } else {
                    SEARCH.into()
                };
                let (prev, next, enter) = if ui.memory(|m| m.has_focus(focus_id)) {
                    ui.input_mut(|i| {
                        let mut key = |k| i.consume_key(egui::Modifiers::NONE, k);
                        (
                            key(egui::Key::ArrowUp),
                            key(egui::Key::ArrowDown),
                            key(egui::Key::Enter),
                        )
                    })
                } else {
                    (false, false, false)
                };
                let control = if system.is_some() {
                    let rect = egui::Rect::from_min_size(
                        ui.next_widget_position(),
                        egui::vec2(ui.available_width(), list_height),
                    );
                    let list = ui.interact(rect, list_id, egui::Sense::focusable_noninteractive());
                    // Keep arrow navigation inside the popup, even over other controls.
                    if list.has_focus() {
                        ui.memory_mut(|m| {
                            m.set_focus_lock_filter(
                                list_id,
                                egui::EventFilter {
                                    vertical_arrows: true,
                                    ..Default::default()
                                },
                            )
                        });
                    }
                    list
                } else {
                    let search = ui.add(
                        singleline_input(ui, &mut self.query)
                            .id(focus_id)
                            .desired_width(f32::INFINITY)
                            .hint_text("Найти шрифт"),
                    );
                    ui.ctx()
                        .accesskit_node_builder(search.id, |node| node.set_label("Найти шрифт"));
                    search
                };
                if first {
                    control.request_focus();
                }
                let query = self.query.trim().to_lowercase();
                let mut matches: Vec<&str> = if system.is_none() {
                    catalogue.names.iter().map(String::as_str).collect()
                } else {
                    ReadingFont::SPECIAL.map(|font| font.name("")).to_vec()
                };
                if system.is_none() && !query.is_empty() {
                    matches.retain(|name| name.to_lowercase().contains(&query));
                }
                if matches.is_empty() {
                    self.cursor = None;
                    let message = if catalogue.names.is_empty() && catalogue.pending.is_some() {
                        "Загружаем шрифты…"
                    } else if catalogue.names.is_empty() && catalogue.failed {
                        "Список шрифтов недоступен"
                    } else {
                        "Шрифты не найдены"
                    };
                    let status = ui.label(message);
                    ui.ctx().accesskit_node_builder(status.id, |node| {
                        node.set_live(egui::accesskit::Live::Polite)
                    });
                    return;
                }
                // Reveal the saved choice in place, including after async loading
                // or clearing the search. A new query starts at the first result.
                let reset = self.cursor.is_none() || control.changed();
                let start = if reset {
                    if query.is_empty() {
                        matches.iter().position(|s| *s == current).unwrap_or(0)
                    } else {
                        0
                    }
                } else {
                    self.cursor.unwrap_or_default()
                };
                let cursor = (start + usize::from(next))
                    .saturating_sub(usize::from(prev))
                    .min(matches.len() - 1);
                self.cursor = Some(cursor);
                if enter {
                    selected = Some(Choice::Named(matches[cursor].to_owned()));
                }
                ui.spacing_mut().item_spacing.y = gap;
                let mut list = egui::ScrollArea::vertical()
                    .id_salt(role)
                    .animated(false)
                    .min_scrolled_height(list_height)
                    .max_height(list_height);
                if reset || prev || next {
                    let top = cursor
                        .saturating_sub(rows / 2)
                        .min(matches.len().saturating_sub(rows));
                    list = list.vertical_scroll_offset(top as f32 * (height + gap));
                }
                let ctx = ui.ctx().clone();
                ctx.accesskit_node_builder(list_id, |node| {
                    node.set_role(egui::accesskit::Role::ListBox);
                    node.set_label(role);
                });
                if system.is_none() {
                    ctx.accesskit_node_builder(control.id, |node| {
                        node.push_controlled(list_id.value().into())
                    });
                }
                ctx.with_accessibility_parent(list_id, || {
                    list.show_rows(ui, height, matches.len(), |ui, range| {
                        ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Truncate);
                        ui.spacing_mut().interact_size.y = height;
                        ui.spacing_mut().button_padding.y = 0.;
                        for i in range {
                            let name = matches[i];
                            let active = (i == cursor && control.has_focus()).then_some(control.id);
                            let note = system.and_then(|_| {
                                needs_install(reading_kind(name), catalogue)
                                    .then_some("Установить…")
                            });
                            let row = Self::option(
                                ui,
                                samples,
                                name,
                                name == current,
                                active,
                                (i + 1, matches.len()),
                                note,
                            );
                            if row.clicked() {
                                selected = Some(Choice::Named(name.to_owned()));
                            }
                        }
                    })
                });
                if let Some(name) = system {
                    ui.separator();
                    if ui
                        .add(egui::Button::new(format!("Обычный шрифт · {name}")).truncate())
                        .on_hover_text(name)
                        .clicked()
                    {
                        selected = Some(Choice::Ordinary);
                    }
                }
            });
        opened.response.widget_info(|| {
            egui::WidgetInfo::labeled(
                egui::WidgetType::ComboBox,
                opened.response.enabled(),
                format!("{role} · {current}"),
            )
        });
        if selected.is_some() {
            ui.memory_mut(|m| m.close_popup());
            opened.response.request_focus();
            self.role = None;
        } else if opened.inner.is_none() && self.role == Some(role) {
            self.role = None;
        }
        selected
    }
}

fn licenses(ui: &mut egui::Ui, current: &mut ReadingFont) {
    ui.separator();
    egui::ComboBox::from_id_salt("font_license")
        .selected_text(current.name(""))
        .width(ui.available_width())
        .height(300.)
        .show_ui(ui, |ui| {
            for font in ReadingFont::SPECIAL {
                ui.selectable_value(current, font, font.name(""));
            }
        })
        .response
        .widget_info(|| {
            egui::WidgetInfo::labeled(
                egui::WidgetType::ComboBox,
                ui.is_enabled(),
                format!("Лицензия · {}", current.name("")),
            )
        });
    egui::ScrollArea::vertical()
        .id_salt(current.name(""))
        .max_height(124.)
        .show(ui, |ui| {
            if let Some((_, url)) = source(*current) {
                ui.label("© Kristina Kostova. Устанавливается отдельно. Условия EULA, текст и знак для коммерческих продуктов входят в пакет Adys.");
                ui.hyperlink_to("Условия на сайте автора", url);
            } else if let Some((_, license)) = bundled_face(*current) {
                ui.add(egui::Label::new(license).wrap());
            }
        });
}

impl PoetApp {
    pub(super) fn font_window(&mut self, ctx: &egui::Context) {
        if !self.fonts.open {
            return;
        }
        // Do not reorder a populated list under the pointer during a refresh.
        if self.fonts.filter.role.is_none() || self.fonts.catalogue.names.is_empty() {
            self.fonts.catalogue.poll();
        }
        let colors = colors_for(ctx);
        let mut next = self.fonts.preferences.clone();
        let mut open = true;
        let mut done = false;
        let mut reload = false;
        egui::Window::new(windows::FONTS)
            .open(&mut open)
            .default_width(440.0)
            .default_pos(ctx.screen_rect().center() - egui::vec2(227.0, 190.0))
            .collapsible(false)
            .resizable(false)
            .show(ctx, |ui| {
                ui.set_width(440.0);
                let on = next.reading_mode;
                let title =
                    RichText::new(MODE_LABEL).color(if on { colors.accent } else { colors.ink });
                if panel_checkbox(ui, &mut next.reading_mode, title)
                    .on_hover_text("Переключить оба списка. Обычные шрифты сохранятся.")
                    .changed()
                {
                    self.fonts.filter = Filter::default();
                    self.fonts.install = None;
                    ui.memory_mut(|m| m.close_popup());
                }
                ui.separator();
                for (i, (role, sample, font)) in [
                    ("Для стихов", "Тихо светится окно.", verse_font(21.0)),
                    (
                        "Для интерфейса",
                        "Структура   ·   Ударения   ·   Рифмы",
                        FontId::proportional(15.0),
                    ),
                ]
                .into_iter()
                .enumerate()
                {
                    let kind = next.active(i);
                    let ordinary = if i == 0 {
                        &mut next.verse
                    } else {
                        &mut next.interface
                    };
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(role).color(colors.muted));
                        if next.reading_mode && kind == ReadingFont::System {
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    let hint = "Обычный шрифт";
                                    ui.label(RichText::new(hint).size(12.).color(colors.muted));
                                },
                            );
                        }
                    });
                    #[cfg(feature = "smoke")]
                    if self.smoke_test
                        && i == usize::from(std::env::var_os("POETRHYMER_TEST_UI_PICKER").is_some())
                        && std::env::args().any(|arg| arg == "--smoke-font-list")
                    {
                        let id = ui.make_persistent_id(egui::Id::new(role)).with("popup");
                        ui.memory_mut(|m| m.open_popup(id));
                    }
                    if let Some(choice) = self.fonts.filter.picker(
                        ui,
                        role,
                        kind.name(ordinary),
                        &self.fonts.catalogue,
                        &mut self.fonts.samples,
                        next.reading_mode.then_some(ordinary.as_str()),
                    ) {
                        self.fonts.install = None;
                        match choice {
                            Choice::Ordinary => next.reading_fonts[i] = ReadingFont::System,
                            Choice::Named(name) if !next.reading_mode => *ordinary = name,
                            Choice::Named(name) => {
                                let chosen = reading_kind(&name);
                                if needs_install(chosen, &self.fonts.catalogue) {
                                    self.fonts.show_license = false;
                                    self.fonts.install = Some(chosen);
                                } else {
                                    next.reading_fonts[i] = chosen;
                                }
                            }
                        }
                    }
                    ui.label(RichText::new(sample).font(font));
                    if let Some(warning) = self.fonts.warnings[i] {
                        ui.colored_label(colors.accent, warning);
                    }
                    ui.separator();
                }
                if let Some(kind) = self.fonts.install {
                    let (_, url) = source(kind).expect("only external fonts need installation");
                    ui.horizontal(|ui| {
                        ui.hyperlink_to(format!("Скачать {} ↗", kind.name("")), url);
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.button("Обновить").clicked() {
                                self.fonts.catalogue.refresh(ctx);
                            }
                        });
                    });
                    let note = "Условия использования указаны в пакете Adys.";
                    ui.label(
                        RichText::new(format!(
                            "{note} Установите шрифт в Windows и обновите список."
                        ))
                        .color(colors.muted)
                        .size(13.),
                    );
                    if !needs_install(kind, &self.fonts.catalogue)
                        && !self.fonts.catalogue.names.is_empty()
                    {
                        self.fonts.install = None;
                        reload = true;
                    }
                    ui.separator();
                }
                if self.fonts.catalogue.failed {
                    ui.colored_label(
                        colors.accent,
                        "Не удалось обновить список шрифтов. Откройте окно ещё раз.",
                    );
                }
                ui.horizontal(|ui| {
                    if ui
                        .add_enabled(
                            next != FontPreferences::default(),
                            egui::Button::new("По умолчанию"),
                        )
                        .clicked()
                    {
                        next = FontPreferences::default();
                        self.fonts.install = None;
                    }
                    if ui
                        .toggle_value(&mut self.fonts.show_license, "Лицензии")
                        .on_hover_text("Условия использования шрифтов")
                        .clicked()
                    {
                        self.fonts.install = None;
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        done = ui.button("Готово").clicked();
                    });
                });
                if self.fonts.show_license {
                    licenses(ui, &mut self.fonts.license);
                }
            });
        if self.fonts.preferences != next || reload {
            self.fonts.warnings = apply(ctx, &next);
            self.fonts.preferences = next;
            self.revision_layout = Default::default();
            self.history_reveal = true;
            self.save_layout();
            ctx.request_discard("Update fonts and line wrapping together");
            self.fonts.samples = Samples::default();
        } else {
            self.fonts.samples.update(ctx, next.reading_mode);
        }
        self.fonts.open = open && !done;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn russian_text_preserves_the_bundled_advances_and_pair_spacing() {
        use ab_glyph::ScaleFont;
        let face = FontRef::try_from_slice(OPEN_DATA).unwrap();
        let ctx = egui::Context::default();
        let prefs = FontPreferences {
            reading_mode: true,
            reading_fonts: [ReadingFont::OpenDyslexic, ReadingFont::System],
            ..Default::default()
        };
        apply(&ctx, &prefs);
        for ppp in [1., 1.25, 1.5] {
            ctx.set_pixels_per_point(ppp);
            let _ = ctx.run(Default::default(), |ctx| {
                let scale =
                    (ppp * 21. * face.height_unscaled() / face.units_per_em().unwrap()).round();
                let font = face.as_scaled(scale);
                let text = "Жж Чч Лл Поле было. Заготовил фуража";
                let galley =
                    ctx.fonts(|f| f.layout_no_wrap(text.into(), verse_font(21.), Color32::WHITE));
                let mut x: f32 = 0.;
                let mut previous = None;
                for glyph in &galley.rows[0].glyphs {
                    let id = face.glyph_id(glyph.chr);
                    if let Some(last) = previous {
                        x += font.kern(last, id);
                    }
                    let advance = font.h_advance(id);
                    assert!(
                        (glyph.pos.x * ppp - x).abs() < 0.01,
                        "position of {}",
                        glyph.chr
                    );
                    assert!(
                        (glyph.advance_width * ppp - advance).abs() < 0.01,
                        "width of {}",
                        glyph.chr
                    );
                    previous = Some(id);
                    x = (x + advance).round();
                }
            });
        }
    }

    #[test]
    fn special_fonts_are_alphabetical_by_display_name() {
        let names = ReadingFont::SPECIAL.map(|font| font.name("").to_lowercase());
        assert!(names.windows(2).all(|pair| pair[0] < pair[1]), "{names:?}");
    }

    #[test]
    fn bundled_face_draws_the_russian_alphabet_and_stress_mark() {
        for kind in ReadingFont::SPECIAL {
            if kind == ReadingFont::Adys {
                continue;
            }
            let (data, license) = bundled_face(kind).unwrap();
            assert!(license.contains("SIL OPEN FONT LICENSE Version 1.1"));
            let font = FontRef::try_from_slice(data).unwrap();
            for ch in ('А'..='я').chain(['Ё', 'ё', '\u{301}']) {
                let id = font.glyph_id(ch);
                assert_ne!(id.0, 0, "missing {ch}");
                assert!(font.outline(id).is_some(), "no outline for {ch}");
            }
        }
    }

    #[test]
    fn missing_verse_face_keeps_a_working_editor_and_the_independent_ui_font() {
        let ctx = egui::Context::default();
        let preferences = FontPreferences {
            verse: "Removed font #72195".into(),
            reading_mode: true,
            reading_fonts: [ReadingFont::System, ReadingFont::OpenDyslexic],
            ..Default::default()
        };
        let settings = Settings::new(&ctx, preferences);
        assert!(settings.warnings[0].is_some());
        assert_eq!(settings.warnings[1], None);
        let _ = ctx.run(Default::default(), |ctx| {
            ctx.fonts(|fonts| {
                let width = |id| {
                    fonts
                        .layout_no_wrap("Ещё одна строка".into(), id, Color32::WHITE)
                        .size()
                        .x
                };
                assert_eq!(width(verse_font(21.0)), width(heading(21.0)));
                assert_ne!(width(verse_font(21.0)), width(FontId::proportional(21.0)));
                assert!(fonts.has_glyph(&verse_font(21.0), 'ё'));
            });
        });
    }

    #[test]
    fn legacy_checkboxes_restore_only_the_selected_roles() {
        for (verse, interface) in [(false, true), (true, false), (true, true), (false, false)] {
            let fonts: FontPreferences = serde_json::from_value(serde_json::json!({
                "verse": "Cambria", "interface": "Arial",
                "dyslexic_verse":verse,"dyslexic_interface":interface,
            }))
            .unwrap();
            assert_eq!(fonts.reading_mode, verse || interface);
            assert_eq!(fonts.verse_face(), if verse { OPEN } else { "Cambria" });
            assert_eq!(
                fonts.interface_face(),
                if interface { OPEN } else { "Arial" }
            );
            let saved = serde_json::to_string(&fonts).unwrap();
            assert!(!saved.contains("dyslexic_"));
            assert_eq!(fonts, serde_json::from_str(&saved).unwrap());
        }
    }

    #[test]
    fn retired_reading_faces_keep_cadman_for_russian_and_preserve_the_system_pair() {
        for mode in [true, false] {
            let prefs: FontPreferences = serde_json::from_value(serde_json::json!({
                "reading_fonts": ["Lexend", "DyslexicLogic"],
                "verse":"Cambria", "interface":"Tahoma", "reading_mode":mode
            }))
            .unwrap();
            assert_eq!(prefs.reading_fonts, [ReadingFont::Cadman; 2]);
            assert_eq!(prefs.verse_face(), if mode { "Cadman" } else { "Cambria" });
            assert_eq!(
                prefs.interface_face(),
                if mode { "Cadman" } else { "Tahoma" }
            );
            assert_eq!(
                serde_json::to_value(&prefs).unwrap()["reading_fonts"],
                serde_json::json!(["Cadman", "Cadman"])
            );
        }
    }

    #[test]
    fn old_recovery_uses_the_original_pair() {
        let session: storage::Session =
            serde_json::from_str(r#"{"text":"Строфа","dictionary_folder":""}"#).unwrap();
        assert_eq!(session.fonts, FontPreferences::default());
    }

    #[test]
    fn legacy_open_dyslexic_is_migrated_per_role() {
        let ctx = egui::Context::default();
        for (verse, interface) in [(OPEN, "Arial"), ("Verdana", OPEN), (OPEN, OPEN)] {
            let legacy: FontPreferences =
                serde_json::from_value(serde_json::json!({"verse":verse,"interface":interface}))
                    .unwrap();
            let fonts = Settings::new(&ctx, legacy).preferences;
            assert_eq!(fonts.verse_face(), verse);
            assert_eq!(fonts.interface_face(), interface);
            assert_eq!(fonts.active(0) == ReadingFont::OpenDyslexic, verse == OPEN);
            assert_eq!(
                fonts.active(1) == ReadingFont::OpenDyslexic,
                interface == OPEN
            );
            assert_eq!(fonts.verse, if verse == OPEN { "Georgia" } else { verse });
            assert_eq!(
                fonts.interface,
                if interface == OPEN {
                    "Segoe UI"
                } else {
                    interface
                }
            );
            let saved = serde_json::to_vec(&fonts).unwrap();
            let restored = Settings::new(&ctx, serde_json::from_slice(&saved).unwrap());
            assert_eq!(restored.preferences, fonts);
        }
    }

    #[test]
    fn refresh_is_nonblocking_retains_the_snapshot_and_picks_up_new_families() {
        let (tx, rx) = mpsc::channel();
        let mut catalogue = Catalogue {
            names: vec!["Arial".into()],
            pending: Some(rx),
            failed: false,
        };
        catalogue.refresh(&egui::Context::default());
        assert_eq!(catalogue.names, ["Arial"]);
        tx.send(vec!["Arial".into(), "Verdana".into()]).unwrap();
        catalogue.poll();
        assert_eq!(catalogue.names, ["Arial", "Verdana"]);
        assert!(catalogue.pending.is_none() && !catalogue.failed);
        let (tx, rx) = mpsc::channel();
        catalogue.pending = Some(rx);
        tx.send(vec![]).unwrap();
        catalogue.poll();
        assert_eq!(catalogue.names, ["Arial", "Verdana"]);
        assert!(catalogue.failed);
    }

    #[test]
    #[cfg(windows)]
    fn windows_catalogue_resolves_installed_faces_and_changes_only_the_requested_role() {
        let ctx = egui::Context::default();
        let mut settings = Settings::new(&ctx, FontPreferences::default());
        settings.toggle(&ctx);
        let deadline = Instant::now() + Duration::from_secs(5);
        while settings.catalogue.pending.is_some() {
            assert!(Instant::now() < deadline, "font catalogue timeout");
            std::thread::sleep(Duration::from_millis(2));
            settings.catalogue.poll();
        }
        let names = settings.families().to_vec();
        settings.toggle(&ctx);
        let start = Instant::now();
        settings.toggle(&ctx);
        eprintln!(
            "{} fonts, cached reopen in {:?}",
            names.len(),
            start.elapsed()
        );
        assert_eq!(settings.families(), names);
        let regular = names.iter().find(|f| f.as_str() == "Arial").unwrap();
        assert!(load_face(regular, ReadingFont::System).is_some());
        for excluded in [OPEN, "Symbol", "Wingdings", "Webdings"] {
            assert!(!names.iter().any(|f| f.eq_ignore_ascii_case(excluded)));
        }
        let widths = |verse: &str, interface: &str| {
            let mut prefs = FontPreferences {
                verse: verse.into(),
                interface: interface.into(),
                ..Default::default()
            };
            prefs.migrate_bundled_font(false, false);
            assert_eq!(apply(&ctx, &prefs), [None, None]);
            let mut widths = [0.0; 3];
            let _ = ctx.run(Default::default(), |ctx| {
                widths = [
                    verse_font(21.),
                    FontId::proportional(14.),
                    verse_detail(16.),
                ]
                .map(|id| {
                    ctx.fonts(|f| {
                        f.layout_no_wrap("Ещё одна строка".into(), id, Color32::WHITE)
                            .size()
                            .x
                    })
                });
            });
            widths
        };
        let original = widths("Georgia", "Segoe UI");
        let custom = widths(OPEN, "Segoe UI");
        let both = widths(OPEN, regular);
        assert_ne!(original[0], custom[0]);
        assert_ne!(original[2], custom[2]);
        assert_eq!(original[1], custom[1]);
        assert_ne!(custom[1], both[1]);
        assert_eq!(custom[0], both[0]);
        assert_eq!(custom[2], both[2]);
        assert_eq!(original, widths("Georgia", "Segoe UI"));
    }
}
