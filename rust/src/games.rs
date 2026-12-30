//! Juegos instalados: Steam, Epic, Xbox, registro de Windows y los añadidos a mano.
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use windows::core::{w, PCWSTR};
use windows::Win32::Security::Cryptography::{BCryptHash, BCRYPT_SHA256_ALG_HANDLE};
use windows::Win32::System::Registry::*;

#[derive(Default)]
pub struct Game {
    pub name: String,
    pub platform: String,
    /// URI (steam://, shell:AppsFolder\...) o ruta a un .exe.
    pub target: String,
    pub args: String,
    pub cover: Option<PathBuf>,
    /// Imagen ancha de fondo (Steam).
    pub hero: Option<PathBuf>,
    /// Bytes que declara su tienda; 0 si no se sabe.
    pub size: u64,
    /// Archivo del que sacar el icono cuando no hay carátula.
    pub icon: Option<PathBuf>,
    pub location: String,
    pub steam_id: Option<String>,
    pub manual: bool,
    pub minutes: u64,
    /// Fecha local "aaaa-mm-ddThh:mm:ss", como la guarda la versión en C#.
    pub last_played: Option<String>,
    pub favorite: bool,
}

/// Un programa del registro que no es un juego. `item` guarda nombre, icono, carpeta y cómo abrirlo.
pub struct Program {
    pub item: Game,
    pub publisher: String,
    pub version: String,
    pub bytes: u64,
    /// "aaaa-mm-dd" o vacío.
    pub date: String,
    pub uninstall: String,
}

impl Game {
    pub fn id(&self) -> String {
        format!("{}|{}", self.platform, self.name)
    }
}

/// Cadenas entrecomilladas de un VDF o JSON, ya sin escapes.
fn quoted(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        if c != '"' {
            continue;
        }
        let mut s = String::new();
        while let Some(c) = chars.next() {
            match c {
                '"' => break,
                '\\' => s.extend(chars.next()),
                _ => s.push(c),
            }
        }
        out.push(s);
    }
    out
}

fn values<'a>(tokens: &'a [String], key: &'a str) -> impl Iterator<Item = &'a String> + 'a {
    tokens.windows(2).filter(move |p| p[0].eq_ignore_ascii_case(key)).map(|p| &p[1])
}

fn value<'a>(tokens: &'a [String], key: &'a str) -> &'a str {
    values(tokens, key).next().map_or("", |s| s.as_str())
}

fn registry(root: HKEY, key: PCWSTR, name: PCWSTR) -> Option<PathBuf> {
    let mut buf = [0u16; 520];
    let mut len = std::mem::size_of_val(&buf) as u32;
    let status = unsafe {
        RegGetValueW(root, key, name, RRF_RT_REG_SZ, None, Some(buf.as_mut_ptr().cast()), Some(&mut len))
    };
    if status.is_err() {
        return None;
    }
    let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    Some(PathBuf::from(String::from_utf16_lossy(&buf[..end]).replace('/', "\\")))
}

fn find_file(dir: &Path, names: &[&str], depth: u32) -> Option<PathBuf> {
    if let Some(hit) = names.iter().map(|n| dir.join(n)).find(|p| p.is_file()) {
        return Some(hit);
    }
    if depth == 0 {
        return None;
    }
    fs::read_dir(dir).ok()?.flatten().filter(|e| e.path().is_dir()).find_map(|e| find_file(&e.path(), names, depth - 1))
}

fn steam(out: &mut Vec<Game>) {
    let mut roots: Vec<PathBuf> = [
        registry(HKEY_CURRENT_USER, w!("Software\\Valve\\Steam"), w!("SteamPath")),
        registry(HKEY_LOCAL_MACHINE, w!("SOFTWARE\\WOW6432Node\\Valve\\Steam"), w!("InstallPath")),
    ]
    .into_iter()
    .flatten()
    .collect();
    roots.push(PathBuf::from(r"C:\Program Files (x86)\Steam"));

    let mut libraries = Vec::new();
    for root in &roots {
        let Ok(text) = fs::read_to_string(root.join(r"steamapps\libraryfolders.vdf")) else { continue };
        libraries.push(root.clone());
        libraries.extend(values(&quoted(&text), "path").map(PathBuf::from));
    }

    // Con varias cuentas de Steam se queda con la que más ha jugado.
    let mut minutes = HashMap::new();
    for root in &roots {
        let Ok(users) = fs::read_dir(root.join("userdata")) else { continue };
        for user in users.flatten() {
            if let Ok(text) = fs::read_to_string(user.path().join(r"config\localconfig.vdf")) {
                playtimes(&text, &mut minutes);
            }
        }
    }

    let mut seen = HashSet::new();
    for lib in libraries {
        let Ok(dir) = fs::read_dir(lib.join("steamapps")) else { continue };
        for entry in dir.flatten() {
            let file = entry.file_name().to_string_lossy().into_owned();
            if !file.starts_with("appmanifest_") || !file.ends_with(".acf") {
                continue;
            }
            let Ok(text) = fs::read_to_string(entry.path()) else { continue };
            let tokens = quoted(&text);
            let (id, name) = (value(&tokens, "appid"), value(&tokens, "name"));
            // 228980 son los redistribuibles de Steam, no un juego.
            if id.is_empty() || name.is_empty() || id == "228980" || !seen.insert(id.to_string()) {
                continue;
            }
            let cover = roots.iter().find_map(|r| {
                find_file(&r.join(r"appcache\librarycache").join(id), &["library_600x900.jpg", "library_capsule.jpg"], 2)
            });
            let hero = roots.iter().find_map(|r| find_file(&r.join(r"appcache\librarycache").join(id), &["library_hero.jpg"], 2));
            let dir = value(&tokens, "installdir");
            out.push(Game {
                name: name.to_string(),
                platform: "Steam".into(),
                target: format!("steam://rungameid/{id}"),
                cover,
                hero,
                size: value(&tokens, "SizeOnDisk").parse().unwrap_or(0),
                location: if dir.is_empty() { String::new() } else { lib.join(r"steamapps\common").join(dir).to_string_lossy().into_owned() },
                steam_id: Some(id.to_string()),
                minutes: minutes.get(id).copied().unwrap_or(0),
                last_played: value(&tokens, "LastPlayed").parse().ok().filter(|&t| t > 0).and_then(crate::library::local_from_unix),
                ..Default::default()
            });
        }
    }
}

fn epic(out: &mut Vec<Game>) {
    let Ok(dir) = fs::read_dir(r"C:\ProgramData\Epic\EpicGamesLauncher\Data\Manifests") else { return };
    for entry in dir.flatten().filter(|e| e.path().extension().is_some_and(|x| x == "item")) {
        let Ok(text) = fs::read_to_string(entry.path()) else { continue };
        let t = quoted(&text);
        let name = value(&t, "DisplayName");
        if name.is_empty() {
            continue;
        }
        let app = [value(&t, "CatalogNamespace"), value(&t, "CatalogItemId"), value(&t, "AppName")].join("%3A");
        let target = format!("com.epicgames.launcher://apps/{app}?action=launch&silent=true");
        let location = value(&t, "InstallLocation");
        out.push(Game {
            name: name.to_string(),
            platform: "Epic Games".into(),
            target,
            icon: Some(Path::new(location).join(value(&t, "LaunchExecutable"))),
            location: location.to_string(),
            size: serde_json::from_str::<serde_json::Value>(&text).ok().and_then(|j| j["InstallSize"].as_u64()).unwrap_or(0),
            ..Default::default()
        });
    }
}

/// Minutos por juego de un localconfig.vdf: bloques `"appid" { ... "Playtime" "n" ... }`.
fn playtimes(vdf: &str, out: &mut HashMap<String, u64>) {
    let (mut id, mut previous) = (String::new(), String::new());
    let mut chars = vdf.chars();
    while let Some(c) = chars.next() {
        match c {
            '"' => {
                let mut s = String::new();
                while let Some(c) = chars.next() {
                    match c {
                        '"' => break,
                        '\\' => s.extend(chars.next()),
                        _ => s.push(c),
                    }
                }
                if previous.eq_ignore_ascii_case("Playtime") {
                    if let (false, Ok(n)) = (id.is_empty(), s.parse::<u64>()) {
                        let best = out.entry(id.clone()).or_insert(0);
                        *best = (*best).max(n);
                    }
                }
                previous = s;
            }
            '{' => {
                if !previous.is_empty() && previous.bytes().all(|b| b.is_ascii_digit()) {
                    id = std::mem::take(&mut previous);
                } else {
                    id.clear();
                }
            }
            '}' => id.clear(),
            _ => {}
        }
    }
}

// ---------- Registro de Windows ----------

const PUBLISHERS: [&str; 35] = [
    "valve", "steam", "epic games", "ubisoft", "electronic arts", "riot games", "blizzard", "activision", "rockstar", "gog.com",
    "cd projekt", "bethesda", "bandai namco", "capcom", "square enix", "sega", "2k games", "take-two", "paradox", "devolver",
    "larian", "battlestate", "fromsoftware", "mihoyo", "hoyoverse", "wargaming", "gaijin", "krafton", "mojang",
    "xbox game studios", "playstation", "ea swiss", "electronicarts", "cdprojekt", "2k czech",
];
const GAME_PATHS: [&str; 10] = [
    r"\steamapps\", r"\epic games\", r"\xboxgames\", r"\riot games\", r"\ubisoft game launcher\", r"\ea games\",
    r"\origin games\", r"\gog galaxy\games\", r"\battle.net\", r"\games\",
];
const NOT_GAMES: [&str; 9] = ["launcher", "client", "redistributable", "runtime", "sdk", "driver", "overlay", "anti-cheat", "ubisoft connect"];
const HELPERS: [&str; 12] = ["unins", "uninst", "setup", "install", "crash", "redist", "vc_", "dxsetup", "report", "helper", "update", r"\windows\"];

fn contains_any(text: &str, parts: &[&str]) -> bool {
    parts.iter().any(|p| text.contains(p))
}

fn is_publisher(publisher: &str) -> bool {
    let p = publisher.to_lowercase();
    contains_any(&p, &PUBLISHERS) || p.split(|c: char| !c.is_alphanumeric()).any(|w| w == "ea")
}

/// Plataforma si la entrada parece un juego; None si es un programa.
fn classify(name: &str, publisher: &str, location: &str, uninstall: &str) -> Option<String> {
    let lower = name.trim().to_lowercase();
    if contains_any(&lower, &NOT_GAMES) || ["steam", "gog galaxy", "ea app", "origin", "battle.net"].contains(&lower.as_str()) {
        return None;
    }
    if contains_any(&location.to_lowercase(), &GAME_PATHS) || contains_any(&uninstall.to_lowercase(), &GAME_PATHS) {
        let both = format!("{location} {publisher}").to_lowercase();
        let known = [
            ("ubisoft", "Ubisoft"), ("riot", "Riot Games"), ("ea games", "EA App"), ("origin", "EA App"), ("gog", "GOG"),
            ("battle.net", "Battle.net"), ("blizzard", "Battle.net"), ("epic", "Epic Games"),
        ];
        return Some(known.iter().find(|(k, _)| both.contains(k)).map_or("PC / Otros", |(_, v)| v).to_string());
    }
    is_publisher(publisher).then(|| publisher.to_string())
}

fn usable_exe(path: &Path) -> bool {
    let lower = path.to_string_lossy().to_lowercase();
    lower.ends_with(".exe") && !contains_any(&lower, &HELPERS) && !lower.contains(r"\package cache\") && path.is_file()
}

// shortcut: supone que el .exe más grande es el juego; si falla en alguno, se puede añadir a mano.
fn main_exe(dir: &Path, depth: u32) -> Option<(u64, PathBuf)> {
    let mut best: Option<(u64, PathBuf)> = None;
    for entry in fs::read_dir(dir).ok()?.flatten() {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().to_lowercase();
        let found = if path.is_dir() {
            if depth == 0 { None } else { main_exe(&path, depth - 1) }
        } else if name.ends_with(".exe") && !contains_any(&name, &HELPERS) {
            entry.metadata().ok().map(|m| (m.len(), path))
        } else {
            None
        };
        if found.as_ref().is_some_and(|f| best.as_ref().is_none_or(|b| f.0 > b.0)) {
            best = found;
        }
    }
    best
}

fn argument<'a>(command: &'a str, key: &str) -> Option<&'a str> {
    command.split_whitespace().find_map(|a| a.strip_prefix(key))
}

/// Deduce cómo arrancar un juego a partir de su entrada de desinstalación.
fn resolve(game: &mut Game, key: &str, uninstall: &str, icon: &Path) {
    let ubisoft = key.strip_prefix("Uplay Install ").filter(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()));
    let riot = argument(uninstall, "--uninstall-product=").zip(argument(uninstall, "--uninstall-patchline="));
    // Tarkov se niega a arrancar si no lo abre su propio lanzador.
    let bsg = Path::new(&game.location).parent().map(|p| p.join(r"BsgLauncher\BsgLauncher.exe"));

    if let Some(id) = &game.steam_id {
        game.target = format!("steam://rungameid/{id}");
    } else if let Some(n) = ubisoft {
        game.target = format!("uplay://launch/{n}/0");
    } else if let Some((product, patch)) = riot {
        game.target = crate::system::split_command(uninstall).0.to_string();
        game.args = format!("--launch-product={product} --launch-patchline={patch}");
    } else if let Some(bsg) = bsg.filter(|b| !game.location.is_empty() && b.is_file()) {
        game.target = bsg.to_string_lossy().into_owned();
    } else if usable_exe(icon) {
        game.target = icon.to_string_lossy().into_owned();
    } else if !game.location.is_empty() {
        game.target = main_exe(Path::new(&game.location), 3).map(|f| f.1.to_string_lossy().into_owned()).unwrap_or_default();
    }
}

fn text_value(key: HKEY, name: &str) -> String {
    let wide: Vec<u16> = name.encode_utf16().chain([0]).collect();
    let mut buf = [0u16; 1024];
    let mut len = std::mem::size_of_val(&buf) as u32;
    let status = unsafe {
        RegGetValueW(key, None, PCWSTR(wide.as_ptr()), RRF_RT_REG_SZ, None, Some(buf.as_mut_ptr().cast()), Some(&mut len))
    };
    if status.is_err() {
        return String::new();
    }
    let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..end]).trim().to_string()
}

fn number_value(key: HKEY, name: PCWSTR) -> u32 {
    let (mut n, mut len) = (0u32, 4u32);
    let status = unsafe { RegGetValueW(key, None, name, RRF_RT_REG_DWORD, None, Some((&mut n as *mut u32).cast()), Some(&mut len)) };
    if status.is_err() { 0 } else { n }
}

fn each_entry(mut entry: impl FnMut(HKEY, &str)) {
    const UNINSTALL: PCWSTR = w!(r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall");
    const UNINSTALL32: PCWSTR = w!(r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall");
    for (root, path) in [(HKEY_LOCAL_MACHINE, UNINSTALL), (HKEY_LOCAL_MACHINE, UNINSTALL32), (HKEY_CURRENT_USER, UNINSTALL)] {
        let mut base = HKEY::default();
        if unsafe { RegOpenKeyExW(root, path, 0, KEY_READ, &mut base) }.is_err() {
            continue;
        }
        for index in 0.. {
            let mut name = [0u16; 256];
            let mut len = name.len() as u32;
            let status = unsafe {
                RegEnumKeyExW(base, index, windows::core::PWSTR(name.as_mut_ptr()), &mut len, None, windows::core::PWSTR::null(), None, None)
            };
            if status.is_err() {
                break;
            }
            let mut key = HKEY::default();
            if unsafe { RegOpenKeyExW(base, PCWSTR(name.as_ptr()), 0, KEY_READ, &mut key) }.is_err() {
                continue;
            }
            entry(key, &String::from_utf16_lossy(&name[..len as usize]));
            unsafe { let _ = RegCloseKey(key); }
        }
        unsafe { let _ = RegCloseKey(base); }
    }
}

/// Un juego (con su plataforma) o un programa (sin ella) de una entrada de desinstalación.
fn registry_entry(key: HKEY, sub: &str) -> Option<(Program, bool)> {
    let name = text_value(key, "DisplayName");
    if name.is_empty() || number_value(key, w!("SystemComponent")) == 1 || !text_value(key, "ParentKeyName").is_empty() {
        return None;
    }
    let location = text_value(key, "InstallLocation").replace('"', "").replace('/', "\\");
    let uninstall = text_value(key, "UninstallString");
    let publisher = text_value(key, "Publisher");
    let steam_id = sub.strip_prefix("Steam App ").filter(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit())).map(String::from);
    let platform = if steam_id.is_some() || uninstall.to_lowercase().contains("steam://uninstall") {
        Some("Steam".to_string())
    } else {
        classify(&name, &publisher, &location, &uninstall)
    };
    // DisplayIcon puede venir como `"ruta",0`.
    let mut icon = text_value(key, "DisplayIcon").replace('"', "").replace('/', "\\");
    if let Some((path, n)) = icon.rsplit_once(',') {
        if n.trim().parse::<i32>().is_ok() {
            icon = path.to_string();
        }
    }
    let icon = PathBuf::from(icon);
    let location = if Path::new(&location).is_dir() { location } else { String::new() };
    let is_game = platform.is_some();
    let mut item = Game { name, platform: platform.unwrap_or_default(), location, steam_id, ..Default::default() };
    // Buscar el .exe principal en la carpeta solo compensa con los juegos.
    if is_game {
        resolve(&mut item, sub, &uninstall, &icon);
    } else if usable_exe(&icon) {
        item.target = icon.to_string_lossy().into_owned();
    }
    item.icon = Some(if icon.is_file() { icon } else { PathBuf::from(&item.target) });
    let raw = text_value(key, "InstallDate");
    let date = if raw.len() == 8 && raw.bytes().all(|b| b.is_ascii_digit()) {
        format!("{}-{}-{}", &raw[..4], &raw[4..6], &raw[6..])
    } else {
        String::new()
    };
    let program = Program {
        item,
        publisher,
        version: text_value(key, "DisplayVersion"),
        bytes: u64::from(number_value(key, w!("EstimatedSize"))) * 1024,
        date,
        uninstall,
    };
    Some((program, is_game))
}

fn registry_games(out: &mut Vec<Game>) {
    each_entry(|key, sub| {
        let Some((found, true)) = registry_entry(key, sub) else { return };
        let mut game = found.item;
        game.size = found.bytes;
        if !out.iter().any(|g| g.name.eq_ignore_ascii_case(&game.name) || (game.steam_id.is_some() && g.steam_id == game.steam_id)) {
            out.push(game);
        }
    });
}

/// Programas instalados. Se descartan los que ya salen como juegos.
pub fn programs(games: &[Game]) -> Vec<Program> {
    let mut by_name: HashMap<String, Program> = HashMap::new();
    each_entry(|key, sub| {
        let Some((found, false)) = registry_entry(key, sub) else { return };
        let name = found.item.name.to_lowercase();
        if games.iter().any(|g| g.name.to_lowercase() == name) {
            return;
        }
        // Repetidos en varias ramas: se queda la entrada que declara más tamaño.
        if by_name.get(&name).is_none_or(|old| old.bytes < found.bytes) {
            by_name.insert(name, found);
        }
    });
    by_name.into_values().collect()
}

// ---------- Xbox / Game Pass ----------

/// Nombre de familia de un paquete de la Store: SHA-256 del editor, 8 bytes en base32 de 13 caracteres.
fn package_family(name: &str, publisher: &str) -> Option<String> {
    let bytes: Vec<u8> = publisher.encode_utf16().flat_map(u16::to_le_bytes).collect();
    let mut hash = [0u8; 32];
    unsafe { BCryptHash(BCRYPT_SHA256_ALG_HANDLE, None, &bytes, &mut hash) }.ok().ok()?;
    let bits = (u64::from_be_bytes(hash[..8].try_into().ok()?) as u128) << 1;
    let id: String = (0..13).map(|i| b"0123456789abcdefghjkmnpqrstvwxyz"[((bits >> (60 - 5 * i)) & 31) as usize] as char).collect();
    Some(format!("{name}_{id}"))
}

/// Atributo de la primera etiqueta `tag` de un XML sencillo.
fn attribute(xml: &str, tag: &str, name: &str) -> Option<String> {
    let start = xml.match_indices(&format!("<{tag}")).map(|(i, m)| i + m.len()).find(|&i| xml[i..].starts_with([' ', '\r', '\n', '\t', '/', '>']))?;
    let body = &xml[start..start + xml[start..].find('>')?];
    let from = body.match_indices(&format!("{name}=\"")).find(|(i, _)| body[..*i].ends_with(char::is_whitespace)).map(|(i, m)| i + m.len())?;
    let value = &body[from..from + body[from..].find('"')?];
    Some(value.replace("&quot;", "\"").replace("&apos;", "'").replace("&lt;", "<").replace("&gt;", ">").replace("&amp;", "&"))
}

/// La tienda de Xbox no apunta el tamaño en ningún sitio legible: se suman sus archivos.
fn dir_size(dir: &Path, depth: u32) -> u64 {
    let entries = fs::read_dir(dir).into_iter().flatten().flatten();
    entries
        .map(|e| match e.file_type() {
            Ok(t) if t.is_dir() && depth > 0 => dir_size(&e.path(), depth - 1),
            Ok(t) if t.is_file() => e.metadata().map_or(0, |m| m.len()),
            _ => 0, // enlaces: no se siguen
        })
        .sum()
}

fn xbox(out: &mut Vec<Game>) {
    for letter in 'C'..='Z' {
        let Ok(dirs) = fs::read_dir(format!(r"{letter}:\XboxGames")) else { continue };
        for dir in dirs.flatten() {
            // Sin MicrosoftGame.config no es un juego (p. ej. la carpeta GameSave).
            let content = dir.path().join("Content");
            let Ok(xml) = fs::read_to_string(content.join("MicrosoftGame.config")) else { continue };
            let title = attribute(&xml, "ShellVisuals", "DefaultDisplayName")
                .filter(|t| !t.is_empty() && !t.starts_with("ms-resource"))
                .unwrap_or_else(|| dir.file_name().to_string_lossy().into_owned());
            let logo = attribute(&xml, "ShellVisuals", "Square480x480Logo").or_else(|| attribute(&xml, "ShellVisuals", "StoreLogo"));
            let app = attribute(&xml, "Executable", "Id").unwrap_or_else(|| "Game".into());
            let family = attribute(&xml, "Identity", "Name")
                .zip(attribute(&xml, "Identity", "Publisher"))
                .and_then(|(n, p)| package_family(&n, &p));
            out.push(Game {
                name: title,
                platform: "Xbox / Game Pass".into(),
                target: family.map(|f| format!(r"shell:AppsFolder\{f}!{app}")).unwrap_or_default(),
                icon: logo.map(|l| content.join(l)),
                location: dir.path().to_string_lossy().into_owned(),
                size: dir_size(&dir.path(), 5),
                ..Default::default()
            });
        }
    }
}

pub fn installed() -> Vec<Game> {
    let mut out = Vec::new();
    steam(&mut out);
    epic(&mut out);
    xbox(&mut out);
    registry_games(&mut out);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lee_vdf() {
        let t = quoted("\"libraryfolders\"\n{ \"0\" { \"Path\" \"D:\\\\Steam\" } \"1\" { \"path\" \"E:\\\\J\" } }");
        assert_eq!(values(&t, "path").collect::<Vec<_>>(), [r"D:\Steam", r"E:\J"]);
        assert_eq!(value(&t, "nada"), "");
    }

    #[test]
    fn horas_de_steam() {
        let mut m = HashMap::new();
        playtimes(r#""apps" { "730" { "LastPlayed" "1" "Playtime" "125" } "10" { "x" { } } }"#, &mut m);
        playtimes(r#""730" { "playtime" "5" }"#, &mut m);
        assert_eq!(m.get("730"), Some(&125));
        assert_eq!(m.len(), 1);
    }

    #[test]
    fn clasifica() {
        assert_eq!(classify("Escape from Tarkov", "Battlestate Games", r"C:\Battlestate Games\Escape from Tarkov", ""), Some("Battlestate Games".into()));
        assert_eq!(classify("Anno", "", r"D:\Games\Anno", ""), Some("PC / Otros".into()));
        assert_eq!(classify("Battlestate Games Launcher", "Battlestate Games", "", ""), None);
        assert_eq!(classify("Visor", "Research Tools", "", ""), None);
    }

    #[test]
    fn xbox_familia_y_xml() {
        let publisher = "CN=Microsoft Corporation, O=Microsoft Corporation, L=Redmond, S=Washington, C=US";
        assert_eq!(package_family("Microsoft.WindowsCalculator", publisher).as_deref(), Some("Microsoft.WindowsCalculator_8wekyb3d8bbwe"));
        let xml = "<Game><Identity\n Name=\"A.B\" Publisher=\"CN=&amp;\"/></Game>";
        assert_eq!(attribute(xml, "Identity", "Publisher").as_deref(), Some("CN=&"));
        assert_eq!(attribute(xml, "Identity", "Id"), None);
    }
}
