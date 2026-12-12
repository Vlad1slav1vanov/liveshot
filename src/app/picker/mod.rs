use super::{App, Event};
use crate::{
    capture::{PickerDesktop, capture_picker_desktop, physical_cursor},
    controls::clipboard,
    window::picker::PickerWindow,
};
use anyhow::{Context, Result};
use std::{thread, time::Duration};
use windows_sys::Win32::Graphics::Dwm::DwmFlush;
use winit::{
    event::{ElementState, MouseButton, WindowEvent},
    event_loop::ActiveEventLoop,
    keyboard::{Key, NamedKey},
    window::WindowId,
};

pub(super) enum Picker {
    Idle,
    Preparing(u64),
    Choosing(Session),
}

impl Picker {
    pub fn owns_window(&self, id: WindowId) -> bool {
        matches!(self, Self::Choosing(session) if session.window_index(id).is_some())
    }

    fn is_preparing(&self, id: u64) -> bool {
        matches!(self, Self::Preparing(current) if *current == id)
    }
}

pub(super) struct Session {
    desktop: PickerDesktop,
    windows: Vec<PickerWindow>,
    hover: Option<(usize, (u32, u32))>,
    pressed: Option<WindowId>,
    copy_error: Option<&'static str>,
}

impl Session {
    fn open(el: &ActiveEventLoop, mut desktop: PickerDesktop) -> Result<Self> {
        desktop.validate()?;
        // Keep every window hidden until the entire set can be shown.
        let windows = std::mem::take(&mut desktop.frames)
            .into_iter()
            .map(|frame| PickerWindow::new(el, frame))
            .collect::<Result<Vec<_>>>()?;
        desktop.validate()?;
        let mut session = Self {
            desktop,
            windows,
            hover: None,
            pressed: None,
            copy_error: None,
        };
        session.update_hover(physical_cursor()?);
        for window in &session.windows {
            window.ui.window.set_visible(true);
            window.ui.window.request_redraw();
        }
        let focus = session.hover.map_or(0, |(index, _)| index);
        session.windows[focus].ui.window.focus_window();
        Ok(session)
    }

    fn window_index(&self, id: WindowId) -> Option<usize> {
        self.windows
            .iter()
            .position(|window| window.ui.window.id() == id)
    }

    fn update_hover(&mut self, position: (i32, i32)) {
        let next = self
            .windows
            .iter()
            .enumerate()
            .find_map(|(index, window)| window.pixel_at(position).map(|pixel| (index, pixel)));
        if self.hover == next {
            return;
        }
        if let Some((old, _)) = self.hover {
            self.windows[old].ui.window.request_redraw();
        }
        self.hover = next;
        if let Some((index, _)) = next {
            self.windows[index].ui.window.request_redraw();
        }
    }
}

impl App {
    pub(super) fn select_color(&mut self, el: &ActiveEventLoop, from_menu: bool) {
        let dismiss = self.ui.is_some() || from_menu;
        if let Some(ui) = &self.ui {
            ui.window.set_visible(false);
        }
        self.close();
        self.next_picker_id = self.next_picker_id.wrapping_add(1);
        let id = self.next_picker_id;
        self.picker = Picker::Preparing(id);

        let proxy = self.proxy.clone();
        if let Err(error) = thread::Builder::new()
            .name("liveshot-picker".into())
            .spawn(move || {
                if dismiss {
                    // Closing a popup exposes other windows, whose repaint can lag our own DWM flush.
                    thread::sleep(Duration::from_millis(70));
                    unsafe { DwmFlush() };
                }
                let _ = proxy.send_event(Event::PickerCaptured(id, capture_picker_desktop()));
            })
        {
            self.fail_picker(el, error.into());
        }
    }

    pub(super) fn picker_captured(
        &mut self,
        el: &ActiveEventLoop,
        id: u64,
        result: Result<PickerDesktop>,
    ) {
        if !self.picker.is_preparing(id) {
            return;
        }
        match result.and_then(|desktop| Session::open(el, desktop)) {
            Ok(session) => self.picker = Picker::Choosing(session),
            Err(error) => self.fail_picker(el, error),
        }
    }

    pub(super) fn validate_picker_displays(&mut self, el: &ActiveEventLoop) {
        if let Picker::Choosing(session) = &self.picker
            && let Err(error) = session.desktop.validate().and_then(|()| {
                session
                    .windows
                    .iter()
                    .try_for_each(PickerWindow::validate_geometry)
            })
        {
            self.fail_picker(el, error);
        }
    }

    pub(super) fn picker_input(
        &mut self,
        el: &ActiveEventLoop,
        id: WindowId,
        event: WindowEvent,
    ) -> Result<()> {
        let Picker::Choosing(session) = &mut self.picker else {
            return Ok(());
        };
        let Some(index) = session.window_index(id) else {
            return Ok(());
        };
        match event {
            WindowEvent::CloseRequested | WindowEvent::Destroyed => self.finish_picker(),
            WindowEvent::KeyboardInput { event, .. }
                if event.state.is_pressed()
                    && event.logical_key == Key::Named(NamedKey::Escape) =>
            {
                self.finish_picker();
            }
            WindowEvent::CursorMoved { .. } | WindowEvent::CursorLeft { .. } => {
                session.update_hover(physical_cursor()?);
            }
            WindowEvent::Focused(false) if session.pressed == Some(id) => session.pressed = None,
            WindowEvent::MouseInput {
                state: ElementState::Pressed,
                button: MouseButton::Left,
                ..
            } => {
                session.pressed = Some(id);
            }
            WindowEvent::MouseInput {
                state: ElementState::Released,
                button: MouseButton::Left,
                ..
            } if session.pressed.take() == Some(id) => {
                session.desktop.validate()?;
                session.update_hover(physical_cursor()?);
                if let Some((index, pixel)) = session.hover {
                    let window = &session.windows[index];
                    let hex = window
                        .hex(pixel)
                        .context("Не удалось прочитать цвет пикселя")?;
                    match clipboard::copy_text(&window.ui.window, &hex) {
                        Ok(()) => self.finish_picker(),
                        Err(error) => {
                            eprintln!("{error:#}");
                            session.copy_error = Some("Буфер обмена недоступен");
                            window.ui.window.request_redraw();
                        }
                    }
                }
            }
            WindowEvent::Moved(_)
            | WindowEvent::Resized(_)
            | WindowEvent::ScaleFactorChanged { .. } => {
                self.validate_picker_displays(el);
            }
            WindowEvent::RedrawRequested => {
                let pixel = session
                    .hover
                    .filter(|(hovered, _)| *hovered == index)
                    .map(|(_, p)| p);
                session.windows[index].draw(pixel, session.copy_error)?;
            }
            _ => {}
        }
        Ok(())
    }

    fn finish_picker(&mut self) {
        self.picker = Picker::Idle;
    }

    pub(super) fn fail_picker(&mut self, el: &ActiveEventLoop, error: anyhow::Error) {
        self.finish_picker();
        self.notice(el, format!("Пипетка. {error:#}"));
    }
}

#[cfg(test)]
mod tests;
