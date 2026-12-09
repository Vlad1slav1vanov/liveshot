use super::{Field, Patch};
use crate::{
    editor::{PALETTE, Palette, hue_rgb, shade_rgb},
    fonts::Fonts,
    window::{Action, PaletteAction},
};
use tiny_skia::{Color, IntRect, Rect};

#[derive(PartialEq)]
pub(super) struct PaletteLayout {
    pub bounds: Rect,
    pub hex: Field,
    pub focused: bool,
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
    ) -> Option<Self> {
        let w = window.width() as f32;
        let h = window.height() as f32;
        let scale = scale.min(w / 245.).min(h / 215.);
        let width = (232. * scale).round();
        let height = (201. * scale).round();
        let gap = 7. * scale;
        let x = if anchor.left() >= width + gap {
            anchor.left() - width - gap
        } else {
            anchor.right() + gap
        }
        .clamp(0., w - width)
        .round();
        let y = anchor.top().min(h - height).max(0.).round();
        let part = |left: f32, top: f32, width: f32, height: f32| {
            Rect::from_xywh(
                (x + left * scale).round(),
                (y + top * scale).round(),
                (width * scale).round(),
                (height * scale).round(),
            )
        };
        let field = part(10., 163., 212., 28.)?;
        Some(Self {
            bounds: Rect::from_xywh(x, y, width, height)?,
            shades: part(10., 10., 212., 100.)?,
            hues: part(10., 119., 212., 12.)?,
            presets: std::array::from_fn(|i| part(10. + i as f32 * 36., 139., 32., 17.)),
            hex: Field::new(
                field,
                &palette.hex,
                palette.edit,
                (14. * scale).round(),
                palette.invalid,
            ),
            focused: palette.edit.is_some(),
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
            .map(|(bounds, action)| super::Target::pointer(bounds, Action::Palette(action)))
    }

    pub(super) fn paint(&self, patch: &mut Patch<'_>, fonts: &mut Fonts) {
        patch.fill(Some(self.bounds), Color::from_rgba8(82, 98, 116, 255));
        patch.fill(
            self.bounds.inset(1., 1.),
            Color::from_rgba8(29, 37, 46, 255),
        );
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
