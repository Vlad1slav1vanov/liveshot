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
            FOLDERID_Desktop, FOLDERID_Startup, IShellLinkW, KF_FLAG_DEFAULT, SHGetKnownFolderPath,
            SLGP_RAWPATH, ShellLink,
        },
    },
    core::{GUID, HSTRING, Interface, w},
};
use windows_sys::Win32::{
    Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS},
    System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_BINARY, RegGetValueW},
};

const ENTRY: &str = "Liveshot.lnk";
const MARKER: &str = "Liveshot · io.github.Vlad1slav1vanov.Liveshot";
const BACKGROUND: &str = "--background";
const DESKTOP_MARKER: &str = "Liveshot · io.github.Vlad1slav1vanov.Liveshot.portable";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum DesktopShortcut {
    Created,
    AlreadyExists,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Shortcut {
    Startup,
    Desktop,
}

impl Shortcut {
    fn properties(self) -> (&'static GUID, &'static str, &'static str) {
        match self {
            Self::Startup => (&FOLDERID_Startup, MARKER, BACKGROUND),
            Self::Desktop => (&FOLDERID_Desktop, DESKTOP_MARKER, ""),
        }
    }
}

struct Apartment;
impl Apartment {
    fn new() -> Result<Self> {
        unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()? };
        Ok(Self)
    }
}

impl Drop for Apartment {
    fn drop(&mut self) {
        unsafe { CoUninitialize() }
    }
}

fn with_shortcut<T>(shortcut: Shortcut, run: impl FnOnce(&Path) -> Result<T>) -> Result<T> {
    let _apartment = Apartment::new()?;
    let (folder_id, _, _) = shortcut.properties();
    let folder = unsafe { SHGetKnownFolderPath(folder_id, KF_FLAG_DEFAULT, None)? };
    let mut path = PathBuf::from(unsafe { OsString::from_wide(folder.as_wide()) });
    unsafe { CoTaskMemFree(Some(folder.0.cast())) };
    path.push(ENTRY);
    run(&path)
}

fn decode(buffer: &[u16]) -> OsString {
    OsString::from_wide(buffer.split(|n| *n == 0).next().unwrap_or_default())
}

fn link() -> Result<IShellLinkW> {
    Ok(unsafe { CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)? })
}

// Only modify shortcuts that carry our marker AND our exact launch mode.
// Read the raw path without asking the shell to resolve or repair anything.
fn inspect_shortcut(path: &Path, kind: Shortcut) -> Result<Option<PathBuf>> {
    let metadata = match fs::symlink_metadata(path) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        result => result?,
    };
    ensure!(metadata.is_file(), "Путь ярлыка занят другим объектом");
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
    let (_, marker, arguments) = kind.properties();
    ensure!(
        decode(&description) == marker && decode(&args) == arguments,
        "По этому пути уже есть другой ярлык. Проверьте его в Windows"
    );
    Ok(Some(PathBuf::from(decode(&target))))
}

fn inspect(path: &Path) -> Result<Option<PathBuf>> {
    inspect_shortcut(path, Shortcut::Startup)
}

pub(crate) fn create_desktop_shortcut() -> Result<DesktopShortcut> {
    let executable = std::env::current_exe()?;
    with_shortcut(Shortcut::Desktop, |path| {
        create_desktop_link(path, &executable)
    })
    .context("Не удалось создать ярлык на рабочем столе")
}

fn create_desktop_link(path: &Path, executable: &Path) -> Result<DesktopShortcut> {
    if let Some(target) = inspect_shortcut(path, Shortcut::Desktop)
        .context("Проверьте файл Liveshot.lnk на рабочем столе")?
    {
        ensure!(
            same_executable(&target, executable),
            "Ярлык ведёт к другой копии. Проверьте его в Windows"
        );
        return Ok(DesktopShortcut::AlreadyExists);
    }
    write_shortcut(path, executable, Shortcut::Desktop, None)?;
    Ok(DesktopShortcut::Created)
}

fn change(path: &Path, executable: &Path, enabled: bool) -> Result<()> {
    let current = inspect(path)?;
    if !enabled {
        if current.is_some() {
            fs::remove_file(path)?;
        }
        return Ok(());
    }
    write_shortcut(path, executable, Shortcut::Startup, current)
}

fn write_shortcut(
    path: &Path,
    executable: &Path,
    kind: Shortcut,
    current: Option<PathBuf>,
) -> Result<()> {
    ensure!(
        executable.is_absolute() && executable.is_file(),
        "Программа недоступна по указанному пути"
    );
    let shortcut = link()?;
    let file: IPersistFile = shortcut.cast()?;
    let staging = tempfile::Builder::new()
        .prefix("liveshot-")
        .suffix(".lnk")
        .tempfile_in(path.parent().context("Папка ярлыка недоступна")?)?
        .into_temp_path();
    let (_, marker, arguments) = kind.properties();
    unsafe {
        shortcut.SetPath(&HSTRING::from(executable.as_os_str()))?;
        shortcut.SetArguments(&HSTRING::from(arguments))?;
        shortcut.SetDescription(&HSTRING::from(marker))?;
        file.Save(&HSTRING::from(staging.as_os_str()), false)?;
    }
    ensure!(
        inspect_shortcut(&staging, kind)?
            .is_some_and(|target| same_executable(&target, executable)),
        "Windows сохранила другой путь к Liveshot"
    );
    if current.is_none() {
        staging.persist_noclobber(path).map_err(|e| e.error)?;
    } else {
        ensure!(inspect_shortcut(path, kind)? == current, "Ярлык изменился");
        staging.persist(path)?;
    }
    Ok(())
}

fn same_executable(target: &Path, executable: &Path) -> bool {
    target == executable
        || fs::canonicalize(executable)
            .is_ok_and(|exe| fs::canonicalize(target).is_ok_and(|target| target == exe))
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
    approval_state(status, size, value[0])
}

fn approval_state(status: u32, size: u32, first_byte: u8) -> LoginState {
    match (status, size, first_byte) {
        (ERROR_FILE_NOT_FOUND, _, _) | (ERROR_SUCCESS, 12, 2 | 6) => LoginState::On,
        (ERROR_SUCCESS, 12, 3 | 7) => LoginState::Approval,
        _ => LoginState::Unavailable(
            "Не удалось проверить разрешение. Откройте настройки автозагрузки Windows.".into(),
        ),
    }
}

fn startup_state(path: &Path, executable: &Path) -> Result<LoginState> {
    Ok(match inspect(path)? {
        None => LoginState::Off,
        Some(target) if !same_executable(&target, executable) || !target.is_file() => {
            LoginState::Moved
        }
        Some(_) => approval(),
    })
}

pub(crate) fn login_state() -> LoginState {
    let read = || {
        let executable = std::env::current_exe()?;
        with_shortcut(Shortcut::Startup, |path| startup_state(path, &executable))
    };
    read()
        .unwrap_or_else(|e| LoginState::Unavailable(format!("Проверьте автозапуск в Windows. {e}")))
}

pub(crate) fn set_login(enabled: bool) -> Result<()> {
    let executable = std::env::current_exe()?;
    with_shortcut(Shortcut::Startup, |path| change(path, &executable, enabled))
        .context("Не удалось изменить автозапуск")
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
    fn desktop_shortcut_is_idempotent_and_can_be_recreated() {
        use std::time::{Duration, UNIX_EPOCH};

        let _apartment = Apartment::new().unwrap();
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join(ENTRY);
        let executable = temp.path().join("Мои снимки.exe");
        fs::write(&executable, b"").unwrap();

        assert_eq!(
            create_desktop_link(&path, &executable).unwrap(),
            DesktopShortcut::Created
        );
        assert_eq!(
            inspect_shortcut(&path, Shortcut::Desktop)
                .unwrap()
                .as_deref(),
            Some(executable.as_path())
        );
        assert_eq!(Shortcut::Desktop.properties().2, "");
        assert!(inspect(&path).is_err());
        // A rewrite with identical bytes must also be detected.
        fs::File::options()
            .write(true)
            .open(&path)
            .unwrap()
            .set_modified(UNIX_EPOCH + Duration::from_secs(1_000_000_000))
            .unwrap();
        let modified = fs::metadata(&path).unwrap().modified().unwrap();
        let original = fs::read(&path).unwrap();
        assert_eq!(
            create_desktop_link(&path, &executable).unwrap(),
            DesktopShortcut::AlreadyExists
        );
        assert_eq!(fs::read(&path).unwrap(), original);
        assert_eq!(fs::metadata(&path).unwrap().modified().unwrap(), modified);
        assert_eq!(fs::read_dir(temp.path()).unwrap().count(), 2);

        fs::remove_file(&path).unwrap();
        assert_eq!(
            create_desktop_link(&path, &executable).unwrap(),
            DesktopShortcut::Created
        );
    }

    #[test]
    fn desktop_shortcut_preserves_other_targets_markers_and_launch_modes() {
        let _apartment = Apartment::new().unwrap();
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join(ENTRY);
        let exe = temp.path().join("Liveshot.exe");
        let other = temp.path().join("Other.exe");
        fs::write(&exe, b"").unwrap();
        fs::write(&other, b"").unwrap();
        for (target, marker, args) in [
            (&other, DESKTOP_MARKER, ""),
            (
                &exe,
                "Liveshot · io.github.Vlad1slav1vanov.Liveshot.installer",
                "",
            ),
            (&exe, "User shortcut", ""),
            (&exe, DESKTOP_MARKER, BACKGROUND),
        ] {
            let shortcut = link().unwrap();
            let file: IPersistFile = shortcut.cast().unwrap();
            unsafe {
                shortcut
                    .SetPath(&HSTRING::from(target.as_os_str()))
                    .unwrap();
                shortcut.SetDescription(&HSTRING::from(marker)).unwrap();
                shortcut.SetArguments(&HSTRING::from(args)).unwrap();
                file.Save(&HSTRING::from(path.as_os_str()), false).unwrap();
            }
            let original = fs::read(&path).unwrap();
            assert!(create_desktop_link(&path, &exe).is_err());
            assert_eq!(fs::read(&path).unwrap(), original);
            fs::remove_file(&path).unwrap();
        }
        assert_eq!(
            create_desktop_link(&path, &exe).unwrap(),
            DesktopShortcut::Created
        );
    }

    #[test]
    fn desktop_shortcut_preserves_unreadable_or_damaged_files() {
        use std::os::windows::fs::OpenOptionsExt;
        let _apartment = Apartment::new().unwrap();
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join(ENTRY);
        let exe = temp.path().join("Liveshot.exe");
        fs::write(&exe, b"").unwrap();
        create_desktop_link(&path, &exe).unwrap();
        let original = fs::read(&path).unwrap();
        let lock = fs::OpenOptions::new()
            .read(true)
            .share_mode(0)
            .open(&path)
            .unwrap();
        assert!(create_desktop_link(&path, &exe).is_err());
        drop(lock);
        assert_eq!(fs::read(&path).unwrap(), original);
        assert_eq!(
            create_desktop_link(&path, &exe).unwrap(),
            DesktopShortcut::AlreadyExists
        );
        fs::write(&path, b"damaged").unwrap();
        assert!(create_desktop_link(&path, &exe).is_err());
        assert_eq!(fs::read(&path).unwrap(), b"damaged");
        fs::remove_file(&path).unwrap();
        fs::create_dir(&path).unwrap();
        assert!(create_desktop_link(&path, &exe).is_err());
        assert!(path.is_dir());
    }

    #[test]
    fn desktop_shortcut_cannot_replace_a_file_created_after_inspection() {
        let _apartment = Apartment::new().unwrap();
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join(ENTRY);
        let exe = temp.path().join("Liveshot.exe");
        fs::write(&exe, b"").unwrap();
        let current = inspect_shortcut(&path, Shortcut::Desktop).unwrap();
        assert!(current.is_none());
        fs::write(&path, b"foreign").unwrap();
        let _error = write_shortcut(&path, &exe, Shortcut::Desktop, current).unwrap_err();
        assert_eq!(fs::read(&path).unwrap(), b"foreign");
        assert_eq!(fs::read_dir(temp.path()).unwrap().count(), 2);
        fs::remove_file(&path).unwrap();
        assert_eq!(
            create_desktop_link(&path, &exe).unwrap(),
            DesktopShortcut::Created
        );
    }

    #[test]
    fn startup_respects_windows_approval() {
        assert_eq!(approval_state(ERROR_FILE_NOT_FOUND, 0, 0), LoginState::On);
        for value in [3, 7] {
            assert_eq!(
                approval_state(ERROR_SUCCESS, 12, value),
                LoginState::Approval
            );
        }
        for value in [2, 6] {
            assert_eq!(approval_state(ERROR_SUCCESS, 12, value), LoginState::On);
        }
        assert!(matches!(
            approval_state(ERROR_SUCCESS, 12, 0),
            LoginState::Unavailable(_)
        ));
    }

    #[test]
    fn shortcut_is_owned_and_paths_survive_moves() {
        let _apartment = Apartment::new().unwrap();
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join(ENTRY);
        let original = temp.path().join("Мои снимки.exe");
        let moved = temp.path().join("Новая папка.exe");
        fs::write(&original, b"").unwrap();
        let (_, marker, arguments) = Shortcut::Startup.properties();
        assert_eq!(marker, "Liveshot · io.github.Vlad1slav1vanov.Liveshot");
        assert_eq!(arguments, "--background");
        assert_eq!(startup_state(&path, &original).unwrap(), LoginState::Off);
        change(&path, &original, true).unwrap();
        assert_eq!(inspect(&path).unwrap(), Some(original.clone()));
        let before = fs::read(&path).unwrap();
        fs::rename(&original, &moved).unwrap();
        assert_eq!(startup_state(&path, &moved).unwrap(), LoginState::Moved);
        assert_eq!(fs::read(&path).unwrap(), before);
        change(&path, &moved, true).unwrap();
        assert_eq!(inspect(&path).unwrap(), Some(moved.clone()));
        change(&path, &moved, false).unwrap();
        assert!(!path.exists());
        fs::write(&path, b"foreign").unwrap();
        assert!(change(&path, &moved, true).is_err());
        assert!(change(&path, &moved, false).is_err());
        assert_eq!(fs::read(path).unwrap(), b"foreign");
    }
}
