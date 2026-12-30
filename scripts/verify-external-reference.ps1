#requires -Version 7.0
<#
.SYNOPSIS
  Capture the official Half-Life Counter-Strike runtime on cs_italy as an external dynamic reference.

.DESCRIPTION
  Runs the installed Valve hl.exe against a read-only mirror of the game content
  (root files are copied, content directories are junctions to the installed game)
  and captures the real Counter-Strike window client area with PrintWindow.
  This is an external dynamic reference capture, not an automated pixel-equivalence oracle:
  engine FOV, spectator camera and lighting differ from the product renderer.
#>
[CmdletBinding()]
param(
    [string]$HalfLifeRoot = $(if ($env:CS_REAL_MAP_ROOT) { $env:CS_REAL_MAP_ROOT } else { 'D:\SteamLibrary\steamapps\common\Half-Life' }),
    [string]$EvidenceDir = $(Join-Path (Split-Path -Parent $PSScriptRoot) '..\.acceptance\cs7-external-dynamic'),
    [string]$ProductCapture = '',
    [int]$Width = 1280,
    [int]$Height = 720,
    [int]$TimeoutSeconds = 30
)

$ErrorActionPreference = 'Stop'
$repoRoot = Split-Path -Parent $PSScriptRoot
$EvidenceDir = [IO.Path]::GetFullPath($EvidenceDir)
if ($EvidenceDir.StartsWith('C:\') -or $EvidenceDir.StartsWith('c:\')) {
    throw "EvidenceDir must stay off the C: drive: $EvidenceDir"
}

$hlExe = Join-Path $HalfLifeRoot 'hl.exe'
$cstrikeDir = Join-Path $HalfLifeRoot 'cstrike'
$valveDir = Join-Path $HalfLifeRoot 'valve'
$mapFile = Join-Path $cstrikeDir 'maps\cs_italy.bsp'
foreach ($required in @($hlExe, $cstrikeDir, $valveDir, $mapFile)) {
    if (-not (Test-Path -LiteralPath $required)) {
        throw "Missing official Half-Life resource: $required"
    }
}

New-Item -ItemType Directory -Force -Path $EvidenceDir | Out-Null
$mirror = Join-Path $EvidenceDir 'mirror'
if (Test-Path -LiteralPath $mirror) {
    Remove-Item -LiteralPath $mirror -Recurse -Force
}
New-Item -ItemType Directory -Force -Path $mirror | Out-Null

# The official engine writes config/logs next to the game root. Keep every write in
# the mirror: copy the root files and junction only the read-only content subtrees.
Get-ChildItem -LiteralPath $HalfLifeRoot -File | ForEach-Object {
    Copy-Item -LiteralPath $_.FullName -Destination (Join-Path $mirror $_.Name) -Force
}
foreach ($gameDir in @($valveDir, $cstrikeDir)) {
    $name = Split-Path -Leaf $gameDir
    $dst = Join-Path $mirror $name
    New-Item -ItemType Directory -Force -Path $dst | Out-Null
    Get-ChildItem -LiteralPath $gameDir -File | ForEach-Object {
        Copy-Item -LiteralPath $_.FullName -Destination (Join-Path $dst $_.Name) -Force
    }
    Get-ChildItem -LiteralPath $gameDir -Directory | ForEach-Object {
        New-Item -ItemType Junction -Path (Join-Path $dst $_.Name) -Target $_.FullName | Out-Null
    }
}

Add-Type @"
using System;
using System.Runtime.InteropServices;
using System.Text;
public static class CsExternalReferenceNative {
    public delegate bool EnumProc(IntPtr h, IntPtr l);
    [DllImport("user32.dll")] public static extern bool EnumWindows(EnumProc cb, IntPtr l);
    [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern int GetWindowTextW(IntPtr h, StringBuilder s, int n);
    [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h);
    [DllImport("user32.dll")] public static extern bool PrintWindow(IntPtr h, IntPtr hdc, uint flags);
    [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out RECT r);
    [DllImport("user32.dll")] public static extern bool GetClientRect(IntPtr h, out RECT r);
    [DllImport("user32.dll")] public static extern bool ClientToScreen(IntPtr h, ref POINT p);
    [DllImport("user32.dll")] public static extern IntPtr SetThreadDpiAwarenessContext(IntPtr c);
    [StructLayout(LayoutKind.Sequential)] public struct RECT { public int L, T, R, B; }
    [StructLayout(LayoutKind.Sequential)] public struct POINT { public int X, Y; }
    public static IntPtr Find(uint pid) {
        IntPtr res = IntPtr.Zero;
        EnumProc top = (h, l) => {
            uint p; GetWindowThreadProcessId(h, out p);
            if (p == pid && IsWindowVisible(h)) {
                var t = new StringBuilder(1024);
                GetWindowTextW(h, t, 1024);
                if (t.ToString() == "Counter-Strike") res = h;
            }
            return true;
        };
        EnumWindows(top, IntPtr.Zero);
        return res;
    }
}
"@

Add-Type -AssemblyName System.Drawing
$proc = Start-Process -FilePath (Join-Path $mirror 'hl.exe') `
    -ArgumentList "-game cstrike -windowed -width $Width -height $Height -console +map cs_italy" `
    -WorkingDirectory $mirror -PassThru

$windowHandle = [IntPtr]::Zero
$sideBySidePath = $null
$oldDpi = [CsExternalReferenceNative]::SetThreadDpiAwarenessContext([IntPtr]-4)
try {
    $deadline = (Get-Date).AddSeconds($TimeoutSeconds)
    while ((Get-Date) -lt $deadline) {
        $candidate = Get-Process -Id $proc.Id -ErrorAction SilentlyContinue
        if (-not $candidate) { break }
        $windowHandle = [CsExternalReferenceNative]::Find([uint32]$proc.Id)
        if ($windowHandle -ne [IntPtr]::Zero) {
            Start-Sleep -Seconds 6
            $windowHandle = [CsExternalReferenceNative]::Find([uint32]$proc.Id)
            if ($windowHandle -ne [IntPtr]::Zero) { break }
        }
        Start-Sleep -Milliseconds 250
    }

    if ($windowHandle -eq [IntPtr]::Zero) {
        throw 'Counter-Strike visible window was not observed'
    }

    $wr = New-Object CsExternalReferenceNative+RECT
    $cr = New-Object CsExternalReferenceNative+RECT
    [CsExternalReferenceNative]::GetWindowRect($windowHandle, [ref]$wr) | Out-Null
    [CsExternalReferenceNative]::GetClientRect($windowHandle, [ref]$cr) | Out-Null
    $windowW = $wr.R - $wr.L
    $windowH = $wr.B - $wr.T
    $clientW = $cr.R - $cr.L
    $clientH = $cr.B - $cr.T
    $origin = New-Object CsExternalReferenceNative+POINT
    [CsExternalReferenceNative]::ClientToScreen($windowHandle, [ref]$origin) | Out-Null

    $full = New-Object System.Drawing.Bitmap $windowW, $windowH
    $g = [System.Drawing.Graphics]::FromImage($full)
    $hdc = $g.GetHdc()
    $printed = [CsExternalReferenceNative]::PrintWindow($windowHandle, $hdc, 2)
    $g.ReleaseHdc($hdc)
    $g.Dispose()
    if (-not $printed) { throw 'PrintWindow failed' }

    $client = New-Object System.Drawing.Bitmap $clientW, $clientH
    $cg = [System.Drawing.Graphics]::FromImage($client)
    $srcRect = New-Object System.Drawing.Rectangle ($origin.X - $wr.L), ($origin.Y - $wr.T), $clientW, $clientH
    $dstRect = New-Object System.Drawing.Rectangle 0, 0, $clientW, $clientH
    $cg.DrawImage($full, $dstRect, $srcRect, [System.Drawing.GraphicsUnit]::Pixel)
    $cg.Dispose()
    $full.Dispose()

    $screenshotPath = Join-Path $EvidenceDir 'hl-cs_italy.png'
    $client.Save($screenshotPath, [System.Drawing.Imaging.ImageFormat]::Png)

    $colors = [System.Collections.Generic.HashSet[int]]::new()
    $samples = 0
    $sumLuma = 0.0
    $nonBlack = 0
    for ($y = 0; $y -lt $clientH; $y += 4) {
        for ($x = 0; $x -lt $clientW; $x += 4) {
            $p = $client.GetPixel($x, $y)
            [void]$colors.Add(($p.R -shl 16) -bor ($p.G -shl 8) -bor $p.B)
            $luma = 0.2126 * $p.R + 0.7152 * $p.G + 0.0722 * $p.B
            $sumLuma += $luma
            if ($luma -gt 8.0) { $nonBlack++ }
            $samples++
        }
    }
    $client.Dispose()

    if ($ProductCapture -and (Test-Path -LiteralPath $ProductCapture)) {
        $sideBySidePath = Join-Path $EvidenceDir 'side-by-side-product-vs-official.jpg'
        $product = [System.Drawing.Image]::FromFile([IO.Path]::GetFullPath($ProductCapture))
        try {
            $comboH = [Math]::Max($product.Height, $clientH)
            $combo = New-Object System.Drawing.Bitmap ($product.Width + $clientW), $comboH
            $cgr = [System.Drawing.Graphics]::FromImage($combo)
            $cgr.Clear([System.Drawing.Color]::Black)
            $cgr.DrawImage($product, 0, 0)
            $officialReload = [System.Drawing.Image]::FromFile($screenshotPath)
            try { $cgr.DrawImage($officialReload, $product.Width, 0) } finally { $officialReload.Dispose() }
            $cgr.Dispose()
            $jpegCodec = [System.Drawing.Imaging.ImageCodecInfo]::GetImageEncoders() | Where-Object { $_.MimeType -eq 'image/jpeg' } | Select-Object -First 1
            $encoderParams = New-Object System.Drawing.Imaging.EncoderParameters 1
            $encoderParams.Param[0] = New-Object System.Drawing.Imaging.EncoderParameter ([System.Drawing.Imaging.Encoder]::Quality), ([long]85)
            $combo.Save($sideBySidePath, $jpegCodec, $encoderParams)
            $combo.Dispose()
        } finally {
            $product.Dispose()
        }
    }
} finally {
    [CsExternalReferenceNative]::SetThreadDpiAwarenessContext($oldDpi) | Out-Null
    Get-Process -Id $proc.Id -ErrorAction SilentlyContinue | ForEach-Object {
        if (-not $_.HasExited) {
            $_.Kill()
            $_.WaitForExit(5000) | Out-Null
        }
    }
}

$sha = (Get-FileHash -LiteralPath $screenshotPath -Algorithm SHA256).Hash.ToLowerInvariant()
$hlInfo = (Get-Item -LiteralPath $hlExe).VersionInfo
$report = [ordered]@{
    schema = 'counterstrike.acceptance.external-dynamic/v1'
    generated_at = (Get-Date).ToString('o')
    scope = 'Official Valve Half-Life Counter-Strike runtime dynamic reference capture; not an automated pixel-equivalence assertion'
    runtime = [ordered]@{
        product = $hlInfo.ProductName
        file_description = $hlInfo.FileDescription
        file_version = $hlInfo.FileVersion
        executable = [IO.Path]::GetFullPath($hlExe)
        executable_sha256 = (Get-FileHash -LiteralPath $hlExe -Algorithm SHA256).Hash.ToLowerInvariant()
    }
    content_root = [IO.Path]::GetFullPath($HalfLifeRoot)
    mirror_root = $mirror
    map = 'cs_italy'
    command = "hl.exe -game cstrike -windowed -width $Width -height $Height -console +map cs_italy"
    observed = [ordered]@{
        window_title = 'Counter-Strike'
        window_visible = $true
        window_width = $windowW
        window_height = $windowH
        client_width = $clientW
        client_height = $clientH
        print_window_ok = $printed
        screenshot = $screenshotPath
        screenshot_sha256 = $sha
        sampled_points = $samples
        distinct_colors = $colors.Count
        mean_luma = [Math]::Round(($sumLuma / $samples), 3)
        nonblack_ratio = [Math]::Round(($nonBlack / $samples), 4)
    }
    product_capture = if ($ProductCapture) { [IO.Path]::GetFullPath($ProductCapture) } else { $null }
    side_by_side = $sideBySidePath
    checks = [ordered]@{
        official_runtime_present = $true
        map_present = $true
        visible_window = $true
        client_size_matches_requested = (($clientW -eq $Width) -and ($clientH -eq $Height))
        non_blank_client_frame = ($colors.Count -ge 64 -and ($sumLuma / $samples) -gt 5.0 -and ($nonBlack / $samples) -gt 0.5)
        screenshot_sha256_recorded = ($sha.Length -eq 64)
    }
    passed = $false
}
$report.passed = ($report.checks.Values | Where-Object { -not $_ }).Count -eq 0
if (-not $report.passed) {
    $report | ConvertTo-Json -Depth 8 | Set-Content -LiteralPath (Join-Path $EvidenceDir 'verify-external-reference.json') -Encoding UTF8
    throw 'External dynamic reference checks failed'
}
$report | ConvertTo-Json -Depth 8 | Set-Content -LiteralPath (Join-Path $EvidenceDir 'verify-external-reference.json') -Encoding UTF8
$report | ConvertTo-Json -Depth 8