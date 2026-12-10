use anyhow::{Context, Result, bail};
use objc2::{
    class, msg_send,
    rc::{Allocated, Retained},
    runtime::AnyObject,
};
use objc2_foundation::NSRect;
use tiny_skia::IntRect;
use winit::{
    dpi::{LogicalPosition, LogicalSize},
    platform::macos::WindowAttributesExtMacOS,
    raw_window_handle::{HasWindowHandle, RawWindowHandle},
    window::{Window, WindowAttributes},
};

pub(super) fn attributes(attrs: WindowAttributes, bounds: IntRect, scale: f64) -> WindowAttributes {
    // AppKit places windows in global points even when another screen has focus.
    attrs
        .with_position(LogicalPosition::new(
            bounds.x() as f64 / scale,
            bounds.y() as f64 / scale,
        ))
        .with_inner_size(LogicalSize::new(
            bounds.width() as f64 / scale,
            bounds.height() as f64 / scale,
        ))
        .with_has_shadow(false)
        .with_accepts_first_mouse(true)
}

pub(super) struct Handle(Retained<AnyObject>);

impl Handle {
    pub(super) fn new(window: &Window, interactive: bool) -> Result<Self> {
        let RawWindowHandle::AppKit(raw) = window.window_handle()?.as_raw() else {
            bail!("Окно управления записью GIF недоступно");
        };
        // The NSView comes from the live Winit window. Retain its NSWindow for ordering.
        unsafe {
            let view = raw.ns_view.cast::<AnyObject>().as_ref();
            let window: *mut AnyObject = msg_send![view, window];
            let window =
                Retained::retain(window).context("Окно управления записью GIF недоступно")?;
            let can_join_all_spaces = 1usize << 0;
            let ignores_cycle = 1usize << 6;
            let full_screen_auxiliary = 1usize << 8;
            let _: () = msg_send![
                &*window,
                setCollectionBehavior: can_join_all_spaces | ignores_cycle | full_screen_auxiliary
            ];
            if interactive {
                // Winit's tracking rectangle is normally active for the key window.
                // The Stop tooltip also needs hover events over an inactive window.
                let area: Allocated<AnyObject> = msg_send![class!(NSTrackingArea), alloc];
                let mouse_entered_and_exited = 0x01usize;
                let mouse_moved = 0x02usize;
                let active_always = 0x80usize;
                let in_visible_rect = 0x200usize;
                let enabled_during_drag = 0x400usize;
                let options = mouse_entered_and_exited
                    | mouse_moved
                    | active_always
                    | in_visible_rect
                    | enabled_during_drag;
                let area: Option<Retained<AnyObject>> = msg_send![
                    area,
                    initWithRect: NSRect::default(),
                    options: options,
                    owner: view,
                    userInfo: std::ptr::null::<AnyObject>()
                ];
                let area = area.context("Не удалось настроить подсказку кнопки «Стоп»")?;
                let _: () = msg_send![view, addTrackingArea: &*area];
            }
            Ok(Self(window))
        }
    }

    pub(super) fn show(&self, visible: bool) {
        // orderFrontRegardless leaves the key window and active application alone.
        unsafe {
            if visible {
                let _: () = msg_send![&*self.0, orderFrontRegardless];
            } else {
                let _: () = msg_send![&*self.0, orderOut: std::ptr::null::<AnyObject>()];
            }
        }
    }
}
