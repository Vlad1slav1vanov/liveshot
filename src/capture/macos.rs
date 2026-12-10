use crate::model::Capture;
use anyhow::{Context, Result, bail, ensure};
use block2::RcBlock;
use core_graphics::{
    access::ScreenCaptureAccess,
    base::kCGImageAlphaPremultipliedLast,
    color_space::CGColorSpace,
    context::CGContext,
    display::CGDisplay,
    event::CGEvent,
    event_source::{CGEventSource, CGEventSourceStateID},
    geometry::{CGPoint, CGRect, CGSize},
    image::CGImageRef,
};
use foreign_types::ForeignTypeRef;
use objc2::AnyThread;
use objc2_foundation::{NSArray, NSError};
use objc2_screen_capture_kit::{
    SCContentFilter, SCScreenshotManager, SCShareableContent, SCStreamConfiguration,
};
use std::sync::mpsc;
use tiny_skia::Pixmap;

fn cursor_location() -> Result<CGPoint> {
    let source = CGEventSource::new(CGEventSourceStateID::CombinedSessionState)
        .ok()
        .context("Cannot locate pointer")?;
    CGEvent::new(source)
        .ok()
        .context("Cannot read pointer")
        .map(|event| event.location())
}

pub(super) fn display_at_cursor() -> Result<u32> {
    let point = cursor_location()?;
    let (ids, count) = CGDisplay::displays_with_point(point, 1)
        .map_err(|e| anyhow::anyhow!("Display lookup failed ({e})"))?;
    ensure!(count > 0, "No display at pointer");
    Ok(ids[0])
}

pub(super) fn cursor_on_display(id: u32, width: u32, height: u32) -> Option<crate::model::Point> {
    let point = cursor_location().ok()?;
    let bounds = CGDisplay::new(id).bounds();
    let x = point.x - bounds.origin.x;
    let y = point.y - bounds.origin.y;
    ((0.0..bounds.size.width).contains(&x) && (0.0..bounds.size.height).contains(&y)).then(|| {
        crate::model::Point::new(
            (x * f64::from(width) / bounds.size.width) as f32,
            (y * f64::from(height) / bounds.size.height) as f32,
        )
    })
}

pub fn capture() -> Result<Capture> {
    capture_display(display_at_cursor()?)
}

pub(super) fn capture_display(id: u32) -> Result<Capture> {
    ensure!(
        objc2::available!(macos = 14.0),
        "Liveshot requires macOS 14 or later"
    );

    ensure!(id != 0, "Не удалось определить монитор меню");
    ensure!(
        ScreenCaptureAccess.preflight() || ScreenCaptureAccess.request(),
        "Разрешите Liveshot запись экрана и системного звука в настройках конфиденциальности macOS, затем откройте приложение снова."
    );

    let (send, recv) = mpsc::channel();

    // ScreenCaptureKit invokes these blocks on its queues. Copy the bitmap
    // inside the callback, while the borrowed Objective-C objects are valid.
    let content = RcBlock::new(
        move |content: *mut SCShareableContent, error: *mut NSError| unsafe {
            let result = (|| -> Result<()> {
                if let Some(err) = error.as_ref() {
                    bail!("{}", err.localizedDescription());
                }

                let list = content
                    .as_ref()
                    .context("Missing shareable content")?
                    .displays();
                let display = list
                    .iter()
                    .find(|d| d.displayID() == id)
                    .context("Исходный монитор отключён")?;

                let filter = SCContentFilter::initWithDisplay_excludingWindows(
                    SCContentFilter::alloc(),
                    &display,
                    &NSArray::new(),
                );
                let bounds = filter.contentRect();
                let scale = f64::from(filter.pointPixelScale());
                let config = SCStreamConfiguration::new();
                config.setWidth((bounds.size.width * scale).round() as usize);
                config.setHeight((bounds.size.height * scale).round() as usize);
                config.setShowsCursor(false);

                let ready = send.clone();
                let image = RcBlock::new(
                    move |ptr: *mut objc2_core_graphics::CGImage, err: *mut NSError| {
                        let frame = (|| -> Result<Capture> {
                            if let Some(e) = err.as_ref() {
                                bail!("{}", e.localizedDescription());
                            }
                            ensure!(!ptr.is_null(), "Empty screenshot");
                            let img = CGImageRef::from_ptr(ptr.cast()).to_owned();
                            let (w, h) = (img.width(), img.height());
                            let mut pixels = Pixmap::new(w.try_into()?, h.try_into()?)
                                .context("Invalid display dimensions")?;

                            let ctx = CGContext::create_bitmap_context(
                                Some(pixels.data_mut().as_mut_ptr().cast()),
                                w,
                                h,
                                8,
                                w * 4,
                                &CGColorSpace::create_device_rgb(),
                                kCGImageAlphaPremultipliedLast,
                            );
                            ctx.draw_image(
                                CGRect::new(
                                    &CGPoint::new(0., 0.),
                                    &CGSize::new(w as f64, h as f64),
                                ),
                                &img,
                            );
                            drop(ctx);

                            Ok(Capture {
                                pixels,
                                display: Some(crate::model::Display::Mac(id)),
                                selected: false,
                            })
                        })();
                        let _ = ready.send(frame);
                    },
                );

                SCScreenshotManager::captureImageWithFilter_configuration_completionHandler(
                    &filter,
                    &config,
                    Some(&image),
                );
                Ok(())
            })();
            if let Err(e) = result {
                let _ = send.send(Err(e));
            }
        },
    );
    unsafe {
        SCShareableContent::getShareableContentExcludingDesktopWindows_onScreenWindowsOnly_completionHandler(false,true,&content);
    }

    recv.recv_timeout(std::time::Duration::from_secs(30))
        .context("ScreenCaptureKit timed out")?
}
