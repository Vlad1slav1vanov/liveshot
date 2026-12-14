use super::App;
#[cfg(any(windows, target_os = "macos"))]
use crate::editor::CaptureMode;
use crate::{
    capture,
    model::Command,
    window::{Action, PaletteAction},
};
use anyhow::Result;
use winit::event_loop::ActiveEventLoop;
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
        if !self.command_available(el, cmd, from_menu) {
            return;
        }
        #[cfg(any(windows, target_os = "macos"))]
        if cmd == Command::ShowResult {
            self.results.focus();
            return;
        }
        #[cfg(any(windows, target_os = "macos"))]
        {
            use crate::settings::ProfileChange;
            let change = match cmd {
                Command::ToggleAudio(input) => Some(ProfileChange::Audio(input)),
                Command::ToggleCursor => Some(ProfileChange::Cursor),
                Command::ToggleHighlight => Some(ProfileChange::HighlightCursor),
                Command::ToggleClicks => Some(ProfileChange::ShowClicks),
                Command::RetryClicks => return self.active_recording.retry_clicks(),
                _ => None,
            };
            if let Some(change) = change {
                self.toggle_recording_preference(el, change, from_menu);
                return;
            }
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
                Some(display) => display.and_then(crate::recording::mp4::Target::menu_display),
                None => crate::recording::mp4::Target::at_cursor(),
            };
            self.video_menu(el, target);
            return;
        }

        self.begin_capture(el, cmd, source, from_menu || dismissed);
    }
    pub(super) fn action(&mut self, el: &ActiveEventLoop, action: Action) -> Result<()> {
        #[cfg(target_os = "linux")]
        let _ = el;
        if self.busy() {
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
                    let target = crate::recording::mp4::Target::region(&editor.frame, rect)?;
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
