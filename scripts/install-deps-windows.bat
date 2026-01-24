@echo off
REM Print Cloud Client - Windows Dependencies Installer
REM This batch file runs the PowerShell installation script

echo === Print Cloud Client - Windows Dependencies Installer ===
echo.

REM Check if PowerShell is available
where powershell >nul 2>&1
if %ERRORLEVEL% NEQ 0 (
    echo Error: PowerShell is required but not found.
    echo Please install PowerShell or run the .ps1 script directly.
    pause
    exit /b 1
)

REM Get the directory where this script is located
set "SCRIPT_DIR=%~dp0"

REM Run the PowerShell script with execution policy bypass
powershell -ExecutionPolicy Bypass -File "%SCRIPT_DIR%install-deps-windows.ps1"

if %ERRORLEVEL% NEQ 0 (
    echo.
    echo Installation failed with error code %ERRORLEVEL%
    pause
    exit /b %ERRORLEVEL%
)

pause
