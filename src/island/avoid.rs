use super::*;
use std::cell::RefCell;
use windows_sys::Win32::{
    System::Threading::{
        GetCurrentProcessId, OpenProcess, QueryFullProcessImageNameW,
        PROCESS_QUERY_LIMITED_INFORMATION,
    },
    UI::Controls::Dialogs::*,
};

const BROWSERS: &[&str] = &[
    "chrome.exe",
    "msedge.exe",
    "firefox.exe",
    "brave.exe",
    "vivaldi.exe",
    "opera.exe",
    "arc.exe",
    "zen.exe",
    "chromium.exe",
    "librewolf.exe",
    "floorp.exe",
    "waterfox.exe",
    "duckduckgo.exe",
    "360se.exe",
    "360chrome.exe",
    "qqbrowser.exe",
    "sogouexplorer.exe",
    "quark.exe",
];
thread_local! {
 static ACTIVE:Cell<bool>=const{Cell::new(false)};
 static HIDDEN:Cell<bool>=const{Cell::new(false)};
 static FLAGS:Cell<u8>=const{Cell::new(3)};
 static APPS:RefCell<Vec<String>>=const{RefCell::new(Vec::new())};
}
pub fn active() -> bool {
    ACTIVE.get()
}
fn file() -> Option<PathBuf> {
    Some(PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join("GlowDesk/avoid.txt"))
}
pub fn init() {
    if settings::smoke() {
        return;
    }
    if let Some(text) = file().and_then(|p| std::fs::read_to_string(p).ok()) {
        let mut lines = text.lines();
        FLAGS.set(lines.next().and_then(|v| v.parse().ok()).unwrap_or(3));
        APPS.with(|a| *a.borrow_mut() = lines.take(32).map(String::from).collect());
    }
}
pub unsafe fn menu(parent: HMENU) {
    let m = CreatePopupMenu();
    if m == 0 {
        return;
    }
    item(parent, m as usize, "灵动岛自动避让", MF_POPUP);
    for (i, title) in ["浏览器遮挡时收起", "全屏游戏时隐藏", "所有应用全屏时隐藏"]
        .iter()
        .enumerate()
    {
        item(
            m,
            600 + i,
            title,
            if FLAGS.get() & (1 << i) != 0 {
                MF_CHECKED
            } else {
                0
            },
        );
    }
    item(m, 0, "", MF_SEPARATOR);
    APPS.with(|a| {
        let a = a.borrow();
        item(
            m,
            603,
            "添加收起应用…",
            if a.len() >= 32 { MF_GRAYED } else { 0 },
        );
        for (i, path) in a.iter().enumerate() {
            item(
                m,
                604 + i,
                &format!("移除 {}", path.rsplit('\\').next().unwrap_or(path)),
                0,
            );
        }
    });
}
pub unsafe fn action(h: HWND, c: u16) {
    let mut flags = FLAGS.get();
    let mut apps = APPS.with(|a| a.borrow().clone());
    match c {
        600..=602 => flags ^= 1 << (c - 600),
        603 => {
            let mut buf = [0u16; 1024];
            let filter = wide("应用程序\0*.exe\0");
            let mut dlg: OPENFILENAMEW = zeroed();
            dlg.lStructSize = std::mem::size_of_val(&dlg) as u32;
            dlg.hwndOwner = h;
            dlg.lpstrFile = buf.as_mut_ptr();
            dlg.nMaxFile = buf.len() as u32;
            dlg.lpstrFilter = filter.as_ptr();
            dlg.Flags = OFN_FILEMUSTEXIST | OFN_NOCHANGEDIR;
            if GetOpenFileNameW(&mut dlg) == 0 {
                return;
            }
            let path = String::from_utf16_lossy(
                &buf[..buf.iter().position(|&n| n == 0).unwrap_or(buf.len())],
            );
            if apps.iter().any(|v| v.eq_ignore_ascii_case(&path)) {
                return;
            }
            apps.push(path);
        }
        _ => {
            let i = (c - 604) as usize;
            if i >= apps.len() {
                return;
            }
            apps.remove(i);
        }
    }
    if file().is_none_or(|p| {
        std::fs::create_dir_all(p.parent().unwrap()).is_err()
            || std::fs::write(p, format!("{flags}\n{}", apps.join("\n"))).is_err()
    }) {
        notice(h, "无法保存避让设置");
        return;
    }
    FLAGS.set(flags);
    APPS.with(|a| *a.borrow_mut() = apps);
    update(h);
}
fn overlaps(r: RECT, x: i32, y: i32, w: i32, b: i32) -> bool {
    r.left < x + w && r.right > x && r.top < y + b && r.bottom > y
}
fn browser(path: &str) -> bool {
    let name = path.rsplit('\\').next().unwrap_or(path);
    BROWSERS.iter().any(|s| s.eq_ignore_ascii_case(name))
}
// Adapted from Daozai v0.6.77, see LICENSE-Daozai.txt
fn game_window_hint(class: &str, exe: &str) -> Option<bool> {
    let exe = exe.to_ascii_lowercase();
    if browser(&exe)
        || matches!(
            exe.as_str(),
            "vlc.exe"
                | "mpv.exe"
                | "potplayermini64.exe"
                | "powerpnt.exe"
                | "unrealeditor.exe"
                | "ue4editor.exe"
                | "unity.exe"
        )
    {
        return Some(false);
    }
    let game = matches!(class, "UnrealWindow" | "UnityWndClass" | "Valve001")
        || exe.ends_with("-win64-shipping.exe")
        || exe.ends_with("-win32-shipping.exe")
        || matches!(
            exe.as_str(),
            "deltaforceclient.exe" | "deltaforce.exe" | "cs2.exe"
        );
    game.then_some(true)
}

unsafe fn detect(h: HWND) -> (bool, bool) {
    let fg = GetForegroundWindow();
    let mut pid = 0;
    let mut r = zeroed();
    if fg == 0
        || IsIconic(fg) != 0
        || GetWindowThreadProcessId(fg, &mut pid) == 0
        || pid == GetCurrentProcessId()
        || GetWindowRect(fg, &mut r) == 0
    {
        return (false, false);
    }
    let mut class = [0; 64];
    let n = GetClassNameW(fg, class.as_mut_ptr(), 64);
    let class = String::from_utf16_lossy(&class[..n as usize]);
    if matches!(
        class.as_ref(),
        "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd"
    ) {
        return (false, false);
    }
    let dpi = body_dpi(h);
    let (w, b) = dimensions(dpi);
    let (x, y) = placement::origin(placement::current(), placement::area(), w, b, gap(dpi));
    if !overlaps(r, x, y, w, b) {
        return (false, false);
    }
    let flags = FLAGS.get();
    let mut info: MONITORINFO = zeroed();
    info.cbSize = std::mem::size_of_val(&info) as u32;
    let valid = GetMonitorInfoW(MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST), &mut info) != 0;
    let m = info.rcMonitor;
    let full =
        valid && r.left <= m.left && r.right >= m.right && r.top <= m.top && r.bottom >= m.bottom;
    if full && flags & 4 != 0 {
        return (false, true);
    }
    let mut path = [0; 1024];
    let mut len = path.len() as u32;
    let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
    let name = if process != 0 {
        let ok = QueryFullProcessImageNameW(process, 0, path.as_mut_ptr(), &mut len);
        CloseHandle(process);
        if ok != 0 {
            String::from_utf16_lossy(&path[..len as usize])
        } else {
            String::new()
        }
    } else {
        String::new()
    };
    let web = browser(&name);
    let mut state = 0;
    if full
        && flags & 2 != 0
        && game_window_hint(&class, name.rsplit('\\').next().unwrap_or_default()).unwrap_or_else(
            || {
                SHQueryUserNotificationState(&mut state) >= 0
                    && state == QUNS_RUNNING_D3D_FULL_SCREEN
            },
        )
    {
        return (false, true);
    }
    (
        web && flags & 1 != 0
            || APPS.with(|a| a.borrow().iter().any(|v| name.eq_ignore_ascii_case(v))),
        false,
    )
}
pub fn hidden() -> bool {
    HIDDEN.get()
}
pub unsafe fn update(h: HWND) {
    if DRAG.get().is_some() {
        return;
    }
    if !settings::island_enabled() {
        HIDDEN.set(false);
        ACTIVE.set(false);
        return;
    }
    let (avoid, hide) = detect(h);
    if ACTIVE.replace(avoid) != avoid {
        resize(h)
    }
    if HIDDEN.replace(hide) != hide || (hide && IsWindowVisible(h) != 0) {
        if hide {
            collapse(h);
            ShowWindow(h, SW_HIDE);
            lyrics::sync(h);
        } else {
            ShowWindow(h, SW_SHOWNOACTIVATE);
        }
    }
}
#[test]
fn rules() {
    assert_eq!(game_window_hint("UnityWndClass", "game.exe"), Some(true));
    assert_eq!(game_window_hint("UnityWndClass", "unity.exe"), Some(false));
    assert!(browser(r"C:\Apps\MsEdge.exe"));
    assert!(!browser("notchrome.exe"));
    let r = RECT {
        left: 10,
        top: 0,
        right: 100,
        bottom: 100,
    };
    assert!(!overlaps(r, 0, 0, 10, 5));
    assert!(overlaps(r, 0, 0, 11, 5));
}
