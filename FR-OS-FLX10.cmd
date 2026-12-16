@echo off
setlocal
pushd "%~dp0"
call fros\desktop.cmd FLX10
if errorlevel 1 pause
popd
