//! Diálogos con el aspecto de la app, en vez de los de Windows: avisos, confirmaciones y el instalador.
use crate::theme::{self, Palette, PALETTES};
use crate::{lang, library, shell};
use std::cell::RefCell;
use std::thread;
use std::time::{Duration, Instant};
use windows::core::{w, Interface, Result, HSTRING, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_UNKNOWN;
use windows::Win32::Graphics::Gdi::{InvalidateRect, ScreenToClient, ValidateRect};
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

const WIDTH: f32 = 460.0;
const PAD: f32 = 24.0;
const BAR: f32 = 44.0;
const CHECK_H: f32 = 34.0;
const BUTTON_H: f32 = 34.0;
const FOOT: f32 = 70.0;
const STEPS: [lang::Text; 3] = [["Opciones", "Options"], ["Instalando", "Installing"], ["Listo", "Done"]];
const STEPS_H: f32 = 36.0;
const TASK_H: f32 = 28.0;

pub struct Dialog<'a> {
    pub title: &'a str,
    /// Lo que va antes de la primera línea en blanco se pinta como encabezado.
    pub message: &'a str,
    pub yes: &'a str,
    /// Sin él es un aviso con un solo botón.
    pub no: Option<&'a str>,
    pub checks: &'a [(&'a str, bool)],
    /// Lo que borra algo empieza con el foco en Cancelar.
    pub danger: bool,
}

fn parts(message: &str) -> (&str, &str) {
    message.split_once("\n\n").unwrap_or(("", message))
}

fn step(focus: usize, count: usize, back: bool) -> usize {
    (focus + if back { count - 1 } else { 1 }) % count
}

fn color(hex: u32) -> D2D1_COLOR_F {
    let channel = |shift: u32| ((hex >> shift) & 0xFF) as f32 / 255.0;
    D2D1_COLOR_F { r: channel(16), g: channel(8), b: channel(0), a: 1.0 }
}

fn rect(x: f32, y: f32, w: f32, h: f32) -> D2D_RECT_F {
    D2D_RECT_F { left: x, top: y, right: x + w, bottom: y + h }
}

fn round(r: D2D_RECT_F, radius: f32) -> D2D1_ROUNDED_RECT {
    D2D1_ROUNDED_RECT { rect: r, radiusX: radius, radiusY: radius }
}

fn inside(r: D2D_RECT_F, x: f32, y: f32) -> bool {
    x >= r.left && x < r.right && y >= r.top && y < r.bottom
}

struct State {
    theme: &'static Palette,
    /// Paso del instalador, de 1 a 3; 0 en un diálogo suelto.
    page: usize,
    /// En la pantalla de progreso no hay botones: solo la lista de lo que se va haciendo.
    tasks: Vec<IDWriteTextLayout>,
    done: usize,
    tasks_y: f32,
    title: String,
    heading: Option<IDWriteTextLayout>,
    body: IDWriteTextLayout,
    labels: Vec<IDWriteTextLayout>,
    /// Primero las casillas, luego el botón principal y, si lo hay, el de cancelar.
    items: Vec<D2D_RECT_F>,
    checks: Vec<bool>,
    body_y: f32,
    height: f32,
    focus: usize,
    hover: Option<usize>,
    pressed: Option<usize>,
    /// `Some(true)`: aceptado.
    answer: Option<bool>,
    d2d: ID2D1Factory,
    target: Option<ID2D1HwndRenderTarget>,
    icon: Option<ID2D1Bitmap>,
}

impl State {
    fn new(d: &Dialog, page: usize, tasks: &[&str]) -> Result<State> {
        unsafe {
            let write: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
            let format = |size: f32, weight| {
                write.CreateTextFormat(w!("Segoe UI"), None, weight, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_STRETCH_NORMAL, size, w!("es-es"))
            };
            let big = format(20.0, DWRITE_FONT_WEIGHT_SEMI_BOLD)?;
            let small = format(14.0, DWRITE_FONT_WEIGHT_NORMAL)?;
            let layout = |s: &str, f: &IDWriteTextFormat| -> Result<(IDWriteTextLayout, DWRITE_TEXT_METRICS)> {
                let wide: Vec<u16> = s.encode_utf16().collect();
                let l = write.CreateTextLayout(&wide, f, WIDTH - 2.0 * PAD, 1000.0)?;
                let mut m = DWRITE_TEXT_METRICS::default();
                l.GetMetrics(&mut m)?;
                Ok((l, m))
            };

            let (head, text) = parts(d.message);
            let mut y = BAR + 8.0 + if page > 0 { STEPS_H } else { 0.0 };
            let heading = if head.is_empty() {
                None
            } else {
                let (l, m) = layout(head, &big)?;
                y += m.height + 10.0;
                Some(l)
            };
            let body_y = y;
            let (body, m) = layout(text, &small)?;
            y += m.height + 18.0;

            let tasks_y = y;
            let tasks = tasks.iter().map(|t| Ok(layout(t, &small)?.0)).collect::<Result<Vec<_>>>()?;
            if !tasks.is_empty() {
                y += tasks.len() as f32 * TASK_H + 40.0;
            }

            let mut items = Vec::new();
            let mut labels = Vec::new();
            for (label, _) in d.checks {
                items.push(rect(PAD, y, WIDTH - 2.0 * PAD, CHECK_H));
                labels.push(layout(label, &small)?.0);
                y += CHECK_H;
            }
            if !d.checks.is_empty() {
                y += 12.0;
            }
            let mut right = WIDTH - PAD;
            let row = y + (FOOT - BUTTON_H) / 2.0;
            let mut buttons = Vec::new();
            // De derecha a izquierda: cancelar queda en el borde.
            for label in d.no.iter().chain([&d.yes]).filter(|_| tasks.is_empty()) {
                let (l, m) = layout(label, &small)?;
                let w = (m.width + 40.0).max(108.0);
                l.SetMaxWidth(w)?;
                l.SetMaxHeight(BUTTON_H)?;
                l.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER)?;
                l.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
                right -= w;
                buttons.push((rect(right, row, w, BUTTON_H), l));
                right -= 10.0;
            }
            for (r, l) in buttons.into_iter().rev() {
                items.push(r);
                labels.push(l);
            }

            Ok(State {
                theme: &PALETTES[theme::index(&library::palette())],
                page,
                done: 0,
                tasks_y,
                title: d.title.to_string(),
                heading,
                body,
                labels,
                focus: d.checks.len() + usize::from(d.danger && d.no.is_some()),
                items,
                checks: d.checks.iter().map(|c| c.1).collect(),
                body_y,
                height: y + if tasks.is_empty() { FOOT } else { 0.0 },
                tasks,
                hover: None,
                pressed: None,
                answer: None,
                d2d: D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?,
                target: None,
                icon: None,
            })
        }
    }

    fn close_button() -> D2D_RECT_F {
        rect(WIDTH - BAR, 0.0, BAR, BAR)
    }

    fn activate(&mut self, item: usize) {
        match self.checks.get_mut(item) {
            Some(check) => *check = !*check,
            None => self.answer = Some(item == self.checks.len()),
        }
    }

    unsafe fn create_target(&mut self, hwnd: HWND) -> Result<ID2D1HwndRenderTarget> {
        let mut r = RECT::default();
        GetClientRect(hwnd, &mut r)?;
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
        let target = self.d2d.CreateHwndRenderTarget(&props, &hwnd_props)?;
        // El icono es adorno: si no se puede cargar, el diálogo sale sin él.
        self.icon = (|| -> Result<ID2D1Bitmap> {
            let wic: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
            let source: IWICBitmapSource = wic.CreateBitmapFromHICON(shell::icon())?.cast()?;
            let converter = wic.CreateFormatConverter()?;
            converter.Initialize(&source, &GUID_WICPixelFormat32bppPBGRA, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom)?;
            target.CreateBitmapFromWicBitmap(&converter, None)
        })()
        .ok();
        Ok(target)
    }

    fn paint(&mut self, hwnd: HWND) -> Result<()> {
        unsafe {
            let target = match &self.target {
                Some(t) => t.clone(),
                None => {
                    let t = self.create_target(hwnd)?;
                    self.target = Some(t.clone());
                    t
                }
            };
            let dpi = GetDpiForWindow(hwnd) as f32;
            target.SetDpi(dpi, dpi);
            let brush = |hex| target.CreateSolidColorBrush(&color(hex), None);
            let theme = self.theme;
            let (base, fill, ink, dim, accent) =
                (brush(theme.fondo)?, brush(theme.elevado)?, brush(theme.tinta)?, brush(theme.tenue)?, brush(theme.acento)?);
            let text = |l: &IDWriteTextLayout, x: f32, y: f32, b: &ID2D1SolidColorBrush| {
                target.DrawTextLayout(D2D_POINT_2F { x, y }, l, b, D2D1_DRAW_TEXT_OPTIONS_CLIP)
            };
            let line = |x1, y1, x2, y2, b: &ID2D1SolidColorBrush, w| {
                target.DrawLine(D2D_POINT_2F { x: x1, y: y1 }, D2D_POINT_2F { x: x2, y: y2 }, b, w, None)
            };

            target.BeginDraw();
            target.Clear(Some(&color(theme.fondo)));
            if let Some(icon) = &self.icon {
                target.DrawBitmap(icon, Some(&rect(PAD, 13.0, 18.0, 18.0)), 1.0, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, None);
            }
            let small: IDWriteTextFormat = self.body.cast()?;
            let title: Vec<u16> = self.title.encode_utf16().collect();
            target.DrawText(&title, &small, &rect(PAD + 28.0, 12.0, WIDTH - PAD - BAR - 28.0, 20.0), &dim, D2D1_DRAW_TEXT_OPTIONS_CLIP, DWRITE_MEASURING_MODE_NATURAL);
            let working = !self.tasks.is_empty();
            let close = State::close_button();
            let over_close = self.hover == Some(self.items.len());
            if over_close {
                target.FillRectangle(&close, &fill);
            }
            let (cx, cy) = ((close.left + close.right) / 2.0, (close.top + close.bottom) / 2.0);
            let cross = if over_close { &ink } else { &dim };
            if !working {
                line(cx - 5.0, cy - 5.0, cx + 5.0, cy + 5.0, cross, 1.2);
                line(cx - 5.0, cy + 5.0, cx + 5.0, cy - 5.0, cross, 1.2);
            }

            let mut top = BAR + 8.0;
            if self.page > 0 {
                let w = (WIDTH - 2.0 * PAD - 16.0) / 3.0;
                for (i, name) in STEPS.iter().enumerate() {
                    let x = PAD + i as f32 * (w + 8.0);
                    let reached = i < self.page;
                    target.FillRoundedRectangle(&round(rect(x, top, w, 4.0), 2.0), if reached { &accent } else { &fill });
                    let label: Vec<u16> = format!("{}. {}", i + 1, lang::pick(*name)).encode_utf16().collect();
                    target.DrawText(&label, &small, &rect(x, top + 8.0, w, 20.0), if reached { &ink } else { &dim },
                        D2D1_DRAW_TEXT_OPTIONS_CLIP, DWRITE_MEASURING_MODE_NATURAL);
                }
                top += STEPS_H;
            }
            if let Some(heading) = &self.heading {
                text(heading, PAD, top, &ink);
            }
            text(&self.body, PAD, self.body_y, if self.heading.is_some() { &dim } else { &ink });

            if working {
                for (i, label) in self.tasks.iter().enumerate() {
                    let y = self.tasks_y + i as f32 * TASK_H;
                    let tick = rect(PAD, y + 3.0, 16.0, 16.0);
                    if i < self.done {
                        target.FillRoundedRectangle(&round(tick, 8.0), &accent);
                        line(tick.left + 4.0, tick.top + 8.0, tick.left + 7.0, tick.top + 11.0, &base, 2.0);
                        line(tick.left + 7.0, tick.top + 11.0, tick.left + 12.0, tick.top + 5.0, &base, 2.0);
                    } else {
                        target.DrawRoundedRectangle(&round(tick, 8.0), if i == self.done { &accent } else { &dim }, 1.5, None);
                    }
                    text(label, PAD + 28.0, y + 1.0, if i <= self.done { &ink } else { &dim });
                }
                let y = self.tasks_y + self.tasks.len() as f32 * TASK_H + 10.0;
                target.FillRoundedRectangle(&round(rect(PAD, y, WIDTH - 2.0 * PAD, 6.0), 3.0), &fill);
                let part = (WIDTH - 2.0 * PAD) * self.done as f32 / self.tasks.len() as f32;
                if part > 0.0 {
                    target.FillRoundedRectangle(&round(rect(PAD, y, part, 6.0), 3.0), &accent);
                }
            } else {
                target.FillRectangle(&rect(0.0, self.height - FOOT, WIDTH, FOOT), &fill);
            }
            for (i, (&r, label)) in self.items.iter().zip(&self.labels).enumerate() {
                let hover = self.hover == Some(i);
                let ring = if i < self.checks.len() {
                    if hover {
                        target.FillRoundedRectangle(&round(rect(r.left - 8.0, r.top, r.right - r.left + 16.0, CHECK_H), 6.0), &fill);
                    }
                    let tick = rect(r.left, r.top + 8.0, 18.0, 18.0);
                    if self.checks[i] {
                        target.FillRoundedRectangle(&round(tick, 4.0), &accent);
                        line(tick.left + 4.0, tick.top + 9.0, tick.left + 7.5, tick.top + 12.5, &base, 2.0);
                        line(tick.left + 7.5, tick.top + 12.5, tick.left + 14.0, tick.top + 5.5, &base, 2.0);
                    } else {
                        target.DrawRoundedRectangle(&round(tick, 4.0), &dim, 1.2, None);
                    }
                    text(label, r.left + 28.0, r.top + 7.0, &ink);
                    rect(tick.left - 3.0, tick.top - 3.0, 24.0, 24.0)
                } else {
                    let shape = round(r, 6.0);
                    if i == self.checks.len() {
                        accent.SetOpacity(if hover { 0.85 } else { 1.0 });
                        target.FillRoundedRectangle(&shape, &accent);
                        accent.SetOpacity(1.0);
                        text(label, r.left, r.top, &base);
                    } else {
                        if hover {
                            target.FillRoundedRectangle(&shape, &base);
                        }
                        target.DrawRoundedRectangle(&shape, &dim, 1.0, None);
                        text(label, r.left, r.top, &ink);
                    }
                    rect(r.left - 3.0, r.top - 3.0, r.right - r.left + 6.0, BUTTON_H + 6.0)
                };
                if self.focus == i {
                    target.DrawRoundedRectangle(&round(ring, 8.0), &ink, 1.5, None);
                }
            }
            target.DrawRectangle(&rect(0.5, 0.5, WIDTH - 1.0, self.height - 1.0), &fill, 1.0, None);
            if target.EndDraw(None, None).is_err() {
                self.target = None;
            }
        }
        Ok(())
    }

    fn handle(&mut self, hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> Option<LRESULT> {
        let scale = unsafe { GetDpiForWindow(hwnd) } as f32 / 96.0;
        let point = || ((lparam.0 & 0xFFFF) as i16 as f32 / scale, ((lparam.0 >> 16) & 0xFFFF) as i16 as f32 / scale);
        let under = |items: &[D2D_RECT_F]| {
            let (x, y) = point();
            items.iter().position(|&r| inside(r, x, y)).or(inside(State::close_button(), x, y).then_some(items.len()))
        };
        // Mientras instala no se puede pulsar ni cerrar nada.
        if !self.tasks.is_empty() && matches!(msg, WM_MOUSEMOVE | WM_LBUTTONDOWN | WM_LBUTTONUP | WM_KEYDOWN | WM_CLOSE) {
            return Some(LRESULT(0));
        }
        match msg {
            WM_PAINT => {
                let _ = self.paint(hwnd);
                unsafe { let _ = ValidateRect(hwnd, None); }
                return Some(LRESULT(0));
            }
            // La barra de arriba arrastra la ventana.
            WM_NCHITTEST => {
                let mut at = POINT { x: (lparam.0 & 0xFFFF) as i16 as i32, y: ((lparam.0 >> 16) & 0xFFFF) as i16 as i32 };
                unsafe { let _ = ScreenToClient(hwnd, &mut at); }
                let (x, y) = (at.x as f32 / scale, at.y as f32 / scale);
                let bar = y >= 0.0 && y < BAR && x >= 0.0 && x < WIDTH - BAR;
                return Some(LRESULT(if bar { HTCAPTION } else { HTCLIENT } as isize));
            }
            WM_MOUSEMOVE => {
                let now = under(&self.items);
                if now == self.hover {
                    return Some(LRESULT(0));
                }
                self.hover = now;
            }
            WM_LBUTTONDOWN => self.pressed = under(&self.items),
            WM_LBUTTONUP => {
                let pressed = self.pressed.take();
                match under(&self.items).filter(|&i| Some(i) == pressed) {
                    Some(i) if i == self.items.len() => self.answer = Some(false),
                    Some(i) => {
                        self.focus = i;
                        self.activate(i);
                    }
                    None => {}
                }
            }
            WM_KEYDOWN => {
                // Una tecla mantenida desde la ventana de detrás no debe contestar.
                let repeated = lparam.0 & (1 << 30) != 0;
                let back = unsafe { GetKeyState(VK_SHIFT.0 as i32) } < 0;
                let count = self.items.len();
                match VIRTUAL_KEY(wparam.0 as u16) {
                    VK_ESCAPE => self.answer = Some(false),
                    VK_TAB => self.focus = step(self.focus, count, back),
                    VK_LEFT | VK_UP => self.focus = step(self.focus, count, true),
                    VK_RIGHT | VK_DOWN => self.focus = step(self.focus, count, false),
                    VK_SPACE if !repeated => self.activate(self.focus),
                    // Intro sobre una casilla acepta, como en cualquier instalador.
                    VK_RETURN if !repeated => self.activate(self.focus.max(self.checks.len())),
                    _ => return None,
                }
            }
            WM_CLOSE => {
                self.answer = Some(false);
                return Some(LRESULT(0));
            }
            WM_DPICHANGED => {
                let r = unsafe { *(lparam.0 as *const RECT) };
                self.target = None;
                unsafe { let _ = SetWindowPos(hwnd, None, r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOZORDER | SWP_NOACTIVATE); }
            }
            _ => return None,
        }
        unsafe { let _ = InvalidateRect(hwnd, None, false); }
        Some(LRESULT(0))
    }
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    let state = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const RefCell<State>;
    // El puntero vale mientras `open` no haya destruido la ventana.
    let handled = state.as_ref().and_then(|s| s.try_borrow_mut().ok()?.handle(hwnd, msg, wparam, lparam));
    handled.unwrap_or_else(|| DefWindowProcW(hwnd, msg, wparam, lparam))
}

/// Muestra el diálogo y espera la respuesta. `Some` con las casillas si se acepta.
/// Si no se puede crear cuenta como cancelado: nunca se borra nada sin preguntar.
pub fn open(owner: HWND, dialog: &Dialog) -> Option<Vec<bool>> {
    unsafe { run(owner, dialog, 0) }.ok().flatten()
}

unsafe fn create(owner: HWND, dialog: &Dialog, state: &RefCell<State>) -> Result<HWND> {
    let instance = GetModuleHandleW(None)?;
    let class = WNDCLASSW {
        style: CS_DROPSHADOW,
        lpfnWndProc: Some(wndproc),
        hInstance: instance.into(),
        lpszClassName: w!("FreeblockDialog"),
        hIcon: shell::icon(),
        hCursor: LoadCursorW(None, IDC_ARROW)?,
        ..Default::default()
    };
    RegisterClassW(&class); // la segunda vez falla porque ya existe

    let owned = !owner.is_invalid() && IsWindowVisible(owner).as_bool() && !IsIconic(owner).as_bool();
    let mut around = RECT::default();
    if owned {
        GetWindowRect(owner, &mut around)?;
    } else {
        SystemParametersInfoW(SPI_GETWORKAREA, 0, Some(&mut around as *mut _ as *mut _), Default::default())?;
    }
    // El nombre de la ventana es lo que anuncian la barra de tareas y los lectores de pantalla.
    let name = HSTRING::from(format!("{}: {}", dialog.title, dialog.message.replace("\n\n", " ")));
    let hwnd = CreateWindowExW(Default::default(), class.lpszClassName, PCWSTR(name.as_ptr()), WS_POPUP,
        around.left, around.top, 0, 0, owner, None, instance, None)?;
    let scale = GetDpiForWindow(hwnd) as f32 / 96.0;
    let (width, height) = ((WIDTH * scale) as i32, (state.borrow().height * scale) as i32);
    let corners = DWMWCP_ROUND;
    let _ = DwmSetWindowAttribute(hwnd, DWMWA_WINDOW_CORNER_PREFERENCE, &corners as *const _ as *const _, std::mem::size_of_val(&corners) as u32);
    SetWindowLongPtrW(hwnd, GWLP_USERDATA, state as *const _ as isize);
    SetWindowPos(hwnd, None, (around.left + around.right - width) / 2, (around.top + around.bottom - height) / 2,
        width, height, SWP_NOZORDER)?;
    Ok(hwnd)
}

unsafe fn destroy(hwnd: HWND) {
    if IsWindow(hwnd).as_bool() {
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
        let _ = DestroyWindow(hwnd);
    }
}

/// Atiende la ventana durante `time`, para que se vea cada avance.
unsafe fn pump(time: Duration) {
    let until = Instant::now() + time;
    let mut msg = MSG::default();
    while Instant::now() < until {
        while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
            DispatchMessageW(&msg);
        }
        thread::sleep(Duration::from_millis(15));
    }
}

/// Una pantalla del instalador, con su indicador de paso.
pub fn wizard(dialog: &Dialog, page: usize) -> Option<Vec<bool>> {
    unsafe { run(HWND::default(), dialog, page) }.ok().flatten()
}

/// Hace las tareas una a una enseñando el avance. Si la ventana no se puede crear, las hace igual.
pub fn progress(dialog: &Dialog, tasks: &[&str], work: &mut dyn FnMut(usize) -> std::result::Result<(), String>) -> std::result::Result<(), String> {
    unsafe {
        let state = State::new(dialog, 2, tasks).ok().map(RefCell::new);
        let hwnd = state.as_ref().and_then(|s| create(HWND::default(), dialog, s).ok());
        if let Some(hwnd) = hwnd {
            let _ = ShowWindow(hwnd, SW_SHOW);
            let _ = SetForegroundWindow(hwnd);
        }
        let mut result = Ok(());
        for i in 0..tasks.len() {
            // Copiar tarda milisegundos: sin esta pausa la pantalla solo parpadearía.
            if hwnd.is_some() {
                pump(Duration::from_millis(500));
            }
            result = work(i);
            if result.is_err() {
                break;
            }
            if let (Some(state), Some(hwnd)) = (&state, hwnd) {
                state.borrow_mut().done = i + 1;
                let _ = InvalidateRect(hwnd, None, false);
            }
        }
        if let Some(hwnd) = hwnd {
            if result.is_ok() {
                pump(Duration::from_millis(600));
            }
            destroy(hwnd);
        }
        result
    }
}

unsafe fn run(owner: HWND, dialog: &Dialog, page: usize) -> Result<Option<Vec<bool>>> {
    let state = RefCell::new(State::new(dialog, page, &[])?);
    let hwnd = create(owner, dialog, &state)?;

    let disabled = !owner.is_invalid() && !EnableWindow(owner, false).as_bool();
    let _ = ShowWindow(hwnd, SW_SHOW);
    let _ = SetForegroundWindow(hwnd);
    let _ = SetFocus(hwnd);

    let mut msg = MSG::default();
    while state.borrow().answer.is_none() && IsWindow(hwnd).as_bool() {
        if GetMessageW(&mut msg, None, 0, 0).0 <= 0 {
            PostQuitMessage(msg.wParam.0 as i32); // que lo vea también el bucle principal
            break;
        }
        let _ = TranslateMessage(&msg);
        DispatchMessageW(&msg);
    }

    // Antes de destruir el diálogo, para que el foco vuelva a la ventana y no a otro programa.
    if disabled {
        let _ = EnableWindow(owner, true);
    }
    destroy(hwnd);
    let state = state.into_inner();
    Ok((state.answer == Some(true)).then_some(state.checks))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn partes_y_foco() {
        assert_eq!(parts("¿Seguro?\n\nSe borra."), ("¿Seguro?", "Se borra."));
        assert_eq!(parts("Solo un aviso."), ("", "Solo un aviso."));
        assert_eq!((step(0, 3, true), step(2, 3, false)), (2, 0));
    }

    #[test]
    fn lo_que_borra_empieza_en_cancelar() {
        let mut d = Dialog { title: "t", message: "m", yes: "Borrar", no: Some("Cancelar"), checks: &[], danger: true };
        let mut state = State::new(&d, 0, &[]).unwrap();
        assert_eq!(state.focus, 1);
        state.activate(state.focus);
        assert_eq!(state.answer, Some(false));
        d.checks = &[("c", false)];
        d.danger = false;
        let mut state = State::new(&d, 0, &[]).unwrap();
        assert_eq!(state.focus, 1);
        state.activate(0);
        state.activate(state.focus);
        assert_eq!((state.checks, state.answer), (vec![true], Some(true)));
    }

    /// Enseña las pantallas de progreso y final sin instalar nada: `cargo test vista_previa -- --ignored`.
    #[test]
    #[ignore]
    fn vista_previa() {
        let d = Dialog { title: "Instalar Freeblock", message: "Instalando Freeblock…", yes: "", no: None, checks: &[], danger: false };
        progress(&d, &["Uno", "Dos", "Tres"], &mut |_| {
            thread::sleep(Duration::from_millis(1200));
            Ok(())
        })
        .unwrap();
        wizard(&Dialog { message: "Freeblock está instalado\n\nYa puedes usarlo.", yes: "Finalizar", checks: &[("Abrir Freeblock ahora", true)], ..d }, 3);
    }
}
