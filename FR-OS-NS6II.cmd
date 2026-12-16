@echo off
setlocal
pushd "%~dp0"
call fros\desktop.cmd NS6II
if errorlevel 1 pause
popd
