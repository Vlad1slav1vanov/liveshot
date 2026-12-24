"""Check the executable extracted from a Windows Portable package."""
import os
import shutil
import subprocess


def signature(file):
    executable = shutil.which("pwsh.exe") or "powershell.exe"
    script = ("$ErrorActionPreference = 'Stop'; "
              "[Console]::OutputEncoding = [Text.UTF8Encoding]::new($false); "
              "(Get-AuthenticodeSignature -LiteralPath $env:LIVESHOT_CHECK_FILE).Status")
    status = subprocess.check_output(
        [executable, "-NoProfile", "-NonInteractive", "-Command", script],
        env={**os.environ, "LIVESHOT_CHECK_FILE": str(file.resolve())},
        encoding="utf-8", timeout=120,
    ).strip()
    if status == "NotSigned":
        return "unsigned"
    if status == "Valid":
        return "authenticode"
    raise ValueError(f"{file.name}: Authenticode verification returned {status!r}")
