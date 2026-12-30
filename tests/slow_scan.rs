//! A folder that takes a while to read. By itself in a file: every scan of the
//! process is made slow, and the data directory is named in its environment.
use nsh_app_image_viewer_nsh::App;
use nsh_app_image_viewer_nsh::data::library::SLOWLY;
use nsh_engine::{EngineConfig, Environment, Os, Points, Root, Size};
use nsh_testing::Headless;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

#[test]
fn the_key_pressed_again_does_not_pile_up_scans() -> Result<(), String> {
    let (_, begun) = SLOWLY.get_or_init(|| (Duration::from_millis(1500), AtomicUsize::new(0)));
    let begun = || begun.load(Ordering::Relaxed);
    let (data, library) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let book = |n: usize| std::fs::write(library.path().join(format!("本 {n}.zip")), "junk").unwrap();
    book(1);
    let settings = serde_json::json!({ "folders": [library.path()] });
    std::fs::write(data.path().join("settings.json"), settings.to_string()).unwrap();
    // SAFETY: the only test of this process, before the app has threads.
    unsafe { std::env::set_var("IMAGE_VIEWER_DATA", data.path()) };
    let environment = Environment { os: Os::Windows, ..Environment::default() };
    let mut app = Headless::start(EngineConfig {
        environment,
        viewport: Size { width: Points(1200.), height: Points(800.) },
        ..EngineConfig::new(Root::of::<App>())
    })
    .unwrap();
    let soon = Duration::from_secs(10);
    app.wait_for_within("label:本 1", soon)?;
    assert_eq!(begun(), 1);

    book(2);
    for _ in 0..4 {
        app.press_key("f5")?;
        app.wait(Duration::from_millis(50))?;
    }
    // All of them came while the first one's scan was under way.
    assert_eq!(app.screen().count("label:フォルダを調べています")?, 1);
    assert_eq!(begun(), 2);
    app.wait_for_within("label:本 2", soon)?;

    // Once it is over the key works again.
    book(3);
    app.press_key("f5")?;
    app.wait_for_within("label:本 3", soon)?;
    assert_eq!(begun(), 3);
    Ok(())
}
