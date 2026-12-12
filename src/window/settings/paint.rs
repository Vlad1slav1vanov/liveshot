use super::{
    layout::{Button, Ink, Item, Layout, Style, rect},
    *,
};
use crate::window::widgets::rgb;
use tiny_skia::{FillRule, FilterQuality, Paint, PathBuilder, PixmapPaint, Transform};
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

fn mix(a: Color, b: Color, t: u8) -> Color {
    std::array::from_fn(|i| {
        ((u32::from(a[i]) * u32::from(255 - t) + u32::from(b[i]) * u32::from(t)) / 255) as u8
    })
}

impl Painter<'_> {
    fn fill(&mut self, r: Rect, radius: f32, color: Color) {
        let d = (radius * self.scale)
            .min(r.width() / 2.)
            .min(r.height() / 2.);
        let mut p = Paint::default();
        p.set_color(rgb(color));
        if d < 0.5 {
            self.canvas.fill_rect(r, &p, Transform::identity(), None);
            return;
        }
        let (x, y, right, bottom) = (r.left(), r.top(), r.right(), r.bottom());
        let k = d * 0.447715;
        let mut path = PathBuilder::new();
        path.move_to(x + d, y);
        path.line_to(right - d, y);
        path.cubic_to(right - k, y, right, y + k, right, y + d);
        path.line_to(right, bottom - d);
        path.cubic_to(right, bottom - k, right - k, bottom, right - d, bottom);
        path.line_to(x + d, bottom);
        path.cubic_to(x + k, bottom, x, bottom - k, x, bottom - d);
        path.line_to(x, y + d);
        path.cubic_to(x, y + k, x + k, y, x + d, y);
        path.close();
        if let Some(path) = path.finish() {
            self.canvas
                .fill_path(&path, &p, FillRule::Winding, Transform::identity(), None);
        }
    }

    fn bordered(&mut self, r: Rect, radius: f32, background: Color, edge: Color) {
        self.fill(r, radius, edge);
        if let Some(inside) = r.inset(self.scale, self.scale) {
            self.fill(inside, radius - 1., background);
        }
    }

    fn text(&mut self, r: Rect, label: &str, size: f32, color: Color, center: bool, bold: bool) {
        let size = size * self.scale;
        let mut x = r.left();
        if center {
            x += ((r.width() - self.fonts.width(label, size)) / 2.).max(0.);
        }
        let p = Point::new(x, r.top() + (r.height() - 1.25 * size) / 2.);
        if bold && self.fonts.width(label, size + 1.) <= r.width() {
            self.fonts
                .draw_heading(&mut self.canvas.as_mut(), p, label, size, color);
        } else {
            self.fonts
                .draw_clipped(&mut self.canvas.as_mut(), p, label, size, color, r.round());
        }
    }

    fn control(&mut self, r: Rect, b: &Button, state: &Interaction, now: Instant) {
        let target = Target::button(r, b.action, Group::Settings, b.enabled);
        let visual = state.visual(target, now);
        let s = self.scale;
        let label = &b.label;
        let c = &self.palette;
        let (ink, muted, accent, edge, tint, base, key, focus) = (
            c.ink, c.muted, c.accent, c.edge, c.tint, c.panel, c.key, c.focus,
        );
        let bg = if visual.pressed {
            c.pressed
        } else {
            mix(base, tint, visual.hover)
        };
        let border = mix(edge, accent, visual.hover);
        let text = if !b.enabled {
            muted
        } else if visual.pressed {
            accent
        } else {
            ink
        };
        if visual.focused {
            if let Some(outer) = r.outset(3. * s, 3. * s) {
                self.fill(outer, 11., focus);
            }
            if let Some(inner) = r.outset(s, s) {
                self.fill(inner, 9., base);
            }
        }
        match b.style {
            Style::Toggle(on) => {
                let track = if on { [40, 107, 222] } else { self.palette.off };
                self.fill(r, 8., bg);
                let body = rect(r.left() + 4. * s, r.top() + 6. * s, 44. * s, 24. * s);
                self.fill(
                    body,
                    12.,
                    if visual.pressed {
                        mix(track, ink, 65)
                    } else {
                        mix(track, accent, visual.hover / 3)
                    },
                );
                let x = if on {
                    body.right() - 21. * s
                } else {
                    body.left() + 3. * s
                };
                self.fill(rect(x, body.top() + 3. * s, 18. * s, 18. * s), 9., [255; 3]);
            }
            Style::Tab(active) => {
                if active || visual.pressed || visual.hover > 0 {
                    self.fill(r, 8., if active && !visual.pressed { tint } else { bg });
                }
                self.text(
                    r,
                    label,
                    14.,
                    if active { accent } else { text },
                    true,
                    active,
                );
                if active {
                    self.fill(
                        rect(
                            r.left() + 12. * s,
                            r.bottom() - 3. * s,
                            r.width() - 24. * s,
                            3. * s,
                        ),
                        1.5,
                        accent,
                    );
                }
            }
            Style::Link => {
                self.fill(r, 8., bg);
                self.text(
                    r,
                    label,
                    14.,
                    if b.enabled { accent } else { muted },
                    true,
                    false,
                );
            }
            Style::Path(active) => {
                self.fill(r, 6., if active { tint } else { bg });
                let title = rect(r.left() + 4. * s, r.top(), r.width() - 24. * s, r.height());
                self.text(
                    title,
                    label,
                    13.,
                    if active { accent } else { muted },
                    false,
                    false,
                );
                let end = title.left() + self.fonts.width(label, 13. * s).min(title.width());
                let d = if active { -1. } else { 1. };
                let y = r.top() + r.height() / 2.;
                let mut arrow = PathBuilder::new();
                arrow.move_to(end + 6. * s, y - 2. * d * s);
                arrow.line_to(end + 10. * s, y + 2. * d * s);
                arrow.line_to(end + 14. * s, y - 2. * d * s);
                if let Some(path) = arrow.finish() {
                    let mut paint = Paint::default();
                    paint.set_color(rgb(muted));
                    self.canvas.stroke_path(
                        &path,
                        &paint,
                        &tiny_skia::Stroke {
                            width: 1.5 * s,
                            ..Default::default()
                        },
                        Transform::identity(),
                        None,
                    );
                }
            }
            Style::Choice(active) => {
                if active {
                    self.bordered(
                        r,
                        8.,
                        if visual.pressed {
                            bg
                        } else {
                            mix(tint, self.palette.pressed, visual.hover / 2)
                        },
                        accent,
                    );
                    let mut check = PathBuilder::new();
                    let x =
                        r.left() + ((r.width() - self.fonts.width(label, 14. * s)) / 2.) - 8. * s;
                    let y = r.top() + r.height() / 2.;
                    check.move_to(x - 4. * s, y);
                    check.line_to(x - s, y + 3. * s);
                    check.line_to(x + 5. * s, y - 3. * s);
                    if let Some(path) = check.finish() {
                        let mut paint = Paint::default();
                        paint.set_color(rgb(accent));
                        self.canvas.stroke_path(
                            &path,
                            &paint,
                            &tiny_skia::Stroke {
                                width: 1.75 * s,
                                line_cap: tiny_skia::LineCap::Round,
                                line_join: tiny_skia::LineJoin::Round,
                                ..Default::default()
                            },
                            Transform::identity(),
                            None,
                        );
                    }
                } else {
                    self.bordered(r, 8., bg, border);
                }
                self.text(
                    if active {
                        rect(r.left() + 14. * s, r.top(), r.width() - 14. * s, r.height())
                    } else {
                        r
                    },
                    label,
                    14.,
                    if active { accent } else { text },
                    true,
                    false,
                );
            }
            Style::Shortcut(editing) => {
                self.bordered(
                    r,
                    8.,
                    if editing {
                        tint
                    } else if visual.pressed {
                        bg
                    } else {
                        mix(key, tint, visual.hover)
                    },
                    if editing { accent } else { border },
                );
                self.text(
                    r,
                    label,
                    14.,
                    if editing { accent } else { text },
                    true,
                    false,
                );
            }
            Style::Button => {
                self.bordered(r, 8., bg, border);
                self.text(r, label, 14., text, true, false);
            }
        }
    }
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
            Item::Brand => unreachable!(),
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
            Item::Brand => {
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
                    "Liveshot",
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
