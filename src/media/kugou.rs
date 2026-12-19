use crate::*;
use windows::{
    Graphics::Imaging::{BitmapPixelFormat, SoftwareBitmap},
    Media::Ocr::OcrEngine,
    Storage::Streams::DataWriter,
};
use windows_sys::Win32::Storage::Xps::PrintWindow;

fn times(text: &str) -> Option<(i64, i64)> {
    fn secs(s: &str) -> Option<i64> {
        let (m, s) = s.split_once(':')?;
        if m.len() != 2 || s.len() != 2 || !m.bytes().chain(s.bytes()).all(|b| b.is_ascii_digit()) {
            return None;
        }
        let m = m.parse::<u32>().ok()?;
        let s = s.parse::<u32>().ok()?;
        (m < 100 && s < 60).then_some((m * 60 + s) as i64)
    }
    let clean = text.replace(' ', "").replace('：', ":");
    let (a, b) = clean.split_once('/')?;
    let (pos, end) = (secs(a)?, secs(b)?);
    (pos <= end && end > 0).then_some((pos, end))
}

unsafe fn read_clock(dc: HDC, x: i32, y: i32, w: i32, b: i32, k: i32) -> Option<(i64, i64)> {
    let mut pixels = Vec::new();
    for j in 0..b {
        let mut row = Vec::new();
        for i in 0..w {
            let v = (GetPixel(dc, x + i, y + j) >> 8) as u8;
            row.extend(std::iter::repeat_n(255 - v, k as usize));
        }
        for _ in 0..k {
            pixels.extend_from_slice(&row);
        }
    }
    let writer = DataWriter::new().ok()?;
    writer.WriteBytes(&pixels).ok()?;
    let img = SoftwareBitmap::CreateCopyFromBuffer(
        &writer.DetachBuffer().ok()?,
        BitmapPixelFormat::Gray8,
        w * k,
        b * k,
    )
    .ok()?;
    let reader = OcrEngine::TryCreateFromUserProfileLanguages().ok()?;
    let text = reader
        .RecognizeAsync(&img)
        .ok()?
        .get()
        .ok()?
        .Text()
        .ok()?
        .to_string_lossy();
    times(&text)
}

pub(super) struct Bar {
    h: HWND,
    width: i32,
    height: i32,
    left: i32,
    right: i32,
    y: i32,
    pub position: i64,
    pub duration: i64,
}
impl Bar {
    pub unsafe fn seek(&self, ms: i64) -> bool {
        let mut rect = zeroed();
        if IsIconic(self.h) != 0
            || IsWindowVisible(self.h) == 0
            || GetClientRect(self.h, &mut rect) == 0
            || rect.right != self.width
            || rect.bottom != self.height
        {
            return false;
        }
        let x = self.left + ((self.right - self.left) as i64 * ms / (self.duration * 1000)) as i32;
        let point = (self.y << 16 | x.clamp(self.left + 1, self.right - 1)) as isize;
        PostMessageW(self.h, WM_MOUSEMOVE, 0, point) != 0
            && PostMessageW(self.h, WM_LBUTTONDOWN, 1, point) != 0
            && PostMessageW(self.h, WM_LBUTTONUP, 0, point) != 0
    }
}
pub(super) unsafe fn timeline() -> Option<Bar> {
    let mut h = 0;
    loop {
        h = FindWindowExW(0, h, wide("kugou_ui").as_ptr(), null());
        if h == 0 {
            return None;
        }
        let mut r = zeroed();
        GetClientRect(h, &mut r);
        if IsWindowVisible(h) == 0 || IsIconic(h) != 0 {
            continue;
        }
        if r.right < 600 || r.bottom < 350 {
            continue;
        }
        let dpi = GetDpiForWindow(h) as i32;
        let scale = |n: i32| n * dpi / 96;
        let w = r.right;
        let b = r.bottom;
        if w > 6000 || b > 4000 {
            return None;
        }
        let dc = CreateCompatibleDC(0);
        if dc == 0 {
            return None;
        }
        let img = surface::Surface::new(dc, w, b);
        let y = b - scale(117);

        let old = SelectObject(dc, img.bitmap);
        let result = (|| {
            if img.bitmap == 0 || PrintWindow(h, dc, 3) == 0 {
                return None;
            }
            // Confirm a continuous track with both ends before accepting the clock or sending input.
            let line = |x| {
                let v = GetPixel(dc, x, y);
                let below = GetPixel(dc, x, y + scale(6));
                [0, 8, 16]
                    .into_iter()
                    .any(|n| ((v >> n) & 255u32).abs_diff((below >> n) & 255u32) > 24)
            };
            let left = (0..w / 3).find(|&x| line(x))?;
            let right = (w * 2 / 3..w).rev().find(|&x| line(x))?;
            if (left + right - w).abs() > scale(5)
                || right - left < scale(660)
                || !(left..right).step_by(20).all(line)
            {
                return None;
            }
            let end = (left + scale(210)..(left + scale(380)).min((left + right) / 2 - scale(80)))
                .rev()
                .find(|&x| {
                    let green = |y| (GetPixel(dc, x, y) >> 8) & 255u32;
                    let bg = green(y + scale(53));
                    (33..45).any(|v| green(y + scale(v)).abs_diff(bg) > 60)
                })?;
            let clock = [4, 2, 3].into_iter().find_map(|k| {
                read_clock(dc, end - scale(82), y + scale(27), scale(96), scale(24), k)
            })?;
            Some(Bar {
                h,
                width: w,
                height: b,
                left,
                right,
                y,
                position: clock.0,
                duration: clock.1,
            })
        })();
        SelectObject(dc, old);
        DeleteDC(dc);
        return result;
    }
}
#[test]
fn playback_time() {
    assert_eq!(times("03 ： 08 / 04 ： 37"), Some((188, 277)));
    assert_eq!(times("02:59/04:37"), Some((179, 277)));
    for bad in ["03:02 / :37", "02:61/03:00", "09:00/01:00", "00:00/00:00"] {
        assert_eq!(times(bad), None);
    }
}
