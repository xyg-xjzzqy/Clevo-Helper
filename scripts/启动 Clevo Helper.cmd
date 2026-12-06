@echo off
setlocal
title Clevo Helper
set "EXE=%~dp0..\target\release\clevo-app.exe"
if not exist "%EXE%" set "EXE=%~dp0..\target\rel2\release\clevo-app.exe"
if not exist "%EXE%" (
  echo [x] 未找到 Release 构建：%EXE%
  echo     请先运行： cargo build --release -p clevo-app
  pause
  exit /b 1
)
rem 用 explorer.exe 代启：父进程变成资源管理器，面板就不会被调用方的
rem 作业对象（终端、自动化宿主）连带杀掉；提权清单由系统静默处理。
explorer.exe "%EXE%"
endlocal
