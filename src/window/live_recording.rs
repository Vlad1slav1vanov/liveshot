use tiny_skia::IntRect;

#[cfg(target_os = "macos")]
mod macos;
#[cfg(any(windows, target_os = "macos"))]
mod window;
#[cfg(windows)]
mod windows;
#[cfg(any(windows, target_os = "macos"))]
pub(crate) use window::LiveRecording;

struct Layout {
    frame: [IntRect; 4],
    timer: IntRect,
    stop: IntRect,
    tooltip: IntRect,
    scale: f32,
}

impl Layout {
    fn new(display: IntRect, selection: IntRect, scale: f64) -> Option<Self> {
        if !display.contains(&selection) {
            return None;
        }
        let scale = scale
            .min(display.width() as f64 / 116.)
            .min(display.height() as f64 / 36.);
        let px = |dp: f64| (scale * dp).round() as i32;
        let timer_width = px(80.).max(1);
        let stop_size = px(36.).max(1);
        let panel_width = timer_width + stop_size;
        let gap = px(6.).max(1);
        let border = px(2.).max(1);

        let min_x = display.left();
        let min_y = display.top();
        let max_x = display.right() - panel_width;
        let max_y = display.bottom() - stop_size;
        if max_x < min_x || max_y < min_y {
            return None;
        }
        let (left, top, right, bottom) = (
            selection.left(),
            selection.top(),
            selection.right(),
            selection.bottom(),
        );
        let aligned_x = (right - panel_width).clamp(min_x, max_x);
        let aligned_y = (bottom - stop_size).clamp(min_y, max_y);
        let below = bottom.saturating_add(gap);
        let above = top.saturating_sub(stop_size + gap);
        let on_right = right.saturating_add(gap);
        let on_left = left.saturating_sub(panel_width + gap);
        let (x, y) = if below <= max_y {
            (aligned_x, below)
        } else if above >= min_y {
            (aligned_x, above)
        } else if on_right <= max_x {
            (on_right, aligned_y)
        } else if on_left >= min_x {
            (on_left, aligned_y)
        } else {
            (aligned_x, (aligned_y - gap).max(top).clamp(min_y, max_y))
        };
        let frame_left = left.saturating_sub(border).max(min_x);
        let frame_top = top.saturating_sub(border).max(min_y);
        let frame_right = right.saturating_add(border).min(display.right());
        let frame_bottom = bottom.saturating_add(border).min(display.bottom());
        let border_x = border.min(frame_right - frame_left);
        let border_y = border.min(frame_bottom - frame_top);
        let frame = [
            IntRect::from_ltrb(frame_left, frame_top, frame_right, frame_top + border_y)?,
            IntRect::from_ltrb(
                frame_left,
                frame_bottom - border_y,
                frame_right,
                frame_bottom,
            )?,
            IntRect::from_ltrb(frame_left, frame_top, frame_left + border_x, frame_bottom)?,
            IntRect::from_ltrb(frame_right - border_x, frame_top, frame_right, frame_bottom)?,
        ];
        let timer = IntRect::from_ltrb(x, y, x + timer_width, y + stop_size)?;
        let stop = IntRect::from_ltrb(timer.right(), y, timer.right() + stop_size, y + stop_size)?;
        let tooltip_width = px(56.).max(1);
        let tooltip_height = px(24.).max(1);
        let tooltip_x = (stop.right() - tooltip_width).max(min_x);
        let tooltip_y = if y - min_y >= tooltip_height + gap {
            y - tooltip_height - gap
        } else {
            (stop.bottom() + gap).min(display.bottom() - tooltip_height)
        };
        let tooltip = IntRect::from_xywh(
            tooltip_x,
            tooltip_y,
            tooltip_width as u32,
            tooltip_height as u32,
        )?;
        Some(Self {
            frame,
            timer,
            stop,
            tooltip,
            scale: scale as f32,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect(x: i32, y: i32, width: u32, height: u32) -> IntRect {
        IntRect::from_xywh(x, y, width, height).unwrap()
    }

    #[test]
    fn panel_anchors_to_bottom_right_at_the_recorded_displays_scale() {
        let display = rect(-1920, -180, 1920, 1080);
        let selection = rect(-900, 20, 601, 401);
        let layout = Layout::new(display, selection, 1.5).unwrap();
        assert_eq!(layout.stop.right(), selection.right());
        assert_eq!(layout.stop.top(), selection.bottom() + 9);
        assert_eq!(layout.stop.width(), 54);
        assert_eq!(layout.timer.width(), 120);
        assert_eq!(layout.frame[0].bottom(), selection.top());
        assert_eq!(layout.frame[1].top(), selection.bottom());
        assert_eq!((selection.width(), selection.height()), (601, 401));
    }

    #[test]
    fn panel_uses_another_side_when_the_bottom_is_unavailable() {
        let display = rect(0, 0, 1000, 720);
        let layout = Layout::new(display, rect(760, 420, 238, 300), 1.).unwrap();
        assert_eq!(layout.stop.bottom(), 414);
        let layout = Layout::new(display, rect(5, 0, 400, 720), 1.).unwrap();
        assert_eq!(layout.timer.left(), 411);
        assert!(display.contains(&layout.tooltip));
    }

    #[test]
    fn full_display_keeps_the_panel_and_frame_visible() {
        let display = rect(-1920, -180, 1920, 1080);
        let layout = Layout::new(display, display, 2.).unwrap();
        assert!(display.contains(&layout.timer));
        assert!(display.contains(&layout.stop));
        assert!(display.contains(&layout.tooltip));
        assert!(layout.frame.iter().all(|edge| display.contains(edge)));
        assert_eq!(layout.frame[0].top(), display.top());
        assert_eq!(layout.frame[1].bottom(), display.bottom());
        assert_eq!(layout.scale, 2.);
    }
}
