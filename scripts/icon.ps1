# Regenerates the app's icon: assets\rvt.ico (embedded in rvt.exe and rvt-gui.exe by
# their build scripts) and docs\icon.png (256 px, for the READMEs). The picture is drawn
# by rvt-gui.exe --icon, which opens no window and touches no device; it writes into a
# temporary folder, and the two files are copied from there.
#
# Usage:  powershell -NoProfile -ExecutionPolicy Bypass -File scripts\icon.ps1 [-Exe <rvt-gui.exe>]
# Exe:    -Exe, else $env:CARGO_TARGET_DIR\debug\rvt-gui.exe, else target\debug\rvt-gui.exe
#         (build first: cargo build -p rvt-gui)
# After it, rebuild so that the executables carry the new icon.
param([string]$Exe)
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
if (-not $Exe) {
    if ($env:CARGO_TARGET_DIR) { $Exe = Join-Path $env:CARGO_TARGET_DIR 'debug\rvt-gui.exe' }
    else { $Exe = Join-Path $root 'target\debug\rvt-gui.exe' }
}
if (-not (Test-Path -LiteralPath $Exe)) { throw "rvt-gui.exe not found: $Exe" }

$tmp = Join-Path ([IO.Path]::GetTempPath()) ('rvt-icon-' + [Guid]::NewGuid().ToString('N'))
try {
    $p = Start-Process -Wait -NoNewWindow -PassThru $Exe -ArgumentList @('--icon', "`"$tmp`"")
    if ($p.ExitCode -ne 0) { throw "rvt-gui.exe --icon failed ($($p.ExitCode))" }
    New-Item -ItemType Directory -Force (Join-Path $root 'assets'), (Join-Path $root 'docs') | Out-Null
    Copy-Item (Join-Path $tmp 'rvt.ico') (Join-Path $root 'assets\rvt.ico')
    Copy-Item (Join-Path $tmp 'icon-256.png') (Join-Path $root 'docs\icon.png')
}
finally { Remove-Item -LiteralPath $tmp -Recurse -Force -ErrorAction SilentlyContinue }

Get-Item (Join-Path $root 'assets\rvt.ico'), (Join-Path $root 'docs\icon.png') | Select-Object Name, Length
