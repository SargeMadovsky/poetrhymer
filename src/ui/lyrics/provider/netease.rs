//! NetEase returns recordings even when it has no corresponding lyrics.
use super::{
    get, lookup_title, plain_text, same_song, Answer, Catalog, Client, Reply, Request, Track,
};
use crate::ui::lyrics::name_key;
use serde::Deserialize;

#[derive(Deserialize)]
struct SearchResponse {
    code: i32,
    result: Option<Results>,
}

#[derive(Deserialize)]
struct Results {
    songs: Option<Vec<Recording>>,
}

#[derive(Deserialize)]
struct Recording {
    id: u64,
    name: String,
    artists: Vec<Name>,
    album: Option<Name>,
    duration: Option<f64>,
}

#[derive(Deserialize)]
struct Name {
    name: String,
}

#[derive(Deserialize)]
struct LyricsResponse {
    code: i32,
    lrc: Option<Lrc>,
    nolyric: Option<bool>,
    uncollected: Option<bool>,
}

#[derive(Deserialize)]
struct Lrc {
    lyric: Option<String>,
}

fn check_code(code: i32) -> Result<(), String> {
    match code {
        200 => Ok(()),
        -462 | 401 | 403 => Err("Сервис ограничил доступ без авторизации.".into()),
        _ => Err(format!("Ошибка сервиса (код {code}).")),
    }
}

impl Catalog {
    pub(super) fn fetch_netease(&self, client: &Client, request: &Request) -> Answer {
        match request {
            Request::Search(query) => self.search_netease(client, query).map(Reply::Matches),
            Request::Lyrics(track) => self
                .netease_text(client, track.id)?
                .ok_or_else(|| "Текст песни не найден.".into()),
            Request::Match(track) => {
                let query = format!("{} {}", track.artist_name, lookup_title(&track.track_name));
                let mut rows = self.search_netease(client, &query)?;
                rows.retain(|row| same_song(row, &track.artist_name, &track.track_name));
                if rows.is_empty() {
                    return Err("Совпадений по названию и исполнителю нет.".into());
                }
                rows.sort_by_key(|row| {
                    let distance = row
                        .duration
                        .zip(track.duration)
                        .map(|(a, b)| (a - b).abs() as u32)
                        .unwrap_or(u32::MAX);
                    (
                        row.album_name != track.album_name && track.album_name.is_some(),
                        distance,
                    )
                });
                // Several releases can share a title. Bound the number of lookups.
                for row in rows.iter().take(3) {
                    if let Some(text) = self.netease_text(client, row.id)? {
                        return Ok(text);
                    }
                }
                Err("Текст песни не найден.".into())
            }
        }
    }

    fn search_netease(&self, client: &Client, query: &str) -> Result<Vec<Track>, String> {
        let mut url = self.netease.clone();
        url.set_path("/api/search/get");
        url.query_pairs_mut()
            .append_pair("s", query)
            .append_pair("type", "1")
            .append_pair("offset", "0")
            .append_pair("limit", "20");
        let response: SearchResponse = get(client, url)?;
        check_code(response.code)?;
        let query = name_key(query);
        let words: Vec<_> = query
            .split(|c: char| !c.is_alphanumeric())
            .filter(|s| !s.is_empty())
            .collect();
        let mut rows = Vec::new();
        for song in response.result.and_then(|r| r.songs).unwrap_or_default() {
            let artist_name = song
                .artists
                .iter()
                .map(|a| a.name.trim())
                .filter(|name| !name.is_empty())
                .collect::<Vec<_>>()
                .join(", ");
            let title = song.name.trim();
            if song.id == 0 || artist_name.is_empty() || title.is_empty() {
                continue;
            }
            // NetEase can fill the rest of a short result list with unrelated songs.
            let key = name_key(&format!("{artist_name} {title}"));
            if words.is_empty() || !words.iter().all(|word| key.contains(word)) {
                continue;
            }
            rows.push(Track {
                id: song.id,
                artist_name,
                track_name: title.to_owned(),
                album_name: song.album.map(|album| album.name),
                duration: song.duration.map(|ms| ms / 1000.),
            });
        }
        rows.sort_by_key(|row| name_key(&row.track_name) != query);
        Ok(rows)
    }

    fn netease_text(&self, client: &Client, id: u64) -> Result<Option<Reply>, String> {
        let mut url = self.netease.clone();
        url.set_path("/api/song/lyric");
        url.query_pairs_mut()
            .append_pair("id", &id.to_string())
            .append_pair("lv", "1");
        let response: LyricsResponse = get(client, url)?;
        check_code(response.code)?;
        if response.nolyric == Some(true) || response.uncollected == Some(true) {
            return Ok(None);
        }
        Ok(response
            .lrc
            .and_then(|lrc| lrc.lyric)
            .and_then(|s| plain_text(&s))
            .map(|text| Reply::Text(id, text)))
    }
}
