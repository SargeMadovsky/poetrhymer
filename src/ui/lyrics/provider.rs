//! Catalogs return metadata first. Lrcmux resolves a single song directly.
mod akkords;
mod lrcmux;
mod netease;

use super::Track;
pub(super) use lrcmux::artist_title;
use reqwest::header::{ACCEPT_ENCODING, CONTENT_ENCODING};
use reqwest::{blocking::Client, Url};
use serde::{de::DeserializeOwned, Deserialize};
use std::io::Read;
use std::sync::LazyLock;
use std::time::Duration;

#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq)]
pub(super) enum Source {
    #[default]
    Lrclib,
    NetEase,
    Lrcmux,
    Akkords,
}

impl Source {
    pub(super) const ORDER: [Self; 4] = [Self::Lrclib, Self::NetEase, Self::Lrcmux, Self::Akkords];

    pub(super) fn name(self) -> &'static str {
        match self {
            Self::Lrclib => "LRCLIB",
            Self::NetEase => "NetEase",
            Self::Lrcmux => "Lrcmux",
            Self::Akkords => "Akkords.pro",
        }
    }

    pub(super) fn next(self) -> Option<Self> {
        let position = Self::ORDER.iter().position(|s| *s == self)?;
        Self::ORDER.get(position + 1).copied()
    }
}

#[derive(Clone)]
pub(super) enum Request {
    Search(String),
    Lyrics(Track),
    // Identifiers are only meaningful within the original catalog.
    Match(Track),
}

pub(super) enum Reply {
    Matches(Vec<Track>),
    Direct(Track, String),
    Text(u64, String),
}

pub(super) type Answer = Result<Reply, String>;

// Only strip descriptors that do not specify a different recording.
fn lookup_title(title: &str) -> &str {
    if let Some((name, note)) = title
        .trim()
        .strip_suffix(')')
        .and_then(|s| s.rsplit_once(" ("))
    {
        if !name.trim().is_empty()
            && matches!(
                super::name_key(note).as_str(),
                "народная песня" | "русская народная песня"
            )
        {
            return name.trim();
        }
    }
    title.trim()
}

fn same_song(track: &Track, artist: &str, title: &str) -> bool {
    super::name_key(&track.artist_name) == super::name_key(artist)
        && super::name_key(lookup_title(&track.track_name)) == super::name_key(lookup_title(title))
}

fn plain_text(raw: &str) -> Option<String> {
    use regex::Regex;
    static TAGS: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)^(?:\[(?:\d+:\d{1,2}(?:[.:]\d+)?|(?:ar|al|ti|au|by|offset|re|ve|length):[^\]]*)\]\s*)+").unwrap()
    });
    static CREDIT: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"^(?:作词|作詞|作曲|作词人|作曲人|编曲|編曲|制作人|混音|录音|词|曲)\s*[:：]")
            .unwrap()
    });
    let mut lines = Vec::new();
    for raw_line in raw.lines() {
        let line = raw_line.trim().trim_start_matches('\u{feff}').trim();
        let body = TAGS.replace(line, "");
        let body = body.trim();
        if body.is_empty() {
            if line.is_empty() && lines.last().is_some_and(|s: &String| !s.is_empty()) {
                lines.push(String::new());
            }
            continue;
        }
        if CREDIT.is_match(body)
            || matches!(
                body,
                "纯音乐，请欣赏" | "纯音乐，请欣赏。" | "暂无歌词" | "纯音乐，请欣赏！"
            )
        {
            continue;
        }
        lines.push(body.to_owned());
    }
    let text = lines.join("\n");
    (!super::text_key(&text).is_empty()).then(|| text.trim_end().to_owned())
}

#[derive(Clone)]
pub(super) struct Catalog {
    lrclib: Url,
    netease: Url,
    lrcmux: Url,
    akkords: Url,
}

impl Default for Catalog {
    fn default() -> Self {
        Self {
            lrclib: Url::parse("https://lrclib.net/").unwrap(),
            netease: Url::parse("https://music.163.com/").unwrap(),
            lrcmux: Url::parse("https://api.lrcmux.dev/").unwrap(),
            akkords: Url::parse("https://akkords.pro/").unwrap(),
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Summary {
    #[serde(flatten)]
    track: Track,
    instrumental: bool,
    has_plain_lyrics: bool,
}

#[derive(Deserialize)]
struct Body {
    #[serde(rename = "plainLyrics")]
    text: Option<String>,
}

impl Catalog {
    #[cfg(test)]
    pub(super) fn local(address: std::net::SocketAddr) -> Self {
        let base = Url::parse(&format!("http://{address}/")).unwrap();
        Self {
            lrclib: base.clone(),
            netease: base.clone(),
            lrcmux: base.clone(),
            akkords: base,
        }
    }

    pub(super) fn fetch(&self, source: Source, request: &Request) -> Answer {
        // Reuse an established connection between search and loading a row.
        // Building the blocking client lazily keeps it off the UI thread.
        static CLIENT: LazyLock<Result<Client, &'static str>> = LazyLock::new(|| {
            Client::builder()
                .user_agent(concat!(
                    "PoetRhymer/",
                    env!("CARGO_PKG_VERSION"),
                    " (https://github.com/SargeMadovsky/poetrhymer)"
                ))
                .connect_timeout(Duration::from_secs(5))
                .timeout(Duration::from_secs(15))
                .build()
                .map_err(|_| "Ошибка подключения.")
        });
        let client = CLIENT.as_ref().map_err(|e| *e)?;
        // Preserve the original structured query for a later Lrcmux lookup.
        let normalized = match request {
            Request::Search(q) if source != Source::Lrcmux => {
                artist_title(q).map(|(artist, title)| Request::Search(format!("{artist} {title}")))
            }
            _ => None,
        };
        let request = normalized.as_ref().unwrap_or(request);
        match source {
            Source::Lrclib => self.fetch_lrclib(client, request),
            Source::NetEase => self.fetch_netease(client, request),
            Source::Lrcmux => self.fetch_lrcmux(client, request),
            Source::Akkords => self.fetch_akkords(client, request),
        }
    }

    fn fetch_lrclib(&self, client: &Client, request: &Request) -> Answer {
        let mut url = self.lrclib.clone();
        match request {
            Request::Search(query) => {
                url.set_path("/api/v2/search");
                url.query_pairs_mut().append_pair("q", query);
                let tracks = get::<Vec<Summary>>(client, url)?
                    .into_iter()
                    .filter(|s| {
                        s.has_plain_lyrics
                            && !s.instrumental
                            && !s.track.artist_name.trim().is_empty()
                            && !s.track.track_name.trim().is_empty()
                    })
                    .map(|s| s.track)
                    .collect();
                Ok(Reply::Matches(tracks))
            }
            Request::Lyrics(track) => {
                url.set_path(&format!("/api/get/{}", track.id));
                let text = get::<Body>(client, url)?
                    .text
                    .filter(|t| !super::text_key(t).is_empty())
                    .ok_or("Текст песни не найден.")?;
                Ok(Reply::Text(
                    track.id,
                    text.replace("\r\n", "\n").replace('\r', "\n"),
                ))
            }
            Request::Match(_) => Err("Неверный источник записи.".into()),
        }
    }
}

// Keep compression local to the lyrics client. A truncated gzip stream must not
// be accepted even if its decoded prefix happens to be a valid JSON document.
fn get<T: DeserializeOwned>(client: &Client, url: Url) -> Result<T, String> {
    let response = client
        .get(url)
        .header(ACCEPT_ENCODING, "gzip")
        .send()
        .map_err(|err| {
            if err.is_timeout() {
                "Истекло время ожидания."
            } else {
                "Нет соединения с сервисом."
            }
        })?;
    match response.status().as_u16() {
        200 => (),
        404 => return Err("Запись не найдена.".into()),
        429 | 503 => return Err("Сервис перегружен. Повторите запрос позже.".into()),
        status => return Err(format!("Сервис недоступен (HTTP {status}).")),
    }
    let encoding = response
        .headers()
        .get(CONTENT_ENCODING)
        .map(|h| h.as_bytes())
        .unwrap_or(b"identity");
    let reader: Box<dyn Read> = if encoding.eq_ignore_ascii_case(b"gzip") {
        Box::new(flate2::read::MultiGzDecoder::new(response))
    } else if encoding.eq_ignore_ascii_case(b"identity") {
        Box::new(response)
    } else {
        return Err("Неподдерживаемое сжатие ответа.".into());
    };
    const LIMIT: u64 = 2 * 1024 * 1024;
    let mut bytes = Vec::new();
    reader
        .take(LIMIT + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| "Не удалось загрузить ответ целиком.")?;
    if bytes.len() as u64 > LIMIT {
        return Err("Ответ сервиса слишком большой.".into());
    }
    serde_json::from_slice(&bytes).map_err(|err| {
        if err.is_eof() {
            "Получен неполный ответ.".into()
        } else {
            "Сервис вернул ответ в неожиданном формате.".into()
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lyrics_metadata_and_instrumental_placeholders_are_not_words() {
        for input in [
            "[ti:Test]\n[ar:Artist]\n[00:00.00] 作曲 : Author\n[00:00:01]",
            "[00:00.11] 纯音乐，请欣赏",
            "[00:00.11] 暂无歌词",
            "[00:00.10] ...\n\n",
        ] {
            assert_eq!(plain_text(input), None);
        }
        assert_eq!(
            plain_text("[00:01.00] [Куплет 1]\n[00:02.00] Мой текст\n\n[00:05] Second line")
                .unwrap(),
            "[Куплет 1]\nМой текст\n\nSecond line"
        );
    }

    #[test]
    fn lyrics_lookup_preserves_specific_versions() {
        assert_eq!(
            artist_title("A-ha - One - Two"),
            Some(("A-ha", "One - Two"))
        );
        assert_eq!(artist_title("A-ha"), None);
        assert_eq!(
            lookup_title("Чёрный ворон (Народная песня)"),
            "Чёрный ворон"
        );
        assert_eq!(lookup_title("Песня (Live)"), "Песня (Live)");
    }
}
