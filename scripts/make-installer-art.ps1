# Generates Black Cat's Windows installer icon (installer.ico) and
# NSIS / WiX wizard artwork (sidebar & header BMPs) using .NET System.Drawing.
$ErrorActionPreference = "Stop"
Add-Type -AssemblyName System.Drawing

$root = Split-Path -Parent $PSScriptRoot
$iconsDir = Join-Path $root "src-tauri\icons"
$shadesPath = Join-Path $iconsDir "app-icon-source.png"
$idlePath = Join-Path $root "public\sprites\idle.png"

function New-RoundedRectPath([float]$x, [float]$y, [float]$w, [float]$h, [float]$r) {
    $p = New-Object System.Drawing.Drawing2D.GraphicsPath
    $d = $r * 2
    $p.AddArc($x, $y, $d, $d, 180, 90)
    $p.AddArc($x + $w - $d, $y, $d, $d, 270, 90)
    $p.AddArc($x + $w - $d, $y + $h - $d, $d, $d, 0, 90)
    $p.AddArc($x, $y + $h - $d, $d, $d, 90, 90)
    $p.CloseFigure()
    return $p
}

function Set-HighQuality([System.Drawing.Graphics]$g) {
    $g.SmoothingMode = [System.Drawing.Drawing2D.SmoothingMode]::AntiAlias
    $g.InterpolationMode = [System.Drawing.Drawing2D.InterpolationMode]::HighQualityBicubic
    $g.PixelOffsetMode = [System.Drawing.Drawing2D.PixelOffsetMode]::HighQuality
    $g.TextRenderingHint = [System.Drawing.Text.TextRenderingHint]::AntiAliasGridFit
}

function Draw-ViweBadge([System.Drawing.Graphics]$g, [System.Drawing.Image]$shades, [float]$x, [float]$y, [float]$size, [bool]$withInstallArrow) {
    $pad = $size * 0.04
    $bx = $x + $pad
    $by = $y + $pad
    $bw = $size - $pad * 2
    $bh = $size - $pad * 2
    $rad = $bw * 0.24

    $path = New-RoundedRectPath $bx $by $bw $bh $rad
    $rect = New-Object System.Drawing.RectangleF($bx, $by, $bw, $bh)

    # Obsidian noir gradient background
    $bgBrush = New-Object System.Drawing.Drawing2D.LinearGradientBrush(
        $rect,
        [System.Drawing.Color]::FromArgb(255, 22, 28, 34),
        [System.Drawing.Color]::FromArgb(255, 11, 16, 15),
        135
    )
    $g.FillPath($bgBrush, $path)

    # Subtle emerald glow behind the shades
    $glowPath = New-Object System.Drawing.Drawing2D.GraphicsPath
    $glowPath.AddEllipse($bx + $bw * 0.08, $by + $bh * 0.14, $bw * 0.84, $bh * 0.72)
    $glowBrush = New-Object System.Drawing.Drawing2D.PathGradientBrush($glowPath)
    $glowBrush.CenterColor = [System.Drawing.Color]::FromArgb(115, 102, 224, 68)
    $glowBrush.SurroundColors = @([System.Drawing.Color]::FromArgb(0, 48, 120, 32))
    $g.FillPath($glowBrush, $glowPath)

    # Crisp neon-green rim
    $rimBrush = New-Object System.Drawing.Drawing2D.LinearGradientBrush(
        $rect,
        [System.Drawing.Color]::FromArgb(255, 118, 238, 78),
        [System.Drawing.Color]::FromArgb(255, 52, 128, 30),
        135
    )
    $rimPen = New-Object System.Drawing.Pen($rimBrush, [Math]::Max(1.5, $size * 0.032))
    $g.DrawPath($rimPen, $path)

    # Draw shades icon centered (invert/brighten slightly via soft white pill or clean contrast)
    $sw = $bw * 0.76
    $sh = $bh * 0.76
    $sx = $bx + ($bw - $sw) / 2
    $sy = $by + ($bh - $sh) / 2 - ($size * 0.02)
    # Soft white halo behind black shades so they pop on dark obsidian
    $haloPath = New-Object System.Drawing.Drawing2D.GraphicsPath
    $haloPath.AddEllipse($bx + $bw * 0.12, $by + $bh * 0.24, $bw * 0.76, $bh * 0.50)
    $haloBrush = New-Object System.Drawing.Drawing2D.PathGradientBrush($haloPath)
    $haloBrush.CenterColor = [System.Drawing.Color]::FromArgb(220, 232, 255, 224)
    $haloBrush.SurroundColors = @([System.Drawing.Color]::FromArgb(0, 140, 230, 110))
    $g.FillPath($haloBrush, $haloPath)
    $g.DrawImage($shades, $sx, $sy, $sw, $sh)

    if ($withInstallArrow) {
        # Sleek green download/install pill in bottom-right corner (with clean margin)
        $as = $size * 0.31
        $ax = $bx + $bw - $as * 1.02
        $ay = $by + $bh - $as * 1.02
        $circleRect = New-Object System.Drawing.RectangleF($ax, $ay, $as, $as)
        $darkOutline = New-Object System.Drawing.SolidBrush([System.Drawing.Color]::FromArgb(255, 13, 17, 21))
        $g.FillEllipse($darkOutline, $ax - $size * 0.025, $ay - $size * 0.025, $as + $size * 0.05, $as + $size * 0.05)

        $pillBrush = New-Object System.Drawing.Drawing2D.LinearGradientBrush(
            $circleRect,
            [System.Drawing.Color]::FromArgb(255, 118, 240, 82),
            [System.Drawing.Color]::FromArgb(255, 48, 152, 34),
            90
        )
        $g.FillEllipse($pillBrush, $circleRect)

        # Crisp white down-arrow
        $penW = [Math]::Max(1.6, $as * 0.13)
        $arrowPen = New-Object System.Drawing.Pen([System.Drawing.Color]::FromArgb(255, 12, 18, 14), $penW)
        $arrowPen.StartCap = [System.Drawing.Drawing2D.LineCap]::Round
        $arrowPen.EndCap = [System.Drawing.Drawing2D.LineCap]::Round
        $arrowPen.LineJoin = [System.Drawing.Drawing2D.LineJoin]::Round
        $cx = $ax + $as * 0.5
        $topY = $ay + $as * 0.27
        $botY = $ay + $as * 0.67
        $g.DrawLine($arrowPen, $cx, $topY, $cx, $botY)
        $g.DrawLine($arrowPen, $cx - $as * 0.19, $botY - $as * 0.17, $cx, $botY)
        $g.DrawLine($arrowPen, $cx + $as * 0.19, $botY - $as * 0.17, $cx, $botY)

        $darkOutline.Dispose(); $pillBrush.Dispose(); $arrowPen.Dispose()
    }

    $path.Dispose(); $bgBrush.Dispose(); $glowPath.Dispose(); $glowBrush.Dispose()
    $rimBrush.Dispose(); $rimPen.Dispose(); $haloPath.Dispose(); $haloBrush.Dispose()
}

function Save-MultiSizeIco([System.Drawing.Image]$shades, [string]$icoPath, [string]$previewPngPath) {
    $sizes = @(16, 32, 48, 64, 128, 256)
    $pngChunks = @()
    foreach ($sz in $sizes) {
        $bmp = New-Object System.Drawing.Bitmap($sz, $sz, [System.Drawing.Imaging.PixelFormat]::Format32bppArgb)
        $g = [System.Drawing.Graphics]::FromImage($bmp)
        Set-HighQuality $g
        $g.Clear([System.Drawing.Color]::Transparent)
        Draw-ViweBadge $g $shades 0 0 $sz $true
        $g.Dispose()
        if ($sz -eq 256 -and $previewPngPath) {
            $bmp.Save($previewPngPath, [System.Drawing.Imaging.ImageFormat]::Png)
        }
        $ms = New-Object System.IO.MemoryStream
        $bmp.Save($ms, [System.Drawing.Imaging.ImageFormat]::Png)
        $pngChunks += ,($sz, $ms.ToArray())
        $ms.Dispose()
        $bmp.Dispose()
    }

    $fs = [System.IO.File]::Create($icoPath)
    $bw = New-Object System.IO.BinaryWriter($fs)
    # ICONDIR header
    $bw.Write([UInt16]0)
    $bw.Write([UInt16]1)
    $bw.Write([UInt16]$pngChunks.Count)
    $offset = 6 + 16 * $pngChunks.Count
    foreach ($item in $pngChunks) {
        $sz = $item[0]
        $bytes = $item[1]
        $dim = if ($sz -ge 256) { [Byte]0 } else { [Byte]$sz }
        $bw.Write($dim)
        $bw.Write($dim)
        $bw.Write([Byte]0)
        $bw.Write([Byte]0)
        $bw.Write([UInt16]1)
        $bw.Write([UInt16]32)
        $bw.Write([UInt32]$bytes.Length)
        $bw.Write([UInt32]$offset)
        $offset += $bytes.Length
    }
    foreach ($item in $pngChunks) {
        $bw.Write($item[1])
    }
    $bw.Close()
    $fs.Close()
}

function Save-24BitBmp([System.Drawing.Bitmap]$src, [string]$outPath) {
    $bmp24 = New-Object System.Drawing.Bitmap($src.Width, $src.Height, [System.Drawing.Imaging.PixelFormat]::Format24bppRgb)
    $g = [System.Drawing.Graphics]::FromImage($bmp24)
    $g.DrawImage($src, 0, 0, $src.Width, $src.Height)
    $g.Dispose()
    $bmp24.Save($outPath, [System.Drawing.Imaging.ImageFormat]::Bmp)
    $bmp24.Dispose()
}

function Draw-SidebarPanel([System.Drawing.Graphics]$g, [System.Drawing.Image]$idle, [int]$w, [int]$h) {
    $rect = New-Object System.Drawing.Rectangle(0, 0, $w, $h)
    $bg = New-Object System.Drawing.Drawing2D.LinearGradientBrush(
        $rect,
        [System.Drawing.Color]::FromArgb(255, 14, 18, 22),
        [System.Drawing.Color]::FromArgb(255, 16, 30, 20),
        125
    )
    $g.FillRectangle($bg, $rect)

    # Top neon accent strip
    $topBar = New-Object System.Drawing.Drawing2D.LinearGradientBrush(
        (New-Object System.Drawing.Rectangle(0, 0, $w, 4)),
        [System.Drawing.Color]::FromArgb(255, 118, 240, 82),
        [System.Drawing.Color]::FromArgb(255, 52, 136, 34),
        0
    )
    $g.FillRectangle($topBar, 0, 0, $w, 4)

    # Soft emerald spotlight behind character
    $spot = New-Object System.Drawing.Drawing2D.GraphicsPath
    $spot.AddEllipse(-10, 62, $w + 20, 210)
    $spotBrush = New-Object System.Drawing.Drawing2D.PathGradientBrush($spot)
    $spotBrush.CenterColor = [System.Drawing.Color]::FromArgb(95, 102, 224, 68)
    $spotBrush.SurroundColors = @([System.Drawing.Color]::FromArgb(0, 14, 24, 18))
    $g.FillPath($spotBrush, $spot)

    # Subtle grid/horizon floor line under her feet
    $floorPen = New-Object System.Drawing.Pen([System.Drawing.Color]::FromArgb(90, 110, 231, 72), 1.5)
    $g.DrawLine($floorPen, 18, 266, $w - 18, 266)

    # Brand header
    $titleFont = New-Object System.Drawing.Font("Segoe UI", 14, [System.Drawing.FontStyle]::Bold)
    $subFont = New-Object System.Drawing.Font("Segoe UI", 7.5, [System.Drawing.FontStyle]::Regular)
    $whiteBrush = New-Object System.Drawing.SolidBrush([System.Drawing.Color]::FromArgb(255, 244, 248, 244))
    $greenBrush = New-Object System.Drawing.SolidBrush([System.Drawing.Color]::FromArgb(255, 126, 236, 92))
    $silverBrush = New-Object System.Drawing.SolidBrush([System.Drawing.Color]::FromArgb(200, 178, 192, 182))
    $sf = New-Object System.Drawing.StringFormat
    $sf.Alignment = [System.Drawing.StringAlignment]::Center

    $g.DrawString("BLACK CAT", $titleFont, $whiteBrush, ($w / 2), 18, $sf)
    $g.DrawString("AI COMPANION", $subFont, $greenBrush, ($w / 2), 42, $sf)

    # Full-body character sprite centered
    $targetH = 200
    $scale = $targetH / [float]$idle.Height
    $cw = [int]([Math]::Round($idle.Width * $scale))
    $ch = $targetH
    $cx = [int](($w - $cw) / 2)
    $cy = 68
    $g.DrawImage($idle, $cx, $cy, $cw, $ch)

    # Footer tagline
    $g.DrawString("Lao-first Desktop AI", $subFont, $silverBrush, ($w / 2), 278, $sf)

    # Right edge hairline divider
    $divPen = New-Object System.Drawing.Pen([System.Drawing.Color]::FromArgb(140, 74, 168, 48), 1)
    $g.DrawLine($divPen, $w - 1, 0, $w - 1, $h)

    $bg.Dispose(); $topBar.Dispose(); $spot.Dispose(); $spotBrush.Dispose(); $floorPen.Dispose()
    $titleFont.Dispose(); $subFont.Dispose(); $whiteBrush.Dispose(); $greenBrush.Dispose(); $silverBrush.Dispose(); $sf.Dispose(); $divPen.Dispose()
}

$shades = [System.Drawing.Image]::FromFile($shadesPath)
$idle = [System.Drawing.Image]::FromFile($idlePath)

try {
    # 1. Multi-resolution installer.ico + preview PNG
    $icoPath = Join-Path $iconsDir "installer.ico"
    $icoPreview = Join-Path $iconsDir "installer-preview.png"
    Save-MultiSizeIco $shades $icoPath $icoPreview

    # 2. NSIS Sidebar (164 x 314)
    $nsisSide = New-Object System.Drawing.Bitmap(164, 314, [System.Drawing.Imaging.PixelFormat]::Format32bppArgb)
    $g = [System.Drawing.Graphics]::FromImage($nsisSide)
    Set-HighQuality $g
    Draw-SidebarPanel $g $idle 164 314
    $g.Dispose()
    Save-24BitBmp $nsisSide (Join-Path $iconsDir "nsis-sidebar.bmp")
    $nsisSide.Save((Join-Path $iconsDir "nsis-sidebar-preview.png"), [System.Drawing.Imaging.ImageFormat]::Png)
    $nsisSide.Dispose()

    # 3. NSIS Header (150 x 57)
    $nsisHead = New-Object System.Drawing.Bitmap(150, 57, [System.Drawing.Imaging.PixelFormat]::Format32bppArgb)
    $g = [System.Drawing.Graphics]::FromImage($nsisHead)
    Set-HighQuality $g
    $hRect = New-Object System.Drawing.Rectangle(0, 0, 150, 57)
    $hBg = New-Object System.Drawing.Drawing2D.LinearGradientBrush(
        $hRect,
        [System.Drawing.Color]::FromArgb(255, 15, 20, 24),
        [System.Drawing.Color]::FromArgb(255, 20, 34, 24),
        0
    )
    $g.FillRectangle($hBg, $hRect)
    $accent = New-Object System.Drawing.SolidBrush([System.Drawing.Color]::FromArgb(255, 102, 224, 68))
    $g.FillRectangle($accent, 0, 54, 150, 3)
    Draw-ViweBadge $g $shades 8 6 44 $false
    $hf = New-Object System.Drawing.Font("Segoe UI", 10.5, [System.Drawing.FontStyle]::Bold)
    $sf2 = New-Object System.Drawing.Font("Segoe UI", 7.2, [System.Drawing.FontStyle]::Regular)
    $wb = New-Object System.Drawing.SolidBrush([System.Drawing.Color]::FromArgb(255, 244, 248, 244))
    $gb = New-Object System.Drawing.SolidBrush([System.Drawing.Color]::FromArgb(255, 132, 236, 98))
    $g.DrawString("Black Cat", $hf, $wb, 58, 12)
    $g.DrawString("Setup", $sf2, $gb, 59, 31)
    $g.Dispose(); $hBg.Dispose(); $accent.Dispose(); $hf.Dispose(); $sf2.Dispose(); $wb.Dispose(); $gb.Dispose()
    Save-24BitBmp $nsisHead (Join-Path $iconsDir "nsis-header.bmp")
    $nsisHead.Dispose()

    # 4. WiX Dialog (493 x 312): left 164px dark panel + clean white right pane for WiX text
    $wixDlg = New-Object System.Drawing.Bitmap(493, 312, [System.Drawing.Imaging.PixelFormat]::Format32bppArgb)
    $g = [System.Drawing.Graphics]::FromImage($wixDlg)
    Set-HighQuality $g
    $g.Clear([System.Drawing.Color]::White)
    Draw-SidebarPanel $g $idle 164 312
    $g.Dispose()
    Save-24BitBmp $wixDlg (Join-Path $iconsDir "wix-dialog.bmp")
    $wixDlg.Dispose()

    # 5. WiX Banner (493 x 58): clean white left for WiX title + dark/badge right corner
    $wixBan = New-Object System.Drawing.Bitmap(493, 58, [System.Drawing.Imaging.PixelFormat]::Format32bppArgb)
    $g = [System.Drawing.Graphics]::FromImage($wixBan)
    Set-HighQuality $g
    $g.Clear([System.Drawing.Color]::White)
    $linePen = New-Object System.Drawing.Pen([System.Drawing.Color]::FromArgb(255, 102, 224, 68), 2)
    $g.DrawLine($linePen, 0, 56, 493, 56)
    Draw-ViweBadge $g $shades 440 6 44 $false
    $g.Dispose(); $linePen.Dispose()
    Save-24BitBmp $wixBan (Join-Path $iconsDir "wix-banner.bmp")
    $wixBan.Dispose()

    Write-Output "Generated installer.ico, nsis-sidebar.bmp, nsis-header.bmp, wix-dialog.bmp, wix-banner.bmp"
} finally {
    $shades.Dispose()
    $idle.Dispose()
}
