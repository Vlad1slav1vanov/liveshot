use super::LoginState;
use anyhow::{Result, bail};
use std::ffi::{CStr, c_char};
unsafe extern "C" {
    fn ls_login_launch() -> bool;
    fn ls_login_status() -> i32;
    fn ls_login_set(enabled: bool) -> *mut c_char;
    fn ls_login_free(message: *mut c_char);
    fn ls_login_settings();
}
pub(crate) fn login_launch() -> bool {
    unsafe { ls_login_launch() }
}
pub(crate) fn open_login_settings() -> Result<()> {
    unsafe { ls_login_settings() };
    Ok(())
}

pub(crate) fn login_state() -> LoginState {
    match unsafe { ls_login_status() } {
        0 => LoginState::Off,
        1 => LoginState::On,
        2 => LoginState::Approval,
        _ => LoginState::Unavailable(
            "Чтобы настроить автозапуск, откройте распакованное приложение Liveshot.app.".into(),
        ),
    }
}

pub(crate) fn set_login(enabled: bool) -> Result<()> {
    // The bridge returns either null or a newly allocated UTF-8 diagnostic.
    let message = unsafe { ls_login_set(enabled) };
    if !message.is_null() {
        let reason = unsafe { CStr::from_ptr(message) }
            .to_string_lossy()
            .into_owned();
        unsafe { ls_login_free(message) };
        bail!("Не удалось изменить автозапуск. {reason}");
    }
    Ok(())
}
