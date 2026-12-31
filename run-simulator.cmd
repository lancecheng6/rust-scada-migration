@echo off
setlocal EnableExtensions DisableDelayedExpansion

set "PACKAGE_DIR=%~dp0"

cd /d "%PACKAGE_DIR%"
if errorlevel 1 goto :directory_error

if not exist "%PACKAGE_DIR%rust_scada.exe" goto :missing_exe
if not exist "%PACKAGE_DIR%PLCinfo.ini" goto :missing_config

set "SCADA_SIM_PASSWORD="
set /p "SCADA_SIM_PASSWORD=Temporary simulator password (non-empty): "
if not defined SCADA_SIM_PASSWORD goto :missing_password

"%PACKAGE_DIR%rust_scada.exe" --simulate --config "%PACKAGE_DIR%PLCinfo.ini"
set "EXIT_CODE=%ERRORLEVEL%"
set "SCADA_SIM_PASSWORD="

if "%EXIT_CODE%"=="0" goto :success
echo [ERROR] The simulator exited with code %EXIT_CODE%.
pause
endlocal & exit /b %EXIT_CODE%

:success
endlocal & exit /b 0

:missing_password
echo [ERROR] A non-empty temporary password is required.
pause
endlocal & exit /b 1

:missing_exe
echo [ERROR] rust_scada.exe was not found next to this script.
pause
endlocal & exit /b 1

:missing_config
echo [ERROR] PLCinfo.ini was not found next to this script.
pause
endlocal & exit /b 1

:directory_error
echo [ERROR] Could not switch to the package directory.
pause
endlocal & exit /b 1
