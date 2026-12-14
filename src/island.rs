use super::*;
thread_local! {
 static EXPANDED:Cell<bool>=const{Cell::new(false)};
 static CLOSED:Cell<bool>=const{Cell::new(false)};
 static COUNTER:Cell<u8>=const{Cell::new(0)};
}
pub struct Canvas {
    pub dc: HDC,
    target: HDC,
    h: HWND,
    ps: PAINTSTRUCT,
    bmp: HBITMAP,
    old: HGDIOBJ,
    w: i32,
    b: i32,
    dpi: i32,
}
impl Canvas {
    pub unsafe fn new(h: HWND) -> Self {
        let mut ps = zeroed();
        let target = BeginPaint(h, &mut ps);
        let mut r = zeroed();
        GetClientRect(h, &mut r);
        let dc = CreateCompatibleDC(target);
        let bmp = CreateCompatibleBitmap(target, r.right, r.bottom);
        let old = SelectObject(dc, bmp);
        SetBkMode(dc, TRANSPARENT as i32);
        Self {
            dc,
            target,
            h,
            ps,
            bmp,
            old,
            w: r.right,
            b: r.bottom,
            dpi: GetDpiForWindow(h) as i32,
        }
    }
    pub fn s(&self, x: i32) -> i32 {
        x * self.dpi / 96
    }
    pub unsafe fn box_(&self, x: i32, y: i32, w: i32, b: i32, r: i32, color: u32) {
        let brush = CreateSolidBrush(color);
        let prev = SelectObject(self.dc, brush);
        let pen = SelectObject(self.dc, GetStockObject(NULL_PEN));
        RoundRect(
            self.dc,
            self.s(x),
            self.s(y),
            self.s(x + w) + 1,
            self.s(y + b) + 1,
            self.s(r * 2),
            self.s(r * 2),
        );
        SelectObject(self.dc, pen);
        SelectObject(self.dc, prev);
        DeleteObject(brush);
    }
    #[allow(clippy::too_many_arguments)]
    pub unsafe fn text(
        &self,
        x: i32,
        y: i32,
        w: i32,
        b: i32,
        size: i32,
        color: u32,
        center: bool,
        t: &str,
    ) {
        let font = CreateFontW(
            -self.s(size),
            0,
            0,
            0,
            if size > 14 { 600 } else { 400 },
            0,
            0,
            0,
            1,
            0,
            0,
            5,
            0,
            wide("Microsoft YaHei UI").as_ptr(),
        );
        let old = SelectObject(self.dc, font);
        SetTextColor(self.dc, color);
        let mut rect = RECT {
            left: self.s(x),
            top: self.s(y),
            right: self.s(x + w),
            bottom: self.s(y + b),
        };
        DrawTextW(
            self.dc,
            wide(t).as_ptr(),
            -1,
            &mut rect,
            DT_VCENTER
                | DT_SINGLELINE
                | DT_END_ELLIPSIS
                | DT_NOPREFIX
                | if center { DT_CENTER } else { 0 },
        );
        SelectObject(self.dc, old);
        DeleteObject(font);
    }
}
impl Drop for Canvas {
    fn drop(&mut self) {
        unsafe {
            BitBlt(self.target, 0, 0, self.w, self.b, self.dc, 0, 0, SRCCOPY);
            SelectObject(self.dc, self.old);
            DeleteObject(self.bmp);
            DeleteDC(self.dc);
            EndPaint(self.h, &self.ps);
        }
    }
}
unsafe fn resize(h: HWND, expanded: bool, reset: bool) {
    let s = |n: i32| n * GetDpiForWindow(h) as i32 / 96;
    let mut a: RECT = zeroed();
    SystemParametersInfoW(SPI_GETWORKAREA, 0, (&mut a as *mut RECT).cast(), 0);
    let mut r: RECT = zeroed();
    GetWindowRect(h, &mut r);
    let w = s(256);
    let b = s(if expanded { 184 } else { 42 });
    let x = if reset {
        (a.left + a.right - w) / 2
    } else {
        r.left
    };
    let y = match (reset, settings::bottom()) {
        (true, true) => a.bottom - b - s(8),
        (true, false) => a.top + s(8),
        (false, true) => r.bottom - b,
        _ => r.top,
    };
    EXPANDED.set(expanded);
    SetWindowPos(
        h,
        HWND_TOPMOST,
        x.clamp(a.left, (a.right - w).max(a.left)),
        y.clamp(a.top, (a.bottom - b).max(a.top)),
        w,
        b,
        SWP_NOACTIVATE,
    );
    SetWindowRgn(h, CreateRoundRectRgn(0, 0, w + 1, b + 1, s(40), s(40)), 1);
    InvalidateRect(h, null(), 0);
}
pub unsafe fn place(h: HWND) {
    KillTimer(h, 7);
    resize(h, false, true);
}
pub unsafe fn collapse(h: HWND) {
    KillTimer(h, 7);
    if EXPANDED.get() {
        resize(h, false, false)
    }
}
pub unsafe fn hover(h: HWND) {
    if !EXPANDED.get() && settings::hover() {
        resize(h, true, false);
        SetTimer(h, 7, 150, None);
    }
}
pub unsafe fn poll(h: HWND) {
    let mut p = zeroed();
    GetCursorPos(&mut p);
    if WindowFromPoint(p) != h {
        collapse(h);
    }
}
pub unsafe fn tick(h: HWND) {
    if IsWindowVisible(h) == 0 {
        return;
    }
    let n = (COUNTER.get() + 1) % 5;
    COUNTER.set(n);
    if n == 0 && settings::eyes() {
        CLOSED.set(true);
        SetTimer(h, 8, 125, None);
    }
    InvalidateRect(h, null(), 0);
}
pub unsafe fn blink(h: HWND) {
    KillTimer(h, 8);
    CLOSED.set(false);
    InvalidateRect(h, null(), 0);
}
fn clock(hr: u16, min: u16, sec: u16, twelve: bool, seconds: bool) -> String {
    let mut result = format!(
        "{:02}:{:02}",
        if twelve { (hr + 11) % 12 + 1 } else { hr },
        min
    );
    if seconds {
        result.push_str(&format!(":{sec:02}"));
    }
    if twelve {
        result.push_str(if hr < 12 { " AM" } else { " PM" });
    }
    result
}
pub unsafe fn paint(h: HWND) {
    let g = Canvas::new(h);
    g.box_(0, 0, 258, 186, 0, 0x211713);
    let y = if settings::bottom() && EXPANDED.get() {
        142
    } else {
        0
    };
    DrawIconEx(
        g.dc,
        g.s(if settings::eyes() { 12 } else { 24 }),
        g.s(y + 10),
        logo(g.s(22)),
        g.s(22),
        g.s(22),
        0,
        0,
        DI_NORMAL,
    );
    if settings::eyes() {
        let mut p = zeroed();
        GetCursorPos(&mut p);
        ScreenToClient(h, &mut p);
        for x in [50, 68] {
            if CLOSED.get() {
                g.box_(x, y + 20, 12, 3, 2, 0xd0fbb0);
            } else {
                g.box_(x, y + 12, 12, 18, 6, 0xedffde);
                g.box_(
                    x + 3 + (p.x / g.s(48) - 1).clamp(-2, 2),
                    y + 17 + (p.y / g.s(23) - 1).clamp(-2, 2),
                    6,
                    9,
                    3,
                    0x362018,
                );
            }
        }
    }
    let mut t = zeroed();
    GetLocalTime(&mut t);
    let time = clock(
        t.wHour,
        t.wMinute,
        t.wSecond,
        settings::twelve(),
        settings::seconds(),
    );
    g.text(
        if settings::eyes() { 91 } else { 66 },
        y,
        132,
        42,
        17,
        0xc4fac1,
        true,
        &time,
    );
    g.text(221, y, 24, 42, 17, 0xffedde, true, "≡");
    if EXPANDED.get() {
        let top = if y == 0 { 42 } else { 0 };
        let date = format!(
            "{} 月 {} 日  周{}",
            t.wMonth,
            t.wDay,
            ["日", "一", "二", "三", "四", "五", "六"][t.wDayOfWeek as usize]
        );
        g.text(16, top + 4, 140, 30, 14, 0xffffff, false, &date);
        g.text(
            157,
            top + 4,
            88,
            30,
            13,
            0xffcc93,
            true,
            if settings::stats() {
                settings::memory()
            } else {
                "GlowDesk".into()
            }
            .as_str(),
        );
        g.box_(12, top + 41, 232, 39, 12, 0x503929);
        let focus = END
            .get()
            .map(|d| {
                let n = d.saturating_duration_since(Instant::now()).as_secs();
                format!("结束专注   {:02}:{:02}", n / 60, n % 60)
            })
            .unwrap_or_else(|| "开始专注   ·   25 分钟".into());
        g.text(12, top + 41, 232, 39, 14, 0xc4fac1, true, &focus);
        for (x, t) in [(12, "显示格子"), (133, "设置")] {
            g.box_(x, top + 89, 111, 39, 12, 0x392b26);
            g.text(x, top + 89, 111, 39, 14, 0xffffff, true, t);
        }
    } else if END.get().is_some() {
        g.box_(99, 36, 118, 2, 1, 0xffbb67);
    }
}
pub unsafe fn click(h: HWND, l: isize) {
    let dp = |v: i16| v as i32 * 96 / GetDpiForWindow(h) as i32;
    let x = dp(l as i16);
    let y = dp((l >> 16) as i16);
    if EXPANDED.get() {
        let v = y - if settings::bottom() { 0 } else { 42 };
        if (41..81).contains(&v) {
            settings::action(23);
            return;
        }
        if (89..129).contains(&v) {
            collapse(h);
            if x < 128 {
                board::open()
            } else {
                panel::open()
            }
            return;
        }
        if (0..142).contains(&v) {
            return;
        }
    }
    collapse(h);
    settings::settings(h);
}
pub unsafe fn test(h: HWND) {
    settings::action(512);
    assert!(!settings::eyes());
    UpdateWindow(h);
    assert!(drag_zone(h, POINT { x: 30, y: 20 }));
    settings::action(512);
    assert!(settings::eyes());
    hover(h);
    assert!(EXPANDED.get());
    UpdateWindow(h);
    collapse(h);
    assert!(!EXPANDED.get());
}
#[test]
fn clock_modes() {
    assert_eq!(clock(0, 4, 9, false, true), "00:04:09");
    assert_eq!(clock(0, 1, 2, true, false), "12:01 AM");
    assert_eq!(clock(12, 59, 1, true, true), "12:59:01 PM");
    assert_eq!(clock(19, 7, 5, true, false), "07:07 PM");
}
pub unsafe fn drag_zone(h: HWND, p: POINT) -> bool {
    let dpi = GetDpiForWindow(h) as i32;
    let offset = if settings::bottom() && EXPANDED.get() {
        142
    } else {
        0
    };
    p.x < (if settings::eyes() { 38 } else { 60 }) * dpi / 96
        && p.y >= offset * dpi / 96
        && p.y < (offset + 42) * dpi / 96
}
