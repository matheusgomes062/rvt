# Regenerates the screenshots in docs\screenshots (940x640, demo mode), the Portuguese
# set (every page, both themes, every state) and the English set used by README.md.
# rvt-gui.exe runs only with --demo --screenshot: an in-memory fake mouse, so no real
# device is touched. One process at a time. The old PNGs in the output folder are removed.
#
# Usage:  powershell -NoProfile -ExecutionPolicy Bypass -File scripts\screenshots.ps1 [-Exe <rvt-gui.exe>] [-Out <folder>]
# Exe:    -Exe, else $env:CARGO_TARGET_DIR\debug\rvt-gui.exe, else target\debug\rvt-gui.exe
#         (build first: cargo build -p rvt-gui)
param([string]$Exe, [string]$Out)
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
if (-not $Exe) {
    if ($env:CARGO_TARGET_DIR) { $Exe = Join-Path $env:CARGO_TARGET_DIR 'debug\rvt-gui.exe' }
    else { $Exe = Join-Path $root 'target\debug\rvt-gui.exe' }
}
if (-not $Out) { $Out = Join-Path $root 'docs\screenshots' }
if (-not (Test-Path -LiteralPath $Exe)) { throw "rvt-gui.exe not found: $Exe" }
New-Item -ItemType Directory -Force $Out | Out-Null
Get-ChildItem -LiteralPath $Out -Filter *.png | Remove-Item

function Shot($file, $page, $theme, $lang, $state) {
    $a = @('--demo', '--screenshot', (Join-Path $Out "$file.png"), '--page', $page,
           '--theme', $theme, '--lang', $lang, '--state', $state, '--size', '940x640')
    Start-Process -Wait -NoNewWindow $Exe -ArgumentList $a
}

# Every page, in both themes.
$pages = 'dpi', 'performance', 'sensor', 'buttons', 'macros', 'power', 'profiles', 'backup', 'receiver', 'preferences', 'about'
foreach ($p in $pages) {
    foreach ($t in 'dark', 'light') { Shot "$p-$t" $p $t 'pt' 'normal' }
}

# What the window can do, in dark: file name, page, state.
$states = @(
    @('dpi-dark-pending', 'dpi', 'pending'),
    @('dpi-dark-applying', 'dpi', 'applying'),
    @('dpi-dark-saved', 'dpi', 'saved'),
    @('dpi-dark-mismatch', 'dpi', 'mismatch'),
    @('dpi-dark-close-confirm', 'dpi', 'close-confirm'),
    @('dpi-dark-notfound', 'dpi', 'notfound'),
    @('dpi-dark-asleep', 'dpi', 'asleep'),
    @('buttons-dark-picker', 'buttons', 'picker'),
    @('buttons-dark-picker-keys', 'buttons', 'picker-keys'),
    @('buttons-dark-picker-combo', 'buttons', 'picker-combo-empty'),
    @('buttons-dark-rule', 'buttons', 'rule'),
    @('macros-dark-detail', 'macros', 'macro-detail'),
    @('macros-dark-recording', 'macros', 'macro-recording'),
    @('macros-dark-key', 'macros', 'macro-key'),
    @('profiles-dark-create', 'profiles', 'create'),
    @('profiles-dark-delete', 'profiles', 'delete'),
    @('profiles-dark-switch-pending', 'profiles', 'switch-pending'),
    @('backup-dark-compare', 'backup', 'backup-compare'),
    @('receiver-dark-pair-confirm', 'receiver', 'pair-confirm'),
    @('receiver-dark-pair-running', 'receiver', 'pair-running'),
    @('receiver-dark-pair-success', 'receiver', 'pair-success'),
    @('receiver-dark-pair-failure', 'receiver', 'pair-failure')
)
foreach ($s in $states) { Shot $s[0] $s[1] 'dark' 'pt' $s[2] }

# The English set used by README.md: <page>-<theme>-en[-<state>]. Only screens where the
# demo mouse's Portuguese sample names (profiles, macros) do not show.
$english = @(
    @('dpi-dark-en', 'dpi', 'dark', 'normal'),
    @('dpi-light-en', 'dpi', 'light', 'normal'),
    @('dpi-dark-en-pending', 'dpi', 'dark', 'pending'),
    @('performance-dark-en', 'performance', 'dark', 'normal'),
    @('sensor-dark-en', 'sensor', 'dark', 'normal'),
    @('buttons-dark-en-picker', 'buttons', 'dark', 'picker'),
    @('backup-dark-en-compare', 'backup', 'dark', 'backup-compare'),
    @('receiver-dark-en-pair-confirm', 'receiver', 'dark', 'pair-confirm')
)
foreach ($s in $english) { Shot $s[0] $s[1] $s[2] 'en' $s[3] }

(Get-ChildItem -LiteralPath $Out -Filter *.png).Count
