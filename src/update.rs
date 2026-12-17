use super::*;
use std::sync::atomic::{AtomicBool, Ordering};
use windows_sys::Win32::Networking::WinHttp::*;
static BUSY: AtomicBool = AtomicBool::new(false);
struct Handle(*mut std::ffi::c_void);
impl Drop for Handle {
    fn drop(&mut self) {
        unsafe {
            if !self.0.is_null() {
                WinHttpCloseHandle(self.0);
            }
        }
    }
}
unsafe fn get(path: &str) -> Option<String> {
    https_get("api.github.com", path)
}
pub unsafe fn https_get(host: &str, path: &str) -> Option<String> {
    let session = Handle(WinHttpOpen(
        wide("GlowDesk/0.1.0").as_ptr(),
        WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
        null(),
        null(),
        0,
    ));
    if session.0.is_null() {
        return None;
    }
    WinHttpSetTimeouts(session.0, 5000, 5000, 5000, 8000);
    let server = Handle(WinHttpConnect(session.0, wide(host).as_ptr(), 443, 0));
    if server.0.is_null() {
        return None;
    }
    let referer = match host {
        "music.163.com" => wide("Referer: https://music.163.com/\r\n"),
        "c.y.qq.com" => wide("Referer: https://y.qq.com/\r\n"),
        _ => vec![],
    };
    let request = Handle(WinHttpOpenRequest(
        server.0,
        wide("GET").as_ptr(),
        wide(path).as_ptr(),
        null(),
        null(),
        null(),
        WINHTTP_FLAG_SECURE,
    ));
    if request.0.is_null()
        || WinHttpSendRequest(
            request.0,
            if referer.is_empty() {
                null()
            } else {
                referer.as_ptr()
            },
            referer.len().saturating_sub(1) as u32,
            null(),
            0,
            0,
            0,
        ) == 0
        || WinHttpReceiveResponse(request.0, null_mut()) == 0
    {
        return None;
    }
    let mut data = Vec::new();
    let mut buf = [0u8; 4096];
    let mut n = 0;
    while data.len() < 1024 * 1024 {
        if WinHttpReadData(request.0, buf.as_mut_ptr().cast(), 4096, &mut n) == 0 {
            return None;
        }
        if n == 0 {
            return String::from_utf8(data).ok();
        }
        data.extend(&buf[..n as usize]);
    }
    None
}
fn field<'a>(s: &'a str, k: &str) -> Option<&'a str> {
    let (_, v) = s.split_once(&format!("\"{k}\""))?;
    v.trim_start()
        .strip_prefix(':')?
        .trim_start()
        .strip_prefix('"')?
        .split_once('"')
        .map(|p| p.0)
}
pub unsafe fn browse(url: &str) {
    ShellExecuteW(0, null(), wide(url).as_ptr(), null(), null(), SW_SHOWNORMAL);
}
pub fn check() {
    if BUSY.swap(true, Ordering::SeqCst) {
        return;
    }
    std::thread::spawn(|| unsafe {
        let result = get("/repos/geek-fei/GlowDesk/releases/latest");
        let current = format!("v{VERSION}");
        let message = match result.as_deref().and_then(|s| field(s, "tag_name")) {
            Some(tag) if tag == current.as_str() => {
                let commit = get("/repos/geek-fei/GlowDesk/git/ref/tags/v0.1.0");
                match (
                    option_env!("GITHUB_SHA"),
                    commit.as_deref().and_then(|s| field(s, "sha")),
                ) {
                    (Some(a), Some(b)) if a != b => "同版本有新的构建。".into(),
                    (Some(_), Some(_)) => "当前已是最新发布版本。".into(),
                    _ => format!("最新版本号与当前一致（{tag}），未核对构建。"),
                }
            }
            Some(tag) => format!("当前 {current}，最新发布 {tag}。"),
            None => "未能获取版本，请检查网络或稍后重试。".into(),
        };
        if MessageBoxW(
            0,
            wide(&format!("{message}\n打开 GitHub 发布页？")).as_ptr(),
            wide(NAME).as_ptr(),
            MB_YESNO | MB_ICONINFORMATION,
        ) == IDYES
        {
            browse("https://github.com/geek-fei/GlowDesk/releases/latest");
        }
        BUSY.store(false, Ordering::SeqCst);
    });
}
#[test]
fn version() {
    assert_eq!(
        field(r#"{"tag_name": "v0.1.0"}"#, "tag_name"),
        Some("v0.1.0")
    );
}
