use super::*;
#[derive(Clone, Copy)]
pub struct Palette {
    pub name: &'static str,
    pub surface: u32,
    pub header: u32,
    pub edge: u32,
    pub hover: u32,
    pub text: u32,
    pub muted: u32,
    pub accent: u32,
    pub alpha: u8,
}
// Store swatches as RGB here, then convert once to Win32 COLORREF.
const fn rgb(v: u32) -> u32 {
    v.swap_bytes() >> 8
}
const fn palette(name: &'static str, c: [u32; 7], alpha: u8) -> Palette {
    Palette {
        name,
        surface: rgb(c[0]),
        header: rgb(c[1]),
        edge: rgb(c[2]),
        hover: rgb(c[3]),
        text: rgb(c[4]),
        muted: rgb(c[5]),
        accent: rgb(c[6]),
        alpha,
    }
}
const DEFAULT: usize = 0;
pub const ALL: [Palette; 4] = [
    palette(
        "经典黑",
        [
            0x000000, 0x111111, 0x343434, 0x303030, 0xffffff, 0xc3c3c8, 0x8dccff,
        ],
        255,
    ),
    palette(
        "奶油",
        [
            0xfff3e4, 0xffe8cc, 0xd9b890, 0xf8d7af, 0x2e2016, 0x73543a, 0xc45708,
        ],
        251,
    ),
    palette(
        "浅色玻璃",
        [
            0xffffff, 0xf4f7fc, 0xc4ccd8, 0xdce8fa, 0x16161a, 0x4a5364, 0x0a70e6,
        ],
        226,
    ),
    palette(
        "深色玻璃",
        [
            0x111214, 0x1d1e20, 0x454648, 0x353639, 0xfafafa, 0xc5c8d0, 0x7cc1ff,
        ],
        223,
    ),
];
#[derive(Clone, Copy)]
pub enum Target {
    Island,
    Board,
}
thread_local! {static PICK:Cell<[usize;2]>=const{Cell::new([DEFAULT;2])};}
fn path() -> Option<PathBuf> {
    Some(
        PathBuf::from(std::env::var_os("LOCALAPPDATA")?)
            .join("GlowDesk")
            .join("colors.txt"),
    )
}
fn parse(s: &str) -> [usize; 2] {
    let mut fields = s.split_whitespace().map(|v| {
        v.parse::<usize>()
            .ok()
            .filter(|i| *i < ALL.len())
            .unwrap_or(DEFAULT)
    });
    let island = fields.next().unwrap_or(DEFAULT);
    [island, fields.next().unwrap_or(island)]
}
pub fn selected(target: Target) -> usize {
    PICK.get()[target as usize]
}
pub fn current() -> Palette {
    ALL[selected(Target::Island)]
}
pub fn board_palette() -> Palette {
    ALL[selected(Target::Board)]
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Body {
    pub notch: bool,
    pub size: i32,
    pub minimal: bool,
}
const BODY_DEFAULT: Body = Body {
    notch: false,
    size: 100,
    minimal: false,
};
thread_local! {static BODY:Cell<Body>=const{Cell::new(BODY_DEFAULT)};}
pub fn body() -> Body {
    BODY.get()
}
fn body_path() -> Option<PathBuf> {
    Some(path()?.with_file_name("body.txt"))
}
fn parse_body(s: &str) -> Option<Body> {
    let mut fields = s.split_whitespace();
    let notch = fields.next()?.parse().ok()?;
    let size = fields.next()?.parse::<i32>().ok()?;
    let minimal = fields.next()?.parse().ok()?;
    ((80..=140).contains(&size) && size % 5 == 0).then_some(Body {
        notch,
        size,
        minimal,
    })
}
pub unsafe fn apply(b: Body, save: bool) {
    let h = settings::ROOT.get();
    if save
        && !settings::smoke()
        && !body_path().is_some_and(|p| {
            std::fs::create_dir_all(p.parent().unwrap()).is_ok()
                && std::fs::write(p, format!("{} {} {}", b.notch, b.size, b.minimal)).is_ok()
        })
    {
        notice(h, "未能保存岛体设置，请检查配置目录。");
    }
    if BODY.replace(b) != b {
        island::place(h);
    }
}
pub unsafe fn init(h: HWND) {
    if !settings::smoke() {
        if let Some(b) = body_path()
            .and_then(|p| std::fs::read_to_string(p).ok())
            .and_then(|s| parse_body(&s))
        {
            BODY.set(b);
        }
    }
    if !settings::smoke() {
        if let Some(s) = path().and_then(|p| std::fs::read_to_string(p).ok()) {
            PICK.set(parse(&s));
        }
    }
    SetLayeredWindowAttributes(h, 0, current().alpha, LWA_ALPHA);
}
pub unsafe fn select(target: Target, index: usize) {
    let mut picks = PICK.get();
    picks[target as usize] = index;
    let h = settings::ROOT.get();
    if !settings::smoke()
        && !path().is_some_and(|p| {
            std::fs::create_dir_all(p.parent().unwrap()).is_ok()
                && std::fs::write(p, format!("{} {}", picks[0], picks[1])).is_ok()
        })
    {
        notice(h, "未能保存配色，请检查配置目录。");
        return;
    }
    PICK.set(picks);
    match target {
        Target::Island => {
            SetLayeredWindowAttributes(h, 0, current().alpha, LWA_ALPHA);
            InvalidateRect(h, null(), 0);
        }
        Target::Board => board::recolor(),
    }
}
#[test]
fn independent_palettes() {
    assert_eq!(ALL[DEFAULT].name, "经典黑");
    for i in 0..ALL.len() {
        assert_eq!(parse(&i.to_string()), [i, i]);
        for j in 0..ALL.len() {
            assert_eq!(parse(&format!("{i} {j}")), [i, j]);
        }
    }
    assert_eq!(parse("7 2"), [DEFAULT, 2]);
    assert_eq!(parse("3 bad"), [3, DEFAULT]);
    assert_eq!(parse(""), [DEFAULT; 2]);
}
