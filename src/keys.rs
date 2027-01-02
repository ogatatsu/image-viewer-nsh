//! The keys of the app's commands: what they are at first, and what the user
//! made of them.
use nsh_core::KeyEvent;
use nsh_core::keymap::{Key, Keystroke, Modifiers};
use nsh_core::platform::Os;
use std::collections::BTreeMap;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    MAPVK_VK_TO_CHAR, MAPVK_VSC_TO_VK_EX, MapVirtualKeyW,
};

/// Where a command's keys work.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Area {
    Everywhere,
    Shelf,
    Reader,
}
impl Area {
    fn meets(self, other: Area) -> bool {
        self == other || self == Area::Everywhere || other == Area::Everywhere
    }
}

macro_rules! actions {
    ($($action:ident $id:literal $area:ident $name:literal [$($key:literal),*];)*) => {
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
        pub enum Action { $($action),* }
        impl Action {
            pub const ALL: &[Action] = &[$(Action::$action),*];
            /// Its name in the settings file: never to change.
            pub fn id(self) -> &'static str {
                match self { $(Action::$action => $id),* }
            }
            pub fn area(self) -> Area {
                match self { $(Action::$action => Area::$area),* }
            }
            pub fn name(self) -> &'static str {
                match self { $(Action::$action => $name),* }
            }
            fn first(self) -> &'static [&'static str] {
                match self { $(Action::$action => &[$($key),*]),* }
            }
        }
    };
}
actions! {
    NewShelf "new-shelf" Everywhere "新しい本棚タブを開く" ["ctrl+t"];
    OpenFile "open-file" Everywhere "ファイルを開く" ["ctrl+o"];
    CloseTab "close-tab" Everywhere "タブを閉じる" ["ctrl+w"];
    ReopenTab "reopen-tab" Everywhere "閉じたタブを開き直す" ["ctrl+shift+t"];
    NextTab "next-tab" Everywhere "次のタブ" ["ctrl+tab"];
    PreviousTab "previous-tab" Everywhere "前のタブ" ["ctrl+shift+tab"];
    Shortcuts "shortcuts" Everywhere "ショートカットの設定を開く" ["ctrl+,"];
    Search "search" Shelf "検索" ["ctrl+f"];
    Rescan "rescan" Shelf "再読み込み" ["f5"];
    Details "details" Shelf "詳細を出す / 隠す" ["i"];
    ShelfFavorite "shelf-favorite" Shelf "お気に入りに追加 / 外す" ["b"];
    Toggle "choose" Shelf "1冊ずつ選ぶ / 外す" ["ctrl+space", "ctrl+enter"];
    ChooseAll "choose-all" Shelf "すべて選択" ["ctrl+a"];
    ShelfRename "shelf-rename" Shelf "名前を変更" ["f2"];
    ShelfMove "shelf-move" Shelf "別のフォルダへ移動" ["m"];
    ShelfDelete "shelf-delete" Shelf "ファイルを削除" ["delete"];
    Left "left" Reader "左へめくる" ["left"];
    Right "right" Reader "右へめくる" ["right"];
    Next "next" Reader "次のページ" ["space", "down", "pagedown"];
    Previous "previous" Reader "前のページ" ["shift+space", "up", "pageup"];
    First "first" Reader "最初のページ" ["home"];
    Last "last" Reader "最後のページ" ["end"];
    NextBook "next-book" Reader "次の本" ["n"];
    PreviousBook "previous-book" Reader "前の本" ["p"];
    Double "double" Reader "見開き / 単ページ" ["d"];
    Direction "direction" Reader "右開き / 左開き" ["r"];
    CoverAlone "cover-alone" Reader "表紙を1ページで表示" ["c"];
    BookFavorite "book-favorite" Reader "お気に入りに追加 / 外す" ["b"];
    DuplicateTab "duplicate-tab" Reader "タブを複製" ["ctrl+shift+d"];
    FullScreen "full-screen" Reader "全画面" ["f"];
    BookRename "book-rename" Reader "名前を変更" ["f2"];
    BookDelete "book-delete" Reader "ファイルを削除" ["delete"];
}

impl Action {
    /// Its name in a sentence, with where it works if another command has the
    /// same one there.
    pub fn quoted(self) -> String {
        let shared = Action::ALL.iter().any(|a| *a != self && a.name() == self.name());
        let place = match self.area() {
            Area::Shelf if shared => "本棚の",
            Area::Reader if shared => "読んでいるときの",
            _ => "",
        };
        format!("{place}「{}」", self.name())
    }
}

fn parse(key: &str) -> Option<Keystroke> {
    Keystroke::parse(key, Os::Windows).ok()
}
pub fn defaults(action: Action) -> Vec<Keystroke> {
    action.first().iter().filter_map(|k| parse(k)).collect()
}

/// The keys the user changed, by the command's [`Action::id`]. No keys at all
/// is a choice too.
pub type Changes = BTreeMap<String, Vec<String>>;

/// The keys of `action`. What a settings file says that cannot be a key of it
/// is left out.
pub fn of(changes: &Changes, action: Action) -> Vec<Keystroke> {
    let Some(keys) = changes.get(action.id()) else {
        // A command newer than the settings leaves others the keys they were
        // given before.
        let mut keys = defaults(action);
        keys.retain(|key| {
            !Action::ALL.iter().any(|a| {
                *a != action
                    && a.area().meets(action.area())
                    && changes.get(a.id()).is_some_and(|c| c.iter().any(|k| parse(k) == Some(*key)))
            })
        });
        return keys;
    };
    let mut known = vec![];
    for key in keys.iter().filter_map(|k| parse(k)) {
        if refused(action, key).is_none() && !known.contains(&key) {
            known.push(key)
        }
    }
    known
}
pub fn set(changes: &mut Changes, action: Action, keys: &[Keystroke]) {
    if keys == defaults(action) {
        changes.remove(action.id());
    } else {
        changes.insert(action.id().into(), keys.iter().map(|k| k.to_string()).collect());
    }
}
/// The other commands `key` runs where `action` works.
pub fn users(changes: &Changes, action: Action, key: Keystroke) -> Vec<Action> {
    let mut all = Action::ALL.to_vec();
    all.retain(|a| *a != action && a.area().meets(action.area()) && of(changes, *a).contains(&key));
    all
}
/// The keys of full screen that work on the shelf too: those that do nothing
/// else there.
pub fn full_on_shelf(changes: &Changes) -> Vec<Keystroke> {
    let mut keys = of(changes, Action::FullScreen);
    keys.retain(|key| {
        refused(Action::ShelfDelete, *key).is_none()
            && Action::ALL
                .iter()
                .all(|a| a.area() == Area::Reader || !of(changes, *a).contains(key))
    });
    keys
}
/// Gives `key` to `action`, and takes it from those that had it.
pub fn give(changes: &mut Changes, action: Action, key: Keystroke) {
    for other in users(changes, action, key) {
        let mut keys = of(changes, other);
        keys.retain(|k| *k != key);
        set(changes, other, &keys)
    }
    let mut keys = of(changes, action);
    if !keys.contains(&key) {
        keys.push(key);
        set(changes, action, &keys)
    }
}
/// Gives `action` its first keys again, but those others have by now, which
/// come back with who has them.
pub fn reset(changes: &mut Changes, action: Action) -> Vec<(Keystroke, Action)> {
    let mut taken = vec![];
    let mut keys = defaults(action);
    keys.retain(|key| match users(changes, action, *key).first() {
        Some(user) => {
            taken.push((*key, *user));
            false
        }
        None => true,
    });
    set(changes, action, &keys);
    taken
}

/// Why `key` cannot be one of `action`, if so.
pub fn refused(action: Action, key: Keystroke) -> Option<String> {
    let m = key.modifiers;
    let label = label(key);
    let system = key.reserved(Os::Windows).is_some()
        || m.cmd
        || key.key == Key::Escape
        // The window's menu, and a button's or a cover's.
        || (m.alt && !m.ctrl && key.key == Key::Char(' '))
        || (m.shift && !m.ctrl && !m.alt && key.key == Key::F(10))
        || (key.key == Key::Tab && !m.ctrl)
        || (key.key == Key::Tab && m.alt);
    if system {
        return Some(format!(
            "{label} は、Windowsやアプリの決まった操作に使うため割り当てられません。"
        ));
    }
    let moves = matches!(
        key.key,
        Key::Left
            | Key::Right
            | Key::Up
            | Key::Down
            | Key::Home
            | Key::End
            | Key::PageUp
            | Key::PageDown
    );
    let presses = matches!(key.key, Key::Enter | Key::Char(' ')) && !m.ctrl;
    (action.area() != Area::Reader && !m.alt && (moves || presses)).then(|| {
        format!("{label} は、本棚で本を移動したり開いたりするキーのため割り当てられません。")
    })
}

/// The keys whose character depends on the keyboard: where they are (their
/// DOM code) and their scan code.
const PLACES: &[(&str, u32)] = &[
    ("Minus", 0x0C),
    ("Equal", 0x0D),
    ("BracketLeft", 0x1A),
    ("BracketRight", 0x1B),
    ("Semicolon", 0x27),
    ("Quote", 0x28),
    ("Backquote", 0x29),
    ("Backslash", 0x2B),
    ("Comma", 0x33),
    ("Period", 0x34),
    ("Slash", 0x35),
    ("IntlRo", 0x73),
    ("IntlYen", 0x7D),
];

/// What a key pressed to be recorded is.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Pressed {
    Key(Keystroke),
    /// Shift, Ctrl or Alt by itself: more is to come.
    Held,
    /// One no command can have.
    Unknown,
}
/// The keystroke Windows will match when the same keys are pressed again. It
/// goes by the virtual key, which on a Japanese keyboard is not where a US
/// one has it.
pub fn pressed(e: &KeyEvent) -> Pressed {
    if matches!(e.key.as_ref(), "Shift" | "Control" | "Alt" | "AltGraph" | "Meta") {
        return Pressed::Held;
    }
    let one = |s: &str| {
        let mut chars = s.chars();
        chars.next().filter(|c| chars.next().is_none() && c.is_ascii_alphanumeric())
    };
    let place = PLACES.iter().find(|(code, _)| *code == e.code.as_ref());
    let letter = one(&e.key).filter(|c| c.is_ascii_alphabetic());
    let coded = ["Key", "Digit"].iter().find_map(|p| one(e.code.strip_prefix(p)?));
    let key = if let Some(c) = letter.or(coded) {
        Some(Key::Char(c.to_ascii_lowercase()))
    } else if let Some((_, scan)) = place {
        // SAFETY: a plain call.
        let vk = unsafe { MapVirtualKeyW(*scan, MAPVK_VSC_TO_VK_EX) };
        u16::try_from(vk).ok().and_then(Key::from_virtual_key)
    } else if e.key.as_ref() == " " {
        Some(Key::Char(' '))
    } else {
        parse(&e.key).map(|k| k.key)
    };
    let m = e.modifiers;
    let modifiers =
        Modifiers { ctrl: m.ctrl, alt: m.alt, shift: m.shift, cmd: m.cmd, alt_graph: false };
    key.map_or(Pressed::Unknown, |key| Pressed::Key(Keystroke { modifiers, key }))
}

/// A keystroke as this keyboard has it printed.
pub fn label(key: Keystroke) -> String {
    let text = key.label(Os::Windows, false);
    let Key::Char(c) = key.key else { return text };
    if c.is_ascii_alphanumeric() || c == ' ' {
        return text;
    }
    // SAFETY: a plain call.
    let printed = key
        .key
        .virtual_key()
        .map(|vk| unsafe { MapVirtualKeyW(vk.into(), MAPVK_VK_TO_CHAR) })
        .and_then(char::from_u32)
        .filter(char::is_ascii_graphic)
        .unwrap_or(c);
    let held = text.strip_suffix(c).unwrap_or_default();
    format!("{held}{printed}")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(text: &str) -> Keystroke {
        parse(text).unwrap()
    }
    #[test]
    fn the_first_keys_can_all_be_had_and_meet_no_other() {
        let none = Changes::new();
        for &action in Action::ALL {
            assert_eq!(of(&none, action).len(), action.first().len(), "{action:?}");
            for key in of(&none, action) {
                assert_eq!(refused(action, key), None);
                assert_eq!(users(&none, action, key), [], "{action:?} {key}");
                assert_eq!(parse(&key.to_string()), Some(key));
            }
        }
        let mut ids: Vec<_> = Action::ALL.iter().map(|a| a.id()).collect();
        ids.sort();
        ids.dedup();
        assert_eq!(ids.len(), Action::ALL.len());
    }
    #[test]
    fn commands_of_one_name_say_where_they_work() {
        let all: std::collections::HashSet<_> = Action::ALL.iter().map(|a| a.quoted()).collect();
        assert_eq!(all.len(), Action::ALL.len());
        assert_eq!(Action::ShelfDelete.quoted(), "本棚の「ファイルを削除」");
        assert_eq!(Action::Double.quoted(), "「見開き / 単ページ」");
    }
    #[test]
    fn a_key_given_leaves_the_command_that_had_it() {
        let mut c = Changes::new();
        // The shelf and a book have a B each.
        assert_eq!(users(&c, Action::Double, key("b")), [Action::BookFavorite]);
        assert_eq!(users(&c, Action::NewShelf, key("b")).len(), 2);
        give(&mut c, Action::Double, key("b"));
        assert_eq!(of(&c, Action::Double), [key("d"), key("b")]);
        assert_eq!(of(&c, Action::BookFavorite), []);
        assert_eq!(of(&c, Action::ShelfFavorite), [key("b")]);
        // B is another's now, and comes back once it is free.
        assert_eq!(reset(&mut c, Action::BookFavorite), [(key("b"), Action::Double)]);
        assert_eq!(reset(&mut c, Action::Double), []);
        assert_eq!(reset(&mut c, Action::BookFavorite), []);
        assert!(c.is_empty());
    }
    #[test]
    fn the_shelf_has_the_keys_of_full_screen_it_does_not_use() {
        let mut c = Changes::new();
        assert_eq!(full_on_shelf(&c), [key("f")]);
        give(&mut c, Action::FullScreen, key("enter"));
        assert_eq!(full_on_shelf(&c), [key("f")]);
        give(&mut c, Action::Details, key("f"));
        assert_eq!(full_on_shelf(&c), []);
    }
    #[test]
    fn keys_with_a_fixed_use_are_refused() {
        for text in ["f11", "alt+f4", "escape", "cmd+e", "tab", "alt+space"] {
            assert!(refused(Action::Double, key(text)).is_some(), "{text}");
        }
        for text in ["left", "ctrl+home", "enter", "shift+space"] {
            assert!(refused(Action::Search, key(text)).is_some(), "{text}");
            assert!(refused(Action::NewShelf, key(text)).is_some(), "{text}");
            assert_eq!(refused(Action::Next, key(text)), None, "{text}");
        }
    }
    #[test]
    fn a_settings_file_with_nonsense_keeps_the_rest() {
        let text = r#"{"double": ["f11", "x", "what", "x"], "gone": ["y"], "direction": []}"#;
        let c: Changes = serde_json::from_str(text).unwrap();
        assert_eq!(of(&c, Action::Double), [key("x")]);
        assert_eq!(of(&c, Action::Direction), []);
        assert_eq!(of(&c, Action::Next).len(), 3);
    }
}
