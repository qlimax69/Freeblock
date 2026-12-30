//! Limpieza de espacio, Papelera y desinstaladores.
use std::os::windows::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};
use std::{env, fs};
use crate::lang::{self, Text};
use windows::core::PCWSTR;
use windows::Win32::UI::Shell::*;

const REPARSE_POINT: u32 = 0x400;

#[derive(Clone)]
pub struct Target {
    pub title: Text,
    pub detail: Text,
    pub paths: Vec<PathBuf>,
    /// No se toca lo creado o cambiado en estas últimas horas.
    pub min_age_hours: u64,
    pub recycle_bin: bool,
    pub bytes: u64,
}

fn sub_dirs(dir: PathBuf) -> Vec<PathBuf> {
    fs::read_dir(dir).map(|d| d.flatten().map(|e| e.path()).filter(|p| p.is_dir()).collect()).unwrap_or_default()
}

/// Devuelve los bytes liberados (o los que se liberarían, sin `delete`). Los archivos en uso se saltan
/// y no se atraviesan enlaces ni uniones, para no borrar fuera de la carpeta.
pub fn clean_folder(dir: &Path, older_than: SystemTime, delete: bool) -> u64 {
    let is_link = |m: &fs::Metadata| m.file_attributes() & REPARSE_POINT != 0;
    if !fs::symlink_metadata(dir).is_ok_and(|m| m.is_dir() && !is_link(&m)) {
        return 0;
    }
    let old = |time: std::io::Result<SystemTime>| time.is_ok_and(|t| t < older_than);
    let mut freed = 0;
    for entry in fs::read_dir(dir).into_iter().flatten().flatten() {
        let Ok(meta) = entry.metadata() else { continue };
        if is_link(&meta) {
            continue;
        }
        if meta.is_dir() {
            let was_old = old(meta.modified());
            freed += clean_folder(&entry.path(), older_than, delete);
            if delete && was_old {
                let _ = fs::remove_dir(entry.path()); // solo si ha quedado vacía
            }
        } else if old(meta.modified()) && old(meta.created()) && (!delete || fs::remove_file(entry.path()).is_ok()) {
            freed += meta.len();
        }
    }
    freed
}

/// Una variable TEMP mal puesta no puede convertir "limpiar temporales" en borrar tus carpetas.
fn safe_temp(temp: &Path, profile: &Path) -> bool {
    temp.components().count() > 2 && !profile.starts_with(temp)
}

/// Las carpetas de cada apartado, todavía sin medir.
pub fn targets() -> Vec<Target> {
    let local = PathBuf::from(env::var_os("LOCALAPPDATA").unwrap_or_default());
    // Sin LOCALAPPDATA las rutas serían relativas: mejor no ofrecer nada de ahí.
    let in_local = |p: &str| local.is_absolute().then(|| local.join(p));

    let mut browser = Vec::new();
    for data in [r"Google\Chrome\User Data", r"Microsoft\Edge\User Data", r"BraveSoftware\Brave-Browser\User Data", r"Vivaldi\User Data"] {
        for profile in in_local(data).map(sub_dirs).unwrap_or_default() {
            browser.extend(["Cache", "Code Cache", "GPUCache"].map(|c| profile.join(c)));
        }
    }
    browser.extend(in_local(r"Mozilla\Firefox\Profiles").map(sub_dirs).unwrap_or_default().into_iter().map(|p| p.join("cache2")));

    let temp = env::temp_dir();
    let profile = PathBuf::from(env::var_os("USERPROFILE").unwrap_or_default());
    let target = |title, detail, paths, min_age_hours| Target { title, detail, paths, min_age_hours, recycle_bin: false, bytes: 0 };
    let mut list = vec![
        target(["Archivos temporales", "Temporary files"], ["Restos de programas en tu carpeta TEMP. Se respeta lo creado en las últimas 24 horas.", "Program leftovers in your TEMP folder. Anything from the last 24 hours is kept."],
            Some(temp).filter(|t| safe_temp(t, &profile)).into_iter().collect(), 24),
        target(["Caché de navegadores", "Browser cache"], ["Chrome, Edge, Brave, Vivaldi y Firefox. Conserva contraseñas, historial y sesiones.", "Chrome, Edge, Brave, Vivaldi and Firefox. Keeps passwords, history and sessions."], browser, 0),
        target(["Caché de sombreadores", "Shader cache"], ["La tarjeta gráfica la vuelve a crear. La primera partida de cada juego puede tardar más.", "Your graphics card rebuilds it. The first run of each game may take longer."],
            [r"NVIDIA\DXCache", r"NVIDIA\GLCache", r"AMD\DxCache", r"AMD\DxcCache", "D3DSCache"].iter().filter_map(|p| in_local(p)).collect(), 0),
        target(["Informes de errores", "Error reports"], ["Volcados que Windows guarda cuando un programa se cierra solo.", "Dumps Windows keeps when a program crashes."],
            ["CrashDumps", r"Microsoft\Windows\WER\ReportArchive", r"Microsoft\Windows\WER\ReportQueue"].iter().filter_map(|p| in_local(p)).collect(), 0),
    ];
    list.push(Target { recycle_bin: true, ..target(["Papelera de reciclaje", "Recycle Bin"], ["Vaciarla es definitivo: no podrás recuperar lo que contiene.", "Emptying it is permanent: you cannot recover its contents."], Vec::new(), 0) });
    list
}

fn recycle_bin_bytes() -> u64 {
    let mut info = SHQUERYRBINFO { cbSize: std::mem::size_of::<SHQUERYRBINFO>() as u32, ..Default::default() };
    match unsafe { SHQueryRecycleBinW(PCWSTR::null(), &mut info) } {
        Ok(()) => info.i64Size.max(0) as u64,
        Err(_) => 0,
    }
}

fn run(target: &Target, delete: bool) -> u64 {
    let limit = SystemTime::now() - Duration::from_secs(target.min_age_hours * 3600);
    target.paths.iter().map(|p| clean_folder(p, limit, delete)).sum()
}

pub fn measure(mut list: Vec<Target>) -> Vec<Target> {
    for t in &mut list {
        t.bytes = if t.recycle_bin { recycle_bin_bytes() } else { run(t, false) };
    }
    list
}

/// Devuelve lo liberado, o None si Windows no pudo vaciar la Papelera.
pub fn clean(target: &Target) -> Option<u64> {
    if !target.recycle_bin {
        return Some(run(target, true));
    }
    let flags = SHERB_NOCONFIRMATION | SHERB_NOPROGRESSUI | SHERB_NOSOUND;
    unsafe { SHEmptyRecycleBinW(None, PCWSTR::null(), flags) }.ok().map(|_| target.bytes)
}

/// Separa programa y argumentos, también cuando la ruta lleva espacios y no trae comillas.
pub fn split_command(command: &str) -> (&str, &str) {
    let c = command.trim();
    if let Some((program, args)) = c.strip_prefix('"').and_then(|rest| rest.split_once('"')) {
        return (program, args.trim());
    }
    let lower = c.to_ascii_lowercase();
    let end = [".exe", ".cmd", ".bat", ".msi"]
        .iter()
        .flat_map(|x| lower.match_indices(x).map(|(i, m)| i + m.len()))
        .filter(|&i| lower[i..].chars().next().is_none_or(char::is_whitespace))
        .min()
        .or_else(|| c.find(' '))
        .unwrap_or(c.len());
    (&c[..end], c[end..].trim())
}

/// Qué abrir para desinstalar: (programa o URI, argumentos).
pub fn uninstall_command(command: &str) -> (String, String) {
    let c = command.trim();
    if c.is_empty() {
        return ("ms-settings:appsfeatures".into(), String::new());
    }
    if c.starts_with("steam://") || c.starts_with("ms-settings:") {
        return (c.into(), String::new());
    }
    let (program, args) = split_command(c);
    let mut args = args.to_string();
    // msiexec /I abre "reparar o modificar"; /X es desinstalar.
    if Path::new(program).file_stem().is_some_and(|s| s.eq_ignore_ascii_case("msiexec")) {
        args = args.replace("/I{", "/X{").replace("/i{", "/X{").replace("/I {", "/X {");
    }
    (program.into(), args)
}

pub fn bytes_text(bytes: u64) -> String {
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1024.0 && unit < 4 {
        value /= 1024.0;
        unit += 1;
    }
    let decimals = usize::from(unit >= 3);
    let text = format!("{value:.decimals$} {}", ["B", "KB", "MB", "GB", "TB"][unit]);
    if lang::english() { text } else { text.replace('.', ",") }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn limpia_solo_lo_viejo_y_no_sigue_uniones() {
        let root = env::temp_dir().join(format!("el-limpia-{}", std::process::id()));
        let (inside, outside) = (root.join("dentro"), root.join("fuera"));
        fs::create_dir_all(inside.join("sub")).unwrap();
        fs::create_dir_all(&outside).unwrap();
        fs::write(inside.join("a"), "1234").unwrap();
        fs::write(inside.join(r"sub\b"), "12").unwrap();
        fs::write(outside.join("no-tocar"), "x").unwrap();
        let link = std::process::Command::new("cmd").args(["/c", "mklink", "/J"]).arg(inside.join("union")).arg(&outside).output().unwrap();
        assert!(link.status.success());

        let past = SystemTime::now() - Duration::from_secs(3600);
        assert_eq!(clean_folder(&inside, past, true), 0);
        let future = SystemTime::now() + Duration::from_secs(3600);
        assert_eq!(clean_folder(&inside, future, false), 6);
        assert!(inside.join("a").exists());
        assert_eq!(clean_folder(&inside, future, true), 6);
        assert!(!inside.join("a").exists());
        assert!(outside.join("no-tocar").exists());

        fs::remove_dir(inside.join("union")).unwrap();
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn ordenes_de_desinstalar() {
        assert_eq!(split_command(r"C:\Mis Cosas\x.exefiles\un.exe /S"), (r"C:\Mis Cosas\x.exefiles\un.exe", "/S"));
        assert_eq!(split_command(r#""C:\a b\u.exe" --x"#), (r"C:\a b\u.exe", "--x"));
        assert_eq!(uninstall_command("MsiExec.exe /I{AB}"), ("MsiExec.exe".into(), "/X{AB}".into()));
        assert_eq!(uninstall_command(" ").0, "ms-settings:appsfeatures");
    }

    #[test]
    fn temporales_y_tamanos() {
        let profile = Path::new(r"C:\Users\yo");
        assert!(safe_temp(Path::new(r"C:\Users\yo\AppData\Local\Temp"), profile));
        assert!(!safe_temp(profile, profile));
        assert!(!safe_temp(Path::new(r"C:\"), profile));
        assert_eq!(bytes_text(1536), "2 KB");
        assert_eq!(bytes_text(3 << 30), "3,0 GB");
    }
}
