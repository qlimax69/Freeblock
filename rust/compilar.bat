@echo off
rem Genera la aplicacion y su instalador (el mismo exe con "Setup" en el nombre).
cd /d "%~dp0"
cargo build --release || exit /b 1
copy /y target\release\freeblock.exe Freeblock-Setup.exe >nul
echo Listo: rust\Freeblock-Setup.exe
