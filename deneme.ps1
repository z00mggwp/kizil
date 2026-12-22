$ErrorActionPreference = 'Continue'
New-Item -ItemType Directory -Force sonuc | Out-Null
try { Set-DisplayResolution -Width 1440 -Height 900 -Force } catch { "cozunurluk: $_" }
Add-Type -AssemblyName System.Windows.Forms, System.Drawing
Add-Type @"
using System; using System.Runtime.InteropServices;
public class W {
 [DllImport("user32.dll")] public static extern bool SetCursorPos(int x,int y);
 [DllImport("user32.dll")] public static extern void mouse_event(uint f,uint x,uint y,uint d,IntPtr e);
 [DllImport("user32.dll")] public static extern bool MoveWindow(IntPtr h,int x,int y,int w,int g,bool r);
 [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h);
 [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
}
"@
[W]::SetProcessDPIAware() | Out-Null
$env:KIZIL_DATA = "$env:TEMP\kizil-deneme"
New-Item -ItemType Directory -Force $env:KIZIL_DATA | Out-Null
$log = "sonuc\kayit.txt"
function Yaz($t) { "$([DateTime]::Now.ToString('HH:mm:ss')) $t" | Tee-Object -Append $log }
function Goruntu($n) {
  $b = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds
  $i = New-Object System.Drawing.Bitmap $b.Width, $b.Height
  $g = [System.Drawing.Graphics]::FromImage($i); $g.CopyFromScreen($b.Location, [System.Drawing.Point]::Empty, $b.Size)
  $e = [System.Drawing.Imaging.ImageCodecInfo]::GetImageEncoders() | Where-Object MimeType -eq 'image/jpeg'
  $p = New-Object System.Drawing.Imaging.EncoderParameters 1; $p.Param[0] = New-Object System.Drawing.Imaging.EncoderParameter ([System.Drawing.Imaging.Encoder]::Quality), 80L
  $i.Save("$pwd\sonuc\$n.jpg", $e, $p); $g.Dispose(); $i.Dispose()
}
function Tik($x, $y) { [W]::SetCursorPos($x, $y) | Out-Null; Start-Sleep -m 200; [W]::mouse_event(2,0,0,0,0); Start-Sleep -m 60; [W]::mouse_event(4,0,0,0,0); Start-Sleep -m 700 }
function Tus($t) { [System.Windows.Forms.SendKeys]::SendWait($t); Start-Sleep -m 400 }
function Git($u, $s) { Tik 500 95; Tus '^a'; Tus $u; Tus '{ENTER}'; Start-Sleep $s }
function Bellek($n) {
  $k = Get-Process kizil-motor -ErrorAction SilentlyContinue; $w = Get-Process msedgewebview2 -ErrorAction SilentlyContinue
  Yaz ("{0}: kizil {1:n0} MB (ozel {2:n0}), webview {3} surec {4:n0} MB (ozel {5:n0})" -f $n, ($k.WorkingSet64/1MB), ($k.PrivateMemorySize64/1MB), @($w).Count, (($w | Measure-Object WorkingSet64 -Sum).Sum/1MB), (($w | Measure-Object PrivateMemorySize64 -Sum).Sum/1MB))
}
$p = Start-Process motor\target\dene\kizil-motor.exe -PassThru
Start-Sleep 5
$p.Refresh(); Yaz "pencere $($p.MainWindowHandle) basligi $($p.MainWindowTitle)"
[W]::MoveWindow($p.MainWindowHandle, 0, 0, 1300, 860, $true) | Out-Null; [W]::SetForegroundWindow($p.MainWindowHandle) | Out-Null
Start-Sleep 2; Goruntu '01-baslangic'; Bellek 'baslangic'
. .\adimlar.ps1
Bellek 'son'
$p.Refresh(); Yaz "calisiyor=$(-not $p.HasExited)"
$p.CloseMainWindow() | Out-Null; Start-Sleep 4; $p.Refresh(); Yaz "kapandi=$($p.HasExited) kod=$($p.ExitCode)"
Copy-Item "$env:KIZIL_DATA\kizil.json", "$env:KIZIL_DATA\hata.txt" sonuc -ErrorAction SilentlyContinue
Get-ChildItem "$env:KIZIL_DATA\web" -ErrorAction SilentlyContinue | Out-String | Add-Content $log
Get-WinEvent -FilterHashtable @{LogName='Application'; ProviderName='Application Error'} -MaxEvents 5 -ErrorAction SilentlyContinue | Format-List | Out-String | Add-Content $log
