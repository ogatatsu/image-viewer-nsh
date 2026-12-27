//! Which pages show together, and where.

/// A page's proportions, `None` until its header was read, and zeros when
/// that did not say.
pub type Size = Option<(u32, u32)>;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Spread {
    /// The page read first.
    pub first: usize,
    pub second: Option<usize>,
}
impl Spread {
    pub fn pages(self) -> impl Iterator<Item = usize> {
        std::iter::once(self.first).chain(self.second)
    }
    pub fn contains(self, page: usize) -> bool {
        self.first == page || self.second == Some(page)
    }
    pub fn last(self) -> usize {
        self.second.unwrap_or(self.first)
    }
}

fn wide(size: Size) -> bool {
    size.is_some_and(|(w, h)| w > h)
}

/// Pairs the pages of a book. A picture wider than tall is a spread already
/// and stays alone; `cover_alone` keeps the first page alone too, so the
/// pages after it meet the partner they had on paper.
pub fn pair(sizes: &[Size], double: bool, cover_alone: bool) -> Vec<Spread> {
    let mut out = Vec::with_capacity(sizes.len());
    let mut i = 0;
    while i < sizes.len() {
        let alone = !double
            || (i == 0 && cover_alone)
            || wide(sizes[i])
            || i + 1 == sizes.len()
            || wide(sizes[i + 1]);
        out.push(Spread {
            first: i,
            second: (!alone).then_some(i + 1),
        });
        i += if alone { 1 } else { 2 };
    }
    out
}

/// Where a page is drawn, in device pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Place {
    pub page: usize,
    pub x: u32,
    pub y: u32,
    pub w: u32,
    pub h: u32,
}

/// Fits a spread's pages in `area` at one height, touching at the spine.
/// `rtl` puts the page read first on the right.
pub fn place(spread: Spread, sizes: &[Size], area: (u32, u32), rtl: bool) -> Vec<Place> {
    let aspect = |page: usize| match sizes.get(page).copied().flatten() {
        Some((w, h)) if w > 0 && h > 0 => w as f64 / h as f64,
        // Most manga pages, until the page's own proportions are known.
        _ => 0.7,
    };
    let mut pages: Vec<usize> = spread.pages().collect();
    if rtl {
        pages.reverse();
    }
    let total: f64 = pages.iter().map(|p| aspect(*p)).sum();
    let height = (area.1 as f64).min(area.0 as f64 / total).max(1.);
    let widths: Vec<u32> = pages
        .iter()
        .map(|p| ((height * aspect(*p)).round() as u32).max(1))
        .collect();
    let h = height.round() as u32;
    let mut x = area.0.saturating_sub(widths.iter().sum()) / 2;
    let y = area.1.saturating_sub(h) / 2;
    pages
        .into_iter()
        .zip(widths)
        .map(|(page, w)| {
            let place = Place { page, x, y, w, h };
            x += w;
            place
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    const TALL: Size = Some((700, 1000));
    const WIDE: Size = Some((1400, 1000));
    fn shape(sizes: &[Size], double: bool, cover: bool) -> Vec<Vec<usize>> {
        pair(sizes, double, cover)
            .into_iter()
            .map(|s| s.pages().collect())
            .collect()
    }
    #[test]
    fn cover_alone_shifts_the_pairs() {
        assert_eq!(shape(&[TALL; 5], true, true), [vec![0], vec![1, 2], vec![3, 4]]);
        assert_eq!(shape(&[TALL; 5], true, false), [vec![0, 1], vec![2, 3], vec![4]]);
    }
    #[test]
    fn wide_pages_and_single_mode_stay_alone() {
        assert_eq!(
            shape(&[TALL, TALL, WIDE, TALL, TALL], true, true),
            [vec![0], vec![1], vec![2], vec![3, 4]]
        );
        assert_eq!(shape(&[TALL; 3], false, true), [vec![0], vec![1], vec![2]]);
        assert!(shape(&[], true, true).is_empty());
    }
    #[test]
    fn right_to_left_puts_the_first_page_on_the_right() {
        let s = Spread { first: 1, second: Some(2) };
        let p = place(s, &[TALL; 3], (2000, 1000), true);
        assert_eq!((p[0].page, p[0].x, p[0].w), (2, 300, 700));
        assert_eq!((p[1].page, p[1].x, p[1].h), (1, 1000, 1000));
        let p = place(s, &[TALL; 3], (700, 1000), false);
        assert_eq!((p[0].page, p[0].x, p[0].y, p[0].w, p[0].h), (1, 0, 250, 350, 500));
    }
}
