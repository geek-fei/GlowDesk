use super::*;
use placement::Edge;

// A top-down DIB lets GDI draw text at native DPI and keeps subpixel coverage at edges.
pub struct Surface {
    pub bitmap: HBITMAP,
    bits: *mut u32,
    w: i32,
    h: i32,
}
fn coverage(dx: i32, dy: i32, r: i32) -> u32 {
    if dx >= r || dy >= r {
        return 255;
    }
    let x = (r - dx) as f32 - 0.5;
    let y = (r - dy) as f32 - 0.5;
    ((r as f32 + 0.5 - (x * x + y * y).sqrt()).clamp(0., 1.) * 255. + 0.5) as u32
}
fn mix(dst: u32, src: u32, a: u32) -> u32 {
    let part = |shift: u32| {
        ((((src >> shift) & 255) * a + ((dst >> shift) & 255) * (255 - a) + 127) / 255) << shift
    };
    if a == 255 {
        return src;
    }
    if a == 0 {
        return dst;
    }
    part(0) | part(8) | part(16)
}
// Cache grayscale masks instead of rendered colors: skins can change while text stays put.
#[derive(PartialEq, Eq, Hash)]
struct Label {
    text: String,
    w: i32,
    h: i32,
    px: i32,
    weight: i32,
    flags: u32,
}
thread_local! {static LABELS:std::cell::RefCell<std::collections::HashMap<Label,Vec<u8>>>=Default::default();}
fn label_scale(px: i32) -> i32 {
    if px < 20 {
        3
    } else {
        2
    }
}
unsafe fn label_font(px: i32, weight: i32) -> HFONT {
    let scale = label_scale(px);
    CreateFontW(
        -px * scale,
        0,
        0,
        0,
        weight,
        0,
        0,
        0,
        1,
        0,
        0,
        ANTIALIASED_QUALITY as u32,
        0,
        wide("Microsoft YaHei UI").as_ptr(),
    )
}

// Match the supersampled drawing path. Keep a small cache for animation frames.
pub unsafe fn text_width(text: &str, px: i32, weight: i32) -> i32 {
    thread_local! {static WIDTHS:std::cell::RefCell<Vec<(String,i32,i32,i32)>>=const{std::cell::RefCell::new(Vec::new())};}
    WIDTHS.with(|cache| {
        let mut entries = cache.borrow_mut();
        if let Some(e) = entries
            .iter()
            .find(|e| e.1 == px && e.2 == weight && e.0 == text)
        {
            return e.3;
        }
        let dc = CreateCompatibleDC(0);
        let font = label_font(px, weight);
        let old = SelectObject(dc, font);
        let mut bounds = zeroed();
        DrawTextW(
            dc,
            wide(text).as_ptr(),
            -1,
            &mut bounds,
            DT_CALCRECT | DT_SINGLELINE | DT_NOPREFIX,
        );
        SelectObject(dc, old);
        DeleteObject(font);
        DeleteDC(dc);
        let scale = label_scale(px);
        let w = (bounds.right + scale - 1) / scale;
        if entries.len() >= 24 {
            entries.clear()
        }
        if text.len() <= 2048 {
            entries.push((text.to_owned(), px, weight, w))
        }
        w
    })
}
impl Label {
    unsafe fn render(&self) -> Vec<u8> {
        // Large outlines avoid the small, aliased bitmap strikes in some CJK fonts.
        let scale = label_scale(self.px);
        let (w, h) = (self.w * scale, self.h * scale);
        let dc = CreateCompatibleDC(0);
        let mask = Surface::new(dc, w, h);
        if dc == 0 || mask.bits.is_null() {
            DeleteDC(dc);
            return vec![];
        }
        let old = SelectObject(dc, mask.bitmap);
        let font = label_font(self.px, self.weight);
        let prev = SelectObject(dc, font);
        PatBlt(dc, 0, 0, w, h, BLACKNESS);
        SetBkMode(dc, TRANSPARENT as i32);
        SetTextColor(dc, 0xffffff);
        let mut bounds = RECT {
            left: 0,
            top: 0,
            right: w,
            bottom: h,
        };
        DrawTextW(
            dc,
            wide(&self.text).as_ptr(),
            -1,
            &mut bounds,
            self.flags | DT_NOPREFIX | DT_END_ELLIPSIS,
        );
        GdiFlush();
        SelectObject(dc, prev);
        DeleteObject(font);
        SelectObject(dc, old);
        DeleteDC(dc);
        let mut result = Vec::with_capacity((self.w * self.h) as usize);
        let samples = (scale * scale) as u32;
        for y in 0..self.h {
            for x in 0..self.w {
                let mut total = 0;
                for j in 0..scale {
                    let start = mask.bits.add(((y * scale + j) * w + x * scale) as usize);
                    for i in 0..scale {
                        total += *start.add(i as usize) & 255;
                    }
                }
                let alpha = (total + samples / 2) / samples;
                result.push((alpha + alpha * (255 - alpha) / 1024) as u8);
            }
        }
        result
    }
}
impl Surface {
    pub unsafe fn label(&self, b: RECT, px: i32, weight: i32, color: u32, text: &str, flags: u32) {
        let (w, h) = (b.right - b.left, b.bottom - b.top);
        if self.bits.is_null() || w <= 0 || h <= 0 || text.is_empty() || w > 16384 || h > 2048 {
            return;
        }
        let c = color.swap_bytes() >> 8;
        let key = Label {
            text: text.to_owned(),
            w,
            h,
            px,
            weight,
            flags,
        };
        GdiFlush();
        LABELS.with(|cell| {
            let mut cache = cell.borrow_mut();
            if cache.len() >= 192 && !cache.contains_key(&key) {
                cache.clear();
            }
            let mask = cache.entry(key).or_insert_with_key(|k| k.render());
            for (j, row) in mask.chunks_exact(w as usize).enumerate() {
                let y = b.top + j as i32;
                if y < 0 || y >= self.h {
                    continue;
                }
                for (i, &alpha) in row.iter().enumerate() {
                    if alpha == 0 {
                        continue;
                    }
                    let x = b.left + i as i32;
                    if x < 0 || x >= self.w {
                        continue;
                    }
                    let pixel = self.bits.add((y * self.w + x) as usize);
                    *pixel = mix(*pixel, c, alpha as u32);
                }
            }
        });
    }

    pub unsafe fn new(dc: HDC, w: i32, h: i32) -> Self {
        let mut info: BITMAPINFO = zeroed();
        info.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
        info.bmiHeader.biWidth = w;
        info.bmiHeader.biHeight = -h;
        info.bmiHeader.biPlanes = 1;
        info.bmiHeader.biBitCount = 32;
        let mut bits = null_mut();
        let bitmap = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut bits, 0, 0);
        Self {
            bitmap,
            bits: bits.cast(),
            w,
            h,
        }
    }
    // Supersample the small power symbol in logical coordinates. Both the
    // ring and bolt share one mask so the centre keeps its real background.
    pub unsafe fn blend_pixel(&self, x: i32, y: i32, color: u32, opacity: f32) {
        if opacity <= 0. || self.bits.is_null() || x < 0 || y < 0 || x >= self.w || y >= self.h {
            return;
        }
        let pixel = self.bits.add((y * self.w + x) as usize);
        *pixel = mix(*pixel, color.swap_bytes() >> 8, (opacity * 255.).round().min(255.) as u32);
    }
    pub unsafe fn power_symbol(&self, cx: i32, cy: i32, dpi: i32, color: u32) {
        if self.bits.is_null() {
            return;
        }
        let scale = dpi as f32 / 96.;
        let extent = (8.5 * scale).ceil() as i32;
        let ink = color.swap_bytes() >> 8;
        GdiFlush();
        for y in (cy - extent).max(0)..(cy + extent).min(self.h) {
            for x in (cx - extent).max(0)..(cx + extent).min(self.w) {
                let mut samples = 0;
                for sy in 0..4 {
                    for sx in 0..4 {
                        let u = ((x - cx) as f32 + (sx as f32 + 0.5) * 0.25) / scale;
                        let v = ((y - cy) as f32 + (sy as f32 + 0.5) * 0.25) / scale;
                        let r2 = u * u + v * v;
                        let (a, b) = if v > 0. { (-u, -v) } else { (u, v) };
                        let bolt = b >= -4.7 && a >= -2.7 - b * 0.87 && a <= 1.0 - b * 0.13
                            || b >= -0.85 && a <= 2.7 - b * 0.87 && a >= -1.0 - b * 0.13;
                        if (6.05 * 6.05..=8. * 8.).contains(&r2) || bolt {
                            samples += 1;
                        }
                    }
                }
                let pixel = self.bits.add((y * self.w + x) as usize);
                *pixel = mix(*pixel, ink, (samples * 255 + 8) / 16);
            }
        }
    }
    pub unsafe fn chevron(&self, cx: i32, cy: i32, span: i32, down: bool, color: u32) {
        if self.bits.is_null() {
            return;
        }
        GdiFlush();
        let color = color.swap_bytes() >> 8;
        let width = span as f32;
        let height = width * 0.95;
        for y in (cy - span).max(0)..(cy + span).min(self.h) {
            for x in (cx - span - 3).max(0)..(cx + span + 3).min(self.w) {
                let u = ((x - cx) as f32 + 0.5).abs();
                let v = ((y - cy) as f32 + 0.5) * if down { 1. } else { -1. } + height / 2.;
                let t =
                    ((u * width + v * height) / (width * width + height * height)).clamp(0., 1.);
                let d = (u - width * t).hypot(v - height * t);
                let a = ((width * 0.16 + 0.5 - d).clamp(0., 1.) * 255.) as u32;
                let ptr = self.bits.add((y * self.w + x) as usize);
                *ptr = mix(*ptr, color, a);
            }
        }
    }
    pub unsafe fn rect(&self, x: i32, y: i32, right: i32, bottom: i32, r: i32, color: u32) {
        if self.bits.is_null() || right <= x || bottom <= y {
            return;
        }
        let r = r.min((right - x) / 2).min((bottom - y) / 2);
        let left = x.max(0);
        let end = right.min(self.w);
        if left >= end {
            return;
        }
        GdiFlush();
        let color = color.swap_bytes() >> 8;
        for j in y.max(0)..bottom.min(self.h) {
            let row = std::slice::from_raw_parts_mut(
                self.bits.add((j * self.w + left) as usize),
                (end - left) as usize,
            );
            let dy = (j - y).min(bottom - j - 1);
            if dy >= r {
                row.fill(color);
                continue;
            }
            for (k, pixel) in row.iter_mut().enumerate() {
                let i = left + k as i32;
                *pixel = mix(*pixel, color, coverage((i - x).min(right - i - 1), dy, r));
            }
        }
    }
    pub unsafe fn present(
        &self,
        h: HWND,
        dc: HDC,
        r: i32,
        flat: Option<Edge>,
        palette: theme::Palette,
    ) {
        if self.bits.is_null() {
            return;
        }
        GdiFlush();
        let r = r.min(self.w / 2).min(self.h / 2);
        let bg = palette.surface.swap_bytes() >> 8;
        let head = palette.header.swap_bytes() >> 8;
        let alpha = palette.alpha as u32;
        for j in 0..self.h {
            let dy = match flat {
                Some(Edge::Top) => self.h - j - 1,
                Some(Edge::Bottom) => j,
                _ => j.min(self.h - j - 1),
            };
            let row = std::slice::from_raw_parts_mut(
                self.bits.add((j * self.w) as usize),
                self.w as usize,
            );
            for (i, px) in row.iter_mut().enumerate() {
                let mut a = alpha;
                let c = *px & 0xffffff;
                if a < 255 && c != bg && c != head {
                    // Preserve foreground contrast on translucent surfaces without hardening the glow.
                    let delta = |s: u32| ((c >> s) & 255).abs_diff((bg >> s) & 255);
                    a += (255 - a) * delta(0).max(delta(8)).max(delta(16)).min(128) / 128;
                }
                if dy < r {
                    let i = i as i32;
                    let dx = match flat {
                        Some(Edge::Left) => self.w - i - 1,
                        Some(Edge::Right) => i,
                        _ => i.min(self.w - i - 1),
                    };
                    a = (a * coverage(dx, dy, r) + 127) / 255;
                }
                *px = if a == 255 {
                    c | 0xff000000
                } else {
                    let part = |s: u32| ((((c >> s) & 255) * a + 127) / 255) << s;
                    (a << 24) | part(0) | part(8) | part(16)
                };
            }
        }
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            BlendFlags: 0,
            SourceConstantAlpha: 255,
            AlphaFormat: AC_SRC_ALPHA as u8,
        };
        let ok = UpdateLayeredWindow(
            h,
            0,
            null(),
            &SIZE {
                cx: self.w,
                cy: self.h,
            },
            dc,
            &POINT { x: 0, y: 0 },
            0,
            &blend,
            ULW_ALPHA,
        );
        debug_assert_ne!(ok, 0);
        if ok == 0 && settings::smoke() {
            panic!("layered window error {}", GetLastError());
        }
    }
}
impl Drop for Surface {
    fn drop(&mut self) {
        unsafe {
            DeleteObject(self.bitmap);
        }
    }
}
#[test]
fn transparent_pixels_preserve_background() {
    let mut pixels = [0x123456u32; 3];
    let surface = Surface {
        bitmap: 0,
        bits: pixels.as_mut_ptr(),
        w: 3,
        h: 1,
    };
    unsafe {
        surface.blend_pixel(0, 0, 0xff, 0.);
        surface.blend_pixel(1, 0, 0xff, 0.5);
        surface.blend_pixel(2, 0, 0xff, 1.);
    }
    assert_eq!(pixels, [0x123456, 0x891a2b, 0xff0000]);
}

#[test]
fn fractional_corners() {
    assert_eq!(coverage(0, 0, 16), 0);
    assert_eq!(coverage(16, 0, 16), 255);
    assert!((1..255).contains(&coverage(4, 4, 16)));
}

#[cfg(test)]
pub unsafe fn assert_fits(text: &str, px: i32, weight: i32, w: i32) {
    // Compare actual glyph masks against the same label with ample room.
    let render = |width| {
        Label {
            text: text.to_owned(),
            w: width,
            h: px * 2,
            px,
            weight,
            flags: DT_VCENTER | DT_SINGLELINE | DT_CENTER,
        }
        .render()
    };
    let actual = render(w);
    let reference = render(w + 128);
    assert!(actual.iter().any(|&v| v > 0));
    for (a, b) in actual
        .chunks_exact(w as usize)
        .zip(reference.chunks_exact(w as usize + 128))
    {
        assert!(
            a == &b[64..64 + w as usize],
            "text clipped: {text}, {px}px, width {w}"
        );
    }
}
