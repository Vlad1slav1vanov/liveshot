use super::{
    Action, KeyOutcome, Press, WindowUi,
    controls::{self, hit, target_at},
    widgets,
};
use crate::model::Point;
use std::time::Instant;
use tiny_skia::Rect;
use winit::{event_loop::ActiveEventLoop, keyboard::NamedKey, window::CursorIcon};
impl WindowUi {
    pub fn hit(&self, p: Point) -> Option<Action> {
        hit(&self.hits, p)
    }

    pub(crate) fn move_pointer(&mut self, point: Point, editor: bool) -> bool {
        if self.pointer == Some(point) {
            return false;
        }
        self.pointer = Some(point);
        self.interaction
            .pointer_moved(target_at(&self.hits, point), Instant::now(), editor)
    }

    pub(crate) fn pointer_left(&mut self) {
        self.pointer = None;
        self.interaction.pointer_moved(None, Instant::now(), true);
    }

    pub(crate) fn canvas_active(&mut self, active: bool) {
        self.interaction.canvas_active(active);
        if active {
            self.control_update_at = None;
        }
    }

    pub(crate) fn pointer_press(&mut self) -> Press {
        let target = self.pointer.and_then(|point| target_at(&self.hits, point));
        self.interaction.pointer_moved(target, Instant::now(), true);
        self.interaction.press(target)
    }

    pub(crate) fn pointer_release(&mut self) -> Option<Action> {
        self.interaction
            .release(self.pointer.and_then(|point| hit(&self.hits, point)))
    }

    pub(crate) fn cancel_press(&mut self) {
        self.interaction.cancel_press();
    }

    pub(crate) fn editor_key(
        &mut self,
        key: NamedKey,
        backwards: bool,
        repeat: bool,
    ) -> KeyOutcome {
        controls::editor_key(&self.hits, &mut self.interaction, key, backwards, repeat)
    }

    pub(crate) fn hit_bounds(&self, action: Action) -> Option<Rect> {
        self.hits
            .iter()
            .rev()
            .find(|target| target.action == action)
            .map(|target| target.bounds)
    }

    pub(crate) fn set_cursor(&mut self, cursor: CursorIcon) {
        if self.cursor != Some(cursor) {
            self.window.set_cursor(cursor);
            self.cursor = Some(cursor);
        }
    }

    pub(crate) fn set_pipette_cursor(&mut self, el: &ActiveEventLoop) {
        if self.cursor.is_none() {
            return;
        }
        if self.pipette.is_none() {
            self.pipette = widgets::pipette().map(|image| el.create_custom_cursor(image));
        }
        if let Some(cursor) = &self.pipette {
            self.window.set_cursor(cursor.clone());
            self.cursor = None;
        } else {
            self.set_cursor(CursorIcon::Crosshair);
        }
    }
}
