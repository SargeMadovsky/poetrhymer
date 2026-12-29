//! Public WordPress catalog. Only load the selected post's chords paragraph.
use super::{get, Answer, Catalog, Client, Reply, Request, Track};
use crate::ui::lyrics::{name_key, text_key};
use quick_xml::{events::Event, Reader};
use regex::Regex;
use serde::Deserialize;
use std::sync::LazyLock;

#[derive(Deserialize)]
struct Rendered {
    rendered: String,
}

#[derive(Deserialize)]
struct Post {
    id: u64,
    title: Rendered,
    link: String,
    #[serde(rename = "_embedded")]
    embedded: Option<Embedded>,
}

#[derive(Deserialize)]
struct Embedded {
    #[serde(rename = "wp:term", default)]
    terms: Vec<Vec<Term>>,
}

#[derive(Deserialize)]
struct Term {
    taxonomy: String,
    name: String,
}

#[derive(Deserialize)]
struct Artist {
    id: u64,
    name: String,
}

#[derive(Deserialize)]
struct Page {
    id: u64,
    content: Rendered,
}

fn entities(s: &str) -> String {
    static ENTITY: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"&(#(?:[xX][0-9a-fA-F]+|[0-9]+)|[a-zA-Z][a-zA-Z0-9]+);").unwrap()
    });
    ENTITY
        .replace_all(s, |c: &regex::Captures<'_>| {
            quick_xml::escape::unescape(&c[0])
                .map(|v| v.into_owned())
                .unwrap_or_else(|_| c[0].to_owned())
        })
        .replace('\u{a0}', " ")
}

fn artist_key(s: &str) -> String {
    // Categories can include a long form, e.g. «Кино (Виктор Цой)».
    name_key(s.split(" (").next().unwrap_or(s))
}

impl Catalog {
    pub(super) fn fetch_akkords(&self, client: &Client, request: &Request) -> Answer {
        let id = match request {
            Request::Search(query) => {
                return self.search_akkords(client, query).map(Reply::Matches)
            }
            Request::Lyrics(track) => track.id,
            Request::Match(track) => {
                let title = name_key(&track.track_name);
                let artist = name_key(&track.artist_name);
                let rows = self.posts(client, &track.track_name, None)?;
                let mut matches = rows.iter().filter(|row| {
                    name_key(&row.track_name) == title
                        && (name_key(&row.artist_name) == artist
                            || artist_key(&row.artist_name) == artist)
                });
                let row = matches
                    .next()
                    .ok_or("Совпадений по названию и исполнителю нет.")?;
                if matches.next().is_some() {
                    return Err("Найдено несколько версий. Выберите запись вручную.".into());
                }
                row.id
            }
        };
        let mut url = self.akkords.clone();
        url.set_path(&format!("/wp-json/wp/v2/posts/{id}"));
        url.query_pairs_mut().append_pair("_fields", "id,content");
        let page: Page = get(client, url)?;
        if page.id != id {
            return Err("Получена другая запись.".into());
        }
        parse_song(&page.content.rendered).map(|body| Reply::Text(id, body))
    }

    fn posts(
        &self,
        client: &Client,
        query: &str,
        artist: Option<u64>,
    ) -> Result<Vec<Track>, String> {
        let mut url = self.akkords.clone();
        url.set_path("/wp-json/wp/v2/posts");
        {
            let mut params = url.query_pairs_mut();
            if !query.is_empty() {
                params
                    .append_pair("search", query)
                    .append_pair("search_columns[]", "post_title");
            }
            if let Some(id) = artist {
                params.append_pair("categories", &id.to_string());
            }
            params
                .append_pair("per_page", if artist.is_some() { "100" } else { "25" })
                .append_pair("_embed", "wp:term")
                .append_pair("_fields", "id,title,link,_links,_embedded");
        }
        let posts: Vec<Post> = get(client, url)?;
        Ok(posts
            .into_iter()
            .filter_map(|post| {
                if !post.link.starts_with("https://akkords.pro/songs/") {
                    return None;
                }
                let category = post
                    .embedded?
                    .terms
                    .into_iter()
                    .flatten()
                    .find(|term| term.taxonomy == "category")?;
                let title = entities(post.title.rendered.trim());
                let artist_name = entities(category.name.trim());
                if title.is_empty() || artist_name.is_empty() {
                    return None;
                }
                Some(Track {
                    id: post.id,
                    track_name: title,
                    artist_name,
                    album_name: None,
                    duration: None,
                })
            })
            .collect())
    }

    fn search_akkords(&self, client: &Client, query: &str) -> Result<Vec<Track>, String> {
        let mut rows = self.posts(client, query, None)?;
        let key = name_key(query);
        rows.sort_by_key(|row| name_key(&row.track_name) != key);
        // A title search alone misses artist names and "artist title" queries.
        if rows.is_empty() || !key.contains(' ') {
            let mut url = self.akkords.clone();
            url.set_path("/wp-json/wp/v2/categories");
            url.query_pairs_mut()
                .append_pair("search", key.split_whitespace().next().unwrap_or(""))
                .append_pair("_fields", "id,name")
                .append_pair("per_page", "50");
            let by_artist = || -> Result<Vec<Track>, String> {
                let artists: Vec<Artist> = get(client, url)?;
                let matched = artists
                    .iter()
                    .filter_map(|a| {
                        let name = artist_key(&entities(&a.name));
                        let rest = key.strip_prefix(&name)?;
                        (rest.is_empty() || rest.starts_with(' ')).then_some((a.id, rest.trim()))
                    })
                    .min_by_key(|(_, rest)| rest.len());
                match matched {
                    Some((id, rest)) => self.posts(client, rest, Some(id)),
                    None => Ok(vec![]),
                }
            };
            match by_artist() {
                Ok(mut extra) => rows.append(&mut extra),
                Err(e) if rows.is_empty() => return Err(e),
                Err(_) => (),
            }
        }
        Ok(rows)
    }
}

// wp/v2 returns a fragment containing artwork, instructions and the song.
// Only p.chords is song content. The site's spans contain chord positions.
fn parse_song(html: &str) -> Result<String, String> {
    let mut reader = Reader::from_str(html);
    // WordPress also emits HTML void elements such as <img> and <br>.
    reader.config_mut().check_end_names = false;
    let mut song = String::new();
    let mut in_song = false;
    let mut skip = 0;
    loop {
        match reader
            .read_event()
            .map_err(|_| "Не удалось разобрать разметку песни.")?
        {
            Event::Start(tag) if tag.name().as_ref() == b"p" => {
                in_song = tag
                    .try_get_attribute("class")
                    .ok()
                    .flatten()
                    .is_some_and(|a| {
                        a.value
                            .split(|c| c.is_ascii_whitespace())
                            .any(|v| v == b"chords")
                    });
                skip = 0;
            }
            Event::End(tag) if tag.name().as_ref() == b"p" && in_song => {
                song.push_str("\n\n");
                in_song = false;
            }
            Event::Eof => break,
            _ if !in_song => (),
            Event::Start(tag) if matches!(tag.name().as_ref(), b"span" | b"script" | b"style") => {
                if skip == 0 {
                    song.push('\0');
                }
                skip += 1;
            }
            Event::End(tag)
                if matches!(tag.name().as_ref(), b"span" | b"script" | b"style") && skip > 0 =>
            {
                skip -= 1
            }
            _ if skip > 0 => (),
            Event::Start(tag) | Event::Empty(tag) if tag.name().as_ref() == b"br" => {
                song.push('\n')
            }
            Event::Text(t) => song.push_str(&String::from_utf8_lossy(&t)),
            Event::GeneralRef(r) => {
                song.push('&');
                song.push_str(&String::from_utf8_lossy(&r));
                song.push(';');
            }
            _ => (),
        }
    }
    if in_song || skip != 0 {
        return Err("Получен неполный текст песни.".into());
    }
    let mut output = String::new();
    for raw in entities(&song).lines() {
        let stripped = raw.replace('\0', "");
        let line = stripped.trim();
        // A line of just chords must not insert a blank between every lyric.
        if raw.contains('\0') && line.is_empty() {
            continue;
        }
        if line.is_empty() && (output.is_empty() || output.ends_with("\n\n")) {
            continue;
        }
        output.push_str(line);
        output.push('\n');
    }
    if text_key(&output).is_empty() {
        return Err("Текст песни не найден.".into());
    }
    Ok(output.trim_end().to_owned())
}
