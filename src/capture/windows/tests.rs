use super::*;
use crate::{
    editor::{Editor, View},
    graphics::fonts::Fonts,
    model::Point,
};

#[test]
fn gdi_preserves_physical_pixels_on_negative_origin_display() {
    let size = IntSize::from_wh(1920, 1080).unwrap();
    let source = Dib::new(null_mut(), size).unwrap();
    let rect = RECT {
        left: -1920,
        top: -120,
        right: 0,
        bottom: 960,
    };
    unsafe {
        // Map the left monitor to a private memory DC. No desktop DC is used.
        assert_ne!(
            SetWindowOrgEx(source.dc, rect.left, rect.top, null_mut()),
            0
        );
        assert_ne!(
            PatBlt(source.dc, rect.left, rect.top, 1920, 1080, BLACKNESS),
            0
        );
        assert_ne!(
            SetPixelV(source.dc, rect.left + 150, rect.top + 120, 0x00345678),
            0
        );
    }

    let frame = copy_rect(source.dc, rect).unwrap();
    assert!(matches!(frame.display, Some(Display::Origin(-1920, -120))));
    assert_eq!(
        (frame.pixels.width(), frame.pixels.height()),
        (size.width(), size.height())
    );

    let attrs =
        crate::window::capture_attributes(winit::window::Window::default_attributes(), &frame)
            .unwrap();
    assert_eq!(
        attrs.position,
        Some(winit::dpi::PhysicalPosition::new(-1920, -120).into())
    );
    assert_eq!(
        attrs.inner_size,
        Some(winit::dpi::PhysicalSize::new(1920u32, 1080u32).into())
    );
    assert!(attrs.fullscreen.is_none());

    let mut editor = Editor::new(frame);
    let view = View::fit(&editor.frame.pixels, 1920, 1080);
    // A 400×(800/3) logical selection at 150% is 600×400 physical pixels.
    let physical = |x: f32, y: f32| view.image(Point::new(x * 1.5, y * 1.5));
    editor.press(physical(500., 80. + 400. / 1.5), 6.);
    editor.release(physical(100., 80.));

    let crop = editor.export(&mut Fonts::default()).unwrap();
    assert_eq!((crop.width(), crop.height()), (600, 400));

    let pixel = crop.pixel(0, 0).unwrap();
    assert_eq!(
        [pixel.red(), pixel.green(), pixel.blue(), pixel.alpha()],
        [0x78, 0x56, 0x34, 255]
    );
}
