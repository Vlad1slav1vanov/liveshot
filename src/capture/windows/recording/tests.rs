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
