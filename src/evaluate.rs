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
    let cases: Vec<(String, Option<String>, Vec<String>)> =
        serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("cache");
    let folder = std::env::args_os()
        .nth(3)
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("Rhymes 3"));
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
