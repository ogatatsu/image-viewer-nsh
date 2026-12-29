//! A start while another program holds the settings. By itself in a file: it
//! names its data directory in the environment, which is the whole process's.
use nsh_app_image_viewer_nsh::App;
use nsh_app_image_viewer_nsh::data::library::Item;
use nsh_app_image_viewer_nsh::data::store::{self, Settings};
use nsh_app_image_viewer_nsh::data::trash::STAND_IN;
use nsh_engine::{EngineConfig, Environment, Os, Points, Root, Size};
use nsh_testing::{DialogAnswer, Headless};
use std::os::windows::fs::OpenOptionsExt;
use std::time::Duration;

#[test]
fn settings_that_could_not_be_read_are_not_written_over() -> Result<(), String> {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("settings.json");
    store::save(&path, &Settings { folders: vec!["D:\\漫画".into()], ..Default::default() });
    let before = std::fs::read(&path).unwrap();
    // What the last run knew of the books, and a thumbnail.
    let cache = dir.path().join("cache");
    let book = Item { path: "D:\\漫画\\本 1.zip".into(), name: "本 1".into(), modified: 1, size: 1, cover: 0 };
    // One that is a folder of pictures: it may be a registered one.
    let own = tempfile::tempdir().unwrap();
    let pictures = own.path().join("写真");
    std::fs::create_dir(&pictures).unwrap();
    std::fs::write(pictures.join("1.jpg"), "x").unwrap();
    let folder = Item { path: pictures.clone(), name: "写真".into(), modified: 1, size: 1, cover: 0 };
    let bin = tempfile::tempdir().unwrap();
    STAND_IN.get_or_init(|| bin.path().to_owned());
    store::save(&cache.join("shelf.json"), &vec![book, folder]);
    let thumb = cache.join("thumbs/1.jpg");
    store::write(&thumb, b"x").unwrap();
    let shelf = std::fs::read(cache.join("shelf.json")).unwrap();
    // SAFETY: the only test of this process, before the app has threads.
    unsafe { std::env::set_var("IMAGE_VIEWER_DATA", dir.path()) };
    let held = std::fs::OpenOptions::new().read(true).share_mode(0).open(&path).unwrap();
    let mut environment = Environment::default();
    environment.os = Os::Windows;
    let mut app = Headless::start(EngineConfig {
        environment,
        viewport: Size { width: Points(1200.), height: Points(800.) },
        ..EngineConfig::new(Root::of::<App>())
    })
    .unwrap();
    app.answer_dialogs_myself();
    let end = std::time::Instant::now() + Duration::from_secs(5);
    while app.pending_dialog().is_none() && std::time::Instant::now() < end {
        app.wait(Duration::from_millis(20))?;
    }
    let asked = app.pending_dialog().and_then(|d| d.title.clone());
    assert_eq!(asked.as_deref(), Some("設定の一部を読み込めませんでした"));
    app.answer_dialog(DialogAnswer::Press("閉じる".into()))?;
    drop(held);
    // A change that saves: what could be read is written, the settings not.
    app.press("更新日")?;
    let favorites = dir.path().join("favorites.json");
    let end = std::time::Instant::now() + Duration::from_secs(5);
    while !favorites.exists() && std::time::Instant::now() < end {
        app.wait(Duration::from_millis(50))?;
    }
    assert!(favorites.exists());
    app.wait(Duration::from_millis(300))?;
    assert_eq!(std::fs::read(&path).unwrap(), before);
    app.wait_for("label:本 1")?;
    assert_eq!(std::fs::read(cache.join("shelf.json")).unwrap(), shelf);
    assert!(thumb.exists());
    // Its pictures can be deleted, but not the folder.
    app.press("label:写真")?;
    app.press_key("delete")?;
    let end = std::time::Instant::now() + Duration::from_secs(5);
    while app.pending_dialog().is_none() && std::time::Instant::now() < end {
        app.wait(Duration::from_millis(20))?;
    }
    app.answer_dialog(DialogAnswer::Press("ごみ箱へ移す".into()))?;
    let end = std::time::Instant::now() + Duration::from_secs(5);
    while pictures.join("1.jpg").exists() && std::time::Instant::now() < end {
        app.wait(Duration::from_millis(20))?;
    }
    assert!(pictures.exists() && !pictures.join("1.jpg").exists());
    Ok(())
}
