//! Names for books: what of a file's name the user gives, and what can be one.
use super::archive;
use super::moving::PART;

/// Characters no file name has on Windows.
const FORBIDDEN: &str = r#"\/:*?"<>|"#;

/// Splits a file's name into what the user calls the book and the end that
/// tells what it is: `.zip`, or `.part1.rar` of a split RAR. A folder's name
/// has no such end.
pub fn split(name: &str, is_folder: bool) -> (&str, &str) {
    if is_folder {
        return (name, "");
    }
    // Of the same length: only ASCII is made small.
    let lower = name.to_ascii_lowercase();
    let at = match archive::part(&lower) {
        Some((base, _)) if !base.is_empty() => base.len(),
        _ => name.rfind('.').filter(|at| *at > 0).unwrap_or(name.len()),
    };
    name.split_at(at)
}

/// The whole name of a file called `title` by the user, or why there cannot be
/// one. Whether another has it is not looked at.
pub fn whole(title: &str, suffix: &str, is_folder: bool) -> Result<String, &'static str> {
    // As Explorer has it. The system would drop those at the very end by itself.
    let mut title = title.trim_matches(' ');
    if is_folder {
        title = title.trim_end_matches(['.', ' '])
    }
    if title.is_empty() {
        return Err("名前を入力してください。");
    }
    if title.contains(|c: char| c.is_control()) {
        return Err("改行やタブなどの文字は使えません。");
    }
    if title.contains(|c| FORBIDDEN.contains(c)) {
        return Err(r#"次の文字は使えません: \ / : * ? " < > |"#);
    }
    let name = format!("{title}{suffix}");
    if is_device(&name) {
        return Err("Windowsが使う名前のため、使えません。");
    }
    if name.encode_utf16().count() > 255 {
        return Err("名前が長すぎます。");
    }
    if name.to_lowercase().ends_with(PART) || name.eq_ignore_ascii_case("$RECYCLE.BIN") {
        return Err("このアプリやWindowsが使う名前のため、使えません。");
    }
    // It would pass for a part of a split RAR.
    if split(&name, is_folder) != (title, suffix) {
        return Err("名前の最後に、分割RARの番号（.part1 など）は付けられません。");
    }
    Ok(name)
}
/// Whether the system has a device of that name, whatever its extension.
fn is_device(name: &str) -> bool {
    let first = name.split('.').next().unwrap_or(name).trim_end().to_uppercase();
    if matches!(first.as_str(), "CON" | "PRN" | "AUX" | "NUL") {
        return true;
    }
    let number = first.strip_prefix("COM").or_else(|| first.strip_prefix("LPT"));
    number.is_some_and(|n| {
        matches!(n, "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³")
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_name_splits_into_title_and_kind() {
        for (name, title, suffix) in [
            ("本 1.zip", "本 1", ".zip"),
            ("Vol.1.CBZ", "Vol.1", ".CBZ"),
            ("本.Part01.RAR", "本", ".Part01.RAR"),
            ("本.r00", "本", ".r00"),
            (".part1.rar", ".part1", ".rar"),
            ("本", "本", ""),
            (".zip", ".zip", ""),
        ] {
            assert_eq!(split(name, false), (title, suffix), "{name}");
        }
        assert_eq!(split("Vol.1", true), ("Vol.1", ""));
    }
    #[test]
    fn only_what_windows_takes_is_a_name() {
        assert_eq!(whole(" 新しい本. ", ".zip", false).as_deref(), Ok("新しい本..zip"));
        assert_eq!(whole("新しい本. ", "", true).as_deref(), Ok("新しい本"));
        assert_eq!(whole("第1巻", ".part1.rar", false).as_deref(), Ok("第1巻.part1.rar"));
        assert_eq!(whole("CONAN", ".zip", false).as_deref(), Ok("CONAN.zip"));
        assert_eq!(whole("Vol.2", "", true).as_deref(), Ok("Vol.2"));
        for title in
            ["", "  ", "a/b", "a\\b", "何?", "a\tb", "con", "LPT1.x", "com¹", &"長".repeat(252)]
        {
            assert!(whole(title, ".zip", false).is_err(), "{title}");
        }
        for title in ["...", "a.viewer-part", "$recycle.bin", "nul"] {
            assert!(whole(title, "", true).is_err(), "{title}");
        }
        assert!(whole(&"長".repeat(251), ".zip", false).is_ok());
        // A RAR that would not be on the shelf any more, or among another's.
        assert!(whole("本.part2", ".rar", false).is_err());
    }
}
