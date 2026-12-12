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
use crate::model::Capture;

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
        frame.display = Some(crate::model::Display::Windows(self.clone()));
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
mod tests {
    use super::*;
    use crate::{editor::View, model::Point};
    use tiny_skia::Pixmap;
    use windows_sys::Win32::{
        Foundation::POINT,
        Graphics::Gdi::{BLACKNESS, PatBlt, SetPixelV, SetWindowOrgEx},
        UI::WindowsAndMessaging::{CreateCursor, DestroyCursor},
    };

    fn left_display() -> RecordingDisplay {
        let mut device = [0; 32];
        for (symbol, code) in device.iter_mut().zip(r"\\.\DISPLAY2".encode_utf16()) {
            *symbol = code;
        }
        RecordingDisplay {
            handle: 2,
            device,
            bounds: RECT {
                left: -1920,
                top: -120,
                right: 0,
                bottom: 960,
            },
        }
    }

    #[test]
    fn capture_a_fixed_physical_region_on_a_left_monitor() {
        let display = left_display();
        let size = IntSize::from_wh(1920, 1080).unwrap();
        let pixmap = Pixmap::new(size.width(), size.height()).unwrap();
        let view = View::fit(&pixmap, 1920, 1080);
        let physical = |x: f32, y: f32| view.image(Point::new(x * 1.5, y * 1.5));
        let selection = crate::model::selection(
            physical(100., 80.),
            physical(500., 80. + 400. / 1.5),
            size.width(),
            size.height(),
        )
        .unwrap();
        let region = display.region(selection).unwrap();
        assert_eq!((region.width(), region.height()), (600, 400));
        assert_eq!((region.left, region.top), (-1770, 0));

        let desktop = Dib::new(null_mut(), size).unwrap();
        let mut surface = Dib::new(desktop.dc, region.size).unwrap();
        let mut rgba = vec![0; surface.byte_len];
        unsafe {
            assert_ne!(SetWindowOrgEx(desktop.dc, -1920, -120, null_mut()), 0);
            assert_ne!(PatBlt(desktop.dc, -1920, -120, 1920, 1080, BLACKNESS), 0);
            assert_ne!(SetPixelV(desktop.dc, -1770, 0, 0x00345678), 0);
            assert_ne!(SetPixelV(desktop.dc, -1171, 399, 0x00010203), 0);
        }
        surface
            .copy_from(desktop.dc, region.left, region.top)
            .unwrap();
        surface.read_rgba(&mut rgba).unwrap();
        assert_eq!(&rgba[..4], &[0x78, 0x56, 0x34, 255]);
        assert_eq!(&rgba[rgba.len() - 4..], &[0x03, 0x02, 0x01, 255]);
    }

    #[test]
    fn rejects_disconnected_and_replaced_monitors() {
        let display = left_display();
        let missing = display
            .validate_with(|handle| {
                assert_eq!(handle as usize, 2);
                anyhow::bail!("Отсоединение монитора")
            })
            .unwrap_err();
        assert_eq!(
            format!("{missing:#}"),
            "Монитор записи недоступен: Отсоединение монитора"
        );

        let monitor_info = MONITORINFO {
            rcMonitor: display.bounds,
            ..Default::default()
        };
        assert!(
            display
                .validate_with(|_| Ok(MONITORINFOEXW {
                    monitorInfo: monitor_info,
                    szDevice: display.device
                }))
                .is_ok()
        );
        let mut other_device = display.device;
        other_device[0] ^= 1;
        let replaced = display
            .validate_with(|_| {
                Ok(MONITORINFOEXW {
                    monitorInfo: monitor_info,
                    szDevice: other_device,
                })
            })
            .unwrap_err();
        assert!(replaced.to_string().contains("Монитор записи отключён"));
    }

    #[test]
    fn reports_an_unreadable_frame_source() {
        let size = IntSize::from_wh(16, 16).unwrap();
        let mut surface = Dib::new(null_mut(), size).unwrap();
        let error = surface.copy_from(null_mut(), 0, 0).unwrap_err();
        assert_eq!(
            error.to_string(),
            "Не удалось скопировать изображение экрана"
        );
    }

    #[test]
    fn draws_a_visible_cursor_using_its_hotspot_and_clips_at_the_left_edge() {
        let size = IntSize::from_wh(16, 16).unwrap();
        let surface = Dib::new(null_mut(), size).unwrap();

        // Each eight-pixel monochrome mask row is aligned to a two-byte word.
        let and_mask = [0u8; 16];
        let xor_mask = [0xffu8; 16];
        let handle = unsafe {
            assert_ne!(PatBlt(surface.dc, 0, 0, 16, 16, BLACKNESS), 0);
            CreateCursor(
                null_mut(),
                2,
                1,
                8,
                8,
                and_mask.as_ptr().cast(),
                xor_mask.as_ptr().cast(),
            )
        };
        assert!(!handle.is_null());

        let cursor = CURSORINFO {
            hCursor: handle,
            flags: CURSOR_SHOWING,
            ptScreenPos: POINT { x: -1771, y: 1 },
            ..Default::default()
        };
        draw_cursor(surface.dc, -1770, 0, true, || Ok(cursor)).unwrap();

        let mut rgba = vec![0; surface.byte_len];
        surface.read_rgba(&mut rgba).unwrap();
        assert_eq!(&rgba[..4], &[255; 4]);
        assert_eq!(&rgba[4 * 4..5 * 4], &[255; 4]);
        assert_eq!(&rgba[5 * 4..6 * 4], &[0, 0, 0, 255]);
        assert_eq!(&rgba[8 * 16 * 4..8 * 16 * 4 + 4], &[0, 0, 0, 255]);
        let moved = CURSORINFO {
            ptScreenPos: POINT { x: -1754, y: 16 },
            ..cursor
        };
        let frame = |enabled, current| {
            unsafe { assert_ne!(PatBlt(surface.dc, 0, 0, 16, 16, BLACKNESS), 0) };
            draw_cursor(surface.dc, -1770, 0, enabled, || {
                assert!(enabled, "a hidden cursor must not be queried");
                Ok(current)
            })
            .unwrap();
            let mut pixels = vec![0; surface.byte_len];
            surface.read_rgba(&mut pixels).unwrap();
            pixels
        };
        let motion = frame(true, moved);
        assert_ne!(motion, rgba);
        assert_eq!(&motion[..4], &[0, 0, 0, 255]);
        assert_eq!(&motion[motion.len() - 8..], &[255; 8]);
        assert_eq!(frame(true, moved), motion);
        let background = frame(false, cursor);
        assert!(
            background
                .as_chunks::<4>()
                .0
                .iter()
                .all(|p| *p == [0, 0, 0, 255])
        );
        assert_eq!(frame(false, moved), background);
        assert_eq!(frame(false, moved), background);
        unsafe { DestroyCursor(handle) };
    }
}
