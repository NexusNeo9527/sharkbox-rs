$ErrorActionPreference = "Stop"

$repoRoot = Resolve-Path "$PSScriptRoot\.."
$exe = Join-Path $repoRoot "target\release\sharkbox-desktop.exe"
if (-not (Test-Path $exe)) {
    Write-Host "Release binary not found, building first..." -ForegroundColor Yellow
    & "$PSScriptRoot\build-desktop.ps1"
}
Start-Process -FilePath $exe
