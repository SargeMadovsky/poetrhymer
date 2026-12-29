use super::*;
use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;

const LR: &str = r#"[
    {"id":7,"artistName":"A/B","trackName":"Тест?","hasPlainLyrics":true,"instrumental":false},
    {"id":8,"artistName":"A/B","trackName":"Без слов","hasPlainLyrics":true,"instrumental":true},
    {"id":9,"artistName":"A/B","trackName":"Нет текста","hasPlainLyrics":false,"instrumental":false}
]"#;
const POSTS: &str = r#"[{"id":42,"title":{"rendered":"Тест?"},"link":"https://akkords.pro/songs/artist/test/","_embedded":{"wp:term":[[{"taxonomy":"category","name":"A/B"}],[{"taxonomy":"post_tag","name":"Другое"}]]}}]"#;
const PAGE: &str = r#"{"id":42,"content":{"rendered":"<h2>Разбор</h2><img src='test'><p class=\"chords\"><b>Куплет 1:</b>\n<span>Em</span>\nСтрока &amp; текст\n   <span>Am</span>\nПродолжение<br><br>Ещё&#160;строка</p><script>лишнее</script>"}}"#;
const SEARCH: &str = "/api/v2/search?q=A%2FB+%23";
const GET: &str = "/api/get/7";
const NET_SEARCH: &str = "/api/search/get?s=A%2FB+%23&type=1&offset=0&limit=20";
const NET_MATCH: &str =
    "/api/search/get?s=A%2FB+%D0%A2%D0%B5%D1%81%D1%82%3F&type=1&offset=0&limit=20";
const NET_TEXT: &str = "/api/song/lyric?id=3371596222&lv=1";
const NET: &str = r#"{"code":200,"result":{"songs":[
    {"id":9,"name":"Похожая песня","artists":[{"name":"Другой"}]},
    {"id":3371596222,"name":"Тест?","artists":[{"name":"A/B"}],"album":{"name":"Альбом А"},"duration":220002}
]}}"#;
const NET_EMPTY: &str = r#"{"code":200,"result":{"songCount":0}}"#;
const NET_BLANK: &str = r#"{"code":200,"lrc":{"version":1,"lyric":""}}"#;
const NET_LRC: &str = r#"{"code":200,"lrc":{"lyric":"[ar:A/B]\r\n[00:00.00] 作曲 : Author\n[00:01.200][01:02.30] Строка первая\n[00:02.50]Строка вторая\n[00:03.50]"},"tlyric":{"lyric":"Перевод"}}"#;
const MUX_LOOKUP: &str =
    "/get?artist=A%2FB&title=%D0%A2%D0%B5%D1%81%D1%82%3F&sources=%21lrclib&format=json&level=none";
const MUX: &str = r#"{"track":{"artist":"A/B","title":"Тест?","duration":220,"album":"Запись Б"},"lines":[{"text":"Первая строка"},{"text":""},{"text":"Вторая строка"}],"meta":{"source":{"id":"deezer"}}}"#;
// Test transport sentinel. On the wire the server returns HTTP 200.
const TRUNCATED_GZIP: u16 = 0;
const POSTS_SEARCH: &str = "/wp-json/wp/v2/posts?search=A%2FB+%23&search_columns%5B%5D=post_title&per_page=25&_embed=wp%3Aterm&_fields=id%2Ctitle%2Clink%2C_links%2C_embedded";
const MATCH: &str = "/wp-json/wp/v2/posts?search=%D0%A2%D0%B5%D1%81%D1%82%3F&search_columns%5B%5D=post_title&per_page=25&_embed=wp%3Aterm&_fields=id%2Ctitle%2Clink%2C_links%2C_embedded";
const TEXT: &str = "/wp-json/wp/v2/posts/42?_fields=id%2Ccontent";

fn setup(responses: Vec<(u16, &'static str)>) -> (Panel, mpsc::Receiver<String>) {
    setup_query("A/B #", responses)
}

fn setup_query(
    query: &str,
    responses: Vec<(u16, &'static str)>,
) -> (Panel, mpsc::Receiver<String>) {
    let mut panel = Panel::new(1.);
    panel.app.replace_document(String::new(), None);
    panel.app.editor_tab = EditorTab::Cover;
    panel.click("Найти песню");
    let server = TcpListener::bind("127.0.0.1:0").unwrap();
    panel
        .app
        .lyrics
        .as_mut()
        .unwrap()
        .local_server(server.local_addr().unwrap());
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        for (status, body) in responses {
            let (mut stream, _) = server.accept().unwrap();
            let mut lines = BufReader::new(&stream).lines();
            let request = lines.next().unwrap().unwrap();
            let headers: Vec<_> = lines
                .map(Result::unwrap)
                .take_while(|l| !l.is_empty())
                .collect();
            assert!(headers
                .iter()
                .any(|s| s.eq_ignore_ascii_case("Accept-Encoding: gzip")));
            tx.send(request.split_whitespace().nth(1).unwrap().to_owned())
                .unwrap();
            let mut gzip = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
            gzip.write_all(body.as_bytes()).unwrap();
            let mut bytes = gzip.finish().unwrap();
            if status == TRUNCATED_GZIP {
                // Deliberately remove the gzip trailer while keeping HTTP framing valid.
                bytes.truncate(bytes.len() - 8);
            }
            let status = if status == TRUNCATED_GZIP {
                200
            } else {
                status
            };
            write!(stream, "HTTP/1.1 {status} Test\r\nContent-Type: application/json\r\nContent-Encoding: gzip\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",bytes.len()).unwrap();
            stream.write_all(&bytes).unwrap();
        }
    });
    panel.frame(vec![Event::Text(query.into())]);
    (panel, rx)
}

fn wait_for(panel: &mut Panel, expected: &str) -> FullOutput {
    let start = Instant::now();
    loop {
        let frame = panel.frame(vec![]);
        if visible(&frame).any(|(s, _)| s == expected) {
            return frame;
        }
        if start.elapsed() > Duration::from_secs(5) {
            panic!(
                "Missing {expected:?}: {:?}",
                visible(&frame).map(|(s, _)| s).collect::<Vec<_>>()
            );
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn lyrics_v2_loads_only_selected_track_and_reuses_preview() {
    let (mut panel, paths) = setup(vec![
        (200, LR),
        (200, r#"{"plainLyrics":"Строка 1\r\nСтрока 2"}"#),
    ]);
    panel.click("Найти");
    let frame = wait_for(&mut panel, "LRCLIB · Найдено песен: 1");
    assert!(!visible(&frame).any(|(s, _)| s == "Импортировать в оригинал"));
    assert_eq!(paths.try_iter().collect::<Vec<_>>(), [SEARCH]);
    panel.click("1");
    wait_for(&mut panel, "Строка 1\nСтрока 2");
    let frame = panel.click("1");
    label(&frame, "Строка 1\nСтрока 2");
    assert_eq!(paths.try_iter().collect::<Vec<_>>(), [GET]);
}

#[test]
fn lyrics_auto_recovers_from_broken_and_empty_search() {
    for first in [(200, "[{"), (200, "[]"), (TRUNCATED_GZIP, LR)] {
        let (mut panel, paths) = setup(vec![first, (200, NET_EMPTY), (200, POSTS), (200, PAGE)]);
        panel.click("Найти");
        wait_for(
            &mut panel,
            "Резервный источник — Akkords.pro · Найдено песен: 1",
        );
        panel.click("1");
        let frame = wait_for(&mut panel, "Текст из Akkords.pro");
        assert!(!visible(&frame).any(|(s, _)| matches!(s, "Альбом" | "Время")));
        label(
            &frame,
            "Куплет 1:\nСтрока & текст\nПродолжение\n\nЕщё строка",
        );
        panel.click("Импортировать в оригинал");
        assert!(panel
            .app
            .cover_texts()
            .0
            .contains("Строка & текст\nПродолжение"));
        assert_eq!(
            paths.try_iter().collect::<Vec<_>>(),
            [SEARCH, NET_SEARCH, POSTS_SEARCH, TEXT]
        );
    }
}

#[test]
#[ignore = "live search, preview and import of a traditional folk song"]
fn lyrics_live_akkords_import() {
    let mut panel = Panel::new(1.);
    panel.app.replace_document(String::new(), None);
    panel.app.editor_tab = EditorTab::Cover;
    panel.click("Найти песню");
    panel.click("Akkords.pro");
    panel.frame(vec![Event::Text("Ой, то не вечер".into())]);
    panel.click("Найти");
    let frame = wait_for(&mut panel, "Akkords.pro · Найдено песен: 1");
    assert!(visible(&frame).any(|(s, _)| s == "Народные песни"));
    panel.click("1");
    wait_for(&mut panel, "Текст из Akkords.pro");
    panel.click("Импортировать в оригинал");
    assert!(panel.app.lyrics.is_none());
    let original = panel.app.cover_texts().0;
    assert!(original.contains("Куплет 4") && original.lines().count() >= 22);
    assert!(!original.contains("Am") && !original.contains("<span"));
    panel.app.undo();
    assert!(panel.app.cover_texts().0.trim().is_empty());
}

#[test]
fn lyrics_auto_falls_back_only_for_matching_artist_and_allows_retry() {
    let wrong = r#"[{"id":7,"title":{"rendered":"Тест?"},"link":"https://akkords.pro/songs/other/test/","_embedded":{"wp:term":[[{"taxonomy":"category","name":"Другой"}]]}}]"#;
    let (mut panel, paths) = setup(vec![
        (200, LR),
        (200, r#"{"plainLyrics":null}"#),
        (200, NET_EMPTY),
        (
            200,
            r#"{"track":{"artist":"Другой","title":"Тест?"},"lines":[{"text":"Чужой текст"}]}"#,
        ),
        (200, wrong),
        (503, "{}"),
        (200, NET),
        (200, NET_BLANK),
        (404, "{}"),
        (200, POSTS),
        (200, PAGE),
    ]);
    panel.click("Найти");
    wait_for(&mut panel, "Тест?");
    panel.click("1");
    let frame = wait_for(&mut panel, "Повторить");
    label(
        &frame,
        "Akkords.pro: Совпадений по названию и исполнителю нет.",
    );
    assert!(!visible(&frame).any(|(s, _)| s == "Импортировать в оригинал"));
    panel.click("Повторить");
    wait_for(
        &mut panel,
        "Текст из Akkords.pro. Проверьте версию перед импортом.",
    );
    assert_eq!(
        paths.try_iter().collect::<Vec<_>>(),
        [
            SEARCH, GET, NET_MATCH, MUX_LOOKUP, MATCH, GET, NET_MATCH, NET_TEXT, MUX_LOOKUP, MATCH,
            TEXT
        ]
    );
}

#[test]
fn lyrics_manual_modes_keep_query_and_never_switch_on_failure() {
    let (mut panel, paths) = setup(vec![
        (403, "{}"),
        (200, POSTS),
        (
            200,
            r#"{"id":42,"content":{"rendered":"<p>Заглушка</p><p class='chords'><span>Am</span></p>"}}"#,
        ),
        (200, LR),
    ]);
    panel.size.x = 490.;
    panel.click("LRCLIB");
    panel.click("Найти");
    wait_for(&mut panel, "LRCLIB: Сервис недоступен (HTTP 403).");
    panel.click("Akkords.pro");
    wait_for(&mut panel, "Akkords.pro · Найдено песен: 1");
    panel.click("1");
    wait_for(&mut panel, "Akkords.pro: Текст песни не найден.");
    panel.click("Авто");
    wait_for(&mut panel, "LRCLIB · Найдено песен: 1");
    assert_eq!(
        paths.try_iter().collect::<Vec<_>>(),
        [SEARCH, POSTS_SEARCH, TEXT, SEARCH]
    );
}

#[test]
fn lyrics_manual_artist_search_and_explicit_return_to_lrclib() {
    let (mut panel, paths) = setup_query(
        "A/B",
        vec![
            (200, "[]"),
            (200, r#"[{"id":123,"name":"A/B"}]"#),
            (200, POSTS),
            (404, "{}"),
            (200, LR),
            (200, r#"{"plainLyrics":"Тестовый текст"}"#),
        ],
    );
    panel.click("Akkords.pro");
    panel.click("Найти");
    wait_for(&mut panel, "Тест?");
    panel.click("1");
    wait_for(&mut panel, "Найти в LRCLIB");
    let initial: Vec<_> = paths.try_iter().collect();
    assert_eq!(initial.len(), 4);
    assert!(initial[1].starts_with("/wp-json/wp/v2/categories?search=a%2Fb&"));
    assert!(initial[2].contains("categories=123&"));
    assert_eq!(initial[3], TEXT);
    panel.click("Найти в LRCLIB");
    wait_for(&mut panel, "LRCLIB · Найдено песен: 1");
    assert_eq!(
        paths.try_recv().unwrap(),
        "/api/v2/search?q=%D0%A2%D0%B5%D1%81%D1%82%3F"
    );
    panel.click("1");
    wait_for(&mut panel, "Тестовый текст");
    panel.click("Импортировать в оригинал");
    assert_eq!(panel.app.cover_texts().0, "Тестовый текст");
    assert_eq!(paths.try_iter().collect::<Vec<_>>(), [GET]);
}

#[test]
fn lyrics_auto_netease_filters_results_and_imports_only_clean_original() {
    let (mut panel, paths) = setup(vec![(503, "{}"), (200, NET), (200, NET_LRC)]);
    panel.size.x = 1300.;
    panel.click("Найти");
    let frame = wait_for(
        &mut panel,
        "Резервный источник — NetEase · Найдено песен: 1",
    );
    label(&frame, "Альбом А");
    label(&frame, "3:40");
    assert_eq!(paths.try_iter().collect::<Vec<_>>(), [SEARCH, NET_SEARCH]);
    panel.click("1");
    let frame = wait_for(&mut panel, "Текст из NetEase");
    label(&frame, "Строка первая\nСтрока вторая");
    label(&frame, "Открыть источник");
    panel.click("Импортировать в оригинал");
    assert_eq!(panel.app.cover_texts().0, "Строка первая\nСтрока вторая");
    panel.app.undo();
    assert!(panel.app.cover_texts().0.trim().is_empty());
    assert_eq!(paths.try_iter().collect::<Vec<_>>(), [NET_TEXT]);
}

#[test]
fn lyrics_auto_matches_other_netease_releases_without_substituting_another_artist() {
    let releases = r#"{"code":200,"result":{"songs":[
      {"id":8,"name":"Тест?","artists":[{"name":"A/B cover"}]},
      {"id":13,"name":"Тест? (Live)","artists":[{"name":"A/B"}]},
      {"id":3371596222,"name":"Тест?","artists":[{"name":"A/B"}]},
      {"id":42,"name":"тест?","artists":[{"name":"a/b"}]}
    ]}}"#;
    let (mut panel, paths) = setup(vec![
        (200, LR),
        (404, "{}"),
        (200, releases),
        (200, NET_BLANK),
        (200, NET_LRC),
    ]);
    panel.click("Найти");
    wait_for(&mut panel, "Тест?");
    panel.click("1");
    let frame = wait_for(
        &mut panel,
        "Текст из NetEase. Проверьте версию перед импортом.",
    );
    label(&frame, "Строка первая\nСтрока вторая");
    assert_eq!(
        paths.try_iter().collect::<Vec<_>>(),
        [
            SEARCH,
            GET,
            NET_MATCH,
            NET_TEXT,
            "/api/song/lyric?id=42&lv=1"
        ]
    );
}

#[test]
fn lyrics_auto_skips_blank_netease_and_previews_lrcmux() {
    let (mut panel, paths) = setup(vec![(200, "[]"), (200, NET), (200, NET_BLANK), (200, MUX)]);
    panel.click("Найти");
    wait_for(&mut panel, "Тест?");
    panel.click("1");
    let frame = wait_for(
        &mut panel,
        "Текст из Lrcmux. Проверьте версию перед импортом.",
    );
    label(&frame, "Первая строка\n\nВторая строка");
    panel.click("Импортировать в оригинал");
    assert_eq!(panel.app.cover_texts().0, "Первая строка\n\nВторая строка");
    assert_eq!(
        paths.try_iter().collect::<Vec<_>>(),
        [SEARCH, NET_SEARCH, NET_TEXT, MUX_LOOKUP]
    );
}

#[test]
fn lyrics_manual_netease_waits_for_explicit_lrcmux_choice() {
    let (mut panel, paths) = setup(vec![
        (200, NET),
        (
            200,
            r#"{"code":200,"lrc":{"lyric":"[00:00.00] 纯音乐，请欣赏"}}"#,
        ),
        (200, MUX),
    ]);
    panel.size.x = 490.;
    panel.click("NetEase");
    panel.click("Найти");
    wait_for(&mut panel, "Тест?");
    panel.click("1");
    wait_for(&mut panel, "NetEase: Текст песни не найден.");
    assert_eq!(paths.try_iter().collect::<Vec<_>>(), [NET_SEARCH, NET_TEXT]);
    panel.click("Lrcmux");
    let frame = wait_for(&mut panel, "Текст из Lrcmux");
    label(&frame, "Первая строка\n\nВторая строка");
    panel.click("1");
    assert_eq!(paths.try_iter().collect::<Vec<_>>(), [MUX_LOOKUP]);
}

#[test]
fn lyrics_manual_lrcmux_requires_artist_and_never_falls_through() {
    let (mut panel, paths) = setup_query("Тест?", vec![]);
    panel.click("Lrcmux");
    panel.click("Найти");
    wait_for(
        &mut panel,
        "Lrcmux нужен запрос вида «Исполнитель — Название».",
    );
    assert!(paths.try_recv().is_err());

    for separator in [" - ", " — ", " – "] {
        let (mut panel, paths) = setup_query(&format!("A/B{separator}Тест?"), vec![(404, "{}")]);
        panel.click("Lrcmux");
        panel.click("Найти");
        wait_for(&mut panel, "Lrcmux: Запись не найдена.");
        assert_eq!(paths.try_iter().collect::<Vec<_>>(), [MUX_LOOKUP]);
    }
}

#[test]
fn lyrics_auto_direct_lrcmux_lookup_and_import() {
    let (mut panel, paths) = setup_query(
        "A/B — Тест?",
        vec![(200, "[]"), (200, r#"{"code":-462}"#), (200, MUX)],
    );
    panel.click("Найти");
    let frame = wait_for(&mut panel, "Текст из Lrcmux");
    label(&frame, "A/B  ·  Запись Б");
    label(&frame, "3:40");
    panel.click("Импортировать в оригинал");
    assert_eq!(panel.app.cover_texts().0, "Первая строка\n\nВторая строка");
    let requests = paths.try_iter().collect::<Vec<_>>();
    assert_eq!(requests.len(), 3);
    assert_eq!(
        requests[0],
        "/api/v2/search?q=A%2FB+%D0%A2%D0%B5%D1%81%D1%82%3F"
    );
    assert_eq!(requests[1], NET_MATCH);
    assert_eq!(requests[2], MUX_LOOKUP);
}

#[test]
fn lyrics_auto_uses_last_source_if_lrcmux_has_no_words() {
    let empty = r#"{"track":{"artist":"A/B","title":"Тест?"},"lines":[{"text":"[00:00.00]"},{"text":"  "}]}"#;
    let (mut panel, paths) = setup(vec![
        (200, LR),
        (200, r#"{"plainLyrics":" "}"#),
        (200, NET_EMPTY),
        (200, empty),
        (200, POSTS),
        (200, PAGE),
    ]);
    panel.click("Найти");
    wait_for(&mut panel, "Тест?");
    panel.click("1");
    wait_for(
        &mut panel,
        "Текст из Akkords.pro. Проверьте версию перед импортом.",
    );
    assert_eq!(
        paths.try_iter().collect::<Vec<_>>(),
        [SEARCH, GET, NET_MATCH, MUX_LOOKUP, MATCH, TEXT]
    );
}

#[test]
fn lyrics_manual_source_survives_reopening_and_auto_clears_it() {
    let mut panel = Panel::new(1.);
    panel.app.editor_tab = EditorTab::Cover;
    panel.click("Найти песню");
    panel.click("Lrcmux");
    panel.click("Закрыть");
    let frame = panel.click("Найти песню");
    label(&frame, "Введите «Исполнитель — Название». Lrcmux сразу загрузит текст. Текст редактора не отправляется.");
    panel.click("Закрыть");
    panel.click("Найти песню");
    panel.click("Авто");
    panel.click("Закрыть");
    let frame = panel.click("Найти песню");
    label(
        &frame,
        "LRCLIB → NetEase → Lrcmux → Akkords.pro. Текст редактора не отправляется.",
    );
}
