use super::*;

const LABELS: [&str; 8] = [
    "全部", "excel", "word", "pdf", "ppt", "文本", "图片", "其他",
];
const EXCEL: usize = 1;
const WORD: usize = 2;
const PDF: usize = 4;
const PPT: usize = 8;
const TEXT: usize = 16;
const IMAGE: usize = 32;
const OTHER: usize = 64;

fn kind(p: &std::path::Path) -> usize {
    let ext = p
        .extension()
        .unwrap_or_default()
        .to_string_lossy()
        .to_ascii_lowercase();
    let bit = match ext.as_str() {
        "xls" | "xlsx" | "xlsm" | "xlsb" | "xlt" | "xltx" | "xltm" | "csv" | "et" | "ods" => EXCEL,
        "doc" | "docx" | "docm" | "dot" | "dotx" | "dotm" | "wps" | "odt" => WORD,
        "pdf" => PDF,
        "ppt" | "pptx" | "pptm" | "pps" | "ppsx" | "ppsm" | "pot" | "potx" | "dps" | "odp" => PPT,
        "txt" | "md" | "log" | "rtf" | "text" => TEXT,
        "jpg" | "jpeg" | "jfif" | "png" | "gif" | "bmp" | "webp" | "svg" | "ico" | "tif"
        | "tiff" | "heic" | "heif" | "avif" => IMAGE,
        _ => return OTHER,
    };
    if p.is_dir() {
        OTHER
    } else {
        bit
    }
}

pub(super) fn visible(c: &Card) -> Vec<PathBuf> {
    let mask = c.filter.get();
    c.files
        .borrow()
        .iter()
        .filter(|p| mask == 0 || mask & kind(p) != 0)
        .cloned()
        .collect()
}

// Zero represents the exclusive “全部” choice.
fn choice(i: usize) -> usize {
    (1 << i) >> 1
}
fn toggle(mask: usize, i: usize) -> usize {
    let next = mask ^ choice(i);
    if i == 0 || next == 127 {
        0
    } else {
        next
    }
}
fn cell(i: usize) -> (i32, i32) {
    ([15, 90, 164, 239][i % 4], if i < 4 { 50 } else { 97 })
}

pub(super) unsafe fn open(owner: HWND, c: &Card) -> HWND {
    let class = wide("GlowDesk.FileFilter");
    let wc = WNDCLASSW {
        lpfnWndProc: Some(proc),
        hInstance: GetModuleHandleW(null()),
        lpszClassName: class.as_ptr(),
        hCursor: LoadCursorW(0, IDC_ARROW),
        ..zeroed()
    };
    RegisterClassW(&wc);
    let mut r = zeroed();
    GetWindowRect(owner, &mut r);
    let a = work_area();
    let w = unit(owner, 320);
    let height = unit(owner, 179);
    let x = (r.right - w).max(a.left).min((a.right - w).max(a.left));
    let mut y = r.top + unit(owner, HEADER);
    if y + height > a.bottom {
        y = r.top - height;
    }
    let h = CreateWindowExW(
        WS_EX_LAYERED | WS_EX_TOOLWINDOW,
        class.as_ptr(),
        wide("文件类型").as_ptr(),
        WS_POPUP,
        x,
        y.max(a.top),
        w,
        height,
        owner,
        0,
        wc.hInstance,
        null(),
    );
    if h == 0 {
        notice(owner, "无法打开文件类型筛选。");
        return 0;
    }
    SetWindowLongPtrW(h, GWLP_USERDATA, c.filter.get() as isize);
    theme::blur(h, true);
    paint(h);
    ShowWindow(h, SW_SHOW);
    SetForegroundWindow(h);
    SetCapture(h);
    h
}

unsafe fn paint(h: HWND) {
    let s = |n| unit(h, n);
    let mask = GetWindowLongPtrW(h, GWLP_USERDATA) as usize;
    let dc = CreateCompatibleDC(0);
    let surface = surface::Surface::new(dc, s(320), s(179));
    let old = SelectObject(dc, surface.bitmap);
    let bg = 0x181514;
    let rect = |x, y, w, b, r, col| surface.rect(s(x), s(y), s(x + w), s(y + b), s(r), col);
    let label = |x, y, w, b, t: &str, center| {
        surface.label(
            RECT {
                left: s(x),
                top: s(y),
                right: s(x + w),
                bottom: s(y + b),
            },
            s(15),
            400,
            0xffffff,
            t,
            DT_SINGLELINE | DT_VCENTER | if center { DT_CENTER } else { DT_LEFT },
        )
    };
    rect(0, 0, 320, 179, 0, bg);
    label(15, 10, 140, 26, "文件类型", false);
    for (i, name) in LABELS.iter().enumerate() {
        let (x, y) = cell(i);
        let checked = if i == 0 {
            mask == 0
        } else {
            mask & choice(i) != 0
        };
        rect(x, y, 22, 22, 5, if checked { 0x605d5b } else { 0x504b4b });
        if checked {
            smooth_icon(dc, s(x), s(y), s(22), 88, |tmp| {
                let pen = CreatePen(PS_SOLID, 10, 0xffffff);
                let prev = SelectObject(tmp, pen);
                let points = [(19, 44), (37, 62), (69, 25)].map(|(x, y)| POINT { x, y });
                Polyline(tmp, points.as_ptr(), 3);
                SelectObject(tmp, prev);
                DeleteObject(pen);
            });
        }
        label(x + 30, y, 44, 22, name, false);
    }
    for (x, t) in [(158, "重置"), (236, "确认")] {
        rect(x, 136, 68, 30, 15, 0x514f4e);
        rect(x + 1, 137, 66, 28, 14, bg);
        label(x, 136, 68, 30, t, true);
    }
    surface.present(
        h,
        dc,
        s(14),
        None,
        theme::Palette {
            surface: bg,
            header: bg,
            alpha: 242,
            ..theme::BOARD[0]
        },
    );
    SelectObject(dc, old);
    DeleteDC(dc);
}

unsafe fn apply(h: HWND) {
    let owner = GetWindow(h, GW_OWNER);
    let slot = GetWindowLongPtrW(owner, GWLP_USERDATA);
    if slot > 0 && slot as usize <= count() {
        let c = card(slot as usize - 1);
        if c.hwnd.get() == owner {
            c.filter.set(GetWindowLongPtrW(h, GWLP_USERDATA) as usize);
            c.offset.set(0);
            c.hover.set(None);
            InvalidateRect(owner, null(), 0);
        }
    }
    DestroyWindow(h);
}

unsafe extern "system" fn proc(h: HWND, msg: u32, w: usize, l: isize) -> isize {
    match msg {
        WM_PAINT => {
            let mut ps = zeroed();
            BeginPaint(h, &mut ps);
            paint(h);
            EndPaint(h, &ps);
        }
        WM_ERASEBKGND => return 1,
        WM_KEYDOWN if w == 13 => apply(h),
        WM_KEYDOWN if w == VK_ESCAPE as usize => {
            DestroyWindow(h);
        }
        WM_ACTIVATE if w as u16 == WA_INACTIVE as u16 => {
            PostMessageW(h, WM_CLOSE, 0, 0);
        }
        WM_CAPTURECHANGED | WM_CANCELMODE => {
            PostMessageW(h, WM_CLOSE, 0, 0);
        }
        WM_LBUTTONDOWN | WM_RBUTTONDOWN => {
            let scale = |v: i16| v as i32 * DESIGN_DPI / GetDpiForWindow(h).max(1) as i32;
            let (x, y) = (scale(l as i16), scale((l >> 16) as i16));
            if msg == WM_RBUTTONDOWN || !(0..320).contains(&x) || !(0..179).contains(&y) {
                DestroyWindow(h);
                return 0;
            }
            if (136..166).contains(&y) && (236..304).contains(&x) {
                apply(h);
                return 0;
            }
            let mask = GetWindowLongPtrW(h, GWLP_USERDATA) as usize;
            let next = if (136..166).contains(&y) && (158..226).contains(&x) {
                0
            } else if let Some(i) = (0..8).find(|&i| {
                let (cx, cy) = cell(i);
                (cx..cx + 73).contains(&x) && (cy - 5..cy + 27).contains(&y)
            }) {
                toggle(mask, i)
            } else {
                return 0;
            };
            SetWindowLongPtrW(h, GWLP_USERDATA, next as isize);
            InvalidateRect(h, null(), 0);
        }
        _ => return DefWindowProcW(h, msg, w, l),
    }
    0
}

#[test]
fn combined_types_are_local() {
    let c = Card::default();
    let files: Vec<PathBuf> = [
        "a.XLSX", "b.docx", "c.PDF", "d.pptx", "e.txt", "f.png", "g.lnk",
    ]
    .into_iter()
    .map(PathBuf::from)
    .collect();
    c.files.replace(files.clone());
    let other = Card::default();
    other.files.replace(files.clone());
    for (i, p) in files.iter().enumerate() {
        assert_eq!(kind(p), choice(i + 1));
    }
    c.filter.set(toggle(toggle(0, 1), 3));
    assert_eq!(visible(&c), vec![files[0].clone(), files[2].clone()]);
    assert_eq!(visible(&other), files);
    c.filter.set(toggle(c.filter.get(), 0));
    assert_eq!(visible(&c), files);
}
