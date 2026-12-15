$ErrorActionPreference = 'Stop'
$builder = Join-Path $PSScriptRoot 'build_native.py'
if (Get-Command py.exe -CommandType Application -ErrorAction SilentlyContinue) {
    & py.exe -3 $builder windows
} elseif (Get-Command python.exe -CommandType Application -ErrorAction SilentlyContinue) {
    & python.exe $builder windows
} else {
    throw 'Install Python 3.11 or newer and reopen PowerShell.'
}
exit $LASTEXITCODE
