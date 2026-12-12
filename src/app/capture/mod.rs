pub(super) mod export;
#[cfg(all(test, any(windows, target_os = "macos")))]
mod tests;
use super::{App, Event};
#[cfg(any(windows, target_os = "macos"))]
use crate::window::Action;
use crate::{
    capture::{self, Capture},
    editor::{CaptureMode, Editor},
    model::Command,
    settings::{Settings, ShotAction},
    window::{
        WindowUi,
        interaction_trace::{Trace, ticks},
    },
};
use anyhow::{Context, Result};
use std::time::Instant;
use winit::event_loop::ActiveEventLoop;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Plan {
    mode: CaptureMode,
    full: bool,
    automatic: Option<ShotAction>,
}

impl Plan {
    fn new(command: Command, settings: &Settings) -> Self {
        let mut plan = Self {
            mode: CaptureMode::Snapshot,
            full: command == Command::Full,
            automatic: None,
        };
        match command {
            Command::Area => plan.automatic = Some(settings.area_action),
            Command::Full => plan.automatic = Some(settings.full_action),
            #[cfg(any(windows, target_os = "macos"))]
            Command::VideoArea => plan.mode = CaptureMode::Video,
            #[cfg(any(windows, target_os = "macos"))]
            Command::Gif => plan.mode = CaptureMode::Gif,
            _ => {}
        }
        if plan.automatic == Some(ShotAction::Edit) {
            plan.automatic = None;
        }
        plan
    }

    fn editor(self, mut frame: Capture) -> Editor {
        let was_selected = frame.selected;
        frame.selected |= self.full;
        let mut editor = Editor::new(frame);
        // Full desktop overlays must keep the original physical placement.
        editor.frame.selected = was_selected;
        editor.mode = self.mode;
        editor.after_selection = self.automatic;
        editor
    }
}

#[derive(Default)]
pub(super) enum Operation {
    #[default]
    Idle,
    #[cfg(target_os = "linux")]
    Access,
    Reading {
        plan: Plan,
        trace: Option<u64>,
    },
    Saving,
}

impl App {
    pub(super) fn busy(&self) -> bool {
        #[cfg(windows)]
        if !matches!(self.picker, super::picker::Picker::Idle) {
            return true;
        }
        #[cfg(any(windows, target_os = "macos"))]
        if self.active_recording.preparing() {
            return true;
        }
        !matches!(self.capture, Operation::Idle)
    }

    pub(super) fn begin_capture(
        &mut self,
        el: &ActiveEventLoop,
        cmd: Command,
        source: Option<Result<capture::Monitor>>,
        dismissed: bool,
    ) {
        let started = std::env::var_os("LIVESHOT_TIMING").map(|_| Instant::now());

        #[cfg(target_os = "linux")]
        if self.access_required && self.ui.is_some() {
            self.capture = Operation::Access;

            let proxy = self.proxy.clone();
            std::thread::spawn(move || {
                let result = capture::wayland::request_access();
                let _ = proxy.send_event(Event::ScreenshotAccess(cmd, result));
            });
            return;
        }

        self.timing = started;
        let trace = Trace::capture_time();
        let plan = Plan::new(cmd, &self.settings);
        let capture = capture::prepare(el, cmd, source);
        let dismiss = self.ui.is_some() || dismissed;

        self.close();
        self.capture = Operation::Reading { plan, trace };

        let proxy = self.proxy.clone();
        std::thread::spawn(move || {
            if dismiss {
                std::thread::sleep(std::time::Duration::from_millis(70));
            }

            let _ = proxy.send_event(Event::Captured(capture()));
        });
    }

    pub(super) fn captured(&mut self, el: &ActiveEventLoop, result: Result<Option<Capture>>) {
        let Operation::Reading {
            plan,
            trace: trace_started,
        } = self.capture
        else {
            return;
        };
        self.capture = Operation::Idle;

        match result {
            Ok(Some(frame)) if plan.full && plan.automatic == Some(ShotAction::Save) => {
                self.write_png(frame, None, true)
            }
            Ok(Some(frame)) => {
                #[cfg(any(windows, target_os = "macos"))]
                if plan.full && plan.automatic == Some(ShotAction::Copy) {
                    #[cfg(windows)]
                    let result = self
                        .tray
                        .as_ref()
                        .context("Нет окна для буфера обмена")
                        .and_then(|tray| tray.copy_image(&frame.pixels));
                    #[cfg(target_os = "macos")]
                    let result = crate::controls::clipboard::copy_image(&frame.pixels);
                    match result {
                        Ok(()) => self.copied(),
                        Err(error) => self.recover_full(
                            el,
                            frame,
                            format!("Не удалось скопировать снимок. {error:#}"),
                        ),
                    }
                    return;
                }
                if let Err(e) = self.open_editor(el, plan.editor(frame), trace_started) {
                    self.notice(el, format!("{e:#}"));
                }
            }
            Ok(None) => {}
            Err(e) => {
                #[cfg(target_os = "linux")]
                if e.is::<capture::wayland::AccessRequired>() {
                    self.access_required = true;
                    self.notice(el, capture::wayland::AccessRequired.to_string());
                    return;
                }
                self.notice(el, format!("{e:#}"));
            }
        }
    }

    pub(super) fn recover_full(
        &mut self,
        el: &ActiveEventLoop,
        frame: Capture,
        mut message: String,
    ) {
        let plan = Plan {
            mode: CaptureMode::Snapshot,
            full: true,
            automatic: None,
        };
        if let Err(error) = self.open_editor(el, plan.editor(frame), None) {
            message.push_str(&format!(" · {error:#}"));
        }
        self.notice(el, message);
    }

    pub(super) fn after_selection(
        &mut self,
        el: &ActiveEventLoop,
        action: ShotAction,
    ) -> Result<()> {
        self.redraw();
        let (Some(editor), Some(ui)) = (&mut self.editor, &mut self.ui) else {
            return Ok(());
        };
        if !editor.can_export() || self.pressed {
            return Ok(());
        }
        match action {
            #[cfg(any(windows, target_os = "macos"))]
            ShotAction::Copy => self.action(el, Action::Copy)?,
            ShotAction::Save => {
                let image = editor
                    .export(&mut ui.fonts)
                    .context("Не удалось подготовить снимок")?;
                self.save(image, None);
            }
            _ => {
                let _ = el;
            }
        }
        Ok(())
    }

    pub(super) fn open_editor(
        &mut self,
        el: &ActiveEventLoop,
        editor: Editor,
        trace_started: Option<u64>,
    ) -> Result<()> {
        let mut ui = WindowUi::new(el, Some(&editor))?;
        #[cfg(any(windows, target_os = "macos"))]
        {
            ui.stop_keys = [Command::Gif, Command::Video]
                .map(|cmd| self.keys.as_ref().and_then(|keys| keys.active_label(cmd)));
        }
        if let Some(trace) = &mut ui.trace
            && let Some(started) = trace_started
        {
            trace.capture_requested(started);
        }
        let window = ui.window.id();
        let scale = ui.window.scale_factor() as f32;
        let measured = ui.trace.is_some();
        let proxy = self.proxy.clone();
        let _ = std::thread::Builder::new()
            .name("liveshot-fonts".into())
            .spawn(move || {
                let started = measured.then(ticks);
                let fonts = Box::new(WindowUi::preload_editor_fonts(scale));
                let timing = started.map(|started| (started, ticks()));
                let _ = proxy.send_event(Event::EditorFonts(window, fonts, timing));
            });
        self.pointer = ui.pointer.unwrap_or_default();
        self.editor = Some(editor);
        self.ui = Some(ui);
        self.redraw();
        Ok(())
    }
}
