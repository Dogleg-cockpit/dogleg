@echo off
if exist "%~dp0Dogleg.exe" (
  start "" "%~dp0Dogleg.exe"
  exit /b
)
powershell.exe -NoProfile -ExecutionPolicy Bypass -File "%~dp0Start.ps1" -Live
if errorlevel 1 pause
