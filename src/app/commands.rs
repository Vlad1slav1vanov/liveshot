use super::{App, Event};
use crate::{
    capture,
    editor::Editor,
    model::{Capture, Command},
    settings::Settings,
    storage,
    window::{
        Action, PaletteAction, WindowUi,
        interaction_trace::{Trace, ticks},
    },
};
use anyhow::{Context, Result, ensure};
use std::{path::PathBuf, time::Instant};
use winit::event_loop::ActiveEventLoop;

impl App {
    pub(super) fn command(&mut self, el: &ActiveEventLoop, cmd: Command, from_menu: bool) {
        #[cfg(any(windows, target_os = "macos"))]
        if self.handle_video_command(el, cmd, from_menu) {
            return;
        }
        #[cfg(any(windows, target_os = "macos"))]
        if self.handle_recording_command(cmd, from_menu) {
            return;
        }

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

        #[cfg(windows)]
        if cmd == Command::PickColor {
            self.select_color(el, from_menu);
            return;
        }

        #[cfg(windows)]
        if cmd == Command::Gif {
            self.select_gif(el, from_menu, capture::prepare_recording());
            return;
        }

        #[cfg(any(windows, target_os = "macos"))]
        if cmd == Command::Video {
            self.video_menu(el, crate::video::Target::at_cursor());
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

        if cmd == Command::Full && self.settings.folder().is_none() {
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

    fn save(&mut self, image: tiny_skia::Pixmap, selected: Option<(PathBuf, bool)>) {
        self.busy = true;

        let proxy = self.proxy.clone();
        let directory = self.settings.directory.clone();

        std::thread::spawn(move || {
            let result = match selected {
                Some((path, replace)) => storage::save_selected(&path, replace, &image),
                None => {
                    Settings::destination(directory).and_then(|dir| storage::save(&dir, &image))
                }
            };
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
            Ok(Some(frame)) if cmd == Command::Full => self.save(frame.pixels, None),
            Ok(Some(frame)) => {
                if let Err(e) = self.open_editor(el, Editor::new(frame), trace_started) {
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

    pub(super) fn open_editor(
        &mut self,
        el: &ActiveEventLoop,
        editor: Editor,
        trace_started: Option<u64>,
    ) -> Result<()> {
        let mut ui = WindowUi::new(el, Some(&editor))?;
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
        self.editor = Some(editor);
        self.ui = Some(ui);
        self.redraw();
        Ok(())
    }

    pub(super) fn action(&mut self, el: &ActiveEventLoop, action: Action) -> Result<()> {
        if self.busy {
            return Ok(());
        }

        match action {
            Action::Command(cmd) => self.command(el, cmd, false),
            Action::Folder => {
                if let Some(ui) = &mut self.ui {
                    ui.focus_control(Action::Folder);
                }
                self.choose_folder()?;
            }
            Action::Tab(page) => {
                if self.ui.as_mut().is_some_and(|ui| ui.change_page(page)) {
                    self.cancel_binding();
                }
            }
            Action::ScrollPath(down) => {
                if let Some(ui) = &mut self.ui {
                    ui.scroll_path(down);
                }
            }
            Action::Key(index) => self.start_binding(index),
            #[cfg(windows)]
            Action::Copy => {
                if let (Some(editor), Some(ui)) = (&self.editor, &mut self.ui)
                    && editor.selection_confirmed()
                    && let Some(image) = editor.export(&mut ui.fonts)
                {
                    match crate::controls::clipboard::copy(&ui.window, &image) {
                        Ok(()) => self.close(),
                        Err(error) => {
                            self.notice(el, format!("Не удалось скопировать снимок. {error:#}"))
                        }
                    }
                }
            }
            #[cfg(any(windows, target_os = "macos"))]
            Action::RecordVideo => {
                if let Some(editor) = &self.editor
                    && !self.pressed
                    && editor.selection_confirmed()
                    && let Some(rect) = editor.rect
                {
                    let target = crate::video::Target::region(&editor.frame, rect)?;
                    self.start_video(target)?;
                }
            }
            Action::Close => self.close(),
            #[cfg(any(windows, target_os = "macos"))]
            Action::StartRecording => self.start_gif()?,
            Action::PanelBackground => {}
            Action::TextField => {
                if let (Some(editor), Some(ui)) = (&mut self.editor, &mut self.ui)
                    && let Some(index) = ui.text_index_at(self.pointer)
                {
                    editor.place_text_caret(index);
                }
            }
            Action::Palette(part) => {
                if let (Some(editor), Some(ui)) = (&mut self.editor, &mut self.ui) {
                    match part {
                        PaletteAction::Preset(index) => editor.choose_preset(index),
                        PaletteAction::Hex => {
                            if let Some(index) = ui.hex_index_at(self.pointer) {
                                editor.focus_hex(index);
                            }
                        }
                        PaletteAction::Hue | PaletteAction::Shade => {
                            if let Some(bounds) = ui.hit_bounds(action) {
                                let x = ((self.pointer.x.floor() - bounds.left())
                                    / (bounds.width() - 1.).max(1.))
                                .clamp(0., 1.);
                                if part == PaletteAction::Hue {
                                    editor.choose_gradient(Some(x), None);
                                } else {
                                    let y = ((self.pointer.y.floor() - bounds.top())
                                        / (bounds.height() - 1.).max(1.))
                                    .clamp(0., 1.);
                                    editor.choose_gradient(None, Some((x, 1. - y)));
                                }
                            }
                        }
                        PaletteAction::Background => {}
                    }
                }
            }
            Action::Save => self.save_area()?,
            Action::Edit(edit) => {
                if let Some(editor) = &mut self.editor {
                    editor.apply(edit);
                }
            }
        }

        self.redraw();

        Ok(())
    }

    fn save_area(&mut self) -> Result<()> {
        let (Some(editor), Some(ui)) = (&self.editor, &mut self.ui) else {
            return Ok(());
        };
        if self.pressed || !editor.selection_confirmed() || editor.rect.is_none() {
            return Ok(());
        }
        let mut dialog = rfd::FileDialog::new()
            .set_parent(ui.window.as_ref())
            .set_title("Сохранить снимок")
            .add_filter("PNG", &["png"])
            .set_file_name(storage::suggested_name()?);
        let directory = self
            .settings
            .folder()
            .filter(|path| path.is_dir())
            .or_else(|| dirs::picture_dir().filter(|path| path.is_dir()));
        if let Some(directory) = directory {
            dialog = dialog.set_directory(directory);
        }

        self.busy = true;
        let selected = dialog.save_file();
        self.busy = false;
        ui.window.focus_window();
        let Some(mut path) = selected else {
            return Ok(());
        };

        let exact_path = path.extension().is_some();
        ensure!(
            path.extension()
                .is_none_or(|ext| ext.eq_ignore_ascii_case("png")),
            "Укажите расширение PNG для файла {}",
            path.display()
        );
        if !exact_path {
            path.set_extension("png");
        }
        // The native dialog confirms replacement for the exact path it returned.
        let replace = exact_path
            && path
                .try_exists()
                .with_context(|| format!("Не удалось проверить {}", path.display()))?;
        let image = editor
            .export(&mut ui.fonts)
            .context("Не удалось подготовить снимок")?;
        self.save(image, Some((path, replace)));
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

        let selected = dialog.pick_folder();
        if let Some(ui) = &self.ui {
            ui.window.focus_window();
        }
        if let Some(path) = selected {
            tempfile::NamedTempFile::new_in(&path).with_context(|| path.display().to_string())?;

            let mut next = self.settings.clone();
            next.directory = Some(path);
            next.write(&self.config)?;
            self.settings = next;
        }

        Ok(())
    }
}
