use super::LoginState;
use anyhow::{Context, Result, bail, ensure};
use std::{
    ffi::{CStr, CString, c_char},
    fs::{File, TryLockError},
    path::Path,
};

// The lock is released by the OS even if a recording or login process crashes.
// Keep the inode in place so two callers can never acquire different locks.
pub(crate) struct Instance {
    _lock: File,
}

impl Instance {
    pub(crate) fn acquire() -> Result<Option<Self>> {
        let directory = dirs::cache_dir()
            .context("Нет папки кэша пользователя")?
            .join("io.github.Vlad1slav1vanov.Liveshot");
        std::fs::create_dir_all(&directory)?;
        Self::at(&directory)
    }

    fn at(directory: &Path) -> Result<Option<Self>> {
        let file = File::options()
            .create(true)
            .truncate(false)
            .write(true)
            .read(true)
            .open(directory.join("instance.lock"))?;
        match file.try_lock() {
            Ok(()) => Ok(Some(Self { _lock: file })),
            Err(TryLockError::WouldBlock) => Ok(None),
            Err(TryLockError::Error(error)) => Err(error.into()),
        }
    }
}

unsafe extern "C" {
    fn ls_login_launch() -> bool;
    fn ls_login_status() -> i32;
    fn ls_login_set(enabled: bool) -> *mut c_char;
    fn ls_login_free(message: *mut c_char);
    fn ls_login_settings();
    fn ls_reduce_motion() -> bool;
    fn ls_copy_path(path: *const c_char) -> bool;
}

pub(crate) fn login_launch() -> bool {
    unsafe { ls_login_launch() }
}
pub(crate) fn reduced_motion() -> bool {
    unsafe { ls_reduce_motion() }
}

pub(crate) fn copy_path(path: &str) -> Result<()> {
    let path = CString::new(path)?;
    ensure!(
        unsafe { ls_copy_path(path.as_ptr()) },
        "Не удалось скопировать путь"
    );
    Ok(())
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

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_first_launch_owns_the_session_until_exit() {
        let temp = tempfile::tempdir().unwrap();
        let first = Instance::at(temp.path()).unwrap().unwrap();
        assert!(Instance::at(temp.path()).unwrap().is_none());
        drop(first);
        assert!(Instance::at(temp.path()).unwrap().is_some());
    }

    #[test]
    fn simultaneous_manual_and_login_launches_have_one_owner() {
        let temp = tempfile::tempdir().unwrap();
        let start = std::sync::Barrier::new(2);
        std::thread::scope(|scope| {
            let launch = || {
                start.wait();
                Instance::at(temp.path()).unwrap()
            };
            let login = scope.spawn(launch);
            let manual = launch();
            let login = login.join().unwrap();
            assert_ne!(manual.is_some(), login.is_some());
        });
        assert!(Instance::at(temp.path()).unwrap().is_some());
    }
}
