use super::*;
use island::Canvas;
thread_local! {
 static WIN:Cell<HWND>=const{Cell::new(0)};
 static EDIT:Cell<HWND>=const{Cell::new(0)};
 static INDEX:Cell<usize>=const{Cell::new(0)};
 static TAB:Cell<usize>=const{Cell::new(0)};
}
const TABS: [&str; 5] = ["通用", "桌面格子", "灵动岛", "时钟与专注", "关于"];
type Row = (u16, &'static str, &'static str);
fn rows(page: usize) -> &'static [Row] {
    match page {
        0 => &[
            (21, "登录时自动启动", "跟随当前 Windows 用户登录启动"),
            (8, "启动时显示桌面格子", "关闭后仍可从托盘恢复"),
            (20, "显示全部格子", "将所有手动创建的格子调到前面"),
            (25, "隐藏全部格子", "收纳的文件仍在格子中"),
        ],
        1 => &[
            (28, "添加新格子", "创建一个空的图标格子"),
            (32, "对齐辅助线", "移动时吸附边缘，格子间距 12 个逻辑像素"),
            (26, "重置格子布局", "重新排列位置和尺寸，保留名称与内容"),
            (31, "全部还原到桌面", "卸载前将所有收纳的文件移回桌面"),
        ],
        2 => &[
            (1, "显示灵动岛", "关闭后可从托盘恢复"),
            (256, "悬停展开卡片", "鼠标移入时显示日期和快捷操作"),
            (512, "动态眼睛", "跟随鼠标方向并自动眨眼"),
            (2, "停靠屏幕底部", "关闭时停靠顶部"),
            (22, "恢复居中", "将灵动岛放到所选边缘的中间"),
        ],
        3 => &[
            (128, "使用 12 小时制", "关闭时使用 24 小时制"),
            (64, "显示秒数", "默认显示时、分、秒"),
            (4, "显示系统内存", "在悬浮卡片上显示内存使用率"),
            (23, "专注计时", "点击开始 25 分钟专注，再次点击结束"),
        ],
        _ => &[
            (29, "检测更新", "连接 GitHub 检查公开发布的版本"),
            (30, "项目主页", "在浏览器中查看使用说明及源码"),
        ],
    }
}
fn toggle(id: u16) -> bool {
    matches!(id, 1 | 2 | 4 | 8 | 21 | 32 | 64 | 128 | 256 | 512)
}
unsafe fn window(title: &str, w: i32, b: i32, proc: WNDPROC) -> HWND {
    let class = wide(title);
    let wc = WNDCLASSW {
        lpfnWndProc: proc,
        hInstance: GetModuleHandleW(null()),
        lpszClassName: class.as_ptr(),
        hCursor: LoadCursorW(0, IDC_ARROW),
        hIcon: logo(GetSystemMetrics(SM_CXICON)),
        ..zeroed()
    };
    RegisterClassW(&wc);
    let dpi = GetDpiForSystem();
    let mut r = RECT {
        left: 0,
        top: 0,
        right: w * dpi as i32 / 96,
        bottom: b * dpi as i32 / 96,
    };
    let style = WS_CAPTION | WS_SYSMENU | WS_CLIPCHILDREN;
    AdjustWindowRectExForDpi(&mut r, style, 0, 0, dpi);
    let (width, height) = (r.right - r.left, r.bottom - r.top);
    CreateWindowExW(
        0,
        class.as_ptr(),
        class.as_ptr(),
        style,
        ((GetSystemMetrics(SM_CXSCREEN) - width) / 2).max(0),
        ((GetSystemMetrics(SM_CYSCREEN) - height) / 2).max(0),
        width,
        height,
        0,
        0,
        wc.hInstance,
        null(),
    )
}
pub unsafe fn open() {
    let mut h = WIN.get();
    if h == 0 {
        h = window("GlowDesk  ·  设置", 694, 472, Some(proc));
        WIN.set(h);
    }
    if h != 0 {
        windows_sys::Win32::UI::Input::Ime::ImmAssociateContext(h, 0);
        ShowWindow(h, SW_SHOWNORMAL);
        SetForegroundWindow(h);
        InvalidateRect(h, null(), 0);
    }
}
unsafe fn paint(h: HWND) {
    let g = Canvas::new(h);
    let tab = TAB.get();
    let ink = 0x37281d;
    let muted = 0x806d60;
    let blue = 0xe36c31;
    g.box_(0, 0, 697, 475, 0, 0xf9f7f5);
    g.box_(0, 0, 176, 475, 0, 0xf3efeb);
    DrawIconEx(
        g.dc,
        g.s(18),
        g.s(20),
        logo(g.s(31)),
        g.s(31),
        g.s(31),
        0,
        0,
        DI_NORMAL,
    );
    g.text(58, 17, 115, 36, 18, ink, false, "GlowDesk");
    for (i, name) in TABS.iter().enumerate() {
        let y = 78 + 46 * i as i32;
        if tab == i {
            g.box_(10, y, 156, 40, 10, 0xf9e4d6);
        }
        g.box_(
            23,
            y + 11,
            18,
            18,
            6,
            [blue, 0xb58522, 0xe07791, 0x648feb, 0x8f7971][i],
        );
        g.text(
            52,
            y,
            111,
            40,
            15,
            if tab == i { blue } else { ink },
            false,
            name,
        );
    }
    g.text(
        22,
        424,
        130,
        30,
        13,
        muted,
        false,
        &format!("浮光桌面  v{VERSION}"),
    );
    g.text(204, 14, 470, 50, 23, ink, false, TABS[tab]);
    for (j, &(id, title, desc)) in rows(tab).iter().enumerate() {
        let y = 76 + 76 * j as i32;
        g.box_(198, y, 474, 68, 12, 0xffffff);
        g.text(216, y + 6, 336, 27, 15, ink, false, title);
        g.text(216, y + 33, 350, 25, 13, muted, false, desc);
        if toggle(id) {
            let active = settings::checked(id);
            g.box_(
                599,
                y + 22,
                46,
                24,
                12,
                if active { 0x79ad16 } else { 0xdad3ce },
            );
            g.box_(if active { 624 } else { 602 }, y + 25, 18, 18, 9, 0xffffff);
        } else {
            let action = match id {
                23 if END.get().is_some() => "停止",
                23 => "开始",
                29 => "检测",
                26 => "重置",
                28 => "添加",
                _ => "执行",
            };
            g.box_(581, y + 17, 74, 34, 9, 0xf8efe6);
            g.text(581, y + 17, 74, 34, 14, blue, true, action);
        }
    }
}
unsafe extern "system" fn proc(h: HWND, msg: u32, w: usize, l: isize) -> isize {
    match msg {
        WM_PAINT => paint(h),
        WM_ERASEBKGND => return 1,
        WM_DESTROY => WIN.set(0),
        WM_LBUTTONUP => {
            let scale = |v: i16| v as i32 * 96 / GetDpiForWindow(h) as i32;
            let x = scale(l as i16);
            let y = scale((l >> 16) as i16);
            if x < 176 && (78..308).contains(&y) {
                TAB.set(((y - 78) / 46) as usize);
            }
            if (198..672).contains(&x) && y >= 76 && (y - 76) % 76 < 68 {
                if let Some(&(id, _, _)) = rows(TAB.get()).get(((y - 76) / 76) as usize) {
                    if id == 30 {
                        update::browse("https://github.com/geek-fei/GlowDesk")
                    } else {
                        settings::action(id)
                    }
                }
            }
            InvalidateRect(h, null(), 0);
        }
        WM_ACTIVATE => {
            InvalidateRect(h, null(), 0);
        }
        _ => return DefWindowProcW(h, msg, w, l),
    }
    0
}
pub unsafe fn rename(i: usize) {
    if EDIT.get() != 0 {
        SetForegroundWindow(EDIT.get());
        return;
    }
    INDEX.set(i);
    let h = window("重命名格子", 360, 126, Some(editor));
    if h == 0 {
        return;
    }
    EDIT.set(h);
    let s = |v: i32| v * GetDpiForWindow(h) as i32 / 96;
    let child = |class: &str, label: &str, id: isize, x, y, w, style| {
        let control = CreateWindowExW(
            0,
            wide(class).as_ptr(),
            wide(label).as_ptr(),
            WS_VISIBLE | WS_CHILD | WS_TABSTOP | style,
            s(x),
            s(y),
            s(w),
            s(34),
            h,
            id,
            GetModuleHandleW(null()),
            null(),
        );
        SendMessageW(
            control,
            WM_SETFONT,
            GetStockObject(DEFAULT_GUI_FONT) as usize,
            1,
        );
        control
    };
    let input = child(
        "EDIT",
        &board::title(i),
        10,
        16,
        16,
        328,
        WS_BORDER | ES_AUTOHSCROLL as u32,
    );
    SendMessageW(input, EM_SETLIMITTEXT, 40, 0);
    SendMessageW(input, EM_SETSEL, 0, -1);
    child("BUTTON", "取消", 2, 168, 73, 80, 0);
    child("BUTTON", "保存", 1, 264, 73, 80, BS_DEFPUSHBUTTON as u32);
    ShowWindow(h, SW_SHOWNORMAL);
    SetForegroundWindow(h);
    windows_sys::Win32::UI::Input::KeyboardAndMouse::SetFocus(input);
}
pub unsafe fn key(m: &MSG) -> bool {
    if EDIT.get() != 0
        && m.message == WM_KEYDOWN
        && IsChild(EDIT.get(), m.hwnd) != 0
        && matches!(m.wParam, 13 | 27)
    {
        SendMessageW(
            EDIT.get(),
            WM_COMMAND,
            if m.wParam == 13 { 1 } else { 2 },
            0,
        );
        return true;
    }
    false
}
unsafe extern "system" fn editor(h: HWND, msg: u32, w: usize, l: isize) -> isize {
    match msg {
        WM_PAINT => {
            let g = Canvas::new(h);
            g.box_(0, 0, 362, 128, 0, 0xf8f6f4);
        }
        WM_COMMAND if w == 1 || w == 2 => {
            if w == 1 {
                let mut buf = [0u16; 42];
                let n = GetWindowTextW(GetDlgItem(h, 10), buf.as_mut_ptr(), 42);
                let name = String::from_utf16_lossy(&buf[..n as usize]);
                if name.trim().is_empty() {
                    notice(h, "请输入格子名称。");
                    return 0;
                }
                board::rename(INDEX.get(), name.trim());
            }
            DestroyWindow(h);
        }
        WM_DESTROY => EDIT.set(0),
        _ => return DefWindowProcW(h, msg, w, l),
    }
    0
}
pub unsafe fn test() {
    open();
    assert_ne!(WIN.get(), 0);
    for i in 0..5 {
        TAB.set(i);
        InvalidateRect(WIN.get(), null(), 0);
        UpdateWindow(WIN.get());
    }
    settings::action(64);
    assert!(!settings::seconds());
    settings::action(64);
    assert!(settings::seconds());
    DestroyWindow(WIN.get());
}
use windows_sys::Win32::UI::Controls::{EM_SETLIMITTEXT, EM_SETSEL};
pub fn editing() -> bool {
    EDIT.get() != 0
}
