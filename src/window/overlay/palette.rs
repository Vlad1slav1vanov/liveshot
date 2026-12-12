use super::{Field, Patch};
use crate::{
    editor::{PALETTE, Palette, hue_rgb, shade_rgb},
    graphics::fonts::Fonts,
    window::{Action, PaletteAction},
};
use tiny_skia::{Color, IntRect, Rect};

#[derive(PartialEq)]
pub(super) struct PaletteLayout {
    pub bounds: Rect,
    pub hex: Field,
    pub focused: bool,
    pub focus_target: Option<Action>,
    shades: Rect,
    hues: Rect,
    presets: [Option<Rect>; PALETTE.len()],
    hue: f32,
    saturation: f32,
    value: f32,
    selected: [u8; 3],
}

impl PaletteLayout {
    pub(super) fn new(
        palette: &Palette,
        selected: [u8; 3],
        anchor: Rect,
        window: IntRect,
        scale: f32,
        occupied: &[Rect],
    ) -> Option<Self> {
        let scale = scale
            .min(window.width() as f32 / 245.)
            .min(window.height() as f32 / 242.);
        let gap = 14. * scale;
        // A narrow strip beside the mode menu can fit two rows of three presets.
        let (bounds, width, height) = [(232., 224.), (232., 132.), (176., 120.)]
            .into_iter()
            .find_map(|(w, h)| {
                let width = (w * scale).round();
                let height = (h * scale).round();
                super::place(
                    window.to_rect(),
                    (width, height),
                    &[
                        (anchor.right() + gap, anchor.top()),
                        (anchor.left() - width - gap, anchor.top()),
                        (anchor.right() + gap, anchor.bottom() - height),
                        (anchor.left() - width - gap, anchor.bottom() - height),
                    ],
                    occupied,
                    3. * scale,
                )
                .map(|bounds| (bounds, w, h))
            })?;
        let (x, y) = (bounds.left(), bounds.top());
        let part = |left: f32, top: f32, width: f32, height: f32| {
            Rect::from_xywh(
                (x + left * scale).round(),
                (y + top * scale).round(),
                (width * scale).round(),
                (height * scale).round(),
            )
        };
        let narrow = width == 176.;
        let (shades, hues, presets_top) = if narrow {
            (part(116., 8., 52., 32.)?, part(116., 44., 52., 32.)?, 8.)
        } else if height == 132. {
            (part(10., 10., 132., 32.)?, part(150., 10., 72., 32.)?, 50.)
        } else {
            (
                part(10., 10., 212., 100.)?,
                part(10., 119., 212., 12.)?,
                141.,
            )
        };
        let field = if narrow {
            part(8., 80., 160., 32.)?
        } else {
            part(10., presets_top + 40., 212., 32.)?
        };
        Some(Self {
            bounds,
            shades,
            hues,
            presets: std::array::from_fn(|i| {
                let (columns, pad) = if narrow { (3, 8.) } else { (6, 10.) };
                part(
                    pad + (i % columns) as f32 * 36.,
                    presets_top + (i / columns) as f32 * 36.,
                    32.,
                    32.,
                )
            }),
            hex: Field::new(
                field,
                &palette.hex,
                palette.edit,
                (14. * scale).round(),
                palette.invalid,
            ),
            focused: palette.edit.is_some(),
            focus_target: None,
            hue: palette.hue,
            saturation: palette.saturation,
            value: palette.value,
            selected,
        })
    }

    pub(super) fn hits(&self) -> impl Iterator<Item = super::Target> + '_ {
        let buttons = [
            (self.bounds, PaletteAction::Background),
            (self.shades, PaletteAction::Shade),
            (self.hues, PaletteAction::Hue),
            (self.hex.bounds, PaletteAction::Hex),
        ];
        buttons
            .into_iter()
            .chain(
                self.presets
                    .iter()
                    .enumerate()
                    .filter_map(|(i, rect)| Some(((*rect)?, PaletteAction::Preset(i)))),
            )
            .map(|(bounds, action)| {
                if action == PaletteAction::Background {
                    super::Target::pointer(bounds, Action::Palette(action))
                } else {
                    super::Target::button(
                        bounds,
                        Action::Palette(action),
                        super::Group::Popup,
                        true,
                    )
                }
            })
    }

    pub(super) fn paint(&self, patch: &mut Patch<'_>, fonts: &mut Fonts, scale: f32, dark: bool) {
        super::paint_panel(patch, self.bounds, scale, dark);
        let pure = hue_rgb(self.hue);
        patch.gradient(self.shades, |x, y| shade_rgb(pure, x, 1. - y));
        patch.gradient(self.hues, |x, _| shade_rgb(hue_rgb(x), 1., 1.));
        let x = self.shades.left() + self.saturation * (self.shades.width() - 1.);
        let y = self.shades.top() + (1. - self.value) * (self.shades.height() - 1.);
        let marker = Rect::from_xywh(x.round() - 4., y.round() - 4., 9., 9.);
        marker_outline(patch, marker);
        let x = self.hues.left() + self.hue * (self.hues.width() - 1.);
        let marker = Rect::from_xywh(
            x.round() - 3.,
            self.hues.top() - 2.,
            7.,
            self.hues.height() + 4.,
        );
        marker_outline(patch, marker);

        for (bounds, [r, g, b]) in self.presets.into_iter().zip(PALETTE) {
            if let Some(bounds) = bounds {
                patch.fill(
                    Some(bounds),
                    if self.selected == [r, g, b] {
                        Color::WHITE
                    } else {
                        Color::from_rgba8(88, 104, 120, 255)
                    },
                );
                patch.fill(bounds.inset(2., 2.), Color::from_rgba8(r, g, b, 255));
            }
        }
        if patch.intersects(self.hex.bounds) {
            self.hex.paint(patch, fonts);
        }
        if let Some(target) = self.hits().find(|t| Some(t.action) == self.focus_target)
            && let Some(r) = target.bounds.outset(2. * scale, 2. * scale)
        {
            super::buttons::focus_ring(patch, r, scale, dark);
        }
    }
}

fn marker_outline(patch: &mut Patch<'_>, marker: Option<Rect>) {
    let Some(rect) = marker else { return };
    for (offset, color) in [(0., Color::BLACK), (1., Color::WHITE)] {
        let Some(rect) = rect.inset(offset, offset) else {
            continue;
        };
        for strip in [
            Rect::from_xywh(rect.left(), rect.top(), rect.width(), 1.),
            Rect::from_xywh(rect.left(), rect.bottom() - 1., rect.width(), 1.),
            Rect::from_xywh(rect.left(), rect.top(), 1., rect.height()),
            Rect::from_xywh(rect.right() - 1., rect.top(), 1., rect.height()),
        ] {
            patch.fill(strip, color);
        }
    }
}
