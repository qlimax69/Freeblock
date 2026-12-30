Freeblock - Tus juegos y el espacio de tu disco, en Windows 10/11
======================================================================

INSTALAR
  rust\Freeblock-Setup.exe   Instala para tu usuario, sin permisos de administrador.
                             Se desinstala desde Configuracion > Aplicaciones.
                             (Se genera al compilar; no esta en el repositorio.)

  El .exe no lleva firma digital. Con Smart App Control activado, Windows puede bloquearlo.

COMPILAR
  rust\compilar.bat          Necesita Rust (toolchain GNU). Genera rust\Freeblock-Setup.exe.
  cargo test --release       Pruebas, desde la carpeta rust.

INTERFACES
  Ctrl+1 Panel   Ctrl+2 Consola   Ctrl+3 Mapa   Ctrl+4 Mini
  Ctrl+Alt+J muestra u oculta la ventana. F5 actualiza.

CODIGO (rust\src\)
  main.rs           Ventana, dibujo y acciones    interfaces.rs   Consola, Mapa y Mini
  games.rs          Juegos instalados             library.rs      Ajustes, favoritos y horas
  system.rs         Programas y limpieza          scan.rs         Archivos pesados y duplicados
  files_view.rs     Vistas de archivos            treemap.rs      Mapa del disco
  startup.rs        Arranque de Windows           shell.rs        Bandeja y atajo global
  install.rs        Instalar y desinstalar        manual.rs       Juegos a mano
  theme.rs          Paletas de color              dialog.rs       Avisos e instalador
