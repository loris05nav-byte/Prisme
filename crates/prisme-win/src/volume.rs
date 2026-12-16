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

/// Règle le volume (0..=1) ; le son coupé est rétabli, comme avec le curseur de Windows.
pub fn set(level: f32) -> Option<()> {
    let ep = endpoint()?;
    unsafe {
        ep.SetMasterVolumeLevelScalar(level.clamp(0.0, 1.0), std::ptr::null()).ok()?;
        ep.SetMute(false, std::ptr::null()).ok()
    }
}

pub fn set_mute(mute: bool) -> Option<()> {
    unsafe { endpoint()?.SetMute(mute, std::ptr::null()).ok() }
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

/// Volume des sessions audio d'une appli (programmes `exes`, chemins complets, casse ignorée) :
/// monte ou baisse de `delta` comme `step`. `None` : l'appli ne joue pas de son.
pub fn app_step(exes: &[String], delta: f32) -> Option<(f32, bool)> {
    use windows::Win32::Media::Audio::{AudioSessionStateExpired, IAudioSessionControl2, IAudioSessionManager2, ISimpleAudioVolume};
    use windows::core::Interface;
    if exes.is_empty() {
        return None;
    }
    unsafe {
        let en: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).ok()?;
        let dev = en.GetDefaultAudioEndpoint(eRender, eMultimedia).ok()?;
        let mgr = dev.Activate::<IAudioSessionManager2>(CLSCTX_ALL, None).ok()?;
        let list = mgr.GetSessionEnumerator().ok()?;
        let mut vols: Vec<ISimpleAudioVolume> = Vec::new();
        for i in 0..list.GetCount().ok()? {
            let Ok(ctl) = list.GetSession(i) else { continue };
            if ctl.GetState().is_ok_and(|s| s == AudioSessionStateExpired) {
                continue;
            }
            let Ok(ctl2) = ctl.cast::<IAudioSessionControl2>() else { continue };
            // pid 0 : sons système, jamais rattachés à une appli.
            let pid = ctl2.GetProcessId().unwrap_or(0);
            if pid == 0 {
                continue;
            }
            let Some(exe) = crate::windows_list::exe_of_pid(pid) else { continue };
            let exe = exe.to_lowercase();
            if exes.iter().any(|e| e.to_lowercase() == exe) {
                if let Ok(v) = ctl.cast::<ISimpleAudioVolume>() {
                    vols.push(v);
                }
            }
        }
        let first = vols.first()?;
        let v = first.GetMasterVolume().ok()?;
        let nv = (((v + delta) * 50.0).round() / 50.0).clamp(0.0, 1.0);
        for s in &vols {
            let _ = s.SetMasterVolume(nv, std::ptr::null());
            if delta > 0.0 {
                let _ = s.SetMute(false, std::ptr::null());
            }
        }
        Some((nv, first.GetMute().ok()?.as_bool()))
    }
}

thread_local! {
    /// Compteur de crête de la sortie par défaut, relu de temps en temps (sortie changée).
    static METER: std::cell::RefCell<Option<(windows::Win32::Media::Audio::Endpoints::IAudioMeterInformation, std::time::Instant)>> = const { std::cell::RefCell::new(None) };
}

/// Niveau de crête (0..=1) de ce que joue la sortie audio par défaut, pour faire battre le halo.
pub fn peak() -> Option<f32> {
    use windows::Win32::Media::Audio::Endpoints::IAudioMeterInformation;
    METER.with(|m| {
        let mut m = m.borrow_mut();
        if m.as_ref().is_none_or(|(_, t)| t.elapsed().as_secs() >= 3) {
            *m = unsafe {
                let en: Option<IMMDeviceEnumerator> = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).ok();
                en.and_then(|en| en.GetDefaultAudioEndpoint(eRender, eMultimedia).ok())
                    .and_then(|dev| dev.Activate::<IAudioMeterInformation>(CLSCTX_ALL, None).ok())
                    .map(|x| (x, std::time::Instant::now()))
            };
        }
        let (meter, _) = m.as_ref()?;
        unsafe { meter.GetPeakValue().ok() }
    })
}

#[cfg(test)]
mod tests {
    /// Joue un son muet dans un PowerShell à part, puis règle le volume de cette seule session.
    #[test]
    #[ignore = "joue un son (muet) sur cette machine"]
    fn app_volume_on_own_session() {
        let wav = std::env::var("PRISME_SILENCE_WAV").expect("PRISME_SILENCE_WAV");
        let ps = r"C:\Windows\System32\WindowsPowerShell\v1.0\powershell.exe";
        let mut child = std::process::Command::new(ps)
            .args(["-NoProfile", "-Command", &format!("(New-Object System.Media.SoundPlayer '{wav}').PlayLooping(); Start-Sleep 8")])
            .spawn()
            .unwrap();
        std::thread::sleep(std::time::Duration::from_millis(2500));
        unsafe {
            let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED);
        }
        // Windows retient le volume de chaque programme : on le remet à 100 % à la fin.
        let down = super::app_step(&[ps.to_string()], -0.2);
        let up = super::app_step(&[ps.to_string()], 0.1);
        let none = super::app_step(&[r"C:\nope\absent.exe".to_string()], 0.1);
        let restored = super::app_step(&[ps.to_string()], 1.0);
        let _ = child.kill();
        println!("down={down:?} up={up:?} none={none:?} restored={restored:?}");
        let (d, u) = (down.unwrap().0, up.unwrap().0);
        assert!((u - d - 0.1).abs() < 0.001);
        assert!(none.is_none());
        assert_eq!(restored.map(|v| v.0), Some(1.0));
        let peak = super::peak();
        println!("peak={peak:?}");
        assert!(peak.is_some_and(|p| (0.0..=1.0).contains(&p)));
    }
}
