use super::*;
use serde_json::Value;
use std::{cell::RefCell, io::Read, sync::mpsc};

type Lines = Vec<(i64, String)>;
#[derive(Clone, PartialEq)]
struct Song {
    title: String,
    artist: String,
    duration: i64,
    online: bool,
}
#[derive(Default)]
struct Display {
    key: Option<Song>,
    lines: Lines,
    index: usize,
    pending: Option<mpsc::Receiver<Lines>>,
    retry: Option<Instant>,
}
thread_local! {
    static STATE:RefCell<Display>=RefCell::new(Display::default());
    static OPTIONS:Cell<u8>=const{Cell::new(7)};
}
fn root() -> Option<PathBuf> {
    Some(PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join("GlowDesk"))
}
pub fn init() {
    if !settings::smoke() {
        if let Some(v) = root()
            .and_then(|p| std::fs::read_to_string(p.join("music.txt")).ok())
            .and_then(|s| s.trim().parse::<u8>().ok())
            .filter(|v| *v < 16)
        {
            OPTIONS.set(v);
        }
    }
}
pub fn enabled(id: u16) -> bool {
    OPTIONS.get() & (1 << (id - 120)) != 0
}
pub unsafe fn toggle(h: HWND, id: u16) {
    let v = OPTIONS.get() ^ (1 << (id - 120));
    if !settings::smoke()
        && !root().is_some_and(|p| {
            std::fs::create_dir_all(&p).is_ok()
                && std::fs::write(p.join("music.txt"), v.to_string()).is_ok()
        })
    {
        notice(h, "无法保存音乐设置。");
        return;
    }
    OPTIONS.set(v);
    sync(h);
    InvalidateRect(h, null(), 0);
}
fn normalize(s: &str) -> String {
    s.chars()
        .flat_map(char::to_lowercase)
        .filter(|c| c.is_alphanumeric())
        .collect()
}
fn timestamp(s: &str) -> Option<i64> {
    let (m, s) = s.split_once(':')?;
    let (sec, frac) = s.split_once('.').unwrap_or((s, ""));
    if !frac.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let m = m.parse::<u16>().ok()? as i64;
    let sec = sec.parse::<u8>().ok()? as i64;
    if sec >= 60 {
        return None;
    }
    let ms = frac
        .bytes()
        .chain(std::iter::repeat(b'0'))
        .take(3)
        .fold(0, |v, b| v * 10 + (b - b'0') as i64);
    Some((m * 60 + sec) * 1000 + ms)
}
fn parse(raw: &str) -> Lines {
    let mut lines = Vec::new();
    let mut offset = 0i64;
    if let Some(json) = raw.strip_prefix("DAOZAI_TIMED_LYRICS_1\n") {
        if let Ok(Value::Array(rows)) = serde_json::from_str(json) {
            for row in rows {
                if let (Some(t), Some(text)) = (row["t"].as_f64(), row["text"].as_str()) {
                    if (0.0..=86400.).contains(&t) {
                        lines.push(((t * 1000.).round() as i64, text.trim().to_owned()));
                    }
                }
            }
        }
    } else {
        for line in raw.trim_start_matches('\u{feff}').lines() {
            let mut rest = line.trim();
            let mut times = Vec::new();
            while let Some((tag, tail)) = rest.strip_prefix('[').and_then(|s| s.split_once(']')) {
                if let Some(n) = tag.strip_prefix("offset:") {
                    offset = n.trim().parse::<i32>().unwrap_or(0) as i64;
                } else if let Some(t) = timestamp(tag) {
                    times.push(t);
                } else {
                    break;
                }
                rest = tail;
            }
            for t in times.into_iter().take(32) {
                lines.push((t, rest.trim().chars().take(512).collect()));
            }
            if lines.len() > 10000 {
                return vec![];
            }
        }
    }
    for (t, _) in &mut lines {
        *t = (*t - offset).max(0);
    }
    lines.sort_by_key(|l| (l.0, l.1.is_empty()));
    lines.dedup_by_key(|l| l.0);
    if !lines.iter().any(|l| !l.1.is_empty()) {
        lines.clear();
    }
    lines
}
fn local(path: PathBuf) -> Option<Lines> {
    let mut s = String::new();
    std::fs::File::open(path)
        .ok()?
        .take(2_000_001)
        .read_to_string(&mut s)
        .ok()?;
    if s.len() > 2_000_000 {
        return None;
    }
    let rows = parse(&s);
    (!rows.is_empty()).then_some(rows)
}
fn encode(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}
fn online(song: &Song) -> Option<Lines> {
    if !song.online
        || song.artist.trim().is_empty()
        || song.title.len() > 300
        || song.artist.len() > 300
    {
        return None;
    }
    let path = format!(
        "/api/search?track_name={}&artist_name={}",
        encode(&song.title),
        encode(&song.artist)
    );
    let raw = unsafe { update::https_get("lrclib.net", &path) }?;
    let rows: Value = serde_json::from_str(&raw).ok()?;
    rows.as_array()?
        .iter()
        .filter_map(|row| {
            let delta = (row["duration"].as_f64()? - song.duration as f64).abs();
            if (song.duration > 0 && delta > 4.)
                || normalize(row["trackName"].as_str()?) != normalize(&song.title)
                || normalize(row["artistName"].as_str()?) != normalize(&song.artist)
            {
                return None;
            }
            Some((delta as u64, row["syncedLyrics"].as_str()?))
        })
        .min_by_key(|r| r.0)
        .map(|r| parse(r.1))
}
fn lookup(song: &Song) -> Lines {
    if let Some(p) = root() {
        let name = format!("{} - {}", song.artist, song.title);
        let safe: String = name
            .chars()
            .map(|c| {
                if c.is_control() || r#"<>:"/\|?*"#.contains(c) {
                    '_'
                } else {
                    c
                }
            })
            .collect();
        if let Some(rows) = local(p.join("lyrics").join(format!("{safe}.lrc"))) {
            return rows;
        }
    }
    if let Some(dir) = std::env::var_os("APPDATA") {
        let dir = PathBuf::from(dir).join("Daozai").join("lyrics");
        for duration in [song.duration, song.duration + 1, song.duration - 1, 0] {
            let key = format!(
                "{}|{}|{}",
                normalize(&song.title),
                normalize(&song.artist),
                duration
            );
            let hash = key.bytes().fold(0xcbf29ce484222325u64, |a, b| {
                (a ^ u64::from(b)).wrapping_mul(0x100000001b3)
            });
            if let Some(rows) = local(dir.join(format!("{hash:016x}.lrc"))) {
                return rows;
            }
        }
    }
    online(song).unwrap_or_default()
}
pub unsafe fn sync(h: HWND) {
    let track = media::current().filter(|t| {
        settings::music() && enabled(121) && !t.title.trim().is_empty() && IsWindowVisible(h) != 0
    });
    let key = track.map(|t| Song {
        title: t.title,
        artist: t.artist,
        duration: t.duration,
        online: enabled(123),
    });
    STATE.with(|cell| {
        let mut state = cell.borrow_mut();
        let retry = state.key == key;
        if retry && !state.retry.is_some_and(|at| Instant::now() >= at) {
            return;
        }
        KillTimer(h, 9);
        *state = Display {
            key: key.clone(),
            ..Default::default()
        };
        if let Some(mut song) = key {
            if retry {
                song.online = false;
            }
            let (tx, rx) = mpsc::channel();
            state.pending = Some(rx);
            let smoke = settings::smoke();
            std::thread::spawn(move || {
                let rows = if smoke {
                    parse("[00:00]音乐预览\n[01:20]同步歌词测试")
                } else {
                    lookup(&song)
                };
                let _ = tx.send(rows);
            });
            SetTimer(h, 9, 100, None);
        }
    });
}
fn index(lines: &Lines, ms: i64) -> usize {
    lines.partition_point(|l| l.0 <= ms)
}
pub unsafe fn tick(h: HWND) {
    STATE.with(|cell| {
        let mut s = cell.borrow_mut();
        if let Some(rx) = &s.pending {
            s.lines = match rx.try_recv() {
                Ok(rows) => rows,
                Err(mpsc::TryRecvError::Empty) => return,
                Err(_) => vec![],
            };
            s.pending = None;
            InvalidateRect(h, null(), 0);
            if s.lines.is_empty() {
                s.retry = Some(Instant::now() + Duration::from_secs(12));
                KillTimer(h, 9);
                return;
            }
        }
        if let Some(track) = media::current() {
            let next = index(&s.lines, track.clock_ms());
            let scrolling = track.playing && next > 0 && s.lines[next - 1].1.chars().count() > 13;
            if next != s.index || scrolling {
                s.index = next;
                InvalidateRect(h, null(), 0);
            }
        }
    });
}
pub fn status() -> &'static str {
    STATE.with(|cell| {
        let s = cell.borrow();
        if s.pending.is_some() {
            "正在匹配歌词…"
        } else if s.lines.is_empty() {
            "暂无同步歌词"
        } else {
            "♪  间奏"
        }
    })
}
// Split long lines into timed phrases without cutting UTF-8 or dropping the ending.
fn phrase(text: &str, elapsed: i64, duration: i64, limit: usize) -> &str {
    let mut starts = vec![0];
    let mut used = 0;
    for (i, ch) in text.char_indices() {
        let width = if ch.is_ascii_lowercase() || ch.is_ascii_whitespace() {
            6
        } else {
            10
        };
        if used + width > limit {
            starts.push(i);
            used = 0;
        }
        used += width;
    }
    let page = (elapsed.max(0) as u128 * starts.len() as u128 / duration.max(1) as u128)
        .min((starts.len() - 1) as u128) as usize;
    text[starts[page]..starts.get(page + 1).copied().unwrap_or(text.len())].trim()
}
pub fn line(t: &media::Track, compact: bool) -> Option<String> {
    STATE.with(|cell| {
        let s = cell.borrow();
        let key = s.key.as_ref()?;
        if key.title != t.title || key.artist != t.artist || key.duration != t.duration {
            return None;
        }
        let now = t.clock_ms();
        let i = index(&s.lines, now).checked_sub(1)?;
        let (start, text) = &s.lines[i];
        let duration = s.lines.get(i + 1).map_or(5500, |n| n.0 - start);
        let part = phrase(text, now - start, duration, if compact { 135 } else { 240 });
        (!part.is_empty()).then(|| part.to_owned())
    })
}
#[test]
fn lyric_seek_pause_and_change() {
    let mut t = media::Track {
        title: "A".into(),
        millis: 5000,
        rate: 1.,
        sampled: Some(Instant::now() - Duration::from_secs(2)),
        ..Default::default()
    };
    STATE.with(|cell| {
        *cell.borrow_mut() = Display {
            key: Some(Song {
                title: "A".into(),
                artist: String::new(),
                duration: 0,
                online: false,
            }),
            lines: parse("[00:01]first\n[00:05]second\n[00:06]third"),
            ..Default::default()
        }
    });
    assert_eq!(line(&t, false).as_deref(), Some("second"));
    t.playing = true;
    assert_eq!(line(&t, false).as_deref(), Some("third"));
    t.playing = false;
    t.millis = 1500;
    assert_eq!(line(&t, false).as_deref(), Some("first"));
    t.title = "B".into();
    assert!(line(&t, false).is_none());
    assert_eq!(phrase("甲乙丙丁", 3100, 4000, 20), "丙丁");
}
#[test]
fn timing() {
    let lines = parse("[offset:100]\n[00:05.25][00:09.1]second\n[00:01.003]first\n[00:07.0]");
    assert_eq!(lines[0].0, 903);
    assert_eq!(lines[1].0, 5150);
    assert_eq!(index(&lines, 500), 0);
    assert_eq!(index(&lines, 9000), 4);
    assert_eq!(index(&lines, 1000), 1);
    assert_eq!(encode("A & B"), "A%20%26%20B");
    assert_eq!(
        parse("DAOZAI_TIMED_LYRICS_1\n[{\"t\":1.25,\"text\":\"demo\"}]")[0].0,
        1250
    );
}

#[cfg(test)]
pub fn check_local(t: &media::Track) {
    let lines = lookup(&Song {
        title: t.title.clone(),
        artist: t.artist.clone(),
        duration: t.duration,
        online: false,
    });
    eprintln!(
        "local lines={}, active line={}, playing={}, timeline={}ms, duration={}s, rate={}",
        lines.len(),
        index(&lines, t.clock_ms()),
        t.playing,
        t.clock_ms(),
        t.duration,
        t.rate
    );
}

#[test]
#[ignore = "uses a fixed public demo query, never current media"]
fn public_example() {
    let s = Song {
        title: "Yellow".into(),
        artist: "Coldplay".into(),
        duration: 267,
        online: true,
    };
    assert!(online(&s).is_some_and(|lines| lines.len() > 5));
}
