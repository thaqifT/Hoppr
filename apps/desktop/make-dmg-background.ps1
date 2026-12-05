Add-Type -AssemblyName System.Drawing

# Hoppr DMG background.
#
# Renders 1320x800 (2x) and downsamples to 660x400 (1x). Tauri's bundler copies
# exactly one background file into the image's .background folder, so the 1x is
# the one that ships; the 2x is kept beside it for the day the bundler grows a
# Retina slot.
#
# The icon row is drawn empty on purpose. Finder paints Hoppr.app and the
# Applications link at appPosition / applicationFolderPosition, each 128 pt with
# its own name label underneath, so any frame drawn around those points lands on
# top of the label. The arrow and the headline do the work instead.
#
# ASCII only: Windows PowerShell 5.1 reads scripts as ANSI.

$W = 1320; $H = 800

$paper  = [System.Drawing.ColorTranslator]::FromHtml("#f4f3ee")
$ink    = [System.Drawing.ColorTranslator]::FromHtml("#131210")
$mute   = [System.Drawing.ColorTranslator]::FromHtml("#7c776c")
$faint  = [System.Drawing.ColorTranslator]::FromHtml("#a6a196")
$line   = [System.Drawing.ColorTranslator]::FromHtml("#d9d5c9")
$accent = [System.Drawing.ColorTranslator]::FromHtml("#f2661b")
$bandFg = [System.Drawing.ColorTranslator]::FromHtml("#8e897d")

$conf = Get-Content "src-tauri\tauri.conf.json" -Raw | ConvertFrom-Json
$version = $conf.version.ToUpper()

$bmp = New-Object System.Drawing.Bitmap($W, $H, [System.Drawing.Imaging.PixelFormat]::Format32bppArgb)
$g = [System.Drawing.Graphics]::FromImage($bmp)
$g.SmoothingMode = [System.Drawing.Drawing2D.SmoothingMode]::AntiAlias
$g.TextRenderingHint = [System.Drawing.Text.TextRenderingHint]::AntiAliasGridFit
$g.InterpolationMode = [System.Drawing.Drawing2D.InterpolationMode]::HighQualityBicubic
$g.PixelOffsetMode = [System.Drawing.Drawing2D.PixelOffsetMode]::HighQuality
$g.Clear($paper)

$fBrand = New-Object System.Drawing.Font("Segoe UI Semibold", 34, [System.Drawing.FontStyle]::Regular)
$fHead  = New-Object System.Drawing.Font("Segoe UI Semibold", 44, [System.Drawing.FontStyle]::Regular)
$fSub   = New-Object System.Drawing.Font("Segoe UI", 23, [System.Drawing.FontStyle]::Regular)
$fCaps  = New-Object System.Drawing.Font("Consolas", 12, [System.Drawing.FontStyle]::Regular)
$fMono  = New-Object System.Drawing.Font("Consolas", 15, [System.Drawing.FontStyle]::Bold)

$bInk   = New-Object System.Drawing.SolidBrush($ink)
$bMute  = New-Object System.Drawing.SolidBrush($mute)
$bFaint = New-Object System.Drawing.SolidBrush($faint)
$bBand  = New-Object System.Drawing.SolidBrush($bandFg)
$bAcc   = New-Object System.Drawing.SolidBrush($accent)
$bPaper = New-Object System.Drawing.SolidBrush($paper)

function New-RightFmt {
  $f = New-Object System.Drawing.StringFormat
  $f.Alignment = [System.Drawing.StringAlignment]::Far
  return $f
}
function New-CenterFmt {
  $f = New-Object System.Drawing.StringFormat
  $f.Alignment = [System.Drawing.StringAlignment]::Center
  return $f
}
$fmtR = New-RightFmt
$fmtC = New-CenterFmt

# --- header band ------------------------------------------------------------
$g.FillRectangle($bInk, 0, 0, $W, 128)

# The hop mark, identical geometry to make-icon.ps1, 56 px.
$mkS = 56.0; $mkX = 44.0; $mkY = 36.0
$arcR = 0.270 * $mkS; $sw = 0.085 * $mkS; $dr = 0.075 * $mkS
$mcx = $mkX + $mkS / 2.0
$mcy = $mkY + 0.5225 * $mkS
$penM = New-Object System.Drawing.Pen($accent, $sw)
$penM.StartCap = [System.Drawing.Drawing2D.LineCap]::Round
$penM.EndCap   = [System.Drawing.Drawing2D.LineCap]::Round
$g.DrawArc($penM, ($mcx - $arcR), ($mcy - $arcR), ($arcR * 2), ($arcR * 2), 180, 180)
$dotCy = $mcy + ($sw / 2.0) + (0.075 * $mkS) + $dr
$g.FillEllipse($bAcc, ($mcx - $dr), ($dotCy - $dr), ($dr * 2), ($dr * 2))

$g.DrawString("HOPPR", $fBrand, $bPaper, 116, 20)
$g.DrawString("INSTALLER   /   MACOS 11+", $fCaps, $bBand, 120, 76)
$g.DrawString("UNIVERSAL   /   $version", $fCaps, $bBand, (New-Object System.Drawing.RectangleF(0, 76, ($W - 44), 20)), $fmtR)

# --- headline ---------------------------------------------------------------
$g.DrawString("Drag Hoppr into Applications", $fHead, $bInk, (New-Object System.Drawing.RectangleF(0, 176, $W, 64)), $fmtC)
$g.DrawString("Two files. No installer, no daemon, no account.", $fSub, $bMute, (New-Object System.Drawing.RectangleF(0, 248, $W, 40)), $fmtC)

# Short accent rule between the copy and the icon row.
$g.FillRectangle($bAcc, ($W / 2 - 24), 312, 48, 3)

# --- icon row ---------------------------------------------------------------
# Finder draws Hoppr.app at (180,232) and the Applications link at (480,232) in
# points, which is (360,464) and (960,464) here. Only the arrow is drawn.
$ay = 464
$ax1 = 540
$ax2 = 790
$penA = New-Object System.Drawing.Pen($accent, 9)
$penA.StartCap = [System.Drawing.Drawing2D.LineCap]::Round
$penA.EndCap   = [System.Drawing.Drawing2D.LineCap]::Round
$g.DrawLine($penA, $ax1, $ay, ($ax2 - 26), $ay)
$head = New-Object System.Drawing.Drawing2D.GraphicsPath
$head.AddPolygon(@(
  (New-Object System.Drawing.PointF($ax2, $ay)),
  (New-Object System.Drawing.PointF(($ax2 - 32), ($ay - 19))),
  (New-Object System.Drawing.PointF(($ax2 - 32), ($ay + 19)))
))
$g.FillPath($bAcc, $head)

# --- footer -----------------------------------------------------------------
$g.DrawLine((New-Object System.Drawing.Pen($line, 2)), 44, 676, ($W - 44), 676)
$g.DrawString("HOPPR $version", $fMono, $bInk, 44, 694)
$g.DrawString("TALKS TO warp-cli AND opencode ON LOCALHOST. NOTHING ELSE.", $fCaps, $bFaint, (New-Object System.Drawing.RectangleF(0, 698, ($W - 44), 20)), $fmtR)
$g.DrawString("AD-HOC SIGNED   /   GATEKEEPER WILL ASK ONCE", $fCaps, $bFaint, 44, 736)
$g.DrawString("MIT LICENCE", $fCaps, $bFaint, (New-Object System.Drawing.RectangleF(0, 736, ($W - 44), 20)), $fmtR)

$g.Dispose()

$dir = "src-tauri\assets\dmg"
New-Item -ItemType Directory -Force -Path $dir | Out-Null
$bmp.Save("$dir\background@2x.png", [System.Drawing.Imaging.ImageFormat]::Png)

$small = New-Object System.Drawing.Bitmap(660, 400, [System.Drawing.Imaging.PixelFormat]::Format32bppArgb)
$gs = [System.Drawing.Graphics]::FromImage($small)
$gs.InterpolationMode = [System.Drawing.Drawing2D.InterpolationMode]::HighQualityBicubic
$gs.PixelOffsetMode = [System.Drawing.Drawing2D.PixelOffsetMode]::HighQuality
$gs.DrawImage($bmp, 0, 0, 660, 400)
$gs.Dispose()
$small.Save("$dir\background.png", [System.Drawing.Imaging.ImageFormat]::Png)
$small.Dispose()
$bmp.Dispose()

Get-ChildItem $dir | ForEach-Object { "$($_.Name)  $([math]::Round($_.Length / 1KB, 1)) kB" }
