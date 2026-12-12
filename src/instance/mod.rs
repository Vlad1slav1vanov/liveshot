#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(windows)]
mod startup;
#[cfg(windows)]
mod windows;

#[cfg(target_os = "linux")]
pub(crate) use linux::Instance;
#[cfg(target_os = "macos")]
pub(crate) use macos::{
    Instance, copy_path, login_launch, login_state, open_login_settings, reduced_motion, set_login,
};
#[cfg(windows)]
pub(crate) use startup::{login_state, open_login_settings, reduced_motion, set_login};
#[cfg(windows)]
pub(crate) use windows::Instance;

#[cfg(target_os = "linux")]
pub(crate) fn reduced_motion() -> bool {
    false
}

#[cfg(any(windows, target_os = "macos"))]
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
