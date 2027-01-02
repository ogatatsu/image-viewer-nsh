//! What the tests of the whole app share. Each file of tests is a program of
//! its own and uses only some of it.
#![allow(dead_code)]
use nsh_app_image_viewer_nsh::App;
use nsh_app_image_viewer_nsh::data::picture::{Pixels, to_jpeg};
use nsh_engine::{EngineConfig, Environment, Os, Points, Root, Size};
use nsh_testing::{DialogAnswer, Headless};
use std::io::Write;
use std::path::Path;
use std::time::{Duration, Instant};

pub type Test = Result<(), String>;

pub fn start() -> Headless {
    start_on(Os::Windows)
}
pub fn start_on(os: Os) -> Headless {
    start_with(os, (1200., 800.))
}
/// The app in a window of that width and height.
pub fn start_with(os: Os, size: (f32, f32)) -> Headless {
    Headless::start(config(os, size)).unwrap()
}
pub fn config(os: Os, (width, height): (f32, f32)) -> EngineConfig {
    let environment = Environment { os, ..Environment::default() };
    EngineConfig {
        environment,
        viewport: Size { width: Points(width), height: Points(height) },
        ..EngineConfig::new(Root::of::<App>())
    }
}

pub fn jpeg(width: u32, height: u32) -> Vec<u8> {
    to_jpeg(&Pixels { width, height, data: vec![180; (width * height * 4) as usize] }, 80).unwrap()
}
/// A book with pages of those sizes.
pub fn zip(path: &Path, pages: &[(u32, u32)]) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    let mut zip = zip::ZipWriter::new(std::fs::File::create(path).unwrap());
    for (i, (w, h)) in pages.iter().enumerate() {
        zip.start_file(format!("{}.jpg", i + 1), zip::write::SimpleFileOptions::default()).unwrap();
        zip.write_all(&jpeg(*w, *h)).unwrap();
    }
    zip.finish().unwrap();
}

/// Has the app keep its data in `dir`. Only for the one test of a file, before
/// it starts the app: the environment is the whole process's.
pub fn keep_data_in(dir: &Path) {
    // SAFETY: the only test of this process, before the app has threads.
    unsafe { std::env::set_var("IMAGE_VIEWER_DATA", dir) }
}
/// The same, with settings in which `library` is registered.
pub fn keep_data_with(dir: &Path, library: &Path) {
    let settings = serde_json::json!({ "folders": [library] });
    std::fs::write(dir.join("settings.json"), settings.to_string()).unwrap();
    keep_data_in(dir)
}

/// Waits until it is so, but no longer than `patience`: whether it is.
pub fn until(
    app: &mut Headless,
    patience: Duration,
    mut so: impl FnMut(&mut Headless) -> bool,
) -> Result<bool, String> {
    let end = Instant::now() + patience;
    while !so(app) {
        if Instant::now() >= end {
            return Ok(false);
        }
        app.wait(Duration::from_millis(20))?;
    }
    Ok(true)
}
/// Waits for a question: it comes a moment after the step that asks, as the
/// files are looked at first.
pub fn asked(app: &mut Headless, patience: Duration) -> Test {
    assert!(until(app, patience, |app| app.pending_dialog().is_some())?, "nothing is asked");
    Ok(())
}
/// The title of the question that shows.
pub fn question(app: &Headless) -> Option<String> {
    app.pending_dialog().and_then(|d| d.title.clone())
}
/// Presses a button of the question that shows.
pub fn press(app: &mut Headless, button: &str) -> Test {
    app.answer_dialog(DialogAnswer::Press(button.into()))
}
/// Answers the question of that title once it shows.
pub fn answer_within(app: &mut Headless, patience: Duration, title: &str, button: &str) -> Test {
    asked(app, patience)?;
    assert_eq!(question(app).as_deref(), Some(title));
    press(app, button)
}
/// Whether the window closes, in a while.
pub fn closes(app: &mut Headless, patience: Duration) -> Result<bool, String> {
    until(app, patience, |app| app.window_ids().is_ok_and(|w| w.is_empty()))
}
