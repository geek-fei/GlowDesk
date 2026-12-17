use super::*;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Format {
    pub twelve: bool,
    pub period: usize,
    pub seconds: bool,
    pub date: usize,
}
const DEFAULT: Format = Format {
    twelve: true,
    period: 2,
    seconds: true,
    date: 3,
};
thread_local! {static FORMAT:Cell<Format>=const{Cell::new(DEFAULT)};}
pub fn current() -> Format {
    FORMAT.get()
}
fn path() -> Option<PathBuf> {
    Some(
        PathBuf::from(std::env::var_os("LOCALAPPDATA")?)
            .join("GlowDesk")
            .join("clock.txt"),
    )
}
impl Format {
    fn encode(self) -> String {
        format!(
            "{} {} {} {}",
            u8::from(self.twelve),
            self.period,
            u8::from(self.seconds),
            self.date
        )
    }
    fn parse(s: &str) -> Option<Self> {
        let mut parts = s.split_whitespace();
        let mut value = |max: usize| parts.next()?.parse::<usize>().ok().filter(|&v| v <= max);
        let f = Self {
            twelve: value(1)? == 1,
            period: value(2)?,
            seconds: value(1)? == 1,
            date: value(3)?,
        };
        parts.next().is_none().then_some(f)
    }
    pub fn time(self, hr: u16, min: u16, sec: u16) -> String {
        let period = match self.period {
            0 => "",
            1 => {
                if hr < 12 {
                    "上午 "
                } else {
                    "下午 "
                }
            }
            _ => match hr {
                0..=5 => "凌晨 ",
                6..=10 => "上午 ",
                11..=12 => "中午 ",
                13..=16 => "下午 ",
                17..=18 => "傍晚 ",
                _ => "晚上 ",
            },
        };
        let mut text = if self.twelve {
            format!("{period}{}:{min:02}", (hr + 11) % 12 + 1)
        } else {
            format!("{period}{hr:02}:{min:02}")
        };
        if self.seconds {
            text.push_str(&format!(":{sec:02}"));
        }
        text
    }
}
pub fn load() {
    if !settings::smoke() {
        FORMAT.set(
            path()
                .and_then(|p| std::fs::read_to_string(p).ok())
                .and_then(|s| Format::parse(&s))
                .unwrap_or(DEFAULT),
        );
    }
}
pub unsafe fn select(f: Format) {
    let h = settings::ROOT.get();
    if !settings::smoke()
        && !path().is_some_and(|p| {
            std::fs::create_dir_all(p.parent().unwrap()).is_ok()
                && std::fs::write(p, f.encode()).is_ok()
        })
    {
        notice(h, "时间日期格式保存失败，请检查配置目录。");
        return;
    }
    FORMAT.set(f);
    InvalidateRect(h, null(), 0);
}
#[test]
fn combinations() {
    for twelve in [true, false] {
        for seconds in [true, false] {
            for period in 0..3 {
                for date in 0..4 {
                    let f = Format {
                        twelve,
                        seconds,
                        period,
                        date,
                    };
                    assert_eq!(Format::parse(&f.encode()), Some(f));
                    assert_eq!(
                        f.time(14, 32, 8),
                        format!(
                            "{}{}{}",
                            ["", "下午 ", "下午 "][period],
                            if twelve { "2:32" } else { "14:32" },
                            if seconds { ":08" } else { "" }
                        )
                    );
                }
            }
        }
    }
    assert!(Format::parse("1 3 1 4").is_none());
    assert_eq!(DEFAULT.time(0, 1, 2), "凌晨 12:01:02");
    assert_eq!(DEFAULT.time(12, 59, 1), "中午 12:59:01");
    for (hour, name) in [
        (5, "凌晨"),
        (6, "上午"),
        (11, "中午"),
        (13, "下午"),
        (17, "傍晚"),
        (19, "晚上"),
    ] {
        assert!(DEFAULT.time(hour, 0, 0).starts_with(name));
    }
    let basic = Format {
        period: 1,
        ..DEFAULT
    };
    assert_eq!(basic.time(11, 0, 0), "上午 11:00:00");
    assert_eq!(basic.time(12, 0, 0), "下午 12:00:00");
}
