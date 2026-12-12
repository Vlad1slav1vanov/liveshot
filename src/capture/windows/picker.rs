use super::{RecordingDisplay, ScreenDc, copy_rect};
use crate::capture::{Capture, Display};
use anyhow::{Context, Result, ensure};
use std::{
    io,
    ptr::{null, null_mut},
};
use windows_sys::Win32::{
    Foundation::{LPARAM, POINT, RECT},
    Graphics::Gdi::{EnumDisplayMonitors, HDC, HMONITOR},
    UI::WindowsAndMessaging::GetPhysicalCursorPos,
};

type DisplayIdentity = (usize, [u16; 32], [i32; 4]);

pub(crate) struct PickerDesktop {
    displays: Vec<DisplayIdentity>,
    pub frames: Vec<Capture>,
}

impl PickerDesktop {
    pub fn validate(&self) -> Result<()> {
        self.validate_identities(&display_identities()?)
    }

    fn validate_identities(&self, current: &[DisplayIdentity]) -> Result<()> {
        ensure!(
            self.displays == current,
            "Конфигурация дисплеев изменилась. Запустите пипетку снова."
        );
        Ok(())
    }
}

pub(crate) fn capture_picker_desktop() -> Result<PickerDesktop> {
    let displays = display_identities()?;
    let screen = ScreenDc::new()?;
    let desktop = capture_displays(displays, |bounds| copy_rect(screen.0, bounds))?;
    desktop.validate()?;
    Ok(desktop)
}

fn capture_displays(
    displays: Vec<DisplayIdentity>,
    mut capture: impl FnMut(RECT) -> Result<Capture>,
) -> Result<PickerDesktop> {
    let frames = displays
        .iter()
        .map(|&(_, _, [left, top, right, bottom])| {
            let mut frame = capture(RECT {
                left,
                top,
                right,
                bottom,
            })?;
            frame.display = Some(Display::Origin(left, top));
            Ok(frame)
        })
        .collect::<Result<_>>()?;
    Ok(PickerDesktop { displays, frames })
}

fn display_identities() -> Result<Vec<DisplayIdentity>> {
    unsafe extern "system" fn collect(
        monitor: HMONITOR,
        _: HDC,
        _: *mut RECT,
        param: LPARAM,
    ) -> i32 {
        // EnumDisplayMonitors invokes this callback synchronously with a live Vec.
        unsafe { &mut *(param as *mut Vec<HMONITOR>) }.push(monitor);
        1
    }

    let mut monitors = Vec::<HMONITOR>::new();
    if unsafe {
        EnumDisplayMonitors(
            null_mut(),
            null(),
            Some(collect),
            (&raw mut monitors) as LPARAM,
        )
    } == 0
    {
        return Err(io::Error::last_os_error()).context("Не удалось перечислить дисплеи");
    }
    let mut displays: Vec<_> = monitors
        .into_iter()
        .map(|monitor| RecordingDisplay::from_monitor(monitor).map(|display| display.identity()))
        .collect::<Result<_>>()?;
    ensure!(!displays.is_empty(), "Нет активных дисплеев");
    displays.sort_unstable();
    Ok(displays)
}

pub(crate) fn physical_cursor() -> Result<(i32, i32)> {
    let mut position = POINT::default();
    if unsafe { GetPhysicalCursorPos(&mut position) } == 0 {
        return Err(io::Error::last_os_error()).context("Не удалось определить положение курсора");
    }
    Ok((position.x, position.y))
}

#[cfg(test)]
mod tests {
    use super::*;
    use tiny_skia::{Color, Pixmap};

    const LEFT: DisplayIdentity = (1, [1; 32], [-8, -2, 0, 4]);
    const RIGHT: DisplayIdentity = (2, [2; 32], [0, 0, 12, 8]);

    fn frame(bounds: RECT) -> Result<Capture> {
        let mut pixels = Pixmap::new(
            (bounds.right - bounds.left) as u32,
            (bounds.bottom - bounds.top) as u32,
        )
        .unwrap();
        pixels.fill(if bounds.left < 0 {
            Color::WHITE
        } else {
            Color::BLACK
        });
        Ok(Capture {
            pixels,
            display: None,
            selected: false,
        })
    }

    #[test]
    fn capture_keeps_distinct_frames_and_negative_origin() {
        let desktop = capture_displays(vec![LEFT, RIGHT], frame).unwrap();
        assert_eq!(desktop.frames.len(), 2);
        assert!(matches!(
            desktop.frames[0].display,
            Some(Display::Origin(-8, -2))
        ));
        assert_eq!(desktop.frames[0].pixels.width(), 8);
        assert_eq!(desktop.frames[0].pixels.data()[0], 255);
        assert!(matches!(
            desktop.frames[1].display,
            Some(Display::Origin(0, 0))
        ));
        assert_eq!(desktop.frames[1].pixels.width(), 12);
        assert_eq!(desktop.frames[1].pixels.data()[0], 0);
    }

    #[test]
    fn a_failed_display_discards_the_capture() {
        let result = capture_displays(vec![LEFT, RIGHT], |bounds| {
            ensure!(bounds.left < 0, "test capture error");
            frame(bounds)
        });
        assert_eq!(result.err().unwrap().to_string(), "test capture error");
    }

    #[test]
    fn moved_or_removed_displays_invalidate_the_snapshot() {
        let desktop = capture_displays(vec![LEFT, RIGHT], frame).unwrap();
        let moved = (LEFT.0, LEFT.1, [-9, -2, -1, 4]);
        assert!(desktop.validate_identities(&[moved, RIGHT]).is_err());
        assert!(desktop.validate_identities(&[RIGHT]).is_err());
        let fresh = capture_displays(vec![RIGHT], frame).unwrap();
        assert!(fresh.validate_identities(&[RIGHT]).is_ok());
    }
}
