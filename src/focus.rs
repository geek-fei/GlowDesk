use super::*;
use island::Canvas;

#[derive(Clone, Copy, Debug, PartialEq)]
enum State {
    Idle,
    Ready,
    Running(Instant),
    Paused(Duration),
}
#[derive(Clone, Copy)]
struct Clock {
    rest: bool,
    total: Duration,
    state: State,
}
thread_local! {
    static MINUTES:Cell<[u32;2]>=const{Cell::new([25,5])};
    static CLOCK:Cell<Clock>=const{Cell::new(Clock{rest:false,total:Duration::from_secs(1500),state:State::Idle})};
}
fn path() -> Option<PathBuf> {
    std::env::var_os("LOCALAPPDATA").map(|p| PathBuf::from(p).join("GlowDesk/focus.txt"))
}
pub fn load() {
    if settings::smoke() {
        return;
    }
    if let Some(data) = path().and_then(|p| std::fs::read_to_string(p).ok()) {
        let mut parts = data.split_whitespace().map(str::parse::<u32>);
        if let (Some(Ok(a @ 1..=120)), Some(Ok(b @ 1..=60))) = (parts.next(), parts.next()) {
            MINUTES.set([a, b]);
        }
    }
    reset();
}
impl Clock {
    fn new(rest: bool) -> Self {
        Self {
            rest,
            total: Duration::from_secs(MINUTES.get()[rest as usize] as u64 * 60),
            state: State::Idle,
        }
    }
    fn left(self, now: Instant) -> Duration {
        match self.state {
            State::Idle | State::Ready => self.total,
            State::Paused(d) => d,
            State::Running(end) => end.saturating_duration_since(now),
        }
    }
    fn toggle(&mut self, now: Instant) {
        self.state = match self.state {
            State::Running(_) => State::Paused(self.left(now)),
            _ => State::Running(now + self.left(now)),
        };
    }
    fn finish(&mut self, now: Instant) -> bool {
        if matches!(self.state,State::Running(end) if now>=end) {
            *self = Self::new(!self.rest);
            self.state = State::Ready;
            return true;
        }
        false
    }
    fn name(self) -> &'static str {
        if self.rest {
            "休息"
        } else {
            "专注"
        }
    }
    fn action(self) -> &'static str {
        match self.state {
            State::Idle => "开始",
            State::Ready if self.rest => "开始休息",
            State::Ready => "开始专注",
            State::Paused(_) => "继续",
            State::Running(_) => "暂停",
        }
    }
    fn display(self) -> String {
        let n = self.left(Instant::now()).as_secs_f64().ceil() as u64;
        format!("{:02}:{:02}", n / 60, n % 60)
    }
}
pub fn reset() {
    CLOCK.set(Clock::new(false))
}
pub fn running() -> bool {
    matches!(CLOCK.get().state, State::Running(_))
}
pub fn compact_time() -> String {
    CLOCK.get().display()
}
pub fn progress() -> Option<f32> {
    let c = CLOCK.get();
    matches!(c.state, State::Running(_) | State::Paused(_))
        .then(|| c.left(Instant::now()).as_secs_f32() / c.total.as_secs_f32())
}
unsafe fn update(h: HWND) {
    panel::refresh_pages();
    InvalidateRect(h, null(), 0);
}
pub unsafe fn tick(h: HWND) {
    if !running() {
        return;
    }
    let mut c = CLOCK.get();
    if c.finish(Instant::now()) {
        CLOCK.set(c);
        update(h);
        if IsWindowVisible(h) != 0 {
            pages::select_focus();
            island::open_page(h);
        } else {
            notice(
                h,
                if c.rest {
                    "专注时间到，休息一下吧。"
                } else {
                    "休息时间到，可以开始下一轮专注了。"
                },
            );
        }
    }
}
unsafe fn control(h: HWND, index: usize) {
    if !settings::focus_enabled() {
        return;
    }
    let was_running = running();
    tick(h);
    if was_running && !running() {
        return;
    }
    let mut c = CLOCK.get();
    match index {
        0 => c.toggle(Instant::now()),
        1 => c = Clock::new(c.rest),
        2 => c = Clock::new(!c.rest),
        _ => return,
    }
    CLOCK.set(c);
    update(h);
}
fn labels(c: Clock) -> [&'static str; 3] {
    [c.action(), "重置", if c.rest { "去专注" } else { "去休息" }]
}
pub unsafe fn draw(g: &Canvas, x: i32, y: i32, ink: u32, muted: u32, accent: u32) {
    let c = CLOCK.get();
    g.text(
        x + 50,
        y + 4,
        94,
        40,
        15,
        ink,
        true,
        if c.state == State::Ready {
            if c.rest {
                "专注时间到"
            } else {
                "休息时间到"
            }
        } else if matches!(c.state, State::Paused(_)) {
            "已暂停"
        } else {
            c.name()
        },
    );
    g.text(x + 144, y + 2, 128, 42, 28, ink, true, &c.display());
    g.text(x + 276, y + 4, 90, 40, 12, muted, true, "专注设置");
    g.box_(x + 68, y + 46, 280, 3, 1, muted);
    g.box_(
        x + 68,
        y + 46,
        (280. * progress().unwrap_or(1.)) as i32,
        3,
        1,
        accent,
    );
    for (i, label) in labels(c).iter().enumerate() {
        let left = x + 68 + i as i32 * 96;
        g.text(
            left,
            y + 55,
            88,
            32,
            14,
            if i == 0 { accent } else { ink },
            true,
            label,
        );
    }
}
pub unsafe fn click(h: HWND, x: i32, y: i32) {
    if (276..366).contains(&x) && (4..44).contains(&y) {
        panel::open_focus();
    }
    if (55..87).contains(&y) && (68..348).contains(&x) && (x - 68) % 96 < 88 {
        control(h, ((x - 68) / 96) as usize)
    }
}
pub unsafe fn panel(g: &Canvas) {
    let ink = 0x37281d;
    let gray = 0x706359;
    let enabled = settings::focus_enabled();
    g.box_(198, 76, 474, 68, 12, 0xffffff);
    g.box_(215, 93, 34, 34, 9, 0x327ee8);
    g.text(215, 93, 34, 34, 19, 0xffffff, true, "◷");
    g.text(263, 86, 200, 24, 14, ink, false, "专注");
    g.text(263, 109, 225, 22, 12, gray, false, "番茄钟与休息计时");
    g.text(
        516,
        76,
        72,
        68,
        12,
        if enabled { 0x367f16 } else { gray },
        true,
        if enabled { "已开启" } else { "已关闭" },
    );
    panel::action_button(g, 110, if enabled { "打开" } else { "开启" });
    g.text(202, 154, 420, 26, 12, gray, false, "计时设置");
    g.box_(198, 183, 474, 118, 12, 0xffffff);
    g.box_(215, 242, 440, 1, 0, 0xf0ece8);
    for (i, title) in ["专注时间", "休息时间"].iter().enumerate() {
        let y = 198 + i as i32 * 59;
        g.text(215, y, 200, 30, 14, ink, false, title);
        for (x, label) in [(505, "−"), (625, "+")] {
            g.box_(x, y, 30, 30, 15, 0xefeae6);
            g.text(x, y, 30, 30, 15, ink, true, label);
        }
        g.text(
            535,
            y,
            90,
            30,
            13,
            ink,
            true,
            &format!("{} 分钟", MINUTES.get()[i]),
        );
    }
    g.text(
        202,
        304,
        462,
        26,
        12,
        gray,
        false,
        "调整时长从下一次开始或重置时生效。到点提醒后，手动开始下一阶段。",
    );
    if enabled {
        let c = CLOCK.get();
        g.box_(198, 344, 474, 68, 12, 0xffffff);
        g.text(
            215,
            344,
            150,
            68,
            16,
            ink,
            false,
            &format!("{}   {}", c.name(), c.display()),
        );
        for (i, label) in labels(c).iter().enumerate() {
            let x = 429 + i as i32 * 78;
            g.box_(x, 364, 70, 28, 7, 0xf8efe6);
            g.text(x, 364, 70, 28, 13, 0xc45918, true, label);
        }
    }
}
pub unsafe fn panel_click(x: i32, y: i32) {
    let h = settings::ROOT.get();
    if (597..655).contains(&x) && (95..125).contains(&y) {
        if settings::focus_enabled() {
            pages::select_focus();
            island::open_page(h)
        } else {
            settings::action(settings::FOCUS)
        }
        return;
    }
    if (364..392).contains(&y) && (429..655).contains(&x) && (x - 429) % 78 < 70 {
        control(h, ((x - 429) / 78) as usize);
        return;
    }
    for (i, top) in [198, 257].into_iter().enumerate() {
        if !(top..top + 30).contains(&y) {
            continue;
        }
        let delta = match x {
            505..535 => -1,
            625..655 => 1,
            _ => return,
        };
        let mut v = MINUTES.get();
        v[i] = (v[i] as i32 + delta).clamp(1, [120, 60][i]) as u32;
        if !settings::smoke()
            && !path().is_some_and(|p| {
                std::fs::create_dir_all(p.parent().unwrap()).is_ok()
                    && std::fs::write(p, format!("{} {}", v[0], v[1])).is_ok()
            })
        {
            notice(h, "无法保存计时时长。");
            return;
        }
        MINUTES.set(v);
        let c = CLOCK.get();
        if matches!(c.state, State::Idle | State::Ready) {
            CLOCK.set(Clock::new(c.rest))
        }
        update(h);
    }
}
#[test]
fn pause_resume_and_alternate() {
    let now = Instant::now();
    let mut c = Clock::new(false);
    c.toggle(now);
    c.toggle(now + Duration::from_secs(30));
    assert_eq!(
        c.left(now + Duration::from_secs(5000)),
        Duration::from_secs(1470)
    );
    c.toggle(now + Duration::from_secs(60));
    assert!(!c.finish(now + Duration::from_secs(1529)));
    assert!(c.finish(now + Duration::from_secs(1530)));
    assert!(c.rest);
    assert_eq!(c.total, Duration::from_secs(300));
    assert!(!c.finish(now + Duration::from_secs(1531)));
    c.toggle(now);
    assert!(c.finish(now + Duration::from_secs(300)));
    assert!(!c.rest);
}

pub unsafe fn smoke(h: HWND) {
    assert!(settings::smoke());
    panel_click(634, 110);
    assert!(settings::focus_enabled());
    panel_click(635, 210);
    assert_eq!(CLOCK.get().total, Duration::from_secs(1560));
    panel_click(450, 376);
    assert!(running());
    click(h, 105, 70);
    assert!(!running() && progress().is_some());
    click(h, 105, 70);
    assert!(running());
    click(h, 190, 70);
    assert_eq!(progress(), None);
    click(h, 290, 70);
    assert!(CLOCK.get().rest);
    panel_click(520, 210);
    settings::action(settings::FOCUS);
    assert!(!CLOCK.get().rest);
}
