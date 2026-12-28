<#
.SYNOPSIS
Runs one of the scripts where nobody sees its windows, and stops everything it started when it ends.
.DESCRIPTION
The script gets a desktop of its own: its windows are drawn but never show up or take the focus. The clipboard is the
user's, unless -OwnClipboard is given. All its processes are in one job with a low priority, so a game or other work goes on undisturbed, and
Windows ends them together with this script, however it ends.
.EXAMPLE
scripts\headless.ps1 ui.ps1
#>
param(
    [Parameter(Mandatory)][string]$Script,
    [string[]]$Arguments = @(),
    # Logical processors to use; 0 is all of them.
    [int]$Processors = 4,
    [int]$TimeoutSeconds = 540,
    # A window station of its own, and so a clipboard of its own. Windows draws nothing there.
    [switch]$OwnClipboard,
    # Keeps the normal priority, for measuring.
    [switch]$FullSpeed
)
$ErrorActionPreference = 'Stop'
Add-Type -Namespace Sf -Name Hidden -MemberDefinition @'
[StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)] struct Startup {
    public int cb; public string reserved, desktop, title; public int x, y, w, h, cw, ch, fill, flags; public short show, n;
    public IntPtr more, input, output, error; }
[StructLayout(LayoutKind.Sequential)] struct Info { public IntPtr process, thread; public int pid, tid; }
[StructLayout(LayoutKind.Sequential)] struct Security { public int size; public IntPtr descriptor; public int inherit; }
[StructLayout(LayoutKind.Sequential)] struct Limits {
    public long a, b; public uint flags; public UIntPtr min, max; public uint count; public UIntPtr affinity; public uint priority, scheduling;
    public ulong i1, i2, i3, i4, i5, i6; public UIntPtr m1, m2, m3, m4; }
[DllImport("user32", SetLastError = true, CharSet = CharSet.Unicode)] static extern IntPtr CreateWindowStationW(string name, uint flags, uint access, IntPtr sec);
[DllImport("user32", SetLastError = true, CharSet = CharSet.Unicode)] static extern IntPtr CreateDesktopW(string name, IntPtr device, IntPtr mode, uint flags, uint access, IntPtr sec);
[DllImport("user32", SetLastError = true)] static extern bool SetProcessWindowStation(IntPtr h);
[DllImport("user32")] static extern IntPtr GetProcessWindowStation();
[DllImport("user32", CharSet = CharSet.Unicode)] static extern bool GetUserObjectInformationW(IntPtr h, int what, System.Text.StringBuilder s, int n, out int need);
[DllImport("kernel32", SetLastError = true, CharSet = CharSet.Unicode)] static extern bool CreateProcessW(string app, System.Text.StringBuilder line, IntPtr a, IntPtr b, bool inherit, uint flags, IntPtr env, string dir, ref Startup s, out Info i);
[DllImport("kernel32", SetLastError = true, CharSet = CharSet.Unicode)] static extern IntPtr CreateFileW(string p, uint access, uint share, ref Security sec, uint how, uint flags, IntPtr t);
[DllImport("kernel32", SetLastError = true)] static extern IntPtr CreateJobObjectW(IntPtr sec, IntPtr name);
[DllImport("kernel32", SetLastError = true)] static extern bool SetInformationJobObject(IntPtr job, int what, ref Limits l, int n);
[DllImport("kernel32", SetLastError = true)] static extern bool AssignProcessToJobObject(IntPtr job, IntPtr p);
[DllImport("kernel32")] static extern bool TerminateJobObject(IntPtr job, uint code);
[DllImport("kernel32")] static extern uint ResumeThread(IntPtr t);
[DllImport("kernel32")] static extern uint WaitForSingleObject(IntPtr h, uint ms);
[DllImport("kernel32")] static extern bool GetExitCodeProcess(IntPtr h, out uint code);
[DllImport("kernel32")] static extern bool CloseHandle(IntPtr h);
static void Check(bool ok, string what) { if (!ok) throw new System.ComponentModel.Win32Exception(Marshal.GetLastWin32Error(), what + ": " + new System.ComponentModel.Win32Exception(Marshal.GetLastWin32Error()).Message); }
// Returns the exit code, or -1 after the timeout.
public static int Run(bool apart, string line, string dir, string log, ulong affinity, uint priority, uint ms) {
    IntPtr was = GetProcessWindowStation(), station = apart ? CreateWindowStationW(null, 0, 0x37F, IntPtr.Zero) : was;
    Check(station != IntPtr.Zero, "window station");
    int need; var name = new System.Text.StringBuilder(256);
    GetUserObjectInformationW(station, 2, name, 512, out need);
    string desk = "sf" + System.Diagnostics.Process.GetCurrentProcess().Id;
    if (apart) Check(SetProcessWindowStation(station), "set station");
    IntPtr desktop = CreateDesktopW(desk, IntPtr.Zero, IntPtr.Zero, 0, 0x1FF, IntPtr.Zero);
    int err = Marshal.GetLastWin32Error();
    if (apart) SetProcessWindowStation(was);
    if (desktop == IntPtr.Zero) throw new System.ComponentModel.Win32Exception(err, "desktop");
    IntPtr job = CreateJobObjectW(IntPtr.Zero, IntPtr.Zero);
    Check(job != IntPtr.Zero, "job");
    // Everything in the job ends when its last handle, this one, is closed.
    var l = new Limits { flags = 0x2000 | 0x20 | (affinity != 0 ? 0x10u : 0), affinity = (UIntPtr)affinity, priority = priority };
    Check(SetInformationJobObject(job, 9, ref l, Marshal.SizeOf<Limits>()), "job limits");
    var sec = new Security { size = Marshal.SizeOf<Security>(), inherit = 1 };
    IntPtr file = CreateFileW(log, 0x40000000, 7, ref sec, 2, 0x80, IntPtr.Zero);
    Check(file != (IntPtr)(-1), "log");
    IntPtr nul = CreateFileW("NUL", 0x80000000, 7, ref sec, 3, 0, IntPtr.Zero);
    var s = new Startup { cb = Marshal.SizeOf<Startup>(), desktop = name + "\\" + desk, flags = 0x100, input = nul, output = file, error = file };
    Info i;
    try {
        Check(CreateProcessW(null, new System.Text.StringBuilder(line), IntPtr.Zero, IntPtr.Zero, true, 0x08000004, IntPtr.Zero, dir, ref s, out i), "process");
        Check(AssignProcessToJobObject(job, i.process), "job process");
        ResumeThread(i.thread);
        uint code;
        bool ended = WaitForSingleObject(i.process, ms) == 0;
        GetExitCodeProcess(i.process, out code);
        CloseHandle(i.thread); CloseHandle(i.process);
        return ended ? (int)code : -1;
    } finally { TerminateJobObject(job, 1); CloseHandle(job); CloseHandle(file); CloseHandle(nul); }
}
'@
$path = if (Test-Path -LiteralPath $Script) { (Resolve-Path -LiteralPath $Script).Path } else { (Resolve-Path -LiteralPath (Join-Path $PSScriptRoot $Script)).Path }
$log = [IO.Path]::GetTempFileName()
try {
    $quoted = @($Arguments | ForEach-Object { if ($_ -match '[\s"]') { '"' + $_.Replace('"', '\"') + '"' } else { $_ } })
    $line = "`"$((Get-Process -Id $PID).Path)`" -NoProfile -NonInteractive -File `"$path`" $quoted"
    $all = [Environment]::ProcessorCount
    # The last ones: games and Windows itself lean on the first.
    $mask = if ($Processors -le 0 -or $Processors -ge $all) { 0 } else { (([uint64]1 -shl $Processors) - 1) -shl ($all - $Processors) }
    $code = [Sf.Hidden]::Run($OwnClipboard, $line, (Split-Path $PSScriptRoot), $log, $mask, $(if ($FullSpeed) { 0x20 } else { 0x40 }), $TimeoutSeconds * 1000)
    Get-Content -LiteralPath $log
    if ($code -eq -1) { "stopped after $TimeoutSeconds seconds"; exit 1 }
    exit $code
} finally { Remove-Item -LiteralPath $log -ErrorAction SilentlyContinue }
