# Builds the release executables for publishing, without this machine's paths inside.
# Panic messages carry source paths; by default they name the user's cargo home, the
# build folder and the source folder. Here each is remapped to a neutral name (/cargo,
# /target, /rvt), the static C runtime of .cargo\config.toml is kept, and the result is
# scanned before it is copied: the script fails if the user name or any of those
# folders is still in an executable.
#
# Usage:  powershell -NoProfile -ExecutionPolicy Bypass -File scripts\release.ps1 [-Out <folder>] [-Offline]
# Out:    where rvt.exe, rvt-gui.exe, LICENSE and THIRD-PARTY-NOTICES.txt go (default dist).
# The build folder is $env:CARGO_TARGET_DIR, else target. It starts a full rebuild,
# because the flags differ from an ordinary build.
param([string]$Out, [switch]$Offline)
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
if (-not $Out) { $Out = Join-Path $root 'dist' }
$target = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { Join-Path $root 'target' }
$cargoHome = if ($env:CARGO_HOME) { $env:CARGO_HOME } else { Join-Path $env:USERPROFILE '.cargo' }
$target = [IO.Path]::GetFullPath($target).TrimEnd('\')
$cargoHome = [IO.Path]::GetFullPath($cargoHome).TrimEnd('\')

# Separated by 0x1F so that folders with spaces stay whole. This replaces the rustflags
# of .cargo\config.toml, so crt-static is repeated here.
$flags = @('-C', 'target-feature=+crt-static',
           "--remap-path-prefix=$cargoHome=/cargo",
           "--remap-path-prefix=$target=/target",
           "--remap-path-prefix=$root=/rvt")
$env:CARGO_ENCODED_RUSTFLAGS = $flags -join [char]0x1F
Remove-Item Env:RUSTFLAGS -ErrorAction SilentlyContinue

$cargoArgs = @('build', '--release', '--locked', '--workspace')
if ($Offline) { $cargoArgs += '--offline' }
Push-Location $root
try { & cargo @cargoArgs; if ($LASTEXITCODE -ne 0) { throw "cargo build failed ($LASTEXITCODE)" } }
finally { Pop-Location }

# What must not appear, as ASCII/UTF-8 and as UTF-16. The user name is looked for only
# as a path part, so that ordinary words that contain it do not count.
$needles = @("\$env:USERNAME", "/$env:USERNAME", '\Users\', '/Users/', $env:USERPROFILE, $cargoHome, $target, $root) |
    Where-Object { $_ -and $_ -ne '\' -and $_ -ne '/' } | Sort-Object -Unique
# After building, also run a private scan for device identifiers (not kept in the repository).
$found = @()
foreach ($exe in 'rvt.exe', 'rvt-gui.exe') {
    $path = Join-Path $target "release\$exe"
    $bytes = [IO.File]::ReadAllBytes($path)
    $ascii = [Text.Encoding]::GetEncoding(28591).GetString($bytes)
    $wide = [Text.Encoding]::Unicode.GetString($bytes)
    $wide1 = [Text.Encoding]::Unicode.GetString($bytes, 1, $bytes.Length - 1)
    foreach ($n in $needles) {
        foreach ($text in $ascii, $wide, $wide1) {
            if ($text.IndexOf($n, [StringComparison]::OrdinalIgnoreCase) -ge 0) { $found += "$exe contains '$n'"; break }
        }
    }
}
if ($found) { $found | ForEach-Object { Write-Error $_ -ErrorAction Continue }; throw 'machine paths found; nothing copied' }

New-Item -ItemType Directory -Force $Out | Out-Null
Copy-Item (Join-Path $target 'release\rvt.exe'), (Join-Path $target 'release\rvt-gui.exe') $Out
Copy-Item (Join-Path $root 'LICENSE'), (Join-Path $root 'THIRD-PARTY-NOTICES.txt') $Out
Get-ChildItem -LiteralPath $Out | Select-Object Name, Length
