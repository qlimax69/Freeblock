//! Mapa del disco: qué bloques hay y cómo se reparten (algoritmo "squarified").

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Kind {
    Game,
    Program,
    Files,
    Rest,
    Free,
}

/// A qué entrada de las listas corresponde un bloque.
#[derive(Clone, Copy, PartialEq)]
pub enum Source {
    Game(usize),
    Program(usize),
    Category(&'static str),
    None,
}

#[derive(Clone)]
pub struct Block {
    pub name: String,
    pub kind: Kind,
    pub bytes: u64,
    pub source: Source,
}

/// Junta lo conocido de un disco con lo que no se sabe qué es y lo libre, de mayor a menor.
pub fn blocks(known: Vec<Block>, total: u64, free: u64) -> Vec<Block> {
    let other = |name: String, kind, bytes| Block { name, kind, bytes, source: Source::None };
    // Por debajo del 0,25 % el bloque no se puede pulsar: se agrupan.
    let (mut out, small): (Vec<Block>, Vec<Block>) =
        known.into_iter().filter(|b| b.bytes > 0).partition(|b| b.kind == Kind::Files || b.bytes >= total / 400);
    if !small.is_empty() {
        out.push(other(crate::lang::tf!("Otros {} juegos y programas", "{} other games and programs", small.len()), Kind::Program, small.iter().map(|b| b.bytes).sum()));
    }
    let used = total.saturating_sub(free);
    let rest = used.saturating_sub(out.iter().map(|b| b.bytes).sum());
    out.push(other("Sin identificar".into(), Kind::Rest, rest));
    out.push(other("Libre".into(), Kind::Free, free));
    out.retain(|b| b.bytes > 0);
    out.sort_by_key(|b| std::cmp::Reverse(b.bytes));
    out
}

/// Rectángulos (x, y, ancho, alto) proporcionales a los pesos, que deben venir de mayor a menor.
pub fn arrange(weights: &[u64], mut x: f32, mut y: f32, mut w: f32, mut h: f32) -> Vec<(f32, f32, f32, f32)> {
    let total: f64 = weights.iter().map(|&n| n as f64).sum();
    let mut out = vec![(x, y, 0.0, 0.0); weights.len()];
    if total <= 0.0 || w <= 0.0 || h <= 0.0 {
        return out;
    }
    let scale = f64::from(w) * f64::from(h) / total;
    let area = |i: usize| weights[i] as f64 * scale;
    let mut i = 0;
    while i < weights.len() {
        let side = f64::from(w.min(h));
        let worst = |sum: f64, min: f64| (side * side * area(i) / (sum * sum)).max(sum * sum / (side * side * min));
        let (mut sum, mut end) = (area(i), i + 1);
        let mut ratio = worst(sum, area(i));
        while end < weights.len() {
            let next = worst(sum + area(end), area(end));
            if next > ratio {
                break;
            }
            sum += area(end);
            ratio = next;
            end += 1;
        }
        let vertical = w >= h;
        let thick = if side > 0.0 { (sum / side) as f32 } else { 0.0 };
        let mut pos = if vertical { y } else { x };
        for (k, place) in out.iter_mut().enumerate().take(end).skip(i) {
            let len = if thick > 0.0 { (area(k) / f64::from(thick)) as f32 } else { 0.0 };
            *place = if vertical { (x, pos, thick, len) } else { (pos, y, len, thick) };
            pos += len;
        }
        if vertical {
            x += thick;
            w = (w - thick).max(0.0);
        } else {
            y += thick;
            h = (h - thick).max(0.0);
        }
        i = end;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reparte_en_proporcion() {
        let weights = [600, 300, 200, 100, 50, 1];
        let rects = arrange(&weights, 10.0, 20.0, 400.0, 300.0);
        let total: f32 = weights.iter().sum::<u64>() as f32;
        for (r, &n) in rects.iter().zip(&weights) {
            assert!((r.2 * r.3 - 120_000.0 * n as f32 / total).abs() < 1.0, "{r:?}");
            assert!(r.0 >= 9.9 && r.1 >= 19.9 && r.0 + r.2 <= 410.1 && r.1 + r.3 <= 320.1, "{r:?}");
        }
    }

    #[test]
    fn agrupa_y_completa_el_disco() {
        let block = |bytes| Block { name: "x".into(), kind: Kind::Game, bytes, source: Source::None };
        let out = blocks(vec![block(300), block(1), block(1)], 1000, 400);
        let sizes: Vec<(Kind, u64)> = out.iter().map(|b| (b.kind, b.bytes)).collect();
        assert_eq!(sizes, [(Kind::Free, 400), (Kind::Game, 300), (Kind::Rest, 298), (Kind::Program, 2)]);
    }
}
