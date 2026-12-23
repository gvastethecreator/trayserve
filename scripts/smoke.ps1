# Runs the real exe against a throwaway project and checks: single instance per id, two ids side by
# side, the icon coming back after a TaskbarCreated sent only to our window, start/stop/restart from
# the menu commands, that closing the icon leaves the server running and opening it again can
# still stop it, that Stop also ends a server started elsewhere, and an icon with two servers.
# Needs dist\ built and node.
# It puts an icon in the tray for a few seconds; it never moves the mouse or opens a window.
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot
$work = Join-Path $root '.scratch\smoke'
Remove-Item $work -Recurse -Force -ErrorAction SilentlyContinue
$tray = Join-Path $work 'proj\tray'; New-Item -ItemType Directory -Force "$tray\.bin" | Out-Null
Copy-Item "$root\dist\trayserve.exe" "$tray\.bin\"; Copy-Item "$root\template\icon.ico" $tray
$node = (Get-Command node).Source
$js = Join-Path $work 'server.cjs'
"require('http').createServer((q,r)=>r.end('ok')).listen(+process.argv[3],'127.0.0.1')" | Set-Content $js
function Free-Port { $l = [Net.Sockets.TcpListener]::new('127.0.0.1', 0); $l.Start(); $p = $l.LocalEndpoint.Port; $l.Stop(); $p }
$p1 = Free-Port; $p2 = Free-Port; $p3 = Free-Port; $p4 = Free-Port; $p5 = Free-Port
# Like npm: a .cmd that starts the real server, in a folder with a space.
$cmdfile = Join-Path (New-Item -ItemType Directory -Force (Join-Path $work 'my tools')) 'serve.cmd'
"@`"$node`" `"$js`" --tag=smoke %1" | Set-Content $cmdfile

Add-Type @'
using System; using System.Runtime.InteropServices;
public static class W {
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern IntPtr FindWindow(string c, string t);
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern uint RegisterWindowMessage(string s);
  [DllImport("user32.dll")] public static extern bool PostMessage(IntPtr h, uint m, IntPtr w, IntPtr l);
  [StructLayout(LayoutKind.Sequential)] public struct RECT { public int l, t, r, b; }
  [StructLayout(LayoutKind.Sequential)] public struct ID { public uint cb; public IntPtr h; public uint id; public Guid g; }
  [DllImport("shell32.dll")] public static extern int Shell_NotifyIconGetRect(ref ID i, out RECT r);
  [StructLayout(LayoutKind.Sequential, CharSet=CharSet.Unicode)] public struct NID { public uint cb; public IntPtr h; public uint id, flags, cbk; public IntPtr icon;
    [MarshalAs(UnmanagedType.ByValTStr, SizeConst=128)] public string tip; public uint st, stm;
    [MarshalAs(UnmanagedType.ByValTStr, SizeConst=256)] public string info; public uint ver;
    [MarshalAs(UnmanagedType.ByValTStr, SizeConst=64)] public string title; public uint iflags; public Guid g; public IntPtr bi; }
  [DllImport("shell32.dll", CharSet=CharSet.Unicode)] public static extern bool Shell_NotifyIcon(uint m, ref NID d);
  public static bool HasIcon(IntPtr h) { var i = new ID(); i.cb = (uint)Marshal.SizeOf(typeof(ID)); i.h = h; i.id = 1; RECT r; return Shell_NotifyIconGetRect(ref i, out r) == 0; }
  public static void Drop(IntPtr h) { var d = new NID(); d.cb = (uint)Marshal.SizeOf(typeof(NID)); d.h = h; d.id = 1; Shell_NotifyIcon(2, ref d); }
}
'@
$fails = 0
function Check($ok, $what) { if ($ok) { "ok   $what" } else { "FAIL $what"; $script:fails++ } }
function Until($sb, $sec = 15) { $end = (Get-Date).AddSeconds($sec); while ((Get-Date) -lt $end) { if (& $sb) { return $true }; Start-Sleep -Milliseconds 150 }; $false }
function Win($id) { [W]::FindWindow('trayserve', $id) }
# Not Get-NetTCPConnection: on a busy machine one call can take longer than a whole step may.
function Listening($p) { [Net.NetworkInformation.IPGlobalProperties]::GetIPGlobalProperties().GetActiveTcpListeners().Port -contains $p }
function Cfg($name, $text) { $f = Join-Path $tray $name; $text | Set-Content $f; $f }
$exe = "$tray\.bin\trayserve.exe"

# 0. --check: no icon, no dialog; the exit code says what is wrong.
function Probe($f) { $p = Start-Process $exe "--check `"$f`"" -Wait -PassThru; $p.ExitCode }
$bad = Cfg 'bad.toml' "url = 'http://127.0.0.1:$p1/'`nicon = 'missing.ico'"
$a = Cfg 'a.toml' "url = 'http://127.0.0.1:$p1/'`nicon = 'icon.ico'"
Check (((Probe $a) -eq 0) -and ((Probe $bad) -eq 1) -and ((Probe "$tray\icon.ico") -eq 0) -and ((Probe $js) -eq 1)) '--check accepts a good config and icon, rejects bad ones'

# 1. Two lines are enough; a second copy with the same id exits; another id runs beside it.
$b = Cfg 'b.toml' "url = 'http://127.0.0.1:$p2/'`nicon = 'icon.ico'"
function Show($f) { Start-Process $exe "`"$f`"" -PassThru }
$pa = Show $a; $pa2 = Show $a; $pb = Show $b
Check (Until { ((Win "127.0.0.1-$p1") -ne 0) -and ((Win "127.0.0.1-$p2") -ne 0) }) 'two ids show two windows'
Start-Sleep 1
Check ($pa2.HasExited -and -not $pa.HasExited -and -not $pb.HasExited) 'second copy with the same id exited, the other two run'
Check ((Probe $a) -eq 2) '--check says that the icon already runs'

# 2. Explorer-restart message sent only to our window brings the icon back.
$h = Win "127.0.0.1-$p1"
Check (Until { [W]::HasIcon($h) }) 'icon is in the tray'
[W]::Drop($h); $gone = -not [W]::HasIcon($h)
[W]::PostMessage($h, [W]::RegisterWindowMessage('TaskbarCreated'), [IntPtr]::Zero, [IntPtr]::Zero) | Out-Null
Check ($gone -and (Until { [W]::HasIcon($h) })) 'icon removed, then restored by TaskbarCreated'

# 3. Menu commands (Start 2, Restart 3, Stop 4, Quit 5, Show when Windows starts 7) against a server the icon starts itself.
function CfgC($port) { Cfg 'c.toml' "url = 'http://127.0.0.1:$port/'`nicon = 'icon.ico'`nid = 'smoke-c'`ninterval = 5`nnotify = false`ncwd = '$work'`nstart = ['$cmdfile', '$port']`nautostart = true" }
$c = CfgC $p2
# Quit, not kill: the icon of a killed program stays in the tray until the mouse passes over it.
function Quit($p, $id) { [W]::PostMessage((Win $id), 0x111, [IntPtr]5, [IntPtr]::Zero) | Out-Null; Until { $p.HasExited } | Out-Null }
Quit $pb "127.0.0.1-$p2"; Quit $pa "127.0.0.1-$p1"
$pc = Show $c
Check (Until { Listening $p2 } 20) 'autostart brought the server up'
$hc = Win 'smoke-c'
$cmd = { param($id) [W]::PostMessage($hc, 0x111, [IntPtr]$id, [IntPtr]::Zero) | Out-Null }
& $cmd 4; Check (Until { -not (Listening $p2) }) 'Stop stopped the server it started'
& $cmd 2; Check (Until { Listening $p2 } 20) 'Start brought it back'
& $cmd 3; Start-Sleep 1; Check (Until { Listening $p2 } 20) 'Restart left it running'
CfgC $p3 | Out-Null; & $cmd 3
Check ((Until { Listening $p3 } 20) -and -not (Listening $p2)) 'an edited tray.toml applies without closing the icon'
[W]::Drop($hc); Check (Until { [W]::HasIcon($hc) } 20) 'an icon missing from the tray comes back at the next check'
$server = (Get-NetTCPConnection -State Listen -LocalPort $p3).OwningProcess
& $cmd 2; Start-Sleep 2; Check ((Get-NetTCPConnection -State Listen -LocalPort $p3).OwningProcess -eq $server) 'Start leaves a running server alone'
$run = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run'
function AtLogon { [bool](Get-ItemProperty $run -Name 'trayserve:smoke-c' -ErrorAction SilentlyContinue) }
& $cmd 7; Check (Until { AtLogon } 5) 'Show when Windows starts adds the entry'
& $cmd 7; Check (Until { -not (AtLogon) } 5) 'unchecking it removes the entry'
& $cmd 5; Check (Until { $pc.HasExited }) 'Quit closed the icon'
Check (Listening $p3) 'closing the icon left the server running'
$pc = Show $c; Check (Until { (Win 'smoke-c') -ne 0 }) 'the icon opened again'; $hc = Win 'smoke-c'
& $cmd 4; Check (Until { -not (Listening $p3) }) 'Stop still knows the server it started before'
# A server started in a terminal: Stop ends it too.
$term = Start-Process $node "`"$js`" x $p3" -WindowStyle Hidden -PassThru
Check (Until { Listening $p3 }) 'a server started elsewhere is up'
& $cmd 4; Check ((Until { -not (Listening $p3) }) -and (Until { $term.HasExited })) 'Stop ended the server started elsewhere'
Quit $pc 'smoke-c'

# 4. Two servers in one icon: Stop all, Start all, then one server by its own ids (16 + 4 x index + 0 Open, 1 Start, 2 Restart, 3 Stop).
$d = Cfg 'd.toml' "icon = 'icon.ico'`nid = 'smoke-d'`ninterval = 5`nnotify = false`n[web]`nurl = 'http://127.0.0.1:$p4/'`ncwd = '$work'`nstart = ['$cmdfile', '$p4']`nautostart = true`n[api]`nurl = 'http://127.0.0.1:$p5/'`ncwd = '$work'`nstart = ['$cmdfile', '$p5']`nautostart = true"
Check ((Probe $d) -eq 0) '--check accepts two servers'
$pd = Show $d
Check (Until { (Listening $p4) -and (Listening $p5) } 20) 'autostart brought both servers up'
$hc = Win 'smoke-d'
& $cmd 4; Check (Until { -not (Listening $p4) -and -not (Listening $p5) }) 'Stop all stopped both'
& $cmd 2; Check (Until { (Listening $p4) -and (Listening $p5) } 20) 'Start all started both'
& $cmd 23; Check ((Until { -not (Listening $p5) }) -and (Listening $p4)) 'Stop of api left web running'
& $cmd 21; Check (Until { Listening $p5 } 20) 'Start of api brought it back'
& $cmd 4; Until { -not (Listening $p4) -and -not (Listening $p5) } | Out-Null
Quit $pd 'smoke-d'

# 5. With Windows: a project that is gone is silent.
$gone = Start-Process $exe "--startup `"$tray\gone.toml`"" -PassThru
Check ($gone.WaitForExit(5000) -and $gone.ExitCode -eq 0) '--startup without its file exits without a word'

# cleanup: nothing may stay running
Remove-ItemProperty $run -Name 'trayserve:smoke-c' -ErrorAction SilentlyContinue
foreach ($p in @($pa, $pb, $pc, $pd, $term, $gone)) { if (-not $p.HasExited) { Stop-Process -Id $p.Id -Force } }
Get-NetTCPConnection -State Listen -LocalPort $p2, $p3, $p4, $p5 -ErrorAction SilentlyContinue | ForEach-Object { Stop-Process -Id $_.OwningProcess -Force }
Check (-not (Get-Process trayserve -ErrorAction SilentlyContinue | Where-Object { $_.Path -like "$work*" })) 'no tray process left'
if ($fails) { throw "$fails check(s) failed" } else { 'all good' }
