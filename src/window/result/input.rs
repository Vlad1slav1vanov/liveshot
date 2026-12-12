use super::{Action, Card, Instant, Kind};
use anyhow::Result;
use winit::{
    event::{ElementState, MouseButton, WindowEvent},
    keyboard::{Key, NamedKey},
    window::CursorIcon,
};
impl Card {
    pub(crate) fn actions(kind: Kind) -> &'static [Action] {
        use Action::*;
        match kind {
            Kind::Clipboard => &[Close],
            Kind::Png => &[Copy, Open, Folder, Close],
            _ => &[Open, Folder, Close],
        }
    }

    pub(crate) fn input(&mut self, event: &WindowEvent) -> Result<Option<Action>> {
        let mut command = None;
        match event {
            WindowEvent::CloseRequested => return Ok(Some(Action::Close)),
            WindowEvent::RedrawRequested => {
                self.draw()?;
                return Ok(None);
            }
            WindowEvent::Focused(focus) => {
                self.focus = *focus;
                self.pressed = None;
                self.backwards = false;
            }
            WindowEvent::CursorLeft { .. } => {
                self.hover = false;
                self.highlighted = None;
                self.pressed = None;
            }
            WindowEvent::CursorMoved { position, .. } => {
                self.hover = true;
                let point = position.to_logical::<f32>(self.ui.window.scale_factor());
                let next = self
                    .buttons()
                    .find(|(_, rect)| {
                        point.x >= rect.left()
                            && point.y >= rect.top()
                            && point.x < rect.right()
                            && point.y < rect.bottom()
                    })
                    .map(|(action, _)| action);
                if self.highlighted == next {
                    return Ok(None);
                }
                self.highlighted = next;
                self.ui.window.set_cursor(if next.is_some() {
                    CursorIcon::Pointer
                } else {
                    CursorIcon::Default
                });
            }
            WindowEvent::MouseInput {
                button: MouseButton::Left,
                state,
                ..
            } => {
                if *state == ElementState::Pressed {
                    self.pressed = self.highlighted;
                } else if self.pressed.take() == self.highlighted {
                    command = self.highlighted;
                }
            }
            WindowEvent::ModifiersChanged(mods) => self.backwards = mods.state().shift_key(),
            WindowEvent::KeyboardInput {
                event,
                is_synthetic: false,
                ..
            } if event.state.is_pressed() && !event.repeat => {
                let actions = Self::actions(self.outcome.kind);
                let current = actions
                    .iter()
                    .position(|a| *a == self.selected)
                    .unwrap_or_default();
                match event.logical_key {
                    Key::Named(NamedKey::Escape) => return Ok(Some(Action::Close)),
                    Key::Named(NamedKey::Tab | NamedKey::ArrowRight | NamedKey::ArrowLeft) => {
                        let backwards = event.logical_key == Key::Named(NamedKey::ArrowLeft)
                            || event.logical_key == Key::Named(NamedKey::Tab) && self.backwards;
                        self.selected = actions[(current
                            + if backwards { actions.len() - 1 } else { 1 })
                            % actions.len()];
                    }
                    Key::Named(NamedKey::Enter | NamedKey::Space) => command = Some(self.selected),
                    _ => {}
                }
            }
            WindowEvent::Resized(_)
            | WindowEvent::ThemeChanged(_)
            | WindowEvent::ScaleFactorChanged { .. } => {}
            _ => return Ok(None),
        }
        self.idle = Some(Instant::now());
        self.ui.window.request_redraw();
        Ok(command)
    }
}
