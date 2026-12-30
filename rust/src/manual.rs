//! Añadir un juego a mano: elegir el .exe y sacar su nombre.
use crate::lang;
use std::path::{Path, PathBuf};
use windows::core::{w, HSTRING, PCWSTR};
use windows::Win32::Foundation::HWND;
use windows::Win32::Storage::FileSystem::{GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW};
use windows::Win32::System::Com::{CoCreateInstance, CoTaskMemFree, CLSCTX_INPROC_SERVER};
use windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
use windows::Win32::UI::Shell::{FileOpenDialog, IFileOpenDialog, SIGDN_FILESYSPATH};

/// El diálogo de Windows para abrir un .exe. `None` si se cancela.
pub fn pick_exe(hwnd: HWND) -> Option<PathBuf> {
    let en = lang::english();
    pick(hwnd, if en { w!("Programs (*.exe)") } else { w!("Programas (*.exe)") }, w!("*.exe"),
        if en { w!("Choose the program that starts the game") } else { w!("Elige el programa que inicia el juego") })
}

pub fn pick_image(hwnd: HWND) -> Option<PathBuf> {
    let en = lang::english();
    pick(hwnd, if en { w!("Images") } else { w!("Imágenes") }, w!("*.jpg;*.jpeg;*.png;*.bmp"),
        if en { w!("Choose a cover (vertical, 600×900)") } else { w!("Elige una carátula (vertical, 600×900)") })
}

fn pick(hwnd: HWND, name: PCWSTR, spec: PCWSTR, title: PCWSTR) -> Option<PathBuf> {
    unsafe {
        let dialog: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER).ok()?;
        dialog.SetFileTypes(&[COMDLG_FILTERSPEC { pszName: name, pszSpec: spec }]).ok()?;
        dialog.SetTitle(title).ok()?;
        dialog.Show(hwnd).ok()?;
        let chosen = dialog.GetResult().ok()?.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
        let path = chosen.to_string().ok().map(PathBuf::from);
        CoTaskMemFree(Some(chosen.0 as *const _));
        path
    }
}

/// La descripción que trae el .exe o, si no tiene, el nombre del archivo.
pub fn name_of(exe: &Path) -> String {
    let stem = || exe.file_stem().unwrap_or_default().to_string_lossy().into_owned();
    description(exe).map(|d| d.trim().to_string()).filter(|d| !d.is_empty()).unwrap_or_else(stem)
}

fn description(exe: &Path) -> Option<String> {
    let path = HSTRING::from(exe.as_os_str());
    unsafe {
        let size = GetFileVersionInfoSizeW(&path, None);
        if size == 0 {
            return None;
        }
        let mut data = vec![0u8; size as usize];
        GetFileVersionInfoW(&path, 0, size, data.as_mut_ptr().cast()).ok()?;
        let query = |key: &str| {
            let key: Vec<u16> = key.encode_utf16().chain([0]).collect();
            let (mut value, mut len) = (std::ptr::null_mut(), 0u32);
            let found = VerQueryValueW(data.as_ptr().cast(), PCWSTR(key.as_ptr()), &mut value, &mut len).as_bool();
            (found && len > 0).then_some((value as *const u16, len as usize))
        };
        // Idioma y página de códigos en los que están los textos.
        let (language, _) = query(r"\VarFileInfo\Translation")?;
        let (language, page) = (*language, *language.add(1));
        let (text, len) = query(&format!(r"\StringFileInfo\{language:04x}{page:04x}\FileDescription"))?;
        let text = std::slice::from_raw_parts(text, len);
        Some(String::from_utf16_lossy(text).trim_end_matches('\0').to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nombre_de_un_exe() {
        let windows = std::env::var("SystemRoot").unwrap();
        let name = name_of(&Path::new(&windows).join("explorer.exe"));
        assert!(!name.is_empty() && name != "explorer", "{name}");
        assert_eq!(name_of(Path::new(r"X:\no\existe\MiJuego.exe")), "MiJuego");
    }
}
