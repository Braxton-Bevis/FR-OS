@echo off
setlocal
pushd "%~dp0"
where py >nul 2>&1
if errorlevel 1 (
    python -B app.py
) else (
    py -3 -B app.py
)
if errorlevel 1 (
    echo Install Python 3.9 or later with Tcl/Tk from python.org, then try again.
    pause
)
popd
