use super::*;
use crate::storage::Store;
use std::{cell::RefCell, collections::HashMap, rc::Rc};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetCapture, ReleaseCapture, SetCapture, VK_ESCAPE,
};

mod filter;
use filter::visible;
pub mod desktop_menu;
pub mod organizer;
use organizer::*;
const HEADER: i32 = 44;
const ROW: i32 = 122;
const TOP: i32 = HEADER + 4;
const BOTTOM_PAD: i32 = 10;
const GUTTER: i32 = 16;
const LIST_ROW: i32 = 32;
const GRID_ICON: i32 = 54;
const TILE: i32 = GRID_ICON + 12;
const LIST_ICON: i32 = 20;
const CLASS: &str = "GlowDesk.Tile";
#[derive(Default)]
struct Card {
    locked: Cell<bool>,
    source: RefCell<Option<PathBuf>>,
    filter: Cell<usize>,
    slot: Cell<usize>,
    name: RefCell<String>,
    list: Cell<bool>,
    hwnd: Cell<HWND>,
    files: RefCell<Vec<PathBuf>>,
    icons: RefCell<HashMap<PathBuf, Icon>>,
    offset: Cell<i32>,
    thumb_drag: Cell<Option<i32>>,
    fold: Cell<bool>,
    height: Cell<i32>,
    drag: RefCell<Option<(PathBuf, i32, i32)>>,
    dragging: Cell<bool>,
    hover: Cell<Option<usize>>,
    inside: Cell<bool>,
    grips: Cell<bool>,
    preview: Cell<bool>,
    entered: Cell<Option<Instant>>,
    motion: Cell<Option<(Instant, i32, i32)>>,
    origin: Cell<Option<(POINT, RECT)>>,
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
        let c = append(lines.next().unwrap_or("我的文件").into());
        c.slot.set(i);
        let view = lines.next().unwrap_or_default();
        if let Some(source) = view.split_once('|').map(|v| v.1) {
            c.source.replace(Some(source.into()));
        }
        let view = view.split('|').next().unwrap();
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
    if count() == 0 && !option(DEFAULT_DISMISSED) {
        append("我的文件".into());
    }
}
pub unsafe fn add() {
    load_cards();
    if count() >= 64 {
        notice(0, "最多可创建 64 个格子");
        return;
    }
    for j in 0..count() {
        remember(j);
    }
    let i = count();
    append("新建格子".into());
    create(i, Placement::New);
    remember(i);
    show_card(i, false);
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
    if c.source.borrow().is_some() {
        reload(c);
        return;
    }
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
    if c.source.borrow().is_some() {
        notice(h, "映射格子为只读，请在原文件夹中管理文件。");
        return;
    }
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
// Reference artwork is measured in pixels at 125% Windows scaling.
const DESIGN_DPI: i32 = 120;
unsafe fn unit(h: HWND, n: i32) -> i32 {
    (n * GetDpiForWindow(h) as i32 + n.signum() * DESIGN_DPI / 2) / DESIGN_DPI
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
        if let Some(source) = c.source.borrow().as_ref() {
            data.pop();
            data.push('|');
            data.push_str(&source.to_string_lossy());
            data.push('\n');
        }
        if c.source.borrow().is_none() {
            for p in c.files.borrow().iter() {
                data.push_str(&p.to_string_lossy());
                data.push('\n');
            }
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
fn next_origin(area: RECT, w: i32, h: i32, gap: i32, occupied: &[RECT]) -> (i32, i32) {
    let right = area.right - gap - w;
    let top = area.top + gap;
    let fits = |x: i32, y: i32| {
        x >= area.left
            && x + w <= area.right
            && y >= area.top
            && y + h <= area.bottom - gap
            && occupied.iter().all(|r| {
                x + w + gap <= r.left
                    || x >= r.right + gap
                    || y + h + gap <= r.top
                    || y >= r.bottom + gap
            })
    };
    if let Some(last) = occupied.last() {
        let y = last.bottom + gap;
        if fits(last.left, y) {
            return (last.left, y);
        }
    }
    // Fill the rightmost available column first, including gaps left by removed cards.
    let mut x = right;
    while x >= area.left {
        if let Some(y) = std::iter::once(top)
            .chain(occupied.iter().map(|r| r.bottom + gap))
            .filter(|&y| fits(x, y))
            .min()
        {
            return (x, y);
        }
        x -= w + gap;
    }
    // When every column is full, stagger the headers so each card can still be moved.
    let offset = gap * (occupied.len() as i32 % 12 + 1);
    (right - offset, top + offset)
}

#[derive(Clone, Copy, PartialEq)]
enum Placement {
    New,
    Restore,
    Reset,
}
unsafe fn position(i: usize, placement: Placement) {
    let c = card(i);
    let h = c.hwnd.get();
    let a = work_area();
    let gap = unit(h, 12);
    let w = unit(h, 326).min(a.right - a.left - 2 * gap);
    let height = unit(
        h,
        if i == 0 && !option(DEFAULT_DISMISSED) {
            400
        } else {
            220
        },
    )
    .min(a.bottom - a.top - 2 * gap)
    .max(unit(h, 134));
    let mut dims = [0, 0, w, height, 0];
    let mut saved = false;
    if placement == Placement::Restore {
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
                saved = true;
                dims.copy_from_slice(&v);
                let old = |v: i32| v * GetDpiForWindow(h) as i32 / 96;
                if [old(326), old(390), 390].contains(&v[2]) {
                    dims[0] += v[2] - w;
                    dims[2] = w;
                }
            }
        }
    }
    if !saved {
        let mut occupied = Vec::new();
        for j in 0..count() {
            let other = card(j);
            // Restored windows are positioned before they are shown.
            if j == i
                || (j > i && !other.locked.get())
                || (placement == Placement::New && IsWindowVisible(other.hwnd.get()) == 0)
            {
                continue;
            }
            let mut r = zeroed();
            if GetWindowRect(other.hwnd.get(), &mut r) != 0 {
                // A hover preview is temporary. Use the settled height of the card.
                r.bottom = r.top
                    + if other.fold.get() {
                        unit(h, HEADER)
                    } else {
                        other.height.get()
                    };
                occupied.push(r);
            }
        }
        (dims[0], dims[1]) = next_origin(a, w, height, gap, &occupied);
    }
    let [x, y, w, b, f] = dims;
    let w = w.max(unit(h, 254)).min(a.right - a.left);
    let b = b.max(unit(h, 134)).min(a.bottom - a.top);
    stop_motion(&c);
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
        position(i, Placement::Reset);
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
        if h != 0 && IsWindowVisible(h) != 0 && c.source.borrow().is_some() && reload(&c) {
            InvalidateRect(h, null(), 0);
        }
        if h != 0 && c.hover.get().is_some() && WindowFromPoint(mouse) != h {
            c.hover.set(None);
            InvalidateRect(h, null(), 0);
        }
    }
}
pub unsafe fn open() {
    show(true)
}
unsafe fn create(i: usize, placement: Placement) {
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
    theme::blur(h, option(BLUR));

    position(i, placement);
}
unsafe fn load_cards() {
    if count() == 0 {
        restore_cards();
        for i in 0..count() {
            create(i, Placement::Restore);
        }
    }
}
pub unsafe fn show(raise: bool) {
    load_cards();
    for i in 0..count() {
        show_card(i, raise);
    }
}
unsafe fn show_card(i: usize, raise: bool) {
    let c = card(i);
    let h = c.hwnd.get();
    if h == 0 {
        return;
    }
    // A per-pixel layered window has no visible surface or hit area until
    // UpdateLayeredWindow submits its first frame. WM_PAINT may be deferred
    // indefinitely behind other windows, even after ShowWindow succeeds.
    render(h, &c);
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
struct Layout {
    cols: i32,
    row: i32,
    view: i32,
    limit: i32,
    offset: i32,
    count: usize,
}
impl Layout {
    fn new(list: bool, w: i32, b: i32, n: usize, offset: i32) -> Self {
        let cols = if list {
            1
        } else {
            ((w - 8 - GUTTER) / 88).max(1)
        };
        let row = if list { LIST_ROW } else { ROW };
        let view = (b - TOP - BOTTOM_PAD).max(0);
        let content = ((n as i32 + cols - 1) / cols) * row;
        let limit = (content - view).max(0);
        Self {
            cols,
            row,
            view,
            limit,
            count: n,
            offset: offset.clamp(0, limit),
        }
    }
    fn range(&self) -> std::ops::Range<usize> {
        let first = self.offset / self.row;
        let end = (self.offset + self.view + self.row - 1) / self.row;
        (first * self.cols) as usize..(end * self.cols) as usize
    }
    fn thumb(&self) -> Option<(i32, i32)> {
        if self.limit == 0 || self.view <= 16 {
            return None;
        }
        let length = ((self.view as i64 * self.view as i64) / (self.view + self.limit) as i64)
            .max(16) as i32;
        let travel = self.view - length;
        let y = (self.offset as i64 * travel as i64 / self.limit as i64) as i32;
        Some((TOP + y, length))
    }
    fn scroll_to(&self, y: i32, grab: i32) -> i32 {
        let Some((_, length)) = self.thumb() else {
            return 0;
        };
        let travel = self.view - length;
        ((y - TOP - grab).clamp(0, travel) as i64 * self.limit as i64 / travel as i64) as i32
    }
    fn item(&self, w: i32, x: i32, y: i32) -> Option<usize> {
        if !(8..w - GUTTER).contains(&x) || !(TOP..TOP + self.view).contains(&y) {
            return None;
        }
        let col = (x - 8) * self.cols / (w - 8 - GUTTER);
        Some((((y - TOP + self.offset) / self.row) * self.cols + col) as usize)
    }
}
fn layout(c: &Card, w: i32, b: i32) -> Layout {
    let n = if c.filter.get() == 0 {
        c.files.borrow().len()
    } else {
        visible(c).len()
    };
    Layout::new(c.list.get(), w, b, n, c.offset.get())
}
unsafe fn size(h: HWND) -> (i32, i32) {
    let mut r = zeroed();
    GetClientRect(h, &mut r);
    let dpi = GetDpiForWindow(h).max(1) as i32;
    (r.right * DESIGN_DPI / dpi, r.bottom * DESIGN_DPI / dpi)
}
unsafe fn hit(h: HWND, c: &Card, x: i32, y: i32) -> Option<usize> {
    let (w, b) = size(h);
    let model = layout(c, w, b);
    let idx = model.item(w, x, y)?;
    (idx < model.count).then_some(idx)
}
// Composite at source resolution first so transparent edges blend into the actual background.
unsafe fn smooth_icon(dc: HDC, x: i32, y: i32, size: i32, source: i32, draw: impl FnOnce(HDC)) {
    let tmp = CreateCompatibleDC(dc);
    let image = surface::Surface::new(tmp, source, source);
    let old = SelectObject(tmp, image.bitmap);
    StretchBlt(tmp, 0, 0, source, source, dc, x, y, size, size, SRCCOPY);
    draw(tmp);
    let mode = SetStretchBltMode(dc, HALFTONE);
    let mut origin = zeroed();
    SetBrushOrgEx(dc, 0, 0, &mut origin);
    StretchBlt(dc, x, y, size, size, tmp, 0, 0, source, source, SRCCOPY);
    SetBrushOrgEx(dc, origin.x, origin.y, null_mut());
    SetStretchBltMode(dc, mode);
    SelectObject(tmp, old);
    DeleteDC(tmp);
}
unsafe fn symbol(dc: HDC, glyph: u16, px: i32, color: u32, side: i32) {
    let font = CreateFontW(
        -px,
        0,
        0,
        0,
        400,
        0,
        0,
        0,
        1,
        0,
        0,
        ANTIALIASED_QUALITY as u32,
        0,
        wide("Segoe MDL2 Assets").as_ptr(),
    );
    let old = SelectObject(dc, font);
    SetBkMode(dc, TRANSPARENT as i32);
    SetTextColor(dc, color);
    let mut r = RECT {
        left: 0,
        top: 0,
        right: side,
        bottom: side,
    };
    DrawTextW(
        dc,
        &glyph,
        1,
        &mut r,
        DT_SINGLELINE | DT_CENTER | DT_VCENTER,
    );
    SelectObject(dc, old);
    DeleteObject(font);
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
            InvalidateRect(h, null(), 0);
        }
    }
}
#[derive(Clone, Copy, PartialEq, Debug)]
enum Tool {
    Fold,
    Lock,
    View,
    Filter,
    Menu,
}
fn tool_at(x: i32, y: i32, width: i32) -> Option<Tool> {
    if !(0..HEADER).contains(&y) || !(0..width).contains(&x) {
        return None;
    }
    if x < 33 {
        Some(Tool::Fold)
    } else if x < 59 {
        Some(Tool::Lock)
    } else {
        match width - x {
            1..=32 => Some(Tool::Menu),
            33..=57 => Some(Tool::Filter),
            58..=82 => Some(Tool::View),
            _ => None,
        }
    }
}
impl Tool {
    fn hint(self, c: &Card, width: i32) -> (i32, &'static str) {
        match self {
            Self::Fold => (20, if c.fold.get() { "展开" } else { "收起" }),
            Self::Lock => (45, if c.locked.get() { "解锁" } else { "锁定" }),
            Self::View => (
                width - 69,
                if c.list.get() {
                    "图标视图"
                } else {
                    "列表视图"
                },
            ),
            Self::Filter => (width - 45, "筛选"),
            Self::Menu => (width - 19, "菜单"),
        }
    }
}
unsafe fn render(h: HWND, c: &Card) {
    let mut colors = theme::board_palette();
    if option(BLUR) {
        colors.alpha = 175;
    }
    let mut r = zeroed();
    GetClientRect(h, &mut r);
    if r.right <= 0 || r.bottom <= 0 {
        return;
    }
    let dc = CreateCompatibleDC(0);
    let surface = surface::Surface::new(dc, r.right, r.bottom);
    let old = SelectObject(dc, surface.bitmap);
    let s = |v| unit(h, v);
    let (w, b) = size(h);
    let expanded = r.bottom > unit(h, HEADER);
    let b = if c.motion.get().is_some() {
        c.height.get() * DESIGN_DPI / GetDpiForWindow(h) as i32
    } else {
        b
    };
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
        surface.rect(s(x), s(y), s(right), s(bottom), s(radius), color);
    };
    fill(0, 0, w + 2, b + 2, colors.edge);
    surface.rect(1, 1, r.right - 1, r.bottom - 1, s(15) - 1, colors.header);
    if expanded {
        surface.rect(
            1,
            s(HEADER),
            r.right - 1,
            r.bottom - 1,
            s(15) - 1,
            colors.surface,
        );
        surface.rect(1, s(HEADER), r.right - 1, s(HEADER + 15), 0, colors.surface);
    }
    let tools =
        (c.inside.get() && !c.grips.get()) || (!c.fold.get() && !c.files.borrow().is_empty());
    if tools {
        let col = island::blend(colors.muted, colors.text, 0.28);
        let hot = tooltip::active(h);
        if let Some(cx) = hot {
            surface.rect(
                cx - s(11),
                s(10),
                cx + s(11),
                s(34),
                s(6),
                island::blend(colors.header, colors.text, 0.34),
            );
        }
        surface.chevron(s(20), s(22), s(6), c.fold.get(), colors.text);
        let side = s(20);
        for (cx, glyph, color) in [
            (45, if c.locked.get() { 0xe72e } else { 0xe785 }, col),
            (w - 69, if c.list.get() { 0xe80a } else { 0xe8fd }, col),
            (
                w - 45,
                0xe71c,
                if c.filter.get() == 0 {
                    col
                } else {
                    colors.accent
                },
            ),
            (w - 19, 0xe700, col),
        ] {
            smooth_icon(dc, s(cx) - side / 2, s(22) - side / 2, side, 80, |tmp| {
                symbol(
                    tmp,
                    glyph,
                    65,
                    if hot == Some(s(cx)) {
                        colors.text
                    } else {
                        color
                    },
                    80,
                )
            });
        }
    }
    SetBkMode(dc, TRANSPARENT as i32);
    let text = |surface: &surface::Surface, x, y, x2, y2, color, t: &str, flags| {
        let title = y == 0 && y2 == HEADER;
        surface.label(
            RECT {
                left: s(x),
                top: s(y),
                right: s(x2),
                bottom: s(y2),
            },
            s(if title { 17 } else { 14 }),
            400,
            color,
            t,
            flags,
        );
    };
    let center = DT_SINGLELINE | DT_VCENTER | DT_CENTER;
    let files = visible(c);
    let n = files.len();
    text(
        &surface,
        if tools { 83 } else { 12 },
        0,
        w - if tools { 83 } else { 12 },
        HEADER,
        colors.text,
        &c.name.borrow(),
        center | DT_END_ELLIPSIS,
    );
    if expanded {
        let model = Layout::new(c.list.get(), w, b, n, c.offset.get());
        c.offset.set(model.offset);
        if n == 0 && c.filter.get() == 0 && c.source.borrow().is_none() {
            let cy = (HEADER + b) / 2;
            let side = s(34);
            smooth_icon(
                dc,
                (r.right - side) / 2,
                s(cy - 33) - side / 2,
                side,
                136,
                |tmp| {
                    let pen = CreatePen(PS_SOLID, 10, colors.muted);
                    let prev = SelectObject(tmp, pen);
                    let line = |points: &[(i32, i32)]| {
                        let points: Vec<_> = points
                            .iter()
                            .map(|&(x, y)| POINT { x: 4 * x, y: 4 * y })
                            .collect();
                        Polyline(tmp, points.as_ptr(), points.len() as i32);
                    };
                    line(&[(6, 12), (6, 3), (21, 3), (29, 11), (29, 29), (11, 29)]);
                    line(&[(21, 3), (21, 11), (29, 11)]);
                    let bend = [(3, 31), (3, 21), (9, 16), (16, 16)]
                        .map(|(x, y)| POINT { x: 4 * x, y: 4 * y });
                    PolyBezier(tmp, bend.as_ptr(), 4);
                    line(&[(13, 13), (16, 16), (13, 19)]);
                    SelectObject(tmp, prev);
                    DeleteObject(pen);
                },
            );
            for (y, label) in [
                (cy - 5, "拖动文件到格子中"),
                (cy + 17, "分类整理你的文件吧"),
            ] {
                surface.label(
                    RECT {
                        left: 0,
                        top: s(y),
                        right: r.right,
                        bottom: s(y + 22),
                    },
                    s(15),
                    400,
                    colors.text,
                    label,
                    center,
                );
            }
        } else if n == 0 {
            text(
                &surface,
                0,
                HEADER,
                w,
                b,
                colors.muted,
                if c.filter.get() != 0 {
                    "没有符合条件的项目"
                } else {
                    "暂无可显示的项目"
                },
                center,
            );
        }
        // A separate bitmap clips both GDI icons and direct pixel writes at the viewport edges.
        if n > 0 && model.view > 0 {
            let view_dc = CreateCompatibleDC(dc);
            let view = surface::Surface::new(view_dc, r.right, s(model.view));
            let prev = SelectObject(view_dc, view.bitmap);
            view.rect(0, 0, r.right, s(model.view), 0, colors.surface);
            let cols = model.cols;
            let width = (w - 8 - GUTTER) / cols;
            let range = model.range();
            for (k, p) in files.iter().enumerate().take(range.end).skip(range.start) {
                let x = 8 + (k as i32 % cols) * (w - 8 - GUTTER) / cols;
                let y = k as i32 / cols * model.row - model.offset;
                if c.hover.get() == Some(k) {
                    view.rect(
                        s(x + 2),
                        s(y),
                        s(x + width - 2),
                        s(y + model.row - 2),
                        s(10),
                        colors.hover,
                    );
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
                    let list = c.list.get();
                    if !list {
                        let cx = x + width / 2;
                        let hovered = c.hover.get() == Some(k);
                        let base = if hovered {
                            colors.hover
                        } else {
                            colors.surface
                        };
                        let face =
                            island::blend(base, 0xffffff, if hovered { 0.11 } else { 0.075 });
                        let tile = |pad, dy, color| {
                            view.rect(
                                s(cx - TILE / 2 + pad),
                                s(y + 4 + dy + pad),
                                s(cx + TILE / 2 - pad),
                                s(y + 4 + TILE + dy - pad),
                                s(16 - pad),
                                color,
                            )
                        };
                        tile(-1, 2, island::blend(base, 0, 0.04));
                        tile(0, 2, island::blend(base, 0, 0.10));
                        tile(0, 0, island::blend(face, colors.text, 0.10));
                        tile(1, 0, face);
                    }
                    let left = s(if list {
                        x + 8
                    } else {
                        x + (width - GRID_ICON) / 2
                    });
                    let top = s(y + if list {
                        (LIST_ROW - LIST_ICON) / 2
                    } else {
                        4 + (TILE - GRID_ICON) / 2
                    });
                    let side = s(if list { LIST_ICON } else { GRID_ICON });
                    let native = GetSystemMetrics(SM_CXICON).max(1);
                    smooth_icon(view_dc, left, top, side, native, |tmp| {
                        DrawIconEx(tmp, 0, 0, icon, native, native, 0, 0, DI_NORMAL);
                    });
                }
                let name = p.file_name().unwrap_or_default().to_string_lossy();
                let label = if name.to_ascii_lowercase().ends_with(".lnk") {
                    &name[..name.len() - 4]
                } else {
                    &name
                };
                if c.list.get() {
                    text(
                        &view,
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
                        &view,
                        x + 3,
                        y + TILE + 10,
                        x + width - 3,
                        y + ROW - 2,
                        colors.text,
                        label,
                        DT_CENTER | DT_WORDBREAK | DT_EDITCONTROL,
                    );
                }
            }
            BitBlt(
                dc,
                s(8),
                s(TOP),
                s(w - GUTTER) - s(8),
                s(model.view),
                view_dc,
                s(8),
                0,
                SRCCOPY,
            );
            SelectObject(view_dc, prev);
            DeleteDC(view_dc);
            if let Some((y, length)) = model.thumb() {
                let shade = if c.thumb_drag.get().is_some() {
                    0.42
                } else {
                    0.18
                };
                rounded(
                    w - 13,
                    y,
                    w - 8,
                    y + length,
                    3,
                    island::blend(colors.surface, colors.text, shade),
                );
            }
        }
    }
    if c.grips.get() && !c.locked.get() && !c.fold.get() && c.motion.get().is_none() {
        let dot = |x: i32, y: i32| rounded(x - 2, y - 2, x + 2, y + 2, 2, 0x646464);
        for (x, dir) in [(8, 1), (w - 8, -1)] {
            dot(x, b - 14);
            dot(x, b - 8);
            dot(x + 6 * dir, b - 8);
        }
        for dx in [-6, 0, 6] {
            dot(w / 2 + dx, b - 8);
        }
    }
    surface.present(h, dc, s(15), None, colors);
    SelectObject(dc, old);

    DeleteDC(dc);
}
const FRAME: usize = 42;
unsafe fn stop_motion(c: &Card) {
    KillTimer(c.hwnd.get(), FRAME);
    c.inside.set(false);
    c.grips.set(false);
    c.preview.set(false);
    c.entered.set(None);
    c.motion.set(None);
}
unsafe fn animate(c: &Card) {
    let h = c.hwnd.get();
    let mut r = zeroed();
    GetClientRect(h, &mut r);
    let target = if c.fold.get() && !c.preview.get() {
        unit(h, HEADER)
    } else {
        c.height.get()
    };
    c.motion.set(Some((Instant::now(), r.bottom, target)));
    if SetTimer(h, FRAME, 15, None) == 0 || r.bottom == target {
        frame(c, Instant::now() + Duration::from_secs(1));
    }
    InvalidateRect(h, null(), 0);
}
unsafe fn frame(c: &Card, now: Instant) {
    let h = c.hwnd.get();
    if let Some((start, from, to)) = c.motion.get() {
        let t = (now.saturating_duration_since(start).as_secs_f32() / 0.18).min(1.);
        let height = from + ((to - from) as f32 * t * t * (3. - 2. * t)).round() as i32;
        let mut r = zeroed();
        GetClientRect(h, &mut r);
        if height != r.bottom {
            SetWindowPos(
                h,
                0,
                0,
                0,
                r.right,
                height,
                SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE,
            );
            UpdateWindow(h);
        }
        if t >= 1. {
            c.motion.set(None);
        }
    }
    if c.motion.get().is_none() && !c.inside.get() {
        KillTimer(h, FRAME);
    }
}
unsafe fn pointer(c: &Card, inside: bool, now: Instant) {
    if c.inside.replace(inside) != inside {
        if !inside {
            tooltip::clear(c.hwnd.get());
            c.grips.set(false);
        }
        c.entered.set(inside.then_some(now));
        c.hover.set(None);
        InvalidateRect(c.hwnd.get(), null(), 0);
        if inside {
            SetTimer(c.hwnd.get(), FRAME, 15, None);
        }
    }
    let preview = inside
        && option(HOVER)
        && c.fold.get()
        && c.entered
            .get()
            .is_some_and(|t| now.saturating_duration_since(t) >= Duration::from_millis(180));
    if c.preview.replace(preview) != preview {
        animate(c);
    }
}
unsafe fn fold(i: usize, c: &Card) {
    c.entered.set(None);
    c.preview.set(false);
    c.fold.set(!c.fold.get());
    if c.fold.get() {
        let mut pt = zeroed();
        GetCursorPos(&mut pt);
        c.inside.set(WindowFromPoint(pt) == c.hwnd.get());
    }
    animate(c);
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
            if c.source.borrow().is_none() {
                if st.owns(c.slot.get(), p) {
                    item(m, 12, "移回桌面", 0);
                } else {
                    if p.parent() == Some(st.desktop()) {
                        item(m, 15, "将旧入口的原文件移入格子", 0);
                    }
                    item(m, 12, "移除旧入口（原文件不变）", 0);
                }
            }
        }
        item(m, 2, "在资源管理器中定位", 0);
        item(m, 0, "", MF_SEPARATOR);
    }
    if file.is_none() {
        populate(m);
    }
    SetForegroundWindow(h);
    let mut pt = zeroed();
    GetCursorPos(&mut pt);
    let id = if file.is_none() {
        track_card_menu(m, h, pt)
    } else {
        TrackPopupMenu(m, TPM_RETURNCMD | TPM_RIGHTBUTTON, pt.x, pt.y, 0, h, null())
    };
    DestroyMenu(m);
    match id {
        13 => toggle_lock(i),
        14 => {
            if panel::editing() {
                notice(h, "请先结束重命名。");
                return;
            }
            dissolve(i);
        }
        1 | 2 => {
            if let Some(p) = file {
                if id == 1 {
                    record(&p);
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
        8 => panel::rename(i),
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
        _ => organizer_action(h, id),
    }
}
unsafe fn organizer_action(h: HWND, id: i32) {
    if matches!(id, 16..=20) {
        load_cards();
    }
    match id {
        7 => add(),
        10 => panel::organizer(),
        16 => mapping(h),
        17 => frequent(h),
        18 => organize(h),
        19 | 20 => backup(h, id == 20),
        21 => exit_board(),
        11 => update::check(),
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
    if c.thumb_drag.take().is_some() {
        if GetCapture() == h {
            ReleaseCapture();
        }
        InvalidateRect(h, null(), 0);
    }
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
    let scale = |v: i32| v * DESIGN_DPI / GetDpiForWindow(h).max(1) as i32;
    let x = scale(l as i16 as i32);
    let y = scale((l >> 16) as i16 as i32);
    if matches!(msg, WM_MOUSEMOVE | WM_NCMOUSEMOVE)
        && c.drag.borrow().is_none()
        && c.thumb_drag.get().is_none()
    {
        let mut pt = POINT {
            x: l as i16 as i32,
            y: (l >> 16) as i16 as i32,
        };
        if msg == WM_NCMOUSEMOVE {
            ScreenToClient(h, &mut pt);
        }
        let (px, py) = (scale(pt.x), scale(pt.y));
        let (width, height) = size(h);
        let tool = tool_at(px, py, width);
        if let Some(tool) = tool {
            let (cx, label) = tool.hint(&c, width);
            tooltip::hover(h, unit(h, cx), unit(h, 45), label);
        } else {
            tooltip::clear(h);
        }
        let edge = tool.is_none()
            && !c.locked.get()
            && !c.fold.get()
            && (px < 20 || px >= width - 20 || py < 8 || py >= height - 20);
        if c.grips.replace(edge) != edge {
            InvalidateRect(h, null(), 0);
        }
        if !c.inside.get()
            && (tool.is_some() || edge || c.fold.get() || c.files.borrow().is_empty())
        {
            pointer(&c, true, Instant::now());
        }
    }
    if matches!(
        msg,
        WM_LBUTTONDOWN
            | WM_RBUTTONDOWN
            | WM_NCLBUTTONDOWN
            | WM_NCRBUTTONDOWN
            | WM_DESTROY
            | WM_SHOWWINDOW
            | WM_ENTERSIZEMOVE
    ) {
        tooltip::clear(h);
    }
    match msg {
        WM_PAINT => {
            let mut ps = zeroed();
            BeginPaint(h, &mut ps);
            render(h, &c);
            EndPaint(h, &ps);
        }
        WM_DROPFILES => dropped(i, w as HDROP),
        WM_SYSCOMMAND if c.locked.get() && matches!(w as u32 & 0xfff0, SC_MOVE | SC_SIZE) => {
            return 0
        }
        WM_WINDOWPOSCHANGING => {
            let pos = &mut *(l as *mut WINDOWPOS);
            if pos.flags & SWP_NOMOVE == 0 {
                let area = work_area();
                let mut client = zeroed();
                GetClientRect(h, &mut client);
                let width = if pos.flags & SWP_NOSIZE != 0 {
                    client.right
                } else {
                    pos.cx
                };
                pos.x = pos.x.clamp(area.left, (area.right - width).max(area.left));
            }
            return DefWindowProcW(h, msg, w, l);
        }
        WM_ENTERSIZEMOVE => {
            let mut p = zeroed();
            let mut r = zeroed();
            if GetCursorPos(&mut p) != 0 && GetWindowRect(h, &mut r) != 0 {
                c.origin.set(Some((p, r)));
            }
        }
        WM_MOVING | WM_SIZING if !c.locked.get() => {
            let edge = if msg == WM_MOVING { 0 } else { w as u32 };
            let r = &mut *(l as *mut RECT);
            let area = work_area();
            if let Some((start, base)) = c.origin.get() {
                let mut p = zeroed();
                if GetCursorPos(&mut p) != 0 {
                    let [mx, my] = sides(edge);
                    *r = base;
                    shift(mx, &mut r.left, &mut r.right, p.x - start.x);
                    shift(my, &mut r.top, &mut r.bottom, p.y - start.y);
                    if mx == Adjust::Start {
                        r.left = r.left.min(r.right - unit(h, 254));
                    }
                    if mx == Adjust::End {
                        r.right = r.right.max(r.left + unit(h, 254));
                    }
                    if my == Adjust::End {
                        r.bottom = r.bottom.max(r.top + unit(h, 134));
                    }
                }
            }
            align(i, r, edge);
            contain_x(r, area, sides(edge)[0]);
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
            if c.locked.get() || tool_at(x, y, width).is_some() {
                return HTCLIENT as isize;
            }
            return if !c.fold.get() && x >= width - 19 && y >= b - 19 {
                HTBOTTOMRIGHT
            } else if !c.fold.get() && x < 19 && y >= b - 19 {
                HTBOTTOMLEFT
            } else if !c.fold.get() && (y >= b - 5 || ((x - width / 2).abs() <= 16 && y >= b - 14))
            {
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
            if !c.fold.get() && c.motion.get().is_none() {
                c.height.set(r.bottom);
            }
            InvalidateRect(h, null(), 0);
        }
        WM_EXITSIZEMOVE => {
            c.origin.set(None);
            clear_guides();
            remember(i);
        }
        WM_NCLBUTTONDBLCLK if w == HTCAPTION as usize => fold(i, &c),
        WM_NCRBUTTONUP => menu(h, i, &c, None),
        WM_LBUTTONDOWN => {
            let (width, b) = size(h);
            if (width - GUTTER..width - 5).contains(&x) && (TOP..b - BOTTOM_PAD).contains(&y) {
                let model = layout(&c, width, b);
                if let Some((top, len)) = model.thumb() {
                    SetForegroundWindow(h);
                    SetCapture(h);
                    if GetCapture() == h {
                        let on_thumb = (top..top + len).contains(&y);
                        let grab = if on_thumb { y - top } else { len / 2 };
                        c.thumb_drag.set(Some(grab));
                        if !on_thumb {
                            c.offset.set(model.scroll_to(y, grab));
                        }
                        c.hover.set(None);
                        InvalidateRect(h, null(), 0);
                    }
                }
                return 0;
            }
            let file = hit(h, &c, x, y).and_then(|j| visible(&c).get(j).cloned());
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
        WM_MOUSEMOVE if c.thumb_drag.get().is_some() => {
            let (width, b) = size(h);
            c.offset
                .set(layout(&c, width, b).scroll_to(y, c.thumb_drag.get().unwrap()));
            InvalidateRect(h, null(), 0);
        }
        WM_LBUTTONUP if c.thumb_drag.get().is_some() => {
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
        WM_TIMER if w == FRAME => {
            let now = Instant::now();
            if c.inside.get() && c.origin.get().is_none() && GetCapture() == 0 {
                let mut pt = zeroed();
                GetCursorPos(&mut pt);
                pointer(&c, WindowFromPoint(pt) == h, now);
            }
            frame(&c, now);
        }
        WM_MOUSEMOVE => {
            let new = hit(h, &c, x, y);
            if c.hover.replace(new) != new {
                InvalidateRect(h, null(), 0);
            }
        }
        WM_MOUSEWHEEL => {
            let (width, b) = size(h);
            if c.fold.get() && !c.preview.get() {
                return 0;
            }
            let model = layout(&c, width, b);
            let delta = (w >> 16) as i16 as i32;
            let step = if c.list.get() { LIST_ROW } else { ROW / 3 };
            c.offset
                .set((model.offset - delta * step / 120).clamp(0, model.limit));
            c.hover.set(None);
            InvalidateRect(h, null(), 0);
        }
        WM_LBUTTONUP if y < HEADER => {
            tooltip::clear(h);
            match tool_at(x, y, size(h).0) {
                Some(Tool::Fold) => fold(i, &c),
                Some(Tool::Lock) => toggle_lock(i),
                Some(Tool::Menu) => menu(h, i, &c, None),
                Some(Tool::Filter) => {
                    filter::open(h, &c);
                }
                Some(Tool::View) => change_view(i, &c),
                None => {}
            }
        }
        WM_MENUCHAR if matches!(w & 0xffff, 77 | 109) && GetMenuItemID(l as HMENU, 0) == 8 => {
            return (MNC_EXECUTE as isize) << 16
        }
        WM_MEASUREITEM => return measure(h, l),
        WM_DRAWITEM => return draw(h, l),
        WM_LBUTTONDBLCLK | WM_RBUTTONUP => {
            let file = hit(h, &c, x, y).and_then(|j| visible(&c).get(j).cloned());
            if msg == WM_RBUTTONUP {
                menu(h, i, &c, file)
            } else if let Some(p) = file {
                record(&p);
                launch(h, &p);
            }
        }
        WM_DISPLAYCHANGE => position(i, Placement::Restore),
        WM_CLOSE => {
            ShowWindow(h, SW_HIDE);
        }
        _ => return DefWindowProcW(h, msg, w, l),
    }
    0
}
pub unsafe fn test_panel() -> bool {
    desktop_menu::test();
    assert_eq!(count(), 1);
    assert!(card(0).files.borrow().is_empty());
    assert_eq!(title(0), "我的文件");
    add();
    assert_eq!(title(1), "新建格子");
    let new = card(1);
    assert!(!new.fold.get() && !new.list.get() && !new.locked.get());
    let hwnd = new.hwnd.get();
    assert_eq!(new.height.get(), unit(hwnd, 220));
    let mut first = zeroed();
    let mut second = zeroed();
    GetWindowRect(card(0).hwnd.get(), &mut first);
    GetWindowRect(hwnd, &mut second);
    if first.bottom + unit(hwnd, 220) + 2 * unit(hwnd, 12) <= work_area().bottom {
        assert_eq!(second.top - first.bottom, unit(hwnd, 12));
        assert_eq!(second.left, first.left);
    }
    rename(1, "测试格子");
    assert_eq!(title(1), "测试格子");
    hide();
    assert_eq!(IsWindowVisible(card(1).hwnd.get()), 0);
    open();
    assert_ne!(IsWindowVisible(card(1).hwnd.get()), 0);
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
    let test = card(1);
    let h = test.hwnd.get();
    let (width, b) = size(h);
    let sample = test.files.borrow()[0].clone();
    test.files.borrow_mut().resize(4, sample);
    assert_eq!(hit(h, &test, 30, TOP + ROW + 4), Some(3));
    render(h, &test);
    SendMessageW(h, WM_MOUSEWHEEL, (-120i16 as u16 as usize) << 16, 0);
    assert!(test.offset.get() > 0);
    render(h, &test);
    let pos = |y| ((unit(h, y) as isize) << 16) | unit(h, width - 10) as isize;
    SendMessageW(h, WM_LBUTTONDOWN, 1, pos(TOP + 40));
    assert!(test.thumb_drag.get().is_some());
    SendMessageW(h, WM_MOUSEMOVE, 1, pos(b));
    SendMessageW(h, WM_LBUTTONUP, 0, pos(b));
    assert!(test.thumb_drag.get().is_none());
    assert_eq!(test.offset.get(), layout(&test, width, b).limit);
    assert_eq!(hit(h, &test, 30, b - 24), Some(3));
    test.files.borrow_mut().truncate(1);
    test.offset.set(0);
    test.list.set(true);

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
        frame(&c, Instant::now() + Duration::from_secs(1));
        if !c.files.borrow().is_empty() && hit(h, &c, 30, 64) != Some(0) {
            return false;
        }
    }
    let h = card(0).hwnd.get();
    let mut rect = zeroed();
    GetWindowRect(h, &mut rect);
    assert_eq!(rect.right - rect.left, unit(h, 326));
    if GetDpiForWindow(h) == 120 {
        assert_eq!(
            (unit(h, 326), unit(h, 44), unit(h, 17), unit(h, 16)),
            (326, 44, 17, 16)
        );
    }
    let width = size(h).0;
    for x in [20, 45, width - 69, width - 45, width - 19] {
        let point = ((unit(h, 22) as isize) << 16) | unit(h, x) as isize;
        SendMessageW(h, WM_MOUSEMOVE, 0, point);
        assert_eq!(tooltip::active(h), Some(unit(h, x)));
        assert!(!card(0).grips.get());
        UpdateWindow(h);
    }
    tooltip::test(h);
    pointer(&card(0), false, Instant::now());
    assert!(tooltip::active(h).is_none());
    let click = |x| {
        SendMessageW(
            h,
            WM_LBUTTONUP,
            0,
            ((unit(h, 22) as isize) << 16) | unit(h, x) as isize,
        );
    };
    click(20);
    assert!(card(0).fold.get());
    frame(&card(0), Instant::now() + Duration::from_secs(1));
    assert_eq!(
        size(h).1,
        unit(h, 44) * DESIGN_DPI / GetDpiForWindow(h) as i32
    );
    let c = card(0);
    organizer::toggle(h, HOVER);
    pointer(&c, false, Instant::now());
    let now = Instant::now();
    pointer(&c, true, now);
    pointer(&c, true, now + Duration::from_millis(200));
    assert!(c.preview.get() && c.fold.get());
    frame(&c, Instant::now() + Duration::from_millis(90));
    assert!(size(h).1 > HEADER && size(h).1 < 370);
    pointer(&c, false, Instant::now());
    frame(&c, Instant::now() + Duration::from_secs(1));
    assert!(!c.inside.get() && !c.preview.get() && c.fold.get());
    organizer::toggle(h, HOVER);
    click(20);
    frame(&c, Instant::now() + Duration::from_secs(1));
    click(257);
    assert!(card(0).list.get());
    click(257);
    assert!(!card(0).list.get());
    let mut proposed = rect;
    proposed.top = rect.bottom + unit(h, 12);
    proposed.bottom = proposed.top + unit(h, 180);
    proposed.right = rect.left + unit(h, 400);
    proposed.left += unit(h, 4);
    let fixed = proposed.right.min(work_area().right);
    let h1 = card(1).hwnd.get();
    let mut second = zeroed();
    GetWindowRect(h1, &mut second);
    assert_eq!(second.right - second.left, rect.right - rect.left);
    for dx in [3, 12] {
        let mut moved = second;
        shift(
            Adjust::Move,
            &mut moved.left,
            &mut moved.right,
            -unit(h, dx),
        );
        SendMessageW(h1, WM_MOVING, 0, (&mut moved as *mut RECT) as isize);
        assert_eq!(
            moved.left,
            rect.left - if dx == 3 { 0 } else { unit(h, dx) }
        );
    }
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
    for (dx, hit) in [(14, HTBOTTOMLEFT), (163, HTBOTTOM), (312, HTBOTTOMRIGHT)] {
        let point = (((rect.bottom - unit(h, 8)) as u16 as isize) << 16)
            | ((rect.left + unit(h, dx)) as u16 as isize);
        assert_eq!(SendMessageW(h, WM_NCHITTEST, 0, point), hit as isize);
        SendMessageW(h, WM_NCMOUSEMOVE, hit as usize, point);
        assert!(c.grips.get());
    }
    pointer(&c, false, Instant::now());
    assert!(!c.grips.get());
    SendMessageW(
        h,
        WM_LBUTTONUP,
        0,
        ((unit(h, 21) as isize) << 16) | unit(h, 45) as isize,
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
    let extra = st.desktop().join("解散测试.txt");
    std::fs::write(&extra, "keep").unwrap();
    accept(0, vec![extra.clone()]);
    assert!(!extra.exists());
    dissolve(0);
    assert_eq!(count(), 0);
    assert_eq!(IsWindow(h), 0);
    assert!(!layout_file(c.slot.get()).unwrap().exists());
    assert_eq!(std::fs::read_to_string(&extra).unwrap(), "keep");
    std::fs::remove_file(extra).unwrap();
    open();
    assert_eq!(count(), 0);
    SendMessageW(settings::ROOT.get(), desktop_menu::MESSAGE, 7, 0);
    assert_eq!(count(), 1);
    assert_eq!(title(0), "新建格子");
    let check_corner = |i| {
        let hwnd = card(i).hwnd.get();
        let area = work_area();
        let gap = unit(hwnd, 12);
        let mut rect = zeroed();
        assert_ne!(GetWindowRect(hwnd, &mut rect), 0);
        assert_eq!((rect.right, rect.top), (area.right - gap, area.top + gap));
    };
    check_corner(0);
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "second");
    let restored = st.desktop().join("测试文件 (2).txt");
    assert_eq!(std::fs::read_to_string(&restored).unwrap(), "first");
    organizer::test_mapping(st.desktop(), &path);
    // Exit restores every stored item, including hidden and filtered cards.
    add();
    accept(0, vec![path.clone()]);
    accept(1, vec![restored.clone()]);
    assert!(!path.exists() && !restored.exists());
    card(0).filter.set(1);
    ShowWindow(card(1).hwnd.get(), SW_HIDE);
    SendMessageW(settings::ROOT.get(), desktop_menu::MESSAGE, 21, 0);
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "second");
    assert_eq!(std::fs::read_to_string(&restored).unwrap(), "first");
    for i in 0..count() {
        assert!(card(i).files.borrow().is_empty());
        assert_eq!(IsWindowVisible(card(i).hwnd.get()), 0);
    }
    let hidden = count();
    SendMessageW(settings::ROOT.get(), desktop_menu::MESSAGE, 7, 0);
    check_corner(hidden);
    assert!((0..hidden).all(|i| IsWindowVisible(card(i).hwnd.get()) == 0));
    hide();
    settings::action(28);
    check_corner(hidden + 1);
    assert_eq!(IsWindowVisible(card(hidden).hwnd.get()), 0);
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
    fn horizontal_bounds() {
        let a = RECT {
            left: 10,
            right: 1010,
            top: 0,
            bottom: 700,
        };
        for (mode, left, right, expected) in [
            (Adjust::Move, -100, 226, (10, 336)),
            (Adjust::Move, 890, 1216, (684, 1010)),
            (Adjust::Start, -100, 400, (10, 400)),
            (Adjust::End, 100, 1040, (100, 1010)),
        ] {
            let mut r = RECT { left, right, ..a };
            contain_x(&mut r, a, mode);
            assert_eq!((r.left, r.right), expected);
        }
    }
    #[test]
    fn scroll_limits() {
        let grid = Layout::new(false, 326, 220, 4, 0);
        assert_eq!(grid.range(), 0..6);
        assert_eq!(grid.item(326, 40, 190), Some(3));
        assert_eq!(grid.item(326, 40, 210), None);
        let (top, len) = grid.thumb().unwrap();
        assert_eq!(top, TOP);
        let bottom = grid.scroll_to(220 - BOTTOM_PAD - len, 0);
        assert_eq!(bottom, grid.limit);
        let end = Layout::new(false, 326, 220, 4, 999);
        assert_eq!(end.thumb(), Some((220 - BOTTOM_PAD - len, len)));
        assert_eq!(end.item(326, 40, TOP), Some(0));
        assert_eq!(end.item(326, 40, TOP + 45), Some(3));
        assert!(Layout::new(false, 326, 220, 3, 99).thumb().is_none());
    }
    #[test]
    fn list_bounds() {
        let list = Layout::new(true, 326, 200, 30, 0);
        assert_eq!(list.range(), 0..5);
        assert_eq!(list.item(326, 20, 189), Some(4));
        let end = Layout::new(true, 326, 200, 30, 9999);
        assert_eq!(end.item(326, 20, 189), Some(29));
        assert_eq!(end.item(326, 20, TOP - 1), None);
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
fn contain_x(r: &mut RECT, area: RECT, mode: Adjust) {
    if mode == Adjust::Move {
        let width = (r.right - r.left).min(area.right - area.left);
        r.left = r.left.clamp(area.left, area.right - width);
        r.right = r.left + width;
    } else {
        r.left = r.left.max(area.left);
        r.right = r.right.min(area.right);
    }
}
unsafe fn align(index: usize, r: &mut RECT, edge: u32) {
    if !settings::guides() {
        clear_guides();
        return;
    }
    let h = card(index).hwnd.get();
    let gap = unit(h, 12);
    let threshold = unit(h, 5);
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
    if c.source.borrow().is_some() {
        return true;
    }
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
    if return_all_contents() {
        notice(h, "已将格子中收纳的文件移回个人桌面。");
    }
}
unsafe fn return_all_contents() -> bool {
    load_cards();
    (0..count()).all(|i| return_contents(i))
}
unsafe fn dissolve(i: usize) {
    let c = card(i);
    let was_common = common() == Some(i);
    if !return_contents(i) {
        return;
    }
    if count() == 1 && !option(DEFAULT_DISMISSED) {
        toggle(c.hwnd.get(), DEFAULT_DISMISSED);
        if !option(DEFAULT_DISMISSED) {
            return;
        }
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
    if was_common {
        desktop_menu::refresh_common();
    }
    for j in i..count() {
        SetWindowLongPtrW(card(j).hwnd.get(), GWLP_USERDATA, (j + 1) as isize);
    }
}

#[test]
fn new_cards_follow_actual_bottom() {
    let area = RECT {
        left: 0,
        top: 0,
        right: 1920,
        bottom: 1000,
    };
    let place = |cards: &[RECT]| next_origin(area, 326, 220, 12, cards);
    let mut first = RECT {
        left: 1582,
        top: 12,
        right: 1908,
        bottom: 412,
    };
    assert_eq!(place(&[]), (1582, 12));
    assert_eq!(place(&[first]), (1582, 424));
    first.bottom = 286;
    assert_eq!(place(&[first]), (1582, 298));
    first.bottom = 56;
    assert_eq!(place(&[first]), (1582, 68));
    let second = RECT {
        top: 68,
        bottom: 288,
        ..first
    };
    assert_eq!(place(&[first, second]), (1582, 300));
    first.bottom = 830;
    assert_eq!(place(&[first]), (1244, 12));
}
