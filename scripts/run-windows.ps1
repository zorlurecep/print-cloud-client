#Requires -Version 5.1
$ErrorActionPreference = "Stop"

Write-Host "=== Print Cloud Client - Windows Run Script ===" -ForegroundColor Cyan
Write-Host ""

# Default values
$BuildType = "release"
$LogLevel = "info"
$NoBundle = $true
$ForceRebuild = $false

# Parse command line arguments
$i = 0
while ($i -lt $args.Count) {
    $arg = $args[$i]

    switch -Regex ($arg) {
        "^(-d|--debug)$" {
            $BuildType = "debug"
            # Check if next argument is a log level (not starting with -)
            if (($i + 1 -lt $args.Count) -and ($args[$i + 1] -notmatch "^-")) {
                $nextArg = $args[$i + 1]
                if ($nextArg -match "^(trace|debug|info|warn|error)$") {
                    $LogLevel = $nextArg
                    $i++
                }
            }
            break
        }
        "^(-r|--release)$" {
            $BuildType = "release"
            # Check if next argument is a log level
            if (($i + 1 -lt $args.Count) -and ($args[$i + 1] -notmatch "^-")) {
                $nextArg = $args[$i + 1]
                if ($nextArg -match "^(trace|debug|info|warn|error)$") {
                    $LogLevel = $nextArg
                    $i++
                }
            }
            break
        }
        "^(-l|--log)$" {
            if (($i + 1 -lt $args.Count) -and ($args[$i + 1] -notmatch "^-")) {
                $LogLevel = $args[$i + 1]
                $i++
            }
            break
        }
        "^(-b|--bundle)$" {
            $NoBundle = $false
            break
        }
        "^(--rebuild)$" {
            $ForceRebuild = $true
            break
        }
        "^(-h|--help)$" {
            Write-Host "Usage: .\run-windows.ps1 [OPTIONS]"
            Write-Host ""
            Write-Host "Options:"
            Write-Host "  -d, --debug [LEVEL]     Run in debug mode (default log level: info)"
            Write-Host "  -r, --release [LEVEL]   Run in release mode (default log level: info)"
            Write-Host "  -l, --log LEVEL         Set log level (trace, debug, info, warn, error)"
            Write-Host "  -b, --bundle            Create app bundle/installers (default: disabled)"
            Write-Host "  --rebuild               Force rebuild before running"
            Write-Host "  -h, --help              Show this help message"
            Write-Host ""
            Write-Host "Examples:"
            Write-Host "  .\run-windows.ps1                      # Run existing binary (fastest)"
            Write-Host "  .\run-windows.ps1 -d                   # Run debug mode"
            Write-Host "  .\run-windows.ps1 -d trace             # Debug with trace logs"
            Write-Host "  .\run-windows.ps1 --rebuild            # Force rebuild then run"
            Write-Host "  .\run-windows.ps1 -d -b trace          # Debug with bundle and trace logs"
            exit 0
        }
        "^(trace|debug|info|warn|error)$" {
            $LogLevel = $arg
            break
        }
        default {
            Write-Host "Unknown option or invalid log level: $arg" -ForegroundColor Red
            Write-Host "Use -h or --help for usage information" -ForegroundColor Red
            exit 1
        }
    }

    $i++
}

# Validate log level
if ($LogLevel -notmatch "^(trace|debug|info|warn|error)$") {
    Write-Host "Invalid log level: $LogLevel" -ForegroundColor Red
    Write-Host "Valid levels: trace, debug, info, warn, error" -ForegroundColor Red
    exit 1
}

Write-Host "Build Type: $BuildType" -ForegroundColor Green
Write-Host "Log Level: $LogLevel" -ForegroundColor Green
if ($NoBundle) {
    Write-Host "Bundling: disabled (default)" -ForegroundColor Green
} else {
    Write-Host "Bundling: enabled" -ForegroundColor Green
}
Write-Host ""

# Check if running on Windows
if ($env:OS -ne "Windows_NT") {
    Write-Host "Error: This script must be run on Windows" -ForegroundColor Red
    exit 1
}

# Get script directory and project root
$ScriptDir = Split-Path -Parent $MyInvocation.MyCommand.Path
$ProjectRoot = Split-Path -Parent $ScriptDir
Set-Location $ProjectRoot

# Check if binary exists
$BinaryPath = "src-tauri\target\$BuildType\Print Cloud Client.exe"
$NeedsBuild = $false

if (-not (Test-Path $BinaryPath)) {
    $NeedsBuild = $true
    Write-Host "Binary not found. Building..." -ForegroundColor Yellow
} elseif ($ForceRebuild) {
    $NeedsBuild = $true
    Write-Host "Forcing rebuild..." -ForegroundColor Yellow
} else {
    Write-Host "Using existing binary" -ForegroundColor Green
}

if ($NeedsBuild) {
    $BuildFlags = @()
    if ($BuildType -eq "debug") { $BuildFlags += "-d" }
    if ($NoBundle -eq $false) { $BuildFlags += "-b" }

    Write-Host "=== Building application ===" -ForegroundColor Cyan
    & ".\scripts\build-windows.ps1" @BuildFlags
}

Write-Host ""
Write-Host "=== Starting application ===" -ForegroundColor Cyan

$env:RUST_LOG = $LogLevel

if ($BuildType -eq "debug") {
    Push-Location src-tauri
    cargo tauri dev
    Pop-Location
} else {
    # For release builds, run the built executable
    $exePath = "src-tauri\target\release\Print Cloud Client.exe"
    if (Test-Path $exePath) {
        Write-Host "Launching release executable..." -ForegroundColor Green
        & $exePath
    } else {
        Write-Host "Release executable not found. Running tauri dev..." -ForegroundColor Yellow
        Push-Location src-tauri
        cargo tauri dev
        Pop-Location
    }
}
