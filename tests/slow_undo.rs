//! A book deleted as it is read and taken back, where a scan takes a while, and
//! a history that cannot be cleared. By itself in a file: every scan of the
//! process is made slow, and the data directory is named in its environment.
mod common;

use common::*;
use nsh_app_image_viewer_nsh::data::library::SLOWLY;
use nsh_app_image_viewer_nsh::data::trash::STAND_IN;
use nsh_app_image_viewer_nsh::data::{clock, history};
use nsh_testing::Headless;
use std::io::Write;
use std::os::windows::fs::OpenOptionsExt;
use std::sync::atomic::AtomicUsize;
use std::time::{Duration, SystemTime};

const SOON: Duration = Duration::from_secs(20);

fn answer(app: &mut Headless, title: &str, button: &str) -> Test {
    answer_within(app, SOON, title, button)
}

#[test]
fn a_book_deleted_as_it_is_read_comes_back_as_it_was() -> Result<(), String> {
    SLOWLY.get_or_init(|| (Duration::from_secs(4), AtomicUsize::new(0)));
    let (data, library, bin) =
        (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    STAND_IN.get_or_init(|| bin.path().to_owned());
    let book = library.path().join("本 1.zip");
    let mut zip = zip::ZipWriter::new(std::fs::File::create(&book).unwrap());
    zip.start_file("1.jpg", zip::write::SimpleFileOptions::default()).unwrap();
    zip.write_all(b"junk").unwrap();
    // A time that nothing else on the screen has.
    let changed = 1_600_000_000;
    let file = zip.finish().unwrap();
    file.set_modified(SystemTime::UNIX_EPOCH + Duration::from_secs(changed)).unwrap();
    drop(file);
    keep_data_with(data.path(), library.path());
    let mut app = start();
    app.answer_dialogs_myself();
    app.wait_for_within("label:本 1", SOON)?;
    app.wait_for_gone("label:フォルダを調べています", SOON)?;
    app.press("label:本 1")?;
    app.press_key("enter")?;
    app.wait_for("1 / 1")?;
    app.press_key("delete")?;
    answer(&mut app, "「本 1」を削除しますか？", "ごみ箱へ移す")?;
    app.wait_for_within("「本 1」をごみ箱へ移しました", SOON)?;
    app.wait_for_gone("label:フォルダを調べています", SOON)?;
    app.press("元に戻す")?;
    app.wait_for_within("「本 1」を元の場所へ戻しました", SOON)?;
    assert!(book.exists());
    app.press("本棚")?;
    // Before a scan has read the file again.
    app.wait_for_within(&clock::local(changed).unwrap(), Duration::from_secs(1))?;
    assert_eq!(app.screen().count("label:フォルダを調べています")?, 1);

    // Another program holds the history: it is told that it stays.
    let path = data.path().join("history.jsonl");
    until(&mut app, SOON, |_| history::read(&path).is_ok_and(|h| h.len() >= 2))?;
    let held = std::fs::OpenOptions::new().read(true).share_mode(1).open(&path).unwrap();
    app.press("label:ファイル操作の履歴…")?;
    app.press("履歴を消す…")?;
    answer(&mut app, "ファイル操作の履歴をすべて消しますか？", "履歴を消す")?;
    answer(&mut app, "履歴を消せませんでした", "閉じる")?;
    assert_eq!(history::read(&path).unwrap().len(), 2);
    drop(held);
    app.press("履歴を消す…")?;
    answer(&mut app, "ファイル操作の履歴をすべて消しますか？", "履歴を消す")?;
    app.wait_for("履歴はまだありません")
}
