//! Instalación por usuario, sin permisos de administrador. El instalador es este mismo exe con "Setup" en el nombre.
use crate::dialog::{self, Dialog};
use crate::lang::{self, t, tf};
use crate::{shell, startup};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::{fs, io, process::Command, thread, time::Duration};
use windows::core::{Interface, HSTRING, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::System::Com::{CoCreateInstance, IPersistFile, CLSCTX_INPROC_SERVER};
use windows::Win32::System::Registry::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

const KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\Freeblock";
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

struct Places {
    dir: PathBuf,
    exe: PathBuf,
    links: [PathBuf; 2], // menú Inicio y escritorio
}

fn places() -> io::Result<Places> {
    let missing = || io::Error::new(io::ErrorKind::NotFound, "no encuentro las carpetas del usuario");
    let dir = startup::known_folder(FOLDERID_UserProgramFiles)
        .or_else(|| Some(PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join("Programs")))
        .ok_or_else(missing)?
        .join("Freeblock");
    let link = |id| Some(startup::known_folder(id)?.join("Freeblock.lnk"));
    Ok(Places {
        exe: dir.join("Freeblock.exe"),
        links: [link(FOLDERID_Programs).ok_or_else(missing)?, link(FOLDERID_Desktop).ok_or_else(missing)?],
        dir,
    })
}

pub fn is_setup(exe: &Path) -> bool {
    exe.file_name().is_some_and(|n| n.to_string_lossy().to_lowercase().contains("setup"))
}

const TITLE: lang::Text = ["Instalar Freeblock", "Install Freeblock"];

fn notice(message: &str) {
    dialog::open(HWND::default(), &Dialog { title: lang::pick(TITLE), message, yes: t("Aceptar", "OK"), no: None, checks: &[], danger: false });
}

fn close_running() {
    if let Some(other) = shell::running() {
        unsafe { let _ = PostMessageW(other, shell::WM_EXIT, WPARAM(0), LPARAM(0)); }
    }
}

fn link(at: &Path, exe: &Path, dir: &Path) -> windows::core::Result<()> {
    unsafe {
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
        link.SetPath(&HSTRING::from(exe.as_os_str()))?;
        link.SetWorkingDirectory(&HSTRING::from(dir.as_os_str()))?;
        link.SetDescription(&HSTRING::from("Juegos y espacio en disco"))?;
        link.cast::<IPersistFile>()?.Save(PCWSTR(HSTRING::from(at.as_os_str()).as_ptr()), true)
    }
}

fn text(name: &str, value: &str) -> io::Result<()> {
    let bytes: Vec<u8> = value.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect();
    startup::write(false, KEY, name, REG_SZ, Some(&bytes))
}

fn number(name: &str, value: u32) -> io::Result<()> {
    startup::write(false, KEY, name, REG_DWORD, Some(&value.to_le_bytes()))
}

const TASKS: [lang::Text; 3] = [
    ["Copiando la aplicación", "Copying the app"],
    ["Creando los accesos directos", "Creating shortcuts"],
    ["Registrando en Windows", "Registering in Windows"],
];

fn copy_app(p: &Places) -> io::Result<()> {
    let source = std::env::current_exe()?;
    close_running();
    fs::create_dir_all(&p.dir)?;
    // La versión anterior puede tardar un momento en cerrarse y soltar su archivo.
    let mut tries = 0;
    while let Err(e) = fs::copy(&source, &p.exe) {
        tries += 1;
        if tries == 20 {
            return Err(e);
        }
        thread::sleep(Duration::from_millis(250));
    }
    Ok(())
}

fn shortcuts(p: &Places, desktop: bool) -> windows::core::Result<()> {
    link(&p.links[0], &p.exe, &p.dir)?;
    if desktop {
        link(&p.links[1], &p.exe, &p.dir)?;
    }
    Ok(())
}

fn register(p: &Places, autostart: bool) -> io::Result<()> {
    startup::set_starts_with_windows(&p.exe, autostart)?;

    let exe = p.exe.display().to_string();
    text("DisplayName", "Freeblock")?;
    text("DisplayVersion", env!("CARGO_PKG_VERSION"))?;
    text("Publisher", "Freeblock")?;
    text("DisplayIcon", &exe)?;
    text("InstallLocation", &p.dir.display().to_string())?;
    text("UninstallString", &format!("\"{exe}\" --desinstalar"))?;
    text("QuietUninstallString", &format!("\"{exe}\" --desinstalar --silencioso"))?;
    number("EstimatedSize", (fs::metadata(&p.exe)?.len() / 1024) as u32)?;
    number("NoModify", 1)?;
    number("NoRepair", 1)
}

/// En silencio no crea acceso en el escritorio y deja el arranque con Windows como estuviera.
pub fn install(silent: bool) {
    let Ok(p) = places() else {
        if !silent {
            notice(t("No se pudo instalar: no encuentro las carpetas del usuario.", "Could not install: the user folders were not found."));
        }
        std::process::exit(1)
    };
    let update = p.exe.exists();
    let mut desktop = false;
    let mut autostart = startup::starts_with_windows();
    if !silent {
        let message = tf!(
            "{} Freeblock\n\nTus juegos y el espacio de tu disco en un solo sitio.\nSe {} en {}\nSolo para tu usuario, sin permisos de administrador.",
            "{} Freeblock\n\nYour games and your disk space in one place.\nIt will be {} in {}\nOnly for your user, no administrator rights needed.",
            if update { t("Actualizar", "Update") } else { t("Instalar", "Install") },
            if update { t("actualizará", "updated") } else { t("instalará", "installed") },
            p.dir.display()
        );
        let window = Dialog {
            title: lang::pick(TITLE),
            message: &message,
            yes: if update { t("Actualizar", "Update") } else { t("Instalar", "Install") },
            no: Some(t("Cancelar", "Cancel")),
            checks: &[(t("Crear un acceso directo en el escritorio", "Create a desktop shortcut"), true), (t("Iniciar con Windows, en la bandeja", "Start with Windows, in the tray"), autostart)],
            danger: false,
        };
        let Some(chosen) = dialog::wizard(&window, 1) else { return };
        (desktop, autostart) = (chosen[0], chosen[1]);
    }

    let mut task = |i| match i {
        0 => copy_app(&p).map_err(|e| e.to_string()),
        1 => shortcuts(&p, desktop).map_err(|e| e.to_string()),
        _ => register(&p, autostart).map_err(|e| e.to_string()),
    };
    let result = if silent {
        (0..TASKS.len()).try_for_each(&mut task)
    } else {
        let window = Dialog { title: lang::pick(TITLE), message: t("Instalando Freeblock…", "Installing Freeblock…"), yes: "", no: None, checks: &[], danger: false };
        dialog::progress(&window, &TASKS.map(lang::pick), &mut task)
    };
    if let Err(e) = result {
        if !silent {
            notice(&tf!("No se pudo instalar\n\n{e}", "Could not install\n\n{e}"));
        }
        std::process::exit(1);
    }
    if silent {
        return;
    }

    let message = tf!(
        "Freeblock está {}\n\nLo tienes en el menú Inicio{}.{}\nPara quitarlo: Configuración > Aplicaciones.",
        "Freeblock is {}\n\nYou will find it in the Start menu{}.{}\nTo remove it: Settings > Apps.",
        if update { t("actualizado", "updated") } else { t("instalado", "installed") },
        if desktop { t(" y en el escritorio", " and on the desktop") } else { "" },
        if autostart { t(" Se iniciará con Windows.", " It will start with Windows.") } else { "" }
    );
    let window = Dialog { title: lang::pick(TITLE), message: &message, yes: t("Finalizar", "Finish"), no: None, checks: &[(t("Abrir Freeblock ahora", "Open Freeblock now"), true)], danger: false };
    if dialog::wizard(&window, 3).is_some_and(|c| c[0]) {
        if let Err(e) = Command::new(&p.exe).spawn() {
            notice(&tf!("Instalado, pero no se pudo abrir: {e}", "Installed, but it could not be opened: {e}"));
        }
    }
}

pub fn uninstall(silent: bool) {
    let question = Dialog {
        title: "Freeblock",
        message: t("¿Desinstalar Freeblock de este PC?\n\nTus favoritos, juegos añadidos y horas se conservan.", "Uninstall Freeblock from this PC?\n\nYour favourites, added games and playtime are kept."),
        yes: t("Desinstalar", "Uninstall"),
        no: Some(t("Cancelar", "Cancel")),
        checks: &[],
        danger: true,
    };
    if !silent && dialog::open(HWND::default(), &question).is_none() {
        return;
    }
    let Ok(p) = places() else { std::process::exit(1) };
    close_running();
    for link in &p.links {
        let _ = fs::remove_file(link);
    }
    let _ = startup::set_starts_with_windows(&p.exe, false);
    unsafe { let _ = RegDeleteKeyW(HKEY_CURRENT_USER, &HSTRING::from(KEY)); }
    // Un exe no puede borrarse a sí mismo: lo hace cmd cuando este proceso ha terminado, reintentando
    // unos 30 s por si el antivirus aún lo tiene abierto. rd sin /s solo quita la carpeta vacía.
    let exe = p.exe.display();
    let _ = Command::new("cmd.exe")
        .raw_arg(format!("/c (for /l %i in (1,1,30) do @if exist \"{exe}\" (ping -n 2 127.0.0.1 >nul & del \"{exe}\")) & rd \"{}\"", p.dir.display()))
        .current_dir(std::env::temp_dir())
        .creation_flags(CREATE_NO_WINDOW)
        .spawn();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn instalador_por_nombre() {
        assert!(is_setup(Path::new(r"C:\x\Freeblock-Setup.exe")));
        assert!(!is_setup(Path::new(r"C:\setup\Freeblock.exe")));
    }
}
