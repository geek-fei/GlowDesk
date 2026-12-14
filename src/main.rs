#![windows_subsystem = "windows"]
mod catalog;
mod settings;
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
thread_local! {static END:Cell<Option<Instant>>=const{Cell::new(None)};}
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
unsafe fn folder(id: u32) -> Option<PathBuf> {
    let mut buf = [0u16; 260];
    if SHGetFolderPathW(0, id as i32, 0, 0, buf.as_mut_ptr()) != 0 {
        return None;
    }
    Some(OsString::from_wide(&buf[..buf.iter().position(|&v| v == 0)?]).into())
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
unsafe fn popup(h: HWND) {
    let menu = CreatePopupMenu();
    if menu == 0 {
        return;
    }
    let roots: Vec<_> = [CSIDL_DESKTOPDIRECTORY, CSIDL_COMMON_DESKTOPDIRECTORY]
        .into_iter()
        .filter_map(|id| folder(id))
        .collect();
    let groups = catalog::scan(&roots);
    let mut paths = Vec::new();
    item(menu, 0, &format!("浮光桌面    v{VERSION}"), MF_GRAYED);
    item(menu, 5, "显示桌面格子", 0);
    item(menu, 6, "设置灵动岛与启动项", 0);
    if groups.is_empty() {
        item(menu, 0, "暂无可显示的桌面文件", MF_GRAYED);
    }
    for (name, list) in groups {
        let sub = CreatePopupMenu();
        if sub == 0 {
            continue;
        }
        item(
            menu,
            sub as usize,
            &format!("{name}    {}", list.len()),
            MF_POPUP,
        );
        for p in list {
            let label = p.file_name().unwrap_or_default().to_string_lossy();
            let public = if roots.get(1).is_some_and(|r| p.starts_with(r)) {
                "  · 公共"
            } else {
                ""
            };
            item(sub, 100 + paths.len(), &format!("{label}{public}"), 0);
            paths.push(p);
        }
    }
    item(menu, 0, "", MF_SEPARATOR);
    let running = END.get().is_some();
    item(
        menu,
        1,
        if running {
            "结束专注"
        } else {
            "开始专注    25 分钟"
        },
        0,
    );
    let auto = enabled();
    item(menu, 2, "登录时自动启动", if auto { MF_CHECKED } else { 0 });
    item(menu, 3, "恢复顶部居中", 0);
    item(menu, 4, "退出浮光桌面", 0);
    let mut r = zeroed();
    GetWindowRect(h, &mut r);
    SetForegroundWindow(h);
    let choice = TrackPopupMenu(
        menu,
        TPM_RETURNCMD | TPM_CENTERALIGN | TPM_RIGHTBUTTON,
        (r.left + r.right) / 2,
        r.bottom + 4,
        0,
        h,
        null(),
    );
    DestroyMenu(menu);
    match choice {
        1 => {
            END.set(if running {
                None
            } else {
                Some(Instant::now() + Duration::from_secs(1500))
            });
            InvalidateRect(h, null(), 0);
        }
        2 => {
            if !startup(!auto) {
                notice(h, "无法更新登录启动项，请检查路径长度和当前用户权限。")
            }
        }
        3 => place(h),
        5 => board::open(),
        6 => settings::settings(h),
        4 => {
            DestroyWindow(h);
        }
        n if n >= 100 => {
            if let Some(p) = paths.get(n as usize - 100) {
                if ShellExecuteW(h, null(), path16(p).as_ptr(), null(), null(), SW_SHOWNORMAL) <= 32
                {
                    notice(h, "无法打开该项目，请检查文件是否仍存在。")
                }
            }
        }
        _ => {}
    }
}
unsafe fn place(h: HWND) {
    let mut area: RECT = zeroed();
    SystemParametersInfoW(SPI_GETWORKAREA, 0, (&mut area as *mut RECT).cast(), 0);
    let scale = |n: i32| n * GetDpiForWindow(h) as i32 / 96;
    let (w, b) = (scale(228), scale(40));
    SetWindowPos(
        h,
        HWND_TOPMOST,
        (area.left + area.right - w) / 2,
        if settings::bottom() {
            area.bottom - scale(8) - b
        } else {
            area.top + scale(8)
        },
        w,
        b,
        SWP_NOACTIVATE,
    );
    SetWindowRgn(h, CreateRoundRectRgn(0, 0, w + 1, b + 1, b, b), 1);
}
unsafe fn paint(h: HWND) {
    let mut ps = zeroed();
    let dc = BeginPaint(h, &mut ps);
    let mut r: RECT = zeroed();
    GetClientRect(h, &mut r);
    let s = |n: i32| n * r.bottom / 40;
    let brush = CreateSolidBrush(0x251a16);
    FillRect(dc, &r, brush);
    DeleteObject(brush);
    SetBkMode(dc, TRANSPARENT as i32);
    let f = CreateFontW(
        -s(16),
        0,
        0,
        0,
        600,
        0,
        0,
        0,
        1,
        0,
        0,
        5,
        0,
        wide("Segoe UI").as_ptr(),
    );
    let prev = SelectObject(dc, f);
    let draw = |x, y, c, label: &str| {
        SetTextColor(dc, c);
        let mut a = RECT {
            left: s(x),
            right: s(y),
            ..r
        };
        DrawTextW(
            dc,
            wide(label).as_ptr(),
            -1,
            &mut a,
            DT_SINGLELINE | DT_CENTER | DT_VCENTER,
        );
    };
    DrawIconEx(dc, s(10), s(9), logo(s(22)), s(22), s(22), 0, 0, DI_NORMAL);
    if settings::stats() {
        draw(33, 114, 0xfff7ee, &settings::memory());
    } else {
        draw(33, 114, 0xfff7ee, "GlowDesk");
    }
    let mut t = zeroed();
    GetLocalTime(&mut t);
    let clock = match END.get() {
        Some(end) => {
            let left = end.saturating_duration_since(Instant::now()).as_secs();
            format!("{:02}:{:02}", left / 60, left % 60)
        }
        None => format!("{:02}:{:02}", t.wHour, t.wMinute),
    };
    draw(117, 184, 0xc0f56d, &clock);
    draw(183, 219, 0xfff7ee, "≡");
    SelectObject(dc, prev);
    DeleteObject(f);
    EndPaint(h, &ps);
}
unsafe extern "system" fn procedure(h: HWND, msg: u32, w: usize, l: isize) -> isize {
    if settings::handle(h, msg, w, l) {
        return 0;
    }
    match msg {
        WM_PAINT => paint(h),
        WM_LBUTTONUP => popup(h),
        WM_RBUTTONUP => settings::settings(h),
        WM_NCHITTEST => {
            let mut p = POINT {
                x: l as i16 as i32,
                y: (l >> 16) as i16 as i32,
            };
            ScreenToClient(h, &mut p);
            return if p.x < 38 * GetDpiForWindow(h) as i32 / 96 {
                HTCAPTION as isize
            } else {
                HTCLIENT as isize
            };
        }
        WM_TIMER if w == 2 => {
            DestroyWindow(h);
        }
        WM_TIMER => {
            let mut now = zeroed();
            GetLocalTime(&mut now);
            if END.get().is_none()
                && (!settings::stats() || now.wSecond % 3 != 0)
                && now.wSecond > 1
            {
                return 0;
            }
            if END.get().is_some_and(|d| d <= Instant::now()) {
                END.set(None);
                notice(h, "25 分钟专注结束，休息一下吧。");
            }
            InvalidateRect(h, null(), 0);
        }
        WM_DISPLAYCHANGE | WM_DPICHANGED => place(h),
        WM_DESTROY => PostQuitMessage(0),
        _ => return DefWindowProcW(h, msg, w, l),
    }
    0
}
fn main() {
    if std::env::args_os().any(|arg| arg == "--smoke-test") {
        std::panic::set_hook(Box::new(|info| {
            let _ = std::fs::write("smoke-error.log", info.to_string());
        }));
    }

    unsafe {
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
            WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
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
        SetTimer(h, 1, 1000, None);
        settings::init(h);
        if std::env::args_os().any(|arg| arg == "--smoke-test") {
            SetTimer(h, 2, 3000, None);
        }
        let mut msg = zeroed();
        while GetMessageW(&mut msg, 0, 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}
mod board;
