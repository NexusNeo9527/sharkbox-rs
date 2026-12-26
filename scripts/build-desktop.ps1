$ErrorActionPreference = "Stop"

$repoRoot = Resolve-Path "$PSScriptRoot\.."

Write-Host "Building SharkBox RS frontend..." -ForegroundColor Cyan
Push-Location "$repoRoot\apps\desktop"
if (-not (Test-Path "node_modules")) { npm install }
npm run build
if ($LASTEXITCODE -ne 0) { throw "npm run build failed" }
Pop-Location

Write-Host "Building SharkBox RS Tauri desktop release binary (MSVC, custom-protocol)..." -ForegroundColor Cyan
Push-Location "$repoRoot"
cargo build --release -p sharkbox-desktop --features custom-protocol
if ($LASTEXITCODE -ne 0) { throw "cargo build sharkbox-desktop failed" }
cargo build --release -p bs-cli
if ($LASTEXITCODE -ne 0) { throw "cargo build bs-cli failed" }
Pop-Location

$desktopExe = Join-Path $repoRoot "target\release\sharkbox-desktop.exe"
$cliExe = Join-Path $repoRoot "target\release\bs-cli.exe"
if (Test-Path $desktopExe) {
    $mb = [math]::Round((Get-Item $desktopExe).Length / 1MB, 2)
    Write-Host "Done! Desktop: $desktopExe ($mb MB)" -ForegroundColor Green
}
if (Test-Path $cliExe) {
    $mb = [math]::Round((Get-Item $cliExe).Length / 1MB, 2)
    Write-Host "Done! CLI:     $cliExe ($mb MB)" -ForegroundColor Green
}
