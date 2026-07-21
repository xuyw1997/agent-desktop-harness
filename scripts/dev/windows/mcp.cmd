@echo off
powershell.exe -NoProfile -ExecutionPolicy Bypass -File "%~dp0dev.ps1" -Action mcp %*
exit /b %ERRORLEVEL%
