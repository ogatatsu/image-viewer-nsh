//! Changes that cannot be written. By itself in a file: it names its data
//! directory in the environment, which is the whole process's.
mod common;

use common::{closes, keep_data_in, press, question, start};
use nsh_app_image_viewer_nsh::data::store::{self, Settings, Sort};
use nsh_app_image_viewer_nsh::data::trash::STAND_IN;
use nsh_testing::Headless;
use std::os::windows::fs::OpenOptionsExt;
use std::time::Duration;

const TOLD: &str = "変更や履歴を保存できませんでした。空き容量が足りないか、ほかのアプリがファイルを使っている可能性があります。";

fn until(app: &mut Headless, done: impl Fn(&mut Headless) -> bool) -> common::Test {
    assert!(common::until(app, Duration::from_secs(8), done)?);
    Ok(())
}

#[test]
fn what_could_not_be_saved_is_told_and_saved_later() -> Result<(), String> {
    let dir = tempfile::tempdir().unwrap();
    let books = tempfile::tempdir().unwrap();
    std::fs::write(books.path().join("本 1.zip"), "junk").unwrap();
    let path = dir.path().join("settings.json");
    store::save(&path, &Settings { folders: vec![books.path().into()], ..Default::default() });
    keep_data_in(dir.path());
    let mut app = start();
    app.wait_for("label:本 1")?;
    app.answer_dialogs_myself();
    let sort = || store::load::<Settings>(&path).unwrap().sort;
    // It can be read, but not replaced.
    let held = std::fs::OpenOptions::new().read(true).share_mode(1).open(&path).unwrap();
    app.press("更新日")?;
    until(&mut app, |app| app.wait_for(TOLD).is_ok())?;
    assert_eq!(sort(), Sort::Name);
    // The window does not close over it without a question.
    app.press_window_close("main")?;
    until(&mut app, |app| app.pending_dialog().is_some())?;
    assert_eq!(question(&app).as_deref(), Some("保存せずに閉じますか？"));
    press(&mut app, "開いたままにする")?;
    app.wait(Duration::from_millis(200))?;
    assert_eq!(app.window_ids()?.len(), 1);
    drop(held);
    app.press("もう一度保存")?;
    until(&mut app, |_| sort() == Sort::Updated)?;
    app.wait(Duration::from_millis(300))?;
    app.wait_for_gone(TOLD, Duration::from_secs(5))?;
    // Closed right after a change, before it was found that it cannot be saved.
    let held = std::fs::OpenOptions::new().read(true).share_mode(1).open(&path).unwrap();
    app.press("名前")?;
    app.press_window_close("main")?;
    until(&mut app, |app| {
        app.pending_dialog().is_some() || app.window_ids().is_ok_and(|w| w.is_empty())
    })?;
    assert_eq!(question(&app).as_deref(), Some("保存せずに閉じますか？"));
    press(&mut app, "開いたままにする")?;
    app.wait(Duration::from_millis(200))?;
    assert_eq!(app.window_ids()?.len(), 1);
    drop(held);
    app.press("もう一度保存")?;
    until(&mut app, |_| sort() == Sort::Name)?;
    app.wait_for_gone(TOLD, Duration::from_secs(5))?;
    // Closed as the history is tried again, which has not failed yet.
    let bin = tempfile::tempdir().unwrap();
    STAND_IN.get_or_init(|| bin.path().to_owned());
    let history = dir.path().join("history.jsonl");
    std::fs::write(&history, "").unwrap();
    let held = std::fs::OpenOptions::new().read(true).share_mode(1).open(&history).unwrap();
    app.press("label:本 1 >> nth=0")?;
    app.press_key("delete")?;
    until(&mut app, |app| app.pending_dialog().is_some())?;
    press(&mut app, "ごみ箱へ移す")?;
    until(&mut app, |app| app.wait_for(TOLD).is_ok())?;
    app.press("もう一度保存")?;
    // A save begins half a second after it is asked for.
    app.wait(Duration::from_millis(600))?;
    app.press_window_close("main")?;
    until(&mut app, |app| {
        app.pending_dialog().is_some() || app.window_ids().is_ok_and(|w| w.is_empty())
    })?;
    assert_eq!(question(&app).as_deref(), Some("保存せずに閉じますか？"));
    press(&mut app, "開いたままにする")?;
    app.wait(Duration::from_millis(200))?;
    drop(held);
    // And one that can be is, with nothing to ask about.
    app.press_window_close("main")?;
    assert!(closes(&mut app, Duration::from_secs(8))?);
    assert_eq!(nsh_app_image_viewer_nsh::data::history::read(&history).unwrap().len(), 1);
    Ok(())
}
