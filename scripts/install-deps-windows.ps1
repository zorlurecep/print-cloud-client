#Requires -Version 5.1
$ErrorActionPreference = "Stop"

Write-Host "=== Print Cloud Client - Windows Dependencies Installer ===" -ForegroundColor Cyan
Write-Host ""

# Check if running on Windows
if ($env:OS -ne "Windows_NT") {
    Write-Host "Error: This script must be run on Windows" -ForegroundColor Red
    exit 1
}

# Check if running as Administrator (recommended for some installations)
$isAdmin = ([Security.Principal.WindowsPrincipal] [Security.Principal.WindowsIdentity]::GetCurrent()).IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)
if (-not $isAdmin) {
    Write-Host "Note: Running without Administrator privileges. Some installations may require elevation." -ForegroundColor Yellow
    Write-Host ""
}

Write-Host "This script will install the following dependencies:"
Write-Host "  - Visual Studio Build Tools (C++ build tools)"
Write-Host "  - Node.js"
Write-Host "  - Rust (via rustup)"
Write-Host "  - Tauri CLI"
Write-Host "  - WebView2 (usually pre-installed on Windows 10/11)"
Write-Host ""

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

# Function to refresh environment variables
function Update-Environment {
    $env:Path = [System.Environment]::GetEnvironmentVariable("Path", "Machine") + ";" + [System.Environment]::GetEnvironmentVariable("Path", "User")
}

# Check for winget (Windows Package Manager)
$hasWinget = Test-Command "winget"
if (-not $hasWinget) {
    Write-Host "Warning: winget not found. You may need to install dependencies manually." -ForegroundColor Yellow
    Write-Host "winget comes pre-installed on Windows 11 and Windows 10 (version 1809+)." -ForegroundColor Yellow
    Write-Host ""
}

# Check/Install Visual Studio Build Tools
Write-Host "Checking Visual Studio Build Tools..." -ForegroundColor Yellow
$vsWhere = "${env:ProgramFiles(x86)}\Microsoft Visual Studio\Installer\vswhere.exe"
$hasBuildTools = $false

if (Test-Path $vsWhere) {
    $vsInstalls = & $vsWhere -products * -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath 2>$null
    if ($vsInstalls) {
        $hasBuildTools = $true
    }
}

if (-not $hasBuildTools) {
    Write-Host "Visual Studio Build Tools not found." -ForegroundColor Yellow
    if ($hasWinget) {
        Write-Host "Installing Visual Studio Build Tools via winget..." -ForegroundColor Yellow
        winget install Microsoft.VisualStudio.2022.BuildTools --override "--wait --passive --add Microsoft.VisualStudio.Workload.VCTools --includeRecommended"
    } else {
        Write-Host "Please install Visual Studio Build Tools manually:" -ForegroundColor Red
        Write-Host "  1. Download from: https://visualstudio.microsoft.com/visual-cpp-build-tools/" -ForegroundColor Red
        Write-Host "  2. Select 'Desktop development with C++' workload" -ForegroundColor Red
        Write-Host ""
        Read-Host "Press Enter after installing Build Tools to continue..."
    }
}
Write-Host "[OK] Visual Studio Build Tools" -ForegroundColor Green

# Check/Install Node.js
Write-Host "Checking Node.js..." -ForegroundColor Yellow
if (-not (Test-Command "node")) {
    Write-Host "Node.js not found. Installing..." -ForegroundColor Yellow
    if ($hasWinget) {
        winget install OpenJS.NodeJS.LTS
        Update-Environment
    } else {
        Write-Host "Please install Node.js manually from: https://nodejs.org/" -ForegroundColor Red
        Read-Host "Press Enter after installing Node.js to continue..."
        Update-Environment
    }
}

if (Test-Command "node") {
    $nodeVersion = node --version
    Write-Host "[OK] Node.js: $nodeVersion" -ForegroundColor Green
} else {
    Write-Host "Error: Node.js installation failed" -ForegroundColor Red
    exit 1
}

if (Test-Command "npm") {
    $npmVersion = npm --version
    Write-Host "[OK] npm: $npmVersion" -ForegroundColor Green
} else {
    Write-Host "Error: npm not found" -ForegroundColor Red
    exit 1
}

# Check/Install Rust
Write-Host "Checking Rust..." -ForegroundColor Yellow
if (-not (Test-Command "cargo")) {
    Write-Host "Rust not found. Installing via rustup..." -ForegroundColor Yellow

    # Download and run rustup-init
    $rustupInit = "$env:TEMP\rustup-init.exe"
    Invoke-WebRequest -Uri "https://win.rustup.rs/x86_64" -OutFile $rustupInit

    # Run rustup-init with default options
    Start-Process -FilePath $rustupInit -ArgumentList "-y" -Wait -NoNewWindow
    Remove-Item $rustupInit -Force

    # Add cargo to PATH for current session
    $env:Path = "$env:USERPROFILE\.cargo\bin;$env:Path"
    Update-Environment
}

if (Test-Command "rustc") {
    $rustVersion = rustc --version
    Write-Host "[OK] Rust: $rustVersion" -ForegroundColor Green
} else {
    Write-Host "Error: Rust installation failed" -ForegroundColor Red
    Write-Host "Please install manually from: https://rustup.rs/" -ForegroundColor Red
    exit 1
}

# Check WebView2
Write-Host "Checking WebView2..." -ForegroundColor Yellow
$webView2Key = "HKLM:\SOFTWARE\WOW6432Node\Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}"
$webView2Installed = Test-Path $webView2Key

if (-not $webView2Installed) {
    # Try alternative registry location
    $webView2Key = "HKLM:\SOFTWARE\Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}"
    $webView2Installed = Test-Path $webView2Key
}

if ($webView2Installed) {
    Write-Host "[OK] WebView2 Runtime installed" -ForegroundColor Green
} else {
    Write-Host "WebView2 Runtime not found." -ForegroundColor Yellow
    Write-Host "WebView2 is usually pre-installed on Windows 10/11." -ForegroundColor Yellow
    Write-Host "If needed, download from: https://developer.microsoft.com/en-us/microsoft-edge/webview2/" -ForegroundColor Yellow
    Write-Host ""
}

# Install Tauri CLI
Write-Host "Checking Tauri CLI..." -ForegroundColor Yellow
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

Write-Host ""
Write-Host "=== All dependencies installed successfully ===" -ForegroundColor Green
Write-Host ""
Write-Host "You can now build the application:"
Write-Host "  .\scripts\build-windows.ps1"
Write-Host ""
Write-Host "Or run in development mode:"
Write-Host "  cd src; npm install; npm run build; cd .."
Write-Host "  cd src-tauri; cargo tauri dev"
Write-Host ""
