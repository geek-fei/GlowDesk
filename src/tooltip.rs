use super::*;

// The same non-interactive bubble can extend below a folded card or the island.
thread_local! {
    static HOT:Cell<Option<(HWND,i32,i32,&'static str)>>=const{Cell::new(None)};
    static TIP:Cell<HWND>=const{Cell::new(0)};
}
pub fn active(owner: HWND) -> Option<i32> {
    HOT.get().filter(|t| t.0 == owner).map(|t| t.1)
}
pub unsafe fn clear(owner: HWND) {
    if active(owner).is_none() {
        return;
    }
    HOT.set(None);
    KillTimer(owner, 76);
    let tip = TIP.replace(0);
    if tip != 0 {
        DestroyWindow(tip);
    }
    InvalidateRect(owner, null(), 0);
}
pub unsafe fn hover(owner: HWND, x: i32, y: i32, text: &'static str) {
    let next = Some((owner, x, y, text));
    if HOT.get() == next {
        return;
    }
    if let Some((old, ..)) = HOT.get() {
        clear(old);
    }
    HOT.set(next);
    InvalidateRect(owner, null(), 0);
    SetTimer(owner, 76, 380, Some(show));
}
unsafe extern "system" fn show(owner: HWND, _: u32, id: usize, _: u32) {
    let Some((h, x, y, label)) = HOT.get() else {
        return;
    };
    if owner != h || TIP.get() != 0 {
        return;
    }
    KillTimer(h, id);
    let mut p = zeroed();
    GetCursorPos(&mut p);
    if WindowFromPoint(p) != h {
        clear(h);
        return;
    }
    display(h, x, y, label);
}
unsafe fn display(h: HWND, x: i32, y: i32, label: &str) {
    let mut at = POINT { x, y };
    ClientToScreen(h, &mut at);
    let mut info: MONITORINFO = zeroed();
    info.cbSize = std::mem::size_of_val(&info) as u32;
    if GetMonitorInfoW(MonitorFromPoint(at, MONITOR_DEFAULTTONEAREST), &mut info) == 0 {
        return;
    }
    let a = info.rcWork;
    let s = |n: i32| (n * GetDpiForWindow(h) as i32 + 60) / 120;
    let w = s(42 + 18 * label.chars().count() as i32);
    let b = s(54);
    let mut bounds = zeroed();
    GetWindowRect(h, &mut bounds);
    let left = (at.x - w / 2)
        .min(bounds.right - s(4) - w)
        .max(bounds.left + s(4))
        .min(a.right - w)
        .max(a.left);
    let top = if at.y + b <= a.bottom {
        at.y
    } else {
        (bounds.top - b - s(4)).max(a.top)
    };
    let tip = CreateWindowExW(
        WS_EX_TOOLWINDOW | WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE,
        wide("STATIC").as_ptr(),
        null(),
        WS_POPUP,
        left,
        top,
        w,
        b,
        h,
        0,
        GetModuleHandleW(null()),
        null(),
    );
    if tip == 0 {
        return;
    }
    TIP.set(tip);
    let dc = CreateCompatibleDC(0);
    let image = surface::Surface::new(dc, w, b);
    let old = SelectObject(dc, image.bitmap);
    image.rect(0, 0, w, b, 0, 0x505050);
    image.rect(1, 1, w - 1, b - 1, s(14) - 1, 0x323232);
    image.label(
        RECT {
            left: 0,
            top: 0,
            right: w,
            bottom: b,
        },
        s(18),
        400,
        0xffffff,
        label,
        DT_CENTER | DT_VCENTER | DT_SINGLELINE,
    );
    image.present(tip, dc, s(14), None, theme::BOARD[0]);
    SelectObject(dc, old);
    DeleteDC(dc);
    ShowWindow(tip, SW_SHOWNOACTIVATE);
}

pub unsafe fn test(owner: HWND) {
    assert!(settings::smoke());
    let (h, x, y, label) = HOT.get().unwrap();
    assert_eq!((h, label), (owner, "菜单"));
    display(h, x, y, label);
    let tip = TIP.get();
    assert_ne!(IsWindowVisible(tip), 0);
    assert_ne!(
        GetWindowLongW(tip, GWL_EXSTYLE) as u32 & WS_EX_TRANSPARENT,
        0
    );
    clear(owner);
    assert_eq!(IsWindow(tip), 0);
}
