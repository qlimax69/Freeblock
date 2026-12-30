//! Las interfaces Consola, Mapa y Mini, y el selector de abajo que las cambia.
use super::*;
use crate::treemap::{self, Block, Kind, Source};

pub const FOOTER: f32 = 40.0;
const CHIP: f32 = 70.0;
const SHELF_W: f32 = 150.0;
const SHELF_H: f32 = 222.0;
const SHELF_STEP: f32 = SHELF_W + 14.0;
pub const MINI_TOP: f32 = 72.0;
pub const MINI_ROW: f32 = 40.0;
const SIDE: f32 = 272.0;
pub const TAB_GAP: f32 = 32.0;

#[derive(Clone, Copy, PartialEq)]
pub enum Ui {
    Panel,
    Console,
    Map,
    Mini,
}

/// Claves que se guardan en ajustes.json.
pub const INTERFACES: [(Ui, &str, &str); 4] =
    [(Ui::Panel, "panel", "Panel"), (Ui::Console, "consola", "Consola"), (Ui::Map, "mapa", "Mapa"), (Ui::Mini, "mini", "Mini")];

impl Ui {
    pub fn from_key(key: &str) -> Ui {
        INTERFACES.iter().find(|i| i.1 == key).map_or(Ui::Panel, |i| i.0)
    }

    pub fn home(self) -> View {
        match self {
            Ui::Map => View::Map,
            Ui::Mini => View::Mini,
            _ => View::Games,
        }
    }

    /// Tamaño mínimo de la ventana en unidades independientes del DPI.
    pub fn min_size(self) -> (i32, i32) {
        match self {
            Ui::Mini => (440, 440),
            Ui::Map => (1020, 560),
            Ui::Console => (920, 600),
            Ui::Panel => (920, 480),
        }
    }
}

/// Lo necesario para pintar.
pub struct Pen<'a> {
    pub target: &'a ID2D1HwndRenderTarget,
    pub theme: &'static theme::Palette,
    pub fill: ID2D1SolidColorBrush,
    pub ink: ID2D1SolidColorBrush,
    pub dim: ID2D1SolidColorBrush,
    pub accent: ID2D1SolidColorBrush,
}

impl Pen<'_> {
    pub fn text(&self, s: &str, format: &IDWriteTextFormat, r: D2D_RECT_F, brush: &ID2D1SolidColorBrush) {
        let wide: Vec<u16> = s.encode_utf16().collect();
        unsafe { self.target.DrawText(&wide, format, &r, brush, D2D1_DRAW_TEXT_OPTIONS_CLIP, DWRITE_MEASURING_MODE_NATURAL) };
    }

    fn button(&self, label: &str, center: &IDWriteTextFormat, r: D2D_RECT_F, strong: bool) {
        unsafe {
            self.target.FillRectangle(&r, &self.fill);
            self.target.DrawRectangle(&r, if strong { &self.accent } else { &self.dim }, 1.0, None);
        }
        self.text(label, center, r, &self.ink);
    }

    /// Degradado lineal del color de fondo entre dos puntos, cada parada con su opacidad.
    fn fade(&self, from: (f32, f32), to: (f32, f32), stops: &[(f32, f32)], area: D2D_RECT_F) -> Result<()> {
        let stops: Vec<D2D1_GRADIENT_STOP> = stops
            .iter()
            .map(|&(position, a)| D2D1_GRADIENT_STOP { position, color: D2D1_COLOR_F { a, ..color(self.theme.fondo) } })
            .collect();
        let line = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
            startPoint: D2D_POINT_2F { x: from.0, y: from.1 },
            endPoint: D2D_POINT_2F { x: to.0, y: to.1 },
        };
        unsafe {
            let collection = self.target.CreateGradientStopCollection(&stops, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP)?;
            let brush = self.target.CreateLinearGradientBrush(&line, None, &collection)?;
            self.target.FillRectangle(&area, &brush);
        }
        Ok(())
    }
}

/// Margen del pie: el mismo que el contenido que tiene encima.
fn footer_margin(view: View) -> f32 {
    if view == View::Mini { 12.0 } else { PAD }
}

fn chip(i: usize, width: f32, height: f32, margin: f32) -> D2D_RECT_F {
    // El último acaba justo en el margen derecho.
    rect(width - margin + 6.0 - (INTERFACES.len() - i) as f32 * CHIP, height + 6.0, CHIP - 6.0, 28.0)
}

fn shelf_y(height: f32) -> f32 {
    height - SHELF_H - 16.0
}

/// Jugar, favorito, carpeta y carátula, en la ficha del juego elegido.
fn hero_button(i: usize, height: f32) -> D2D_RECT_F {
    rect(PAD + i as f32 * 142.0, shelf_y(height) - 58.0, 130.0, 34.0)
}

fn map_area(width: f32, height: f32) -> (f32, f32, f32, f32) {
    (PAD, FILES_TOP, width - 2.0 * PAD - SIDE - 20.0, height - FILES_TOP - 14.0)
}

fn side_button(i: usize, width: f32) -> D2D_RECT_F {
    rect(width - PAD - SIDE, FILES_TOP + 172.0 + i as f32 * 42.0, SIDE, 32.0)
}

pub fn disk_space(root: &std::path::Path) -> Option<(u64, u64)> {
    let (mut free, mut total) = (0u64, 0u64);
    unsafe { GetDiskFreeSpaceExW(&HSTRING::from(root.as_os_str()), None, Some(&mut total), Some(&mut free)) }.ok()?;
    Some((total, free))
}

impl App {
    pub fn console_home(&self) -> bool {
        self.interface == Ui::Console && self.view == View::Games
    }

    pub fn tabs(&self) -> Vec<(&'static str, View)> {
        let map = (self.interface == Ui::Map).then_some(("Mapa", View::Map));
        map.into_iter().chain(TABS.map(|(label, view)| (lang::pick(label), view))).map(|(label, view)| (lang::name(label), view)).collect()
    }

    /// Caja de cada pestaña, del ancho de su texto para que los huecos sean iguales.
    pub fn tab_rects(&self) -> Vec<(D2D_RECT_F, &'static str, View)> {
        let mut x = PAD;
        self.tabs()
            .into_iter()
            .map(|(label, view)| {
                let wide: Vec<u16> = label.encode_utf16().collect();
                let mut m = DWRITE_TEXT_METRICS::default();
                unsafe {
                    if let Ok(layout) = self.write.CreateTextLayout(&wide, &self.title, 1000.0, 34.0) {
                        let _ = layout.GetMetrics(&mut m);
                    }
                }
                let r = rect(x, 14.0, m.width.ceil() + 1.0, 34.0);
                x = r.right + TAB_GAP;
                (r, label, view)
            })
            .collect()
    }

    /// Juego o programa de una fila de Mini, donde los programas van detrás de los juegos.
    fn entry(&self, i: usize) -> &Game {
        self.games.get(i).unwrap_or_else(|| &self.programs[i - self.games.len()].item)
    }

    pub fn mini_matches(&self) -> Vec<usize> {
        let q = self.query.to_lowercase();
        let mut shown: Vec<usize> = (0..self.games.len() + self.programs.len())
            .filter(|&i| !self.entry(i).target.is_empty() && self.entry(i).name.to_lowercase().contains(&q))
            .collect();
        // Primero lo que empieza por lo escrito; el orden de cada grupo se respeta.
        shown.sort_by_key(|&i| !self.entry(i).name.to_lowercase().starts_with(&q));
        shown
    }

    pub fn open_mini(&self, position: usize) -> Option<Action> {
        let &i = self.shown.get(position)?;
        if i < self.games.len() {
            return self.launch(i);
        }
        let item = self.entry(i);
        Some(Action::Open { target: item.target.clone(), args: item.args.clone() })
    }

    pub fn set_interface(&mut self, hwnd: HWND, interface: Ui) -> Option<Action> {
        if interface == self.interface {
            // Pulsar la interfaz en la que ya se está vuelve a su pantalla principal.
            if self.view != interface.home() {
                self.show(hwnd, interface.home());
            }
            return None;
        }
        let from = self.interface;
        self.interface = interface;
        self.show(hwnd, interface.home());
        let key = INTERFACES.iter().find(|i| i.0 == interface).map_or("panel", |i| i.1);
        if let Err(e) = library::set_interface(key) {
            self.message = tf!("No se pudo guardar la interfaz: {e}", "Could not save the layout: {e}");
        }
        Some(Action::Resize { from })
    }

    // ---------- Mapa ----------

    pub fn build_map(&mut self) {
        self.disk = self.disk.min(self.files.drives.len().saturating_sub(1));
        let Some(root) = self.files.drives.get(self.disk).cloned() else { return };
        let Some((total, free)) = disk_space(&root) else { return };
        let root = root.to_string_lossy().to_lowercase();
        let system = std::env::var("SystemDrive").unwrap_or_else(|_| "C:".into()).to_lowercase() + r"\";
        let here = |location: &str| if location.is_empty() { root == system } else { location.to_lowercase().starts_with(&root) };
        let mut known = Vec::new();
        for (i, g) in self.games.iter().enumerate().filter(|(_, g)| here(&g.location)) {
            known.push(Block { name: g.name.clone(), kind: Kind::Game, bytes: g.size, source: Source::Game(i) });
        }
        for (i, p) in self.programs.iter().enumerate().filter(|(_, p)| here(&p.item.location)) {
            known.push(Block { name: p.item.name.clone(), kind: Kind::Program, bytes: p.bytes, source: Source::Program(i) });
        }
        let loose: Vec<&scan::File> =
            self.files.files.iter().flatten().filter(|f| f.owner.is_none() && f.path.to_string_lossy().to_lowercase().starts_with(&root)).collect();
        for name in scan::CATEGORIES.iter().map(|c| c.0).chain([scan::OTHER]) {
            let bytes = loose.iter().filter(|f| f.category == name).map(|f| f.size).sum();
            known.push(Block { name: name.into(), kind: Kind::Files, bytes, source: Source::Category(name) });
        }
        self.blocks = treemap::blocks(known, total, free);
        self.selected = self.blocks.iter().position(|b| b.source != Source::None).unwrap_or(0);
    }

    /// Lo que se puede hacer con el bloque elegido, en el orden de los botones.
    fn block_buttons(&self) -> Vec<&'static str> {
        let Some(block) = self.blocks.get(self.selected) else { return Vec::new() };
        match (block.kind, block.source) {
            (Kind::Game, Source::Game(i)) => {
                let mut list = vec!["Jugar"];
                list.extend((!self.games[i].location.is_empty()).then_some("Carpeta"));
                list
            }
            (Kind::Program, Source::Program(i)) => {
                let mut list = vec!["Desinstalar"];
                list.extend((!self.programs[i].item.location.is_empty()).then_some("Carpeta"));
                list
            }
            (Kind::Program, _) => vec!["Ver programas"],
            (Kind::Files, _) => vec!["Ver archivos"],
            (Kind::Rest, _) => vec!["Escanear el disco"],
            _ => Vec::new(),
        }
    }

    fn block_action(&mut self, hwnd: HWND, label: &str) -> Option<Action> {
        let source = self.blocks.get(self.selected)?.source;
        match (label, source) {
            ("Jugar", Source::Game(i)) => return self.launch(i),
            ("Carpeta", Source::Game(i)) => return Some(Action::Reveal(self.games[i].location.clone())),
            ("Carpeta", Source::Program(i)) => return Some(Action::Reveal(self.programs[i].item.location.clone())),
            ("Desinstalar", Source::Program(i)) => {
                let p = &self.programs[i];
                return Some(Action::Uninstall { name: p.item.name.clone(), size: p.bytes, command: p.uninstall.clone() });
            }
            ("Ver programas", _) => self.show(hwnd, View::Programs),
            ("Ver archivos", Source::Category(name)) => {
                self.show(hwnd, View::Files);
                self.files.category = Some(name);
                self.refilter();
            }
            ("Escanear el disco", _) if self.files.working.is_none() => {
                self.files.place = self.disk + 1;
                self.show(hwnd, View::Files);
                self.start_scan(hwnd, false);
            }
            ("Escanear el disco", _) => self.show(hwnd, View::Files),
            _ => {}
        }
        None
    }

    // ---------- Entrada ----------

    /// Clics en lo que es propio de estas interfaces. `None`: que siga el tratamiento normal.
    pub fn interface_click(&mut self, hwnd: HWND, msg: u32, x: f32, y: f32) -> Option<Option<Action>> {
        let (width, height, _) = App::size(hwnd);
        let click = msg == WM_LBUTTONDOWN;
        let double = msg == WM_LBUTTONDBLCLK;
        if y >= height {
            // El aviso de versión nueva ocupa la parte izquierda del pie.
            if click && x < chip(0, width, height, footer_margin(self.view)).left {
                if let Update::Available(v) | Update::Failed(v, _) = &self.update {
                    return Some(Some(Action::Update(v.clone())));
                }
            }
            let picked = INTERFACES.iter().enumerate().find(|(i, _)| inside(chip(*i, width, height, footer_margin(self.view)), x, y));
            return Some(match picked {
                Some((_, &(interface, ..))) if click => self.set_interface(hwnd, interface),
                _ => None,
            });
        }
        let action = match self.view {
            View::Mini => {
                if y < MINI_TOP {
                    return Some(None);
                }
                let position = ((y + self.scroll - MINI_TOP) / MINI_ROW) as usize;
                if position >= self.shown.len() {
                    return Some(None);
                }
                self.selected = position;
                if double { self.open_mini(position) } else { None }
            }
            View::Map => {
                if y < 80.0 {
                    return None; // pestañas
                }
                if click && y < FILES_TOP {
                    if let Some(i) = (0..self.files.drives.len()).find(|&i| inside(tool_button(i), x, y)) {
                        self.disk = i;
                        self.build_map();
                    }
                    None
                } else if let Some(i) = (0..self.block_buttons().len()).find(|&i| inside(side_button(i, width), x, y)) {
                    let label = self.block_buttons()[i];
                    if click { self.block_action(hwnd, label) } else { None }
                } else {
                    let (ax, ay, aw, ah) = map_area(width, height);
                    let weights: Vec<u64> = self.blocks.iter().map(|b| b.bytes).collect();
                    let rects = treemap::arrange(&weights, ax, ay, aw, ah);
                    let found = rects.iter().position(|r| inside(rect(r.0, r.1, r.2, r.3), x, y))?;
                    self.selected = found;
                    match self.block_buttons().first() {
                        Some(&label) if double => self.block_action(hwnd, label),
                        _ => None,
                    }
                }
            }
            View::Games if self.interface == Ui::Console => {
                if y < 80.0 {
                    return None;
                }
                if y >= shelf_y(height) {
                    let at = x + self.scroll - PAD;
                    let position = (at / SHELF_STEP).floor() as usize;
                    if at < 0.0 || at % SHELF_STEP >= SHELF_W || position >= self.shown.len() {
                        return Some(None);
                    }
                    self.selected = position;
                    if msg == WM_RBUTTONUP {
                        self.toggle_favorite(hwnd, position);
                    }
                    if double { self.activate(position) } else { None }
                } else {
                    let pressed = (0..5).find(|&i| click && inside(hero_button(i, height), x, y));
                    match pressed {
                        Some(0) => self.start(self.selected),
                        Some(1) => {
                            self.toggle_favorite(hwnd, self.selected);
                            None
                        }
                        Some(i @ 3..) => self.cover_action(self.selected, i == 4),
                        Some(_) => {
                            let game = self.shown.get(self.selected).map(|&i| &self.games[i]);
                            game.filter(|g| !g.location.is_empty()).map(|g| Action::Reveal(g.location.clone()))
                        }
                        None => None,
                    }
                }
            }
            _ => return None,
        };
        unsafe { let _ = InvalidateRect(hwnd, None, false); }
        Some(action)
    }

    /// Teclas que en estas interfaces hacen otra cosa. `None`: que siga el tratamiento normal.
    pub fn interface_key(&mut self, hwnd: HWND, key: VIRTUAL_KEY, control: bool) -> Option<Option<Action>> {
        if control {
            let picked = [VK_1, VK_2, VK_3, VK_4].iter().position(|&k| k == key)?;
            return Some(self.set_interface(hwnd, INTERFACES[picked].0));
        }
        let action = match (self.view, key) {
            (View::Mini, VK_RETURN) => self.open_mini(self.selected),
            (View::Mini, VK_ESCAPE) if self.query.is_empty() => Some(Action::Minimize),
            (View::Map, VK_LEFT | VK_UP) => {
                self.selected = self.selected.saturating_sub(1);
                None
            }
            (View::Map, VK_RIGHT | VK_DOWN) => {
                self.selected = (self.selected + 1).min(self.blocks.len().saturating_sub(1));
                None
            }
            (View::Map, VK_RETURN) => match self.block_buttons().first() {
                Some(&label) => self.block_action(hwnd, label),
                None => None,
            },
            (View::Games, VK_UP | VK_DOWN) if self.interface == Ui::Console => None,
            _ => return None,
        };
        unsafe { let _ = InvalidateRect(hwnd, None, false); }
        Some(action)
    }

    // ---------- Pintado ----------

    pub fn paint_console(&mut self, pen: &Pen, width: f32, height: f32, scale: f32) -> Result<()> {
        let chosen = self.shown.get(self.selected).copied();
        // La imagen de fondo del juego elegido; solo se guarda una.
        if self.hero.as_ref().map(|h| h.0) != chosen {
            self.hero = chosen.map(|i| {
                let image = self.games[i].hero.as_ref().and_then(|p| self.load_wide(pen.target, p, width * scale).ok());
                (i, image)
            });
        }
        if let Some((_, Some(image))) = &self.hero {
            let size = unsafe { image.GetSize() };
            let all = height + FOOTER;
            let shown_h = (size.height * width / size.width).min(all);
            unsafe { pen.target.DrawBitmap(image, Some(&rect(0.0, 0.0, width, shown_h)), 1.0, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, None) };
            pen.fade((0.0, 0.0), (0.0, shown_h), &[(0.0, 0.92), (0.25, 0.45), (1.0, 1.0)], rect(0.0, 0.0, width, shown_h))?;
            pen.fade((0.0, 0.0), (width * 0.7, 0.0), &[(0.0, 0.95), (1.0, 0.0)], rect(0.0, 0.0, width, shown_h))?;
        }
        let today = library::now();
        if let Some(i) = chosen {
            let game = &self.games[i];
            let top = shelf_y(height);
            pen.text(&game.name, &self.big, rect(PAD, top - 148.0, width - 2.0 * PAD, 54.0), &pen.ink);
            let size = if game.size == 0 { String::new() } else { system::bytes_text(game.size) };
            let about: Vec<String> = [library::usage(game.minutes, game.last_played.as_deref(), &today), size, lang::name(&game.platform).to_string()]
                .into_iter()
                .filter(|s| !s.is_empty())
                .collect();
            pen.text(&about.join("  ·  "), &self.body, rect(PAD, top - 88.0, width - 2.0 * PAD, 22.0), &pen.ink);
            pen.button(t("Jugar", "Play"), &self.center, hero_button(0, height), true);
            pen.button(if game.favorite { t("★ Favorito", "★ Favourite") } else { t("☆ Favorito", "☆ Favourite") }, &self.center, hero_button(1, height), false);
            if !game.location.is_empty() {
                pen.button(t("Carpeta", "Folder"), &self.center, hero_button(2, height), false);
            }
            pen.button(t("Carátula…", "Cover…"), &self.center, hero_button(3, height), false);
            if covers::has_mine(game) {
                pen.button(t("Quitar carátula", "Remove cover"), &self.center, hero_button(4, height), false);
            }
        }
        for position in 0..self.shown.len() {
            let i = self.shown[position];
            let x = PAD + position as f32 * SHELF_STEP - self.scroll;
            if x + SHELF_W < 0.0 || x > width {
                self.covers[i] = None;
                continue;
            }
            if self.covers[i].is_none() {
                self.covers[i] = Some(self.load_art(pen.target, i, scale * SHELF_W / CARD_W));
            }
            let card = rect(x, shelf_y(height), SHELF_W, SHELF_H);
            let art = self.covers[i].as_ref().and_then(|a| a.as_ref());
            unsafe {
                if !art.is_some_and(|a| a.cover) {
                    pen.target.FillRectangle(&card, &pen.fill);
                    pen.text(&self.games[i].name, &self.center, rect(x + 8.0, card.top + SHELF_H / 2.0 + 20.0, SHELF_W - 16.0, 22.0), &pen.ink);
                }
                if let Some(art) = art {
                    let place = if art.cover { card } else { rect(x + (SHELF_W - ICON) / 2.0, card.top + SHELF_H / 2.0 - ICON, ICON, ICON) };
                    pen.target.DrawBitmap(&art.bitmap, Some(&place), 1.0, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, None);
                }
                if position == self.selected {
                    pen.target.DrawRectangle(&rect(x - 5.0, card.top - 5.0, SHELF_W + 10.0, SHELF_H + 10.0), &pen.accent, 3.0, None);
                }
            }
        }
        Ok(())
    }

    pub fn paint_map(&mut self, pen: &Pen, width: f32, height: f32) -> Result<()> {
        let (ax, ay, aw, ah) = map_area(width, height);
        let weights: Vec<u64> = self.blocks.iter().map(|b| b.bytes).collect();
        let rects = treemap::arrange(&weights, ax, ay, aw, ah);
        let theme = pen.theme;
        let brush = |hex: u32| unsafe { pen.target.CreateSolidColorBrush(&color(hex), None) };
        let shade = |kind: Kind| match kind {
            Kind::Game => theme.juegos,
            Kind::Program => theme.programas,
            Kind::Files => theme.archivos,
            Kind::Rest => theme.tenue,
            Kind::Free => theme.elevado,
        };
        let over = brush(theme.sobre_mapa)?;
        for (i, (block, r)) in self.blocks.iter().zip(&rects).enumerate() {
            let (w, h) = ((r.2 - 2.0).max(0.0), (r.3 - 2.0).max(0.0));
            let area = rect(r.0, r.1, w, h);
            unsafe {
                pen.target.FillRectangle(&area, &brush(shade(block.kind))?);
                if i == self.selected {
                    pen.target.DrawRectangle(&rect(r.0 + 1.5, r.1 + 1.5, (w - 3.0).max(0.0), (h - 3.0).max(0.0)), &pen.ink, 3.0, None);
                }
            }
            if w >= 64.0 && h >= 40.0 {
                let on = if block.kind == Kind::Free { &pen.ink } else { &over };
                pen.text(lang::name(&block.name), &self.body, rect(r.0 + 7.0, r.1 + 5.0, w - 14.0, 20.0), on);
                pen.text(&system::bytes_text(block.bytes), &self.body, rect(r.0 + 7.0, r.1 + 23.0, w - 14.0, 17.0), on);
            }
        }
        for (i, drive) in self.files.drives.iter().enumerate() {
            let label = drive.to_string_lossy().trim_end_matches('\\').to_string();
            pen.button(&tf!("Disco {label}", "Drive {label}"), &self.center, tool_button(i), i == self.disk);
        }
        let mut x = width - PAD - SIDE;
        for (kind, label, step) in [(Kind::Game, t("Juegos", "Games"), 78.0), (Kind::Program, t("Programas", "Programs"), 100.0), (Kind::Files, t("Archivos", "Files"), 90.0)] {
            unsafe { pen.target.FillRectangle(&rect(x, 90.0, 13.0, 13.0), &brush(shade(kind))?) };
            pen.text(label, &self.body, rect(x + 19.0, 87.0, step - 24.0, 20.0), &pen.ink);
            x += step;
        }
        let Some(block) = self.blocks.get(self.selected) else { return Ok(()) };
        let x = width - PAD - SIDE;
        let total: u64 = weights.iter().sum();
        let (kind, detail) = match block.kind {
            Kind::Game => (t("Juego", "Game"), [t("Lo que declara su tienda.", "As reported by its store."), ""]),
            Kind::Program => (t("Programa", "Program"), [t("Lo que declara su instalador.", "As reported by its installer."), ""]),
            Kind::Files => (t("Archivos pesados", "Large files"), [t("Del último análisis, sin contar", "From the last scan, not counting"), t("los de juegos y programas.", "those of games and programs.")]),
            Kind::Rest => (t("Sin identificar", "Unidentified"), [t("Windows, tus archivos y datos", "Windows, your files and"), t("de aplicaciones.", "application data.")]),
            Kind::Free => (t("Espacio libre", "Free space"), [t("Disponible en este disco.", "Available on this drive."), ""]),
        };
        pen.text(lang::name(&block.name), &self.title, rect(x, FILES_TOP, SIDE, 30.0), &pen.ink);
        pen.text(kind, &self.body, rect(x, FILES_TOP + 34.0, SIDE, 20.0), &pen.dim);
        pen.text(&system::bytes_text(block.bytes), &self.big, rect(x, FILES_TOP + 56.0, SIDE, 54.0), &pen.accent);
        let part = block.bytes as f64 * 100.0 / total.max(1) as f64;
        let number = format!("{part:.1}");
        let share = tf!("{} % del disco", "{}% of the drive", if lang::english() { number } else { number.replace('.', ",") });
        pen.text(&share, &self.body, rect(x, FILES_TOP + 110.0, SIDE, 20.0), &pen.ink);
        for (n, line) in detail.iter().enumerate() {
            pen.text(line, &self.body, rect(x, FILES_TOP + 132.0 + n as f32 * 18.0, SIDE, 18.0), &pen.dim);
        }
        for (i, label) in self.block_buttons().iter().enumerate() {
            pen.button(lang::name(label), &self.center, side_button(i, width), i == 0);
        }
        Ok(())
    }

    pub fn paint_mini(&mut self, pen: &Pen, width: f32, height: f32, scale: f32) {
        for position in 0..self.shown.len() {
            let i = self.shown[position];
            let y = MINI_TOP + position as f32 * MINI_ROW - self.scroll;
            if y + MINI_ROW < MINI_TOP || y > height {
                self.icons[i] = None;
                continue;
            }
            if self.icons[i].is_none() {
                let game = self.entry(i);
                let cover = game.cover.as_ref().and_then(|p| self.load_cover(pen.target, p, 24.0 * scale, 30.0 * scale).ok());
                self.icons[i] = Some(cover.or_else(|| self.art_of(pen.target, game, scale * 24.0 / ICON).map(|a| a.bitmap)));
            }
            let game = self.entry(i);
            unsafe {
                if position == self.selected {
                    pen.target.FillRectangle(&rect(8.0, y, width - 16.0, MINI_ROW - 3.0), &pen.fill);
                }
                if let Some(Some(icon)) = &self.icons[i] {
                    // Los iconos son cuadrados y las carátulas no: cada uno con su proporción.
                    let size = icon.GetSize();
                    let h = (24.0 * size.height / size.width).min(30.0);
                    pen.target.DrawBitmap(icon, Some(&rect(14.0, y + (MINI_ROW - 3.0 - h) / 2.0, 24.0, h)), 1.0, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, None);
                }
            }
            pen.text(&game.name, &self.body, rect(50.0, y + 9.0, width - 202.0, 20.0), &pen.ink);
            pen.text(lang::name(&game.platform), &self.body, rect(width - 142.0, y + 9.0, 130.0, 20.0), &pen.dim);
        }
        if self.shown.is_empty() {
            pen.text(t("Nada con ese nombre.", "Nothing with that name."), &self.body, rect(14.0, MINI_TOP + 8.0, width - 28.0, 20.0), &pen.dim);
        }
    }

    /// Caja de búsqueda de Mini, que tapa lo que se desplaza por debajo.
    pub fn paint_mini_header(&self, pen: &Pen, width: f32) {
        let search = rect(12.0, 14.0, width - 24.0, 46.0);
        unsafe {
            pen.target.FillRectangle(&search, &pen.fill);
            pen.target.DrawRectangle(&search, &pen.accent, 1.0, None);
        }
        let (text, brush) = if self.query.is_empty() { (t("¿Qué quieres abrir?", "What do you want to open?"), &pen.dim) } else { (self.query.as_str(), &pen.ink) };
        pen.text(text, &self.title, rect(24.0, 23.0, width - 48.0, 30.0), brush);
    }

    pub fn paint_footer(&self, pen: &Pen, width: f32, height: f32) {
        unsafe {
            pen.target.FillRectangle(&rect(0.0, height, width, FOOTER), &pen.fill);
        }
        let margin = footer_margin(self.view);
        let chips_x = chip(0, width, height, margin).left;
        let free = if self.view == View::Mini {
            tf!("{} libres", "{} free", system::bytes_text(self.disks.iter().map(|d| d.1).sum()))
        } else {
            self.disks.iter().map(|d| tf!("{} {} libres", "{} {} free", d.0, system::bytes_text(d.1))).collect::<Vec<_>>().join("     ")
        };
        // En Mini no cabe la frase entera.
        let mini = self.view == View::Mini;
        let notice = match &self.update {
            Update::None => None,
            Update::Available(v) if mini => Some(tf!("Actualizar a {v}", "Update to {v}")),
            Update::Available(v) => Some(tf!("Nueva versión {v} · Actualizar", "New version {v} · Update")),
            Update::Downloading(_) => Some(t("Descargando…", "Downloading…").to_string()),
            Update::Failed(..) if mini => Some(t("Falló · Reintentar", "Failed · Retry").to_string()),
            Update::Failed(_, why) => Some(tf!("{why} Clic para reintentar", "{why} Click to retry")),
        };
        let area = rect(margin, height + 10.0, chips_x - margin - 10.0, 20.0);
        match &notice {
            Some(text) => pen.text(text, &self.body, area, &pen.accent),
            None => pen.text(&free, &self.body, area, &pen.dim),
        }
        for (i, &(interface, _, label)) in INTERFACES.iter().enumerate() {
            let r = chip(i, width, height, margin);
            let on = interface == self.interface;
            if on {
                unsafe { pen.target.DrawRectangle(&r, &pen.accent, 1.0, None) };
            }
            pen.text(lang::name(label), &self.center, r, if on { &pen.ink } else { &pen.dim });
        }
    }

    /// Carga una imagen ancha reducida a `width` píxeles, sin deformarla.
    fn load_wide(&self, target: &ID2D1HwndRenderTarget, path: &std::path::Path, width: f32) -> Result<ID2D1Bitmap> {
        unsafe {
            let decoder = self.wic.CreateDecoderFromFilename(&HSTRING::from(path.as_os_str()), None, GENERIC_READ, WICDecodeMetadataCacheOnDemand)?;
            let frame = decoder.GetFrame(0)?;
            let (mut w, mut h) = (0, 0);
            frame.GetSize(&mut w, &mut h)?;
            let width = (width as u32).min(w);
            let scaler = self.wic.CreateBitmapScaler()?;
            scaler.Initialize(&frame, width, (u64::from(h) * u64::from(width) / u64::from(w.max(1))) as u32, WICBitmapInterpolationModeFant)?;
            self.to_target(target, &scaler.cast()?)
        }
    }
}
