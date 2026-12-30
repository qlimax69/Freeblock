//! Español o inglés. Los dos textos van juntos, donde se usan.
use std::sync::atomic::{AtomicBool, Ordering};

/// [español, inglés].
pub type Text = [&'static str; 2];

static ENGLISH: AtomicBool = AtomicBool::new(false);

pub fn english() -> bool {
    ENGLISH.load(Ordering::Relaxed)
}

pub fn set(english: bool) {
    ENGLISH.store(english, Ordering::Relaxed);
}

pub fn pick(text: Text) -> &'static str {
    text[usize::from(english())]
}

pub fn t(es: &'static str, en: &'static str) -> &'static str {
    pick([es, en])
}

/// `format!` con un texto para cada idioma.
macro_rules! tf {
    ($es:literal, $en:literal $(, $arg:expr)*) => {
        if crate::lang::english() { format!($en $(, $arg)*) } else { format!($es $(, $arg)*) }
    };
}
pub(crate) use tf;

/// Nombres que se guardan o comparan en español y solo se traducen al enseñarlos.
const NAMES: [Text; 23] = [
    ["Vídeos", "Videos"],
    ["Comprimidos e ISOs", "Archives and ISOs"],
    ["Instaladores", "Installers"],
    ["Imágenes", "Images"],
    ["Audio", "Audio"],
    ["Documentos", "Documents"],
    ["Otros pesados", "Other large files"],
    ["PC / Otros", "PC / Other"],
    ["Añadido a mano", "Added by hand"],
    ["Solo tu usuario", "Only you"],
    ["Todos los usuarios", "All users"],
    ["Carpeta Inicio", "Startup folder"],
    ["Carpeta Inicio común", "Shared Startup folder"],
    ["Libre", "Free"],
    ["Sin identificar", "Unidentified"],
    ["Consola", "Console"],
    ["Mapa", "Map"],
    ["Jugar", "Play"],
    ["Carpeta", "Folder"],
    ["Desinstalar", "Uninstall"],
    ["Ver programas", "See programs"],
    ["Ver archivos", "See files"],
    ["Escanear el disco", "Scan the drive"],
];

/// El mismo texto si no está en la lista.
pub fn name(spanish: &str) -> &str {
    if !english() {
        return spanish;
    }
    NAMES.iter().find(|n| n[0] == spanish).map_or(spanish, |n| n[1])
}
