Freeblock 2 - Tus juegos y el espacio de tu disco, en Windows 10/11
======================================================================

INSTALAR
  Freeblock-Setup.exe   Instala para tu usuario, sin permisos de administrador.
                            Se desinstala desde Configuracion > Aplicaciones.
  Freeblock.exe         Lo mismo sin instalar.

  Los .exe no llevan firma digital. Con Smart App Control activado, Windows puede bloquearlos.

COMPILAR
  compilar_exe.bat          Usa el compilador que ya trae Windows. No hay que instalar nada.
  probar.bat                Pruebas automaticas de la logica.

INTERFACES
  Ctrl+1 Panel   Ctrl+2 Consola   Ctrl+3 Mapa   Ctrl+4 Mini
  Ctrl+Alt+J muestra u oculta la ventana. F5 actualiza. Ctrl+F busca.

CODIGO (native/)
  MainWindow.cs      Ventana y acciones          ui/Ventana.xaml   Disposicion de las pantallas
  Theme.cs           Paletas de color            ui/Estilos.xaml   Aspecto de botones, listas y fichas
  ScannerEngine.cs   Discos, juegos, programas, escaneo y Papelera
  Launcher.cs        Como se inicia cada juego   SystemTools.cs    Limpieza, duplicados y arranque
  Treemap.cs         Mapa del disco              AppSettings.cs    Ajustes (%APPDATA%\Freeblock)
  Installer.cs       Instalar y desinstalar      Pruebas.cs        Pruebas

VERSION EN RUST (rust/)
  Mismo nombre, mismas carpetas y mismos ajustes que la de C#. Gasta menos recursos.
  rust\compilar.bat         Necesita Rust (toolchain GNU). Genera rust\Freeblock-Setup.exe.
