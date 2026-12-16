@echo off
setlocal
pushd "%~dp0" || exit /b 1
where py >nul 2>&1
if errorlevel 1 (
    python -B start.py
) else (
    py -3 -B start.py
)
if errorlevel 1 (
    echo Install Python 3.10 or later with Tcl/Tk and follow README.md.
    pause
)
popd
endlocal
