@echo off
cd /d "%~dp0"
set "SCADA_SIM_PASSWORD="
set /p SCADA_SIM_PASSWORD=Enter a local simulator password: 
if not defined SCADA_SIM_PASSWORD (
    echo A non-empty local password is required.
    pause
    exit /b 2
)
echo Starting Rust SCADA loopback simulator. Login as FixtureAdmin.
.\rust_scada.exe --simulate
if errorlevel 1 pause
