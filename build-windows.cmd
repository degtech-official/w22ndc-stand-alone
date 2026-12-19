@echo off
setlocal
cd /d "%~dp0"
if errorlevel 1 goto failed
title W22NDC - Windows client
echo Building the W22NDC desktop client...
if /I not "%PROCESSOR_ARCHITECTURE%"=="AMD64" if /I not "%PROCESSOR_ARCHITEW6432%"=="AMD64" (
  echo This script targets Windows x64.
  goto failed
)
set "NODEDIR=%CD%\.cache\node-v24.22.3-win-x64"
set "PATH=%NODEDIR%;%PATH%"
node -e "process.exit(process.arch==='x64' && Number(process.versions.node.split('.')[0])>=24?0:1)" >nul 2>nul
if not errorlevel 1 goto nodeok
echo Fetching the portable Node.js runtime...
if not exist ".cache" mkdir ".cache"
curl.exe --fail --location --retry 3 --silent --show-error https://nodejs.org/dist/v24.22.3/node-v24.22.3-win-x64.zip --output ".cache\node-win.zip"
if errorlevel 1 goto failed
powershell.exe -NoProfile -NonInteractive -Command "if ((Get-FileHash -LiteralPath '.cache\node-win.zip' -Algorithm SHA256).Hash -ne 'e612af99f626ab415ea225af6bce5c971feb448cb5cae250bb1c3fa50c5f7d9f') {exit 1}"
if errorlevel 1 goto failed
tar.exe -xf ".cache\node-win.zip" -C ".cache"
if errorlevel 1 goto failed
:nodeok
node tools/bootstrap.mjs
if errorlevel 1 goto failed
if not defined CI if not defined W22NDC_NO_OPEN start "" explorer.exe "%CD%\out"
exit /b 0
:failed
echo Build failed. See the error above.
if not defined CI if not defined W22NDC_NO_OPEN pause
exit /b 1
