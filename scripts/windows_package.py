"""Compile and verify the Windows installer on a dedicated native runner."""
from contextlib import contextmanager
import json
import os
from pathlib import Path
import shutil
import subprocess

from targets import APP_ID, ROOT

UNINSTALL_KEY = "Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\" + APP_ID + "_is1"
SILENT = ["/VERYSILENT", "/SUPPRESSMSGBOXES", "/NORESTART"]


def build_installer(stage, installer, number):
    compiler = shutil.which(os.environ.get("ISCC", "ISCC.exe"))
    if compiler is None:
        raise FileNotFoundError("Install Inno Setup 6.7.4 and set ISCC to its ISCC.exe path")
    license_path = Path(compiler).with_name("license.txt")
    subprocess.run([compiler, f"/DLiveshotAppId={APP_ID}", f"/DLiveshotVersion={number}",
                    f"/DPayloadDir={stage}", f"/DInnoLicense={license_path}",
                    f"/O{installer.parent.resolve()}", f"/F{installer.stem}",
                    ROOT / "packaging/liveshot.iss"], check=True)


def powershell(script, *, executable="powershell.exe", timeout=30, **values):
    script = "$ErrorActionPreference = 'Stop'; [Console]::OutputEncoding = [Text.UTF8Encoding]::new($false); " + script
    return subprocess.check_output([executable, "-NoProfile", "-NonInteractive", "-Command", script],
                                   env={**os.environ, **values}, encoding="utf-8", timeout=timeout).strip()


def signature(file):
    executable = shutil.which("pwsh.exe") or "powershell.exe"
    status = powershell("(Get-AuthenticodeSignature -LiteralPath $env:LIVESHOT_CHECK_FILE).Status",
                        executable=executable, timeout=120, LIVESHOT_CHECK_FILE=str(file.resolve()))
    if status == "NotSigned":
        return "unsigned"
    if status == "Valid":
        return "authenticode"
    raise ValueError(f"{file.name}: Authenticode verification returned {status!r}")


def uninstall_entry():
    import winreg

    try:
        key = winreg.OpenKey(winreg.HKEY_CURRENT_USER, UNINSTALL_KEY)
    except FileNotFoundError:
        return None
    with key:
        return {name: winreg.QueryValueEx(key, name)[0] for name in ("DisplayName", "DisplayVersion", "InstallLocation")}


def optional_shortcuts():
    folders = json.loads(powershell(
        "@([Environment]::GetFolderPath('DesktopDirectory'), "
        "[Environment]::GetFolderPath('Startup')) | ConvertTo-Json -Compress"))
    paths = [Path(folder) / "Liveshot.lnk" for folder in folders]
    if not all(path.is_absolute() for path in paths):
        raise ValueError("Windows did not report the per-user Desktop and Startup folders")
    return {path: path.read_bytes() if path.is_file() else None for path in paths}


@contextmanager
def installed_app(archive, directory, number):
    directory = directory.resolve()
    executable = directory / "liveshot.exe"
    programs = Path(powershell("[Environment]::GetFolderPath('Programs')"))
    shortcut = programs / "Liveshot/Liveshot.lnk"
    if not programs.is_absolute() or uninstall_entry() is not None or shortcut.exists():
        raise ValueError("Verify the installer on a Windows user account without an existing Liveshot installation")
    previous_shortcuts = optional_shortcuts()
    try:
        subprocess.run([archive.resolve(), *SILENT, "/SP-", f"/DIR={directory}"], timeout=120, check=True)
        if optional_shortcuts() != previous_shortcuts:
            raise ValueError(f"{archive.name}: silent installation changed Desktop or Startup shortcuts")
        entry = uninstall_entry()
        if (not entry or entry["DisplayName"] != "Liveshot" or entry["DisplayVersion"] != number
                or Path(entry["InstallLocation"]).resolve() != directory):
            raise ValueError(f"{archive.name}: unexpected uninstall registration {entry!r}")
        if not shortcut.is_file():
            raise ValueError(f"{archive.name}: missing Start Menu shortcut")
        if not (directory / "LICENSE-INNO-SETUP.txt").is_file():
            raise ValueError(f"{archive.name}: missing Inno Setup license")
        shortcut_target = powershell("(New-Object -ComObject WScript.Shell).CreateShortcut($env:LIVESHOT_CHECK_LINK).TargetPath",
                                     LIVESHOT_CHECK_LINK=str(shortcut))
        if not shortcut_target or Path(shortcut_target).resolve() != executable:
            raise ValueError(f"{archive.name}: Start Menu shortcut points to {shortcut_target!r}")
        yield directory
    finally:
        uninstallers = list(directory.glob("unins*.exe"))
        if len(uninstallers) == 1:
            subprocess.run([uninstallers[0], *SILENT], timeout=120, check=True)
        if uninstall_entry() is not None or shortcut.exists() or executable.exists():
            raise ValueError(f"{archive.name}: uninstall left files or shell integration behind")
