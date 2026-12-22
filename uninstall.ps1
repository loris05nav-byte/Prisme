# Prisme - desinstallation en une commande. Remet la barre des taches Windows en place,
# retire le demarrage automatique, les raccourcis, les executables et la configuration.
# Fichier en ASCII volontairement (voir install.ps1).

$ErrorActionPreference = 'Stop'
$dest = Join-Path $env:LOCALAPPDATA 'Programs\Prisme'
$dock = Join-Path $dest 'prisme-dock.exe'
$startMenu = Join-Path $env:APPDATA 'Microsoft\Windows\Start Menu\Programs'

Write-Host ''
Write-Host '  Prisme - desinstallation' -ForegroundColor Cyan

Get-Process prisme-settings, prisme-dock -ErrorAction SilentlyContinue | Stop-Process -Force
Start-Sleep -Seconds 2
Get-Process prisme-dock -ErrorAction SilentlyContinue | Stop-Process -Force
# Restauration explicite de la barre Windows (sans danger si elle n'a pas ete modifiee).
if (Test-Path $dock) { Start-Process $dock -ArgumentList '--restore-taskbar' -Wait }

Remove-ItemProperty 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run' -Name Prisme -ErrorAction SilentlyContinue
Remove-Item 'HKCU:\Software\Classes\.prisme-bureau', 'HKCU:\Software\Classes\Prisme.prisme-bureau' -Recurse -ErrorAction SilentlyContinue
Remove-Item (Join-Path $startMenu 'Prisme.lnk'), (Join-Path $startMenu 'Parametres de Prisme.lnk') -ErrorAction SilentlyContinue
Remove-Item $dest -Recurse -Force -ErrorAction SilentlyContinue
Remove-Item (Join-Path $env:APPDATA 'Prisme'), (Join-Path $env:LOCALAPPDATA 'Prisme') -Recurse -Force -ErrorAction SilentlyContinue

Write-Host '  Prisme est desinstalle, la barre des taches Windows est revenue.' -ForegroundColor Green
Write-Host ''
