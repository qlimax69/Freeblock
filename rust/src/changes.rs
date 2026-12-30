//! Novedades de cada versión: salen una vez, al abrir la app recién actualizada.
use crate::lang::{self, tf, Text};
use crate::update::parse;

/// La más nueva primero. Hay un test que obliga a añadir la de cada versión.
const CHANGES: [(&str, &[Text]); 3] = [
    ("0.5.0", &[
        ["Los juegos sin carátula la buscan solos en Steam, aunque no sean de Steam.", "Games without a cover now find one on Steam, even if they are not Steam games."],
        ["Puedes poner tu propia carátula: botón Carátula… o Ctrl+I.", "You can set your own cover: Cover… button or Ctrl+I."],
    ]),
    ("0.4.0", &[
        ["Al actualizar, esta ventana te cuenta lo que ha cambiado.", "After an update, this window tells you what has changed."],
    ]),
    ("0.3.0", &[
        ["La app está en español e inglés: Ajustes > Idioma · Language.", "The app is available in Spanish and English: Settings > Idioma · Language."],
        ["Nueva pestaña Ayuda, que explica cada apartado.", "New Help tab explaining each section."],
        ["Botón para buscar actualizaciones en Ajustes.", "Button to check for updates in Settings."],
    ]),
];
/// Más no cabrían en la pantalla.
const SHOWN: usize = 3;

/// El texto del diálogo con lo que hay desde `last`. Sin ese dato, solo lo de esta versión.
pub fn since(last: Option<&str>, current: &str) -> Option<String> {
    let (current_number, last) = (parse(current)?, last.and_then(parse));
    let fresh: Vec<_> = CHANGES
        .iter()
        .filter(|(version, _)| {
            parse(version).is_some_and(|v| v <= current_number && last.map_or(v == current_number, |l| v > l))
        })
        .take(SHOWN)
        .collect();
    if fresh.is_empty() {
        return None;
    }
    let blocks: Vec<String> = fresh
        .iter()
        .map(|(version, items)| {
            let lines: Vec<String> = items.iter().map(|&i| format!("•  {}", lang::pick(i))).collect();
            let title = if fresh.len() > 1 { tf!("Versión {version}\n", "Version {version}\n") } else { String::new() };
            title + &lines.join("\n")
        })
        .collect();
    Some(tf!("Novedades de Freeblock {current}\n\n{}", "What's new in Freeblock {current}\n\n{}", blocks.join("\n\n")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn solo_lo_que_no_se_ha_visto() {
        assert_eq!(CHANGES[0].0, env!("CARGO_PKG_VERSION"), "faltan las novedades de esta versión");
        assert_eq!(since(Some("0.4.0"), "0.4.0"), None);
        let both = since(Some("0.2.1"), "0.4.0").unwrap();
        assert!(both.contains("Versión 0.4.0") && both.contains("Versión 0.3.0"));
        let one = since(None, "0.4.0").unwrap();
        assert!(one.starts_with("Novedades de Freeblock 0.4.0\n\n•") && !one.contains("Ayuda"));
    }
}
