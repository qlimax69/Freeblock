//! La pestaña Ayuda: qué hace cada cosa.
use crate::lang::Text;

/// (título, explicación).
pub const SECTIONS: [(Text, Text); 12] = [
    (["Qué es Freeblock", "What Freeblock is"], [
        "Reúne los juegos instalados en tu PC, vengan de la tienda que vengan, y te enseña qué ocupa el disco para que puedas liberar espacio.",
        "It gathers the games installed on your PC, whatever store they come from, and shows what takes up your disk so you can free space.",
    ]),
    (["Juegos", "Games"], [
        "Tus juegos como carátulas o como lista. Doble clic o Intro: jugar. Clic derecho o Ctrl+D: marcar como favorito. Insertar: añadir un juego a mano eligiendo su .exe. Supr: quitar uno añadido a mano (el juego no se borra). F2: cambiar entre carátulas y lista. A los juegos sin carátula se les busca en la tienda de Steam por su nombre; con Carátula… (Ctrl+I) pones la imagen que quieras. Las horas de los juegos que no son de Steam se cuentan mientras Freeblock está abierto, también en la bandeja.",
        "Your games as covers or as a list. Double click or Enter: play. Right click or Ctrl+D: mark as favourite. Insert: add a game by hand by choosing its .exe. Del: remove one you added (the game is not deleted). F2: switch between covers and list. Games without a cover are looked up by name in the Steam store; with Cover… (Ctrl+I) you set any image you like. Playtime of non-Steam games is counted while Freeblock is open, also in the tray.",
    ]),
    (["Programas", "Programs"], [
        "Lo que tienes instalado. F2 cambia el orden: tamaño, fecha o nombre. Puedes abrir un programa, ver su carpeta (Ctrl+O) o lanzar su desinstalador (Supr). Freeblock pide confirmación antes.",
        "What you have installed. F2 changes the order: size, date or name. You can open a program, see its folder (Ctrl+O) or start its uninstaller (Del). Freeblock asks for confirmation first.",
    ]),
    (["Limpieza", "Cleanup"], [
        "Borra archivos temporales de más de 24 horas, cachés de navegadores y de sombreadores e informes de errores, o vacía la Papelera. Se borra definitivamente, siempre con confirmación. Las contraseñas, el historial y las sesiones del navegador se conservan.",
        "Deletes temporary files older than 24 hours, browser and shader caches and error reports, or empties the Recycle Bin. Deletion is permanent and always asks first. Browser passwords, history and sessions are kept.",
    ]),
    (["Archivos", "Files"], [
        "Busca los archivos más pesados de tus carpetas o de un disco, y las carpetas de más de 200 MB. Marca con un clic o con Espacio y envíalos a la Papelera (Supr). Lo que pertenece a un juego o programa no se puede marcar.",
        "Finds the largest files in your folders or on a drive, and folders over 200 MB. Mark them with a click or Space and send them to the Recycle Bin (Del). Files that belong to a game or program cannot be marked.",
    ]),
    (["Duplicados", "Duplicates"], [
        "Compara el contenido de los archivos pesados y agrupa las copias idénticas. «Marcar copias» deja una de cada grupo sin marcar. Lo que borres va a la Papelera.",
        "Compares the content of large files and groups identical copies. “Mark copies” leaves one of each group unmarked. Whatever you delete goes to the Recycle Bin.",
    ]),
    (["Mapa", "Map"], [
        "El disco dibujado a escala: cada bloque ocupa lo que pesa. Clic para ver qué es; doble clic o Intro para actuar sobre él.",
        "The drive drawn to scale: each block is as big as what it holds. Click to see what it is; double click or Enter to act on it.",
    ]),
    (["Arranque", "Startup"], [
        "Los programas que se inician con Windows. Puedes activarlos o desactivarlos sin borrar nada. Los de todos los usuarios necesitan abrir Freeblock como administrador.",
        "Programs that start with Windows. You can turn them on or off without deleting anything. Those for all users need Freeblock to run as administrator.",
    ]),
    (["Las cuatro interfaces", "The four layouts"], [
        "Abajo a la derecha, o con el teclado. Panel (Ctrl+1): pestañas y listas. Consola (Ctrl+2): tus juegos en grande. Mapa (Ctrl+3): el disco. Mini (Ctrl+4): ventana pequeña para buscar y abrir.",
        "Bottom right, or from the keyboard. Panel (Ctrl+1): tabs and lists. Console (Ctrl+2): your games in large. Map (Ctrl+3): the drive. Mini (Ctrl+4): small window to search and open.",
    ]),
    (["Atajos generales", "General shortcuts"], [
        "Ctrl+Alt+J muestra u oculta la ventana desde cualquier programa. Escribe para filtrar y pulsa Esc para borrar. Ctrl+Tab pasa de pestaña. F5 actualiza.",
        "Ctrl+Alt+J shows or hides the window from any program. Type to filter and press Esc to clear. Ctrl+Tab switches tabs. F5 refreshes.",
    ]),
    (["Actualizaciones y privacidad", "Updates and privacy"], [
        "Freeblock se conecta a GitHub para buscar versiones nuevas (al arrancar, una vez al día y cuando lo pides en Ajustes) y a Steam para las carátulas que faltan, enviándole el nombre de esos juegos. No envía nada más. Antes de instalar una comprueba su firma. Tus ajustes se guardan en %APPDATA%\\Freeblock.",
        "Freeblock connects to GitHub to look for new versions (on start, once a day and when you ask in Settings) and to Steam for missing covers, sending it the names of those games. It sends nothing else. It checks the signature before installing one. Your settings are kept in %APPDATA%\\Freeblock.",
    ]),
    (["Licencia", "License"], [
        "Código abierto con licencia MIT: github.com/qlimax69/Freeblock",
        "Open source under the MIT license: github.com/qlimax69/Freeblock",
    ]),
];
