use super::{App, Event};
use crate::{
    capture,
    editor::Editor,
    model::{Capture, Command},
    settings::Settings,
    storage,
    window::{
        Action, WindowUi,
        interaction_trace::{Trace, ticks},
    },
};
use anyhow::{Context, Result};
use std::time::Instant;
use winit::event_loop::ActiveEventLoop;

impl App {
    pub(super) fn command(&mut self, el: &ActiveEventLoop, cmd: Command, from_menu: bool) {
        if cmd == Command::Quit {
            el.exit();
            return;
        }

        if self.busy || self.editor.is_some() {
            if let Some(ui) = &self.ui {
                ui.window.focus_window();
            }
            return;
        }

        if cmd == Command::Settings {
            self.show_settings(el);
            return;
        }

        let started = std::env::var_os("LIVESHOT_TIMING").map(|_| Instant::now());

        #[cfg(target_os = "linux")]
        if self.access_required && self.ui.is_some() {
            self.busy = true;

            let proxy = self.proxy.clone();
            std::thread::spawn(move || {
                let result = capture::wayland::request_access();
                let _ = proxy.send_event(Event::ScreenshotAccess(cmd, result));
            });
            return;
        }

        if self.settings.folder().is_none() {
            self.notice(el, "Выберите папку для сохранения снимков".into());
            return;
        }

        self.timing = started;
        self.trace_capture_started = Trace::capture_time();
        let capture = capture::prepare(el, cmd);
        let dismiss = self.ui.is_some() || from_menu;

        self.close();
        self.busy = true;

        let proxy = self.proxy.clone();
        std::thread::spawn(move || {
            if dismiss {
                std::thread::sleep(std::time::Duration::from_millis(70));
            }

            let _ = proxy.send_event(Event::Captured(cmd, capture()));
        });
    }

    fn save(&mut self, image: tiny_skia::Pixmap) {
        self.busy = true;

        let proxy = self.proxy.clone();
        let directory = self.settings.directory.clone();

        std::thread::spawn(move || {
            let result =
                Settings::destination(directory).and_then(|dir| storage::save(&dir, &image));
            let _ = proxy.send_event(Event::Saved(result));
        });
    }

    pub(super) fn captured(
        &mut self,
        el: &ActiveEventLoop,
        cmd: Command,
        result: Result<Option<Capture>>,
    ) {
        self.busy = false;
        let trace_started = self.trace_capture_started.take();

        match result {
            Ok(Some(frame)) if cmd == Command::Full => self.save(frame.pixels),
            Ok(Some(frame)) => {
                let editor = Editor::new(frame);
                match WindowUi::new(el, Some(&editor)) {
                    Ok(mut ui) => {
                        if let Some(trace) = &mut ui.trace
                            && let Some(started) = trace_started
                        {
                            trace.capture_requested(started);
                        }
                        ui.fonts.labels_deferred = true;
                        let window = ui.window.id();
                        let scale = ui.window.scale_factor() as f32;
                        let measured = ui.trace.is_some();
                        let proxy = self.proxy.clone();
                        if std::thread::Builder::new()
                            .name("liveshot-fonts".into())
                            .spawn(move || {
                                let started = measured.then(ticks);
                                let fonts = Box::new(WindowUi::preload_editor_fonts(scale));
                                let timing = started.map(|started| (started, ticks()));
                                let _ = proxy.send_event(Event::EditorFonts(window, fonts, timing));
                            })
                            .is_err()
                        {
                            ui.fonts.labels_deferred = false;
                        }
                        self.editor = Some(editor);
                        self.ui = Some(ui);
                        self.redraw();
                    }
                    Err(e) => self.notice(el, format!("{e:#}")),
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

    pub(super) fn action(&mut self, el: &ActiveEventLoop, action: Action) -> Result<()> {
        if self.busy {
            return Ok(());
        }

        match action {
            Action::Command(cmd) => self.command(el, cmd, false),
            Action::Folder => self.choose_folder()?,
            Action::Key(index) => self.start_binding(index),
            Action::Save => {
                if let (Some(editor), Some(ui)) = (&mut self.editor, &mut self.ui)
                    && let Some(image) = editor.export(&mut ui.fonts)
                {
                    self.save(image);
                }
            }
            Action::Edit(edit) => {
                if let Some(editor) = &mut self.editor {
                    editor.apply(edit);
                }
            }
        }

        self.redraw();

        Ok(())
    }

    fn choose_folder(&mut self) -> Result<()> {
        let mut dialog = rfd::FileDialog::new().set_title("Папка снимков");
        if let Some(ui) = &self.ui {
            dialog = dialog.set_parent(ui.window.as_ref());
        }
        if let Some(path) = self.settings.folder() {
            dialog = dialog.set_directory(path);
        }

        if let Some(path) = dialog.pick_folder() {
            tempfile::NamedTempFile::new_in(&path).with_context(|| path.display().to_string())?;

            let mut next = self.settings.clone();
            next.directory = Some(path);
            next.write(&self.config)?;
            self.settings = next;
        }

        Ok(())
    }
}
