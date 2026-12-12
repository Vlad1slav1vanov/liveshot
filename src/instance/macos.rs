use anyhow::{Context, Result};
use std::{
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
