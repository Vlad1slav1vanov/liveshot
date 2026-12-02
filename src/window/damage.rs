use tiny_skia::{IntRect, Rect};

#[derive(Default)]
pub(super) struct Damage {
    pub full: bool,
    pub regions: Vec<IntRect>,
}

pub(super) fn pixel_bounds(rect: Rect, window: IntRect) -> Option<IntRect> {
    IntRect::from_ltrb(
        rect.left().floor() as i32,
        rect.top().floor() as i32,
        rect.right().ceil() as i32,
        rect.bottom().ceil() as i32,
    )?
    .intersect(&window)
}

pub(super) fn union(a: Rect, b: Rect) -> Rect {
    Rect::from_ltrb(
        a.left().min(b.left()),
        a.top().min(b.top()),
        a.right().max(b.right()),
        a.bottom().max(b.bottom()),
    )
    .expect("Valid union of viewport rectangles")
}

impl Damage {
    pub fn add(&mut self, rect: Option<IntRect>) {
        let Some(rect) = rect else { return };
        if self.regions.iter().any(|region| region.contains(&rect)) {
            return;
        }
        self.regions.retain(|region| !rect.contains(region));
        self.regions.push(rect);
    }

    pub fn add_difference(&mut self, rect: Option<IntRect>, other: Option<IntRect>) {
        let Some(rect) = rect else { return };
        let Some(overlap) = other.and_then(|other| rect.intersect(&other)) else {
            self.add(Some(rect));
            return;
        };
        let (left, top, right, bottom) = (rect.left(), rect.top(), rect.right(), rect.bottom());
        for (x0, y0, x1, y1) in [
            (left, top, right, overlap.top()),
            (left, overlap.bottom(), right, bottom),
            (left, overlap.top(), overlap.left(), overlap.bottom()),
            (overlap.right(), overlap.top(), right, overlap.bottom()),
        ] {
            self.add(IntRect::from_ltrb(x0, y0, x1, y1));
        }
    }

    pub fn prefer_full(&mut self, window: IntRect) {
        let area = |rect: &IntRect| u64::from(rect.width()) * u64::from(rect.height());
        if self.regions.iter().map(area).sum::<u64>() >= area(&window) * 3 / 4 {
            self.full = true;
            self.regions.clear();
        }
    }
}
