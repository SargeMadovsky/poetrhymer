use super::*;
use reqwest::blocking::Client;
use serde::Deserialize;
use std::collections::{HashMap, HashSet};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Track {
    id: u64,
    artist_name: String,
    track_name: String,
    album_name: Option<String>,
    duration: Option<f64>,
    plain_lyrics: Option<String>,
    instrumental: bool,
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
    text: String,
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
    let mut by_text = HashMap::<(usize, String), usize>::new();
    let mut ids = HashSet::new();
    for mut track in rows {
        let Some(raw) = track.plain_lyrics.take() else {
            continue;
        };
        if track.instrumental || raw.trim().is_empty() || !ids.insert(track.id) {
            continue;
        }
        let text = raw.replace("\r\n", "\n").replace('\r', "\n");
        let mut key = text_key(&text);
        if key.is_empty() {
            key = text.trim().to_owned();
        }
        let name = (name_key(&track.artist_name), name_key(&track.track_name));
        let index = *by_name.entry(name).or_insert_with(|| {
            songs.push(Song::default());
            songs.len() - 1
        });
        let versions = &mut songs[index].versions;
        let release = track.release();
        let version = *by_text.entry((index, key)).or_insert(versions.len());
        if let Some(existing) = versions.get_mut(version) {
            if !existing.releases.contains(&release) {
                existing.releases.push(release);
            }
        } else {
            versions.push(Version {
                track,
                text,
                releases: vec![release],
            });
        }
    }
    songs
}

type Answer = Result<Vec<Song>, &'static str>;

fn request(
    client: &Client,
    url: &str,
    query: &[(&str, &str)],
) -> Result<reqwest::blocking::Response, &'static str> {
    let response = client
        .get(url)
        .query(query)
        .send()
        .map_err(|_| "Нет ответа от LRCLIB. Проверьте подключение к интернету.")?;
    match response.status().as_u16() {
        200 => Ok(response),
        404 => Err("Запись не найдена. Выберите другую версию."),
        429 | 503 => Err("LRCLIB перегружен. Повторите запрос позже."),
        _ => Err("LRCLIB недоступен. Попробуйте позже."),
    }
}

fn client() -> Result<Client, &'static str> {
    Client::builder()
        .user_agent(concat!("PoetRhymer/", env!("CARGO_PKG_VERSION")))
        .timeout(Duration::from_secs(15))
        .build()
        .map_err(|_| "Не удалось подключиться к LRCLIB.")
}

fn search(query: &str) -> Answer {
    // The full search includes plainLyrics, so comparing versions costs one request.
    let rows = request(&client()?, "https://lrclib.net/api/search", &[("q", query)])?
        .json()
        .map_err(|_| "Не удалось прочитать результаты LRCLIB.")?;
    Ok(group_tracks(rows))
}

#[derive(Default)]
pub(super) struct Search {
    query: String,
    focused: bool,
    results: Option<Vec<Song>>,
    selected: Option<(usize, usize)>,
    error: Option<&'static str>,
    pending: Option<mpsc::Receiver<Answer>>,
}

impl Search {
    fn selected_version(&self) -> Option<&Version> {
        let (song, version) = self.selected?;
        self.results.as_ref()?.get(song)?.versions.get(version)
    }

    fn start(&mut self, ctx: &egui::Context, work: impl FnOnce() -> Answer + Send + 'static) {
        let (tx, rx) = mpsc::channel();
        self.pending = Some(rx);
        self.error = None;
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            if tx.send(work()).is_ok() {
                ctx.request_repaint();
            }
        });
    }

    fn poll(&mut self) {
        let Some(rx) = &self.pending else { return };
        match rx.try_recv() {
            Err(mpsc::TryRecvError::Empty) => return,
            Err(_) => self.error = Some("Запрос прерван."),
            Ok(Err(message)) => self.error = Some(message),
            Ok(Ok(rows)) => self.results = Some(rows),
        }
        self.pending = None;
    }

    fn clear_results(&mut self) {
        self.results = None;
        self.selected = None;

        self.error = None;
        self.pending = None;
    }

    fn controls(&mut self, ui: &mut egui::Ui) {
        let colors = palette(ui);
        ui.horizontal(|ui| {
            let field = ui.add(
                egui::TextEdit::singleline(&mut self.query)
                    .desired_width((ui.available_width() - 100.).max(80.))
                    .hint_text("Исполнитель или название песни"),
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
                let query = self.query.trim().to_owned();
                self.clear_results();
                self.start(ui.ctx(), move || search(&query));
            }
        });
        ui.weak("В LRCLIB отправляется только поисковый запрос. Текст редактора остаётся на компьютере.");

        if let Some(error) = self.error {
            ui.colored_label(colors.error, error);
        }
        if self.pending.is_some() {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label("Загрузка…");
            });
        }
    }

    fn list(&mut self, ui: &mut egui::Ui) {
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
            let compact = width < 610.;
            let (head, _) = ui.allocate_exact_size(egui::vec2(width, 34.), egui::Sense::hover());
            paint_row(ui, head, compact, None, false);
            egui::ScrollArea::vertical()
                .drag_to_scroll(false)
                .id_salt(("songs", &self.query))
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
                                ui.id().with(("version", track.id)),
                                egui::Sense::click(),
                            );
                            response.widget_info(|| {
                                egui::WidgetInfo::labeled(
                                    egui::WidgetType::Button,
                                    true,
                                    format!("{}, {}", track.title(), track.release()),
                                )
                            });
                            if response.gained_focus()
                                && ui.input(|i| i.key_pressed(egui::Key::Tab))
                            {
                                response.scroll_to_me(None);
                            }
                            if response.clicked() {
                                self.selected = Some((i, j));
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
                                    paint_row(ui, rect, compact, Some((&number, track)), active);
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
                                if clipped || version.releases.len() > 1 {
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
                                    .on_hover_text("Показаны только разные тексты песни")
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
    }

    fn preview_panel(&self, ui: &mut egui::Ui, replace: bool) -> bool {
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
        if version.releases.len() > 1 {
            ui.menu_button(
                format!("Одинаковый текст · {} записей", version.releases.len()),
                |ui| {
                    for name in &version.releases {
                        ui.label(name);
                    }
                },
            );
        }
        let text = &version.text;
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
            .id_salt(("lyrics_preview", track.id))
            .show(ui, |ui| {
                ui.add(
                    egui::Label::new(RichText::new(text).size(16.))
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
    row: Option<(&str, &Track)>,
    active: bool,
) -> bool {
    let p = ui.painter();
    let c = palette(ui);
    let y = rect.center().y;
    let left = rect.left() + 40.;
    let end = rect.right() - 82.;
    let artist = left + (end - left) * 0.34;
    let album = left + (end - left) * 0.60;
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
            cell("Альбом", album, end, y, 14., c.muted);
        }
        aligned(right, "Время", 14., c.muted);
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
        cell(record.unwrap_or("—"), album, end, y, 15., c.muted);
    }
    let duration = track.time();
    aligned(right, &duration, 15., c.ink);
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
        search.poll();
        let mut close = false;
        let mut import = false;
        let escape = ctx.input(|i| i.key_pressed(egui::Key::Escape));
        egui::CentralPanel::default().show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.heading("Поиск песен в LRCLIB");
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
            if let Some(text) = search.selected_version().map(|v| v.text.clone()) {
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
fn fixture_track(id: u64, name: &str, artist: &str, album: &str, text: &str) -> Track {
    Track {
        id,
        artist_name: artist.into(),
        track_name: name.into(),
        album_name: Some(album.into()),
        duration: Some(220.),
        plain_lyrics: Some(text.into()),
        instrumental: false,
    }
}

#[cfg(test)]
impl Search {
    pub(super) fn delayed_fixture(&mut self) -> impl FnOnce() {
        let (tx, rx) = mpsc::channel();
        self.pending = Some(rx);
        self.query = "первый запрос".into();
        move || assert!(tx.send(Ok(Vec::new())).is_err())
    }

    pub(super) fn results_fixture(&mut self) {
        self.query = "белый теплоход".into();
        self.results = Some(group_tracks(vec![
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
        self.results = Some(group_tracks(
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
    let rows: Vec<Track> = serde_json::from_str(r#"[
        {"id":1,"artistName":"Группа","trackName":"Ветер","albumName":"А","duration":200,"instrumental":false,"plainLyrics":"Тёплый ветер!\r\nНад рекой"},
        {"id":2,"artistName":" ГРУППА ","trackName":"ветер","albumName":"Б","duration":202,"instrumental":false,"plainLyrics":"теплый ветер над рекой."},
        {"id":3,"artistName":"Группа","trackName":"Ветер","instrumental":false,"plainLyrics":"Тёплый ветер над рекой\nТёплый ветер над рекой"},
        {"id":4,"artistName":"Другой","trackName":"Ветер","instrumental":false,"plainLyrics":"Тёплый ветер над рекой"},
        {"id":5,"artistName":"Группа","trackName":"Море","instrumental":false,"plainLyrics":"Тёплый ветер над рекой"},
        {"id":6,"artistName":"Группа","trackName":"Ветер","instrumental":false,"plainLyrics":"Тёплый ветер над водой"},
        {"id":7,"artistName":"Группа","trackName":"Ветер","instrumental":false,"plainLyrics":null},
        {"id":8,"artistName":"Группа","trackName":"Ветер","instrumental":true,"plainLyrics":"Instrumental"}
    ]"#).unwrap();
    assert_eq!(
        text_key("[Куплет 1]\nВе́тер\nПрипев:\nТише"),
        text_key("ветер тише")
    );
    assert_ne!(text_key("без сна"), text_key("бездна"));
    let songs = group_tracks(rows);
    assert_eq!(songs.len(), 3);
    assert_eq!(songs[0].versions.len(), 3);
    assert_eq!(songs[0].versions[0].releases, ["А  ·  3:20", "Б  ·  3:22"]);
    assert_eq!(songs[0].versions[0].text, "Тёплый ветер!\nНад рекой");
    assert_eq!(songs[0].versions[2].track.id, 6);
}

#[test]
#[ignore = "requires LRCLIB network access"]
fn lyrics_live_search() {
    // Validate the full search route with a no-match query, then check live metadata.
    assert!(search("poetrhymersearchtest0b3d8d121f82")
        .unwrap()
        .is_empty());
    for query in ["Кино Группа крови", "Coldplay Yellow"] {
        let rows: Vec<serde_json::Value> = request(
            &client().unwrap(),
            "https://lrclib.net/api/v2/search",
            &[("q", query)],
        )
        .unwrap()
        .json()
        .unwrap();
        assert!(rows.iter().any(|row| row["hasPlainLyrics"] == true));
    }
}
