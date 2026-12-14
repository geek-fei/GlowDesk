use super::*;
use std::cell::RefCell;
use windows_sys::Win32::UI::Controls::*;
thread_local! {
 static DATA:RefCell<Vec<(&'static str,PathBuf)>>=const{RefCell::new(Vec::new())};
 static WINDOW:Cell<HWND>=const{Cell::new(0)};
}
unsafe fn insert(tree: HWND, parent: isize, text: &str, index: isize) -> isize {
    let mut row: TVINSERTSTRUCTW = zeroed();
    row.hParent = parent;
    row.hInsertAfter = TVI_LAST;
    let mut label = wide(text);
    row.Anonymous.item = TVITEMW {
        mask: TVIF_TEXT | TVIF_PARAM,
        pszText: label.as_mut_ptr(),
        lParam: index,
        ..zeroed()
    };
    SendMessageW(tree, TVM_INSERTITEMW, 0, &row as *const _ as isize)
}
unsafe fn rebuild(h: HWND, scan: bool) {
    let tree = GetDlgItem(h, 3);
    if tree == 0 {
        return;
    }
    if scan {
        let roots: Vec<_> = [CSIDL_DESKTOPDIRECTORY, CSIDL_COMMON_DESKTOPDIRECTORY]
            .into_iter()
            .filter_map(|i| folder(i))
            .collect();
        DATA.replace(
            catalog::scan(&roots)
                .into_iter()
                .flat_map(|(k, v)| v.into_iter().map(move |p| (k, p)))
                .collect(),
        );
    }
    let mut text = [0; 256];
    let len = GetWindowTextW(GetDlgItem(h, 1), text.as_mut_ptr(), 256);
    let query = String::from_utf16_lossy(&text[..len as usize]).to_lowercase();
    SendMessageW(tree, WM_SETREDRAW, 0, 0);
    SendMessageW(tree, TVM_DELETEITEM, 0, TVI_ROOT);
    DATA.with(|d| {
        let rows = d.borrow();
        let mut visible = 0;
        let mut offset = 0;
        for group in rows.chunk_by(|a, b| a.0 == b.0) {
            let base = offset;
            offset += group.len();
            let items: Vec<_> = group
                .iter()
                .enumerate()
                .filter(|(_, (_, p))| {
                    p.file_name()
                        .unwrap_or_default()
                        .to_string_lossy()
                        .to_lowercase()
                        .contains(&query)
                })
                .collect();
            if items.is_empty() {
                continue;
            }
            let parent = insert(
                tree,
                TVI_ROOT,
                &format!("{}    ·    {}", group[0].0, items.len()),
                0,
            );
            for (index, (_, path)) in items {
                let name = path.file_name().unwrap_or_default().to_string_lossy();
                let pos = base + index;
                insert(tree, parent, &name, (pos + 1) as isize);
                visible += 1;
            }
            if !query.is_empty() || rows.len() <= 24 {
                SendMessageW(tree, TVM_EXPAND, TVE_EXPAND as usize, parent);
            }
        }
        if visible == 0 {
            insert(tree, TVI_ROOT, "没有匹配的桌面项目", 0);
        }
        SetWindowTextW(
            h,
            wide(&format!("浮光桌面   /   分类整理    ·    {visible} 项")).as_ptr(),
        );
    });
    SendMessageW(tree, WM_SETREDRAW, 1, 0);
    InvalidateRect(tree, null(), 1);
}
unsafe fn selected(h: HWND, locate: bool) {
    let tree = GetDlgItem(h, 3);
    let id = SendMessageW(tree, TVM_GETNEXTITEM, TVGN_CARET as usize, 0);
    if id == 0 {
        return;
    }
    let mut row = TVITEMW {
        mask: TVIF_PARAM,
        hItem: id,
        ..zeroed()
    };
    SendMessageW(tree, TVM_GETITEMW, 0, &mut row as *mut _ as isize);
    if row.lParam < 1 {
        return;
    }
    let path = DATA.with(|d| d.borrow().get(row.lParam as usize - 1).map(|v| v.1.clone()));
    if let Some(p) = path {
        if locate {
            let mut arg = OsString::from("/select,\"");
            arg.push(&p);
            arg.push("\"");
            if ShellExecuteW(
                h,
                null(),
                path16(
                    &PathBuf::from(std::env::var_os("SystemRoot").unwrap_or_default())
                        .join("explorer.exe"),
                )
                .as_ptr(),
                path16(std::path::Path::new(&arg)).as_ptr(),
                null(),
                SW_SHOWNORMAL,
            ) <= 32
            {
                notice(h, "无法定位文件");
            }
        } else if ShellExecuteW(
            h,
            null(),
            path16(&p).as_ptr(),
            null(),
            null(),
            SW_SHOWNORMAL,
        ) <= 32
        {
            notice(h, "无法打开，请刷新后重试。");
        }
    }
}
unsafe extern "system" fn proc(h: HWND, msg: u32, w: usize, l: isize) -> isize {
    match msg {
        WM_CREATE => {
            let make = |id: isize, class: &str, text: &str, style: u32| {
                let child = CreateWindowExW(
                    0,
                    wide(class).as_ptr(),
                    wide(text).as_ptr(),
                    WS_CHILD | WS_VISIBLE | WS_TABSTOP | style,
                    0,
                    0,
                    1,
                    1,
                    h,
                    id,
                    GetModuleHandleW(null()),
                    null(),
                );
                SendMessageW(
                    child,
                    WM_SETFONT,
                    GetStockObject(DEFAULT_GUI_FONT) as usize,
                    0,
                );
                child
            };
            let edit = make(1, "EDIT", "", WS_BORDER | ES_AUTOHSCROLL as u32);
            SendMessageW(
                edit,
                EM_SETCUEBANNER,
                1,
                wide("搜索桌面文件名").as_ptr() as isize,
            );
            make(2, "BUTTON", "刷新", 0);
            let tree = make(
                3,
                "SysTreeView32",
                "",
                TVS_HASBUTTONS | TVS_LINESATROOT | TVS_SHOWSELALWAYS | TVS_FULLROWSELECT,
            );
            SendMessageW(
                tree,
                TVM_SETITEMHEIGHT,
                (GetDpiForWindow(h) * 28 / 96) as usize,
                0,
            );
            make(4, "BUTTON", "打开项目", 0);
            make(5, "BUTTON", "定位文件", 0);
            rebuild(h, true);
        }
        WM_SIZE => {
            let (x, y) = ((l & 65535) as i32, ((l >> 16) & 65535) as i32);
            let s = |v: i32| v * GetDpiForWindow(h) as i32 / 96;
            let gap = s(10);
            let b = s(30);
            let put = |id, a, b, c: i32, d: i32| {
                MoveWindow(GetDlgItem(h, id), a, b, c.max(1), d.max(1), 1);
            };
            put(1, gap, gap, x - s(96), b);
            put(2, x - s(76), gap, s(66), b);
            put(3, gap, 2 * gap + b, x - 2 * gap, y - 4 * gap - 2 * b);
            put(4, gap, y - b - gap, x / 2 - 2 * gap, b);
            put(5, x / 2, y - b - gap, x / 2 - gap, b);
        }
        WM_GETMINMAXINFO => {
            (*(l as *mut MINMAXINFO)).ptMinTrackSize = POINT { x: 300, y: 240 };
        }
        WM_COMMAND => match w & 65535 {
            1 if w >> 16 == EN_CHANGE as usize => rebuild(h, false),
            2 => rebuild(h, true),
            4 => selected(h, false),
            5 => selected(h, true),
            _ => {}
        },
        WM_NOTIFY => {
            let n = &*(l as *const NMHDR);
            if n.idFrom == 3 && n.code == NM_RETURN {
                selected(h, false);
            }
            if n.idFrom == 3 && n.code == NM_DBLCLK {
                let mut hit: TVHITTESTINFO = zeroed();
                GetCursorPos(&mut hit.pt);
                ScreenToClient(n.hwndFrom, &mut hit.pt);
                let id = SendMessageW(n.hwndFrom, TVM_HITTEST, 0, &mut hit as *mut _ as isize);
                if id != 0 && (hit.flags & TVHT_ONITEMLABEL) != 0 {
                    SendMessageW(n.hwndFrom, TVM_SELECTITEM, TVGN_CARET as usize, id);
                    selected(h, false);
                }
            }
        }
        WM_DESTROY => {
            WINDOW.set(0);
            DATA.replace(Vec::new());
        }
        _ => return DefWindowProcW(h, msg, w, l),
    }
    0
}
pub unsafe fn open() {
    let old = WINDOW.get();
    if old != 0 {
        ShowWindow(old, SW_RESTORE);
        rebuild(old, true);
        SetForegroundWindow(old);
        return;
    }
    let class = wide("GlowDesk.Catalog");
    let wc = WNDCLASSW {
        lpfnWndProc: Some(proc),
        hInstance: GetModuleHandleW(null()),
        lpszClassName: class.as_ptr(),
        hCursor: LoadCursorW(0, IDC_ARROW),
        hbrBackground: (COLOR_BTNFACE + 1) as isize,
        ..zeroed()
    };
    InitCommonControls();
    RegisterClassW(&wc);
    let mut area: RECT = zeroed();
    SystemParametersInfoW(SPI_GETWORKAREA, 0, (&mut area as *mut RECT).cast(), 0);
    let width = (380 * GetDpiForSystem() as i32 / 96).min(area.right - area.left);
    let h = CreateWindowExW(
        0,
        class.as_ptr(),
        wide("浮光桌面").as_ptr(),
        WS_OVERLAPPEDWINDOW | WS_VISIBLE,
        area.right - width - 12,
        area.top + 64,
        width,
        (area.bottom - area.top - 80).min(680),
        0,
        0,
        wc.hInstance,
        null(),
    );
    WINDOW.set(h);
    if h != 0 {
        ShowWindow(h, SW_SHOWNORMAL);
        SetForegroundWindow(h);
    }
}

pub unsafe fn test_panel() -> bool {
    let h = WINDOW.get();
    assert_ne!(h, 0, "panel creation failed");
    assert_ne!(IsWindowVisible(h), 0, "panel hidden");
    let edit = GetDlgItem(h, 1);
    SetWindowTextW(edit, wide("GlowDesk-test-query").as_ptr());
    let tree = GetDlgItem(h, 3);
    assert_ne!(tree, 0, "tree missing");
    let ok = SendMessageW(tree, TVM_GETCOUNT, 0, 0) > 0;
    SetWindowTextW(edit, wide("").as_ptr());
    ok
}
