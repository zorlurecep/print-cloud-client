#Requires -Version 5.1
$ErrorActionPreference = "Stop"

Write-Host "=== Print Cloud Client - Windows Build Script ===" -ForegroundColor Cyan
Write-Host ""

# Check if running on Windows
if ($env:OS -ne "Windows_NT") {
    Write-Host "Error: This script must be run on Windows" -ForegroundColor Red
    exit 1
}

# Function to check if a command exists
function Test-Command {
    param([string]$Command)
    try {
        if (Get-Command $Command -ErrorAction SilentlyContinue) {
            return $true
        }
    } catch {
        return $false
    }
    return $false
}

# Check for Rust
if (-not (Test-Command "cargo")) {
    Write-Host "Rust not found. Installing via rustup..." -ForegroundColor Yellow
    $rustupInit = "$env:TEMP\rustup-init.exe"
    Invoke-WebRequest -Uri "https://win.rustup.rs/x86_64" -OutFile $rustupInit
    Start-Process -FilePath $rustupInit -ArgumentList "-y" -Wait -NoNewWindow
    Remove-Item $rustupInit -Force
    $env:Path = "$env:USERPROFILE\.cargo\bin;$env:Path"
}
$rustVersion = rustc --version
Write-Host "[OK] Rust: $rustVersion" -ForegroundColor Green

# Check for Node.js
if (-not (Test-Command "node")) {
    Write-Host "Error: Node.js is not installed." -ForegroundColor Red
    Write-Host "Please install Node.js from https://nodejs.org/" -ForegroundColor Red
    Write-Host "Or run: .\scripts\install-deps-windows.ps1" -ForegroundColor Red
    exit 1
}
$nodeVersion = node --version
Write-Host "[OK] Node.js: $nodeVersion" -ForegroundColor Green

# Check for npm
if (-not (Test-Command "npm")) {
    Write-Host "Error: npm is not installed." -ForegroundColor Red
    exit 1
}
$npmVersion = npm --version
Write-Host "[OK] npm: $npmVersion" -ForegroundColor Green

# Check for Visual Studio Build Tools
$vsWhere = "${env:ProgramFiles(x86)}\Microsoft Visual Studio\Installer\vswhere.exe"
$hasBuildTools = $false

if (Test-Path $vsWhere) {
    $vsInstalls = & $vsWhere -products * -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath 2>$null
    if ($vsInstalls) {
        $hasBuildTools = $true
    }
}

if (-not $hasBuildTools) {
    Write-Host "Error: Visual Studio Build Tools not found." -ForegroundColor Red
    Write-Host "Please run: .\scripts\install-deps-windows.ps1" -ForegroundColor Red
    Write-Host "Or install Visual Studio Build Tools from:" -ForegroundColor Red
    Write-Host "  https://visualstudio.microsoft.com/visual-cpp-build-tools/" -ForegroundColor Red
    exit 1
}
Write-Host "[OK] Visual Studio Build Tools" -ForegroundColor Green

# Install Tauri CLI if not present
$tauriInstalled = $false
try {
    $null = cargo tauri --version 2>$null
    $tauriInstalled = $true
} catch {
    $tauriInstalled = $false
}

if (-not $tauriInstalled) {
    Write-Host "Installing Tauri CLI..." -ForegroundColor Yellow
    cargo install tauri-cli
}
Write-Host "[OK] Tauri CLI installed" -ForegroundColor Green

# Get script directory and project root
$ScriptDir = Split-Path -Parent $MyInvocation.MyCommand.Path
$ProjectRoot = Split-Path -Parent $ScriptDir
Set-Location $ProjectRoot

Write-Host ""
Write-Host "=== Installing frontend dependencies ===" -ForegroundColor Cyan
Set-Location src
npm install

Write-Host ""
Write-Host "=== Building frontend ===" -ForegroundColor Cyan
npm run build
Set-Location ..

Write-Host ""
Write-Host "=== Building Tauri application ===" -ForegroundColor Cyan
Set-Location src-tauri
cargo tauri build

Write-Host ""
Write-Host "=== Build Complete ===" -ForegroundColor Green
Write-Host ""
Write-Host "Build artifacts location:"
Write-Host "  - Executable: src-tauri\target\release\Print Cloud Client.exe"
Write-Host "  - MSI Installer: src-tauri\target\release\bundle\msi\"
Write-Host "  - NSIS Installer: src-tauri\target\release\bundle\nsis\"
Write-Host ""

# Copy to release folder for consistency
Set-Location $ProjectRoot
if (-not (Test-Path "release")) {
    New-Item -ItemType Directory -Path "release" | Out-Null
}

$exePath = "src-tauri\target\release\Print Cloud Client.exe"
if (Test-Path $exePath) {
    Copy-Item $exePath -Destination "release\" -Force
    Write-Host "Executable copied to: release\Print Cloud Client.exe" -ForegroundColor Green
}

# Also copy the MSI if it exists
$msiPath = Get-ChildItem -Path "src-tauri\target\release\bundle\msi\*.msi" -ErrorAction SilentlyContinue | Select-Object -First 1
if ($msiPath) {
    Copy-Item $msiPath.FullName -Destination "release\" -Force
    Write-Host "MSI copied to: release\$($msiPath.Name)" -ForegroundColor Green
}
