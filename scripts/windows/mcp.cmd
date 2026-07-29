@echo off
"%LOCALAPPDATA%\Programs\ADH\payload\adh.exe" mcp %*
exit /b %ERRORLEVEL%
