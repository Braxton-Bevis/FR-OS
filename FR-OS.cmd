@echo off
setlocal
pushd "%~dp0"
if not "%~1"=="" (
    set "FROS_SOURCE=%~f1"
    set "WSLENV=%WSLENV%:FROS_SOURCE/p"
)
call fros\desktop.cmd DEMO
if errorlevel 1 pause
popd
