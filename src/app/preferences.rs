use super::App;
#[cfg(any(windows, target_os = "macos"))]
use crate::{platform::startup, settings::ProfileChange};
use crate::{
    settings::Settings,
    window::{Action, SettingsPage, WindowUi, settings::SettingAction as Set},
};
use anyhow::{Context, ensure};

impl App {
    pub(super) fn prepare_preferences(&mut self, ui: &mut WindowUi) {
        ui.refresh_preferences();
        if let Some(i) = self.binding_errors.iter().position(Option::is_some) {
            self.settings_page = SettingsPage::Shortcuts;
            ui.change_page(self.settings_page);
            ui.focus_control(Action::Key(i));
        } else {
            ui.change_page(self.settings_page);
        }
    }

    pub(super) fn preference_page(&mut self, page: SettingsPage) {
        if let Some(ui) = &mut self.ui
            && ui.change_page(page)
        {
            self.settings_page = page;
            self.cancel_binding();
        }
    }

    pub(super) fn preference_folder(&mut self) {
        let Some(ui) = &mut self.ui else { return };
        ui.focus_control(Action::Folder);
        let mut dialog = rfd::FileDialog::new()
            .set_parent(ui.window.as_ref())
            .set_title("Папка сохранения");
        if let Some(path) = self.settings.folder().filter(|p| p.is_dir()) {
            dialog = dialog.set_directory(path);
        }
        let selected = dialog.pick_folder();
        ui.window.focus_window();
        if let Some(path) = selected {
            let result = tempfile::NamedTempFile::new_in(&path)
                .with_context(|| format!("Нет доступа для записи в {}", path.display()))
                .and_then(|_| {
                    self.settings
                        .update(&self.config, |next| next.directory = Some(path))
                });
            ui.preference_result(Action::Folder, result);
        }
    }

    pub(super) fn copy_selected_path(&mut self) -> bool {
        #[cfg(any(windows, target_os = "macos"))]
        if self.ui.as_ref().is_some_and(WindowUi::path_selected) {
            self.preference(Set::CopyPath);
            self.redraw();
            return true;
        }
        false
    }

    pub(super) fn preference(&mut self, item: Set) {
        let Some(ui) = &mut self.ui else { return };
        let result = match item {
            Set::Manual(i) => return self.manual_binding(i),
            Set::Reset(i) => return self.reset_binding(i),
            Set::Cancel => return self.cancel_binding(),
            Set::ScrollTrack => return ui.jump_to_pointer(),
            Set::Path => return ui.select_path(),
            Set::Open => Settings::destination(self.settings.directory.clone()).and_then(|path| {
                ensure!(path.is_dir(), "Папка {} недоступна", path.display());
                crate::platform::open(&path)
            }),
            #[cfg(any(windows, target_os = "macos"))]
            Set::CopyPath => {
                let Some(path) = self.settings.folder() else {
                    return;
                };
                let text = path.display().to_string();
                crate::controls::clipboard::copy_text(&ui.window, &text)
                    .inspect(|_| self.results.cancel_copy())
            }
            #[cfg(any(windows, target_os = "macos"))]
            Set::Login(enabled) => {
                let result = startup::set_login(enabled);
                ui.refresh_preferences();
                result
            }
            #[cfg(any(windows, target_os = "macos"))]
            Set::ManageLogin => startup::open_login_settings(),
            #[cfg(windows)]
            Set::CreateDesktopShortcut => {
                return ui.desktop_shortcut_result(startup::create_desktop_shortcut());
            }
            #[cfg(any(windows, target_os = "macos"))]
            Set::Profile(change) => {
                let result =
                    self.active_recording
                        .save_preference(&mut self.settings, &self.config, change);
                if result.is_ok() {
                    self.menu_state.profile_error.clear();
                }
                result
            }
            #[cfg(target_os = "linux")]
            Set::Profile(change) => self
                .settings
                .update(&self.config, |profile| change.apply(profile)),
        };
        ui.preference_result(Action::Setting(item), result);
    }

    #[cfg(any(windows, target_os = "macos"))]
    pub(super) fn toggle_recording_preference(
        &mut self,
        el: &winit::event_loop::ActiveEventLoop,
        change: ProfileChange,
        from_menu: bool,
    ) {
        let result =
            self.active_recording
                .save_preference(&mut self.settings, &self.config, change);
        match result {
            Err(error) if from_menu => {
                self.menu_state.profile_error = format!("{error:#}");
            }
            Err(error) if self.active_recording.is_idle() => self.notice(el, format!("{error:#}")),
            // Opening the settings window here could put it into the file.
            Err(error) => self.notice = format!("{error:#}"),
            Ok(()) => {
                self.menu_state.profile_error.clear();
                self.notice.clear();
                self.redraw();
            }
        }
    }
}
