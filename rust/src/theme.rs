//! Paletas de color.
pub struct Palette {
    pub key: &'static str,
    pub label: crate::lang::Text,
    pub fondo: u32,
    pub elevado: u32,
    pub tinta: u32,
    pub tenue: u32,
    pub acento: u32,
    pub juegos: u32,
    pub programas: u32,
    pub archivos: u32,
    /// Texto encima de los bloques del mapa.
    pub sobre_mapa: u32,
}

const fn palette(key: &'static str, label: crate::lang::Text, c: [u32; 5], map: [u32; 4]) -> Palette {
    Palette { key, label, fondo: c[0], elevado: c[1], tinta: c[2], tenue: c[3], acento: c[4], juegos: map[0], programas: map[1], archivos: map[2], sobre_mapa: map[3] }
}

pub const PALETTES: [Palette; 5] = [
    palette("marea", ["Marea", "Tide"], [0x0E2329, 0x1D3F4A, 0xEAF3F0, 0x9DBAB9, 0xFF8A5C], [0xE8703F, 0x16A596, 0x5F86E6, 0x07161B]),
    palette("berenjena", ["Berenjena", "Eggplant"], [0x22132B, 0x3C254A, 0xF6ECF5, 0xC0A5C6, 0xF5C04A], [0xCF8A1F, 0xD0589A, 0x3F8FE0, 0x160A1D]),
    palette("niebla", ["Niebla", "Mist"], [0xE3E8EC, 0xFFFFFF, 0x14212B, 0x4C5D6A, 0x2340C7], [0x2340C7, 0xB4531A, 0x07855F, 0xFFFFFF]),
    palette("menta", ["Menta", "Mint"], [0xCFE3D8, 0xF5FAF7, 0x0F2D24, 0x3F6152, 0xB8321C], [0xB8321C, 0x2A5FD0, 0x0A7A52, 0xFFFFFF]),
    palette("contraste", ["Alto contraste", "High contrast"], [0x000000, 0x1A1A1A, 0xFFFFFF, 0xDDDDDD, 0xFFE100], [0xCC8F00, 0x3F8FE8, 0xD85FA0, 0x000000]),
];

/// Uno desconocido cuenta como el primero.
pub fn index(key: &str) -> usize {
    PALETTES.iter().position(|p| p.key == key).unwrap_or(0)
}
