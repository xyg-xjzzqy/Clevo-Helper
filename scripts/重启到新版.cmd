@echo off
setlocal
title 重启 Clevo Helper 到新版

net session >nul 2>&1
if errorlevel 1 (
  powershell -NoProfile -Command "Start-Process -FilePath '%~f0' -Verb RunAs"
  exit /b
)

rem 安装目录：按自己的习惯改这一行（脚本只做 备份 -> 复制 -> 用 explorer 代启）
set "INSTALL_DIR=C:\Program Files\ClevoControlPanel-v2.0.1"
set "DST=%INSTALL_DIR%\clevo-app.exe"
set "SRC=%~dp0..\target\release\clevo-app.exe"
if not exist "%SRC%" set "SRC=%~dp0..\target\rel2\release\clevo-app.exe"

if not exist "%SRC%" (
  echo [x] 未找到新构建：%SRC%
  echo     请先运行： cargo build --release -p clevo-app
  pause
  exit /b 1
)

echo [1/5] 结束正在运行的面板...
taskkill /F /IM clevo-app.exe >nul 2>&1
timeout /t 2 >nul

echo [2/5] 备份旧程序...
if exist "%DST%.bak" del /f /q "%DST%.bak" >nul 2>&1
if exist "%DST%" move /y "%DST%" "%DST%.bak" >nul 2>&1

echo [3/5] 部署新程序...
copy /y "%SRC%" "%DST%" >nul
if errorlevel 1 (
  echo [x] 复制失败，请确认没有其他进程占用。
  pause
  exit /b 1
)

echo [4/5] 清理旧的注册表自启项（提权程序在登录时会静默失败）...
reg delete "HKCU\Software\Microsoft\Windows\CurrentVersion\Run" /v ClevoControlPanel /f >nul 2>&1

echo [5/5] 启动新版面板（吸附在屏幕右下角）...
rem 关键：用 explorer.exe 代启，让面板的父进程变成资源管理器，
rem 而不是本脚本/终端。否则面板会落在调用方的作业对象里，
rem 那个终端或自动化宿主一关闭，Windows 会连带杀掉整个作业树。
explorer.exe "%DST%"

echo.
echo 完成：%DST%
echo 开机自启请在设置页打开「登录时启动」，应用会注册最高权限的计划任务
echo （在电池供电时同样生效，且不会弹 UAC）。
echo 托盘图标单击可开合面板，右键菜单可切模式或退出。
timeout /t 6 >nul
endlocal
