#![windows_subsystem = "windows"]
mod dialog;
mod files_view;
mod games;
mod install;
mod interfaces;
mod treemap;
mod library;
mod manual;
mod scan;
mod shell;
mod startup;
mod system;
mod theme;
mod update;

use games::{Game, Program};
use interfaces::{Ui, Pen, FOOTER, MINI_ROW, MINI_TOP, TAB_GAP};
use std::cell::RefCell;
use files_view::{Button, Row};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::Arc;
use theme::PALETTES;
use windows::core::{w, Interface, Result, HSTRING};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_UNKNOWN;
use windows::Win32::Graphics::Gdi::{InvalidateRect, ValidateRect};
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::{SHDefExtractIconW, ShellExecuteW};
use windows::Win32::UI::WindowsAndMessaging::*;

const PAD: f32 = 28.0;
const HEADER: f32 = 84.0;
const GAP: f32 = 20.0;
const CARD_W: f32 = 180.0;
const CARD_H: f32 = 270.0;
const CELL_H: f32 = CARD_H + 72.0;
const ICON: f32 = 64.0;
const ROW_H: f32 = 56.0;
const CLEAN_H: f32 = 76.0;
/// Donde empiezan las filas en las vistas con barra de botones.
const FILES_TOP: f32 = 124.0;
const BUTTON_W: f32 = 132.0;
const TABS: [(&str, View); 7] = [
    ("Juegos", View::Games), ("Programas", View::Programs), ("Limpieza", View::Clean), ("Archivos", View::Files),
    ("Duplicados", View::Copies), ("Arranque", View::Startup), ("Ajustes", View::Settings),
];
const WM_DONE: u32 = WM_APP + 1;

fn color(hex: u32) -> D2D1_COLOR_F {
    let channel = |shift: u32| ((hex >> shift) & 0xFF) as f32 / 255.0;
    D2D1_COLOR_F { r: channel(16), g: channel(8), b: channel(0), a: 1.0 }
}

fn columns(width: f32) -> usize {
    (((width - 2.0 * PAD + GAP) / (CARD_W + GAP)) as usize).max(1)
}

/// Esquina de la tarjeta `i`, sin contar el desplazamiento.
fn cell(i: usize, cols: usize) -> (f32, f32) {
    (PAD + (i % cols) as f32 * (CARD_W + GAP), FILES_TOP + (i / cols) as f32 * CELL_H)
}

fn hit(x: f32, y: f32, scroll: f32, cols: usize, count: usize) -> Option<usize> {
    if y < FILES_TOP {
        return None;
    }
    (0..count).find(|&i| {
        let (cx, cy) = cell(i, cols);
        x >= cx && x < cx + CARD_W && y + scroll >= cy && y + scroll < cy + CARD_H
    })
}

fn rect(x: f32, y: f32, w: f32, h: f32) -> D2D_RECT_F {
    D2D_RECT_F { left: x, top: y, right: x + w, bottom: y + h }
}

// Botones de una fila que empieza en `y`; los mismos para pintar y para los clics.
fn main_button(width: f32, y: f32) -> D2D_RECT_F {
    rect(width - PAD - 120.0, y + 11.0, 120.0, 30.0)
}

fn folder_button(width: f32, y: f32) -> D2D_RECT_F {
    rect(width - PAD - 232.0, y + 11.0, 100.0, 30.0)
}

fn tool_button(i: usize) -> D2D_RECT_F {
    rect(PAD + i as f32 * (BUTTON_W + 8.0), 82.0, BUTTON_W, 30.0)
}

fn check_box(y: f32) -> D2D_RECT_F {
    rect(PAD + 4.0, y + 17.0, 18.0, 18.0)
}

fn inside(r: D2D_RECT_F, x: f32, y: f32) -> bool {
    x >= r.left && x < r.right && y >= r.top && y < r.bottom
}

/// Carátula (llena la tarjeta) o icono (centrado).
struct Art {
    bitmap: ID2D1Bitmap,
    cover: bool,
}

#[derive(Clone, Copy, PartialEq)]
enum View {
    Games,
    Programs,
    Clean,
    Files,
    Copies,
    Startup,
    Settings,
    Map,
    Mini,
}

#[derive(Clone, Copy, PartialEq)]
enum Sort {
    Size,
    Date,
    Name,
}

/// Lo que se hace ya sin el estado prestado, porque puede abrir diálogos.
enum Action {
    Start { index: usize, target: String, args: String },
    Open { target: String, args: String },
    Uninstall { name: String, size: u64, command: String },
    Reveal(String),
    Clean(usize),
    Recycle,
    Minimize,
    /// La interfaz ha cambiado: la ventana puede necesitar otro tamaño.
    Resize { from: Ui },
    AddGame,
    RemoveGame { name: String, exe: String },
    Update(String),
}

/// Lo que el pie cuenta sobre las actualizaciones.
#[derive(Default)]
enum Update {
    #[default]
    None,
    Available(String),
    Downloading(String),
    Failed(String, &'static str),
}

/// Resultado de un trabajo en segundo plano.
enum Done {
    Checked(Option<String>),
    Installed(std::result::Result<(), &'static str>),
    Measured(Vec<system::Target>),
    Cleaned(Option<u64>),
    Scanned { files: Vec<scan::File>, folders: Vec<scan::Folder>, stopped: bool },
    /// `folders` es `None` si no se ha vuelto a analizar el disco.
    Compared { found: Option<(Vec<scan::File>, Vec<Vec<scan::File>>)>, folders: Option<Vec<scan::Folder>> },
}

struct App {
    games: Vec<Game>,
    /// Posiciones de los juegos que pasan el buscador.
    shown: Vec<usize>,
    query: String,
    // None: aún sin cargar. Some(None): sin imagen o ilegible.
    covers: Vec<Option<Option<Art>>>,
    /// Posición dentro de `shown`.
    selected: usize,
    scroll: f32,
    d2d: ID2D1Factory,
    wic: IWICImagingFactory,
    target: Option<ID2D1HwndRenderTarget>,
    title: IDWriteTextFormat,
    body: IDWriteTextFormat,
    view: View,
    programs: Vec<Program>,
    icons: Vec<Option<Option<ID2D1Bitmap>>>,
    sort: Sort,
    targets: Vec<system::Target>,
    busy: bool,
    message: String,
    done: (Sender<Done>, Receiver<Done>),
    files: files_view::State,
    palette: usize,
    startup: Vec<startup::Item>,
    autostart: bool,
    close_to_tray: bool,
    hotkey: bool,
    interface: Ui,
    big: IDWriteTextFormat,
    /// Texto centrado en su caja: botones y tarjetas.
    center: IDWriteTextFormat,
    write: IDWriteFactory,
    /// Imagen de fondo de la consola: de qué juego es y cuál.
    hero: Option<(usize, Option<ID2D1Bitmap>)>,
    blocks: Vec<treemap::Block>,
    disk: usize,
    /// Letra y bytes libres de cada disco, para el pie.
    disks: Vec<(String, u64)>,
    /// Tamaño de la ventana antes de pasar a Mini.
    normal: (i32, i32),
    /// Juegos como tabla en vez de carátulas.
    list: bool,
    update: Update,
    /// Minutos desde que se miró si hay versión nueva.
    unchecked: u32,
}

impl App {
    fn new() -> Result<App> {
        unsafe {
            let write: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
            let format = |size: f32, weight: DWRITE_FONT_WEIGHT| {
                let f = write.CreateTextFormat(w!("Segoe UI"), None, weight, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_STRETCH_NORMAL, size, w!("es-es"))?;
                f.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
                let trim = DWRITE_TRIMMING { granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER, delimiter: 0, delimiterCount: 0 };
                f.SetTrimming(&trim, &write.CreateEllipsisTrimmingSign(&f)?)?;
                Result::Ok(f)
            };
            let games = library::load();
            let center = format(14.0, DWRITE_FONT_WEIGHT_NORMAL)?;
            center.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER)?;
            center.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
            Ok(App {
                covers: games.iter().map(|_| None).collect(),
                shown: (0..games.len()).collect(),
                query: String::new(),
                games,
                selected: 0,
                scroll: 0.0,
                d2d: D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?,
                wic: CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?,
                target: None,
                view: View::Games,
                programs: Vec::new(),
                icons: Vec::new(),
                sort: Sort::Size,
                targets: system::targets(),
                busy: false,
                message: String::new(),
                done: channel(),
                files: files_view::State::new(),
                palette: theme::index(&library::palette()),
                startup: Vec::new(),
                autostart: false,
                close_to_tray: library::close_to_tray(),
                hotkey: false,
                interface: Ui::from_key(&library::interface()),
                big: format(40.0, DWRITE_FONT_WEIGHT_BOLD)?,
                hero: None,
                blocks: Vec::new(),
                disk: 0,
                disks: Vec::new(),
                normal: (1280, 800),
                list: !library::cover_view(),
                update: Update::None,
                unchecked: 0,
                title: format(20.0, DWRITE_FONT_WEIGHT_SEMI_BOLD)?,
                body: format(14.0, DWRITE_FONT_WEIGHT_NORMAL)?,
                center,
                write: write.clone(),
            })
        }
    }

    /// Tamaño del área de dibujo en unidades independientes del DPI, y la escala.
    fn size(hwnd: HWND) -> (f32, f32, f32) {
        let mut r = RECT::default();
        unsafe {
            let _ = GetClientRect(hwnd, &mut r);
            let scale = GetDpiForWindow(hwnd) as f32 / 96.0;
            // El alto es el del contenido: debajo va el pie con el selector de interfaz.
            (r.right as f32 / scale, r.bottom as f32 / scale - FOOTER, scale)
        }
    }

    /// Cuántos elementos hay y cuántos van por fila en la vista actual.
    fn layout(&self, width: f32) -> (usize, usize) {
        match self.view {
            // En la consola los juegos van en una sola fila horizontal.
            View::Games if self.interface == Ui::Console => (self.shown.len(), self.shown.len().max(1)),
            View::Games if self.list => (self.shown.len(), 1),
            View::Games => (self.shown.len(), columns(width)),
            View::Map => (self.blocks.len(), 1),
            View::Mini => (self.shown.len(), 1),
            View::Programs => (self.shown.len(), 1),
            View::Clean => (self.targets.len(), 1),
            View::Files | View::Copies => (self.files.rows.len(), 1),
            View::Startup => (self.startup.len(), 1),
            // Los temas y, al final, el arranque con Windows y la bandeja.
            View::Settings => (PALETTES.len() + 2, 1),
        }
    }

    fn top(&self) -> f32 {
        match self.view {
            View::Files | View::Copies => FILES_TOP,
            View::Games if self.interface != Ui::Console => FILES_TOP,
            View::Mini => MINI_TOP,
            _ => HEADER,
        }
    }

    fn row_height(&self) -> f32 {
        match self.view {
            View::Games if self.list && self.interface != Ui::Console => ROW_H,
            View::Games => CELL_H,
            View::Programs => ROW_H,
            View::Clean => CLEAN_H,
            View::Files | View::Copies | View::Startup | View::Settings | View::Map => ROW_H,
            View::Mini => MINI_ROW,
        }
    }

    fn clamp_scroll(&mut self, hwnd: HWND) {
        let (width, height, _) = App::size(hwnd);
        let (count, cols) = self.layout(width);
        let max = if self.console_home() {
            2.0 * PAD + count as f32 * 164.0 - width
        } else if self.view == View::Map {
            0.0
        } else {
            self.top() + count.div_ceil(cols) as f32 * self.row_height() - height
        }
        .max(0.0);
        self.scroll = self.scroll.clamp(0.0, max);
    }

    /// Desplaza lo justo para que lo elegido se vea.
    fn reveal(&mut self, hwnd: HWND) {
        let (width, height, _) = App::size(hwnd);
        let (_, cols) = self.layout(width);
        if self.console_home() {
            let x = self.selected as f32 * 164.0;
            self.scroll = self.scroll.min(x).max(x + 150.0 + 2.0 * PAD - width);
        } else {
            let y = self.top() + (self.selected / cols) as f32 * self.row_height();
            self.scroll = self.scroll.min(y - self.top()).max(y + self.row_height() - height);
        }
        self.clamp_scroll(hwnd);
    }

    fn refilter(&mut self) {
        if matches!(self.view, View::Files | View::Copies) {
            self.files.rebuild(self.view == View::Copies, &self.query);
        }
        let q = self.query.to_lowercase();
        let found = |a: &str, b: &str| a.to_lowercase().contains(&q) || b.to_lowercase().contains(&q);
        self.shown = match self.view {
            View::Programs => (0..self.programs.len()).filter(|&i| found(&self.programs[i].item.name, &self.programs[i].publisher)).collect(),
            View::Mini => self.mini_matches(),
            _ => (0..self.games.len()).filter(|&i| found(&self.games[i].name, &self.games[i].platform)).collect(),
        };
        self.selected = 0;
        self.scroll = 0.0;
    }

    fn sort_programs(&mut self) {
        match self.sort {
            Sort::Size => self.programs.sort_by_cached_key(|p| (std::cmp::Reverse(p.bytes), p.item.name.to_lowercase())),
            Sort::Date => self.programs.sort_by_cached_key(|p| (std::cmp::Reverse(p.date.clone()), p.item.name.to_lowercase())),
            Sort::Name => self.programs.sort_by_cached_key(|p| p.item.name.to_lowercase()),
        }
        self.icons = self.programs.iter().map(|_| None).collect();
    }

    fn show(&mut self, hwnd: HWND, view: View) {
        self.view = view;
        self.query.clear();
        self.message.clear();
        // Cada vista suelta las imágenes de las otras.
        self.covers.iter_mut().for_each(|c| *c = None);
        self.icons.iter_mut().for_each(|c| *c = None);
        self.hero = None;
        self.refresh_disks();
        match view {
            View::Programs => {
                self.programs = games::programs(&self.games);
                self.sort_programs();
            }
            View::Clean if !self.busy => self.measure(hwnd),
            View::Startup => self.startup = startup::items(),
            View::Settings => self.autostart = startup::starts_with_windows(),
            View::Map => {
                self.programs = games::programs(&self.games);
            }
            View::Mini => {
                self.programs = games::programs(&self.games);
                self.programs.sort_by_cached_key(|p| p.item.name.to_lowercase());
                self.icons = (0..self.games.len() + self.programs.len()).map(|_| None).collect();
            }
            _ => {}
        }
        self.refilter();
        if view == View::Map {
            self.build_map();
        }
    }

    fn refresh_disks(&mut self) {
        self.disks = self.files.drives.iter()
            .filter_map(|d| Some((d.to_string_lossy().trim_end_matches('\\').to_string(), interfaces::disk_space(d)?.1)))
            .collect();
    }

    /// Ejecuta `job` fuera del hilo de la ventana y avisa con WM_DONE.
    fn background(&mut self, hwnd: HWND, job: impl FnOnce() -> Done + Send + 'static) {
        let sender = self.done.0.clone();
        let window = hwnd.0 as isize;
        std::thread::spawn(move || {
            if sender.send(job()).is_ok() {
                unsafe { let _ = PostMessageW(HWND(window as *mut _), WM_DONE, WPARAM(0), LPARAM(0)); }
            }
        });
    }

    fn check_update(&mut self, hwnd: HWND) {
        self.unchecked = 0;
        self.background(hwnd, || Done::Checked(update::check()));
    }

    fn download_update(&mut self, hwnd: HWND, version: String) {
        self.update = Update::Downloading(version.clone());
        self.background(hwnd, move || Done::Installed(update::install(&version)));
    }

    fn measure(&mut self, hwnd: HWND) {
        let list = self.targets.clone();
        self.busy = true;
        self.background(hwnd, move || Done::Measured(system::measure(list)));
    }

    /// Analiza; con `compare`, busca además copias en lo encontrado.
    fn start_scan(&mut self, hwnd: HWND, compare: bool) {
        if self.files.working.is_some() {
            return;
        }
        let cancel = Arc::new(AtomicBool::new(false));
        self.files.working = Some(cancel.clone());
        self.files.message.clear();
        let progress = self.files.progress.clone();
        let say = move |text: String| {
            if let Ok(mut p) = progress.lock() {
                *p = text;
            }
        };
        say("Preparando…".into());
        let known = self.files.files.clone().filter(|_| compare);
        let fresh = known.is_none();
        let targets = match self.files.place {
            0 => scan::user_folders(),
            n => vec![self.files.drives[n - 1].clone()],
        };
        let min = files_view::MINIMUMS[self.files.minimum] << 20;
        let mut installed: Vec<(String, String)> = self.games.iter().map(|g| (g.location.clone(), g.name.clone())).collect();
        let games: Vec<Game> = self.games.iter().map(|g| Game { name: g.name.clone(), ..Default::default() }).collect();
        unsafe { SetTimer(hwnd, 2, 250, None) };
        self.background(hwnd, move || {
            let mut folders = Vec::new();
            let files = known.unwrap_or_else(|| {
                let (mut files, found) = scan::scan(&targets, min, &cancel, |seen, big, dir| {
                    say(format!("{seen} archivos revisados, {big} pesados · {}", dir.display()))
                });
                installed.extend(games::programs(&games).into_iter().map(|p| (p.item.location, p.item.name)));
                scan::mark_owners(&mut files, &installed, &scan::user_folders());
                folders = found;
                files
            });
            let stopped = cancel.load(Ordering::Relaxed);
            if !compare {
                return Done::Scanned { files, folders, stopped };
            }
            let candidates = files.iter().filter(|f| f.owner.is_none()).cloned().collect();
            let copies = scan::duplicates(candidates, &cancel, |path| say(format!("Comparando · {}", path.display())));
            // Primero llega la lista de archivos, para que Archivos también la tenga.
            let found = (!cancel.load(Ordering::Relaxed)).then_some(copies);
            Done::Compared { found: found.map(|c| (files, c)), folders: fresh.then_some(folders) }
        });
    }

    fn stop_working(&mut self, hwnd: HWND) {
        self.files.working = None;
        unsafe { let _ = KillTimer(hwnd, 2); }
    }

    fn finish(&mut self, hwnd: HWND) {
        while let Ok(done) = self.done.1.try_recv() {
            match done {
                Done::Checked(found) => {
                    // Mientras se descarga no se toca.
                    if let (Some(version), false) = (found, matches!(self.update, Update::Downloading(_))) {
                        self.update = Update::Available(version);
                    }
                }
                Done::Installed(result) => {
                    if let Update::Downloading(version) = std::mem::take(&mut self.update) {
                        // Si se cancela el instalador, el aviso sigue ahí.
                        self.update = match result {
                            Ok(()) => Update::Available(version),
                            Err(why) => Update::Failed(version, why),
                        };
                    }
                }
                Done::Measured(list) => {
                    self.targets = list;
                    self.busy = false;
                }
                Done::Cleaned(freed) => {
                    self.refresh_disks();
                    self.message = match freed {
                        Some(n) => format!("{} liberados. Lo que quede estaba en uso o es reciente.", system::bytes_text(n)),
                        None => "Windows no pudo vaciar la Papelera.".into(),
                    };
                    self.measure(hwnd);
                }
                Done::Scanned { files, folders, stopped } => {
                    self.stop_working(hwnd);
                    self.files.files = Some(files);
                    self.files.folders = folders;
                    self.files.copies = None;
                    self.files.marked.clear();
                    self.files.marked_copies.clear();
                    self.files.category = None;
                    if stopped {
                        self.files.message = "Análisis detenido: la lista está incompleta.".into();
                    }
                    self.refresh_files();
                    if self.view == View::Map {
                        self.build_map();
                    }
                }
                Done::Compared { found, folders } => {
                    self.stop_working(hwnd);
                    // Una comparación detenida no trae carpetas nuevas que valgan.
                    if let (Some(folders), true) = (folders, found.is_some()) {
                        self.files.folders = folders;
                    }
                    match found {
                        Some((files, copies)) => {
                            self.files.files = Some(files);
                            self.files.copies = Some(copies);
                            self.files.marked_copies.clear();
                        }
                        None => self.files.message = "Comparación detenida.".into(),
                    }
                    self.refresh_files();
                }
            }
        }
    }

    fn refresh_files(&mut self) {
        if matches!(self.view, View::Files | View::Copies) {
            self.refilter();
        }
    }

    fn toolbar(&mut self, hwnd: HWND, button: Button) -> Option<Action> {
        self.files.message.clear();
        match button {
            Button::Scan => match &self.files.working {
                Some(cancel) => cancel.store(true, Ordering::Relaxed),
                None => self.start_scan(hwnd, false),
            },
            Button::FindCopies => self.start_scan(hwnd, true),
            Button::Recycle => return Some(Action::Recycle),
            other => {
                self.files.click(other);
                if matches!(other, Button::Category | Button::Order | Button::Folders) {
                    self.refilter();
                }
            }
        }
        None
    }

    /// Interruptor de arranque o ajuste elegido.
    fn pick(&mut self, position: usize) {
        self.message.clear();
        match self.view {
            View::Startup => {
                let Some(item) = self.startup.get_mut(position) else { return };
                if let Err(e) = startup::set_enabled(item, !item.enabled) {
                    self.message = if e.kind() == std::io::ErrorKind::PermissionDenied {
                        format!("{} afecta a todos los usuarios: abre Freeblock como administrador.", item.name)
                    } else {
                        format!("No se pudo cambiar {}: {e}", item.name)
                    };
                }
            }
            View::Settings if position < PALETTES.len() => {
                self.palette = position;
                if let Err(e) = library::set_palette(PALETTES[position].key) {
                    self.message = format!("No se pudo guardar el tema: {e}");
                }
            }
            View::Settings if position == PALETTES.len() => {
                let done = std::env::current_exe().and_then(|exe| startup::set_starts_with_windows(&exe, !self.autostart));
                if let Err(e) = done {
                    self.message = format!("No se pudo cambiar el arranque: {e}");
                }
                self.autostart = startup::starts_with_windows();
            }
            View::Settings => match library::set_close_to_tray(!self.close_to_tray) {
                Ok(()) => self.close_to_tray = !self.close_to_tray,
                Err(e) => self.message = format!("No se pudo guardar el ajuste: {e}"),
            },
            _ => {}
        }
    }

    fn reveal_file(&self, position: usize) -> Option<Action> {
        let row = *self.files.rows.get(position)?;
        let path = match row {
            Row::Folder(i) => &self.files.folders.get(i)?.path,
            _ => &self.files.file(row)?.path,
        };
        Some(Action::Open { target: "explorer.exe".into(), args: format!("/select,\"{}\"", path.display()) })
    }

    fn reload(&mut self, hwnd: HWND) {
        self.games = library::load();
        self.covers = self.games.iter().map(|_| None).collect();
        self.show(hwnd, self.view);
    }

    fn load_art(&self, target: &ID2D1HwndRenderTarget, i: usize, scale: f32) -> Option<Art> {
        self.art_of(target, &self.games[i], scale)
    }

    fn art_of(&self, target: &ID2D1HwndRenderTarget, game: &Game, scale: f32) -> Option<Art> {
        if let Some(bitmap) = game.cover.as_ref().and_then(|p| self.load_image(target, p, CARD_W * scale, CARD_H * scale).ok()) {
            return Some(Art { bitmap, cover: true });
        }
        let path = game.icon.as_ref()?;
        let size = ICON * scale;
        let is_image = path.extension().is_some_and(|x| ["png", "jpg", "jpeg", "ico"].iter().any(|e| x.eq_ignore_ascii_case(e)));
        let bitmap = if is_image { self.load_image(target, path, size, size) } else { self.load_icon(target, path, size as u32) };
        Some(Art { bitmap: bitmap.ok()?, cover: false })
    }

    fn load_image(&self, target: &ID2D1HwndRenderTarget, path: &std::path::Path, w: f32, h: f32) -> Result<ID2D1Bitmap> {
        unsafe {
            let decoder = self.wic.CreateDecoderFromFilename(&HSTRING::from(path.as_os_str()), None, GENERIC_READ, WICDecodeMetadataCacheOnDemand)?;
            // Se reduce al tamaño en pantalla antes de guardarla en memoria.
            let scaler = self.wic.CreateBitmapScaler()?;
            scaler.Initialize(&decoder.GetFrame(0)?, w as u32, h as u32, WICBitmapInterpolationModeFant)?;
            self.to_target(target, &scaler.cast()?)
        }
    }

    fn load_icon(&self, target: &ID2D1HwndRenderTarget, path: &std::path::Path, size: u32) -> Result<ID2D1Bitmap> {
        unsafe {
            let mut icon = HICON::default();
            SHDefExtractIconW(&HSTRING::from(path.as_os_str()), 0, 0, Some(&mut icon), None, size).ok()?;
            let bitmap = self.wic.CreateBitmapFromHICON(icon).and_then(|b| self.to_target(target, &b.cast()?));
            let _ = DestroyIcon(icon);
            bitmap
        }
    }

    unsafe fn to_target(&self, target: &ID2D1HwndRenderTarget, source: &IWICBitmapSource) -> Result<ID2D1Bitmap> {
        let converter = self.wic.CreateFormatConverter()?;
        converter.Initialize(source, &GUID_WICPixelFormat32bppPBGRA, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom)?;
        target.CreateBitmapFromWicBitmap(&converter, None)
    }

    fn toggle_favorite(&mut self, hwnd: HWND, position: usize) {
        let Some(&i) = self.shown.get(position) else { return };
        let favorite = !self.games[i].favorite;
        if let Err(e) = library::set_favorite(&self.games[i].id(), favorite) {
            warn(hwnd, &format!("No se pudo guardar el favorito: {e}"));
            return;
        }
        self.games[i].favorite = favorite;
        self.reorder(hwnd, i);
    }

    /// Reordena sin perder el juego elegido.
    fn reorder(&mut self, hwnd: HWND, chosen: usize) {
        let id = self.games[chosen].id();
        library::sort(&mut self.games);
        self.covers = self.games.iter().map(|_| None).collect();
        self.hero = None;
        // En Mini `shown` mezcla juegos y programas: se rehace entero.
        if self.view == View::Mini {
            self.icons.iter_mut().for_each(|c| *c = None);
            self.refilter();
            return;
        }
        // Desde la bandeja se puede jugar estando en otra pestaña, donde `shown` no son juegos.
        if self.view != View::Games {
            return;
        }
        self.refilter();
        self.selected = self.shown.iter().position(|&i| self.games[i].id() == id).unwrap_or(0);
        self.reveal(hwnd);
    }

    /// Cada minuto: suma tiempo a los juegos abiertos (Steam lleva su propia cuenta).
    fn track(&mut self) {
        let exes = library::running_exes();
        let now = library::now();
        let mut plays = Vec::new();
        for game in &mut self.games {
            if game.steam_id.is_none() && library::is_running(game, &exes) {
                game.minutes += 1;
                game.last_played = Some(now.clone());
                plays.push((game.id(), game.minutes));
            }
        }
        if !plays.is_empty() {
            // Si falla se reintenta al minuto siguiente: el total va en memoria.
            let _ = library::record_play(&plays);
        }
    }

    fn start(&self, position: usize) -> Option<Action> {
        self.launch(*self.shown.get(position)?)
    }

    fn launch(&self, index: usize) -> Option<Action> {
        let game = &self.games[index];
        Some(Action::Start { index, target: game.target.clone(), args: game.args.clone() })
    }

    /// Intro, doble clic o botón principal sobre lo elegido.
    fn activate(&self, position: usize) -> Option<Action> {
        match self.view {
            View::Games => self.start(position),
            View::Programs => {
                let item = &self.programs[*self.shown.get(position)?].item;
                Some(Action::Open { target: item.target.clone(), args: item.args.clone() })
            }
            View::Clean => (!self.busy && position < self.targets.len()).then_some(Action::Clean(position)),
            View::Files | View::Copies => self.reveal_file(position),
            View::Startup | View::Settings => None, // se resuelven con `pick`
            View::Map => None,                      // con los botones del panel lateral
            View::Mini => self.open_mini(position),
        }
    }

    /// Solo se pueden quitar los añadidos a mano; los demás hay que desinstalarlos.
    fn remove_game(&self, position: usize) -> Option<Action> {
        let game = &self.games[*self.shown.get(position)?];
        game.manual.then(|| Action::RemoveGame { name: game.name.clone(), exe: game.target.clone() })
    }

    fn toggle_list(&mut self, hwnd: HWND) {
        self.list = !self.list;
        self.covers.iter_mut().for_each(|c| *c = None);
        self.scroll = 0.0;
        self.reveal(hwnd);
        if let Err(e) = library::set_cover_view(!self.list) {
            warn(hwnd, &format!("No se pudo guardar la vista: {e}"));
        }
    }

    /// Miniatura para la tabla: la carátula o, si no hay, el icono.
    fn load_thumb(&self, target: &ID2D1HwndRenderTarget, game: &Game, scale: f32) -> Option<Art> {
        if let Some(bitmap) = game.cover.as_ref().and_then(|p| self.load_image(target, p, 27.0 * scale, 40.0 * scale).ok()) {
            return Some(Art { bitmap, cover: true });
        }
        self.art_of(target, game, scale * 32.0 / ICON)
    }

    fn uninstall(&self, position: usize) -> Option<Action> {
        let p = &self.programs[*self.shown.get(position)?];
        Some(Action::Uninstall { name: p.item.name.clone(), size: p.bytes, command: p.uninstall.clone() })
    }

    fn folder(&self, position: usize) -> Option<Action> {
        let item = &self.programs[*self.shown.get(position)?].item;
        (!item.location.is_empty()).then(|| Action::Reveal(item.location.clone()))
    }

    /// Los juegos que ofrece el menú de la bandeja: los últimos jugados primero.
    fn recent(&self) -> Vec<(String, usize)> {
        let mut list: Vec<usize> = (0..self.games.len()).filter(|&i| !self.games[i].target.is_empty()).collect();
        list.sort_by(|&a, &b| self.games[b].last_played.cmp(&self.games[a].last_played));
        list.into_iter().take(6).map(|i| (self.games[i].name.clone(), i)).collect()
    }

    /// Al esconderse en la bandeja se sueltan las imágenes.
    fn release(&mut self) {
        self.target = None;
        self.covers.iter_mut().for_each(|c| *c = None);
        self.icons.iter_mut().for_each(|c| *c = None);
        self.hero = None;
    }

    fn launched(&mut self, hwnd: HWND, index: usize) {
        let game = &mut self.games[index];
        if game.steam_id.is_none() {
            game.last_played = Some(library::now());
            let _ = library::record_play(&[(game.id(), game.minutes)]);
            self.reorder(hwnd, index);
        }
    }

    fn create_target(&self, hwnd: HWND) -> Result<ID2D1HwndRenderTarget> {
        let mut r = RECT::default();
        unsafe {
            GetClientRect(hwnd, &mut r)?;
            // Por software: no carga el controlador de la gráfica, que es lo que más memoria gasta.
            let props = D2D1_RENDER_TARGET_PROPERTIES {
                r#type: D2D1_RENDER_TARGET_TYPE_SOFTWARE,
                pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_UNKNOWN, alphaMode: D2D1_ALPHA_MODE_UNKNOWN },
                ..Default::default()
            };
            let hwnd_props = D2D1_HWND_RENDER_TARGET_PROPERTIES {
                hwnd,
                pixelSize: D2D_SIZE_U { width: r.right as u32, height: r.bottom as u32 },
                presentOptions: D2D1_PRESENT_OPTIONS_NONE,
            };
            self.d2d.CreateHwndRenderTarget(&props, &hwnd_props)
        }
    }

    fn paint(&mut self, hwnd: HWND) -> Result<()> {
        let (width, height, scale) = App::size(hwnd);
        let target = match &self.target {
            Some(t) => t.clone(),
            None => {
                let t = self.create_target(hwnd)?;
                self.target = Some(t.clone());
                t
            }
        };
        let cols = columns(width);
        let theme = &PALETTES[self.palette];
        unsafe {
            target.SetDpi(96.0 * scale, 96.0 * scale);
            let fill = target.CreateSolidColorBrush(&color(theme.elevado), None)?;
            let ink = target.CreateSolidColorBrush(&color(theme.tinta), None)?;
            let dim = target.CreateSolidColorBrush(&color(theme.tenue), None)?;
            let accent = target.CreateSolidColorBrush(&color(theme.acento), None)?;
            let pen = Pen { target: &target, theme, fill: fill.clone(), ink: ink.clone(), dim: dim.clone(), accent: accent.clone() };
            let text = |s: &str, format: &IDWriteTextFormat, r: D2D_RECT_F, brush: &ID2D1SolidColorBrush| pen.text(s, format, r, brush);

            target.BeginDraw();
            target.Clear(Some(&color(theme.fondo)));
            match self.view {
                View::Games if self.interface == Ui::Console => self.paint_console(&pen, width, height, scale)?,
                View::Map => self.paint_map(&pen, width, height)?,
                View::Mini => self.paint_mini(&pen, width, height, scale),
                View::Games if self.list => {
                    let today = library::now();
                    for position in 0..self.shown.len() {
                        let i = self.shown[position];
                        let y = FILES_TOP + position as f32 * ROW_H - self.scroll;
                        if y + ROW_H < FILES_TOP || y > height {
                            self.covers[i] = None;
                            continue;
                        }
                        if self.covers[i].is_none() {
                            self.covers[i] = Some(self.load_thumb(&target, &self.games[i], scale));
                        }
                        let game = &self.games[i];
                        if position == self.selected {
                            target.FillRectangle(&rect(PAD - 8.0, y, width - 2.0 * PAD + 16.0, ROW_H - 4.0), &fill);
                        }
                        if let Some(Some(art)) = &self.covers[i] {
                            let place = if art.cover { rect(PAD + 3.0, y + 6.0, 27.0, 40.0) } else { rect(PAD, y + 10.0, 32.0, 32.0) };
                            target.DrawBitmap(&art.bitmap, Some(&place), 1.0, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, None);
                        }
                        let platform_x = width - PAD - 620.0;
                        let name = if game.favorite { format!("★ {}", game.name) } else { game.name.clone() };
                        text(&name, &self.body, rect(PAD + 48.0, y + 16.0, platform_x - PAD - 60.0, 20.0), &ink);
                        text(&game.platform, &self.body, rect(platform_x, y + 16.0, 130.0, 20.0), &dim);
                        let size = if game.size == 0 { "—".to_string() } else { system::bytes_text(game.size) };
                        text(&size, &self.body, rect(platform_x + 138.0, y + 16.0, 72.0, 20.0), &ink);
                        text(&library::usage(game.minutes, game.last_played.as_deref(), &today), &self.body, rect(platform_x + 214.0, y + 16.0, 168.0, 20.0), &dim);
                        if game.manual {
                            target.DrawRectangle(&folder_button(width, y), &dim, 1.0, None);
                            text("Quitar", &self.center, folder_button(width, y), &ink);
                        }
                        target.DrawRectangle(&main_button(width, y), &accent, 1.0, None);
                        text("Jugar", &self.center, main_button(width, y), &ink);
                    }
                }
                View::Games => {
                    let today = library::now();
                    for position in 0..self.shown.len() {
                        let i = self.shown[position];
                        let (x, y) = cell(position, cols);
                        let y = y - self.scroll;
                        if y + CELL_H < FILES_TOP || y > height {
                            self.covers[i] = None; // fuera de la vista: se libera
                            continue;
                        }
                        if self.covers[i].is_none() {
                            self.covers[i] = Some(self.load_art(&target, i, scale));
                        }
                        let game = &self.games[i];
                        let card = rect(x, y, CARD_W, CARD_H);
                        let art = self.covers[i].as_ref().and_then(|a| a.as_ref());
                        if !art.is_some_and(|a| a.cover) {
                            target.FillRectangle(&card, &fill);
                            text(&game.name, &self.center, rect(x + 10.0, y + CARD_H / 2.0 + 20.0, CARD_W - 20.0, 22.0), &ink);
                        }
                        if let Some(art) = art {
                            let place = if art.cover { card } else { rect(x + (CARD_W - ICON) / 2.0, y + CARD_H / 2.0 - ICON, ICON, ICON) };
                            target.DrawBitmap(&art.bitmap, Some(&place), 1.0, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, None);
                        }
                        if position == self.selected {
                            target.DrawRectangle(&rect(x - 4.0, y - 4.0, CARD_W + 8.0, CARD_H + 8.0), &accent, 3.0, None);
                        }
                        if game.favorite {
                            target.FillRectangle(&rect(x + CARD_W - 30.0, y + 6.0, 24.0, 24.0), &fill);
                            text("★", &self.center, rect(x + CARD_W - 30.0, y + 6.0, 24.0, 24.0), &accent);
                        }
                        text(&game.name, &self.body, rect(x, y + CARD_H + 8.0, CARD_W, 20.0), &ink);
                        text(&game.platform, &self.body, rect(x, y + CARD_H + 27.0, CARD_W, 20.0), &dim);
                        text(&library::usage(game.minutes, game.last_played.as_deref(), &today), &self.body, rect(x, y + CARD_H + 46.0, CARD_W, 20.0), &dim);
                    }
                }
                View::Programs => {
                    for position in 0..self.shown.len() {
                        let i = self.shown[position];
                        let y = HEADER + position as f32 * ROW_H - self.scroll;
                        if y + ROW_H < HEADER || y > height {
                            self.icons[i] = None;
                            continue;
                        }
                        if self.icons[i].is_none() {
                            self.icons[i] = Some(self.art_of(&target, &self.programs[i].item, scale * 32.0 / ICON).map(|a| a.bitmap));
                        }
                        let p = &self.programs[i];
                        if position == self.selected {
                            target.FillRectangle(&rect(PAD - 8.0, y, width - 2.0 * PAD + 16.0, ROW_H - 4.0), &fill);
                        }
                        if let Some(Some(icon)) = &self.icons[i] {
                            target.DrawBitmap(icon, Some(&rect(PAD, y + 10.0, 32.0, 32.0)), 1.0, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, None);
                        }
                        let size_x = width - PAD - 340.0;
                        let name_w = size_x - PAD - 60.0;
                        text(&p.item.name, &self.body, rect(PAD + 48.0, y + 7.0, name_w, 20.0), &ink);
                        let about: Vec<&str> = [p.publisher.as_str(), &p.version, &p.date].into_iter().filter(|s| !s.is_empty()).collect();
                        text(&about.join("  ·  "), &self.body, rect(PAD + 48.0, y + 27.0, name_w, 20.0), &dim);
                        let size = if p.bytes == 0 { "—".to_string() } else { system::bytes_text(p.bytes) };
                        text(&size, &self.body, rect(size_x, y + 16.0, 90.0, 20.0), &ink);
                        if !p.item.location.is_empty() {
                            target.DrawRectangle(&folder_button(width, y), &dim, 1.0, None);
                            text("Carpeta", &self.center, folder_button(width, y), &ink);
                        }
                        target.DrawRectangle(&main_button(width, y), &accent, 1.0, None);
                        text("Desinstalar", &self.center, main_button(width, y), &ink);
                    }
                }
                View::Clean => {
                    for (i, t) in self.targets.iter().enumerate() {
                        let y = HEADER + i as f32 * CLEAN_H - self.scroll;
                        if i == self.selected {
                            target.FillRectangle(&rect(PAD - 8.0, y, width - 2.0 * PAD + 16.0, CLEAN_H - 8.0), &fill);
                        }
                        let size_x = width - PAD - 240.0;
                        text(t.title, &self.body, rect(PAD, y + 12.0, size_x - PAD - 10.0, 20.0), &ink);
                        text(t.detail, &self.body, rect(PAD, y + 36.0, size_x - PAD - 10.0, 20.0), &dim);
                        let size = if self.busy { "Calculando…".to_string() } else { system::bytes_text(t.bytes) };
                        text(&size, &self.body, rect(size_x, y + 24.0, 100.0, 20.0), &ink);
                        let button = main_button(width, y + 8.0);
                        target.DrawRectangle(&button, if self.busy { &dim } else { &accent }, 1.0, None);
                        text(if t.recycle_bin { "Vaciar" } else { "Limpiar" }, &self.center, button, if self.busy { &dim } else { &ink });
                    }
                }
                View::Files | View::Copies => {
                    let marked = if self.view == View::Copies { &self.files.marked_copies } else { &self.files.marked };
                    let first = (self.scroll / ROW_H) as usize;
                    for (position, &row) in self.files.rows.iter().enumerate().skip(first) {
                        let y = FILES_TOP + position as f32 * ROW_H - self.scroll;
                        if y > height {
                            break;
                        }
                        if position == self.selected {
                            target.FillRectangle(&rect(PAD - 8.0, y, width - 2.0 * PAD + 16.0, ROW_H - 4.0), &fill);
                        }
                        let size_x = width - PAD - 240.0;
                        if let Row::Folder(f) = row {
                            let folder = &self.files.folders[f];
                            let name = folder.path.file_name().unwrap_or_default().to_string_lossy().into_owned();
                            text(&name, &self.body, rect(PAD, y + 7.0, size_x - PAD - 14.0, 20.0), &ink);
                            text(&folder.path.display().to_string(), &self.body, rect(PAD, y + 27.0, size_x - PAD - 14.0, 20.0), &dim);
                            text(&system::bytes_text(folder.size), &self.body, rect(size_x, y + 16.0, 100.0, 20.0), &ink);
                            target.DrawRectangle(&main_button(width, y), &dim, 1.0, None);
                            text("Mostrar", &self.center, main_button(width, y), &ink);
                            continue;
                        }
                        let Some(file) = self.files.file(row) else {
                            if let (Row::Group(g), Some(copies)) = (row, &self.files.copies) {
                                let group = &copies[g];
                                let title = format!("{} copias de {} · sobran {}", group.len(), group[0].name(), system::bytes_text(scan::wasted(group)));
                                text(&title, &self.body, rect(PAD, y + 22.0, width - 2.0 * PAD, 20.0), &accent);
                            }
                            continue;
                        };
                        let check = check_box(y);
                        let locked = file.owner.is_some();
                        target.DrawRectangle(&check, if locked { &dim } else { &ink }, 1.0, None);
                        if marked.contains(&file.path) {
                            target.FillRectangle(&rect(check.left + 4.0, check.top + 4.0, 10.0, 10.0), &accent);
                        }
                        let name_w = size_x - PAD - 48.0;
                        text(&file.name(), &self.body, rect(PAD + 34.0, y + 7.0, name_w, 20.0), if locked { &dim } else { &ink });
                        let folder = file.path.parent().map(|p| p.display().to_string()).unwrap_or_default();
                        let about = match &file.owner {
                            Some(owner) => format!("Parte de {owner} · {folder}"),
                            None => format!("{} · {} · {folder}", file.category, file.date),
                        };
                        text(&about, &self.body, rect(PAD + 34.0, y + 27.0, name_w, 20.0), &dim);
                        text(&system::bytes_text(file.size), &self.body, rect(size_x, y + 16.0, 100.0, 20.0), &ink);
                        target.DrawRectangle(&main_button(width, y), &dim, 1.0, None);
                        text("Mostrar", &self.center, main_button(width, y), &ink);
                    }
                }
                View::Startup => {
                    for (i, item) in self.startup.iter().enumerate() {
                        let y = HEADER + i as f32 * ROW_H - self.scroll;
                        if y + ROW_H < HEADER || y > height {
                            continue;
                        }
                        if i == self.selected {
                            target.FillRectangle(&rect(PAD - 8.0, y, width - 2.0 * PAD + 16.0, ROW_H - 4.0), &fill);
                        }
                        let name_w = width - 2.0 * PAD - 310.0;
                        text(&item.name, &self.body, rect(PAD, y + 7.0, name_w, 20.0), if item.enabled { &ink } else { &dim });
                        text(&item.command, &self.body, rect(PAD, y + 27.0, name_w, 20.0), &dim);
                        text(item.source, &self.body, rect(width - PAD - 290.0, y + 16.0, 160.0, 20.0), &dim);
                        let button = main_button(width, y);
                        target.DrawRectangle(&button, if item.enabled { &accent } else { &dim }, 1.0, None);
                        text(if item.enabled { "Activado" } else { "Desactivado" }, &self.center, button, &ink);
                    }
                }
                View::Settings => {
                    for i in 0..PALETTES.len() + 2 {
                        let y = HEADER + i as f32 * ROW_H - self.scroll;
                        if i == self.selected {
                            target.FillRectangle(&rect(PAD - 8.0, y, width - 2.0 * PAD + 16.0, ROW_H - 4.0), &fill);
                        }
                        let check = check_box(y);
                        target.DrawRectangle(&check, &ink, 1.0, None);
                        let on = match i.checked_sub(PALETTES.len()) {
                            None => i == self.palette,
                            Some(0) => self.autostart,
                            Some(_) => self.close_to_tray,
                        };
                        if on {
                            target.FillRectangle(&rect(check.left + 4.0, check.top + 4.0, 10.0, 10.0), &accent);
                        }
                        let label = match PALETTES.get(i) {
                            Some(p) => format!("Tema {}", p.label),
                            None if i == PALETTES.len() => "Iniciar con Windows, en la bandeja".to_string(),
                            None => "Al cerrar, seguir en la bandeja".to_string(),
                        };
                        text(&label, &self.body, rect(PAD + 34.0, y + 16.0, 300.0, 20.0), &ink);
                        if let Some(p) = PALETTES.get(i) {
                            for (n, shade) in [p.fondo, p.elevado, p.tinta, p.acento].into_iter().enumerate() {
                                let swatch = rect(PAD + 340.0 + n as f32 * 34.0, y + 12.0, 28.0, 28.0);
                                target.FillRectangle(&swatch, &target.CreateSolidColorBrush(&color(shade), None)?);
                                target.DrawRectangle(&swatch, &dim, 1.0, None);
                            }
                        }
                    }
                }
            }
            // La cabecera se pinta al final para tapar lo que pasa por debajo al desplazar.
            let back = target.CreateSolidColorBrush(&color(theme.fondo), None)?;
            // En la consola nada se desplaza hacia arriba y la imagen del juego llega hasta el borde.
            if !self.console_home() && self.view != View::Map {
                target.FillRectangle(&rect(0.0, 0.0, width, self.top() - 8.0), &back);
            }
            let tabs = if self.view == View::Mini { Vec::new() } else { self.tab_rects() };
            for (r, label, view) in tabs {
                text(label, &self.title, r, if view == self.view { &ink } else { &dim });
                if view == self.view {
                    target.FillRectangle(&rect(r.left, 47.0, r.right - r.left, 3.0), &accent);
                }
            }
            if self.view == View::Mini {
                self.paint_mini_header(&pen, width);
            } else {
                text(&self.summary(), &self.body, rect(PAD, 56.0, width - 2.0 * PAD, 20.0), &dim);
            }
            self.paint_footer(&pen, width, height);
            if self.view == View::Games && self.interface != Ui::Console {
                let toggle = if self.list { "Ver carátulas" } else { "Ver en lista" };
                for (i, label) in [toggle, "Añadir juego"].iter().enumerate() {
                    target.DrawRectangle(&tool_button(i), &dim, 1.0, None);
                    text(label, &self.center, tool_button(i), &ink);
                }
            }
            if matches!(self.view, View::Files | View::Copies) {
                for (i, (button, label)) in self.files.buttons(self.view == View::Copies).iter().enumerate() {
                    let r = tool_button(i);
                    let strong = matches!(button, Button::Recycle | Button::Scan | Button::FindCopies);
                    target.DrawRectangle(&r, if strong { &accent } else { &dim }, 1.0, None);
                    text(label, &self.center, r, &ink);
                }
            }
            if target.EndDraw(None, None).is_err() {
                // Se perdió el dispositivo: se vuelve a crear en el siguiente pintado.
                self.release();
                let _ = InvalidateRect(hwnd, None, false);
            }
        }
        Ok(())
    }

    fn summary(&self) -> String {
        let files = matches!(self.view, View::Files | View::Copies);
        if files && (self.query.is_empty() || self.files.working.is_some()) {
            return self.files.summary(self.view == View::Copies);
        }
        if files {
            return format!("Filtrando por «{}»: {} filas. Esc para borrar.", self.query, self.files.rows.len());
        }
        if !self.query.is_empty() {
            let total = if self.view == View::Programs { self.programs.len() } else { self.games.len() };
            return format!("Buscando «{}»: {} de {total}. Esc para borrar.", self.query, self.shown.len());
        }
        match self.view {
            View::Games if self.games.is_empty() => "No he encontrado juegos instalados.".into(),
            View::Games => format!("{} instalados. Escribe para buscar · doble clic o Intro: jugar · clic derecho: favorito · Ins: añadir", self.games.len()),
            View::Programs => {
                let by = match self.sort {
                    Sort::Size => "tamaño",
                    Sort::Date => "fecha",
                    Sort::Name => "nombre",
                };
                format!("{} programas · por {by} (F2 cambia) · Intro: abrir · Supr: desinstalar · Ctrl+O: carpeta", self.programs.len())
            }
            View::Clean if !self.message.is_empty() => self.message.clone(),
            View::Clean if self.busy => "Trabajando…".into(),
            View::Files | View::Copies => String::new(), // resuelto arriba
            View::Startup | View::Settings if !self.message.is_empty() => self.message.clone(),
            View::Map if !self.message.is_empty() => self.message.clone(),
            View::Map => "Cada bloque ocupa lo que pesa. Clic para ver qué es, doble clic o Intro para actuar.".into(),
            View::Mini => String::new(), // en Mini va la caja de búsqueda
            View::Startup => format!("{} programas arrancan con Windows · Intro o el botón: activar o desactivar (no se borra nada)", self.startup.len()),
            View::Settings => if self.hotkey {
                "Intro o clic para elegir. Ctrl+Alt+J muestra u oculta la ventana desde cualquier programa.".into()
            } else {
                "Intro o clic para elegir. Otro programa usa Ctrl+Alt+J: ese atajo no funciona ahora.".into()
            },
            View::Clean => format!("Se pueden liberar hasta {}. Intro o el botón para limpiar.", system::bytes_text(self.targets.iter().map(|t| t.bytes).sum())),
        }
    }

    /// Devuelve qué hay que iniciar, para hacerlo ya sin el estado prestado.
    fn handle(&mut self, hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> Option<Action> {
        let (width, _, scale) = App::size(hwnd);
        let (count, cols) = self.layout(width);
        let last = count.saturating_sub(1);
        let point = || ((lparam.0 & 0xFFFF) as i16 as f32 / scale, ((lparam.0 >> 16) & 0xFFFF) as i16 as f32 / scale);
        match msg {
            WM_SIZE => {
                self.release();
                self.clamp_scroll(hwnd);
            }
            WM_MOUSEWHEEL if self.console_home() => {
                // En la consola la rueda pasa de un juego a otro.
                self.selected = if (wparam.0 >> 16) as i16 > 0 { self.selected.saturating_sub(1) } else { (self.selected + 1).min(last) };
                self.reveal(hwnd);
            }
            WM_MOUSEWHEEL => {
                self.scroll -= ((wparam.0 >> 16) as i16 as f32 / 120.0) * 90.0;
                self.clamp_scroll(hwnd);
            }
            WM_TIMER if wparam.0 == 1 => {
                self.track();
                // Puede pasar días en la bandeja: se vuelve a mirar una vez al día.
                self.unchecked += 1;
                if self.unchecked >= 24 * 60 {
                    self.check_update(hwnd);
                }
            }
            WM_TIMER => {} // solo repintar el progreso
            WM_DONE => self.finish(hwnd),
            WM_LBUTTONDOWN | WM_LBUTTONDBLCLK | WM_RBUTTONUP => {
                let (x, y) = point();
                if let Some(action) = self.interface_click(hwnd, msg, x, y) {
                    return action;
                }
                if y >= 80.0 && y < self.top() && msg != WM_RBUTTONUP {
                    if self.view == View::Games {
                        // Un solo clic: el segundo de un doble clic no deshace el cambio ni reabre el diálogo.
                        let pressed = (0..2).find(|&i| msg == WM_LBUTTONDOWN && inside(tool_button(i), x, y))?;
                        if pressed == 1 {
                            return Some(Action::AddGame);
                        }
                        self.toggle_list(hwnd);
                        unsafe { let _ = InvalidateRect(hwnd, None, false); }
                        return None;
                    }
                    let buttons = self.files.buttons(self.view == View::Copies);
                    let pressed = buttons.iter().enumerate().find(|(i, _)| inside(tool_button(*i), x, y))?.1 .0;
                    // El segundo clic de un doble clic no detiene lo que acaba de empezar.
                    if msg == WM_LBUTTONDBLCLK && matches!(pressed, Button::Scan | Button::FindCopies | Button::Recycle) {
                        return None;
                    }
                    let action = self.toolbar(hwnd, pressed);
                    unsafe { let _ = InvalidateRect(hwnd, None, false); }
                    return action;
                }
                if y < self.top() {
                    // Cada pestaña se lleva la mitad del hueco con sus vecinas.
                    let (.., view) = self.tab_rects().into_iter().find(|(r, ..)| y < 52.0 && x >= r.left - TAB_GAP / 2.0 && x < r.right + TAB_GAP / 2.0)?;
                    if msg != WM_LBUTTONDOWN || view == self.view {
                        return None;
                    }
                    self.show(hwnd, view);
                } else {
                    let position = match self.view {
                        View::Games if !self.list => hit(x, y, self.scroll, cols, count)?,
                        _ => Some(((y + self.scroll - self.top()) / self.row_height()) as usize).filter(|&i| i < count)?,
                    };
                    self.selected = position;
                    unsafe { let _ = InvalidateRect(hwnd, None, false); }
                    let row = self.top() + position as f32 * self.row_height() - self.scroll;
                    let click = msg == WM_LBUTTONDOWN;
                    return match self.view {
                        View::Games if msg == WM_RBUTTONUP => {
                            self.toggle_favorite(hwnd, position);
                            None
                        }
                        View::Games if self.list && click && inside(main_button(width, row), x, y) => self.start(position),
                        View::Games if self.list && click && inside(folder_button(width, row), x, y) => self.remove_game(position),
                        // El doble clic sobre un botón de la tabla no juega además.
                        View::Games if self.list && x >= width - PAD - 232.0 => None,
                        View::Programs if click && inside(main_button(width, row), x, y) => self.uninstall(position),
                        View::Programs if click && inside(folder_button(width, row), x, y) => self.folder(position),
                        View::Clean if click && inside(main_button(width, row + 8.0), x, y) => self.activate(position),
                        View::Games if msg == WM_LBUTTONDBLCLK => self.activate(position),
                        View::Startup if click && inside(main_button(width, row), x, y) => {
                            self.pick(position);
                            None
                        }
                        View::Settings if click => {
                            self.pick(position);
                            None
                        }
                        // En programas, el doble clic sobre un botón no abre además el programa.
                        View::Programs if msg == WM_LBUTTONDBLCLK && x < width - PAD - 340.0 => self.activate(position),
                        View::Files | View::Copies if inside(main_button(width, row), x, y) => {
                            if click { self.reveal_file(position) } else { None }
                        }
                        View::Files | View::Copies if click => {
                            self.files.toggle(position, self.view == View::Copies);
                            None
                        }
                        _ => None,
                    };
                }
            }
            WM_CHAR => {
                if matches!(self.view, View::Clean | View::Startup | View::Settings | View::Map) {
                    return None;
                }
                match char::from_u32(wparam.0 as u32)? {
                    '\u{8}' => {
                        self.query.pop();
                    }
                    '\u{1b}' => self.query.clear(),
                    // En las listas de archivos la barra espaciadora marca.
                    ' ' if matches!(self.view, View::Files | View::Copies) => return None,
                    // shortcut: ignora caracteres fuera del plano básico (emojis); no salen en títulos.
                    c if !c.is_control() => self.query.push(c),
                    _ => return None,
                }
                self.refilter();
            }
            WM_KEYDOWN => {
                let control = unsafe { GetKeyState(VK_CONTROL.0 as i32) } < 0;
                if let Some(action) = self.interface_key(hwnd, VIRTUAL_KEY(wparam.0 as u16), control) {
                    self.reveal(hwnd);
                    return action;
                }
                let tabs = self.tabs();
                let current = tabs.iter().position(|t| t.1 == self.view).unwrap_or(0);
                match VIRTUAL_KEY(wparam.0 as u16) {
                    VK_TAB if control && self.view != View::Mini => self.show(hwnd, tabs[(current + 1) % tabs.len()].1),
                    VK_LEFT => self.selected = self.selected.saturating_sub(1),
                    VK_RIGHT => self.selected = (self.selected + 1).min(last),
                    VK_UP => self.selected = self.selected.saturating_sub(cols),
                    VK_DOWN => self.selected = (self.selected + cols).min(last),
                    VK_RETURN | VK_SPACE if matches!(self.view, View::Startup | View::Settings) => self.pick(self.selected),
                    VK_RETURN => return self.activate(self.selected),
                    VK_D if control && self.view == View::Games => self.toggle_favorite(hwnd, self.selected),
                    VK_O if control && self.view == View::Programs => return self.folder(self.selected),
                    VK_DELETE if self.view == View::Programs => return self.uninstall(self.selected),
                    VK_F2 if self.view == View::Games && self.interface != Ui::Console => self.toggle_list(hwnd),
                    VK_INSERT if self.view == View::Games => return Some(Action::AddGame),
                    VK_DELETE if self.view == View::Games => return self.remove_game(self.selected),
                    VK_F2 if self.view == View::Programs => {
                        self.sort = match self.sort {
                            Sort::Size => Sort::Date,
                            Sort::Date => Sort::Name,
                            Sort::Name => Sort::Size,
                        };
                        self.sort_programs();
                        self.refilter();
                    }
                    VK_SPACE if matches!(self.view, View::Files | View::Copies) => {
                        self.files.toggle(self.selected, self.view == View::Copies)
                    }
                    VK_O if control && matches!(self.view, View::Files | View::Copies) => return self.reveal_file(self.selected),
                    VK_DELETE if matches!(self.view, View::Files | View::Copies) && self.files.working.is_none() => return Some(Action::Recycle),
                    VK_ESCAPE => {
                        if let Some(cancel) = &self.files.working {
                            cancel.store(true, Ordering::Relaxed);
                        }
                    }
                    VK_F5 if self.view == View::Files => self.start_scan(hwnd, false),
                    VK_F5 if self.view == View::Copies => self.start_scan(hwnd, true),
                    VK_F5 => self.reload(hwnd),
                    _ => return None,
                }
                self.reveal(hwnd);
            }
            _ => return None,
        }
        unsafe { let _ = InvalidateRect(hwnd, None, false); }
        None
    }
}

/// Abre un programa, carpeta o URI. Los .exe se inician desde su carpeta.
fn open(hwnd: HWND, target: &str, args: &str) -> bool {
    if target.is_empty() {
        return false;
    }
    let file = std::path::Path::new(target);
    let dir = file.parent().filter(|_| file.is_file()).map(|p| HSTRING::from(p.as_os_str())).unwrap_or_default();
    let code = unsafe { ShellExecuteW(hwnd, w!("open"), &HSTRING::from(target), &HSTRING::from(args), &dir, SW_SHOWNORMAL) };
    code.0 as usize > 32
}

fn confirm(hwnd: HWND, message: &str, yes: &str) -> bool {
    let question = dialog::Dialog { title: "Freeblock", message, yes, no: Some("Cancelar"), checks: &[], danger: true };
    dialog::open(hwnd, &question).is_some()
}

fn with_app<T>(f: impl FnOnce(&mut App) -> T) -> Option<T> {
    APP.with(|a| a.try_borrow_mut().ok()?.as_mut().map(f))
}

fn perform(hwnd: HWND, action: Action) {
    match action {
        Action::Start { index, target, args } => {
            if open(hwnd, &target, &args) {
                with_app(|app| app.launched(hwnd, index));
                minimize_mini(hwnd);
            } else {
                warn(hwnd, "No se pudo iniciar el juego.");
            }
        }
        Action::Open { target, args } => {
            if !open(hwnd, &target, &args) {
                warn(hwnd, "No sé cómo abrir este programa.");
            } else {
                minimize_mini(hwnd);
            }
        }
        Action::Minimize => unsafe {
            let _ = ShowWindow(hwnd, SW_MINIMIZE);
        },
        Action::Resize { from } => resize(hwnd, from),
        Action::AddGame => add_game(hwnd),
        Action::Update(version) => {
            if confirm(hwnd, &format!("¿Actualizar a Freeblock {version}?\n\nSe descargará de GitHub, se comprobará su firma y se abrirá el instalador."), "Actualizar") {
                with_app(|app| app.download_update(hwnd, version));
            }
        }
        Action::RemoveGame { name, exe } => {
            if confirm(hwnd, &format!("¿Quitar {name} de la lista?\n\nLo añadiste a mano, así que solo se quita de aquí. El juego sigue en tu PC."), "Quitar") {
                match library::remove_manual(&exe) {
                    Ok(()) => {
                        with_app(|app| app.reload(hwnd));
                    }
                    Err(e) => warn(hwnd, &format!("No se pudo quitar: {e}")),
                }
            }
        }
        Action::Reveal(dir) => {
            if !std::path::Path::new(&dir).is_dir() || !open(hwnd, &dir, "") {
                warn(hwnd, "No se pudo abrir la carpeta.");
            }
        }
        Action::Uninstall { name, size, command } => {
            let frees = if size > 0 { format!(" Libera {}.", system::bytes_text(size)) } else { String::new() };
            if confirm(hwnd, &format!("¿Desinstalar {name}?\n\nSe abrirá su desinstalador.{frees}"), "Abrir desinstalador") {
                let (program, args) = system::uninstall_command(&command);
                if !open(hwnd, &program, &args) {
                    warn(hwnd, "No se pudo abrir el desinstalador.");
                }
            }
        }
        Action::Clean(i) => {
            let Some(Some(t)) = with_app(|app| app.targets.get(i).cloned()) else { return };
            if t.bytes == 0 {
                with_app(|app| app.message = "No hay nada que limpiar ahí.".into());
            } else if confirm(hwnd, &format!("¿{} {} ({})?\n\n{}", if t.recycle_bin { "Vaciar la" } else { "Limpiar" },
                if t.recycle_bin { "Papelera".to_string() } else { t.title.to_lowercase() }, system::bytes_text(t.bytes), t.detail), if t.recycle_bin { "Vaciar" } else { "Limpiar" }) {
                with_app(|app| {
                    if !app.busy {
                        app.message = "Limpiando…".into();
                        app.busy = true;
                        app.background(hwnd, move || Done::Cleaned(system::clean(&t)));
                    }
                });
            }
        }
        Action::Recycle => {
            let Some((duplicates, selection)) = with_app(|app| {
                let duplicates = app.view == View::Copies;
                (duplicates, app.files.selection(duplicates))
            }) else { return };
            let (paths, size) = match selection {
                Ok(s) => s,
                Err(why) => {
                    with_app(|app| app.files.message = why.into());
                    unsafe { let _ = InvalidateRect(hwnd, None, false); }
                    return;
                }
            };
            let what = match paths.as_slice() {
                [one] => one.file_name().unwrap_or_default().to_string_lossy().into_owned(),
                many => format!("{} archivos", many.len()),
            };
            let question = format!("¿Enviar {what} a la Papelera?\n\n{}. Podrás restaurarlos desde la Papelera; el espacio se libera al vaciarla. \
                Si alguno no cabe, Windows te preguntará antes de borrarlo.", system::bytes_text(size));
            if confirm(hwnd, &question, "Enviar a la Papelera") {
                let failed = scan::recycle(hwnd, &paths);
                let gone = paths.iter().filter(|p| !p.exists()).cloned().collect();
                with_app(|app| {
                    app.files.forget(&gone);
                    app.files.message = format!("{} en la Papelera.", paths.len() - failed);
                    if failed > 0 {
                        app.files.message += &format!(" {failed} no se pudieron mover: en uso o protegidos.");
                    }
                    if duplicates == (app.view == View::Copies) {
                        app.refilter();
                    }
                });
            }
        }
    }
    unsafe { let _ = InvalidateRect(hwnd, None, false); }
}

fn warn(hwnd: HWND, message: &str) {
    dialog::open(hwnd, &dialog::Dialog { title: "Freeblock", message, yes: "Aceptar", no: None, checks: &[], danger: false });
}

fn add_game(hwnd: HWND) {
    let Some(path) = manual::pick_exe(hwnd) else { return };
    let exe = path.to_string_lossy().into_owned();
    if with_app(|app| app.games.iter().any(|g| g.target.eq_ignore_ascii_case(&exe))) == Some(true) {
        warn(hwnd, "Ese juego ya está en la lista.");
        return;
    }
    if let Err(e) = library::add_manual(&manual::name_of(&path), &exe) {
        warn(hwnd, &format!("No se pudo añadir el juego: {e}"));
        return;
    }
    with_app(|app| {
        app.reload(hwnd);
        // Deja elegido el que se acaba de añadir.
        app.selected = app.shown.iter().position(|&i| app.games[i].target == exe).unwrap_or(0);
        app.reveal(hwnd);
    });
}

/// Mini se quita de en medio después de abrir algo.
fn minimize_mini(hwnd: HWND) {
    if with_app(|app| app.view == View::Mini) == Some(true) {
        unsafe { let _ = ShowWindow(hwnd, SW_MINIMIZE); }
    }
}

/// Ajusta la ventana a la interfaz nueva. Va fuera del préstamo: SetWindowPos envía WM_SIZE al momento.
fn resize(hwnd: HWND, from: Ui) {
    let Some((to, normal)) = with_app(|app| (app.interface, app.normal)) else { return };
    unsafe {
        let scale = GetDpiForWindow(hwnd) as i32;
        if to == Ui::Mini && IsZoomed(hwnd).as_bool() {
            let _ = ShowWindow(hwnd, SW_RESTORE);
        }
        let mut r = RECT::default();
        let _ = GetWindowRect(hwnd, &mut r);
        let now = ((r.right - r.left) * 96 / scale, (r.bottom - r.top) * 96 / scale);
        let (min_w, min_h) = to.min_size();
        let size = if to == Ui::Mini {
            with_app(|app| app.normal = now);
            (440, 640)
        } else if from == Ui::Mini {
            (normal.0.max(min_w), normal.1.max(min_h))
        } else if !IsZoomed(hwnd).as_bool() && (now.0 < min_w || now.1 < min_h) {
            (now.0.max(min_w), now.1.max(min_h))
        } else {
            let _ = InvalidateRect(hwnd, None, false);
            return;
        };
        let _ = SetWindowPos(hwnd, None, 0, 0, size.0 * scale / 96, size.1 * scale / 96, SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE);
        let _ = InvalidateRect(hwnd, None, false);
    }
}

fn tray_menu(hwnd: HWND) {
    let recent = with_app(|app| app.recent()).unwrap_or_default();
    let names: Vec<String> = recent.iter().map(|r| r.0.clone()).collect();
    match shell::menu(hwnd, &names) {
        Some(shell::Choice::Open) => shell::reveal(hwnd),
        Some(shell::Choice::Exit) => unsafe {
            let _ = DestroyWindow(hwnd);
        },
        Some(shell::Choice::Game(i)) => {
            if let Some(action) = recent.get(i).and_then(|r| with_app(|app| app.launch(r.1)).flatten()) {
                perform(hwnd, action);
            }
        }
        None => {}
    }
}

/// Número del aviso "TaskbarCreated"; 0 (WM_NULL) hasta registrarlo.
static TASKBAR: AtomicU32 = AtomicU32::new(0);

thread_local!(static APP: RefCell<Option<App>> = const { RefCell::new(None) });

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_DESTROY => {
            shell::remove_tray(hwnd);
            PostQuitMessage(0);
        }
        WM_CLOSE if with_app(|app| app.close_to_tray) == Some(true) => {
            let _ = ShowWindow(hwnd, SW_HIDE);
            with_app(App::release);
        }
        shell::WM_EXIT => {
            let _ = DestroyWindow(hwnd);
        }
        shell::WM_SHOW => shell::reveal(hwnd),
        WM_HOTKEY => shell::toggle(hwnd),
        shell::WM_TRAY => match lparam.0 as u32 {
            WM_LBUTTONUP => shell::reveal(hwnd),
            WM_RBUTTONUP => tray_menu(hwnd),
            _ => {}
        },
        // El Explorador se ha reiniciado: hay que volver a poner el icono.
        _ if msg == TASKBAR.load(Ordering::Relaxed) => shell::add_tray(hwnd),
        WM_PAINT => {
            APP.with(|a| {
                if let Ok(mut a) = a.try_borrow_mut() {
                    if let Some(app) = a.as_mut() {
                        let _ = app.paint(hwnd);
                    }
                }
            });
            let _ = ValidateRect(hwnd, None);
        }
        WM_GETMINMAXINFO => {
            // Por debajo de este ancho los botones de las listas se montan sobre el texto.
            let scale = GetDpiForWindow(hwnd) as i32;
            let (w, h) = with_app(|app| app.interface).unwrap_or(Ui::Panel).min_size();
            (*(lparam.0 as *mut MINMAXINFO)).ptMinTrackSize = POINT { x: w * scale / 96, y: h * scale / 96 };
        }
        WM_SIZE | WM_MOUSEWHEEL | WM_LBUTTONDOWN | WM_LBUTTONDBLCLK | WM_RBUTTONUP | WM_CHAR | WM_KEYDOWN | WM_TIMER | WM_DONE => {
            if let Some(action) = with_app(|app| app.handle(hwnd, msg, wparam, lparam)).flatten() {
                perform(hwnd, action);
            }
        }
        _ => return DefWindowProcW(hwnd, msg, wparam, lparam),
    }
    LRESULT(0)
}

fn main() -> Result<()> {
    unsafe {
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2)?;
        CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()?;
        let has = |flag: &str| std::env::args().any(|a| a == flag);
        let silent = has("--silencioso");
        if has("--desinstalar") {
            install::uninstall(silent);
            return Ok(());
        }
        if std::env::current_exe().is_ok_and(|exe| install::is_setup(&exe)) {
            install::install(silent);
            return Ok(());
        }
        // shortcut: dos arranques a la vez podrían abrir dos ventanas; un mutex si llega a pasar.
        if let Some(other) = shell::running() {
            shell::show_other(other);
            return Ok(());
        }
        let app = App::new()?;
        let interface = app.interface;
        APP.with(|a| *a.borrow_mut() = Some(app));

        let instance = GetModuleHandleW(None)?;
        let class = WNDCLASSW {
            style: CS_DBLCLKS,
            lpfnWndProc: Some(wndproc),
            hInstance: instance.into(),
            lpszClassName: shell::CLASS,
            hIcon: shell::icon(),
            hCursor: LoadCursorW(None, IDC_ARROW)?,
            ..Default::default()
        };
        RegisterClassW(&class);
        let hwnd = CreateWindowExW(Default::default(), class.lpszClassName, w!("Freeblock"), WS_OVERLAPPEDWINDOW,
            CW_USEDEFAULT, CW_USEDEFAULT, 1280, 800, None, None, instance, None)?;
        let scale = GetDpiForWindow(hwnd) as i32;
        if interface == Ui::Mini {
            SetWindowPos(hwnd, None, 0, 0, 440 * scale / 96, 640 * scale / 96, SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE)?;
        }
        with_app(|app| app.show(hwnd, interface.home()));
        TASKBAR.store(RegisterWindowMessageW(w!("TaskbarCreated")), Ordering::Relaxed);
        shell::add_tray(hwnd);
        let hotkey = shell::hotkey(hwnd);
        with_app(|app| {
            app.hotkey = hotkey;
            app.check_update(hwnd);
        });
        // Al arrancar con Windows se queda en la bandeja, contando las horas.
        if !has("--segundo-plano") {
            let _ = ShowWindow(hwnd, SW_SHOWDEFAULT);
        }
        SetTimer(hwnd, 1, 60_000, None);

        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejilla() {
        assert_eq!(columns(100.0), 1);
        let (x, y) = cell(3, 2);
        assert_eq!(hit(x + 1.0, y + 1.0, 0.0, 2, 5), Some(3));
        assert_eq!(hit(x + 1.0, y - 51.0, 50.0, 2, 5), None); // hueco del nombre
        assert_eq!(hit(PAD + 1.0, FILES_TOP - 1.0, 400.0, 2, 5), None); // tapado por la cabecera
    }
}
