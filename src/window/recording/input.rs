use super::*;
use winit::{
    event::{ElementState, MouseButton, WindowEvent},
    keyboard::{Key, NamedKey},
    window::WindowId,
};
impl Hud {
    pub fn event(&mut self, id: WindowId, event: &WindowEvent) -> Option<bool> {
        let w = self.widgets.iter().find(|w| w.window.id() == id)?;
        let clickable = w.zone.part == Part::Button
            && self
                .status
                .as_ref()
                .is_some_and(|s| !matches!(s.stage, Stage::Finishing { .. }));
        let countdown = self
            .status
            .as_ref()
            .is_some_and(|s| matches!(s.stage, Stage::Countdown(_)));
        let mut stop = false;
        match event {
            WindowEvent::Moved(_)
            | WindowEvent::Resized(_)
            | WindowEvent::ScaleFactorChanged { .. } => self.moved = true,
            WindowEvent::RedrawRequested
            | WindowEvent::ThemeChanged(_)
            | WindowEvent::Focused(true) => self.dirty = true,
            WindowEvent::CursorEntered { .. } if clickable => self.pointer(true),
            WindowEvent::CursorMoved { position, .. } if clickable => {
                // Pointer capture can keep delivering events to this window
                // after a press has left it. A drag out cancels the gesture.
                let area = w.zone.rect;
                let inside = (0.0..f64::from(area.width())).contains(&position.x)
                    && (0.0..f64::from(area.height())).contains(&position.y);
                self.pointer(inside);
            }
            WindowEvent::CursorLeft { .. } | WindowEvent::Focused(false) if clickable => {
                self.pointer(false);
                self.dirty = true;
            }
            WindowEvent::MouseInput {
                state,
                button: MouseButton::Left,
                ..
            } if clickable => {
                stop = self.button(*state);
            }
            WindowEvent::KeyboardInput { event: key, .. }
                if clickable && key.state == ElementState::Pressed =>
            {
                stop = button_key(&key.logical_key, key.repeat, countdown);
            }
            WindowEvent::CloseRequested if clickable => stop = true,
            _ => {}
        }
        Some(stop)
    }

    pub(super) fn pointer(&mut self, inside: bool) {
        self.dirty |= self.hover.is_some() != inside;
        if inside {
            self.hover.get_or_insert_with(Instant::now);
        } else {
            self.hover = None;
            self.pressed = false;
        }
    }

    pub(super) fn button(&mut self, state: ElementState) -> bool {
        self.dirty = true;
        match state {
            ElementState::Pressed => {
                self.pointer(true);
                self.pressed = true;
                false
            }
            ElementState::Released => std::mem::take(&mut self.pressed) && self.hover.is_some(),
        }
    }
}

pub(super) fn button_key(key: &Key, repeat: bool, countdown: bool) -> bool {
    !repeat
        && (matches!(key, Key::Named(NamedKey::Enter | NamedKey::Space))
            || (countdown && *key == Key::Named(NamedKey::Escape)))
}
