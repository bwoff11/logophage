@echo off
setlocal
cd /d "%~dp0"
if /i "%~1"=="--rebuild" goto build
if exist "bin\logophage.exe" goto ready
if exist "target\release\logophage.exe" goto install
:build
cargo build --release --locked -p logophage
if errorlevel 1 goto failed
:install
if not exist "bin" mkdir "bin"
copy /y "target\release\logophage.exe" "bin\logophage.exe" >nul || goto failed
:ready
start "" "%~dp0bin\logophage.exe"
exit /b
:failed
echo Could not start Logophage. Close any running copy. Put logophage.exe in bin or install Rust to build this checkout.
pause
exit /b 1
