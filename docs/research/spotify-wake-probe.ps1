# Throwaway probe: can Waves search Spotify while Spotify is minimized, by waking it
# invisibly (see-through + off-screen, no activation), searching, then minimizing it again?
# Touches only Spotify's window and its search box. Never plays anything.
# Run:     powershell -NoProfile -ExecutionPolicy Bypass -File spotify-wake-probe.ps1
# Options: -Term "daft punk"   -Repair  (puts Spotify back to normal if anything got stuck)
param([string]$Term = "daft punk", [switch]$Repair)
Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes
Add-Type @"
using System; using System.Runtime.InteropServices;
public static class W {
  [StructLayout(LayoutKind.Sequential)] public struct POINT { public int X, Y; }
  [StructLayout(LayoutKind.Sequential)] public struct RECT { public int L, T, R, B; }
  [StructLayout(LayoutKind.Sequential)] public struct WP { public int len, flags, show; public POINT min, max; public RECT normal; }
  [DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr h, int c);
  [DllImport("user32.dll")] public static extern bool IsIconic(IntPtr h);
  [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h);
  [DllImport("user32.dll")] public static extern int GetWindowLong(IntPtr h, int i);
  [DllImport("user32.dll")] public static extern int SetWindowLong(IntPtr h, int i, int v);
  [DllImport("user32.dll")] public static extern bool SetLayeredWindowAttributes(IntPtr h, uint key, byte a, uint f);
  [DllImport("user32.dll")] public static extern bool GetWindowPlacement(IntPtr h, ref WP p);
  [DllImport("user32.dll")] public static extern bool SetWindowPlacement(IntPtr h, ref WP p);
  [DllImport("user32.dll")] public static extern bool SetWindowPos(IntPtr h, IntPtr after, int x, int y, int cx, int cy, uint f);
  [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
  [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h);
  [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
}
"@
$GWL_EXSTYLE = -20; $WS_EX_LAYERED = 0x80000; $LWA_ALPHA = 2
$A = [System.Windows.Automation.AutomationElement]; $T = [System.Windows.Automation.TreeScope]
$PC = [System.Windows.Automation.PropertyCondition]; $CT = [System.Windows.Automation.ControlType]

$p = Get-Process Spotify -ErrorAction SilentlyContinue | Where-Object { $_.MainWindowHandle -ne 0 } | Select-Object -First 1
if (-not $p) { "RESULT: Spotify window not found. Open Spotify and run again."; exit 1 }
$h = $p.MainWindowHandle; $spid = [uint32]$p.Id

if ($Repair) {
  $ex = [W]::GetWindowLong($h, $GWL_EXSTYLE)
  [void][W]::SetLayeredWindowAttributes($h, 0, 255, $LWA_ALPHA)
  [void][W]::SetWindowLong($h, $GWL_EXSTYLE, ($ex -band (-bnot $WS_EX_LAYERED)))
  [void][W]::ShowWindow($h, 9); "Repaired: Spotify is visible and restored."; exit 0
}

function FgOwner { $f = [W]::GetForegroundWindow(); $id = [uint32]0; [void][W]::GetWindowThreadProcessId($f, [ref]$id); return @($f, $id) }
$before = (FgOwner)[0]
$script:stolen = 0; $script:stolenMs = 0
function Guard { # same idea as Waves: if Spotify grabs focus, hand it straight back
  $fg = FgOwner
  if ($fg[1] -eq $spid -and $before -ne [IntPtr]::Zero) { $script:stolen++; [void][W]::SetForegroundWindow($before) }
}

function SearchBox {
  $boxes = $A::FromHandle($h).FindAll($T::Descendants, (New-Object $PC($A::ControlTypeProperty, $CT::ComboBox)))
  foreach ($b in $boxes) { if ($b.Current.Name -match 'what do you want') { return $b } }
  if ($boxes.Count -eq 1) { return $boxes[0] }; return $null
}

function TrySearch($label, $term, $limitMs) {
  $sw = [Diagnostics.Stopwatch]::StartNew()
  $box = $null
  while (-not $box -and $sw.ElapsedMilliseconds -lt $limitMs) { $box = SearchBox; Guard; if (-not $box) { Start-Sleep -Milliseconds 50 } }
  if (-not $box) { "[$label] search box not found after $($sw.ElapsedMilliseconds) ms"; return $false }
  $boxMs = $sw.ElapsedMilliseconds
  try { $box.GetCurrentPattern([System.Windows.Automation.ValuePattern]::Pattern).SetValue($term) }
  catch { "[$label] typing failed: $($_.Exception.Message)"; return $false }
  $cond = New-Object System.Windows.Automation.AndCondition(
    (New-Object $PC($A::NameProperty, "Search for $term | Spotify")),
    (New-Object $PC($A::ControlTypeProperty, $CT::Group)))
  $page = $null
  while (-not $page -and $sw.ElapsedMilliseconds -lt $limitMs) {
    Guard; $page = $A::FromHandle($h).FindFirst($T::Descendants, $cond); if (-not $page) { Start-Sleep -Milliseconds 25 }
  }
  if (-not $page) { "[$label] NO results within $limitMs ms (box found at $boxMs ms)"; return $false }
  $links = $page.FindAll($T::Descendants, (New-Object $PC($A::ControlTypeProperty, $CT::Hyperlink)))
  "[$label] results page in $($sw.ElapsedMilliseconds) ms (box at $boxMs ms), $($links.Count) links"
  return $true
}

$wasMin = [W]::IsIconic($h)
$wp = New-Object W+WP; $wp.len = [Runtime.InteropServices.Marshal]::SizeOf($wp); [void][W]::GetWindowPlacement($h, [ref]$wp)
function Placement($show) { $c = New-Object W+WP; $c.len = $wp.len; $c.min = $wp.min; $c.max = $wp.max; $c.normal = $wp.normal; $c.show = $show; return $c }
$exOrig = [W]::GetWindowLong($h, $GWL_EXSTYLE)
"Spotify $($p.MainModule.FileVersionInfo.FileVersion), minimized at start: $wasMin, visible: $([W]::IsWindowVisible($h))"

try {
  if (-not $wasMin) { [void][W]::ShowWindow($h, 7); Start-Sleep -Milliseconds 1500 }  # SW_SHOWMINNOACTIVE
  # 1) Plain minimized: expected to fail (matches the earlier test).
  [void](TrySearch "1 minimized" "$Term" 3000)

  # 2) Wake invisibly: see-through, parked off-screen, shown without activating.
  for ($i = 1; $i -le 3; $i++) {
    $script:stolen = 0
    $sw = [Diagnostics.Stopwatch]::StartNew()
    [void][W]::SetWindowLong($h, $GWL_EXSTYLE, ($exOrig -bor $WS_EX_LAYERED))
    [void][W]::SetLayeredWindowAttributes($h, 0, 0, $LWA_ALPHA)
    # Windows pulls a placement back on-screen, so restore first (still see-through), then park it.
    $park = Placement 4                                                          # SW_SHOWNOACTIVATE
    [void][W]::SetWindowPlacement($h, [ref]$park)
    [void][W]::SetWindowPos($h, [IntPtr]::Zero, -30000, 100, 0, 0, 0x15)              # NOSIZE|NOZORDER|NOACTIVATE
    $ok = TrySearch "2.$i invisible wake" "$Term $i" 5000
    $styleKept = ([W]::GetWindowLong($h, $GWL_EXSTYLE) -band $WS_EX_LAYERED) -ne 0
    # Back to minimized, then undo the see-through style while it's minimized.
    $back = Placement 7; [void][W]::SetWindowPlacement($h, [ref]$back)
    [void][W]::SetLayeredWindowAttributes($h, 0, 255, $LWA_ALPHA); [void][W]::SetWindowLong($h, $GWL_EXSTYLE, $exOrig)
    "    total round trip $($sw.ElapsedMilliseconds) ms, Spotify took focus $($script:stolen) time(s), see-through style kept by Spotify: $styleKept"
    Start-Sleep -Milliseconds 1500
  }
} finally {
  [void][W]::SetLayeredWindowAttributes($h, 0, 255, $LWA_ALPHA); [void][W]::SetWindowLong($h, $GWL_EXSTYLE, $exOrig)
  $end = $(if ($wasMin) { Placement 7 } else { $wp }); [void][W]::SetWindowPlacement($h, [ref]$end)
}
"Spotify put back (minimized: $([W]::IsIconic($h))). DONE"
"Did you see Spotify flash on screen or in the taskbar at any point? Tell Claude."
