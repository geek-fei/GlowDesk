//! A dedicated directory on the desktop volume keeps transfers atomic.
//! Never fall back to copy/delete and never replace another file.
use super::*;
use std::{fs, io, os::windows::fs::MetadataExt, path::Path};
use windows_sys::Win32::Storage::FileSystem::*;
const STORE: &str = ".GlowDesk-Storage";
const MARKER: &str = "GlowDesk-v1";
#[derive(Clone)]
pub struct Store {
    desktop: PathBuf,
}
fn err(s: &str) -> io::Error {
    io::Error::other(s)
}
fn check_dir(p: &Path) -> io::Result<()> {
    let m = fs::symlink_metadata(p)?;
    if !m.is_dir() || m.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
        return Err(err("收纳目录异常，已停止移动"));
    }
    Ok(())
}
impl Store {
    pub fn current() -> io::Result<Self> {
        if settings::smoke() {
            return Ok(Self {
                desktop: std::env::temp_dir()
                    .join(format!("GlowDesk-Smoke-{}", std::process::id()))
                    .join("Desktop"),
            });
        }
        let mut buf = [0u16; 260];
        if unsafe { SHGetFolderPathW(0, CSIDL_DESKTOPDIRECTORY as i32, 0, 0, buf.as_mut_ptr()) }
            != 0
        {
            return Err(err("无法获取个人桌面路径"));
        }
        let len = buf.iter().position(|x| *x == 0).unwrap_or_default();
        let desktop = PathBuf::from(OsString::from_wide(&buf[..len]));
        if !desktop.is_absolute() {
            return Err(err("个人桌面不可用"));
        }
        Ok(Self { desktop })
    }
    pub fn cleanup_test(&self) {
        assert!(settings::smoke());
        let _ = fs::remove_file(self.root().join(MARKER));
        let _ = fs::remove_dir(self.root());
        let _ = fs::remove_dir(&self.desktop);
    }
    pub fn desktop(&self) -> &Path {
        &self.desktop
    }
    fn root(&self) -> PathBuf {
        self.desktop.join(STORE)
    }
    fn dir(&self, slot: usize) -> PathBuf {
        self.root().join(format!("box-{slot}"))
    }
    pub fn owns(&self, slot: usize, p: &Path) -> bool {
        p.parent() == Some(self.dir(slot).as_path())
    }
    fn verify(&self) -> io::Result<()> {
        let root = self.root();
        check_dir(&root)?;
        if fs::read(root.join(MARKER))? != b"GlowDesk storage v1" {
            return Err(err("收纳目录标识不正确"));
        }
        // Upgrade verified v1 stores without changing Explorer preferences.
        // A failed attribute update must never block recovery.
        let path = path16(&root);
        unsafe {
            let attrs = GetFileAttributesW(path.as_ptr());
            let flags = FILE_ATTRIBUTE_HIDDEN | FILE_ATTRIBUTE_SYSTEM;
            if attrs != INVALID_FILE_ATTRIBUTES && attrs & flags != flags {
                SetFileAttributesW(path.as_ptr(), attrs | flags);
            }
        }
        Ok(())
    }
    fn prepare(&self, slot: usize) -> io::Result<PathBuf> {
        let root = self.root();
        match fs::create_dir(&root) {
            Ok(()) => {
                if unsafe { SetFileAttributesW(path16(&root).as_ptr(), FILE_ATTRIBUTE_HIDDEN) } == 0
                {
                    return Err(io::Error::last_os_error());
                }
                fs::write(root.join(MARKER), b"GlowDesk storage v1")?;
            }
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(e),
        }
        self.verify()?;
        let dir = self.dir(slot);
        if let Err(e) = fs::create_dir(&dir) {
            if e.kind() != io::ErrorKind::AlreadyExists {
                return Err(e);
            }
        }
        check_dir(&dir)?;
        Ok(dir)
    }
    pub fn items(&self, slot: usize) -> io::Result<Vec<PathBuf>> {
        if !self.root().try_exists()? {
            return Ok(vec![]);
        }
        self.verify()?;
        let path = self.dir(slot);
        if !path.try_exists()? {
            return Ok(vec![]);
        }
        check_dir(&path)?;
        fs::read_dir(path)?.map(|e| e.map(|v| v.path())).collect()
    }
    pub fn take(&self, slot: usize, p: &Path) -> io::Result<PathBuf> {
        let name = p.file_name().ok_or_else(|| err("无效路径"))?;
        if p.parent() != Some(self.desktop.as_path())
            || name.to_string_lossy().eq_ignore_ascii_case(STORE)
        {
            return Err(err("仅支持个人桌面顶层的文件、文件夹或快捷方式"));
        }
        let meta = fs::symlink_metadata(p)?;
        if meta.file_attributes() & (FILE_ATTRIBUTE_SYSTEM | FILE_ATTRIBUTE_REPARSE_POINT) != 0 {
            return Err(err("系统文件、云占位文件及重解析点暂不支持移动"));
        }
        if let Ok(exe) = std::env::current_exe() {
            if exe.starts_with(p) {
                return Err(err("无法收纳正在运行的程序或其所在目录"));
            }
        }
        move_unique(p, &self.prepare(slot)?)
    }
    pub fn restore(&self, slot: usize, p: &Path) -> io::Result<PathBuf> {
        if !self.owns(slot, p) {
            return Err(err("不是此格子的收纳文件"));
        }
        self.verify()?;
        check_dir(&self.dir(slot))?;
        move_unique(p, &self.desktop)
    }
    pub fn finish(&self, slot: usize) -> io::Result<()> {
        if !self.root().try_exists()? {
            return Ok(());
        }
        self.verify()?;
        let dir = self.dir(slot);
        if dir.try_exists()? {
            check_dir(&dir)?;
            fs::remove_dir(dir)?;
        }
        Ok(())
    }
}
fn move_unique(src: &Path, dest: &Path) -> io::Result<PathBuf> {
    let is_dir = fs::symlink_metadata(src)?.is_dir();
    let name = src.file_name().ok_or_else(|| err("文件名无效"))?;
    let mut path = dest.join(name);
    let src16 = path16(src);
    for n in 2..=10001 {
        if unsafe { MoveFileExW(src16.as_ptr(), path16(&path).as_ptr(), 0) } != 0 {
            return Ok(path);
        }
        let e = io::Error::last_os_error();
        if !matches!(e.raw_os_error(), Some(80 | 183)) && fs::symlink_metadata(&path).is_err() {
            return Err(e);
        }
        let mut next = if is_dir {
            name.to_owned()
        } else {
            src.file_stem().unwrap_or(name).to_owned()
        };
        next.push(format!(" ({n})"));
        if !is_dir {
            if let Some(ext) = src.extension() {
                next.push(".");
                next.push(ext);
            }
        }
        path = dest.join(next);
    }
    Err(err("同名项目过多，未移动"))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn restore_without_overwrite() {
        let desktop = std::env::temp_dir().join(format!(
            "glow-restore-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir(&desktop).unwrap();
        let st = Store {
            desktop: desktop.clone(),
        };
        let a = desktop.join("示例.txt");
        fs::write(&a, "original").unwrap();
        let stored = st.take(3, &a).unwrap();
        let flags = FILE_ATTRIBUTE_HIDDEN | FILE_ATTRIBUTE_SYSTEM;
        assert_eq!(
            fs::metadata(st.root()).unwrap().file_attributes() & flags,
            flags
        );
        assert!(!a.exists());
        fs::write(&a, "new").unwrap();
        assert!(st.restore(4, &stored).is_err());
        use std::os::windows::fs::OpenOptionsExt;
        let locked = fs::OpenOptions::new()
            .read(true)
            .share_mode(0)
            .open(&stored)
            .unwrap();
        assert!(st.restore(3, &stored).is_err());
        assert!(stored.exists());
        assert!(st.finish(3).is_err());
        drop(locked);
        let out = st.restore(3, &stored).unwrap();
        assert_eq!(out, desktop.join("示例 (2).txt"));
        assert_eq!(fs::read_to_string(&a).unwrap(), "new");
        assert_eq!(fs::read_to_string(&out).unwrap(), "original");
        let d = desktop.join("完整目录");
        fs::create_dir(&d).unwrap();
        let nested = d.join("data");
        fs::write(&nested, "ok").unwrap();
        assert!(st.take(0, &nested).is_err());
        let folder = st.take(3, &d).unwrap();
        assert!(!d.exists());
        assert!(st.finish(3).is_err());
        st.restore(3, &folder).unwrap();
        assert_eq!(fs::read_to_string(&nested).unwrap(), "ok");
        st.finish(3).unwrap();
        for f in [a, out, nested, st.root().join(MARKER)] {
            fs::remove_file(f).unwrap()
        }
        for f in [d, st.root(), desktop] {
            fs::remove_dir(f).unwrap()
        }
    }
}
