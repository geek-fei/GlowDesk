use super::*;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetCapture, ReleaseCapture, SetCapture};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Page {
    Music,
    Focus,
}
use Page::*;
type Order = [Page; 2];
const DEFAULT: Order = [Music, Focus];
impl Page {
    fn key(self) -> &'static str {
        match self {
            Music => "music",
            Focus => "focus",
        }
    }
    fn label(self) -> &'static str {
        match self {
            Music => "音乐",
            Focus => "专注",
        }
    }
    fn enabled(self) -> bool {
        match self {
            Music => settings::music(),
            Focus => settings::focus_enabled(),
        }
    }
}
#[derive(Clone, Copy)]
struct Drag {
    from: usize,
    to: usize,
    offset: i32,
    y: i32,
}
thread_local! {
    static ORDER:Cell<Order>=const{Cell::new(DEFAULT)};
    static SELECTED:Cell<Option<Page>>=const{Cell::new(None)};
    static PRESSED:Cell<Option<Page>>=const{Cell::new(None)};
    static DRAG:Cell<Option<Drag>>=const{Cell::new(None)};
}
fn path() -> Option<PathBuf> {
    Some(
        PathBuf::from(std::env::var_os("LOCALAPPDATA")?)
            .join("GlowDesk")
            .join("page-order.txt"),
    )
}
fn parse(text: &str) -> Order {
    let mut result = Vec::new();
    for key in text.split_whitespace() {
        if let Some(p) = DEFAULT.into_iter().find(|p| p.key() == key) {
            if !result.contains(&p) {
                result.push(p);
            }
        }
    }
    for p in DEFAULT {
        if !result.contains(&p) {
            result.push(p);
        }
    }
    result.try_into().unwrap_or(DEFAULT)
}
pub fn load() {
    island::resident::load();
    if !settings::smoke() {
        if let Some(s) = path().and_then(|p| std::fs::read_to_string(p).ok()) {
            ORDER.set(parse(&s));
        }
    }
}
pub fn select_focus() {
    SELECTED.set(Some(Focus));
}
pub fn select_music() {
    SELECTED.set(Some(Music));
}
pub fn reset() {
    SELECTED.set(None);
}
fn active() -> Vec<Page> {
    ORDER.get().into_iter().filter(|p| p.enabled()).collect()
}
pub fn current() -> Option<Page> {
    SELECTED
        .get()
        .filter(|p| p.enabled())
        .or_else(|| ORDER.get().into_iter().find(|p| p.enabled()))
}
pub unsafe fn step(h: HWND, direction: i32) {
    let items = active();
    if items.len() < 2 {
        return;
    }
    let Some(page) = current() else {
        return;
    };
    let at = items.iter().position(|p| *p == page).unwrap_or(0);
    let next = (at as i32 + direction).rem_euclid(items.len() as i32) as usize;
    SELECTED.set(Some(items[next]));
    InvalidateRect(h, null(), 0);
}
const WIDTH: i32 = island::LARGE;
pub unsafe fn nav(g: &island::Canvas, x: i32, y: i32, page: Page) {
    let items = active();
    if items.len() < 2 {
        return;
    }
    let colors = if page == Music {
        island::music::palette()
    } else {
        theme::current()
    };
    for d in [-1, 1] {
        let cx = x + WIDTH / 2 + d * (WIDTH / 2 - 21);
        let cy = y + 34;
        g.box_(cx - 11, cy - 11, 22, 22, 11, colors.hover);
        let pen = CreatePen(PS_SOLID, g.s(2), colors.text);
        let old = SelectObject(g.dc, pen);
        MoveToEx(g.dc, g.s(cx - 2 * d), g.s(cy - 4), null_mut());
        LineTo(g.dc, g.s(cx + 2 * d), g.s(cy));
        LineTo(g.dc, g.s(cx - 2 * d), g.s(cy + 4));
        SelectObject(g.dc, old);
        DeleteObject(pen);
    }
    let mut left = x + WIDTH / 2 - (items.len() as i32 * 10 + 8) / 2;
    for item in items {
        let width = if item == page { 14 } else { 5 };
        g.box_(
            left,
            y + 96,
            width,
            5,
            3,
            if item == page {
                colors.text
            } else {
                colors.edge
            },
        );
        left += width + 5;
    }
}
pub unsafe fn nav_click(h: HWND, x: i32, y: i32) -> bool {
    if !(17..53).contains(&y) || active().len() < 2 {
        return false;
    }
    if x < 34 {
        step(h, -1);
    } else if x >= WIDTH - 34 {
        step(h, 1);
    } else {
        return false;
    }
    true
}
fn reordered(mut order: Order, drag: Drag) -> Order {
    let Drag { from, to, .. } = drag;
    if from < to {
        order[from..=to].rotate_left(1);
    } else {
        order[to..=from].rotate_right(1);
    }
    order
}
fn top() -> i32 {
    321 + panel::extra() * 3 / 4
}
fn power_top() -> i32 {
    239 + panel::extra() * 3 / 8
}
const ROW: i32 = 74;
pub unsafe fn paint(g: &island::Canvas) {
    let drag = DRAG.get();
    let order = ORDER.get();
    let shown = drag.map_or(order, |d| reordered(order, d));
    island::resident::panel(g);
    g.text(
        202,
        291 + panel::extra() / 2,
        460,
        29,
        12,
        0x706359,
        false,
        "功能页面    ·    上下拖动卡片调整翻页顺序",
    );
    // Draw the dragged card last, above its neighbours, preserving the grab point.
    let mut indices = [0, 1];
    if let Some(d) = drag {
        indices[d.to..].rotate_left(1);
    }
    for i in indices {
        let p = shown[i];
        let moving = drag.is_some_and(|d| d.to == i);
        let y = if moving {
            drag.unwrap().y
        } else {
            top() + i as i32 * ROW
        };
        let color = if p.enabled() { 0xe36c31 } else { 0xa5978c };
        g.box_(
            198,
            y,
            474,
            65,
            12,
            if moving { 0xe36c31 } else { 0xffffff },
        );
        g.box_(
            200,
            y + 2,
            470,
            61,
            10,
            if moving { 0xfff4ea } else { 0xffffff },
        );
        for j in 0..3 {
            g.box_(216, y + 25 + j * 6, 16, 2, 1, 0xb3a89f);
        }
        let number = if p.enabled() {
            let n = shown[..=i].iter().filter(|page| page.enabled()).count();
            format!("{n:02}")
        } else {
            "—".into()
        };
        g.text(244, y, 40, 65, 13, color, true, &number);
        g.text(285, y + 7, 206, 26, 14, 0x37281d, false, p.label());
        let desc = match p {
            Music => "显示播放控制和同步歌词",
            Focus => "番茄钟与休息计时",
        };
        g.text(285, y + 32, 260, 24, 12, 0x61544b, false, desc);
        if moving {
            g.text(557, y, 98, 65, 13, color, true, "松开保存");
        } else {
            g.text(528, y, 70, 65, 13, 0x61544b, true, "设置 ›");
            panel::switch(g, y + 32, p.enabled());
        }
    }
}
pub fn power_hit(x: i32, y: i32) -> bool {
    (198..672).contains(&x) && (power_top()..power_top() + 50 + panel::extra() / 8).contains(&y)
}
pub fn settings_at(x: i32, y: i32) -> Option<usize> {
    if !(528..598).contains(&x) || y < top() || !(10..55).contains(&((y - top()) % ROW)) {
        return None;
    }
    ORDER
        .get()
        .get(((y - top()) / ROW) as usize)
        .map(|p| match p {
            Music => 7,
            Focus => 2,
        })
}
fn action_at(x: i32, y: i32) -> Option<Page> {
    if y < top() {
        return None;
    }
    let p = *ORDER.get().get(((y - top()) / ROW) as usize)?;
    let left = 600;
    ((left..664).contains(&x) && (10..55).contains(&((y - top()) % ROW))).then_some(p)
}
pub unsafe fn release_action(h: HWND, x: i32, y: i32) -> bool {
    let Some(page) = PRESSED.take() else {
        return false;
    };
    if GetCapture() == h {
        ReleaseCapture();
    }
    if action_at(x, y) == Some(page) {
        settings::action(match page {
            Music => 1024,
            Focus => settings::FOCUS,
        });
        InvalidateRect(h, null(), 0);
    }
    true
}
pub unsafe fn press(h: HWND, x: i32, y: i32) {
    if island::resident::press(h, x, y) {
        return;
    }
    if let Some(p) = action_at(x, y) {
        SetCapture(h);
        if GetCapture() == h {
            PRESSED.set(Some(p));
        }
        return;
    }
    if x >= 528 {
        return;
    }
    if !(198..672).contains(&x)
        || !(top()..top() + DEFAULT.len() as i32 * ROW).contains(&y)
        || (y - top()) % ROW >= 65
    {
        return;
    }
    let from = ((y - top()) / ROW) as usize;
    SetCapture(h);
    if GetCapture() == h {
        DRAG.set(Some(Drag {
            from,
            to: from,
            offset: (y - top()) % ROW,
            y: top() + from as i32 * ROW,
        }));
        InvalidateRect(h, null(), 0);
    }
}
pub unsafe fn motion(h: HWND, y: i32) {
    if let Some(mut drag) = DRAG.get() {
        drag.y = (y - drag.offset).clamp(top(), top() + (DEFAULT.len() as i32 - 1) * ROW);
        drag.to = ((drag.y - top() + ROW / 2) / ROW) as usize;
        if DRAG.get().unwrap().y != drag.y {
            DRAG.set(Some(drag));
            InvalidateRect(h, null(), 0);
        }
        SetCursor(LoadCursorW(0, IDC_SIZENS));
    }
}
pub unsafe fn finish(h: HWND, commit: bool) -> bool {
    if island::resident::finish(h, commit) {
        return true;
    }
    if PRESSED.take().is_some() {
        if GetCapture() == h {
            ReleaseCapture();
        }
        return true;
    }
    let Some(drag) = DRAG.take() else {
        return false;
    };
    if GetCapture() == h {
        ReleaseCapture();
    }
    SetCursor(LoadCursorW(0, IDC_ARROW));
    if commit && drag.from != drag.to {
        let order = reordered(ORDER.get(), drag);
        let saved = settings::smoke()
            || path().is_some_and(|p| {
                std::fs::create_dir_all(p.parent().unwrap()).is_ok()
                    && std::fs::write(p, order.map(Page::key).join(" ")).is_ok()
            });
        if saved {
            ORDER.set(order);
            reset();
            let root = settings::ROOT.get();
            if root != 0 {
                InvalidateRect(root, null(), 0);
            }
        } else {
            notice(h, "无法保存页面排序，已恢复原顺序。");
        }
    }
    InvalidateRect(h, null(), 0);
    true
}
#[test]
fn order_and_visibility() {
    assert_eq!(parse("memory date focus memory"), [Focus, Music]);
    let order = reordered(
        DEFAULT,
        Drag {
            from: 0,
            to: 1,
            offset: 0,
            y: 0,
        },
    );
    assert_eq!(order, [Focus, Music]);
    assert_eq!(parse(&order.map(Page::key).join(" ")), order);
    assert_eq!(
        reordered(
            order,
            Drag {
                from: 1,
                to: 0,
                offset: 0,
                y: 0
            }
        ),
        DEFAULT
    );
    ORDER.set(order);
    assert_eq!(active(), [Music]);
}

pub unsafe fn smoke_reorder(h: HWND) {
    assert!(settings::smoke());
    let point = |i: i32| {
        let scale = |n: i32| (n * GetDpiForWindow(h) as i32 / 96) as isize;
        (scale(top() + ROW * i + 30) << 16) | scale(280)
    };
    let drag = |from, to, cancel| {
        SendMessageW(h, WM_LBUTTONDOWN, 1, point(from));
        SendMessageW(h, WM_MOUSEMOVE, 1, point(to));
        UpdateWindow(h);
        if cancel {
            SendMessageW(h, WM_KEYDOWN, 27, 0);
        }
        SendMessageW(h, WM_LBUTTONUP, 0, point(to));
    };
    let scale = |n: i32| (n * GetDpiForWindow(h) as i32 / 96) as isize;
    island::resident::smoke(h);
    let toggle = (scale(power_top() + 32) << 16) | scale(638);
    assert!(settings::show_power());
    for expected in [false, true] {
        SendMessageW(h, WM_LBUTTONDOWN, 1, toggle);
        SendMessageW(h, WM_LBUTTONUP, 0, toggle);
        assert_eq!(settings::show_power(), expected);
        assert_eq!(ORDER.get(), DEFAULT);
    }
    drag(0, 1, true);
    assert_eq!(ORDER.get(), DEFAULT);
    drag(0, 1, false);
    assert_eq!(ORDER.get(), [Focus, Music]);
    assert_eq!(settings_at(555, top() + 32), Some(2));
    assert_eq!(settings_at(555, top() + ROW + 32), Some(7));
    for (index, p) in ORDER.get().iter().enumerate() {
        let y = top() + ROW * index as i32 + 32;
        let before = p.enabled();
        for expected in [!before, before] {
            press(h, 628, y);
            assert!(DRAG.get().is_none());
            assert!(release_action(h, 628, y));
            assert_eq!(p.enabled(), expected);
        }
    }
    assert_eq!(ORDER.get(), [Focus, Music]);
    settings::action(settings::FOCUS);
    assert_eq!(active(), [Focus, Music]);
    settings::action(1024);
    assert_eq!(active(), [Focus]);
    settings::action(1024);
    assert_eq!(active(), [Focus, Music]);
    settings::action(settings::FOCUS);
    drag(1, 0, false);
    assert_eq!(ORDER.get(), DEFAULT);
}
