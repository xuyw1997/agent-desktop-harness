@echo off
powershell.exe -NoProfile -ExecutionPolicy Bypass -File "%~dp0repl.ps1" %*
exit /b %ERRORLEVEL%
