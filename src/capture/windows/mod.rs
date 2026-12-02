#[cfg(test)]
mod acceptance;
#[cfg(test)]
mod tests;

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

pub(super) fn monitor_at_cursor() -> Result<RECT> {
    let mut point = POINT::default();
    let mut info = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    unsafe {
        if GetCursorPos(&mut point) == 0 {
            return Err(io::Error::last_os_error())
                .context("Не удалось определить положение курсора");
        }

        let monitor = MonitorFromPoint(point, MONITOR_DEFAULTTONULL);
        ensure!(!monitor.is_null(), "Под курсором нет монитора");
        if GetMonitorInfoW(monitor, &mut info) == 0 {
            return Err(io::Error::last_os_error()).context("Не удалось получить границы монитора");
        }
    }

    Ok(info.rcMonitor)
}

pub(super) fn capture(rect: RECT) -> Result<Capture> {
    let screen = unsafe { GetDC(null_mut()) };
    ensure!(!screen.is_null(), "Не удалось получить доступ к экрану");

    let result = copy_rect(screen, rect);
    unsafe {
        ReleaseDC(null_mut(), screen);
    }
    result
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
    let surface = Dib::new(source, size)?;

    // The DIB belongs to this thread. Complete the queued GDI writes before
    // reading its top-down BGRX rows through the pointer from CreateDIBSection.
    unsafe {
        if BitBlt(
            surface.dc,
            0,
            0,
            width as i32,
            height as i32,
            source,
            rect.left,
            rect.top,
            SRCCOPY | CAPTUREBLT,
        ) == 0
        {
            return Err(io::Error::last_os_error())
                .context("Не удалось скопировать изображение экрана");
        }

        ensure!(GdiFlush() != 0, "Не удалось завершить копирование кадра");
        let bytes = slice::from_raw_parts(surface.bits.as_ptr(), pixels.data().len());
        for (out, &[b, g, r, _]) in pixels
            .data_mut()
            .as_chunks_mut::<4>()
            .0
            .iter_mut()
            .zip(bytes.as_chunks::<4>().0)
        {
            *out = [r, g, b, 255];
        }
    }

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
}

impl Dib {
    fn new(source: HDC, size: IntSize) -> Result<Self> {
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
            })
        }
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
