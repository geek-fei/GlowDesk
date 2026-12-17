//! Store a proportion of the free work area, so resolution changes keep the island visible.
use super::*;
const RANGE: i32 = 10000;
#[derive(Copy, Clone, Debug, PartialEq, Eq, Default)]
pub enum Edge {
    #[default]
    Top,
    Bottom,
    Left,
    Right,
}
use Edge::*;
pub const EDGES: [Edge; 4] = [Top, Bottom, Left, Right];
impl Edge {
    pub fn side(self) -> bool {
        matches!(self, Left | Right)
    }
    pub fn name(self) -> &'static str {
        match self {
            Top => "顶部",
            Bottom => "底部",
            Left => "左侧",
            Right => "右侧",
        }
    }
    pub fn axis(self, p: POINT) -> i32 {
        if self.side() {
            p.y
        } else {
            p.x
        }
    }
}
#[derive(Copy, Clone, Debug, PartialEq, Eq, Default)]
pub struct Position {
    pub edge: Edge,
    pub offset: i32,
    mx: i32,
    my: i32,
}
thread_local! {static POS:Cell<Position>=Cell::new(Position::default());}
pub fn current() -> Position {
    POS.get()
}
pub fn preview(p: Position) {
    POS.set(p);
}
impl Position {
    pub fn with_offset(offset: i32) -> Self {
        Self {
            offset: offset.clamp(0, RANGE),
            ..current()
        }
    }
    fn parse(s: &str) -> Option<Self> {
        let mut v = s.split_whitespace();
        let first = v.next()?;
        let mut number = || v.next()?.parse::<i32>().ok();
        let (edge, offset) = if first == "edge" {
            (*EDGES.get(number()? as usize)?, number()?)
        } else {
            let x = first.parse::<i32>().ok()?;
            let y = number()?;
            if !(0..=RANGE).contains(&x) || !(0..=RANGE).contains(&y) {
                return None;
            }
            let edge = nearest([y, RANGE - y, x, RANGE - x]);
            (edge, if edge.side() { y } else { x })
        };
        let (mx, my) = (number()?, number()?);
        if !(0..=RANGE).contains(&offset) || v.next().is_some() {
            return None;
        }
        Some(Self {
            edge,
            offset,
            mx,
            my,
        })
    }
    fn encode(self) -> String {
        format!(
            "edge {} {} {} {}",
            self.edge as usize, self.offset, self.mx, self.my
        )
    }
}
fn nearest(d: [i32; 4]) -> Edge {
    *EDGES.iter().min_by_key(|e| d[**e as usize]).unwrap()
}
fn file() -> Option<PathBuf> {
    Some(
        PathBuf::from(std::env::var_os("LOCALAPPDATA")?)
            .join("GlowDesk")
            .join("island-position.txt"),
    )
}
pub fn load(bottom: bool) {
    let fallback = Position {
        edge: if bottom { Bottom } else { Top },
        offset: 5000,
        ..Default::default()
    };
    POS.set(if settings::smoke() {
        fallback
    } else {
        file()
            .and_then(|p| std::fs::read_to_string(p).ok())
            .and_then(|s| Position::parse(&s))
            .unwrap_or(fallback)
    });
}
pub unsafe fn apply(pos: Position) {
    let h = settings::ROOT.get();
    POS.set(pos);
    island::place(h);
    if !settings::smoke()
        && !file().is_some_and(|p| {
            std::fs::create_dir_all(p.parent().unwrap()).is_ok()
                && std::fs::write(p, pos.encode()).is_ok()
        })
    {
        notice(h, "本次位置已生效，但无法保存。");
    }
}
pub unsafe fn dock(edge: Edge) {
    apply(Position {
        edge,
        offset: 5000,
        ..current()
    });
}
pub unsafe fn area() -> RECT {
    let p = current();
    let monitor = MonitorFromPoint(POINT { x: p.mx, y: p.my }, MONITOR_DEFAULTTOPRIMARY);
    work(monitor)
}
unsafe fn work(monitor: HMONITOR) -> RECT {
    let mut info: MONITORINFO = zeroed();
    info.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
    if GetMonitorInfoW(monitor, &mut info) == 0 {
        SystemParametersInfoW(
            SPI_GETWORKAREA,
            0,
            (&mut info.rcWork as *mut RECT).cast(),
            0,
        );
    }
    info.rcWork
}
pub fn origin(p: Position, a: RECT, w: i32, h: i32, pad: i32) -> (i32, i32) {
    let dx = (a.right - a.left - w - 2 * pad).max(0);
    let dy = (a.bottom - a.top - h - 2 * pad).max(0);
    let along = |span: i32| (p.offset * span + 5000) / RANGE;
    let (x, y) = match p.edge {
        Top => (along(dx), 0),
        Bottom => (along(dx), dy),
        Left => (0, along(dy)),
        Right => (dx, along(dy)),
    };
    (a.left + pad + x, a.top + pad + y)
}
pub fn slide(mut p: Position, a: RECT, axis: i32, length: i32, pad: i32, snap: bool) -> Position {
    let (start, end) = if p.edge.side() {
        (a.top, a.bottom)
    } else {
        (a.left, a.right)
    };
    let span = (end - start - length - 2 * pad).max(1);
    let offset = ((axis - start - pad).clamp(0, span) * RANGE + span / 2) / span;
    p.offset = if snap && (offset - 5000).abs() <= if p.offset == 5000 { 180 } else { 100 } {
        5000
    } else {
        offset
    };
    p.mx = (a.left + a.right) / 2;
    p.my = (a.top + a.bottom) / 2;
    p
}
fn target(edge: Edge, a: RECT, pt: POINT, dpi: i32, crossed: bool) -> Edge {
    let d = [pt.y - a.top, a.bottom - pt.y, pt.x - a.left, a.right - pt.x].map(|v| v.max(0));
    let candidate = nearest(d);
    let near = d[candidate as usize];
    let here = d[edge as usize];
    if crossed || (near <= 64 * dpi / 96 && near + 24 * dpi / 96 < here) {
        return candidate;
    }
    if edge.side() {
        let opposite = if edge == Left { Right } else { Left };
        if d[opposite as usize] + (a.right - a.left) * 7 / 100 < here {
            return opposite;
        }
    }
    edge
}
pub unsafe fn drag_area(pt: POINT, dpi: i32) -> (RECT, Edge, bool) {
    let a = work(MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST));
    let old = area();
    let crossed = old.left != a.left || old.top != a.top;
    let edge = target(current().edge, a, pt, dpi, crossed);
    (a, edge, crossed)
}
#[test]
fn edge_geometry() {
    let a = RECT {
        left: -1920,
        right: 0,
        top: 0,
        bottom: 1040,
    };
    for edge in EDGES {
        let p = Position {
            edge,
            offset: 5000,
            mx: -960,
            my: 520,
        };
        assert_eq!(Position::parse(&p.encode()), Some(p));
        let (x, y) = origin(p, a, 244, 34, 6);
        assert_eq!(
            (x, y),
            match edge {
                Top => (-1082, 6),
                Bottom => (-1082, 1000),
                Left => (-1914, 503),
                Right => (-250, 503),
            }
        );
        let axis = if edge.side() { y } else { x };
        let length = if edge.side() { 34 } else { 244 };
        assert_eq!(slide(p, a, axis + 5, length, 6, true).offset, 5000);
        assert_eq!(slide(p, a, -9999, length, 6, true).offset, 0);
        assert_eq!(slide(p, a, 9999, length, 6, true).offset, 10000);
    }
    assert_eq!(Position::parse("0 4600 0 0").unwrap().edge, Left);
    assert_eq!(Position::parse("10000 10000 0 0").unwrap().edge, Bottom);
    assert_eq!(target(Top, a, POINT { x: -1915, y: 14 }, 96, false), Top);
    assert_eq!(target(Top, a, POINT { x: -1915, y: 180 }, 96, false), Left);
    assert_eq!(target(Left, a, POINT { x: -100, y: 500 }, 96, false), Right);
}
