use crate::{lexicon::Lexicon, meter, stress};
use std::{
    fmt::Write,
    path::{Path, PathBuf},
};

pub fn run() {
    let file = PathBuf::from(std::env::args_os().nth(2).expect("corpus path"));
    let data: Vec<(String, String)> =
        serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
    let lex = Lexicon::load_cached(Path::new("Rhymes 3"), None).unwrap();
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
