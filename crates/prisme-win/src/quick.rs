//! État et réglages du panneau rapide : réseau, Wi-Fi, Bluetooth, mode avion, batterie,
//! luminosité, volume. Les appels WinRT bloquent : un thread dédié lit l'état et applique les
//! réglages, puis poste un message à la fenêtre hôte quand quelque chose a changé.

use std::sync::{Arc, Mutex, mpsc};
use std::time::Duration;
use windows::Devices::{
    Bluetooth::{BluetoothConnectionStatus, BluetoothDevice, BluetoothLEDevice},
    Enumeration::DeviceInformation,
    Radios::{Radio, RadioAccessStatus, RadioKind, RadioState},
};
use windows::Networking::Connectivity::NetworkInformation;
use windows::Win32::{
    Foundation::{CloseHandle, HANDLE, HWND, LPARAM, WPARAM},
    Storage::FileSystem::{CreateFileW, FILE_FLAGS_AND_ATTRIBUTES, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING},
    System::{
        Com::{COINIT_MULTITHREADED, CoInitializeEx},
        IO::DeviceIoControl,
        Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS},
    },
    UI::WindowsAndMessaging::PostMessageW,
};
use windows::core::w;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Net {
    #[default]
    None,
    Wired,
    /// Barres de signal (0..=5).
    Wifi(u8),
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Status {
    pub net: Net,
    /// Nom du réseau utilisé.
    pub network: String,
    /// `None` : pas d'adaptateur.
    pub wifi: Option<bool>,
    pub bluetooth: Option<bool>,
    /// Appareils Bluetooth connectés.
    pub devices: Vec<String>,
    /// Charge (0..=100) ; `None` : pas de batterie.
    pub battery: Option<u8>,
    pub plugged: bool,
    /// Écran intégré (0..=100) ; `None` : luminosité non réglable.
    pub brightness: Option<u8>,
    /// Volume (0..=100) et son coupé.
    pub volume: Option<(u8, bool)>,
    /// Sous-titres instantanés ouverts.
    pub captions: bool,
}

impl Status {
    /// Toutes les radios sont éteintes.
    pub fn airplane(&self) -> bool {
        (self.wifi.is_some() || self.bluetooth.is_some()) && self.wifi != Some(true) && self.bluetooth != Some(true)
    }
}

#[derive(Clone, Copy, Debug)]
pub enum Command {
    /// Panneau ouvert (lecture complète, chaque seconde) ou fermé.
    Watch(bool),
    /// Relit tout de suite réseau, batterie et volume.
    Refresh,
    Wifi(bool),
    Bluetooth(bool),
    Airplane(bool),
    Brightness(u8),
}

#[derive(Clone)]
pub struct Quick {
    state: Arc<Mutex<Status>>,
    tx: mpsc::Sender<Command>,
}

impl Quick {
    pub fn start(host: HWND, msg: u32) -> Self {
        let state = Arc::new(Mutex::new(Status::default()));
        let (tx, rx) = mpsc::channel();
        let (shared, host) = (state.clone(), host.0 as isize);
        std::thread::spawn(move || worker(shared, rx, host, msg));
        Quick { state, tx }
    }

    pub fn get(&self) -> Status {
        self.state.lock().map(|s| s.clone()).unwrap_or_default()
    }

    pub fn send(&self, c: Command) {
        let _ = self.tx.send(c);
    }
}

// shortcut: sondage (3 s, 1 s panneau ouvert) plutôt que les événements de chaque service ;
// passer aux événements si ce thread pèse sur la batterie.
fn worker(state: Arc<Mutex<Status>>, rx: mpsc::Receiver<Command>, host: isize, msg: u32) {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
    let mut last = Status::default();
    let mut full = true;
    let mut watch = false;
    // Radios allumées avant le mode avion, à rallumer ensuite.
    let mut before = Vec::new();
    loop {
        let now = read(&last, full || watch);
        full = false;
        if now != last {
            last = now;
            if let Ok(mut s) = state.lock() {
                *s = last.clone();
            }
            unsafe {
                let _ = PostMessageW(Some(HWND(host as *mut _)), msg, WPARAM(0), LPARAM(0));
            }
        }
        let first = match rx.recv_timeout(Duration::from_secs(if watch { 1 } else { 3 })) {
            Ok(c) => Some(c),
            Err(mpsc::RecvTimeoutError::Timeout) => None,
            Err(mpsc::RecvTimeoutError::Disconnected) => return,
        };
        // Curseur de luminosité : seule la dernière valeur en attente compte.
        let mut level = None;
        for c in first.into_iter().chain(rx.try_iter()) {
            full |= !matches!(c, Command::Refresh);
            match c {
                Command::Refresh => {}
                Command::Watch(on) => watch = on,
                Command::Wifi(on) => switch(&[RadioKind::WiFi], on),
                Command::Bluetooth(on) => switch(&[RadioKind::Bluetooth], on),
                Command::Airplane(true) => {
                    before = radios().iter().filter(|r| r.1).map(|r| r.0).collect();
                    switch(&[RadioKind::WiFi, RadioKind::Bluetooth, RadioKind::MobileBroadband], false);
                }
                Command::Airplane(false) if before.is_empty() => switch(&[RadioKind::WiFi, RadioKind::Bluetooth], true),
                Command::Airplane(false) => switch(&std::mem::take(&mut before), true),
                Command::Brightness(v) => level = Some(v),
            }
        }
        if let Some(v) = level {
            set_brightness(v);
        }
    }
}

/// Radios du PC : type, allumée.
fn radios() -> Vec<(RadioKind, bool)> {
    let list = Radio::GetRadiosAsync().and_then(|op| op.join());
    list.map(|l| l.into_iter().filter_map(|r| Some((r.Kind().ok()?, r.State().ok()? == RadioState::On))).collect()).unwrap_or_default()
}

fn switch(kinds: &[RadioKind], on: bool) {
    let Ok(list) = Radio::GetRadiosAsync().and_then(|op| op.join()) else { return };
    for r in list {
        if !r.Kind().is_ok_and(|k| kinds.contains(&k)) {
            continue;
        }
        let done = r.SetStateAsync(if on { RadioState::On } else { RadioState::Off }).and_then(|op| op.join());
        if !matches!(done, Ok(RadioAccessStatus::Allowed)) {
            crate::paths::log(&format!("radio non modifiée : {done:?}"));
        }
    }
}

/// `full` : radios, appareils et luminosité compris (sinon repris de `last`).
fn read(last: &Status, full: bool) -> Status {
    let mut s = last.clone();
    (s.net, s.network) = network().unwrap_or_default();
    let mut p = SYSTEM_POWER_STATUS::default();
    if unsafe { GetSystemPowerStatus(&mut p) }.is_ok() {
        // 128 : pas de batterie ; 255 : inconnu.
        s.battery = (p.BatteryFlag & 128 == 0 && p.BatteryLifePercent <= 100).then_some(p.BatteryLifePercent);
        s.plugged = p.ACLineStatus == 1;
    }
    s.volume = crate::volume::get().map(|(v, m)| ((v * 100.0).round() as u8, m));
    if full {
        let r = radios();
        let state = |k| r.iter().find(|x| x.0 == k).map(|x| x.1);
        s.wifi = state(RadioKind::WiFi);
        s.bluetooth = state(RadioKind::Bluetooth);
        s.devices = if s.bluetooth == Some(true) { devices().unwrap_or_default() } else { Vec::new() };
        s.brightness = brightness().map(|b| b.1);
        s.captions = !crate::process::pids_by_name("LiveCaptions.exe").is_empty();
    }
    s
}

fn network() -> windows::core::Result<(Net, String)> {
    let p = NetworkInformation::GetInternetConnectionProfile()?;
    let net = if p.IsWlanConnectionProfile()? { Net::Wifi(p.GetSignalBars().and_then(|b| b.Value()).unwrap_or(5)) } else { Net::Wired };
    Ok((net, p.ProfileName()?.to_string()))
}

fn devices() -> windows::core::Result<Vec<String>> {
    let mut out: Vec<String> = Vec::new();
    for q in [
        BluetoothDevice::GetDeviceSelectorFromConnectionStatus(BluetoothConnectionStatus::Connected)?,
        BluetoothLEDevice::GetDeviceSelectorFromConnectionStatus(BluetoothConnectionStatus::Connected)?,
    ] {
        for d in DeviceInformation::FindAllAsyncAqsFilter(&q)?.join()? {
            let name = d.Name()?.to_string();
            if !name.is_empty() && !out.contains(&name) {
                out.push(name);
            }
        }
    }
    Ok(out)
}

const QUERY_BRIGHTNESS: u32 = 0x0023_0498;
const SET_BRIGHTNESS: u32 = 0x0023_049C;

/// Écran intégré, par l'interface de rétroéclairage de Windows.
fn lcd<R>(f: impl FnOnce(HANDLE) -> Option<R>) -> Option<R> {
    unsafe {
        let h = CreateFileW(w!(r"\\.\LCD"), 0, FILE_SHARE_READ | FILE_SHARE_WRITE, None, OPEN_EXISTING, FILE_FLAGS_AND_ATTRIBUTES(0), None).ok()?;
        let r = f(h);
        let _ = CloseHandle(h);
        r
    }
}

/// Alimentation utilisée (1 secteur, 2 batterie) et niveau.
fn brightness() -> Option<(u8, u8)> {
    lcd(|h| {
        let mut b = [0u8; 3];
        let mut n = 0;
        unsafe { DeviceIoControl(h, QUERY_BRIGHTNESS, None, 0, Some(b.as_mut_ptr().cast()), 3, Some(&mut n), None).ok()? };
        (n == 3).then(|| (b[0], if b[0] == 2 { b[2] } else { b[1] }))
    })
}

fn set_brightness(v: u8) {
    let v = v.min(100);
    // 3 : secteur et batterie.
    let b = [3u8, v, v];
    let mut n = 0;
    lcd(|h| unsafe { DeviceIoControl(h, SET_BRIGHTNESS, Some(b.as_ptr().cast()), 3, None, 0, Some(&mut n), None).ok() });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn airplane_needs_every_radio_off() {
        let s = |wifi, bluetooth| Status { wifi, bluetooth, ..Default::default() }.airplane();
        assert!(s(Some(false), Some(false)) && s(Some(false), None));
        assert!(!s(Some(true), Some(false)) && !s(Some(false), Some(true)) && !s(None, None));
    }

    /// Lit l'état, et remet la luminosité et les radios déjà allumées à leur valeur actuelle.
    #[test]
    #[ignore = "lit le matériel de cette machine"]
    fn reads_this_machine() {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        }
        println!("{:?}", read(&Status::default(), true));
        for (k, on) in radios() {
            if on {
                switch(&[k], true);
            }
        }
        if let Some((_, v)) = brightness() {
            set_brightness(v + 3);
            std::thread::sleep(Duration::from_millis(300));
            let changed = brightness();
            set_brightness(v);
            std::thread::sleep(Duration::from_millis(300));
            println!("{v} -> {changed:?} -> {:?}", brightness());
        }
    }
}
