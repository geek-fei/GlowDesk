// Link the same icon for MSVC and the standalone Rust GNU toolchain (no windres).
use std::{env, fs, path::PathBuf};
fn word(buf: &mut Vec<u8>, n: usize) {
    buf.extend(u16::try_from(n).unwrap().to_le_bytes());
}
fn dword(buf: &mut Vec<u8>, n: usize) {
    buf.extend(u32::try_from(n).unwrap().to_le_bytes());
}
fn align(buf: &mut Vec<u8>) {
    while buf.len() % 4 != 0 {
        buf.push(0)
    }
}
fn record(buf: &mut Vec<u8>, kind: usize, id: usize, data: &[u8]) {
    dword(buf, data.len());
    dword(buf, 32);
    for v in [65535, kind, 65535, id] {
        word(buf, v)
    }
    dword(buf, 0);
    word(buf, if kind == 0 { 0 } else { 0x1030 });
    word(buf, 0);
    buf.extend([0; 8]);
    buf.extend(data);
    align(buf);
}
// COFF AMD64 resource section: type -> image ID -> language -> data.
fn coff(images: &[&[u8]], group: &[u8]) -> Vec<u8> {
    let count = images.len() + 1;
    let lang = 32 + 16 + 8 * images.len() + 24;
    let leaves = lang + 24 * count;
    let mut section = Vec::new();
    let s = &mut section;
    let dir = |b: &mut Vec<u8>, n| {
        b.extend([0; 14]);
        word(b, n);
    };
    let entry = |b: &mut Vec<u8>, id, offset| {
        dword(b, id);
        dword(b, 0x80000000 | offset)
    };
    dir(s, 2);
    entry(s, 3, 32);
    entry(s, 14, lang - 24);
    dir(s, count - 1);
    for i in 0..count - 1 {
        entry(s, i + 1, lang + 24 * i)
    }
    dir(s, 1);
    entry(s, 101, lang + 24 * (count - 1));
    for i in 0..count {
        dir(s, 1);
        dword(s, 0);
        dword(s, leaves + i * 16);
    }
    let mut payload = Vec::new();
    let mut reloc = Vec::new();
    for data in images.iter().copied().chain([group]) {
        dword(&mut reloc, s.len());
        dword(&mut reloc, 0);
        word(&mut reloc, 3); // ADDR32NB
        dword(s, leaves + count * 16 + payload.len());
        dword(s, data.len());
        s.extend([0; 8]);
        payload.extend(data);
        align(&mut payload);
    }
    s.extend(payload);
    let mut o = Vec::new();
    let b = &mut o;
    word(b, 0x8664);
    word(b, 1);
    dword(b, 0);
    dword(b, 60 + s.len() + reloc.len());
    dword(b, 1);
    dword(b, 0);
    b.extend(*b".rsrc\0\0\0");
    b.extend([0; 8]);
    dword(b, s.len());
    dword(b, 60);
    dword(b, 60 + s.len());
    dword(b, 0);
    word(b, count);
    word(b, 0);
    dword(b, 0x40300040);
    b.extend_from_slice(s);
    b.extend(reloc);
    b.extend(*b".rsrc\0\0\0");
    dword(b, 0);
    word(b, 1);
    word(b, 0);
    b.extend([3, 0]);
    dword(b, 4);
    o
}
fn main() {
    println!("cargo:rerun-if-changed=assets/GlowDesk.ico");
    let icon = include_bytes!("assets/GlowDesk.ico");
    let mut images = Vec::new();
    let mut group = icon[..6].to_vec();
    let read =
        |offset: usize| u32::from_le_bytes(icon[offset..offset + 4].try_into().unwrap()) as usize;
    for n in 0..u16::from_le_bytes([icon[4], icon[5]]) as usize {
        let i = 6 + 16 * n;
        let start = read(i + 12);
        images.push(&icon[start..start + read(i + 8)]);
        group.extend(&icon[i..i + 12]);
        word(&mut group, n + 1);
    }
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let (path, data) = if env::var("CARGO_CFG_TARGET_ENV").unwrap() == "msvc" {
        let mut res = Vec::new();
        record(&mut res, 0, 0, &[]);
        for (i, data) in images.iter().enumerate() {
            record(&mut res, 3, i + 1, data)
        }
        record(&mut res, 14, 101, &group);
        (out.join("icon.res"), res)
    } else {
        assert_eq!(env::var("CARGO_CFG_TARGET_ARCH").unwrap(), "x86_64");
        (out.join("icon.o"), coff(&images, &group))
    };
    fs::write(&path, data).unwrap();
    println!("cargo:rustc-link-arg={}", path.display());
}
