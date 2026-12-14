use super::*;
use winit::{
    event::{ElementState, MouseButton, WindowEvent},
    keyboard::{Key, NamedKey},
    window::WindowId,
};
impl Hud {
    pub fn event(&mut self, id: WindowId, event: &WindowEvent) -> Option<HudAction> {
        let zone = self.widgets.iter().find(|w| w.window.id() == id)?.zone;
        let part = zone.part;
        let clickable = part.interactive()
            && self
                .status
                .as_ref()
                .is_some_and(|s| !matches!(s.stage, Stage::Finishing { .. }));
        let countdown = self
            .status
            .as_ref()
            .is_some_and(|s| matches!(s.stage, Stage::Countdown(_)));
        let mut action = HudAction::Handled;
        match event {
            WindowEvent::Moved(_)
            | WindowEvent::Resized(_)
            | WindowEvent::ScaleFactorChanged { .. } => self.moved = true,
            WindowEvent::RedrawRequested
            | WindowEvent::ThemeChanged(_)
            | WindowEvent::Focused(true) => self.dirty = true,
            WindowEvent::CursorEntered { .. } if clickable => self.pointer(part, true),
            WindowEvent::CursorMoved { position, .. } if clickable => {
                // Pointer capture can keep delivering events to this window
                // after a press has left it. A drag out cancels the gesture.
                let area = zone.rect;
                let inside = (0.0..f64::from(area.width())).contains(&position.x)
                    && (0.0..f64::from(area.height())).contains(&position.y);
                self.pointer(part, inside);
            }
            WindowEvent::CursorLeft { .. } | WindowEvent::Focused(false) if clickable => {
                self.pointer(part, false);
                self.dirty = true;
            }
            WindowEvent::MouseInput {
                state,
                button: MouseButton::Left,
                ..
            } if clickable => {
                action = self.button(part, *state);
            }
            WindowEvent::KeyboardInput { event: key, .. }
                if part == Part::Button && clickable && key.state == ElementState::Pressed =>
            {
                if button_key(&key.logical_key, key.repeat, countdown) {
                    action = HudAction::Stop;
                }
            }
            WindowEvent::CloseRequested if part == Part::Button && clickable => {
                action = HudAction::Stop
            }
            _ => {}
        }
        Some(action)
    }

    pub(super) fn pointer(&mut self, part: Part, inside: bool) {
        let hovered = self.hover.is_some_and(|(current, _)| part == current);
        self.dirty |= hovered != inside;
        if inside && !hovered {
            self.hover = Some((part, Instant::now()));
            self.pressed = self.pressed.filter(|&current| part == current);
        } else if !inside {
            self.hover = self.hover.filter(|(current, _)| part != *current);
            self.pressed = self.pressed.filter(|&current| part != current);
        }
    }

    pub(super) fn button(&mut self, part: Part, state: ElementState) -> HudAction {
        self.dirty = true;
        match state {
            ElementState::Pressed => {
                self.pointer(part, true);
                self.pressed = Some(part);
            }
            ElementState::Released => {
                if self.pressed.take() == Some(part)
                    && self.hover.is_some_and(|(current, _)| current == part)
                {
                    return match part {
                        Part::Button => HudAction::Stop,
                        Part::Highlight => HudAction::ToggleHighlight,
                        _ => HudAction::Handled,
                    };
                }
            }
        }
        HudAction::Handled
    }
}

pub(super) fn button_key(key: &Key, repeat: bool, countdown: bool) -> bool {
    !repeat
        && (matches!(key, Key::Named(NamedKey::Enter | NamedKey::Space))
            || (countdown && *key == Key::Named(NamedKey::Escape)))
}
