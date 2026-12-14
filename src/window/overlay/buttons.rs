use super::{Action, Fonts, Group, LIGHT, Patch, Point, outline, rgb};
use crate::{editor::EditAction, window::toolbar::Button};
use tiny_skia::{Color, Pixmap, Rect};

pub(super) fn ink(dark: bool) -> [u8; 3] {
    if dark { LIGHT } else { [24, 36, 53] }
}

pub(super) fn panel_bounds(r: Rect, scale: f32) -> Rect {
    let extra = (6. * scale).ceil() + 1.;
    Rect::from_ltrb(
        r.left() - extra,
        r.top() - extra,
        r.right() + extra,
        r.bottom() + extra,
    )
    .unwrap_or(r)
}

pub(super) fn paint_panel(patch: &mut Patch<'_>, r: Rect, scale: f32, dark: bool) {
    if !patch.intersects(panel_bounds(r, scale)) {
        return;
    }
    for (spread, opacity) in [(3., 22), (1., 34)] {
        let d = spread * scale;
        if let Some(shadow) = Rect::from_ltrb(
            r.left() - d,
            r.top() - d + 2. * scale,
            r.right() + d,
            r.bottom() + d + 2. * scale,
        ) {
            patch.rounded_rect(shadow, 8. * scale + d, Color::from_rgba8(0, 7, 22, opacity));
        }
    }
    let (stroke, bg) = if dark {
        ([76, 87, 105], [29, 36, 47])
    } else {
        ([181, 191, 207], [249, 250, 253])
    };
    patch.rounded_rect(r, 8. * scale, rgb(stroke));
    if let Some(inner) = r.inset(1., 1.) {
        patch.rounded_rect(inner, 8. * scale - 1., rgb(bg));
    }
}

pub(super) fn center_text(
    patch: &mut Patch<'_>,
    fonts: &mut Fonts,
    r: Rect,
    text: &str,
    size: f32,
    color: [u8; 3],
    semibold: bool,
) {
    if !text.is_empty()
        && let Some(clip) = patch.local_bounds(Some(r))
    {
        let layout = if semibold {
            fonts.heading_layout(text, size)
        } else {
            fonts.line_layout(text, size)
        };
        let width = layout.caret_x(text.len());
        let x = (r.left() + (r.width() - width) * 0.5).round() - patch.bounds.left() as f32;
        let y = (r.top() + (r.height() - 1.25 * size) * 0.5).round() - patch.bounds.top() as f32;
        fonts.draw_layout(
            &mut patch.pixels,
            Point::new(x, y),
            &layout,
            color,
            Some(clip),
        );
    }
}

pub(super) fn focus_ring(patch: &mut Patch<'_>, r: Rect, scale: f32, dark: bool) {
    let border = if dark { [182, 222, 255] } else { [20, 77, 172] };
    for edge in outline(r, (2. * scale).round().max(1.)) {
        patch.fill(edge, rgb(border));
    }
}

pub(super) fn paint_toolbar_button(
    patch: &mut Patch<'_>,
    fonts: &mut Fonts,
    button: Button,
    icon: Option<&Pixmap>,
    scale: f32,
    dark: bool,
) {
    let bounds = button.target.bounds;
    let visual = button.visual;
    let primary = button.primary();
    let enabled = button.target.enabled;
    let color = match (primary, enabled, button.selected, dark) {
        (true, true, _, _) => [28, 99, 199],
        (true, false, _, true) => [48, 57, 72],
        (true, false, _, false) => [226, 231, 236],
        (_, _, true, true) => [43, 74, 114],
        (_, _, true, false) => [216, 232, 255],
        (_, _, _, true) => [29, 36, 47],
        (_, _, _, false) => [249, 250, 253],
    };
    if primary || button.selected || visual.pressed || visual.hover > 0 {
        let color = color.map(|channel: u8| {
            if visual.pressed {
                channel.saturating_sub(24)
            } else if dark || primary {
                channel.saturating_add(visual.hover / 10)
            } else {
                channel.saturating_sub(visual.hover / 13)
            }
        });
        patch.rounded_rect(bounds, 6. * scale, rgb(color));
    }
    if button.selected && matches!(button.target.action, Action::Edit(EditAction::SetWidth(_))) {
        let stripe = Rect::from_xywh(
            bounds.left() + 10. * scale,
            bounds.bottom() - 4. * scale,
            bounds.width() - 20. * scale,
            2. * scale,
        );
        patch.fill(
            stripe,
            rgb(if dark { [139, 198, 255] } else { [27, 95, 199] }),
        );
    }
    let center = Point::new(
        bounds.left() + bounds.width() / 2.,
        bounds.top() + bounds.height() / 2.,
    );
    let foreground = if !enabled {
        if dark {
            [151, 164, 186]
        } else {
            [89, 101, 123]
        }
    } else {
        ink(dark || primary)
    };
    let mut label_bounds = Some(bounds);
    if let Some(icon) = icon {
        let x = if button.label.is_empty() {
            center.x - icon.width() as f32 / 2.
        } else {
            label_bounds = Rect::from_ltrb(
                bounds.left() + 28. * scale,
                bounds.top(),
                bounds.right(),
                bounds.bottom(),
            );
            bounds.left() + 10. * scale
        };
        patch.icon(
            icon,
            (
                x.round() as i32,
                (center.y - icon.height() as f32 / 2.).round() as i32,
            ),
        );
    } else {
        match button.target.action {
            Action::Edit(EditAction::Color) => {
                if let Some(swatch) = Rect::from_xywh(
                    center.x - 9. * scale,
                    center.y - 9. * scale,
                    18. * scale,
                    18. * scale,
                ) {
                    patch.rounded_rect(swatch, 4. * scale, rgb(foreground));
                    if let Some(inner) = swatch.inset(1.5 * scale, 1.5 * scale) {
                        patch.rounded_rect(inner, 3. * scale, rgb(button.swatch));
                    }
                }
            }
            Action::Edit(EditAction::Width | EditAction::SetWidth(_)) => {
                let (thickness, y) =
                    if let Action::Edit(EditAction::SetWidth(w)) = button.target.action {
                        label_bounds = Rect::from_ltrb(
                            bounds.left(),
                            center.y - 2. * scale,
                            bounds.right(),
                            bounds.bottom(),
                        );
                        (f32::from(w), center.y - 10. * scale)
                    } else {
                        (button.width, center.y)
                    };
                let thick = scale * thickness;
                if let Some(line) =
                    Rect::from_xywh(center.x - 9. * scale, y - thick / 2., 18. * scale, thick)
                {
                    patch.rounded_rect(line, thick / 2., rgb(foreground));
                }
            }
            #[cfg(any(windows, target_os = "macos"))]
            Action::StartRecording => {
                if let Some(dot) = Rect::from_xywh(
                    center.x - 7. * scale,
                    center.y - 7. * scale,
                    14. * scale,
                    14. * scale,
                ) {
                    let red = if enabled { [242, 82, 82] } else { foreground };
                    patch.rounded_rect(dot, 7. * scale, rgb(red));
                }
            }
            #[cfg(any(windows, target_os = "macos"))]
            Action::RecordVideo => {
                if let Some(dot) = Rect::from_xywh(
                    bounds.left() + 12. * scale,
                    center.y - 5. * scale,
                    10. * scale,
                    10. * scale,
                ) {
                    let red = if enabled { [255, 163, 165] } else { foreground };
                    patch.rounded_rect(dot, 5. * scale, rgb(red));
                }
                label_bounds = Rect::from_ltrb(
                    bounds.left() + 22. * scale,
                    bounds.top(),
                    bounds.right(),
                    bounds.bottom(),
                );
            }
            #[cfg(any(windows, target_os = "macos"))]
            Action::Command(crate::model::Command::ToggleHighlight) => {
                let box_left = bounds.left() + 10. * scale;
                if let Some(mark) =
                    Rect::from_xywh(box_left, center.y - 7. * scale, 14. * scale, 14. * scale)
                {
                    patch.rounded_rect(mark, 3. * scale, rgb(foreground));
                    if button.selected {
                        center_text(patch, fonts, mark, "✓", 12. * scale, color, true);
                    } else if let Some(inner) = mark.inset(scale, scale) {
                        patch.rounded_rect(inner, 2. * scale, rgb(color));
                    }
                }
                label_bounds = Rect::from_ltrb(
                    bounds.left() + 27. * scale,
                    bounds.top(),
                    bounds.right(),
                    bounds.bottom(),
                );
            }
            _ => {}
        }
    }
    if let Some(r) = label_bounds {
        let label = if let Some(caption) = button.caption {
            if let Some(caption_bounds) = Rect::from_ltrb(r.left(), center.y, r.right(), r.bottom())
            {
                center_text(
                    patch,
                    fonts,
                    caption_bounds,
                    caption,
                    11. * scale,
                    foreground,
                    false,
                );
            }
            Rect::from_ltrb(r.left(), r.top(), r.right(), center.y).unwrap_or(r)
        } else {
            r
        };
        center_text(
            patch,
            fonts,
            label,
            button.label,
            14. * scale,
            foreground,
            button.selected && button.target.group == Some(Group::Modes),
        );
    }
    if visual.focused
        && let Some(r) = bounds.inset(1. * scale, 1. * scale)
    {
        focus_ring(patch, r, scale, dark || primary);
    }
}
