@echo off
rem Double-click: sign the Nortex Cat extension for Firefox (opens a window for the keys).
powershell -NoProfile -ExecutionPolicy Bypass -File "%~dp0sign-firefox.ps1"
pause
