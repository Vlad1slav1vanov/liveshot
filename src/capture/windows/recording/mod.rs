use std::{io, mem::size_of, ptr::null_mut};

use anyhow::{Context, Result, ensure};
use tiny_skia::{IntRect, IntSize};
use windows_sys::Win32::{
    Foundation::RECT,
    Graphics::{
        Dwm::DwmFlush,
        Gdi::{DeleteObject, GetMonitorInfoW, HDC, HMONITOR, MONITORINFO, MONITORINFOEXW},
    },
    UI::WindowsAndMessaging::{
        CURSOR_SHOWING, CURSORINFO, DI_NOMIRROR, DI_NORMAL, DrawIconEx, GetCursorInfo, GetIconInfo,
        ICONINFO,
    },
};

use super::{Dib, ScreenDc, monitor_handle_at_cursor};
use crate::capture::Capture;

#[derive(Clone)]
pub struct RecordingDisplay {
    // The monitor identifier crosses threads as a number, with no pointer dereference.
    handle: usize,
    device: [u16; 32],
    bounds: RECT,
}

impl RecordingDisplay {
    pub(crate) fn at_cursor() -> Result<Self> {
        Self::from_monitor(monitor_handle_at_cursor()?)
    }

    pub(super) fn from_monitor(handle: HMONITOR) -> Result<Self> {
        let info = monitor_info(handle)?;
        Ok(Self {
            handle: handle as usize,
            device: info.szDevice,
            bounds: info.monitorInfo.rcMonitor,
        })
    }

    pub(crate) fn identity(&self) -> (usize, [u16; 32], [i32; 4]) {
        (self.handle, self.device, edges(self.bounds))
    }

    pub(in crate::capture) fn capture(&self) -> Result<Capture> {
        self.validate()?;
        let mut frame = super::capture(self.bounds)?;
        frame.display = Some(crate::capture::Display::Windows(self.clone()));
        self.validate()?;
        Ok(frame)
    }

    pub fn region(&self, selection: IntRect) -> Result<RecordingRegion> {
        let desktop_edge = |origin: i32, edge: i32| {
            origin
                .checked_add(edge)
                .context("Недопустимые координаты области записи GIF")
        };
        let left = desktop_edge(self.bounds.left, selection.left())?;
        let top = desktop_edge(self.bounds.top, selection.top())?;
        let right = desktop_edge(self.bounds.left, selection.right())?;
        let bottom = desktop_edge(self.bounds.top, selection.bottom())?;
        ensure!(
            left >= self.bounds.left
                && top >= self.bounds.top
                && right <= self.bounds.right
                && bottom <= self.bounds.bottom,
            "Область записи GIF выходит за границы монитора"
        );

        Ok(RecordingRegion {
            display: self.clone(),
            left,
            top,
            size: selection.size(),
        })
    }

    pub(crate) fn validate(&self) -> Result<()> {
        self.validate_with(monitor_info)
    }

    fn validate_with(&self, read: impl FnOnce(HMONITOR) -> Result<MONITORINFOEXW>) -> Result<()> {
        let info = read(self.handle as HMONITOR).context("Монитор записи недоступен")?;
        ensure!(
            self.device == info.szDevice && edges(self.bounds) == edges(info.monitorInfo.rcMonitor),
            "Монитор записи отключён или изменились его границы"
        );
        Ok(())
    }
}

fn monitor_info(handle: HMONITOR) -> Result<MONITORINFOEXW> {
    let mut info = MONITORINFOEXW {
        monitorInfo: MONITORINFO {
            cbSize: size_of::<MONITORINFOEXW>() as u32,
            ..Default::default()
        },
        ..Default::default()
    };
    // The cbSize field tells GetMonitorInfoW to populate the extended structure.
    if unsafe { GetMonitorInfoW(handle, (&raw mut info).cast()) } == 0 {
        return Err(io::Error::last_os_error()).context("Не удалось получить сведения о мониторе");
    }
    Ok(info)
}

fn edges(rect: RECT) -> [i32; 4] {
    [rect.left, rect.top, rect.right, rect.bottom]
}

pub struct RecordingRegion {
    display: RecordingDisplay,
    left: i32,
    top: i32,
    size: IntSize,
}

impl RecordingRegion {
    pub fn width(&self) -> u32 {
        self.size.width()
    }

    pub fn height(&self) -> u32 {
        self.size.height()
    }

    /// Open on the capture thread after the selection window has been hidden.
    pub fn open(self, show_cursor: bool) -> Result<RecordingSource> {
        // Wait for the compositor to present the desktop after the overlay closes.
        let status = unsafe { DwmFlush() };
        ensure!(
            status >= 0,
            "Не удалось дождаться обновления рабочего стола ({status:#x})"
        );
        self.display.validate()?;
        let screen = ScreenDc::new()?;
        let surface = Dib::new(screen.0, self.size)?;
        Ok(RecordingSource {
            surface,
            screen,
            region: self,
            show_cursor,
        })
    }
}

pub struct RecordingSource {
    surface: Dib,
    screen: ScreenDc,
    region: RecordingRegion,
    show_cursor: bool,
}

impl RecordingSource {
    pub fn read_frame(&mut self, rgba: &mut Vec<u8>) -> Result<()> {
        self.region.display.validate()?;
        let frame = self.copy_frame(rgba);
        // Topology can change during BitBlt. Discard the frame in that case.
        self.region.display.validate()?;
        frame
    }

    fn copy_frame(&mut self, rgba: &mut Vec<u8>) -> Result<()> {
        let RecordingRegion { left, top, .. } = self.region;
        self.surface.copy_from(self.screen.0, left, top)?;
        draw_cursor(self.surface.dc, left, top, self.show_cursor, || {
            let mut cursor = CURSORINFO {
                cbSize: size_of::<CURSORINFO>() as u32,
                ..Default::default()
            };
            if unsafe { GetCursorInfo(&mut cursor) } == 0 {
                return Err(io::Error::last_os_error())
                    .context("Не удалось получить положение курсора для GIF");
            }
            Ok(cursor)
        })?;
        rgba.resize(self.surface.byte_len, 0);
        self.surface.read_rgba(rgba)
    }
}

fn draw_cursor(
    dc: HDC,
    left: i32,
    top: i32,
    enabled: bool,
    current: impl FnOnce() -> Result<CURSORINFO>,
) -> Result<()> {
    if !enabled {
        return Ok(());
    }
    let cursor = current()?;
    if cursor.flags & CURSOR_SHOWING == 0 {
        return Ok(());
    }

    let mut icon = ICONINFO::default();
    unsafe {
        if GetIconInfo(cursor.hCursor, &mut icon) == 0 {
            return Err(io::Error::last_os_error())
                .context("Не удалось получить изображение курсора");
        }
        for bitmap in [icon.hbmMask, icon.hbmColor] {
            if !bitmap.is_null() {
                DeleteObject(bitmap);
            }
        }

        let x = cursor_offset(cursor.ptScreenPos.x, icon.xHotspot, left);
        let y = cursor_offset(cursor.ptScreenPos.y, icon.yHotspot, top);
        // Zero dimensions use the actual cursor size. The DIB clips to the region.
        if DrawIconEx(
            dc,
            x,
            y,
            cursor.hCursor,
            0,
            0,
            0,
            null_mut(),
            DI_NORMAL | DI_NOMIRROR,
        ) == 0
        {
            return Err(io::Error::last_os_error()).context("Не удалось отрисовать курсор в GIF");
        }
    }
    Ok(())
}

fn cursor_offset(position: i32, hotspot: u32, origin: i32) -> i32 {
    let offset = i64::from(position) - i64::from(hotspot) - i64::from(origin);
    offset.clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32
}

#[cfg(test)]
mod tests;
