use super::{
    Action,
    controls::{Group, Target, Visual},
};
use crate::editor::{CaptureMode, EditAction, Editor, STROKE_WIDTHS, Tool};
#[cfg(any(windows, target_os = "macos"))]
use crate::{model::Command, settings::AudioInput};
use tiny_skia::{Pixmap, Rect};

const TOOLS: [Action; 8] = [
    Action::Edit(EditAction::Tool(Tool::Select)),
    Action::Edit(EditAction::Tool(Tool::Arrow)),
    Action::Edit(EditAction::Tool(Tool::Box)),
    Action::Edit(EditAction::Tool(Tool::Pen)),
    Action::Edit(EditAction::Tool(Tool::Text)),
    Action::Edit(EditAction::Color),
    Action::Edit(EditAction::Width),
    Action::Edit(EditAction::Undo),
];

const BUTTON_COUNT: usize = TOOLS.len() + 3 + 4 + STROKE_WIDTHS.len();

#[derive(Clone, Copy, PartialEq)]
pub(super) struct Button {
    pub target: Target,
    pub selected: bool,
    pub swatch: [u8; 3],
    pub width: f32,
    pub label: &'static str,
    pub visual: Visual,
}

impl Button {
    pub fn primary(self) -> bool {
        match self.target.action {
            #[cfg(any(windows, target_os = "macos"))]
            Action::Copy | Action::RecordVideo | Action::StartRecording => true,
            #[cfg(target_os = "linux")]
            Action::Save => true,
            _ => false,
        }
    }
}

#[derive(Default, PartialEq)]
pub(super) struct Toolbar {
    pub panels: [Option<Rect>; 2],
    pub slots: [Option<Button>; BUTTON_COUNT],
    pub popup: Option<Rect>,
    pub hint: Option<&'static str>,
    pub scale: f32,
}

#[derive(Default)]
pub(super) struct ToolbarIcons([Option<(IconKey, Pixmap)>; BUTTON_COUNT]);

#[derive(Clone, Copy, PartialEq, Eq)]
struct IconKey {
    side: u32,
    action: Action,
    enabled: bool,
    selected: bool,
    light_ink: bool,
}

impl ToolbarIcons {
    pub(super) fn update(&mut self, toolbar: &Toolbar, dark: bool) {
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

    pub(super) fn images(&self) -> impl Iterator<Item = Option<&Pixmap>> {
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

fn raster_icon(masks: &[u8], side: u32, enabled: bool, light_ink: bool) -> Option<Pixmap> {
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

/// Place panels and popovers using the same physical rectangles as picking.
/// If none of the preferred anchors fit, try the free strips beside each obstacle.
pub(super) fn place(
    window: Rect,
    size: (f32, f32),
    preferred: &[(f32, f32)],
    avoid: &[Rect],
    gap: f32,
) -> Option<Rect> {
    let (w, h) = (size.0.round(), size.1.round());
    let right = window.width() - w;
    let bottom = window.height() - h;
    if right < 0. || bottom < 0. {
        return None;
    }
    let at = |x: f32, y: f32| {
        Rect::from_xywh(
            x.round().clamp(0., right),
            y.round().clamp(0., bottom),
            w,
            h,
        )
    };
    let room = |bounds: Rect| {
        avoid.iter().all(|other| {
            bounds.right() + gap <= other.left()
                || bounds.left() >= other.right() + gap
                || bounds.bottom() + gap <= other.top()
                || bounds.top() >= other.bottom() + gap
        })
    };
    for &(x, y) in preferred {
        if let Some(bounds) = at(x, y)
            && room(bounds)
        {
            return Some(bounds);
        }
    }
    let &(x, y) = preferred.first()?;
    let edges = |r: &Rect| [r.left() - w - gap, r.right() + gap];
    let rows = |r: &Rect| [r.top() - h - gap, r.bottom() + gap];
    let mut best = None;
    let mut distance = f32::INFINITY;
    for left in [x, 0., right]
        .into_iter()
        .chain(avoid.iter().flat_map(edges))
    {
        for top in [y, 0., bottom]
            .into_iter()
            .chain(avoid.iter().flat_map(rows))
        {
            let Some(rect) = at(left, top) else { continue };
            let delta = (rect.left() - x).abs() + (rect.top() - y).abs();
            if delta < distance && room(rect) {
                best = Some(rect);
                distance = delta;
            }
        }
    }
    best
}

#[derive(Clone, Copy)]
struct Item {
    action: Action,
    label: &'static str,
    width: f32,
    group: Group,
}

impl Item {
    fn output(action: Action, label: &'static str, width: f32) -> Self {
        Self {
            action,
            label,
            width,
            group: Group::Output,
        }
    }

    #[cfg(any(windows, target_os = "macos"))]
    fn mode(mode: CaptureMode, label: &'static str, width: f32) -> Self {
        Self {
            action: Action::Edit(EditAction::Mode(mode)),
            label,
            width,
            group: Group::Modes,
        }
    }
}

fn commands(editor: &Editor, _compact: bool) -> Vec<Item> {
    let mut items = Vec::with_capacity(7);
    #[cfg(any(windows, target_os = "macos"))]
    items.extend([
        Item::mode(CaptureMode::Snapshot, "Снимок", 86.),
        Item::mode(CaptureMode::Gif, "GIF", 50.),
        Item::mode(CaptureMode::Video, "Видео", 76.),
    ]);
    match editor.mode {
        CaptureMode::Snapshot => {
            #[cfg(any(windows, target_os = "macos"))]
            items.push(Item::output(Action::Copy, "Копировать", 136.));
            items.push(Item::output(Action::Save, "Сохранить", 128.));
            items.push(Item::output(Action::Close, "", 36.));
        }
        #[cfg(any(windows, target_os = "macos"))]
        CaptureMode::Gif => {
            items.push(Item::output(
                Action::StartRecording,
                "Начать запись GIF",
                180.,
            ));
            items.push(Item::output(Action::Close, "Отмена", 92.));
        }
        #[cfg(any(windows, target_os = "macos"))]
        CaptureMode::Video => {
            for (input, name, width) in [
                (AudioInput::Microphone, "Микрофон", 122.),
                (AudioInput::System, "Системный звук", 162.),
            ] {
                items.push(Item::output(
                    Action::Command(Command::ToggleAudio(input)),
                    if _compact { "" } else { name },
                    if _compact { 40. } else { width },
                ));
            }
            items.push(Item::output(Action::RecordVideo, "Начать запись", 152.));
            items.push(Item::output(Action::Close, "Отмена", 90.));
        }
    }
    items
}

impl Toolbar {
    pub(super) fn layout(
        editor: &Editor,
        selection: Option<Rect>,
        drag_origin: Option<Rect>,
        window: Rect,
        scale: f32,
        obstacles: &[Rect],
    ) -> Self {
        use crate::settings::ShotAction;
        if selection.is_some() && !editor.selection_confirmed() {
            return Self::default();
        }
        let scale = scale.min(window.width() / 632.).min(window.height() / 356.);
        let w = window.width();
        let h = window.height();
        let compact = w < 850. * scale || h < 450. * scale;
        let items = commands(editor, compact);
        let hint = if selection.is_none() {
            Some(match editor.after_selection {
                Some(ShotAction::Copy) => "Отпустите кнопку, чтобы скопировать · Esc для отмены",
                Some(ShotAction::Save) => "Отпустите кнопку, чтобы сохранить PNG · Esc для отмены",
                _ => "Протяните рамку · Enter для всего экрана · Esc для отмены",
            })
        } else if editor.mode != CaptureMode::Snapshot && editor.has_committed_marks() {
            Some("Запишется живой экран без разметки")
        } else {
            None
        };
        let mut toolbar = Self {
            hint,
            scale,
            ..Self::default()
        };
        let gap = (10. * scale).ceil();
        let spacing = |i: usize| {
            if i == 0 {
                0.
            } else if items[i - 1].group != items[i].group {
                16.
            } else {
                4.
            }
        };
        let row: f32 = items
            .iter()
            .enumerate()
            .map(|(i, item)| item.width + spacing(i))
            .sum();
        let line = if hint.is_some() { 28. } else { 0. };
        let width = ((row + 16.).max(if hint.is_some() { 476. } else { 0. }) * scale).round();
        let height = ((52. + line) * scale).round();
        let candidates = if let Some(r) = selection {
            let mut x = r.right() - width;
            // Preserve a free lane for the vertical tools on short displays.
            if compact && editor.mode == CaptureMode::Snapshot && w - width < 108. * scale {
                x = if r.right() > w / 2. {
                    x.max(52. * scale)
                } else {
                    0.
                };
            }
            let above = r.top() - height - gap;
            let below = r.bottom() + gap;
            let keep_above = drag_origin.is_some_and(|start| {
                start.bottom() + gap + height > h && start.top() >= gap + height && above >= 0.
            });
            let outside = if below + height <= h && !keep_above {
                below
            } else {
                above
            };
            let inside = r.bottom() - height - gap;
            let y = if outside >= 0. { outside } else { inside };
            // The dimension badge may be the only obstacle just above a narrow crop.
            let over_badge = if above >= 0. {
                (above - 36. * scale).max(0.)
            } else {
                y
            };
            [(x, y), (x, over_badge), (x, inside), (x, r.top() + gap)]
        } else {
            [((w - width) * 0.5, 24. * scale); 4]
        };
        let output = place(window, (width, height), &candidates, obstacles, 2. * scale)
            .or_else(|| place(window, (width, height), &candidates, &[], 0.));
        let Some(output) = output else { return toolbar };
        toolbar.panels[1] = Some(output);
        let mut left = output.left() + (width - row * scale) * 0.5;
        let top = output.bottom() - 46. * scale;
        for (i, item) in items.iter().enumerate() {
            left += spacing(i) * scale;
            toolbar.add(editor, *item, left, top, 40.);
            left += item.width * scale;
        }
        let Some(r) = selection.filter(|_| editor.mode == CaptureMode::Snapshot) else {
            return toolbar;
        };
        let mut reserved = obstacles.to_vec();
        reserved.push(output);
        let side = if compact { 32. } else { 36. };
        let step = side + if compact { 2. } else { 4. };
        let tool_width = (side + 12.) * scale;
        let tool_height = (step * 7. + side + 20.) * scale;
        let keep_left = drag_origin.is_some_and(|start| {
            start.right() + gap + tool_width > w
                && start.left() >= gap + tool_width
                && r.left() >= gap + tool_width
        });
        let x = if r.right() + gap + tool_width <= w && !keep_left {
            r.right() + gap
        } else if r.left() >= tool_width + gap {
            r.left() - tool_width - gap
        } else {
            r.right() - tool_width - gap
        };
        let y = r.bottom() - tool_height;
        let candidates = [
            (x, y),
            (x, output.top() - gap - tool_height),
            (x, output.bottom() + gap),
            (w - tool_width - gap, y),
            (gap, y),
        ];
        let tools = place(
            window,
            (tool_width, tool_height),
            &candidates,
            &reserved,
            2. * scale,
        )
        .or_else(|| {
            place(
                window,
                (tool_width, tool_height),
                &candidates,
                &[output],
                0.,
            )
        });
        let Some(tools) = tools else { return toolbar };
        toolbar.panels[0] = Some(tools);
        for (i, action) in TOOLS.into_iter().enumerate() {
            let y = 6. + step * i as f32 + if i >= 5 { 8. } else { 0. };
            toolbar.add(
                editor,
                Item {
                    action,
                    label: "",
                    width: side,
                    group: Group::Tools,
                },
                tools.left() + 6. * scale,
                tools.top() + y * scale,
                side,
            );
        }
        reserved.push(tools);
        if editor.choosing_width {
            let (ww, hh) = (224. * scale, 68. * scale);
            let at = [
                (tools.right() + gap, tools.bottom() - hh),
                (tools.left() - gap - ww, tools.bottom() - hh),
            ];
            if let Some(popup) = place(window, (ww, hh), &at, &reserved, 3. * scale) {
                toolbar.popup = Some(popup);
                for (i, (width, label)) in STROKE_WIDTHS
                    .into_iter()
                    .zip(["2", "3", "5", "8"])
                    .enumerate()
                {
                    let item = Item {
                        action: Action::Edit(EditAction::SetWidth(width)),
                        label,
                        group: Group::Popup,
                        width: 50.,
                    };
                    toolbar.add(
                        editor,
                        item,
                        popup.left() + (6. + 54. * i as f32) * scale,
                        popup.top() + 6. * scale,
                        56.,
                    );
                }
            }
        }
        toolbar
    }

    fn add(&mut self, editor: &Editor, item: Item, x: f32, y: f32, height: f32) {
        let Item {
            action,
            label,
            width,
            group,
        } = item;
        let Some(bounds) = Rect::from_ltrb(
            x.round(),
            y.round(),
            (x + width * self.scale).round(),
            (y + height * self.scale).round(),
        ) else {
            return;
        };
        let enabled = match action {
            Action::Edit(EditAction::Undo) => editor.can_undo(),
            Action::Save => editor.can_export(),
            #[cfg(any(windows, target_os = "macos"))]
            Action::Copy => editor.can_export(),
            #[cfg(any(windows, target_os = "macos"))]
            Action::StartRecording | Action::RecordVideo => editor.can_start(editor.mode),
            _ => true,
        };
        let selected = match action {
            Action::Edit(EditAction::Tool(tool)) => tool == editor.tool,
            Action::Edit(EditAction::Color) => editor.palette.is_some(),
            Action::Edit(EditAction::Width) => editor.choosing_width,
            Action::Edit(EditAction::SetWidth(w)) => f32::from(w) == editor.width,
            #[cfg(any(windows, target_os = "macos"))]
            Action::Edit(EditAction::Mode(mode)) => mode == editor.mode,
            #[cfg(any(windows, target_os = "macos"))]
            Action::Command(Command::ToggleAudio(input)) => editor.audio.enabled(input),
            _ => false,
        };
        if let Some(slot) = self.slots.iter_mut().find(|slot| slot.is_none()) {
            *slot = Some(Button {
                target: Target::button(bounds, action, group, enabled),
                selected,
                swatch: if action == Action::Edit(EditAction::Color) {
                    editor.color()
                } else {
                    [0; 3]
                },
                width: if action == Action::Edit(EditAction::Width) {
                    editor.width
                } else {
                    0.
                },
                label,
                visual: Visual::default(),
            });
        }
    }

    pub(super) fn buttons(&self) -> impl Iterator<Item = &Button> {
        self.slots.iter().flatten()
    }

    pub(super) fn targets(&self) -> impl Iterator<Item = Target> {
        self.panels
            .into_iter()
            .chain([self.popup])
            .flatten()
            .map(|rect| Target::pointer(rect, Action::PanelBackground))
            .chain(self.buttons().map(|button| button.target))
    }
}

#[cfg(all(test, windows))]
pub(crate) fn tool_center(
    selection: Rect,
    w: i32,
    h: i32,
    scale: f32,
    tool: Tool,
) -> Option<(i32, i32)> {
    let editor = Editor::new(crate::model::Capture {
        pixels: Pixmap::new(1, 1)?,
        display: None,
        selected: true,
    });
    let bar = Toolbar::layout(
        &editor,
        Some(selection),
        None,
        Rect::from_xywh(0., 0., w as f32, h as f32)?,
        scale,
        &[],
    );
    let rect = bar
        .buttons()
        .find(|button| button.target.action == Action::Edit(EditAction::Tool(tool)))?
        .target
        .bounds;
    Some((
        (rect.left() + rect.width() / 2.) as i32,
        (rect.top() + rect.height() / 2.) as i32,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(any(windows, target_os = "macos"))]
    #[test]
    fn recording_at_each_screen_corner_accepts_click_enter_and_space() {
        use crate::model::{Capture, Point};
        use crate::window::controls::{Interaction, Press, editor_key, target_at};
        use winit::keyboard::NamedKey;

        let mut editor = Editor::new(Capture {
            pixels: Pixmap::new(600, 400).unwrap(),
            display: None,
            selected: true,
        });
        editor.set_mode(CaptureMode::Video);
        for (x, y) in [(0., 0.), (1320., 0.), (0., 680.), (1320., 680.)] {
            let selection = Rect::from_xywh(x, y, 600., 400.);
            let bar = Toolbar::layout(
                &editor,
                selection,
                None,
                Rect::from_xywh(0., 0., 1920., 1080.).unwrap(),
                1.5,
                &[],
            );
            let targets: Vec<_> = bar.targets().collect();
            let button = targets
                .iter()
                .find(|t| t.action == Action::RecordVideo)
                .unwrap();
            let r = button.bounds;
            assert!(r.left() >= 0. && r.top() >= 0. && r.right() <= 1920. && r.bottom() <= 1080.);
            let point = Point::new(r.x() + r.width() / 2., r.y() + r.height() / 2.);
            let mut state = Interaction::default();
            let hit = target_at(&targets, point).unwrap();
            assert!(matches!(state.press(Some(hit)), Press::Control));
            assert_eq!(state.release(Some(hit.action)), Some(Action::RecordVideo));
            state.keyboard_focus(Some(Action::Command(Command::ToggleAudio(
                AudioInput::System,
            ))));
            editor_key(&targets, &mut state, NamedKey::ArrowRight, false, false);
            for key in [NamedKey::Enter, NamedKey::Space] {
                assert_eq!(
                    editor_key(&targets, &mut state, key, false, false),
                    crate::window::KeyOutcome::Action(Action::RecordVideo)
                );
                assert_eq!(
                    editor_key(&targets, &mut state, key, false, true),
                    crate::window::KeyOutcome::Consumed
                );
            }
        }
    }

    #[test]
    fn move_icon_reuses_the_mask_at_each_display_scale() {
        let editor = Editor::new(crate::model::Capture {
            pixels: Pixmap::new(600, 400).unwrap(),
            display: None,
            selected: true,
        });
        let mut icons = ToolbarIcons::default();
        for scale in [1., 1.25, 1.5, 2.] {
            let bar = Toolbar::layout(
                &editor,
                Rect::from_xywh(100., 100., 600., 400.),
                None,
                Rect::from_xywh(0., 0., 1920., 1080.).unwrap(),
                scale,
                &[],
            );
            let index = bar
                .buttons()
                .position(|b| b.target.action == TOOLS[0])
                .unwrap();
            icons.update(&bar, true);
            let image = icons.images().nth(index).unwrap().unwrap();
            assert_eq!(image.width(), (20. * scale) as u32);
            assert!(image.pixels().iter().any(|pixel| pixel.alpha() >= 230));
            let ptr = image.data().as_ptr();
            icons.update(&bar, true);
            assert_eq!(
                ptr,
                icons.images().nth(index).unwrap().unwrap().data().as_ptr()
            );
        }
    }

    #[test]
    fn embedded_masks_render_each_requested_size() {
        let masks: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/copy.mask"));
        for size in [16, 20, 25, 28, 30, 40, 50] {
            let image = raster_icon(masks, size, true, true).unwrap();
            assert!(image.pixels().iter().any(|pixel| pixel.alpha() == 0));
            assert!(image.pixels().iter().any(|pixel| pixel.alpha() > 200));
        }
    }
}
