#Requires -Version 5.1
$ErrorActionPreference = "Stop"

Write-Host "=== Print Cloud Client - Windows Run Script ===" -ForegroundColor Cyan
Write-Host ""

# Default values
$BuildType    = "release"
$LogLevel     = "info"
$NoBundle     = $true
$ForceRebuild = $false
$RunTests     = $false

# Parse command line arguments
$i = 0
while ($i -lt $args.Count) {
    $arg = $args[$i]

    switch -Regex ($arg) {
        "^(-d|--debug)$" {
            $BuildType = "debug"
            if (($i + 1 -lt $args.Count) -and ($args[$i + 1] -match "^(trace|debug|info|warn|error)$")) {
                $LogLevel = $args[$i + 1]; $i++
            }
            break
        }
        "^(-r|--release)$" {
            $BuildType = "release"
            if (($i + 1 -lt $args.Count) -and ($args[$i + 1] -match "^(trace|debug|info|warn|error)$")) {
                $LogLevel = $args[$i + 1]; $i++
            }
            break
        }
        "^(-l|--log)$" {
            if ($i + 1 -lt $args.Count) { $LogLevel = $args[$i + 1]; $i++ }
            break
        }
        "^(-b|--bundle)$"  { $NoBundle = $false; break }
        "^(--rebuild)$"    { $ForceRebuild = $true; break }
        "^(-t|--test)$"    { $RunTests = $true; break }
        "^(-h|--help)$" {
            Write-Host "Usage: .\run-windows.ps1 [OPTIONS]"
            Write-Host ""
            Write-Host "Options:"
            Write-Host "  -d, --debug [LEVEL]     Build and run in debug mode (foreground)"
            Write-Host "  -r, --release [LEVEL]   Build and run in release mode (background tray)"
            Write-Host "  -l, --log LEVEL         Set log level (trace, debug, info, warn, error)"
            Write-Host "  -b, --bundle            Create installer bundle before running"
            Write-Host "  --rebuild               Force rebuild before running"
            Write-Host "  -t, --test              Run tests before building"
            Write-Host "  -h, --help              Show this help message"
            Write-Host ""
            Write-Host "Examples:"
            Write-Host "  .\run-windows.ps1 -d                   # Debug build, run in foreground"
            Write-Host "  .\run-windows.ps1 -d debug             # Debug build with debug logs"
            Write-Host "  .\run-windows.ps1 -r                   # Release build, run in tray"
            Write-Host "  .\run-windows.ps1 --rebuild -d         # Force rebuild then run debug"
            exit 0
        }
        "^(trace|debug|info|warn|error)$" { $LogLevel = $arg; break }
        default {
            Write-Host "Unknown option: $arg" -ForegroundColor Red
            Write-Host "Use -h or --help for usage information" -ForegroundColor Red
            exit 1
        }
    }

    $i++
}

# Validate log level
if ($LogLevel -notmatch "^(trace|debug|info|warn|error)$") {
    Write-Host "Invalid log level: $LogLevel" -ForegroundColor Red
    exit 1
}

Write-Host "Build Type: $BuildType" -ForegroundColor Green
Write-Host "Log Level:  $LogLevel" -ForegroundColor Green
$BundleStatus = 'disabled'
if (-not $NoBundle) { $BundleStatus = 'enabled' }
Write-Host "Bundling:   $BundleStatus" -ForegroundColor Green
Write-Host ""

# Check if running on Windows
if ($env:OS -ne "Windows_NT") {
    Write-Host "Error: This script must be run on Windows" -ForegroundColor Red
    exit 1
}

# Resolve paths
$ScriptDir   = Split-Path -Parent $MyInvocation.MyCommand.Path
$ProjectRoot = Split-Path -Parent $ScriptDir
Set-Location $ProjectRoot

# Run tests if requested
if ($RunTests) {
    Write-Host "=== Running tests ===" -ForegroundColor Cyan
    Push-Location src-tauri
    cargo test
    Pop-Location
    Write-Host "[OK] All tests passed" -ForegroundColor Green
    Write-Host ""
}

# Check if binary exists
$BinaryPath = "$ProjectRoot\src-tauri\target\$BuildType\print-cloud-client.exe"

if (-not (Test-Path $BinaryPath)) {
    Write-Host "Binary not found — building first..." -ForegroundColor Yellow
    $NeedsBuild = $true
} elseif ($ForceRebuild) {
    Write-Host "Forcing rebuild..." -ForegroundColor Yellow
    $NeedsBuild = $true
} else {
    Write-Host "Using existing binary" -ForegroundColor Green
    $NeedsBuild = $false
}

if ($NeedsBuild) {
    $BuildFlags = @()
    if ($BuildType -eq "debug") { $BuildFlags += "-d" }
    if (-not $NoBundle)         { $BuildFlags += "-b" }

    Write-Host ""
    Write-Host "=== Building application ===" -ForegroundColor Cyan
    & "$ScriptDir\build-windows.ps1" @BuildFlags
}

Write-Host ""
Write-Host "=== Starting application ===" -ForegroundColor Cyan

# Debug mode: run in the foreground so output is visible in the terminal.
# Release mode: run in the background (app lives in the system tray after login).
#   Log output goes to the rolling log file — open it separately if needed.
if ($BuildType -eq "debug") {
    Write-Host "Running debug binary in foreground..." -ForegroundColor Green
    & $BinaryPath --verbosity $LogLevel
} else {
    $LogDir = "$env:APPDATA\com.printcloud.client\logs"
    Write-Host "Running release binary in background (system tray)..." -ForegroundColor Green
    Write-Host "Logs: $LogDir"
    Start-Process -FilePath $BinaryPath -ArgumentList "--verbosity", $LogLevel
}
