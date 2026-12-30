//! Programas de arranque, con el mismo interruptor que el Administrador de tareas.
use std::path::{Path, PathBuf};
use std::{fs, io};
use windows::core::{w, GUID, PCWSTR, PWSTR};
use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::System::Registry::*;
use windows::Win32::System::SystemInformation::GetSystemTimeAsFileTime;
use windows::Win32::UI::Shell::*;

const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const RUN32: &str = r"Software\WOW6432Node\Microsoft\Windows\CurrentVersion\Run";
const APPROVED: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\";
/// Nombre propio: la versión en C# usa "Freeblock" y no hay que pisarlo.
const OWN: &str = "FreeblockRust";

pub struct Item {
    pub name: String,
    pub command: String,
    pub source: &'static str,
    pub enabled: bool,
    machine: bool,
    approved: String,
    value: String,
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

fn root(machine: bool) -> HKEY {
    if machine { HKEY_LOCAL_MACHINE } else { HKEY_CURRENT_USER }
}

/// Nombres y textos de los valores de una clave.
fn values(machine: bool, path: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let mut key = HKEY::default();
    if unsafe { RegOpenKeyExW(root(machine), PCWSTR(wide(path).as_ptr()), 0, KEY_READ, &mut key) }.is_err() {
        return out;
    }
    for index in 0.. {
        let mut name = vec![0u16; 16384];
        let mut len = name.len() as u32;
        let status = unsafe { RegEnumValueW(key, index, PWSTR(name.as_mut_ptr()), &mut len, None, None, None, None) };
        if status.is_err() {
            break;
        }
        if len == 0 {
            continue;
        }
        let mut data = vec![0u16; 4096];
        let mut bytes = (data.len() * 2) as u32;
        let read = unsafe {
            RegGetValueW(key, None, PCWSTR(name.as_ptr()), RRF_RT_REG_SZ, None, Some(data.as_mut_ptr().cast()), Some(&mut bytes))
        };
        let text = if read.is_ok() {
            String::from_utf16_lossy(&data[..data.iter().position(|&c| c == 0).unwrap_or(0)])
        } else {
            String::new()
        };
        out.push((String::from_utf16_lossy(&name[..len as usize]), text));
    }
    unsafe { let _ = RegCloseKey(key); }
    out
}

/// Desactivado si el primer byte es impar. Sin dato, está activado.
fn is_enabled(state: &[u8]) -> bool {
    state.first().is_none_or(|b| b & 1 == 0)
}

fn read_state(machine: bool, approved: &str, value: &str) -> bool {
    let mut data = [0u8; 64];
    let mut len = data.len() as u32;
    let (path, name) = (wide(approved), wide(value));
    let status = unsafe {
        RegGetValueW(root(machine), PCWSTR(path.as_ptr()), PCWSTR(name.as_ptr()), RRF_RT_REG_BINARY, None, Some(data.as_mut_ptr().cast()), Some(&mut len))
    };
    status.is_err() || is_enabled(&data[..len as usize])
}

pub(crate) fn known_folder(id: GUID) -> Option<PathBuf> {
    unsafe {
        let text = SHGetKnownFolderPath(&id, KF_FLAG_DEFAULT, None).ok()?;
        let path = PathBuf::from(String::from_utf16_lossy(text.as_wide()));
        CoTaskMemFree(Some(text.0 as *const _));
        Some(path)
    }
}

pub fn items() -> Vec<Item> {
    let mut list = Vec::new();
    let mut add = |name: String, value: String, command: String, source, machine: bool, approved: &str| {
        let approved = format!("{APPROVED}{approved}");
        let enabled = read_state(machine, &approved, &value);
        list.push(Item { name, command, source, enabled, machine, approved, value });
    };
    for (machine, path, approved, source) in [
        (false, RUN, "Run", "Solo tu usuario"),
        (true, RUN, "Run", "Todos los usuarios"),
        (true, RUN32, "Run32", "Todos los usuarios"),
    ] {
        for (name, command) in values(machine, path) {
            add(name.clone(), name, command, source, machine, approved);
        }
    }
    for (machine, id, source) in [(false, FOLDERID_Startup, "Carpeta Inicio"), (true, FOLDERID_CommonStartup, "Carpeta Inicio común")] {
        let Some(dir) = known_folder(id) else { continue };
        for entry in fs::read_dir(dir).into_iter().flatten().flatten() {
            let file = entry.file_name().to_string_lossy().into_owned();
            if entry.path().is_file() && !file.eq_ignore_ascii_case("desktop.ini") {
                let name = Path::new(&file).file_stem().unwrap_or_default().to_string_lossy().into_owned();
                add(name, file, entry.path().display().to_string(), source, machine, "StartupFolder");
            }
        }
    }
    list.sort_by_cached_key(|i| i.name.to_lowercase());
    list
}

pub(crate) fn write(machine: bool, path: &str, name: &str, kind: REG_VALUE_TYPE, data: Option<&[u8]>) -> io::Result<()> {
    let (path, name) = (wide(path), wide(name));
    let mut key = HKEY::default();
    let check = |e: windows::Win32::Foundation::WIN32_ERROR| {
        if e.is_ok() { Ok(()) } else { Err(io::Error::from_raw_os_error(e.0 as i32)) }
    };
    unsafe {
        check(RegCreateKeyExW(root(machine), PCWSTR(path.as_ptr()), 0, w!(""), REG_OPTION_NON_VOLATILE, KEY_SET_VALUE, None, &mut key, None))?;
        let result = match data {
            Some(data) => RegSetValueExW(key, PCWSTR(name.as_ptr()), 0, kind, Some(data)),
            None => RegDeleteValueW(key, PCWSTR(name.as_ptr())),
        };
        let _ = RegCloseKey(key);
        // Borrar lo que ya no está no es un fallo.
        if data.is_none() && result == windows::Win32::Foundation::ERROR_FILE_NOT_FOUND {
            return Ok(());
        }
        check(result)
    }
}

/// Activa o desactiva sin borrar la entrada. Las de todos los usuarios piden ser administrador.
pub fn set_enabled(item: &mut Item, enabled: bool) -> io::Result<()> {
    let mut state = [0u8; 12];
    state[0] = if enabled { 2 } else { 3 };
    if !enabled {
        let now = unsafe { GetSystemTimeAsFileTime() };
        state[4..8].copy_from_slice(&now.dwLowDateTime.to_le_bytes());
        state[8..].copy_from_slice(&now.dwHighDateTime.to_le_bytes());
    }
    write(item.machine, &item.approved, &item.value, REG_BINARY, Some(&state))?;
    item.enabled = enabled;
    Ok(())
}

pub fn starts_with_windows() -> bool {
    values(false, RUN).iter().any(|v| v.0 == OWN)
}

pub fn set_starts_with_windows(exe: &Path, enabled: bool) -> io::Result<()> {
    let command = wide(&format!("\"{}\" --segundo-plano", exe.display()));
    let bytes: Vec<u8> = command.iter().flat_map(|c| c.to_le_bytes()).collect();
    write(false, RUN, OWN, REG_SZ, enabled.then_some(bytes.as_slice()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn estado_de_arranque() {
        assert!(is_enabled(&[]));
        assert!(is_enabled(&[2, 0, 0]));
        assert!(!is_enabled(&[3, 0, 0]));
    }

    // Escribe en el registro y lo deja como estaba: cargo test -- --ignored
    #[test]
    #[ignore]
    fn activa_y_desactiva_una_entrada_de_prueba() {
        let name = "PruebaFreeblockRust";
        let approved = format!("{APPROVED}Run");
        let mut item = Item { name: name.into(), command: String::new(), source: "", enabled: true, machine: false, approved: approved.clone(), value: name.into() };
        set_enabled(&mut item, false).unwrap();
        assert!(!read_state(false, &approved, name));
        set_enabled(&mut item, true).unwrap();
        assert!(read_state(false, &approved, name));
        write(false, &approved, name, REG_BINARY, None).unwrap();
        write(false, &approved, name, REG_BINARY, None).unwrap(); // ya borrada
    }
}
