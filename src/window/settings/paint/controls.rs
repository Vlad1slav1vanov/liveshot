use super::*;
use tiny_skia::{Paint, PathBuilder};

fn mix(a: Color, b: Color, t: u8) -> Color {
    std::array::from_fn(|i| {
        ((u32::from(a[i]) * u32::from(255 - t) + u32::from(b[i]) * u32::from(t)) / 255) as u8
    })
}

impl Painter<'_> {
    pub(super) fn control(&mut self, bounds: Rect, b: &Button, state: &Interaction, now: Instant) {
        let target = Target::button(bounds, b.action, Group::Settings, b.enabled);
        let visual = state.visual(target, now);
        let s = self.scale;
        // The toggle's focus ring follows the track inside its larger hit area.
        let (r, radius) = match b.style {
            Style::Toggle(_) => (
                rect(
                    bounds.left() + 4. * s,
                    bounds.top() + 6. * s,
                    44. * s,
                    24. * s,
                ),
                12.,
            ),
            _ => (bounds, 8.),
        };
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
                self.fill(outer, radius + 3., focus);
            }
            if let Some(inner) = r.outset(s, s) {
                self.fill(inner, radius + 1., base);
            }
        }
        match b.style {
            Style::Toggle(on) => {
                let track = if on { [40, 107, 222] } else { self.palette.off };
                let strength = if visual.pressed { 65 } else { visual.hover / 7 };
                self.fill(r, radius, mix(track, ink, strength));
                let x = if on {
                    r.right() - 21. * s
                } else {
                    r.left() + 3. * s
                };
                self.fill(rect(x, r.top() + 3. * s, 18. * s, 18. * s), 9., [255; 3]);
            }
            Style::Tab(active) => {
                if active || visual.pressed || visual.hover > 0 {
                    self.fill(r, 8., if active && !visual.pressed { tint } else { bg });
                }
                self.text(
                    r,
                    label,
                    TAB_FONT_SIZE,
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
                let end =
                    title.left() + label.normal(self.fonts, 13. * s).width().min(title.width());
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
                    let x = r.left()
                        + ((r.width() - label.normal(self.fonts, 14. * s).width()) / 2.)
                        - 8. * s;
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
