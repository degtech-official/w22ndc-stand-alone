@echo off
setlocal EnableExtensions DisableDelayedExpansion
chcp 65001 >nul
set "ARCHIVE="
if not "%~1"=="" set "ARCHIVE=%~f1"
pushd "%~dp0native" || exit /b 1
set "PATH=%USERPROFILE%\.cargo\bin;%PATH%"
set "CARGO_TARGET_DIR=%CD%\target"
if not defined CARGO_BUILD_JOBS set "CARGO_BUILD_JOBS=2"
where.exe cargo >nul 2>nul
if errorlevel 1 goto :missing
cargo build --release --locked --workspace
if errorlevel 1 goto :failed
if defined ARCHIVE (
    "%CARGO_TARGET_DIR%\release\w22-pack.exe" with-core "%ARCHIVE%"
) else (
    "%CARGO_TARGET_DIR%\release\w22-pack.exe" local
)
if errorlevel 1 goto :failed
popd
if not defined CI if not defined W22_NONINTERACTIVE start "" explorer.exe "%~dp0out"
exit /b 0

:missing
echo Для сборки нужны Rust для Windows x64 MSVC, компилятор C++ и Windows SDK.
echo Инструкции см. в README.md. Готовая игра уже содержит все компоненты.
:failed
popd
if not defined CI if not defined W22_NONINTERACTIVE pause
exit /b 1
