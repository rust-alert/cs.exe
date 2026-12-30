param(
    [string]$Wix = 'E:\spark 花火引擎\.acceptance\_tools\wix4\wix.exe',
    [string]$Out = (Join-Path $PSScriptRoot '..\dist\counterstrike-win-x64.msi')
)
$ErrorActionPreference = 'Stop'
if (-not (Test-Path -LiteralPath $Wix)) { throw "WiX 4 not found at $Wix. Install with: dotnet tool install wix --version 4.0.6 --tool-path <dir>" }
Push-Location (Join-Path $PSScriptRoot '..')
try {
    & $Wix build scripts\installer.wxs -o $Out
    if ($LASTEXITCODE -ne 0) { throw "wix build failed with exit code $LASTEXITCODE" }
} finally { Pop-Location }