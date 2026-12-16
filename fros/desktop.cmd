@echo off
setlocal
pushd "%~dp0.."
set "model=%~1"
for %%A in (fros\DemoWindow.cs) do set "client=%%~zA"
for %%A in (fros\Speaker.cs) do set "client=%client%-%%~zA"
for %%B in (fros\WindowsMidi.cs) do set "out=%LOCALAPPDATA%\FR-OS\Desktop-%client%-%%~zB"
if not exist "%out%" mkdir "%out%"
if exist "%out%\FR-OS.exe" goto launch
"%WINDIR%\Microsoft.NET\Framework64\v4.0.30319\csc.exe" /nologo /target:winexe /optimize+ /unsafe /out:"%out%\FR-OS.exe" /r:System.Drawing.dll /r:System.Windows.Forms.dll fros\WindowsMidi.cs fros\DemoWindow.cs fros\Speaker.cs
if errorlevel 1 goto failed
:launch
start "" "%out%\FR-OS.exe" "%model%"
popd
exit /b 0
:failed
pause
popd
exit /b 1
