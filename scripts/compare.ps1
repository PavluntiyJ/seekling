<#
.SYNOPSIS
Times SwiftFind and an installed Everything 1.4 on drive C:, one after the other, with the same searches.
.DESCRIPTION
Everything runs as an instance of its own with settings and a database in a temporary folder, so the one in daily use is left
alone. It answers through its documented IPC. SwiftFind's times are those in its status bar. Both sort by name.
Only numbers are printed, no file names.
The two are not measured alike: Everything's time is a round trip over IPC to its first 50 results, SwiftFind's leaves that out. Everything, run with its
service, also lists files that only administrators may see.
.PARAMETER Everything
Where Everything.exe is.
.PARAMETER Rounds
How often each search is repeated.
#>
param([string]$Everything = "$env:ProgramFiles\Everything\Everything.exe", [int]$Rounds = 15)
. "$PSScriptRoot\common.ps1"
. "$PSScriptRoot\window.ps1"
if (-not (Test-Path $Everything)) { throw "Everything is not at $Everything" }
Add-Type -ReferencedAssemblies System.Windows.Forms, System.Windows.Forms.Primitives, System.ComponentModel.Primitives -TypeDefinition @'
using System; using System.Diagnostics; using System.Runtime.InteropServices; using System.Text; using System.Windows.Forms;
public class Ask : NativeWindow {
    [StructLayout(LayoutKind.Sequential)] struct Copy { public IntPtr what; public int size; public IntPtr data; }
    [DllImport("user32", CharSet = CharSet.Unicode)] public static extern IntPtr FindWindowW(string cls, string title);
    [DllImport("user32")] public static extern IntPtr SendMessageW(IntPtr h, uint m, IntPtr w, IntPtr l);
    [DllImport("user32")] static extern IntPtr SendMessageW(IntPtr h, uint m, IntPtr w, ref Copy l);
    public int Hits; bool here; double ms; Stopwatch clock;
    public Ask() { CreateHandle(new CreateParams()); }
    protected override void WndProc(ref Message m) {
        if (m.Msg == 0x4A) {
            ms = clock.Elapsed.TotalMilliseconds;
            var c = Marshal.PtrToStructure<Copy>(m.LParam);
            if (c.what == (IntPtr)7 && c.size >= 28) { Hits = Marshal.ReadInt32(c.data, 8); here = true; }
            m.Result = (IntPtr)1; return;
        }
        base.WndProc(ref m);
    }
    // EVERYTHING_IPC_QUERYW: where to reply, with what number, flags, offset, how many results, and the text.
    public double Query(IntPtr to, string text) {
        var s = Encoding.Unicode.GetBytes(text + "\0"); var b = new byte[20 + s.Length];
        BitConverter.GetBytes((int)Handle).CopyTo(b, 0); BitConverter.GetBytes(7).CopyTo(b, 4); BitConverter.GetBytes(50).CopyTo(b, 16); s.CopyTo(b, 20);
        var p = Marshal.AllocHGlobal(b.Length); Marshal.Copy(b, 0, p, b.Length);
        try {
            var c = new Copy { what = (IntPtr)2, size = b.Length, data = p };
            here = false; clock = Stopwatch.StartNew();
            if (SendMessageW(to, 0x4A, Handle, ref c) == IntPtr.Zero) throw new Exception("Everything refused the search");
            while (!here) { Application.DoEvents(); if (clock.Elapsed.TotalSeconds > 20) throw new Exception("Everything did not answer"); }
            return ms;
        } finally { Marshal.FreeHGlobal(p); }
    }
}
'@
function Get-Median($All) { $s = @($All | Sort-Object); $s[[int][Math]::Floor($s.Count / 2)] }
$searches = 'e', 're', 'report', 'zzzzqq', 'ext:exe', '*.zip', 'regex:^main.*\.md$', 'size:>1gb', 'path:windows'
$tmp = Join-Path ([IO.Path]::GetTempPath()) "swiftfind-compare-$PID"
$data = "$tmp\data"; $name = "sfcompare$PID"
New-Item -ItemType Directory $data | Out-Null
try {
    $guid = ((& mountvol C:\ /L) -join "").Trim().TrimEnd("\") -replace "\\", "\\"
    $drive = "auto_include_fixed_volumes=0`r`nntfs_volume_guids=`"$guid`"`r`nntfs_volume_paths=`"C:`"`r`nntfs_volume_roots=`"`"`r`nntfs_volume_includes=1`r`nntfs_volume_load_recent_changes=0`r`nntfs_volume_include_onlys=`"`"`r`nntfs_volume_monitors=1"
    "[Everything]`r`napp_data=0`r`ncheck_for_updates_on_startup=0`r`nbeta_updates=0`r`nshow_tray_icon=1`r`nrun_in_background=1`r`nhttp_server_enabled=0`r`nftp_server_enabled=0`r`nservice_pipe_name=\\.\PIPE\Everything Service`r`nindex_size=1`r`nindex_date_modified=1`r`n$drive" | Set-Content "$tmp\e.ini"
    $ask = [Ask]::new()
    $theirs = [ordered]@{}; $ours = [ordered]@{}
    foreach ($start in 'first', 'later') {
        $clock = [Diagnostics.Stopwatch]::StartNew()
        $p = Start-Process $Everything -ArgumentList '-instance', $name, '-config', "`"$tmp\e.ini`"", '-db', "`"$tmp\e.db`"", '-startup' -PassThru
        try {
            do {
                if ($clock.Elapsed.TotalSeconds -gt 60) { throw 'Everything did not get ready' }
                Start-Sleep -Milliseconds 2
                $h = [Ask]::FindWindowW("EVERYTHING_TASKBAR_NOTIFICATION_($name)", $null)
            } while ($h -eq [IntPtr]::Zero -or [Ask]::SendMessageW($h, 0x400, 401, 0) -eq [IntPtr]::Zero -or -not $($null = $ask.Query($h, 'windows'); $ask.Hits))
            "Everything, $start start: ready after $([int]$clock.Elapsed.TotalMilliseconds) ms"
            if ($start -eq 'first') {
                foreach ($q in $searches) {
                    # Another search in between, so that nothing is answered from the last one.
                    $t = foreach ($i in 1..$Rounds) { [void]$ask.Query($h, "qxjz~kwv$i"); $ask.Query($h, $q) }
                    $theirs[$q] = [pscustomobject]@{ Ms = Get-Median $t; Hits = $ask.Hits }
                }
                [void]$ask.Query($h, ''); $p.Refresh()
                "Everything: $($ask.Hits) files, $([int]($p.PrivateMemorySize64 / 1MB)) MB private, $([int]($p.WorkingSet64 / 1MB)) MB working set"
            }
        } finally {
            Start-Process $Everything -ArgumentList '-instance', $name, '-exit' -Wait
            if (-not $p.WaitForExit(20000)) { $p.Kill(); $p.WaitForExit() }
        }
    }
    $skip = @(& "$Bin\sf.exe" volumes | ForEach-Object { if ($_ -match '^\s*([A-Z]:)' -and $Matches[1] -ne 'C:') { $Matches[1] } }) -join ','
    "skip=$skip" | Set-Content "$data\settings.ini"
    foreach ($start in 'first', 'later') {
        $app = Start-App "$Bin\SwiftFind.exe" $data
        try {
            [void](Wait-Rows $app { $args[0] -gt 0 } 120)
            Wait-Idle $app
            "SwiftFind, $start start: ready after $([int]$app.Clock.Elapsed.TotalMilliseconds) ms"
            if ($start -eq 'first') {
                foreach ($q in $searches) {
                    $t = foreach ($i in 1..$Rounds) {
                        Set-Query $app "qxjz~kwv$i"; [void](Wait-Rows $app { $args[0] -eq 0 })
                        Set-Query $app $q; Start-Sleep -Milliseconds 60
                        if ((Get-Status $app 4) -match '([\d.,]+) ms') { [double]($Matches[1] -replace ',', '.') }
                    }
                    $ours[$q] = [pscustomobject]@{ Ms = Get-Median $t; Hits = Get-Rows $app }
                }
                Set-Query $app ''; Start-Sleep -Milliseconds 300; $app.Process.Refresh()
                "SwiftFind: $(Get-Rows $app) files, $([int]($app.Process.PrivateMemorySize64 / 1MB)) MB private, $([int]($app.Process.WorkingSet64 / 1MB)) MB working set"
            }
        } finally { Stop-App $app }
    }
    '{0,-22}{1,14}{2,12}{3,14}{4,12}' -f "median of $Rounds", 'SwiftFind ms', 'hits', 'Everything ms', 'hits'
    foreach ($q in $searches) { '{0,-22}{1,14:n2}{2,12}{3,14:n2}{4,12}' -f $q, $ours[$q].Ms, $ours[$q].Hits, $theirs[$q].Ms, $theirs[$q].Hits }
} finally { Remove-Item -Recurse -Force $tmp }
