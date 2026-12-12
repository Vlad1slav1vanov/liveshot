use anyhow::{Result, ensure};
use std::path::Path;
pub(crate) fn open(path: &Path) -> Result<()> {
    ensure!(path.exists(), "Файл или папка недоступны");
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
        ensure!(status.0 as usize > 32, "Не удалось открыть файл или папку");
    }
    #[cfg(not(windows))]
    {
        let program = if cfg!(target_os = "macos") {
            "/usr/bin/open"
        } else {
            "xdg-open"
        };
        let mut child = launcher(program, path)?.spawn()?;
        std::thread::spawn(move || {
            let _ = child.wait();
        });
    }
    Ok(())
}

#[test]
fn unavailable_path_never_reaches_the_launcher() {
    let dir = tempfile::tempdir().unwrap();
    assert!(open(&dir.path().join("не существует")).is_err());
}

#[cfg(not(windows))]
fn launcher(program: &str, path: &Path) -> Result<std::process::Command> {
    let mut command = std::process::Command::new(program);
    command.arg(path.canonicalize()?);
    Ok(command)
}

#[cfg(not(windows))]
#[test]
fn passes_a_path_with_spaces_as_one_argument_and_propagates_launch_failure() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("Мой новый снимок.png");
    std::fs::write(&path, []).unwrap();
    let mut command = launcher("/usr/bin/true", &path).unwrap();
    let expected = path.canonicalize().unwrap();
    assert_eq!(
        command.get_args().collect::<Vec<_>>(),
        [expected.as_os_str()]
    );
    assert!(command.status().unwrap().success());
    let missing = dir.path().join("missing launcher");
    assert!(
        launcher(missing.to_str().unwrap(), &path)
            .unwrap()
            .spawn()
            .is_err()
    );
}
