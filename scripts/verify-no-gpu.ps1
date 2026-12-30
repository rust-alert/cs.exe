#requires -Version 7.0
<#
.SYNOPSIS
  Verify the installed product's process-level diagnostic and non-zero exit when no hardware GPU is available.

.DESCRIPTION
  Temporarily disables the host's hardware display adapter through PnP, runs the installed
  product CLI capture/launch commands, records exit codes and diagnostics, then always
  re-enables the adapter. Must be run from an elevated shell. Virtual display adapters remain
  present but are software adapters refused by the DX12 backend.
#>
[CmdletBinding()]
param(
    [string]$ProductExe = $(Join-Path (Split-Path -Parent $PSScriptRoot) 'dist\counterstrike-win-x64\counterstrike.exe'),
    [string]$ContentRoot = $(if ($env:CS_REAL_MAP_ROOT) { $env:CS_REAL_MAP_ROOT } else { 'D:\SteamLibrary\steamapps\common\Half-Life' }),
    [string]$EvidenceDir = $(Join-Path (Split-Path -Parent $PSScriptRoot) '..\.acceptance\cs7-no-gpu'),
    [string]$AdapterInstanceId = ''
)

$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $false
$EvidenceDir = [IO.Path]::GetFullPath($EvidenceDir)
if ($EvidenceDir.StartsWith('C:\') -or $EvidenceDir.StartsWith('c:\')) { throw "EvidenceDir must stay off C: drive: $EvidenceDir" }
New-Item -ItemType Directory -Force -Path $EvidenceDir | Out-Null

if (-not (Test-Path -LiteralPath $ProductExe)) { throw "Missing product executable: $ProductExe" }
if (-not (Test-Path -LiteralPath (Join-Path $ContentRoot 'hl.exe'))) { throw "Missing Half-Life content root: $ContentRoot" }

if (-not $AdapterInstanceId) {
    $adapter = Get-PnpDevice -Class Display -Status OK | Where-Object { $_.InstanceId -like 'PCI\*' } | Select-Object -First 1
    if (-not $adapter) { throw 'No started PCI display adapter found to disable' }
    $AdapterInstanceId = $adapter.InstanceId
}
$adapterInfo = Get-PnpDevice -InstanceId $AdapterInstanceId -ErrorAction Stop
$productSha = (Get-FileHash -LiteralPath $ProductExe -Algorithm SHA256).Hash.ToLowerInvariant()

$captureOut = Join-Path $EvidenceDir 'capture-failure.json'
$launchOut = Join-Path $EvidenceDir 'launch-failure.json'
$captureStdout = Join-Path $EvidenceDir 'capture-stdout.txt'
$captureStderr = Join-Path $EvidenceDir 'capture-stderr.txt'
$launchStdout = Join-Path $EvidenceDir 'launch-stdout.txt'
$launchStderr = Join-Path $EvidenceDir 'launch-stderr.txt'
foreach ($p in @($captureOut, $launchOut, $captureStdout, $captureStderr, $launchStdout, $launchStderr)) {
    Remove-Item -LiteralPath $p -Force -ErrorAction SilentlyContinue
}

function Set-AdapterState {
    param([ValidateSet('disable', 'enable')][string]$Action, [string]$Id)
    $output = & pnputil "/$Action-device" $Id 2>&1 | Out-String
    return [ordered]@{ exit_code = $LASTEXITCODE; output = $output.Trim() }
}

function Wait-AdapterStarted {
    param([string]$Id, [int]$Seconds = 20)
    $deadline = (Get-Date).AddSeconds($Seconds)
    do {
        $d = Get-PnpDevice -InstanceId $Id -ErrorAction SilentlyContinue
        if ($d -and $d.Status -eq 'OK') { return $true }
        Start-Sleep -Milliseconds 500
    } while ((Get-Date) -lt $deadline)
    return $false
}

$disabledByUs = $false
$reenabled = $false
$statusDuringRun = $null
$disableResult = $null
$enableResult = $null
$captureResult = $null
$launchResult = $null
$errorText = $null

try {
    $disableResult = Set-AdapterState -Action disable -Id $AdapterInstanceId
    if ($disableResult.exit_code -ne 0) { throw "pnputil disable failed: $($disableResult.output)" }
    $disabledByUs = $true
    Start-Sleep -Seconds 2
    $statusDuringRun = (Get-PnpDevice -InstanceId $AdapterInstanceId -ErrorAction Stop).Status

    & $ProductExe capture --path $ContentRoot --map cs_italy --out $captureOut 1>$captureStdout 2>$captureStderr
    $captureExit = $LASTEXITCODE
    $captureResult = [ordered]@{
        command = "counterstrike capture --path $ContentRoot --map cs_italy --out $captureOut"
        exit_code = $captureExit
        stdout = ((Get-Content -LiteralPath $captureStdout -Raw -ErrorAction SilentlyContinue) ?? '').Trim()
        stderr = ((Get-Content -LiteralPath $captureStderr -Raw -ErrorAction SilentlyContinue) ?? '').Trim()
        output_file_written = (Test-Path -LiteralPath $captureOut)
    }

    & $ProductExe launch --path $ContentRoot --map cs_italy --frames 1 --out $launchOut 1>$launchStdout 2>$launchStderr
    $launchExit = $LASTEXITCODE
    $launchResult = [ordered]@{
        command = "counterstrike launch --path $ContentRoot --map cs_italy --frames 1 --out $launchOut"
        exit_code = $launchExit
        stdout = ((Get-Content -LiteralPath $launchStdout -Raw -ErrorAction SilentlyContinue) ?? '').Trim()
        stderr = ((Get-Content -LiteralPath $launchStderr -Raw -ErrorAction SilentlyContinue) ?? '').Trim()
        output_file_written = (Test-Path -LiteralPath $launchOut)
    }
} catch {
    $errorText = $_.Exception.Message
} finally {
    if ($disabledByUs) {
        $enableResult = Set-AdapterState -Action enable -Id $AdapterInstanceId
        $reenabled = ($enableResult.exit_code -eq 0) -and (Wait-AdapterStarted -Id $AdapterInstanceId)
    }
}

$captureDiag = if ($captureResult) { ($captureResult.stdout + "`n" + $captureResult.stderr) } else { '' }
$launchDiag = if ($launchResult) { ($launchResult.stdout + "`n" + $launchResult.stderr) } else { '' }
$diagPattern = 'DX12 GPU 初始化失败'
$reasonPattern = 'only the software adapter|no DXGI adapter is available|D3D12CreateDevice'
$checks = [ordered]@{
    adapter_disable_command_ok = ($disableResult -and $disableResult.exit_code -eq 0)
    adapter_disabled_during_run = ($disabledByUs -and $captureResult -and $launchResult)
    capture_nonzero_exit = ($captureResult -and $captureResult.exit_code -ne 0)
    capture_has_gpu_diagnostic = (($captureDiag -match $diagPattern) -and ($captureDiag -match $reasonPattern))
    launch_nonzero_exit = ($launchResult -and $launchResult.exit_code -ne 0)
    launch_has_gpu_diagnostic = (($launchDiag -match $diagPattern) -and ($launchDiag -match $reasonPattern))
    adapter_reenabled_ok = $reenabled
    no_script_error = ($null -eq $errorText)
}
$passed = ($checks.Values | Where-Object { -not $_ }).Count -eq 0

$report = [ordered]@{
    schema = 'counterstrike.acceptance.no-gpu/v1'
    generated_at = (Get-Date).ToString('o')
    scope = 'Real host hardware display adapter disabled through PnP; process-level diagnostic and exit-code verification'
    product = [ordered]@{
        executable = [IO.Path]::GetFullPath($ProductExe)
        sha256 = $productSha
    }
    content_root = [IO.Path]::GetFullPath($ContentRoot)
    adapter = [ordered]@{
        instance_id = $AdapterInstanceId
        friendly_name = $adapterInfo.FriendlyName
        class = $adapterInfo.Class
        status_before = $adapterInfo.Status
        status_during_run = $statusDuringRun
        disabled_with_pnputil = $disabledByUs
        status_after_reenable = (Get-PnpDevice -InstanceId $AdapterInstanceId -ErrorAction SilentlyContinue).Status
    }
    disable_command = $disableResult
    enable_command = $enableResult
    capture = $captureResult
    launch = $launchResult
    script_error = $errorText
    checks = $checks
    passed = $passed
}
$reportPath = Join-Path $EvidenceDir 'verify-no-gpu.json'
$report | ConvertTo-Json -Depth 8 | Set-Content -LiteralPath $reportPath -Encoding UTF8
$report | ConvertTo-Json -Depth 8
if (-not $passed) { throw 'No-GPU verification failed; see verify-no-gpu.json' }