use super::{
    layout::{Button, Ink, Item, Label, Layout, Style, rect},
    *,
};
use crate::window::widgets::rgb;
use tiny_skia::{FilterQuality, PixmapPaint, Transform};
mod controls;
mod primitives;
type Color = [u8; 3];

struct Colors {
    background: Color,
    panel: Color,
    line: Color,
    edge: Color,
    ink: Color,
    muted: Color,
    accent: Color,
    tint: Color,
    pressed: Color,
    key: Color,
    off: Color,
    error: Color,
    focus: Color,
}
impl Colors {
    fn new(dark: bool) -> Self {
        if dark {
            Self {
                background: [19, 22, 28],
                panel: [31, 35, 43],
                line: [52, 57, 67],
                edge: [69, 76, 89],
                ink: [239, 243, 250],
                muted: [170, 180, 197],
                accent: [138, 187, 255],
                tint: [37, 62, 99],
                pressed: [48, 82, 132],
                key: [41, 46, 57],
                off: [91, 100, 116],
                error: [255, 156, 146],
                focus: [207, 226, 255],
            }
        } else {
            Self {
                background: [244, 246, 250],
                panel: [255; 3],
                line: [227, 232, 239],
                edge: [205, 213, 225],
                ink: [24, 33, 49],
                muted: [90, 104, 126],
                accent: [30, 93, 207],
                tint: [232, 241, 255],
                pressed: [209, 227, 255],
                key: [247, 249, 252],
                off: [146, 157, 175],
                error: [178, 45, 41],
                focus: [17, 56, 127],
            }
        }
    }
}

struct Painter<'a> {
    canvas: &'a mut Pixmap,
    fonts: &'a mut Fonts,
    palette: Colors,
    scale: f32,
}

#[allow(clippy::too_many_arguments)]
pub(super) fn render(
    canvas: &mut Pixmap,
    fonts: &mut Fonts,
    state: &Interaction,
    layout: &Layout,
    scroll: f32,
    limit: f32,
    scale: f32,
    dark: bool,
    logo: &Pixmap,
    now: Instant,
) {
    let (w, h) = (canvas.width() as f32, canvas.height() as f32);
    let mut p = Painter {
        canvas,
        fonts,
        scale,
        palette: Colors::new(dark),
    };
    p.canvas.fill(rgb(p.palette.background));
    let header = HEADER * scale;
    for node in &layout.rows {
        let r = node.screen(scroll, scale);
        if r.bottom() + 4. * scale < header || r.top() - 4. * scale > h {
            continue;
        }
        match &node.item {
            Item::Card => p.bordered(r, 12., p.palette.panel, p.palette.line),
            Item::Line => p.fill(r, 0., p.palette.line),
            Item::Control(b) => p.control(r, b, state, now),
            Item::Text(label, ink) => {
                let (size, color, bold) = match ink {
                    Ink::Main => (14., p.palette.ink, false),
                    Ink::Heading => (14., p.palette.ink, true),
                    Ink::Muted => (13., p.palette.muted, false),
                    Ink::Error => (13., p.palette.error, false),
                    Ink::Selected => {
                        p.fill(r, 0., p.palette.tint);
                        (13., p.palette.accent, false)
                    }
                };
                p.text(r, label, size, color, false, bold);
            }
            Item::Brand(_) => unreachable!(),
        }
    }
    if limit > 0. && h > header + 48. * scale {
        let track = h - header - 16. * scale;
        let thumb = (track * track / (track + limit * scale)).max(32. * scale);
        p.fill(
            rect(
                w - 9. * scale,
                header + 8. * scale + (track - thumb) * scroll / limit,
                5. * scale,
                thumb,
            ),
            3.,
            p.palette.off,
        );
    }
    p.fill(rect(0., 0., w, header), 0., p.palette.panel);
    p.fill(rect(0., header - scale, w, scale), 0., p.palette.line);
    for node in &layout.header {
        let r = node.screen(0., scale);
        match &node.item {
            Item::Control(b) => p.control(r, b, state, now),
            Item::Brand(label) => {
                let transform = Transform::from_scale(
                    r.width() / logo.width() as f32,
                    r.height() / logo.height() as f32,
                )
                .post_translate(r.left(), r.top());
                p.canvas.draw_pixmap(
                    0,
                    0,
                    logo.as_ref(),
                    &PixmapPaint {
                        quality: FilterQuality::Bicubic,
                        ..Default::default()
                    },
                    transform,
                    None,
                );
                p.text(
                    rect(r.right() + 8. * scale, r.top(), 144. * scale, r.height()),
                    label,
                    20.,
                    p.palette.ink,
                    false,
                    true,
                );
            }
            _ => unreachable!(),
        }
    }
}
