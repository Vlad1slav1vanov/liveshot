use tiny_skia::Rect;

/// Place panels and popovers using the same physical rectangles as picking.
/// If none of the preferred anchors fit, try the free strips beside each obstacle.
pub(in crate::window) fn place(
    window: Rect,
    size: (f32, f32),
    preferred: &[(f32, f32)],
    avoid: &[Rect],
    gap: f32,
) -> Option<Rect> {
    let (w, h) = (size.0.round(), size.1.round());
    let right = window.width() - w;
    let bottom = window.height() - h;
    if right < 0. || bottom < 0. {
        return None;
    }
    let at = |x: f32, y: f32| {
        Rect::from_xywh(
            x.round().clamp(0., right),
            y.round().clamp(0., bottom),
            w,
            h,
        )
    };
    let room = |bounds: Rect| {
        avoid.iter().all(|other| {
            bounds.right() + gap <= other.left()
                || bounds.left() >= other.right() + gap
                || bounds.bottom() + gap <= other.top()
                || bounds.top() >= other.bottom() + gap
        })
    };
    for &(x, y) in preferred {
        if let Some(bounds) = at(x, y)
            && room(bounds)
        {
            return Some(bounds);
        }
    }
    let &(x, y) = preferred.first()?;
    let edges = |r: &Rect| [r.left() - w - gap, r.right() + gap];
    let rows = |r: &Rect| [r.top() - h - gap, r.bottom() + gap];
    let mut best = None;
    let mut distance = f32::INFINITY;
    for left in [x, 0., right]
        .into_iter()
        .chain(avoid.iter().flat_map(edges))
    {
        for top in [y, 0., bottom]
            .into_iter()
            .chain(avoid.iter().flat_map(rows))
        {
            let Some(rect) = at(left, top) else { continue };
            let delta = (rect.left() - x).abs() + (rect.top() - y).abs();
            if delta < distance && room(rect) {
                best = Some(rect);
                distance = delta;
            }
        }
    }
    best
}
