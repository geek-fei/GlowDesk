use super::*;
use serde_json::Value;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};
use std::{cell::RefCell, io::Read, sync::mpsc};

mod native;
use native::song_identity;
mod soda;
#[derive(Clone, Copy, Default, PartialEq)]
pub enum Player {
    Qq,
    Netease,
    Kuwo,
    Kugou,
    Soda,
    Bodian,
    #[default]
    Other,
}
impl Player {
    pub fn from_source(source: &str) -> Self {
        let id = source.to_ascii_lowercase();
        for (key, player) in [
            ("qqmusic", Self::Qq),
            ("cloudmusic", Self::Netease),
            ("kwmusic", Self::Kuwo),
            ("kugou", Self::Kugou),
            ("sodamusic", Self::Soda),
            ("汽水音乐", Self::Soda),
            ("bodian_pc", Self::Bodian),
        ] {
            if id.contains(key) {
                return player;
            }
        }
        Self::Other
    }
}
fn tolerance(seconds: i64) -> f64 {
    10f64.max(seconds as f64 * 0.03)
}
type Lines = Vec<(i64, String)>;
#[derive(Clone, PartialEq)]
struct Song {
    title: String,
    artist: String,
    duration: i64,
    player: Player,
    online: bool,
}
#[derive(Default)]
struct Display {
    key: Option<Song>,
    lines: Lines,
    index: usize,
    delay: u32,
    pending: Option<mpsc::Receiver<Lines>>,
    retry: Option<Instant>,
    retried_online: bool,
    cancelled: Arc<AtomicBool>,
}
thread_local! {
    static STATE:RefCell<Display>=RefCell::new(Display::default());
    static OPTIONS:Cell<u8>=const{Cell::new(3)};
 static ADVANCE:Cell<i32>=const{Cell::new(350)};
}
fn root() -> Option<PathBuf> {
    Some(PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join("GlowDesk"))
}
pub fn init() {
    if !settings::smoke() {
        if let Some(ms) = root()
            .and_then(|p| std::fs::read_to_string(p.join("lyric-offset.txt")).ok())
            .and_then(|s| s.trim().parse::<i32>().ok())
        {
            ADVANCE.set(ms.clamp(-5000, 5000));
        }
        if let Some(v) = root()
            .and_then(|p| std::fs::read_to_string(p.join("music.txt")).ok())
            .and_then(|s| s.trim().parse::<u8>().ok())
            .filter(|v| *v < 16)
        {
            OPTIONS.set(v);
        }
    }
}
pub fn advance() -> i32 {
    ADVANCE.get()
}
pub unsafe fn adjust(h: HWND, step: i32) {
    let ms = (advance() + step * 100).clamp(-5000, 5000);
    if !settings::smoke()
        && !root().is_some_and(|p| {
            std::fs::create_dir_all(&p).is_ok()
                && std::fs::write(p.join("lyric-offset.txt"), ms.to_string()).is_ok()
        })
    {
        notice(h, "无法保存歌词时间偏移。");
        return;
    }
    ADVANCE.set(ms);
    InvalidateRect(h, null(), 0);
}
fn position(t: &media::Track) -> i64 {
    t.clock_ms().saturating_add(advance() as i64)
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
// Remove player decorations only. A live, cover or remix tag identifies the recording.
fn clean_title<'a>(title: &'a str, artist: &str) -> &'a str {
    let mut t = title.trim();
    for suffix in [
        " - QQ音乐",
        " - 网易云音乐",
        " - YouTube",
        " - YouTube Music",
        " (Official Music Video)",
        " (Official Audio)",
        "【官方MV】",
        " [Official Audio]",
        " (Lyrics)",
    ] {
        if let Some(base) = t.strip_suffix(suffix) {
            t = base.trim();
        }
    }
    if !artist.trim().is_empty() {
        if let Some((a, b)) = t.split_once(" - ") {
            if normalize(a) == normalize(artist) {
                t = b.trim()
            } else if normalize(b) == normalize(artist) {
                t = a.trim()
            }
        }
    }
    if t.is_empty() {
        title
    } else {
        t
    }
}
fn credits(s: &str) -> Vec<String> {
    let mut names: Vec<_> = s
        .to_lowercase()
        .replace(" feat. ", "/")
        .replace(" ft. ", "/")
        .split(['、', '，', ',', '/', '&', '＆', ';', '；', '|'])
        .map(normalize)
        .filter(|x| !x.is_empty())
        .collect();
    names.sort();
    names.dedup();
    names
}
fn compatible_artist(artist: &str, names: &[&str]) -> bool {
    let key = normalize(artist);
    !key.is_empty()
        && (names.iter().any(|n| normalize(n) == key)
            || normalize(&names.concat()) == key
            || (!credits(artist).is_empty() && credits(artist) == credits(&names.join("/"))))
}
fn candidates(song: &Song, rows: &[Value], qq: bool) -> Vec<String> {
    let title = normalize(clean_title(&song.title, &song.artist));
    let mut matches = Vec::new();
    for row in rows {
        let (name, artists, duration, id) = if qq {
            (
                &row["songname"],
                &row["singer"],
                row["interval"].as_f64(),
                row["songmid"].as_str().map(str::to_owned),
            )
        } else {
            (
                &row["name"],
                row.get("artists").unwrap_or(&row["ar"]),
                row.get("duration")
                    .unwrap_or(&row["dt"])
                    .as_f64()
                    .map(|d| d / 1000.),
                row["id"].as_u64().map(|n| n.to_string()),
            )
        };
        let Some(id) = id.filter(|s| !s.is_empty() && s.bytes().all(|c| c.is_ascii_alphanumeric()))
        else {
            continue;
        };
        let names: Vec<_> = artists
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|a| a["name"].as_str())
            .collect();
        if title.is_empty() || normalize(name.as_str().unwrap_or_default()) != title {
            continue;
        }
        let missing = song.artist.trim().is_empty();
        if !missing && !compatible_artist(&song.artist, &names) {
            continue;
        }
        let delta = if song.duration > 0 {
            let Some(seconds) = duration else { continue };
            (seconds - song.duration as f64).abs()
        } else {
            0.
        };
        if missing && (song.duration <= 0 || delta > 2. || names.is_empty()) {
            continue;
        }
        if delta <= tolerance(song.duration) {
            let artists = credits(&names.join("/"));
            matches.push((
                delta,
                id,
                artists.clone(),
                !missing && credits(&song.artist) != artists,
            ))
        }
    }
    matches.sort_by(|a, b| a.3.cmp(&b.3).then(a.0.total_cmp(&b.0)));
    // With no artist metadata, don't guess between multiple performers.
    if song.artist.trim().is_empty() && matches.windows(2).any(|w| w[0].2 != w[1].2) {
        return vec![];
    }
    let mut ids = Vec::new();
    for (_, id, _, _) in matches {
        if !ids.contains(&id) {
            ids.push(id)
        }
        if ids.len() == 3 {
            break;
        }
    }
    ids
}
fn synced(text: &str) -> Option<Lines> {
    let lines = parse(text);
    (!lines.is_empty()
        && !lines
            .iter()
            .any(|(_, s)| s.contains("纯音乐，请欣赏") || s.contains("纯音乐，请您欣赏")))
    .then_some(lines)
}
fn provider(song: &Song, qq: bool, query: &str, cancelled: &AtomicBool) -> Option<Lines> {
    let query = encode(query);
    let (host, path) = if qq {
        (
            "c.y.qq.com",
            format!("/soso/fcgi-bin/client_search_cp?w={query}&format=json&p=1&n=12"),
        )
    } else {
        (
            "music.163.com",
            format!("/api/search/get/web?s={query}&type=1&limit=30"),
        )
    };
    let json = |path: &str| -> Option<Value> {
        if cancelled.load(Ordering::Relaxed) {
            return None;
        }
        let raw = unsafe { update::https_get(host, path) }?;
        serde_json::from_str(&raw).ok()
    };
    let data = json(&path)?;
    let rows = data
        .pointer(if qq {
            "/data/song/list"
        } else {
            "/result/songs"
        })?
        .as_array()?;
    let ids = candidates(song, rows, qq);
    drop(data);
    ids.iter().find_map(|id| {
        let path = if qq {
            format!("/lyric/fcgi-bin/fcg_query_lyric_new.fcg?songmid={id}&format=json&nobase64=1")
        } else {
            format!("/api/song/lyric?id={id}&lv=-1&kv=-1&tv=-1")
        };
        let lyrics = json(&path)?;
        let text = lyrics
            .pointer(if qq { "/lyric" } else { "/lrc/lyric" })?
            .as_str()?;
        synced(
            &text
                .replace("&#39;", "'")
                .replace("&quot;", "\"")
                .replace("&amp;", "&"),
        )
    })
}
fn online(song: &Song, cancelled: &AtomicBool) -> Option<Lines> {
    if !song.online || song.title.len() > 300 || song.artist.len() > 300 {
        return None;
    }
    let title = clean_title(&song.title, &song.artist);
    let missing = song.artist.trim().is_empty();
    if normalize(title).is_empty() || (missing && song.duration <= 0) {
        return None;
    }
    let full = format!("{} {}", title, song.artist);
    let mut queries = vec![full.trim()];
    if !missing {
        queries.push(title)
    }
    let mut fallback = None;
    for query in queries {
        for qq in [song.player == Player::Qq, song.player != Player::Qq] {
            if let Some(lines) = provider(song, qq, query, cancelled) {
                if !romanized(title, &lines) {
                    return Some(lines);
                }
                fallback.get_or_insert(lines);
            }
        }
    }
    lrclib(song, title, cancelled)
        .filter(|rows| fallback.is_none() || !romanized(title, rows))
        .or(fallback)
}
fn romanized(title: &str, lines: &Lines) -> bool {
    let native = |c: char| matches!(c,'ぁ'..='ヿ'|'㐀'..='鿿'|'가'..='힣');
    if !title.chars().any(native) {
        return false;
    }
    let (mut original, mut latin) = (0usize, 0usize);
    for c in lines.iter().flat_map(|(_, line)| line.chars()) {
        if native(c) {
            original += 1
        } else if c.is_ascii_alphabetic() {
            latin += 1
        }
    }
    latin >= 40 && original * 19 < latin
}
fn lrclib(song: &Song, title: &str, cancelled: &AtomicBool) -> Option<Lines> {
    let missing = song.artist.trim().is_empty();
    if missing || cancelled.load(Ordering::Relaxed) {
        return None;
    }
    let path = format!(
        "/api/search?track_name={}&artist_name={}",
        encode(title),
        encode(&song.artist)
    );
    let raw = unsafe { update::https_get("lrclib.net", &path) }?;
    let rows: Value = serde_json::from_str(&raw).ok()?;
    rows.as_array()?
        .iter()
        .filter_map(|row| {
            let delta = (row["duration"].as_f64()? - song.duration as f64).abs();
            if (song.duration > 0 && delta > tolerance(song.duration))
                || normalize(row["trackName"].as_str()?) != normalize(title)
                || !compatible_artist(&song.artist, &[row["artistName"].as_str()?])
            {
                return None;
            }
            Some((delta, synced(row["syncedLyrics"].as_str()?)?))
        })
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .map(|r| r.1)
}
fn lookup(song: &Song, cancelled: &AtomicBool) -> Lines {
    let cache = root().map(|p| {
        let key = format!(
            "{}|{}|{}",
            normalize(&song.title),
            normalize(&song.artist),
            song.duration
        );
        let hash = key.bytes().fold(0xcbf29ce484222325u64, |a, b| {
            (a ^ u64::from(b)).wrapping_mul(0x100000001b3)
        });
        p.join("lyrics/cache").join(format!("{hash:016x}.lrc"))
    });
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
    if cancelled.load(Ordering::Relaxed) {
        return vec![];
    }
    if let Some(rows) = cache.clone().and_then(local) {
        return rows;
    }
    if song.player != Player::Netease {
        if let Some(rows) = native::lookup(song, cancelled) {
            return rows;
        }
    }
    if let Some(dir) = std::env::var_os("APPDATA") {
        let dir = PathBuf::from(dir).join("Daozai").join("lyrics");
        let mut titles = vec![normalize(&song.title)];
        let clean = normalize(clean_title(&song.title, &song.artist));
        if !titles.contains(&clean) {
            titles.push(clean);
        }
        for title in titles {
            for duration in [0, 1, -1, 2, -2, 3, -3]
                .into_iter()
                .filter_map(|d| song.duration.checked_add(d))
                .filter(|d| *d > 0 && song.duration > 0)
                .chain([0])
            {
                let key = format!("{}|{}|{}", title, normalize(&song.artist), duration);
                let hash = key.bytes().fold(0xcbf29ce484222325u64, |a, b| {
                    (a ^ u64::from(b)).wrapping_mul(0x100000001b3)
                });
                if let Some(rows) = local(dir.join(format!("{hash:016x}.lrc"))) {
                    return rows;
                }
            }
        }
    }
    let by_id = if song.player == Player::Netease {
        native::lookup(song, cancelled)
    } else {
        None
    };
    let rows = by_id
        .or_else(|| online(song, cancelled))
        .unwrap_or_default();
    if let Some(path) = cache.filter(|_| !rows.is_empty() && !cancelled.load(Ordering::Relaxed)) {
        let _ = std::fs::create_dir_all(path.parent().unwrap());
        if let Ok(mut out) = std::fs::File::create(path) {
            use std::io::Write;
            for (ms, text) in &rows {
                if writeln!(
                    out,
                    "[{:02}:{:02}.{:03}]{}",
                    ms / 60000,
                    ms / 1000 % 60,
                    ms % 1000,
                    text
                )
                .is_err()
                {
                    break;
                }
            }
        }
    }
    rows
}
// While a network call finishes, keep only the newest request. Exit when idle.
fn schedule(task: impl FnOnce() + Send + 'static) {
    type Job = Box<dyn FnOnce() + Send>;
    static QUEUE: std::sync::Mutex<(bool, Option<Job>)> = std::sync::Mutex::new((false, None));
    let mut q = QUEUE.lock().unwrap();
    q.1 = Some(Box::new(task));
    if q.0 {
        return;
    }
    q.0 = true;
    std::thread::spawn(|| loop {
        let job = {
            let mut q = QUEUE.lock().unwrap();
            let Some(job) = q.1.take() else {
                q.0 = false;
                return;
            };
            job
        };
        job();
    });
}
pub unsafe fn sync(h: HWND) {
    island::sync_strip(h);
    let track = media::current().filter(|t| {
        settings::music()
            && (enabled(121) || enabled(122))
            && !t.title.trim().is_empty()
            && IsWindowVisible(h) != 0
    });
    let key = track.map(|t| Song {
        title: t.title,
        artist: t.artist,
        duration: t.duration,
        player: t.player,
        online: enabled(123),
    });
    STATE.with(|cell| {
        let mut state = cell.borrow_mut();
        let retry = state.key == key;
        if retry && !state.retry.is_some_and(|at| Instant::now() >= at) {
            return;
        }
        KillTimer(h, 9);
        state.cancelled.store(true, Ordering::Relaxed);
        let already_retried = retry && state.retried_online;
        *state = Display {
            retried_online: retry,
            key: key.clone(),
            ..Default::default()
        };
        if let Some(mut song) = key {
            if already_retried {
                song.online = false;
            }
            let (tx, rx) = mpsc::channel();
            state.pending = Some(rx);
            let cancelled = state.cancelled.clone();
            let smoke = settings::smoke();
            schedule(move || {
                if cancelled.load(Ordering::Relaxed) {
                    return;
                }
                let rows = if smoke {
                    parse(
                        "[00:00]窗边回响着熟悉的旋律\n[01:20]同步歌词测试\n[01:24]长句测试用来确认文字超出固定歌词栏时会在原来的位置分段显示并且不会改变窗口宽度\n[01:30]\n[01:32]再听一遍这段旋律",
                    )
                } else {
                    lookup(&song, &cancelled)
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
            let now = position(&track);
            let next = index(&s.lines, now);
            let sliding = track.playing && next > 0 && now - s.lines[next - 1].0 < 300;
            let scrolling =
                sliding || (track.playing && next > 0 && s.lines[next - 1].1.chars().count() > 10);
            let delay = if sliding { 16 } else { 100 };
            if delay != s.delay {
                s.delay = delay;
                SetTimer(h, 9, delay, None);
            }
            if next != s.index || scrolling {
                s.index = next;
                InvalidateRect(h, null(), 0);
            }
        }
    });
}
pub unsafe fn request_online(h: HWND) {
    if settings::smoke() {
        return;
    }
    let question = if enabled(123) {
        "关闭联网匹配歌词？关闭后只读取本地歌词和缓存。"
    } else if STATE.with(|s| {
        let d = s.borrow();
        d.key.is_some() && d.lines.is_empty() && d.pending.is_none()
    }) {
        "允许在本地没有歌词时，向网易云音乐、QQ 音乐或 LRCLIB 发送歌名和歌手或歌曲 ID 以匹配歌词吗？可能包括浏览器媒体标题。"
    } else {
        return;
    };
    if MessageBoxW(
        h,
        wide(question).as_ptr(),
        wide("联网匹配歌词").as_ptr(),
        MB_YESNO | MB_DEFBUTTON2 | MB_ICONQUESTION,
    ) == IDYES
    {
        toggle(h, 123);
    }
}
pub fn status() -> &'static str {
    STATE.with(|cell| {
        let s = cell.borrow();
        if s.pending.is_some() {
            "正在匹配歌词…"
        } else if s.lines.is_empty() {
            if enabled(123) {
                "暂无同步歌词"
            } else {
                "点击联网匹配歌词"
            }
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
        let width = if limit > 80 && (ch.is_ascii_lowercase() || ch.is_ascii_whitespace()) {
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
pub fn neighbours(t: &media::Track) -> (String, String, i32) {
    STATE.with(|cell| {
        let s = cell.borrow();
        let now = position(t);
        let n = index(&s.lines, now);
        let at = |i: usize| s.lines.get(i).map(|l| l.1.clone()).unwrap_or_default();
        let slide = if n == 0 {
            0
        } else {
            ((240 - (now - s.lines[n - 1].0)).clamp(0, 240) * 18 / 240) as i32
        };
        (at(n.wrapping_sub(2)), at(n), slide)
    })
}
pub fn line(t: &media::Track, compact: bool) -> Option<String> {
    current_part(t, compact, |text, elapsed, duration| {
        phrase(text, elapsed, duration, if compact { 136 } else { 180 })
    })
}
pub fn compact_line(
    t: &media::Track,
    available: i32,
    measure: impl Fn(&str) -> i32,
) -> Option<String> {
    current_part(t, true, |text, elapsed, duration| {
        measured_phrase(text, elapsed, duration, available, &measure)
    })
}
fn measured_phrase<'a>(
    text: &'a str,
    elapsed: i64,
    duration: i64,
    available: i32,
    measure: &impl Fn(&str) -> i32,
) -> &'a str {
    if measure(text) <= available {
        return text;
    }
    let ends: Vec<_> = text.char_indices().map(|(i, c)| i + c.len_utf8()).collect();
    let mut pages = Vec::new();
    let mut first = 0;
    let mut start = 0;
    while first < ends.len() {
        let count = ends[first..]
            .partition_point(|&end| measure(&text[start..end]) <= available)
            .max(1);
        first += count;
        let end = ends[first - 1];
        pages.push(&text[start..end]);
        start = end;
    }
    let page = (elapsed.max(0) as u128 * pages.len() as u128 / duration.max(1) as u128)
        .min((pages.len() - 1) as u128) as usize;
    pages[page].trim()
}
fn current_part(
    t: &media::Track,
    compact: bool,
    part: impl FnOnce(&str, i64, i64) -> &str,
) -> Option<String> {
    if !enabled(if compact { 122 } else { 121 }) {
        return None;
    }
    STATE.with(|cell| {
        let s = cell.borrow();
        let key = s.key.as_ref()?;
        if key.title != t.title || key.artist != t.artist || key.duration != t.duration {
            return None;
        }
        let now = position(t);
        if compact && (s.lines.is_empty() || t.sampled.is_none()) {
            return None;
        }
        let Some(i) = index(&s.lines, now).checked_sub(1) else {
            return compact.then(|| "前奏".into());
        };
        if compact && s.lines[i].1.is_empty() {
            return Some("间奏".into());
        }
        let (start, text) = &s.lines[i];
        let duration = s.lines.get(i + 1).map_or(5500, |n| n.0 - start);
        let part = part(text, now - start, duration);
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
                player: Player::Other,
                online: false,
            }),
            lines: parse("[00:01]first\n[00:05]second\n[00:06]third"),
            ..Default::default()
        }
    });
    assert_eq!(line(&t, false).as_deref(), Some("second"));
    assert!(line(&t, true).is_none());
    t.millis = 4650;
    assert_eq!(line(&t, false).as_deref(), Some("second"));
    ADVANCE.set(-350);
    assert_eq!(line(&t, false).as_deref(), Some("first"));
    OPTIONS.set(5);
    assert!(line(&t, false).is_none());
    assert_eq!(line(&t, true).as_deref(), Some("first"));
    t.millis = 0;
    assert_eq!(line(&t, true).as_deref(), Some("前奏"));
    STATE.with(|s| s.borrow_mut().lines.insert(1, (2500, String::new())));
    t.millis = 3500;
    assert_eq!(line(&t, true).as_deref(), Some("间奏"));
    t.millis = 5000;
    OPTIONS.set(3);
    ADVANCE.set(350);
    t.millis = 5000;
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
    let lines = lookup(
        &Song {
            title: t.title.clone(),
            artist: t.artist.clone(),
            duration: t.duration,
            player: t.player,
            online: false,
        },
        &AtomicBool::new(false),
    );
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
        player: Player::Other,
        online: true,
    };
    assert!(online(&s, &AtomicBool::new(false)).is_some_and(|lines| lines.len() > 5));
}

#[test]
fn match_providers() {
    let s = Song {
        title: "测试".into(),
        artist: "歌手".into(),
        duration: 200,
        player: Player::Other,
        online: true,
    };
    let rows = serde_json::json!([{"name":"测试","artists":[{"name":"歌手"}],"duration":220000,"id":3},{"name":"测试","ar":[{"name":"歌手"}],"dt":201000,"id":7}]);
    assert_eq!(
        candidates(&s, rows.as_array().unwrap(), false)
            .first()
            .map(String::as_str),
        Some("7")
    );
    let rows = serde_json::json!([{"songname":"测试","singer":[{"name":"其他"}],"interval":200,"songmid":"a"},{"songname":"测试","singer":[{"name":"歌手"}],"interval":200,"songmid":"abc123"}]);
    assert_eq!(
        candidates(&s, rows.as_array().unwrap(), true)
            .first()
            .map(String::as_str),
        Some("abc123")
    );
}

#[test]
fn compact_pages() {
    let text = "一二三四五六七八九十";
    assert_eq!(phrase(text, 0, 4000, 60), "一二三四五六");
    assert_eq!(phrase(text, 2200, 4000, 60), "七八九十");
    assert_eq!(phrase("abcdefghijkl", 2300, 4000, 60), "ghijkl");
    assert_eq!(phrase(text, 2200, 4000, 180), text);
}

#[test]
fn recording_identity() {
    let mut song = Song {
        title: "样例 (Live) - QQ音乐".into(),
        artist: "乙、甲".into(),
        duration: 200,
        player: Player::Qq,
        online: true,
    };
    let rows = serde_json::json!([
    {"songmid":"studio","songname":"样例","singer":[{"name":"甲"},{"name":"乙"}],"interval":200},
    {"songmid":"second","songname":"样例（Live）","singer":[{"name":"甲"},{"name":"乙"}],"interval":202},
    {"songmid":"first","songname":"样例 (Live)","singer":[{"name":"甲"},{"name":"乙"}],"interval":200},
    {"songmid":"different","songname":"样例 (Live)","singer":[{"name":"丙"}],"interval":200}
    ]);
    let rows = rows.as_array().unwrap();
    assert_eq!(candidates(&song, rows, true), ["first", "second"]);
    song.artist.clear();
    assert!(candidates(&song, rows, true).is_empty());
    assert_eq!(candidates(&song, &rows[..3], true), ["first", "second"]);
    song.duration = 0;
    assert!(candidates(&song, rows, true).is_empty());
    assert!(synced("[00:00]纯音乐，请欣赏").is_none());
    assert!(synced("无时间戳").is_none());
}

#[test]
#[ignore = "queries public song metadata on QQ Music"]
fn qq_public_example() {
    let song = Song {
        title: "如水年华（烟嗓版） - QQ音乐".into(),
        artist: "烟嗓船长".into(),
        duration: 225,
        player: Player::Qq,
        online: true,
    };
    assert!(online(&song, &AtomicBool::new(true)).is_none());
    assert!(online(&song, &AtomicBool::new(false)).is_some_and(|lines| lines.len() > 5));
}

#[test]
fn measured_lyric_pages() {
    let width = |s: &str| s.chars().map(|c| if c.is_ascii() { 5 } else { 12 }).sum();
    let line = "歌词Abc中文";
    assert_eq!(measured_phrase(line, 0, 3000, 63, &width), line);
    for (elapsed, want) in [(0, "歌词"), (1000, "Abc"), (2500, "中文")] {
        assert_eq!(measured_phrase(line, elapsed, 3000, 24, &width), want);
    }
}
