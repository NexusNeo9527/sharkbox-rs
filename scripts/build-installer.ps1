param(
    [string]$Bundles = "msi,nsis"
)

$ErrorActionPreference = "Stop"

$repoRoot = (Resolve-Path "$PSScriptRoot\..").Path
$buildRoot = $repoRoot
$substDrive = $null

try {
    # WiX 3.x (candle.exe / light.exe) and NSIS can choke on non-ASCII paths.
    # Map a temporary drive letter if the workspace path contains non-ASCII characters.
    if ($repoRoot -match '[^\x00-\x7F]') {
        $used = (Get-PSDrive -PSProvider FileSystem | Select-Object -ExpandProperty Name)
        foreach ($letter in @('S', 'T', 'U', 'V', 'W', 'X', 'Y', 'Z', 'R', 'Q', 'P')) {
            if ($used -notcontains $letter) {
                $substDrive = "${letter}:"
                break
            }
        }
        if (-not $substDrive) {
            throw "No free drive letter available to map ASCII build path."
        }
        Write-Host "Mapping ASCII build drive $substDrive -> $repoRoot" -ForegroundColor Yellow
        subst $substDrive "$repoRoot"
        if ($LASTEXITCODE -ne 0) {
            throw "subst $substDrive failed with exit code $LASTEXITCODE"
        }
        $buildRoot = "$substDrive\"
    }

    Write-Host "[1/4] Installing frontend dependencies & building frontend..." -ForegroundColor Cyan
    Push-Location (Join-Path $buildRoot "apps\desktop")
    if (-not (Test-Path "node_modules\@tauri-apps\cli")) {
        npm install
        if ($LASTEXITCODE -ne 0) { throw "npm install failed" }
    }
    npm run build
    if ($LASTEXITCODE -ne 0) { throw "npm run build failed" }
    Pop-Location

    Write-Host "[2/4] Building bs-cli release binary..." -ForegroundColor Cyan
    Push-Location $buildRoot
    cargo build --release -p bs-cli
    if ($LASTEXITCODE -ne 0) { throw "cargo build --release -p bs-cli failed" }
    Pop-Location

    Write-Host "[3/4] Building Tauri installer bundles ($Bundles)..." -ForegroundColor Cyan
    $bundleCleanRoot = Join-Path $repoRoot "target\release\bundle"
    foreach ($sub in @("msi", "nsis")) {
        $subDir = Join-Path $bundleCleanRoot $sub
        if (Test-Path $subDir) {
            Get-ChildItem $subDir -File | Where-Object { $_.Extension -in @('.msi', '.exe') } | Remove-Item -Force
        }
    }
    Push-Location (Join-Path $buildRoot "apps\desktop")
    npx tauri build --bundles $Bundles
    if ($LASTEXITCODE -ne 0) { throw "tauri build failed" }
    Pop-Location

    Write-Host "[4/4] Collecting release artifacts into dist-release/..." -ForegroundColor Cyan
    $outDir = Join-Path $repoRoot "dist-release"
    if (Test-Path $outDir) { Remove-Item -Recurse -Force $outDir }
    New-Item -ItemType Directory -Force -Path $outDir | Out-Null

    $bundleRoot = Join-Path $repoRoot "target\release\bundle"
    $artifacts = @()

    $desktopExe = Join-Path $repoRoot "target\release\sharkbox-desktop.exe"
    $cliExe = Join-Path $repoRoot "target\release\bs-cli.exe"
    foreach ($f in @($desktopExe, $cliExe)) {
        if (Test-Path $f) {
            $dst = Join-Path $outDir (Split-Path $f -Leaf)
            Copy-Item -Force $f $dst
            $artifacts += $dst
        }
    }

    foreach ($sub in @("msi", "nsis")) {
        $subDir = Join-Path $bundleRoot $sub
        if (Test-Path $subDir) {
            Get-ChildItem $subDir -File | Where-Object { $_.Extension -in @('.msi', '.exe') } | ForEach-Object {
                $dst = Join-Path $outDir $_.Name
                Copy-Item -Force $_.FullName $dst
                $artifacts += $dst
            }
        }
    }

    $sums = @()
    foreach ($a in $artifacts) {
        $hash = (Get-FileHash -Algorithm SHA256 $a).Hash.ToLower()
        $name = Split-Path $a -Leaf
        $mb = [math]::Round((Get-Item $a).Length / 1MB, 2)
        $sums += "$hash  $name"
        Write-Host ("  - {0} ({1} MB)" -f $name, $mb) -ForegroundColor Green
    }
    $sumsPath = Join-Path $outDir "SHA256SUMS.txt"
    Set-Content -Path $sumsPath -Value ($sums -join "`n") -Encoding ascii
    Write-Host "Wrote $sumsPath" -ForegroundColor Green
}
finally {
    if ($substDrive) {
        Write-Host "Removing temporary drive mapping $substDrive..." -ForegroundColor Yellow
        subst $substDrive /D | Out-Null
    }
}
