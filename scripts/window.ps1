# Helpers that drive Seekling's window with messages, never with the real mouse or keyboard.
Add-Type -AssemblyName System.Drawing
Add-Type -Namespace Sf -Name Ui -MemberDefinition @'
[StructLayout(LayoutKind.Sequential)] public struct Rect { public int L, T, R, B; }
[DllImport("user32", CharSet = CharSet.Unicode)] public static extern IntPtr SendMessageW(IntPtr h, uint m, IntPtr w, IntPtr l);
[DllImport("user32", CharSet = CharSet.Unicode, EntryPoint = "SendMessageW")] public static extern IntPtr ReadText(IntPtr h, uint m, IntPtr w, System.Text.StringBuilder l);
[DllImport("user32", CharSet = CharSet.Unicode, EntryPoint = "SendMessageW")] public static extern IntPtr SendText(IntPtr h, uint m, IntPtr w, string l);
[DllImport("user32")] public static extern bool PostMessageW(IntPtr h, uint m, IntPtr w, IntPtr l);
[DllImport("user32")] public static extern IntPtr GetDlgItem(IntPtr h, int id);
[DllImport("user32")] public static extern bool GetWindowRect(IntPtr h, out Rect r);
[DllImport("user32")] public static extern bool PrintWindow(IntPtr h, IntPtr dc, uint how);
[DllImport("user32")] public static extern bool SetWindowPos(IntPtr h, IntPtr after, int x, int y, int w, int hh, uint flags);
[DllImport("user32")] public static extern bool UpdateWindow(IntPtr h);
[DllImport("user32")] public static extern int GetWindowLongW(IntPtr h, int i);
// Whether the window is switched on. IsWindowVisible says no for every window on a window station without a screen.
static bool Shown(IntPtr h) { return (GetWindowLongW(h, -16) & 0x10000000) != 0; }
[DllImport("user32")] static extern bool AttachThreadInput(uint a, uint b, bool on);
[DllImport("user32")] static extern bool GetKeyboardState(byte[] b);
[DllImport("user32")] static extern bool SetKeyboardState(byte[] b);
[DllImport("kernel32")] static extern uint GetCurrentThreadId();
// Attaching and detaching both reset the keys, so the two threads stay together while a key is held.
public static void Hold(IntPtr h, int key, bool down) {
    uint p, t = GetWindowThreadProcessId(h, out p), me = GetCurrentThreadId();
    if (down && !AttachThreadInput(me, t, true)) throw new System.InvalidOperationException("cannot share the keys");
    var b = new byte[256]; GetKeyboardState(b); b[key] = (byte)(down ? 0x80 : 0); SetKeyboardState(b);
    if (!down) AttachThreadInput(me, t, false);
}
public delegate bool Each(IntPtr h, IntPtr l);
[DllImport("user32")] public static extern bool EnumWindows(Each f, IntPtr l);
[DllImport("user32")] public static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
[DllImport("user32", CharSet = CharSet.Unicode)] public static extern int GetClassNameW(IntPtr h, System.Text.StringBuilder s, int n);
// The question or message box a program has open.
public static IntPtr Box(uint pid) {
    IntPtr found = IntPtr.Zero;
    EnumWindows((h, l) => {
        uint p; GetWindowThreadProcessId(h, out p);
        var s = new System.Text.StringBuilder(64); GetClassNameW(h, s, 64);
        if (p == pid && s.ToString() == "#32770" && Shown(h)) { found = h; return false; }
        return true;
    }, IntPtr.Zero);
    return found;
}
// The menu a program has open.
public static IntPtr Menu(uint pid) {
    IntPtr found = IntPtr.Zero;
    EnumWindows((h, l) => {
        uint p; GetWindowThreadProcessId(h, out p);
        var s = new System.Text.StringBuilder(64); GetClassNameW(h, s, 64);
        if (p == pid && s.ToString() == "#32768" && Shown(h)) { found = h; return false; }
        return true;
    }, IntPtr.Zero);
    return found;
}
public static IntPtr Find(uint pid) {
    IntPtr found = IntPtr.Zero;
    EnumWindows((h, l) => {
        uint p; GetWindowThreadProcessId(h, out p);
        var s = new System.Text.StringBuilder(64); GetClassNameW(h, s, 64);
        if (p == pid && s.ToString().StartsWith("Seekling-") && Shown(h)) { found = h; return false; }
        return true;
    }, IntPtr.Zero);
    return found;
}
'@

# Gives a folder a drive letter, and makes it look like a small drive without a change journal: this user is
# denied the one right on it that opening the journal asks for. Only the folder is touched, no administrator
# rights are needed, and the letter goes with Remove-TestDrive, or at the latest when the user logs off.
function New-TestDrive([string]$Folder) {
    $used = [IO.Directory]::GetLogicalDrives() | ForEach-Object { $_[0] }
    $letter = [char[]]'QPONMLKJIHG' | Where-Object { $_ -notin $used } | Select-Object -First 1
    if (-not $letter) { throw 'no free drive letter' }
    $acl = Get-Acl $Folder
    $me = [Security.Principal.WindowsIdentity]::GetCurrent().User
    $acl.AddAccessRule([Security.AccessControl.FileSystemAccessRule]::new($me, 'ExecuteFile', 'Deny'))
    Set-Acl $Folder $acl
    subst "${letter}:" $Folder
    if ($LASTEXITCODE -ne 0) { throw "no drive ${letter}: for $Folder" }
    "${letter}:"
}
function Remove-TestDrive([string]$Drive) { subst $Drive /D }

# Starts the app on a data folder and waits for its window. Returns the process, window and controls.
function Start-App([string]$Exe, [string]$Data) {
    $clock = [Diagnostics.Stopwatch]::StartNew()
    $p = Start-Process $Exe -ArgumentList '--data', "`"$Data`"" -PassThru
    do {
        if ($p.HasExited) { throw "the app exited with code $($p.ExitCode)" }
        if ($clock.Elapsed.TotalSeconds -gt 10) { $p.Kill(); throw 'no window after 10 seconds' }
        Start-Sleep -Milliseconds 2
        $h = [Sf.Ui]::Find($p.Id)
    } while ($h -eq [IntPtr]::Zero)
    [pscustomobject]@{ Process = $p; Window = $h; Edit = [Sf.Ui]::GetDlgItem($h, 1); List = [Sf.Ui]::GetDlgItem($h, 2); WindowMs = $clock.Elapsed.TotalMilliseconds; Clock = $clock }
}
function Get-Rows($App) { [long][Sf.Ui]::SendMessageW($App.List, 0x1004, 0, 0) }
# The status bar: 4 is its left end, 5 its right one.
function Get-Status($App, [int]$End) {
    $s = [Text.StringBuilder]::new(512)
    [void][Sf.Ui]::ReadText([Sf.Ui]::GetDlgItem($App.Window, $End), 0x0D, 512, $s)
    "$s"
}
# Waits until no drive is being indexed.
function Wait-Idle($App, [int]$Seconds = 120) {
    $c = [Diagnostics.Stopwatch]::StartNew()
    while ((Get-Status $App 5) -notmatch 'files indexed$') {
        if ($c.Elapsed.TotalSeconds -gt $Seconds) { throw "still busy: $(Get-Status $App 5)" }
        Start-Sleep -Milliseconds 50
    }
}
# Presses a key in the list, as if Shift or Ctrl were held if $With says so (0x10, 0x11). The state belongs to the
# app's own input queue, so nobody else's keyboard notices.
function Send-Key($App, [int]$Key, [int]$With = 0) {
    if ($With) { [Sf.Ui]::Hold($App.Window, $With, $true) }
    try {
        [void][Sf.Ui]::PostMessageW($App.List, 0x100, $Key, 0)
        Start-Sleep -Milliseconds 150
    } finally { if ($With) { [Sf.Ui]::Hold($App.Window, $With, $false) } }
}
# The question the app has open, with its text. If none comes, says what the list was like, because a key may have found nothing selected.
function Wait-Box($App, [int]$Seconds = 15) {
    $c = [Diagnostics.Stopwatch]::StartNew()
    while (($box = [Sf.Ui]::Box($App.Process.Id)) -eq [IntPtr]::Zero) {
        if ($c.Elapsed.TotalSeconds -gt $Seconds) {
            throw "the app did not show a box in $Seconds s: $([Sf.Ui]::SendMessageW($App.List, 0x1032, 0, 0)) of $(Get-Rows $App) rows are selected, and it says '$(Get-Status $App 4)' and '$(Get-Status $App 5)'"
        }
        Start-Sleep -Milliseconds 20
    }
    $box
}
# Takes an entry of the open menu, counted from 1, as the arrow keys and Enter do. Separators don't count.
function Select-Entry($App, [int]$Entry) {
    $c = [Diagnostics.Stopwatch]::StartNew()
    while (($menu = [Sf.Ui]::Menu($App.Process.Id)) -eq [IntPtr]::Zero) {
        if ($c.Elapsed.TotalSeconds -gt 5) { throw 'the app did not show a menu' }
        Start-Sleep -Milliseconds 20
    }
    # The window is there a moment before it takes keys.
    Start-Sleep -Milliseconds 100
    foreach ($i in 1..$Entry) { [void][Sf.Ui]::PostMessageW($menu, 0x100, 0x28, 0) }
    [void][Sf.Ui]::PostMessageW($menu, 0x100, 0x0D, 0)
    while ([Sf.Ui]::Menu($App.Process.Id) -ne [IntPtr]::Zero) {
        if ($c.Elapsed.TotalSeconds -gt 5) { throw 'the menu stayed open' }
        Start-Sleep -Milliseconds 20
    }
    Start-Sleep -Milliseconds 100
}
function Get-Query($App) {
    $s = [Text.StringBuilder]::new(512)
    [void][Sf.Ui]::ReadText($App.Edit, 0x0D, 512, $s)
    "$s"
}
# Presses F5. With an experimental drive switched on the app then asks, and gets this answer; without one it must not ask.
function Send-F5($App, [string]$Answer = '') {
    [void][Sf.Ui]::PostMessageW($App.Edit, 0x100, 0x74, 0)
    if (-not $Answer) { return }
    $c = [Diagnostics.Stopwatch]::StartNew()
    while (($box = [Sf.Ui]::Box($App.Process.Id)) -eq [IntPtr]::Zero) {
        if ($c.Elapsed.TotalSeconds -gt 5) { throw 'the app did not ask before scanning' }
        Start-Sleep -Milliseconds 20
    }
    [void][Sf.Ui]::PostMessageW($box, 0x111, $(if ($Answer -eq 'yes') { 6 } else { 7 }), 0)
}
# Presses a filter button; 0 is All.
function Set-Filter($App, [int]$Index) { [void][Sf.Ui]::SendMessageW([Sf.Ui]::GetDlgItem($App.Window, 10 + $Index), 0xF5, 0, 0) }
function Set-Query($App, [string]$Text) { [void][Sf.Ui]::SendText($App.Edit, 0x0C, 0, $Text) }
# Waits until the list holds a number of rows the test accepts, and returns the milliseconds it took.
function Wait-Rows($App, [scriptblock]$Test, [int]$Seconds = 10) {
    $c = [Diagnostics.Stopwatch]::StartNew()
    while (-not (& $Test (Get-Rows $App))) {
        if ($App.Process.HasExited) { throw 'the app exited' }
        if ($c.Elapsed.TotalSeconds -gt $Seconds) { throw "timed out with $(Get-Rows $App) rows at line $($MyInvocation.ScriptLineNumber) of $(Split-Path -Leaf $MyInvocation.ScriptName), and the status says '$(Get-Status $App 4)' and '$(Get-Status $App 5)'" }
        Start-Sleep -Milliseconds 1
    }
    $c.Elapsed.TotalMilliseconds
}
# The longest time the window took to answer an empty message during this many milliseconds.
function Measure-Stall($App, [int]$Ms) {
    $total = [Diagnostics.Stopwatch]::StartNew(); $worst = 0.0
    while ($total.ElapsedMilliseconds -lt $Ms) {
        $c = [Diagnostics.Stopwatch]::StartNew()
        [void][Sf.Ui]::SendMessageW($App.Window, 0, 0, 0)
        $worst = [Math]::Max($worst, $c.Elapsed.TotalMilliseconds)
        Start-Sleep -Milliseconds 1
    }
    $worst
}
function Save-Picture($App, [string]$Path) {
    $r = [Sf.Ui+Rect]::new(); [void][Sf.Ui]::GetWindowRect($App.Window, [ref]$r)
    $b = [Drawing.Bitmap]::new($r.R - $r.L, $r.B - $r.T); $g = [Drawing.Graphics]::FromImage($b)
    $dc = $g.GetHdc(); [void][Sf.Ui]::PrintWindow($App.Window, $dc, 2); $g.ReleaseHdc($dc); $b.Save($Path)
}
function Stop-App($App) {
    [void][Sf.Ui]::PostMessageW($App.Window, 0x10, 0, 0)
    if (-not $App.Process.WaitForExit(15000)) {
        $box = [Sf.Ui]::Box($App.Process.Id); $s = [Text.StringBuilder]::new(512)
        if ($box -ne [IntPtr]::Zero) { [void][Sf.Ui]::ReadText([Sf.Ui]::GetDlgItem($box, 0xFFFF), 0x0D, 512, $s) }
        $App.Process.Kill(); $App.Process.WaitForExit()
        throw "the app did not close$(if ($box -ne [IntPtr]::Zero) { ": it shows '$s'" })$(if ($Error.Count) { "; before that: $($Error[0])" })"
    }
    if ($App.Process.ExitCode -ne 0) { throw "the app closed with code $($App.Process.ExitCode)" }
}
