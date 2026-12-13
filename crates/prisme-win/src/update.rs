//! Mise à jour : un PowerShell caché compare la dernière version publiée sur GitHub à la
//! version en cours et, si elle est plus récente, lance la commande d'installation (elle
//! remplace les exécutables et relance le dock ; les réglages sont conservés).

use std::os::windows::process::CommandExt;
use std::process::{Command, Stdio};

pub const INSTALL_CMD: &str = "irm https://raw.githubusercontent.com/loris05nav-byte/prisme/main/install.ps1 | iex";

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// Vrai pour la copie posée par `install.ps1` (pas une version portable ou de développement).
pub fn is_installed() -> bool {
    let dir = std::env::var_os("LOCALAPPDATA").map(|d| std::path::PathBuf::from(d).join("Programs").join("Prisme"));
    let exe = std::env::current_exe().ok().and_then(|e| e.parent().map(|p| p.to_path_buf()));
    matches!((dir, exe), (Some(a), Some(b)) if a.to_string_lossy().eq_ignore_ascii_case(&b.to_string_lossy()))
}

/// Vérifie et installe en silence. `current` : version en cours (« 0.1.4 »).
pub fn auto_update(current: &str) -> std::io::Result<()> {
    // `maj.txt` retient la version installée : si ses exécutables s'annoncent plus anciens
    // que son étiquette, on ne la réinstalle pas en boucle.
    let script = format!(
        "$ErrorActionPreference = 'Stop'
$log = Join-Path $env:LOCALAPPDATA 'Prisme\\prisme.log'
$done = Join-Path $env:LOCALAPPDATA 'Prisme\\maj.txt'
try {{
  [Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12
  $tag = (Invoke-RestMethod 'https://api.github.com/repos/loris05nav-byte/Prisme/releases/latest').tag_name
  if ([version]$tag.TrimStart('v') -le [version]'{current}') {{ exit }}
  if ((Test-Path $done) -and ((Get-Content $done) -eq $tag)) {{ exit }}
  if (Get-Process prisme-settings -ErrorAction SilentlyContinue) {{ exit }}
  Add-Content $log ('mise a jour automatique vers ' + $tag) -Encoding utf8
  {INSTALL_CMD}
  Set-Content $done $tag
}} catch {{ Add-Content $log ('mise a jour automatique impossible : ' + $_) -Encoding utf8 }}"
    );
    Command::new("powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-Command", &script])
        .creation_flags(CREATE_NO_WINDOW)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map(|_| ())
}
