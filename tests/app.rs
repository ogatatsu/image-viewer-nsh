//! The whole app without a screen: shelf, reader and tabs.
use nsh_app_image_viewer_nsh::App;
use nsh_app_image_viewer_nsh::data::picture::{Pixels, to_jpeg};
use nsh_engine::{EngineConfig, Environment, Os, Point, Points, Root, Size};
use nsh_testing::{DialogAnswer, Headless, MemoryStorage};
use std::io::Write;
use std::path::Path;
use std::time::Duration;

type Test = Result<(), String>;

fn jpeg(width: u32, height: u32) -> Vec<u8> {
    to_jpeg(&Pixels { width, height, data: vec![180; (width * height * 4) as usize] }, 80).unwrap()
}
fn zip(path: &Path, pages: &[(u32, u32)]) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    let mut zip = zip::ZipWriter::new(std::fs::File::create(path).unwrap());
    for (i, (w, h)) in pages.iter().enumerate() {
        zip.start_file(format!("{}.jpg", i + 1), zip::write::SimpleFileOptions::default()).unwrap();
        zip.write_all(&jpeg(*w, *h)).unwrap();
    }
    zip.finish().unwrap();
}
fn library() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    zip(&dir.path().join("本 10.zip"), &[(70, 100); 4]);
    zip(&dir.path().join("sub/本 2.cbz"), &[(70, 100); 9]);
    std::fs::write(dir.path().join("壊れた本.zip"), "junk").unwrap();
    dir
}
fn start() -> Headless {
    start_on(Os::Windows)
}
fn start_on(os: Os) -> Headless {
    let environment = Environment { os, ..Environment::default() };
    Headless::start(EngineConfig {
        environment,
        viewport: Size { width: Points(1200.), height: Points(800.) },
        ..EngineConfig::new(Root::of::<App>())
    })
    .unwrap()
}
/// The app with the library registered.
fn shelf(library: &tempfile::TempDir) -> Result<Headless, String> {
    shelf_of(library.path(), "label:本 10")
}
fn shelf_of(library: &Path, first: &str) -> Result<Headless, String> {
    shelf_in(start(), library, first)
}
fn shelf_in(mut app: Headless, library: &Path, first: &str) -> Result<Headless, String> {
    app.wait_for("漫画のフォルダを登録してください")?;
    app.on_open_dialog(vec![library.into()])?;
    app.press("フォルダを登録… >> nth=0")?;
    app.wait_for(first)?;
    Ok(app)
}

/// A click takes the focus there, and Enter opens.
fn open(app: &mut Headless, book: &str) -> Test {
    app.press(book)?;
    app.press_key("enter")
}

#[test]
fn a_folder_registers_and_its_books_open_in_tabs() -> Test {
    let library = library();
    let mut app = shelf(&library)?;
    app.wait_for("label:本 2")?;
    open(&mut app, "label:本 2")?;
    // The cover alone, then pairs.
    app.wait_for("1 / 9")?;
    app.press_key("left")?;
    app.wait_for("2-3 / 9")?;
    app.press_key("space")?;
    app.wait_for("4-5 / 9")?;
    app.press_key("right")?;
    app.wait_for("2-3 / 9")?;
    app.press_key("end")?;
    app.wait_for("8-9 / 9")?;
    app.press_key("home")?;
    app.wait_for("1 / 9")?;
    // Another beside it, and back.
    app.press("本棚")?;
    open(&mut app, "label:本 10")?;
    app.wait_for("1 / 4")?;
    app.press_key("ctrl+shift+tab")?;
    app.wait_for("1 / 9")?;
    app.press_key("ctrl+w")?;
    app.wait_for("1 / 4")?;
    app.press_key("ctrl+w")?;
    app.wait_for("label:本 2")
}
#[test]
fn the_shelf_marks_the_books_that_are_open() -> Test {
    let library = library();
    let mut app = shelf(&library)?;
    let gone = Duration::from_secs(5);
    app.wait_for("label:本 2")?;
    app.wait_for_gone("開いています", gone)?;
    open(&mut app, "label:本 2")?;
    app.wait_for("1 / 9")?;
    app.press("本棚")?;
    // On that one alone.
    app.wait_for("label:本 2 >> 開いています")?;
    app.wait_for_gone("label:本 10 >> 開いています", gone)?;
    // Until its tab is closed.
    app.press_key("ctrl+tab")?;
    app.wait_for("1 / 9")?;
    app.press_key("ctrl+w")?;
    app.wait_for("label:本 2")?;
    app.wait_for_gone("開いています", gone)
}
#[test]
fn the_reader_changes_how_pages_are_laid_out() -> Test {
    let library = library();
    let mut app = shelf(&library)?;
    open(&mut app, "label:本 2")?;
    app.wait_for("1 / 9")?;
    app.press_key("left")?;
    app.wait_for("2-3 / 9")?;
    app.press("単ページ")?;
    app.wait_for("2 / 9")?;
    app.press("見開き")?;
    app.wait_for("2-3 / 9")?;
    app.press("label:表紙を1ページで表示")?;
    app.wait_for("1-2 / 9")?;
    app.press("左開き")?;
    app.press_key("right")?;
    app.wait_for("3-4 / 9")
}
#[test]
fn a_book_opens_at_its_start_again() -> Test {
    let library = library();
    let mut app = shelf(&library)?;
    open(&mut app, "label:本 2")?;
    app.wait_for("1 / 9")?;
    app.press_key("left")?;
    app.wait_for("2-3 / 9")?;
    // Still there from another tab, but not once closed.
    app.press("本棚")?;
    app.press_key("ctrl+tab")?;
    app.wait_for("2-3 / 9")?;
    app.press_key("ctrl+w")?;
    app.wait_for("label:本 2")?;
    app.wait_for_gone("2-3 / 9", Duration::from_secs(5))?;
    open(&mut app, "label:本 2")?;
    app.wait_for("1 / 9")
}
#[test]
fn shelves_open_in_tabs_of_their_own() -> Test {
    let library = library();
    let mut app = shelf(&library)?;
    let gone = Duration::from_secs(5);
    // The first shelf: a search, and a book chosen.
    app.type_text("label:タイトルで検索", "10")?;
    app.wait_for_gone("label:本 2", gone)?;
    app.press("選択")?;
    app.press("label:本 10")?;
    app.wait_for("1冊を選択中")?;
    // Another starts with everything and nothing chosen.
    app.press_key("ctrl+t")?;
    app.wait_for("label:本 2")?;
    app.wait_for_gone("1冊を選択中", gone)?;
    app.press("お気に入り")?;
    app.wait_for("お気に入りはまだありません")?;
    // A book closed comes back to the shelf it was opened from.
    app.press("すべて")?;
    open(&mut app, "label:本 2")?;
    app.wait_for("1 / 9")?;
    app.press_key("ctrl+w")?;
    app.wait_for("label:本 2")?;
    // The first is as it was left.
    app.press_key("ctrl+shift+tab")?;
    app.wait_for("1冊を選択中")?;
    app.wait_for_gone("label:本 2", gone)?;
    // Closing it leaves the other, which stays.
    app.press_key("ctrl+w")?;
    app.wait_for("label:本 2")?;
    app.wait_for_gone("label:タブを閉じる", gone)?;
    app.press_key("ctrl+w")?;
    app.wait_for("label:本 2")?;
    app.press("label:新しい本棚タブ")?;
    app.wait_for("label:タブを閉じる >> nth=1")
}
#[test]
fn closed_tabs_come_back_as_they_were() -> Test {
    let library = library();
    let mut app = shelf(&library)?;
    let gone = Duration::from_secs(5);
    // With none closed the key does nothing.
    app.press_key("ctrl+shift+t")?;
    open(&mut app, "label:本 2")?;
    app.wait_for("1 / 9")?;
    app.press_key("left")?;
    app.wait_for("2-3 / 9")?;
    app.press("本棚")?;
    open(&mut app, "label:本 10")?;
    app.wait_for("1 / 4")?;
    // The first book, and then the other: the latest comes first.
    app.press_key("ctrl+shift+tab")?;
    app.wait_for("2-3 / 9")?;
    app.press_key("ctrl+w")?;
    app.wait_for("1 / 4")?;
    app.press_key("ctrl+w")?;
    app.wait_for_gone("1 / 4", gone)?;
    app.press_key("ctrl+shift+t")?;
    app.wait_for("1 / 4")?;
    app.press_key("ctrl+shift+t")?;
    app.wait_for("2-3 / 9")?;
    // It is before the other again.
    app.press_key("ctrl+tab")?;
    app.wait_for("1 / 4")?;
    // Closed and opened from the shelf, it comes back all the same, where it was.
    app.press_key("end")?;
    app.wait_for("4 / 4")?;
    app.press_key("ctrl+w")?;
    app.wait_for("2-3 / 9")?;
    app.press("本棚")?;
    open(&mut app, "label:本 10")?;
    app.wait_for("1 / 4")?;
    app.press_key("ctrl+shift+t")?;
    app.wait_for("4 / 4")?;
    app.wait_for("label:タブを閉じる >> nth=2")?;
    Ok(())
}
#[test]
fn a_book_opens_in_a_second_tab_and_the_shelf_goes_to_the_last_shown() -> Test {
    let library = library();
    let mut app = shelf(&library)?;
    open(&mut app, "label:本 2")?;
    app.wait_for("1 / 9")?;
    app.press_key("left")?;
    app.wait_for("2-3 / 9")?;
    app.press("本棚")?;
    // Behind: the shelf stays, and the first is still the one shown last.
    app.right_click("label:本 2 >> nth=0")?;
    app.press("別のタブで開いておく")?;
    app.wait_for("label:タブを閉じる >> nth=1")?;
    app.wait_for("label:本 10")?;
    open(&mut app, "label:本 2 >> nth=0")?;
    app.wait_for("2-3 / 9")?;
    // The other starts at the start, and is its own.
    app.press_key("ctrl+tab")?;
    app.wait_for("1 / 9")?;
    app.press_key("end")?;
    app.wait_for("8-9 / 9")?;
    app.press("本棚")?;
    open(&mut app, "label:本 2 >> nth=0")?;
    app.wait_for("8-9 / 9")?;
    app.press_key("ctrl+shift+tab")?;
    app.wait_for("2-3 / 9")?;
    app.wait_for("label:タブを閉じる >> nth=1")?;
    assert!(!app.screen().matches("label:タブを閉じる >> nth=2")?);
    // Each comes back at its own page.
    app.press_key("ctrl+w")?;
    app.wait_for("8-9 / 9")?;
    app.press_key("ctrl+w")?;
    app.wait_for_gone("label:タブを閉じる", Duration::from_secs(5))?;
    app.press_key("ctrl+shift+t")?;
    app.wait_for("8-9 / 9")?;
    app.press_key("ctrl+shift+t")?;
    app.wait_for("2-3 / 9")
}
#[test]
fn a_tab_is_duplicated_at_its_page_beside_it() -> Test {
    let library = library();
    let mut app = shelf(&library)?;
    open(&mut app, "label:本 2")?;
    app.wait_for("1 / 9")?;
    app.press("本棚")?;
    open(&mut app, "label:本 10")?;
    app.wait_for("1 / 4")?;
    app.press_key("ctrl+shift+tab")?;
    app.wait_for("1 / 9")?;
    app.press_key("left")?;
    app.wait_for("2-3 / 9")?;
    // The folder is all there is to say of a book with one tab.
    let place = library.path().join("sub").display().to_string();
    app.hover("id:tabs >> label:本 2")?;
    app.wait_for(&format!("本 2\n{place}"))?;
    app.press_key("ctrl+shift+d")?;
    app.wait_for("label:タブを閉じる >> nth=2")?;
    app.wait_for("2-3 / 9")?;
    app.press_key("left")?;
    app.wait_for("4-5 / 9")?;
    // The tip tells the two apart.
    app.hover("id:tabs >> label:本 10")?;
    app.hover("id:tabs >> label:本 2 >> nth=0")?;
    app.wait_for(&format!("本 2\n{place}\n2-3 / 9"))?;
    // It is before the other book.
    app.press_key("ctrl+tab")?;
    app.wait_for("1 / 4")?;
    app.press_key("ctrl+shift+tab")?;
    app.wait_for("4-5 / 9")?;
    // From the menu of a tab that is behind.
    app.right_click("id:tabs >> label:本 10")?;
    app.press("タブを複製")?;
    app.wait_for("1 / 4")?;
    app.wait_for("label:タブを閉じる >> nth=3")?;
    Ok(())
}
#[test]
fn a_tab_keeps_how_it_is_read_when_it_is_duplicated() -> Test {
    let library = library();
    let mut app = shelf(&library)?;
    open(&mut app, "label:本 2")?;
    app.wait_for("1 / 9")?;
    app.press_key("ctrl+shift+d")?;
    app.wait_for("label:タブを閉じる >> nth=1")?;
    app.wait_for("1 / 9")?;
    app.press_key("c")?;
    app.wait_for("1-2 / 9")?;
    // The first has the cover alone still, and so has its copy.
    app.right_click("id:tabs >> label:本 2 >> nth=0")?;
    app.press("タブを複製")?;
    app.wait_for("label:タブを閉じる >> nth=2")?;
    app.wait_for("1 / 9")?;
    app.press_key("ctrl+tab")?;
    app.wait_for("1-2 / 9")
}
#[test]
fn all_tabs_of_a_deleted_book_come_back() -> Test {
    bin();
    let library = tempfile::tempdir().unwrap();
    for (name, pages) in [("二枚甲", 3), ("二枚乙", 5)] {
        zip(&library.path().join(format!("{name}.zip")), &vec![(70, 100); pages]);
    }
    let mut app = shelf_of(library.path(), "label:二枚乙")?;
    app.answer_dialogs_myself();
    open(&mut app, "label:二枚乙")?;
    app.wait_for("1 / 5")?;
    app.press_key("ctrl+shift+d")?;
    app.wait_for("label:タブを閉じる >> nth=1")?;
    app.wait_for("1 / 5")?;
    app.press_key("end")?;
    app.wait_for("4-5 / 5")?;
    app.press_key("delete")?;
    answer(&mut app, "「二枚乙」を削除しますか？", "ごみ箱へ移す")?;
    app.wait_for("「二枚乙」をごみ箱へ移しました")?;
    app.wait_for_gone("label:タブを閉じる", SOON)?;
    app.press("元に戻す")?;
    app.wait_for("「二枚乙」を元の場所へ戻しました")?;
    app.wait_for("label:タブを閉じる >> nth=1")?;
    app.wait_for("4-5 / 5")?;
    app.press_key("ctrl+shift+tab")?;
    app.wait_for("1 / 5")
}
#[test]
fn all_tabs_of_a_book_move_with_it() -> Test {
    let (dir, mut app) = two_folders(|_| {})?;
    open(&mut app, "label:3二")?;
    app.wait_for("1 / 3")?;
    app.press_key("ctrl+shift+d")?;
    app.wait_for("label:タブを閉じる >> nth=1")?;
    app.wait_for("1 / 3")?;
    app.press_key("left")?;
    app.wait_for("2-3 / 3")?;
    app.press("本棚")?;
    app.press("label:3二 >> nth=0")?;
    app.press_key("m")?;
    app.wait_for("「3二」の移動先")?;
    app.wait(Duration::from_millis(100))?;
    app.press_key("enter")?;
    app.wait_for("「3二」を「乙」へ移動しました")?;
    assert!(dir.path().join("乙/3二.zip").exists());
    app.press_key("ctrl+tab")?;
    app.wait_for("1 / 3")?;
    app.press_key("ctrl+tab")?;
    app.wait_for("2-3 / 3")?;
    // Read from where it is now.
    app.press_key("home")?;
    app.wait_for("1 / 3")
}
#[test]
fn a_closed_shelf_comes_back_with_its_search() -> Test {
    let library = library();
    let mut app = shelf(&library)?;
    let gone = Duration::from_secs(5);
    app.press_key("ctrl+t")?;
    app.wait_for("label:タブを閉じる >> nth=1")?;
    app.type_text("label:タイトルで検索", "10")?;
    app.wait_for_gone("label:本 2", gone)?;
    // The other is told apart by what it searches for.
    app.wait_for("label:10 - 本棚")?;
    app.press_key("ctrl+w")?;
    app.wait_for("label:本 2")?;
    // From the menu of the one shelf left.
    app.right_click("label:本棚")?;
    app.press("閉じたタブを開き直す")?;
    app.wait_for("label:タブを閉じる >> nth=1")?;
    app.wait_for_gone("label:本 2", gone)?;
    app.wait_for("label:本 10")?;
    // It works as before.
    app.press("label:入力を消す")?;
    app.wait_for("label:本 2")
}
#[test]
fn the_tab_of_a_deleted_book_does_not_come_back() -> Test {
    bin();
    let library = tempfile::tempdir().unwrap();
    for (name, pages) in [("子", 2), ("丑", 3)] {
        zip(&library.path().join(format!("{pages}{name}.zip")), &vec![(70, 100); pages]);
    }
    let mut app = shelf_of(library.path(), "label:2子")?;
    app.answer_dialogs_myself();
    // One closed before it is deleted, and one open meanwhile.
    open(&mut app, "label:2子")?;
    app.wait_for("1 / 2")?;
    app.press_key("ctrl+w")?;
    app.wait_for("label:3丑")?;
    app.right_click("label:2子")?;
    app.press("削除…")?;
    answer(&mut app, "「2子」を削除しますか？", "ごみ箱へ移す")?;
    app.wait_for_gone("label:2子", Duration::from_secs(5))?;
    open(&mut app, "label:3丑")?;
    app.wait_for("1 / 3")?;
    app.press_key("delete")?;
    answer(&mut app, "「3丑」を削除しますか？", "ごみ箱へ移す")?;
    app.wait_for_gone("1 / 3", Duration::from_secs(5))?;
    app.press_key("ctrl+shift+t")?;
    app.wait(Duration::from_millis(300))?;
    assert!(!app.screen().matches("label:タブを閉じる")?);
    Ok(())
}
#[test]
fn the_shelf_filters_and_says_when_nothing_matches() -> Test {
    let library = library();
    let mut app = shelf(&library)?;
    app.type_text("label:タイトルで検索", "10")?;
    app.wait_for_gone("label:本 2", Duration::from_secs(5))?;
    app.wait_for("label:本 10")?;
    app.type_text("label:タイトルで検索", "ない本")?;
    app.wait_for("見つかりません")?;
    app.press("検索を消す")?;
    app.wait_for("label:本 2")
}
/// These titles once made the sort panic, which left the shelf empty.
#[test]
fn titles_with_digits_of_both_widths_are_all_listed() -> Test {
    let library = tempfile::tempdir().unwrap();
    for name in [
        "15年目の本16", "17年目の本15", "21年目の本19", "23年目の本14", "26年目の本11", "30年目の本12",
        "30年目の本18", "6年目の本10", "6年目の本13", "8年目の本17", "猫の本20", "１年目の本0",
        "１年目の本4", "１０年目の本3", "１０年目の本9", "２年目の本2", "２年目の本6", "２年目の本8",
        "３年目の本1", "３年目の本7", "５年目の本5",
    ] {
        zip(&library.path().join(format!("{name}.zip")), &[(7, 10)]);
    }
    let mut app = shelf_of(library.path(), "label:１年目の本0")?;
    app.press_key("end")?;
    app.wait_for("label:猫の本20")
}
#[test]
fn a_seven_zip_pairs_its_pages_by_their_shape() -> Test {
    let (pages, library) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    for (i, w) in [70, 70, 70, 140, 70, 70].into_iter().enumerate() {
        std::fs::write(pages.path().join(format!("{}.jpg", i + 1)), jpeg(w, 100)).unwrap();
    }
    let mut out = sevenz_rust2::ArchiveWriter::create(library.path().join("七.7z")).unwrap();
    out.push_source_path(pages.path(), |_| true).unwrap();
    out.finish().unwrap();
    let mut app = shelf_of(library.path(), "label:七")?;
    open(&mut app, "label:七")?;
    app.wait_for("1 / 6")?;
    app.press_key("left")?;
    app.wait_for("2-3 / 6")?;
    app.press_key("left")?;
    app.wait_for("4 / 6")?;
    app.press_key("left")?;
    app.wait_for("5-6 / 6")
}
#[test]
fn a_broken_book_says_so_and_closes() -> Test {
    let library = library();
    let mut app = shelf(&library)?;
    open(&mut app, "label:壊れた本")?;
    app.wait_for("この本を開けません")?;
    // In words of its own, not the library's.
    app.wait_for("ファイルが壊れているか、移動された可能性があります。")?;
    app.press("text:標準のアプリで開く")?;
    app.press("text:エクスプローラーで表示")?;
    app.wait(Duration::from_millis(200))?;
    use nsh_core::file_dialog::FileRequest::{OpenPath, RevealPath};
    let book = library.path().join("壊れた本.zip");
    for asked in [OpenPath(book.clone()), RevealPath(book)] {
        assert!(app.screen().file_requests().contains(&asked), "{asked:?}");
    }
    app.press("text:タブを閉じる")?;
    app.wait_for("label:本 2")
}
#[test]
fn a_folder_leaves_the_shelf_from_its_menu() -> Test {
    let library = library();
    let mut app = shelf(&library)?;
    let name = library.path().file_name().unwrap().to_string_lossy().into_owned();
    app.right_click(&format!("label:{name}"))?;
    app.press("登録を解除")?;
    app.wait_for("漫画のフォルダを登録してください")
}

#[test]
fn shift_and_ctrl_choose_with_the_keys() -> Test {
    let library = tempfile::tempdir().unwrap();
    for i in 1..=6 {
        zip(&library.path().join(format!("第{i}巻.zip")), &[(70, 100); 2]);
    }
    let mut app = shelf_of(library.path(), "label:第1巻")?;
    app.press("label:第2巻")?;
    app.press_key("shift+right")?;
    app.wait_for("2冊を選択中")?;
    app.press_key("shift+right")?;
    app.wait_for("3冊を選択中")?;
    // Back over the start, the range turns round: 1 and 2.
    for _ in 0..3 {
        app.press_key("shift+left")?;
    }
    app.wait_for("2冊を選択中")?;
    // One further off beside them, and a range from there.
    app.press_key("ctrl+right")?;
    app.press_key("ctrl+right")?;
    app.press_key("ctrl+right")?;
    app.wait_for("2冊を選択中")?;
    app.press_key("ctrl+space")?;
    app.wait_for("3冊を選択中")?;
    app.press_key("ctrl+shift+end")?;
    app.wait_for("5冊を選択中")?;
    app.press_key("ctrl+space")?;
    app.wait_for("4冊を選択中")?;
    // Without Ctrl a range takes the others' place.
    app.press_key("shift+left")?;
    app.wait_for("2冊を選択中")?;
    app.press_key("escape")?;
    app.wait_for("text:選択")
}
#[test]
fn the_details_follow_the_focus_and_can_be_put_away() -> Test {
    let library = library();
    let mut app = shelf(&library)?;
    app.press("label:本 10")?;
    app.wait_for("4ページ")?;
    app.wait_for("ZIPアーカイブ")?;
    app.press("label:本 2")?;
    app.wait_for("9ページ")?;
    app.press("label:壊れた本")?;
    app.wait_for("読み取れません")?;
    app.wait_for("4 バイト")?;
    app.press_key("i")?;
    app.wait_for_gone("ページ数", Duration::from_secs(5))?;
    app.press("label:詳細")?;
    app.wait_for("ページ数")
}
#[test]
fn a_menu_opens_a_book_in_its_default_app() -> Test {
    let library = library();
    let mut app = shelf(&library)?;
    app.right_click("label:本 10")?;
    app.press("標準のアプリで開く")?;
    app.wait(Duration::from_millis(200))?;
    let asked = nsh_core::file_dialog::FileRequest::OpenPath(library.path().join("本 10.zip"));
    assert!(app.screen().file_requests().contains(&asked));
    Ok(())
}
#[test]
fn the_keys_move_over_the_shelf_and_a_click_opens_nothing() -> Test {
    let library = tempfile::tempdir().unwrap();
    for (name, pages) in [("一", 2), ("二", 3), ("三", 4)] {
        zip(&library.path().join(format!("{pages}{name}.zip")), &vec![(70, 100); pages]);
    }
    let mut app = shelf_of(library.path(), "label:2一")?;
    app.press("label:2一")?;
    app.wait(Duration::from_millis(500))?;
    assert!(app.wait_for("1 / 2").is_err());
    app.press_key("right")?;
    app.press_key("enter")?;
    app.wait_for("1 / 3")?;
    // Back on the shelf the keys go on from there.
    app.press_key("ctrl+w")?;
    app.press_key("right")?;
    app.press_key("enter")?;
    app.wait_for("1 / 4")?;
    app.press_key("ctrl+w")?;
    app.press_key("home")?;
    app.press_key("ctrl+enter")?;
    app.wait_for("1冊を選択中")?;
    app.press_key("escape")?;
    app.press_key("home")?;
    app.press_key("enter")?;
    app.wait_for("1 / 2")
}
/// Where covers are, whatever way the shelf was scrolled.
#[test]
fn the_shelf_scrolls_only_for_a_cover_out_of_view() -> Test {
    let library = tempfile::tempdir().unwrap();
    for i in 1..=60 {
        zip(&library.path().join(format!("第{i:02}巻.zip")), &[(70, 100)]);
    }
    let mut app = shelf_of(library.path(), "label:第01巻")?;
    let still = |app: &mut Headless| app.wait(Duration::from_millis(400));
    let top = |app: &Headless, i: usize| -> Option<f32> {
        app.screen().layout(&format!("id:shelf >> label:第{i:02}巻")).ok()?.map(|l| {
            l.bounds.origin.y.0
        })
    };
    app.press("label:第01巻")?;
    still(&mut app)?;
    let first = top(&app, 1).unwrap();
    // Along the top row and against the top edge nothing moves.
    for key in ["right", "right", "up", "left", "up", "home"] {
        app.press_key(key)?;
        still(&mut app)?;
        assert_eq!(top(&app, 1), Some(first), "after {key}");
    }
    // Nor against the bottom edge, once there.
    app.press_key("end")?;
    still(&mut app)?;
    let last = top(&app, 60).unwrap();
    // All of it shows, with the room below that the rows above have.
    let cover = app.screen().layout("id:shelf >> label:第60巻")?.unwrap();
    assert!(!cover.clipped);
    let list = app.screen().layout("id:shelf")?.unwrap().bounds;
    let below = list.origin.y.0 + list.size.height.0
        - (cover.bounds.origin.y.0 + cover.bounds.size.height.0);
    assert!((below - 12.).abs() <= 1., "{below}");
    for key in ["down", "end", "left", "right", "down"] {
        app.press_key(key)?;
        still(&mut app)?;
        assert_eq!(top(&app, 60), Some(last), "after {key}");
    }
    // One row up is in view already.
    app.press_key("up")?;
    still(&mut app)?;
    assert_eq!(top(&app, 60), Some(last));
    // Further up it does scroll, and comes to rest where it began.
    app.press_key("home")?;
    still(&mut app)?;
    assert_eq!(top(&app, 1), Some(first));
    Ok(())
}
/// In a big folder the list only guesses how tall the rows are that it has
/// not shown yet: the keys must not go by where a row would be.
#[test]
fn the_keys_leave_the_last_row_of_a_big_shelf() -> Test {
    const MANY: usize = 1000;
    let library = tempfile::tempdir().unwrap();
    let one = library.path().join("第0001巻.zip");
    zip(&one, &[(70, 100)]);
    for i in 2..=MANY {
        std::fs::copy(&one, library.path().join(format!("第{i:04}巻.zip"))).unwrap();
    }
    let mut app = shelf_of(library.path(), "label:第0001巻")?;
    let still = |app: &mut Headless| app.wait(Duration::from_millis(400));
    let top = |app: &Headless, i: usize| -> Option<f32> {
        let cover = app.screen().layout(&format!("id:shelf >> label:第{i:04}巻")).ok()??;
        (!cover.clipped).then_some(cover.bounds.origin.y.0)
    };
    app.press("label:第0001巻")?;
    still(&mut app)?;
    let first = top(&app, 1).unwrap();
    app.press_key("end")?;
    still(&mut app)?;
    let last = top(&app, MANY).expect("the last book shows");
    // The row above is in view: only the focus moves.
    app.press_key("up")?;
    still(&mut app)?;
    assert_eq!(top(&app, MANY), Some(last), "after up");
    app.press_key("down")?;
    still(&mut app)?;
    assert_eq!(top(&app, MANY), Some(last), "after down");
    // Pages up and down, each key pressed before the last one has settled.
    for keys in [["pageup"; 9], ["pagedown"; 9], ["up"; 9], ["down"; 9]] {
        for key in keys {
            app.press_key(key)?;
        }
    }
    still(&mut app)?;
    assert_eq!(top(&app, MANY), Some(last), "back at the end");
    app.press_key("home")?;
    still(&mut app)?;
    assert_eq!(top(&app, 1), Some(first), "after home");
    app.press_key("down")?;
    still(&mut app)?;
    assert_eq!(top(&app, 1), Some(first), "after home and down");
    Ok(())
}
#[test]
fn favorites_are_listed_by_themselves() -> Test {
    let library = library();
    let mut app = shelf(&library)?;
    app.press("お気に入り")?;
    app.wait_for("お気に入りはまだありません")?;
    // The keyboard's way too.
    app.wait_for("表紙にマウスを重ねて星を押すと、ここに並びます。矢印キーで本に移動して B を押しても追加できます。")?;
    app.press("すべて")?;
    app.wait_for("label:本 10")?;
    // From the menu of one, which names the keys, and from the reader of another.
    app.right_click("label:本 10")?;
    app.wait_for("label:お気に入りに追加（B）")?;
    app.wait_for("label:開く（Enter）")?;
    app.press("text:お気に入りに追加")?;
    app.press("お気に入り")?;
    app.wait_for_gone("label:本 2", Duration::from_secs(5))?;
    app.wait_for("label:本 10")?;
    app.press("すべて")?;
    open(&mut app, "label:本 2")?;
    app.wait_for("1 / 9")?;
    app.press_key("b")?;
    app.press_key("ctrl+w")?;
    app.press("お気に入り")?;
    app.wait_for("label:本 2")?;
    app.wait_for("label:本 10")?;
    // Both let go at once.
    app.press("text:選択")?;
    app.press("すべて選択")?;
    app.press("label:お気に入りから外す >> nth=0")?;
    app.wait_for("お気に入りはまだありません")
}
#[test]
fn a_cover_s_star_marks_it_without_opening_it() -> Test {
    let library = tempfile::tempdir().unwrap();
    zip(&library.path().join("一冊.zip"), &[(70, 100); 2]);
    let mut app = shelf_of(library.path(), "label:一冊")?;
    app.hover("label:一冊")?;
    app.press("id:shelf >> label:お気に入りに追加")?;
    app.wait_for("label:お気に入りから外す")?;
    app.wait_for_gone("1 / 2", Duration::from_millis(300))?;
    app.press("お気に入り")?;
    app.wait_for("label:一冊")
}

/// Both kinds of RAR, where WinRAR is there to write them.
#[test]
fn rar_archives_open_solid_or_not() -> Test {
    let rar = Path::new(r"C:\Program Files\WinRAR\Rar.exe");
    if !rar.exists() {
        eprintln!("skipped: no Rar.exe");
        return Ok(());
    }
    let (pages, books) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    for i in 1..=12u32 {
        std::fs::write(pages.path().join(format!("頁{i}.jpg")), jpeg(60 + i, 100)).unwrap();
    }
    for (name, solid) in [("ふつう.rar", "-s-"), ("ソリッド.cbr", "-s")] {
        let path = books.path().join(name);
        let done = std::process::Command::new(rar)
            .current_dir(pages.path())
            .args(["a", "-idq", solid])
            .arg(&path)
            .arg("*.jpg")
            .status()
            .unwrap();
        assert!(done.success());
        let spools = tempfile::tempdir().unwrap();
        let book = nsh_app_image_viewer_nsh::data::archive::Book::open(&path, spools.path())?;
        assert_eq!(book.len(), 12);
        // The last first, as a jump of the slider would.
        for i in (0..12).rev() {
            assert_eq!(book.names[i], format!("頁{}.jpg", i + 1));
            assert_eq!(book.size(i), Some((61 + i as u32, 100)), "{name} {i}");
        }
    }
    let mut app = shelf_of(books.path(), "label:ソリッド")?;
    open(&mut app, "label:ソリッド")?;
    app.wait_for("1 / 12")?;
    app.press_key("left")?;
    app.wait_for("2-3 / 12")
}

/// Pages that go on in the next part, read and skipped: each crossing had
/// UnRAR's crate read past the next part's name (vendor/unrar/Cargo.toml).
#[test]
fn split_rar_is_read_across_its_parts() -> Test {
    let rar = Path::new(r"C:\Program Files\WinRAR\Rar.exe");
    if !rar.exists() {
        eprintln!("skipped: no Rar.exe");
        return Ok(());
    }
    let (pages, books) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let page = |i: usize| {
        let mut bytes = jpeg(60 + i as u32, 100);
        // Past the picture's end, to be larger than a part.
        bytes.extend((0..25_000).map(|b| (b * i % 251) as u8));
        bytes
    };
    for i in 1..=6 {
        std::fs::write(pages.path().join(format!("{i}.jpg")), page(i)).unwrap();
    }
    let done = std::process::Command::new(rar)
        .current_dir(pages.path())
        .args(["a", "-idq", "-m0", "-s-", "-v10000b"])
        .arg(books.path().join("分割.rar"))
        .arg("*.jpg")
        .status()
        .unwrap();
    assert!(done.success());
    let first = std::fs::read_dir(books.path())
        .unwrap()
        .map(|f| f.unwrap().path())
        .min()
        .unwrap();
    assert!(std::fs::read_dir(books.path()).unwrap().count() > 6);
    let spools = tempfile::tempdir().unwrap();
    let book = nsh_app_image_viewer_nsh::data::archive::Book::open(&first, spools.path())?;
    assert_eq!(book.len(), 6);
    for i in (0..6).rev() {
        assert!(book.read(i)? == page(i + 1), "page {}", i + 1);
    }
    Ok(())
}

/// The sizes of a RAR's pages come from a few walks through it, which a
/// broken page does not end for the others.
#[test]
fn rar_pages_are_sized_in_a_few_walks() -> Test {
    use nsh_app_image_viewer_nsh::data::archive::{Book, Walk};
    use nsh_app_image_viewer_nsh::data::loader::{News, Start, open};
    let rar = Path::new(r"C:\Program Files\WinRAR\Rar.exe");
    if !rar.exists() {
        eprintln!("skipped: no Rar.exe");
        return Ok(());
    }
    let (pages, books) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    const COUNT: usize = 40;
    for i in 0..COUNT {
        let mut bytes = jpeg(60 + i as u32, 100);
        match i {
            // Says nothing of its size, and is broken below.
            5 => bytes = b"BROKEN PAGE".repeat(100),
            // Larger than a part.
            _ if i % 2 == 0 => bytes.extend((0..900_000).map(|b| (b * (i + 1) % 251) as u8)),
            _ => {}
        }
        std::fs::write(pages.path().join(format!("{i}.jpg")), bytes).unwrap();
    }
    let pack = |name: &str, more: &[&str]| {
        let done = std::process::Command::new(rar)
            .current_dir(pages.path())
            .args(["a", "-idq", "-s-"])
            .args(more)
            .arg(books.path().join(name))
            .arg("*.jpg")
            .status()
            .unwrap();
        assert!(done.success())
    };
    pack("stored.rar", &["-m0"]);
    pack("packed.rar", &["-m3"]);
    pack("split.rar", &["-m0", "-v700k"]);
    let mut bytes = std::fs::read(books.path().join("stored.rar")).unwrap();
    let at = bytes.windows(11).position(|w| w == b"BROKEN PAGE").unwrap();
    bytes[at] = b'X';
    std::fs::write(books.path().join("broken.rar"), bytes).unwrap();
    let split = std::fs::read_dir(books.path())
        .unwrap()
        .map(|f| f.unwrap().path())
        .filter(|p| p.to_string_lossy().contains("split"))
        .min()
        .unwrap();
    assert!(split.to_string_lossy().contains(".part"));
    let spools = tempfile::tempdir().unwrap();
    let wanted: Vec<_> =
        (0..COUNT).map(|i| Some(if i == 5 { (0, 0) } else { (60 + i as u32, 100) })).collect();
    let paths = ["stored.rar", "packed.rar", "broken.rar"].map(|n| books.path().join(n));
    for path in paths.into_iter().chain([split]) {
        for from_end in [false, true] {
            let (send, news) = async_channel::unbounded();
            let start = Start { at: None, from_end };
            let _opening = open(path.clone(), spools.path().into(), start, send);
            let sizes = loop {
                match news.recv_blocking().unwrap() {
                    News::Sizes(sizes, true) => break sizes,
                    News::Opened(Err(e)) => panic!("{path:?}: {e}"),
                    _ => {}
                }
            };
            assert_eq!(sizes, wanted, "{path:?}");
        }
        // One walk comes to every page.
        if !path.ends_with("broken.rar") {
            let book = Book::open(&path, spools.path())?;
            assert!(book.is_walked());
            let mut found = vec![None; COUNT];
            book.walk_sizes(|_| Walk::Take, |page, size| found[page] = size.or(Some((0, 0))))?;
            assert_eq!(found, wanted, "{path:?}");
        }
    }
    Ok(())
}

/// Files deleted by a test go here, not to this computer's Recycle Bin.
fn bin() -> &'static Path {
    nsh_app_image_viewer_nsh::data::trash::STAND_IN
        .get_or_init(|| tempfile::tempdir().unwrap().keep())
}
fn asked(app: &mut Headless) -> Test {
    let end = std::time::Instant::now() + Duration::from_secs(5);
    while app.pending_dialog().is_none() && std::time::Instant::now() < end {
        app.wait(Duration::from_millis(20))?;
    }
    Ok(())
}
/// Whether the question has `text`, once it shows.
fn says(app: &mut Headless, text: &str) -> Test {
    asked(app)?;
    let about = format!("{:?}", app.pending_dialog());
    assert!(about.contains(text), "{about}");
    Ok(())
}
/// Answers the question once it shows: it comes a moment after the step that
/// asks, as the files are looked at first.
fn answer(app: &mut Headless, title: &str, button: &str) -> Test {
    asked(app)?;
    let asked = app.pending_dialog().and_then(|d| d.title.clone());
    assert_eq!(asked.as_deref(), Some(title));
    app.answer_dialog(DialogAnswer::Press(button.into()))
}
#[test]
fn chosen_books_are_deleted_once_confirmed() -> Test {
    let bin = bin();
    let library = library();
    let at = |p: &str| library.path().join(p);
    zip(&at("残す本.zip"), &[(70, 100); 2]);
    let mut app = shelf(&library)?;
    open(&mut app, "label:本 2")?;
    app.wait_for("1 / 9")?;
    app.press("本棚")?;

    app.press("text:選択")?;
    app.wait_for("本を選んでください")?;
    // Its tab has the same name.
    app.press("label:本 2 >> nth=0")?;
    app.press("label:本 10")?;
    app.wait_for("2冊を選択中")?;
    // One let go, and taken again.
    app.press("label:本 10")?;
    app.wait_for("1冊を選択中")?;
    app.press("label:本 10")?;
    app.wait_for("2冊を選択中")?;

    // Called off, nothing goes.
    app.answer_dialogs_myself();
    app.press("text:削除…")?;
    answer(&mut app, "2冊を削除しますか？", "キャンセル")?;
    app.wait(Duration::from_millis(300))?;
    assert!(at("本 10.zip").exists() && at("sub/本 2.cbz").exists());
    app.wait_for("2冊を選択中")?;

    app.press("text:削除…")?;
    answer(&mut app, "2冊を削除しますか？", "ごみ箱へ移す")?;
    app.wait_for_gone("label:本 10", Duration::from_secs(5))?;
    // Its tab went with it.
    app.wait_for_gone("label:本 2", Duration::from_secs(5))?;
    app.wait_for("label:残す本")?;
    app.wait_for("text:選択")?;
    assert!(!at("本 10.zip").exists() && !at("sub/本 2.cbz").exists());
    assert!(at("残す本.zip").exists() && at("壊れた本.zip").exists());
    assert!(bin.join("本 10.zip").exists() && bin.join("本 2.cbz").exists());
    Ok(())
}
#[test]
fn a_book_a_search_hides_is_not_deleted_with_the_chosen() -> Test {
    bin();
    let library = tempfile::tempdir().unwrap();
    for name in ["赤い本.zip", "青い本.zip"] {
        zip(&library.path().join(name), &[(70, 100); 2]);
    }
    let mut app = shelf_of(library.path(), "label:赤い本")?;
    app.press_key("ctrl+a")?;
    app.wait_for("2冊を選択中")?;
    app.press_key("escape")?;
    app.type_text("label:タイトルで検索", "赤")?;
    app.wait_for_gone("label:青い本", Duration::from_secs(5))?;
    app.press("text:選択")?;
    app.press("すべて選択")?;
    app.wait_for("1冊を選択中")?;
    app.answer_dialogs_myself();
    app.press_key("delete")?;
    answer(&mut app, "「赤い本」を削除しますか？", "ごみ箱へ移す")?;
    app.wait_for("見つかりません")?;
    assert!(library.path().join("青い本.zip").exists());
    assert!(!library.path().join("赤い本.zip").exists());
    Ok(())
}
#[test]
fn the_open_book_is_deleted_from_the_reader() -> Test {
    bin();
    let library = tempfile::tempdir().unwrap();
    for (name, pages) in [("甲", 2), ("乙", 3), ("丙", 4)] {
        zip(&library.path().join(format!("{pages}{name}.zip")), &vec![(70, 100); pages]);
    }
    let mut app = shelf_of(library.path(), "label:2甲")?;
    app.answer_dialogs_myself();
    open(&mut app, "label:2甲")?;
    app.wait_for("1 / 2")?;
    app.press_key("delete")?;
    answer(&mut app, "「2甲」を削除しますか？", "キャンセル")?;
    app.wait(Duration::from_millis(200))?;
    app.wait_for("1 / 2")?;
    assert!(library.path().join("2甲.zip").exists());
    app.press_key("delete")?;
    answer(&mut app, "「2甲」を削除しますか？", "ごみ箱へ移す")?;
    // Back on the shelf, without it.
    app.wait_for("label:3乙")?;
    app.wait_for_gone("label:2甲", Duration::from_secs(5))?;
    assert!(!library.path().join("2甲.zip").exists());
    // The keys go on from there. And from the button.
    app.wait(Duration::from_millis(300))?;
    app.press_key("enter")?;
    app.wait_for("1 / 3")?;
    app.press("label:ファイルを削除…")?;
    answer(&mut app, "「3乙」を削除しますか？", "ごみ箱へ移す")?;
    app.wait_for_gone("label:3乙", Duration::from_secs(5))?;
    app.wait_for("label:4丙")?;
    assert!(!library.path().join("3乙.zip").exists());
    assert!(library.path().join("4丙.zip").exists());
    Ok(())
}
/// One picture opened by itself is its whole folder: how many go is said.
#[test]
fn deleting_an_opened_picture_says_how_many_go() -> Test {
    bin();
    let library = library();
    let folder = tempfile::tempdir().unwrap();
    let pictures = folder.path().join("写真");
    std::fs::create_dir_all(&pictures).unwrap();
    for n in 1..=3 {
        std::fs::write(pictures.join(format!("{n}.jpg")), jpeg(70, 100)).unwrap();
    }
    let mut app = shelf(&library)?;
    app.answer_dialogs_myself();
    app.on_open_dialog(vec![pictures.join("2.jpg")])?;
    app.press_key("ctrl+o")?;
    app.wait_for("label:写真")?;
    app.wait_for("2-3 / 3")?;
    app.press_key("delete")?;
    says(&mut app, "中の画像3枚ごとフォルダ全体を移します。")?;
    answer(&mut app, "「写真」の画像3枚を削除しますか？", "キャンセル")?;
    app.wait(Duration::from_millis(200))?;
    assert!(pictures.join("2.jpg").exists());
    // With something else in it, the folder stays.
    std::fs::write(pictures.join("メモ.txt"), "x").unwrap();
    app.press_key("delete")?;
    says(&mut app, "フォルダを残して中の画像3枚だけを移します。")?;
    answer(&mut app, "「写真」の画像3枚を削除しますか？", "キャンセル")
}
#[test]
fn of_pictures_opened_together_the_last_shows() -> Test {
    let library = library();
    let pictures = tempfile::tempdir().unwrap();
    for n in 1..=9 {
        std::fs::write(pictures.path().join(format!("{n}.jpg")), jpeg(70, 100)).unwrap();
    }
    let mut app = shelf(&library)?;
    app.on_open_dialog(["1.jpg", "6.jpg"].map(|n| pictures.path().join(n)).into())?;
    app.press_key("ctrl+o")?;
    app.wait_for("6-7 / 9")?;
    Ok(())
}
#[test]
fn a_picture_that_came_into_an_open_folder_shows() -> Test {
    let library = library();
    let pictures = tempfile::tempdir().unwrap();
    let at = |n: &str| pictures.path().join(n);
    for n in 1..=5 {
        std::fs::write(at(&format!("{n}.jpg")), jpeg(70, 100)).unwrap();
    }
    let mut app = shelf(&library)?;
    app.on_open_dialog(vec![at("1.jpg")])?;
    app.press_key("ctrl+o")?;
    app.wait_for("1 / 5")?;
    for n in 6..=9 {
        std::fs::write(at(&format!("{n}.jpg")), jpeg(70, 100)).unwrap();
    }
    app.on_open_dialog(vec![at("8.JPG")])?;
    app.press_key("ctrl+o")?;
    app.wait_for("8-9 / 9")?;
    // In the tab there was: closing it leaves none.
    app.press_key("ctrl+w")?;
    app.wait_for("label:本 10")
}
#[test]
fn a_book_counts_as_read_once_it_shows() -> Test {
    let library = library();
    let mut app = shelf(&library)?;
    app.press("label:本 10")?;
    app.wait_for("4ページ")?;
    app.right_click("label:本 10")?;
    app.press("別のタブで開いておく")?;
    app.wait(Duration::from_millis(500))?;
    app.wait_for("まだ読んでいません")?;
    app.press_key("ctrl+tab")?;
    app.wait_for("1 / 4")?;
    app.press("本棚")?;
    app.wait_for_gone("まだ読んでいません", Duration::from_secs(5))?;
    // One that cannot be opened was not read.
    open(&mut app, "label:壊れた本")?;
    app.wait(Duration::from_millis(500))?;
    app.press_key("ctrl+w")?;
    app.press("本棚")?;
    app.press("label:壊れた本")?;
    app.wait_for("まだ読んでいません")
}
#[test]
fn deleting_on_one_shelf_leaves_the_rest_chosen_on_another() -> Test {
    bin();
    let library = tempfile::tempdir().unwrap();
    for name in ["甲の本.zip", "乙の本.zip", "丙の本.zip"] {
        zip(&library.path().join(name), &[(70, 100); 2]);
    }
    let mut app = shelf_of(library.path(), "label:甲の本")?;
    app.answer_dialogs_myself();
    app.press("text:選択")?;
    app.press("label:甲の本")?;
    app.press("label:乙の本")?;
    app.wait_for("2冊を選択中")?;
    app.press_key("ctrl+t")?;
    app.wait_for_gone("2冊を選択中", Duration::from_secs(5))?;
    app.press("text:選択")?;
    app.press("label:甲の本")?;
    app.wait_for("1冊を選択中")?;
    app.press_key("delete")?;
    answer(&mut app, "「甲の本」を削除しますか？", "ごみ箱へ移す")?;
    // Done here, and the other still has the other one chosen.
    app.wait_for_gone("1冊を選択中", Duration::from_secs(5))?;
    app.press_key("ctrl+tab")?;
    app.wait_for("1冊を選択中")?;
    assert!(library.path().join("乙の本.zip").exists());
    Ok(())
}
#[test]
fn a_menu_deletes_one_book() -> Test {
    bin();
    let library = tempfile::tempdir().unwrap();
    for name in ["一冊目.zip", "二冊目.zip"] {
        zip(&library.path().join(name), &[(70, 100); 2]);
    }
    let mut app = shelf_of(library.path(), "label:一冊目")?;
    app.answer_dialogs_myself();
    app.right_click("label:一冊目")?;
    app.press("削除…")?;
    answer(&mut app, "「一冊目」を削除しますか？", "ごみ箱へ移す")?;
    app.wait_for_gone("label:一冊目", Duration::from_secs(5))?;
    assert!(library.path().join("二冊目.zip").exists());
    assert!(!library.path().join("一冊目.zip").exists());
    Ok(())
}

/// The shelf where a view hears the keys: without a screen, only as on Linux.
fn shelf_with_keys(library: &tempfile::TempDir) -> Result<Headless, String> {
    shelf_in(start_on(Os::Linux), library.path(), "label:本 10")
}
/// Adds a key to a command in the dialog, which is open.
fn record(app: &mut Headless, command: &str, key: &str) -> Test {
    app.press(&format!("id:{command} >> label:キーを追加"))?;
    app.wait_for("キーを押してください")?;
    app.wait(Duration::from_millis(100))?;
    app.press_key(key)?;
    app.wait_for_gone("キーを押してください", Duration::from_secs(5))?;
    app.wait(Duration::from_millis(100))
}
#[test]
fn the_keys_of_commands_can_be_changed() -> Test {
    let library = library();
    let gone = Duration::from_secs(5);
    let mut app = shelf_with_keys(&library)?;
    open(&mut app, "label:本 2")?;
    app.wait_for("1 / 9")?;
    app.press("label:ショートカットの設定…")?;
    app.wait_for("キーボードショートカット")?;
    // Only the dialog hears the keys.
    app.press_key("ctrl+w")?;
    record(&mut app, "next", "j")?;
    app.wait_for("id:next >> text:J")?;
    // Taken away, it is free for another.
    app.press("label:← を外す")?;
    app.wait_for_gone("label:← を外す", gone)?;
    record(&mut app, "last", "left")?;
    app.wait_for("label:← を外す")?;
    // One that another has asks first.
    record(&mut app, "double", "c")?;
    app.wait_for("C は「表紙を1ページで表示」で使われています。")?;
    app.press("やめる")?;
    app.wait_for_gone("置き換える", gone)?;
    record(&mut app, "double", "c")?;
    app.press("置き換える")?;
    app.wait_for("id:cover-alone >> text:なし")?;
    // One with a fixed use is refused, and Escape only ends the wait.
    record(&mut app, "double", "f11")?;
    app.wait_for("F11 は、Windowsやアプリの決まった操作に使うため割り当てられません。")?;
    record(&mut app, "double", "escape")?;
    app.wait_for("キーボードショートカット")?;
    app.press_key("escape")?;
    app.wait_for_gone("キーボードショートカット", gone)?;
    app.press_key("j")?;
    app.wait_for("2-3 / 9")?;
    app.press_key("space")?;
    app.wait_for("4-5 / 9")?;
    app.press_key("left")?;
    app.wait_for("8-9 / 9")?;
    app.press_key("c")?;
    app.wait_for("8 / 9")?;
    app.press_key("c")?;
    app.wait_for("8-9 / 9")?;
    // The first keys again, all at once.
    app.answer_dialogs_myself();
    app.press_key("ctrl+,")?;
    app.press("すべて初期設定に戻す…")?;
    answer(&mut app, "すべてのショートカットを初期設定に戻しますか？", "初期設定に戻す")?;
    app.wait_for("id:cover-alone >> text:C")?;
    app.press("label:閉じる >> nth=0")?;
    app.wait_for_gone("キーボードショートカット", gone)?;
    app.press_key("home")?;
    app.wait_for("1 / 9")?;
    app.press_key("j")?;
    app.press_key("left")?;
    app.wait_for("2-3 / 9")
}
#[test]
fn the_shelf_goes_by_the_changed_keys_too() -> Test {
    let library = library();
    let gone = Duration::from_secs(5);
    let mut app = shelf_with_keys(&library)?;
    app.press_key("ctrl+,")?;
    app.wait_for("キーボードショートカット")?;
    record(&mut app, "choose", "x")?;
    record(&mut app, "search", "enter")?;
    app.wait_for("Enter は、本棚で本を移動したり開いたりするキーのため割り当てられません。")?;
    app.press_key("escape")?;
    app.wait_for_gone("キーボードショートカット", gone)?;
    app.wait(Duration::from_millis(300))?;
    // The covers have the focus again.
    app.press_key("x")?;
    app.wait_for("1冊を選択中")?;
    app.press_key("x")?;
    app.wait_for("本を選んでください")
}
#[test]
fn many_tabs_scroll_and_leave_the_buttons_alone() -> Test {
    let library = tempfile::tempdir().unwrap();
    for i in 1..=10 {
        zip(&library.path().join(format!("第{i:02}巻.zip")), &[(70, 100)]);
    }
    let mut app = shelf_of(library.path(), "label:第01巻")?;
    let bounds = |app: &Headless, what: &str| {
        app.screen().layout(what).unwrap().unwrap_or_else(|| panic!("{what}")).bounds
    };
    let ends = |b: nsh_engine::Bounds<Points>| b.origin.x.0 + b.size.width.0;
    for i in 1..=10 {
        open(&mut app, &format!("id:shelf >> label:第{i:02}巻"))?;
        app.wait_for("1 / 1")?;
        app.wait(Duration::from_millis(500))?;
        // The tabs stop short of the buttons, and the one shown is in view.
        let (tabs, plus) = (bounds(&app, "id:tabs"), bounds(&app, "label:新しい本棚タブ"));
        assert!(ends(tabs) <= plus.origin.x.0 + 0.5, "{i}: {tabs:?} {plus:?}");
        let tab = bounds(&app, &format!("id:tabs >> label:第{i:02}巻"));
        assert!(tab.size.width.0 >= 144., "{i}: {tab:?}");
        assert!(
            tab.origin.x.0 >= tabs.origin.x.0 - 0.5 && ends(tab) <= ends(tabs) + 0.5,
            "{i}: {tab:?} {tabs:?}"
        );
        app.press_key("ctrl+tab")?;
        app.wait_for("id:shelf")?;
        app.wait(Duration::from_millis(500))?;
        // Around the end is the shelf, back at the start.
        let shelf = bounds(&app, "id:tabs >> label:本棚");
        assert!((shelf.origin.x.0 - tabs.origin.x.0).abs() <= 0.5, "{i}: {shelf:?}");
    }
    Ok(())
}
#[test]
fn a_folder_that_cannot_be_reached_says_so_until_it_is_back() -> Test {
    let dir = tempfile::tempdir().unwrap();
    let (drive, away) = (dir.path().join("漫画"), dir.path().join("外した"));
    std::fs::create_dir(&drive).unwrap();
    let mut app = shelf_of(&drive, "本がありません")?;
    std::fs::rename(&drive, &away).unwrap();
    app.press("label:再読み込み")?;
    app.wait_for("フォルダに接続できません")?;
    app.press("すべて")?;
    app.wait_for("フォルダに接続できません")?;
    // Back again, with a book.
    zip(&away.join("本 1.zip"), &[(70, 100)]);
    std::fs::rename(&away, &drive).unwrap();
    app.press("text:再読み込み")?;
    app.wait_for("label:本 1")
}
#[test]
fn a_folder_that_is_gone_can_be_let_go_where_it_says_so() -> Test {
    let dir = tempfile::tempdir().unwrap();
    let (gone, kept) = (dir.path().join("消えた"), dir.path().join("残る"));
    std::fs::create_dir(&gone).unwrap();
    zip(&kept.join("本 1.zip"), &[(70, 100)]);
    let mut app = shelf_of(&gone, "本がありません")?;
    app.on_open_dialog(vec![kept])?;
    app.press("フォルダを登録…")?;
    app.wait_for("label:本 1")?;
    std::fs::remove_dir(&gone).unwrap();
    app.press("label:再読み込み")?;
    app.wait_for("未接続")?;
    app.press("label:消えた")?;
    app.wait_for("フォルダに接続できません")?;
    app.press("text:登録を解除")?;
    app.wait_for("label:本 1")?;
    app.wait_for_gone("label:消えた", Duration::from_secs(5))
}
#[test]
fn tab_goes_from_the_strip_to_the_shelf_under_it() -> Test {
    let library = library();
    let mut app = shelf(&library)?;
    app.press("label:ショートカットの設定…")?;
    app.press_key("escape")?;
    app.wait(Duration::from_millis(200))?;
    // Back from the covers past the bar and the sidebar is the strip's last.
    app.press("label:すべて")?;
    app.press_key("shift+tab")?;
    app.press_key("enter")?;
    app.wait_for("キーボードショートカット")
}
#[test]
fn choosing_by_keyboard_goes_on_in_the_covers() -> Test {
    let library = library();
    let mut app = shelf(&library)?;
    app.press("label:本 10")?;
    // Back from the covers: refresh, details, and the button to choose.
    for _ in 0..3 {
        app.press_key("shift+tab")?;
    }
    app.press_key("enter")?;
    app.wait_for("本を選んでください")?;
    app.wait(Duration::from_millis(100))?;
    app.press_key("space")?;
    app.wait_for("1冊を選択中")?;
    // Out of it by its button, and the keys are the covers' again.
    app.press_key("shift+tab")?;
    app.press_key("enter")?;
    app.wait_for("label:タイトルで検索")?;
    app.wait(Duration::from_millis(100))?;
    app.press_key("enter")?;
    app.wait_for("1 / 4")
}
#[test]
fn the_search_stays_and_narrows_what_is_chosen() -> Test {
    let library = library();
    let mut app = shelf(&library)?;
    let gone = Duration::from_secs(5);
    app.type_text("label:タイトルで検索", "本 10")?;
    app.wait_for_gone("label:本 2", gone)?;
    app.press("text:選択")?;
    app.wait_for("本を選んでください")?;
    assert_eq!(app.screen().input_text("label:タイトルで検索")?, Some("本 10"));
    app.press("すべて選択")?;
    app.wait_for("1冊を選択中")?;
    // In the search Delete is for the text.
    app.answer_dialogs_myself();
    app.type_text("label:タイトルで検索", " ")?;
    app.press_key("delete")?;
    app.wait(Duration::from_millis(300))?;
    assert!(app.pending_dialog().is_none());
    // Back in the covers it asks.
    app.press("label:本 10")?;
    app.wait_for("本を選んでください")?;
    app.press("label:本 10")?;
    app.wait_for("1冊を選択中")?;
    app.press_key("delete")?;
    answer(&mut app, "「本 10」を削除しますか？", "キャンセル")
}
#[test]
fn the_details_tell_of_several_chosen_books_together() -> Test {
    let library = library();
    let mut app = shelf(&library)?;
    let size: u64 = ["本 10.zip", "sub/本 2.cbz"]
        .iter()
        .map(|f| std::fs::metadata(library.path().join(f)).unwrap().len())
        .sum();
    app.press("label:本 10")?;
    app.wait_for("4ページ")?;
    app.press_key("ctrl+a")?;
    app.wait_for("選んだ3冊")?;
    app.wait_for_gone("ページ数", Duration::from_secs(5))?;
    // One less: the broken one, of 4 bytes.
    app.press("label:壊れた本")?;
    app.wait_for("選んだ2冊")?;
    app.wait_for(&nsh_app_image_viewer_nsh::data::clock::bytes(size))?;
    app.press_key("escape")?;
    app.wait_for("ページ数")
}
#[test]
fn the_details_button_is_off_without_room_for_them() -> Test {
    let library = library();
    let mut app = shelf(&library)?;
    app.wait_for("ページ数")?;
    app.set_viewport(Size { width: Points(760.), height: Points(600.) })?;
    app.wait_for_gone("ページ数", Duration::from_secs(5))?;
    app.press("label:本 10")?;
    assert!(!app.screen().enabled("label:詳細")?);
    assert!(!app.screen().selected("label:詳細")?);
    app.press_key("i")?;
    app.wait(Duration::from_millis(100))?;
    assert!(!app.screen().shows("ページ数"));
    // The key changed nothing behind the scenes.
    app.press("更新日")?;
    assert!(!app.screen().enabled("label:詳細")?);
    Ok(())
}
#[test]
fn the_keyboard_brings_the_bars_of_the_full_screen_back() -> Test {
    let library = library();
    let mut app = shelf_in(start_on(Os::Linux), library.path(), "label:本 10")?;
    open(&mut app, "label:本 2")?;
    app.wait_for("1 / 9")?;
    // A window just opened does not stay in full screen.
    app.wait(Duration::from_millis(1100))?;
    app.press_key("f")?;
    in_full_screen(&mut app)?;
    app.wait_for_gone("label:全画面を終了", SOON)?;
    // Escape puts away the bars the keyboard has out, and only then leaves full
    // screen.
    let settle = Duration::from_millis(300);
    app.press_key("tab")?;
    app.wait_for("label:全画面を終了")?;
    // What the focus is on says more, but not once its bar is away.
    let tip = "次の本（N）";
    app.wait_for(tip)?;
    app.press_key("escape")?;
    app.wait(settle)?;
    assert!(!app.screen().matches("label:全画面を終了")?);
    assert!(!app.screen().matches(tip)?);
    in_full_screen(&mut app)?;
    // Tab has them back, from where the focus was.
    app.press_key("tab")?;
    app.wait_for("label:全画面を終了")?;
    app.press_key("escape")?;
    app.wait(settle)?;
    assert!(!app.screen().matches("label:全画面を終了")?);
    in_full_screen(&mut app)?;
    app.press_key("escape")?;
    app.wait_for("label:全画面")
}
#[test]
fn no_tip_stays_behind_a_bar_of_the_full_screen() -> Test {
    let library = library();
    let mut app = shelf_in(start_on(Os::Linux), library.path(), "label:本 10")?;
    open(&mut app, "label:本 2")?;
    app.wait_for("1 / 9")?;
    app.wait(Duration::from_millis(1100))?;
    app.press_key("f")?;
    in_full_screen(&mut app)?;
    // A tab is made as a row, and the button when there is a full screen.
    let tab = format!("本 2\n{}", library.path().join("sub").display());
    for tip in [&*tab, "全画面を終了（F / F11）"] {
        let mut stops = 0;
        while !app.screen().matches(tip)? {
            stops += 1;
            assert!(stops < 30, "no stop of Tab shows {tip:?}");
            app.press_key("tab")?;
            app.wait(Duration::from_millis(100))?;
        }
        app.press_key("escape")?;
        app.wait(Duration::from_millis(300))?;
        in_full_screen(&mut app)?;
        assert!(!app.screen().matches(tip)?, "{tip:?} stays");
    }
    Ok(())
}
#[test]
fn starting_the_app_again_brings_its_window_forward() -> Test {
    use nsh_core::single_instance::SecondInstance;
    let library = library();
    let mut app = shelf(&library)?;
    let asked = |app: &Headless| {
        let asks = app.screen().commands().iter().map(|(_, c)| format!("{c:?}"));
        asks.filter(|c| c.contains("Request(Focus)")).count()
    };
    let again = |app: &Headless, args: Vec<String>| {
        app.engine().control().dispatch_event(
            nsh_core::ROOT_ID,
            nsh_core::EventKind::SecondInstance,
            SecondInstance::new(args, library.path().to_string_lossy()).to_payload(),
        )
    };
    let before = asked(&app);
    again(&app, vec![]);
    app.wait(Duration::from_millis(300))?;
    assert_eq!(asked(&app), before + 1);
    // With a book, which opens too.
    again(&app, vec!["本 10.zip".to_owned()]);
    app.wait_for("1 / 4")?;
    assert_eq!(asked(&app), before + 2);
    Ok(())
}
#[test]
fn the_shelf_can_leave_full_screen_and_enter_it() -> Test {
    let library = library();
    let mut app = shelf_in(start_on(Os::Linux), library.path(), "label:本 10")?;
    // A window just opened does not stay in full screen.
    app.wait(Duration::from_millis(1100))?;
    let full = |app: &mut Headless| {
        app.wait(Duration::from_millis(300))?;
        Ok::<_, String>(format!("{:?}", app.window_state("main")?.unwrap().mode) == "FullScreen")
    };
    app.press_key("f")?;
    assert!(full(&mut app)?);
    app.press("label:全画面を終了")?;
    assert!(!full(&mut app)?);
    assert!(!app.screen().matches("label:全画面を終了")?);
    app.press_key("f")?;
    assert!(full(&mut app)?);
    app.press_key("f")?;
    assert!(!full(&mut app)?);
    // One left from a book stays, and has its way out.
    open(&mut app, "label:本 2")?;
    app.wait_for("1 / 9")?;
    app.press_key("f")?;
    assert!(full(&mut app)?);
    app.press_key("ctrl+w")?;
    app.wait_for("label:本 10")?;
    assert!(full(&mut app)?);
    app.press("label:全画面を終了")?;
    assert!(!full(&mut app)?);
    Ok(())
}
#[test]
fn the_focus_stays_with_its_book_as_others_come() -> Test {
    let library = tempfile::tempdir().unwrap();
    let book = |name: &str, pages| zip(&library.path().join(name), &vec![(70, 100); pages]);
    book("二.zip", 2);
    book("三.zip", 3);
    let mut app = shelf_of(library.path(), "label:三")?;
    // The first one too, which nothing was done to.
    app.wait_for("3ページ")?;
    book("一.zip", 1);
    app.press_key("f5")?;
    app.wait_for("label:一")?;
    app.wait(Duration::from_millis(400))?;
    app.wait_for("3ページ")?;
    app.press("label:二")?;
    app.wait_for("2ページ")?;
    book("〇.zip", 4);
    app.press_key("f5")?;
    app.wait_for("label:〇")?;
    app.wait(Duration::from_millis(400))?;
    app.press_key("enter")?;
    app.wait_for("1 / 2")
}
#[test]
fn the_focus_stays_with_the_book_just_read() -> Test {
    let library = tempfile::tempdir().unwrap();
    for (name, pages) in [("1a", 2), ("2b", 3), ("3c", 4)] {
        zip(&library.path().join(format!("{name}.zip")), &vec![(70, 100); pages]);
    }
    let mut app = shelf_of(library.path(), "label:3c")?;
    app.press("最近読んだ")?;
    open(&mut app, "label:3c")?;
    app.wait_for("1 / 4")?;
    app.press_key("ctrl+w")?;
    app.wait(Duration::from_millis(400))?;
    app.wait_for("4ページ")?;
    // It is the first now, and the keys go on from there.
    app.press_key("right")?;
    app.press_key("enter")?;
    app.wait_for("1 / 2")?;
    app.press_key("ctrl+w")?;
    // Another order starts at its top.
    app.press("名前")?;
    app.wait(Duration::from_millis(400))?;
    app.press("更新日")?;
    app.press("名前")?;
    app.wait_for("2ページ")
}
#[test]
fn the_books_of_a_folder_that_cannot_be_read_stay() -> Test {
    use std::os::windows::fs::OpenOptionsExt;
    const FILE_FLAG_BACKUP_SEMANTICS: u32 = 0x0200_0000;
    let library = library();
    let mut app = shelf(&library)?;
    app.wait_for("label:本 2")?;
    let mut options = std::fs::OpenOptions::new();
    options.read(true).share_mode(0).custom_flags(FILE_FLAG_BACKUP_SEMANTICS);
    let held = options.open(library.path().join("sub")).unwrap();
    zip(&library.path().join("新しい本.zip"), &[(70, 100)]);
    app.press_key("f5")?;
    app.wait_for("label:新しい本")?;
    app.wait_for("label:本 2")?;
    // Read again, it is gone once it really is.
    drop(held);
    std::fs::remove_file(library.path().join("sub/本 2.cbz")).unwrap();
    app.press_key("f5")?;
    app.wait_for_gone("label:本 2", Duration::from_secs(5))
}
#[test]
fn a_folder_without_pictures_has_nothing_to_delete() -> Test {
    let library = library();
    let other = tempfile::tempdir().unwrap();
    std::fs::write(other.path().join("本.zip"), "x").unwrap();
    let mut app = shelf(&library)?;
    app.on_open_dialog(vec![other.path().into()])?;
    app.press_key("ctrl+o")?;
    app.wait_for("この本を開けません")?;
    app.wait_for("画像が見つかりませんでした。")?;
    assert!(!app.screen().shows("ファイルを削除…"));
    assert!(!app.screen().shows("標準のアプリで開く"));
    // Nor by the key, which says so and leaves the tab.
    app.answer_dialogs_myself();
    app.press_key("delete")?;
    answer(&mut app, "削除できる画像がありません", "閉じる")?;
    app.wait_for("この本を開けません")?;
    assert!(other.path().join("本.zip").exists());
    Ok(())
}
#[test]
fn space_never_goes_back_in_a_book_read_to_the_right() -> Test {
    let library = library();
    let mut app = shelf(&library)?;
    open(&mut app, "label:本 2")?;
    app.wait_for("1 / 9")?;
    app.press_key("r")?;
    app.press_key("d")?;
    app.press_key("down")?;
    app.wait_for("2 / 9")?;
    // The page itself is no stop of Tab: Space pressed its left side there,
    // and went back. The button to the book before comes first.
    app.press_key("tab")?;
    app.press_key("tab")?;
    app.press_key("space")?;
    app.wait(Duration::from_millis(300))?;
    assert!(app.screen().shows("2 / 9"));
    Ok(())
}
#[test]
fn the_cover_alone_is_off_page_by_page() -> Test {
    let library = library();
    let mut app = shelf(&library)?;
    open(&mut app, "label:本 2")?;
    app.wait_for("1 / 9")?;
    assert!(app.screen().selected("label:表紙を1ページで表示")?);
    app.press("単ページ")?;
    app.wait(Duration::from_millis(100))?;
    assert!(!app.screen().enabled("label:表紙を1ページで表示")?);
    assert!(!app.screen().selected("label:表紙を1ページで表示")?);
    // Its key changes nothing behind the scenes.
    app.press_key("c")?;
    app.press("見開き")?;
    app.wait(Duration::from_millis(100))?;
    assert!(app.screen().selected("label:表紙を1ページで表示")?);
    app.wait_for("1 / 9")
}
#[test]
fn the_search_is_left_for_the_covers_and_cleared() -> Test {
    let library = library();
    let mut app = shelf(&library)?;
    let gone = Duration::from_secs(5);
    let field = "label:タイトルで検索";
    app.type_text(field, "本 2")?;
    app.wait_for_gone("label:本 10", gone)?;
    app.press_key("down")?;
    app.wait(Duration::from_millis(200))?;
    app.press_key("enter")?;
    app.wait_for("1 / 9")?;
    app.press_key("ctrl+w")?;
    // Escape clears it, and the covers have the keys.
    app.press_key("ctrl+f")?;
    app.press_key("escape")?;
    app.wait_for("label:本 10")?;
    assert_eq!(app.screen().input_text(field)?.unwrap_or_default(), "");
    app.wait(Duration::from_millis(200))?;
    app.press_key("end")?;
    app.press_key("enter")?;
    app.wait_for("1 / 4")?;
    app.press_key("ctrl+w")?;
    // So does its button, which is there only with text.
    assert!(!app.screen().matches("label:入力を消す")?);
    app.type_text(field, "本 2")?;
    app.wait_for_gone("label:本 10", gone)?;
    app.press("label:入力を消す")?;
    app.wait_for("label:本 10")?;
    app.wait_for_gone("label:入力を消す", gone)
}
#[test]
fn nothing_is_chosen_where_there_are_no_books() -> Test {
    let library = library();
    let mut app = shelf(&library)?;
    app.type_text("label:タイトルで検索", "ない本")?;
    app.wait_for("見つかりません")?;
    assert!(!app.screen().enabled("text:選択")?);
    app.press("お気に入り")?;
    app.press_key("ctrl+a")?;
    app.wait(Duration::from_millis(100))?;
    assert!(!app.screen().matches("すべて選択")?);
    app.press("すべて")?;
    app.press("検索を消す")?;
    app.wait_for("label:本 2")?;
    assert!(app.screen().enabled("text:選択")?);
    Ok(())
}
#[test]
fn a_favorite_s_key_and_menu_are_for_all_that_are_chosen() -> Test {
    let library = library();
    let mut app = shelf(&library)?;
    app.press("label:本 2")?;
    app.press_key("ctrl+space")?;
    app.press_key("right")?;
    app.press_key("ctrl+space")?;
    app.wait_for("2冊を選択中")?;
    app.press_key("b")?;
    app.press("お気に入り")?;
    app.wait_for("label:本 2")?;
    app.wait_for("label:本 10")?;
    app.wait_for_gone("label:壊れた本", Duration::from_secs(5))?;
    // Both go by the menu of one, which says that it is chosen.
    app.right_click("label:本 2")?;
    app.wait_for("text:選択を外す")?;
    app.press("text:お気に入りから外す")?;
    app.wait_for("お気に入りはまだありません")
}
#[test]
fn the_details_tell_of_the_one_book_chosen() -> Test {
    let library = library();
    let mut app = shelf(&library)?;
    app.press("label:本 2")?;
    app.wait_for("9ページ")?;
    app.press_key("ctrl+space")?;
    app.press_key("right")?;
    app.wait(Duration::from_millis(500))?;
    app.wait_for("9ページ")?;
    app.press_key("escape")?;
    app.wait_for("4ページ")
}
#[test]
fn a_folder_registered_already_is_shown() -> Test {
    let library = library();
    let mut app = shelf(&library)?;
    app.press("すべて")?;
    app.type_text("label:タイトルで検索", "ない本")?;
    app.wait_for("見つかりません")?;
    app.press("検索を消す")?;
    let name = library.path().file_name().unwrap().to_string_lossy().into_owned();
    let row = format!("label:{name}");
    app.wait(Duration::from_millis(100))?;
    assert!(!app.screen().selected(&row)?);
    app.on_open_dialog(vec![library.path().into()])?;
    app.press("フォルダを登録… >> nth=0")?;
    app.wait(Duration::from_millis(500))?;
    assert!(app.screen().selected(&row)?);
    Ok(())
}
#[test]
fn reading_the_folders_again_keeps_the_focus_on_its_button() -> Test {
    let library = library();
    let mut app = shelf(&library)?;
    app.press("label:本 10")?;
    app.press_key("shift+tab")?;
    app.press_key("enter")?;
    app.wait(Duration::from_millis(500))?;
    // One further back is the button of the details.
    app.press_key("shift+tab")?;
    app.press_key("enter")?;
    app.wait_for_gone("ページ数", Duration::from_secs(5))
}
#[test]
fn a_shelf_is_where_it_was_scrolled_to_when_its_tab_comes_back() -> Test {
    let library = tempfile::tempdir().unwrap();
    for i in 1..=60 {
        zip(&library.path().join(format!("第{i:02}巻.zip")), &[(70, 100)]);
    }
    let mut app = shelf_of(library.path(), "label:第01巻")?;
    let still = |app: &mut Headless| app.wait(Duration::from_millis(400));
    let top = |app: &Headless, i: usize| -> Option<f32> {
        let cover = app.screen().layout(&format!("id:shelf >> label:第{i:02}巻")).ok()??;
        (!cover.clipped).then_some(cover.bounds.origin.y.0)
    };
    // A book beside it, and the focus back on the first.
    app.right_click("label:第02巻")?;
    app.press("text:別のタブで開いておく")?;
    app.press("label:第01巻")?;
    still(&mut app)?;
    let first = top(&app, 1).unwrap();
    app.scroll("id:shelf", Points(900.))?;
    still(&mut app)?;
    let seen: Vec<_> = (1..=60).map(|i| top(&app, i)).collect();
    assert_eq!(seen[0], None);
    let some = seen.iter().position(|t| t.is_some()).expect("covers show") + 1;
    // By the keys and by a press.
    app.press_key("ctrl+tab")?;
    app.wait_for("1 / 1")?;
    still(&mut app)?;
    app.press_key("ctrl+shift+tab")?;
    still(&mut app)?;
    assert_eq!((1..=60).map(|i| top(&app, i)).collect::<Vec<_>>(), seen);
    app.press_key("ctrl+tab")?;
    still(&mut app)?;
    app.press("本棚")?;
    still(&mut app)?;
    assert_eq!((1..=60).map(|i| top(&app, i)).collect::<Vec<_>>(), seen);
    // The first arrow goes to the book in focus.
    app.press_key("right")?;
    still(&mut app)?;
    assert_eq!(top(&app, 1), Some(first));
    // One in view has the keys at once.
    app.scroll("id:shelf", Points(900.))?;
    app.press(&format!("label:第{some:02}巻"))?;
    app.press_key("ctrl+tab")?;
    still(&mut app)?;
    app.press_key("ctrl+shift+tab")?;
    still(&mut app)?;
    assert_eq!(top(&app, some), seen[some - 1]);
    app.press_key("enter")?;
    still(&mut app)?;
    app.wait_for(&format!("第{some:02}巻"))?;
    app.wait_for("1 / 1")
}
#[test]
fn a_shelf_stays_where_it_was_scrolled_to_under_the_shortcuts() -> Test {
    let library = tempfile::tempdir().unwrap();
    for i in 1..=60 {
        zip(&library.path().join(format!("第{i:02}巻.zip")), &[(70, 100)]);
    }
    let mut app = shelf_of(library.path(), "label:第01巻")?;
    let still = |app: &mut Headless| app.wait(Duration::from_millis(400));
    let tops = |app: &Headless| -> Vec<Option<f32>> {
        let top = |i| {
            let cover = app.screen().layout(&format!("id:shelf >> label:第{i:02}巻")).ok()??;
            (!cover.clipped).then_some(cover.bounds.origin.y.0)
        };
        (1..=60).map(top).collect()
    };
    let dialog = |app: &mut Headless| -> Test {
        app.press("label:ショートカットの設定…")?;
        app.wait_for("閉じる")?;
        still(app)?;
        app.press_key("escape")?;
        app.wait_for_gone("閉じる", Duration::from_secs(5))?;
        still(app)
    };
    app.press("label:第01巻")?;
    still(&mut app)?;
    let first = tops(&app);
    app.scroll("id:shelf", Points(900.))?;
    still(&mut app)?;
    let seen = tops(&app);
    assert_eq!(seen[0], None);
    dialog(&mut app)?;
    assert_eq!(tops(&app), seen);
    // The first arrow goes to the book in focus.
    app.press_key("right")?;
    still(&mut app)?;
    assert_eq!(tops(&app), first);
    // In view it has the keys at once.
    dialog(&mut app)?;
    app.press_key("right")?;
    app.press_key("enter")?;
    app.wait_for("1 / 1")?;
    assert!(app.screen().matches("第02巻")?);
    Ok(())
}
/// The list keeps the cover of the book in focus, hidden, where it is.
#[test]
fn one_arrow_gives_the_focus_to_a_book_far_out_of_view() -> Test {
    let library = tempfile::tempdir().unwrap();
    let one = library.path().join("第001巻.zip");
    zip(&one, &[(70, 100)]);
    for i in 2..=200 {
        std::fs::copy(&one, library.path().join(format!("第{i:03}巻.zip"))).unwrap();
    }
    let mut app = shelf_of(library.path(), "label:第001巻")?;
    let still = |app: &mut Headless| app.wait(Duration::from_millis(400));
    app.press("label:第002巻")?;
    still(&mut app)?;
    app.scroll("id:shelf", Points(4000.))?;
    app.press_key("ctrl+t")?;
    still(&mut app)?;
    app.press_key("ctrl+shift+tab")?;
    still(&mut app)?;
    assert!(!app.screen().matches("id:shelf >> label:第002巻")?);
    app.press_key("right")?;
    still(&mut app)?;
    app.press_key("enter")?;
    app.wait_for("1 / 1")?;
    assert!(app.screen().matches("第002巻")?);
    Ok(())
}
#[test]
fn full_screen_ends_with_the_window_as_it_was() -> Test {
    let library = library();
    for was in ["normal", "maximized"] {
        let environment = Environment { os: Os::Linux, ..Environment::default() };
        // How the last run left the window.
        let place = format!(
            r#"{{"mode":"{was}","bounds":{{"origin":{{"x":50,"y":50}},"size":{{"width":1200,"height":800}}}}}}"#
        );
        let app = Headless::start(EngineConfig {
            environment,
            viewport: Size { width: Points(1200.), height: Points(800.) },
            storage: Some(MemoryStorage::new([("nsh.window:main".to_owned(), place)])),
            ..EngineConfig::new(Root::of::<App>())
        })
        .unwrap();
        let mut app = shelf_in(app, library.path(), "label:本 10")?;
        open(&mut app, "label:本 2")?;
        app.wait_for("1 / 9")?;
        // A window just opened does not stay in full screen.
        app.wait(Duration::from_millis(1100))?;
        let mode = |app: &mut Headless| {
            Ok::<_, String>(format!("{:?}", app.window_state("main")?.unwrap().mode).to_lowercase())
        };
        assert_eq!(mode(&mut app)?, was);
        for back in ["f", "escape"] {
            app.press_key("f")?;
            in_full_screen(&mut app)?;
            app.press_key(back)?;
            app.wait_for("label:全画面")?;
            assert_eq!(mode(&mut app)?, was);
        }
    }
    Ok(())
}

/// Two registered folders: 甲 with books, 乙 with what `other` puts there.
fn two_folders(other: impl Fn(&Path)) -> Result<(tempfile::TempDir, Headless), String> {
    let dir = tempfile::tempdir().unwrap();
    for (name, pages) in [("一", 2), ("二", 3), ("三", 4)] {
        zip(&dir.path().join(format!("甲/{pages}{name}.zip")), &vec![(70, 100); pages]);
    }
    std::fs::create_dir_all(dir.path().join("乙")).unwrap();
    other(&dir.path().join("乙"));
    let mut app = shelf_of(&dir.path().join("甲"), "label:2一")?;
    app.on_open_dialog(vec![dir.path().join("乙")])?;
    app.press("フォルダを登録… >> nth=0")?;
    app.wait_for("label:乙")?;
    app.press("すべて")?;
    app.wait_for("label:2一")?;
    app.wait_for_gone("label:フォルダを調べています", Duration::from_secs(5))?;
    Ok((dir, app))
}
const SOON: Duration = Duration::from_secs(5);

#[test]
fn a_book_moves_with_its_tab_and_its_star_and_comes_back() -> Test {
    let (dir, mut app) = two_folders(|_| {})?;
    let (from, to) = (dir.path().join("甲/3二.zip"), dir.path().join("乙/3二.zip"));
    open(&mut app, "label:3二")?;
    app.wait_for("1 / 3")?;
    app.press_key("left")?;
    app.wait_for("2-3 / 3")?;
    app.press_key("b")?;
    app.press("本棚")?;
    app.press("label:3二 >> nth=0")?;
    app.press_key("m")?;
    app.wait_for("「3二」の移動先")?;
    // Where it is now cannot be chosen: the other has the focus.
    assert!(!app.screen().enabled("id:dialog >> label:甲")?);
    app.wait(Duration::from_millis(100))?;
    app.press_key("enter")?;
    app.wait_for("「3二」を「乙」へ移動しました")?;
    assert!(to.exists() && !from.exists());
    // Still a favorite, and the tab at its page, with the pages after it.
    app.press("お気に入り")?;
    app.wait_for("label:3二")?;
    app.press_key("ctrl+tab")?;
    app.wait_for("2-3 / 3")?;
    app.press_key("home")?;
    app.wait_for("1 / 3")?;
    app.press("元に戻す")?;
    app.wait_for("「3二」を元の場所へ戻しました")?;
    app.wait_for_gone("元に戻す", SOON)?;
    assert!(from.exists() && !to.exists());
    app.wait_for("1 / 3")?;
    app.press("本棚")?;
    app.wait_for("label:お気に入りから外す")?;
    // Both are in the list, the latest first.
    app.press("label:ファイル操作の履歴…")?;
    app.wait_for("元の場所へ戻しました")?;
    app.wait_for("移動しました")?;
    app.answer_dialogs_myself();
    app.press("履歴を消す…")?;
    answer(&mut app, "ファイル操作の履歴をすべて消しますか？", "履歴を消す")?;
    app.wait_for("履歴はまだありません")
}
#[test]
fn another_book_in_the_place_of_a_moved_one_is_not_taken_back() -> Test {
    let (dir, mut app) = two_folders(|_| ())?;
    app.answer_dialogs_myself();
    app.press("label:3二")?;
    app.press_key("m")?;
    app.press("id:dialog >> label:乙")?;
    app.wait_for("「3二」を「乙」へ移動しました")?;
    let there = dir.path().join("乙/3二.zip");
    std::fs::remove_file(&there).unwrap();
    zip(&there, &[(70, 100); 9]);
    app.press("元に戻す")?;
    says(&mut app, "移動したあとに、ファイルが別のものに置き換わったか")?;
    answer(&mut app, "1冊を元の場所へ戻せませんでした", "閉じる")?;
    assert!(there.exists());
    Ok(())
}
#[test]
fn a_book_being_read_moves_from_the_menu_on_its_pages() -> Test {
    let (dir, mut app) = two_folders(|_| {})?;
    open(&mut app, "label:3二")?;
    app.wait_for("1 / 3")?;
    app.right_click("label:1 ページ")?;
    app.wait_for("エクスプローラーで表示")?;
    // The keys are the menu's while it is open.
    app.press_key("down")?;
    app.press_key("escape")?;
    app.wait_for_gone("エクスプローラーで表示", SOON)?;
    app.wait_for("1 / 3")?;
    app.right_click("label:1 ページ")?;
    app.press("別のフォルダへ移動…")?;
    app.wait_for("「3二」の移動先")?;
    app.press("id:dialog >> label:乙")?;
    app.wait_for("「3二」を「乙」へ移動しました")?;
    assert!(dir.path().join("乙/3二.zip").exists());
    app.wait_for("1 / 3")?;
    // From the tab too, which the keyboard reaches.
    app.right_click("id:tabs >> label:3二")?;
    app.press("別のフォルダへ移動…")?;
    app.wait_for("「3二」の移動先")
}
#[test]
fn the_tip_of_a_tab_says_where_the_book_is() -> Test {
    let (dir, mut app) = two_folders(|other| zip(&other.join("2一.zip"), &[(70, 100)]))?;
    app.press("乙")?;
    app.wait_for_gone("label:3二", SOON)?;
    open(&mut app, "label:2一")?;
    app.wait_for("1 / 1")?;
    app.hover("id:tabs >> label:2一")?;
    app.wait_for(&format!("2一\n{}", dir.path().join("乙").display()))
}
#[test]
fn a_book_of_no_registered_folder_is_not_offered_to_move() -> Test {
    let (library, other) = (library(), tempfile::tempdir().unwrap());
    zip(&other.path().join("外.zip"), &[(70, 100)]);
    let mut app = shelf(&library)?;
    app.on_open_dialog(vec![other.path().join("外.zip")])?;
    app.press_key("ctrl+o")?;
    app.wait_for("1 / 1")?;
    app.right_click("label:1 ページ")?;
    app.wait_for("エクスプローラーで表示")?;
    assert!(!app.screen().matches("別のフォルダへ移動…")?);
    // Gone meanwhile: the folder it was in shows instead.
    std::fs::rename(other.path().join("外.zip"), other.path().join("別.zip")).ok();
    let gone = !other.path().join("外.zip").exists();
    app.press("エクスプローラーで表示")?;
    app.wait(Duration::from_millis(200))?;
    use nsh_core::file_dialog::FileRequest;
    let asked = if gone {
        FileRequest::OpenPath(other.path().to_owned())
    } else {
        FileRequest::RevealPath(other.path().join("外.zip"))
    };
    assert!(app.screen().file_requests().contains(&asked));
    Ok(())
}
#[test]
fn chosen_books_move_and_those_that_cannot_stay_chosen() -> Test {
    let (dir, mut app) = two_folders(|other| zip(&other.join("4三.ZIP"), &[(70, 100)]))?;
    // A folder with more than pictures in it.
    let mixed = dir.path().join("甲/混ざり");
    std::fs::create_dir(&mixed).unwrap();
    std::fs::write(mixed.join("1.jpg"), jpeg(70, 100)).unwrap();
    std::fs::write(mixed.join("メモ.txt"), "x").unwrap();
    app.press("甲")?;
    app.press_key("f5")?;
    app.wait_for("label:混ざり")?;
    app.press_key("ctrl+a")?;
    app.wait_for("4冊を選択中")?;
    app.answer_dialogs_myself();
    app.press("text:移動…")?;
    app.wait_for("4冊の移動先")?;
    app.press("id:dialog >> label:乙")?;
    says(&mut app, "移動先に同じ名前のファイルかフォルダがあります。")?;
    says(&mut app, "画像以外のファイルやフォルダも入っている画像フォルダです。")?;
    answer(&mut app, "2冊を移動できませんでした", "閉じる")?;
    app.wait_for("2冊を「乙」へ移動しました")?;
    app.wait_for("2冊を選択中")?;
    let there = |p: &str| dir.path().join(p).exists();
    assert!(there("乙/2一.zip") && there("乙/3二.zip") && !there("甲/2一.zip"));
    assert!(there("甲/4三.zip") && there("甲/混ざり/メモ.txt") && !there("乙/混ざり"));
    // Why is in the list too.
    app.press("label:ファイル操作の履歴…")?;
    app.wait_for("移動できませんでした")?;
    app.wait_for("移動先に同じ名前のファイルかフォルダがあります。")
}
#[test]
fn moving_without_another_folder_says_what_to_do() -> Test {
    let library = tempfile::tempdir().unwrap();
    zip(&library.path().join("本 1.zip"), &[(70, 100)]);
    let mut app = shelf_of(library.path(), "label:本 1")?;
    app.right_click("label:本 1")?;
    app.press("別のフォルダへ移動…")?;
    app.wait_for("ほかのフォルダへ移すには、先にそのフォルダを登録してください。")?;
    app.press_key("enter")?;
    app.wait(Duration::from_millis(200))?;
    assert!(library.path().join("本 1.zip").exists());
    Ok(())
}
/// Writes another name in the dialog that asks for one, and gives it.
fn call(app: &mut Headless, name: &str) -> Test {
    app.wait_for("id:name")?;
    app.clear("id:name")?;
    app.type_text("id:name", name)?;
    app.press("id:dialog >> text:名前を変更")
}
#[test]
fn a_book_gets_another_name_with_its_tab_and_its_star_and_the_old_one_back() -> Test {
    let (dir, mut app) = two_folders(|_| {})?;
    let (old, new) = (dir.path().join("甲/3二.zip"), dir.path().join("甲/9新しい.zip"));
    open(&mut app, "label:3二")?;
    app.wait_for("1 / 3")?;
    app.press_key("left")?;
    app.wait_for("2-3 / 3")?;
    app.press_key("b")?;
    app.press("本棚")?;
    app.press("label:3二 >> nth=0")?;
    app.press_key("f2")?;
    app.wait_for("「3二」の名前を変更")?;
    // The end stays, and the same name is none.
    app.wait_for("id:dialog >> text:.zip")?;
    assert!(!app.screen().enabled("id:dialog >> text:名前を変更")?);
    call(&mut app, "9新しい")?;
    app.wait_for("「3二」の名前を「9新しい」に変更しました")?;
    assert!(new.exists() && !old.exists());
    app.wait_for("label:お気に入りから外す")?;
    app.wait_for("id:tabs >> label:9新しい")?;
    // The keys act on it still, though it is the last one now.
    app.wait(Duration::from_millis(200))?;
    app.press_key("enter")?;
    app.wait_for("2-3 / 3")?;
    app.press("元に戻す")?;
    app.wait_for("「9新しい」の名前を「3二」に戻しました")?;
    assert!(old.exists() && !new.exists());
    app.wait_for("id:tabs >> label:3二")?;
    app.wait_for("2-3 / 3")?;
    app.press("本棚")?;
    app.press("label:ファイル操作の履歴…")?;
    app.wait_for("名前を「9新しい」に変更しました")?;
    app.wait_for("名前を「3二」に戻しました")
}
#[test]
fn a_name_that_cannot_be_is_told_of_where_it_is_written() -> Test {
    let (dir, mut app) = two_folders(|_| {})?;
    app.press("label:3二")?;
    app.press_key("f2")?;
    app.wait_for("id:name")?;
    app.clear("id:name")?;
    assert!(!app.screen().enabled("id:dialog >> text:名前を変更")?);
    app.type_text("id:name", "a?")?;
    app.wait_for(r#"次の文字は使えません: \ / : * ? " < > |"#)?;
    assert!(!app.screen().enabled("id:dialog >> text:名前を変更")?);
    // Another has it: the name stays to be changed.
    call(&mut app, "2一")?;
    app.wait_for("同じ場所に、同じ名前のファイルかフォルダがあります。")?;
    app.type_text("id:name", "の次")?;
    app.wait_for_gone("同じ場所に、同じ名前のファイルかフォルダがあります。", SOON)?;
    app.submit("id:name")?;
    app.wait_for("「3二」の名前を「2一の次」に変更しました")?;
    assert!(dir.path().join("甲/2一の次.zip").exists());
    // Put away, it changes nothing.
    app.press("label:4三")?;
    app.press_key("f2")?;
    app.wait_for("id:name")?;
    app.type_text("id:name", "x")?;
    app.press("キャンセル")?;
    app.wait_for_gone("id:name", SOON)?;
    assert!(dir.path().join("甲/4三.zip").exists());
    Ok(())
}
#[test]
fn only_one_book_at_a_time_gets_a_name() -> Test {
    let (_dir, mut app) = two_folders(|_| {})?;
    app.press_key("ctrl+a")?;
    app.wait_for("3冊を選択中")?;
    app.press_key("f2")?;
    app.wait(Duration::from_millis(300))?;
    assert!(!app.screen().matches("id:name")?);
    app.right_click("label:3二")?;
    app.wait_for("名前を変更…")?;
    assert!(!app.screen().enabled("名前を変更…")?);
    app.press_key("escape")?;
    // One chosen is the one, and stays chosen.
    app.press("label:2一")?;
    app.press("label:4三")?;
    app.wait_for("1冊を選択中")?;
    app.press_key("f2")?;
    call(&mut app, "1冊目")?;
    app.wait_for("「3二」の名前を「1冊目」に変更しました")?;
    app.wait_for("1冊を選択中")
}
#[test]
fn a_book_of_no_registered_folder_is_renamed_as_it_is_read() -> Test {
    let (library, other) = (library(), tempfile::tempdir().unwrap());
    let folder = other.path().join("Vol.1");
    std::fs::create_dir(&folder).unwrap();
    for n in 1..=3 {
        std::fs::write(folder.join(format!("{n}.jpg")), jpeg(70, 100)).unwrap();
    }
    let mut app = shelf(&library)?;
    app.on_open_dialog(vec![folder.join("2.jpg")])?;
    app.press_key("ctrl+o")?;
    app.wait_for("2-3 / 3")?;
    app.right_click("id:tabs >> label:Vol.1")?;
    app.press("名前を変更…")?;
    app.wait_for("フォルダ名")?;
    call(&mut app, "Vol.2")?;
    app.wait_for("「Vol.1」の名前を「Vol.2」に変更しました")?;
    app.wait_for("id:tabs >> label:Vol.2")?;
    app.wait_for("2-3 / 3")?;
    assert!(other.path().join("Vol.2/1.jpg").exists() && !folder.exists());
    // The key works on the pages too.
    app.press_key("f2")?;
    app.wait_for("「Vol.2」の名前を変更")
}
#[test]
fn the_notice_of_a_move_goes_by_itself() -> Test {
    let (_dir, mut app) = two_folders(|_| {})?;
    app.press("label:2一")?;
    app.press_key("m")?;
    app.press("id:dialog >> label:乙")?;
    app.wait_for("元に戻す")?;
    app.wait(Duration::from_secs(8))?;
    assert!(app.screen().matches("元に戻す")?);
    app.wait_for_gone("元に戻す", SOON)
}
#[test]
fn a_deleted_book_is_in_the_history() -> Test {
    bin();
    let library = tempfile::tempdir().unwrap();
    zip(&library.path().join("消す本.zip"), &[(70, 100)]);
    zip(&library.path().join("残す本.zip"), &[(70, 100)]);
    let mut app = shelf_of(library.path(), "label:消す本")?;
    app.answer_dialogs_myself();
    app.press("label:消す本")?;
    app.press_key("delete")?;
    answer(&mut app, "「消す本」を削除しますか？", "ごみ箱へ移す")?;
    app.wait_for_gone("label:消す本", SOON)?;
    app.press("label:ファイル操作の履歴…")?;
    app.wait_for("ごみ箱へ移しました")?;
    app.wait_for("消す本")
}
#[test]
fn a_deleted_book_comes_back_with_its_tab_and_its_star() -> Test {
    bin();
    let library = tempfile::tempdir().unwrap();
    for (name, pages) in [("戻す甲", 3), ("戻す乙", 5)] {
        zip(&library.path().join(format!("{name}.zip")), &vec![(70, 100); pages]);
    }
    let at = library.path().join("戻す乙.zip");
    let mut app = shelf_of(library.path(), "label:戻す乙")?;
    app.answer_dialogs_myself();
    open(&mut app, "label:戻す乙")?;
    app.wait_for("1 / 5")?;
    app.press_key("b")?;
    app.press_key("left")?;
    app.wait_for("2-3 / 5")?;
    app.press_key("delete")?;
    answer(&mut app, "「戻す乙」を削除しますか？", "ごみ箱へ移す")?;
    app.wait_for("「戻す乙」をごみ箱へ移しました")?;
    app.wait_for_gone("label:戻す乙", SOON)?;
    assert!(!at.exists());
    app.press("元に戻す")?;
    app.wait_for("「戻す乙」を元の場所へ戻しました")?;
    app.wait_for_gone("元に戻す", SOON)?;
    assert!(at.exists());
    app.wait_for("2-3 / 5")?;
    app.press("本棚")?;
    app.press("お気に入り")?;
    app.wait_for("label:戻す乙")?;
    app.press("label:ファイル操作の履歴…")?;
    app.wait_for("ごみ箱から元の場所へ戻しました")
}
#[test]
fn deleted_books_come_back_but_not_over_another() -> Test {
    bin();
    let library = tempfile::tempdir().unwrap();
    let at = |n: &str| library.path().join(n);
    for name in ["重なる甲.zip", "重なる乙.zip"] {
        zip(&at(name), &[(70, 100); 2]);
    }
    let mut app = shelf_of(library.path(), "label:重なる甲")?;
    app.answer_dialogs_myself();
    app.press_key("ctrl+a")?;
    app.wait_for("2冊を選択中")?;
    app.press_key("delete")?;
    answer(&mut app, "2冊を削除しますか？", "ごみ箱へ移す")?;
    app.wait_for("2冊をごみ箱へ移しました")?;
    std::fs::write(at("重なる乙.zip"), "new").unwrap();
    app.press("元に戻す")?;
    says(&mut app, "元の場所に同じ名前のファイルかフォルダがあります。")?;
    answer(&mut app, "1冊をごみ箱から戻せませんでした", "閉じる")?;
    app.wait_for("「重なる甲」を元の場所へ戻しました")?;
    app.wait_for("label:重なる甲")?;
    assert!(at("重なる甲.zip").exists());
    assert_eq!(std::fs::read(at("重なる乙.zip")).unwrap(), b"new");
    Ok(())
}
/// A deletion that waits for a file in use, with the window told to close.
fn closing_on_a_deletion() -> Result<(tempfile::TempDir, std::fs::File, Headless), String> {
    use std::os::windows::fs::OpenOptionsExt;
    bin();
    let library = tempfile::tempdir().unwrap();
    let book = library.path().join("使用中.zip");
    zip(&book, &[(70, 100)]);
    let mut app = shelf_of(library.path(), "label:使用中")?;
    app.wait(Duration::from_millis(300))?;
    app.answer_dialogs_myself();
    app.press("label:使用中")?;
    // Others may read it, but not take it away.
    let held = std::fs::OpenOptions::new().read(true).share_mode(1).open(&book).unwrap();
    app.press_key("delete")?;
    answer(&mut app, "「使用中」を削除しますか？", "ごみ箱へ移す")?;
    // It takes a while, which is told before the window has to wait for it.
    app.wait_for("1冊をごみ箱へ移しています。")?;
    app.press_window_close("main")?;
    app.wait_for("1冊をごみ箱へ移しています。終わると閉じます。")?;
    assert_eq!(app.window_ids()?.len(), 1);
    Ok((library, held, app))
}
#[test]
fn closing_the_window_waits_for_a_deletion() -> Test {
    let (library, held, mut app) = closing_on_a_deletion()?;
    drop(held);
    let end = std::time::Instant::now() + SOON;
    while !app.window_ids()?.is_empty() && std::time::Instant::now() < end {
        app.wait(Duration::from_millis(20))?;
    }
    assert_eq!(app.window_ids()?.len(), 0);
    assert!(!library.path().join("使用中.zip").exists());
    Ok(())
}
#[test]
fn the_window_stays_to_tell_of_a_deletion_that_failed() -> Test {
    let (library, _held, mut app) = closing_on_a_deletion()?;
    answer(&mut app, "1冊を削除できませんでした", "閉じる")?;
    app.wait(Duration::from_millis(100))?;
    assert_eq!(app.window_ids()?.len(), 1);
    assert!(library.path().join("使用中.zip").exists());
    Ok(())
}
/// A folder that stays for its notes, so its pictures go one by one, with the
/// second in use.
fn half_in_use() -> (tempfile::TempDir, std::fs::File, nsh_app_image_viewer_nsh::data::trash::Plan) {
    use std::os::windows::fs::OpenOptionsExt;
    bin();
    let dir = tempfile::tempdir().unwrap();
    // Of names no other test has in the bin.
    let own = dir.path().file_name().unwrap().to_string_lossy().into_owned();
    let names = [format!("{own}1.jpg"), format!("{own}2.jpg"), "メモ.txt".into()];
    names.iter().for_each(|n| std::fs::write(dir.path().join(n), n).unwrap());
    let plan = nsh_app_image_viewer_nsh::data::trash::plan(dir.path(), &[]);
    assert!(plan.keeps_folder && plan.files[1].ends_with(&names[1]));
    let held = std::fs::OpenOptions::new().read(true).share_mode(1).open(&plan.files[1]).unwrap();
    (dir, held, plan)
}
#[test]
fn a_book_that_goes_only_in_part_comes_back() {
    use nsh_app_image_viewer_nsh::data::trash::{Failure, recycle};
    let (_dir, held, plan) = half_in_use();
    let files = plan.files.clone();
    assert_eq!(recycle(vec![plan.clone()]), [Err(Failure::Other)]);
    assert!(files.iter().all(|f| f.exists()));
    assert!(!bin().join(files[0].file_name().unwrap()).exists());
    drop(held);
    assert!(recycle(vec![plan])[0].as_ref().is_ok_and(|b| b.can_restore()));
}
#[test]
fn a_book_that_stays_in_the_bin_in_part_is_told_of() {
    use nsh_app_image_viewer_nsh::data::trash::{Failure, recycle};
    let (_dir, _held, plan) = half_in_use();
    let first = plan.files[0].clone();
    // Another takes the name of the first as soon as that is gone.
    let taker = std::thread::spawn({
        let first = first.clone();
        move || {
            let end = std::time::Instant::now() + Duration::from_secs(10);
            while first.exists() && std::time::Instant::now() < end {
                std::thread::sleep(Duration::from_millis(5))
            }
            std::fs::write(first, "another").unwrap()
        }
    });
    assert_eq!(recycle(vec![plan]), [Err(Failure::Torn)]);
    taker.join().unwrap();
    assert_eq!(std::fs::read(&first).unwrap(), b"another");
    assert!(bin().join(first.file_name().unwrap()).exists());
}
/// Its tab goes with it, as the one before.
#[test]
fn a_book_opened_again_while_it_is_deleted_is_closed() -> Test {
    use std::os::windows::fs::OpenOptionsExt;
    bin();
    let library = tempfile::tempdir().unwrap();
    let book = library.path().join("開き直す.zip");
    zip(&book, &[(70, 100); 3]);
    let mut app = shelf_of(library.path(), "label:開き直す")?;
    app.answer_dialogs_myself();
    app.press("label:開き直す")?;
    let held = std::fs::OpenOptions::new().read(true).share_mode(1).open(&book).unwrap();
    app.press_key("delete")?;
    answer(&mut app, "「開き直す」を削除しますか？", "ごみ箱へ移す")?;
    app.wait_for("1冊をごみ箱へ移しています。")?;
    open(&mut app, "label:開き直す")?;
    app.wait_for("label:タブを閉じる")?;
    drop(held);
    app.wait_for("「開き直す」をごみ箱へ移しました")?;
    app.wait_for_gone("label:タブを閉じる", SOON)?;
    assert!(!book.exists());
    Ok(())
}
#[test]
fn folders_in_one_another_list_a_book_once_whatever_their_case() -> Test {
    let library = tempfile::tempdir().unwrap();
    let inner = library.path().join("Inner");
    std::fs::create_dir(&inner).unwrap();
    zip(&inner.join("一度だけ.zip"), &[(70, 100)]);
    let mut app = shelf_of(library.path(), "label:一度だけ")?;
    app.on_open_dialog(vec![library.path().join("INNER")])?;
    app.press("フォルダを登録… >> nth=0")?;
    app.wait_for("label:INNER")?;
    app.wait(Duration::from_millis(300))?;
    app.wait_for_gone("label:フォルダを調べています", SOON)?;
    // On the shelf of that folder, and among all.
    assert_eq!(app.screen().count("label:一度だけ")?, 1);
    app.press("すべて")?;
    app.wait(Duration::from_millis(300))?;
    assert_eq!(app.screen().count("label:一度だけ")?, 1);
    Ok(())
}
/// Its tab comes back among the others, at its page.
#[test]
fn a_book_that_could_not_be_deleted_is_read_on_where_it_was() -> Test {
    use std::os::windows::fs::OpenOptionsExt;
    bin();
    let library = tempfile::tempdir().unwrap();
    for (name, pages) in [("甲", 5), ("乙", 7), ("丙", 9)] {
        zip(&library.path().join(format!("{pages}{name}.zip")), &vec![(70, 100); pages]);
    }
    let mut app = shelf_of(library.path(), "label:5甲")?;
    app.answer_dialogs_myself();
    for (book, page) in [("label:5甲", "1 / 5"), ("label:7乙", "1 / 7"), ("label:9丙", "1 / 9")] {
        app.press("本棚")?;
        open(&mut app, book)?;
        app.wait_for(page)?;
    }
    app.press_key("ctrl+shift+tab")?;
    app.wait_for("1 / 7")?;
    app.press_key("left")?;
    app.press_key("left")?;
    app.wait_for("4-5 / 7")?;
    let held =
        std::fs::OpenOptions::new().read(true).share_mode(1).open(library.path().join("7乙.zip")).unwrap();
    app.press_key("delete")?;
    answer(&mut app, "「7乙」を削除しますか？", "ごみ箱へ移す")?;
    answer(&mut app, "1冊を削除できませんでした", "閉じる")?;
    drop(held);
    app.wait_for("4-5 / 7")?;
    app.press_key("ctrl+tab")?;
    app.wait_for("1 / 9")?;
    app.press_key("ctrl+shift+tab")?;
    app.wait_for("4-5 / 7")?;
    app.press_key("ctrl+shift+tab")?;
    app.wait_for("1 / 5")
}
#[test]
fn a_narrow_bar_still_has_every_button() -> Test {
    let library = library();
    let mut app = shelf(&library)?;
    app.set_viewport(Size { width: Points(760.), height: Points(600.) })?;
    app.press("text:選択")?;
    app.wait_for("本を選んでください")?;
    let end = app.screen().layout("text:完了")?.expect("the button").bounds;
    assert!(end.origin.x.0 + end.size.width.0 <= 760., "{end:?}");
    app.press("label:本 10")?;
    app.press("label:移動…")?;
    app.wait_for("「本 10」の移動先")
}
#[test]
fn the_arrows_go_between_the_folders_to_move_to() -> Test {
    let (dir, mut app) = two_folders(|_| {})?;
    std::fs::create_dir(dir.path().join("丙")).unwrap();
    app.on_open_dialog(vec![dir.path().join("丙")])?;
    app.press("フォルダを登録… >> nth=0")?;
    app.wait_for("label:丙")?;
    app.press("甲")?;
    app.wait_for("label:2一")?;
    app.press("label:2一")?;
    app.press_key("m")?;
    app.wait_for("「2一」の移動先")?;
    app.wait(Duration::from_millis(100))?;
    // The first that can be chosen has the focus; it stops at the ends.
    for key in ["down", "down", "up", "down", "enter"] {
        app.press_key(key)?;
    }
    app.wait_for("「2一」を「丙」へ移動しました")?;
    assert!(dir.path().join("丙/2一.zip").exists());
    // Escape leaves the book where it is, and the covers get the keys back.
    app.press("label:3二")?;
    app.press_key("m")?;
    app.wait_for("「3二」の移動先")?;
    app.press_key("escape")?;
    app.wait_for_gone("「3二」の移動先", SOON)?;
    app.press_key("m")?;
    app.wait_for("「3二」の移動先")?;
    assert!(dir.path().join("甲/3二.zip").exists());
    Ok(())
}

/// Three books of 2, 3 and 4 pages, page by page.
fn series() -> Result<(tempfile::TempDir, Headless), String> {
    let library = tempfile::tempdir().unwrap();
    for (name, pages) in [("1a", 2), ("2b", 3), ("3c", 4)] {
        zip(&library.path().join(format!("{name}.zip")), &vec![(70, 100); pages]);
    }
    let app = shelf_of(library.path(), "label:3c")?;
    Ok((library, app))
}
/// Longer than turns that are one go.
const PAUSE: Duration = Duration::from_millis(400);
const GONE: Duration = Duration::from_secs(5);

#[test]
fn keys_and_buttons_go_to_the_books_beside() -> Test {
    let (_library, mut app) = series()?;
    open(&mut app, "label:1a")?;
    app.wait_for("1 / 2")?;
    assert!(!app.screen().enabled("label:前の本")?);
    app.press_key("n")?;
    app.wait_for("1 / 3")?;
    app.press_key("left")?;
    app.wait_for("2-3 / 3")?;
    app.press("label:次の本")?;
    app.wait_for("1 / 4")?;
    // In the same tab all the while.
    assert!(!app.screen().matches("label:タブを閉じる >> nth=1")?);
    // The last one says so and stays.
    assert!(!app.screen().enabled("label:次の本")?);
    app.press_key("n")?;
    app.wait_for("label:最後の本です")?;
    app.wait_for("1 / 4")?;
    // Back at the page it was left at, and on the first at its own.
    app.press_key("p")?;
    app.wait_for("2-3 / 3")?;
    app.press("label:前の本")?;
    app.wait_for("1 / 2")?;
    app.press_key("p")?;
    app.wait_for("label:最初の本です")?;
    // The books passed are not closed tabs.
    app.press_key("ctrl+shift+t")?;
    app.wait(Duration::from_millis(200))?;
    app.wait_for("1 / 2")?;
    assert!(!app.screen().matches("label:タブを閉じる >> nth=1")?);
    Ok(())
}
#[test]
fn turning_past_an_end_offers_the_book_there_first() -> Test {
    let (_library, mut app) = series()?;
    open(&mut app, "label:1a")?;
    app.wait_for("1 / 2")?;
    app.press_key("space")?;
    app.wait_for("2 / 2")?;
    app.wait(PAUSE)?;
    app.press_key("space")?;
    app.wait_for("label:次の本を開く")?;
    // Another in the same go does not count.
    app.press_key("space")?;
    app.wait(PAUSE)?;
    app.wait_for("2 / 2")?;
    // Turning back takes it away.
    app.press_key("shift+space")?;
    app.wait_for("1 / 2")?;
    app.wait_for_gone("label:次の本を開く", GONE)?;
    app.press_key("end")?;
    app.wait_for("2 / 2")?;
    app.wait(PAUSE)?;
    app.press_key("left")?;
    app.wait_for("label:次の本を開く")?;
    app.wait(PAUSE)?;
    app.press_key("left")?;
    app.wait_for("1 / 3")?;
    app.wait_for_gone("label:次の本を開く", GONE)?;
    // Backwards the book before shows its end, wherever it was left.
    app.press("label:前の本")?;
    app.wait_for("2 / 2")?;
    app.press_key("home")?;
    app.wait_for("1 / 2")?;
    app.press_key("n")?;
    app.wait_for("1 / 3")?;
    app.wait(PAUSE)?;
    app.press_key("right")?;
    app.wait_for("label:前の本を開く")?;
    app.wait(PAUSE)?;
    app.press_key("right")?;
    app.wait_for("2 / 2")?;
    // A press on the offer does the same, and it goes by itself.
    app.wait(PAUSE)?;
    app.press_key("space")?;
    app.press("label:次の本を開く")?;
    app.wait_for("1 / 3")?;
    app.press_key("end")?;
    app.wait_for("2-3 / 3")?;
    app.press_key("space")?;
    app.wait_for("label:次の本を開く")?;
    app.wait_for_gone("label:次の本を開く", Duration::from_secs(6))?;
    app.wait_for("2-3 / 3")
}
#[test]
fn a_held_key_stops_at_the_end_of_the_book() -> Test {
    let (_library, mut app) = series()?;
    open(&mut app, "label:3c")?;
    app.wait_for("1 / 4")?;
    app.press_key("p")?;
    app.wait_for("1 / 3")?;
    app.hold_key("space", 6)?;
    app.wait_for("2-3 / 3")?;
    app.wait(PAUSE)?;
    // Held on the offer it still does not go on.
    app.hold_key("space", 6)?;
    app.wait_for("label:次の本を開く")?;
    app.wait(PAUSE)?;
    app.wait_for("2-3 / 3")
}
#[test]
fn the_wheel_stops_at_the_end_until_it_rests() -> Test {
    let (library, _) = series()?;
    let mut app = shelf_in(start_on(Os::Linux), library.path(), "label:3c")?;
    open(&mut app, "label:1a")?;
    app.wait_for("1 / 2")?;
    app.wait(PAUSE)?;
    let turn = |app: &mut Headless| app.wheel("label:1 ページ", Point { x: Points(0.), y: Points(60.) });
    turn(&mut app)?;
    app.wait_for("2 / 2")?;
    let turn = |app: &mut Headless| app.wheel("label:2 ページ", Point { x: Points(0.), y: Points(60.) });
    for _ in 0..5 {
        turn(&mut app)?
    }
    app.wait_for("label:次の本を開く")?;
    app.wait_for("2 / 2")?;
    app.wait(PAUSE)?;
    turn(&mut app)?;
    app.wait_for("1 / 3")
}
#[test]
fn the_order_is_that_of_the_shelf_as_it_was() -> Test {
    let (_library, mut app) = series()?;
    // Read last comes first there: the order would change with each book.
    app.press("最近読んだ")?;
    open(&mut app, "label:2b")?;
    app.wait_for("1 / 3")?;
    app.press_key("n")?;
    app.wait_for("1 / 4")?;
    app.press_key("p")?;
    app.wait_for("1 / 3")?;
    app.press_key("p")?;
    app.wait_for("1 / 2")?;
    app.press_key("ctrl+w")?;
    // Of a search only what it found.
    app.press("名前")?;
    app.type_text("label:タイトルで検索", "a")?;
    app.wait_for_gone("label:2b", GONE)?;
    open(&mut app, "label:1a")?;
    app.wait_for("1 / 2")?;
    app.press_key("n")?;
    app.wait_for("label:最後の本です")
}
#[test]
fn the_next_book_opens_in_the_same_tab_though_another_has_it() -> Test {
    let (_library, mut app) = series()?;
    open(&mut app, "label:2b")?;
    app.wait_for("1 / 3")?;
    app.press_key("left")?;
    app.wait_for("2-3 / 3")?;
    app.press("本棚")?;
    open(&mut app, "label:1a")?;
    app.wait_for("1 / 2")?;
    app.press_key("n")?;
    app.wait_for("1 / 3")?;
    app.wait_for("label:タブを閉じる >> nth=1")?;
    // The other is where it was.
    app.press_key("ctrl+shift+tab")?;
    app.wait_for("2-3 / 3")
}
#[test]
fn a_book_that_does_not_open_can_be_passed() -> Test {
    let (library, mut app) = series()?;
    std::fs::write(library.path().join("2b.zip"), "junk").unwrap();
    open(&mut app, "label:1a")?;
    app.wait_for("1 / 2")?;
    app.press_key("n")?;
    app.wait_for("この本を開けません")?;
    app.press("text:次の本")?;
    app.wait_for("1 / 4")?;
    app.press_key("p")?;
    app.wait_for("この本を開けません")?;
    app.press_key("p")?;
    app.wait_for("1 / 2")
}
#[test]
fn turning_passes_a_book_that_does_not_open() -> Test {
    let (library, mut app) = series()?;
    std::fs::write(library.path().join("2b.zip"), "junk").unwrap();
    open(&mut app, "label:1a")?;
    app.wait_for("1 / 2")?;
    app.press_key("n")?;
    app.wait_for("この本を開けません")?;
    app.wait(PAUSE)?;
    app.press_key("left")?;
    app.wait_for("label:次の本を開く")?;
    app.wait(PAUSE)?;
    app.press_key("left")?;
    app.wait_for("1 / 4")?;
    // Back over it, to the last page of the one before.
    app.press_key("p")?;
    app.wait_for("この本を開けません")?;
    app.wait(PAUSE)?;
    app.press_key("right")?;
    app.wait_for("label:前の本を開く")?;
    app.wait(PAUSE)?;
    app.press_key("right")?;
    app.wait_for("2 / 2")
}
#[test]
fn a_book_that_does_not_open_has_its_neighbours_on_their_sides() -> Test {
    let (library, mut app) = series()?;
    std::fs::write(library.path().join("2b.zip"), "junk").unwrap();
    open(&mut app, "label:2b")?;
    app.wait_for("この本を開けません")?;
    let x = |app: &Headless, name: &str| app.screen().layout(name).map(|l| l.unwrap().bounds.origin.x.0);
    // Read from right to left the next is on the left.
    assert!(x(&app, "text:次の本")? < x(&app, "text:前の本")?);
    Ok(())
}
#[test]
fn the_slider_counts_pages_and_a_key_goes_a_spread_on() -> Test {
    let library = library();
    let mut app = shelf_with_keys(&library)?;
    open(&mut app, "label:本 2")?;
    app.wait_for("1 / 9")?;
    let says = |app: &Headless| app.screen().accessibility(Some("label:ページ")).map(|n| n.and_then(|n| n.value));
    assert_eq!(says(&app)?.as_deref(), Some("1"));
    app.press_key("left")?;
    app.wait_for("2-3 / 9")?;
    // Up goes on where the slider has the focus, and back anywhere else.
    for _ in 0..20 {
        app.press_key("tab")?;
        app.press_key("up")?;
        app.wait(Duration::from_millis(50))?;
        if says(&app)?.as_deref() == Some("4") {
            break;
        }
        app.press_key("end")?;
        app.press_key("home")?;
        app.press_key("left")?;
        app.wait_for("2-3 / 9")?;
    }
    app.wait_for("4-5 / 9")?;
    for (key, shows, value) in [
        ("up", "6-7 / 9", "6"),
        ("down", "4-5 / 9", "4"),
        ("end", "8-9 / 9", "9"),
        // At an end the keys are the reader's own again.
        ("right", "6-7 / 9", "6"),
        ("home", "1 / 9", "1"),
    ] {
        app.press_key(key)?;
        app.wait_for(shows)?;
        assert_eq!(says(&app)?.as_deref(), Some(value), "after {key}");
    }
    Ok(())
}
#[test]
fn the_slider_dragged_shows_the_spread_under_the_pointer() -> Test {
    let library = library();
    let mut app = shelf(&library)?;
    open(&mut app, "label:本 2")?;
    app.wait_for("1 / 9")?;
    let x = |app: &Headless| app.screen().layout("label:ページ").map(|l| l.unwrap().bounds.origin.x.0);
    let first = x(&app)?;
    app.press_key("end")?;
    app.wait_for("8-9 / 9")?;
    let page = (x(&app)? - first) / 8.;
    app.press_key("home")?;
    app.wait_for("1 / 9")?;
    // To the second page of a spread, and not on to the next one.
    app.drag("label:ページ", Point::new(Points(page * 2.), Points(0.)), Default::default())?;
    app.wait_for("2-3 / 9")?;
    app.wait(Duration::from_millis(100))?;
    app.wait_for("2-3 / 9")
}
#[test]
fn the_details_are_away_where_there_are_no_books() -> Test {
    let library = library();
    let mut app = shelf(&library)?;
    app.wait_for("ページ数")?;
    app.press("お気に入り")?;
    app.wait_for("お気に入りはまだありません")?;
    app.wait_for_gone("role:group[詳細]", GONE)?;
    assert!(!app.screen().enabled("label:詳細")?);
    // The key changes nothing behind the scenes.
    app.press_key("i")?;
    app.press("すべて")?;
    app.wait_for("ページ数")
}
#[test]
fn a_deleted_book_is_passed_over() -> Test {
    bin();
    let (library, mut app) = series()?;
    app.answer_dialogs_myself();
    open(&mut app, "label:1a")?;
    app.wait_for("1 / 2")?;
    app.press("本棚")?;
    app.right_click("label:2b")?;
    app.press("削除…")?;
    answer(&mut app, "「2b」を削除しますか？", "ごみ箱へ移す")?;
    app.wait_for_gone("label:2b", GONE)?;
    app.press_key("ctrl+tab")?;
    app.wait_for("1 / 2")?;
    app.press_key("n")?;
    app.wait_for("1 / 4")?;
    assert!(!library.path().join("2b.zip").exists());
    Ok(())
}
#[test]
fn a_moved_book_keeps_its_place_among_the_others() -> Test {
    let (dir, mut app) = two_folders(|_| {})?;
    app.press("甲 >> nth=0")?;
    open(&mut app, "label:2一")?;
    app.wait_for("1 / 2")?;
    app.press("本棚")?;
    app.press("label:3二")?;
    app.press_key("m")?;
    app.wait_for("「3二」の移動先")?;
    app.wait(Duration::from_millis(100))?;
    app.press_key("enter")?;
    app.wait_for("「3二」を「乙」へ移動しました")?;
    assert!(dir.path().join("乙/3二.zip").exists());
    app.press_key("ctrl+tab")?;
    app.wait_for("1 / 2")?;
    app.press_key("n")?;
    app.wait_for("1 / 3")?;
    app.press_key("n")?;
    app.wait_for("1 / 4")
}
#[test]
fn a_book_from_outside_has_those_of_its_folder_beside_it() -> Test {
    let (library, _) = series()?;
    let mut app = start();
    app.wait_for("漫画のフォルダを登録してください")?;
    app.on_open_dialog(vec![library.path().join("2b.zip")])?;
    app.press_key("ctrl+o")?;
    app.wait_for("1 / 3")?;
    app.wait_until("the folder", GONE, |s| s.enabled("label:次の本").unwrap_or(false))?;
    app.press_key("n")?;
    app.wait_for("1 / 4")?;
    app.wait_until("the folder", GONE, |s| s.enabled("label:前の本").unwrap_or(false))?;
    app.press_key("p")?;
    app.wait_for("1 / 3")
}

/// Waits for the window itself: in full screen the bars, and the button that
/// ends it, slide out of sight.
fn in_full_screen(app: &mut Headless) -> Test {
    for _ in 0..50 {
        if format!("{:?}", app.window_state("main")?.unwrap().mode) == "FullScreen" {
            return Ok(());
        }
        app.wait(Duration::from_millis(100))?
    }
    Err("never in full screen".into())
}
