@echo off
rem Genera el portable y el instalador: el mismo exe, con "Setup" en el nombre instala.
cd /d "%~dp0"
cargo build --release || exit /b 1
copy /y target\release\freeblock.exe Freeblock-Portable.exe >nul
copy /y target\release\freeblock.exe Freeblock-Setup.exe >nul
echo Listo: rust\Freeblock-Setup.exe y rust\Freeblock-Portable.exe
