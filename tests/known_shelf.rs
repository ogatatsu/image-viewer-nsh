//! A start with the books of the last one, before the folders are read. By
//! itself in a file: it names its data directory in the environment, which is
//! the whole process's.
use nsh_app_image_viewer_nsh::App;
use nsh_app_image_viewer_nsh::data::library::scan;
use nsh_engine::{EngineConfig, Environment, Os, Points, Root, Size};
use nsh_testing::Headless;
use std::time::Duration;

#[test]
fn no_book_known_from_the_last_start_is_left_out() -> Result<(), String> {
    let (data, library) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    for n in 1..=200 {
        std::fs::write(library.path().join(format!("本 {n}.zip")), "junk").unwrap()
    }
    let settings = serde_json::json!({ "folders": [library.path()], "details": false });
    std::fs::write(data.path().join("settings.json"), settings.to_string()).unwrap();
    let mut items = scan(library.path()).unwrap().items;
    items.sort_by_key(|i| i.name.trim_start_matches("本 ").parse::<u32>().unwrap());
    std::fs::create_dir_all(data.path().join("cache")).unwrap();
    std::fs::write(data.path().join("cache/shelf.json"), serde_json::to_vec(&items).unwrap()).unwrap();
    // SAFETY: the only test of this process, before the app has threads.
    unsafe { std::env::set_var("IMAGE_VIEWER_DATA", data.path()) };
    // Which one was left out went by the size of the window.
    for (width, height) in [(700., 600.), (1200., 862.), (1500., 1000.), (1888., 1150.)] {
        let environment = Environment { os: Os::Windows, ..Environment::default() };
        let mut app = Headless::start(EngineConfig {
            environment,
            viewport: Size { width: Points(width), height: Points(height) },
            ..EngineConfig::new(Root::of::<App>())
        })
        .unwrap();
        app.wait_for("label:本 1")?;
        app.wait(Duration::from_millis(300))?;
        let made = |n: usize| app.screen().count(&format!("label:本 {n}")).map(|c| c > 0);
        let made = (1..=200).map(made).collect::<Result<Vec<_>, _>>()?;
        let last = made.iter().rposition(|m| *m).unwrap();
        let left_out: Vec<_> = (0..last).filter(|n| !made[*n]).map(|n| n + 1).collect();
        assert!(last >= 10, "{width}x{height}: {last}");
        assert_eq!(left_out, [0; 0], "{width}x{height}, up to {}", last + 1);
    }
    Ok(())
}
