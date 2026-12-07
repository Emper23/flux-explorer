@echo off
chcp 65001 >nul
set "PATH=%USERPROFILE%\.cargo\bin;%PATH%"
set "APP=%~dp0src-tauri\target\flux-0.8.0\release\FluxExplorer.exe"
if exist "%APP%" goto launch
set "APP=%~dp0src-tauri\target\release\FluxExplorer.exe"
if exist "%APP%" goto launch
pushd "%~dp0src-tauri"
cargo tauri build --no-bundle --ci
if errorlevel 1 (
    popd
    pause
    exit /b 1
)
popd
:launch
if not exist "%APP%" exit /b 1
start "" "%APP%"
