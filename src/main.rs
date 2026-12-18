#![windows_subsystem = "windows"]
mod clock;
mod island;
mod lyrics;
mod media;
mod placement;
mod surface;
mod theme;
mod tooltip;
const MEDIA_READY: u32 = WM_APP + 71;
mod pages;
mod panel;
mod settings;
mod storage;
mod update;
use std::{
    cell::Cell,
    ffi::OsString,
    mem::zeroed,
    os::windows::ffi::{OsStrExt, OsStringExt},
    path::PathBuf,
    ptr::{null, null_mut},
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::*,
    Graphics::Gdi::*,
    System::{
        LibraryLoader::GetModuleHandleW, Registry::*, SystemInformation::GetLocalTime,
        Threading::CreateMutexW,
    },
    UI::{HiDpi::*, Shell::*, WindowsAndMessaging::*},
};
const VERSION: &str = env!("CARGO_PKG_VERSION");
const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const NAME: &str = "GlowDesk";
mod focus;
unsafe fn logo(px: i32) -> HICON {
    LoadImageW(
        GetModuleHandleW(null()),
        101usize as *const u16,
        IMAGE_ICON,
        px,
        px,
        LR_SHARED,
    )
}
fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}
fn path16(p: &std::path::Path) -> Vec<u16> {
    p.as_os_str().encode_wide().chain([0]).collect()
}
unsafe fn notice(h: HWND, msg: &str) {
    MessageBoxW(
        h,
        wide(msg).as_ptr(),
        wide(NAME).as_ptr(),
        MB_OK | MB_ICONINFORMATION,
    );
}
unsafe fn enabled() -> bool {
    RegGetValueW(
        HKEY_CURRENT_USER,
        wide(RUN).as_ptr(),
        wide(NAME).as_ptr(),
        RRF_RT_REG_SZ,
        null_mut(),
        null_mut(),
        null_mut(),
    ) == 0
}
unsafe fn startup(enable: bool) -> bool {
    let mut k = 0;
    if RegOpenKeyExW(
        HKEY_CURRENT_USER,
        wide(RUN).as_ptr(),
        0,
        KEY_SET_VALUE,
        &mut k,
    ) != 0
    {
        return false;
    }
    let status = if enable {
        let Ok(exe) = std::env::current_exe() else {
            RegCloseKey(k);
            return false;
        };
        let mut value = vec![34u16];
        value.extend(exe.as_os_str().encode_wide());
        value.extend([34, 0]);
        if value.len() > 260 {
            RegCloseKey(k);
            return false;
        }
        RegSetValueExW(
            k,
            wide(NAME).as_ptr(),
            0,
            REG_SZ,
            value.as_ptr().cast(),
            (value.len() * 2) as u32,
        )
    } else {
        RegDeleteValueW(k, wide(NAME).as_ptr())
    };
    RegCloseKey(k);
    status == 0
}
unsafe fn item(m: HMENU, id: usize, s: &str, flags: u32) {
    AppendMenuW(m, flags, id, wide(&s.replace('&', "&&")).as_ptr());
}
unsafe fn place(h: HWND) {
    island::place(h)
}
unsafe extern "system" fn procedure(h: HWND, msg: u32, w: usize, l: isize) -> isize {
    if settings::handle(h, msg, w, l) {
        return 0;
    }
    match msg {
        WM_PAINT => island::paint(h),
        WM_MOUSEMOVE => island::pointer(h),
        WM_LBUTTONDOWN => island::press(h, l),
        WM_CAPTURECHANGED | WM_CANCELMODE => island::cancel(h),
        WM_KEYDOWN if w == 27 => island::cancel(h),
        WM_TIMER if w == 12 => island::animate_music(h),
        WM_TIMER if w == 11 => island::animate_skin(h),
        WM_TIMER if w == 10 => island::animate_motion(h),
        WM_TIMER if w == 7 => island::poll(h),
        WM_TIMER if w == 8 => island::animate_eyes(h),
        WM_LBUTTONUP => island::click(h, l),
        WM_MOUSEWHEEL | WM_MOUSEHWHEEL => island::wheel(h, (w >> 16) as i16, msg == WM_MOUSEHWHEEL),
        WM_RBUTTONUP | WM_NCRBUTTONUP => panel::open(),
        WM_TIMER if w == 9 => lyrics::tick(h),
        MEDIA_READY => {
            lyrics::sync(h);
            InvalidateRect(h, null(), 0);
        }
        WM_TIMER if w == 2 => {
            DestroyWindow(h);
        }
        WM_TIMER => {
            focus::tick(h);
            panel::refresh_pages();
            island::tick(h);
        }
        WM_DISPLAYCHANGE | WM_DPICHANGED => place(h),
        WM_SETTINGCHANGE if w == SPI_SETWORKAREA as usize => place(h),

        WM_DESTROY => PostQuitMessage(0),
        _ => return DefWindowProcW(h, msg, w, l),
    }
    0
}
fn main() {
    if settings::smoke() {
        std::panic::set_hook(Box::new(|info| {
            let _ = std::fs::write("smoke-error.log", info.to_string());
        }));
    }

    unsafe {
        let action = board::desktop_menu::argument();
        let lock = CreateMutexW(
            null(),
            0,
            wide(if settings::smoke() {
                r"Local\GlowDesk.Smoke"
            } else {
                r"Local\GlowDesk.Single"
            })
            .as_ptr(),
        );
        if lock != 0 && GetLastError() == ERROR_ALREADY_EXISTS {
            if settings::smoke() {
                std::process::exit(2)
            }
            if let Some(id) = action {
                let owner = FindWindowW(wide(NAME).as_ptr(), wide(NAME).as_ptr());
                if owner == 0 || PostMessageW(owner, board::desktop_menu::MESSAGE, id, 0) == 0 {
                    notice(0, "无法连接正在运行的 GlowDesk，请重新启动后再试。");
                }
            }
            return;
        }
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_SYSTEM_AWARE);
        let class = wide(NAME);
        let mut wc: WNDCLASSW = zeroed();
        wc.lpfnWndProc = Some(procedure);
        wc.hInstance = GetModuleHandleW(null());
        wc.lpszClassName = class.as_ptr();
        wc.hIcon = logo(GetSystemMetrics(SM_CXICON));
        wc.hCursor = LoadCursorW(0, IDC_ARROW);
        RegisterClassW(&wc);
        let h = CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_LAYERED,
            class.as_ptr(),
            class.as_ptr(),
            WS_POPUP,
            0,
            0,
            228,
            40,
            0,
            0,
            wc.hInstance,
            null(),
        );
        if h == 0 {
            notice(0, "无法创建 GlowDesk 窗口");
            return;
        }
        theme::init(h);
        SetTimer(h, 1, 1000, None);
        settings::init(h);
        if let Some(id) = action {
            PostMessageW(h, board::desktop_menu::MESSAGE, id, 0);
        }
        if settings::smoke() {
            SetTimer(h, 2, 3000, None);
        }
        let mut msg = zeroed();
        while GetMessageW(&mut msg, 0, 0, 0) > 0 {
            if panel::key(&msg) {
                continue;
            }
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}
mod board;
