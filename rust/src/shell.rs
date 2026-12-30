//! Icono de la bandeja, atajo global y una sola ventana abierta.
use crate::lang;
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

pub const CLASS: PCWSTR = w!("FreeblockRs");
pub const WM_SHOW: u32 = WM_APP + 2;
pub const WM_EXIT: u32 = WM_APP + 3;
pub const WM_TRAY: u32 = WM_APP + 4;

pub fn icon() -> HICON {
    // El recurso 1 lo pone build.rs.
    unsafe { GetModuleHandleW(None).and_then(|m| LoadIconW(m, PCWSTR(1 as *const u16))).unwrap_or_default() }
}

/// La ventana de otra copia en marcha, si la hay.
pub fn running() -> Option<HWND> {
    unsafe { FindWindowW(CLASS, None).ok() }
}

/// Pide a la otra copia que aparezca.
pub fn show_other(other: HWND) {
    let mut process = 0;
    unsafe {
        GetWindowThreadProcessId(other, Some(&mut process));
        let _ = AllowSetForegroundWindow(process);
        let _ = PostMessageW(other, WM_SHOW, WPARAM(0), LPARAM(0));
    }
}

fn data(hwnd: HWND) -> NOTIFYICONDATAW {
    let mut data = NOTIFYICONDATAW {
        cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd,
        uID: 1,
        uFlags: NIF_MESSAGE | NIF_ICON | NIF_TIP,
        uCallbackMessage: WM_TRAY,
        hIcon: icon(),
        ..Default::default()
    };
    for (to, from) in data.szTip.iter_mut().zip("Freeblock".encode_utf16()) {
        *to = from;
    }
    data
}

pub fn add_tray(hwnd: HWND) {
    unsafe { let _ = Shell_NotifyIconW(NIM_ADD, &data(hwnd)); }
}

pub fn remove_tray(hwnd: HWND) {
    unsafe { let _ = Shell_NotifyIconW(NIM_DELETE, &data(hwnd)); }
}

/// Ctrl+Alt+J. Falso si otro programa ya lo usa.
pub fn hotkey(hwnd: HWND) -> bool {
    unsafe { RegisterHotKey(hwnd, 1, MOD_CONTROL | MOD_ALT | MOD_NOREPEAT, u32::from(b'J')).is_ok() }
}

pub fn reveal(hwnd: HWND) {
    unsafe {
        let _ = ShowWindow(hwnd, SW_SHOW);
        if IsIconic(hwnd).as_bool() {
            let _ = ShowWindow(hwnd, SW_RESTORE);
        }
        let _ = SetForegroundWindow(hwnd);
    }
}

/// El atajo minimiza si la ventana está delante y, si no, la trae.
pub fn toggle(hwnd: HWND) {
    unsafe {
        if IsWindowVisible(hwnd).as_bool() && !IsIconic(hwnd).as_bool() && GetForegroundWindow() == hwnd {
            let _ = ShowWindow(hwnd, SW_MINIMIZE);
        } else {
            reveal(hwnd);
        }
    }
}

pub enum Choice {
    Game(usize),
    Open,
    Exit,
}

/// Menú del icono: juegos recientes, abrir y salir. Bloquea hasta que se cierra.
pub fn menu(hwnd: HWND, games: &[String]) -> Option<Choice> {
    const OPEN: usize = 100;
    const EXIT: usize = 101;
    unsafe {
        let menu = CreatePopupMenu().ok()?;
        for (i, name) in games.iter().enumerate() {
            let wide: Vec<u16> = name.replace('&', "&&").encode_utf16().chain([0]).collect();
            let _ = AppendMenuW(menu, MF_STRING, i + 1, PCWSTR(wide.as_ptr()));
        }
        if !games.is_empty() {
            let _ = AppendMenuW(menu, MF_SEPARATOR, 0, None);
        }
        let _ = AppendMenuW(menu, MF_STRING, OPEN, if lang::english() { w!("Open Freeblock") } else { w!("Abrir Freeblock") });
        let _ = AppendMenuW(menu, MF_STRING, EXIT, if lang::english() { w!("Exit") } else { w!("Salir") });
        let mut at = POINT::default();
        let _ = GetCursorPos(&mut at);
        // Sin esto el menú no se cierra al pulsar fuera.
        let _ = SetForegroundWindow(hwnd);
        let picked = TrackPopupMenu(menu, TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON, at.x, at.y, 0, hwnd, None).0 as usize;
        let _ = DestroyMenu(menu);
        match picked {
            0 => None,
            OPEN => Some(Choice::Open),
            EXIT => Some(Choice::Exit),
            n => Some(Choice::Game(n - 1)),
        }
    }
}
