//! Média en cours de lecture, via les contrôles multimédia de Windows (ceux du panneau
//! volume) : titre, artiste, pochette, appli source, lecture/pause, suivant/précédent,
//! répétition. Les appels WinRT bloquent : un thread dédié interroge Windows et poste un
//! message à la fenêtre hôte quand l'état change (et ~1 fois/s pendant la lecture, pour la
//! barre de progression).

use crate::icons::IconImage;
use prisme_core::Rgba;
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant};
use windows::Graphics::Imaging::{
    BitmapAlphaMode, BitmapBounds, BitmapDecoder, BitmapInterpolationMode, BitmapPixelFormat, BitmapTransform, ColorManagementMode, ExifOrientationMode,
};
use windows::Media::Control::{
    GlobalSystemMediaTransportControlsSession as Session, GlobalSystemMediaTransportControlsSessionManager as Manager,
    GlobalSystemMediaTransportControlsSessionMediaProperties as Properties, GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status,
};
use windows::Media::MediaPlaybackAutoRepeatMode as Repeat;
use windows::Storage::Streams::IRandomAccessStream;
use windows::Win32::{
    Foundation::{HWND, LPARAM, WPARAM},
    System::{
        Com::{COINIT_MULTITHREADED, CoInitializeEx},
        SystemInformation::GetSystemTimeAsFileTime,
    },
    UI::WindowsAndMessaging::PostMessageW,
};
use windows::core::Interface;

/// Côté de la pochette décodée (pixels).
const COVER_PX: u32 = 160;

#[derive(Clone, Debug)]
pub struct MediaInfo {
    pub title: String,
    pub artist: String,
    /// Appli source : AUMID (« Chrome », « SpotifyAB.SpotifyMusic_…!Spotify ») ou nom
    /// d'exécutable (« Spotify.exe »).
    pub source: String,
    pub playing: bool,
    pub repeat: bool,
    pub can_prev: bool,
    pub can_next: bool,
    /// Position et durée en secondes (durée 0 : inconnue, pas de barre de progression).
    pub position: f64,
    pub duration: f64,
    /// Moment de la mesure de `position`.
    pub at: Instant,
    pub cover: Option<Arc<IconImage>>,
    /// Couleur dominante de la pochette (teinte de la barre).
    pub color: Option<Rgba>,
    /// Change à chaque nouvelle pochette (clé de cache).
    pub cover_id: u64,
}

impl MediaInfo {
    /// Position estimée maintenant (les applis ne la publient pas en continu).
    pub fn position_now(&self) -> f64 {
        let p = if self.playing { self.position + self.at.elapsed().as_secs_f64() } else { self.position };
        if self.duration > 0.0 { p.clamp(0.0, self.duration) } else { p.max(0.0) }
    }

    fn same_display(&self, o: &MediaInfo) -> bool {
        (&self.title, &self.artist, &self.source, self.playing, self.repeat, self.can_prev, self.can_next, self.cover_id, self.duration.round() as i64)
            == (&o.title, &o.artist, &o.source, o.playing, o.repeat, o.can_prev, o.can_next, o.cover_id, o.duration.round() as i64)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Command {
    TogglePlay,
    Next,
    Previous,
    ToggleRepeat,
}

pub struct Media {
    state: Arc<Mutex<Option<MediaInfo>>>,
    tx: mpsc::Sender<Command>,
}

impl Media {
    /// Démarre le thread ; `msg` est posté à `hwnd` à chaque changement.
    pub fn start(hwnd: HWND, msg: u32) -> Self {
        let state = Arc::new(Mutex::new(None));
        let (tx, rx) = mpsc::channel();
        let st = state.clone();
        let h = hwnd.0 as isize;
        let _ = std::thread::Builder::new().name("prisme-media".into()).spawn(move || worker(st, rx, h, msg));
        Media { state, tx }
    }

    pub fn get(&self) -> Option<MediaInfo> {
        self.state.lock().ok()?.clone()
    }

    pub fn send(&self, c: Command) {
        let _ = self.tx.send(c);
    }
}

/// Instant présent en unités WinRT (100 ns depuis 1601), comme `DateTime::UniversalTime`.
fn now_ticks() -> i64 {
    let ft = unsafe { GetSystemTimeAsFileTime() };
    ((ft.dwHighDateTime as i64) << 32) | ft.dwLowDateTime as i64
}

// shortcut: sondage (0,8 s en lecture, 2 s sinon) plutôt que les événements WinRT de session ;
// passer aux événements (MediaPropertiesChanged…) si ce thread pèse sur la batterie.
fn worker(state: Arc<Mutex<Option<MediaInfo>>>, rx: mpsc::Receiver<Command>, hwnd: isize, msg: u32) {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
    let notify = || unsafe {
        let _ = PostMessageW(Some(HWND(hwnd as _)), msg, WPARAM(0), LPARAM(0));
    };
    let mut manager: Option<Manager> = None;
    let mut last: Option<MediaInfo> = None;
    let mut cover_key = String::new();
    let mut cover: Option<Arc<IconImage>> = None;
    let mut cover_id = 0u64;
    // Seconde lecture de la pochette peu après un changement de morceau : certaines applis
    // publient le titre avant l'image.
    let mut recheck_cover = 0u32;
    // Répétition émulée quand l'appli ne la gère pas : retour au début en fin de morceau.
    let mut local_repeat = false;
    let mut local_source = String::new();
    let mut wait = Duration::from_millis(300);
    loop {
        let mut cmds = Vec::new();
        match rx.recv_timeout(wait) {
            Ok(c) => cmds.push(c),
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => return,
        }
        cmds.extend(rx.try_iter());
        if manager.is_none() {
            manager = Manager::RequestAsync().and_then(|op| op.join()).ok();
        }
        let session = manager.as_ref().and_then(|m| m.GetCurrentSession().ok());
        let Some(session) = session else {
            if last.take().is_some() {
                set(&state, None);
                notify();
            }
            wait = Duration::from_secs(2);
            continue;
        };
        for c in cmds {
            let _ = run(&session, c, &mut local_repeat);
        }

        let Ok((mut info, props)) = read(&session) else {
            wait = Duration::from_secs(2);
            continue;
        };
        if info.source != local_source {
            local_source = info.source.clone();
            local_repeat = false;
        }
        let key = format!("{}|{}|{}", info.source, info.title, info.artist);
        if key != cover_key {
            cover_key = key;
            recheck_cover = 2;
            cover = None;
            if let Some(img) = read_cover(&props) {
                cover = Some(Arc::new(img));
            }
            cover_id += 1;
        } else if recheck_cover > 0 {
            recheck_cover -= 1;
            if recheck_cover == 0 {
                if let Some(img) = read_cover(&props) {
                    if cover.as_ref().is_none_or(|c| c.pixels != img.pixels) {
                        cover = Some(Arc::new(img));
                        cover_id += 1;
                    }
                }
            }
        }
        info.color = cover.as_ref().and_then(|c| Rgba::dominant(&c.pixels));
        info.cover = cover.clone();
        info.cover_id = cover_id;
        info.repeat |= local_repeat;

        let remaining = info.duration - info.position_now();
        if local_repeat && info.playing && info.duration > 2.0 && remaining < 1.2 {
            if let Ok(start) = session.GetTimelineProperties().and_then(|t| t.StartTime()) {
                let _ = session.TryChangePlaybackPositionAsync(start.Duration).and_then(|op| op.join());
            }
        }
        wait = if local_repeat && info.playing && info.duration > 0.0 && remaining < 4.0 {
            Duration::from_millis(250)
        } else if info.playing {
            Duration::from_millis(800)
        } else {
            Duration::from_millis(1500)
        };

        let changed = last.as_ref().is_none_or(|l| !l.same_display(&info));
        if changed || info.playing {
            last = Some(info.clone());
            set(&state, Some(info));
            notify();
        }
    }
}

fn set(state: &Mutex<Option<MediaInfo>>, v: Option<MediaInfo>) {
    if let Ok(mut g) = state.lock() {
        *g = v;
    }
}

fn read(s: &Session) -> windows::core::Result<(MediaInfo, Properties)> {
    let props = s.TryGetMediaPropertiesAsync()?.join()?;
    let pb = s.GetPlaybackInfo()?;
    let controls = pb.Controls()?;
    let playing = pb.PlaybackStatus()? == Status::Playing;
    let repeat = pb.AutoRepeatMode().and_then(|r| r.Value()).is_ok_and(|m| m != Repeat::None);
    let (mut position, mut duration) = (0.0, 0.0);
    if let Ok(tl) = s.GetTimelineProperties() {
        let start = tl.StartTime().map(|t| t.Duration).unwrap_or(0);
        let end = tl.EndTime().map(|t| t.Duration).unwrap_or(0);
        let pos = tl.Position().map(|t| t.Duration).unwrap_or(0);
        duration = (end - start) as f64 / 1e7;
        position = (pos - start) as f64 / 1e7;
        let updated = tl.LastUpdatedTime().map(|t| t.UniversalTime).unwrap_or(0);
        if playing && updated > 0 {
            position += ((now_ticks() - updated).max(0)) as f64 / 1e7;
        }
        if duration > 0.0 {
            position = position.clamp(0.0, duration);
        }
    }
    let info = MediaInfo {
        title: props.Title()?.to_string_lossy(),
        artist: props.Artist()?.to_string_lossy(),
        source: s.SourceAppUserModelId()?.to_string_lossy(),
        playing,
        repeat,
        can_prev: controls.IsPreviousEnabled().unwrap_or(true),
        can_next: controls.IsNextEnabled().unwrap_or(true),
        position,
        duration,
        at: Instant::now(),
        cover: None,
        color: None,
        cover_id: 0,
    };
    Ok((info, props))
}

fn run(s: &Session, c: Command, local_repeat: &mut bool) -> windows::core::Result<()> {
    match c {
        Command::TogglePlay => {
            s.TryTogglePlayPauseAsync()?.join()?;
        }
        Command::Next => {
            s.TrySkipNextAsync()?.join()?;
        }
        Command::Previous => {
            s.TrySkipPreviousAsync()?.join()?;
        }
        Command::ToggleRepeat => {
            let pb = s.GetPlaybackInfo()?;
            let native = pb.Controls()?.IsRepeatEnabled().unwrap_or(false);
            let on = pb.AutoRepeatMode().and_then(|r| r.Value()).is_ok_and(|m| m != Repeat::None);
            if *local_repeat {
                *local_repeat = false;
            } else if native {
                let done = s.TryChangeAutoRepeatModeAsync(if on { Repeat::None } else { Repeat::Track })?.join()?;
                if !done && !on {
                    *local_repeat = true;
                }
            } else {
                *local_repeat = true;
            }
        }
    }
    Ok(())
}

/// Pochette recadrée en carré `COVER_PX`, en BGRA prémultiplié.
fn read_cover(props: &Properties) -> Option<IconImage> {
    let stream: IRandomAccessStream = props.Thumbnail().ok()?.OpenReadAsync().ok()?.join().ok()?.cast().ok()?;
    let dec = BitmapDecoder::CreateAsync(&stream).ok()?.join().ok()?;
    let (w, h) = (dec.PixelWidth().ok()?, dec.PixelHeight().ok()?);
    if w == 0 || h == 0 {
        return None;
    }
    let n = COVER_PX;
    let k = n as f64 / w.min(h) as f64;
    let (sw, sh) = (((w as f64 * k).round() as u32).max(n), ((h as f64 * k).round() as u32).max(n));
    let t = BitmapTransform::new().ok()?;
    t.SetScaledWidth(sw).ok()?;
    t.SetScaledHeight(sh).ok()?;
    t.SetInterpolationMode(BitmapInterpolationMode::Fant).ok()?;
    t.SetBounds(BitmapBounds { X: (sw - n) / 2, Y: (sh - n) / 2, Width: n, Height: n }).ok()?;
    let data = dec
        .GetPixelDataTransformedAsync(BitmapPixelFormat::Bgra8, BitmapAlphaMode::Premultiplied, &t, ExifOrientationMode::RespectExifOrientation, ColorManagementMode::ColorManageToSRgb)
        .ok()?
        .join()
        .ok()?;
    let pixels = data.DetachPixelData().ok()?.to_vec();
    (pixels.len() == (n * n * 4) as usize).then_some(IconImage { width: n, height: n, pixels })
}
