use super::*;
use std::{fs, os::windows::fs::MetadataExt};
use windows_sys::Win32::UI::Controls::{DRAWITEMSTRUCT, MEASUREITEMSTRUCT, ODS_SELECTED};
pub(super) const MENU: [(usize, &str, u16); 12] = [
    (8, "重命名格子(M)", 0xe70f),
    (7, "新建格子", 0xe710),
    (14, "解散该格子", 0xe711),
    (22, "实用功能", 0xe8fd),
    (10, "设置中心", 0xe713),
    (11, "检查更新", 0xe74a),
    (21, "退出桌面整理", 0xe7a7),
    (16, "新建文件夹映射", 0xe8b7),
    (17, "开启我的常用", 0xe823),
    (18, "一键桌面整理", 0xe8a9),
    (19, "备份布局", 0xe74e),
    (20, "还原布局", 0xe777),
];
// Only observe native popup menus created on this UI thread while the card menu is open.
unsafe extern "system" fn round_popup(code: i32, w: usize, l: isize) -> isize {
    if code >= 0 {
        let msg = &*(l as *const CWPSTRUCT);
        if msg.message == WM_WINDOWPOSCHANGED && GetClassLongW(msg.hwnd, GCW_ATOM) == 32768 {
            let pos = &*(msg.lParam as *const WINDOWPOS);
            if pos.flags & SWP_NOSIZE == 0 && pos.cx > 0 && pos.cy > 0 {
                let d = unit(msg.hwnd, 18);
                let region = CreateRoundRectRgn(0, 0, pos.cx + 1, pos.cy + 1, d, d);
                if region != 0 && SetWindowRgn(msg.hwnd, region, 0) == 0 {
                    DeleteObject(region);
                }
            }
        }
    }
    CallNextHookEx(0, code, w, l)
}

pub(super) unsafe fn track_card_menu(m: HMENU, h: HWND, pt: POINT) -> i32 {
    let hook = SetWindowsHookExW(
        WH_CALLWNDPROC,
        Some(round_popup),
        0,
        windows_sys::Win32::System::Threading::GetCurrentThreadId(),
    );
    let id = TrackPopupMenu(m, TPM_RETURNCMD | TPM_RIGHTBUTTON, pt.x, pt.y, 0, h, null());
    if hook != 0 {
        UnhookWindowsHookEx(hook);
    }
    id
}
const DIVIDER: usize = MENU.len() + 1;
pub(super) unsafe fn populate(m: HMENU) {
    let sub = CreatePopupMenu();
    for (idx, (id, _, _)) in MENU.iter().enumerate() {
        let target = if idx < 7 { m } else { sub };
        if matches!(idx, 3 | 4 | 5 | 9) {
            AppendMenuW(target, MF_OWNERDRAW | MF_GRAYED, 0, DIVIDER as *const u16);
        }
        let (flags, key) = if *id == 22 {
            (MF_POPUP, sub as usize)
        } else {
            (0, *id)
        };
        AppendMenuW(target, MF_OWNERDRAW | flags, key, (idx + 1) as *const u16);
    }
}
pub(super) unsafe fn measure(h: HWND, l: isize) -> isize {
    let r = &mut *(l as *mut MEASUREITEMSTRUCT);
    if r.itemData == DIVIDER {
        r.itemWidth = 1;
        r.itemHeight = unit(h, 9) as u32;
        return 1;
    }
    r.itemWidth = unit(h, if r.itemData > 7 { 238 } else { 176 }) as u32;
    r.itemHeight = unit(h, 45) as u32;
    1
}
pub(super) unsafe fn draw(h: HWND, l: isize) -> isize {
    let r = &*(l as *const DRAWITEMSTRUCT);
    let dc = r.hDC;
    let b = r.rcItem;
    FillRect(dc, &b, GetStockObject(WHITE_BRUSH));
    if r.itemData == DIVIDER {
        let pad = unit(h, 14);
        let y = (b.top + b.bottom) / 2;
        let line = RECT {
            left: b.left + pad,
            right: b.right - pad,
            top: y,
            bottom: y + 1,
        };
        let brush = CreateSolidBrush(0xf0ece8);
        FillRect(dc, &line, brush);
        DeleteObject(brush);
        return 1;
    }
    let Some(&(id, label, glyph)) = MENU.get(r.itemData.wrapping_sub(1)) else {
        return 0;
    };
    if r.itemState & ODS_SELECTED != 0 {
        let brush = CreateSolidBrush(0xfaf4ee);
        let old = SelectObject(dc, brush);
        let pen = SelectObject(dc, GetStockObject(NULL_PEN));
        let dx = unit(h, 5);
        let dy = unit(h, 2);
        let d = unit(h, 14);
        RoundRect(
            dc,
            b.left + dx,
            b.top + dy,
            b.right - dx,
            b.bottom - dy,
            d,
            d,
        );
        SelectObject(dc, pen);
        SelectObject(dc, old);
        DeleteObject(brush);
    }
    SetBkMode(dc, TRANSPARENT as i32);
    SetTextColor(dc, 0x191919);
    let label = if id == 17 && common().is_some() {
        "关闭我的常用"
    } else {
        label
    };
    let side = unit(h, 24);
    smooth_icon(
        dc,
        b.left + unit(h, 28) - side / 2,
        (b.top + b.bottom - side) / 2,
        side,
        96,
        |dc| {
            if matches!(id, 7 | 14 | 11 | 21) {
                let pen = CreatePen(PS_SOLID, 7, 0x151515);
                let old = SelectObject(dc, pen);
                let old_brush = SelectObject(dc, GetStockObject(NULL_BRUSH));
                let x = 48;
                let y = 48;
                let line = |points: &[(i32, i32)]| {
                    let pts: Vec<_> = points
                        .iter()
                        .map(|&(dx, dy)| POINT {
                            x: x + dx * 4,
                            y: y + dy * 4,
                        })
                        .collect();
                    Polyline(dc, pts.as_ptr(), pts.len() as i32);
                };
                let d = 32;
                match id {
                    7 => {
                        RoundRect(dc, x - d, y - d, x + d, y + d, d, d);
                        line(&[(-4, 0), (5, 0)]);
                        line(&[(0, -4), (0, 5)]);
                    }
                    14 => {
                        line(&[
                            (0, 8),
                            (-6, 8),
                            (-8, 6),
                            (-8, -6),
                            (-6, -8),
                            (6, -8),
                            (8, -6),
                            (8, 0),
                        ]);
                        line(&[(2, 2), (10, 10)]);
                        line(&[(2, 9), (10, 1)]);
                    }
                    11 => {
                        Ellipse(dc, x - d, y - d, x + d + 1, y + d + 1);
                        line(&[(0, 5), (0, -4)]);
                        line(&[(-4, 0), (0, -4), (4, 0)]);
                    }
                    _ => {
                        line(&[(-3, -7), (-8, -2), (-3, 3)]);
                        line(&[(-8, -2), (4, -2), (7, 0), (8, 3), (7, 5), (4, 7), (-6, 7)]);
                    }
                }
                SelectObject(dc, old_brush);
                SelectObject(dc, old);
                DeleteObject(pen);
            } else {
                symbol(dc, glyph, 72, 0x151515, 96);
            }
        },
    );
    let font = CreateFontW(
        -unit(h, 16),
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
        wide("Microsoft YaHei UI").as_ptr(),
    );
    let old = SelectObject(dc, font);
    let mut rect = b;
    rect.left += unit(h, 52);
    DrawTextW(
        dc,
        wide(label).as_ptr(),
        -1,
        &mut rect,
        DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX,
    );
    SelectObject(dc, old);
    DeleteObject(font);
    1
}
pub(super) unsafe fn change_view(i: usize, c: &Card) {
    c.list.set(!c.list.get());
    c.offset.set(0);
    c.hover.set(None);
    remember(i);
    InvalidateRect(c.hwnd.get(), null(), 0);
}
fn data(name: &str) -> PathBuf {
    layout_file(0)
        .unwrap_or_else(|| std::env::temp_dir().join("manual-0.txt"))
        .with_file_name(name)
}
pub(super) fn common() -> Option<usize> {
    (0..count()).find(|&i| card(i).source.borrow().as_deref() == Some(std::path::Path::new("")))
}
fn history() -> HashMap<PathBuf, u64> {
    fs::read(data("usage.json"))
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default()
}
pub(super) fn record(p: &PathBuf) {
    if common().is_none() {
        return;
    }
    let mut hist = history();
    *hist.entry(p.clone()).or_default() += 1;
    if let Ok(bytes) = serde_json::to_vec(&hist) {
        let _ = fs::write(data("usage.json"), bytes);
    }
}
fn entries(dir: &std::path::Path) -> std::io::Result<Vec<PathBuf>> {
    let mut files = Vec::new();
    for e in fs::read_dir(dir)? {
        let e = e?;
        if e.metadata()?.file_attributes() & 6 == 0 {
            files.push(e.path());
        }
    }
    files.sort();
    Ok(files)
}
pub(super) fn reload(c: &Card) -> bool {
    let binding = c.source.borrow();
    let Some(dir) = binding.as_ref() else {
        return false;
    };
    let files = if dir.as_os_str().is_empty() {
        let mut items: Vec<_> = history().into_iter().filter(|(p, _)| p.exists()).collect();
        items.sort_by_key(|(p, n)| (std::cmp::Reverse(*n), p.clone()));
        items.into_iter().take(24).map(|e| e.0).collect()
    } else {
        entries(dir).unwrap_or_default()
    };
    if *c.files.borrow() == files {
        return false;
    }
    c.files.replace(files);
    c.icons.borrow_mut().clear();
    c.hover.set(None);
    true
}
unsafe fn mapped(name: &str, dir: PathBuf) {
    let i = count();
    add();
    if count() == i {
        return;
    }
    let c = card(i);
    c.source.replace(Some(dir));
    reload(&c);
    rename(i, name);
}
pub(super) unsafe fn frequent(h: HWND) {
    if let Some(i) = common() {
        if !panel::editing() {
            dissolve(i);
        } else {
            notice(h, "请先结束重命名。");
        }
    } else {
        mapped("我的常用", PathBuf::new());
        desktop_menu::refresh_common();
    }
}
pub(super) unsafe fn mapping(h: HWND) {
    use windows_sys::Win32::System::Com::*;
    let initialized = CoInitializeEx(null(), COINIT_APARTMENTTHREADED as u32) >= 0;
    let mut buf = [0u16; 260];
    let mut info: BrowseInfo = zeroed();
    info.display = buf.as_mut_ptr();
    info.owner = h;
    let title = wide("选择需要映射的文件夹");
    info.title = title.as_ptr();
    info.flags = BIF_RETURNONLYFSDIRS | if initialized { BIF_NEWDIALOGSTYLE } else { 0 };
    let pid = SHBrowseForFolderW(&info);
    if pid.is_null() {
        if initialized {
            CoUninitialize();
        }
        return;
    }
    let mut path = [0u16; 260];
    let ok = SHGetPathFromIDListW(pid, path.as_mut_ptr());
    windows_sys::Win32::System::Com::CoTaskMemFree(pid.cast());
    if initialized {
        CoUninitialize();
    }
    if ok == 0 {
        notice(h, "无法读取文件夹路径");
        return;
    }
    let dir = PathBuf::from(OsString::from_wide(
        &path[..path.iter().position(|&v| v == 0).unwrap_or(260)],
    ));
    if !dir.is_dir() {
        notice(h, "文件夹不可用");
        return;
    }
    mapped(
        &dir.file_name().unwrap_or(dir.as_os_str()).to_string_lossy(),
        dir.clone(),
    );
}
pub(super) unsafe fn organize(h: HWND) {
    let Ok(paths) = Store::current().and_then(|s| entries(s.desktop())) else {
        notice(h, "无法读取桌面");
        return;
    };
    if paths.is_empty() {
        notice(h, "桌面没有可整理的项目。");
        return;
    }
    if MessageBoxW(
        h,
        wide(&format!(
            "将个人桌面上的 {} 个可见项目按类型移入格子？可从托盘右键菜单全部还原。",
            paths.len()
        ))
        .as_ptr(),
        wide("一键桌面整理").as_ptr(),
        MB_YESNO | MB_DEFBUTTON2,
    ) != IDYES
    {
        return;
    }
    let mut groups = std::collections::BTreeMap::new();
    for p in paths {
        let name = if p.is_dir() {
            "文件夹"
        } else {
            match p
                .extension()
                .unwrap_or_default()
                .to_string_lossy()
                .to_ascii_lowercase()
                .as_str()
            {
                "lnk" | "url" | "exe" => "应用快捷方式",
                "png" | "jpg" | "gif" | "jpeg" | "bmp" | "webp" => "图片",
                _ => "我的文件",
            }
        };
        groups.entry(name).or_insert_with(Vec::new).push(p);
    }
    for (name, files) in groups {
        let i = (0..count())
            .find(|&i| title(i) == name && card(i).source.borrow().is_none())
            .unwrap_or(count());
        if i == count() {
            add();
            if i == count() {
                return;
            }
            rename(i, name);
        }
        accept(i, files);
        show_card(i, false);
    }
}
pub(super) unsafe fn backup(h: HWND, restore: bool) {
    let path = data("layout.json");
    if !restore {
        let mut rows = Vec::new();
        for i in 0..count() {
            let c = card(i);
            let mut r = zeroed();
            GetWindowRect(c.hwnd.get(), &mut r);
            rows.push((
                c.slot.get(),
                title(i),
                [r.left, r.top, r.right - r.left, c.height.get()],
                c.fold.get(),
                c.locked.get(),
                c.list.get(),
            ));
        }
        let tmp = path.with_extension("tmp");
        if fs::write(&tmp, serde_json::to_vec(&rows).unwrap())
            .and_then(|_| fs::rename(tmp, path))
            .is_ok()
        {
            notice(h, "已备份格子位置、大小、视图和锁定状态。");
        } else {
            notice(h, "备份失败。");
        }
        return;
    }
    type Row = (usize, String, [i32; 4], bool, bool, bool);
    let Some(rows) = fs::read(path)
        .ok()
        .and_then(|b| serde_json::from_slice::<Vec<Row>>(&b).ok())
    else {
        notice(h, "没有可用的布局备份。");
        return;
    };
    let mut restored = 0;
    for (slot, name, [x, y, w, b], folded, locked, list) in rows {
        if let Some(i) = (0..count()).find(|&i| card(i).slot.get() == slot && title(i) == name) {
            let c = card(i);
            c.locked.set(locked);
            c.list.set(list);
            stop_motion(&c);
            c.fold.set(folded);
            let a = work_area();
            let w = w.max(unit(h, 254)).min(a.right - a.left);
            let b = b.max(unit(h, 134)).min(a.bottom - a.top);
            c.height.set(b);
            let height = if folded { unit(h, HEADER) } else { b };
            SetWindowPos(
                c.hwnd.get(),
                0,
                x.clamp(a.left, a.right - w),
                y.clamp(a.top, a.bottom - height),
                w,
                height,
                SWP_NOZORDER | SWP_NOACTIVATE,
            );
            remember(i);
            show_card(i, false);
            restored += 1;
        }
    }
    notice(h, &format!("已还原 {restored} 个位置和名称匹配的格子。"));
}

pub const BLUR: u8 = 4;
pub const HOVER: u8 = 8;
const DOUBLE: u8 = 16;
pub(super) const DEFAULT_DISMISSED: u8 = 64;
thread_local! {
 static OPTIONS:Cell<u8>=const{Cell::new(0)};
 static HOOK:Cell<HHOOK>=const{Cell::new(0)};
 static LAST:Cell<Option<(u32,i32,i32)>>=const{Cell::new(None)};
}
pub fn option(bit: u8) -> bool {
    OPTIONS.get() & bit != 0
}
pub unsafe fn init() {
    if settings::smoke() {
        return;
    }
    OPTIONS.set(
        fs::read(data("organizer.dat"))
            .ok()
            .and_then(|v| v.first().copied())
            .unwrap_or_default(),
    );
    if !mouse_hook() {
        OPTIONS.set(OPTIONS.get() & !DOUBLE);
    }
    // Remove only our retired desktop verb on upgrade.
    if OPTIONS.get() & 3 != 0 {
        let status = RegDeleteTreeW(
            HKEY_CURRENT_USER,
            wide(r"Software\Classes\DesktopBackground\Shell\GlowDesk.Organize").as_ptr(),
        );
        if matches!(
            status,
            ERROR_SUCCESS | ERROR_FILE_NOT_FOUND | ERROR_PATH_NOT_FOUND
        ) {
            OPTIONS.set(OPTIONS.get() & !3);
            let _ = fs::write(data("organizer.dat"), [OPTIONS.get()]);
        }
    }
}
pub unsafe fn active_setting(bit: u8) -> bool {
    if bit == 32 {
        return settings::guides();
    }
    if bit == 0 {
        enabled() && settings::checked(8)
    } else {
        option(bit)
    }
}
pub unsafe fn toggle(h: HWND, bit: u8) {
    if bit == 32 {
        settings::action(32);
        return;
    }
    if bit == 0 {
        let next = !active_setting(0);
        if next && !enabled() && !startup(true) {
            notice(h, "无法设置登录自启");
            return;
        }
        if settings::checked(8) != next {
            settings::action(8);
        }
        return;
    }
    let next = OPTIONS.get() ^ bit;
    let path = data("organizer.dat");
    if fs::create_dir_all(path.parent().unwrap())
        .and_then(|_| fs::write(path, [next]))
        .is_err()
    {
        notice(h, "设置保存失败");
        return;
    }
    let previous = OPTIONS.replace(next);
    if bit == DOUBLE && !mouse_hook() {
        OPTIONS.set(previous);
        if fs::write(data("organizer.dat"), [previous]).is_err() {
            notice(h, "无法恢复设置。");
        }
        return;
    }
    if bit == BLUR {
        for i in 0..count() {
            theme::blur(card(i).hwnd.get(), option(BLUR));
        }
        recolor();
    }
}
pub(super) unsafe fn exit_board() {
    if !return_all_contents() {
        open();
        return;
    }
    hide();
    if settings::checked(8) {
        settings::action(8);
    }
}
unsafe fn mouse_hook() -> bool {
    LAST.set(None);
    let old = HOOK.replace(0);
    if old != 0 {
        UnhookWindowsHookEx(old);
    }
    if option(DOUBLE) {
        let hook = SetWindowsHookExW(WH_MOUSE_LL, Some(mouse), GetModuleHandleW(null()), 0);
        HOOK.set(hook);
        if hook == 0 {
            notice(0, "无法启用桌面双击检测。");
            return false;
        }
    }
    true
}
unsafe extern "system" fn mouse(code: i32, w: usize, l: isize) -> isize {
    if code >= 0 && w == WM_LBUTTONDOWN as usize {
        let e = &*(l as *const MSLLHOOKSTRUCT);
        let p = e.pt;
        if let Some((t, x, y)) = LAST.replace(Some((e.time, p.x, p.y))) {
            if e.time.wrapping_sub(t)
                <= windows_sys::Win32::UI::Input::KeyboardAndMouse::GetDoubleClickTime()
                && (p.x - x).abs() <= GetSystemMetrics(SM_CXDOUBLECLK) / 2
                && (p.y - y).abs() <= GetSystemMetrics(SM_CYDOUBLECLK) / 2
            {
                LAST.set(None);
                PostMessageW(
                    settings::ROOT.get(),
                    WM_APP + 92,
                    p.x as usize,
                    p.y as isize,
                );
            }
        }
    }
    CallNextHookEx(0, code, w, l)
}
pub unsafe fn desktop_click(x: i32, y: i32) {
    if !option(DOUBLE) || !(0..count()).any(|i| IsWindowVisible(card(i).hwnd.get()) != 0) {
        return;
    }
    let at = WindowFromPoint(POINT { x, y });
    let root = GetAncestor(at, GA_ROOT);
    let mut buf = [0u16; 64];
    let n = GetClassNameW(root, buf.as_mut_ptr(), 64);
    if !matches!(
        String::from_utf16_lossy(&buf[..n as usize]).as_str(),
        "Progman" | "WorkerW"
    ) {
        return;
    }
    // With icons hidden, the wallpaper and the shell view can have different WorkerW parents.
    let class = wide("SHELLDLL_DefView");
    let mut view = FindWindowExW(root, 0, class.as_ptr(), null());
    if view == 0 {
        view = FindWindowExW(
            FindWindowW(wide("Progman").as_ptr(), null()),
            0,
            class.as_ptr(),
            null(),
        );
        let mut worker = 0;
        while view == 0 {
            worker = FindWindowExW(0, worker, wide("WorkerW").as_ptr(), null());
            if worker == 0 {
                break;
            }
            view = FindWindowExW(worker, 0, class.as_ptr(), null());
        }
    }
    if view == 0 {
        return;
    }
    let list = FindWindowExW(view, 0, wide("SysListView32").as_ptr(), null());
    if list == 0 || ![list, view, root].contains(&at) {
        return;
    }
    if IsWindowVisible(list) != 0 && at != list {
        return;
    }
    let mut selected = 0;
    if IsWindowVisible(list) != 0
        && (SendMessageTimeoutW(
            list,
            windows_sys::Win32::UI::Controls::LVM_GETSELECTEDCOUNT,
            0,
            0,
            SMTO_ABORTIFHUNG,
            100,
            &mut selected,
        ) == 0
            || selected != 0)
    {
        return;
    }
    PostMessageW(view, WM_COMMAND, 0x7402, 0);
}
#[repr(C)]
struct BrowseInfo {
    owner: HWND,
    root: *const u8,
    display: *mut u16,
    title: *const u16,
    flags: u32,
    callback: usize,
    param: isize,
    image: i32,
}
#[link(name = "shell32")]
extern "system" {
    fn SHBrowseForFolderW(info: *const BrowseInfo) -> *mut u8;
    fn SHGetPathFromIDListW(pid: *const u8, path: *mut u16) -> i32;
}
pub(super) unsafe fn test_mapping(dir: &std::path::Path, file: &PathBuf) {
    assert!(settings::smoke());
    let i = count();
    mapped("映射测试", dir.to_owned());
    let c = card(i);
    assert!(c.files.borrow().contains(file));
    let owner = c.hwnd.get();
    let click = |popup, x, y| {
        let pos = ((unit(owner, y) as isize) << 16) | unit(owner, x) as isize;
        SendMessageW(popup, WM_LBUTTONDOWN, 1, pos);
    };
    let popup = filter::open(owner, &c);
    assert_ne!(popup, 0);
    click(popup, 176, 108);
    assert!(visible(&c).contains(file));
    click(popup, 270, 150);
    assert!(visible(&c).is_empty());
    let popup = filter::open(owner, &c);
    click(popup, 100, 108);
    click(popup, 270, 150);
    assert!(visible(&c).contains(file));
    let selected = c.filter.get();
    let popup = filter::open(owner, &c);
    click(popup, 190, 150);
    SendMessageW(popup, WM_KEYDOWN, VK_ESCAPE as usize, 0);
    assert_eq!(c.filter.get(), selected);
    let popup = filter::open(owner, &c);
    click(popup, 190, 150);
    click(popup, 270, 150);
    assert_eq!(c.filter.get(), 0);
    let menu = CreatePopupMenu();
    populate(menu);
    let h = c.hwnd.get();
    for bit in [BLUR, HOVER, 32] {
        let old = active_setting(bit);
        toggle(h, bit);
        assert_ne!(active_setting(bit), old);
        toggle(h, bit);
        assert_eq!(active_setting(bit), old);
    }
    let mut row: MEASUREITEMSTRUCT = zeroed();
    row.itemData = 1;
    measure(h, &mut row as *mut _ as isize);
    assert_eq!(row.itemHeight, unit(h, 45) as u32);
    row.itemData = DIVIDER;
    measure(h, &mut row as *mut _ as isize);
    assert_eq!(row.itemHeight, unit(h, 9) as u32);
    assert_ne!(
        fs::read(data("organizer.dat")).unwrap()[0] & DEFAULT_DISMISSED,
        0
    );
    fs::remove_file(data("organizer.dat")).unwrap();
    assert_eq!(GetMenuItemCount(menu), 10);
    assert_eq!(GetMenuItemCount(GetSubMenu(menu, 4)), 6);
    // Exercise the actual native popup, including its outer window region.
    unsafe extern "system" fn inspect_menu(h: HWND, _: u32, id: usize, _: u32) {
        KillTimer(h, id);
        let mut popup = 0;
        loop {
            popup = FindWindowExW(0, popup, 32768usize as *const u16, null());
            assert_ne!(popup, 0, "No popup on the menu thread");
            if GetWindowThreadProcessId(popup, null_mut())
                == GetWindowThreadProcessId(h, null_mut())
            {
                break;
            }
        }
        let region = CreateRectRgn(0, 0, 0, 0);
        assert_ne!(GetWindowRgn(popup, region), 0);
        assert_eq!(PtInRegion(region, 0, 0), 0);
        assert_ne!(PtInRegion(region, 15, 15), 0);
        DeleteObject(region);
        EndMenu();
    }
    assert_ne!(SetTimer(h, 96, 150, Some(inspect_menu)), 0);
    track_card_menu(menu, h, POINT { x: 100, y: 100 });
    KillTimer(h, 96);
    DestroyMenu(menu);
    frequent(c.hwnd.get());
    record(file);
    let j = common().unwrap();
    reload(&card(j));
    assert!(card(j).files.borrow().contains(file));
    dissolve(j);
    dissolve(i);
    assert_eq!(fs::read_to_string(file).unwrap(), "second");
    fs::remove_file(data("usage.json")).unwrap();
}
