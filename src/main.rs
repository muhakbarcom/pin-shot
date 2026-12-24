//! Pin Shot: lightweight, native Windows screenshot, annotate and pin-to-screen tool in Rust.
#![windows_subsystem = "windows"]

mod annotate;
mod beautify;
mod canvas;
mod capture;
mod editor;
mod geometry;
mod image;
mod output;
mod pin;
mod startup;
mod toolbar;

use editor::Start;
use std::{
    cell::{Cell, RefCell},
    path::PathBuf,
};
use windows::{
    core::*,
    Win32::{
        Foundation::*,
        Graphics::Gdi::*,
        System::{Com::*, LibraryLoader::GetModuleHandleW, Threading::CreateMutexW},
        UI::{HiDpi::*, Input::KeyboardAndMouse::*, Shell::*, WindowsAndMessaging::*},
    },
};

const WM_TRAY: u32 = WM_APP + 1;

const AREA: usize = 1;
const WINDOW: usize = 2;
const SCREEN: usize = 3;
const MENU_CLOSE_PINS: usize = 10;
const MENU_OPEN_DIR: usize = 11;
const MENU_PICK_DIR: usize = 12;
const MENU_STARTUP: usize = 13;
const MENU_EXIT: usize = 14;

/// Hotkey id, key, main modifiers, and the shown name. Each falls back to Ctrl+Alt+key.
const HOTKEYS: [(usize, VIRTUAL_KEY, HOT_KEY_MODIFIERS, &str, &str); 3] = [
    (AREA, VK_S, MOD_ALT, "Alt+S", "Ctrl+Alt+S"),
    (WINDOW, VK_W, HOT_KEY_MODIFIERS(MOD_ALT.0 | MOD_SHIFT.0), "Alt+Shift+W", "Ctrl+Alt+W"),
    (SCREEN, VK_F, HOT_KEY_MODIFIERS(MOD_ALT.0 | MOD_SHIFT.0), "Alt+Shift+F", "Ctrl+Alt+F"),
];

thread_local! {
    static MAIN: Cell<isize> = const { Cell::new(0) };
    static ICON: Cell<isize> = const { Cell::new(0) };
    static TASKBAR_CREATED: Cell<u32> = const { Cell::new(0) };
    /// Working shortcut names, in `HOTKEYS` order. Empty when both choices are taken.
    static KEYS: RefCell<[&'static str; 3]> = const { RefCell::new([""; 3]) };
    static LAST_SAVED: RefCell<Option<PathBuf>> = const { RefCell::new(None) };
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}

fn fill(dst: &mut [u16], s: &str) {
    for (d, u) in dst.iter_mut().zip(s.encode_utf16().take(127)) {
        *d = u;
    }
}

fn tray_data(flags: NOTIFY_ICON_DATA_FLAGS) -> NOTIFYICONDATAW {
    NOTIFYICONDATAW {
        cbSize: size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: HWND(MAIN.get() as *mut _),
        uID: 1,
        uFlags: flags,
        uCallbackMessage: WM_TRAY,
        hIcon: HICON(ICON.get() as *mut _),
        ..Default::default()
    }
}

fn add_tray_icon() {
    let mut nid = tray_data(NIF_ICON | NIF_MESSAGE | NIF_TIP);
    let key = KEYS.with_borrow(|k| k[0]);
    fill(&mut nid.szTip, &if key.is_empty() { "Pin Shot".into() } else { format!("Pin Shot ({key})") });
    unsafe {
        let _ = Shell_NotifyIconW(NIM_ADD, &nid);
    }
}

/// Shows a tray notification.
pub fn notify(title: &str, text: &str) {
    LAST_SAVED.set(None);
    balloon(title, text);
}

/// Tells the user where the picture went. Clicking the notification shows the file.
pub fn notify_saved(path: PathBuf) {
    balloon("Screenshot saved", &path.display().to_string());
    LAST_SAVED.set(Some(path));
}

fn balloon(title: &str, text: &str) {
    let mut nid = tray_data(NIF_INFO);
    let last = nid.szInfoTitle.len() - 1;
    fill(&mut nid.szInfoTitle[..last], title);
    fill(&mut nid.szInfo, text);
    nid.dwInfoFlags = NIIF_NONE;
    unsafe {
        let _ = Shell_NotifyIconW(NIM_MODIFY, &nid);
    }
}

fn shell_open(file: &str, args: Option<&str>) {
    let (file, args) = (wide(file), args.map(wide));
    let args = args.as_ref().map_or(PCWSTR::null(), |a| PCWSTR(a.as_ptr()));
    unsafe {
        ShellExecuteW(None, w!("open"), PCWSTR(file.as_ptr()), args, None, SW_SHOWNORMAL);
    }
}

fn start_capture(id: usize) {
    let start = match id {
        AREA => Start::Pick,
        WINDOW => Start::ActiveWindow,
        SCREEN => Start::Monitor,
        _ => return,
    };
    if let Err(e) = editor::open(start) {
        notify("Could not capture the screen", &e.message());
    }
}

fn tray_menu(hwnd: HWND) {
    let cmd = unsafe {
        let Ok(menu) = CreatePopupMenu() else { return };
        let add = |flags: MENU_ITEM_FLAGS, id: usize, text: &str| {
            let text = wide(text);
            let _ = AppendMenuW(menu, flags, id, PCWSTR(text.as_ptr()));
        };
        let keys = KEYS.with_borrow(|k| *k);
        add(MF_STRING, AREA, &format!("Capture Area or Window\t{}", keys[0]));
        add(MF_STRING, SCREEN, &format!("Capture Full Screen\t{}", keys[2]));
        add(MF_SEPARATOR, 0, "");
        let pins = if pin::count() > 0 { MF_STRING } else { MF_STRING | MF_GRAYED };
        add(pins, MENU_CLOSE_PINS, "Close All Pins");
        add(MF_STRING, MENU_OPEN_DIR, "Open Save Folder");
        add(MF_STRING, MENU_PICK_DIR, "Choose Save Folder...");
        let startup = if startup::is_enabled() { MF_STRING | MF_CHECKED } else { MF_STRING };
        add(startup, MENU_STARTUP, "Start with Windows");
        add(MF_SEPARATOR, 0, "");
        add(MF_STRING, MENU_EXIT, "Exit");

        let mut p = POINT::default();
        let _ = GetCursorPos(&mut p);
        let _ = SetForegroundWindow(hwnd);
        let cmd = TrackPopupMenu(menu, TPM_RETURNCMD | TPM_NONOTIFY, p.x, p.y, Some(0), hwnd, None);
        let _ = DestroyMenu(menu);
        cmd.0 as usize
    };
    match cmd {
        // Give the menu time to fade out so it is not in the picture.
        AREA | SCREEN => unsafe {
            SetTimer(Some(hwnd), cmd, 250, None);
        },
        MENU_CLOSE_PINS => pin::close_all(),
        MENU_OPEN_DIR => {
            let dir = output::save_dir();
            match std::fs::create_dir_all(&dir) {
                Ok(()) => shell_open(&dir.to_string_lossy(), None),
                Err(e) => notify("Could not open the save folder", &e.to_string()),
            }
        }
        MENU_PICK_DIR => {
            if let Some(dir) = output::pick_folder(hwnd) {
                match output::set_save_dir(&dir) {
                    Ok(()) => notify("Save folder changed", &dir.display().to_string()),
                    Err(e) => notify("Could not change the save folder", &e.to_string()),
                }
            }
        }
        MENU_STARTUP => startup::set_enabled(!startup::is_enabled()),
        MENU_EXIT => unsafe { PostQuitMessage(0) },
        _ => {}
    }
}

unsafe extern "system" fn wnd_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_HOTKEY => start_capture(wparam.0),
        WM_TIMER => {
            let _ = KillTimer(Some(hwnd), wparam.0);
            start_capture(wparam.0);
        }
        WM_TRAY => match lparam.0 as u32 & 0xFFFF {
            WM_LBUTTONUP => start_capture(AREA),
            WM_RBUTTONUP => tray_menu(hwnd),
            NIN_BALLOONUSERCLICK => {
                if let Some(path) = LAST_SAVED.with_borrow(|p| p.clone()) {
                    shell_open("explorer.exe", Some(&format!("/select,\"{}\"", path.display())));
                }
            }
            _ => {}
        },
        WM_DESTROY => PostQuitMessage(0),
        m if m != 0 && m == TASKBAR_CREATED.get() => add_tray_icon(),
        _ => return DefWindowProcW(hwnd, msg, wparam, lparam),
    }
    LRESULT(0)
}

/// Draws the 32x32 tray icon in memory: a picture frame with a red pin.
fn create_tray_icon() -> Result<HICON> {
    const N: i32 = 32;
    unsafe {
        let (color, bits) = canvas::create_dib(N, N)?;
        let pixels = std::slice::from_raw_parts_mut(bits, (N * N * 4) as usize);
        for (i, px) in pixels.chunks_exact_mut(4).enumerate() {
            let (x, y) = (i as i32 % N, i as i32 / N);
            let from_pin = (x - 22) * (x - 22) + (y - 9) * (y - 9);
            let in_frame = (3..=26).contains(&x) && (8..=28).contains(&y);
            let on_edge = in_frame && !((6..=23).contains(&x) && (11..=25).contains(&y));
            let bgra: [u8; 4] = if from_pin <= 36 {
                [68, 68, 239, 255]
            } else if from_pin <= 64 {
                [0, 0, 0, 0]
            } else if on_edge {
                [250, 165, 96, 255]
            } else if in_frame {
                [235, 99, 37, 255]
            } else {
                [0, 0, 0, 0]
            };
            px.copy_from_slice(&bgra);
        }
        let mask = CreateBitmap(N, N, 1, 1, None);
        let icon = CreateIconIndirect(&ICONINFO { fIcon: TRUE, hbmMask: mask, hbmColor: color, ..Default::default() });
        let _ = DeleteObject(color.into());
        let _ = DeleteObject(mask.into());
        icon
    }
}

fn register_hotkeys(hwnd: HWND) {
    let mut names = [""; 3];
    for (name, (id, key, mods, main, fallback)) in names.iter_mut().zip(HOTKEYS) {
        let take = |mods| unsafe { RegisterHotKey(Some(hwnd), id as i32, mods | MOD_NOREPEAT, key.0 as u32).is_ok() };
        if take(mods) {
            *name = main;
        } else if take(MOD_CONTROL | MOD_ALT) {
            *name = fallback;
        }
    }
    KEYS.set(names);
}

fn main() -> Result<()> {
    unsafe {
        let _mutex = CreateMutexW(None, false, w!("Local\\PinShotSingleInstance"))?;
        if GetLastError() == ERROR_ALREADY_EXISTS {
            return Ok(());
        }
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()?;

        let instance: HINSTANCE = GetModuleHandleW(None)?.into();
        editor::register(instance)?;
        pin::register(instance)?;
        let class = w!("PinShotMain");
        RegisterClassExW(&WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(wnd_proc),
            hInstance: instance,
            lpszClassName: class,
            ..Default::default()
        });
        // Never shown: owns the hotkeys, the tray icon and its menu.
        let hwnd = CreateWindowExW(
            WS_EX_TOOLWINDOW,
            class,
            w!("Pin Shot"),
            WS_POPUP,
            0,
            0,
            0,
            0,
            None,
            None,
            Some(instance),
            None,
        )?;
        MAIN.set(hwnd.0 as isize);
        let icon = create_tray_icon()?;
        ICON.set(icon.0 as isize);
        TASKBAR_CREATED.set(RegisterWindowMessageW(w!("TaskbarCreated")));
        register_hotkeys(hwnd);
        add_tray_icon();
        match KEYS.with_borrow(|k| k[0]) {
            "" => notify("Pin Shot is running", "Its shortcuts are taken by other apps. Click the tray icon to capture."),
            key => notify("Pin Shot is running", &format!("Press {key} to capture.")),
        }

        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }

        let _ = Shell_NotifyIconW(NIM_DELETE, &tray_data(NIF_ICON));
        let _ = DestroyIcon(icon);
    }
    Ok(())
}
