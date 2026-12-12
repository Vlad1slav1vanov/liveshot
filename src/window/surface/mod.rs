mod history;
pub(super) use history::{FrameUpdate, OutputHistory};
#[cfg(test)]
mod tests;
#[cfg(all(test, windows))]
mod windows;

use super::{
    WindowUi,
    interaction_trace::{Trace, ticks},
};
use crate::graphics::fonts::Fonts;
use anyhow::{Context, Result};
use softbuffer::{Context as SurfaceContext, Rect as SurfaceRect, Surface};
use std::{num::NonZeroU32, rc::Rc};
use tiny_skia::{IntRect, Pixmap};
use winit::window::Window;

impl WindowUi {
    pub(crate) fn from_window(window: Window) -> Result<Self> {
        let window = Rc::new(window);
        window.set_ime_allowed(true);

        let context = SurfaceContext::new(window.clone()).map_err(|e| anyhow::anyhow!("{e}"))?;
        let surface = Surface::new(&context, window.clone()).map_err(|e| anyhow::anyhow!("{e}"))?;

        Ok(Self {
            window,
            theme: Default::default(),
            #[cfg(any(windows, target_os = "macos"))]
            stop_keys: Default::default(),
            surface,
            canvas: Pixmap::new(1, 1).context("Не удалось создать поверхность окна")?,
            preview: Default::default(),
            preview_presented: false,
            output_history: OutputHistory::default(),
            trace: None,
            hits: vec![],
            interaction: {
                let mut state = super::Interaction::default();
                state.set_reduced_motion(crate::platform::accessibility::reduced_motion());
                state
            },
            pointer: None,
            control_update_at: None,
            settings_view: Default::default(),
            cursor: Some(Default::default()),
            pipette: None,
            fonts: Fonts::default(),
        })
    }

    pub(super) fn prepare(&mut self) -> Result<()> {
        self.hits.clear();

        let size = self.window.inner_size();
        let (w, h) = (size.width.max(1), size.height.max(1));
        if self.canvas.width() != w || self.canvas.height() != h {
            self.canvas = Pixmap::new(w, h).context("Window is too large")?;
        }
        Ok(())
    }

    pub(super) fn present(&mut self) -> Result<()> {
        self.invalidate_preview_output();
        Self::present_pixels(
            &mut self.surface,
            &self.window,
            &self.canvas,
            FrameUpdate::Full("window"),
            &mut self.output_history,
            None,
        )
    }

    pub(crate) fn invalidate_preview_output(&mut self) {
        self.preview_presented = false;
        self.output_history.previous = None;
    }

    pub(super) fn present_pixels(
        surface: &mut Surface<Rc<Window>, Rc<Window>>,
        window: &Window,
        pixels: &Pixmap,
        update: FrameUpdate<'_>,
        history: &mut OutputHistory,
        mut trace: Option<&mut Trace>,
    ) -> Result<()> {
        surface
            .resize(pixels.width().try_into()?, pixels.height().try_into()?)
            .map_err(|e| anyhow::anyhow!("{e}"))?;

        let acquire_started = trace.as_ref().map(|_| ticks());
        let mut buffer = surface.buffer_mut().map_err(|e| anyhow::anyhow!("{e}"))?;
        let age = buffer.age();
        if let Some(trace) = &mut trace
            && let Some(started) = acquire_started
        {
            trace.buffer_acquired(started, age);
        }
        let source = pixels.data().as_chunks::<4>().0;
        let stride = pixels.width() as usize;
        let regions = update
            .repair_regions(age, history.previous.as_deref())
            .and_then(|regions| {
                if needs_window_repaint(window) {
                    Err("window_repaint")
                } else {
                    Ok(regions)
                }
            });
        let (damage, reason, copied_pixels) = match regions {
            Ok((current, previous)) => {
                let mut damage: Vec<_> = current
                    .iter()
                    .filter_map(|rect| {
                        Some(SurfaceRect {
                            x: rect.left() as u32,
                            y: rect.top() as u32,
                            width: NonZeroU32::new(rect.width())?,
                            height: NonZeroU32::new(rect.height())?,
                        })
                    })
                    .collect();
                let copied = trace.as_ref().map_or(0, |_| {
                    current
                        .iter()
                        .chain(previous)
                        .map(|rect| u64::from(rect.width()) * u64::from(rect.height()))
                        .sum()
                });
                // The compositor compares against the last shown frame. The older buffer
                // also needs the preceding changes, which were already made visible.
                copy_regions(&mut buffer, source, stride, previous);
                copy_regions(&mut buffer, source, stride, current);
                damage.extend(
                    trace
                        .as_ref()
                        .and_then(|trace| trace.stamp_frame(&mut buffer, stride)),
                );
                (Some(damage), "partial", copied)
            }
            Err(reason) => {
                copy_rgb(&mut buffer, source);
                if let Some(trace) = &trace {
                    trace.stamp_frame(&mut buffer, stride);
                }
                (None, reason, source.len() as u64)
            }
        };

        let submit_started = trace.as_ref().map(|_| ticks());
        window.pre_present_notify();
        let result = if let Some(damage) = damage {
            buffer.present_with_damage(&damage)
        } else {
            buffer.present()
        };
        history.record(update, result.is_ok() && reason != "window_repaint");
        if let Some(trace) = trace
            && let Some(started) = submit_started
        {
            trace.presented(started, reason, copied_pixels, result.is_ok());
        }
        result.map_err(|e| anyhow::anyhow!("{e}"))
    }
}

pub(super) fn copy_rgb(target: &mut [u32], source: &[[u8; 4]]) {
    for (dst, &[r, g, b, _]) in target.iter_mut().zip(source) {
        *dst = u32::from_be_bytes([0, r, g, b]);
    }
}

pub(super) fn copy_regions(
    target: &mut [u32],
    source: &[[u8; 4]],
    stride: usize,
    regions: &[IntRect],
) {
    for rect in regions {
        for y in rect.top() as usize..rect.bottom() as usize {
            let row = y * stride;
            let range = row + rect.left() as usize..row + rect.right() as usize;
            copy_rgb(&mut target[range.clone()], &source[range]);
        }
    }
}

#[cfg(windows)]
pub(super) fn disable_capture_transitions(window: &Window) -> Result<()> {
    use windows_sys::Win32::Graphics::Dwm::{
        DWMWA_TRANSITIONS_FORCEDISABLED, DwmSetWindowAttribute,
    };
    use windows_sys::core::BOOL;

    let hwnd = hwnd(window).context("Окно выбора области недоступно")?;
    let disabled: BOOL = 1;
    // DwmFlush can return while the compositor is still animating the hidden editor.
    let status = unsafe {
        DwmSetWindowAttribute(
            hwnd,
            DWMWA_TRANSITIONS_FORCEDISABLED as u32,
            (&raw const disabled).cast(),
            size_of::<BOOL>() as u32,
        )
    };
    anyhow::ensure!(
        status >= 0,
        "Не удалось отключить анимацию окна выбора области ({status:#x})"
    );
    Ok(())
}

#[cfg(windows)]
pub(super) fn hwnd(window: &Window) -> Option<windows_sys::Win32::Foundation::HWND> {
    use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};

    let handle = window.window_handle().ok()?;
    let RawWindowHandle::Win32(handle) = handle.as_raw() else {
        return None;
    };
    Some(handle.hwnd.get() as _)
}

#[cfg(windows)]
fn needs_window_repaint(window: &Window) -> bool {
    use windows_sys::Win32::Graphics::Gdi::GetUpdateRect;
    // Winit requests an internal WM_PAINT. A nonempty update region also needs
    // repainting even when it arrives with an application-requested frame.
    hwnd(window).is_none_or(|handle| unsafe { GetUpdateRect(handle, std::ptr::null_mut(), 0) != 0 })
}

#[cfg(not(windows))]
fn needs_window_repaint(_: &Window) -> bool {
    false
}
