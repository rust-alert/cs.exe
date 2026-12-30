param(
    [string]$Msi = (Join-Path $PSScriptRoot '..\dist\counterstrike-win-x64.msi'),
    [string]$OutDir = (Join-Path $PSScriptRoot '..\..\.acceptance\cs7-msi-verify')
)
$ErrorActionPreference = 'Stop'
$Msi = [IO.Path]::GetFullPath($Msi)
$OutDir = [IO.Path]::GetFullPath($OutDir)
if (Test-Path -LiteralPath $OutDir) { Remove-Item -Recurse -Force -LiteralPath $OutDir }
New-Item -ItemType Directory -Force -Path $OutDir | Out-Null
$installDir = Join-Path $OutDir 'install'
$installLog = Join-Path $OutDir 'install.log'
$uninstallLog = Join-Path $OutDir 'uninstall.log'
$proc = Start-Process msiexec.exe -ArgumentList @('/i', "`"$Msi`"", '/qn', '/norestart', "INSTALLFOLDER=`"$installDir`"", '/l*v', "`"$installLog`"") -Wait -PassThru
$installExit = $proc.ExitCode
$exe = Join-Path $installDir 'counterstrike.exe'
$files = @()
if (Test-Path -LiteralPath $installDir) { $files = @(Get-ChildItem -LiteralPath $installDir -File | ForEach-Object { $_.Name } | Sort-Object) }
$sha = if (Test-Path -LiteralPath $exe) { (Get-FileHash -Algorithm SHA256 -LiteralPath $exe).Hash.ToLowerInvariant() } else { '' }
$manifest = if (Test-Path -LiteralPath (Join-Path $installDir 'manifest.json')) { Get-Content -Raw -LiteralPath (Join-Path $installDir 'manifest.json') | ConvertFrom-Json } else { $null }
$doctorStatus = -1
$captureStatus = -1
$capturePng = Join-Path $OutDir 'italy.png'
if (Test-Path -LiteralPath $exe) {
    & $exe doctor *> (Join-Path $OutDir 'doctor.txt')
    $doctorStatus = $LASTEXITCODE
    & $exe capture --map cs_italy --out $capturePng *> (Join-Path $OutDir 'capture.txt')
    $captureStatus = $LASTEXITCODE
}
$uninstallExit = -1
if ($installExit -eq 0) {
    $p2 = Start-Process msiexec.exe -ArgumentList @('/x', "`"$Msi`"", '/qn', '/norestart', '/l*v', "`"$uninstallLog`"") -Wait -PassThru
    $uninstallExit = $p2.ExitCode
}
$remainingExe = Test-Path -LiteralPath $exe
$installSuccessLog = (Test-Path -LiteralPath $installLog) -and ([string](Get-Content -Raw -LiteralPath $installLog)).Contains('MainEngineThread is returning 0')
$uninstallSuccessLog = (Test-Path -LiteralPath $uninstallLog) -and ([string](Get-Content -Raw -LiteralPath $uninstallLog)).Contains('MainEngineThread is returning 0')
$expectedFiles = @('PACKAGE.json', 'README.txt', 'SHA256SUMS.txt', 'counterstrike.exe', 'manifest.json')
$checks = [ordered]@{
    install_exit_0 = ($installExit -eq 0)
    install_log_success = $installSuccessLog
    installed_file_set = (($files.Count -eq $expectedFiles.Count) -and (@($expectedFiles | Where-Object { $files -notcontains $_ }).Count -eq 0))
    installed_sha_matches_manifest = ($sha.Length -eq 64 -and $null -ne $manifest -and $sha -eq $manifest.sha256)
    installed_doctor_exit_0 = ($doctorStatus -eq 0)
    installed_capture_exit_0 = ($captureStatus -eq 0 -and (Test-Path -LiteralPath $capturePng))
    uninstall_exit_0 = ($uninstallExit -eq 0)
    uninstall_log_success = $uninstallSuccessLog
    installed_exe_removed_after_uninstall = (-not $remainingExe)
}
$passed = -not ($checks.Values -contains $false)
$report = [ordered]@{
    schema = 'counterstrike.msi-verify/v1'
    msi = $Msi
    msi_sha256 = (Get-FileHash -Algorithm SHA256 -LiteralPath $Msi).Hash.ToLowerInvariant()
    install_exit = $installExit
    uninstall_exit = $uninstallExit
    exe_sha256 = $sha
    files = $files
    checks = $checks
    passed = $passed
}
$reportPath = Join-Path $OutDir 'verify-msi.json'
$report | ConvertTo-Json -Depth 6 | Set-Content -LiteralPath $reportPath -Encoding utf8
$report | ConvertTo-Json -Depth 6 -Compress
exit $(if ($passed) { 0 } else { 1 })