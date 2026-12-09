#[cfg(test)]
mod acceptance;
mod recording;
#[cfg(test)]
mod tests;

pub use recording::{RecordingDisplay, RecordingRegion};

use crate::model::{Capture, Display};
use anyhow::{Context, Result, ensure};
use std::{
    io,
    mem::size_of,
    ptr::{NonNull, null_mut},
    slice,
};
use tiny_skia::{IntSize, Pixmap};
use windows_sys::Win32::{
    Foundation::{POINT, RECT},
    Graphics::Gdi::*,
    UI::WindowsAndMessaging::GetCursorPos,
};

fn monitor_handle_at_cursor() -> Result<HMONITOR> {
    let mut point = POINT::default();
    unsafe {
        if GetCursorPos(&mut point) == 0 {
            return Err(io::Error::last_os_error())
                .context("Не удалось определить положение курсора");
        }
        let monitor = MonitorFromPoint(point, MONITOR_DEFAULTTONULL);
        ensure!(!monitor.is_null(), "Под курсором нет монитора");
        Ok(monitor)
    }
}

pub(super) fn monitor_at_cursor() -> Result<RECT> {
    let monitor = monitor_handle_at_cursor()?;
    let mut info = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    if unsafe { GetMonitorInfoW(monitor, &mut info) } == 0 {
        return Err(io::Error::last_os_error()).context("Не удалось получить границы монитора");
    }
    Ok(info.rcMonitor)
}

pub(super) fn capture(rect: RECT) -> Result<Capture> {
    let screen = ScreenDc::new()?;
    copy_rect(screen.0, rect)
}

struct ScreenDc(HDC);

impl ScreenDc {
    fn new() -> Result<Self> {
        let screen = unsafe { GetDC(null_mut()) };
        ensure!(!screen.is_null(), "Не удалось получить доступ к экрану");
        Ok(Self(screen))
    }
}

impl Drop for ScreenDc {
    fn drop(&mut self) {
        unsafe { ReleaseDC(null_mut(), self.0) };
    }
}

fn copy_rect(source: HDC, rect: RECT) -> Result<Capture> {
    let width = u32::try_from(
        rect.right
            .checked_sub(rect.left)
            .context("Неверная ширина монитора")?,
    )?;
    let height = u32::try_from(
        rect.bottom
            .checked_sub(rect.top)
            .context("Неверная высота монитора")?,
    )?;

    let mut pixels = Pixmap::new(width, height).context("Недопустимый размер кадра")?;
    let size = IntSize::from_wh(width, height).context("Недопустимый размер кадра")?;
    let mut surface = Dib::new(source, size)?;
    surface.copy_from(source, rect.left, rect.top)?;
    surface.read_rgba(pixels.data_mut())?;

    Ok(Capture {
        pixels,
        display: Some(Display::Origin(rect.left, rect.top)),
        selected: false,
    })
}

struct Dib {
    dc: HDC,
    bitmap: HBITMAP,
    previous: HGDIOBJ,
    bits: NonNull<u8>,
    size: IntSize,
    byte_len: usize,
}

impl Dib {
    fn new(source: HDC, size: IntSize) -> Result<Self> {
        let byte_len = (size.width() as usize)
            .checked_mul(size.height() as usize)
            .and_then(|pixels| pixels.checked_mul(4))
            .filter(|&bytes| bytes <= isize::MAX as usize)
            .context("Недопустимый размер кадра")?;
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: size.width().try_into()?,
                biHeight: -i32::try_from(size.height())?,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB,
                ..Default::default()
            },
            ..Default::default()
        };

        let mut bits = null_mut();
        unsafe {
            let dc = CreateCompatibleDC(source);
            ensure!(!dc.is_null(), "Не удалось создать контекст GDI");

            let bitmap = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
            let Some(bits) = NonNull::new(bits.cast()) else {
                if !bitmap.is_null() {
                    DeleteObject(bitmap);
                }
                DeleteDC(dc);
                anyhow::bail!("Не удалось выделить буфер GDI");
            };

            let previous = SelectObject(dc, bitmap);
            if previous.is_null() || previous as isize == -1 {
                DeleteObject(bitmap);
                DeleteDC(dc);
                anyhow::bail!("Не удалось подключить буфер GDI");
            }

            Ok(Self {
                dc,
                bitmap,
                previous,
                bits,
                size,
                byte_len,
            })
        }
    }

    fn copy_from(&mut self, source: HDC, left: i32, top: i32) -> Result<()> {
        let copied = unsafe {
            BitBlt(
                self.dc,
                0,
                0,
                self.size.width() as i32,
                self.size.height() as i32,
                source,
                left,
                top,
                SRCCOPY | CAPTUREBLT,
            )
        };
        if copied == 0 {
            return Err(io::Error::last_os_error())
                .context("Не удалось скопировать изображение экрана");
        }
        Ok(())
    }

    fn read_rgba(&self, out: &mut [u8]) -> Result<()> {
        ensure!(out.len() == self.byte_len, "Недопустимый размер кадра");
        // The DIB belongs to this thread. Flush queued writes before reading
        // its top-down 32-bit rows through the pointer from CreateDIBSection.
        ensure!(
            unsafe { GdiFlush() } != 0,
            "Не удалось завершить копирование кадра"
        );
        let bytes = unsafe { slice::from_raw_parts(self.bits.as_ptr(), self.byte_len) };
        for (out, &[b, g, r, _]) in out
            .as_chunks_mut::<4>()
            .0
            .iter_mut()
            .zip(bytes.as_chunks::<4>().0)
        {
            *out = [r, g, b, 255];
        }
        Ok(())
    }
}

impl Drop for Dib {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.dc, self.previous);
            DeleteObject(self.bitmap);
            DeleteDC(self.dc);
        }
    }
}
