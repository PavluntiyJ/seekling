<#
.SYNOPSIS
Draws src\app\app.ico. Run it only to change the icon; the result is committed.
#>
. "$PSScriptRoot\common.ps1"
Add-Type -AssemblyName System.Drawing
$pngs = foreach ($n in 16, 20, 24, 32, 48, 64, 256) {
    $b = [Drawing.Bitmap]::new($n, $n)
    $g = [Drawing.Graphics]::FromImage($b)
    $g.SmoothingMode = 'AntiAlias'
    $r = [float]($n * 0.44); $m = [float]($n * 0.02); $e = [float]($n - 2 * $m)
    $p = [Drawing.Drawing2D.GraphicsPath]::new()
    $p.AddArc($m, $m, $r, $r, 180, 90); $p.AddArc($m + $e - $r, $m, $r, $r, 270, 90)
    $p.AddArc($m + $e - $r, $m + $e - $r, $r, $r, 0, 90); $p.AddArc($m, $m + $e - $r, $r, $r, 90, 90)
    $p.CloseFigure()
    $fill = [Drawing.Drawing2D.LinearGradientBrush]::new([Drawing.PointF]::new(0, 0), [Drawing.PointF]::new(0, $n), [Drawing.Color]::FromArgb(0xE0, 0x3A, 0x4E), [Drawing.Color]::FromArgb(0xA3, 0x16, 0x32))
    $g.FillPath($fill, $p)
    $pen = [Drawing.Pen]::new([Drawing.Color]::White, [float]($n * 0.1))
    $pen.StartCap = $pen.EndCap = 'Round'
    $g.DrawEllipse($pen, [float]($n * 0.24), [float]($n * 0.24), [float]($n * 0.34), [float]($n * 0.34))
    $g.DrawLine($pen, [float]($n * 0.55), [float]($n * 0.55), [float]($n * 0.75), [float]($n * 0.75))
    $s = [IO.MemoryStream]::new()
    $b.Save($s, [Drawing.Imaging.ImageFormat]::Png)
    , @($n, $s.ToArray())
}
$out = [IO.MemoryStream]::new()
$w = [IO.BinaryWriter]::new($out)
$w.Write([uint16]0); $w.Write([uint16]1); $w.Write([uint16]$pngs.Count)
$at = 6 + 16 * $pngs.Count
foreach ($p in $pngs) {
    $w.Write([byte]($p[0] -band 255)); $w.Write([byte]($p[0] -band 255)); $w.Write([uint16]0)
    $w.Write([uint16]1); $w.Write([uint16]32); $w.Write([uint32]$p[1].Length); $w.Write([uint32]$at)
    $at += $p[1].Length
}
foreach ($p in $pngs) { $w.Write([byte[]]$p[1]) }
[IO.File]::WriteAllBytes((Join-Path $Root 'src\app\app.ico'), $out.ToArray())
'src\app\app.ico drawn'
