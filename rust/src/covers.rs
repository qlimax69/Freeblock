//! Carátulas: la que ponga el usuario y, si un juego no tiene, la de la tienda de Steam.
use crate::games::Game;
use crate::update::download;
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::time::Duration;
use std::{fs, io};

/// Lo que se sabe de un juego para buscarle carátula en segundo plano.
pub struct Job {
    key: String,
    name: String,
    steam_id: Option<String>,
}

/// Tras preguntar sin éxito se vuelve a intentar pasado este tiempo.
const RETRY: Duration = Duration::from_secs(7 * 24 * 60 * 60);

fn folder() -> Option<PathBuf> {
    Some(PathBuf::from(std::env::var_os("APPDATA")?).join("Freeblock").join("caratulas"))
}

/// El id del juego como nombre de archivo.
pub fn key(game: &Game) -> String {
    game.id().chars().take(100).map(|c| if c.is_alphanumeric() { c } else { '_' }).collect()
}

fn mine(dir: &Path, key: &str) -> PathBuf {
    dir.join(format!("{key}.mia"))
}

pub fn has_mine(game: &Game) -> bool {
    folder().is_some_and(|d| mine(&d, &key(game)).is_file())
}

/// La del usuario manda sobre todo; la descargada solo rellena huecos.
fn apply_from(dir: &Path, game: &mut Game) {
    let key = key(game);
    let found = |path: PathBuf| path.is_file().then_some(path);
    if let Some(path) = found(mine(dir, &key)) {
        game.cover = Some(path);
    } else if game.cover.is_none() {
        game.cover = found(dir.join(format!("{key}.jpg")));
    }
    if game.hero.is_none() {
        game.hero = found(dir.join(format!("{key}.hero")));
    }
}

pub fn apply(games: &mut [Game]) {
    if let Some(dir) = folder() {
        games.iter_mut().for_each(|g| apply_from(&dir, g));
    }
}

fn is_image(data: &[u8]) -> bool {
    data.starts_with(&[0xFF, 0xD8, 0xFF]) || data.starts_with(b"\x89PNG") || data.starts_with(b"BM")
}

/// Guarda una copia: la original se puede mover o borrar.
pub fn set(key: &str, image: &Path) -> io::Result<()> {
    let data = fs::read(image)?;
    if !is_image(&data) {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let dir = folder().ok_or(io::ErrorKind::NotFound)?;
    fs::create_dir_all(&dir)?;
    fs::write(mine(&dir, key), data)
}

pub fn remove(key: &str) -> io::Result<()> {
    fs::remove_file(mine(&folder().ok_or(io::ErrorKind::NotFound)?, key))
}

/// Los juegos a los que les falta carátula o fondo.
pub fn missing(games: &[Game]) -> Vec<Job> {
    games
        .iter()
        .filter(|g| g.cover.is_none() || g.hero.is_none())
        .map(|g| Job { key: key(g), name: g.name.clone(), steam_id: g.steam_id.clone() })
        .collect()
}

/// Palabras en minúsculas, sin símbolos ni la edición del final, para comparar nombres.
fn plain(name: &str) -> String {
    let lower = name.to_lowercase().replace(['\'', '’'], "");
    let mut words: Vec<&str> = lower.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).collect();
    while words.len() > 1 && ["edition", "standard", "deluxe", "ultimate", "gold", "goty"].contains(words.last().unwrap_or(&"")) {
        words.pop();
    }
    words.join(" ")
}

/// Solo vale el mismo nombre: ante la duda es mejor el icono que la carátula de otro juego.
fn pick_id(json: &Value, name: &str) -> Option<u64> {
    let wanted = plain(name);
    let items = json["items"].as_array()?;
    items.iter().find(|i| i["type"] == "app" && i["name"].as_str().is_some_and(|n| plain(n) == wanted))?["id"].as_u64()
}

fn encode(text: &str) -> String {
    text.bytes().map(|b| if b.is_ascii_alphanumeric() { (b as char).to_string() } else { format!("%{b:02X}") }).collect()
}

fn ask(url: &str) -> Option<Value> {
    serde_json::from_slice(&download(url)?).ok()
}

/// Los nombres de archivo de las imágenes nuevas de Steam llevan un código: hay que preguntarlos.
fn image_urls(id: u64) -> Option<[Option<String>; 2]> {
    let input = format!(r#"{{"ids":[{{"appid":{id}}}],"context":{{"language":"english","country_code":"US"}},"data_request":{{"include_assets":true}}}}"#);
    let json = ask(&format!("https://api.steampowered.com/IStoreBrowseService/GetItems/v1/?input_json={}", encode(&input)))?;
    let assets = &json["response"]["store_items"][0]["assets"];
    let format = assets["asset_url_format"].as_str().unwrap_or_default();
    let url = |names: &[&str]| {
        let file = names.iter().find_map(|n| assets[*n].as_str()).filter(|_| format.contains("${FILENAME}"))?;
        Some(format!("https://shared.steamstatic.com/store_item_assets/{}", format.replace("${FILENAME}", file)))
    };
    Some([url(&["library_capsule_2x", "library_capsule"]), url(&["library_hero"])])
}

/// `None` si no ha habido respuesta: así no se apunta y se reintenta al próximo arranque.
fn fetch_one(dir: &Path, job: &Job) -> Option<bool> {
    let id = match &job.steam_id {
        Some(id) => id.parse().ok(),
        None => {
            let term = encode(&job.name.replace(['™', '®', '©'], ""));
            pick_id(&ask(&format!("https://store.steampowered.com/api/storesearch/?term={term}&cc=us&l=english"))?, &job.name)
        }
    };
    let Some(id) = id else { return Some(false) };
    let mut new = false;
    for (url, extension) in image_urls(id)?.into_iter().zip(["jpg", "hero"]) {
        let path = dir.join(format!("{}.{extension}", job.key));
        if let Some(url) = url.filter(|_| !path.is_file()) {
            let data = download(&url).filter(|d| is_image(d))?;
            fs::write(path, data).ok()?;
            new = true;
        }
    }
    Some(new)
}

fn fetch_into(dir: &Path, jobs: &[Job]) -> bool {
    if fs::create_dir_all(dir).is_err() {
        return false;
    }
    let mut new = false;
    for job in jobs {
        let seen = dir.join(format!("{}.visto", job.key));
        let recent = fs::metadata(&seen).and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok()).is_some_and(|age| age < RETRY);
        if recent {
            continue;
        }
        if let Some(got) = fetch_one(dir, job) {
            new |= got;
            let _ = fs::write(seen, []);
        }
    }
    new
}

/// Va en un hilo aparte. `true` si ha llegado alguna imagen nueva.
pub fn fetch(jobs: Vec<Job>) -> bool {
    folder().is_some_and(|dir| fetch_into(&dir, &jobs))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn solo_el_mismo_juego() {
        let json = serde_json::json!({ "items": [
            { "type": "app", "name": "Grand Theft Auto: Vice City", "id": 1 },
            { "type": "app", "name": "Red Dead Redemption 2", "id": 2 },
        ] });
        assert_eq!(pick_id(&json, "Red Dead Redemption™ 2: Ultimate Edition"), Some(2));
        assert_eq!(pick_id(&json, "Grand Theft Auto VI"), None);
        assert_eq!(pick_id(&json, "Red Dead Redemption"), None);
        assert_eq!(plain("Assassin's Creed"), "assassins creed");
        assert_eq!(encode("a b&{"), "a%20b%26%7B");
    }

    #[test]
    fn la_del_usuario_manda_y_la_descargada_rellena() {
        let dir = std::env::temp_dir().join(format!("fb-caratulas-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let mut game = Game { name: "A: B".into(), platform: "PC / Otros".into(), ..Default::default() };
        let key = key(&game);
        assert!(!key.contains([':', '/', '|']));
        fs::write(dir.join(format!("{key}.jpg")), "x").unwrap();
        apply_from(&dir, &mut game);
        assert_eq!(game.cover, Some(dir.join(format!("{key}.jpg"))));
        fs::write(mine(&dir, &key), "x").unwrap();
        apply_from(&dir, &mut game);
        assert_eq!(game.cover, Some(mine(&dir, &key)));
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    #[ignore = "usa la red"]
    fn descarga_de_steam() {
        let dir = std::env::temp_dir().join(format!("fb-descarga-{}", std::process::id()));
        let jobs: Vec<Job> = ["Red Dead Redemption 2", "Escape from Tarkov"]
            .iter()
            .enumerate()
            .map(|(i, name)| Job { key: i.to_string(), name: name.to_string(), steam_id: None })
            .collect();
        assert!(fetch_into(&dir, &jobs));
        for file in ["0.jpg", "0.hero", "1.jpg", "1.hero"] {
            assert!(dir.join(file).is_file(), "{file}");
        }
        fs::remove_dir_all(dir).unwrap();
    }
}
