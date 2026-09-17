@echo off
setlocal
powershell.exe -NoProfile -ExecutionPolicy Bypass -File "%~dp0uninstall-local.ps1" %*
set "ADH_UNINSTALL_EXIT=%ERRORLEVEL%"
echo.
if not "%ADH_UNINSTALL_EXIT%"=="0" echo Uninstall did not complete. Read the error above before reinstalling.
pause
exit /b %ADH_UNINSTALL_EXIT%
