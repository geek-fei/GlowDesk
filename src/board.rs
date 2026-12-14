use super::*;
use std::{cell::RefCell, collections::HashMap, rc::Rc};
const TITLES: [&str; 3] = ["应用与快捷方式", "文件夹", "桌面文件"];
const HEADER: i32 = 44;
const ROW: i32 = 84;
const CLASS: &str = "GlowDesk.Tile";
#[derive(Default)]
struct Card {
    hwnd: Cell<HWND>,
    files: RefCell<Vec<PathBuf>>,
    icons: RefCell<HashMap<PathBuf, Icon>>,
    offset: Cell<i32>,
    fold: Cell<bool>,
    height: Cell<i32>,
    hover: Cell<Option<usize>>,
}
struct Icon(HICON);
impl Drop for Icon {
    fn drop(&mut self) {
        unsafe {
            if self.0 != 0 {
                DestroyIcon(self.0);
            }
        }
    }
}
thread_local! {static CARDS:[Rc<Card>;3]=std::array::from_fn(|_|Rc::new(Card::default()));}
fn card(i: usize) -> Rc<Card> {
    CARDS.with(|a| a[i].clone())
}
unsafe fn unit(h: HWND, n: i32) -> i32 {
    n * GetDpiForWindow(h) as i32 / 96
}
unsafe fn work_area() -> RECT {
    let mut a = zeroed::<RECT>();
    SystemParametersInfoW(SPI_GETWORKAREA, 0, (&mut a as *mut RECT).cast(), 0);
    a
}
fn layout_file(i: usize) -> Option<PathBuf> {
    if settings::smoke() {
        return None;
    }
    std::env::var_os("LOCALAPPDATA").map(|p| {
        PathBuf::from(p)
            .join("GlowDesk")
            .join(format!("tile-{i}.txt"))
    })
}
unsafe fn remember(i: usize) {
    let c = card(i);
    let h = c.hwnd.get();
    if let Some(path) = layout_file(i) {
        let mut r = zeroed();
        GetWindowRect(h, &mut r);
        let _ = std::fs::create_dir_all(path.parent().unwrap());
        let _ = std::fs::write(
            path,
            format!(
                "{} {} {} {} {}",
                r.left,
                r.top,
                r.right - r.left,
                c.height.get(),
                c.fold.get() as i32
            ),
        );
    }
}
unsafe fn position(i: usize, restore: bool) {
    let c = card(i);
    let h = c.hwnd.get();
    let a = work_area();
    let gap = unit(h, 12);
    let w = unit(h, 390).min(a.right - a.left - 2 * gap);
    let usable = a.bottom - a.top - 4 * gap;
    let small = unit(h, 148).min(usable / 3);
    let big = usable - 2 * small;
    let mut dims = [
        a.right - gap - w,
        a.top
            + gap
            + match i {
                0 => 0,
                1 => big + gap,
                _ => big + small + 2 * gap,
            },
        w,
        if i == 0 { big } else { small },
        0,
    ];
    if restore {
        if let Some(data) = layout_file(i).and_then(|p| std::fs::read_to_string(p).ok()) {
            let v: Vec<i32> = data
                .split_whitespace()
                .filter_map(|x| x.parse::<i32>().ok())
                .collect();
            if v.len() == 5 && v.iter().all(|x| (-50000..50000).contains(x)) {
                dims.copy_from_slice(&v);
            }
        }
    }
    let [x, y, w, b, f] = dims;
    let w = w.max(unit(h, 254)).min(a.right - a.left);
    let b = b.max(unit(h, 134)).min(a.bottom - a.top);
    c.fold.set(f == 1);
    c.height.set(b);
    let height = if c.fold.get() { unit(h, HEADER) } else { b };
    SetWindowPos(
        h,
        HWND_BOTTOM,
        x.clamp(a.left, a.right - w),
        y.clamp(a.top, a.bottom - height),
        w,
        height,
        SWP_NOACTIVATE,
    );
}
pub unsafe fn reset() {
    open();
    for i in 0..3 {
        position(i, false);
        remember(i);
    }
}
pub unsafe fn hide() {
    for i in 0..3 {
        let h = card(i).hwnd.get();
        if h != 0 {
            ShowWindow(h, SW_HIDE);
            card(i).icons.borrow_mut().clear();
        }
    }
}
fn section(group: &str) -> usize {
    match group {
        "应用与快捷方式" => 0,
        "文件夹" => 1,
        _ => 2,
    }
}
unsafe fn scan() {
    let roots: Vec<_> = [CSIDL_DESKTOPDIRECTORY, CSIDL_COMMON_DESKTOPDIRECTORY]
        .into_iter()
        .filter_map(|id| folder(id))
        .collect();
    let mut sets: [Vec<PathBuf>; 3] = Default::default();
    for (group, paths) in catalog::scan(&roots) {
        sets[section(group)].extend(paths);
    }
    for (i, files) in sets.into_iter().enumerate() {
        let c = card(i);
        if *c.files.borrow() != files {
            c.files.replace(files);
            c.icons.borrow_mut().clear();
            c.hover.set(None);
            InvalidateRect(c.hwnd.get(), null(), 0);
        }
    }
}
pub unsafe fn refresh() {
    let mut mouse = zeroed();
    GetCursorPos(&mut mouse);
    for i in 0..3 {
        let c = card(i);
        let h = c.hwnd.get();
        if h != 0 && c.hover.get().is_some() && WindowFromPoint(mouse) != h {
            c.hover.set(None);
            InvalidateRect(h, null(), 0);
        }
    }

    if (0..3).any(|i| IsWindowVisible(card(i).hwnd.get()) != 0) {
        scan();
    }
}
pub unsafe fn open() {
    show(true)
}
pub unsafe fn show(raise: bool) {
    if card(0).hwnd.get() == 0 {
        let class = wide(CLASS);
        let wc = WNDCLASSW {
            style: CS_DBLCLKS,
            lpfnWndProc: Some(proc),
            hInstance: GetModuleHandleW(null()),
            lpszClassName: class.as_ptr(),
            hIcon: logo(GetSystemMetrics(SM_CXICON)),
            hCursor: LoadCursorW(0, IDC_ARROW),
            ..zeroed()
        };
        RegisterClassW(&wc);
        for (i, title) in TITLES.iter().enumerate() {
            let h = CreateWindowExW(
                WS_EX_TOOLWINDOW | WS_EX_LAYERED | WS_EX_NOACTIVATE,
                class.as_ptr(),
                wide(title).as_ptr(),
                WS_POPUP,
                0,
                0,
                1,
                1,
                0,
                0,
                wc.hInstance,
                null(),
            );
            if h == 0 {
                continue;
            }
            SetWindowLongPtrW(h, GWLP_USERDATA, (i + 1) as isize);
            card(i).hwnd.set(h);
            SetLayeredWindowAttributes(h, 0, 233, LWA_ALPHA);
            position(i, true);
        }
    }
    scan();
    for i in 0..3 {
        let h = card(i).hwnd.get();
        if h != 0 {
            ShowWindow(h, SW_SHOWNOACTIVATE);
            SetWindowPos(
                h,
                if raise { HWND_TOP } else { HWND_BOTTOM },
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
            );
        }
    }
}
fn grid(w: i32, b: i32, n: usize, requested: i32) -> (i32, i32, i32) {
    let cols = ((w - 16) / 88).max(1);
    let rows = ((b - HEADER - 6) / ROW).max(1);
    let max = ((n as i32 + cols - 1) / cols - rows).max(0);
    (cols, rows, requested.clamp(0, max))
}
unsafe fn size(h: HWND) -> (i32, i32) {
    let mut r = zeroed();
    GetClientRect(h, &mut r);
    let dpi = GetDpiForWindow(h).max(1) as i32;
    (r.right * 96 / dpi, r.bottom * 96 / dpi)
}
unsafe fn hit(h: HWND, c: &Card, x: i32, y: i32) -> Option<usize> {
    let (w, b) = size(h);
    let n = c.files.borrow().len();
    let (cols, rows, start) = grid(w, b, n, c.offset.get());
    if x < 8 || x >= w - 8 || y < HEADER + 4 || y >= HEADER + 4 + rows * ROW {
        return None;
    }
    let idx = ((start + (y - HEADER - 4) / ROW) * cols + (x - 8) * cols / (w - 16)) as usize;
    (idx < n).then_some(idx)
}
unsafe fn shell_icon(p: &std::path::Path) -> Icon {
    let mut info: SHFILEINFOW = zeroed();
    SHGetFileInfoW(
        path16(p).as_ptr(),
        0,
        &mut info,
        std::mem::size_of::<SHFILEINFOW>() as u32,
        SHGFI_ICON | SHGFI_LARGEICON,
    );
    Icon(info.hIcon)
}
unsafe fn paint(h: HWND, i: usize, c: &Card) {
    let mut ps = zeroed();
    let target = BeginPaint(h, &mut ps);
    let mut r = zeroed();
    GetClientRect(h, &mut r);
    let dc = CreateCompatibleDC(target);
    let bmp = CreateCompatibleBitmap(target, r.right, r.bottom);
    let old = SelectObject(dc, bmp);
    let s = |v| unit(h, v);
    let (w, b) = size(h);
    let fill = |x, y, right, bottom, color| {
        let brush = CreateSolidBrush(color);
        FillRect(
            dc,
            &RECT {
                left: s(x),
                top: s(y),
                right: s(right),
                bottom: s(bottom),
            },
            brush,
        );
        DeleteObject(brush);
    };
    fill(0, 0, w + 2, b + 2, 0x352b26);
    fill(0, 0, w + 2, HEADER, 0x403530);
    let accent = [0xffc575, 0x73cdff, 0xc0e38f][i];
    fill(16, 15, 20, 29, accent);
    SetBkMode(dc, TRANSPARENT as i32);
    let font = |height, weight| {
        CreateFontW(
            -s(height),
            0,
            0,
            0,
            weight,
            0,
            0,
            0,
            1,
            0,
            0,
            5,
            0,
            wide("Microsoft YaHei UI").as_ptr(),
        )
    };
    let head = font(15, 600);
    let body = font(13, 400);
    let prev = SelectObject(dc, head);
    let text = |x, y, x2, y2, color, t: &str, flags| {
        SetTextColor(dc, color);
        let mut rect = RECT {
            left: s(x),
            top: s(y),
            right: s(x2),
            bottom: s(y2),
        };
        DrawTextW(
            dc,
            wide(t).as_ptr(),
            -1,
            &mut rect,
            DT_NOPREFIX | DT_END_ELLIPSIS | flags,
        );
    };
    let center = DT_SINGLELINE | DT_VCENTER | DT_CENTER;
    let files = c.files.borrow().clone();
    let n = files.len();
    text(
        30,
        0,
        w - 82,
        HEADER,
        0xfaf5f2,
        &format!("{}   {}", TITLES[i], n),
        DT_SINGLELINE | DT_VCENTER,
    );
    text(w - 80, 0, w - 40, HEADER, 0xd3c9c2, "•••", center);
    text(
        w - 40,
        0,
        w,
        HEADER,
        0xfdf5ef,
        if c.fold.get() { "⌄" } else { "⌃" },
        center,
    );
    SelectObject(dc, body);
    if !c.fold.get() {
        let (cols, rows, start) = grid(w, b, n, c.offset.get());
        c.offset.set(start);
        if n == 0 {
            text(0, HEADER, w, b, 0xd4c9bf, "暂无项目", center);
        }
        let first = (start * cols) as usize;
        for (k, p) in files
            .iter()
            .skip(first)
            .take((cols * rows) as usize)
            .enumerate()
        {
            let x = 8 + (k as i32 % cols) * (w - 16) / cols;
            let y = HEADER + 4 + (k as i32 / cols) * ROW;
            let width = (w - 16) / cols;
            if c.hover.get() == Some(k + first) {
                fill(x + 2, y, x + width - 2, y + ROW - 2, 0x584841);
            }
            let cached = c.icons.borrow().get(p).map(|v| v.0);
            let icon = cached.unwrap_or_else(|| {
                let icon = shell_icon(p);
                let id = icon.0;
                let mut cache = c.icons.borrow_mut();
                if cache.len() >= 96 {
                    cache.clear();
                }
                cache.insert(p.clone(), icon);
                id
            });
            if icon != 0 {
                DrawIconEx(
                    dc,
                    s(x + width / 2 - 18),
                    s(y + 5),
                    icon,
                    s(36),
                    s(36),
                    0,
                    0,
                    DI_NORMAL,
                );
            }
            let name = p.file_name().unwrap_or_default().to_string_lossy();
            let label = if name.to_ascii_lowercase().ends_with(".lnk") {
                &name[..name.len() - 4]
            } else {
                &name
            };
            text(
                x + 3,
                y + 44,
                x + width - 3,
                y + 80,
                0xfffaf8,
                label,
                DT_CENTER | DT_WORDBREAK | DT_EDITCONTROL,
            );
        }
        let total = (n as i32 + cols - 1) / cols;
        if total > rows {
            let track = b - HEADER - 12;
            let thumb = (track * rows / total).max(12);
            let y = HEADER + 6 + (track - thumb) * start / (total - rows);
            fill(w - 5, y, w - 2, y + thumb, accent);
        }
    }
    BitBlt(target, 0, 0, r.right, r.bottom, dc, 0, 0, SRCCOPY);
    SelectObject(dc, prev);
    SelectObject(dc, old);
    DeleteObject(head);
    DeleteObject(body);
    DeleteObject(bmp);
    DeleteDC(dc);
    EndPaint(h, &ps);
}
unsafe fn fold(i: usize, c: &Card) {
    let h = c.hwnd.get();
    let mut r = zeroed();
    GetWindowRect(h, &mut r);
    c.fold.set(!c.fold.get());
    SetWindowPos(
        h,
        0,
        0,
        0,
        r.right - r.left,
        if c.fold.get() {
            unit(h, HEADER)
        } else {
            c.height.get()
        },
        SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE,
    );
    remember(i);
}
unsafe fn menu(h: HWND, i: usize, c: &Card, file: Option<PathBuf>) {
    let m = CreatePopupMenu();
    if m == 0 {
        return;
    }
    if let Some(p) = &file {
        item(
            m,
            0,
            &p.file_name().unwrap_or_default().to_string_lossy(),
            MF_GRAYED,
        );
        item(m, 1, "打开", 0);
        item(m, 2, "在资源管理器中定位", 0);
        item(m, 0, "", MF_SEPARATOR);
    }
    item(m, 3, if c.fold.get() { "展开" } else { "收起" }, 0);
    item(m, 4, "刷新全部格子", 0);
    item(m, 5, "隐藏此格子", 0);
    item(m, 6, "重置格子布局", 0);
    let mut pt = zeroed();
    GetCursorPos(&mut pt);
    let id = TrackPopupMenu(m, TPM_RETURNCMD | TPM_RIGHTBUTTON, pt.x, pt.y, 0, h, null());
    DestroyMenu(m);
    match id {
        1 | 2 => {
            if let Some(p) = file {
                if id == 1 {
                    launch(h, &p)
                } else {
                    let mut arg = OsString::from("/select,\"");
                    arg.push(p);
                    arg.push("\"");
                    let exe = PathBuf::from(std::env::var_os("SystemRoot").unwrap_or_default())
                        .join("explorer.exe");
                    ShellExecuteW(
                        h,
                        null(),
                        path16(&exe).as_ptr(),
                        path16(std::path::Path::new(&arg)).as_ptr(),
                        null(),
                        SW_SHOWNORMAL,
                    );
                }
            }
        }
        3 => fold(i, c),
        4 => {
            for j in 0..3 {
                card(j).icons.borrow_mut().clear();
                InvalidateRect(card(j).hwnd.get(), null(), 0);
            }
            scan();
        }
        5 => {
            ShowWindow(h, SW_HIDE);
        }
        6 => reset(),
        _ => {}
    }
}
unsafe fn launch(h: HWND, p: &std::path::Path) {
    if ShellExecuteW(h, null(), path16(p).as_ptr(), null(), null(), SW_SHOWNORMAL) <= 32 {
        notice(h, "无法打开此项目，请刷新格子。");
    }
}
unsafe extern "system" fn proc(h: HWND, msg: u32, w: usize, l: isize) -> isize {
    let n = GetWindowLongPtrW(h, GWLP_USERDATA);
    if n == 0 {
        return DefWindowProcW(h, msg, w, l);
    }
    let i = n as usize - 1;
    let c = card(i);
    let scale = |v: i32| v * 96 / GetDpiForWindow(h).max(1) as i32;
    let x = scale(l as i16 as i32);
    let y = scale((l >> 16) as i16 as i32);
    match msg {
        WM_PAINT => paint(h, i, &c),
        WM_ERASEBKGND => return 1,
        WM_NCHITTEST => {
            let mut p = POINT {
                x: l as i16 as i32,
                y: (l >> 16) as i16 as i32,
            };
            ScreenToClient(h, &mut p);
            let (x, y) = (scale(p.x), scale(p.y));
            let (width, b) = size(h);
            return if !c.fold.get() && x >= width - 14 && y >= b - 14 {
                HTBOTTOMRIGHT
            } else if !c.fold.get() && x < 8 && y >= b - 14 {
                HTBOTTOMLEFT
            } else if !c.fold.get() && y >= b - 5 {
                HTBOTTOM
            } else if !c.fold.get() && x < 5 {
                HTLEFT
            } else if !c.fold.get() && x >= width - 5 {
                HTRIGHT
            } else if y < HEADER && x < width - 82 {
                HTCAPTION
            } else {
                HTCLIENT
            } as isize;
        }
        WM_GETMINMAXINFO => {
            (*(l as *mut MINMAXINFO)).ptMinTrackSize = POINT {
                x: unit(h, 254),
                y: unit(h, 134),
            };
        }
        WM_SIZE => {
            let mut r = zeroed();
            GetClientRect(h, &mut r);
            if !c.fold.get() {
                c.height.set(r.bottom);
            }
            let d = unit(h, 22);
            SetWindowRgn(
                h,
                CreateRoundRectRgn(0, 0, r.right + 1, r.bottom + 1, d, d),
                1,
            );
            InvalidateRect(h, null(), 0);
        }
        WM_EXITSIZEMOVE => remember(i),
        WM_NCLBUTTONDBLCLK if w == HTCAPTION as usize => fold(i, &c),
        WM_NCRBUTTONUP => menu(h, i, &c, None),
        WM_MOUSEMOVE => {
            let new = hit(h, &c, x, y);
            if c.hover.replace(new) != new {
                InvalidateRect(h, null(), 0);
            }
        }
        WM_MOUSEWHEEL => {
            let (width, b) = size(h);
            let step = if (w >> 16) as i16 > 0 { -1 } else { 1 };
            c.offset
                .set(grid(width, b, c.files.borrow().len(), c.offset.get() + step).2);
            c.hover.set(None);
            InvalidateRect(h, null(), 0);
        }
        WM_LBUTTONUP if y < HEADER => {
            if x >= size(h).0 - 40 {
                fold(i, &c)
            } else {
                menu(h, i, &c, None)
            }
        }
        WM_LBUTTONDBLCLK | WM_RBUTTONUP => {
            let file = hit(h, &c, x, y).and_then(|j| c.files.borrow().get(j).cloned());
            if msg == WM_RBUTTONUP {
                menu(h, i, &c, file)
            } else if let Some(p) = file {
                launch(h, &p);
            }
        }
        WM_DISPLAYCHANGE => position(i, true),
        WM_CLOSE => {
            ShowWindow(h, SW_HIDE);
        }
        _ => return DefWindowProcW(h, msg, w, l),
    }
    0
}
pub unsafe fn test_panel() -> bool {
    for i in 0..3 {
        let c = card(i);
        let h = c.hwnd.get();
        if h == 0 || IsWindowVisible(h) == 0 {
            return false;
        }
        UpdateWindow(h);
        let (width, b) = size(h);
        if width < 200 || b < 120 {
            return false;
        }
        fold(i, &c);
        if !c.fold.get() {
            return false;
        }
        fold(i, &c);
        if !c.files.borrow().is_empty() && hit(h, &c, 30, 64) != Some(0) {
            return false;
        }
    }
    hide();
    open();
    (0..3).all(|i| IsWindowVisible(card(i).hwnd.get()) != 0)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn scroll_limits() {
        assert_eq!(grid(390, 180, 63, 999), (4, 1, 15));
        assert_eq!(grid(390, 180, 0, -1), (4, 1, 0));
        assert_eq!(grid(390, 306, 12, 3), (4, 3, 0));
    }
    #[test]
    fn grouping() {
        assert_eq!(section("文件夹"), 1);
        assert_eq!(section("图片"), 2);
        assert_eq!(section("应用与快捷方式"), 0);
    }
}
