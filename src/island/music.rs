use super::*;
use media::{Command, Track};

const VOLUME_X: i32 = 367;
const BUTTON_Y: i32 = 118;
#[derive(Clone, Copy, PartialEq)]
enum Slider {
    Seek,
    Volume,
}
#[derive(Clone, Copy)]
struct Grab {
    kind: Slider,
    fraction: f32,
}
thread_local! {
 static GRAB:Cell<Option<Grab>>=const{Cell::new(None)};
 static VOLUME:Cell<bool>=const{Cell::new(false)};
 static TIMER:Cell<bool>=const{Cell::new(false)};
 static START:Instant=Instant::now();
}
pub(super) fn reset() {
    VOLUME.set(false);
}
pub(super) fn dragging() -> bool {
    GRAB.get().is_some()
}
pub(crate) fn palette() -> theme::Palette {
    let mut p = theme::current();
    if theme::selected(theme::Target::Island) == 2 {
        p.surface = 0xe2dfde;
        p.header = 0xf5f3f2;
        p.hover = 0xefedec;
        p.muted = 0x555050;
    }
    p
}
fn active() -> bool {
    FRAME.get() == STEPS && pages::current() == Some(pages::Page::Music)
}
pub(super) unsafe fn timer(h: HWND, playing: bool) {
    if playing != TIMER.replace(playing) {
        if playing {
            SetTimer(h, 12, 25, None);
        } else {
            KillTimer(h, 12);
        }
    }
}
pub(super) unsafe fn animate(h: HWND) {
    if !settings::music() || !media::playing() || thin() || IsWindowVisible(h) == 0 {
        timer(h, false);
        return;
    }
    InvalidateRect(h, null(), 0);
}
fn level(i: i32, t: f32, playing: bool) -> f32 {
    if !playing {
        return 3.5;
    }
    let k = i as f32;
    7.5 + 4. * (t * (5. + 0.7 * k) + 1.6 * k).sin()
}
pub(super) unsafe fn bars(g: &Canvas, x: i32, y: i32, playing: bool) {
    let t = START.with(|s| s.elapsed().as_secs_f32());
    let ink = theme::current().text;
    for i in 0..5 {
        let height = (level(i, t, playing) * g.dpi as f32 / 96.).round() as i32;
        let left = g.s(x - 9 + 4 * i);
        let top = g.s(y) - height / 2;
        g.surface
            .rect(left, top, left + g.s(2).max(2), top + height, 2, ink);
    }
}
fn geometry(split: bool) -> (i32, i32, i32) {
    if split {
        (44, 176, 82)
    } else {
        (95, 220, 93)
    }
}
fn on_seek_bar(split: bool, x: i32, y: i32) -> bool {
    let (left, width, center) = geometry(split);
    (left - 5..=left + width + 5).contains(&x) && (y - center).abs() <= 8
}
fn seek_ms(extent: i64, fraction: f32) -> i64 {
    (extent as f64 * fraction as f64).round() as i64
}
fn preview(kind: Slider, actual: f32) -> f32 {
    GRAB.get()
        .filter(|g| g.kind == kind)
        .map_or(actual, |g| g.fraction)
}
unsafe fn glyph(g: &Canvas, cx: i32, y: i32, px: i32, code: u16, color: u32) {
    let font = CreateFontW(
        -g.s(px),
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
        wide("Segoe MDL2 Assets").as_ptr(),
    );
    let old = SelectObject(g.dc, font);
    SetTextColor(g.dc, color);
    let mut bounds = RECT {
        left: g.s(cx - px),
        top: g.s(y - px),
        right: g.s(cx + px),
        bottom: g.s(y + px),
    };
    DrawTextW(
        g.dc,
        &code,
        1,
        &mut bounds,
        DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX,
    );
    SelectObject(g.dc, old);
    DeleteObject(font);
}
unsafe fn triangle(g: &Canvas, x: i32, y: i32, d: i32, r: i32, ink: u32) {
    let points = [
        POINT {
            x: g.s(x),
            y: g.s(y - r),
        },
        POINT {
            x: g.s(x + (r + 2) * d),
            y: g.s(y),
        },
        POINT {
            x: g.s(x),
            y: g.s(y + r),
        },
    ];
    let brush = CreateSolidBrush(ink);
    let old = SelectObject(g.dc, brush);
    let pen = SelectObject(g.dc, GetStockObject(NULL_PEN));
    Polygon(g.dc, points.as_ptr(), 3);
    SelectObject(g.dc, old);
    SelectObject(g.dc, pen);
    DeleteObject(brush);
}
unsafe fn strong(g: &Canvas, x: i32, y: i32, w: i32, size: i32, color: u32, text: &str) {
    g.surface.label(
        RECT {
            left: g.s(x),
            top: g.s(y),
            right: g.s(x + w),
            bottom: g.s(y + 18),
        },
        (size * g.dpi + 48) / 96,
        600,
        color,
        text,
        DT_SINGLELINE | DT_VCENTER,
    );
}
unsafe fn header_info(g: &Canvas, x: i32, date: &str, time: &str) {
    let c = palette();
    if resident::battery().is_some_and(|p| p.ac) {
        let green = if c.text & 255 < 128 {
            0x399c0c
        } else {
            0x73df47
        };
        g.surface.power_symbol(g.s(x + 161), g.s(19), g.dpi, green);
    }
    g.text(
        x + 172,
        10,
        71,
        18,
        10,
        c.muted,
        true,
        &date.replace(" ", ""),
    );
    strong(g, x + 244, 10, 93, 11, c.text, time);
    let hot = tooltip::active(g.h).is_some();
    if hot {
        g.box_(x + 382, 7, 22, 22, 5, blend(c.surface, c.text, 0.28));
    }
    glyph(
        g,
        x + 393,
        18,
        13,
        0xe713,
        if hot { c.text } else { c.muted },
    );
}
unsafe fn words(g: &Canvas, x: i32, t: &Track) {
    let c = palette();
    let dim = blend(c.surface, c.text, 0.48);
    g.box_(x + 232, 32, 1, 67, 0, blend(c.surface, c.text, 0.14));
    let Some(line) = lyrics::line(t, false) else {
        g.text(x + 244, 41, 137, 42, 12, c.muted, true, lyrics::status());
        return;
    };
    let (prev, next, shift) = lyrics::neighbours(t);
    let (a, b) = wrap(&line);
    let offset = if t.playing { shift * 20 / 18 } else { 0 };
    g.text(x + 245, 25 + offset, 136, 18, 11, dim, false, &prev);
    let y = if b.is_empty() { 55 } else { 48 };
    strong(g, x + 245, y + offset, 136, 13, c.text, a);
    if !b.is_empty() {
        strong(g, x + 245, y + 17 + offset, 136, 13, c.text, b);
    }
    if offset <= 6 {
        g.text(x + 245, 83 + offset, 136, 17, 11, dim, false, &next);
    }
}
fn wrap(s: &str) -> (&str, &str) {
    let mut units = 0;
    for (i, c) in s.char_indices() {
        units += if c.is_ascii() { 6 } else { 10 };
        if units > 90 {
            return s.split_at(i);
        }
    }
    (s, "")
}
pub(super) unsafe fn draw(g: &Canvas, x: i32, track: Option<&Track>, date: &str, time: &str) {
    let c = palette();
    let off = blend(c.surface, c.text, 0.22);
    let ink = if track.is_some() { c.text } else { off };
    let split = track.is_some() && lyrics::enabled(121);
    header_info(g, x, date, time);
    if let Some(t) = track {
        bars(g, x + VOLUME_X, 18, t.playing);
        let (size, top, tx, tw, ty) = if split {
            (44, 23, 99, 123, 26)
        } else {
            (62, 13, 120, 239, 37)
        };
        artwork(g, x + 44, top, size, t);
        strong(
            g,
            x + tx,
            ty,
            tw,
            if split { 13 } else { 15 },
            ink,
            &t.title,
        );
        let subtitle = if t.seek_failed.is_some() {
            "请在播放器内调整"
        } else if t.pending_seek.is_some() {
            "正在确认进度"
        } else {
            &t.artist
        };
        g.text(x + tx, ty + 18, tw, 18, 12, c.muted, false, subtitle);
        if split {
            words(g, x, t);
        }
    } else {
        g.box_(x + 44, 13, 62, 62, 13, blend(c.surface, 0xffffff, 0.29));
        g.text(
            x + 44,
            13,
            62,
            62,
            28,
            blend(c.surface, c.text, 0.38),
            true,
            "♫",
        );
        g.text(x + 120, 29, 215, 26, 15, c.text, false, "暂无音乐");
    }
    let (bx, bw, by) = geometry(split);
    let extent = track.map_or(0, Track::extent_ms);
    let elapsed_ms = track
        .map_or(0, |t| {
            t.pending_seek.map_or_else(|| t.clock_ms(), |(ms, _)| ms)
        })
        .max(0);
    let seeking = GRAB.get().is_some_and(|g| g.kind == Slider::Seek);
    let fraction = if extent > 0 {
        preview(Slider::Seek, (elapsed_ms as f32 / extent as f32).min(1.))
    } else {
        0.
    };
    let position = if seeking {
        seek_ms(extent, fraction)
    } else if extent > 0 {
        elapsed_ms.min(extent)
    } else {
        elapsed_ms
    };
    let seconds = position / 1000;
    let width = (bw as f32 * fraction).round() as i32;
    let base = if track.is_none() {
        blend(c.surface, 0xffffff, 0.32)
    } else {
        blend(c.surface, c.text, 0.23)
    };
    g.box_(x + bx, by - 2, bw, 4, 2, base);
    if width > 0 {
        g.box_(x + bx, by - 2, width, 4, 2, ink);
        if theme::selected(theme::Target::Island) == theme::CLOUD {
            let tail = width.min(56);
            for i in 0..tail {
                g.box_(
                    x + bx + width - tail + i,
                    by - 2,
                    1,
                    4,
                    0,
                    blend(c.hover, c.accent, (i + 1) as f32 / tail as f32),
                );
            }
        }
    }
    if seeking || (extent > 0 && cursor(g.h).is_some_and(|(x, y)| on_seek_bar(split, x, y))) {
        let r = if seeking { 6 } else { 5 };
        g.box_(x + bx + width - r, by - r, r * 2, r * 2, r, ink);
    }
    let (ty, sz, rx) = if split { (87, 10, 183) } else { (82, 14, 320) };
    let remaining = if extent > 0 {
        format!("-{}", elapsed((extent / 1000 - seconds).max(0)))
    } else {
        "--:--".into()
    };
    g.text(x + 43, ty, 51, 20, sz, ink, false, &elapsed(seconds));
    g.text(
        x + rx,
        ty,
        if split { 40 } else { 58 },
        20,
        sz,
        ink,
        true,
        &remaining,
    );
    let y = BUTTON_Y;
    g.text(
        x + 59,
        y - 12,
        30,
        24,
        15,
        if split { ink } else { off },
        true,
        "词",
    );
    for d in [-1, 1] {
        let cx = x + 210 + 48 * d;
        for delta in [-9, 0] {
            triangle(g, cx + delta * d, y, d, 7, ink);
        }
    }
    if track.is_some_and(|t| t.playing) {
        for k in [203, 212] {
            g.box_(x + k, y - 8, 5, 16, 0, ink);
        }
    } else {
        triangle(g, x + 205, y, 1, 8, ink);
    }
    if track.is_some() {
        let on = lyrics::enabled(122);
        g.box_(
            x + 279,
            108,
            68,
            20,
            10,
            if on {
                c.text
            } else {
                blend(c.surface, 0xffffff, 0.34)
            },
        );
        g.text(
            x + 279,
            108,
            68,
            20,
            11,
            if on { c.surface } else { c.muted },
            true,
            "岛上歌词",
        );
    }
    let volume = track.and_then(|t| t.volume);
    let (level, mute) = volume.unwrap_or_default();
    glyph(
        g,
        x + VOLUME_X,
        y,
        15,
        if mute || level == 0 && volume.is_some() {
            0xe74f
        } else {
            0xe767
        },
        if volume.is_some() { ink } else { off },
    );
    if VOLUME.get() && volume.is_some() {
        let v = preview(Slider::Volume, level as f32 / 100.);
        g.box_(x + 238, 72, 144, 33, 10, c.header);
        glyph(
            g,
            x + 253,
            88,
            13,
            if mute { 0xe74f } else { 0xe767 },
            c.text,
        );
        g.box_(x + 267, 86, 74, 4, 2, c.hover);
        let filled = (74. * v).round() as i32;
        g.box_(x + 267, 86, filled, 4, 2, c.accent);
        g.box_(x + 263 + filled, 84, 8, 8, 4, c.text);
        g.text(
            x + 345,
            76,
            35,
            24,
            11,
            c.text,
            true,
            &format!("{}%", (v * 100.).round() as u32),
        );
    }
}
fn fraction(kind: Slider, x: i32) -> f32 {
    let (start, len, _) = if kind == Slider::Volume {
        (267, 74, 88)
    } else {
        geometry(lyrics::enabled(121))
    };
    ((x - start) as f32 / len as f32).clamp(0., 1.)
}
unsafe fn cursor(h: HWND) -> Option<(i32, i32)> {
    let mut p = zeroed();
    if GetCursorPos(&mut p) == 0 || ScreenToClient(h, &mut p) == 0 {
        return None;
    }
    let dpi = body_dpi(h);
    Some((p.x * 96 / dpi, p.y * 96 / dpi))
}
pub(super) unsafe fn press(h: HWND, p: POINT) -> bool {
    if !active() {
        return false;
    }
    let Some(t) = media::current() else {
        return false;
    };
    let dpi = body_dpi(h);
    let (x, y) = (p.x * 96 / dpi, p.y * 96 / dpi);
    let kind = if VOLUME.get()
        && t.volume.is_some()
        && (263..346).contains(&x)
        && (74..104).contains(&y)
    {
        Slider::Volume
    } else if t.extent_ms() > 0 && on_seek_bar(lyrics::enabled(121), x, y) {
        Slider::Seek
    } else {
        return false;
    };
    SetCapture(h);
    if GetCapture() == h {
        GRAB.set(Some(Grab {
            kind,
            fraction: fraction(kind, x),
        }));
        InvalidateRect(h, null(), 0);
    }
    true
}
pub(super) unsafe fn motion(h: HWND) -> bool {
    let Some(mut grab) = GRAB.get() else {
        if active() && !TIMER.get() {
            InvalidateRect(h, null(), 0);
        }
        return false;
    };
    if let Some((x, _)) = cursor(h) {
        grab.fraction = fraction(grab.kind, x);
        GRAB.set(Some(grab));
        InvalidateRect(h, null(), 0);
    }
    true
}
pub(super) unsafe fn cancel(h: HWND) {
    if GRAB.take().is_some() {
        if GetCapture() == h {
            ReleaseCapture();
        }
        InvalidateRect(h, null(), 0);
    }
}
pub(super) unsafe fn release(h: HWND, l: isize) -> bool {
    let Some(grab) = GRAB.take() else {
        return false;
    };
    if GetCapture() == h {
        ReleaseCapture();
    }
    if active() {
        if let Some(t) = media::current() {
            let value = fraction(grab.kind, l as i16 as i32 * 96 / body_dpi(h));
            let cmd = match grab.kind {
                Slider::Seek => {
                    let extent = t.extent_ms();
                    if extent == 0 {
                        InvalidateRect(h, null(), 0);
                        return true;
                    }
                    Command::Seek(seek_ms(extent, value))
                }
                Slider::Volume => Command::Volume((100. * value).round() as u32),
            };
            media::request(h, cmd);
        }
    }
    InvalidateRect(h, null(), 0);
    true
}
pub(super) unsafe fn wheel(h: HWND, delta: i16, horizontal: bool) -> bool {
    if !active() || horizontal || delta == 0 {
        return false;
    }
    let Some((x, y)) = cursor(h) else {
        return false;
    };
    if (x - VOLUME_X).abs() < 17 && (y - BUTTON_Y).abs() < 14
        || VOLUME.get() && (238..382).contains(&x) && (72..105).contains(&y)
    {
        if let Some((v, _)) = media::current().and_then(|t| t.volume) {
            media::request(
                h,
                Command::Volume((v as i32 + 4 * delta.signum() as i32).clamp(0, 100) as u32),
            );
            return true;
        }
    }
    false
}
pub(super) fn control(x: i32, y: i32) -> Option<Command> {
    if (y - BUTTON_Y).abs() > 13 {
        return None;
    }
    match x {
        141..=183 => Some(Command::Previous),
        189..=231 => Some(Command::Toggle),
        237..=278 => Some(Command::Next),
        _ => None,
    }
}
fn gear_at(x: i32, y: i32) -> bool {
    (380..407).contains(&x) && (0..32).contains(&y)
}
pub(super) unsafe fn gear_hover(h: HWND) {
    if active() && GetCapture() == 0 && cursor(h).is_some_and(|(x, y)| gear_at(x, y)) {
        let dpi = body_dpi(h);
        tooltip::hover(h, 393 * dpi / 96, 35 * dpi / 96, "设置");
    } else {
        tooltip::clear(h);
    }
}
pub(super) unsafe fn click(h: HWND, x: i32, y: i32) {
    if gear_at(x, y) {
        panel::open();
        return;
    }

    let Some(t) = media::current() else { return };
    if (x - VOLUME_X).abs() < 17 && (y - BUTTON_Y).abs() <= 13 && t.volume.is_some() {
        VOLUME.set(!VOLUME.get());
        InvalidateRect(h, null(), 0);
        return;
    }
    if VOLUME.replace(false) && t.volume.is_some() {
        if (238..263).contains(&x) && (72..105).contains(&y) {
            media::request(h, Command::Mute);
        }
        InvalidateRect(h, null(), 0);
        return;
    }
    if let Some(cmd) = control(x, y) {
        media::request(h, cmd);
    } else if (y - BUTTON_Y).abs() <= 13 {
        match x {
            57..=91 => settings::action(121),
            279..=347 => settings::action(122),
            _ => {}
        }
    } else if lyrics::enabled(121) && (239..381).contains(&x) && (26..100).contains(&y) {
        lyrics::request_online(h);
    }
}
#[test]
fn music_states() {
    assert_eq!(level(2, 0., false), level(3, 1., false));
    assert_ne!(level(1, 0., true), level(1, 0.2, true));
    assert!(on_seek_bar(true, 132, 82));
    assert!(on_seek_bar(false, 315, 93));
    assert!(!on_seek_bar(true, 132, 118));
    assert_eq!(fraction(Slider::Volume, 304), 0.5);
    assert_eq!(fraction(Slider::Seek, 132), 0.5);
    assert_eq!(seek_ms(215_600, fraction(Slider::Seek, 132)), 107_800);
    assert_eq!(seek_ms(215_600, fraction(Slider::Seek, 230)), 215_600);
    assert_eq!(wrap("一二三四五六七八九十"), ("一二三四五六七八九", "十"));
}

#[test]
fn settings_hit_area() {
    assert!(gear_at(393, 18));
    assert!(!gear_at(379, 18));
    assert!(!gear_at(393, 32));
}
