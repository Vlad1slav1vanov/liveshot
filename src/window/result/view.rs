use super::position::position;
use super::{Action, Card, Kind, Outcome, Theme, WindowUi};
use crate::{graphics::fonts::Fonts, model::Point};
use anyhow::Result;
use std::{sync::Arc, time::Instant};
use tiny_skia::{Color, Paint, PathBuilder, Pixmap, Rect, Transform};
use winit::{
    dpi::LogicalSize,
    event_loop::ActiveEventLoop,
    window::{Window, WindowLevel},
};

const WIDTH: f32 = 476.;
const HEIGHT: f32 = 178.;

impl Card {
    pub(crate) fn new(el: &ActiveEventLoop, outcome: Outcome, theme: Theme) -> Result<Self> {
        let compact = outcome.kind == Kind::Clipboard;
        let size = if compact {
            LogicalSize::new(394., 88.)
        } else {
            LogicalSize::new(WIDTH, HEIGHT)
        };
        let attrs = Window::default_attributes()
            .with_title("Liveshot · Результат")
            .with_visible(false)
            .with_active(false)
            .with_decorations(false)
            .with_resizable(false)
            .with_window_level(WindowLevel::AlwaysOnTop)
            .with_inner_size(size);
        #[cfg(windows)]
        let attrs = {
            use winit::platform::windows::WindowAttributesExtWindows;
            attrs.with_skip_taskbar(true)
        };
        let mut ui = WindowUi::from_window(el.create_window(attrs)?)?;
        ui.theme = theme;
        let selected = Self::actions(outcome.kind)[0];
        let mut card = Self {
            outcome,
            ui,
            cancel: Arc::default(),
            focus: false,
            hover: false,
            backwards: false,
            highlighted: None,
            pressed: None,
            selected,
            idle: Some(Instant::now()),
            message: None,
            frame: 0,
            advance: None,
        };
        position(&card.ui.window)?;
        card.draw()?;
        #[cfg(target_os = "macos")]
        {
            use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
            unsafe extern "C" {
                fn ls_show_card(view: *mut std::ffi::c_void);
            }
            if let RawWindowHandle::AppKit(handle) = card.ui.window.window_handle()?.as_raw() {
                unsafe { ls_show_card(handle.ns_view.as_ptr()) }
            }
        }
        #[cfg(windows)]
        card.ui.window.set_visible(true);
        Ok(card)
    }

    pub(super) fn buttons(&self) -> impl Iterator<Item = (Action, Rect)> + use<> {
        let kind = self.outcome.kind;
        buttons(kind)
    }

    pub(super) fn draw(&mut self) -> Result<()> {
        let s = self.ui.window.scale_factor() as f32;
        let dark = self.ui.theme.dark(self.ui.window.theme());
        let view = CardView {
            frame: self.frame,
            focus: self.focus.then_some(self.selected),
            highlighted: self.highlighted,
            pressed: self.pressed,
            message: self.message.as_ref(),
        };
        let info = &self.outcome;
        self.ui
            .paint_card(|canvas, fonts| view.paint(canvas, fonts, info, s, dark))
    }
}

fn buttons(kind: Kind) -> impl Iterator<Item = (Action, Rect)> {
    let widths: &[f32] = match kind {
        Kind::Clipboard => &[98.],
        Kind::Png => &[110., 94., 140., 86.],
        _ => &[115., 160., 96.],
    };
    let mut x = if kind == Kind::Clipboard { 280. } else { 14. };
    let y = if kind == Kind::Clipboard { 25. } else { 125. };
    Card::actions(kind)
        .iter()
        .copied()
        .zip(widths.iter().copied())
        .map(move |(action, w)| {
            let rect = Rect::from_xywh(x, y, w, 38.).expect("fixed button size");
            x += w + 6.;
            (action, rect)
        })
}

#[derive(Default)]
struct CardView<'a> {
    frame: usize,
    focus: Option<Action>,
    highlighted: Option<Action>,
    pressed: Option<Action>,
    message: Option<&'a String>,
}

impl CardView<'_> {
    fn paint(&self, canvas: &mut Pixmap, fonts: &mut Fonts, info: &Outcome, s: f32, dark: bool) {
        let (bg, ink, muted, secondary, hot, ring) = if dark {
            (
                [31, 34, 41],
                [245, 247, 251],
                [190, 199, 215],
                [52, 58, 69],
                [63, 73, 91],
                [143, 186, 255],
            )
        } else {
            (
                [250, 251, 253],
                [26, 33, 45],
                [76, 86, 103],
                [230, 234, 242],
                [214, 225, 245],
                [34, 83, 187],
            )
        };
        let buttons = buttons(info.kind);
        let compact = info.kind == Kind::Clipboard;

        canvas.fill(color(bg));
        if !compact {
            let box_rect = Rect::from_xywh(14., 14., 140., 88.).unwrap();
            rounded(canvas, box_rect, s, 8., secondary);
            if let Some((preview, _)) = info.images.frames.get(self.frame) {
                let k = (136. / preview.width() as f32).min(84. / preview.height() as f32);
                let left = (84. - preview.width() as f32 * k / 2.) * s;
                let top = (58. - preview.height() as f32 * k / 2.) * s;
                canvas.draw_pixmap(
                    0,
                    0,
                    preview.as_ref(),
                    &tiny_skia::PixmapPaint {
                        quality: tiny_skia::FilterQuality::Bilinear,
                        ..Default::default()
                    },
                    Transform::from_row(k * s, 0., 0., k * s, left, top),
                    None,
                );
            } else {
                let format = match info.kind {
                    Kind::Png => "PNG",
                    Kind::Gif => "GIF",
                    _ => "MP4",
                };
                fonts.draw(
                    &mut canvas.as_mut(),
                    Point::new(66. * s, 49. * s),
                    format,
                    15. * s,
                    muted,
                );
            }
        }
        let mut label = |x: f32, y: f32, text: &str, size: f32, max: f32, fg| {
            let text = fit(fonts, text, size * s, max * s);
            fonts.draw(
                &mut canvas.as_mut(),
                Point::new(x * s, y * s),
                &text,
                size * s,
                fg,
            );
        };
        let x = if compact { 17. } else { 169. };
        label(
            x,
            17.,
            info.title(),
            18.,
            if compact { 253. } else { 292. },
            ink,
        );
        if let Some(name) = info.path.as_deref().and_then(|path| path.file_name()) {
            label(x, 45., &name.to_string_lossy(), 14., 292., ink);
        }
        label(
            x,
            if compact { 47. } else { 68. },
            &info.details(),
            13.,
            289.,
            muted,
        );
        if let Some(reason) = self.message.or(info.warning.as_ref()) {
            let warning = if dark { [255, 184, 147] } else { [160, 55, 17] };
            label(14., 103., reason, 13., 449., warning);
        }
        for (action, rect) in buttons {
            let primary = action == Card::actions(info.kind)[0] && !compact;
            let hovered = self.highlighted == Some(action);
            let pressed = self.pressed == Some(action) && hovered;
            let fill = match (primary, pressed, hovered) {
                (true, true, _) => [22, 57, 142],
                (true, _, true) => [32, 76, 176],
                (true, _, _) => [38, 91, 204],
                (_, true, _) => {
                    if dark {
                        [74, 87, 111]
                    } else {
                        [190, 207, 239]
                    }
                }
                (_, _, true) => hot,
                _ => secondary,
            };
            if self.focus == Some(action) {
                rounded(canvas, rect.outset(3., 3.).unwrap(), s, 10., ring);
                rounded(canvas, rect.outset(1., 1.).unwrap(), s, 8., bg);
            }
            rounded(canvas, rect, s, 7., fill);
            let text = action.label();
            let width = fonts.width(text, 13. * s);
            let at = Point::new(
                (rect.left() + rect.width() / 2.) * s - width / 2.,
                (rect.top() + 11.) * s,
            );
            fonts.draw(
                &mut canvas.as_mut(),
                at,
                text,
                13. * s,
                if primary { [255; 3] } else { ink },
            );
        }
    }
}

fn color([r, g, b]: [u8; 3]) -> Color {
    Color::from_rgba8(r, g, b, 255)
}
fn rounded(canvas: &mut Pixmap, rect: Rect, s: f32, r: f32, fill: [u8; 3]) {
    let (x, y, right, bottom) = (rect.left(), rect.top(), rect.right(), rect.bottom());
    let mut path = PathBuilder::new();
    path.move_to(x + r, y);
    path.line_to(right - r, y);
    path.quad_to(right, y, right, y + r);
    path.line_to(right, bottom - r);
    path.quad_to(right, bottom, right - r, bottom);
    path.line_to(x + r, bottom);
    path.quad_to(x, bottom, x, bottom - r);
    path.line_to(x, y + r);
    path.quad_to(x, y, x + r, y);
    path.close();
    if let Some(path) = path.finish() {
        let mut paint = Paint::default();
        paint.set_color(color(fill));
        canvas.fill_path(
            &path,
            &paint,
            tiny_skia::FillRule::Winding,
            Transform::from_scale(s, s),
            None,
        );
    }
}

fn fit(fonts: &mut Fonts, text: &str, size: f32, max: f32) -> String {
    let clean = text.replace(['\n', '\r'], " ");
    if fonts.width(&clean, size) <= max {
        return clean;
    }
    let letters: Vec<char> = clean.chars().collect();
    let mut left = 0;
    let mut right = letters.len();
    let shorten = |n: usize| {
        letters[..n * 2 / 3]
            .iter()
            .chain([&'…'])
            .chain(&letters[letters.len() - n / 3..])
            .collect::<String>()
    };
    while left < right {
        let mid = (left + right).div_ceil(2);
        if fonts.width(&shorten(mid), size) <= max {
            left = mid;
        } else {
            right = mid - 1;
        }
    }
    shorten(left)
}

#[cfg(test)]
mod tests;
