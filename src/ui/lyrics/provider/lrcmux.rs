//! Lrcmux has a lookup endpoint, not a free-form search index.
use super::{
    get, lookup_title, plain_text, same_song, Answer, Catalog, Client, Reply, Request, Track,
};
use serde::Deserialize;

pub(in crate::ui::lyrics) fn artist_title(query: &str) -> Option<(&str, &str)> {
    [" — ", " – ", " - "].into_iter().find_map(|separator| {
        let (artist, title) = query.split_once(separator)?;
        let pair = (artist.trim(), title.trim());
        (!pair.0.is_empty() && !pair.1.is_empty()).then_some(pair)
    })
}

#[derive(Deserialize)]
struct Response {
    track: Recording,
    lines: Vec<Line>,
}

#[derive(Deserialize)]
struct Recording {
    artist: String,
    title: String,
    album: Option<String>,
    duration: Option<f64>,
}

#[derive(Deserialize)]
struct Line {
    text: String,
}

impl Catalog {
    pub(super) fn fetch_lrcmux(&self, client: &Client, request: &Request) -> Answer {
        let (artist, title) = match request {
            Request::Search(query) => {
                artist_title(query).ok_or("Введите исполнителя и название через тире.")?
            }
            Request::Match(t) | Request::Lyrics(t) => {
                (t.artist_name.as_str(), t.track_name.as_str())
            }
        };
        let mut url = self.lrcmux.clone();
        url.set_path("/get");
        url.query_pairs_mut()
            .append_pair("artist", artist)
            .append_pair("title", lookup_title(title))
            .append_pair("sources", "!lrclib")
            .append_pair("format", "json")
            .append_pair("level", "none");
        let response: Response = get(client, url)?;
        let song = response.track;
        // There are no numeric catalog IDs here. Only one record is returned.
        let track = Track {
            id: 0,
            artist_name: song.artist,
            track_name: song.title,
            album_name: song.album,
            duration: song.duration,
        };
        if !same_song(&track, artist, title) {
            return Err("Не совпадают название или исполнитель.".into());
        }
        let lines: Vec<_> = response.lines.into_iter().map(|line| line.text).collect();
        let text = plain_text(&lines.join("\n")).ok_or("Текст песни не найден.")?;
        match request {
            Request::Search(_) => Ok(Reply::Direct(track, text)),
            _ => Ok(Reply::Text(track.id, text)),
        }
    }
}
