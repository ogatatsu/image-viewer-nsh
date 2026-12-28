//! A start with settings that make no sense. By itself in a file: it names its
//! data directory in the environment, which is the whole process's.
use nsh_app_image_viewer_nsh::App;
use nsh_app_image_viewer_nsh::data::store;
use nsh_engine::{EngineConfig, Environment, Os, Points, Root, Size};
use nsh_testing::{DialogAnswer, Headless};
use std::time::{Duration, Instant};

#[test]
fn broken_settings_are_told_of_and_kept() -> Result<(), String> {
    let dir = tempfile::tempdir().unwrap();
    // As a power cut may leave them.
    std::fs::write(dir.path().join("settings.json"), [0; 40]).unwrap();
    let thumb = dir.path().join("cache/thumbs/1.jpg");
    store::write(&thumb, b"x").unwrap();
    // SAFETY: the only test of this process, before the app has threads.
    unsafe { std::env::set_var("IMAGE_VIEWER_DATA", dir.path()) };
    let environment = Environment { os: Os::Windows, ..Environment::default() };
    let mut app = Headless::start(EngineConfig {
        environment,
        viewport: Size { width: Points(1200.), height: Points(800.) },
        ..EngineConfig::new(Root::of::<App>())
    })
    .unwrap();
    app.answer_dialogs_myself();
    let end = Instant::now() + Duration::from_secs(5);
    while app.pending_dialog().is_none() && Instant::now() < end {
        app.wait(Duration::from_millis(20))?;
    }
    let asked = app.pending_dialog().expect("it is told").clone();
    assert_eq!(asked.title.as_deref(), Some("保存されていた設定の一部が壊れていました"));
    let about = asked.message.unwrap_or_default();
    assert!(about.contains("登録したフォルダと設定") && about.contains("settings.broken"), "{about}");
    assert!(!about.contains("お気に入り"), "{about}");
    app.answer_dialog(DialogAnswer::Press("閉じる".into()))?;
    app.wait_for("漫画のフォルダを登録してください")?;
    // The scan is over by the time the shelf is kept; the thumbnails stay.
    let shelf = dir.path().join("cache/shelf.json");
    let end = Instant::now() + Duration::from_secs(5);
    while !shelf.exists() && Instant::now() < end {
        app.wait(Duration::from_millis(50))?;
    }
    app.wait(Duration::from_millis(200))?;
    assert!(shelf.exists() && thumb.exists());
    assert_eq!(std::fs::read(dir.path().join("settings.broken")).unwrap(), [0; 40]);
    Ok(())
}
