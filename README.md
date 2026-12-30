# Freeblock

Tus juegos y el espacio de tu disco, en una sola aplicación para Windows 10 y 11.

Freeblock reúne los juegos instalados en tu PC, vengan de la tienda que vengan, para abrirlos desde un mismo sitio. También te enseña qué ocupa el disco y te ayuda a liberar espacio. Es una aplicación nativa escrita en Rust, ligera y sin navegador incrustado.

## Qué hace

### Juegos
- Encuentra los juegos de Steam, Epic Games, Xbox / Game Pass, GOG, Ubisoft, EA App, Battle.net y Riot.
- Los muestra como carátulas o como tabla, con tamaño, plataforma y horas jugadas.
- A los que no tienen carátula se la busca en Steam por su nombre, y puedes poner la que quieras.
- Permite marcar favoritos y añadir a mano cualquier juego eligiendo su `.exe`.
- Cuenta las horas de juego mientras Freeblock está abierto, aunque sea en la bandeja.

### Espacio en disco
- **Programas:** lista lo instalado, ordenado por tamaño, fecha o nombre, y abre su desinstalador.
- **Limpieza:** archivos temporales, caché de navegadores, caché de sombreadores, informes de errores y Papelera.
- **Archivos:** busca los archivos más pesados (desde 50 MB, 100 MB, 500 MB o 1 GB) y las carpetas de más de 200 MB.
- **Duplicados:** compara el contenido de los archivos para encontrar copias idénticas.
- **Mapa:** dibuja el disco a escala, donde cada bloque ocupa lo que pesa.

### Arranque
Activa o desactiva los programas que se inician con Windows, sin borrar nada.

## Qué borra y qué no

| Acción | Qué pasa |
| --- | --- |
| Limpiar temporales | Borra definitivamente lo de tu carpeta TEMP con más de 24 horas. |
| Limpiar cachés e informes | Borra definitivamente. Las contraseñas, el historial y las sesiones del navegador se conservan. |
| Vaciar la Papelera | Definitivo. |
| Borrar archivos o duplicados | Van a la Papelera, así que puedes restaurarlos. |
| Quitar un juego añadido a mano | Solo se quita de la lista; el juego sigue en tu PC. |
| Desinstalar un programa | Abre el desinstalador del propio programa. |

Antes de cualquiera de estas acciones, Freeblock te pide confirmación.

## Instalación

Descarga `Freeblock-Setup.exe` de la [última versión](https://github.com/qlimax69/Freeblock/releases/latest), o [compílalo](#compilar). Si prefieres no instalar nada, `Freeblock-Portable.exe` se abre con doble clic.

1. Ejecuta `Freeblock-Setup.exe`.
2. **Opciones:** elige si quieres un acceso directo en el escritorio y que arranque con Windows, y pulsa **Instalar** (o **Actualizar**, si ya lo tenías).
3. **Instalando:** verás cada paso según se completa.
4. **Listo:** la pantalla final confirma la instalación. Deja marcado «Abrir Freeblock ahora» y pulsa **Finalizar**.

Se instala solo para tu usuario, en `%LOCALAPPDATA%\Programs\Freeblock`, y **no pide permisos de administrador**.

Para quitarlo, ve a **Configuración > Aplicaciones > Freeblock**. Tus favoritos, juegos añadidos y horas se conservan.

> El ejecutable no está firmado digitalmente. Si tienes activado Smart App Control, Windows puede bloquearlo.

## Las cuatro interfaces

Se cambian con los botones de abajo a la derecha o con el teclado.

| Atajo | Interfaz | Para qué |
| --- | --- | --- |
| `Ctrl+1` | **Panel** | Pestañas y listas, para ordenar el PC. |
| `Ctrl+2` | **Consola** | Tus juegos en grande, se maneja con las flechas e Intro. |
| `Ctrl+3` | **Mapa** | El disco dibujado a escala. |
| `Ctrl+4` | **Mini** | Una ventana pequeña para buscar y abrir. |

En **Ajustes** puedes elegir entre cinco temas de color (incluido uno de alto contraste), cambiar entre español e inglés y buscar actualizaciones. La pestaña **Ayuda** explica qué hace cada cosa.

## Atajos de teclado

| Atajo | Qué hace |
| --- | --- |
| `Ctrl+Alt+J` | Muestra u oculta Freeblock desde cualquier programa. |
| Escribir | Filtra la lista. `Esc` borra el filtro. |
| `Intro` | Juega, abre o activa lo seleccionado. |
| `Ctrl+Tab` | Pasa a la siguiente pestaña. |
| `Ctrl+D` o clic derecho | Marca un juego como favorito. |
| `Insertar` | Añade un juego a mano. |
| `Ctrl+I` | En Juegos, elige una carátula para el juego marcado. |
| `F2` | En Juegos, cambia entre carátulas y tabla. En Programas, cambia el orden. |
| `F5` | Actualiza, o analiza el disco en Archivos y Duplicados. |
| `Espacio` | Marca un archivo. |
| `Supr` | Manda lo marcado a la Papelera, desinstala un programa o quita un juego añadido a mano. |
| `Ctrl+O` | Abre la carpeta de un programa o archivo. |

El icono de la bandeja ofrece además los últimos juegos a los que has jugado.

## Tus datos

Los ajustes, favoritos, horas y juegos añadidos se guardan en `%APPDATA%\Freeblock\ajustes.json`, en tu PC. Freeblock se conecta a GitHub, al arrancar y una vez al día, para ver si hay una versión nueva, y a Steam para buscar las carátulas que falten, enviándole el nombre de esos juegos. No envía nada más. Las carátulas se guardan en `%APPDATA%\Freeblock\caratulas`.

## Actualizaciones

Cuando se publica una versión, aparece un aviso abajo a la izquierda. La primera vez que abres la versión nueva, una ventana cuenta lo que ha cambiado. Al pulsarlo y confirmar, Freeblock descarga el instalador, comprueba que está firmado con la clave del proyecto y lo abre. Si la firma no coincide, no se ejecuta nada.

## Compilar

Necesitas [Rust](https://rustup.rs) con la herramienta GNU:

```powershell
rustup default stable-x86_64-pc-windows-gnu
```

Después, desde la raíz del proyecto:

```powershell
rust\compilar.bat
```

Genera `rust\Freeblock-Setup.exe` y `rust\Freeblock-Portable.exe`. El mismo programa hace de instalador cuando su nombre contiene `Setup`; con cualquier otro nombre, arranca la aplicación.

Para pasar las pruebas:

```powershell
cd rust
cargo test --release
```

El icono ya viene compilado en `rust\icono.o`. Solo si cambias `app.ico` hace falta `windres` (incluido en MinGW-w64):

```powershell
cd rust
windres icono.rc -O coff -o icono.o
```

## Publicar una versión

Sube el número de `version` en `rust\Cargo.toml`, escribe las novedades en `rust\src\changes.rs` y ejecuta `rust\publicar.ps1`: compila, firma y deja los archivos en `rust\publicar\`, con la orden para crear la Release. La clave privada está en `%USERPROFILE%\.freeblock\firma.key`; sin ella no se pueden publicar actualizaciones.

Si haces un fork, crea tu propia clave con `publicar.ps1 -NuevaClave` y cambia `PUBLIC_KEY` y `RELEASES` en `update.rs`.

## Estructura del código

Todo está en `rust\src\`. La ventana se dibuja con Direct2D y DirectWrite, sobre la API de Windows.

| Archivo | Contenido |
| --- | --- |
| `main.rs` | Ventana, dibujo y acciones |
| `interfaces.rs` | Consola, Mapa y Mini |
| `dialog.rs` | Avisos, confirmaciones e instalador |
| `games.rs` | Detección de juegos y programas |
| `library.rs` | Ajustes, favoritos y horas |
| `manual.rs` | Juegos añadidos a mano |
| `covers.rs` | Carátulas propias y las que se buscan en Steam |
| `system.rs` | Limpieza |
| `scan.rs` | Archivos pesados y duplicados |
| `files_view.rs` | Vistas de Archivos y Duplicados |
| `treemap.rs` | Mapa del disco |
| `startup.rs` | Programas de arranque |
| `shell.rs` | Icono de la bandeja y atajo global |
| `install.rs` | Instalar y desinstalar |
| `update.rs` | Actualizaciones firmadas |
| `lang.rs` | Español e inglés |
| `help.rs` | Textos de la pestaña Ayuda |
| `changes.rs` | Novedades de cada versión |
| `theme.rs` | Temas de color |

## Licencia

[MIT](LICENSE): úsalo, cámbialo y compártelo como quieras, conservando el aviso de licencia.

## Limitaciones conocidas

- La ventana principal no es compatible con lectores de pantalla.
- La búsqueda de archivos pesados muestra como máximo 2000.
