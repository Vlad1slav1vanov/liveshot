use super::{Editor, LineEdit, PALETTE};
use crate::model::rgb_hex;
use winit::keyboard::{Key, ModifiersState, NamedKey};

pub(crate) struct Palette {
    pub hue: f32,
    pub saturation: f32,
    pub value: f32,
    pub hex: String,
    pub edit: Option<LineEdit>,
    pub invalid: bool,
}

impl Palette {
    pub(super) fn new(rgb: [u8; 3]) -> Self {
        let [r, g, b] = rgb.map(|channel| f32::from(channel) / 255.);
        let value = r.max(g).max(b);
        let range = value - r.min(g).min(b);
        let hue = if range == 0. {
            0.
        } else if value == r {
            (g - b) / range
        } else if value == g {
            2. + (b - r) / range
        } else {
            4. + (r - g) / range
        };
        Self {
            hue: (hue / 6.).rem_euclid(1.),
            saturation: if value > 0. { range / value } else { 0. },
            value,
            hex: rgb_hex(rgb),
            edit: None,
            invalid: false,
        }
    }

    pub(super) fn choose_gradient(
        &mut self,
        hue: Option<f32>,
        shade: Option<(f32, f32)>,
    ) -> [u8; 3] {
        if let Some(hue) = hue {
            self.hue = hue;
        }
        if let Some((saturation, value)) = shade {
            self.saturation = saturation;
            self.value = value;
        }
        let rgb = shade_rgb(hue_rgb(self.hue), self.saturation, self.value);
        self.hex = rgb_hex(rgb);
        self.edit = None;
        self.invalid = false;
        rgb
    }

    pub(super) fn focus_hex(&mut self, index: usize) {
        self.edit = Some(if self.edit.is_none() {
            LineEdit::all(self.hex.len())
        } else if self.hex.is_char_boundary(index) {
            LineEdit::at(index)
        } else {
            LineEdit::at(self.hex.len())
        });
    }

    pub(super) fn key(
        &mut self,
        key: &Key,
        modifiers: ModifiersState,
        text: Option<&str>,
    ) -> (Option<[u8; 3]>, bool) {
        let Some(edit) = self.edit.as_mut() else {
            return (None, false);
        };
        let previous = (*edit, self.hex.len(), self.invalid);
        let mut inserted = false;
        if *key == Key::Named(NamedKey::Enter) {
            if let Some(rgb) = parse_hex(&self.hex) {
                *self = Self::new(rgb);
                return (Some(rgb), true);
            }
            self.invalid = true;
        } else if !edit.key(&mut self.hex, key, modifiers)
            && let Some(text) = text
        {
            inserted = edit.insert(&mut self.hex, text);
        }
        (
            None,
            inserted || previous != (*edit, self.hex.len(), self.invalid),
        )
    }

    pub(super) fn insert(&mut self, text: &str) -> bool {
        self.edit
            .as_mut()
            .is_some_and(|edit| edit.insert(&mut self.hex, text))
    }
}

fn parse_hex(text: &str) -> Option<[u8; 3]> {
    let text = text.trim();
    let digits = text.strip_prefix('#').unwrap_or(text);
    if digits.len() != 6 || !digits.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    let color = u32::from_str_radix(digits, 16).ok()?.to_be_bytes();
    Some([color[1], color[2], color[3]])
}

pub(crate) fn hue_rgb(hue: f32) -> [f32; 3] {
    let span = hue.rem_euclid(1.) * 6.;
    let fraction = span.fract();
    match span as u8 {
        0 => [1., fraction, 0.],
        1 => [1. - fraction, 1., 0.],
        2 => [0., 1., fraction],
        3 => [0., 1. - fraction, 1.],
        4 => [fraction, 0., 1.],
        _ => [1., 0., 1. - fraction],
    }
}

pub(crate) fn shade_rgb(pure: [f32; 3], saturation: f32, value: f32) -> [u8; 3] {
    pure.map(|ch| ((1. - (1. - ch) * saturation) * value * 255.).round() as u8)
}

impl Editor {
    pub fn color(&self) -> [u8; 3] {
        self.color
    }

    pub(crate) fn close_palette(&mut self) -> bool {
        std::mem::take(&mut self.choosing_width) || self.palette.take().is_some()
    }

    pub(crate) fn choose_preset(&mut self, index: usize) {
        if let Some(palette) = &mut self.palette
            && let Some(&rgb) = PALETTE.get(index)
        {
            *palette = Palette::new(rgb);
            self.color = rgb;
        }
    }

    pub(crate) fn choose_gradient(&mut self, hue: Option<f32>, shade: Option<(f32, f32)>) {
        if let Some(palette) = &mut self.palette {
            self.color = palette.choose_gradient(hue, shade);
        }
    }

    pub(crate) fn focus_hex(&mut self, index: usize) {
        if let Some(palette) = &mut self.palette {
            palette.focus_hex(index);
        }
    }

    pub(crate) fn hex_key(
        &mut self,
        key: &Key,
        modifiers: ModifiersState,
        text: Option<&str>,
    ) -> bool {
        let Some(palette) = self
            .palette
            .as_mut()
            .filter(|palette| palette.edit.is_some())
        else {
            return false;
        };
        let (rgb, changed) = palette.key(key, modifiers, text);
        if changed {
            self.draft_revision = self.draft_revision.wrapping_add(1);
        }
        if let Some(rgb) = rgb {
            self.color = rgb;
        }
        true
    }

    pub(crate) fn insert_hex(&mut self, text: &str) -> bool {
        let Some(palette) = self
            .palette
            .as_mut()
            .filter(|palette| palette.edit.is_some())
        else {
            return false;
        };
        if palette.insert(text) {
            self.draft_revision = self.draft_revision.wrapping_add(1);
        }
        true
    }
}
