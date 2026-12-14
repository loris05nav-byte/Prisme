//! Volume général de l'appareil de sortie par défaut (Core Audio, sans droits particuliers).

use windows::Win32::{
    Media::Audio::{Endpoints::IAudioEndpointVolume, IMMDeviceEnumerator, MMDeviceEnumerator, eMultimedia, eRender},
    System::Com::{CLSCTX_ALL, CoCreateInstance},
};

fn endpoint() -> Option<IAudioEndpointVolume> {
    unsafe {
        let en: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).ok()?;
        let dev = en.GetDefaultAudioEndpoint(eRender, eMultimedia).ok()?;
        dev.Activate::<IAudioEndpointVolume>(CLSCTX_ALL, None).ok()
    }
}

/// Volume (0..=1) et coupure du son.
pub fn get() -> Option<(f32, bool)> {
    let ep = endpoint()?;
    unsafe { Some((ep.GetMasterVolumeLevelScalar().ok()?, ep.GetMute().ok()?.as_bool())) }
}

/// Monte ou baisse le volume de `delta` (pas de 2 %, comme les touches de volume de Windows).
/// Monter rétablit le son s'il était coupé. Renvoie le nouvel état.
pub fn step(delta: f32) -> Option<(f32, bool)> {
    let ep = endpoint()?;
    unsafe {
        let v = ep.GetMasterVolumeLevelScalar().ok()?;
        let nv = (((v + delta) * 50.0).round() / 50.0).clamp(0.0, 1.0);
        ep.SetMasterVolumeLevelScalar(nv, std::ptr::null()).ok()?;
        let mut muted = ep.GetMute().ok()?.as_bool();
        if delta > 0.0 && muted {
            ep.SetMute(false, std::ptr::null()).ok()?;
            muted = false;
        }
        Some((nv, muted))
    }
}
