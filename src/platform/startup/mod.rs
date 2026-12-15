#[cfg(target_os = "macos")]
mod macos;
#[cfg(windows)]
mod windows;
#[cfg(target_os = "macos")]
pub(crate) use macos::{login_launch, login_state, open_login_settings, set_login};
#[cfg(windows)]
pub(crate) use windows::{
    installer_shortcut_command, login_state, open_login_settings, remove_installed_autostart,
    set_login,
};
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) enum LoginState {
    #[default]
    Off,
    On,
    Approval,
    #[cfg(windows)]
    Moved,
    Unavailable(String),
}

#[cfg(any(windows, target_os = "macos"))]
impl LoginState {
    pub(crate) fn hint(&self) -> &str {
        match self {
            Self::Off | Self::On => "Запускать Liveshot в фоне при входе в систему",
            Self::Approval => {
                "Автозапуск выключен в системе. Разрешите его в настройках ОС или удалите регистрацию."
            }
            #[cfg(windows)]
            Self::Moved => "Путь к программе изменился. Обновите ссылку или отключите автозапуск.",
            Self::Unavailable(reason) => reason,
        }
    }
}
