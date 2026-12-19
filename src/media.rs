use super::lyrics;
use std::sync::{mpsc, Arc, Mutex, OnceLock};
use windows::{
    core::Result,
    Graphics::Imaging::*,
    Media::Control::{
        GlobalSystemMediaTransportControlsSessionManager as Manager,
        GlobalSystemMediaTransportControlsSessionMediaProperties as Properties,
        GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status,
    },
    Win32::System::WinRT::{RoInitialize, RoUninitialize, RO_INIT_MULTITHREADED},
};

pub const SIDE: i32 = 112;
#[derive(Default, Clone)]
pub struct Track {
    pub title: String,
    pub volume: Option<(u32, bool)>,
    pub player: lyrics::Player,
    pub artist: String,
    pub playing: bool,
    pub pending_seek: Option<(i64, std::time::Instant)>,
    pub seek_failed: Option<std::time::Instant>,
    pub checkpoint: Option<i64>,
    pub millis: i64,
    pub sampled: Option<std::time::Instant>,
    pub rate: f64,
    pub duration: i64,
    pub duration_ms: i64,
    pub cover: Option<Arc<[u8]>>,
}
impl Track {
    pub fn extent_ms(&self) -> i64 {
        if self.duration_ms > 0 {
            self.duration_ms
        } else {
            self.duration * 1000
        }
    }

    fn fallback(&mut self, previous: Option<&Track>, checkpoint: Option<(i64, i64)>) {
        let previous = previous.filter(|old| {
            old.player == self.player && old.title == self.title && old.artist == self.artist
        });
        if let Some(old) = previous {
            self.duration = old.duration;
            self.duration_ms = old.duration_ms;
        }
        self.millis = previous.map_or(0, Track::clock_ms);
        self.checkpoint = previous.and_then(|old| old.checkpoint);
        if let Some((ms, age)) = checkpoint {
            if self.checkpoint != Some(ms) {
                self.checkpoint = Some(ms);
                let estimate = ms + if self.playing { age } else { 0 };
                if previous.is_none() || estimate.abs_diff(self.millis) > 1000 {
                    self.millis = estimate;
                }
            }
        }
    }
    fn verify_seek(&mut self, old: Option<&Track>, cmd: Command, accepted: bool, missing: bool) {
        let now = std::time::Instant::now();
        let old = old.filter(|t| {
            t.player == self.player && t.title == self.title && t.artist == self.artist
        });
        let (target, sent) = match cmd {
            Command::Seek(_) if !accepted => {
                self.seek_failed = Some(now);
                return;
            }
            Command::Seek(ms) => (ms, now),
            _ => {
                self.seek_failed = old
                    .and_then(|t| t.seek_failed)
                    .filter(|at| at.elapsed().as_secs() < 2);
                let Some(pending) = old.and_then(|t| t.pending_seek) else {
                    return;
                };
                pending
            }
        };
        let age = now.duration_since(sent);
        let expected = target
            + if self.playing {
                (age.as_secs_f64() * self.rate * 1000.) as i64
            } else {
                0
            };
        // The desktop player rounds to seconds and may snap to nearby audio frames.
        let tolerance = if self.player == lyrics::Player::Kugou {
            3500
        } else {
            1500
        };
        if !missing && self.millis.abs_diff(expected) <= tolerance {
            return;
        }
        if age.as_secs() >= 2 {
            self.seek_failed = Some(now);
        } else {
            self.pending_seek = Some((target, sent));
        }
    }
    pub fn clock_ms(&self) -> i64 {
        let delta = if self.playing {
            self.sampled.map_or(0, |stamp| {
                (stamp.elapsed().as_secs_f64() * 1000. * self.rate) as i64
            })
        } else {
            0
        };
        self.millis.saturating_add(delta)
    }
}
#[derive(Clone, Copy)]
pub enum Command {
    Seek(i64),
    Volume(u32),
    Mute,
    Refresh,
    Previous,
    Toggle,
    Next,
}
static TRACK: Mutex<Option<Track>> = Mutex::new(None);
static SENDER: OnceLock<mpsc::Sender<Command>> = OnceLock::new();

pub fn clock_seconds() -> Option<f32> {
    TRACK.lock().ok().and_then(|t| {
        t.as_ref()
            .filter(|t| t.sampled.is_some() && t.rate > 0.)
            .map(|song| song.clock_ms() as f32 / 1000.)
    })
}
pub fn playing() -> bool {
    TRACK
        .lock()
        .is_ok_and(|t| t.as_ref().is_some_and(|song| song.playing))
}
pub fn current() -> Option<Track> {
    TRACK.lock().ok()?.clone()
}

pub fn request(h: isize, command: Command) {
    static REFRESH_QUEUED: std::sync::atomic::AtomicBool =
        std::sync::atomic::AtomicBool::new(false);
    use std::sync::atomic::Ordering::Relaxed;
    if matches!(command, Command::Refresh) && REFRESH_QUEUED.swap(true, Relaxed) {
        return;
    }
    let sender = SENDER.get_or_init(|| {
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            if unsafe { RoInitialize(RO_INIT_MULTITHREADED) }.is_err() {
                return;
            }
            let mut manager = None;
            for cmd in rx {
                if matches!(cmd, Command::Refresh) {
                    REFRESH_QUEUED.store(false, Relaxed);
                }
                if manager.is_none() {
                    manager = Manager::RequestAsync().and_then(|op| op.get()).ok();
                }
                let next = manager
                    .as_ref()
                    .and_then(|m| read(m, cmd).ok())
                    .filter(|t| !t.title.trim().is_empty());
                if let Ok(mut state) = TRACK.lock() {
                    *state = next;
                }
                unsafe {
                    windows_sys::Win32::UI::WindowsAndMessaging::PostMessageW(
                        h,
                        super::MEDIA_READY,
                        0,
                        0,
                    );
                }
            }
            drop(manager);
            unsafe {
                RoUninitialize();
            }
        });
        tx
    });
    let _ = sender.send(command);
}

// Only adjust an unambiguous audio session belonging to the active player.
unsafe fn app_volume(source: &str, cmd: Command) -> Option<(u32, bool)> {
    use windows::{
        core::Interface,
        Win32::{Media::Audio::*, System::Com::*},
    };
    let source = source.to_lowercase();
    let key = source
        .split('!')
        .next()?
        .rsplit(['/', '\\'])
        .next()?
        .trim_end_matches(".exe");
    if key.len() < 3 {
        return None;
    }
    let devices: IMMDeviceEnumerator =
        CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).ok()?;
    let endpoint = devices.GetDefaultAudioEndpoint(eRender, eMultimedia).ok()?;
    let mgr: IAudioSessionManager2 = endpoint.Activate(CLSCTX_ALL, None).ok()?;
    let list = mgr.GetSessionEnumerator().ok()?;
    let mut found = None;
    for i in 0..list.GetCount().ok()? {
        let Ok(session) = list.GetSession(i) else {
            continue;
        };
        let Ok(control) = session.cast::<IAudioSessionControl2>() else {
            continue;
        };
        let Ok(ptr) = control.GetSessionIdentifier() else {
            continue;
        };
        let id = ptr.to_string().unwrap_or_default().to_lowercase();
        CoTaskMemFree(Some(ptr.0.cast()));
        if !id
            .split(['\\', '/', '|', '%', '!'])
            .any(|name| name.trim_end_matches(".exe") == key)
        {
            continue;
        }
        if found.is_some() {
            return None;
        }
        found = session.cast::<ISimpleAudioVolume>().ok();
    }
    let v = found?;
    match cmd {
        Command::Volume(level) => {
            v.SetMasterVolume(level.min(100) as f32 / 100., std::ptr::null())
                .ok()?;
        }
        Command::Mute => {
            v.SetMute(!v.GetMute().ok()?.as_bool(), std::ptr::null())
                .ok()?;
        }
        _ => {}
    }
    Some((
        (v.GetMasterVolume().ok()? * 100.).round() as u32,
        v.GetMute().ok()?.as_bool(),
    ))
}
fn read(manager: &Manager, cmd: Command) -> Result<Track> {
    let session = manager.GetCurrentSession()?;
    let operation = match cmd {
        Command::Previous => session.TrySkipPreviousAsync().ok(),
        Command::Toggle => session.TryTogglePlayPauseAsync().ok(),
        Command::Next => session.TrySkipNextAsync().ok(),
        Command::Seek(ms) => {
            let start = session
                .GetTimelineProperties()
                .and_then(|line| line.StartTime())
                .unwrap_or_default()
                .Duration;
            if session
                .GetPlaybackInfo()?
                .Controls()
                .and_then(|c| c.IsPlaybackPositionEnabled())
                .ok()
                == Some(false)
            {
                None
            } else {
                session
                    .TryChangePlaybackPositionAsync(start.saturating_add(ms.saturating_mul(10000)))
                    .ok()
            }
        }
        _ => None,
    };
    let mut accepted = operation.is_some_and(|op| op.get().unwrap_or(false));
    let info = session.GetPlaybackInfo()?;
    let playing = info.PlaybackStatus()? == Status::Playing;
    let props = session.TryGetMediaPropertiesAsync()?.get()?;
    let title = props.Title()?.to_string_lossy();
    let mut artist = props.Artist().unwrap_or_default().to_string_lossy();
    if artist.trim().is_empty() {
        let album = props.AlbumArtist().unwrap_or_default().to_string_lossy();
        if !matches!(
            album.trim().to_lowercase().as_str(),
            "various artists" | "群星" | "未知歌手" | "unknown artist"
        ) {
            artist = album;
        }
    }
    let previous = current();
    let cover = previous
        .as_ref()
        .filter(|t| t.title == title && t.artist == artist)
        .and_then(|t| t.cover.clone())
        .or_else(|| decode(&props).ok());
    if title.trim().is_empty() {
        return Ok(Track::default());
    }
    let source = session
        .SourceAppUserModelId()
        .unwrap_or_default()
        .to_string_lossy();
    let mut track = Track {
        player: lyrics::Player::from_source(&source),
        volume: unsafe { app_volume(&source, cmd) },
        title,
        artist,
        playing,
        cover,
        ..Default::default()
    };
    track.rate = info
        .PlaybackRate()
        .and_then(|v| v.Value())
        .ok()
        .filter(|v| v.is_finite() && *v > 0.)
        .unwrap_or(1.);
    let mut missing = true;
    if let Ok(line) = session.GetTimelineProperties() {
        let start = line.StartTime().unwrap_or_default().Duration;
        let end = line.EndTime().unwrap_or_default().Duration;
        let pos = line.Position().unwrap_or_default().Duration;
        let stamp = line.LastUpdatedTime().unwrap_or_default().UniversalTime;
        track.duration_ms = end.saturating_sub(start).max(0) / 10_000;
        track.duration = track.duration_ms / 1000;
        track.millis = pos.saturating_sub(start).max(0) / 10_000;
        missing = track.duration_ms == 0 && track.millis == 0;
        if playing && !missing && stamp > 0 {
            let now = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_millis() as i64
                + 11644473600000;
            let age = now - stamp / 10000;
            if (0..86400000).contains(&age) {
                track.millis += (age as f64 * track.rate) as i64;
            }
        }
    }
    if missing {
        let checkpoint = if track.player == lyrics::Player::Kugou {
            lyrics::kugou_progress(&track)
        } else {
            None
        };
        track.fallback(previous.as_ref(), checkpoint);
        if track.player == lyrics::Player::Kugou {
            if let Some(bar) = unsafe { kugou::timeline() } {
                track.duration = bar.duration;
                track.duration_ms = bar.duration * 1000;
                if track.millis.abs_diff(bar.position * 1000) >= 1000
                    || !playing
                    || previous.as_ref().is_some_and(|t| t.pending_seek.is_some())
                {
                    track.millis = bar.position * 1000;
                }
                missing = false;
                if let Command::Seek(ms) = cmd {
                    if !accepted
                        && previous.as_ref().is_some_and(|old| {
                            old.player == track.player
                                && old.title == track.title
                                && old.artist == track.artist
                                && old.duration == bar.duration
                        })
                    {
                        accepted = unsafe { bar.seek(ms) };
                    }
                }
            }
        }
    }
    track.verify_seek(previous.as_ref(), cmd, accepted, missing);
    track.sampled = Some(std::time::Instant::now());
    Ok(track)
}
fn decode(props: &Properties) -> Result<Arc<[u8]>> {
    let stream = props.Thumbnail()?.OpenReadAsync()?.get()?;
    let decoder = BitmapDecoder::CreateAsync(&stream)?.get()?;
    let transform = BitmapTransform::new()?;
    transform.SetScaledWidth(SIDE as u32)?;
    transform.SetScaledHeight(SIDE as u32)?;
    let bytes = decoder
        .GetPixelDataTransformedAsync(
            BitmapPixelFormat::Bgra8,
            BitmapAlphaMode::Ignore,
            &transform,
            ExifOrientationMode::IgnoreExifOrientation,
            ColorManagementMode::DoNotColorManage,
        )?
        .get()?
        .DetachPixelData()?;
    Ok(Arc::from(&bytes[..]))
}

pub fn preview_position(second: i64) {
    assert!(super::settings::smoke());
    let mut state = TRACK.lock().unwrap();
    let song = state.as_mut().unwrap();
    song.millis = second * 1000;
    song.sampled = Some(std::time::Instant::now());
}
pub fn preview(show: bool) {
    assert!(super::settings::smoke());
    *TRACK.lock().unwrap() = show.then(|| Track {
        title: "沿途的风（现场版）".into(),
        volume: Some((56, false)),
        artist: "测试歌手".into(),
        playing: true,
        duration: 200,
        millis: 80000,
        ..Default::default()
    });
}

#[test]
fn seek_requires_position_feedback() {
    use lyrics::Player::*;
    for player in [Qq, Netease, Kuwo, Kugou, Soda, Bodian, Other] {
        let sample = |millis| Track {
            player,
            millis,
            ..Default::default()
        };
        let mut stale = sample(5000);
        stale.verify_seek(None, Command::Seek(60000), true, false);
        assert_eq!(stale.millis, 5000);
        assert!(stale.pending_seek.is_some());
        let mut synced = sample(60100);
        synced.verify_seek(Some(&stale), Command::Refresh, false, false);
        assert!(synced.pending_seek.is_none() && synced.seek_failed.is_none());
        stale.pending_seek.as_mut().unwrap().1 -= std::time::Duration::from_secs(3);
        let mut ignored = sample(5000);
        ignored.verify_seek(Some(&stale), Command::Refresh, false, true);
        assert!(ignored.seek_failed.is_some());
        let mut rewind = sample(10000);
        rewind.verify_seek(Some(&synced), Command::Seek(10000), true, false);
        assert!(rewind.pending_seek.is_none() && rewind.seek_failed.is_none());
        let mut denied = sample(5000);
        denied.verify_seek(None, Command::Seek(60000), false, true);
        assert!(denied.seek_failed.is_some());
    }
}

#[test]
fn missing_timeline_keeps_progress() {
    let mut song = Track {
        player: lyrics::Player::Kugou,
        title: "A".into(),
        playing: true,
        rate: 1.,
        ..Default::default()
    };
    song.fallback(None, Some((40000, 5000)));
    song.duration = 227;
    song.duration_ms = 227550;
    assert_eq!(song.extent_ms(), 227550);
    assert_eq!(song.millis, 45000);
    song.sampled = Some(std::time::Instant::now() - std::time::Duration::from_secs(3));
    let mut paused = song.clone();
    paused.playing = false;
    paused.fallback(Some(&song), Some((40000, 0)));
    assert!(paused.millis >= 48000);
    song.fallback(Some(&paused), None);
    assert_eq!(song.millis, paused.millis);
    song.fallback(Some(&paused), Some((2000, 500)));
    assert_eq!(song.millis, 2500);
    assert_eq!(song.extent_ms(), 227550);
    song.title = "B".into();
    song.duration_ms = 0;
    song.duration = 0;
    song.fallback(Some(&paused), None);
    assert_eq!(song.millis, 0);
    assert_eq!(song.checkpoint, None);
    assert_eq!(song.extent_ms(), 0);
}

#[test]
#[ignore = "requires an interactive Windows media session manager"]
fn system_session_read_only() {
    unsafe {
        crate::SetProcessDpiAwarenessContext(crate::DPI_AWARENESS_CONTEXT_SYSTEM_AWARE);
        RoInitialize(RO_INIT_MULTITHREADED).unwrap();
    }
    {
        let manager = Manager::RequestAsync().unwrap().get().unwrap();
        if manager.GetCurrentSession().is_ok() {
            let track = read(&manager, Command::Refresh).unwrap();
            eprintln!(
                "kugou={}, time={} / {}",
                track.player == lyrics::Player::Kugou,
                track.millis,
                track.duration
            );
            *TRACK.lock().unwrap() = Some(track.clone());
            super::lyrics::check_local(&track);
            std::thread::sleep(std::time::Duration::from_millis(1100));
            super::lyrics::check_local(&read(&manager, Command::Refresh).unwrap());
            eprintln!("media session available, cover={}", track.cover.is_some());
        } else {
            eprintln!("no active media session");
        }
    }
    unsafe {
        RoUninitialize();
    }
}

mod kugou;
