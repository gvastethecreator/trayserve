# tray/get.ps1: for projects without npm. Downloads trayserve.exe once, checks its SHA256 and shows
# the icon of the tray.toml next to this script. Run it again any time.
#   powershell -ExecutionPolicy Bypass -File tray\get.ps1 [-Autostart on|off] [-Source <path or address>]
param(
  [string]$Source = 'https://github.com/gvastethecreator/trayserve/releases/download/v0.1.2/trayserve.exe',
  [ValidateSet('on', 'off')][string]$Autostart
)
$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'
$Version = '0.1.2'
$Sha256 = '4a0880e7d6264c50dbe2fe799f413d9601127ff0add982620d13883ad415961f'

# One copy per version, shared by all your projects.
$dir = Join-Path $env:LOCALAPPDATA "trayserve\$Version"
$exe = Join-Path $dir 'trayserve.exe'
if (-not (Test-Path $exe) -or (Get-FileHash $exe -Algorithm SHA256).Hash -ne $Sha256) {
  New-Item -ItemType Directory -Force $dir | Out-Null
  $tmp = Join-Path $dir "$PID.tmp"
  if ($Source -match '^https?://') { Invoke-WebRequest $Source -OutFile $tmp -UseBasicParsing } else { Copy-Item -LiteralPath $Source $tmp }
  if ((Get-FileHash $tmp -Algorithm SHA256).Hash -ne $Sha256) { Remove-Item $tmp; throw 'The SHA256 does not match: nothing was installed.' }
  Move-Item $tmp $exe -Force
}

$config = Join-Path $PSScriptRoot 'tray.toml'
if ($Autostart) {
  $p = Start-Process $exe "--autostart $Autostart `"$config`"" -Wait -PassThru
  if ($p.ExitCode) { throw 'The start-with-Windows entry could not be changed.' }
  "trayserve: start with Windows is $Autostart"
} else {
  Start-Process $exe "`"$config`"" -WorkingDirectory $dir
  'trayserve: icon shown next to the clock (Windows 11 hides new icons behind the ^ arrow)'
}
