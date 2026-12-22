# Prisme - installation en une commande (Windows 10 1803+ / Windows 11, 64 bits).
# Rien a installer au prealable : telecharge les executables de la derniere version publiee,
# verifie leurs empreintes, les installe pour l'utilisateur courant (sans droits admin) et lance le dock.
# Fichier en ASCII volontairement : PowerShell 5.1 lit mal les accents d'un script telecharge.

$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'
[Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12

$repo = 'loris05nav-byte/prisme'
$dest = Join-Path $env:LOCALAPPDATA 'Programs\Prisme'
$cfgDir = Join-Path $env:APPDATA 'Prisme'
$startMenu = Join-Path $env:APPDATA 'Microsoft\Windows\Start Menu\Programs'
$tmp = Join-Path $env:TEMP ('prisme-install-' + [guid]::NewGuid())

Write-Host ''
Write-Host '  Prisme - installation' -ForegroundColor Cyan
Write-Host ''

if (-not [Environment]::Is64BitOperatingSystem) { throw 'Prisme demande Windows 64 bits.' }
if ([Environment]::OSVersion.Version.Build -lt 17134) { throw 'Prisme demande Windows 10 version 1803 ou plus recente.' }

New-Item -ItemType Directory -Force $tmp | Out-Null
try {
    Write-Host '  [1/5] Telechargement de la derniere version...'
    $zip = Join-Path $tmp 'Prisme-windows.zip'
    Invoke-WebRequest "https://github.com/$repo/releases/latest/download/Prisme-windows.zip" -OutFile $zip -UseBasicParsing
    Expand-Archive $zip $tmp -Force
    $src = Join-Path $tmp 'Prisme'

    Write-Host '  [2/5] Verification des empreintes SHA-256...'
    foreach ($line in Get-Content (Join-Path $src 'SHA256SUMS.txt')) {
        if (-not $line.Trim()) { continue }
        $hash, $name = $line.Trim() -split '\s+\*?', 2
        $file = Join-Path $src (Split-Path $name -Leaf)
        if ((Get-FileHash $file -Algorithm SHA256).Hash -ne $hash.ToUpper()) { throw "Fichier corrompu : $name" }
    }

    Write-Host '  [3/5] Installation dans' $dest
    # Une version deja lancee est arretee (son gardien remet la barre Windows en place).
    Get-Process prisme-settings, prisme-dock -ErrorAction SilentlyContinue | Stop-Process -Force
    Start-Sleep -Seconds 2
    Get-Process prisme-dock -ErrorAction SilentlyContinue | Stop-Process -Force
    New-Item -ItemType Directory -Force $dest | Out-Null
    Copy-Item (Join-Path $src '*.exe') $dest -Force
    # Retire la marque "telecharge d'Internet" : pas d'avertissement SmartScreen au lancement.
    Get-ChildItem $dest -Filter *.exe | Unblock-File

    Write-Host '  [4/5] Configuration et raccourcis...'
    $cfg = Join-Path $cfgDir 'config.toml'
    if (-not (Test-Path $cfg)) {
        # Reglages recommandes ; tout le reste prend sa valeur par defaut.
        # Une configuration existante n'est jamais ecrasee.
        New-Item -ItemType Directory -Force $cfgDir | Out-Null
        $preset = @'
schema = 1

[general]
autostart = true
taskbar_mode = "hide"

[appearance]
corner_radius = 0.0

[dock]
full_width = true
align = "left"
margin = 0.0
float_when = "app-open"
float_autohide = true
maximize_apps = false
import_windows_pins = true
'@
        [IO.File]::WriteAllText($cfg, $preset, (New-Object Text.UTF8Encoding $false))
    }
    $shell = New-Object -ComObject WScript.Shell
    foreach ($s in @(@('Prisme', 'prisme-dock.exe'), @('Parametres de Prisme', 'prisme-settings.exe'))) {
        $lnk = $shell.CreateShortcut((Join-Path $startMenu ($s[0] + '.lnk')))
        $lnk.TargetPath = Join-Path $dest $s[1]
        $lnk.WorkingDirectory = $dest
        $lnk.Save()
    }

    Write-Host '  [5/5] Lancement du dock...'
    Start-Process (Join-Path $dest 'prisme-dock.exe')
}
finally {
    Remove-Item $tmp -Recurse -Force -ErrorAction SilentlyContinue
}

Write-Host ''
Write-Host '  Prisme est installe et lance.' -ForegroundColor Green
Write-Host '  - Parametres : bouton engrenage du dock, ou menu Demarrer > "Parametres de Prisme".'
Write-Host '  - Barre Windows de retour en urgence : Ctrl + Alt + Maj + R.'
Write-Host ''
