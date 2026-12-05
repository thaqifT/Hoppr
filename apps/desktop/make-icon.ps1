Add-Type -AssemblyName System.Drawing

# Hoppr app icon — the hop mark: a bouncing dot under an arc.
#
# Follows Apple's macOS icon grid so the tile sits correctly beside other Dock
# icons: 1024 canvas, 824 tile inset by 100 on every side, corner radius 185
# (the Big Sur squircle ratio, 824 * 0.2245). Palette is the app's own — ink
# tile, accent mark — so the Dock, the DMG and the UI are one brand.
#
# Everything here is ASCII on purpose: Windows PowerShell 5.1 reads scripts as
# ANSI, so a stray UTF-8 byte becomes mojibake before GDI+ ever sees it.

$S = 1024
$tile = 824
$inset = 100
$radius = 185

$ink    = [System.Drawing.Color]::FromArgb(255, 0x13, 0x12, 0x10)  # --ink
$accent = [System.Drawing.Color]::FromArgb(255, 0xF2, 0x66, 0x1B)  # --accent

$bmp = New-Object System.Drawing.Bitmap($S, $S, [System.Drawing.Imaging.PixelFormat]::Format32bppArgb)
$g = [System.Drawing.Graphics]::FromImage($bmp)
$g.SmoothingMode = [System.Drawing.Drawing2D.SmoothingMode]::AntiAlias
$g.Clear([System.Drawing.Color]::Transparent)

# --- tile -------------------------------------------------------------------
$path = New-Object System.Drawing.Drawing2D.GraphicsPath
$path.AddArc($inset, $inset, $radius, $radius, 180, 90)
$path.AddArc($inset + $tile - $radius, $inset, $radius, $radius, 270, 90)
$path.AddArc($inset + $tile - $radius, $inset + $tile - $radius, $radius, $radius, 0, 90)
$path.AddArc($inset, $inset + $tile - $radius, $radius, $radius, 90, 90)
$path.CloseFigure()
$g.FillPath((New-Object System.Drawing.SolidBrush($ink)), $path)

# --- mark -------------------------------------------------------------------
# Geometry in normalised units, then scaled into a centred box in the tile.
$markBox = 470.0
$mx = $inset + ($tile - $markBox) / 2.0
$my = $inset + ($tile - $markBox) / 2.0

$arcR   = 0.270 * $markBox
$stroke = 0.085 * $markBox
$dotR   = 0.075 * $markBox
$cx     = $mx + $markBox / 2.0
$cy     = $my + 0.5225 * $markBox

$pen = New-Object System.Drawing.Pen($accent, $stroke)
$pen.StartCap = [System.Drawing.Drawing2D.LineCap]::Round
$pen.EndCap   = [System.Drawing.Drawing2D.LineCap]::Round
$g.DrawArc($pen, ($cx - $arcR), ($cy - $arcR), ($arcR * 2), ($arcR * 2), 180, 180)

$dotCy = $cy + ($stroke / 2.0) + (0.075 * $markBox) + $dotR
$g.FillEllipse(
  (New-Object System.Drawing.SolidBrush($accent)),
  ($cx - $dotR), ($dotCy - $dotR), ($dotR * 2), ($dotR * 2)
)

$g.Dispose()
$bmp.Save("icon-source.png", [System.Drawing.Imaging.ImageFormat]::Png)
$bmp.Dispose()

"icon-source.png written"
