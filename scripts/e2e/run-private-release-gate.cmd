@echo off
setlocal
title ADH - Private release gate
pushd "%~dp0" >nul
if errorlevel 1 (
  echo Could not enter the gate directory: %~dp0
  pause
  exit /b 1
)
powershell.exe -NoProfile -ExecutionPolicy Bypass -File ".\windows-private-release-gate.ps1" %*
set "result=%ERRORLEVEL%"
popd
echo.
if not "%result%"=="0" echo Private release gate failed.
pause
exit /b %result%
