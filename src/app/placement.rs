//! Settings may be opened during capture only on another display. Validate
//! the actual native frame, including decoration, before making it visible.
use super::App;
use crate::window::WindowUi;
use anyhow::{Context, Result, ensure};
use winit::{
    dpi::{LogicalSize, PhysicalPosition},
    event_loop::ActiveEventLoop,
    monitor::MonitorHandle,
    window::Window,
};

fn id(monitor: &MonitorHandle) -> usize {
    #[cfg(windows)]
    {
        use winit::platform::windows::MonitorHandleExtWindows;
        monitor.hmonitor() as usize
    }
    #[cfg(target_os = "macos")]
    {
        use winit::platform::macos::MonitorHandleExtMacOS;
        monitor.native_id() as usize
    }
}

fn inside(window: &Window, recording: usize) -> bool {
    let (Some(monitor), Ok(position)) = (window.current_monitor(), window.outer_position()) else {
        return false;
    };
    if id(&monitor) == recording {
        return false;
    }
    let origin = monitor.position();
    let bounds = monitor.size();
    let size = window.outer_size();
    let margin = (18. * monitor.scale_factor()).ceil() as i32;
    let x = position.x - origin.x;
    let y = position.y - origin.y;
    x >= margin
        && y >= margin
        && x + size.width as i32 + margin <= bounds.width as i32
        && y + size.height as i32 + margin <= bounds.height as i32
}

impl App {
    pub(super) fn settings_monitor(&self, el: &ActiveEventLoop) -> Option<MonitorHandle> {
        let target = self.active_recording.monitor_id()?;
        el.available_monitors().find(|monitor| {
            let size = monitor.size().to_logical::<f64>(monitor.scale_factor());
            id(monitor) != target && size.width >= 500. && size.height >= 480.
        })
    }

    pub(super) fn open_recording_preferences(&mut self, el: &ActiveEventLoop) -> Result<()> {
        if let Some(ui) = &self.ui {
            ui.window.focus_window();
            return Ok(());
        }
        let target = self
            .active_recording
            .monitor_id()
            .context("Запись завершена")?;
        let monitor = self
            .settings_monitor(el)
            .context("Для настроек во время записи нужен второй экран")?;
        let scale = monitor.scale_factor();
        let size = monitor.size().to_logical::<f64>(scale);
        let width = (size.width - 96.).min(720.);
        let height = (size.height - 160.).min(648.);
        let origin = monitor.position();
        let position = PhysicalPosition::new(
            origin.x + ((size.width - width) * scale * 0.5) as i32,
            origin.y + ((size.height - height - 36.) * scale * 0.5) as i32,
        );
        let attrs = Window::default_attributes()
            .with_title("Liveshot · Настройки во время записи")
            .with_resizable(false)
            .with_content_protected(true)
            .with_min_inner_size(LogicalSize::new(384., 296.))
            .with_visible(false)
            .with_inner_size(LogicalSize::new(width, height));
        #[cfg(target_os = "macos")]
        let attrs = attrs.with_position(position.to_logical::<f64>(scale));
        #[cfg(windows)]
        let attrs = WindowUi::with_app_icon(attrs.with_position(position))?;
        let window = el.create_window(attrs)?;
        ensure!(inside(&window, target), "Нет места для настроек вне записи");
        #[cfg(target_os = "macos")]
        set_movable(&window, false)?;
        let mut ui = WindowUi::from_window(window)?;
        self.prepare_preferences(&mut ui);
        ui.window.set_visible(true);
        ui.window.focus_window();
        self.ui = Some(ui);
        self.redraw();
        Ok(())
    }

    pub(super) fn release_recording_preferences(&self) {
        if self.editor.is_none()
            && !self.busy()
            && let Some(ui) = &self.ui
        {
            ui.window.set_title("Liveshot · Настройки");
            ui.window.set_content_protected(false);
            ui.window.set_resizable(true);
            ui.window.request_redraw();
            #[cfg(target_os = "macos")]
            let _ = set_movable(&ui.window, true);
        }
    }

    pub(super) fn check_preferences_position(&mut self) {
        if let Some(source) = self.active_recording.monitor_id()
            && !self.busy()
            && self.editor.is_none()
            && let Some(ui) = &self.ui
            && !inside(&ui.window, source)
        {
            self.close();
        }
    }
}

#[cfg(target_os = "macos")]
fn set_movable(window: &Window, movable: bool) -> Result<()> {
    use objc2::{msg_send, runtime::AnyObject};
    use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
    if let RawWindowHandle::AppKit(raw) = window.window_handle()?.as_raw() {
        // The view stays alive on the AppKit thread. During capture this
        // prevents accidentally dragging the preferences into the recording.
        unsafe {
            let view = raw.ns_view.as_ptr().cast::<AnyObject>();
            let native: *mut AnyObject = msg_send![view, window];
            let _: () = msg_send![native, setMovable:movable];
        }
    }
    Ok(())
}
