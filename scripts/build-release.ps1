<#
.SYNOPSIS
  Runs all release checks, builds the Windows x64 release binary, packages the
  portable zip and Inno Setup installer (if ISCC.exe is present), and writes +
  verifies dist\SHA256SUMS.txt.
#>
[CmdletBinding()]
param(
  [switch]$SkipChecks
)

$ErrorActionPreference = 'Stop'
$Root = Resolve-Path (Join-Path $PSScriptRoot '..')
Set-Location $Root

$CargoToml = Get-Content (Join-Path $Root 'Cargo.toml') -Raw
if ($CargoToml -notmatch '(?m)^version\s*=\s*"([^"]+)"') {
  throw 'Could not parse version from Cargo.toml'
}
$Version = $Matches[1]
Write-Host "Building Whytify v$Version..." -ForegroundColor Cyan

if (-not $SkipChecks) {
  Write-Host '==> verify GitHub Action pins'
  & (Join-Path $PSScriptRoot 'verify-action-pins.ps1')
  if ($LASTEXITCODE -ne 0) { throw 'verify-action-pins.ps1 failed' }

  Write-Host '==> CSS freshness check'
  Push-Location (Join-Path $Root 'tools')
  try {
    npm ci
    if ($LASTEXITCODE -ne 0) { throw 'npm ci failed' }
    npm run css
    if ($LASTEXITCODE -ne 0) { throw 'npm run css failed' }
  } finally {
    Pop-Location
  }
  git diff --exit-code -- assets/main.css
  if ($LASTEXITCODE -ne 0) { throw 'assets/main.css is stale; run npm run css in tools/ and commit' }

  Write-Host '==> cargo fmt --all -- --check'
  cargo fmt --all -- --check
  if ($LASTEXITCODE -ne 0) { throw 'cargo fmt failed' }

  Write-Host '==> cargo clippy --locked --all-targets -- -D warnings'
  cargo clippy --locked --all-targets -- -D warnings
  if ($LASTEXITCODE -ne 0) { throw 'cargo clippy failed' }

  Write-Host '==> cargo test --locked'
  cargo test --locked
  if ($LASTEXITCODE -ne 0) { throw 'cargo test failed' }

  Write-Host '==> node --test "tools/js-tests/*.test.mjs"'
  node --test "tools/js-tests/*.test.mjs"
  if ($LASTEXITCODE -ne 0) { throw 'node --test "tools/js-tests/*.test.mjs" failed' }

  Write-Host '==> cargo deny check bans licenses sources'
  cargo deny check bans licenses sources
  if ($LASTEXITCODE -ne 0) { throw 'cargo deny check failed' }

  Write-Host '==> THIRD_PARTY_NOTICES.md check'
  node scripts/gen-notices.mjs --check
  if ($LASTEXITCODE -ne 0) { throw 'gen-notices.mjs --check failed' }
}

Write-Host '==> cargo build --release --locked'
cargo build --release --locked
if ($LASTEXITCODE -ne 0) { throw 'cargo build --release failed' }

$StageRoot = Join-Path $Root 'stage'
$StageApp  = Join-Path $StageRoot 'Whytify'
$DistDir   = Join-Path $Root 'dist'
Remove-Item -Recurse -Force $StageRoot -ErrorAction SilentlyContinue
New-Item -ItemType Directory -Force $StageApp, $DistDir | Out-Null

Copy-Item (Join-Path $Root 'target\release\whytify.exe') $StageApp
Copy-Item (Join-Path $Root 'README.md') $StageApp
Copy-Item (Join-Path $Root 'LICENSE') $StageApp
Copy-Item (Join-Path $Root 'NOTICE.md') $StageApp
Copy-Item (Join-Path $Root 'THIRD_PARTY_NOTICES.md') $StageApp
Copy-Item -Recurse (Join-Path $Root 'licenses') (Join-Path $StageApp 'licenses')

$ZipName = "Whytify-$Version-windows-x64-portable.zip"
$ZipPath = Join-Path $DistDir $ZipName
Remove-Item -Force $ZipPath -ErrorAction SilentlyContinue
Compress-Archive -Path (Join-Path $StageApp '*') -DestinationPath $ZipPath -CompressionLevel Optimal
Write-Host "Created $ZipPath" -ForegroundColor Green

$IsccCandidates = @(
  (Get-Command iscc -ErrorAction SilentlyContinue | Select-Object -ExpandProperty Source -ErrorAction SilentlyContinue),
  (Join-Path $env:LOCALAPPDATA 'Programs\Inno Setup 6\ISCC.exe'),
  (Join-Path ${env:ProgramFiles(x86)} 'Inno Setup 6\ISCC.exe'),
  (Join-Path $env:ProgramFiles 'Inno Setup 6\ISCC.exe')
) | Where-Object { $_ -and (Test-Path $_) }

$Iscc = $IsccCandidates | Select-Object -First 1
if ($Iscc) {
  Write-Host "==> Building installer with $Iscc"
  & $Iscc "/DAppVersion=$Version" "/DStageDir=$StageApp" "/DOutDir=$DistDir" (Join-Path $Root 'installer\whytify.iss')
  if ($LASTEXITCODE -ne 0) { throw 'ISCC.exe failed' }
} else {
  Write-Warning "Inno Setup 6 (ISCC.exe) not found. Install Inno Setup 6 and run:`n  ISCC.exe /DAppVersion=$Version /DStageDir=`"$StageApp`" /DOutDir=`"$DistDir`" `"$(Join-Path $Root 'installer\whytify.iss')`""
}

$Artifacts = Get-ChildItem -Path $DistDir -File | Where-Object { $_.Name -ne 'SHA256SUMS.txt' } | Sort-Object Name
$SumLines = foreach ($f in $Artifacts) {
  $h = (Get-FileHash -Path $f.FullName -Algorithm SHA256).Hash.ToLowerInvariant()
  "$h  $($f.Name)"
}
$SumsPath = Join-Path $DistDir 'SHA256SUMS.txt'
[System.IO.File]::WriteAllText($SumsPath, ($SumLines -join "`n") + "`n", [System.Text.UTF8Encoding]::new($false))

# Verify every line in SHA256SUMS.txt matches Get-FileHash output.
foreach ($line in (Get-Content $SumsPath)) {
  if ($line -notmatch '^([0-9a-f]{64})  (.+)$') { throw "Malformed SHA256SUMS line: $line" }
  $expected = $Matches[1]
  $file = Join-Path $DistDir $Matches[2]
  $actual = (Get-FileHash -Path $file -Algorithm SHA256).Hash.ToLowerInvariant()
  if ($actual -ne $expected) { throw "Checksum mismatch for $($Matches[2]): $actual != $expected" }
}
Write-Host "Verified $SumsPath" -ForegroundColor Green
