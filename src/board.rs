use super::*;
use crate::storage::Store;
use std::{cell::RefCell, collections::HashMap, rc::Rc};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetCapture, ReleaseCapture, SetCapture, VK_ESCAPE,
};

const HEADER: i32 = 44;
const ROW: i32 = 74;
const LIST_ROW: i32 = 32;
const GRID_ICON: i32 = 30;
const LIST_ICON: i32 = 18;
const CLASS: &str = "GlowDesk.Tile";
#[derive(Default)]
struct Card {
    locked: Cell<bool>,
    slot: Cell<usize>,
    name: RefCell<String>,
    list: Cell<bool>,
    hwnd: Cell<HWND>,
    files: RefCell<Vec<PathBuf>>,
    icons: RefCell<HashMap<PathBuf, Icon>>,
    offset: Cell<i32>,
    fold: Cell<bool>,
    height: Cell<i32>,
    drag: RefCell<Option<(PathBuf, i32, i32)>>,
    dragging: Cell<bool>,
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
thread_local! {static CARDS:RefCell<Vec<Rc<Card>>>=const{RefCell::new(Vec::new())};}
fn count() -> usize {
    CARDS.with(|a| a.borrow().len())
}
fn card(i: usize) -> Rc<Card> {
    CARDS.with(|a| a.borrow()[i].clone())
}
fn append(name: String) -> Rc<Card> {
    let c = Rc::new(Card::default());
    c.slot.set(
        (0..64)
            .find(|s| !(0..count()).any(|i| card(i).slot.get() == *s))
            .unwrap(),
    );
    c.name.replace(name);
    CARDS.with(|a| a.borrow_mut().push(c.clone()));
    c
}
fn restore_cards() {
    let storage = Store::current().ok();
    for i in 0..64 {
        let saved = layout_file(i).and_then(|p| std::fs::read_to_string(p).ok());
        let actual = storage.as_ref().and_then(|st| st.items(i).ok());
        if saved.is_none() && actual.as_ref().is_none_or(|v| v.is_empty()) {
            continue;
        }
        let data = saved.unwrap_or_default();
        let mut lines = data.lines().skip(1);
        let c = append(lines.next().unwrap_or("我的桌面").into());
        c.slot.set(i);
        let view = lines.next().unwrap_or_default();
        c.list.set(view.starts_with("list"));
        c.locked.set(view.ends_with(":locked"));
        c.files.replace(
            lines
                .map(PathBuf::from)
                .filter(|p| p.is_absolute())
                .collect(),
        );
        if let (Some(st), Some(files)) = (&storage, actual) {
            sync(&c, st, files);
        }
    }
    if count() == 0 {
        append("我的桌面".into());
    }
}
pub unsafe fn add() {
    if count() == 0 {
        open();
    }
    if count() >= 64 {
        notice(0, "最多可创建 64 个格子");
        return;
    }
    for j in 0..count() {
        remember(j);
    }
    let i = count();
    append(format!("新格子 {}", i + 1));
    create(i);
    remember(i);
    ShowWindow(card(i).hwnd.get(), SW_SHOWNOACTIVATE);
}
pub fn title(i: usize) -> String {
    card(i).name.borrow().clone()
}
pub unsafe fn rename(i: usize, name: &str) {
    let c = card(i);
    c.name.replace(name.to_string());
    SetWindowTextW(c.hwnd.get(), wide(name).as_ptr());
    remember(i);
    InvalidateRect(c.hwnd.get(), null(), 0);
}
fn sync(c: &Card, st: &Store, files: Vec<PathBuf>) {
    let mut entries = c.files.borrow_mut();
    entries.retain(|p| !st.owns(c.slot.get(), p) || files.contains(p));
    for path in files {
        if !entries.contains(&path) {
            entries.push(path)
        }
    }
}
unsafe fn warn(h: HWND, text: &str) {
    if settings::smoke() {
        panic!("{text}")
    }
    notice(h, text);
}
unsafe fn accept(i: usize, paths: Vec<PathBuf>) {
    let c = card(i);
    let h = c.hwnd.get();
    let Ok(st) = Store::current() else {
        warn(h, "个人桌面不可用，未移动文件。");
        return;
    };
    let mut failures = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for p in paths {
        if !seen.insert(p.clone()) {
            continue;
        }
        match st.take(c.slot.get(), &p) {
            Ok(dest) => {
                for j in 0..count() {
                    let other = card(j);
                    let had = other.files.borrow().contains(&p);
                    if had {
                        other.files.borrow_mut().retain(|old| old != &p);
                        other.icons.borrow_mut().remove(&p);
                        remember(j);
                        InvalidateRect(other.hwnd.get(), null(), 0);
                    }
                }
                c.files.borrow_mut().push(dest);
            }
            Err(e) => failures.push(format!("{} — {e}", p.display())),
        }
    }
    remember(i);
    InvalidateRect(h, null(), 0);
    if !failures.is_empty() {
        warn(
            h,
            &format!(
                "有 {} 项未移入，原文件保留。\n{}",
                failures.len(),
                failures
                    .iter()
                    .take(4)
                    .cloned()
                    .collect::<Vec<_>>()
                    .join("\n")
            ),
        )
    }
}
unsafe fn dropped(i: usize, drop: HDROP) {
    let mut paths = Vec::new();
    for j in 0..DragQueryFileW(drop, u32::MAX, null_mut(), 0) {
        let n = DragQueryFileW(drop, j, null_mut(), 0);
        let mut buf = vec![0; n as usize + 1];
        if DragQueryFileW(drop, j, buf.as_mut_ptr(), n + 1) > 0 {
            paths.push(PathBuf::from(OsString::from_wide(&buf[..n as usize])));
        }
    }
    DragFinish(drop);
    accept(i, paths);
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
        return Some(
            std::env::temp_dir()
                .join(format!("GlowDesk-Smoke-{}", std::process::id()))
                .join(format!("manual-{i}.txt")),
        );
    }
    std::env::var_os("LOCALAPPDATA").map(|p| {
        PathBuf::from(p)
            .join("GlowDesk")
            .join(format!("manual-{i}.txt"))
    })
}
unsafe fn remember(i: usize) {
    let c = card(i);
    let h = c.hwnd.get();
    if h == 0 {
        return;
    }
    if let Some(path) = layout_file(c.slot.get()) {
        let mut r = zeroed();
        GetWindowRect(h, &mut r);
        let _ = std::fs::create_dir_all(path.parent().unwrap());
        let mut data = format!(
            "{} {} {} {} {}\n{}\n{}\n",
            r.left,
            r.top,
            r.right - r.left,
            c.height.get(),
            c.fold.get() as i32,
            c.name.borrow(),
            match (c.list.get(), c.locked.get()) {
                (true, true) => "list:locked",
                (true, false) => "list",
                (false, true) => "grid:locked",
                _ => "grid",
            }
        );
        for p in c.files.borrow().iter() {
            data.push_str(&p.to_string_lossy());
            data.push('\n');
        }
        let tmp = path.with_extension("tmp");
        if std::fs::write(&tmp, data)
            .and_then(|_| std::fs::rename(tmp, path))
            .is_err()
        {
            notice(h, "格子配置保存失败，请检查本地应用数据目录。");
        }
    }
}
unsafe fn position(i: usize, restore: bool) {
    let c = card(i);
    let h = c.hwnd.get();
    let a = work_area();
    let gap = unit(h, 12);
    let w = unit(h, 390).min(a.right - a.left - 2 * gap);
    let height = unit(h, 370)
        .min((a.bottom - a.top - 3 * gap) / 2)
        .max(unit(h, 140));
    let columns = ((a.right - a.left - gap) / (w + gap)).max(1);
    let col = (i as i32 / 2) % columns;
    let row = i as i32 % 2;
    let shift = (i as i32 / (columns * 2)) * unit(h, 18);
    let mut dims = [
        a.right - gap - w - col * (w + gap) - shift,
        a.top + gap + row * (height + gap) + shift,
        w,
        height,
        0,
    ];
    if restore {
        if let Some(data) = layout_file(c.slot.get()).and_then(|p| std::fs::read_to_string(p).ok())
        {
            let v: Vec<i32> = data
                .lines()
                .next()
                .unwrap_or("")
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
    for i in 0..count() {
        if card(i).locked.get() {
            continue;
        }
        position(i, false);
        remember(i);
    }
}
pub unsafe fn hide() {
    for i in 0..count() {
        let h = card(i).hwnd.get();
        if h != 0 {
            ShowWindow(h, SW_HIDE);
            card(i).icons.borrow_mut().clear();
        }
    }
}
pub unsafe fn refresh() {
    let mut mouse = zeroed();
    GetCursorPos(&mut mouse);
    for i in 0..count() {
        let c = card(i);
        let h = c.hwnd.get();
        if h != 0 && c.hover.get().is_some() && WindowFromPoint(mouse) != h {
            c.hover.set(None);
            InvalidateRect(h, null(), 0);
        }
    }
}
pub unsafe fn open() {
    show(true)
}
unsafe fn create(i: usize) {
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
    let title = &title(i);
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
        return;
    }
    DragAcceptFiles(h, 1);
    SetWindowLongPtrW(h, GWLP_USERDATA, (i + 1) as isize);
    card(i).hwnd.set(h);
    SetLayeredWindowAttributes(h, 0, theme::board_palette().alpha, LWA_ALPHA);
    position(i, true);
}
pub unsafe fn show(raise: bool) {
    if count() == 0 {
        restore_cards();
        for i in 0..count() {
            create(i);
        }
    }

    for i in 0..count() {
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
fn layout(c: &Card, w: i32, b: i32, n: usize, requested: i32) -> (i32, i32, i32) {
    if c.list.get() {
        let rows = ((b - HEADER - 6) / LIST_ROW).max(1);
        return (1, rows, requested.clamp(0, (n as i32 - rows).max(0)));
    }
    grid(w, b, n, requested)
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
    let row = if c.list.get() { LIST_ROW } else { ROW };
    let n = c.files.borrow().len();
    let (cols, rows, start) = layout(c, w, b, n, c.offset.get());
    if x < 8 || x >= w - 8 || y < HEADER + 4 || y >= HEADER + 4 + rows * row {
        return None;
    }
    let idx = ((start + (y - HEADER - 4) / row) * cols + (x - 8) * cols / (w - 16)) as usize;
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
pub unsafe fn recolor() {
    for i in 0..count() {
        let h = card(i).hwnd.get();
        if h != 0 {
            SetLayeredWindowAttributes(h, 0, theme::board_palette().alpha, LWA_ALPHA);
            InvalidateRect(h, null(), 0);
        }
    }
}
unsafe fn paint(h: HWND, c: &Card) {
    let colors = theme::board_palette();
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
    let rounded = |x, y, right, bottom, radius, color| {
        let brush = CreateSolidBrush(color);
        let prev = SelectObject(dc, brush);
        let pen = SelectObject(dc, GetStockObject(NULL_PEN));
        RoundRect(
            dc,
            s(x),
            s(y),
            s(right) + 1,
            s(bottom) + 1,
            s(radius * 2),
            s(radius * 2),
        );
        SelectObject(dc, pen);
        SelectObject(dc, prev);
        DeleteObject(brush);
    };
    // The window region clips the outer corners. Fill to its edges.
    fill(0, 0, w + 2, b + 2, colors.surface);
    fill(
        0,
        0,
        w + 2,
        if c.fold.get() { b + 2 } else { HEADER },
        colors.header,
    );
    // Keep the hit target wide while drawing a small outline lock.
    let locked = c.locked.get();
    let col = if locked { colors.accent } else { colors.muted };
    let pen = CreatePen(PS_SOLID, s(1).max(1), col);
    let old_pen = SelectObject(dc, pen);
    let old_fill = SelectObject(dc, GetStockObject(NULL_BRUSH));
    let x = if locked { 17 } else { 21 };
    RoundRect(dc, s(x), s(14), s(x + 8), s(25), s(8), s(8));
    SelectObject(dc, old_fill);
    SelectObject(dc, old_pen);
    DeleteObject(pen);
    fill(14, 19, 30, 25, colors.header);
    rounded(15, 19, 27, 29, 3, col);
    rounded(16, 20, 26, 28, 2, colors.header);
    rounded(20, 22, 22, 26, 1, col);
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
    let head = font(14, 500);
    let body = font(12, 400);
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
    let badge = if n > 99 { 42 } else { 32 };
    let end = w - 86 - badge;
    text(
        40,
        0,
        end - 5,
        HEADER,
        colors.text,
        &c.name.borrow(),
        DT_SINGLELINE | DT_VCENTER,
    );
    rounded(end, 11, end + badge, 33, 11, colors.hover);
    SelectObject(dc, body);
    text(
        end,
        0,
        end + badge,
        HEADER,
        colors.text,
        &n.to_string(),
        center,
    );
    SelectObject(dc, head);
    for dx in [-5, 0, 5] {
        rounded(w - 61 + dx, 21, w - 59 + dx, 23, 1, colors.muted);
    }
    let pen = CreatePen(PS_SOLID, s(2).max(1), colors.muted);
    let before = SelectObject(dc, pen);
    let sign = if c.fold.get() { 1 } else { -1 };
    MoveToEx(dc, s(w - 25), s(22 - 3 * sign), null_mut());
    LineTo(dc, s(w - 20), s(22 + 3 * sign));
    LineTo(dc, s(w - 15), s(22 - 3 * sign));
    SelectObject(dc, before);
    DeleteObject(pen);
    SelectObject(dc, body);
    let row = if c.list.get() { LIST_ROW } else { ROW };
    if !c.fold.get() {
        let (cols, rows, start) = layout(c, w, b, n, c.offset.get());
        c.offset.set(start);
        if n == 0 {
            text(
                0,
                HEADER,
                w,
                b,
                colors.muted,
                "拖入个人桌面项目以移动收纳",
                center,
            );
        }
        let first = (start * cols) as usize;
        for (k, p) in files
            .iter()
            .skip(first)
            .take((cols * rows) as usize)
            .enumerate()
        {
            let x = 8 + (k as i32 % cols) * (w - 16) / cols;
            let y = HEADER + 4 + (k as i32 / cols) * row;
            let width = (w - 16) / cols;
            if c.hover.get() == Some(k + first) {
                rounded(x + 2, y, x + width - 2, y + row - 2, 10, colors.hover);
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
                    s(if c.list.get() {
                        x + 8
                    } else {
                        x + (width - GRID_ICON) / 2
                    }),
                    s(y + if c.list.get() {
                        (LIST_ROW - LIST_ICON) / 2
                    } else {
                        4
                    }),
                    icon,
                    s(if c.list.get() { LIST_ICON } else { GRID_ICON }),
                    s(if c.list.get() { LIST_ICON } else { GRID_ICON }),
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
            if c.list.get() {
                text(
                    x + 34,
                    y,
                    x + width - 8,
                    y + LIST_ROW,
                    colors.text,
                    label,
                    DT_SINGLELINE | DT_VCENTER,
                );
            } else {
                text(
                    x + 3,
                    y + GRID_ICON + 8,
                    x + width - 3,
                    y + ROW - 2,
                    colors.text,
                    label,
                    DT_CENTER | DT_WORDBREAK | DT_EDITCONTROL,
                );
            }
        }
        let total = (n as i32 + cols - 1) / cols;
        if total > rows {
            let track = b - HEADER - 12;
            let thumb = (track * rows / total).max(12);
            let y = HEADER + 6 + (track - thumb) * start / (total - rows);
            fill(w - 5, y, w - 2, y + thumb, colors.accent);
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
        if let Ok(st) = Store::current() {
            if st.owns(c.slot.get(), p) {
                item(m, 12, "移回桌面", 0);
            } else {
                if p.parent() == Some(st.desktop()) {
                    item(m, 15, "将旧入口的原文件移入格子", 0);
                }
                item(m, 12, "移除旧入口（原文件不变）", 0);
            }
        }
        item(m, 2, "在资源管理器中定位", 0);
        item(m, 0, "", MF_SEPARATOR);
    }
    item(m, 7, "添加新格子", 0);
    item(m, 8, "重命名", 0);
    item(
        m,
        9,
        if c.list.get() {
            "切换到图标视图"
        } else {
            "切换到列表视图"
        },
        0,
    );
    item(m, 0, "", MF_SEPARATOR);
    item(m, 3, if c.fold.get() { "展开" } else { "收起" }, 0);
    item(m, 4, "刷新全部格子", 0);
    item(m, 5, "隐藏此格子", 0);
    item(m, 6, "重置格子布局", 0);
    item(m, 0, "", MF_SEPARATOR);
    item(m, 10, "设置…", 0);
    item(m, 11, "检测更新", 0);
    item(m, 0, "", MF_SEPARATOR);
    item(
        m,
        13,
        if c.locked.get() {
            "解锁格子"
        } else {
            "锁定格子"
        },
        0,
    );
    item(m, 14, "解散格子…", 0);
    let mut pt = zeroed();
    GetCursorPos(&mut pt);
    let id = TrackPopupMenu(m, TPM_RETURNCMD | TPM_RIGHTBUTTON, pt.x, pt.y, 0, h, null());
    DestroyMenu(m);
    match id {
        13 => toggle_lock(i),
        14 => {
            if panel::editing() {
                notice(h, "请先结束重命名。");
                return;
            }
            let prompt = format!(
                "解散「{}」？共 {} 项。收纳的文件将移回桌面，同名文件自动编号。旧版快捷入口将移除，原文件保留原位。{}",
                title(i),
                c.files.borrow().len(),
                if count() == 1 {
                    "最后一个格子将重置为「我的桌面」。"
                } else {
                    ""
                }
            );
            if MessageBoxW(
                h,
                wide(&prompt).as_ptr(),
                wide("解散格子").as_ptr(),
                MB_YESNO | MB_DEFBUTTON2 | MB_ICONQUESTION,
            ) == IDYES
            {
                dissolve(i);
            }
        }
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
            for j in 0..count() {
                if let Ok(st) = Store::current() {
                    let other = card(j);
                    if let Ok(files) = st.items(other.slot.get()) {
                        sync(&other, &st, files);
                    }
                }
                card(j).icons.borrow_mut().clear();
                InvalidateRect(card(j).hwnd.get(), null(), 0);
            }
        }
        5 => {
            ShowWindow(h, SW_HIDE);
        }
        6 => reset(),
        7 => add(),
        8 => panel::rename(i),
        9 => {
            c.list.set(!c.list.get());
            c.offset.set(0);
            remember(i);
            InvalidateRect(h, null(), 0);
        }
        10 => panel::open(),
        11 => update::check(),
        15 => {
            if let Some(p) = file {
                accept(i, vec![p])
            }
        }
        12 => {
            if let Some(p) = file {
                remove_item(h, i, c, p);
            }
        }
        _ => {}
    }
}
unsafe fn remove_item(h: HWND, i: usize, c: &Card, p: PathBuf) {
    let Ok(st) = Store::current() else {
        warn(h, "无法访问个人桌面");
        return;
    };
    if st.owns(c.slot.get(), &p) {
        if let Err(e) = st.restore(c.slot.get(), &p) {
            warn(h, &format!("未能移回桌面，已保留格子项目。\n{e}"));
            return;
        }
    }
    c.files.borrow_mut().retain(|f| f != &p);
    c.icons.borrow_mut().remove(&p);
    remember(i);
    InvalidateRect(h, null(), 0);
}

unsafe fn over_desktop(h: HWND, l: isize) -> bool {
    let mut pt = POINT {
        x: l as i16 as i32,
        y: (l >> 16) as i16 as i32,
    };
    if ClientToScreen(h, &mut pt) == 0 {
        return false;
    }
    let root = GetAncestor(WindowFromPoint(pt), GA_ROOT);
    let mut name = [0u16; 64];
    let n = GetClassNameW(root, name.as_mut_ptr(), 64);
    matches!(
        String::from_utf16_lossy(&name[..n as usize]).as_str(),
        "Progman" | "WorkerW"
    )
}

unsafe fn end_drag(h: HWND, c: &Card) -> Option<PathBuf> {
    let (path, _, _) = c.drag.take()?;
    let active = c.dragging.replace(false);
    let captured = GetCapture() == h;
    if captured {
        ReleaseCapture();
    }
    SetCursor(LoadCursorW(0, IDC_ARROW));
    c.hover.set(None);
    InvalidateRect(h, null(), 0);
    (active && captured).then_some(path)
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
        WM_PAINT => paint(h, &c),
        WM_DROPFILES => dropped(i, w as HDROP),
        WM_SYSCOMMAND if c.locked.get() && matches!(w as u32 & 0xfff0, SC_MOVE | SC_SIZE) => {
            return 0
        }
        WM_MOVING | WM_SIZING if !c.locked.get() => {
            let edge = if msg == WM_MOVING { 0 } else { w as u32 };
            align(i, &mut *(l as *mut RECT), edge);
            return 1;
        }
        WM_ERASEBKGND => return 1,
        WM_NCHITTEST => {
            let mut p = POINT {
                x: l as i16 as i32,
                y: (l >> 16) as i16 as i32,
            };
            ScreenToClient(h, &mut p);
            let (x, y) = (scale(p.x), scale(p.y));
            let (width, b) = size(h);
            if c.locked.get() || (y < HEADER && (x < 40 || x >= width - 82)) {
                return HTCLIENT as isize;
            }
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
            let d = unit(h, 30);
            SetWindowRgn(
                h,
                CreateRoundRectRgn(0, 0, r.right + 1, r.bottom + 1, d, d),
                1,
            );
            InvalidateRect(h, null(), 0);
        }
        WM_EXITSIZEMOVE => {
            clear_guides();
            remember(i);
        }
        WM_NCLBUTTONDBLCLK if w == HTCAPTION as usize => fold(i, &c),
        WM_NCRBUTTONUP => menu(h, i, &c, None),
        WM_LBUTTONDOWN => {
            let file = hit(h, &c, x, y).and_then(|j| c.files.borrow().get(j).cloned());
            if let Some(p) = file {
                if Store::current().is_ok_and(|st| st.owns(c.slot.get(), &p)) {
                    // The tile normally uses WS_EX_NOACTIVATE. Full mouse capture
                    // outside its bounds requires a foreground window.
                    SetForegroundWindow(h);
                    SetCapture(h);
                    if GetCapture() == h {
                        c.drag.replace(Some((p, x, y)));
                    }
                }
            }
        }
        WM_CAPTURECHANGED | WM_CANCELMODE | WM_KILLFOCUS => {
            clear_guides();
            end_drag(h, &c);
        }
        WM_KEYDOWN if w == VK_ESCAPE as usize => {
            end_drag(h, &c);
        }
        WM_MOUSEMOVE if c.drag.borrow().is_some() => {
            let moved = c
                .drag
                .borrow()
                .as_ref()
                .is_some_and(|(_, sx, sy)| (x - sx).abs() >= 4 || (y - sy).abs() >= 4);
            if moved || c.dragging.get() {
                c.dragging.set(true);
                SetCursor(LoadCursorW(
                    0,
                    if over_desktop(h, l) {
                        IDC_SIZEALL
                    } else {
                        IDC_NO
                    },
                ));
            }
        }
        WM_LBUTTONUP if c.drag.borrow().is_some() => {
            let desktop = over_desktop(h, l);
            if let Some(p) = end_drag(h, &c) {
                if desktop {
                    remove_item(h, i, &c, p);
                }
            }
        }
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
                .set(layout(&c, width, b, c.files.borrow().len(), c.offset.get() + step).2);
            c.hover.set(None);
            InvalidateRect(h, null(), 0);
        }
        WM_LBUTTONUP if y < HEADER => {
            if x < 40 {
                toggle_lock(i)
            } else if x >= size(h).0 - 40 {
                fold(i, &c)
            } else if x >= size(h).0 - 82 {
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
    assert_eq!(count(), 1);
    assert!(card(0).files.borrow().is_empty());
    assert_eq!(title(0), "我的桌面");
    add();
    rename(1, "测试格子");
    assert_eq!(title(1), "测试格子");
    let st = Store::current().unwrap();
    std::fs::create_dir_all(st.desktop()).unwrap();
    let path = st.desktop().join("测试文件.txt");
    std::fs::write(&path, "first").unwrap();
    use windows_sys::Win32::System::Memory::*;
    let mut utf16 = path16(&path);
    utf16.extend(path16(&path));
    utf16.push(0);
    let header = std::mem::size_of::<DROPFILES>();
    let mem = GlobalAlloc(GMEM_MOVEABLE, header + 2 * utf16.len());
    let ptr = GlobalLock(mem).cast::<u8>();
    assert!(!ptr.is_null());
    ptr.cast::<DROPFILES>().write(DROPFILES {
        pFiles: header as u32,
        fWide: 1,
        ..zeroed()
    });
    std::ptr::copy_nonoverlapping(utf16.as_ptr(), ptr.add(header).cast(), utf16.len());
    GlobalUnlock(mem);
    SendMessageW(card(1).hwnd.get(), WM_DROPFILES, mem as usize, 0);

    assert_eq!(card(1).files.borrow().len(), 1);
    card(1).list.set(true);

    for i in 0..count() {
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
    let h = card(0).hwnd.get();
    let mut rect = zeroed();
    GetWindowRect(h, &mut rect);
    let mut proposed = rect;
    proposed.top = rect.bottom + unit(h, 12);
    proposed.bottom = proposed.top + unit(h, 180);
    proposed.right = rect.left + unit(h, 400);
    proposed.left += unit(h, 4);
    let fixed = proposed.right;
    let h1 = card(1).hwnd.get();
    SendMessageW(
        h1,
        WM_SIZING,
        WMSZ_LEFT as usize,
        (&mut proposed as *mut RECT) as isize,
    );
    assert_eq!(proposed.left, rect.left);
    assert_eq!(proposed.right, fixed);
    assert_ne!(IsWindowVisible(LINES.get()[0]), 0);
    proposed.left = rect.left - unit(h, 30);
    proposed.right = rect.right - unit(h, 3);
    SendMessageW(
        h1,
        WM_SIZING,
        WMSZ_RIGHT as usize,
        (&mut proposed as *mut RECT) as isize,
    );
    assert_eq!(proposed.right, rect.right);
    assert_eq!(proposed.left, rect.left - unit(h, 30));
    SendMessageW(h1, WM_EXITSIZEMOVE, 0, 0);
    assert_eq!(IsWindowVisible(LINES.get()[0]), 0);
    let xy = (((rect.top + unit(h, 20)) as u16 as isize) << 16)
        | ((rect.left + unit(h, 90)) as u16 as isize);
    assert_eq!(SendMessageW(h, WM_NCHITTEST, 0, xy), HTCAPTION as isize);
    SendMessageW(
        h,
        WM_LBUTTONUP,
        0,
        ((unit(h, 21) as isize) << 16) | unit(h, 21) as isize,
    );
    assert!(card(0).locked.get());
    assert_eq!(SendMessageW(h, WM_NCHITTEST, 0, xy), HTCLIENT as isize);
    for j in 0..count() {
        remember(j);
        DestroyWindow(card(j).hwnd.get());
    }
    CARDS.with(|cards| cards.borrow_mut().clear());
    open();
    assert!(card(0).locked.get());
    assert!(card(1).list.get());
    assert!(!path.exists());
    assert_eq!(
        std::fs::read_to_string(&card(1).files.borrow()[0]).unwrap(),
        "first"
    );
    std::fs::write(&path, "second").unwrap();
    dissolve(0);
    assert_eq!(title(0), "测试格子");
    let c = card(0);
    let h = c.hwnd.get();
    let point = ((unit(h, 64) as isize) << 16) | unit(h, 30) as isize;
    SendMessageW(h, WM_LBUTTONDOWN, 1, point);
    assert!(c.drag.borrow().is_some());
    SendMessageW(h, WM_MOUSEMOVE, 1, point + unit(h, 12) as isize);
    assert!(c.dragging.get());
    SendMessageW(h, WM_KEYDOWN, VK_ESCAPE as usize, 0);
    assert!(c.drag.borrow().is_none());
    assert_eq!(c.files.borrow().len(), 1);
    SendMessageW(h, WM_LBUTTONDOWN, 1, point);
    SendMessageW(h, WM_MOUSEMOVE, 1, point + unit(h, 12) as isize);
    let p = end_drag(h, &c).unwrap();
    remove_item(h, 0, &c, p);
    assert!(c.files.borrow().is_empty());
    dissolve(0);
    assert_eq!(title(0), "我的桌面");
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "second");
    let restored = st.desktop().join("测试文件 (2).txt");
    assert_eq!(std::fs::read_to_string(&restored).unwrap(), "first");
    std::fs::remove_file(path).unwrap();
    std::fs::remove_file(restored).unwrap();
    st.cleanup_test();
    hide();
    open();
    if let Some(p) = layout_file(0) {
        let _ = std::fs::remove_dir(p.parent().unwrap());
    }
    (0..count()).all(|i| IsWindowVisible(card(i).hwnd.get()) != 0)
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
    fn list_bounds() {
        let c = Card::default();
        c.list.set(true);
        assert_eq!(layout(&c, 390, 200, 30, 33), (1, 4, 26));
    }
}
thread_local! {static LINES:Cell<[HWND;2]>=const{Cell::new([0,0])};}
unsafe fn clear_guides() {
    for l in LINES.get() {
        if l != 0 {
            ShowWindow(l, SW_HIDE);
        }
    }
}
unsafe fn guide(axis: usize, pos: i32, start: i32, end: i32) {
    let mut lines = LINES.get();
    if lines[axis] == 0 {
        let name = wide("GlowDesk.Guide");
        let wc = WNDCLASSW {
            lpfnWndProc: Some(DefWindowProcW),
            lpszClassName: name.as_ptr(),
            hInstance: GetModuleHandleW(null()),
            hbrBackground: CreateSolidBrush(0xf4b93c),
            ..zeroed()
        };
        if RegisterClassW(&wc) == 0 {
            DeleteObject(wc.hbrBackground);
        }
        lines[axis] = CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT | WS_EX_LAYERED,
            name.as_ptr(),
            null(),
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
        SetLayeredWindowAttributes(lines[axis], 0, 205, LWA_ALPHA);
        LINES.set(lines);
    }
    let (x, y, w, h) = if axis == 0 {
        (pos, start, 2, end - start)
    } else {
        (start, pos, end - start, 2)
    };
    SetWindowPos(
        lines[axis],
        HWND_TOPMOST,
        x,
        y,
        w,
        h,
        SWP_NOACTIVATE | SWP_SHOWWINDOW,
    );
}
fn snap(lo: i32, hi: i32, a: i32, b: i32, gap: i32) -> (i32, i32) {
    [
        (a - lo, a),
        (b - hi, b),
        (a - gap - hi, a - gap),
        (b + gap - lo, b + gap),
    ]
    .into_iter()
    .min_by_key(|t| t.0.abs())
    .unwrap()
}
#[derive(Clone, Copy, PartialEq, Debug)]
enum Adjust {
    Move,
    Start,
    End,
    Fixed,
}
fn sides(edge: u32) -> [Adjust; 2] {
    use Adjust::*;
    match edge {
        0 => [Move, Move],
        WMSZ_LEFT => [Start, Fixed],
        WMSZ_RIGHT => [End, Fixed],
        WMSZ_TOP => [Fixed, Start],
        WMSZ_BOTTOM => [Fixed, End],
        WMSZ_TOPLEFT => [Start, Start],
        WMSZ_TOPRIGHT => [End, Start],
        WMSZ_BOTTOMLEFT => [Start, End],
        WMSZ_BOTTOMRIGHT => [End, End],
        _ => [Fixed, Fixed],
    }
}
fn candidate(
    mode: Adjust,
    (lo, hi): (i32, i32),
    (a, b): (i32, i32),
    gap: i32,
    min: i32,
) -> Option<(i32, i32)> {
    match mode {
        Adjust::Move => Some(snap(lo, hi, a, b, gap)),
        Adjust::Start => [a, b + gap]
            .into_iter()
            .filter(|pos| hi - pos >= min)
            .map(|pos| (pos - lo, pos))
            .min_by_key(|v| v.0.abs()),
        Adjust::End => [b, a - gap]
            .into_iter()
            .filter(|pos| pos - lo >= min)
            .map(|pos| (pos - hi, pos))
            .min_by_key(|v| v.0.abs()),
        Adjust::Fixed => None,
    }
}
fn shift(mode: Adjust, lo: &mut i32, hi: &mut i32, delta: i32) {
    if matches!(mode, Adjust::Start | Adjust::Move) {
        *lo += delta;
    }
    if matches!(mode, Adjust::End | Adjust::Move) {
        *hi += delta;
    }
}
unsafe fn align(index: usize, r: &mut RECT, edge: u32) {
    if !settings::guides() {
        clear_guides();
        return;
    }
    let h = card(index).hwnd.get();
    let gap = unit(h, 12);
    let threshold = unit(h, 8);
    let modes = sides(edge);
    let mut best = [None::<(i32, i32, i32, i32)>; 2];
    for i in 0..count() {
        let other = card(i).hwnd.get();
        if i == index || IsWindowVisible(other) == 0 {
            continue;
        }
        let mut a = zeroed();
        if GetWindowRect(other, &mut a) == 0 {
            continue;
        }
        for (k, (range, target, min, start, end)) in [
            (
                (r.left, r.right),
                (a.left, a.right),
                254,
                r.top.min(a.top),
                r.bottom.max(a.bottom),
            ),
            (
                (r.top, r.bottom),
                (a.top, a.bottom),
                134,
                r.left.min(a.left),
                r.right.max(a.right),
            ),
        ]
        .into_iter()
        .enumerate()
        {
            let Some((delta, pos)) = candidate(modes[k], range, target, gap, unit(h, min)) else {
                continue;
            };
            if delta.abs() > threshold {
                continue;
            }
            if let Some((prev, p, from, to)) = best[k] {
                if p == pos {
                    best[k] = Some((delta, pos, from.min(start), to.max(end)));
                    continue;
                }
                if prev.abs() <= delta.abs() {
                    continue;
                }
            }
            best[k] = Some((delta, pos, start, end));
        }
    }
    for (k, line) in best.into_iter().enumerate() {
        if let Some((delta, pos, start, end)) = line {
            if k == 0 {
                shift(modes[k], &mut r.left, &mut r.right, delta);
            } else {
                shift(modes[k], &mut r.top, &mut r.bottom, delta);
            }
            guide(k, pos, start, end);
        } else if LINES.get()[k] != 0 {
            ShowWindow(LINES.get()[k], SW_HIDE);
        }
    }
}
#[test]
fn align_edges() {
    assert_eq!(snap(9, 59, 10, 120, 12), (1, 10));
    assert_eq!(snap(134, 200, 10, 120, 12), (-2, 132));
    for (edge, bounds) in [(WMSZ_LEFT, (103, 420)), (WMSZ_RIGHT, (100, 416))] {
        let modes = sides(edge);
        assert_eq!(modes[1], Adjust::Fixed);
        let (delta, _) = candidate(modes[0], bounds, (100, 420), 12, 254).unwrap();
        let (mut l, mut r) = bounds;
        shift(modes[0], &mut l, &mut r, delta);
        assert_eq!((l, r), (100, 420));
    }
    assert_eq!(sides(WMSZ_BOTTOMRIGHT), [Adjust::End, Adjust::End]);
    assert_eq!(
        candidate(Adjust::Start, (100, 355), (105, 400), 12, 254),
        None
    );
    assert_eq!(
        candidate(Adjust::End, (20, 410), (425, 730), 12, 254),
        Some((3, 413))
    );
}

unsafe fn toggle_lock(i: usize) {
    let c = card(i);
    c.locked.set(!c.locked.get());
    remember(i);
    InvalidateRect(c.hwnd.get(), null(), 0);
}
unsafe fn return_contents(i: usize) -> bool {
    let c = card(i);
    let slot = c.slot.get();
    let h = c.hwnd.get();
    let result = (|| -> std::io::Result<()> {
        let st = Store::current()?;
        let files = st.items(slot)?;
        sync(&c, &st, files.clone());
        for p in files {
            st.restore(slot, &p)?;
            c.files.borrow_mut().retain(|item| item != &p);
            c.icons.borrow_mut().remove(&p);
        }
        st.finish(slot)
    })();
    remember(i);
    InvalidateRect(h, null(), 0);
    if let Err(e) = result {
        warn(
            h,
            &format!("还原中断，格子已保留。已经还原的项目在桌面，剩余项目请关闭占用后重试。\n{e}"),
        );
        return false;
    }
    true
}
pub unsafe fn restore_all() {
    let h = settings::ROOT.get();
    if MessageBoxW(
        h,
        wide("将所有格子中实际收纳的文件移回个人桌面？同名文件自动编号，保留格子和旧版入口。")
            .as_ptr(),
        wide("全部还原到桌面").as_ptr(),
        MB_YESNO | MB_ICONQUESTION | MB_DEFBUTTON2,
    ) != IDYES
    {
        return;
    }
    open();
    for i in 0..count() {
        if !return_contents(i) {
            return;
        }
    }
    notice(h, "已将格子中收纳的文件移回个人桌面。");
}
unsafe fn dissolve(i: usize) {
    let c = card(i);
    if !return_contents(i) {
        return;
    }
    if let Some(p) = layout_file(c.slot.get()) {
        if let Err(e) = std::fs::remove_file(p) {
            if e.kind() != std::io::ErrorKind::NotFound {
                notice(c.hwnd.get(), "无法清除配置，已取消解散。");
                return;
            }
        }
    }
    DestroyWindow(c.hwnd.get());
    CARDS.with(|v| v.borrow_mut().remove(i));
    for j in i..count() {
        SetWindowLongPtrW(card(j).hwnd.get(), GWLP_USERDATA, (j + 1) as isize);
    }
    if count() == 0 {
        open();
    }
}
