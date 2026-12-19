use std::{
    sync::mpsc::{self, Receiver, SyncSender},
    thread,
    time::Duration,
};
use windows::{
    Media::Control::{
        GlobalSystemMediaTransportControlsSessionManager as Manager,
        GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status,
    },
    UI::Notifications::{
        KnownNotificationBindings,
        Management::{
            UserNotificationListener as Listener, UserNotificationListenerAccessStatus as Access,
        },
        NotificationKinds,
    },
};
use windows_sys::Win32::System::Com::*;

#[derive(Default, Clone, Debug, PartialEq)]
pub struct Track {
    pub title: String,
    pub artist: String,
    pub playing: bool,
    pub cover: Option<std::sync::Arc<tiny_skia::Pixmap>>,
    pub elapsed: u64,
    pub duration: u64,
    pub source: String,
    id: String,
}
pub enum Control {
    Previous,
    Toggle,
    Next,
    Observe(bool, bool),
}
pub struct Update {
    pub track: Track,
    pub toast: Option<String>,
}

fn cover(
    data: &windows::Media::Control::GlobalSystemMediaTransportControlsSessionMediaProperties,
) -> Option<tiny_skia::Pixmap> {
    use windows::Graphics::Imaging::*;
    let stream = data.Thumbnail().ok()?.OpenReadAsync().ok()?.join().ok()?;
    if stream.Size().ok()? > 8 * 1024 * 1024 {
        return None;
    }
    let decoder = BitmapDecoder::CreateAsync(&stream).ok()?.join().ok()?;
    let (w, h) = (decoder.PixelWidth().ok()?, decoder.PixelHeight().ok()?);
    if w == 0 || h == 0 || u64::from(w) * u64::from(h) > 16_000_000 {
        return None;
    }
    let min = w.min(h);
    let (sw, sh) = (w * 96 / min, h * 96 / min);
    if sw.max(sh) > 768 {
        return None;
    }
    let t = BitmapTransform::new().ok()?;
    t.SetScaledWidth(sw).ok()?;
    t.SetScaledHeight(sh).ok()?;
    t.SetBounds(BitmapBounds {
        X: (sw - 96) / 2,
        Y: (sh - 96) / 2,
        Width: 96,
        Height: 96,
    })
    .ok()?;
    let pixels = decoder
        .GetPixelDataTransformedAsync(
            BitmapPixelFormat::Rgba8,
            BitmapAlphaMode::Premultiplied,
            &t,
            ExifOrientationMode::IgnoreExifOrientation,
            ColorManagementMode::DoNotColorManage,
        )
        .ok()?
        .join()
        .ok()?
        .DetachPixelData()
        .ok()?;
    let mut image = tiny_skia::Pixmap::new(96, 96)?;
    if pixels.len() != image.data().len() {
        return None;
    }
    image.data_mut().copy_from_slice(&pixels);
    Some(image)
}
fn track(m: &Manager, old: &Track) -> windows::core::Result<Track> {
    let s = m.GetCurrentSession()?;
    let playing = s.GetPlaybackInfo()?.PlaybackStatus()? == Status::Playing;
    let data = s.TryGetMediaPropertiesAsync()?.join()?;
    let title = data.Title()?.to_string_lossy();
    let artist = data.Artist()?.to_string_lossy();
    let app_id = s.SourceAppUserModelId().unwrap_or_default();
    let id = app_id.to_string_lossy();
    let source = if old.id == id {
        old.source.clone()
    } else {
        windows::ApplicationModel::AppInfo::GetFromAppUserModelId(&app_id)
            .and_then(|a| a.DisplayInfo()?.DisplayName())
            .map(|s| s.to_string_lossy())
            .unwrap_or_default()
    };
    let cover = if old.title == title && old.artist == artist && old.id == id {
        old.cover.clone()
    } else {
        cover(&data).map(std::sync::Arc::new)
    };
    let timeline = s.GetTimelineProperties().ok();
    let elapsed = timeline
        .as_ref()
        .and_then(|t| t.Position().ok())
        .map_or(0, |p| p.Duration.max(0) as u64 / 10000000);
    let duration = timeline
        .as_ref()
        .and_then(|t| t.EndTime().ok())
        .map_or(0, |p| p.Duration.max(0) as u64 / 10000000);
    Ok(Track {
        title,
        artist,
        id,
        source,
        cover,
        elapsed,
        duration,
        playing,
    })
}
fn control(m: &Manager, cmd: Control) -> windows::core::Result<()> {
    let session = m.GetCurrentSession()?;
    match cmd {
        Control::Previous => session.TrySkipPreviousAsync()?,
        Control::Toggle => session.TryTogglePlayPauseAsync()?,
        Control::Next => session.TrySkipNextAsync()?,
        Control::Observe(..) => return Ok(()),
    }
    .join()?;
    Ok(())
}
// Never request a permission or enable a Windows setting in the background.
fn toast(last: &mut Option<i64>) -> Option<String> {
    let listener = Listener::Current().ok()?;
    if listener.GetAccessStatus().ok()? != Access::Allowed {
        return None;
    }
    let items = listener
        .GetNotificationsAsync(NotificationKinds::Toast)
        .ok()?
        .join()
        .ok()?;
    let old = last.unwrap_or_default();
    let mut latest = None;
    let mut stamp = old;
    for i in 0..items.Size().ok()? {
        let item = items.GetAt(i).ok()?;
        let t = item.CreationTime().ok()?.UniversalTime;
        if t > stamp {
            stamp = t;
            latest = Some(item)
        }
    }
    last.replace(stamp)?;
    let binding = latest?
        .Notification()
        .ok()?
        .Visual()
        .ok()?
        .GetBinding(&KnownNotificationBindings::ToastGeneric().ok()?)
        .ok()?;
    let text = binding.GetTextElements().ok()?.GetAt(0).ok()?.Text().ok()?;
    Some(text.to_string_lossy().chars().take(120).collect())
}
pub fn start() -> (SyncSender<Control>, Receiver<Update>) {
    let (tx, rx) = mpsc::sync_channel(8);
    let (send, receive) = mpsc::sync_channel(3);
    thread::spawn(move || {
        unsafe {
            CoInitializeEx(std::ptr::null(), COINIT_MULTITHREADED as u32);
        }
        let mut manager = None;
        let mut previous = Track::default();
        let mut last = None;
        let (mut enabled, mut notifications) = (false, false);
        let mut count = 0u32;
        loop {
            match rx.recv_timeout(Duration::from_millis(1500)) {
                Err(mpsc::RecvTimeoutError::Disconnected) => break,
                Ok(Control::Observe(on, n)) => {
                    enabled = on;
                    notifications = n;
                    last = None;
                    count = 0;
                }
                Ok(cmd) => {
                    if let Some(m) = &manager {
                        let _ = control(m, cmd);
                    }
                }
                _ => {}
            }
            if !enabled {
                continue;
            }
            if manager.is_none() && count.is_multiple_of(20) {
                manager = Manager::RequestAsync().and_then(|r| r.join()).ok()
            }
            let track = manager
                .as_ref()
                .and_then(|m| track(m, &previous).ok())
                .unwrap_or_default();
            previous = track.clone();
            if count.is_multiple_of(80) && track.title.is_empty() {
                manager = None
            }
            let toast = if notifications && (last.is_some() || count.is_multiple_of(40)) {
                toast(&mut last)
            } else {
                None
            };
            count = count.wrapping_add(1);
            if send.send(Update { track, toast }).is_err() {
                break;
            }
        }
        drop(manager);
        unsafe { CoUninitialize() }
    });
    (tx, receive)
}
