use super::*;
use windows_sys::Win32::System::LibraryLoader::GetProcAddress;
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
pub const BOARD: [Palette; 4] = [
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
pub const CLOUD: usize = 4;
pub const STARS: usize = 5;
pub const LENS: usize = 6;
pub const SEA: usize = 7;
pub const ALL: [Palette; 8] = [
    Palette {
        name: "经典",
        ..BOARD[0]
    },
    BOARD[1],
    Palette {
        name: "毛玻璃·浅",
        alpha: 205,
        ..BOARD[2]
    },
    Palette {
        name: "毛玻璃·深",
        alpha: 203,
        ..BOARD[3]
    },
    palette(
        "悬浮云",
        [
            0x383a41, 0x373940, 0x595c68, 0x646773, 0xffffff, 0xe4e6ef, 0xc1dcff,
        ],
        210,
    ),
    palette(
        "星雨",
        [
            0x06070e, 0x12131c, 0x272939, 0x292a3b, 0xffffff, 0xc9cde3, 0xa8baff,
        ],
        255,
    ),
    palette(
        "玻璃透镜",
        [
            0x121d2b, 0x1e2531, 0x455865, 0x364859, 0xffffff, 0xe1efff, 0x94dcff,
        ],
        190,
    ),
    palette(
        "深海",
        [
            0x081435, 0x12244a, 0x293956, 0x234065, 0xf5faff, 0xc7dcff, 0x70d6ff,
        ],
        247,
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
    let board = fields.next().unwrap_or(island);
    [island, if board < BOARD.len() { board } else { DEFAULT }]
}
pub fn selected(target: Target) -> usize {
    PICK.get()[target as usize]
}
pub fn current() -> Palette {
    let skin = selected(Target::Island);
    let mut p = ALL[skin];
    if skin == CLOUD && settings::music() {
        if let Some(pixels) = media::current().and_then(|t| t.cover) {
            let mut sum = [0u32; 3];
            let mut n = 0;
            for px in pixels.chunks_exact(4).step_by(41) {
                for i in 0..3 {
                    sum[i] += px[2 - i] as u32;
                }
                n += 1;
            }
            if n > 0 {
                let [r, g, b] = sum.map(|c| 24 + c / (n * 3));
                p.surface = r | (g << 8) | (b << 16);
            }
        }
    }
    p
}
pub fn board_palette() -> Palette {
    BOARD[selected(Target::Board)]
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
unsafe fn apply_surface(h: HWND) {
    let skin = selected(Target::Island);
    SetLayeredWindowAttributes(h, 0, ALL[skin].alpha, LWA_ALPHA);
    // Optional Windows backdrop blur. Retain the translucent tint on older systems.
    #[repr(C)]
    struct Attribute {
        kind: u32,
        data: *const i32,
        size: usize,
    }
    let user = GetModuleHandleW(wide("user32.dll").as_ptr());
    if let Some(proc) = GetProcAddress(user, b"SetWindowCompositionAttribute\0".as_ptr()) {
        let set: unsafe extern "system" fn(HWND, *const Attribute) -> i32 =
            std::mem::transmute(proc);
        let policy = [
            if matches!(skin, 2 | 3 | LENS) {
                3i32
            } else {
                0
            },
            0,
            0,
            0,
        ];
        let attr = Attribute {
            kind: 19,
            data: policy.as_ptr(),
            size: std::mem::size_of_val(&policy),
        };
        set(h, &attr);
    }
    if matches!(skin, STARS | LENS | SEA) {
        SetTimer(h, 11, 33, None);
    } else {
        KillTimer(h, 11);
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
    apply_surface(h);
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
            apply_surface(h);
            InvalidateRect(h, null(), 0);
        }
        Target::Board => board::recolor(),
    }
}
#[test]
fn independent_palettes() {
    assert_eq!(ALL[DEFAULT].name, "经典");
    for i in 0..ALL.len() {
        if i < BOARD.len() {
            assert_eq!(parse(&i.to_string()), [i, i]);
        }
        for j in 0..BOARD.len() {
            assert_eq!(parse(&format!("{i} {j}")), [i, j]);
        }
    }
    assert_eq!(parse("8 2"), [DEFAULT, 2]);
    assert_eq!(parse("3 7"), [3, DEFAULT]);
    assert_eq!(parse(""), [DEFAULT; 2]);
}
