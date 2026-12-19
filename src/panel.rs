use super::*;
use island::Canvas;
use theme::Target::{Board, Island};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{ReleaseCapture, SetCapture};
thread_local! {
 static EXTRA:Cell<i32>=const{Cell::new(0)};
 static POSITION_DRAG:Cell<Option<placement::Position>>=const{Cell::new(None)};
 static THUMB:Cell<Option<i32>>=const{Cell::new(None)};
 static SLIDE:Cell<bool>=const{Cell::new(false)};
 static WIN:Cell<HWND>=const{Cell::new(0)};
 static EDIT:Cell<HWND>=const{Cell::new(0)};
 static INDEX:Cell<usize>=const{Cell::new(0)};
 static TAB:Cell<usize>=const{Cell::new(0)};
}
// The same rows define navigation order, labels and hit boxes.
const NAV: [(usize, i32, char, u32, &str); 10] = [
    (0, 36, '\u{e713}', 0xc36a32, "启动与显示"),
    (6, 71, '\u{e790}', 0x217ad3, "外观"),
    (10, 136, '\u{e713}', 0x353535, "桌面整理"),
    (5, 202, '\u{e707}', 0xb87226, "位置"),
    (8, 238, '\u{e8cb}', 0xa37428, "页面管理"),
    (3, 278, '\u{e823}', 0x3970d6, "时间与日期"),
    (4, 310, '\u{e899}', 0x7652d6, "眼睛表情"),
    (7, 342, '\u{e8d6}', 0xa845bb, "音乐"),
    (2, 374, '\u{e916}', 0x327ee8, "专注"),
    (9, 430, '\u{e946}', 0x806b5f, "关于"),
];
pub(super) fn extra() -> i32 {
    EXTRA.get()
}
fn nav_rows() -> impl Iterator<Item = (usize, i32, char, u32, &'static str)> {
    NAV.into_iter()
        .map(|(i, y, c, color, title)| (i, if i == 9 { y + extra() } else { y }, c, color, title))
}
fn navigation(x: i32, y: i32) -> Option<usize> {
    if !(9..167).contains(&x) {
        return None;
    }
    nav_rows()
        .find(|(_, top, ..)| (*top..*top + 29).contains(&y))
        .map(|v| v.0)
}
unsafe fn menu_icon(g: &Canvas, y: i32, symbol: char, color: u32) {
    g.box_(20, y + 4, 21, 21, 5, color);
    let font = CreateFontW(
        -g.s(14),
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
    let old = SelectObject(g.dc, font);
    SetTextColor(g.dc, 0xffffff);
    let mut bounds = RECT {
        left: g.s(19),
        top: g.s(y + 3),
        right: g.s(42),
        bottom: g.s(y + 26),
    };
    DrawTextW(
        g.dc,
        &(symbol as u16),
        1,
        &mut bounds,
        DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX,
    );
    SelectObject(g.dc, old);
    DeleteObject(font);
}

type Row = (u16, &'static str, &'static str);
fn rows(page: usize) -> &'static [Row] {
    match page {
        0 => &[
            (21, "登录时自动启动", "登录 Windows 后自动启动 GlowDesk"),
            (1, "显示灵动岛", "关闭后可从托盘打开设置恢复"),
            (256, "悬停展开卡片", "鼠标移入灵动岛时展开，移出时收起"),
        ],
        4 => &[
            (100, "自动切换", "悬停眨眼、听歌律动、专注凝视、空闲打盹"),
            (101, "好奇", "跟随鼠标，轻轻眨眼"),
            (102, "笑眼", "弯弯的笑眼和粉色脸颊"),
            (103, "心动", "两颗轻轻跳动的爱心"),
            (104, "困困", "闭眼休息，随呼吸轻轻起伏"),
        ],
        9 => &[
            (29, "检测更新", "连接 GitHub 检查公开发布的版本"),
            (30, "项目主页", "在浏览器中查看使用说明及源码"),
        ],
        _ => &[],
    }
}
pub(super) unsafe fn switch(g: &Canvas, cy: i32, on: bool) {
    switch_state(g, cy, on, true);
}
unsafe fn switch_state(g: &Canvas, cy: i32, on: bool, enabled: bool) {
    g.box_(
        621,
        cy - 10,
        34,
        20,
        10,
        if on && enabled { 0x55ba2c } else { 0xd6d0ca },
    );
    g.box_(if on { 637 } else { 623 }, cy - 8, 16, 16, 8, 0xffffff);
}
pub(super) unsafe fn action_button(g: &Canvas, cy: i32, label: &str) {
    let w = if label.chars().count() > 2 { 74 } else { 58 };
    g.box_(655 - w, cy - 13, w, 26, 7, 0xf8efe6);
    g.text(655 - w, cy - 13, w, 26, 13, 0xc45918, true, label);
}
// Section, y, number of rows, height. Shared geometry prevents clicks in gaps.
type Section = (&'static str, i32, usize, i32);
fn sections(tab: usize) -> &'static [Section] {
    match tab {
        0 => &[("启动", 92, 1, 70), ("灵动岛", 210, 2, 70)],
        9 => &[("", 76, 2, 72)],
        _ => &[],
    }
}
fn row_layout(tab: usize) -> impl Iterator<Item = (Row, i32, i32)> {
    rows(tab)
        .iter()
        .copied()
        .zip(sections(tab).iter().flat_map(|&(_, top, count, height)| {
            (0..count).map(move |i| (top + i as i32 * height, height))
        }))
        .map(|(row, (y, h))| (row, y, h))
}
fn row_hit(tab: usize, x: i32, y: i32) -> Option<u16> {
    if !(198..672).contains(&x) {
        return None;
    }
    row_layout(tab)
        .find(|(_, top, h)| (*top..*top + *h).contains(&y))
        .map(|((id, ..), ..)| id)
}
unsafe fn grouped_page(g: &Canvas, tab: usize) {
    for &(name, top, count, height) in sections(tab) {
        g.text(202, top - 29, 420, 25, 12, 0x706359, false, name);
        g.box_(198, top, 474, count as i32 * height, 12, 0xffffff);
        for i in 1..count as i32 {
            g.box_(215, top + i * height, 440, 1, 0, 0xf0ece8);
        }
    }
    for ((id, title, desc), top, height) in row_layout(tab) {
        let cy = top + height / 2;
        g.text(215, cy - 23, 345, 25, 14, 0x37281d, false, title);
        g.text(215, cy + 1, 345, 23, 12, 0x706359, false, desc);
        let action = match id {
            29 => "检测",
            30 => "打开",
            _ => {
                switch(g, cy, settings::checked(id));
                continue;
            }
        };
        action_button(g, cy, action);
    }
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
pub unsafe fn open_focus() {
    TAB.set(2);
    open();
}
pub unsafe fn open() {
    let mut h = WIN.get();
    if h == 0 {
        let mut work: RECT = zeroed();
        SystemParametersInfoW(SPI_GETWORKAREA, 0, (&mut work as *mut RECT).cast(), 0);
        let available = (work.bottom - work.top) * 96 / GetDpiForSystem() as i32;
        EXTRA.set((available - 472 - 60).clamp(0, 96));
        h = window("浮光设置", 694, 472 + extra(), Some(proc));
        WIN.set(h);
    }
    if h != 0 {
        windows_sys::Win32::UI::Input::Ime::ImmAssociateContext(h, 0);
        ShowWindow(h, SW_SHOWNORMAL);
        SetForegroundWindow(h);
        InvalidateRect(h, null(), 0);
    }
}
pub unsafe fn active() -> bool {
    WIN.get() != 0 && GetForegroundWindow() == WIN.get()
}
pub unsafe fn refresh_pages() {
    let h = WIN.get();
    if h != 0 && matches!(TAB.get(), 2 | 8) {
        InvalidateRect(h, null(), 0);
    }
}
pub unsafe fn refresh_position() {
    let h = WIN.get();
    if h != 0 && TAB.get() == 5 {
        InvalidateRect(h, null(), 0);
    }
}
unsafe fn paint(h: HWND) {
    let g = Canvas::new(h);
    let tab = TAB.get();
    let ink = 0x37281d;
    let muted = 0x706359;
    let blue = 0xc45918;
    g.box_(0, 0, 697, 475 + extra(), 0, 0xf9f7f5);
    g.box_(0, 0, 176, 475 + extra(), 0, 0xf3efeb);
    g.box_(14, 419 + extra(), 148, 1, 0, 0xe1dcd6);
    for (y, name) in [(12, "通用"), (112, "桌面格子"), (178, "灵动岛")] {
        g.text(19, y, 140, 20, 12, muted, false, name);
    }
    for (i, y, symbol, color, label) in nav_rows() {
        if tab == i {
            g.box_(9, y, 158, 29, 7, 0xe9dfd6);
        }
        menu_icon(&g, y, symbol, color);

        g.text(
            51,
            y,
            114,
            29,
            13,
            if tab == i { ink } else { 0x373737 },
            false,
            label,
        );
    }
    if tab == 9 {
        g.text(
            204,
            244,
            460,
            26,
            12,
            muted,
            false,
            &format!("浮光桌面  v{VERSION}"),
        );
    }
    if let Some(item) = NAV.iter().find(|v| v.0 == tab) {
        g.text(204, 10, 470, 44, 20, ink, false, item.4);
    }
    if tab == 10 {
        organizer_page(&g);
        return;
    }
    if tab == 2 {
        focus::panel(&g);
        return;
    }
    if tab == 3 {
        clock_page(&g);
        return;
    }
    if !sections(tab).is_empty() {
        grouped_page(&g, tab);
        return;
    }
    if tab == 7 {
        music_page(&g);
        return;
    }
    if tab == 8 {
        pages::paint(&g);
        return;
    }
    if tab == 6 {
        color_page(&g);
        return;
    }
    if tab == 5 {
        position_page(&g);
        return;
    }
    for (j, &(id, title, desc)) in rows(tab).iter().enumerate() {
        let y = 76 + 76 * j as i32;
        g.box_(198, y, 474, 68, 12, 0xffffff);
        g.text(216, y + 6, 336, 27, 14, ink, false, title);
        g.text(216, y + 33, 350, 25, 12, muted, false, desc);

        let selected = settings::eyes() && settings::expression() == id - 100;
        g.box_(495, y + 17, 58, 34, 17, theme::current().surface);
        island::preview_eyes(&g, 501, y + 17, id - 100);
        g.box_(
            581,
            y + 17,
            74,
            34,
            9,
            if selected { blue } else { 0xf8efe6 },
        );
        g.text(
            581,
            y + 17,
            74,
            34,
            13,
            if selected { 0xffffff } else { blue },
            true,
            if selected { "使用中" } else { "选择" },
        );
    }
}
unsafe fn music_page(g: &Canvas) {
    let ink = 0x29231e;
    let gray = 0x585452;
    let track = 0xede8e4;
    let on = settings::music();
    let text = if on { ink } else { 0x918d88 };
    g.box_(198, 76, 474, 70, 12, 0xffffff);
    g.box_(215, 93, 36, 36, 9, 0x7548f5);
    g.text(215, 91, 36, 38, 23, 0xffffff, true, "♫");
    g.text(264, 86, 190, 25, 15, ink, false, "音乐");
    g.text(264, 111, 235, 23, 12, gray, false, "播放控制与同步歌词");
    g.box_(535, 100, 55, 22, 11, if on { 0xe6f5e4 } else { track });
    g.text(
        535,
        100,
        55,
        22,
        12,
        if on { 0x367f16 } else { gray },
        true,
        if on { "已开启" } else { "已关闭" },
    );
    action_button(g, 111, if on { "打开" } else { "开启" });
    g.text(201, 154, 200, 26, 12, gray, false, "歌词");
    g.box_(198, 183, 474, 232, 12, 0xffffff);
    for y in [261, 329] {
        g.box_(215, y, 440, 1, 0, 0xf0eae4);
    }
    for (y, title, id) in [(183, "岛上歌词", 122), (261, "展开时显示歌词", 121)] {
        g.text(215, y + 9, 355, 24, 14, text, false, title);
        let active = lyrics::enabled(id);
        switch_state(g, y + 35, active, on);
    }
    let hint = if on { gray } else { text };
    g.text(
        215,
        216,
        397,
        20,
        12,
        hint,
        false,
        "收起时显示封面、听歌表情、当前歌词和动态音柱。",
    );
    g.text(
        215,
        235,
        397,
        20,
        12,
        hint,
        false,
        "无同步歌词时显示封面和歌名。",
    );
    g.text(215, 294, 382, 22, 12, hint, false, "在播放器右侧同步滚动");
    g.text(215, 344, 210, 30, 14, text, false, "时间偏移");
    for (x, t) in [(505, "−"), (625, "+")] {
        g.box_(x, 344, 30, 30, 15, track);
        g.text(x, 344, 30, 30, 17, text, true, t);
    }
    g.box_(541, 344, 78, 30, 8, track);
    g.text(
        541,
        344,
        78,
        30,
        13,
        text,
        true,
        &format!("{:.2} 秒", lyrics::advance() as f64 / 1000.),
    );
    g.text(
        215,
        380,
        440,
        24,
        12,
        hint,
        false,
        "歌词和歌声对不上时调整：正数提前，负数延后；默认提前 0.35 秒。",
    );
}
unsafe fn music_click(x: i32, y: i32) {
    let root = settings::ROOT.get();
    if (597..655).contains(&x) && (96..126).contains(&y) {
        if settings::music() {
            island::open_music(root);
        } else {
            settings::action(1024);
        }
        return;
    }
    if !settings::music() || !(198..672).contains(&x) {
        return;
    }
    match y {
        183..=261 => settings::action(122),
        262..329 => settings::action(121),
        344..374 if (505..535).contains(&x) => lyrics::adjust(root, -1),
        344..374 if (625..655).contains(&x) => lyrics::adjust(root, 1),
        _ => {}
    }
}
const CLOCK_TOP: i32 = 48;
const GROUPS: [(i32, &str, &[&str]); 3] = [
    (56, "时间制式", &["24 小时", "12 小时"]),
    (101, "时段文字", &["不显示", "上午 / 下午", "详细时段"]),
    (252, "日期常驻", &["关闭", "仅农历", "仅公历", "公历＋农历"]),
];
const GROUP_X: i32 = 310;
const ITEM_W: i32 = 84;
unsafe fn clock_page(g: &Canvas) {
    let fmt = clock::current();
    let ink = 0x37281d;
    let muted = 0x70665e;
    g.text(
        204,
        CLOCK_TOP + 8,
        460,
        32,
        14,
        muted,
        false,
        "时间日期格式",
    );
    g.box_(198, CLOCK_TOP + 42, 474, 256, 14, 0xffffff);
    for (i, (y, label, items)) in GROUPS.iter().enumerate() {
        let y = CLOCK_TOP + *y;
        let selected = [fmt.twelve as usize, fmt.period, fmt.date][i];
        g.text(215, y, 90, 36, 13, ink, false, label);
        g.box_(GROUP_X, y, items.len() as i32 * ITEM_W, 36, 9, 0xefeae6);
        for (j, item) in items.iter().enumerate() {
            let x = GROUP_X + j as i32 * ITEM_W;
            if j == selected {
                g.box_(x + 3, y + 4, ITEM_W - 6, 30, 7, 0xded8d4);
                g.box_(x + 3, y + 3, ITEM_W - 6, 29, 7, 0xffffff);
            }
            g.text(
                x,
                y,
                ITEM_W,
                36,
                12,
                if selected == j { ink } else { muted },
                true,
                item,
            );
        }
    }
    g.text(
        215,
        CLOCK_TOP + 139,
        445,
        28,
        12,
        muted,
        false,
        "详细时段：凌晨、上午、中午、下午、傍晚、晚上",
    );
    for y in [CLOCK_TOP + 172, CLOCK_TOP + 241] {
        g.box_(215, y, 439, 1, 0, 0xf0ece8);
    }
    g.text(215, CLOCK_TOP + 178, 335, 27, 14, ink, false, "显示秒数");
    g.text(
        215,
        CLOCK_TOP + 204,
        350,
        26,
        12,
        muted,
        false,
        &format!("时间显示为 {}", fmt.time(14, 32, 8)),
    );
    switch(g, CLOCK_TOP + 206, fmt.seconds);
}
unsafe fn clock_click(x: i32, y: i32) {
    let mut fmt = clock::current();
    if (198..672).contains(&x) && (173..241).contains(&y) {
        fmt.seconds = !fmt.seconds;
        clock::select(fmt);
        return;
    }
    for (i, (top, _, items)) in GROUPS.iter().enumerate() {
        if (*top..*top + 36).contains(&y)
            && (GROUP_X..GROUP_X + ITEM_W * items.len() as i32).contains(&x)
        {
            let value = ((x - GROUP_X) / ITEM_W) as usize;
            match i {
                0 => fmt.twelve = value == 1,
                1 => fmt.period = value,
                _ => fmt.date = value,
            }
            clock::select(fmt);
            return;
        }
    }
}
// Paint and pointer handling share the same row positions at every work-area height.
struct Appearance {
    skin: i32,
    board: i32,
    shape: i32,
    size: i32,
    switches: i32,
    row: i32,
}
impl Appearance {
    fn new(space: i32) -> Self {
        Self {
            skin: 84 + space / 8,
            board: 190 + space / 3,
            shape: 281 + space / 2,
            size: 342 + space * 2 / 3,
            switches: 364 + space * 3 / 4,
            row: 48 + space / 12,
        }
    }
}
fn appearance() -> Appearance {
    Appearance::new(extra())
}
fn swatch(i: usize) -> (i32, i32) {
    (
        296 + 89 * (i % 4) as i32,
        appearance().skin + 36 * (i / 4) as i32,
    )
}
unsafe fn color_page(g: &Canvas) {
    let a = appearance();
    let b = theme::body();
    let ink = 0x302822;
    let gray = 0x625c56;
    let track = 0xefeae5;
    let label = |x, y, w, t: &str| g.text(x, y, w, 28, 14, ink, false, t);
    let note = |y, t: &str| g.text(215, y, 443, 22, 12, gray, false, t);
    let start = a.skin - 10 - extra() / 24;
    let end = a.board + 36 + a.skin - start;
    g.text(204, start - 28, 400, 24, 13, gray, false, "皮肤");
    g.box_(198, start, 474, end - start, 13, 0xffffff);
    let body = a.shape - 10 - extra() / 24;
    g.text(204, body - 28, 400, 24, 13, gray, false, "岛体外观与显示");
    g.box_(198, body, 474, a.switches + 2 * a.row - body, 13, 0xffffff);
    label(215, a.skin + 22, 78, "灵动岛");
    label(215, a.board + 4, 78, "桌面格子");
    label(215, a.shape + 4, 78, "岛体形状");
    label(215, a.size - 14, 78, "大小");
    // Both rows form one continuous skin selector.
    g.box_(296, a.skin, 356, 72, 10, track);
    let segment = |y, count, index, names: &[&str]| {
        if y >= a.board {
            g.box_(296, y, 89 * count, 36, 10, track);
        }
        for (i, name) in names.iter().enumerate() {
            let x = swatch(i).0;
            if i == index {
                g.box_(x + 3, y + 4, 83, 30, 8, 0xded9d3);
                g.box_(x + 3, y + 3, 83, 30, 8, 0xffffff);
            }
            g.text(
                x,
                y,
                89,
                36,
                13,
                if i == index { ink } else { gray },
                true,
                name,
            );
        }
    };
    let names = theme::ALL.map(|p| p.name);
    let skin = theme::selected(Island);
    for row in 0..2 {
        let start = row * 4;
        segment(
            swatch(start).1,
            4,
            skin.wrapping_sub(start),
            &names[start..start + 4],
        );
    }
    segment(
        a.board,
        4,
        theme::selected(Board),
        &theme::BOARD.map(|p| p.name),
    );
    segment(a.shape, 2, usize::from(!b.notch), &["刘海", "胶囊"]);
    g.text(
        489,
        a.shape,
        170,
        36,
        12,
        gray,
        false,
        if b.notch {
            "贴合屏幕边缘"
        } else {
            "悬浮在屏幕内侧"
        },
    );
    g.box_(296, a.size - 4, 180, 8, 4, track);
    let knob = THUMB.get().unwrap_or(296 + (b.size - 80) * 3);
    g.box_(knob - 10, a.size - 10, 20, 20, 10, gray);
    g.box_(knob - 9, a.size - 9, 18, 18, 9, track);
    g.box_(499, a.size - 15, 58, 30, 8, track);
    g.text(
        499,
        a.size - 15,
        58,
        30,
        13,
        ink,
        true,
        &format!("{}%", b.size),
    );
    g.box_(567, a.size - 15, 87, 30, 8, 0xf5f3f1);
    g.text(
        567,
        a.size - 15,
        87,
        30,
        13,
        if b.size == 100 { 0x726c65 } else { ink },
        true,
        "恢复默认",
    );
    g.text(
        296,
        a.skin + 75 + extra() / 24,
        360,
        22,
        12,
        gray,
        false,
        [
            "经典 · 纯黑底色，白色文字。",
            "奶油 · 暖白底色，深棕文字与橙色点缀。",
            "毛玻璃·浅 · 浅色半透明背景，深色文字。",
            "毛玻璃·深 · 深色半透明背景，白色文字。",
            "悬浮云 · 跟随音乐封面换色，进度条带渐隐光尾。",
            "星雨 · 墨黑底色，微光颗粒从上往下落。",
            "玻璃透镜 · 暖白与冰蓝光纹掠过暗色玻璃。",
            "深海 · 蓝紫薄雾中，微光和气泡缓慢浮动。",
        ][skin],
    );
    for (i, (name, desc, on)) in [
        ("极简刘海", "收起时显示一条细线", b.minimal),
        (
            "岛仔吉祥物",
            "收起时常驻，播放音乐时一起唱歌",
            settings::eyes(),
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let y = a.switches + i as i32 * a.row;
        let cy = y + a.row / 2;
        g.box_(215, y, 440, 1, 0, track);
        label(215, cy - 24, 330, name);
        note(cy, desc);
        switch(g, cy, on);
    }
}
unsafe fn slider(x: i32, save: bool) {
    THUMB.set((!save).then_some(x.clamp(296, 476)));
    let mut b = theme::body();
    b.size = 80 + ((x - 296).clamp(0, 180) + 7) / 15 * 5;
    theme::apply(b, save);
    InvalidateRect(WIN.get(), null(), 0);
}
unsafe fn color_click(x: i32, y: i32) {
    let mut b = theme::body();
    let a = appearance();
    if (a.skin..a.skin + 72).contains(&y) && (296..652).contains(&x) {
        theme::select(Island, (((y - a.skin) / 36) * 4 + (x - 296) / 89) as usize)
    } else if (a.board..a.board + 36).contains(&y) && (296..652).contains(&x) {
        theme::select(Board, ((x - 296) / 89) as usize)
    } else if (a.shape..a.shape + 36).contains(&y) && (296..474).contains(&x) {
        b.notch = x < 385;
        theme::apply(b, true);
    } else if (a.size - 16..a.size + 16).contains(&y) && (567..654).contains(&x) {
        b.size = 100;
        theme::apply(b, true);
    } else if (198..672).contains(&x) && (a.switches..a.switches + 2 * a.row).contains(&y) {
        if y < a.switches + a.row {
            b.minimal = !b.minimal;
            theme::apply(b, true)
        } else {
            settings::action(512)
        }
    }
}
unsafe fn position_page(g: &Canvas) {
    use placement::Edge::*;
    let p = placement::current();
    let ink = 0x37281d;
    let blue = 0xc45918;
    g.box_(198, 72, 474, 188, 14, 0xffffff);
    g.text(216, 80, 425, 32, 14, ink, false, "停靠边缘");
    for (i, edge) in placement::EDGES.iter().enumerate() {
        let x = 212 + i as i32 * 112;
        let selected = p.edge == *edge;
        let color = if selected { blue } else { 0x706359 };
        g.box_(x, 120, 106, 122, 11, if selected { blue } else { 0xe9e5e0 });
        g.box_(
            x + 2,
            122,
            102,
            118,
            10,
            if selected { 0xfff4ea } else { 0xfbfaf9 },
        );
        g.box_(x + 15, 141, 76, 48, 6, color);
        g.box_(x + 17, 143, 72, 44, 4, 0xffffff);
        let (dx, dy, w, h) = match edge {
            Top => (36, 146, 34, 6),
            Bottom => (36, 178, 34, 6),
            Left => (20, 151, 6, 28),
            Right => (80, 151, 6, 28),
        };
        g.box_(x + dx, dy, w, h, 3, color);
        g.text(x, 196, 106, 32, 14, color, true, edge.name());
    }
    g.box_(198, 272, 474, 113, 14, 0xffffff);
    g.text(
        216,
        280,
        210,
        30,
        14,
        ink,
        false,
        if p.edge.side() {
            "垂直位置"
        } else {
            "水平位置"
        },
    );
    g.text(
        216,
        314,
        166,
        26,
        12,
        0x706359,
        false,
        &format!("{}  ·  {:.1}%", p.edge.name(), p.offset as f32 / 100.),
    );
    let labels = if p.edge.side() {
        ["↑", "居中", "↓"]
    } else {
        ["←", "居中", "→"]
    };
    for (i, label) in labels.iter().enumerate() {
        let x = 405 + i as i32 * 84;
        g.box_(x, 288, 76, 46, 9, 0xf8efe6);
        g.text(
            x,
            288,
            76,
            46,
            if i == 1 { 14 } else { 19 },
            blue,
            true,
            label,
        );
    }
    g.box_(219, 358, 430, 4, 2, 0xe9e5e0);
    g.box_(433, 354, 2, 12, 1, 0xb5a596);
    g.box_(213 + p.offset * 430 / 10000, 354, 12, 12, 6, blue);
    g.text(
        202,
        392,
        468,
        28,
        12,
        0x706359,
        false,
        "拖动灵动岛沿边移动，靠近其他边缘时换边，居中时自动吸附。",
    );
    g.text(
        202,
        419,
        468,
        28,
        12,
        0x706359,
        false,
        "松开自动保存，按 Esc 取消。方向按钮每次微调 8 个逻辑像素。",
    );
}
unsafe fn position_click(x: i32, y: i32) {
    for (i, edge) in placement::EDGES.iter().enumerate() {
        let l = 212 + i as i32 * 112;
        if (l..l + 106).contains(&x) && (120..242).contains(&y) {
            placement::dock(*edge);
            return;
        }
    }
    for i in 0..3 {
        let l = 405 + i * 84;
        if (l..l + 76).contains(&x) && (288..334).contains(&y) {
            if i == 1 {
                placement::dock(placement::current().edge);
            } else {
                island::nudge((i - 1) * 8);
            }
            return;
        }
    }
    if (213..=655).contains(&x) && (348..374).contains(&y) {
        placement::apply(placement::Position::with_offset((x - 219) * 10000 / 430));
    }
}
unsafe extern "system" fn proc(h: HWND, msg: u32, w: usize, l: isize) -> isize {
    match msg {
        WM_PAINT => paint(h),
        WM_ERASEBKGND => return 1,
        WM_DESTROY => WIN.set(0),
        WM_LBUTTONDOWN | WM_MOUSEMOVE if TAB.get() == 5 => {
            let dpi = GetDpiForWindow(h) as i32;
            let x = l as i16 as i32 * 96 / dpi;
            let y = (l >> 16) as i16 as i32 * 96 / dpi;
            if msg == WM_LBUTTONDOWN && (213..=655).contains(&x) && (348..374).contains(&y) {
                POSITION_DRAG.set(Some(placement::current()));
                SetCapture(h);
            }
            if POSITION_DRAG.get().is_some() {
                placement::preview(placement::Position::with_offset((x - 219) * 10000 / 430));
                island::place(settings::ROOT.get());
                InvalidateRect(h, null(), 0);
            }
        }
        WM_LBUTTONDOWN | WM_MOUSEMOVE if TAB.get() == 6 => {
            let dpi = GetDpiForWindow(h) as i32;
            let x = l as i16 as i32 * 96 / dpi;
            let y = (l >> 16) as i16 as i32 * 96 / dpi;
            if msg == WM_LBUTTONDOWN
                && (284..489).contains(&x)
                && (appearance().size - 17..appearance().size + 17).contains(&y)
            {
                SLIDE.set(true);
                SetCapture(h);
            }
            if SLIDE.get() {
                slider(x, false);
            }
        }
        WM_LBUTTONDOWN | WM_MOUSEMOVE if TAB.get() == 8 => {
            let dpi = GetDpiForWindow(h) as i32;
            let x = l as i16 as i32 * 96 / dpi;
            let y = (l >> 16) as i16 as i32 * 96 / dpi;
            if msg == WM_LBUTTONDOWN {
                pages::press(h, x, y);
            } else {
                island::resident::motion(h, x);
                pages::motion(h, y);
            }
        }
        WM_CAPTURECHANGED | WM_CANCELMODE => {
            if let Some(original) = POSITION_DRAG.take() {
                placement::preview(original);
                island::place(settings::ROOT.get());
                InvalidateRect(h, null(), 0);
                if msg == WM_CANCELMODE {
                    ReleaseCapture();
                }
            }
            if SLIDE.replace(false) {
                THUMB.set(None);
                theme::apply(theme::body(), true);
                if msg == WM_CANCELMODE {
                    ReleaseCapture();
                }
            }
            pages::finish(h, false);
        }
        WM_KEYDOWN if w == 27 => {
            if POSITION_DRAG.get().is_some() {
                ReleaseCapture();
            }
            pages::finish(h, false);
        }
        WM_LBUTTONUP => {
            let scale = |v: i16| v as i32 * 96 / GetDpiForWindow(h) as i32;
            let x = scale(l as i16);
            let y = scale((l >> 16) as i16);
            if POSITION_DRAG.take().is_some() {
                ReleaseCapture();
                placement::apply(placement::Position::with_offset((x - 219) * 10000 / 430));
                InvalidateRect(h, null(), 0);
                return 0;
            }
            if SLIDE.replace(false) {
                ReleaseCapture();
                slider(x, true);
                return 0;
            }
            if TAB.get() == 8 {
                if pages::release_action(h, x, y) {
                    return 0;
                }
                island::resident::motion(h, x);
                pages::motion(h, y);
                if pages::finish(
                    h,
                    (176..694).contains(&x) && (65..469 + extra()).contains(&y),
                ) {
                    return 0;
                }
            }
            if let Some(page) = navigation(x, y) {
                TAB.set(page);
                InvalidateRect(h, null(), 0);
                return 0;
            }
            if TAB.get() == 8 {
                if let Some(tab) = pages::settings_at(x, y) {
                    TAB.set(tab);
                }
                island::resident::click(h, x, y);
                if pages::power_hit(x, y) {
                    settings::action(settings::HIDE_POWER);
                }
                InvalidateRect(h, null(), 0);
                return 0;
            }
            match TAB.get() {
                10 => {
                    if (198..674).contains(&x) {
                        for (bit, top, _) in organizer_rows() {
                            if (top..top + row_height()).contains(&y) {
                                board::organizer::toggle(h, bit);
                                break;
                            }
                        }
                    }
                }
                2 => focus::panel_click(x, y),
                3 => clock_click(x, y - CLOCK_TOP),
                7 => music_click(x, y),
                6 => color_click(x, y),
                5 => position_click(x, y),
                4 if (198..672).contains(&x) && y >= 76 && (y - 76) % 76 < 68 => {
                    if let Some(&(id, ..)) = rows(4).get(((y - 76) / 76) as usize) {
                        settings::action(id)
                    }
                }
                tab => {
                    if let Some(id) = row_hit(tab, x, y) {
                        if id == 30 {
                            update::browse("https://github.com/geek-fei/GlowDesk")
                        } else {
                            settings::action(id)
                        }
                    }
                }
            }
            InvalidateRect(h, null(), 0);
        }
        WM_ACTIVATE => {
            let order = if w as u32 & 0xffff == WA_INACTIVE {
                HWND_NOTOPMOST
            } else {
                HWND_TOPMOST
            };
            SetWindowPos(
                h,
                order,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
            );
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
    let mut title = [0u16; 32];
    let n = GetWindowTextW(WIN.get(), title.as_mut_ptr(), 32);
    assert_eq!(String::from_utf16_lossy(&title[..n as usize]), "浮光设置");
    assert_ne!(WIN.get(), 0);
    assert_eq!(navigation(45, 20), None);
    assert_eq!(navigation(45, 419), None);
    assert_eq!(navigation(45, 444 + extra()), Some(9));
    for (i, top, ..) in nav_rows() {
        assert_eq!(
            row_layout(i).count(),
            if i == 4 { 0 } else { rows(i).len() }
        );
        for ((id, ..), y, height) in row_layout(i) {
            assert_eq!(row_hit(i, 613, y + height / 2), Some(id));
            assert!(y + height <= 472 + extra());
        }
        assert_eq!(navigation(45, top + 14), Some(i));
        TAB.set(i);
        InvalidateRect(WIN.get(), null(), 0);
        SendMessageW(WIN.get(), WM_PAINT, 0, 0);
    }
    TAB.set(7);
    assert!(!lyrics::enabled(122) && lyrics::enabled(121));
    music_click(630, 214);
    music_click(630, 290);
    assert!(lyrics::enabled(122) && !lyrics::enabled(121));
    music_click(630, 214);
    music_click(630, 290);
    music_click(516, 356);
    assert_eq!(lyrics::advance(), 250);
    music_click(638, 356);
    assert_eq!(lyrics::advance(), 350);
    settings::action(1024);
    music_click(630, 110);
    assert!(settings::music());
    music_click(630, 110);
    assert_eq!(pages::current(), Some(pages::Page::Music));
    island::collapse(settings::ROOT.get());
    TAB.set(8);
    pages::smoke_reorder(WIN.get());
    TAB.set(2);
    focus::smoke(settings::ROOT.get());
    TAB.set(6);
    assert_eq!(theme::selected(Island), 0);
    for i in 0..theme::ALL.len() {
        let (x, y) = swatch(i);
        let previous = theme::selected(Board);
        color_click(x + 50, y + 20);
        assert_eq!(theme::selected(Island), i);
        assert_eq!(theme::selected(Board), previous);
        color_click(swatch(3 - i % 4).0 + 50, appearance().board + 18);
        assert_eq!(theme::selected(Board), 3 - i % 4);
        assert_eq!(theme::selected(Island), i);
        InvalidateRect(WIN.get(), null(), 0);
        UpdateWindow(WIN.get());
        UpdateWindow(settings::ROOT.get());
    }
    theme::select(Island, 0);
    theme::select(Board, 0);
    color_click(310, appearance().shape + 18);
    assert!(theme::body().notch);
    slider(476, true);
    assert_eq!(theme::body().size, 140);
    color_click(628, appearance().switches + 24);
    assert!(theme::body().minimal);
    let mut line = zeroed();
    GetClientRect(settings::ROOT.get(), &mut line);
    let dpi = (GetDpiForWindow(settings::ROOT.get()) as i32 * 140 + 50) / 100;
    assert_eq!(line.right.max(line.bottom), 44 * dpi / 96);
    assert_eq!(line.right.min(line.bottom), (9 * dpi + 96) / 192);
    color_click(628, appearance().switches + 24);
    color_click(425, appearance().shape + 18);
    color_click(601, appearance().size);
    assert_eq!(theme::body().size, 100);
    assert!(!theme::body().notch);
    color_click(628, appearance().switches + appearance().row + 24);
    assert!(!settings::eyes());
    color_click(628, appearance().switches + appearance().row + 24);
    TAB.set(5);
    let start = placement::current();
    let point = |x: i32| {
        let scale = |v: i32| (v * GetDpiForWindow(WIN.get()) as i32 / 96) as isize;
        (scale(360) << 16) | scale(x)
    };
    SendMessageW(WIN.get(), WM_LBUTTONDOWN, 1, point(431));
    SendMessageW(WIN.get(), WM_MOUSEMOVE, 1, point(285));
    assert!(placement::current().offset < 2000);
    SendMessageW(WIN.get(), WM_KEYDOWN, 27, 0);
    assert_eq!(placement::current(), start);
    for (i, edge) in placement::EDGES.iter().enumerate() {
        position_click(250 + i as i32 * 112, 160);
        let p = placement::current();
        assert_eq!(p.edge, *edge);
        assert_eq!(p.offset, 5000);
        let a = placement::area();
        let mut r = zeroed();
        assert_ne!(GetWindowRect(settings::ROOT.get(), &mut r), 0);
        assert!(r.left >= a.left && r.top >= a.top && r.right <= a.right && r.bottom <= a.bottom);
        assert_eq!(r.right - r.left < r.bottom - r.top, edge.side());
        position_click(420, 310);
        assert!(placement::current().offset < 5000);
        position_click(515, 310);
        assert_eq!(placement::current().offset, 5000);
        UpdateWindow(settings::ROOT.get());
    }
    placement::dock(placement::Edge::Top);
    for id in 100..=104 {
        settings::action(id);
        assert_eq!(settings::expression(), id - 100);
        assert!(settings::eyes());
    }
    settings::action(100);
    TAB.set(3);
    for (i, (top, _, items)) in GROUPS.iter().enumerate() {
        for j in 0..items.len() {
            clock_click(GROUP_X + ITEM_W * j as i32 + 10, *top + 10);
            let f = clock::current();
            assert_eq!([f.twelve as usize, f.period, f.date][i], j);
            InvalidateRect(WIN.get(), null(), 0);
            UpdateWindow(WIN.get());
            UpdateWindow(settings::ROOT.get());
        }
    }
    clock_click(620, 205);
    assert!(!clock::current().seconds);
    clock_click(620, 205);
    assert!(clock::current().seconds);
    DestroyWindow(WIN.get());
}
use windows_sys::Win32::UI::Controls::{EM_SETLIMITTEXT, EM_SETSEL};
pub fn editing() -> bool {
    EDIT.get() != 0
}

#[test]
fn appearance_spacing() {
    for space in 0..=96 {
        let a = Appearance::new(space);
        assert!(a.skin + 75 + space / 24 + 22 <= a.board);
        assert!(a.board + 36 + 10 + space / 24 <= a.shape - 10 - space / 24 - 28);
        assert!(a.shape + 36 + 8 <= a.size - 16);
        assert!(a.size + 16 < a.switches);
        assert!(a.switches + 2 * a.row <= 472 + space - 12);
    }
}
pub unsafe fn organizer() {
    TAB.set(10);
    open();
}
fn row_height() -> i32 {
    53 + extra() / 5
}
fn organizer_rows() -> [(u8, i32, &'static str); 5] {
    let h = row_height();
    [
        (0, 80, "开机自启动桌面整理功能"),
        (4, 116 + h, "毛玻璃效果"),
        (8, 116 + 2 * h, "格子收起时，鼠标悬停标题栏自动展开"),
        (32, 116 + 3 * h, "移动和缩放时显示对齐辅助线并吸附"),
        (16, 152 + 4 * h, "双击桌面空白处隐藏桌面图标"),
    ]
}
unsafe fn organizer_page(g: &Canvas) {
    let rows = organizer_rows();
    let h = row_height();
    g.box_(176, 0, 520, 475 + extra(), 0, 0xffffff);
    g.text(198, 10, 470, 40, 17, 0x191919, false, "桌面整理");
    for (index, n, title) in [
        (0, 1, "开启设置"),
        (1, 3, "格子设置"),
        (4, 1, "桌面图标设置"),
    ] {
        let top = rows[index].1;
        g.text(198, top - 31, 460, 27, 14, 0x908b89, false, title);
        g.box_(198, top, 476, n * h, 15, 0xf6f6f6);
        for j in 1..n {
            g.box_(218, top + j * h, 434, 1, 0, 0xe5e5e5);
        }
    }
    for (bit, y, label) in rows {
        let on = board::organizer::active_setting(bit);
        let cy = y + h / 2;
        g.text(218, y, 394, h, 14, 0x191719, false, label);
        g.box_(
            611,
            cy - 11,
            43,
            22,
            11,
            if on { 0x272426 } else { 0xcacaca },
        );
        g.box_(if on { 634 } else { 613 }, cy - 9, 18, 18, 9, 0xffffff);
    }
}
