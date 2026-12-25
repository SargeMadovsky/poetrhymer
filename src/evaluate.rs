use crate::{lexicon::Lexicon, meter, stress};
use std::{
    fmt::Write,
    path::{Path, PathBuf},
};

pub fn run() {
    let file = PathBuf::from(std::env::args_os().nth(2).expect("corpus path"));
    let data: Vec<(String, String)> =
        serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
    let lex = Lexicon::load_rhymes(Path::new("Rhymes 3")).unwrap();
    let mut results = String::from("model correct classified total\n");
    for model in meter::Meter::ALL {
        let (mut total, mut correct, mut classified) = (0, 0, 0);
        for (_, text) in data.iter().filter(|(label, _)| label == model.name()) {
            let analysis = meter::analyze(text, &stress::analyze(text, &[], Some(&lex)));
            total += 1;
            let detection = analysis.sections[0].detected;
            classified += usize::from(matches!(detection, meter::Detection::Regular(_)));
            correct += usize::from(detection == meter::Detection::Regular(model));
        }
        writeln!(
            &mut results,
            "{} {} {} {}",
            model.name(),
            correct,
            classified,
            total
        )
        .unwrap();
    }
    let mut out = std::fs::File::create_new(file.with_extension("report")).unwrap();
    std::io::Write::write_all(&mut out, results.as_bytes()).unwrap();
}

// Local comparison files contain third-party data. Keep them out of the repo.
pub fn compare_reference() {
    use crate::core::{RhymeMode, SearchFilter};
    let path = std::path::PathBuf::from(std::env::args_os().nth(2).expect("reference path"));
    let cases: Vec<ReferenceCase> = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    let folder = std::env::args_os()
        .nth(3)
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("Rhymes 3"));
    if path
        .as_os_str()
        .as_encoded_bytes()
        .ends_with(b".batch.json")
    {
        return compare_batch(&path, &folder, &cases);
    }
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("cache");
    let load = || Lexicon::load_cached(&folder, Some(&file), false).unwrap();
    let start = std::time::Instant::now();
    let lex = load();
    println!(
        "Import {:?} {} exceptions, {} bytes",
        start.elapsed(),
        lex.pronunciation.len(),
        file.metadata().unwrap().len()
    );
    drop(lex);
    let start = std::time::Instant::now();
    let lex = load();
    assert!(lex.cached);
    println!("Cache {:?}", start.elapsed());
    let mut report = vec![];
    for (anchor, part_of_speech, reference) in cases {
        let filter = SearchFilter {
            part_of_speech,
            syllables: None,
        };
        let start = std::time::Instant::now();
        let results =
            crate::core::cancellable_search(&lex, &anchor, &filter, usize::MAX, &|| false);
        let time = start.elapsed();
        let mut rank = std::collections::HashMap::new();
        for (i, r) in results.iter().enumerate() {
            rank.entry(r.stressed.to_lowercase().replace("ё́", "ё"))
                .or_insert((i + 1, r.score, r.frequency));
        }
        let mut hits = vec![];
        for item in &reference {
            let word = item.replace('́', "");
            hits.push((item, rank.get(item), lex.stresses(&word)));
        }
        println!(
            "{anchor} {:?} {} / {} hits, {} exact, {} total, {:?}",
            filter.part_of_speech,
            hits.iter().filter(|x| x.1.is_some()).count(),
            reference.len(),
            RhymeMode::Exact.count(&results),
            results.len(),
            time
        );
        report.push(serde_json::json!({
            "anchor":anchor, "part":filter.part_of_speech, "rows":results.len(),
            "exact":RhymeMode::Exact.count(&results),
            "best":RhymeMode::Best.count(&results),
            "unique_exact":rank.values().filter(|(_,score,_)|*score==120).count(),
            "unique":rank.len(), "hits":hits
        }));
    }
    std::io::Write::write_all(
        &mut std::fs::File::create_new(path.with_extension("results.json")).unwrap(),
        &serde_json::to_vec_pretty(&report).unwrap(),
    )
    .unwrap();
}

type ReferenceCase = (String, Option<String>, Vec<String>);

#[derive(serde::Serialize)]
struct BatchResult {
    anchor: String,
    rows: usize,
    unique: usize,
    unique_exact: usize,
    unique_best: usize,
    best: usize,
    best_score: u32,
    exact: usize,
    rich: usize,
    medium: usize,
    hits: Vec<u32>,
}

fn batch_case(lex: &Lexicon, (anchor, part, words): &ReferenceCase) -> BatchResult {
    use crate::core::{cancellable_search, RhymeMode, SearchFilter};
    let filter = SearchFilter {
        part_of_speech: part.clone(),
        syllables: None,
    };
    let results = cancellable_search(lex, anchor, &filter, usize::MAX, &|| false);
    let mut scores = std::collections::HashMap::with_capacity(results.len());
    for r in &results {
        // Search is sorted by descending score. Keep the best occurrence
        // when multiple parts of speech have the same spelling and stress.
        scores
            .entry(r.stressed.to_lowercase().replace("ё́", "ё"))
            .or_insert(r.score);
    }
    let best = RhymeMode::Best.count(&results);
    let best_score = results[..best].last().map_or(0, |r| r.score);
    BatchResult {
        anchor: anchor.clone(),
        rows: results.len(),
        unique: scores.len(),
        unique_exact: scores.values().filter(|&&s| s >= 120).count(),
        unique_best: scores.values().filter(|&&s| s >= best_score).count(),
        best,
        best_score,
        exact: RhymeMode::Exact.count(&results),
        rich: RhymeMode::Rich.count(&results),
        medium: RhymeMode::Medium.count(&results),
        hits: words
            .iter()
            .map(|word| scores.get(word).copied().unwrap_or(0))
            .collect(),
    }
}

fn compare_batch(path: &Path, folder: &Path, cases: &[ReferenceCase]) {
    let cache = Path::new("tmp/compare-rhymes/lexicon.cache");
    let lex = Lexicon::load_cached(folder, Some(cache), false).unwrap();
    let workers = std::thread::available_parallelism().map_or(1, |n| n.get().min(5));
    println!(
        "Batch: {} queries, {workers} workers, cache hit: {}",
        cases.len(),
        lex.cached
    );
    let report = std::thread::scope(|scope| {
        let lex = &lex;
        let tasks: Vec<_> = cases
            .chunks(cases.len().div_ceil(workers).max(1))
            .map(|chunk| {
                scope.spawn(move || {
                    chunk
                        .iter()
                        .map(|case| batch_case(lex, case))
                        .collect::<Vec<_>>()
                })
            })
            .collect();
        // Join in input order so parallel runs produce comparable files.
        tasks
            .into_iter()
            .flat_map(|task| task.join().unwrap())
            .collect::<Vec<_>>()
    });
    let mut out = std::io::BufWriter::new(
        std::fs::File::create_new(path.with_extension("results.json")).unwrap(),
    );
    serde_json::to_writer(&mut out, &report).unwrap();
    std::io::Write::flush(&mut out).unwrap();
}

#[cfg(test)]
#[test]
fn batch_preserves_order_duplicates_and_empty_queries() {
    let lex = Lexicon::from_entries(
        ["существительное", "имя собственное"]
            .into_iter()
            .map(|part_of_speech| crate::lexicon::Entry {
                word: "Плётка".into(),
                stress: 0,
                part_of_speech,
            })
            .collect(),
        "fixture".into(),
    );
    let result = batch_case(
        &lex,
        &(
            "щё́тка".into(),
            None,
            vec!["плётка".into(), "нет".into(), "плётка".into()],
        ),
    );
    assert_eq!(result.rows, 2);
    assert_eq!(result.unique, 1);
    assert_eq!(result.unique_best, 1);
    assert!(result.best_score > 0);
    assert_eq!(result.hits, [result.best_score, 0, result.best_score]);
    let empty = batch_case(&lex, &("".into(), None, vec!["плётка".into()]));
    assert_eq!((empty.rows, empty.best, empty.best_score), (0, 0, 0));
    assert_eq!(empty.hits, [0]);
}
