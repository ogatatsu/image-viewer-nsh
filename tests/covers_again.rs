//! Covers of a folder registered again. By itself in a file: it names its
//! data directory in the environment, which is the whole process's.
mod common;

use common::*;
use std::os::windows::fs::OpenOptionsExt;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

const SOON: Duration = Duration::from_secs(5);

#[test]
fn a_cover_is_shown_only_once_it_is_made_again() -> Result<(), String> {
    let (data, library) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let book = library.path().join("本 1.zip");
    zip(&book, &[(70, 100)]);
    keep_data_with(data.path(), library.path());
    let made = || {
        let files =
            std::fs::read_dir(data.path().join("cache/thumbs")).into_iter().flatten().flatten();
        files.filter(|f| f.path().extension().is_some_and(|e| e == "jpg")).count()
    };
    let mut app = start();
    // Whether a thumbnail's file was put on the screen.
    let shown = Arc::new(AtomicBool::new(false));
    let seen = shown.clone();
    app.observe(move |_, batch| {
        if format!("{batch:?}").contains(".jpg") {
            seen.store(true, Ordering::Relaxed)
        }
    });
    let is_shown = || shown.load(Ordering::Relaxed);
    app.wait_for("label:本 1")?;
    assert!(until(&mut app, SOON, |_| is_shown())?);

    let name = library.path().file_name().unwrap().to_string_lossy().into_owned();
    app.right_click(&format!("label:{name}"))?;
    app.press("登録を解除")?;
    app.wait_for("漫画のフォルダを登録してください")?;
    assert!(until(&mut app, SOON, |_| made() == 0)?);
    // Nobody else may read the book now: its thumbnail cannot be made.
    let held = std::fs::OpenOptions::new().read(true).share_mode(0).open(&book).unwrap();
    shown.store(false, Ordering::Relaxed);
    app.on_open_dialog(vec![library.path().into()])?;
    app.press("フォルダを登録… >> nth=0")?;
    app.wait_for("label:本 1")?;
    app.wait(Duration::from_millis(500))?;
    assert_eq!(made(), 0);
    assert!(!is_shown(), "a file that is not there");

    drop(held);
    app.press("label:再読み込み")?;
    assert!(until(&mut app, SOON, |_| is_shown())?);
    assert_eq!(made(), 1);
    Ok(())
}
