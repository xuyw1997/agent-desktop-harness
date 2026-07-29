@echo off
"%LOCALAPPDATA%\Programs\ADH\payload\adh.exe" doctor --json
if errorlevel 1 exit /b %ERRORLEVEL%
"%LOCALAPPDATA%\Programs\ADH\payload\adh.exe" status --json
exit /b %ERRORLEVEL%
