# Installs Tasks for the current user and registers it as a WinRust mod. No administrator rights needed.
#   install.ps1              install or update (builds with cargo when there is no tasks.exe beside this file)
#   install.ps1 -Uninstall   remove program and mod (the tasks in %APPDATA%\WinRust Tasks stay)
param([switch]$Uninstall)
$ErrorActionPreference = 'Stop'
$app = Join-Path $env:LOCALAPPDATA 'WinRust Tasks'
$exe = Join-Path $app 'tasks.exe'
$mod = Join-Path $env:APPDATA 'WinRust\mods\tasks.txt'
$new = Join-Path $PSScriptRoot 'tasks.exe'

if (-not $Uninstall) {
    if (-not (Test-Path (Split-Path $mod))) { throw 'WinRust mods folder not found. Is WinRust installed?' }
    if (-not (Test-Path $new)) {
        $target = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { Join-Path $PSScriptRoot 'target' }
        cargo build --release --manifest-path (Join-Path $PSScriptRoot 'Cargo.toml') --target-dir $target
        if ($LASTEXITCODE) { throw 'The build failed.' }
        $new = Join-Path $target 'release\tasks.exe'
    }
}
if (Test-Path $exe) {
    & $exe --quit
    for ($i = 0; $i -lt 50 -and (Get-Process tasks -ErrorAction SilentlyContinue | Where-Object Path -eq $exe); $i++) { Start-Sleep -Milliseconds 100 }
}
if ($Uninstall) {
    if (Test-Path $mod) { Remove-Item $mod }
    if (Test-Path $exe) { Remove-Item $exe }
    'Tasks: removed. Your tasks are still in %APPDATA%\WinRust Tasks.'
    return
}
New-Item -ItemType Directory -Force $app | Out-Null
Copy-Item $new $exe -Force
# writes the mod file with the commands in the language of WinRust
if ((Start-Process $exe -ArgumentList '--register' -Wait -PassThru).ExitCode) { throw "Could not write $mod" }
Start-Process $exe -ArgumentList '--open'
"Tasks: installed in $app"
