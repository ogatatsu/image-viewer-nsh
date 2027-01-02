//! File name order as people count: `2.jpg` before `10.jpg`.
use std::cmp::Ordering;

/// Compares digit runs by value and everything else without case.
pub fn compare(a: &str, b: &str) -> Ordering {
    let (mut x, mut y) = (a.chars().peekable(), b.chars().peekable());
    loop {
        match (x.peek().copied(), y.peek().copied()) {
            (None, None) => return a.cmp(b),
            (None, _) => return Ordering::Less,
            (_, None) => return Ordering::Greater,
            (Some(c), Some(d)) if digit(c).is_some() && digit(d).is_some() => {
                let (m, n) = (number(&mut x), number(&mut y));
                // Without leading zeros the longer number is the larger one.
                let order = m.len().cmp(&n.len()).then_with(|| m.cmp(&n));
                if order != Ordering::Equal {
                    return order;
                }
            }
            (Some(c), Some(d)) => {
                // Folders before the files whose names they start.
                let key = |c: char| if c == '/' { '\0' } else { fold(c) };
                let order = key(c).cmp(&key(d));
                if order != Ordering::Equal {
                    return order;
                }
                x.next();
                y.next();
            }
        }
    }
}
/// A full-width digit counts as its ASCII one here too: by its own code it
/// would come after kana and kanji while its value puts it before `2`, and
/// sorting panics on an order that contradicts itself.
fn fold(c: char) -> char {
    if let Some(d) = digit(c) {
        return (b'0' + d) as char;
    }
    c.to_lowercase().next().unwrap_or(c)
}
/// ASCII and full-width digits (`第１０巻`).
fn digit(c: char) -> Option<u8> {
    match c {
        '0'..='9' => Some(c as u8 - b'0'),
        '０'..='９' => Some((c as u32 - '０' as u32) as u8),
        _ => None,
    }
}
fn number(chars: &mut std::iter::Peekable<std::str::Chars>) -> Vec<u8> {
    let mut out = vec![];
    while let Some(d) = chars.peek().copied().and_then(digit) {
        if d != 0 || !out.is_empty() {
            out.push(d);
        }
        chars.next();
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    fn sorted(mut names: Vec<&str>) -> Vec<&str> {
        names.sort_by(|a, b| compare(a, b));
        names
    }
    #[test]
    fn numbers_sort_by_value() {
        assert_eq!(
            sorted(vec!["p10.jpg", "p2.jpg", "P1.jpg", "p010b.jpg"]),
            ["P1.jpg", "p2.jpg", "p10.jpg", "p010b.jpg"]
        );
    }
    #[test]
    fn full_width_digits_and_folders() {
        assert_eq!(sorted(vec!["第１０巻", "第2巻", "第１巻"]), ["第１巻", "第2巻", "第１０巻"]);
        assert_eq!(
            sorted(vec!["a b/1.jpg", "a/2.jpg", "a/1.jpg"]),
            ["a/1.jpg", "a/2.jpg", "a b/1.jpg"]
        );
    }
    #[test]
    fn digits_of_both_widths_and_kanji_have_one_order() {
        assert_eq!(
            sorted(vec!["第一巻", "第１巻", "第2巻", "あ", "３月", "10話"]),
            ["３月", "10話", "あ", "第１巻", "第2巻", "第一巻"]
        );
        let names = [
            "1",
            "１",
            "01",
            "2",
            "２",
            "10",
            "１０",
            "あ",
            "一",
            "a",
            "A",
            "a/1",
            "a１",
            "a2",
            "aあ",
            "第１巻",
            "第2巻",
            "第一巻",
            "第",
            "",
            "-1",
            "～１",
        ];
        for a in names {
            for b in names {
                assert_eq!(compare(a, b), compare(b, a).reverse(), "{a} {b}");
                for c in names {
                    if compare(a, b).is_lt() && compare(b, c).is_lt() {
                        assert!(compare(a, c).is_lt(), "{a} < {b} < {c}");
                    }
                }
            }
        }
    }
    #[test]
    fn long_numbers_do_not_overflow() {
        assert_eq!(
            compare("99999999999999999999999998", "99999999999999999999999999"),
            Ordering::Less
        );
    }
}
