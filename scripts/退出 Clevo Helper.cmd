@echo off
setlocal
title 退出 Clevo Helper
net session >nul 2>&1
if errorlevel 1 (
  powershell -NoProfile -Command "Start-Process -FilePath '%~f0' -Verb RunAs"
  exit /b
)
taskkill /F /IM clevo-app.exe >nul 2>&1
if errorlevel 1 (echo 没有正在运行的实例。) else (echo 已退出 Clevo Helper。)
timeout /t 2 >nul
endlocal
