param(
    [string]$Exe = (Join-Path $PSScriptRoot '..\dist\counterstrike-win-x64\counterstrike.exe'),
    [string]$MapRoot = 'D:\SteamLibrary\steamapps\common\Half-Life',
    [string]$Out = (Join-Path $PSScriptRoot '..\..\.acceptance\cs7-window-lifecycle\verify-window.json')
)
$ErrorActionPreference = 'Stop'
Add-Type @"
using System;
using System.Runtime.InteropServices;
using System.Text;
public static class CsWinLifecycle {
    [StructLayout(LayoutKind.Sequential)] public struct RECT { public int Left, Top, Right, Bottom; }
    [DllImport("user32.dll")] public static extern bool GetClientRect(IntPtr hWnd, out RECT r);
    [DllImport("user32.dll")] public static extern bool SetWindowPos(IntPtr hWnd, IntPtr after, int x, int y, int cx, int cy, uint flags);
    [DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr hWnd, int cmd);
    [DllImport("user32.dll")] public static extern bool IsIconic(IntPtr hWnd);
    [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr hWnd);
    [DllImport("user32.dll")] public static extern bool PostMessage(IntPtr hWnd, uint msg, IntPtr w, IntPtr l);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern int GetClassNameW(IntPtr hWnd, StringBuilder s, int n);
    public delegate bool EnumProc(IntPtr hWnd, IntPtr lParam);
    [DllImport("user32.dll")] public static extern bool EnumWindows(EnumProc p, IntPtr lParam);
    public static IntPtr FindByClass(string cls) {
        IntPtr found = IntPtr.Zero;
        EnumWindows((h, l) => { var sb = new StringBuilder(256); GetClassNameW(h, sb, 256); if (sb.ToString() == cls) { found = h; return false; } return true; }, IntPtr.Zero);
        return found;
    }
}
"@
function Get-ClientSize([IntPtr]$h) {
    $r = New-Object CsWinLifecycle+RECT
    [void][CsWinLifecycle]::GetClientRect($h, [ref]$r)
    return @(($r.Right - $r.Left), ($r.Bottom - $r.Top))
}
function Wait-MainWindow($p) {
    for ($i = 0; $i -lt 150; $i++) {
        $p.Refresh()
        $handle = [CsWinLifecycle]::FindByClass('CounterStrikeWindow')
        if (-not $p.HasExited -and $handle -ne [IntPtr]::Zero -and [CsWinLifecycle]::IsWindowVisible($handle)) {
            return $handle
        }
        Start-Sleep -Milliseconds 100
    }
    throw 'counterstrike launch did not create the CounterStrikeWindow class window in 15s'
}
$exePath = [IO.Path]::GetFullPath($Exe)
if (-not (Test-Path -LiteralPath $exePath)) { throw "missing exe: $exePath" }
$outPath = [IO.Path]::GetFullPath($Out)
New-Item -ItemType Directory -Force -Path (Split-Path -Parent $outPath) | Out-Null
$rounds = @()
for ($round = 1; $round -le 2; $round++) {
    $summaryPath = Join-Path (Split-Path -Parent $outPath) "launch-$round-summary.json"
    if (Test-Path -LiteralPath $summaryPath) { Remove-Item -LiteralPath $summaryPath -Force }
    $psi = New-Object System.Diagnostics.ProcessStartInfo
    $psi.FileName = $exePath
    $psi.Arguments = "launch --path `"$MapRoot`" --map cs_italy --out `"$summaryPath`""
    $psi.UseShellExecute = $true
    $psi.RedirectStandardOutput = $false
    $psi.RedirectStandardError = $false
    $p = [System.Diagnostics.Process]::Start($psi)
    try {
        $h = Wait-MainWindow $p
        $initial = Get-ClientSize $h
        $aliveAfterCreate = -not $p.HasExited
        [void][CsWinLifecycle]::SetWindowPos($h, [IntPtr]::Zero, 0, 0, 900, 560, 6) # SWP_NOMOVE | SWP_NOZORDER
        Start-Sleep -Milliseconds 700
        $p.Refresh()
        $resized = Get-ClientSize $h
        $aliveAfterResize = -not $p.HasExited
        [void][CsWinLifecycle]::PostMessage($h, 0x0008, [IntPtr]::Zero, [IntPtr]::Zero) # WM_KILLFOCUS from external process
        Start-Sleep -Milliseconds 400
        $p.Refresh(); $aliveAfterKillFocus = -not $p.HasExited
        [void][CsWinLifecycle]::PostMessage($h, 0x0007, [IntPtr]::Zero, [IntPtr]::Zero) # WM_SETFOCUS
        Start-Sleep -Milliseconds 400
        $p.Refresh(); $aliveAfterSetFocus = -not $p.HasExited
        [void][CsWinLifecycle]::ShowWindow($h, 6) # SW_MINIMIZE
        Start-Sleep -Milliseconds 900
        $p.Refresh(); $iconicWhenMinimized = [CsWinLifecycle]::IsIconic($h); $aliveWhenMinimized = -not $p.HasExited
        [void][CsWinLifecycle]::ShowWindow($h, 9) # SW_RESTORE
        Start-Sleep -Milliseconds 900
        $p.Refresh(); $iconicAfterRestore = [CsWinLifecycle]::IsIconic($h); $aliveAfterRestore = -not $p.HasExited
        [void][CsWinLifecycle]::PostMessage($h, 0x0010, [IntPtr]::Zero, [IntPtr]::Zero) # WM_CLOSE
        $exited = $p.WaitForExit(10000)
        if (-not $exited) { $p.Kill(); throw "launch round $round did not exit after WM_CLOSE" }
        $p.WaitForExit()
        $p.Refresh()
        $exitCode = $p.ExitCode
        $launchJson = if (Test-Path -LiteralPath $summaryPath) { [string](Get-Content -LiteralPath $summaryPath -Raw) } else { '' }
        if ($null -eq $launchJson) { $launchJson = '' }
        $launch = if ($launchJson.Trim().Length -gt 0) { $launchJson | ConvertFrom-Json } else { $null }
        $launchErr = ''
        $miniPolls = if ($null -ne $launch) { [int]$launch.minimized_poll_ticks } else { 0 }
        $miniPresented = if ($null -ne $launch) { [int]$launch.minimized_presented_frames } else { -1 }
        $resizeRebuilds = if ($null -ne $launch) { [int]$launch.resize_rebuilds } else { 0 }
        $afterResume = if ($null -ne $launch) { [int]$launch.presented_after_resume } else { 0 }
        $presentedFrames = if ($null -ne $launch) { [int]$launch.presented_frames } else { 0 }
        $quitClosed = if ($null -ne $launch) { [string]$launch.quit_reason -eq 'closed' } else { $false }
        $summarySizeOk = if ($null -ne $launch) { ([int]$launch.width -eq $resized[0]) -and ([int]$launch.height -eq $resized[1]) } else { $false }
        $ok = $aliveAfterCreate -and $aliveAfterResize -and ($resized[0] -gt 0) -and ($resized[1] -gt 0) -and (($resized[0] -ne $initial[0]) -or ($resized[1] -ne $initial[1])) -and $aliveAfterKillFocus -and $aliveAfterSetFocus -and $iconicWhenMinimized -and $aliveWhenMinimized -and (-not $iconicAfterRestore) -and $aliveAfterRestore -and ($exitCode -eq 0) -and $quitClosed -and $summarySizeOk -and ($resizeRebuilds -ge 1) -and ($miniPolls -gt 0) -and ($miniPresented -eq 0) -and ($afterResume -ge 1) -and ($presentedFrames -ge 3)
        $rounds += [ordered]@{
            round = $round
            hwnd = $h.ToInt64()
            initial_client = $initial
            resized_client = $resized
            alive_after_create = $aliveAfterCreate
            alive_after_resize = $aliveAfterResize
            alive_after_kill_focus = $aliveAfterKillFocus
            alive_after_set_focus = $aliveAfterSetFocus
            iconic_when_minimized = $iconicWhenMinimized
            alive_when_minimized = $aliveWhenMinimized
            iconic_after_restore = $iconicAfterRestore
            alive_after_restore = $aliveAfterRestore
            exit_code = $exitCode
            quit_reason_closed = $quitClosed
            resize_rebuilds = $resizeRebuilds
            minimized_poll_ticks = $miniPolls
            minimized_presented_frames = $miniPresented
            presented_after_resume = $afterResume
            presented_frames = $presentedFrames
            summary_size_matches_client = $summarySizeOk
            launch_stdout = $launchJson
            launch_stderr = $launchErr
            passed = [bool]$ok
        }
    } finally {
        if (-not $p.HasExited) { $p.Kill(); $p.WaitForExit(5000) | Out-Null }
    }
}
$allPassed = ($rounds.Count -eq 2) -and (($rounds | Where-Object { -not $_.passed }).Count -eq 0)
$report = [ordered]@{
    schema = 'counterstrike.window-lifecycle-verify/v1'
    exe = $exePath
    map_root = $MapRoot
    rounds = $rounds
    passed = [bool]$allPassed
}
$report | ConvertTo-Json -Depth 8 | Set-Content -LiteralPath $outPath -Encoding utf8
$report | ConvertTo-Json -Depth 8 -Compress
if (-not $allPassed) { exit 1 }