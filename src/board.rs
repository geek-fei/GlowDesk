use super::*;
use crate::storage::Store;
use std::{cell::RefCell, collections::HashMap, rc::Rc};

const HEADER: i32 = 44;
const ROW: i32 = 84;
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
    SetLayeredWindowAttributes(h, 0, 233, LWA_ALPHA);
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
        let rows = ((b - HEADER - 6) / 36).max(1);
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
    let row = if c.list.get() { 36 } else { ROW };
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
    let accent = [0xffc575, 0x73cdff, 0xc0e38f][i % 3];
    let locked = c.locked.get();
    let col = if locked { 0x67d8ff } else { accent };
    let lock_pen = CreatePen(PS_SOLID, s(2).max(1), col);
    let op = SelectObject(dc, lock_pen);
    let x = if locked { 17 } else { 21 };
    MoveToEx(dc, s(x), s(21), null_mut());
    LineTo(dc, s(x), s(16));
    LineTo(dc, s(x + 2), s(13));
    LineTo(dc, s(x + 6), s(13));
    LineTo(dc, s(x + 8), s(16));
    LineTo(dc, s(x + 8), s(if locked { 21 } else { 18 }));
    SelectObject(dc, op);
    DeleteObject(lock_pen);
    fill(14, 20, 28, 31, col);
    fill(20, 23, 22, 28, 0x403530);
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
        40,
        0,
        w - 82,
        HEADER,
        0xfaf5f2,
        &format!("{}   {}", c.name.borrow(), n),
        DT_SINGLELINE | DT_VCENTER,
    );
    text(w - 80, 0, w - 40, HEADER, 0xd3c9c2, "•••", center);
    let pen = CreatePen(PS_SOLID, s(2).max(1), 0xf8eee6);
    let before = SelectObject(dc, pen);
    let sign = if c.fold.get() { 1 } else { -1 };
    MoveToEx(dc, s(w - 27), s(22 - 3 * sign), null_mut());
    LineTo(dc, s(w - 20), s(22 + 3 * sign));
    LineTo(dc, s(w - 13), s(22 - 3 * sign));
    SelectObject(dc, before);
    DeleteObject(pen);
    SelectObject(dc, body);
    let row = if c.list.get() { 36 } else { ROW };
    if !c.fold.get() {
        let (cols, rows, start) = layout(c, w, b, n, c.offset.get());
        c.offset.set(start);
        if n == 0 {
            text(
                0,
                HEADER,
                w,
                b,
                0xd4c9bf,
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
                fill(x + 2, y, x + width - 2, y + row - 2, 0x584841);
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
                        x + width / 2 - 18
                    }),
                    s(y + if c.list.get() { 7 } else { 5 }),
                    icon,
                    s(if c.list.get() { 22 } else { 36 }),
                    s(if c.list.get() { 22 } else { 36 }),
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
                    x + 40,
                    y,
                    x + width - 8,
                    y + 36,
                    0xfffaf8,
                    label,
                    DT_SINGLELINE | DT_VCENTER,
                );
            } else {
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
        }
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
        WM_DROPFILES => dropped(i, w as HDROP),
        WM_SYSCOMMAND if c.locked.get() && matches!(w as u32 & 0xfff0, SC_MOVE | SC_SIZE) => {
            return 0
        }
        WM_MOVING => {
            align(i, &mut *(l as *mut RECT));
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
            let d = unit(h, 22);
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
unsafe fn align(index: usize, r: &mut RECT) {
    if !settings::guides() {
        clear_guides();
        return;
    }
    let h = card(index).hwnd.get();
    let gap = unit(h, 12);
    let mut best = [None::<(i32, i32, i32, i32)>; 2];
    for i in 0..count() {
        let other = card(i).hwnd.get();
        if i == index || IsWindowVisible(other) == 0 {
            continue;
        }
        let mut a = zeroed();
        GetWindowRect(other, &mut a);
        for (k, ((delta, pos), start, end)) in [
            (
                snap(r.left, r.right, a.left, a.right, gap),
                r.top.min(a.top),
                r.bottom.max(a.bottom),
            ),
            (
                snap(r.top, r.bottom, a.top, a.bottom, gap),
                r.left.min(a.left),
                r.right.max(a.right),
            ),
        ]
        .into_iter()
        .enumerate()
        {
            if delta.abs() <= unit(h, 8) && best[k].is_none_or(|s| delta.abs() < s.0.abs()) {
                best[k] = Some((delta, pos, start, end));
            }
        }
    }
    for (k, line) in best.into_iter().enumerate() {
        if let Some((delta, pos, start, end)) = line {
            if k == 0 {
                r.left += delta;
                r.right += delta
            } else {
                r.top += delta;
                r.bottom += delta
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
