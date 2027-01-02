//! Cuts a title that is too long for its place so that its volume stays:
//! the books of a series differ in nothing else.
use std::ops::Range;

/// `name` as it shows on `lines` lines of `width`: whole where it fits, or
/// cut around its volume. One with no volume is left to the text itself.
/// `measure` is the width of a character.
pub fn fit(name: &str, width: f32, lines: usize, measure: impl Fn(char) -> f32) -> String {
    let fits = |text: &str| rows(text, width, &measure) <= lines;
    if fits(name) {
        return name.into();
    }
    let Some(volume) = volume(name) else { return name.into() };
    // The longest start of it, of at least `least` characters, before `tail`.
    let starts: Vec<usize> = name.char_indices().map(|(i, _)| i).chain([name.len()]).collect();
    let longest = |least: usize, until: usize, tail: &str| {
        let until = starts.partition_point(|i| *i <= until);
        starts[..until].iter().enumerate().skip(least).rev().find_map(|(_, i)| {
            let text = format!("{}…{tail}", name[..*i].trim_end());
            fits(&text).then_some(text)
        })
    };
    // The start may have the volume already.
    let shown = longest(starts.partition_point(|i| *i < volume.end), name.len(), "");
    let short = &name[volume.clone()];
    let more = if volume.end < name.len() { "…" } else { "" };
    shown
        .or_else(|| longest(4, volume.start, &name[volume.start..]))
        .or_else(|| longest(2, volume.start, &format!("{short}{more}")))
        .or_else(|| longest(0, volume.start, short))
        .unwrap_or_else(|| name.into())
}

/// How many lines the text takes. Lines break between any two characters
/// but within words of Latin letters, and one that is not the last may
/// come out a character short: punctuation does not start a line.
fn rows(text: &str, width: f32, measure: &impl Fn(char) -> f32) -> usize {
    let whole: f32 = text.chars().map(measure).sum();
    if whole <= width {
        return 1;
    }
    let room = width - measure('巻');
    let (mut rows, mut line, mut word) = (1, 0f32, 0f32);
    for c in text.chars() {
        let w = measure(c);
        word = if c.is_ascii_graphic() { word + w } else { 0. };
        line += w;
        if line > room {
            rows += 1;
            line = if word > 0. && word <= room { word } else { w }
        }
    }
    rows
}

/// Where the title says which volume it is: 「第12巻」, "v03", or else the last
/// number outside of brackets.
fn volume(name: &str) -> Option<Range<usize>> {
    let chars: Vec<(usize, char)> = name.char_indices().collect();
    let digit = |c: char| c.is_ascii_digit() || ('０'..='９').contains(&c);
    let at = |i: usize| chars.get(i).map_or(name.len(), |c| c.0);
    let (mut counted, mut lettered, mut plain) = (None, None, None);
    let (mut i, mut depth) = (0, 0i32);
    while i < chars.len() {
        let c = chars[i].1;
        match c {
            '(' | '[' | '（' | '［' | '【' => depth += 1,
            ')' | ']' | '）' | '］' | '】' => depth -= 1,
            _ => {}
        }
        if !digit(c) {
            i += 1;
            continue;
        }
        let from = i;
        // "1-3" and "1.5" are one number.
        while i < chars.len()
            && (digit(chars[i].1)
                || "-.~〜～".contains(chars[i].1) && chars.get(i + 1).is_some_and(|c| digit(c.1)))
        {
            i += 1
        }
        let before = |n: usize| from.checked_sub(n).map(|i| chars[i].1);
        let start = if before(1) == Some('第') { from - 1 } else { from };
        if chars.get(i).is_some_and(|c| "巻話集号部章".contains(c.1)) {
            counted = Some(at(start)..at(i + 1))
        } else if start < from {
            counted = Some(at(start)..at(i))
        } else if matches!(before(1), Some('v' | 'V'))
            && !before(2).is_some_and(|c| c.is_ascii_alphabetic())
        {
            lettered = Some(at(from - 1)..at(i))
        } else if depth <= 0 {
            plain = Some(at(from)..at(i))
        }
    }
    counted.or(lettered).or(plain)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn wide(c: char) -> f32 {
        if c.is_ascii() { 0.5 } else { 1. }
    }
    #[test]
    fn finds_the_volume() {
        for (name, found) in [
            ("星降る街の物語 第11巻", "第11巻"),
            ("[作者] 題名 第０３巻 (特装版) [2024]", "第０３巻"),
            ("題名 1-3巻", "1-3巻"),
            ("Title v03 (2019)", "v03"),
            ("20世紀の話 05", "05"),
            ("題名 12 (DL版 2)", "12"),
        ] {
            assert_eq!(volume(name).map(|r| &name[r]), Some(found), "{name}");
        }
        assert_eq!(volume("題名だけの本"), None);
    }
    #[test]
    fn a_cut_title_keeps_its_volume() {
        assert_eq!(fit("星降る街 第1巻", 20., 1, wide), "星降る街 第1巻");
        assert_eq!(fit("星降る街の物語 第11巻", 7., 1, wide), "星降る…第11巻");
        assert_eq!(fit("[作者] 長い長い題名 第02巻 (特装版)", 7., 1, wide), "[作…第02巻…");
        assert_eq!(fit("第3巻 とても長い副題のある本", 8., 1, wide), "第3巻 とても長…");
        assert_eq!(fit("数のないとても長い題名", 5., 1, wide), "数のないとても長い題名");
        let long = |n| {
            format!("[作者名] とても長い題名の漫画がどのように見えるかを試す本 第{n}巻 (特装版)")
        };
        let (a, b) = (fit(&long("01"), 15., 2, wide), fit(&long("11"), 15., 2, wide));
        assert!(a.ends_with("…第01巻 (特装版)") && b.ends_with("…第11巻 (特装版)"), "{a} {b}");
        // The start is as long as the two lines allow.
        assert!(a.chars().map(wide).sum::<f32>() > 26., "{a}");
    }
}
