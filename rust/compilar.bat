@echo off
rem Genera el portable y el instalador: el mismo exe, con "Setup" en el nombre instala.
cd /d "%~dp0"
cargo build --release || exit /b 1
copy /y target\release\freeblock.exe Freeblock-Portable.exe >nul || exit /b 1
copy /y target\release\freeblock.exe Freeblock-Setup.exe >nul || exit /b 1
echo Listo: rust\Freeblock-Setup.exe y rust\Freeblock-Portable.exe
