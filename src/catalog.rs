use std::{
    collections::BTreeMap,
    fs,
    os::windows::fs::MetadataExt,
    path::{Path, PathBuf},
};
pub fn group(p: &Path, folder: bool) -> &'static str {
    if folder {
        return "文件夹";
    }
    match p
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase()
        .as_str()
    {
        "lnk" | "url" | "exe" | "appref-ms" => "应用与快捷方式",
        "doc" | "docx" | "xls" | "xlsx" | "ppt" | "pptx" | "pdf" | "txt" | "md" | "csv" | "rtf" => {
            "文档"
        }
        "png" | "jpg" | "jpeg" | "gif" | "svg" | "webp" | "ico" | "bmp" | "heic" => "图片",
        "mp4" | "mov" | "mkv" | "mp3" | "wav" | "avi" | "flac" => "影音",
        "zip" | "7z" | "rar" | "tar" | "gz" => "压缩包",
        _ => "其他文件",
    }
}
pub fn scan(roots: &[PathBuf]) -> BTreeMap<&'static str, Vec<PathBuf>> {
    let mut groups = BTreeMap::<_, Vec<_>>::new();
    for root in roots {
        let Ok(entries) = fs::read_dir(root) else {
            continue;
        };
        for entry in entries.flatten() {
            let Ok(meta) = entry.metadata() else { continue };
            if meta.file_attributes() & 6 != 0 {
                continue;
            }
            let path = entry.path();
            groups
                .entry(group(&path, meta.is_dir()))
                .or_default()
                .push(path);
        }
    }
    for files in groups.values_mut() {
        files.sort_by_cached_key(|p| {
            p.file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .to_lowercase()
        });
    }
    groups
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn categories() {
        assert_eq!(group(Path::new("相册.JPG"), false), "图片");
        assert_eq!(group(Path::new("x.zip"), true), "文件夹");
        assert_eq!(group(Path::new("README"), false), "其他文件");
        assert_eq!(group(Path::new("a.LnK"), false), "应用与快捷方式");
    }
    #[test]
    fn read_only() {
        let root = std::env::temp_dir().join(format!("glow-test-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        let p = root.join("示例.txt");
        fs::write(&p, b"demo").unwrap();
        let groups = scan(std::slice::from_ref(&root));
        assert_eq!(groups["文档"], [p.clone()]);
        assert_eq!(fs::read(&p).unwrap(), b"demo");
        fs::remove_file(p).unwrap();
        fs::remove_dir(root).unwrap();
    }
}
