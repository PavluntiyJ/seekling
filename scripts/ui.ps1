<#
.SYNOPSIS
Checks the window itself: names for screen readers, scaling, Enter, selection, and where DLLs come from.
.DESCRIPTION
Indexes drive C: into a temporary folder. Files are made, and two small command files run, only there.
#>
. "$PSScriptRoot\common.ps1"
. "$PSScriptRoot\window.ps1"
Add-Type -Namespace Sf -Name Gui -MemberDefinition @'
[DllImport("user32")] public static extern uint GetGuiResources(IntPtr process, uint what);
[StructLayout(LayoutKind.Sequential)] public struct Rect { public int L, T, R, B; }
[DllImport("oleacc")] static extern int AccessibleObjectFromWindow(IntPtr h, uint what, ref Guid id, [MarshalAs(UnmanagedType.IDispatch)] out object o);
// The name and role that a screen reader is given for a control.
public static string Spoken(IntPtr h) {
    var id = new Guid("618736e0-3c3d-11cf-810c-00aa00389b71"); object o;
    if (AccessibleObjectFromWindow(h, 0xFFFFFFFC, ref id, out o) != 0) return "nothing";
    var get = System.Reflection.BindingFlags.GetProperty;
    return o.GetType().InvokeMember("accRole", get, null, o, new object[] { 0 }) + "=" + o.GetType().InvokeMember("accName", get, null, o, new object[] { 0 });
}
[DllImport("user32", EntryPoint = "SendMessageW")] public static extern IntPtr SendRect(IntPtr h, uint m, IntPtr w, ref Rect r);
'@
# What programs use that read the screen or operate it. Only the methods that are called have their real names.
Add-Type -TypeDefinition @'
using System; using System.Runtime.InteropServices;
namespace Sf {
    [ComImport, Guid("352ffba8-0973-437c-a61f-f64cafd81df9"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)] public interface ICondition {}
    [ComImport, Guid("14314595-b4bc-4055-95f2-58f2e42c9855"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)] public interface IElements { int Length { get; } }
    [ComImport, Guid("d22108aa-8ac5-49a5-837b-37bbb3d7591e"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)] public interface IElement {
        void SetFocus(); IntPtr GetRuntimeId(); IElement FindFirst(int scope, ICondition c); IElements FindAll(int scope, ICondition c); }
    [ComImport, Guid("30cbe57d-d9d0-452a-ab13-7ac5ac4825ee"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)] public interface IAutomation {
        void M1(); void M2(); void M3(); IElement FromHandle(IntPtr h); void M5(); void M6(); void M7(); void M8(); void M9(); void M10(); void M11(); void M12();
        void M13(); void M14(); void M15(); void M16(); void M17(); void M18(); ICondition True(); }
    [ComImport, Guid("ff48dba4-60ef-4201-aa87-54103eef594e")] public class Automation {}
    public static class Reader {
        public static int Children(IntPtr h) { var a = (IAutomation)new Automation(); return a.FromHandle(h).FindAll(2, a.True()).Length; }
    }
}
'@
function Assert([bool]$Ok, [string]$What) { if (-not $Ok) { throw "failed: $What" }; "ok  $What" }
function Get-Names($App) {
    foreach ($k in 1, 2, 3, 4, 5 + 10..17) { [Sf.Gui]::Spoken([Sf.Ui]::GetDlgItem($App.Window, $k)) }
}
function Set-Dpi($App, [int]$Dpi) {
    $r = [Sf.Gui+Rect]::new(); $r.L = 100; $r.T = 100; $r.R = 1180; $r.B = 780
    [void][Sf.Gui]::SendRect($App.Window, 0x2E0, [IntPtr](($Dpi -shl 16) -bor $Dpi), [ref]$r)
}
function Get-Widths($App) { foreach ($i in 0..4) { [long][Sf.Ui]::SendMessageW($App.List, 0x101D, $i, 0) } }
function Get-Focus($App) { [long][Sf.Ui]::SendMessageW($App.List, 0x100C, -1, 1) }

$tmp = Join-Path ([IO.Path]::GetTempPath()) "seekling-ui-$PID"
$data = "$tmp\data"; $live = "$tmp\live"; $id = "zq$PID$(Get-Random)"
New-Item -ItemType Directory $data, $live | Out-Null
try {
    # A DLL of Windows' own beside the program shows whose copy gets loaded, and does no harm if it is that.
    Copy-Item "$Bin\Seekling.exe", "$Bin\sf.exe" $tmp
    $planted = @('dwmapi', 'uxtheme', 'bcrypt', 'version', 'comctl32', 'cryptbase', 'textshaping', 'propsys', 'vcruntime140' | ForEach-Object { "$env:SystemRoot\System32\$_.dll" } | Where-Object { Test-Path $_ })
    Copy-Item $planted $tmp
    $skip = @(& "$Bin\sf.exe" volumes | ForEach-Object { if ($_ -match '^\s*([A-Z]:)' -and $Matches[1] -ne 'C:') { $Matches[1] } }) -join ','
    "theme=dark`nskip=$skip" | Set-Content "$data\settings.ini"
    1..3 | ForEach-Object { Set-Content "$live\$id-b$_.txt" 'x' }
    foreach ($n in 'one', 'two') { Set-Content "$live\$id-$n.cmd" "@echo x> `"%~dp0ran-$n`"" }
    $app = Start-App "$tmp\Seekling.exe" $data
    try {
        [void](Wait-Rows $app { $args[0] -gt 0 } 60)
        Wait-Idle $app
        $app.Process.Refresh()
        $from = @($app.Process.Modules | Where-Object { $_.FileName -like "$tmp\*.dll" } | ForEach-Object ModuleName)
        Assert ($from.Count -eq 0) "no DLL is loaded from the program's folder ($($planted.Count) planted) $from"
        Assert (@($app.Process.Modules | Where-Object { $_.ModuleName -eq 'comctl32.dll' -and $_.FileName -like '*common-controls_*_6.*' }).Count -eq 1) 'the themed controls are loaded'

        $names = @(Get-Names $app)
        Assert ($names -contains '42=Search' -and $names -contains '33=Results') "the search box and the list have names: $($names -join ', ')"
        Assert ($names -contains '43=All, selected' -and $names -contains '43=Folders') 'filters say which one is on'
        Assert (@($names -match 'files indexed$').Count -eq 1) 'the status can be read'
        Set-Filter $app 1
        $names = @(Get-Names $app)
        Assert ($names -contains '43=All' -and $names -contains '43=Folders, selected') 'and follow a click'
        Set-Filter $app 0

        $was = @(Get-Widths $app); Set-Dpi $app 192; $big = @(Get-Widths $app); Set-Dpi $app 96; $back = @(Get-Widths $app)
        $dpi = $was[0] / [Math]::Max($back[0], 1)
        Assert ([Math]::Abs($big[0] - 2 * $back[0]) -le 2 -and [Math]::Abs($big[4] - 2 * $back[4]) -le 2) "columns follow the scale (x$([Math]::Round($dpi, 2)) here): $($back -join ' ') to $($big -join ' ')"
        # The first few changes fill caches, which is not a leak.
        foreach ($i in 1..20) { Set-Dpi $app 144; Set-Dpi $app 96 }
        $gdi = [Sf.Gui]::GetGuiResources($app.Process.Handle, 0)
        foreach ($i in 1..100) { Set-Dpi $app 144; Set-Dpi $app 96 }
        $now = [Sf.Gui]::GetGuiResources($app.Process.Handle, 0)
        Assert ($now -le $gdi + 3) "200 scale changes leak no drawing objects ($gdi to $now)"

        Set-Query $app ''
        [void](Wait-Rows $app { $args[0] -gt 100000 } 30)
        $rows = Get-Rows $app; $c = [Diagnostics.Stopwatch]::StartNew()
        $given = [Sf.Reader]::Children($app.List); $took = $c.Elapsed.TotalSeconds
        Assert ($given -gt 100 -and $given -lt $rows -and $took -lt 20) "asking for all $rows rows at once ends early ($given in $([Math]::Round($took, 1)) s)"
        Assert ((Get-Rows $app) -ge $rows - 1000) 'and after that the list is whole again'

        Set-Query $app "$id-b"
        [void](Wait-Rows $app { $args[0] -eq 3 })
        foreach ($k in 1..2) { [void][Sf.Ui]::PostMessageW($app.List, 0x100, 0x28, 0) }
        Start-Sleep -Milliseconds 200
        $at = Get-Focus $app
        Set-Content "$live\$id-b0.txt" 'x'
        [void](Wait-Rows $app { $args[0] -eq 4 })
        Start-Sleep -Milliseconds 100
        Assert ($at -ge 0 -and (Get-Focus $app) -eq $at + 1) "the focused row stays on its file when one is added above ($at to $(Get-Focus $app))"

        # Ctrl+A, then one file above and one below: the focus stays on its file, and nothing new is selected.
        Send-Key $app 0x41 0x11
        $chosen = { [long][Sf.Ui]::SendMessageW($app.List, 0x1032, 0, 0) }
        $at = Get-Focus $app; $n = & $chosen
        Set-Content "$live\$id-b.txt" 'x'
        [void](Wait-Rows $app { $args[0] -eq 5 }); Start-Sleep -Milliseconds 100
        Set-Content "$live\$id-b9.txt" 'x'
        [void](Wait-Rows $app { $args[0] -eq 6 }); Start-Sleep -Milliseconds 100
        Assert ($n -eq 4 -and (& $chosen) -eq 4 -and (Get-Focus $app) -eq $at + 1) "after Ctrl+A two new files are not selected and the focus keeps its file ($at to $(Get-Focus $app), $(& $chosen) of 6)"

        # More than are kept one by one.
        1..10001 | ForEach-Object { [IO.File]::WriteAllText("$live\$id-m$('{0:d5}' -f $_).txt", '') }
        Set-Query $app "$id-m"
        [void](Wait-Rows $app { $args[0] -eq 10001 } 60); Start-Sleep -Milliseconds 300
        Send-Key $app 0x41 0x11
        Set-Content "$live\$id-m.txt" 'x'
        [void](Wait-Rows $app { $args[0] -eq 10002 }); Start-Sleep -Milliseconds 200
        Set-Content "$live\$id-m99999.txt" 'x'
        [void](Wait-Rows $app { $args[0] -eq 10003 }); Start-Sleep -Milliseconds 200
        Assert ((& $chosen) -eq 10001) "10,001 selected files stay selected through two refreshes ($(& $chosen))"
        # Ctrl+A once more takes the two in as well, and that holds too.
        Send-Key $app 0x41 0x11
        Set-Content "$live\$id-m99998.txt" 'x'
        [void](Wait-Rows $app { $args[0] -eq 10004 }); Start-Sleep -Milliseconds 200
        Assert ((& $chosen) -eq 10003) "and so do all 10,003 after another Ctrl+A ($(& $chosen))"
        # Delete, which takes no more than 1,000 at once: it says so and does nothing.
        [void][Sf.Ui]::PostMessageW($app.List, 0x100, 0x2E, 0)
        $box = Wait-Box $app; $s = [Text.StringBuilder]::new(512)
        [void][Sf.Ui]::ReadText([Sf.Ui]::GetDlgItem($box, 0xFFFF), 0x0D, 512, $s)
        [void][Sf.Ui]::PostMessageW($box, 0x111, 2, 0)
        Assert ("$s" -match '1,000') "a command for fewer files says so: $s"
        Start-Sleep -Milliseconds 200

        Set-Query $app "$id-one"
        [void](Wait-Rows $app { $args[0] -eq 1 })
        # Enter right behind new text, before its results can be there.
        Set-Query $app "$id-two"
        [void][Sf.Ui]::PostMessageW($app.Edit, 0x100, 0x0D, 0)
        $c = [Diagnostics.Stopwatch]::StartNew()
        while (-not (Test-Path "$live\ran-two") -and $c.Elapsed.TotalSeconds -lt 10) { Start-Sleep -Milliseconds 50 }
        Start-Sleep -Milliseconds 500
        Assert ((Test-Path "$live\ran-two") -and -not (Test-Path "$live\ran-one")) 'Enter opens the result of the text in the box, not of the one before'
    } finally { Stop-App $app }
    Assert ((Get-Content "$data\settings.ini") -contains "skip=$skip") 'the settings survive'
} finally { Remove-Item -Recurse -Force $tmp }
