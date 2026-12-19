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
    pub position: i64,
    pub millis: i64,
    pub sampled: Option<std::time::Instant>,
    pub rate: f64,
    pub duration: i64,
    pub cover: Option<Arc<[u8]>>,
}
impl Track {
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
static SENDER: OnceLock<mpsc::SyncSender<Command>> = OnceLock::new();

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
    let sender = SENDER.get_or_init(|| {
        let (tx, rx) = mpsc::sync_channel(3);
        std::thread::spawn(move || {
            if unsafe { RoInitialize(RO_INIT_MULTITHREADED) }.is_err() {
                return;
            }
            let mut manager = None;
            for cmd in rx {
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
    let _ = sender.try_send(command);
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
            let start = session.GetTimelineProperties()?.StartTime()?.Duration;
            session
                .TryChangePlaybackPositionAsync(start.saturating_add(ms.saturating_mul(10000)))
                .ok()
        }
        _ => None,
    };
    if let Some(op) = operation {
        let _ = op.get();
    }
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
    let cover = current()
        .filter(|t| t.title == title && t.artist == artist)
        .and_then(|t| t.cover)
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
    if let Ok(line) = session.GetTimelineProperties() {
        let start = line.StartTime().unwrap_or_default().Duration;
        let end = line.EndTime().unwrap_or_default().Duration;
        let mut pos = line.Position().unwrap_or_default().Duration;
        track.rate = info.PlaybackRate().and_then(|v| v.Value()).unwrap_or(1.);
        if playing {
            if let Ok(stamp) = line.LastUpdatedTime() {
                let now = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap_or_default()
                    .as_millis() as i64
                    * 10000
                    + 116444736000000000;
                let elapsed = now.saturating_sub(stamp.UniversalTime);
                if (0..864000000000).contains(&elapsed) {
                    pos = pos.saturating_add(
                        (elapsed as f64
                            * info.PlaybackRate().and_then(|v| v.Value()).unwrap_or(1.0))
                            as i64,
                    );
                }
            }
        }
        track.duration = end.saturating_sub(start).max(0) / 10000000;
        track.millis = (pos.saturating_sub(start) / 10000).max(0);
        track.sampled = Some(std::time::Instant::now());
        track.position = (track.millis / 1000).min(track.duration);
    }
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
    song.position = second;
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
        position: 80,
        millis: 80000,
        ..Default::default()
    });
}

#[test]
#[ignore = "requires an interactive Windows media session manager"]
fn system_session_read_only() {
    unsafe {
        RoInitialize(RO_INIT_MULTITHREADED).unwrap();
    }
    {
        let manager = Manager::RequestAsync().unwrap().get().unwrap();
        if manager.GetCurrentSession().is_ok() {
            let track = read(&manager, Command::Refresh).unwrap();
            assert!(track.position <= track.duration);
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
