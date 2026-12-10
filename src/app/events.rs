use super::App;
use crate::{
    controls,
    fonts::Fonts,
    model::{Capture, Command},
};
use anyhow::Result;
use std::{path::PathBuf, time::Instant};
use winit::{
    application::ApplicationHandler,
    event::WindowEvent,
    event_loop::{ActiveEventLoop, ControlFlow},
    window::WindowId,
};

pub(crate) enum Event {
    #[cfg(any(target_os = "linux", target_os = "windows"))]
    Command(Command),
    Menu(Command),
    Hotkey(u32),
    Captured(Command, Result<Option<Capture>>),
    #[cfg(windows)]
    PickerCaptured(u64, Result<crate::capture::PickerDesktop>),
    #[cfg(windows)]
    DisplaysChanged,
    #[cfg(target_os = "macos")]
    GifMenu(u32),
    #[cfg(any(windows, target_os = "macos"))]
    GifSelection(Result<Capture>),
    #[cfg(any(windows, target_os = "macos"))]
    GifStarted(u64, Instant),
    #[cfg(any(windows, target_os = "macos"))]
    GifFinished(u64, Result<PathBuf>),
    #[cfg(any(windows, target_os = "macos"))]
    VideoMenu(Result<crate::video::Target>),
    #[cfg(any(windows, target_os = "macos"))]
    VideoStarted(u64),
    #[cfg(windows)]
    OpenVideoFolder(PathBuf),
    #[cfg(any(windows, target_os = "macos"))]
    VideoFinished(u64, Result<crate::video::Saved>),
    EditorFonts(WindowId, Box<Fonts>, Option<(u64, u64)>),
    Saved(Result<PathBuf>),
    #[cfg(target_os = "linux")]
    PortalLabels([String; 2]),
    #[cfg(target_os = "linux")]
    PortalUnavailable(String),
    #[cfg(target_os = "linux")]
    ScreenshotAccess(Command, Result<()>),
    #[cfg(target_os = "linux")]
    Notice(String),
}

impl ApplicationHandler<Event> for App {
    fn resumed(&mut self, el: &ActiveEventLoop) {
        if self.initialized {
            return;
        }

        self.initialized = true;
        match controls::tray(self.proxy.clone()) {
            Ok(tray) => self.tray = Some(tray),
            Err(e) => eprintln!("Tray: {e:#}"),
        }

        #[cfg(any(windows, target_os = "macos"))]
        if let Some(tray) = &self.tray {
            tray.set_audio(self.settings.audio);
        }
        self.initialize_shortcuts();

        let shortcut_errors = self.binding_errors.iter().any(Option::is_some);
        if let Some(cmd) = self.initial.take() {
            self.command(el, cmd, false);
        } else if !self.notice.is_empty() || self.tray.is_none() || shortcut_errors {
            self.show_settings(el);
            if shortcut_errors && let Some(ui) = &mut self.ui {
                ui.change_page(crate::window::SettingsPage::Shortcuts);
            }
        }
    }

    fn user_event(&mut self, el: &ActiveEventLoop, event: Event) {
        match event {
            #[cfg(any(target_os = "linux", target_os = "windows"))]
            Event::Command(cmd) => self.command(el, cmd, false),
            Event::Menu(cmd) => self.command(el, cmd, true),
            Event::Hotkey(id) => self.hotkey(el, id),
            Event::Captured(cmd, result) => self.captured(el, cmd, result),
            #[cfg(windows)]
            Event::PickerCaptured(id, result) => self.picker_captured(el, id, result),
            #[cfg(windows)]
            Event::DisplaysChanged => self.validate_picker_displays(el),
            #[cfg(target_os = "macos")]
            Event::GifMenu(display) => self.gif_menu(el, display),
            #[cfg(any(windows, target_os = "macos"))]
            Event::GifSelection(result) => self.gif_selection(el, result),
            #[cfg(any(windows, target_os = "macos"))]
            Event::GifStarted(id, first_frame) => self.gif_started(id, first_frame),
            #[cfg(any(windows, target_os = "macos"))]
            Event::GifFinished(id, result) => self.gif_finished(el, id, result),
            #[cfg(any(windows, target_os = "macos"))]
            Event::VideoMenu(target) => self.video_menu(el, target),
            #[cfg(any(windows, target_os = "macos"))]
            Event::VideoStarted(id) => self.video_started(id),
            #[cfg(windows)]
            Event::OpenVideoFolder(folder) => self.open_video_folder(el, &folder),
            #[cfg(any(windows, target_os = "macos"))]
            Event::VideoFinished(id, result) => self.video_finished(el, id, result),
            Event::EditorFonts(window, fonts, timing) => {
                if let Some(ui) = &mut self.ui
                    && ui.window.id() == window
                {
                    ui.fonts = *fonts;
                    if let Some(trace) = &mut ui.trace
                        && let Some((started, finished)) = timing
                    {
                        trace.stage("fonts", started, finished);
                    }
                    if self
                        .editor
                        .as_ref()
                        .is_some_and(|editor| editor.rect.is_some())
                    {
                        self.redraw();
                    }
                }
            }
            Event::Saved(result) => {
                self.busy = false;
                match result {
                    Ok(_) => self.close(),
                    Err(e) => self.notice(el, format!("{e:#}")),
                }
            }
            #[cfg(target_os = "linux")]
            Event::ScreenshotAccess(cmd, result) => {
                self.busy = false;
                match result {
                    Ok(()) => {
                        self.access_required = false;
                        self.command(el, cmd, false);
                    }
                    Err(e) => self.notice(el, format!("Доступ к снимку экрана не получен. {e:#}")),
                }
            }
            #[cfg(target_os = "linux")]
            Event::PortalLabels(labels) => {
                self.labels = labels;
                self.redraw();
            }
            #[cfg(target_os = "linux")]
            Event::PortalUnavailable(reason) => {
                self.portal = None;
                self.labels = ["liveshot area".into(), "liveshot full".into()];
                eprintln!("GlobalShortcuts: {reason}");
                self.redraw();
            }
            #[cfg(target_os = "linux")]
            Event::Notice(msg) => self.notice(el, msg),
        }
    }

    fn about_to_wait(&mut self, el: &ActiveEventLoop) {
        #[cfg(target_os = "macos")]
        if let Some(tray) = &self.tray {
            tray.set_recording_state(
                self.active_recording.gif_stage(),
                self.active_recording.video_stage(),
                self.busy || self.editor.is_some(),
            );
        }
        let mut update = self.ui.as_mut().and_then(|ui| ui.control_update_at);
        if update.is_some_and(|at| Instant::now() >= at) {
            if let Some(ui) = &mut self.ui {
                ui.control_update_at = None;
            }
            self.redraw();
            update = None;
        }
        #[cfg(any(windows, target_os = "macos"))]
        if let Some(next_second) = self.active_recording.update_gif_timer(Instant::now()) {
            update = Some(update.map_or(next_second, |control| control.min(next_second)));
        }
        el.set_control_flow(update.map_or(ControlFlow::Wait, ControlFlow::WaitUntil));
    }

    fn window_event(&mut self, el: &ActiveEventLoop, id: WindowId, event: WindowEvent) {
        #[cfg(any(windows, target_os = "macos"))]
        match self.gif_overlay_event(id, &event) {
            Ok(true) => return,
            Ok(false) => {}
            Err(error) => {
                self.handle_recording_command(Command::StopGif, false);
                self.notice(
                    el,
                    format!("Не удалось показать панель записи GIF. {error:#}"),
                );
                return;
            }
        }
        #[cfg(windows)]
        if self.picker.owns_window(id) {
            if let Err(error) = self.picker_input(el, id, event) {
                self.fail_picker(el, error);
            }
            return;
        }
        if self.ui.as_ref().is_some_and(|ui| ui.window.id() == id)
            && let Err(e) = self.window_input(el, event)
        {
            self.notice(el, format!("{e:#}"));
        }
    }
}
