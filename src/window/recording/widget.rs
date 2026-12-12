use super::{
    Part, Zone,
    paint::{Appearance, draw},
};
use crate::{graphics::fonts::Fonts, recording::Status};
use anyhow::{Context, Result, ensure};
use softbuffer::Surface;
use std::rc::Rc;
use tiny_skia::Pixmap;
use winit::{
    dpi::{PhysicalPosition, PhysicalSize},
    event_loop::ActiveEventLoop,
    window::{CursorIcon, Window, WindowLevel},
};

pub(super) struct Widget {
    pub window: Rc<Window>,
    pub zone: Zone,
    surface: Surface<Rc<Window>, Rc<Window>>,
    pixels: Pixmap,
    shown: bool,
    countdown: bool,
}

impl Widget {
    pub fn new(el: &ActiveEventLoop, zone: Zone, countdown: bool) -> Result<Self> {
        let r = zone.rect;
        let origin = PhysicalPosition::new(r.x(), r.y());
        let size = PhysicalSize::new(r.width(), r.height());
        let active = countdown && zone.part == Part::Button;
        let attrs = Window::default_attributes()
            .with_title("Liveshot · Запись")
            .with_active(active)
            .with_visible(false)
            .with_decorations(false)
            .with_resizable(false)
            .with_window_level(WindowLevel::AlwaysOnTop);
        #[cfg(windows)]
        let attrs = {
            use winit::platform::windows::WindowAttributesExtWindows;
            attrs
                .with_skip_taskbar(true)
                .with_content_protected(true)
                .with_undecorated_shadow(false)
                .with_position(origin)
                .with_inner_size(size)
        };
        #[cfg(target_os = "macos")]
        let attrs = {
            use winit::platform::macos::WindowAttributesExtMacOS;
            let scale = zone.display.scale;
            attrs
                .with_has_shadow(false)
                .with_accepts_first_mouse(true)
                .with_position(origin.to_logical::<f64>(scale))
                .with_inner_size(size.to_logical::<f64>(scale))
        };
        let window = Rc::new(el.create_window(attrs)?);
        if window.inner_position()? != origin {
            window.set_outer_position(origin);
        }
        if window.inner_size() != size {
            let _ = window.request_inner_size(size);
        }
        if zone.part != Part::Button {
            window.set_cursor_hittest(false)?;
        } else {
            window.set_cursor(CursorIcon::Pointer);
        }
        let context =
            softbuffer::Context::new(window.clone()).map_err(|e| anyhow::anyhow!("{e}"))?;
        let surface = Surface::new(&context, window.clone()).map_err(|e| anyhow::anyhow!("{e}"))?;
        let widget = Self {
            window,
            zone,
            surface,
            pixels: Pixmap::new(r.width(), r.height())
                .context("Не удалось создать панель записи")?,
            shown: false,
            countdown,
        };
        ensure!(widget.correct_position(), "Система изменила границы панели");
        Ok(widget)
    }

    pub fn correct_position(&self) -> bool {
        let r = self.zone.rect;
        let window = &self.window;
        window
            .inner_position()
            .is_ok_and(|p| p.x == r.x() && p.y == r.y())
            && window.inner_size() == PhysicalSize::new(r.width(), r.height())
            && (window.scale_factor() - self.zone.display.scale).abs() < 0.001
    }

    pub fn paint(
        &mut self,
        fonts: &mut Fonts,
        status: &Status,
        hover: bool,
        pressed: bool,
        hint: Option<&str>,
        theme: crate::settings::Theme,
    ) -> Result<()> {
        let r = self.zone.rect;
        draw(
            &mut self.pixels,
            self.zone,
            fonts,
            status,
            Appearance {
                dark: theme.dark(self.window.theme()),
                hover,
                pressed,
                focused: self.window.has_focus(),
                hint,
            },
        );
        self.surface
            .resize(r.width().try_into()?, r.height().try_into()?)
            .map_err(|e| anyhow::anyhow!("{e}"))?;
        let mut buffer = self
            .surface
            .buffer_mut()
            .map_err(|e| anyhow::anyhow!("{e}"))?;
        for (out, [r, g, b, _]) in buffer.iter_mut().zip(self.pixels.data().as_chunks::<4>().0) {
            *out = u32::from_be_bytes([0, *r, *g, *b]);
        }
        buffer.present().map_err(|e| anyhow::anyhow!("{e}"))?;
        if !self.shown {
            if self.countdown && self.zone.part == Part::Button {
                self.window.set_visible(true);
                self.window.focus_window();
            } else {
                present_inactive(&self.window)?;
            }
            self.shown = true;
        }
        Ok(())
    }
}

impl Drop for Widget {
    fn drop(&mut self) {
        self.window.set_visible(false);
    }
}

// winit's set_visible(true) on macOS unconditionally makes the window key.
#[cfg(target_os = "macos")]
fn present_inactive(window: &Window) -> Result<()> {
    use objc2::{msg_send, runtime::AnyObject};
    use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
    let RawWindowHandle::AppKit(raw) = window.window_handle()?.as_raw() else {
        anyhow::bail!("Недоступно окно панели")
    };
    // The delegate and NSView remain owned by winit on the event-loop thread.
    unsafe {
        let view = raw.ns_view.as_ptr().cast::<AnyObject>();
        let native: *mut AnyObject = msg_send![view, window];
        ensure!(!native.is_null(), "Недоступно окно панели");
        let _: () = msg_send![native, orderFrontRegardless];
    }
    Ok(())
}

#[cfg(windows)]
fn present_inactive(window: &Window) -> Result<()> {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GWL_EXSTYLE, GetWindowLongPtrW, SetWindowLongPtrW, WS_EX_NOACTIVATE,
    };
    use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
    let RawWindowHandle::Win32(raw) = window.window_handle()?.as_raw() else {
        anyhow::bail!("Недоступно окно панели")
    };
    let hwnd = raw.hwnd.get() as *mut std::ffi::c_void;
    // Keep the user's application in the foreground on the first click, too.
    unsafe {
        let style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
        SetWindowLongPtrW(hwnd, GWL_EXSTYLE, style | WS_EX_NOACTIVATE as isize);
    }
    window.set_visible(true);
    Ok(())
}
