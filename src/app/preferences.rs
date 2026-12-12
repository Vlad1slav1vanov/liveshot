use super::App;
use crate::{
    settings::Settings,
    window::{Action, SettingsPage, WindowUi, settings::SettingAction as Set},
};
use anyhow::{Context, Result, ensure};
use std::path::Path;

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
        match item {
            Set::Manual(i) => return self.manual_binding(i),
            Set::Reset(i) => return self.reset_binding(i),
            Set::Cancel => return self.cancel_binding(),
            _ => {}
        }
        let Some(ui) = &mut self.ui else { return };
        let result = match item {
            Set::ScrollTrack => return ui.jump_to_pointer(),
            Set::Path => return ui.select_path(),
            Set::Open => Settings::destination(self.settings.directory.clone())
                .and_then(|path| open_folder(&path)),
            #[cfg(any(windows, target_os = "macos"))]
            Set::CopyPath => {
                let Some(path) = self.settings.folder() else {
                    return;
                };
                let text = path.display().to_string();
                #[cfg(windows)]
                let result = crate::controls::clipboard::copy_text(&ui.window, &text);
                #[cfg(target_os = "macos")]
                let result = crate::instance::copy_path(&text);
                result
            }
            #[cfg(any(windows, target_os = "macos"))]
            Set::Login(enabled) => {
                let result = crate::instance::set_login(enabled);
                ui.refresh_preferences();
                result
            }
            #[cfg(any(windows, target_os = "macos"))]
            Set::ManageLogin => crate::instance::open_login_settings(),
            #[cfg(any(windows, target_os = "macos"))]
            Set::Audio(input) => self.settings.toggle_audio(input, &self.config),
            Set::Manual(_) | Set::Reset(_) | Set::Cancel => unreachable!(),
            _ => self
                .settings
                .update(&self.config, |profile| item.apply(profile)),
        };
        ui.preference_result(Action::Setting(item), result);
    }
}

fn open_folder(path: &Path) -> Result<()> {
    ensure!(path.is_dir(), "Папка {} недоступна", path.display());
    #[cfg(windows)]
    {
        use windows::{
            Win32::UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL},
            core::{HSTRING, w},
        };
        let status = unsafe {
            ShellExecuteW(
                None,
                w!("open"),
                &HSTRING::from(path.as_os_str()),
                None,
                None,
                SW_SHOWNORMAL,
            )
        };
        ensure!(
            status.0 as usize > 32,
            "Не удалось открыть папку {}",
            path.display()
        );
    }
    #[cfg(not(windows))]
    {
        let program = if cfg!(target_os = "macos") {
            "/usr/bin/open"
        } else {
            "xdg-open"
        };
        let folder = path.canonicalize()?;
        let mut child = std::process::Command::new(program)
            .arg(folder)
            .spawn()
            .context("Не удалось открыть папку")?;
        std::thread::spawn(move || {
            let _ = child.wait();
        });
    }
    Ok(())
}
