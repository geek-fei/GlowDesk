use super::*;
pub(super) fn song_identity(title: &str, artist: &str) -> (String, Vec<String>) {
    (normalize(clean_title(title, artist)), credits(artist))
}

fn queue_id(song: &Song, queue: &Value) -> Option<u64> {
    let identity = song_identity(&song.title, &song.artist);
    if identity.1.is_empty() {
        return None;
    }
    let mut id = None;
    for row in queue["list"].as_array()? {
        let track = &row["track"];
        let Some(name) = track["name"].as_str() else {
            continue;
        };
        let names = track["artists"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|v| v["name"].as_str())
            .collect::<Vec<_>>()
            .join("/");
        if song_identity(name, &names) != identity {
            continue;
        }
        if song.duration > 0
            && (track["duration"].as_f64()? / 1000. - song.duration as f64).abs() > 2.
        {
            continue;
        }
        let candidate = track["id"].as_u64().filter(|v| *v != 0)?;
        if id.is_some_and(|old| old != candidate) {
            return None;
        }
        id = Some(candidate);
    }
    id
}
fn netease_id(song: &Song) -> Option<u64> {
    let file = std::fs::File::open(
        PathBuf::from(std::env::var_os("LOCALAPPDATA")?)
            .join("NetEase/CloudMusic/webdata/file/playingList"),
    )
    .ok()?;
    // Avoid constructing a JSON tree for a large library.
    if file.metadata().ok()?.len() > 512 * 1024 {
        return None;
    }
    let mut raw = Vec::new();
    file.take(512 * 1024 + 1).read_to_end(&mut raw).ok()?;
    queue_id(song, &serde_json::from_slice(&raw).ok()?)
}
fn directory(ini: PathBuf, section: &str, key: &str) -> Option<PathBuf> {
    use windows_sys::Win32::System::WindowsProgramming::GetPrivateProfileStringW;
    let mut buf = [0u16; 1024];
    let n = unsafe {
        GetPrivateProfileStringW(
            wide(section).as_ptr(),
            wide(key).as_ptr(),
            null(),
            buf.as_mut_ptr(),
            1024,
            path16(&ini).as_ptr(),
        )
    };
    (n > 0 && n < 1023).then(|| PathBuf::from(OsString::from_wide(&buf[..n as usize])))
}
fn timed(raw: &str) -> Option<Lines> {
    let mut rows = Vec::new();
    for line in raw.lines().take(10000) {
        let Some((stamp, text)) = line.strip_prefix('[').and_then(|l| l.split_once(']')) else {
            continue;
        };
        let Some((start, _)) = stamp.split_once(',') else {
            continue;
        };
        let Some(ms) = start
            .parse::<i64>()
            .ok()
            .filter(|v| (0..86400000).contains(v))
        else {
            continue;
        };
        let text = text
            .split('<')
            .map(|v| v.split_once('>').map_or(v, |(_, part)| part))
            .collect::<String>();
        rows.push((ms, text.trim().to_owned()));
    }
    if rows.is_empty() {
        return synced(raw);
    }
    rows.sort_by_key(|row| row.0);
    Some(rows)
}
pub(super) fn lookup(song: &Song, cancelled: &AtomicBool) -> Option<Lines> {
    let title = clean_title(&song.title, &song.artist);
    let artist = song.artist.trim();
    if artist.is_empty() || title.is_empty() {
        return None;
    }
    match song.player {
        Player::Netease => {
            let id = netease_id(song)?;
            if let Some(rows) = std::env::var_os("APPDATA").and_then(|p| {
                local(PathBuf::from(p).join(format!("Daozai/lyrics/netease-{id}.lrc")))
            }) {
                return Some(rows);
            }
            if !song.online || cancelled.load(Ordering::Relaxed) {
                return None;
            }
            let raw = unsafe {
                update::https_get(
                    "music.163.com",
                    &format!("/api/song/lyric?id={id}&lv=-1&kv=-1&tv=-1"),
                )
            }?;
            synced(
                serde_json::from_str::<Value>(&raw)
                    .ok()?
                    .pointer("/lrc/lyric")?
                    .as_str()?,
            )
        }
        Player::Soda => timed(&soda::read(title, artist, song.duration as f64)?),
        Player::Kuwo | Player::Kugou | Player::Bodian => {
            if title.contains(['/', '\\', ':']) || artist.contains(['/', '\\', ':']) {
                return None;
            }
            let dir = match song.player {
                Player::Kuwo => directory(
                    PathBuf::from(std::env::var_os("PROGRAMDATA")?)
                        .join("kuwodata/kwmusic2013/Conf/user/config.ini"),
                    "lyric",
                    "LrcSavePath",
                )?,
                Player::Kugou => directory(
                    PathBuf::from(std::env::var_os("APPDATA")?).join("KuGou8/KuGou.ini"),
                    "Setting",
                    "LyricPath",
                )
                .unwrap_or_else(|| PathBuf::from(r"C:\KuGou\Lyric")),
                _ => PathBuf::from(std::env::var_os("LOCALAPPDATA")?)
                    .join("cn.wenyu.bodian/bodian_pc/cache/lyric"),
            };
            for file in [
                format!("{artist}-{title}.lrc"),
                format!("{artist} - {title}.lrc"),
            ] {
                if let Some(rows) = local(dir.join(file)) {
                    return Some(rows);
                }
            }
            None
        }
        _ => None,
    }
}
#[test]
fn ids_and_words() {
    let song = Song {
        title: "歌".into(),
        artist: "甲".into(),
        duration: 120,
        player: Player::Netease,
        online: false,
    };
    let mut queue = serde_json::json!({"list":[{"track":{"id":42,"name":"歌","artists":[{"name":"甲"}],"duration":120000}}]});
    assert_eq!(queue_id(&song, &queue), Some(42));
    queue["list"][0]["track"]["duration"] = 130000.into();
    assert_eq!(queue_id(&song, &queue), None);
    assert_eq!(
        timed("[1200,500]<0,200,0>你<200,300,0>好").unwrap(),
        [(1200, "你好".into())]
    );
}
