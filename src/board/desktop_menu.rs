use super::*;

pub const MESSAGE: u32 = WM_APP + 93;
const KEY: &str = r"Software\Classes\DesktopBackground\shell\GlowDesk";
const ACTIONS: [usize; 9] = [7, 16, 17, 18, 19, 20, 10, 11, 21];

pub fn argument() -> Option<usize> {
    let mut args = std::env::args_os().skip(1);
    if args.next()? != "--desktop-action" {
        return None;
    }
    let id = args.next()?.to_str()?.parse().ok()?;
    ACTIONS.contains(&id).then_some(id)
}
pub unsafe fn dispatch(h: HWND, id: usize) {
    if ACTIONS.contains(&id) {
        organizer_action(h, id as i32);
    }
}

fn key() -> String {
    if settings::smoke() {
        format!(r"Software\GlowDesk\MenuTest-{}", std::process::id())
    } else {
        KEY.into()
    }
}
unsafe fn write(path: &str, name: &str, value: &str) -> Result<(), u32> {
    let bytes = wide(value);
    let field = wide(name);
    let status = RegSetKeyValueW(
        HKEY_CURRENT_USER,
        wide(path).as_ptr(),
        if name.is_empty() {
            null()
        } else {
            field.as_ptr()
        },
        REG_SZ,
        bytes.as_ptr().cast(),
        (bytes.len() * 2) as u32,
    );
    if status == ERROR_SUCCESS {
        Ok(())
    } else {
        Err(status)
    }
}
fn verb(index: usize) -> String {
    format!(r"{}\shell\{:02}", key(), index)
}
unsafe fn label(index: usize, id: usize) -> Result<(), u32> {
    let name = if id == 17 && common().is_some() {
        "关闭我的常用"
    } else {
        MENU.iter().find(|entry| entry.0 == id).unwrap().1
    };
    write(&verb(index), "MUIVerb", name)
}
pub(super) unsafe fn refresh_common() {
    if let Some(index) = ACTIONS.iter().position(|&v| v == 17) {
        let _ = label(index, 17);
    }
}
unsafe fn register() -> Result<(), u32> {
    let path = key();
    let exe = std::env::current_exe().map_err(|_| ERROR_FILE_NOT_FOUND)?;
    let exe = exe.to_str().ok_or(ERROR_INVALID_NAME)?;
    write(&path, "MUIVerb", "GlowDesk 桌面整理")?;
    write(&path, "Icon", &format!(r#""{exe}",0"#))?;
    write(&path, "SubCommands", "")?;
    for (index, id) in ACTIONS.into_iter().enumerate() {
        let child = verb(index);
        label(index, id)?;
        if matches!(id, 17 | 18 | 10 | 11) {
            write(&child, "SeparatorBefore", "")?;
        }
        write(
            &format!(r"{child}\command"),
            "",
            &format!(r#""{exe}" --desktop-action {id}"#),
        )?;
    }
    Ok(())
}
pub unsafe fn install(h: HWND) {
    if let Err(code) = register() {
        uninstall();
        warn(
            h,
            &format!("无法添加桌面右键菜单（错误 {code}），仍可从托盘新建格子。"),
        );
    }
}
pub(super) unsafe fn test() {
    assert!(settings::smoke());
    for (index, id) in ACTIONS.into_iter().enumerate() {
        let mut buf = [0u16; 1024];
        let mut len = std::mem::size_of_val(&buf) as u32;
        assert_eq!(
            RegGetValueW(
                HKEY_CURRENT_USER,
                wide(&format!(r"{}\command", verb(index))).as_ptr(),
                null(),
                RRF_RT_REG_SZ,
                null_mut(),
                buf.as_mut_ptr().cast(),
                &mut len
            ),
            ERROR_SUCCESS
        );
        assert_eq!(
            String::from_utf16_lossy(&buf[..len as usize / 2 - 1]),
            format!(
                r#""{}" --desktop-action {id}"#,
                std::env::current_exe().unwrap().display()
            )
        );
    }
}
pub unsafe fn uninstall() {
    RegDeleteTreeW(HKEY_CURRENT_USER, wide(&key()).as_ptr());
}
