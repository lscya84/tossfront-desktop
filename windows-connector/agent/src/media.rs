//! 지금 재생 중인 곡 / Now playing (Windows media session).
use toss_proto::msg::Media;

/// 곡 정보와 곡 구분 키. 키가 바뀔 때만 앨범 아트를 읽는다.
/// Track info plus a key; album art is read only when the key changes.
pub struct Polled {
    pub media: Media,
    pub key: String,
}

/// 재생 세션이 없으면 None / None when no media session exists.
#[cfg(windows)]
pub fn poll(last_key: &str) -> Option<Polled> {
    use base64::Engine;
    use windows::Media::Control::{
        GlobalSystemMediaTransportControlsSessionManager as Manager, GlobalSystemMediaTransportControlsSessionPlaybackStatus as Playback,
    };

    let mgr = Manager::RequestAsync().ok()?.get().ok()?;
    let session = mgr.GetCurrentSession().ok()?;
    let props = session.TryGetMediaPropertiesAsync().ok()?.get().ok()?;
    let title = props.Title().map(|h| h.to_string()).unwrap_or_default();
    let artist = props.Artist().map(|h| h.to_string()).unwrap_or_default();
    let playing = session.GetPlaybackInfo().and_then(|i| i.PlaybackStatus()).map(|s| s == Playback::Playing).unwrap_or(false);
    let key = format!("{title}\u{1f}{artist}");
    let art = if key != last_key {
        thumbnail(&props).map(|(mime, bytes)| toss_proto::msg::Art { mime, data: base64::engine::general_purpose::STANDARD.encode(bytes) })
    } else {
        None
    };
    Some(Polled { media: Media { playing, title, artist, art }, key })
}

#[cfg(windows)]
fn thumbnail(props: &windows::Media::Control::GlobalSystemMediaTransportControlsSessionMediaProperties) -> Option<(String, Vec<u8>)> {
    use windows::core::Interface;
    use windows::Storage::Streams::{DataReader, IInputStream};

    const MAX_ART: u64 = 300 * 1024;
    let stream = props.Thumbnail().ok()?.OpenReadAsync().ok()?.get().ok()?;
    let size = stream.Size().ok()?;
    if size == 0 || size > MAX_ART {
        return None;
    }
    let mime = stream.ContentType().map(|h| h.to_string()).unwrap_or_else(|_| "image/png".into());
    let input: IInputStream = stream.cast().ok()?;
    let reader = DataReader::CreateDataReader(&input).ok()?;
    reader.LoadAsync(size as u32).ok()?.get().ok()?;
    let mut buf = vec![0u8; size as usize];
    reader.ReadBytes(&mut buf).ok()?;
    Some((mime, buf))
}

#[cfg(not(windows))]
pub fn poll(_last_key: &str) -> Option<Polled> {
    None
}
