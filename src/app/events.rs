use super::App;
#[cfg(not(target_os = "macos"))]
use crate::model::Command;
use crate::{controls, fonts::Fonts, model::Capture};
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
    #[cfg(target_os = "linux")]
    Menu(Command),
    #[cfg(any(windows, target_os = "macos"))]
    MenuAction(super::menu::Request),
    #[cfg(any(windows, target_os = "macos"))]
    Thumbnail(u64, super::result::Thumbnails),
    Hotkey(u32),
    Captured(super::commands::Plan, Result<Option<Capture>>),
    #[cfg(windows)]
    PickerCaptured(u64, Result<crate::capture::PickerDesktop>),
    #[cfg(windows)]
    DisplaysChanged,
    #[cfg(any(windows, target_os = "macos"))]
    GifStarted(u64, Instant),
    #[cfg(any(windows, target_os = "macos"))]
    GifFinished(u64, Result<PathBuf>),
    #[cfg(any(windows, target_os = "macos"))]
    VideoStarted(u64, Instant),
    #[cfg(any(windows, target_os = "macos"))]
    VideoFinished(u64, Result<crate::video::Saved>),
    EditorFonts(WindowId, Box<Fonts>, Option<(u64, u64)>),
    Saved(Result<PathBuf>, (u32, u32), Option<Capture>),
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
        #[cfg(target_os = "macos")]
        {
            self.background |= crate::instance::login_launch();
        }
        match controls::tray(self.proxy.clone()) {
            Ok(tray) => self.tray = Some(tray),
            Err(e) => eprintln!("Tray: {e:#}"),
        }

        self.initialize_shortcuts();

        let shortcut_errors = self.binding_errors.iter().any(Option::is_some);
        if let Some(cmd) = self.initial.take() {
            self.command(el, cmd, false);
        } else if !self.background
            && (self.tray.is_none() || !self.notice.is_empty() || shortcut_errors)
        {
            self.show_settings(el);
            if shortcut_errors && let Some(ui) = &mut self.ui {
                self.settings_page = crate::window::SettingsPage::Shortcuts;
                ui.change_page(self.settings_page);
            }
        }
    }

    fn user_event(&mut self, el: &ActiveEventLoop, event: Event) {
        match event {
            #[cfg(any(target_os = "linux", target_os = "windows"))]
            Event::Command(cmd) => self.command(el, cmd, false),
            #[cfg(any(windows, target_os = "macos"))]
            Event::MenuAction(request) => self.menu_command(el, request),
            #[cfg(any(windows, target_os = "macos"))]
            Event::Thumbnail(id, images) => self.results.thumbnail(id, images),
            #[cfg(target_os = "linux")]
            Event::Menu(cmd) => self.command(el, cmd, true),
            Event::Hotkey(id) => self.hotkey(el, id),
            Event::Captured(cmd, result) => self.captured(el, cmd, result),
            #[cfg(windows)]
            Event::PickerCaptured(id, result) => self.picker_captured(el, id, result),
            #[cfg(windows)]
            Event::DisplaysChanged => {
                self.recording_displays_changed();
                self.validate_picker_displays(el);
            }
            #[cfg(any(windows, target_os = "macos"))]
            Event::GifStarted(id, at) => self.gif_started(id, at),
            #[cfg(any(windows, target_os = "macos"))]
            Event::GifFinished(id, result) => self.gif_finished(el, id, result),
            #[cfg(any(windows, target_os = "macos"))]
            Event::VideoStarted(id, at) => self.video_started(id, at),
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
            Event::Saved(result, size, recovery) => {
                self.busy = false;
                match result {
                    Ok(path) => {
                        self.close();
                        #[cfg(any(windows, target_os = "macos"))]
                        self.saved_png(path, size);
                        #[cfg(target_os = "linux")]
                        let _ = (path, size);
                    }
                    Err(e) => {
                        let message = format!("Не удалось сохранить снимок. {e:#}");
                        if let Some(frame) = recovery {
                            self.recover_full(el, frame, message)
                        } else {
                            self.notice(el, message)
                        }
                    }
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
        let mut update = self.ui.as_mut().and_then(|ui| ui.control_update_at);
        if update.is_some_and(|at| Instant::now() >= at) {
            if let Some(ui) = &mut self.ui {
                ui.control_update_at = None;
            }
            self.redraw();
            update = None;
        }
        #[cfg(any(windows, target_os = "macos"))]
        {
            let recording = self.recording_tick(el);
            let result = self.results.tick(el, &self.proxy, self.settings.theme);
            self.check_preferences_position();
            self.sync_menu(el);
            update = [update, recording, result].into_iter().flatten().min();
        }
        el.set_control_flow(update.map_or(ControlFlow::Wait, ControlFlow::WaitUntil));
    }

    fn window_event(&mut self, el: &ActiveEventLoop, id: WindowId, event: WindowEvent) {
        #[cfg(any(windows, target_os = "macos"))]
        if self.recording_window_event(el, id, &event)
            || self.results.input(id, &event, self.settings.theme)
        {
            return;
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
