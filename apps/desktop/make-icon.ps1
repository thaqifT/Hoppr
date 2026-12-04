Add-Type -AssemblyName System.Drawing
$S = 1024
$bmp = New-Object System.Drawing.Bitmap($S, $S)
$g = [System.Drawing.Graphics]::FromImage($bmp)
$g.SmoothingMode = "AntiAlias"
$g.Clear([System.Drawing.Color]::Transparent)
$bg = New-Object System.Drawing.SolidBrush([System.Drawing.Color]::FromArgb(255,15,17,22))
$path = New-Object System.Drawing.Drawing2D.GraphicsPath
$r = 224
$path.AddArc(0,0,$r,$r,180,90)
$path.AddArc($S-$r,0,$r,$r,270,90)
$path.AddArc($S-$r,$S-$r,$r,$r,0,90)
$path.AddArc(0,$S-$r,$r,$r,90,90)
$path.CloseFigure()
$g.FillPath($bg, $path)
$pen = New-Object System.Drawing.Pen([System.Drawing.Color]::FromArgb(255,110,168,254), 78)
$pen.StartCap = "Round"
$pen.EndCap = "Round"
$g.DrawArc($pen, 232, 300, 560, 560, 180, 180)
$dot = New-Object System.Drawing.SolidBrush([System.Drawing.Color]::FromArgb(255,110,168,254))
$g.FillEllipse($dot, 452, 642, 120, 120)
$bmp.Save("icon-source.png", [System.Drawing.Imaging.ImageFormat]::Png)
$g.Dispose()
$bmp.Dispose()
