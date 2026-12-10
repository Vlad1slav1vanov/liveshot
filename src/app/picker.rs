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
        self.busy = true;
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
        self.busy = false;
    }

    pub(super) fn fail_picker(&mut self, el: &ActiveEventLoop, error: anyhow::Error) {
        self.finish_picker();
        self.notice(el, format!("Пипетка. {error:#}"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Capture, Display};
    use tiny_skia::{Color, Pixmap};
    use winit::{
        application::ApplicationHandler, dpi::PhysicalSize, event_loop::EventLoop,
        platform::windows::EventLoopBuilderExtWindows,
    };

    #[test]
    fn picker_accepts_an_asynchronous_result_only_for_its_current_request() {
        assert!(!Picker::Idle.is_preparing(12));
        assert!(!Picker::Preparing(13).is_preparing(12));
        assert!(Picker::Preparing(13).is_preparing(13));
    }

    #[test]
    #[ignore = "opens test windows and requires a Windows desktop"]
    fn picker_two_windows_route_preview_and_close_on_cancel_or_geometry_change() {
        struct Check {
            app: App,
            ran: bool,
        }

        impl ApplicationHandler<Event> for Check {
            fn resumed(&mut self, el: &ActiveEventLoop) {
                let mut desktop = test_desktop();
                desktop.frames[1].display = None;
                self.app.picker = Picker::Preparing(1);
                self.app.busy = true;
                self.app.picker_captured(el, 1, Ok(desktop));
                assert!(matches!(self.app.picker, Picker::Idle));
                assert!(!self.app.busy);
                self.app.close();

                let old_windows = open_test_windows(&mut self.app, el, 2);
                self.app
                    .window_event(el, old_windows[1].id(), WindowEvent::CloseRequested);
                assert!(matches!(self.app.picker, Picker::Idle));
                assert!(
                    old_windows
                        .iter()
                        .all(|window| window.is_visible() == Some(false))
                );

                let moved = open_test_windows(&mut self.app, el, 3);
                let _ = moved[1].request_inner_size(PhysicalSize::new(120, 100));
                self.app.validate_picker_displays(el);
                assert!(matches!(self.app.picker, Picker::Idle));
                assert!(
                    moved
                        .iter()
                        .all(|window| window.is_visible() == Some(false))
                );
                assert!(self.app.notice.contains("Границы окна пипетки изменились"));
                self.app.close();
                open_test_windows(&mut self.app, el, 4);
                self.app.finish_picker();
                self.ran = true;
                el.exit();
            }

            fn window_event(&mut self, el: &ActiveEventLoop, id: WindowId, event: WindowEvent) {
                self.app.window_event(el, id, event);
            }
        }

        let event_loop = EventLoop::with_user_event()
            .with_any_thread(true)
            .build()
            .unwrap();
        let mut check = Check {
            app: App::new(event_loop.create_proxy(), None).unwrap(),
            ran: false,
        };
        event_loop.run_app(&mut check).unwrap();
        assert!(check.ran);
    }

    fn test_desktop() -> PickerDesktop {
        let mut desktop = capture_picker_desktop().unwrap();
        desktop.frames = [(16, Color::WHITE), (216, Color::BLACK)]
            .into_iter()
            .map(|(x, color)| {
                let mut pixels = Pixmap::new(180, 160).unwrap();
                pixels.fill(color);
                Capture {
                    pixels,
                    display: Some(Display::Origin(x, 16)),
                    selected: false,
                }
            })
            .collect();
        desktop
    }

    fn open_test_windows(
        app: &mut App,
        el: &ActiveEventLoop,
        id: u64,
    ) -> Vec<std::rc::Rc<winit::window::Window>> {
        app.picker = Picker::Preparing(id);
        app.busy = true;
        app.picker_captured(el, id, Ok(test_desktop()));
        let Picker::Choosing(session) = &mut app.picker else {
            panic!("picker did not open: {}", app.notice);
        };
        let windows: Vec<_> = session
            .windows
            .iter()
            .map(|window| window.ui.window.clone())
            .collect();
        for (index, position, hex) in [(0, (17, 18), "#FFFFFF"), (1, (217, 18), "#000000")] {
            let Picker::Choosing(session) = &mut app.picker else {
                panic!("could not draw picker: {}", app.notice);
            };
            assert_eq!(session.window_index(windows[index].id()), Some(index));
            session.update_hover(position);
            assert_eq!(session.hover, Some((index, (1, 2))));
            assert_eq!(session.windows[index].hex((1, 2)).as_deref(), Some(hex));
            app.window_event(el, windows[index].id(), WindowEvent::RedrawRequested);
            assert!(matches!(app.picker, Picker::Choosing(_)), "{}", app.notice);
        }
        windows
    }
}
