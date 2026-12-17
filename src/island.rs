use super::*;
use placement::Edge;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetCapture, ReleaseCapture, SetCapture};
#[derive(Clone, Copy)]
struct Drag {
    original: placement::Position,
    start: POINT,
    grab: i32,
    active: bool,
}
const SIDE: i32 = 36;
fn side() -> bool {
    placement::current().edge.side()
}
fn dimensions(dpi: i32) -> (i32, i32) {
    let (w, b) = if side() { (SIDE, HEIGHT) } else { (SMALL, BAR) };
    (w * dpi / 96, b * dpi / 96)
}
fn header(width: i32, height: i32) -> (i32, i32) {
    if FRAME.get() >= 9 && width >= 280 {
        return (6, 0);
    }
    match placement::current().edge {
        Edge::Left => (SIDE / 2 - 23, 2),
        Edge::Right => (width - SIDE / 2 - 23, 2),
        Edge::Top => ((width - SMALL) / 2, 0),
        Edge::Bottom => ((width - SMALL) / 2, height - BAR),
    }
}
#[derive(Clone, Copy)]
struct Motion {
    cursor: POINT,
    last: Instant,
    sample: Instant,
    glow: f32,
    speed: f32,
    stretch: f32,
    velocity: f32,
}
impl Motion {
    fn new(cursor: POINT, now: Instant) -> Self {
        Self {
            cursor,
            last: now,
            sample: now,
            glow: 0.,
            speed: 0.,
            stretch: 0.,
            velocity: 0.,
        }
    }
    fn advance(&mut self, now: Instant, inside: bool, dragging: bool) {
        let dt = now.duration_since(self.last).as_secs_f32().min(0.04);
        self.last = now;
        let visibility = if inside && !dragging { 1. } else { 0. };
        self.glow += (visibility - self.glow) * (1. - (-dt * 20.).exp());
        if (visibility - self.glow).abs() < 0.005 {
            self.glow = visibility;
        }
        self.speed *= (-dt * 10.).exp();
        let target = if dragging {
            0.035 + 0.15 * self.speed.min(1.)
        } else {
            0.
        };
        self.velocity += ((target - self.stretch) * 380. - self.velocity * 24.) * dt;
        self.stretch = (self.stretch + self.velocity * dt).clamp(-0.015, 0.19);
        if !dragging && self.stretch.abs() < 0.001 && self.velocity.abs() < 0.025 {
            self.stretch = 0.;
            self.velocity = 0.;
        }
    }
}
thread_local! {
 static MOTION:Cell<Option<Motion>>=const{Cell::new(None)};
 static FRAME:Cell<i32>=const{Cell::new(0)};
 static DRAG:Cell<Option<Drag>>=const{Cell::new(None)};
 static OPEN_UNTIL:Cell<Option<Instant>>=const{Cell::new(None)};
 static EXPANDED:Cell<bool>=const{Cell::new(false)};
 static EYES:Cell<Option<Gaze>>=const{Cell::new(None)};
}
pub struct Canvas {
    pub dc: HDC,
    target: HDC,
    h: HWND,
    ps: PAINTSTRUCT,
    surface: surface::Surface,
    layer: Option<(i32, theme::Palette)>,
    old: HGDIOBJ,
    w: i32,
    b: i32,
    dpi: i32,
}
impl Canvas {
    pub unsafe fn new(h: HWND) -> Self {
        let mut ps = zeroed();
        let target = BeginPaint(h, &mut ps);
        let mut r = zeroed();
        GetClientRect(h, &mut r);
        let dc = CreateCompatibleDC(target);
        let surface = surface::Surface::new(target, r.right, r.bottom);
        let old = SelectObject(dc, surface.bitmap);
        SetBkMode(dc, TRANSPARENT as i32);
        Self {
            dc,
            target,
            h,
            ps,
            surface,
            layer: None,
            old,
            w: r.right,
            b: r.bottom,
            dpi: GetDpiForWindow(h) as i32,
        }
    }
    pub fn s(&self, x: i32) -> i32 {
        x * self.dpi / 96
    }
    pub unsafe fn box_(&self, x: i32, y: i32, w: i32, b: i32, r: i32, color: u32) {
        self.surface.rect(
            self.s(x),
            self.s(y),
            self.s(x + w),
            self.s(y + b),
            self.s(r),
            color,
        );
    }
    #[allow(clippy::too_many_arguments)]
    pub unsafe fn text(
        &self,
        x: i32,
        y: i32,
        w: i32,
        b: i32,
        size: i32,
        color: u32,
        center: bool,
        t: &str,
    ) {
        self.surface.label(
            RECT {
                left: self.s(x),
                top: self.s(y),
                right: self.s(x + w),
                bottom: self.s(y + b),
            },
            (size * self.dpi + 48) / 96,
            if size > 14 { 600 } else { 400 },
            color,
            t,
            DT_VCENTER | DT_SINGLELINE | if center { DT_CENTER } else { 0 },
        );
    }
}
impl Drop for Canvas {
    fn drop(&mut self) {
        unsafe {
            if let Some((r, p)) = self.layer {
                self.surface.present(
                    self.h,
                    self.dc,
                    self.s(r),
                    theme::body().notch.then(|| placement::current().edge),
                    p,
                );
            } else {
                BitBlt(self.target, 0, 0, self.w, self.b, self.dc, 0, 0, SRCCOPY);
            }
            SelectObject(self.dc, self.old);

            DeleteDC(self.dc);
            EndPaint(self.h, &self.ps);
        }
    }
}
const SMALL: i32 = 244;
pub const LARGE: i32 = 392;
const BAR: i32 = 34;
const HEIGHT: i32 = 154;
const STEPS: i32 = 10;
unsafe fn body_dpi(h: HWND) -> i32 {
    (GetDpiForWindow(h) as i32 * theme::body().size + 50) / 100
}
fn gap(dpi: i32) -> i32 {
    if theme::body().notch {
        0
    } else {
        6 * dpi / 96
    }
}
fn thin() -> bool {
    theme::body().minimal && FRAME.get() == 0
}
unsafe fn resize(h: HWND) {
    let s = |n: i32| n * body_dpi(h) / 96;
    let a = placement::area();
    let f = FRAME.get();
    let ease = f * f * (3 * STEPS - 2 * f);
    let p = placement::current();
    let (cw, ch) = dimensions(body_dpi(h));
    let (left, top) = placement::origin(p, a, cw, ch, gap(body_dpi(h)));
    let no_pages = pages::current().is_none();
    let (w, b) = if no_pages {
        if side() {
            (cw, ch)
        } else {
            (s(SMALL + (300 - SMALL) * ease / 1000), ch)
        }
    } else if side() {
        (s(SIDE + (LARGE - SIDE) * ease / 1000), ch)
    } else {
        (
            s(SMALL + (LARGE - SMALL) * ease / 1000),
            s(BAR + (HEIGHT - BAR) * ease / 1000),
        )
    };
    let stretch = MOTION.get().map_or(0., |m| m.stretch) * (1. - f as f32 / STEPS as f32);
    let extra = if side() {
        (ch as f32 * stretch).round() as i32
    } else {
        (cw as f32 * stretch).round() as i32
    };
    let (w, b) = if side() {
        (w, b + extra)
    } else {
        (w + extra, b)
    };
    let (w, b) = if theme::body().minimal {
        let thickness = s(4) + (s(if side() { SIDE } else { BAR }) - s(4)) * ease / 1000;
        if side() {
            (w - cw + thickness, b)
        } else {
            (w, b - ch + thickness)
        }
    } else {
        (w, b)
    };
    let x = match p.edge {
        Edge::Left => left,
        Edge::Right => left + cw - w,
        _ => left - (w - cw) / 2,
    };
    let y = if side() {
        top - extra / 2
    } else if settings::bottom() {
        top + ch - b
    } else {
        top
    };
    SetWindowPos(
        h,
        HWND_TOPMOST,
        x.clamp(a.left, (a.right - w).max(a.left)),
        y.clamp(a.top, (a.bottom - b).max(a.top)),
        w,
        b,
        SWP_NOACTIVATE | if panel::active() { SWP_NOZORDER } else { 0 },
    );
    InvalidateRect(h, null(), 0);
}
pub unsafe fn open_music(h: HWND) {
    if IsWindowVisible(h) == 0 {
        settings::action(1);
    }
    if IsWindowVisible(h) == 0 {
        return;
    }
    pages::select_music();
    OPEN_UNTIL.set(Some(Instant::now() + Duration::from_secs(5)));
    EXPANDED.set(true);
    FRAME.set(STEPS);
    resize(h);
    SetWindowPos(
        h,
        HWND_TOPMOST,
        0,
        0,
        0,
        0,
        SWP_NOACTIVATE | SWP_NOSIZE | SWP_NOMOVE,
    );
    SetTimer(h, 7, 100, None);
    if !settings::smoke() {
        tick(h);
    }
}
pub unsafe fn place(h: HWND) {
    OPEN_UNTIL.set(None);
    KillTimer(h, 7);
    FRAME.set(0);
    EXPANDED.set(false);
    resize(h);
}
pub unsafe fn pages_changed(h: HWND) {
    if FRAME.get() > 0 {
        resize(h);
    }
}
pub unsafe fn collapse(h: HWND) {
    OPEN_UNTIL.set(None);
    KillTimer(h, 7);
    EXPANDED.set(false);
    if FRAME.replace(0) > 0 {
        resize(h);
    }
}
pub unsafe fn hover(h: HWND) {
    if DRAG.get().is_none() && !EXPANDED.get() && (settings::hover() || thin()) {
        EXPANDED.set(true);
        SetTimer(h, 7, 15, None);
    }
}
pub unsafe fn press(h: HWND, l: isize) {
    let local = POINT {
        x: l as i16 as i32,
        y: (l >> 16) as i16 as i32,
    };
    if !drag_zone(h, local) {
        return;
    }
    let mut start = local;
    if ClientToScreen(h, &mut start) == 0 {
        return;
    }
    let p = placement::current();
    let dpi = body_dpi(h);
    let (w, b) = dimensions(dpi);
    let (x, y) = placement::origin(p, placement::area(), w, b, gap(dpi));
    SetForegroundWindow(h);
    SetCapture(h);
    if GetCapture() == h {
        KillTimer(h, 7);
        DRAG.set(Some(Drag {
            original: p,
            start,
            grab: p.edge.axis(start) - if side() { y } else { x },
            active: false,
        }));
    }
}
pub unsafe fn pointer(h: HWND) {
    let mut pt = zeroed();
    if GetCursorPos(&mut pt) == 0 {
        return;
    }
    let now = Instant::now();
    let previous = MOTION.get();
    let mut m = previous.unwrap_or_else(|| Motion::new(pt, now));
    if previous.is_none() || now.duration_since(m.sample).as_millis() > 160 {
        SetTimer(h, 10, 16, None);
    }
    if DRAG.get().is_some() {
        let axis = placement::current().edge;
        let dt = now.duration_since(m.sample).as_secs_f32().max(0.008);
        let speed = (axis.axis(pt) - axis.axis(m.cursor)).abs() as f32 * 96.
            / GetDpiForWindow(h) as f32
            / dt;
        m.speed = m.speed.max((speed / 1400.).min(1.));
    }
    if pt.x != m.cursor.x || pt.y != m.cursor.y {
        m.sample = now;
        m.cursor = pt;
    }
    MOTION.set(Some(m));
    if let Some(drag) = DRAG.get() {
        move_to(h, drag, pt);
    } else {
        hover(h);
    }
}
pub unsafe fn animate_motion(h: HWND) {
    let Some(mut m) = MOTION.get() else {
        return;
    };
    let now = Instant::now();
    let mut pt = zeroed();
    let inside = GetCursorPos(&mut pt) != 0 && WindowFromPoint(pt) == h;
    let dragging = DRAG.get().is_some_and(|d| d.active);
    let old = m;
    m.advance(now, inside, dragging);
    MOTION.set(Some(m));
    if (m.stretch * 240.).round() != (old.stretch * 240.).round() {
        resize(h);
    } else if m.glow != old.glow
        || (inside && !dragging && now.duration_since(m.sample).as_millis() < 45)
    {
        InvalidateRect(h, null(), 0);
    }
    if inside
        && !dragging
        && m.stretch == 0.
        && m.glow == 1.
        && now.duration_since(m.sample).as_millis() > 160
    {
        SetTimer(h, 10, 90, None);
    } else if !inside && old.glow == 1. {
        SetTimer(h, 10, 16, None);
    }
    if !dragging && m.stretch == 0. && m.glow == 0. && !inside {
        KillTimer(h, 10);
        MOTION.set(None);
    }
}
#[test]
fn motion_settles() {
    let start = Instant::now();
    let mut m = Motion::new(POINT { x: 0, y: 0 }, start);
    m.speed = 1.;
    for i in 1..=6 {
        m.advance(start + Duration::from_millis(16 * i), false, true);
    }
    assert!(m.stretch > 0.04);
    for i in 7..=80 {
        m.advance(start + Duration::from_millis(16 * i), false, false);
    }
    assert_eq!(m.stretch, 0.);
}
unsafe fn move_to(h: HWND, mut drag: Drag, pt: POINT) {
    let dpi = body_dpi(h);
    if !drag.active && (pt.x - drag.start.x).abs().max((pt.y - drag.start.y).abs()) < 4 * dpi / 96 {
        return;
    }
    let first = !drag.active;
    drag.active = true;
    let (area, edge, crossed) = placement::drag_area(pt, dpi);
    let length = (if edge.side() { HEIGHT } else { SMALL }) * dpi / 96;
    let mut p = placement::current();
    if edge != p.edge || crossed {
        drag.grab = length / 2;
    }
    p.edge = edge;
    p = placement::slide(p, area, edge.axis(pt) - drag.grab, length, gap(dpi), true);
    DRAG.set(Some(drag));
    if first || p != placement::current() {
        placement::preview(p);
        place(h);
    }
    SetCursor(LoadCursorW(
        0,
        if edge.side() { IDC_SIZENS } else { IDC_SIZEWE },
    ));
}
unsafe fn finish_drag(h: HWND, commit: bool) -> bool {
    let Some(drag) = DRAG.take() else {
        return false;
    };
    if GetCapture() == h {
        ReleaseCapture();
    }
    SetCursor(LoadCursorW(0, IDC_ARROW));
    if commit && drag.active {
        placement::apply(placement::current());
    } else {
        placement::preview(drag.original);
        place(h);
    }
    panel::refresh_position();
    true
}
pub unsafe fn cancel(h: HWND) {
    finish_drag(h, false);
}
pub unsafe fn nudge(delta: i32) {
    let dpi = body_dpi(settings::ROOT.get());
    let a = placement::area();
    let p = placement::current();
    let (w, b) = dimensions(dpi);
    let pad = gap(dpi);
    let (x, y) = placement::origin(p, a, w, b, pad);
    let (axis, length) = if side() { (y, b) } else { (x, w) };
    placement::apply(placement::slide(
        p,
        a,
        axis + delta * dpi / 96,
        length,
        pad,
        false,
    ));
}
pub unsafe fn poll(h: HWND) {
    if DRAG.get().is_some() {
        return;
    }
    let mut p = zeroed();
    GetCursorPos(&mut p);
    let inside = WindowFromPoint(p) == h;
    if inside {
        OPEN_UNTIL.set(None);
    }
    if OPEN_UNTIL.get().is_some_and(|t| Instant::now() < t) {
        return;
    }
    if EXPANDED.replace(inside) != inside {
        SetTimer(h, 7, 15, None);
    }
    let f = (FRAME.get() + if inside { 1 } else { -1 }).clamp(0, STEPS);
    if FRAME.replace(f) != f {
        resize(h);
    }
    if f == 0 {
        KillTimer(h, 7);
    } else if f == STEPS {
        SetTimer(h, 7, 100, None);
    }
}
pub unsafe fn tick(h: HWND) {
    if IsWindowVisible(h) == 0 {
        return;
    }
    if settings::music() {
        media::request(h, media::Command::Refresh);
    }
    InvalidateRect(h, null(), 0);
}

#[derive(Clone, Copy, PartialEq, Default, Debug)]
struct Face {
    smile: f32,
    heart: f32,
    sleep: f32,
    wink: f32,
    focus: f32,
    bob: f32,
    music: f32,
    mic: f32,
    mouth: f32,
    lean: f32,
}
impl Face {
    fn pose(mode: u16, hover: Option<f32>, music: bool, focus: bool, idle: bool, t: f32) -> Self {
        let mut face = Self::default();
        if music {
            let phase = (t / 15.) as usize % 6;
            let beat = (t * 6.).sin();
            face.music = 1.;
            face.smile = match phase {
                0 | 3 => 0.95,
                1 => 0.1,
                2 => 0.75,
                4 => 0.45,
                _ => 1.,
            };
            face.mic = if matches!(phase, 0 | 2 | 4) { 1. } else { 0. };
            face.mouth = if face.mic > 0. {
                0.55 + 0.45 * (t * 12.).sin().abs()
            } else {
                0.12
            };
            face.lean = if phase == 2 {
                -1.4
            } else {
                0.65 * (t * 3.).sin()
            };
            face.bob = beat * if phase == 4 { 1.65 } else { 1.0 };
            return face;
        }
        match mode {
            1 => {}
            2 => face.smile = 1.,
            3 => face.heart = 1.,
            4 => face.sleep = 1.,
            _ => match hover {
                Some(v) if v < 0.45 => face.wink = 1.,
                Some(v) if v < 1.6 => face.smile = 1.,
                Some(v) if v < 3. => face.heart = 1.,
                _ if focus => face.focus = 1.,
                None if idle => face.sleep = 1.,
                _ => {}
            },
        }
        face.bob = face.music * (t * 6.).sin() * 1.2
            + face.sleep * (t * 1.9).sin() * 0.8
            + face.heart * (t * 5.).sin() * 0.65;
        face
    }
    fn approach(&mut self, target: Self, dt: f32) {
        let blend = 1. - (-dt / 0.08).exp();
        let mix = |a: f32, b: f32| {
            if (a - b).abs() < 0.003 {
                b
            } else {
                a + (b - a) * blend
            }
        };
        self.smile = mix(self.smile, target.smile);
        self.heart = mix(self.heart, target.heart);
        self.sleep = mix(self.sleep, target.sleep);
        self.wink = mix(self.wink, target.wink);
        self.focus = mix(self.focus, target.focus);
        self.music = mix(self.music, target.music);
        self.mic = mix(self.mic, target.mic);
        self.mouth = mix(self.mouth, target.mouth);
        self.lean = mix(self.lean, target.lean);
        self.bob = mix(self.bob, target.bob);
    }
}
#[test]
fn reactions() {
    let pose = |hover, music, focus, idle| Face::pose(0, hover, music, focus, idle, 0.);
    assert_eq!(pose(Some(0.2), false, false, false).wink, 1.);
    assert_eq!(pose(Some(1.), false, false, false).smile, 1.);
    assert_eq!(pose(Some(2.), false, false, false).heart, 1.);
    assert_eq!(pose(None, true, false, true).music, 1.);
    assert_eq!(Face::pose(0, Some(0.5), true, false, false, 2.).mic, 1.);
    assert_eq!(Face::pose(0, None, true, false, false, 16.).mic, 0.);
    assert_eq!(pose(None, false, true, true).focus, 1.);
    assert_eq!(pose(None, false, false, true).sleep, 1.);
    assert_eq!(
        Face::pose(1, Some(0.), false, true, true, 0.),
        Face::default()
    );
}

#[derive(Clone, Copy)]
struct Gaze {
    x: f32,
    y: f32,
    open: f32,
    last: Instant,
    next_blink: Instant,
    started: Instant,
    entered: Option<Instant>,
    face: Face,
}
impl Gaze {
    fn new(now: Instant) -> Self {
        Self {
            x: 0.,
            y: 0.,
            open: 1.,
            last: now,
            started: now,
            entered: None,
            face: Face::default(),
            next_blink: now + Duration::from_secs(4),
        }
    }
    fn advance(&mut self, now: Instant, dx: f32, dy: f32) -> bool {
        let dt = now.duration_since(self.last).as_secs_f32();
        self.last = now;
        let blend = 1. - (-dt / 0.065).exp();
        let distance = (dx * dx + dy * dy + 85. * 85.).sqrt();
        let follow = |old: f32, target: f32| {
            let v = old + (target - old) * blend;
            if (target - v).abs() < 0.003 {
                target
            } else {
                v
            }
        };
        let before = (self.x, self.y, self.open);
        self.x = follow(self.x, dx / distance * 2.2);
        self.y = follow(self.y, dy / distance * 3.);
        if now >= self.next_blink {
            let t = now.duration_since(self.next_blink).as_secs_f32();
            let phase = if t < 0.08 {
                1. - t / 0.08
            } else {
                ((t - 0.10) / 0.13).clamp(0., 1.)
            };
            self.open = phase * phase * (3. - 2. * phase);
            if t >= 0.23 {
                self.next_blink = now + Duration::from_secs(5);
            }
        }
        before != (self.x, self.y, self.open)
    }
}
unsafe fn stop_eyes(h: HWND) {
    if EYES.take().is_some() {
        KillTimer(h, 8);
    }
}
fn music_face() -> bool {
    settings::music() && lyrics::enabled(120) && media::playing()
}
fn show_eyes() -> bool {
    !thin() && settings::eyes()
}
pub unsafe fn animate_eyes(h: HWND) {
    if IsWindowVisible(h) == 0 || !show_eyes() {
        stop_eyes(h);
        return;
    }
    let Some(mut gaze) = EYES.get() else {
        return;
    };
    let mut p = zeroed();
    let mut r = zeroed();
    if GetCursorPos(&mut p) == 0 || ScreenToClient(h, &mut p) == 0 || GetClientRect(h, &mut r) == 0
    {
        return;
    }
    let dpi = body_dpi(h);
    let (hx, hy) = header(r.right * 96 / dpi, r.bottom * 96 / dpi);
    let (x, y) = (hx + 23, hy + 17);
    let now = Instant::now();
    let dt = now.duration_since(gaze.last).as_secs_f32();
    if EXPANDED.get() {
        gaze.entered.get_or_insert(now);
    } else {
        gaze.entered = None;
    }
    let hover = gaze
        .entered
        .map(|start| now.duration_since(start).as_secs_f32());
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO};
    let mut input: LASTINPUTINFO = zeroed();
    input.cbSize = std::mem::size_of::<LASTINPUTINFO>() as u32;
    let idle = GetLastInputInfo(&mut input) != 0
        && windows_sys::Win32::System::SystemInformation::GetTickCount().wrapping_sub(input.dwTime)
            > 60000;
    let music = music_face();
    let age = if music {
        media::clock_seconds().unwrap_or_else(|| now.duration_since(gaze.started).as_secs_f32())
    } else {
        now.duration_since(gaze.started).as_secs_f32()
    };
    let target = Face::pose(
        settings::expression(),
        hover,
        music,
        END.get().is_some(),
        idle,
        age,
    );
    let old = gaze.face;
    gaze.face.approach(target, dt);
    let changed = gaze.advance(
        now,
        p.x as f32 * 96. / dpi as f32 - x as f32,
        p.y as f32 * 96. / dpi as f32 - y as f32,
    );
    EYES.set(Some(gaze));
    if changed || old != gaze.face {
        let rect = RECT {
            left: (x - 17) * dpi / 96,
            right: (x + 17) * dpi / 96,
            top: (y - 14) * dpi / 96,
            bottom: (y + 14) * dpi / 96,
        };
        InvalidateRect(h, &rect, 0);
    }
}

// Evaluate the edges at fractional coordinates so small pupil motions survive low DPI.
pub unsafe fn preview_eyes(g: &Canvas, x: i32, y: i32, mode: u16) {
    let mut gaze = Gaze::new(Instant::now());
    gaze.face = Face::pose(
        mode,
        if mode == 0 { Some(0.) } else { None },
        false,
        false,
        false,
        0.,
    );
    draw_eyes(g, x, y, gaze);
}
unsafe fn draw_eyes(g: &Canvas, x: i32, y: i32, gaze: Gaze) {
    let colors = theme::current();
    let w = g.s(34);
    let h = g.s(28);
    let scale = g.dpi as f32 / 96.;
    let mut pixels = Vec::with_capacity((w * h) as usize);
    let f = gaze.face;
    let motion = (1. - f.music) * (1. - f.sleep - f.heart - f.smile).max(0.) * (1. - 0.8 * f.focus);
    let ink = |edge: f32| (0.5 - edge * scale).clamp(0., 1.);
    for j in 0..h {
        for i in 0..w {
            let cx = (i as f32 + 0.5 - w as f32 / 2.) / scale - f.lean;
            let cy = (j as f32 + 0.5 - h as f32 / 2.) / scale - f.bob;
            let right = cx >= 0.;
            let side = if right { 1. } else { -1. };
            let px = cx - side * 5.5 - gaze.x * motion;
            let py = cy - gaze.y * motion * 0.62 + f.music;
            let wink = if right { f.wink } else { 0. };
            let arc = (f.smile + f.sleep + wink).min(1.);
            let open = gaze.open * (1. - arc) * (1. - f.focus * 0.6);
            let spread = 2.8 * (1. - open);
            let q = px.clamp(-spread, spread);
            let curve = (f.smile + wink - f.sleep) * 1.7 * (q * q / 7.84 - 0.45);
            let bar = (px - q).hypot((py - curve).abs().max(open * 2.45) - open * 2.45);
            let eye = ink(bar - 1.25 - 0.4 * open) * (1. - f.heart);
            let blush = ink(((px - side * 1.3) * 0.68).hypot((py - 3.1) * 1.4) - 1.2) * f.smile;
            let size = 1. + 0.09 * f.bob;
            let u = px.abs() / size;
            let v = py / size;
            let heart = ink((u - 1.55).hypot(v + 1.05) - 2.08)
                .max(ink((u + v * 0.86 - 3.24).max(-v - 0.4)))
                * f.heart;
            let band = ink((cx.hypot(cy * 1.13) - 11.4).abs() - 0.8) * ink(cy + 1.);
            let pad = ink(((cx.abs() - 11.2).abs() - 0.55)
                .max(0.)
                .hypot((cy.abs() - 2.15).max(0.))
                - 1.65);
            let phones = band.max(pad) * f.music;
            let mouth = ink(cx.hypot((cy - 5.1) / (0.38 + f.mouth)) - 1.65) * f.music;
            let bulb = ink((cx - 5.).hypot(cy - 5.) - 2.35);
            let shaft =
                ink(((cx - 5.) * 0.85 - (cy - 5.) * 0.53).abs() - 0.95) * ink((cy - 8.).abs() - 3.);
            let mic = bulb.max(shaft) * f.mic;
            let eye = eye.max(mouth).max(shaft * f.mic);
            let tint = (blush * (1. - f.music) + heart + mic * bulb).min(1.);
            let bg = (1. - eye - tint - phones).max(0.);
            let channel = |shift: u32, pink: f32| {
                let component = |v: u32| ((v >> shift) & 255) as f32;
                (component(colors.surface) * bg
                    + component(colors.text) * eye
                    + tint * pink
                    + phones * component(colors.accent))
                .min(255.) as u32
            };
            pixels.push(channel(0, 255.) << 16 | channel(8, 100.) << 8 | channel(16, 148.));
        }
    }
    let mut info: BITMAPINFO = zeroed();
    info.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
    info.bmiHeader.biWidth = w;
    info.bmiHeader.biHeight = -h;
    info.bmiHeader.biPlanes = 1;
    info.bmiHeader.biBitCount = 32;
    StretchDIBits(
        g.dc,
        g.s(x + 6),
        g.s(y + 3),
        w,
        h,
        0,
        0,
        w,
        h,
        pixels.as_ptr().cast(),
        &info,
        DIB_RGB_COLORS,
        SRCCOPY,
    );
}

#[test]
fn smooth_gaze_and_blink() {
    let start = Instant::now();
    let mut gaze = Gaze::new(start);
    let mut previous = 0.;
    for i in 1..=8 {
        assert!(gaze.advance(start + Duration::from_millis(16 * i), 300., 0.));
        assert!(gaze.x > previous && gaze.x < 2.2);
        previous = gaze.x;
    }
    let blink = gaze.next_blink;
    for (ms, expected) in [(40, 0.5), (90, 0.), (165, 0.5), (240, 1.)] {
        gaze.advance(blink + Duration::from_millis(ms), 0., 0.);
        assert!((gaze.open - expected).abs() < 0.001);
    }
}
fn lunar(year: u16, month: u16, day: u16) -> Option<String> {
    use chinese_lunisolar_calendar::{LunisolarDate, SolarDate};
    let d = LunisolarDate::from_solar_date(SolarDate::from_ymd(year, month as u8, day as u8).ok()?)
        .ok()?;
    Some(
        format!("{}{}", d.to_lunar_month(), d.to_lunar_day())
            .replace('臘', "腊")
            .replace('閏', "闰"),
    )
}
fn elapsed(n: i64) -> String {
    format!("{:02}:{:02}", n / 60, n % 60)
}

unsafe fn cover(g: &Canvas, x: i32, y: i32, size: i32, t: &media::Track) {
    let Some(bytes) = t
        .cover
        .as_ref()
        .filter(|b| b.len() == (media::SIDE * media::SIDE * 4) as usize)
    else {
        for i in 0..size {
            let shade = i * 100 / size;
            g.box_(
                x,
                y + i,
                size,
                1,
                0,
                ((239 - shade / 2) << 16 | 72 << 8 | (161 + shade * 8 / 10)) as u32,
            );
        }
        g.text(x, y, size, size, size * 2 / 3, 0xffffff, true, "♫");
        return;
    };
    let mut info: BITMAPINFO = zeroed();
    let header = &mut info.bmiHeader;
    header.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
    header.biWidth = media::SIDE;
    header.biHeight = -media::SIDE;
    header.biPlanes = 1;
    header.biBitCount = 32;
    SetStretchBltMode(g.dc, HALFTONE);
    StretchDIBits(
        g.dc,
        g.s(x),
        g.s(y),
        g.s(size),
        g.s(size),
        0,
        0,
        media::SIDE,
        media::SIDE,
        bytes.as_ptr().cast(),
        &info,
        DIB_RGB_COLORS,
        SRCCOPY,
    );
}
unsafe fn artwork(g: &Canvas, x: i32, y: i32, size: i32, t: &media::Track) {
    let clip = CreateRoundRectRgn(
        g.s(x),
        g.s(y),
        g.s(x + size) + 1,
        g.s(y + size) + 1,
        g.s(size / 2),
        g.s(size / 2),
    );
    SelectClipRgn(g.dc, clip);
    cover(g, x, y, size, t);
    SelectClipRgn(g.dc, 0);
    DeleteObject(clip);
}
unsafe fn triangle(g: &Canvas, x: i32, y: i32, d: i32) {
    let points = [
        POINT {
            x: g.s(x),
            y: g.s(y - 7),
        },
        POINT {
            x: g.s(x + 10 * d),
            y: g.s(y),
        },
        POINT {
            x: g.s(x),
            y: g.s(y + 7),
        },
    ];
    let brush = CreateSolidBrush(theme::current().text);
    let old = SelectObject(g.dc, brush);
    let pen = SelectObject(g.dc, GetStockObject(NULL_PEN));
    Polygon(g.dc, points.as_ptr(), 3);
    SelectObject(g.dc, old);
    DeleteObject(brush);
    SelectObject(g.dc, pen);
}
unsafe fn player(g: &Canvas, x: i32, y: i32, t: &media::Track) {
    let colors = theme::current();
    let show = lyrics::enabled(121);
    let size = if show { 36 } else { 48 };
    let text_x = x + 49 + size;
    let width = if show { 91 } else { 303 - size };
    artwork(g, x + 39, y + 5, size, t);
    g.text(
        text_x,
        y + 3,
        width,
        24,
        15,
        colors.text,
        false,
        if t.title.is_empty() {
            "正在播放的媒体"
        } else {
            &t.title
        },
    );
    g.text(
        text_x,
        y + 27,
        width,
        20,
        12,
        colors.muted,
        false,
        if t.artist.is_empty() {
            "Windows 媒体"
        } else {
            &t.artist
        },
    );
    if show {
        let left = x + 182;
        if let Some(line) = lyrics::line(t, false) {
            let (prev, next, slide) = lyrics::neighbours(t);
            g.text(left, y + slide, 174, 18, 11, colors.muted, true, &prev);
            g.text(left, y + 18 + slide, 174, 22, 13, colors.text, true, &line);
            if slide <= 5 {
                g.text(left, y + 40 + slide, 174, 18, 11, colors.muted, true, &next);
            }
        } else {
            g.text(
                left,
                y + 14,
                174,
                28,
                12,
                colors.muted,
                true,
                lyrics::status(),
            );
        }
    }
    g.box_(x + 39, y + 65, 314, 4, 2, colors.hover);
    if t.duration > 0 {
        let width = (314 * t.position / t.duration) as i32;
        if width > 0 {
            g.box_(x + 39, y + 65, width, 4, 2, colors.text);
            if theme::selected(theme::Target::Island) == theme::CLOUD {
                let tail = width.min(56);
                for i in 0..tail {
                    let c = blend(colors.hover, colors.accent, (i + 1) as f32 / tail as f32);
                    g.box_(x + 39 + width - tail + i, y + 65, 1, 4, 0, c);
                }
                g.box_(x + 36 + width, y + 64, 6, 6, 3, colors.text);
            }
        }
        g.text(
            x + 24,
            y + 77,
            84,
            25,
            12,
            colors.muted,
            false,
            &elapsed(t.position),
        );
        g.text(
            x + 296,
            y + 77,
            80,
            25,
            12,
            colors.muted,
            true,
            &format!("-{}", elapsed(t.duration - t.position)),
        );
    }
    for d in [-1, 1] {
        let cx = x + 196 + 50 * d;
        triangle(g, cx - 9 * d, y + 90, d);
        triangle(g, cx, y + 90, d);
    }
    if t.playing {
        for dx in [189, 198] {
            g.box_(x + dx, y + 82, 5, 17, 1, colors.text);
        }
    } else {
        triangle(g, x + 192, y + 90, 1);
    }
}
pub unsafe fn animate_skin(h: HWND) {
    if !thin() && IsWindowVisible(h) != 0 {
        InvalidateRect(h, null(), 0);
    }
}
fn blend(a: u32, b: u32, t: f32) -> u32 {
    let t = t.clamp(0., 1.);
    let mix = |i: u32| {
        let x = ((a >> i) & 255) as f32;
        let y = ((b >> i) & 255) as f32;
        ((x + (y - x) * t) as u32) << i
    };
    mix(0) | mix(8) | mix(16)
}
unsafe fn animated_surface(g: &Canvas, w: i32, h: i32, hx: i32, hy: i32, p: theme::Palette) {
    use theme::{LENS, SEA, STARS};
    thread_local! {static START:Instant=Instant::now();}
    let t = START.with(|s| s.elapsed().as_secs_f32());
    let skin = theme::selected(theme::Target::Island);
    let mut pixels = vec![p.surface; (w * h) as usize];
    let cursor = MOTION.get().filter(|m| m.glow > 0.01).map(|m| {
        let mut pt = m.cursor;
        ScreenToClient(g.h, &mut pt);
        (pt.x * 96 / g.dpi, pt.y * 96 / g.dpi, m.glow)
    });
    if skin != STARS {
        let drift = (t * 0.62).sin();
        for j in 0..h {
            let y = j as f32 / h as f32;
            for i in 0..w {
                let x = i as f32 / w as f32;
                let c = if skin == LENS {
                    let u = x + y * 0.16 - 0.45 - 0.55 * drift;
                    let a = (1. - u.abs() * 6.).max(0.);
                    let b = (1. - (u - 0.24).abs() * 16.).max(0.);
                    blend(
                        blend(p.surface, 0xffcd80, a * a * 0.29),
                        0xd9f4ff,
                        b * b * 0.28,
                    )
                } else {
                    let a = (1. - (x - 0.65 - drift * 0.22).abs() * 1.6).max(0.);
                    blend(
                        blend(p.surface, 0x993647, a * y * 0.67),
                        0xc36814,
                        (1. - y) * (1. - x) * 0.48,
                    )
                };
                pixels[(j * w + i) as usize] = c;
            }
        }
    }
    if skin != LENS {
        for k in 0..(w * h / 360).max(18) {
            let rnd = |n: u32| {
                let a = (k as u32 * 7 + n).wrapping_mul(2654435769);
                (a ^ (a >> 16)).wrapping_mul(2246822519) as f32 / u32::MAX as f32
            };
            let phase = rnd(1) * 6.28;
            let bubble = skin == SEA && k % 5 == 0;
            let r = if bubble {
                2. + rnd(2) * 3.
            } else {
                0.7 + rnd(2) * 1.1
            };
            let x = w as f32 * rnd(3) + (phase + t * 0.65).sin() * if bubble { 6. } else { 1.5 };
            let speed = if skin == SEA {
                -4. - 8. * rnd(4)
            } else {
                8. + 21. * rnd(4)
            };
            let span = h as f32 + 12.;
            let y = (rnd(5) * span + t * speed).rem_euclid(span) - 6.;
            let reach = r.ceil() as i32 + 1;
            for j in (y as i32 - reach).max(0)..=(y as i32 + reach).min(h - 1) {
                for i in (x as i32 - reach).max(0)..=(x as i32 + reach).min(w - 1) {
                    let d = ((i as f32 - x).powi(2) + (j as f32 - y).powi(2)).sqrt();
                    let alpha = if bubble {
                        (1. - (d - r).abs()).max(0.) * 0.24
                    } else {
                        (1. - d / r).max(0.) * (0.45 + 0.22 * (phase + t * 1.6).sin())
                    };
                    let px = &mut pixels[(j * w + i) as usize];
                    *px = blend(*px, 0xffe7bf, alpha);
                }
            }
        }
    }
    for (idx, c) in pixels.iter_mut().enumerate() {
        let x = idx as i32 % w;
        let y = idx as i32 / w;
        if let Some((cx, cy, glow)) = cursor {
            let fade = (1. - ((cx - x).pow(2) + (cy - y).pow(2)) as f32 / 3600.).max(0.);
            *c = blend(*c, p.accent, 0.2 * glow * fade * fade);
        }
        let dist = ((x - hx - 23).abs() - 18).max((y - hy - 17).abs() - 15);
        if dist < 10 {
            *c = blend(p.surface, *c, dist as f32 / 10.);
        }
        *c = c.swap_bytes() >> 8;
    }
    let mut info: BITMAPINFO = zeroed();
    info.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
    info.bmiHeader.biWidth = w;
    info.bmiHeader.biHeight = -h;
    info.bmiHeader.biPlanes = 1;
    info.bmiHeader.biBitCount = 32;
    StretchDIBits(
        g.dc,
        0,
        0,
        g.w,
        g.b,
        0,
        0,
        w,
        h,
        pixels.as_ptr().cast(),
        &info,
        DIB_RGB_COLORS,
        SRCCOPY,
    );
}
// Clip the moving highlight to the capsule, leaving the eye bitmap's background uniform.
unsafe fn spotlight(
    g: &Canvas,
    w: i32,
    b: i32,
    radius: i32,
    hx: i32,
    hy: i32,
    colors: theme::Palette,
) {
    let Some(m) = MOTION.get() else {
        return;
    };
    if m.glow < 0.01 || DRAG.get().is_some() {
        return;
    }
    let mut pt = m.cursor;
    ScreenToClient(g.h, &mut pt);
    let cx = pt.x * 96 / g.dpi;
    let cy = pt.y * 96 / g.dpi;
    let clip = CreateRoundRectRgn(
        g.s(1),
        g.s(1),
        g.s(w - 1) + 1,
        g.s(b - 1) + 1,
        g.s(radius * 2 - 2),
        g.s(radius * 2 - 2),
    );
    SelectClipRgn(g.dc, clip);
    const N: i32 = 120;
    let mut pixels = Vec::with_capacity((N * N) as usize);
    for dy in -N / 2..N / 2 {
        for dx in -N / 2..N / 2 {
            let fade = (1. - (dx * dx + dy * dy) as f32 / 3600.).max(0.);
            let ex = ((cx + dx - hx - 23).abs() - 18).max(0);
            let ey = ((cy + dy - hy - 17).abs() - 15).max(0);
            let amount = fade * fade * m.glow * 0.24 * (ex.max(ey) as f32 / 12.).min(1.);
            let channel = |shift: u32| {
                let from = ((colors.surface >> shift) & 255) as f32;
                let to = ((colors.accent >> shift) & 255) as f32;
                (from + (to - from) * amount).round() as u32
            };
            pixels.push(channel(0) << 16 | channel(8) << 8 | channel(16));
        }
    }
    let mut info: BITMAPINFO = zeroed();
    info.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
    info.bmiHeader.biWidth = N;
    info.bmiHeader.biHeight = -N;
    info.bmiHeader.biPlanes = 1;
    info.bmiHeader.biBitCount = 32;
    StretchDIBits(
        g.dc,
        g.s(cx - N / 2),
        g.s(cy - N / 2),
        g.s(N),
        g.s(N),
        0,
        0,
        N,
        N,
        pixels.as_ptr().cast(),
        &info,
        DIB_RGB_COLORS,
        SRCCOPY,
    );
    SelectClipRgn(g.dc, 0);
    DeleteObject(clip);
}
pub unsafe fn paint(h: HWND) {
    let mut g = Canvas::new(h);
    g.dpi = body_dpi(h);
    let colors = theme::current();
    let width = (g.w * 96 + g.dpi / 2) / g.dpi;
    let height = (g.b * 96 + g.dpi / 2) / g.dpi;
    let radius = if pages::current().is_none() {
        17
    } else {
        17 + FRAME.get()
    };
    g.layer = Some((radius, colors));
    let centered = DRAG.get().is_some_and(|d| d.active) && placement::current().offset == 5000;
    g.box_(
        0,
        0,
        width + 2,
        height + 2,
        0,
        if centered { 0x8cde58 } else { colors.surface },
    );
    if centered {
        g.box_(1, 1, width - 2, height - 2, radius - 1, colors.surface);
    }
    if thin() {
        stop_eyes(h);
        return;
    }
    let (x, y) = header(width, height);
    if matches!(
        theme::selected(theme::Target::Island),
        theme::STARS | theme::LENS | theme::SEA
    ) && !centered
    {
        animated_surface(&g, width, height, x, y, colors);
    } else {
        spotlight(&g, width, height, radius, x, y, colors);
    }
    let mut t = zeroed();
    GetLocalTime(&mut t);
    let format = clock::current();
    let time = format.time(t.wHour, t.wMinute, t.wSecond);
    let weekday = ["日", "一", "二", "三", "四", "五", "六"][t.wDayOfWeek as usize];
    let date = format!("{}月{}日 周{}", t.wMonth, t.wDay, weekday);
    let moon = lunar(t.wYear, t.wMonth, t.wDay);
    let mode = if moon.is_none() && format.date != 0 {
        2
    } else {
        format.date
    };
    let lunar_text = moon.as_deref().unwrap_or("");
    let track = if settings::music() {
        media::current()
    } else {
        None
    };
    if let Some(song) = track
        .as_ref()
        .filter(|t| t.playing && FRAME.get() == 0 && lyrics::enabled(122))
    {
        stop_eyes(h);
        let line = lyrics::line(song, true);
        let cover = line.is_none();
        let label = line.as_deref().unwrap_or(&song.title);
        if side() {
            if cover {
                artwork(&g, 5, 6, 26, song);
            }
            let start = if cover { 36 } else { 5 };
            let count = if cover { 8 } else { 11 };
            let chars: Vec<_> = label.chars().filter(|c| !c.is_whitespace()).collect();
            let start = start + (height - start - (chars.len().min(count) as i32) * 13).max(0) / 2;
            for (i, ch) in chars.iter().take(count).enumerate() {
                let c = if i + 1 == count && chars.len() > count {
                    '…'
                } else {
                    *ch
                };
                g.text(
                    0,
                    start + i as i32 * 13,
                    width,
                    13,
                    12,
                    colors.text,
                    true,
                    &c.to_string(),
                );
            }
        } else {
            if cover {
                artwork(&g, x + 8, y + 4, 26, song);
            }
            let margin = if cover { 40 } else { 10 };
            g.text(
                x + margin,
                y,
                SMALL - margin - 10,
                BAR,
                14,
                colors.text,
                true,
                label,
            );
        }
        return;
    }
    if !show_eyes() {
        stop_eyes(h);
    }
    if show_eyes() {
        if EYES.get().is_none() {
            EYES.set(Some(Gaze::new(Instant::now())));
            SetTimer(h, 8, 16, None);
        }
        draw_eyes(&g, x, y, EYES.get().unwrap());
    } else if let Some(song) = &track {
        artwork(&g, x + 12, y + 6, 22, song);
    } else {
        DrawIconEx(
            g.dc,
            g.s(x + 13),
            g.s(y + 7),
            logo(g.s(20)),
            g.s(20),
            g.s(20),
            0,
            0,
            DI_NORMAL,
        );
    }
    let expanded = FRAME.get() >= 9 && width >= 280;
    if expanded {
        // Keep the date and time together regardless of the active page or dock.
        let center = width / 2;
        g.text(center - 105, 0, 96, BAR, 13, colors.muted, true, &date);
        g.text(center - 7, 0, 115, BAR, 15, colors.text, true, &time);
    } else if side() {
        let l = x + 23 - SIDE / 2;
        let (period, digits) = time.split_once(' ').unwrap_or(("", &time));
        let mut rows = Vec::new();
        if !period.is_empty() {
            rows.push((period.to_owned(), 11));
        }
        for (i, part) in digits.split(':').enumerate() {
            rows.push((part.to_owned(), if i == 2 { 12 } else { 16 }));
        }
        let divider = rows.len();
        if mode >= 2 {
            rows.push((format!("{}/{}", t.wMonth, t.wDay), 11));
            if mode == 2 {
                rows.push((format!("周{weekday}"), 11));
            }
        }
        if mode == 1 || mode == 3 {
            if let Some((month, day)) = lunar_text.split_once('月') {
                rows.push((
                    format!("{month}月"),
                    if month.chars().count() > 1 { 10 } else { 11 },
                ));
                rows.push((day.to_owned(), 11));
            }
        }
        let step = if rows.len() >= 7 { 14 } else { 16 };
        let mut top = 35 + (104 - step * rows.len() as i32) / 2;
        for (i, (label, size)) in rows.iter().enumerate() {
            if i == divider {
                g.box_(l + 10, top + 1, 16, 1, 0, colors.edge);
                top += 4;
            }
            g.text(
                l,
                top,
                SIDE,
                step,
                *size,
                if *size == 16 {
                    colors.text
                } else {
                    colors.muted
                },
                true,
                label,
            );
            top += step;
        }
        if END.get().is_some() {
            g.box_(l + 14, 140, 8, 3, 1, colors.accent);
        }
    } else {
        if mode == 0 {
            g.text(x + 40, y, 190, BAR, 15, colors.text, true, &time);
        } else {
            match mode {
                1 => g.text(x + 40, y, 81, BAR, 12, colors.muted, true, lunar_text),
                2 => g.text(x + 40, y, 81, BAR, 11, colors.muted, true, &date),
                _ => {
                    g.text(x + 40, y + 2, 81, 15, 11, colors.muted, true, &date);
                    g.text(x + 40, y + 17, 81, 15, 11, colors.muted, true, lunar_text);
                }
            }
            g.text(x + 121, y, 114, BAR, 15, colors.text, true, &time);
        }
        if let Some(end) = END.get() {
            let n = end.saturating_duration_since(Instant::now()).as_secs();
            g.box_(x + 50, y + 31, (128 * n / 1500) as i32, 2, 1, colors.accent);
        }
    }
    if !expanded {
        return;
    }
    let Some(page) = pages::current() else {
        return;
    };
    let left = (width - LARGE) / 2;
    let top = BAR;
    if let Some(song) = &track {
        for i in 0..5 {
            let bar = if song.playing {
                [8, 14, 6, 11, 5][(i + t.wSecond as usize) % 5]
            } else {
                3
            };
            g.box_(
                left + 347 + i as i32 * 4,
                17 - bar / 2,
                2,
                bar,
                1,
                colors.text,
            );
        }
    }
    pages::nav(&g, left, top, page);
    let info = |title: &str, detail: &str| {
        g.text(
            left + 35,
            top + 9,
            LARGE - 70,
            46,
            25,
            colors.text,
            true,
            title,
        );
        g.text(
            left + 35,
            top + 58,
            LARGE - 70,
            29,
            14,
            colors.muted,
            true,
            detail,
        );
    };
    match page {
        pages::Page::Music => {
            if let Some(song) = track {
                player(&g, left, top, &song);
            } else {
                info("音乐", "在播放器中播放音乐后，这里会显示曲目信息");
            }
        }
        pages::Page::Focus => {
            let remaining = END.get().map_or(0, |end| {
                end.saturating_duration_since(Instant::now()).as_secs()
            });
            info(&elapsed(remaining as i64), "专注剩余时间");
        }
        pages::Page::Memory => info(&settings::memory(), "系统内存使用率"),
    }
}
fn control(x: i32, y: i32) -> Option<media::Command> {
    if !(70..112).contains(&y) {
        return None;
    }
    match x {
        125..=167 => Some(media::Command::Previous),
        175..=217 => Some(media::Command::Toggle),
        225..=267 => Some(media::Command::Next),
        _ => None,
    }
}
pub unsafe fn wheel(h: HWND, delta: i16, horizontal: bool) {
    if FRAME.get() == STEPS && delta != 0 && DRAG.get().is_none() {
        pages::step(h, if (delta > 0) == horizontal { 1 } else { -1 });
    }
}
pub unsafe fn click(h: HWND, l: isize) {
    if finish_drag(h, true) {
        return;
    }
    if FRAME.get() != STEPS {
        return;
    }
    let dp = |v: i16| v as i32 * 96 / body_dpi(h);
    let y = dp((l >> 16) as i16) - BAR;
    let x = dp(l as i16);
    if pages::nav_click(h, x, y)
        || pages::current() != Some(pages::Page::Music)
        || media::current().is_none()
    {
        return;
    }
    if lyrics::enabled(121) && (182..356).contains(&x) && (0..60).contains(&y) {
        lyrics::request_online(h);
        return;
    }
    if let Some(cmd) = control(x, y) {
        media::request(h, cmd);
    }
}
pub unsafe fn test(h: HWND) {
    settings::action(1024);
    assert_eq!(pages::current(), None);
    hover(h);
    FRAME.set(STEPS);
    resize(h);
    let mut compact = zeroed();
    GetClientRect(h, &mut compact);
    assert_eq!(compact.bottom, BAR * body_dpi(h) / 96);
    collapse(h);
    settings::action(1024);
    assert_eq!(pages::current(), Some(pages::Page::Music));
    settings::action(4);
    let initial = theme::body();
    for (edge, size) in placement::EDGES.into_iter().zip([80, 140, 95, 125]) {
        theme::apply(
            theme::Body {
                size,
                notch: size > 100,
                ..initial
            },
            false,
        );
        placement::dock(edge);
        let original = placement::current();
        let mut r = zeroed();
        GetWindowRect(h, &mut r);
        let point = (((r.bottom - r.top) / 2) as isize) << 16 | ((r.right - r.left) / 2) as isize;
        SendMessageW(h, WM_LBUTTONDOWN, 1, point);
        let drag = DRAG.get().unwrap();
        let mut pt = drag.start;
        if edge.side() {
            pt.y += 64;
        } else {
            pt.x += 64;
        }
        move_to(h, drag, pt);
        assert_eq!(placement::current().edge, edge);
        assert!(placement::current().offset > 5000);
        let mut after = zeroed();
        GetWindowRect(h, &mut after);
        if edge.side() {
            assert_eq!(r.left, after.left);
        } else {
            assert_eq!(r.top, after.top);
        }
        let a = placement::area();
        let swap = if edge.side() {
            POINT {
                x: (a.left + a.right) / 2,
                y: a.top + 10,
            }
        } else {
            POINT {
                x: a.left + 10,
                y: (a.top + a.bottom) / 2,
            }
        };
        move_to(h, DRAG.get().unwrap(), swap);
        assert_ne!(side(), edge.side());
        SendMessageW(h, WM_KEYDOWN, 27, 0);
        assert_eq!(placement::current(), original);
        SendMessageW(h, WM_LBUTTONDOWN, 1, point);
        move_to(h, DRAG.get().unwrap(), pt);
        SendMessageW(h, WM_LBUTTONUP, 0, point);
        assert!(placement::current().offset > 5000);
        hover(h);
        FRAME.set(STEPS);
        resize(h);
        UpdateWindow(h);
        pages::reset();
        assert_eq!(pages::current(), Some(pages::Page::Music));
        let dp = |n: i32| (n * body_dpi(h) / 96) as isize;
        let cx = 0;
        let cy = BAR;
        assert_eq!(header(LARGE, HEIGHT), (6, 0));
        let arrow = |x| {
            SendMessageW(h, WM_LBUTTONUP, 0, dp(cx + x) | (dp(cy + 49) << 16));
        };
        arrow(LARGE - 17);
        assert_eq!(pages::current(), Some(pages::Page::Memory));
        UpdateWindow(h);
        arrow(17);
        assert_eq!(pages::current(), Some(pages::Page::Music));
        wheel(h, -120, false);
        assert_eq!(pages::current(), Some(pages::Page::Memory));
        pages::reset();
        collapse(h);
    }
    theme::apply(initial, false);
    placement::dock(Edge::Top);
    settings::action(4);
    settings::action(512);
    assert!(!settings::eyes());
    UpdateWindow(h);
    assert!(drag_zone(h, POINT { x: 30, y: 20 }));
    settings::action(512);
    assert!(settings::eyes());
    hover(h);
    assert!(EXPANDED.get());
    FRAME.set(STEPS);
    resize(h);
    UpdateWindow(h);
    media::preview(true);
    lyrics::sync(h);
    for _ in 0..100 {
        lyrics::tick(h);
        if lyrics::line(&media::current().unwrap(), false).is_some() {
            break;
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    assert_eq!(
        lyrics::line(&media::current().unwrap(), false).as_deref(),
        Some("同步歌词测试")
    );
    animate_eyes(h);
    InvalidateRect(h, null(), 0);
    UpdateWindow(h);
    media::preview(false);
    lyrics::sync(h);
    placement::dock(Edge::Bottom);
    hover(h);
    FRAME.set(STEPS);
    resize(h);
    UpdateWindow(h);
    collapse(h);
    placement::dock(Edge::Top);
    assert!(!EXPANDED.get());
}
pub unsafe fn drag_zone(h: HWND, p: POINT) -> bool {
    let dpi = body_dpi(h);
    let mut r = zeroed();
    GetClientRect(h, &mut r);
    if FRAME.get() >= 9 && pages::current().is_some() {
        return p.y < BAR * dpi / 96;
    }
    match placement::current().edge {
        Edge::Left => p.x < SIDE * dpi / 96,
        Edge::Right => p.x >= r.right - SIDE * dpi / 96,
        Edge::Top => p.y < BAR * dpi / 96,
        Edge::Bottom => p.y >= r.bottom - BAR * dpi / 96,
    }
}
#[test]
fn calendar_and_controls() {
    assert_eq!(lunar(2024, 2, 10).as_deref(), Some("正月初一"));
    assert!(matches!(control(196, 90), Some(media::Command::Toggle)));
    assert!(matches!(control(146, 90), Some(media::Command::Previous)));
    assert!(matches!(control(246, 90), Some(media::Command::Next)));
    assert!(control(196, 30).is_none());
}
