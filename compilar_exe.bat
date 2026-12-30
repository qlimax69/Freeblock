@echo off
cd /d "%~dp0"
set CSC=C:\Windows\Microsoft.NET\Framework64\v4.0.30319\csc.exe
echo Compilando EspacioLimpio...
"%CSC%" /noconfig /target:winexe /out:EspacioLimpio.exe /win32icon:native\app.ico /win32manifest:native\app.manifest @native\compilar.rsp native\MainWindow.cs native\Installer.cs native\Program.cs
if errorlevel 1 goto error
rem El instalador es el mismo programa: al llamarse Setup, se instala.
copy /y EspacioLimpio.exe EspacioLimpio-Setup.exe >nul
if errorlevel 1 goto error
echo.
echo Listo:
echo   EspacioLimpio-Setup.exe   instalador, el archivo que tienes que compartir
echo   EspacioLimpio.exe         version portable
if not "%1"=="/nopausa" pause
exit /b 0
:error
echo.
echo Ha ocurrido un error al compilar.
if not "%1"=="/nopausa" pause
exit /b 1
