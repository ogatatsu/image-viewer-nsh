//! Covers that could not be made at first. By itself in a file: it names its
//! data directory in the environment, which is the whole process's.
use nsh_app_image_viewer_nsh::App;
use nsh_app_image_viewer_nsh::data::picture::{Pixels, to_jpeg};
use nsh_engine::{EngineConfig, Environment, Os, Points, Root, Size};
use nsh_testing::Headless;
use std::io::Write;
use std::os::windows::fs::OpenOptionsExt;
use std::time::{Duration, Instant};

#[test]
fn a_cover_that_failed_is_made_once_the_folders_are_read_again() -> Result<(), String> {
    let (data, library) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let book = library.path().join("本 1.zip");
    let page = to_jpeg(&Pixels { width: 70, height: 100, data: vec![255; 28_000] }, 80).unwrap();
    let mut zip = zip::ZipWriter::new(std::fs::File::create(&book).unwrap());
    zip.start_file("1.jpg", zip::write::SimpleFileOptions::default()).unwrap();
    zip.write_all(&page).unwrap();
    zip.finish().unwrap();
    let settings = serde_json::json!({ "folders": [library.path()] });
    std::fs::write(data.path().join("settings.json"), settings.to_string()).unwrap();
    // SAFETY: the only test of this process, before the app has threads.
    unsafe { std::env::set_var("IMAGE_VIEWER_DATA", data.path()) };
    let made = || {
        let files = std::fs::read_dir(data.path().join("cache/thumbs")).into_iter().flatten().flatten();
        files.filter(|f| f.path().extension().is_some_and(|e| e == "jpg")).count()
    };
    // Another program has it, and nobody else may read it.
    let held = std::fs::OpenOptions::new().read(true).share_mode(0).open(&book).unwrap();
    let environment = Environment { os: Os::Windows, ..Environment::default() };
    let mut app = Headless::start(EngineConfig {
        environment,
        viewport: Size { width: Points(1200.), height: Points(800.) },
        ..EngineConfig::new(Root::of::<App>())
    })
    .unwrap();
    app.wait_for("label:本 1")?;
    app.wait(Duration::from_millis(500))?;
    drop(held);
    app.wait(Duration::from_millis(200))?;
    assert_eq!(made(), 0);
    app.press("label:再読み込み")?;
    let end = Instant::now() + Duration::from_secs(5);
    while made() == 0 && Instant::now() < end {
        app.wait(Duration::from_millis(20))?;
    }
    assert_eq!(made(), 1);
    Ok(())
}
