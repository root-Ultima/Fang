# Fang Windows One-Line Installer
# Usage: irm https://raw.githubusercontent.com/root-Ultima/Fang/main/installer/install.ps1 | iex

$ErrorActionPreference = "Stop"

$Repo = "root-Ultima/Fang"
$InstallDir = Join-Path $env:LOCALAPPDATA "Fang\bin"
$ExePath = Join-Path $InstallDir "fang.exe"

Write-Host "Installing Fang (pure-Rust Razer Synapse replacement)..." -ForegroundColor Green

$Release = Invoke-RestMethod -Uri "https://api.github.com/repos/$Repo/releases/latest" -Headers @{ "User-Agent" = "fang-installer" }
$Asset = $Release.assets | Where-Object { $_.name -like "fang-*-x86_64-pc-windows-msvc.exe" } | Select-Object -First 1

if (-not $Asset) {
    throw "Could not find Windows x86_64 executable in latest release ($($Release.tag_name))."
}

New-Item -ItemType Directory -Force -Path $InstallDir | Out-Null

Write-Host "Downloading $($Asset.name) ($($Release.tag_name))..." -ForegroundColor Cyan
Invoke-WebRequest -Uri $Asset.browser_download_url -OutFile $ExePath

# Add to User PATH if not already present
$UserPath = [Environment]::GetEnvironmentVariable("Path", "User")
if ($UserPath -notlike "*$InstallDir*") {
    $NewPath = if ([string]::IsNullOrWhiteSpace($UserPath)) { $InstallDir } else { "$UserPath;$InstallDir" }
    [Environment]::SetEnvironmentVariable("Path", $NewPath, "User")
    Write-Host "Added $InstallDir to your User PATH." -ForegroundColor Yellow
}

Write-Host ""
Write-Host "Fang $($Release.tag_name) installed to $ExePath" -ForegroundColor Green
Write-Host "Open a new terminal and run: fang doctor" -ForegroundColor Cyan
