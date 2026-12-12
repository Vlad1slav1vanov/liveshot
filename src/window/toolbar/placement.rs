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

/// Pick one position for the whole stack, including the tallest menu.
/// The row sits at the end nearest the selection when the stack opens upward.
pub(super) fn place_stack(
    window: Rect,
    selection: Rect,
    drag_origin: Option<Rect>,
    size: (f32, f32),
    avoid: &[Rect],
    scale: f32,
) -> Option<(Rect, bool)> {
    let (width, height) = (size.0.round(), size.1.round());
    let gap = (10. * scale).ceil();
    let x = selection.right() - width;
    let above = selection.top() - gap - height;
    let below = selection.bottom() + gap;
    let fits_below = |r: Rect| r.bottom() + gap + height <= window.height();
    let keep_above = drag_origin
        .is_some_and(|start| !fits_below(start) && start.top() >= gap + height && above >= 0.);

    let inside = (x, selection.bottom() - gap - height);
    let below_first = fits_below(selection) && !keep_above;
    // A badge close to the top edge may leave room beside it, but not above it.
    if !below_first
        && above >= 0.
        && let Some(strip) = Rect::from_xywh(0., 0., window.width(), above + height)
        && let Some(bounds) = place(strip, size, &[(x, above)], avoid, 2. * scale)
    {
        return Some((bounds, true));
    }
    let preferred = if below_first {
        (x, below)
    } else if selection.right() + gap + width <= window.width() {
        (selection.right() + gap, selection.bottom() - height)
    } else if selection.left() >= width + gap {
        (selection.left() - gap - width, selection.bottom() - height)
    } else {
        inside
    };
    let candidates = [preferred, inside, (x, selection.top() + gap)];
    let bounds = place(window, size, &candidates, avoid, 2. * scale)
        .or_else(|| place(window, size, &candidates, avoid, 1.))?;
    let opens_up = bounds.bottom() <= selection.top()
        || (bounds.top() < selection.bottom() && selection.bottom() > window.height() / 2.);
    Some((bounds, opens_up))
}

/// On short displays a handle can split the only free column in two.
/// Keep both parts aligned, leaving the space between them available for resizing.
pub(super) fn split_stack(
    window: Rect,
    selection: Rect,
    width: f32,
    row_height: f32,
    avoid: &[Rect],
    scale: f32,
) -> Option<(Rect, Rect)> {
    let right = window.width() - width;
    let x = (selection.right() - width).round().clamp(0., right);
    let above = selection.bottom() > window.height() / 2.;
    let gap = (4. * scale).round();
    for left in [x, 0., right] {
        let blocked: Vec<_> = avoid
            .iter()
            .filter(|r| r.right() >= left && r.left() <= left + width)
            .collect();
        let free = |top: f32, height: f32| {
            top >= 0.
                && top + height <= window.height()
                && blocked
                    .iter()
                    .all(|r| top > r.bottom() || top + height < r.top())
        };
        let starts = |height: f32| {
            [0., window.height() - height].into_iter().chain(
                blocked
                    .iter()
                    .flat_map(move |r| [r.bottom().floor() + 1., (r.top() - height).ceil() - 1.]),
            )
        };
        for menu_height in [92., 76.] {
            let h = (menu_height * scale).round();
            let mut best = None;
            let mut distance = f32::INFINITY;
            for y in starts(row_height).filter(|y| free(*y, row_height)) {
                let below = y + row_height + gap;
                let over = y - h - gap;
                for top in [below, over].into_iter().chain(starts(h)) {
                    if (top > over && top < below) || !free(top, h) {
                        continue;
                    }
                    let opening_up = top < y;
                    let anchor = if opening_up {
                        selection.top() - row_height
                    } else {
                        selection.bottom()
                    };
                    let score = (anchor - y).abs()
                        + (top - y).abs()
                        + if opening_up != above { row_height } else { 0. };
                    if score < distance {
                        best = Some((
                            Rect::from_xywh(left, y, width, row_height)?,
                            Rect::from_xywh(left, top, width, h)?,
                        ));
                        distance = score;
                    }
                }
            }
            if best.is_some() {
                return best;
            }
        }
    }
    None
}
