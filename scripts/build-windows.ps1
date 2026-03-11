#Requires -Version 5.1
$ErrorActionPreference = "Stop"

Write-Host "=== Print Cloud Client - Windows Build Script ===" -ForegroundColor Cyan
Write-Host ""

# Parse command line arguments
$BuildType = "release"
$NoBundle  = $true
$RunTests  = $false

$i = 0
while ($i -lt $args.Count) {
    $arg = $args[$i]

    switch -Regex ($arg) {
        "^(-d|--debug)$"   { $BuildType = "debug" }
        "^(-r|--release)$" { $BuildType = "release" }
        "^(-b|--bundle)$"  { $NoBundle = $false }
        "^(-t|--test)$"    { $RunTests = $true }
        "^(-h|--help)$" {
            Write-Host "Usage: .\build-windows.ps1 [OPTIONS]"
            Write-Host ""
            Write-Host "Options:"
            Write-Host "  -d, --debug      Build in debug mode"
            Write-Host "  -r, --release    Build in release mode (default)"
            Write-Host "  -b, --bundle     Create installer bundle (default: disabled)"
            Write-Host "  -t, --test       Run tests before building"
            Write-Host "  -h, --help       Show this help message"
            Write-Host ""
            Write-Host "Examples:"
            Write-Host "  .\build-windows.ps1              # Release build"
            Write-Host "  .\build-windows.ps1 -d           # Debug build"
            Write-Host "  .\build-windows.ps1 -b           # Release build with installer"
            Write-Host "  .\build-windows.ps1 -d -b        # Debug build with installer"
            Write-Host "  .\build-windows.ps1 -t           # Run tests then release build"
            exit 0
        }
        default {
            Write-Host "Unknown option: $arg" -ForegroundColor Red
            Write-Host "Usage: .\build-windows.ps1 [-d|--debug] [-r|--release] [-b|--bundle] [-t|--test] [-h|--help]" -ForegroundColor Red
            exit 1
        }
    }

    $i++
}

Write-Host "Build Type: $BuildType" -ForegroundColor Green
Write-Host "Bundling:   $(if ($NoBundle) { 'disabled' } else { 'enabled' })" -ForegroundColor Green
Write-Host "Tests:      $(if ($RunTests) { 'enabled' } else { 'disabled' })" -ForegroundColor Green
Write-Host ""

# Check if running on Windows
if ($env:OS -ne "Windows_NT") {
    Write-Host "Error: This script must be run on Windows" -ForegroundColor Red
    exit 1
}

# Helper: check if a command exists
function Test-Command {
    param([string]$Command)
    return [bool](Get-Command $Command -ErrorAction SilentlyContinue)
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
Write-Host "[OK] Rust: $(rustc --version)" -ForegroundColor Green

# Check for Node.js
if (-not (Test-Command "node")) {
    Write-Host "Error: Node.js is not installed." -ForegroundColor Red
    Write-Host "Please install Node.js from https://nodejs.org/" -ForegroundColor Red
    Write-Host "Or run: .\scripts\install-deps-windows.ps1" -ForegroundColor Red
    exit 1
}
Write-Host "[OK] Node.js: $(node --version)" -ForegroundColor Green

# Check for npm
if (-not (Test-Command "npm")) {
    Write-Host "Error: npm is not installed." -ForegroundColor Red
    exit 1
}
Write-Host "[OK] npm: $(npm --version)" -ForegroundColor Green

# Check for Visual Studio Build Tools
$vsWhere = "${env:ProgramFiles(x86)}\Microsoft Visual Studio\Installer\vswhere.exe"
if (Test-Path $vsWhere) {
    $vsInstalls = & $vsWhere -products * -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath 2>$null
    if (-not $vsInstalls) {
        Write-Host "Error: Visual Studio Build Tools not found." -ForegroundColor Red
        Write-Host "Run: .\scripts\install-deps-windows.ps1" -ForegroundColor Red
        exit 1
    }
} else {
    Write-Host "Error: Visual Studio installer not found." -ForegroundColor Red
    Write-Host "Run: .\scripts\install-deps-windows.ps1" -ForegroundColor Red
    exit 1
}
Write-Host "[OK] Visual Studio Build Tools" -ForegroundColor Green

# Check for Tauri CLI
$tauriInstalled = $null -ne (cargo tauri --version 2>$null)
if (-not $tauriInstalled) {
    Write-Host "Installing Tauri CLI..." -ForegroundColor Yellow
    cargo install tauri-cli
}
Write-Host "[OK] Tauri CLI" -ForegroundColor Green

# Resolve paths
$ScriptDir   = Split-Path -Parent $MyInvocation.MyCommand.Path
$ProjectRoot = Split-Path -Parent $ScriptDir
Set-Location $ProjectRoot

# Run tests if requested
if ($RunTests) {
    Write-Host ""
    Write-Host "=== Running tests ===" -ForegroundColor Cyan
    Push-Location src-tauri
    cargo test
    Pop-Location
    Write-Host "[OK] All tests passed" -ForegroundColor Green
}

# Install and build frontend
Write-Host ""
Write-Host "=== Installing frontend dependencies ===" -ForegroundColor Cyan
Set-Location src
npm install

Write-Host ""
Write-Host "=== Building frontend ===" -ForegroundColor Cyan
npm run build
Set-Location $ProjectRoot

# Build Tauri app
# cargo tauri build must run from src-tauri/ (where Cargo.toml lives).
# Tauri's cargo plugin runs beforeBuildCommand from the project root automatically.
Write-Host ""
Write-Host "=== Building Tauri application ===" -ForegroundColor Cyan
Push-Location src-tauri

$BuildArgs = @()
if ($BuildType -eq "debug") { $BuildArgs += "--debug" }
if ($NoBundle)              { $BuildArgs += "--no-bundle" }
else                        { $BuildArgs += "--bundles"; $BuildArgs += "msi,nsis" }

cargo tauri build @BuildArgs
Pop-Location

Write-Host ""
Write-Host "=== Build Complete ===" -ForegroundColor Green
Write-Host ""

if ($NoBundle) {
    Write-Host "Binary location:"
    if ($BuildType -eq "debug") {
        Write-Host "  $ProjectRoot\src-tauri\target\debug\print-cloud-client.exe"
    } else {
        Write-Host "  $ProjectRoot\src-tauri\target\release\print-cloud-client.exe"
    }
} else {
    Write-Host "Build artifacts:"
    if ($BuildType -eq "debug") {
        Write-Host "  Executable: $ProjectRoot\src-tauri\target\debug\print-cloud-client.exe"
    } else {
        Write-Host "  Executable:      $ProjectRoot\src-tauri\target\release\print-cloud-client.exe"
        Write-Host "  MSI Installer:   $ProjectRoot\src-tauri\target\release\bundle\msi\"
        Write-Host "  NSIS Installer:  $ProjectRoot\src-tauri\target\release\bundle\nsis\"
    }
}
