param(
    [string]$InstallDir = "",
    [switch]$NoAutostart,
    [switch]$NoLaunch,
    [string]$ExePath = ""
)

$ErrorActionPreference = "Stop"

if (-not $ExePath) {
    $localTarget = Join-Path (Split-Path $PSScriptRoot -Parent) "target\release\t3-code-navbar.exe"
    $altTarget = "M:\IMPHNEN M\cargo-target\release\t3-code-navbar.exe"
    if (Test-Path $localTarget) {
        $ExePath = $localTarget
    } elseif (Test-Path $altTarget) {
        $ExePath = $altTarget
    } else {
        $ExePath = $localTarget
    }
}

if (-not $InstallDir) {
    if (Test-Path "M:\IMPHNEN M") {
        $InstallDir = "M:\IMPHNEN M\apps\t3-code-navbar"
    } else {
        $InstallDir = Join-Path $env:LOCALAPPDATA "Programs\T3 Code Navbar"
    }
}

if (-not (Test-Path $ExePath)) {
    throw "Release binary not found at $ExePath. Build with cargo build --release first."
}

$argsList = @("--install", "--install-dir", "`"$InstallDir`"", "--quiet")
if ($NoAutostart) { $argsList += "--no-autostart" }
if ($NoLaunch) { $argsList += "--no-launch" }

$proc = Start-Process -FilePath $ExePath -ArgumentList $argsList -Wait -PassThru
if ($proc.ExitCode -ne 0) {
    throw "Install failed with exit code $($proc.ExitCode)."
}

Write-Host "Installed T3 Code Navbar to $InstallDir"
