@echo off
rem Baut FastHairStrand im Release-Modus. Die fertige Exe liegt danach in
rem target\release\fasthairstrand.exe.
rem Aufruf ohne Argument = Release, "build.bat debug" = Debug-Build,
rem "build.bat package" = Release-Build und Paketordner dist\FastHairStrand fuellen.
setlocal
cd /d "%~dp0"
if /i "%~1"=="package" (
    powershell -NoProfile -ExecutionPolicy Bypass -File "%~dp0package.ps1"
    if errorlevel 1 goto failed
    echo.
    echo Fertig: %~dp0dist\FastHairStrand
    goto done
)
if /i "%~1"=="debug" (
    cargo build -p fasthairstrand
    if errorlevel 1 goto failed
    echo.
    echo Fertig: %~dp0target\debug\fasthairstrand.exe
    goto done
)
cargo build -p fasthairstrand --release
if errorlevel 1 goto failed
echo.
echo Fertig: %~dp0target\release\fasthairstrand.exe
goto done

:failed
echo.
echo *** Build fehlgeschlagen ***
if /i not "%~2"=="nopause" pause
exit /b 1

:done
if /i not "%~2"=="nopause" if /i not "%~1"=="nopause" pause
