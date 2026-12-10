use super::{
    WindowUi,
    interaction_trace::{Trace, ticks},
};
use crate::fonts::Fonts;
use anyhow::{Context, Result};
use softbuffer::{Context as SurfaceContext, Rect as SurfaceRect, Surface};
use std::{num::NonZeroU32, rc::Rc};
use tiny_skia::{IntRect, Pixmap};
use winit::window::Window;

#[derive(Clone, Copy)]
pub(super) enum FrameUpdate<'a> {
    Full(&'static str),
    Partial(&'a [IntRect]),
}

impl<'a> FrameUpdate<'a> {
    fn repair_regions(
        self,
        age: u8,
        previous: Option<&'a [IntRect]>,
    ) -> Result<(&'a [IntRect], &'a [IntRect]), &'static str> {
        match self {
            Self::Full(reason) => Err(reason),
            Self::Partial([]) => Err("empty_damage"),
            Self::Partial(current) if age == 1 => Ok((current, &[])),
            Self::Partial(current) if age == 2 => previous
                .map(|previous| (current, previous))
                .ok_or("unknown_buffer_history"),
            Self::Partial(_) => Err("buffer_age"),
        }
    }
}

#[derive(Default)]
pub(super) struct OutputHistory {
    previous: Option<Vec<IntRect>>,
}

impl OutputHistory {
    fn record(&mut self, update: FrameUpdate<'_>, presented: bool) {
        if let (FrameUpdate::Partial(regions), true) = (update, presented) {
            let previous = self.previous.get_or_insert_with(Vec::new);
            previous.clear();
            previous.extend_from_slice(regions);
        } else {
            self.previous = None;
        }
    }
}

impl WindowUi {
    pub(crate) fn from_window(window: Window) -> Result<Self> {
        let window = Rc::new(window);
        window.set_ime_allowed(true);

        let context = SurfaceContext::new(window.clone()).map_err(|e| anyhow::anyhow!("{e}"))?;
        let surface = Surface::new(&context, window.clone()).map_err(|e| anyhow::anyhow!("{e}"))?;

        Ok(Self {
            window,
            surface,
            canvas: Pixmap::new(1, 1).context("Не удалось создать поверхность окна")?,
            preview: Default::default(),
            preview_presented: false,
            output_history: OutputHistory::default(),
            trace: None,
            hits: vec![],
            interaction: Default::default(),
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

fn copy_rgb(target: &mut [u32], source: &[[u8; 4]]) {
    for (dst, &[r, g, b, _]) in target.iter_mut().zip(source) {
        *dst = u32::from_be_bytes([0, r, g, b]);
    }
}

fn copy_regions(target: &mut [u32], source: &[[u8; 4]], stride: usize, regions: &[IntRect]) {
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

    let hwnd = hwnd(window).ok_or_else(|| anyhow::anyhow!("Окно выбора GIF недоступно"))?;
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
        "Не удалось отключить анимацию окна GIF ({status:#x})"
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

#[cfg(all(test, windows))]
impl WindowUi {
    pub(crate) fn verify_native_repaint(&mut self, editor: &crate::editor::Editor) -> Result<()> {
        use anyhow::ensure;
        use windows_sys::Win32::{Foundation::RECT, Graphics::Gdi::InvalidateRect};

        let handle = hwnd(&self.window).context("Missing test window handle")?;
        {
            let mut buffer = self
                .surface
                .buffer_mut()
                .map_err(|e| anyhow::anyhow!("{e}"))?;
            ensure!(buffer.age() == 1, "Expected the previous Win32 surface");
            buffer[0] = 0x00123456;
        }
        let rect = RECT {
            right: 1,
            bottom: 1,
            ..RECT::default()
        };
        ensure!(
            unsafe { InvalidateRect(handle, &rect, 0) } != 0,
            "InvalidateRect"
        );
        ensure!(
            needs_window_repaint(&self.window),
            "Expected a native update region"
        );
        self.present_editor(editor, "")?;
        self.verify_native_buffer()
    }

    pub(crate) fn verify_native_replacement_buffer(
        &mut self,
        editor: &crate::editor::Editor,
    ) -> Result<()> {
        let context =
            SurfaceContext::new(self.window.clone()).map_err(|e| anyhow::anyhow!("{e}"))?;
        self.surface =
            Surface::new(&context, self.window.clone()).map_err(|e| anyhow::anyhow!("{e}"))?;
        self.present_editor(editor, "")?;
        self.verify_native_buffer()
    }

    fn verify_native_buffer(&mut self) -> Result<()> {
        let buffer = self
            .surface
            .buffer_mut()
            .map_err(|e| anyhow::anyhow!("{e}"))?;
        anyhow::ensure!(
            buffer
                .iter()
                .zip(self.canvas.data().as_chunks::<4>().0)
                .all(|(&actual, &[r, g, b, _])| actual == u32::from_be_bytes([0, r, g, b])),
            "Native buffer disagrees with the complete preview"
        );
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn copying_dirty_rows_into_the_previous_buffer_matches_a_full_update() {
        let mut source = [[20, 50, 90, 255]; 35];
        let mut partial = [0; 35];
        copy_rgb(&mut partial, &source);
        let regions = [
            IntRect::from_xywh(3, 1, 2, 2).unwrap(),
            IntRect::from_xywh(1, 4, 6, 1).unwrap(),
        ];
        for index in [10, 11, 17, 18, 29, 30, 31, 32, 33, 34] {
            source[index] = [243, 20, 10, 255];
        }
        let (current, _) = FrameUpdate::Partial(&regions)
            .repair_regions(1, None)
            .unwrap();
        copy_regions(&mut partial, &source, 7, current);

        let mut full = [0; 35];
        copy_rgb(&mut full, &source);
        assert_eq!(partial, full);
    }

    #[test]
    fn new_or_stale_buffers_and_unspecified_redraws_need_a_full_update() {
        let regions = [IntRect::from_xywh(3, 1, 2, 2).unwrap()];
        assert_eq!(
            FrameUpdate::Partial(&regions).repair_regions(0, None),
            Err("buffer_age")
        );
        assert_eq!(
            FrameUpdate::Partial(&regions).repair_regions(2, None),
            Err("unknown_buffer_history")
        );
        assert_eq!(
            FrameUpdate::Partial(&[]).repair_regions(1, None),
            Err("empty_damage")
        );
        assert_eq!(
            FrameUpdate::Full("preview_invalidated").repair_regions(1, None),
            Err("preview_invalidated")
        );
    }

    #[test]
    fn alternating_buffers_receive_changes_from_both_frames() {
        let width = 8;
        let mut source = [[20, 50, 90, 255]; 24];
        let mut buffers = [[0; 24]; 2];
        for buffer in &mut buffers {
            copy_rgb(buffer, &source);
        }
        let mut history = OutputHistory::default();
        for (frame, (index, color)) in [(1, 200), (18, 147), (7, 32), (14, 89)]
            .into_iter()
            .enumerate()
        {
            source[index] = [color, 0, 0, 255];
            let region = [
                IntRect::from_xywh((index % width) as i32, (index / width) as i32, 1, 1).unwrap(),
            ];
            let update = FrameUpdate::Partial(&region);
            let buffer = &mut buffers[frame % 2];
            if let Ok((current, previous)) = update.repair_regions(2, history.previous.as_deref()) {
                assert_eq!(current, &region);
                copy_regions(buffer, &source, width, previous);
                copy_regions(buffer, &source, width, current);
            } else {
                copy_rgb(buffer, &source);
            }
            history.record(update, true);
            let mut reference = [0; 24];
            copy_rgb(&mut reference, &source);
            assert_eq!(buffer, &reference);
        }
    }

    #[test]
    fn full_update_or_failed_present_invalidates_previous_rectangles() {
        let rects = [IntRect::from_xywh(0, 0, 1, 1).unwrap()];
        let partial = FrameUpdate::Partial(&rects);
        let mut history = OutputHistory::default();
        history.record(partial, true);
        history.record(FrameUpdate::Full("scale_factor_changed"), true);
        assert!(
            partial
                .repair_regions(2, history.previous.as_deref())
                .is_err()
        );

        history.record(partial, true);
        history.record(partial, false);
        assert!(
            partial
                .repair_regions(2, history.previous.as_deref())
                .is_err()
        );
    }
}
