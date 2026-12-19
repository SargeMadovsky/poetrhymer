#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod core;
mod find;
mod formatter;
mod history;
mod lexicon;
mod meter;
mod phonetics;
mod restart;
mod storage;
mod stress;
mod ui;
mod updater;

#[cfg(feature = "smoke")]
mod evaluate;
fn main() -> eframe::Result {
    #[cfg(feature = "smoke")]
    if std::env::args().nth(1).as_deref() == Some("--compare-rhymes") {
        evaluate::compare_reference();
        return Ok(());
    }
    #[cfg(feature = "smoke")]
    if std::env::args().nth(1).as_deref() == Some("--evaluate-meter") {
        evaluate::run();
        return Ok(());
    }
    #[cfg(feature = "smoke")]
    if smoke_test() && std::env::args().any(|a| a == "--smoke-restart") {
        let exe = std::env::current_exe().unwrap();
        let parent = exe.parent().unwrap();
        // Refuse to replace a development or installed executable. A test
        // directory must be prepared explicitly and contain no prior fixture.
        if parent != storage::app_directory()
            || !parent.join(".restart-sandbox").is_file()
            || [
                "original.txt",
                "expected.json",
                "replacement.exe",
                "actual.json",
                "restart-result.txt",
            ]
            .iter()
            .any(|p| parent.join(p).exists())
        {
            eprintln!("Use a fresh test copy with .restart-sandbox beside it");
            std::process::exit(2);
        }
    }
    let incoming = match restart::Incoming::from_arguments() {
        Ok(incoming) => incoming,
        Err(error) => {
            eprintln!("{error}");
            return Ok(());
        }
    };
    if !smoke_test() {
        if let Err(error) = storage::init_profile(incoming.is_some()) {
            rfd::MessageDialog::new()
                .set_title("Poetrhymer")
                .set_description(format!(
                    "Не удалось открыть профиль восстановления: {error}"
                ))
                .set_level(rfd::MessageLevel::Error)
                .show();
            return Ok(());
        }
    }
    let icon = eframe::icon_data::from_png_bytes(include_bytes!("../assets/icon/poetrhymer.png"))
        .expect("Invalid embedded application icon");
    let size = [1320., 860.];
    #[cfg(feature = "smoke")]
    let (size, zoom) = if smoke_test() && std::env::var_os("POETRHYMER_TEST_SCALE").is_some() {
        let zoom = std::env::var("POETRHYMER_TEST_SCALE")
            .unwrap()
            .parse::<f32>()
            .unwrap();
        ([980. * zoom, 760. * zoom], zoom)
    } else {
        (size, 1.)
    };
    let options = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default()
            .with_title("Poetrhymer · редактор стихов")
            .with_icon(icon)
            .with_inner_size(size)
            .with_min_inner_size([980.0, 760.0]),
        persist_window: !smoke_test(),
        persistence_path: Some(if smoke_test() {
            storage::app_directory().join("tmp/smoke-test/window.ron")
        } else {
            storage::data_directory().join("window.ron")
        }),
        ..Default::default()
    };
    eframe::run_native(
        "Poetrhymer",
        options,
        Box::new(move |cc| {
            #[cfg(feature = "smoke")]
            if zoom != 1. {
                cc.egui_ctx.set_zoom_factor(zoom);
            }
            Ok(Box::new(ui::PoetApp::new(&cc.egui_ctx, incoming)))
        }),
    )
}

fn smoke_test() -> bool {
    cfg!(feature = "smoke") && std::env::args().any(|arg| arg == "--smoke-test")
}
