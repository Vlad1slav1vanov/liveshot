use super::{
    Action,
    damage::union,
    widgets::{ACCENT, INK},
};
use crate::{
    editor::{EditAction, Editor, Tool},
    model::Point,
};
use tiny_skia::Rect;

#[derive(Clone, Copy, PartialEq)]
pub(super) struct Button {
    pub bounds: Rect,
    pub label_at: Point,
    pub label: &'static str,
    pub action: Action,
    pub color: [u8; 3],
}

impl Button {
    pub fn painted_bounds(&self, scale: f32) -> Rect {
        // Include glyph overhang, including for system font fallback.
        let margin = 20. * scale;
        Rect::from_ltrb(
            self.bounds.left() - margin,
            self.bounds.top() - margin,
            self.bounds.right() + margin,
            self.bounds.bottom() + margin,
        )
        .unwrap_or(self.bounds)
    }
}

#[derive(Default, PartialEq)]
pub(super) struct Toolbar([Option<Button>; 9]);

impl Toolbar {
    fn items(width: u32) -> [(&'static str, Action, f32); 9] {
        [
            ("Область", Action::Edit(EditAction::Tool(Tool::Select)), 73.),
            ("Стрелка", Action::Edit(EditAction::Tool(Tool::Arrow)), 73.),
            ("Рамка", Action::Edit(EditAction::Tool(Tool::Box)), 58.),
            ("Перо", Action::Edit(EditAction::Tool(Tool::Pen)), 54.),
            ("Текст", Action::Edit(EditAction::Tool(Tool::Text)), 56.),
            ("Цвет", Action::Edit(EditAction::Color), 53.),
            (
                match width {
                    2 => "2 px",
                    5 => "5 px",
                    8 => "8 px",
                    _ => "3 px",
                },
                Action::Edit(EditAction::Width),
                48.,
            ),
            ("Отмена", Action::Edit(EditAction::Undo), 68.),
            ("Сохранить", Action::Save, 91.),
        ]
    }

    pub(super) fn labels() -> impl Iterator<Item = &'static str> {
        Self::items(3).into_iter().map(|(label, _, _)| label)
    }

    pub fn layout(editor: &Editor, selection: Option<Rect>, w: f32, h: f32, scale: f32) -> Self {
        let Some(selection) = selection else {
            return Self::default();
        };
        let items = Self::items(editor.width as u32);

        let available = (w / scale - 8.).max(92.);
        let total: f32 = items.iter().map(|(_, _, width)| width + 2.).sum();
        let x = (selection.left() / scale)
            .min(w / scale - total - 4.)
            .max(4.);
        let lines = if total <= available {
            1.
        } else {
            (total / (available - 90.).max(1.)).ceil()
        };
        let bar_h = (lines * 34.).min(h / scale);
        let mut y = if selection.bottom() / scale + bar_h + 6. <= h / scale {
            selection.bottom() / scale + 4.
        } else {
            (selection.top() / scale - bar_h - 4.).max(2.)
        };

        let mut at = x;
        Self(items.map(|(label, action, width)| {
            if at > x && at + width > w / scale - 2. {
                at = x;
                y += 34.;
            }
            let color = match action {
                Action::Edit(EditAction::Tool(tool)) if tool == editor.tool => ACCENT,
                Action::Edit(EditAction::Color) => editor.color(),
                Action::Save => [27, 110, 73],
                _ => INK,
            };
            let bounds = Rect::from_xywh(at * scale, y * scale, width * scale, 32. * scale);
            let label_at = Point::new((at + 8.) * scale, (y + 7.) * scale);
            at += width + 2.;
            bounds.map(|bounds| Button {
                bounds,
                label_at,
                label,
                action,
                color,
            })
        }))
    }

    pub fn buttons(&self) -> impl Iterator<Item = &Button> {
        self.0.iter().flatten()
    }

    pub fn painted_bounds(&self, scale: f32) -> Option<Rect> {
        self.buttons()
            .map(|button| button.painted_bounds(scale))
            .reduce(union)
    }
}
