//! Mesures de ressources du processus (RAM, CPU, threads) et instance unique.

use windows::Win32::{
    Foundation::{CloseHandle, ERROR_ALREADY_EXISTS, FILETIME, GetLastError, HANDLE},
    System::{
        Diagnostics::ToolHelp::{CreateToolhelp32Snapshot, TH32CS_SNAPTHREAD, THREADENTRY32, Thread32First, Thread32Next},
        ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS_EX},
        Threading::{CreateMutexW, GetCurrentProcess, GetProcessTimes, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION},
    },
};

#[derive(Clone, Copy, Debug, Default)]
pub struct Usage {
    /// Mémoire privée (Mo) : ce que le processus a réellement alloué.
    pub private_mb: f32,
    /// Jeu de travail (Mo) : RAM physique occupée, valeur du Gestionnaire des tâches.
    pub working_set_mb: f32,
    /// Temps CPU cumulé (secondes).
    pub cpu_seconds: f64,
    pub threads: u32,
}

fn ft(f: FILETIME) -> f64 {
    (((f.dwHighDateTime as u64) << 32) | f.dwLowDateTime as u64) as f64 / 1e7
}

fn usage_of(h: HANDLE, pid: u32) -> Option<Usage> {
    unsafe {
        let mut m = PROCESS_MEMORY_COUNTERS_EX { cb: size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32, ..Default::default() };
        GetProcessMemoryInfo(h, &mut m as *mut _ as *mut _, m.cb).ok()?;
        let (mut c, mut e, mut k, mut u) = Default::default();
        GetProcessTimes(h, &mut c, &mut e, &mut k, &mut u).ok()?;
        Some(Usage {
            private_mb: m.PrivateUsage as f32 / 1048576.0,
            working_set_mb: m.WorkingSetSize as f32 / 1048576.0,
            cpu_seconds: ft(k) + ft(u),
            threads: thread_count(pid),
        })
    }
}

pub fn current() -> Usage {
    usage_of(unsafe { GetCurrentProcess() }, std::process::id()).unwrap_or_default()
}

/// Mesures d'un autre processus Prisme (compteurs système uniquement, jamais sa mémoire).
pub fn of_pid(pid: u32) -> Option<Usage> {
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let u = usage_of(h, pid);
        let _ = CloseHandle(h);
        u
    }
}

fn thread_count(pid: u32) -> u32 {
    unsafe {
        let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0) else { return 0 };
        let mut e = THREADENTRY32 { dwSize: size_of::<THREADENTRY32>() as u32, ..Default::default() };
        let mut n = 0;
        if Thread32First(snap, &mut e).is_ok() {
            loop {
                if e.th32OwnerProcessID == pid {
                    n += 1;
                }
                if Thread32Next(snap, &mut e).is_err() {
                    break;
                }
            }
        }
        let _ = CloseHandle(snap);
        n
    }
}

/// Nombre de cœurs logiques (pour convertir le temps CPU en pourcentage).
pub fn cpu_count() -> u32 {
    std::thread::available_parallelism().map(|n| n.get() as u32).unwrap_or(1)
}

/// Verrou d'instance unique. `None` si une autre instance tient déjà ce nom.
pub struct SingleInstance(HANDLE);

impl SingleInstance {
    pub fn acquire(name: &str) -> Option<Self> {
        unsafe {
            let h = CreateMutexW(None, true, &crate::util::hstring(name)).ok()?;
            if GetLastError() == ERROR_ALREADY_EXISTS {
                let _ = CloseHandle(h);
                return None;
            }
            Some(Self(h))
        }
    }
}

impl Drop for SingleInstance {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}

/// `true` si le PC fonctionne sur batterie.
pub fn on_battery() -> bool {
    use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
    let mut s = SYSTEM_POWER_STATUS::default();
    unsafe { GetSystemPowerStatus(&mut s).is_ok() && s.ACLineStatus == 0 }
}

/// Identifiants des processus dont l'exécutable porte ce nom (ex. "prisme-dock.exe").
pub fn pids_by_name(name: &str) -> Vec<u32> {
    use windows::Win32::System::Diagnostics::ToolHelp::{PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS};
    let mut out = Vec::new();
    unsafe {
        let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return out };
        let mut e = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        if Process32FirstW(snap, &mut e).is_ok() {
            loop {
                if crate::util::from_wide(&e.szExeFile).eq_ignore_ascii_case(name) {
                    out.push(e.th32ProcessID);
                }
                if Process32NextW(snap, &mut e).is_err() {
                    break;
                }
            }
        }
        let _ = CloseHandle(snap);
    }
    out
}
