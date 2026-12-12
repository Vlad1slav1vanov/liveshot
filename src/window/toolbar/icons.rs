use super::{Action, BUTTON_COUNT, EditAction, Tool, Toolbar};
#[cfg(any(windows, target_os = "macos"))]
use super::{AudioInput, Command};
use tiny_skia::Pixmap;

#[derive(Default)]
pub(in crate::window) struct ToolbarIcons([Option<(IconKey, Pixmap)>; BUTTON_COUNT]);

#[derive(Clone, Copy, PartialEq, Eq)]
struct IconKey {
    side: u32,
    action: Action,
    enabled: bool,
    selected: bool,
    light_ink: bool,
}

impl ToolbarIcons {
    pub(in crate::window) fn update(&mut self, toolbar: &Toolbar, dark: bool) {
        for (slot, &button) in self.0.iter_mut().zip(&toolbar.slots) {
            let Some(button) = button else { continue };
            let key = IconKey {
                side: (20. * toolbar.scale)
                    .min(button.target.bounds.width() * 0.625)
                    .round()
                    .max(1.) as u32,
                action: button.target.action,
                selected: button.selected,
                enabled: button.target.enabled,
                light_ink: dark || button.primary(),
            };
            if slot.as_ref().is_some_and(|(previous, _)| *previous == key) {
                continue;
            }
            *slot = icon_mask(key.action, key.selected)
                .and_then(|mask| raster_icon(mask, key.side, key.enabled, key.light_ink))
                .map(|icon| (key, icon));
        }
    }

    pub(in crate::window) fn images(&self) -> impl Iterator<Item = Option<&Pixmap>> {
        self.0
            .iter()
            .map(|slot| slot.as_ref().map(|(_, icon)| icon))
    }
}

fn icon_mask(action: Action, _selected: bool) -> Option<&'static [u8]> {
    macro_rules! mask {
        ($name:literal) => {
            include_bytes!(concat!(env!("OUT_DIR"), "/", $name, ".mask"))
        };
    }
    Some(match action {
        Action::Edit(EditAction::Tool(Tool::Select)) => mask!("move-region"),
        Action::Edit(EditAction::Tool(Tool::Arrow)) => mask!("move-up-right"),
        Action::Edit(EditAction::Tool(Tool::Box)) => mask!("rectangle-horizontal"),
        Action::Edit(EditAction::Tool(Tool::Pen)) => mask!("pencil"),
        Action::Edit(EditAction::Tool(Tool::Text)) => mask!("type"),
        Action::Edit(EditAction::Undo) => mask!("undo-2"),
        #[cfg(any(windows, target_os = "macos"))]
        Action::Copy => mask!("copy"),
        #[cfg(any(windows, target_os = "macos"))]
        Action::Command(Command::ToggleAudio(AudioInput::Microphone)) => {
            if _selected {
                mask!("microphone")
            } else {
                mask!("microphone-off")
            }
        }
        #[cfg(any(windows, target_os = "macos"))]
        Action::Command(Command::ToggleAudio(AudioInput::System)) => {
            if _selected {
                mask!("speaker")
            } else {
                mask!("speaker-off")
            }
        }
        Action::Save => mask!("save"),
        Action::Close => mask!("x"),
        _ => return None,
    })
}

pub(super) fn raster_icon(
    masks: &[u8],
    side: u32,
    enabled: bool,
    light_ink: bool,
) -> Option<Pixmap> {
    let mut offset = 0;
    let mut source = 40;
    for size in [20_usize, 25, 30, 40] {
        source = size;
        if size >= side as usize || size == 40 {
            break;
        }
        offset += size * size;
    }
    let mask = masks.get(offset..offset + source * source)?;
    let mut pixmap = Pixmap::new(side, side)?;
    let rgb = if enabled && !light_ink {
        [26, 35, 51]
    } else if enabled {
        [239, 244, 250]
    } else {
        [131, 142, 157]
    };
    for (index, pixel) in pixmap
        .data_mut()
        .as_chunks_mut::<4>()
        .0
        .iter_mut()
        .enumerate()
    {
        let n = side as usize;
        let sample = |x: usize, y: usize| {
            let coord = |value| {
                ((value as f32 + 0.5) * source as f32 / n as f32 - 0.5)
                    .clamp(0., source as f32 - 1.)
            };
            let (x, y) = (coord(x), coord(y));
            let (i, j) = (x as usize, y as usize);
            let lerp = |a: u8, b: u8, t: f32| f32::from(a) * (1. - t) + f32::from(b) * t;
            let right = (i + 1).min(source - 1);
            let bottom = (j + 1).min(source - 1);
            let top = lerp(mask[j * source + i], mask[j * source + right], x.fract());
            let lower = lerp(
                mask[bottom * source + i],
                mask[bottom * source + right],
                x.fract(),
            );
            (top * (1. - y.fract()) + lower * y.fract()).round() as u16
        };
        let alpha = sample(index % n, index / n);
        for (channel, value) in pixel[..3].iter_mut().zip(rgb) {
            *channel = ((value * alpha + 127) / 255) as u8;
        }
        pixel[3] = alpha as u8;
    }
    Some(pixmap)
}
