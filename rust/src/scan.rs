//! Archivos pesados, duplicados y envío a la Papelera.
use std::collections::HashMap;
use std::io::Read;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Instant, UNIX_EPOCH};
use std::{env, fs};
use windows::core::PCWSTR;
use windows::Win32::Foundation::HWND;
use windows::Win32::Security::Cryptography::*;
use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::UI::Shell::*;

const MAX_FILES: usize = 2000;
const REPARSE_POINT: u32 = 0x400;
// Offline | RecallOnOpen | RecallOnDataAccess: archivos de OneDrive que solo están en la nube.
const CLOUD_ONLY: u32 = 0x1000 | 0x40000 | 0x400000;
const SKIP_DIRS: [&str; 14] = [
    "windows", "system volume information", "$recycle.bin", "$windows.~bt", "$windows.~ws", "recovery", "perflogs",
    "msocache", "config.msi", "programdata", "winsxs", "node_modules", ".git", "windowsapps",
];
pub const CATEGORIES: [(&str, &str); 6] = [
    ("Vídeos", " mp4 mkv avi mov wmv webm flv m4v mpg mpeg ts 3gp "),
    ("Comprimidos e ISOs", " zip rar 7z iso img tar gz bz2 xz vhd vhdx vmdk dmg "),
    ("Instaladores", " exe msi msix appx cab msp "),
    ("Imágenes", " png jpg jpeg webp gif bmp tiff tif psd raw cr2 nef arw heic ai svg "),
    ("Audio", " mp3 wav flac aac ogg m4a wma opus aiff "),
    ("Documentos", " pdf doc docx xls xlsx ppt pptx csv epub odt ods txt md "),
];
pub const OTHER: &str = "Otros pesados";

#[derive(Clone)]
pub struct File {
    pub path: PathBuf,
    pub size: u64,
    /// "aaaa-mm-dd" local.
    pub date: String,
    pub category: &'static str,
    /// Juego o programa al que pertenece: borrarlo suelto lo rompería.
    pub owner: Option<String>,
}

impl File {
    pub fn name(&self) -> String {
        self.path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
    }
}

fn lower(path: &Path) -> String {
    path.to_string_lossy().trim_end_matches('\\').to_lowercase()
}

pub fn category(path: &Path) -> &'static str {
    let ext = path.extension().map(|e| format!(" {} ", e.to_string_lossy().to_lowercase()));
    ext.and_then(|e| CATEGORIES.iter().find(|c| c.1.contains(&e))).map_or(OTHER, |c| c.0)
}

/// Rutas que nunca se ofrecen ni se borran.
pub fn is_protected(path: &Path) -> bool {
    let p = lower(path);
    if p.len() <= 2 {
        return true; // vacío o la raíz de un disco
    }
    let at_root = p.get(3..).unwrap_or("").split('\\').next().unwrap_or("");
    if ["system volume information", "$recycle.bin", "pagefile.sys", "hiberfil.sys", "swapfile.sys"].contains(&at_root) {
        return true;
    }
    let windows = env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into()).to_lowercase();
    let apps = env::var("ProgramFiles").unwrap_or_else(|_| r"C:\Program Files".into()).to_lowercase() + r"\windowsapps";
    [windows, apps].iter().any(|x| p == *x || p.starts_with(&format!("{x}\\")))
}

/// Descargas, Escritorio, Documentos, Vídeos, Imágenes y Música, estén donde estén (OneDrive incluido).
pub fn user_folders() -> Vec<PathBuf> {
    let ids = [FOLDERID_Downloads, FOLDERID_Desktop, FOLDERID_Documents, FOLDERID_Videos, FOLDERID_Pictures, FOLDERID_Music];
    let mut out: Vec<PathBuf> = Vec::new();
    for id in ids {
        unsafe {
            if let Ok(wide) = SHGetKnownFolderPath(&id, KF_FLAG_DEFAULT, None) {
                let path = PathBuf::from(String::from_utf16_lossy(wide.as_wide()));
                CoTaskMemFree(Some(wide.0 as *const _));
                if path.is_dir() && !out.contains(&path) {
                    out.push(path);
                }
            }
        }
    }
    out
}

pub fn drives() -> Vec<PathBuf> {
    ('C'..='Z').map(|l| PathBuf::from(format!(r"{l}:\"))).filter(|p| fs::metadata(p).is_ok()).collect()
}

/// Archivos de al menos `min` bytes, los mayores primero. No sigue enlaces ni baja archivos de la nube.
pub fn scan(targets: &[PathBuf], min: u64, cancel: &AtomicBool, mut progress: impl FnMut(usize, usize, &Path)) -> (Vec<File>, Vec<Folder>) {
    let mut out = Vec::new();
    // Cada carpeta recorrida: (ruta, posición de la que la contiene, profundidad, bytes).
    let mut dirs: Vec<(PathBuf, usize, u32, u64)> = targets.iter().map(|t| (t.clone(), usize::MAX, 0, 0)).collect();
    let mut pending: Vec<usize> = (0..dirs.len()).collect();
    let mut seen = 0;
    let mut reported = Instant::now();
    while let Some(at) = pending.pop() {
        let (dir, depth) = (dirs[at].0.clone(), dirs[at].2);
        if cancel.load(Ordering::Relaxed) {
            break;
        }
        if reported.elapsed().as_millis() > 150 {
            reported = Instant::now();
            progress(seen, out.len(), &dir);
        }
        for entry in fs::read_dir(&dir).into_iter().flatten().flatten() {
            // En Windows estos datos vienen con el listado: no hay una consulta por archivo.
            let Ok(meta) = entry.metadata() else { continue };
            if meta.file_type().is_symlink() {
                continue;
            }
            let path = entry.path();
            if meta.is_dir() {
                let name = entry.file_name().to_string_lossy().to_lowercase();
                if meta.file_attributes() & REPARSE_POINT == 0 && !SKIP_DIRS.contains(&name.as_str()) {
                    pending.push(dirs.len());
                    dirs.push((path, at, depth + 1, 0));
                }
                continue;
            }
            seen += 1;
            if meta.file_attributes() & CLOUD_ONLY != 0 {
                continue;
            }
            dirs[at].3 += meta.len();
            if meta.len() < min || is_protected(&path) {
                continue;
            }
            let seconds = meta.modified().ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map(|d| d.as_secs());
            let date = seconds.and_then(crate::library::local_from_unix).map(|d| d[..10].to_string()).unwrap_or_default();
            out.push(File { size: meta.len(), date, category: category(&path), owner: None, path });
        }
    }
    out.sort_by(|a, b| b.size.cmp(&a.size).then_with(|| a.path.cmp(&b.path)));
    out.truncate(MAX_FILES);
    (out, heavy_folders(dirs, HEAVY))
}

/// Suma cada carpeta a la que la contiene y se queda con las mayores, sin las raíces ni las muy hondas.
fn heavy_folders(mut dirs: Vec<(PathBuf, usize, u32, u64)>, min: u64) -> Vec<Folder> {
    // Las hijas van siempre detrás de su madre: recorriendo al revés llegan completas.
    for i in (0..dirs.len()).rev() {
        let (parent, size) = (dirs[i].1, dirs[i].3);
        if parent != usize::MAX {
            dirs[parent].3 += size;
        }
    }
    let mut out: Vec<Folder> = dirs
        .into_iter()
        .filter(|d| (1..=4).contains(&d.2) && d.3 >= min)
        .map(|d| Folder { path: d.0, size: d.3 })
        .collect();
    out.sort_by(|a, b| b.size.cmp(&a.size).then_with(|| a.path.cmp(&b.path)));
    out.truncate(100);
    out
}

const HEAVY: u64 = 200 << 20;

pub struct Folder {
    pub path: PathBuf,
    pub size: u64,
}

/// `installed` son (carpeta, nombre) de juegos y programas.
pub fn mark_owners(files: &mut [File], installed: &[(String, String)], user_dirs: &[PathBuf]) {
    let with_slash = |p: &str| format!("{}\\", p.trim_end_matches('\\').to_lowercase());
    let mut personal: Vec<String> = user_dirs.iter().map(|d| with_slash(&d.to_string_lossy())).collect();
    personal.extend(env::var("USERPROFILE").ok().map(|p| with_slash(&p)));
    let mut owners: Vec<(String, &str)> = installed
        .iter()
        .filter(|(dir, _)| !dir.is_empty())
        .map(|(dir, name)| (with_slash(dir), name.as_str()))
        // Un programa que declara como suya toda una carpeta personal no es dueño de lo que hay dentro.
        .filter(|(root, _)| root.len() > 3 && !personal.iter().any(|p| p.starts_with(root)))
        .collect();
    owners.sort_by_key(|o| std::cmp::Reverse(o.0.len()));
    for var in ["ProgramFiles", "ProgramFiles(x86)"] {
        if let Ok(dir) = env::var(var) {
            owners.push((with_slash(&dir), "un programa instalado"));
        }
    }
    for file in files {
        let path = lower(&file.path);
        file.owner = owners.iter().find(|o| path.starts_with(&o.0)).map(|o| o.1.to_string());
    }
}

fn hash(path: &Path, max: u64, cancel: &AtomicBool) -> Option<[u8; 32]> {
    let mut reader = fs::File::open(path).ok()?.take(max);
    let mut buf = vec![0u8; 1 << 20];
    let mut handle = BCRYPT_HASH_HANDLE::default();
    let mut out = [0u8; 32];
    unsafe {
        BCryptCreateHash(BCRYPT_SHA256_ALG_HANDLE, &mut handle, None, None, 0).ok().ok()?;
        let done = loop {
            if cancel.load(Ordering::Relaxed) {
                break false;
            }
            match reader.read(&mut buf) {
                Ok(0) => break BCryptFinishHash(handle, &mut out, 0).is_ok(),
                Ok(n) if BCryptHashData(handle, &buf[..n], 0).is_ok() => {}
                _ => break false,
            }
        };
        let _ = BCryptDestroyHash(handle);
        done.then_some(out)
    }
}

fn split_by<K: std::hash::Hash + Eq>(files: Vec<File>, mut key: impl FnMut(&File) -> Option<K>) -> impl Iterator<Item = Vec<File>> {
    let mut groups: HashMap<K, Vec<File>> = HashMap::new();
    for f in files {
        if let Some(k) = key(&f) {
            groups.entry(k).or_default().push(f);
        }
    }
    groups.into_values().filter(|g| g.len() > 1)
}

/// Grupos de copias idénticas: por tamaño, luego por el principio y por último enteros.
/// Cada grupo va del más antiguo al más nuevo; los grupos, del que más sobra al que menos.
pub fn duplicates(files: Vec<File>, cancel: &AtomicBool, mut progress: impl FnMut(&Path)) -> Vec<Vec<File>> {
    let mut out = Vec::new();
    for same_size in split_by(files, |f| Some(f.size)) {
        for same_start in split_by(same_size, |f| hash(&f.path, 64 * 1024, cancel)) {
            out.extend(split_by(same_start, |f| {
                progress(&f.path);
                hash(&f.path, u64::MAX, cancel)
            }));
        }
    }
    for group in &mut out {
        group.sort_by(|a, b| a.date.cmp(&b.date).then_with(|| a.path.cmp(&b.path)));
    }
    out.sort_by_key(|g| std::cmp::Reverse(wasted(g)));
    out
}

pub fn wasted(group: &[File]) -> u64 {
    group.first().map_or(0, |f| f.size * (group.len() as u64 - 1))
}

/// Envía a la Papelera; si algo no cabe, Windows pregunta antes de borrarlo. Devuelve cuántos no se movieron.
pub fn recycle(hwnd: HWND, paths: &[PathBuf]) -> usize {
    let flags = FOF_ALLOWUNDO.0 | FOF_NOCONFIRMATION.0 | FOF_WANTNUKEWARNING.0 | FOF_SILENT.0 | FOF_NOERRORUI.0;
    paths
        .iter()
        .filter(|path| {
            // Una ruta relativa o protegida no se toca.
            if !path.is_absolute() || is_protected(path) || !path.is_file() {
                return true;
            }
            let from: Vec<u16> = path.as_os_str().encode_wide().chain([0, 0]).collect();
            let mut op = SHFILEOPSTRUCTW { hwnd, wFunc: FO_DELETE, pFrom: PCWSTR(from.as_ptr()), fFlags: flags as u16, ..Default::default() };
            let code = unsafe { SHFileOperationW(&mut op) };
            code != 0 || op.fAnyOperationsAborted.as_bool() || path.exists()
        })
        .count()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn carpetas_suman_lo_de_dentro() {
        let dir = |p: &str, parent, depth, size| (PathBuf::from(p), parent, depth, size);
        let dirs = vec![dir("raiz", usize::MAX, 0, 5), dir("a", 0, 1, 10), dir("a/b", 1, 2, 100), dir("c", 0, 1, 3)];
        let found: Vec<(String, u64)> = heavy_folders(dirs, 50).into_iter().map(|f| (f.path.display().to_string(), f.size)).collect();
        assert_eq!(found, [("a".to_string(), 110), ("a/b".to_string(), 100)]);
    }

    #[test]
    fn rutas_protegidas() {
        for p in [r"C:\", r"C:\Windows", r"c:\windows\win.ini", r"D:\$Recycle.Bin\x", r"E:\pagefile.sys", r"C:\Program Files\WindowsApps\a"] {
            assert!(is_protected(Path::new(p)), "{p}");
        }
        assert!(!is_protected(Path::new(r"C:\WindowsMio\a.zip")));
        assert!(!is_protected(Path::new(r"D:\juegos\pagefile.sys.bak")));
        assert_eq!(category(Path::new("a.MKV")), "Vídeos");
        assert_eq!(category(Path::new("a.bin")), OTHER);
    }

    #[test]
    fn busca_duplicados_y_marca_duenos() {
        let root = env::temp_dir().join(format!("el-scan-{}", std::process::id()));
        fs::create_dir_all(root.join("juego")).unwrap();
        fs::create_dir_all(root.join("node_modules")).unwrap();
        let big = vec![7u8; 100_000];
        let mut other = big.clone();
        other[90_000] = 8; // mismo tamaño y mismo principio
        for (name, data) in [("a.zip", &big), (r"juego\b.zip", &big), ("c.zip", &other), (r"node_modules\d.zip", &big)] {
            fs::write(root.join(name), data).unwrap();
        }
        fs::write(root.join("chico"), "x").unwrap();

        let no = AtomicBool::new(false);
        let (mut files, _) = scan(std::slice::from_ref(&root), 1000, &no, |_, _, _| {});
        assert_eq!(files.len(), 3);
        let groups = duplicates(files.clone(), &no, |_| {});
        assert_eq!(groups.len(), 1);
        assert_eq!(groups[0].len(), 2);
        assert_eq!(wasted(&groups[0]), 100_000);

        let installed = [(root.join("juego").to_string_lossy().into_owned(), "Juego".to_string())];
        mark_owners(&mut files, &installed, &[]);
        assert_eq!(files.iter().filter(|f| f.owner.as_deref() == Some("Juego")).count(), 1);
        // Si la "carpeta del juego" contiene una carpeta personal, no cuenta como dueño.
        mark_owners(&mut files, &installed, &[root.join(r"juego\Documentos")]);
        assert!(files.iter().all(|f| f.owner.is_none()));
        fs::remove_dir_all(&root).unwrap();
    }

    // Deja un archivo en la Papelera de verdad: cargo test -- --ignored
    #[test]
    #[ignore]
    fn envia_a_la_papelera() {
        let file = env::temp_dir().join("prueba-papelera-freeblock.txt");
        fs::write(&file, "x").unwrap();
        let system = Path::new(r"C:\Windows\win.ini").to_path_buf();
        assert_eq!(recycle(HWND::default(), &[file.clone(), system.clone()]), 1);
        assert!(!file.exists());
        assert!(system.exists());
    }
}
