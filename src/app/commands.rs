use super::{App, Event};
use crate::{
    capture,
    editor::{CaptureMode, Editor},
    model::{Capture, Command},
    settings::{Settings, ShotAction},
    storage,
    window::{
        Action, PaletteAction, WindowUi,
        interaction_trace::{Trace, ticks},
    },
};
use anyhow::{Context, Result, ensure};
use std::{path::PathBuf, time::Instant};
use winit::event_loop::ActiveEventLoop;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Plan {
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

fn selected_png(selected: Option<PathBuf>) -> Result<Option<(PathBuf, bool)>> {
    let Some(mut path) = selected else {
        return Ok(None);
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
    Ok(Some((path, replace)))
}

impl App {
    pub(super) fn command(&mut self, el: &ActiveEventLoop, cmd: Command, from_menu: bool) {
        self.dispatch(el, cmd, from_menu, None);
    }

    pub(super) fn dispatch(
        &mut self,
        el: &ActiveEventLoop,
        cmd: Command,
        from_menu: bool,
        source: Option<Result<capture::Monitor>>,
    ) {
        #[cfg(any(windows, target_os = "macos"))]
        if cmd == Command::ShowResult {
            self.results.focus();
            return;
        }
        #[cfg(any(windows, target_os = "macos"))]
        if self.handle_video_command(el, cmd, from_menu) {
            return;
        }
        #[cfg(any(windows, target_os = "macos"))]
        if self.handle_recording_command(el, cmd, from_menu) {
            return;
        }

        if cmd == Command::Quit {
            el.exit();
            return;
        }

        #[cfg(any(windows, target_os = "macos"))]
        if cmd == Command::Settings && !self.active_recording.is_idle() {
            if let Err(error) = self.open_recording_preferences(el) {
                self.notice = format!("{error:#}");
            }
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

        #[cfg(any(windows, target_os = "macos"))]
        let dismissed = self.results.dismiss();
        #[cfg(target_os = "linux")]
        let dismissed = false;
        #[cfg(windows)]
        if cmd == Command::PickColor {
            self.select_color(el, from_menu || dismissed);
            return;
        }

        #[cfg(any(windows, target_os = "macos"))]
        if cmd == Command::Video {
            let target = match source {
                Some(display) => display.and_then(crate::video::Target::menu_display),
                None => crate::video::Target::at_cursor(),
            };
            self.video_menu(el, target);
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

        self.timing = started;
        self.trace_capture_started = Trace::capture_time();
        let plan = Plan::new(cmd, &self.settings);
        let capture = capture::prepare(el, cmd, source);
        let dismiss = self.ui.is_some() || from_menu || dismissed;

        self.close();
        self.busy = true;

        let proxy = self.proxy.clone();
        std::thread::spawn(move || {
            if dismiss {
                std::thread::sleep(std::time::Duration::from_millis(70));
            }

            let _ = proxy.send_event(Event::Captured(plan, capture()));
        });
    }

    fn save(&mut self, image: tiny_skia::Pixmap, selected: Option<(PathBuf, bool)>) {
        self.write_png(
            Capture {
                pixels: image,
                display: None,
                selected: true,
            },
            selected,
            false,
        );
    }

    fn write_png(&mut self, frame: Capture, selected: Option<(PathBuf, bool)>, recover: bool) {
        self.busy = true;

        let proxy = self.proxy.clone();
        let directory = self.settings.directory.clone();

        std::thread::spawn(move || {
            let image = &frame.pixels;
            let size = (image.width(), image.height());
            let result = match selected {
                Some((path, replace)) => storage::save_selected(&path, replace, image),
                None => Settings::destination(directory).and_then(|dir| storage::save(&dir, image)),
            };
            let _ = proxy.send_event(Event::Saved(result, size, recover.then_some(frame)));
        });
    }

    pub(super) fn captured(
        &mut self,
        el: &ActiveEventLoop,
        plan: Plan,
        result: Result<Option<Capture>>,
    ) {
        self.busy = false;
        let trace_started = self.trace_capture_started.take();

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
        self.editor = Some(editor);
        self.ui = Some(ui);
        self.redraw();
        Ok(())
    }

    pub(super) fn action(&mut self, el: &ActiveEventLoop, action: Action) -> Result<()> {
        #[cfg(target_os = "linux")]
        let _ = el;
        if self.busy {
            return Ok(());
        }

        #[cfg(any(windows, target_os = "macos"))]
        if !self.active_recording.is_idle()
            && matches!(
                action,
                Action::Folder
                    | Action::Setting(
                        crate::window::settings::SettingAction::Open
                            | crate::window::settings::SettingAction::ManageLogin
                    )
            )
        {
            self.notice(
                el,
                "Внешние окна могут попасть в кадр. Откройте их после записи.".into(),
            );
            return Ok(());
        }
        match action {
            #[cfg(any(windows, target_os = "macos"))]
            Action::Command(cmd) => self.command(el, cmd, false),
            Action::Folder => self.preference_folder(),
            Action::Tab(page) => self.preference_page(page),
            Action::Setting(item) => self.preference(item),
            Action::Key(index) => self.start_binding(index),
            #[cfg(any(windows, target_os = "macos"))]
            Action::Copy => {
                if let (Some(editor), Some(ui)) = (&self.editor, &mut self.ui)
                    && !self.pressed
                    && editor.can_export()
                    && let Some(image) = editor.export(&mut ui.fonts)
                {
                    match crate::controls::clipboard::copy(&ui.window, &image) {
                        Ok(()) => self.copied(),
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
                    && editor.can_start(CaptureMode::Video)
                    && let Some(rect) = editor.rect
                {
                    let target = crate::video::Target::region(&editor.frame, rect)?;
                    self.start_video(target)?;
                }
            }
            Action::Close => self.close(),
            #[cfg(any(windows, target_os = "macos"))]
            Action::StartRecording => {
                if !self.pressed
                    && self
                        .editor
                        .as_ref()
                        .is_some_and(|e| e.can_start(CaptureMode::Gif))
                {
                    self.start_gif()?;
                }
            }
            Action::PanelBackground => {}
            Action::TextField => {
                if let (Some(editor), Some(ui)) = (&mut self.editor, &mut self.ui)
                    && let Some(index) = ui.text_index_at(self.pointer)
                {
                    editor.place_text_caret(index);
                }
            }
            Action::Palette(part) => self.palette_action(part),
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
        if self.pressed || !editor.can_export() {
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
        let Some((path, replace)) = selected_png(selected)? else {
            return Ok(());
        };
        let image = editor
            .export(&mut ui.fonts)
            .context("Не удалось подготовить снимок")?;
        self.save(image, Some((path, replace)));
        Ok(())
    }

    fn palette_action(&mut self, part: PaletteAction) {
        if let (Some(editor), Some(ui)) = (&mut self.editor, &mut self.ui) {
            match part {
                PaletteAction::Preset(index) => editor.choose_preset(index),
                PaletteAction::Hex => {
                    if let Some(index) = ui.hex_index_at(self.pointer) {
                        editor.focus_hex(index);
                    }
                }
                PaletteAction::Hue | PaletteAction::Shade => {
                    if let Some(bounds) = ui.hit_bounds(Action::Palette(part)) {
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
}
#[cfg(all(test, any(windows, target_os = "macos")))]
mod tests {
    use super::*;
    use crate::model::Point;
    use tiny_skia::Pixmap;

    #[test]
    fn cancellation_and_failed_automatic_save_preserve_exact_pixels_for_retry() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(selected_png(None).unwrap(), None);
        let frame = capture();
        let unavailable = dir.path().join("скрытая").join("нет");
        assert!(storage::save(&unavailable, &frame.pixels).is_err());
        let plan = Plan {
            mode: CaptureMode::Snapshot,
            full: true,
            automatic: None,
        };
        let editor = plan.editor(frame);
        let image = editor.export(&mut crate::fonts::Fonts::default()).unwrap();
        assert_eq!(image.data(), editor.frame.pixels.data());
        assert!(editor.after_selection.is_none());
        let named = dir.path().join("Файл");
        let (png, replace) = selected_png(Some(named.clone())).unwrap().unwrap();
        assert!(!replace);
        storage::save_selected(&png, replace, &image).unwrap();
        assert_eq!(
            selected_png(Some(named)).unwrap().unwrap(),
            (png.clone(), false)
        );
        assert_eq!(
            selected_png(Some(png.clone())).unwrap().unwrap(),
            (png, true)
        );
        assert!(selected_png(Some(dir.path().join("Файл.jpg"))).is_err());
        let a = storage::save(dir.path(), &image).unwrap();
        let b = storage::save(dir.path(), &image).unwrap();
        assert_ne!(a, b);
        assert!(a.is_file() && b.is_file());
    }

    #[test]
    fn drag_motion_before_mouse_up_never_swallows_or_repeats_an_automatic_action() {
        use super::super::input::release_canvas;
        for action in [ShotAction::Save, ShotAction::Copy] {
            let profile = Settings {
                area_action: action,
                ..Default::default()
            };
            let mut editor = Plan::new(Command::Area, &profile).editor(capture());
            let start = Point::new(1., 1.);
            editor.press(start, 4.);
            assert_eq!(release_canvas(&mut editor, start), None);
            editor.press(start, 4.);
            editor.motion(Point::new(303., 205.));
            assert!(editor.rect.is_some() && !editor.selection_confirmed());
            assert_eq!(
                release_canvas(&mut editor, Point::new(501., 201.)),
                Some(action)
            );
            assert_eq!(editor.rect.unwrap().width(), 500);
            editor.press(Point::new(50., 50.), 4.);
            editor.motion(Point::new(51., 51.));
            assert_eq!(release_canvas(&mut editor, Point::new(51., 51.)), None);
        }
    }

    fn capture() -> Capture {
        Capture {
            pixels: Pixmap::new(700, 500).unwrap(),
            display: None,
            selected: false,
        }
    }

    #[test]
    fn one_shot_action_is_frozen_at_launch_and_never_follows_a_mode_change() {
        for action in [ShotAction::Edit, ShotAction::Save, ShotAction::Copy] {
            let mut profile = Settings {
                area_action: action,
                full_action: action,
                ..Default::default()
            };
            let area = Plan::new(Command::Area, &profile);
            let full = Plan::new(Command::Full, &profile);
            profile.area_action = ShotAction::Edit;
            profile.full_action = ShotAction::Copy;
            let expected = (action != ShotAction::Edit).then_some(action);
            let desktop = full.editor(capture());
            assert!(desktop.can_export());
            assert_eq!(desktop.rect.unwrap().width(), desktop.frame.pixels.width());
            assert_eq!(
                desktop.rect.unwrap().height(),
                desktop.frame.pixels.height()
            );
            assert_eq!(desktop.after_selection, expected);
            assert!(!desktop.frame.selected);
            let mut region = area.editor(capture());
            region.press(Point::new(2., 2.), 5.);
            region.release(Point::new(2., 2.));
            assert!(!region.can_export());
            assert_eq!(region.after_selection, expected);
            region.press(Point::new(2., 2.), 5.);
            region.motion(Point::new(602., 402.));
            assert!(!region.can_export());
            region.release(Point::new(602., 402.));
            assert!(region.can_export());
            assert_eq!(region.after_selection, expected);
            region.set_mode(CaptureMode::Video);
            region.set_mode(CaptureMode::Snapshot);
            assert!(region.after_selection.is_none());
            assert_eq!(region.rect.unwrap().width(), 600);
            profile.area_action = action;
            for (cmd, mode) in [
                (Command::AreaEdit, CaptureMode::Snapshot),
                (Command::Gif, CaptureMode::Gif),
                (Command::VideoArea, CaptureMode::Video),
            ] {
                let plan = Plan::new(cmd, &profile);
                assert_eq!(plan.mode, mode);
                assert_eq!(plan.automatic, None);
            }
        }
    }
}
