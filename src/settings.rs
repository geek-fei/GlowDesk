use super::*;
const TRAY: u32 = WM_APP + 42;
const ISLAND: u16 = 1;
const BOTTOM: u16 = 2;
const ISLAND_DEFAULTS_SET: u16 = 4096;
pub const HIDE_POWER: u16 = 2048;
pub const FOCUS: u16 = 64;
const PANEL: u16 = 8;
const GRID_PREFERENCE_SET: u16 = 16;
thread_local! {
 static CONFIG:Cell<u16>=const{Cell::new(ISLAND)};
 static RESTART:Cell<u32>=const{Cell::new(0)};
 static READY:Cell<bool>=const{Cell::new(false)};
}
fn file() -> Option<PathBuf> {
    std::env::var_os("LOCALAPPDATA")
        .map(|p| PathBuf::from(p).join("GlowDesk").join("preferences.txt"))
}
pub fn smoke() -> bool {
    std::env::args_os().any(|a| a == "--smoke-test" || a == "--idle-test")
}
fn save(value: u16) -> bool {
    if smoke() {
        return true;
    }
    let Some(path) = file() else { return false };
    std::fs::create_dir_all(path.parent().unwrap()).is_ok()
        && std::fs::write(path, value.to_string()).is_ok()
}
pub fn island_enabled() -> bool {
    flag(ISLAND) || !READY.get()
}
fn flag(bit: u16) -> bool {
    CONFIG.get() & bit != 0
}
pub fn bottom() -> bool {
    placement::current().edge == placement::Edge::Bottom
}
pub fn show_power() -> bool {
    !flag(HIDE_POWER)
}
pub fn focus_enabled() -> bool {
    flag(FOCUS)
}
unsafe fn tray(h: HWND, action: u32) -> bool {
    let mut n: NOTIFYICONDATAW = zeroed();
    n.cbSize = std::mem::size_of_val(&n) as u32;
    n.hWnd = h;
    n.uID = 1;
    n.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP;
    n.uCallbackMessage = TRAY;
    n.hIcon = logo(GetSystemMetrics(SM_CXSMICON));
    let label = wide("GlowDesk 浮光桌面 | 左键整理 · 右键设置");
    n.szTip[..label.len()].copy_from_slice(&label);
    Shell_NotifyIconW(action, &n) != 0
}
unsafe fn attach(h: HWND) {
    let ok = tray(h, NIM_ADD) || tray(h, NIM_MODIFY);
    READY.set(ok);
    if ok {
        KillTimer(h, 3);
    } else {
        SetTimer(h, 3, 5000, None);
    }
    ShowWindow(
        h,
        if ok && !flag(ISLAND) {
            SW_HIDE
        } else {
            SW_SHOWNOACTIVATE
        },
    );
}
pub unsafe fn init(h: HWND) {
    ROOT.set(h);
    island::avoid::init();
    lyrics::init();
    RESTART.set(RegisterWindowMessageW(wide("TaskbarCreated").as_ptr()));
    if !smoke() {
        CONFIG.set(
            file()
                .and_then(|p| std::fs::read_to_string(p).ok())
                .and_then(|s| s.trim().parse::<u16>().ok())
                .map(|v| {
                    let v = if v & ISLAND_DEFAULTS_SET == 0 {
                        v | 128 | BOTTOM | ISLAND_DEFAULTS_SET
                    } else {
                        v
                    };
                    if v & GRID_PREFERENCE_SET == 0 {
                        v | PANEL
                    } else {
                        v
                    }
                })
                .unwrap_or(ISLAND | PANEL | 128 | BOTTOM | ISLAND_DEFAULTS_SET),
        );
    }
    clock::load();
    pages::load();
    focus::load();
    placement::load(flag(BOTTOM));
    place(h);
    SetTimer(h, 5, 1000, None);
    attach(h);
    board::organizer::init();
    if flag(PANEL) || smoke() {
        board::show(false);
    }
    board::desktop_menu::install(h);
    if smoke() && !std::env::args_os().any(|arg| arg == "--idle-test") {
        assert_ne!(logo(16), 0);
        assert_ne!(logo(32), 0);
        assert!(READY.get(), "tray unavailable");
        assert!(board::test_panel());
        panel::test();
        island::test(h);
        ShowWindow(h, SW_HIDE);
        assert_eq!(IsWindowVisible(h), 0);
        SetTimer(h, 4, 800, None);
    }
}
pub unsafe fn handle(h: HWND, m: u32, w: usize, l: isize) -> bool {
    if m != 0 && m == RESTART.get() {
        attach(h);
        return true;
    }
    match m {
        board::desktop_menu::MESSAGE => {
            board::desktop_menu::dispatch(h, w);
            true
        }
        m if m == WM_APP + 92 => {
            board::organizer::desktop_click(w as i32, l as i32);
            true
        }
        TRAY => {
            match l as u32 {
                WM_LBUTTONUP => board::open(),
                WM_RBUTTONUP => settings(h),
                _ => {}
            }
            true
        }
        WM_TIMER if w == 3 => {
            attach(h);
            true
        }
        WM_TIMER if w == 4 => {
            KillTimer(h, 4);
            CONFIG.set(ISLAND);
            ShowWindow(h, SW_SHOWNOACTIVATE);
            assert_ne!(IsWindowVisible(h), 0);
            true
        }
        WM_TIMER if w == 5 => {
            board::refresh();
            true
        }
        WM_DESTROY => {
            board::desktop_menu::uninstall();
            tray(h, NIM_DELETE);
            false
        }
        _ => false,
    }
}
pub unsafe fn settings(h: HWND) {
    let menu = CreatePopupMenu();
    if menu == 0 {
        return;
    }
    item(
        menu,
        0,
        &format!("GlowDesk   /   设置   v{VERSION}"),
        MF_GRAYED,
    );
    item(menu, 27, "设置…", 0);
    island::avoid::menu(menu);
    item(menu, 0, "", MF_SEPARATOR);
    item(menu, 28, "新建格子", 0);
    item(menu, 20, "显示全部格子", 0);
    item(menu, 25, "隐藏全部格子", 0);
    item(menu, 26, "重置格子布局", 0);
    item(menu, 31, "全部还原到桌面…", 0);
    item(menu, 0, "", MF_SEPARATOR);
    item(menu, 24, "退出 GlowDesk", 0);
    let mut p = zeroed();
    GetCursorPos(&mut p);
    SetForegroundWindow(h);
    let c = TrackPopupMenu(
        menu,
        TPM_RETURNCMD | TPM_RIGHTBUTTON,
        p.x,
        p.y,
        0,
        h,
        null(),
    );
    DestroyMenu(menu);
    PostMessageW(h, WM_NULL, 0, 0);
    action(c as u16);
}
pub unsafe fn action(c: u16) {
    let h = ROOT.get();
    match c {
        600..=635 => island::avoid::action(h, c),
        120..=123 => lyrics::toggle(h, c),
        100..=104 => {
            // The three high bits store the expression. Selecting one enables eyes.
            let next = (CONFIG.get() & !(0xe000 | 512)) | ((c - 100) << 13) | GRID_PREFERENCE_SET;
            if !save(next) {
                notice(h, "无法保存表情设置。");
                return;
            }
            CONFIG.set(next);
            InvalidateRect(h, null(), 0);
        }
        27 => panel::open(),
        28 => board::add(),
        29 => update::check(),
        20 => board::open(),
        25 => board::hide(),
        26 => board::reset(),
        31 => board::restore_all(),
        21 => {
            if !startup(!enabled()) {
                notice(h, "无法修改自启，请检查文件路径与权限。")
            }
        }
        22 => placement::dock(placement::current().edge),
        24 => {
            DestroyWindow(h);
        }
        bit @ (ISLAND | FOCUS | PANEL | 32 | 256 | 512 | 1024 | HIDE_POWER) => {
            if bit == ISLAND && !READY.get() {
                notice(h, "托盘暂不可用，已保留灵动岛入口。");
                return;
            }
            let next = (CONFIG.get() ^ bit) | GRID_PREFERENCE_SET;
            if !save(next) {
                notice(h, "无法保存设置。");
                return;
            }
            CONFIG.set(next);
            if bit == FOCUS && !focus_enabled() {
                focus::reset();
            }
            if bit == 1024 || bit == FOCUS {
                pages::reset();
                island::pages_changed(h);
            }
            if bit == ISLAND {
                ShowWindow(
                    h,
                    if flag(ISLAND) {
                        SW_SHOWNOACTIVATE
                    } else {
                        SW_HIDE
                    },
                );
            }
            if bit == ISLAND || bit == 1024 {
                lyrics::sync(h);
            }
            if bit == ISLAND || bit == 256 {
                island::collapse(h);
            }

            InvalidateRect(h, null(), 0);
        }
        _ => {}
    }
}

thread_local! {pub static ROOT:Cell<HWND>=const{Cell::new(0)};}
pub fn guides() -> bool {
    !flag(32)
}
pub fn hover() -> bool {
    !flag(256)
}
pub fn music() -> bool {
    !flag(1024)
}
pub fn expression() -> u16 {
    (CONFIG.get() >> 13).min(4)
}
pub fn eyes() -> bool {
    !flag(512)
}
pub unsafe fn checked(id: u16) -> bool {
    match id {
        120..=123 => lyrics::enabled(id),
        21 => enabled(),
        32 | 256 | 512 | 1024 => !flag(id),
        _ => flag(id),
    }
}
