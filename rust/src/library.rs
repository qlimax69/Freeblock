//! Favoritos, horas y juegos añadidos a mano, en %APPDATA%\Freeblock\ajustes.json.
use crate::games::{self, Game};
use crate::lang::{self, tf};
use windows::Win32::Globalization::GetUserDefaultUILanguage;
use serde_json::{json, Map, Value};
use std::{fs, io, path::{Path, PathBuf}};
use windows::Win32::Foundation::{CloseHandle, FILETIME, SYSTEMTIME};
use windows::Win32::System::Diagnostics::ToolHelp::*;
use windows::Win32::System::SystemInformation::GetLocalTime;
use windows::Win32::System::Threading::*;
use windows::Win32::System::Time::{FileTimeToSystemTime, SystemTimeToTzSpecificLocalTime};

fn file() -> Option<PathBuf> {
    Some(PathBuf::from(std::env::var_os("APPDATA")?).join("Freeblock").join("ajustes.json"))
}

fn read(path: &Path) -> io::Result<Map<String, Value>> {
    match fs::read_to_string(path) {
        Ok(text) => Ok(serde_json::from_str(text.trim_start_matches('\u{feff}'))?),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Map::new()),
        Err(e) => Err(e),
    }
}

/// Relee antes de escribir y conserva lo que no toca. Si el archivo no se entiende, no lo pisa.
fn update_file(path: &Path, change: impl FnOnce(&mut Map<String, Value>)) -> io::Result<()> {
    let mut settings = read(path)?;
    change(&mut settings);
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("json.tmp-rs");
    fs::write(&tmp, serde_json::to_vec(&settings)?)?;
    fs::rename(&tmp, path)
}

fn update(change: impl FnOnce(&mut Map<String, Value>)) -> io::Result<()> {
    update_file(&file().ok_or(io::ErrorKind::NotFound)?, change)
}

pub fn palette() -> String {
    let settings = file().and_then(|f| read(&f).ok()).unwrap_or_default();
    settings.get("Palette").and_then(Value::as_str).unwrap_or_default().to_string()
}

pub fn set_palette(key: &str) -> io::Result<()> {
    update(|s| {
        s.insert("Palette".into(), json!(key));
    })
}

/// El elegido y, la primera vez, el de Windows.
pub fn english() -> bool {
    let settings = file().and_then(|f| read(&f).ok()).unwrap_or_default();
    match settings.get("Language").and_then(Value::as_str) {
        Some(code) => code == "en",
        // 0x0A es español, en cualquiera de sus variantes.
        None => unsafe { GetUserDefaultUILanguage() & 0x3FF != 0x0A },
    }
}

pub fn set_english(english: bool) -> io::Result<()> {
    update(|s| {
        s.insert("Language".into(), json!(if english { "en" } else { "es" }));
    })
}

/// La última versión que se abrió, y si ya había ajustes (no es la primera vez).
pub fn last_version() -> (Option<String>, bool) {
    let settings = file().and_then(|f| read(&f).ok());
    let used = settings.as_ref().is_some_and(|s| !s.is_empty());
    (settings.and_then(|s| Some(s.get("LastVersion")?.as_str()?.to_string())), used)
}

pub fn set_last_version(version: &str) -> io::Result<()> {
    update(|s| {
        s.insert("LastVersion".into(), json!(version));
    })
}

pub fn close_to_tray() -> bool {
    let settings = file().and_then(|f| read(&f).ok()).unwrap_or_default();
    settings.get("CloseToTray").and_then(Value::as_bool).unwrap_or(false)
}

pub fn set_close_to_tray(on: bool) -> io::Result<()> {
    update(|s| {
        s.insert("CloseToTray".into(), json!(on));
    })
}

pub fn interface() -> String {
    let settings = file().and_then(|f| read(&f).ok()).unwrap_or_default();
    settings.get("Interface").and_then(Value::as_str).unwrap_or_default().to_string()
}

pub fn set_interface(key: &str) -> io::Result<()> {
    update(|s| {
        s.insert("Interface".into(), json!(key));
    })
}

pub fn cover_view() -> bool {
    let settings = file().and_then(|f| read(&f).ok()).unwrap_or_default();
    settings.get("CoverView").and_then(Value::as_bool).unwrap_or(true)
}

pub fn set_cover_view(covers: bool) -> io::Result<()> {
    update(|s| {
        s.insert("CoverView".into(), json!(covers));
    })
}

fn push_manual(settings: &mut Map<String, Value>, name: &str, exe: &str) {
    if let Some(list) = settings.entry("ManualGames").or_insert_with(|| json!([])).as_array_mut() {
        list.push(json!({ "Name": name, "Exe": exe }));
    }
}

fn drop_manual(settings: &mut Map<String, Value>, exe: &str) {
    if let Some(list) = settings.get_mut("ManualGames").and_then(Value::as_array_mut) {
        list.retain(|g| !g["Exe"].as_str().is_some_and(|e| e.eq_ignore_ascii_case(exe)));
    }
}

pub fn add_manual(name: &str, exe: &str) -> io::Result<()> {
    update(|s| push_manual(s, name, exe))
}

pub fn remove_manual(exe: &str) -> io::Result<()> {
    update(|s| drop_manual(s, exe))
}

pub fn set_favorite(id: &str, favorite: bool) -> io::Result<()> {
    update(|s| {
        let list = s.entry("Favorites").or_insert_with(|| json!([]));
        if let Some(list) = list.as_array_mut() {
            list.retain(|v| v.as_str() != Some(id));
            if favorite {
                list.push(json!(id));
            }
        }
    })
}

/// Apunta una partida; `minutes` son los totales, solo para juegos que no son de Steam.
pub fn record_play(plays: &[(String, u64)]) -> io::Result<()> {
    let now = now();
    update(|s| {
        for (id, minutes) in plays {
            if let Some(map) = s.entry("PlayMinutes").or_insert_with(|| json!({})).as_object_mut() {
                map.insert(id.clone(), json!(minutes));
            }
            if let Some(map) = s.entry("LastPlayed").or_insert_with(|| json!({})).as_object_mut() {
                map.insert(id.clone(), json!(now));
            }
        }
    })
}

/// Juegos detectados más los añadidos a mano, con lo guardado, ordenados.
pub fn load() -> Vec<Game> {
    let mut list = games::installed();
    let settings = file().and_then(|f| read(&f).ok()).unwrap_or_default();
    for manual in settings.get("ManualGames").and_then(Value::as_array).into_iter().flatten() {
        let (Some(name), Some(exe)) = (manual["Name"].as_str(), manual["Exe"].as_str()) else { continue };
        list.push(Game {
            name: name.into(),
            platform: "Añadido a mano".into(),
            target: exe.into(),
            icon: Some(exe.into()),
            location: Path::new(exe).parent().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default(),
            manual: true,
            ..Default::default()
        });
    }
    crate::covers::apply(&mut list);
    for game in &mut list {
        let id = game.id();
        game.favorite = settings.get("Favorites").and_then(Value::as_array).is_some_and(|f| f.iter().any(|v| v.as_str() == Some(&id)));
        if game.steam_id.is_none() {
            game.minutes = settings.get("PlayMinutes").and_then(|m| m[&id].as_u64()).unwrap_or(0);
            game.last_played = settings.get("LastPlayed").and_then(|m| m[&id].as_str()).map(String::from);
        }
    }
    sort(&mut list);
    list
}

/// Favoritos, luego lo jugado hace menos, luego por nombre.
pub fn sort(list: &mut [Game]) {
    list.sort_by_cached_key(|g| (!g.favorite, std::cmp::Reverse(g.last_played.clone()), g.name.to_lowercase()));
}

fn format_time(t: SYSTEMTIME) -> String {
    format!("{:04}-{:02}-{:02}T{:02}:{:02}:{:02}", t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond)
}

pub fn now() -> String {
    format_time(unsafe { GetLocalTime() })
}

pub fn local_from_unix(seconds: u64) -> Option<String> {
    let ticks = seconds.checked_add(11_644_473_600)?.checked_mul(10_000_000)?;
    let ft = FILETIME { dwLowDateTime: ticks as u32, dwHighDateTime: (ticks >> 32) as u32 };
    let (mut utc, mut local) = (SYSTEMTIME::default(), SYSTEMTIME::default());
    unsafe {
        FileTimeToSystemTime(&ft, &mut utc).ok()?;
        SystemTimeToTzSpecificLocalTime(None, &utc, &mut local).ok()?;
    }
    Some(format_time(local))
}

/// Número de día de una fecha "aaaa-mm-dd...", para restar fechas.
fn day_number(date: &str) -> Option<i64> {
    let mut parts = date.get(..10)?.split('-').map(|p| p.parse::<i64>().ok());
    let (y, m, d) = (parts.next()??, parts.next()??, parts.next()??);
    let y = if m < 3 { y - 1 } else { y };
    let m = if m < 3 { m + 12 } else { m };
    Some(365 * y + y / 4 - y / 100 + y / 400 + (153 * (m - 3) + 2) / 5 + d)
}

pub fn usage(minutes: u64, last: Option<&str>, today: &str) -> String {
    let played = match minutes {
        0 => String::new(),
        1..=59 => format!("{minutes} min"),
        _ => format!("{} h", (minutes + 30) / 60),
    };
    let en = lang::english();
    let when = last.and_then(|l| Some(day_number(today)? - day_number(l)?)).map(|days| match days {
        ..=0 => lang::t("hoy", "today").to_string(),
        1 => lang::t("ayer", "yesterday").to_string(),
        2..=59 => tf!("hace {days} días", "{days} days ago"),
        60..=729 => tf!("hace {} meses", "{} months ago", days / 30),
        _ => tf!("hace {} años", "{} years ago", days / 365),
    });
    match (played.is_empty(), when) {
        (true, None) => if en { "No playtime yet" } else { "Sin partidas registradas" }.into(),
        (true, Some(w)) => tf!("Jugado {w}", "Played {w}"),
        (false, None) => played,
        (false, Some(w)) => format!("{played} · {w}"),
    }
}

pub fn running_exes() -> Vec<String> {
    let mut out = Vec::new();
    unsafe {
        let Ok(snapshot) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return out };
        let mut entry = PROCESSENTRY32W { dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut more = Process32FirstW(snapshot, &mut entry).is_ok();
        while more {
            if let Ok(process) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, entry.th32ProcessID) {
                let mut buf = [0u16; 1024];
                let mut len = buf.len() as u32;
                if QueryFullProcessImageNameW(process, PROCESS_NAME_WIN32, windows::core::PWSTR(buf.as_mut_ptr()), &mut len).is_ok() {
                    out.push(String::from_utf16_lossy(&buf[..len as usize]).to_lowercase());
                }
                let _ = CloseHandle(process);
            }
            more = Process32NextW(snapshot, &mut entry).is_ok();
        }
        let _ = CloseHandle(snapshot);
    }
    out
}

/// `exes` en minúsculas. Uno añadido a mano solo cuenta por su .exe: su carpeta puede ser compartida.
pub fn is_running(game: &Game, exes: &[String]) -> bool {
    if game.manual || game.location.is_empty() {
        return exes.contains(&game.target.to_lowercase());
    }
    let root = format!("{}\\", game.location.trim_end_matches('\\').to_lowercase());
    root.len() > 4 && exes.iter().any(|e| e.starts_with(&root))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn juegos_a_mano() {
        let mut settings = Map::new();
        push_manual(&mut settings, "Uno", r"C:\a\uno.exe");
        push_manual(&mut settings, "Dos", r"C:\a\dos.exe");
        drop_manual(&mut settings, r"c:\A\UNO.exe");
        assert_eq!(settings["ManualGames"], json!([{ "Name": "Dos", "Exe": r"C:\a\dos.exe" }]));
    }

    #[test]
    fn uso() {
        assert_eq!(usage(0, None, "2026-12-30T00:00:00"), "Sin partidas registradas");
        assert_eq!(usage(90, Some("2026-12-29T23:00:00"), "2026-12-30T01:00:00"), "2 h · ayer");
        assert_eq!(usage(5, Some("2026-02-28T10:00:00"), "2026-03-01T01:00:00"), "5 min · ayer");
    }

    #[test]
    fn guardar_conserva_y_no_pisa_lo_roto() {
        let path = std::env::temp_dir().join(format!("el-prueba-{}.json", std::process::id()));
        fs::write(&path, r#"{"Palette":"menta","Favorites":["a"]}"#).unwrap();
        update_file(&path, |s| { s.insert("CoverView".into(), json!(true)); }).unwrap();
        assert_eq!(read(&path).unwrap()["Palette"], "menta");
        fs::write(&path, "{roto").unwrap();
        assert!(update_file(&path, |_| {}).is_err());
        assert_eq!(fs::read_to_string(&path).unwrap(), "{roto");
        fs::remove_file(&path).unwrap();
    }
}
