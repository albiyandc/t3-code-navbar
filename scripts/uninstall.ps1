param(
    [switch]$PurgeSettings
)

$ErrorActionPreference = "Stop"
$regPath = "HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\T3CodeNavbar"

if (-not (Test-Path $regPath)) {
    Write-Host "T3 Code Navbar is not installed."
    exit 0
}

$installDir = (Get-ItemProperty -Path $regPath -Name InstallLocation -ErrorAction SilentlyContinue).InstallLocation
$exePath = if ($installDir) { Join-Path $installDir "t3-code-navbar.exe" } else { $null }

if (-not $exePath -or -not (Test-Path $exePath)) {
    Remove-ItemProperty -Path "HKCU:\Software\Microsoft\Windows\CurrentVersion\Run" -Name T3CodeNavbar -ErrorAction SilentlyContinue
    Remove-Item -Path $regPath -Recurse -Force -ErrorAction SilentlyContinue
    $lnk = Join-Path $env:APPDATA "Microsoft\Windows\Start Menu\Programs\T3 Code Navbar.lnk"
    Remove-Item -Path $lnk -Force -ErrorAction SilentlyContinue
    if ($PurgeSettings) {
        Remove-Item -Path (Join-Path $env:APPDATA "t3-code-navbar") -Recurse -Force -ErrorAction SilentlyContinue
    }
    Write-Host "Removed leftover registry entries and shortcut."
    exit 0
}

$argsList = @("--uninstall", "--quiet")
if ($PurgeSettings) { $argsList += "--purge-settings" }

$proc = Start-Process -FilePath $exePath -ArgumentList $argsList -Wait -PassThru
if ($proc.ExitCode -ne 0) {
    throw "Uninstall failed with exit code $($proc.ExitCode)."
}

Write-Host "Uninstalled T3 Code Navbar."
