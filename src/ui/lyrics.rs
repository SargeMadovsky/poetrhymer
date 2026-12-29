use super::*;
mod provider;

use provider::{artist_title, Answer, Catalog, Reply, Request, Source};
use serde::Deserialize;
use std::collections::{HashMap, HashSet};

#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Track {
    id: u64,
    artist_name: String,
    track_name: String,
    album_name: Option<String>,
    duration: Option<f64>,
}

impl Track {
    fn title(&self) -> String {
        format!("{} — {}", self.artist_name, self.track_name)
    }

    fn time(&self) -> String {
        self.duration
            .filter(|d| *d > 0.)
            .map(|d| {
                let seconds = d.round() as u32;
                format!("{}:{:02}", seconds / 60, seconds % 60)
            })
            .unwrap_or_else(|| "—".into())
    }

    fn release(&self) -> String {
        format!(
            "{}  ·  {}",
            self.album_name
                .as_deref()
                .filter(|s| !s.trim().is_empty())
                .unwrap_or("Без альбома"),
            self.time()
        )
    }
}

struct Version {
    track: Track,
    text: Option<LoadedText>,
    releases: Vec<String>,
}

#[derive(Default)]
struct Song {
    versions: Vec<Version>,
    expanded: bool,
}

fn name_key(value: &str) -> String {
    value
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
        .replace('ё', "е")
}

fn text_key(value: &str) -> String {
    // Keep word boundaries, order and repeated sections. Ignore typographic differences.
    let mut key = String::new();
    let lines = value
        .lines()
        .filter(|line| !formatter::plain_label(formatter::bracketed(line).unwrap_or(line)));
    for c in lines
        .flat_map(|line| line.chars().chain([' ']))
        .flat_map(char::to_lowercase)
    {
        match c {
            'ё' => key.push('е'),
            '\u{301}' | '\'' | '’' => {}
            c if c.is_alphanumeric() => key.push(c),
            _ if !key.is_empty() && !key.ends_with(' ') => key.push(' '),
            _ => {}
        }
    }
    key.truncate(key.trim_end().len());
    key
}

fn group_tracks(rows: Vec<Track>) -> Vec<Song> {
    let mut songs: Vec<Song> = Vec::new();
    let mut by_name = HashMap::new();
    let mut ids = HashSet::new();
    for track in rows {
        if !ids.insert(track.id) {
            continue;
        }
        let name = (name_key(&track.artist_name), name_key(&track.track_name));
        let index = *by_name.entry(name).or_insert_with(|| {
            songs.push(Song::default());
            songs.len() - 1
        });
        let versions = &mut songs[index].versions;
        versions.push(Version {
            releases: vec![track.release()],
            track,
            text: None,
        });
    }
    songs
}

impl Version {
    fn add_release(&mut self, release: String) {
        if !self.releases.contains(&release) {
            self.releases.push(release);
        }
    }
}

struct LoadedText {
    id: u64,
    source: Source,
    body: String,
}

impl Song {
    // v2 has no text fingerprints. Merge equivalent versions only after opening them.
    fn loaded(&mut self, index: usize, text: LoadedText) -> usize {
        let key = text_key(&text.body);
        let matching = self.versions.iter().position(|v| {
            v.text.as_ref().is_some_and(|other| {
                other.source == text.source
                    && if key.is_empty() {
                        other.body.trim() == text.body.trim()
                    } else {
                        text_key(&other.body) == key
                    }
            })
        });
        if let Some(other) = matching {
            let removed = self.versions.remove(index);
            let keep = if other > index { other - 1 } else { other };
            for release in removed.releases {
                self.versions[keep].add_release(release);
            }
            return keep;
        }
        self.versions[index].text = Some(text);
        index
    }
}

struct Pending {
    source: Source,
    request: Request,
    receiver: mpsc::Receiver<Answer>,
}

#[derive(Default)]
pub(super) struct Search {
    query: String,
    focused: bool,
    mode: Option<Source>,
    catalog: Catalog,
    results_source: Source,
    results: Option<Vec<Song>>,
    selected: Option<(usize, usize)>,
    error: Option<String>,
    fallback: Option<String>,
    pending: Option<Pending>,
}

impl Search {
    const MODE_KEY: &'static str = "lyrics_source";

    pub(super) fn new(ctx: &egui::Context) -> Self {
        Self {
            mode: ctx.data(|d| d.get_temp(egui::Id::new(Self::MODE_KEY))),
            ..Self::default()
        }
    }

    fn selected_version(&self) -> Option<&Version> {
        let (song, version) = self.selected?;
        self.results.as_ref()?.get(song)?.versions.get(version)
    }

    fn start(&mut self, ctx: &egui::Context, source: Source, request: Request) {
        let (tx, receiver) = mpsc::channel();
        let catalog = self.catalog.clone();
        let ctx = ctx.clone();
        let job = request.clone();
        self.pending = Some(Pending {
            source,
            request,
            receiver,
        });
        std::thread::spawn(move || {
            if tx.send(catalog.fetch(source, &job)).is_ok() {
                ctx.request_repaint();
            }
        });
    }

    fn search(&mut self, ctx: &egui::Context) {
        self.clear_results();
        if self.mode == Some(Source::Lrcmux) && artist_title(&self.query).is_none() {
            self.error = Some("Lrcmux нужен запрос вида «Исполнитель — Название».".into());
            return;
        }
        self.start(
            ctx,
            self.mode.unwrap_or_default(),
            Request::Search(self.query.trim().to_owned()),
        );
    }

    fn change_source(&mut self, ctx: &egui::Context, mode: Option<Source>) {
        if mode == Some(Source::Lrcmux) {
            if let Some(version) = self.selected_version() {
                self.query = version.track.title();
            }
        }
        self.mode = mode;
        let id = egui::Id::new(Self::MODE_KEY);
        ctx.data_mut(|d| match mode {
            Some(source) => d.insert_temp(id, source),
            None => d.remove::<Source>(id),
        });
        if self.results.is_some() || self.pending.is_some() || self.error.is_some() {
            self.search(ctx);
        }
        self.focused = false;
    }

    fn select(&mut self, ctx: &egui::Context, selection: (usize, usize)) {
        if self.selected == Some(selection) && self.pending.is_some() {
            return;
        }
        self.pending = None;
        self.error = None;
        self.fallback = None;
        self.selected = Some(selection);
        if let Some(v) = self.selected_version().filter(|v| v.text.is_none()) {
            self.start(ctx, self.results_source, Request::Lyrics(v.track.clone()));
        }
    }

    fn poll(&mut self, ctx: &egui::Context) {
        let Some(pending) = &self.pending else { return };
        let answer = match pending.receiver.try_recv() {
            Err(mpsc::TryRecvError::Empty) => return,
            Err(_) => Err("Запрос прерван.".into()),
            Ok(answer) => answer,
        };
        let Pending {
            source, request, ..
        } = self.pending.take().unwrap();
        // Free-text searches can only visit Lrcmux if the user supplied both
        // fields. Once a row is selected we always know its artist and title.
        let mut next = if self.mode.is_none() {
            source.next()
        } else {
            None
        };
        if next == Some(Source::Lrcmux)
            && matches!(&request, Request::Search(q) if artist_title(q).is_none())
        {
            next = Source::Lrcmux.next();
        }
        let reason = match answer {
            Ok(Reply::Matches(rows)) if next.is_some() && rows.is_empty() => {
                "Не найдено подходящих записей.".into()
            }
            Ok(Reply::Matches(rows)) => {
                self.results_source = source;
                self.results = Some(group_tracks(rows));
                return;
            }
            Ok(Reply::Direct(track, body)) => {
                let id = track.id;
                let mut songs = group_tracks(vec![track]);
                songs[0].loaded(0, LoadedText { id, source, body });
                self.results_source = source;
                self.results = Some(songs);
                self.selected = Some((0, 0));
                return;
            }
            Ok(Reply::Text(id, body)) => {
                if let (Some(songs), Some((i, j))) = (&mut self.results, self.selected) {
                    let selected = songs[i].loaded(j, LoadedText { id, source, body });
                    self.selected = Some((i, selected));
                }
                return;
            }
            Err(message) => message,
        };
        if let Some(next) = next {
            self.fallback = Some(format!("{}: {reason}", source.name()));
            let fallback = match request {
                Request::Lyrics(track) => Request::Match(track),
                other => other,
            };
            self.start(ctx, next, fallback);
        } else {
            self.error = Some(format!("{}: {reason}", source.name()));
        }
    }

    fn clear_results(&mut self) {
        self.results = None;
        self.selected = None;
        self.error = None;
        self.fallback = None;
        self.pending = None;
    }

    fn controls(&mut self, ui: &mut egui::Ui) {
        let mut mode = self.mode;
        ui.horizontal_wrapped(|ui| {
            ui.label("Источник");
            ui.selectable_value(&mut mode, None, "Авто")
                .on_hover_text("Если песня или текст не найдены, пробуем следующий источник.");
            for source in Source::ORDER {
                ui.selectable_value(&mut mode, Some(source), source.name());
            }
        });
        if self.mode != mode {
            self.change_source(ui.ctx(), mode);
        }
        ui.horizontal(|ui| {
            let field = ui.add(
                egui::TextEdit::singleline(&mut self.query)
                    .desired_width((ui.available_width() - 100.).max(80.))
                    .hint_text(if self.mode == Some(Source::Lrcmux) {
                        "Исполнитель — Название"
                    } else {
                        "Исполнитель или название песни"
                    }),
            );
            if !self.focused {
                field.request_focus();
                self.focused = true;
            }
            if field.changed() {
                self.clear_results();
            }
            let ready = self.pending.is_none() && !self.query.trim().is_empty();
            let enter = field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            if ui.add_enabled(ready, egui::Button::new("Найти")).clicked() || (ready && enter)
            {
                self.search(ui.ctx());
            }
        });
        ui.weak(match self.mode {
            None => "LRCLIB → NetEase → Lrcmux → Akkords.pro. Текст редактора не отправляется.",
            Some(Source::Lrcmux) => "Введите «Исполнитель — Название». Lrcmux сразу загрузит текст. Текст редактора не отправляется.",
            Some(_) => "Отправляются только запрос и данные выбранной песни. Текст редактора остаётся на компьютере.",
        });
        if let Some(rows) = &self.results {
            let prefix = if self.mode.is_none() && self.results_source != Source::Lrclib {
                "Резервный источник — "
            } else {
                ""
            };
            let source = format!("{prefix}{}", self.results_source.name());
            ui.weak(format!("{source} · Найдено песен: {}", rows.len()));
        } else {
            self.status(ui);
            if let Some(error) = &self.error {
                ui.colored_label(palette(ui).error, error);
            }
        }
    }

    fn status(&self, ui: &mut egui::Ui) {
        if let Some(message) = &self.fallback {
            ui.weak(message);
        }
        if let Some(pending) = &self.pending {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label("Загрузка…");
                ui.label(pending.source.name());
            });
        }
    }

    fn list(&mut self, ui: &mut egui::Ui) {
        let mut clicked = None;
        let show_release = self.results_source != Source::Akkords;
        let Some(songs) = &mut self.results else {
            return;
        };
        if songs.is_empty() {
            ui.label("Песен с текстом не найдено. Попробуйте другое название или имя исполнителя.");
            return;
        }
        let buttons = songs.iter().any(|s| s.versions.len() > 1);
        ui.scope(|ui| {
            ui.spacing_mut().item_spacing.y = 0.;
            let total = ui.available_width() - 12.;
            let width = total - if buttons { 104. } else { 0. };
            let compact = width < if show_release { 610. } else { 440. };
            let (head, _) = ui.allocate_exact_size(egui::vec2(width, 34.), egui::Sense::hover());
            paint_row(ui, head, compact, show_release, None, false);
            egui::ScrollArea::vertical()
                .drag_to_scroll(false)
                .id_salt(("songs", self.results_source, &self.query))
                .show(ui, |ui| {
                    for (i, song) in songs.iter_mut().enumerate() {
                        let count = song.versions.len();
                        let selected = self.selected.filter(|(s, _)| *s == i).map(|(_, v)| v);
                        for (j, version) in song.versions.iter().enumerate() {
                            if !song.expanded && j != selected.unwrap_or(0) {
                                continue;
                            }
                            let track = &version.track;
                            let (full, _) = ui.allocate_exact_size(
                                egui::vec2(total, if compact { 62. } else { 46. }),
                                egui::Sense::hover(),
                            );
                            let mut rect = full;
                            rect.max.x = rect.min.x + width;
                            let response = ui.interact(
                                rect,
                                ui.id().with(("version", self.results_source, track.id)),
                                egui::Sense::click(),
                            );
                            response.widget_info(|| {
                                egui::WidgetInfo::labeled(
                                    egui::WidgetType::Button,
                                    true,
                                    if show_release { format!("{}, {}", track.title(), track.release()) } else { track.title() },
                                )
                            });
                            if response.gained_focus()
                                && ui.input(|i| i.key_pressed(egui::Key::Tab))
                            {
                                response.scroll_to_me(None);
                            }
                            if response.clicked() {
                                clicked = Some((i, j));
                            }
                            let chosen = self.selected == Some((i, j));
                            let active = chosen || response.hovered() || response.has_focus();
                            if ui.is_rect_visible(rect) {
                                let number = if song.expanded {
                                    format!("{}.{}", i + 1, j + 1)
                                } else {
                                    (i + 1).to_string()
                                };
                                let clipped =
                                    paint_row(ui, rect, compact, show_release, Some((&number, track)), active);
                                if chosen || song.expanded {
                                    let c = palette(ui);
                                    ui.painter().vline(
                                        rect.left() + 2.,
                                        rect.shrink(4.).y_range(),
                                        Stroke::new(3_f32, if chosen { c.accent } else { c.rule }),
                                    );
                                }
                                let response =
                                    response.on_hover_cursor(egui::CursorIcon::PointingHand);
                                if clipped && !show_release {
                                    response.on_hover_text(track.title());
                                } else if clipped || version.releases.len() > 1 {
                                    response.on_hover_text(format!(
                                        "{}\n{}",
                                        track.title(),
                                        version.releases.join("\n")
                                    ));
                                }
                            }
                            if count > 1 && (!song.expanded || j == 0) {
                                let button = egui::Rect::from_center_size(
                                    egui::pos2(full.right() - 48., full.center().y),
                                    egui::vec2(96., 32.),
                                );
                                let caption = if song.expanded {
                                    "Свернуть".into()
                                } else {
                                    format!("Версии · {count}")
                                };
                                if ui
                                    .put(button, egui::Button::new(caption))
                                    .on_hover_text("Откройте записи для сравнения. Одинаковые тексты объединятся.")
                                    .clicked()
                                {
                                    song.expanded = !song.expanded;
                                    ui.ctx().request_repaint();
                                    break;
                                }
                            }
                        }
                    }
                });
        });
        if let Some(selection) = clicked {
            self.select(ui.ctx(), selection);
        }
    }

    fn preview_panel(&mut self, ui: &mut egui::Ui, replace: bool) -> bool {
        let colors = palette(ui);
        let Some(version) = self.selected_version() else {
            ui.heading("Текст песни");
            ui.add_space(8.);
            ui.colored_label(
                colors.muted,
                "Выберите песню в списке, чтобы посмотреть текст.",
            );
            return false;
        };
        let track = &version.track;
        ui.add(
            egui::Label::new(
                RichText::new(&track.track_name)
                    .size(19.)
                    .color(colors.accent),
            )
            .truncate(),
        );
        let detail = match track.album_name.as_deref().filter(|a| !a.is_empty()) {
            Some(album) => format!("{}  ·  {album}", track.artist_name),
            None => track.artist_name.clone(),
        };
        ui.add(egui::Label::new(RichText::new(detail).color(colors.muted)).truncate());
        if version.releases.len() > 1 && version.text.is_some() {
            ui.menu_button(
                format!("Одинаковый текст · {} записей", version.releases.len()),
                |ui| {
                    for name in &version.releases {
                        ui.label(name);
                    }
                },
            );
        }
        let Some(text) = &version.text else {
            self.status(ui);
            if let Some(error) = &self.error {
                ui.colored_label(colors.error, error);
                let other = self.results_source.next().unwrap_or_default();
                let query = if other == Source::Lrcmux {
                    track.title()
                } else {
                    track.track_name.clone()
                };
                if ui
                    .button(format!("Найти в {}", other.name()))
                    .on_hover_text(format!("Искать «{query}»"))
                    .clicked()
                {
                    self.query = query;
                    self.change_source(ui.ctx(), Some(other));
                } else if ui.button("Повторить").clicked() {
                    self.select(ui.ctx(), self.selected.unwrap());
                }
            }
            return false;
        };
        if text.source != self.results_source {
            ui.weak(format!(
                "Текст из {}. Проверьте версию перед импортом.",
                text.source.name()
            ));
        } else {
            ui.weak(format!("Текст из {}", text.source.name()));
        }
        if text.source == Source::Akkords {
            ui.hyperlink_to(
                "Открыть источник",
                format!("https://akkords.pro/?p={}", text.id),
            );
        } else if text.source == Source::NetEase {
            ui.hyperlink_to(
                "Открыть источник",
                format!("https://music.163.com/song?id={}", text.id),
            );
        }
        let import = ui
            .button(if replace {
                "Заменить оригинал"
            } else {
                "Импортировать в оригинал"
            })
            .clicked();
        if replace {
            ui.colored_label(colors.muted, "Написанный кавер сохранится.");
        }
        ui.separator();
        egui::ScrollArea::vertical()
            .id_salt((
                "lyrics_preview",
                text.source,
                text.id,
                &track.artist_name,
                &track.track_name,
            ))
            .show(ui, |ui| {
                ui.add(
                    egui::Label::new(RichText::new(&text.body).size(16.))
                        .wrap()
                        .selectable(true),
                );
            });
        import
    }

    fn panes(&mut self, ui: &mut egui::Ui, replace: bool) -> bool {
        let area = ui.available_rect_before_wrap();
        let (mut list, mut preview) = (area, area);
        if area.width() >= 740. {
            let x = area.left() + (area.width() * 0.60).round();
            list.max.x = x - 6.;
            preview.min.x = x + 6.;
        } else {
            let y = area.top() + (area.height() * 0.45).round();
            list.max.y = y - 5.;
            preview.min.y = y + 5.;
        }
        let mut left = ui.new_child(egui::UiBuilder::new().id_salt("matches").max_rect(list));
        left.set_clip_rect(list.intersect(ui.clip_rect()));
        self.list(&mut left);
        let mut right = ui.new_child(egui::UiBuilder::new().id_salt("lyrics").max_rect(preview));
        right.set_clip_rect(preview.intersect(ui.clip_rect()));
        ui.painter().rect_filled(preview, 7., palette(ui).canvas);
        egui::Frame::new()
            .inner_margin(14)
            .show(&mut right, |ui| self.preview_panel(ui, replace))
            .inner
    }
}

// The header and the scrolling rows share column boundaries.
fn paint_row(
    ui: &egui::Ui,
    rect: egui::Rect,
    compact: bool,
    show_release: bool,
    row: Option<(&str, &Track)>,
    active: bool,
) -> bool {
    let p = ui.painter();
    let c = palette(ui);
    let y = rect.center().y;
    let left = rect.left() + 40.;
    let end = rect.right() - if show_release { 82. } else { 32. };
    let artist = left + (end - left) * if show_release { 0.34 } else { 0.52 };
    let album = if show_release {
        left + (end - left) * 0.60
    } else {
        end
    };
    let right = rect.right() - 32.;
    if active || row.is_none() {
        p.rect_filled(rect, 5., if active { c.hover } else { c.surface });
    }
    p.hline(rect.x_range(), rect.bottom(), Stroke::new(1_f32, c.rule));
    let mut clipped = false;
    let mut cell = |text: &str, x: f32, limit: f32, center: f32, size: f32, color: Color32| {
        let mut job = egui::text::LayoutJob::simple_singleline(
            text.to_owned(),
            FontId::proportional(size),
            color,
        );
        job.wrap.max_width = (limit - x - 12.).max(1.);
        job.wrap.max_rows = 1;
        job.wrap.break_anywhere = true;
        let galley = p.layout_job(job);
        clipped |= galley.elided;
        p.galley(egui::pos2(x, center - galley.size().y / 2.), galley, color);
    };
    let aligned = |x, text: &str, size, color| {
        p.text(
            egui::pos2(x, y),
            egui::Align2::RIGHT_CENTER,
            text,
            FontId::proportional(size),
            color,
        );
    };
    let Some((index, track)) = row else {
        aligned(left - 7., "№", 13., c.muted);
        cell(
            if compact {
                "Песня и исполнитель"
            } else {
                "Песня"
            },
            left,
            end,
            y,
            14.,
            c.muted,
        );
        if !compact {
            cell("Исполнитель", artist, album, y, 14., c.muted);
            if show_release {
                cell("Альбом", album, end, y, 14., c.muted);
            }
        }
        if show_release {
            aligned(right, "Время", 14., c.muted);
        }
        return false;
    };
    aligned(
        left - 7.,
        index,
        14.,
        if active { c.accent } else { c.muted },
    );
    let title_color = if active { c.accent } else { c.ink };
    let record = track.album_name.as_deref().filter(|s| !s.trim().is_empty());
    if compact {
        cell(&track.track_name, left, end, y - 11., 17., title_color);
        let mut detail = track.artist_name.clone();
        if let Some(name) = record {
            detail.push_str("  ·  ");
            detail.push_str(name);
        }
        cell(&detail, left, end, y + 11., 14., c.muted);
    } else {
        cell(&track.track_name, left, artist, y, 17., title_color);
        cell(&track.artist_name, artist, album, y, 16., c.ink);
        if show_release {
            cell(record.unwrap_or("—"), album, end, y, 15., c.muted);
        }
    }
    if show_release {
        aligned(right, &track.time(), 15., c.ink);
    }
    let x = rect.right() - 17.;
    p.add(egui::Shape::line(
        vec![
            egui::pos2(x - 2., y - 4.),
            egui::pos2(x + 2., y),
            egui::pos2(x - 2., y + 4.),
        ],
        Stroke::new(1.5_f32, if active { c.accent } else { c.muted }),
    ));
    clipped
}

impl PoetApp {
    pub(super) fn lyrics_frame(&mut self, ctx: &egui::Context) {
        let replace = !self.cover_texts().0.trim().is_empty();
        let Some(search) = &mut self.lyrics else {
            return;
        };
        search.poll(ctx);
        let mut close = false;
        let mut import = false;
        let escape = ctx.input(|i| i.key_pressed(egui::Key::Escape));
        egui::CentralPanel::default().show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.heading("Поиск песен");
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    close = ui.button("Закрыть").clicked();
                });
            });
            ui.separator();
            search.controls(ui);
            if search.results.is_some() {
                ui.add_space(6.);
                import = search.panes(ui, replace);
            }
        });
        if import {
            if let Some(text) = search
                .selected_version()
                .and_then(|v| v.text.as_ref())
                .map(|t| t.body.clone())
            {
                self.lyrics = None;
                self.insert_original(ctx, &text);
            }
        } else if close || escape {
            self.lyrics = None;
            ctx.request_repaint();
        }
    }
}

#[cfg(test)]
fn fixture_track(id: u64, name: &str, artist: &str, album: &str, text: &str) -> (Track, String) {
    (
        Track {
            id,
            artist_name: artist.into(),
            track_name: name.into(),

            album_name: Some(album.into()),
            duration: Some(220.),
        },
        text.to_string(),
    )
}

#[cfg(test)]
fn preloaded(rows: Vec<(Track, String)>) -> Vec<Song> {
    let texts: HashMap<_, _> = rows.iter().map(|(track, text)| (track.id, text)).collect();
    let mut songs = group_tracks(rows.iter().map(|(track, _)| track.clone()).collect());
    for song in &mut songs {
        let mut index = 0;
        while index < song.versions.len() {
            let id = song.versions[index].track.id;
            let body = texts[&id].replace("\r\n", "\n");
            let selected = song.loaded(
                index,
                LoadedText {
                    id,
                    source: Source::Lrclib,
                    body,
                },
            );
            if selected == index {
                index += 1;
            }
        }
    }
    songs
}

#[cfg(test)]
impl Search {
    pub(super) fn local_server(&mut self, address: std::net::SocketAddr) {
        self.catalog = Catalog::local(address);
    }

    pub(super) fn delayed_fixture(&mut self) -> impl FnOnce() {
        let (tx, rx) = mpsc::channel();
        self.pending = Some(Pending {
            source: Source::Lrclib,
            request: Request::Search("первый запрос".into()),
            receiver: rx,
        });
        self.query = "первый запрос".into();
        move || assert!(tx.send(Ok(Reply::Matches(Vec::new()))).is_err())
    }

    pub(super) fn results_fixture(&mut self) {
        self.query = "белый теплоход".into();
        self.results = Some(preloaded(vec![
            fixture_track(
                0,
                "Белый теплоход",
                "Синяя птица",
                "Попурри",
                "[Куплет 1]\r\nСиний фонарь\r\nНа снегу",
            ),
            fixture_track(
                1,
                "Белый теплоход",
                "Синяя птица",
                &"Очень длинный альбом ".repeat(12),
                "Другая версия",
            ),
            fixture_track(
                2,
                "БЕЛЫЙ  теплоход",
                "Синяя Птица",
                "Сборник",
                "[куплет 1]\nСиний фонарь, на снегу!",
            ),
        ]));
    }

    pub(super) fn long_fixture(&mut self) {
        self.query = "Песня".into();
        self.results = Some(preloaded(
            (0..24)
                .map(|id| {
                    fixture_track(
                        id,
                        &format!("Песня {id}"),
                        "Исполнитель",
                        "Альбом",
                        "Другая версия",
                    )
                })
                .collect(),
        ));
    }
}

#[test]
fn lyrics_groups_only_matching_names_and_texts() {
    let rows = vec![
        fixture_track(1, "Ветер", "Группа", "А", "Тёплый ветер!\r\nНад рекой"),
        fixture_track(2, "ветер", " ГРУППА ", "Б", "теплый ветер над рекой"),
        fixture_track(
            3,
            "Ветер",
            "Группа",
            "В",
            "Тёплый ветер над рекой\nТёплый ветер над рекой",
        ),
        fixture_track(4, "Ветер", "Другой", "Г", "Тёплый ветер над рекой"),
        fixture_track(5, "Море", "Группа", "Д", "Тёплый ветер над рекой"),
        fixture_track(6, "Ветер", "Группа", "Е", "Тёплый ветер над водой"),
    ];
    assert_eq!(
        text_key("[Куплет 1]\nВе́тер\nПрипев:\nТише"),
        text_key("ветер тише")
    );
    assert_ne!(text_key("без сна"), text_key("бездна"));
    let songs = preloaded(rows);
    assert_eq!(songs.len(), 3);
    assert_eq!(songs[0].versions.len(), 3);
    assert_eq!(songs[0].versions[0].releases, ["А  ·  3:40", "Б  ·  3:40"]);
    assert_eq!(
        songs[0].versions[0].text.as_ref().unwrap().body,
        "Тёплый ветер!\nНад рекой"
    );
    assert_eq!(songs[0].versions[2].track.id, 6);
}

#[test]
#[ignore = "requires live services, traditional folk songs only"]
fn lyrics_live_folk_text() {
    let catalog = Catalog::default();
    for (source, query, id) in [
        (Source::Lrclib, "Чёрный ворон народная", 3399660),
        (Source::Akkords, "Ой, то не вечер", 15293),
    ] {
        let Reply::Matches(rows) = catalog
            .fetch(source, &Request::Search(query.into()))
            .unwrap()
        else {
            panic!()
        };
        let track = rows
            .into_iter()
            .find(|t| t.id == id)
            .expect("reference song in search results");
        let Reply::Text(returned, body) = catalog.fetch(source, &Request::Lyrics(track)).unwrap()
        else {
            panic!()
        };
        assert_eq!(returned, id);
        let lines = body
            .lines()
            .filter(|l| l.chars().filter(|c| ('а'..='я').contains(c)).count() >= 5)
            .count();
        eprintln!("{}: {lines} lines with Cyrillic text", source.name());
        assert!(lines >= 15);
        assert!(!body.contains("<span") && !body.contains("<p "));
        if source == Source::Akkords {
            assert!(!body.contains("Am") && !body.contains("E7"));
            assert!(body.contains("Куплет 4"));
        }
    }
}

#[test]
#[ignore = "live NetEase lookup of the 1860 song Kalinka, no credentials"]
fn lyrics_live_netease_kalinka() {
    let catalog = Catalog::default();
    let Reply::Matches(rows) = catalog
        .fetch(Source::NetEase, &Request::Search("Калинка".into()))
        .unwrap()
    else {
        panic!()
    };
    let track = rows
        .into_iter()
        .find(|t| t.id == 1832360670)
        .expect("reference recording of Kalinka in NetEase");
    let Reply::Text(_, body) = catalog
        .fetch(Source::NetEase, &Request::Lyrics(track))
        .unwrap()
    else {
        panic!()
    };
    assert!(name_key(&body).contains("калинка") && body.lines().count() >= 16);
    assert!(!body.contains("[00:") && !body.contains("作词"));
}

#[test]
#[ignore = "live Lrcmux lookup of the traditional song Black Raven, no credentials"]
fn lyrics_live_lrcmux_folk_song() {
    let catalog = Catalog::default();
    let request = Request::Search("Кукрыниксы — Чёрный ворон".into());
    let Reply::Direct(track, body) = catalog.fetch(Source::Lrcmux, &request).unwrap() else {
        panic!()
    };
    assert_eq!(name_key(&track.track_name), "черный ворон");
    assert!(name_key(&body).contains("ворон") && body.lines().count() >= 15);
    assert!(!body.contains("[00:"));
}

#[test]
#[ignore = "requires LRCLIB and Akkords.pro network access (metadata only)"]
fn lyrics_live_search() {
    let catalog = Catalog::default();
    for source in [Source::Lrclib, Source::Akkords] {
        let Reply::Matches(rows) = catalog
            .fetch(source, &Request::Search("Первый снег".into()))
            .unwrap()
        else {
            panic!()
        };
        assert!(rows
            .iter()
            .any(|row| name_key(&row.track_name) == "первый снег"));
    }
}
