//! Covers that could not be made at first. By itself in a file: it names its
//! data directory in the environment, which is the whole process's.
mod common;

use common::*;
use std::os::windows::fs::OpenOptionsExt;
use std::time::Duration;

#[test]
fn a_cover_that_failed_is_made_once_the_folders_are_read_again() -> Result<(), String> {
    let (data, library) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let book = library.path().join("本 1.zip");
    zip(&book, &[(70, 100)]);
    keep_data_with(data.path(), library.path());
    let made = || {
        let files =
            std::fs::read_dir(data.path().join("cache/thumbs")).into_iter().flatten().flatten();
        files.filter(|f| f.path().extension().is_some_and(|e| e == "jpg")).count()
    };
    // Another program has it, and nobody else may read it.
    let held = std::fs::OpenOptions::new().read(true).share_mode(0).open(&book).unwrap();
    let mut app = start();
    app.wait_for("label:本 1")?;
    app.wait(Duration::from_millis(500))?;
    drop(held);
    app.wait(Duration::from_millis(200))?;
    assert_eq!(made(), 0);
    app.press("label:再読み込み")?;
    until(&mut app, Duration::from_secs(5), |_| made() > 0)?;
    assert_eq!(made(), 1);
    Ok(())
}
