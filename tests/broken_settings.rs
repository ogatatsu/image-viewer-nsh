//! A start with settings that make no sense. By itself in a file: it names its
//! data directory in the environment, which is the whole process's.
mod common;

use common::*;
use nsh_app_image_viewer_nsh::data::store;
use std::time::Duration;

#[test]
fn broken_settings_are_told_of_and_kept() -> Result<(), String> {
    let dir = tempfile::tempdir().unwrap();
    // As a power cut may leave them.
    std::fs::write(dir.path().join("settings.json"), [0; 40]).unwrap();
    let thumb = dir.path().join("cache/thumbs/1.jpg");
    store::write(&thumb, b"x").unwrap();
    keep_data_in(dir.path());
    let mut app = start();
    app.answer_dialogs_myself();
    asked(&mut app, Duration::from_secs(5))?;
    let asked = app.pending_dialog().expect("it is told").clone();
    assert_eq!(asked.title.as_deref(), Some("保存されていた設定の一部が壊れていました"));
    let about = asked.message.unwrap_or_default();
    assert!(
        about.contains("登録したフォルダと設定") && about.contains("settings.broken"),
        "{about}"
    );
    assert!(!about.contains("お気に入り"), "{about}");
    press(&mut app, "閉じる")?;
    app.wait_for("漫画のフォルダを登録してください")?;
    // The scan is over by the time the shelf is kept; the thumbnails stay.
    let shelf = dir.path().join("cache/shelf.json");
    until(&mut app, Duration::from_secs(5), |_| shelf.exists())?;
    app.wait(Duration::from_millis(200))?;
    assert!(shelf.exists() && thumb.exists());
    assert_eq!(std::fs::read(dir.path().join("settings.broken")).unwrap(), [0; 40]);
    Ok(())
}
