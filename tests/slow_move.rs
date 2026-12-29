//! Moves to another drive, which take a while. By itself in a file: every
//! move of the process is made a slow copy.
use nsh_app_image_viewer_nsh::App;
use nsh_app_image_viewer_nsh::data::moving::AS_COPY;
use nsh_app_image_viewer_nsh::data::picture::{Pixels, to_jpeg};
use nsh_engine::{EngineConfig, Environment, Os, Points, Root, Size};
use nsh_testing::{DialogAnswer, Headless};
use std::path::Path;
use std::time::{Duration, Instant};

type Test = Result<(), String>;
const SOON: Duration = Duration::from_secs(5);

/// Three books that are folders of pictures, on their way from 甲 to 乙.
fn moving() -> Result<(tempfile::TempDir, Headless), String> {
    AS_COPY.get_or_init(|| Duration::from_millis(150));
    let dir = tempfile::tempdir().unwrap();
    let page = to_jpeg(&Pixels { width: 70, height: 100, data: vec![180; 28_000] }, 80).unwrap();
    for book in ["本 1", "本 2", "本 3"] {
        let book = dir.path().join("甲").join(book);
        std::fs::create_dir_all(&book).unwrap();
        (1..=5).for_each(|n| std::fs::write(book.join(format!("{n}.jpg")), &page).unwrap())
    }
    std::fs::create_dir(dir.path().join("乙")).unwrap();
    let mut environment = Environment::default();
    environment.os = Os::Windows;
    let mut app = Headless::start(EngineConfig {
        environment,
        viewport: Size { width: Points(1200.), height: Points(800.) },
        ..EngineConfig::new(Root::of::<App>())
    })
    .unwrap();
    app.on_open_dialog(["乙", "甲"].map(|f| dir.path().join(f)).into())?;
    app.press("フォルダを登録… >> nth=0")?;
    app.wait_for("label:本 1")?;
    app.wait(Duration::from_millis(300))?;
    app.press_key("ctrl+a")?;
    app.wait_for("3冊を選択中")?;
    app.press_key("m")?;
    app.press("id:dialog >> label:乙")?;
    // The second one is on its way: the first is there.
    app.wait_for("移動しています（2 / 3冊）")?;
    Ok((dir, app))
}
fn listed(dir: &Path) -> Vec<String> {
    let mut names: Vec<_> = std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}
fn asked(app: &mut Headless) -> Test {
    let end = Instant::now() + SOON;
    while app.pending_dialog().is_none() && Instant::now() < end {
        app.wait(Duration::from_millis(20))?;
    }
    assert!(app.pending_dialog().is_some());
    Ok(())
}

#[test]
fn a_move_called_off_leaves_whole_books() -> Test {
    let (dir, mut app) = moving()?;
    // A scan meanwhile does not list the copy being made.
    app.press_key("f5")?;
    app.press("中止")?;
    app.wait_for("中止しました。「本 1」を「乙」へ移動しました")?;
    assert_eq!(listed(&dir.path().join("乙")), ["本 1"]);
    assert_eq!(listed(&dir.path().join("甲")), ["本 2", "本 3"]);
    assert_eq!(listed(&dir.path().join("甲/本 2")).len(), 5);
    app.wait_for("2冊を選択中")?;
    app.press("元に戻す")?;
    app.wait_for("「本 1」を元の場所へ戻しました")?;
    assert_eq!(listed(&dir.path().join("甲")), ["本 1", "本 2", "本 3"]);
    assert_eq!(listed(&dir.path().join("乙")), Vec::<String>::new());
    Ok(())
}
#[test]
fn closing_the_window_asks_before_it_cuts_a_move_short() -> Test {
    let (dir, mut app) = moving()?;
    app.answer_dialogs_myself();
    app.press_window_close("main")?;
    asked(&mut app)?;
    app.answer_dialog(DialogAnswer::Press("移動を続ける".into()))?;
    app.wait(Duration::from_millis(100))?;
    assert_eq!(app.window_ids()?.len(), 1);
    app.press_window_close("main")?;
    asked(&mut app)?;
    app.answer_dialog(DialogAnswer::Press("中止して閉じる".into()))?;
    let end = Instant::now() + SOON;
    while !app.window_ids()?.is_empty() && Instant::now() < end {
        app.wait(Duration::from_millis(50))?;
    }
    assert_eq!(app.window_ids()?.len(), 0);
    // Each book is whole, in one place.
    let (there, here) = (listed(&dir.path().join("乙")), listed(&dir.path().join("甲")));
    assert_eq!(there.len() + here.len(), 3, "{there:?} {here:?}");
    assert!(there.iter().chain(&here).all(|n| !n.ends_with(".viewer-part")));
    Ok(())
}
