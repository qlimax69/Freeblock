@echo off
cd /d "%~dp0"
C:\Windows\Microsoft.NET\Framework64\v4.0.30319\csc.exe /noconfig /target:exe /out:"%TEMP%\EspacioLimpio.pruebas.exe" @native\compilar.rsp native\Pruebas.cs
if errorlevel 1 exit /b 1
chcp 65001 >nul
"%TEMP%\EspacioLimpio.pruebas.exe"
