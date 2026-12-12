#[cfg(target_os = "macos")]
use super::macos as native;
#[cfg(windows)]
use super::windows as native;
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
    inactive: Option<native::Handle>,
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
        let attrs = native::attributes(attrs, r, zone.display.scale);
        let window = Rc::new(el.create_window(attrs)?);
        #[cfg(windows)]
        if countdown {
            crate::window::surface::disable_capture_transitions(&window)?;
        }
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
        // Only the countdown button takes keyboard focus. Set up native
        // capture exclusion and pointer pass-through before the first show.
        let inactive = (!active)
            .then(|| native::Handle::new(&window, zone.part == Part::Button))
            .transpose()?;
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
            inactive,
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
            if let Some(native) = &self.inactive {
                native.show(true);
            } else {
                self.window.set_visible(true);
                self.window.focus_window();
            }
            self.shown = true;
        }
        Ok(())
    }
}

impl Drop for Widget {
    fn drop(&mut self) {
        if let Some(native) = &self.inactive {
            native.show(false);
        } else {
            self.window.set_visible(false);
        }
    }
}
