use super::*;
use windows_sys::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};

#[derive(Copy, Clone, PartialEq, Debug)]
enum Item {
    Battery,
    Eyes,
    Time,
    Date,
    Music,
    Focus,
}
use Item::*;
type Order = [Item; 6];
const DEFAULT: Order = [Battery, Eyes, Time, Date, Music, Focus];
impl Item {
    fn key(self) -> &'static str {
        match self {
            Battery => "battery",
            Eyes => "eyes",
            Time => "time",
            Date => "date",
            Music => "music",
            Focus => "focus",
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq)]
struct Layout {
    order: Order,
    time: bool,
}
impl Layout {
    fn parse(s: &str) -> Self {
        let mut order = DEFAULT;
        let mut n = 0;
        for key in s.split_whitespace() {
            if let Some(i) = order[n..].iter().position(|v| v.key() == key) {
                order[n..=n + i].rotate_right(1);
                n += 1;
            }
        }
        Self {
            order,
            time: !s.split_whitespace().any(|k| k == "hide-time"),
        }
    }
    fn encode(self) -> String {
        let mut text = self.order.map(Item::key).join(" ");
        if !self.time {
            text.push_str(" hide-time")
        }
        text
    }
}
#[derive(Clone, Copy)]
struct Move {
    from: usize,
    to: usize,
    offset: i32,
    left: i32,
}
thread_local! {
 static LAYOUT:Cell<Layout>=const{Cell::new(Layout{order:DEFAULT,time:true})};
 static MOVE:Cell<Option<Move>>=const{Cell::new(None)};
}
fn path() -> Option<PathBuf> {
    Some(PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join("GlowDesk/resident.txt"))
}
pub fn load() {
    if !settings::smoke() {
        if let Some(data) = path().and_then(|p| std::fs::read_to_string(p).ok()) {
            LAYOUT.set(Layout::parse(&data))
        }
    }
}
fn preview() -> Layout {
    let mut v = LAYOUT.get();
    if let Some(d) = MOVE.get() {
        if d.from < d.to {
            v.order[d.from..=d.to].rotate_left(1)
        } else {
            v.order[d.to..=d.from].rotate_right(1)
        }
    }
    v
}
unsafe fn refresh(h: HWND) {
    InvalidateRect(h, null(), 0);
    let root = settings::ROOT.get();
    if root != 0 {
        InvalidateRect(root, null(), 0);
    }
}
unsafe fn save(h: HWND, v: Layout) {
    if settings::smoke()
        || path().is_some_and(|p| {
            std::fs::create_dir_all(p.parent().unwrap()).is_ok()
                && std::fs::write(p, v.encode()).is_ok()
        })
    {
        LAYOUT.set(v);
    } else {
        notice(h, "无法保存常驻设置，已恢复原配置。")
    }
    refresh(h);
}
const LEFT: i32 = 225;
const SLOT: i32 = 70;
pub unsafe fn press(h: HWND, x: i32, y: i32) -> bool {
    if !(LEFT..LEFT + 6 * SLOT).contains(&x) || !(106..146).contains(&y) {
        return false;
    }
    let index = (x - LEFT) / SLOT;
    SetCapture(h);
    if GetCapture() == h {
        MOVE.set(Some(Move {
            from: index as usize,
            to: index as usize,
            offset: (x - LEFT) % SLOT,
            left: LEFT + index * SLOT,
        }));
        refresh(h);
    }
    true
}
pub unsafe fn motion(h: HWND, x: i32) {
    if let Some(mut d) = MOVE.get() {
        d.left = (x - d.offset).clamp(LEFT, LEFT + 5 * SLOT);
        d.to = ((d.left - LEFT + SLOT / 2) / SLOT) as usize;
        MOVE.set(Some(d));
        SetCursor(LoadCursorW(0, IDC_SIZEWE));
        refresh(h);
    }
}
pub unsafe fn finish(h: HWND, commit: bool) -> bool {
    let v = preview();
    if MOVE.take().is_none() {
        return false;
    }
    if GetCapture() == h {
        ReleaseCapture();
    }
    SetCursor(LoadCursorW(0, IDC_ARROW));
    if commit && v != LAYOUT.get() {
        save(h, v)
    } else {
        refresh(h)
    }
    true
}
pub unsafe fn click(h: HWND, x: i32, y: i32) {
    let mut v = LAYOUT.get();
    if (576..657).contains(&x) && (69..98).contains(&y) {
        v.order = DEFAULT;
    } else if (198..672).contains(&x)
        && (189 + panel::extra() / 4..239 + panel::extra() * 3 / 8).contains(&y)
    {
        v.time = !v.time;
    } else {
        return;
    }
    save(h, v);
}
#[derive(Clone, Copy)]
pub(super) struct Power {
    pub ac: bool,
    percent: u8,
}
pub(super) unsafe fn battery() -> Option<Power> {
    if !settings::show_power() {
        return None;
    }
    let mut p: SYSTEM_POWER_STATUS = zeroed();
    if GetSystemPowerStatus(&mut p) == 0 || p.BatteryFlag & 128 != 0 || p.BatteryLifePercent > 100 {
        return None;
    }
    Some(Power {
        ac: p.ACLineStatus == 1,
        percent: p.BatteryLifePercent,
    })
}
pub unsafe fn panel(g: &Canvas) {
    let pad = panel::extra() / 8;
    let ink = 0x37281d;
    let gray = 0x706359;
    g.text(202, 43, 460, 24, 12, gray, false, "岛上显示");
    g.box_(198, 69, 474, 221 + panel::extra() / 2, 12, 0xffffff);
    g.text(215, 70, 260, 28, 13, ink, false, "常驻顺序");
    g.box_(578, 74, 77, 21, 8, 0xefeae6);
    g.text(578, 74, 77, 21, 12, ink, true, "恢复默认");
    g.box_(215, 100, 440, 62 + pad, 10, 0x201914);
    g.box_(223, 110, 424, 32, 16, 0xf1efed);
    let layout = preview();
    let power = battery();
    let mut t = zeroed();
    GetLocalTime(&mut t);
    let mut indices = [0, 1, 2, 3, 4, 5];
    if let Some(d) = MOVE.get() {
        indices[d.to..].rotate_left(1)
    }
    for i in indices {
        let item = layout.order[i];
        let moving = MOVE.get().filter(|d| d.to == i);
        let left = moving.map_or(LEFT + i as i32 * SLOT, |d| d.left);
        if moving.is_some() {
            g.box_(left, 109, SLOT, 34, 12, 0xffe2c9)
        }
        let active = match item {
            Time => layout.time,
            Date => clock::current().date != 0,
            Music => settings::music() && media::playing(),
            Focus => focus::progress().is_some(),
            Battery => power.is_some(),
            Eyes => settings::eyes(),
        };
        let color = if active { ink } else { 0xb9b3ac };
        let cx = left + 35;
        match item {
            Battery if power.is_some_and(|p| !p.ac) => g.text(
                left,
                110,
                SLOT,
                32,
                12,
                color,
                true,
                &format!("{}%", power.unwrap().percent),
            ),
            Battery => g.surface.power_symbol(
                g.s(cx),
                g.s(126),
                g.dpi,
                if active { 0x399c0c } else { color },
            ),
            Eyes => {
                for dx in [-5, 5] {
                    g.box_(cx + dx - 2, 122, 4, 9, 2, color)
                }
            }
            Music => {
                for (k, height) in [6, 11, 16, 9, 5].into_iter().enumerate() {
                    g.box_(cx - 9 + k as i32 * 4, 126 - height / 2, 2, height, 1, color)
                }
            }
            Time => g.text(
                left,
                110,
                SLOT,
                32,
                12,
                color,
                true,
                &format!("{:02}:{:02}:{:02}", t.wHour, t.wMinute, t.wSecond),
            ),
            Date => g.text(
                left,
                110,
                SLOT,
                32,
                11,
                color,
                true,
                &format!("{}月{}日", t.wMonth, t.wDay),
            ),
            Focus => g.text(left, 110, SLOT, 32, 12, color, true, &focus::compact_time()),
        }
    }
    g.text(
        215,
        142 + pad / 2,
        440,
        19,
        11,
        0xccc2b9,
        true,
        "按住组件左右拖动",
    );
    g.text(
        215,
        163 + pad,
        440,
        26,
        12,
        gray,
        false,
        "灰色组件暂未显示，位置会保留。按 Esc 取消拖动。",
    );
    for (y, label, note, on) in [
        (
            189 + panel::extra() / 4,
            "时间",
            "关闭后仍可在展开顶栏查看",
            layout.time,
        ),
        (
            239 + panel::extra() * 3 / 8,
            "电脑电量",
            "显示电池电量，接通电源时显示闪电，无电池时隐藏",
            settings::show_power(),
        ),
    ] {
        g.box_(215, y, 440, 1, 0, 0xf0ece8);
        g.text(215, y + 4 + pad / 2, 360, 22, 13, ink, false, label);
        g.text(215, y + 24 + pad / 2, 385, 22, 12, gray, false, note);
        panel::switch(g, y + 25 + pad / 2, on);
    }
}
#[test]
fn saved_order() {
    let v = Layout::parse("music time time stale eyes hide-time");
    assert_eq!(v.order, [Music, Time, Eyes, Battery, Date, Focus]);
    assert!(!v.time);
    assert_eq!(Layout::parse(&v.encode()), v);
}

pub(super) struct Row {
    items: Vec<(Item, i32)>,
    power: Option<Power>,
    countdown: Option<f32>,
    timer: String,
}
const GAP: i32 = 8;
const PAD: i32 = 12;
impl Row {
    pub(super) fn width(&self) -> i32 {
        let n = self.items.len() as i32;
        (self.items.iter().map(|i| i.1).sum::<i32>() + 2 * PAD + GAP * (n - 1).max(0)).max(56)
    }
}
#[allow(clippy::too_many_arguments)]
unsafe fn measure(
    dpi: i32,
    vertical: bool,
    v: Layout,
    power: Option<Power>,
    eyes: bool,
    countdown: Option<f32>,
    time: &str,
    date: &str,
    lunar: &str,
    mode: usize,
    playing: bool,
) -> Row {
    let timer = if countdown.is_some() {
        focus::compact_time()
    } else {
        String::new()
    };
    let text = |s: &str, size: i32| {
        (surface::text_width(s, (size * dpi + 48) / 96, 400) * 96 + dpi - 1) / dpi + 4
    };
    let visible = |item: Item| match item {
        Battery => power.is_some(),
        Eyes => eyes,
        Time => v.time,
        Date => mode != 0,
        Music => playing,
        Focus => countdown.is_some(),
    };
    let mut items = Vec::new();
    for item in v.order {
        if !visible(item) {
            continue;
        }
        let size = if vertical {
            match item {
                Battery => 18,
                Eyes => 29,
                Time => {
                    if time.contains(' ') {
                        48
                    } else {
                        37
                    }
                }
                Date => 34,
                Music => 18,
                Focus => 17,
            }
        } else {
            match item {
                Battery if power.unwrap().ac => 20,
                Battery => text("100%", 11),
                Eyes => 38,
                Time => text(time, if time.contains(' ') { 13 } else { 14 }),
                Date => match mode {
                    1 => text(lunar, 11),
                    3 => text(date, 11).max(text(lunar, 11)),
                    _ => text(date, 11),
                },
                Music => 23,
                Focus => text(&timer, 12).max(38),
            }
        };
        items.push((item, size));
    }
    Row {
        items,
        power,
        countdown,
        timer,
    }
}
pub(super) unsafe fn layout(
    dpi: i32,
    time: &str,
    date: &str,
    lunar: &str,
    mode: usize,
    playing: bool,
) -> Row {
    measure(
        dpi,
        side(),
        preview(),
        battery(),
        show_eyes(),
        focus::progress(),
        time,
        date,
        lunar,
        mode,
        playing,
    )
}
#[allow(clippy::too_many_arguments)]
pub(super) unsafe fn draw(
    g: &Canvas,
    x: i32,
    y: i32,
    time: &str,
    date: &str,
    lunar: &str,
    mode: usize,
    row: Row,
) {
    let Row {
        mut items,
        power,
        countdown,
        timer,
    } = row;
    let colors = theme::current();
    let vertical = side();
    let available = if vertical {
        HEIGHT - 4
    } else {
        compact_width() - 8
    };
    let mut total = items.iter().map(|s| s.1).sum::<i32>();
    let cramped = !vertical && total > available;
    if total > available {
        if vertical {
            for (item, size) in &mut items {
                *size = match item {
                    Time => 39,
                    Date => 26,
                    _ => *size,
                };
            }
        } else {
            // Collapse spacing first. Only abbreviate text when the work area is too narrow.
            let mut deficit = total - available;
            for (item, size) in &mut items {
                let min = match item {
                    Time => 54,
                    Date => 44,
                    Focus => 34,
                    _ => *size,
                };
                let cut = deficit.min((*size - min).max(0));
                *size -= cut;
                deficit -= cut;
            }
            if deficit > 0 {
                let sum = available + deficit;
                for (_, size) in &mut items {
                    *size = (*size * available / sum).max(1)
                }
            }
        }
        total = items.iter().map(|s| s.1).sum();
    }
    if items.is_empty() {
        g.box_(
            x + if vertical {
                19
            } else {
                compact_width() / 2 - 4
            },
            y + 15,
            8,
            4,
            2,
            colors.muted,
        );
        return;
    }
    let gap = if vertical {
        ((available - total) / (items.len() as i32 + 1)).clamp(0, 10)
    } else {
        ((available - total) / (items.len() as i32 - 1).max(1)).clamp(0, GAP)
    };
    let mut pos = (available - total - gap * (items.len() as i32 - 1)) / 2;
    for (item, size) in items {
        let (l, top, w, h) = if vertical {
            (x + 23 - SIDE / 2, y + pos, SIDE, size)
        } else {
            (x + 4 + pos, y, size, BAR)
        };
        let cx = l + w / 2;
        let cy = top + h / 2;
        match item {
            Battery => {
                let p = power.unwrap();
                if p.ac {
                    g.surface.power_symbol(g.s(cx), g.s(cy), g.dpi, 0x39be2c)
                } else {
                    g.text(
                        l,
                        top,
                        w,
                        h,
                        11,
                        colors.text,
                        true,
                        &format!("{}%", p.percent),
                    )
                }
            }
            Eyes => {
                if let Some(gaze) = EYES.get() {
                    draw_eyes(g, cx - 23, cy - 17, gaze)
                }
            }
            Music => music::bars(g, cx, cy, true),
            Focus => {
                g.text(
                    l,
                    top,
                    w,
                    h,
                    if w <= 36 { 10 } else { 12 },
                    colors.accent,
                    true,
                    &timer,
                );
                g.box_(
                    l + 2,
                    top + h - 3,
                    ((w - 4) as f32 * countdown.unwrap()) as i32,
                    2,
                    1,
                    colors.accent,
                );
            }
            Time => {
                let (period, digits) = time.split_once(' ').unwrap_or(("", time));
                if vertical {
                    let mut lines = Vec::new();
                    if !period.is_empty() {
                        lines.push(period)
                    }
                    lines.extend(digits.split(':'));
                    let step = h / lines.len() as i32;
                    for (i, line) in lines.iter().enumerate() {
                        g.text(
                            l,
                            top + i as i32 * step,
                            w,
                            step,
                            step.clamp(9, 15),
                            colors.text,
                            true,
                            line,
                        )
                    }
                } else if cramped && !period.is_empty() && w < 90 {
                    g.text(l, top, w, 15, 11, colors.muted, true, period);
                    g.text(l, top + 14, w, 18, 13, colors.text, true, digits);
                } else {
                    g.text(
                        l,
                        top,
                        w,
                        h,
                        if period.is_empty() { 14 } else { 13 },
                        colors.text,
                        true,
                        time,
                    )
                }
            }
            Date => {
                let short = date
                    .split_whitespace()
                    .next()
                    .unwrap_or(date)
                    .replace('月', "/")
                    .replace('日', "");
                let solar = if cramped && w <= 54 { &short } else { date };
                if vertical {
                    let (a, b) = if mode == 1 {
                        lunar
                            .split_once('月')
                            .map(|(a, b)| (format!("{a}月"), b.to_owned()))
                            .unwrap_or((lunar.to_owned(), String::new()))
                    } else if mode == 3 {
                        (
                            short,
                            lunar
                                .chars()
                                .rev()
                                .take(2)
                                .collect::<Vec<_>>()
                                .into_iter()
                                .rev()
                                .collect(),
                        )
                    } else {
                        (
                            short,
                            date.split_whitespace().last().unwrap_or("").to_string(),
                        )
                    };
                    g.text(l, top, w, h / 2, 10, colors.muted, true, &a);
                    g.text(l, cy, w, h / 2, 10, colors.muted, true, &b);
                } else if mode == 3 {
                    g.text(l, top + 2, w, 15, 11, colors.muted, true, solar);
                    g.text(
                        l,
                        top + 17,
                        w,
                        15,
                        if cramped && w <= 54 { 9 } else { 11 },
                        colors.muted,
                        true,
                        lunar,
                    );
                } else {
                    g.text(
                        l,
                        top,
                        w,
                        h,
                        if cramped && w <= 54 { 10 } else { 11 },
                        colors.muted,
                        true,
                        if mode == 1 { lunar } else { solar },
                    )
                }
            }
        }
        pos += size + gap;
    }
}

pub unsafe fn smoke(h: HWND) {
    assert!(settings::smoke());
    let scale = |n: i32| (n * GetDpiForWindow(h) as i32 / 96) as isize;
    let pt = |x, y| (scale(y) << 16) | scale(x);
    let tap = |p| {
        SendMessageW(h, WM_LBUTTONDOWN, 1, p);
        SendMessageW(h, WM_LBUTTONUP, 0, p);
    };
    for cancel in [true, false] {
        SendMessageW(h, WM_LBUTTONDOWN, 1, pt(260, 126));
        SendMessageW(h, WM_MOUSEMOVE, 1, pt(610, 126));
        assert_eq!(preview().order[5], Battery);
        UpdateWindow(h);
        if cancel {
            SendMessageW(h, WM_KEYDOWN, 27, 0);
        }
        SendMessageW(h, WM_LBUTTONUP, 0, pt(610, 126));
        assert_eq!(LAYOUT.get().order == DEFAULT, cancel);
    }
    tap(pt(638, 214 + panel::extra() / 4));
    assert!(!LAYOUT.get().time);
    tap(pt(614, 85));
    assert_eq!(LAYOUT.get().order, DEFAULT);
    assert!(!LAYOUT.get().time);
    tap(pt(638, 214 + panel::extra() / 4));
    assert!(LAYOUT.get().time);
}

#[test]
fn adaptive_width() {
    unsafe {
        for dpi in [77, 96, 120, 144, 192, 269] {
            let date = "12月31日 周四";
            let lunar = "闰十一月二十九";
            let time = "下午 12:58:59";
            let row = |clock: &str, mode, all: bool| {
                measure(
                    dpi,
                    false,
                    Layout {
                        order: DEFAULT,
                        time: true,
                    },
                    all.then_some(Power {
                        ac: false,
                        percent: 100,
                    }),
                    all,
                    all.then_some(0.5),
                    clock,
                    date,
                    lunar,
                    mode,
                    all,
                )
            };
            let short = row("8:09", 0, false);
            let long = row(time, 0, false);
            let both = row(time, 3, false);
            let full = row(time, 3, true);
            assert!(
                short.width() < long.width()
                    && long.width() < both.width()
                    && both.width() < full.width()
            );
            assert_eq!(full.items.len(), 6);
            assert!(full.width() > 244);
            eprintln!(
                "dpi={dpi} logical widths: {} {} {} {}",
                short.width(),
                long.width(),
                both.width(),
                full.width()
            );
            for (item, label, size) in [
                (Time, time, 13),
                (Date, date, 11),
                (Date, lunar, 11),
                (Battery, "100%", 11),
                (Focus, full.timer.as_str(), 12),
            ] {
                let span = full.items.iter().find(|v| v.0 == item).unwrap().1;
                surface::assert_fits(label, (size * dpi + 48) / 96, 400, span * dpi / 96);
            }
            let title = "这是一段用于验证收起状态的长歌名 · A Long Title (Live Version)";
            let px = 11 * dpi / 96;
            let needed = (surface::text_width(title, px, 600) * 96 + dpi - 1) / dpi + 6;
            assert!(needed + 116 > 348);
            surface::assert_fits(title, px, 600, needed * dpi / 96);
            let area = RECT {
                left: 0,
                top: 0,
                right: 1920,
                bottom: 1080,
            };
            assert!(full.width() < width_limit(area, dpi));
            assert!(width_limit(RECT { right: 200, ..area }, dpi) * dpi / 96 < 200);
        }
    }
}
