use super::LoginState;
use anyhow::{Context, Result, ensure};
use std::{
    ffi::OsString,
    fs,
    os::windows::ffi::OsStringExt,
    path::{Path, PathBuf},
    ptr::null_mut,
};
use windows::{
    Win32::{
        System::Com::{
            CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
            CoTaskMemFree, CoUninitialize, IPersistFile, STGM_READ,
        },
        UI::Shell::{
            FOLDERID_Startup, IShellLinkW, KF_FLAG_DEFAULT, SHGetKnownFolderPath, SLGP_RAWPATH,
            ShellLink,
        },
    },
    core::{HSTRING, Interface, w},
};
use windows_sys::Win32::{
    Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS},
    System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_BINARY, RegGetValueW},
};

const ENTRY: &str = "Liveshot.lnk";
const MARKER: &str = "Liveshot · io.github.Vlad1slav1vanov.Liveshot";
const BACKGROUND: &str = "--background";

struct Apartment;
impl Drop for Apartment {
    fn drop(&mut self) {
        unsafe { CoUninitialize() }
    }
}

fn with_entry<T>(run: impl FnOnce(&Path, &Path) -> Result<T>) -> Result<T> {
    unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()? };
    let _apartment = Apartment;
    let folder = unsafe { SHGetKnownFolderPath(&FOLDERID_Startup, KF_FLAG_DEFAULT, None)? };
    let mut path = PathBuf::from(unsafe { OsString::from_wide(folder.as_wide()) });
    unsafe { CoTaskMemFree(Some(folder.0.cast())) };
    path.push(ENTRY);
    let executable = std::env::current_exe()?;
    run(&path, &executable)
}

fn decode(buffer: &[u16]) -> OsString {
    OsString::from_wide(buffer.split(|n| *n == 0).next().unwrap_or_default())
}

fn link() -> Result<IShellLinkW> {
    Ok(unsafe { CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)? })
}

// Only modify shortcuts that carry our marker AND our exact launch mode.
// Read the raw path without asking the shell to resolve or repair anything.
fn inspect(path: &Path) -> Result<Option<PathBuf>> {
    if !path.try_exists()? {
        return Ok(None);
    }
    ensure!(
        fs::symlink_metadata(path)?.is_file(),
        "Путь автозапуска занят другим объектом"
    );
    let shortcut = link()?;
    let file: IPersistFile = shortcut.cast()?;
    let mut description = [0; 256];
    let mut args = [0; 256];
    let mut target = vec![0; 32768];
    unsafe {
        file.Load(&HSTRING::from(path.as_os_str()), STGM_READ)?;
        shortcut.GetDescription(&mut description)?;
        shortcut.GetArguments(&mut args)?;
        shortcut.GetPath(&mut target, null_mut(), SLGP_RAWPATH.0 as u32)?;
    }
    ensure!(
        decode(&description) == MARKER && decode(&args) == BACKGROUND,
        "В автозагрузке уже есть другой ярлык Liveshot. Проверьте его в Windows"
    );
    Ok(Some(PathBuf::from(decode(&target))))
}

fn change(path: &Path, executable: &Path, enabled: bool) -> Result<()> {
    let current = inspect(path)?;
    if !enabled {
        if current.is_some() {
            fs::remove_file(path)?;
        }
        return Ok(());
    }
    ensure!(
        executable.is_absolute() && executable.is_file(),
        "Программа недоступна по указанному пути"
    );
    let shortcut = link()?;
    let file: IPersistFile = shortcut.cast()?;
    let staging = tempfile::Builder::new()
        .prefix("liveshot-")
        .suffix(".lnk")
        .tempfile_in(path.parent().context("Нет папки автозагрузки")?)?
        .into_temp_path();
    unsafe {
        shortcut.SetPath(&HSTRING::from(executable.as_os_str()))?;
        shortcut.SetArguments(&HSTRING::from(BACKGROUND))?;
        shortcut.SetDescription(&HSTRING::from(MARKER))?;
        file.Save(&HSTRING::from(staging.as_os_str()), false)?;
    }
    ensure!(
        inspect(&staging)?.as_deref() == Some(executable),
        "Windows сохранила другой путь к Liveshot"
    );
    if current.is_none() {
        staging.persist_noclobber(path)?;
    } else {
        ensure!(inspect(path)? == current, "Ярлык автозапуска изменился");
        staging.persist(path)?;
    }
    Ok(())
}

fn remove_matching_entry(path: &Path, executable: &Path) -> Result<()> {
    // An unrecognized or unreadable shortcut may belong to another application.
    let Ok(Some(target)) = inspect(path) else {
        return Ok(());
    };
    if target != executable {
        let installed = fs::canonicalize(executable)?;
        if !fs::canonicalize(target).is_ok_and(|target| target == installed) {
            return Ok(());
        }
    }
    match fs::remove_file(path) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        result => result.context("Не удалось удалить ярлык автозапуска установленного Liveshot"),
    }
}

pub(crate) fn remove_installed_autostart() -> Result<()> {
    with_entry(remove_matching_entry)
}

// The shell owns approval. Query only, never write this value or guess what
// an unfamiliar version means. Let the user resolve it in Startup Apps.
fn approval() -> LoginState {
    let mut value = [0u8; 32];
    let mut size = value.len() as u32;
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            w!(r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\StartupFolder")
                .0,
            w!("Liveshot.lnk").0,
            RRF_RT_REG_BINARY,
            null_mut(),
            value.as_mut_ptr().cast(),
            &mut size,
        )
    };
    match (status, size, value[0]) {
        (ERROR_FILE_NOT_FOUND, _, _) | (ERROR_SUCCESS, 12, 2 | 6) => LoginState::On,
        (ERROR_SUCCESS, 12, 3 | 7) => LoginState::Approval,
        _ => LoginState::Unavailable(
            "Не удалось проверить разрешение. Откройте настройки автозагрузки Windows.".into(),
        ),
    }
}

pub(crate) fn login_state() -> LoginState {
    with_entry(|path, executable| {
        Ok(match inspect(path)? {
            None => LoginState::Off,
            Some(target) if target != executable || !target.is_file() => LoginState::Moved,
            Some(_) => approval(),
        })
    })
    .unwrap_or_else(|e| LoginState::Unavailable(format!("Проверьте автозапуск в Windows. {e}")))
}

pub(crate) fn set_login(enabled: bool) -> Result<()> {
    with_entry(|path, exe| change(path, exe, enabled)).context("Не удалось изменить автозапуск")
}

pub(crate) fn open_login_settings() -> Result<()> {
    use windows::Win32::UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL};
    let status = unsafe {
        ShellExecuteW(
            None,
            w!("open"),
            w!("ms-settings:startupapps"),
            None,
            None,
            SW_SHOWNORMAL,
        )
    };
    ensure!(
        status.0 as usize > 32,
        "Откройте раздел «Приложения → Автозагрузка» в параметрах Windows"
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn shortcut_is_owned_and_paths_survive_moves() {
        unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok().unwrap() };
        let _apartment = Apartment;
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join(ENTRY);
        let original = temp.path().join("Мои снимки.exe");
        let moved = temp.path().join("Новая папка.exe");
        fs::write(&original, b"").unwrap();
        assert_eq!(inspect(&path).unwrap(), None);
        change(&path, &original, true).unwrap();
        assert_eq!(inspect(&path).unwrap(), Some(original.clone()));
        fs::rename(&original, &moved).unwrap();
        change(&path, &moved, true).unwrap();
        assert_eq!(inspect(&path).unwrap(), Some(moved.clone()));
        change(&path, &moved, false).unwrap();
        assert!(!path.exists());
        fs::write(&path, b"foreign").unwrap();
        assert!(change(&path, &moved, true).is_err());
        assert!(change(&path, &moved, false).is_err());
        assert_eq!(fs::read(path).unwrap(), b"foreign");
    }

    #[test]
    fn uninstall_removes_startup_only_for_its_own_executable() {
        unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok().unwrap() };
        let _apartment = Apartment;
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join(ENTRY);
        let installed = temp.path().join("Installed.exe");
        let portable = temp.path().join("Portable.exe");
        fs::write(&installed, b"").unwrap();
        fs::write(&portable, b"").unwrap();

        change(&path, &portable, true).unwrap();
        remove_matching_entry(&path, &installed).unwrap();
        assert_eq!(inspect(&path).unwrap().as_deref(), Some(portable.as_path()));

        change(&path, &installed, true).unwrap();
        remove_matching_entry(&path, &installed).unwrap();
        assert!(!path.exists());
        remove_matching_entry(&path, &installed).unwrap();

        fs::write(&path, b"foreign").unwrap();
        remove_matching_entry(&path, &installed).unwrap();
        assert_eq!(fs::read(path).unwrap(), b"foreign");
    }
}
