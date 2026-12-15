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
const DESKTOP_MARKER: &str = "Liveshot · io.github.Vlad1slav1vanov.Liveshot.installer";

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
impl Drop for Apartment {
    fn drop(&mut self) {
        unsafe { CoUninitialize() }
    }
}

fn with_shortcut<T>(shortcut: Shortcut, run: impl FnOnce(&Path) -> Result<T>) -> Result<T> {
    unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()? };
    let _apartment = Apartment;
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
        staging.persist_noclobber(path)?;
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

fn remove_matching_entry(path: &Path, executable: &Path, kind: Shortcut) -> Result<()> {
    // An unrecognized or unreadable shortcut may belong to another application.
    let Ok(Some(target)) = inspect_shortcut(path, kind) else {
        return Ok(());
    };
    if !same_executable(&target, executable) {
        return Ok(());
    }
    delete_shortcut(path)
}

fn delete_shortcut(path: &Path) -> Result<()> {
    match fs::remove_file(path) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        result => result.context("Не удалось удалить ярлык установленного Liveshot"),
    }
}

pub(crate) fn remove_installed_autostart() -> Result<()> {
    let executable = std::env::current_exe()?;
    with_shortcut(Shortcut::Startup, |path| {
        remove_matching_entry(path, &executable, Shortcut::Startup)
    })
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
    let read = || {
        let executable = std::env::current_exe()?;
        with_shortcut(Shortcut::Startup, |path| {
            Ok(match inspect(path)? {
                None => LoginState::Off,
                Some(target) if !same_executable(&target, &executable) || !target.is_file() => {
                    LoginState::Moved
                }
                Some(_) => approval(),
            })
        })
    };
    read()
        .unwrap_or_else(|e| LoginState::Unavailable(format!("Проверьте автозапуск в Windows. {e}")))
}

pub(crate) fn set_login(enabled: bool) -> Result<()> {
    let executable = std::env::current_exe()?;
    with_shortcut(Shortcut::Startup, |path| change(path, &executable, enabled))
        .context("Не удалось изменить автозапуск")
}

// Keep these exit codes in sync with packaging/liveshot.iss.
const ABSENT: i32 = 0;
const PRESENT: i32 = 10;
const BLOCKED: i32 = 11;
const OTHER_COPY: i32 = 12;
const FAILED: i32 = 13;

fn approval_code(state: LoginState) -> i32 {
    match state {
        LoginState::On => PRESENT,
        LoginState::Approval => BLOCKED,
        _ => FAILED,
    }
}

fn installer_state(path: &Path, executable: &Path, kind: Shortcut) -> Result<i32> {
    Ok(match inspect_shortcut(path, kind)? {
        None => ABSENT,
        Some(target) if !same_executable(&target, executable) => OTHER_COPY,
        Some(_) if kind == Shortcut::Startup => approval_code(approval()),
        Some(_) => PRESENT,
    })
}

fn install_shortcut(
    path: &Path,
    executable: &Path,
    kind: Shortcut,
    allowed: impl FnOnce() -> i32,
) -> Result<i32> {
    if let Some(target) = inspect_shortcut(path, kind)? {
        return Ok(if same_executable(&target, executable) {
            allowed()
        } else {
            OTHER_COPY
        });
    }
    let state = allowed();
    if state == PRESENT {
        write_shortcut(path, executable, kind, None)?;
    }
    Ok(state)
}

pub(crate) fn installer_shortcut_command() -> Option<i32> {
    let mut args = std::env::args_os().skip(1);
    let flag = args.next()?;
    let (kind, enable) = match flag.to_str()? {
        "--installer-probe-startup" => (Shortcut::Startup, None),
        "--installer-probe-desktop" => (Shortcut::Desktop, None),
        "--installer-enable-startup" => (Shortcut::Startup, Some(true)),
        "--installer-disable-startup" => (Shortcut::Startup, Some(false)),
        "--installer-add-desktop" => (Shortcut::Desktop, Some(true)),
        "--installer-remove-desktop" => (Shortcut::Desktop, Some(false)),
        _ => return None,
    };
    let mut run = || -> Result<i32> {
        let executable = match enable {
            Some(_) => std::env::current_exe()?,
            None => PathBuf::from(args.next().context("Missing installed executable path")?),
        };
        ensure!(executable.is_absolute() && args.next().is_none());
        with_shortcut(kind, |path| match enable {
            None => installer_state(path, &executable, kind),
            Some(true) => install_shortcut(path, &executable, kind, || {
                if kind == Shortcut::Startup {
                    approval_code(approval())
                } else {
                    PRESENT
                }
            }),
            Some(false) => {
                match inspect_shortcut(path, kind)? {
                    Some(target) if !same_executable(&target, &executable) => {
                        return Ok(OTHER_COPY);
                    }
                    Some(_) => delete_shortcut(path)?,
                    None => {}
                }
                Ok(ABSENT)
            }
        })
    };
    Some(run().unwrap_or(FAILED))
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
    fn installer_leaves_blocked_autostart_as_it_was() {
        unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok().unwrap() };
        let _apartment = Apartment;
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join(ENTRY);
        let executable = temp.path().join("Installed.exe");
        fs::write(&executable, b"").unwrap();

        assert_eq!(
            install_shortcut(&path, &executable, Shortcut::Startup, || BLOCKED).unwrap(),
            BLOCKED
        );
        assert!(!path.exists());

        change(&path, &executable, true).unwrap();
        let link = fs::read(&path).unwrap();
        assert_eq!(
            install_shortcut(&path, &executable, Shortcut::Startup, || BLOCKED).unwrap(),
            BLOCKED
        );
        assert_eq!(fs::read(path).unwrap(), link);
    }

    #[test]
    fn installer_keeps_the_portable_startup_shortcut() {
        unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok().unwrap() };
        let _apartment = Apartment;
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join(ENTRY);
        let installed = temp.path().join("Installed.exe");
        let portable = temp.path().join("Portable.exe");
        fs::write(&portable, b"").unwrap();
        change(&path, &portable, true).unwrap();

        assert_eq!(
            install_shortcut(&path, &installed, Shortcut::Startup, || PRESENT).unwrap(),
            OTHER_COPY
        );
        assert_eq!(inspect(&path).unwrap(), Some(portable));
    }

    #[test]
    fn installer_creates_one_shortcut_with_the_requested_launch_mode() {
        unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok().unwrap() };
        let _apartment = Apartment;
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join(ENTRY);
        let executable = temp.path().join("Installed.exe");
        fs::write(&executable, b"").unwrap();
        for kind in [Shortcut::Startup, Shortcut::Desktop] {
            assert_eq!(
                install_shortcut(&path, &executable, kind, || PRESENT).unwrap(),
                PRESENT
            );
            assert_eq!(
                install_shortcut(&path, &executable, kind, || PRESENT).unwrap(),
                PRESENT
            );
            assert_eq!(
                inspect_shortcut(&path, kind).unwrap().as_deref(),
                Some(executable.as_path())
            );
            remove_matching_entry(&path, &executable, kind).unwrap();
            assert!(!path.exists());
        }
    }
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
        remove_matching_entry(&path, &installed, Shortcut::Startup).unwrap();
        assert_eq!(inspect(&path).unwrap().as_deref(), Some(portable.as_path()));

        change(&path, &installed, true).unwrap();
        remove_matching_entry(&path, &installed, Shortcut::Startup).unwrap();
        assert!(!path.exists());
        remove_matching_entry(&path, &installed, Shortcut::Startup).unwrap();

        fs::write(&path, b"foreign").unwrap();
        remove_matching_entry(&path, &installed, Shortcut::Startup).unwrap();
        assert_eq!(fs::read(path).unwrap(), b"foreign");
    }
}
