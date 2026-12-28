$ErrorActionPreference = 'Stop'
$Root = (Resolve-Path (Join-Path $PSScriptRoot '..')).Path
Set-Location $Root
$env:TEMP = Join-Path $Root '.build\tmp'
$env:TMP = $env:TEMP
$env:CARGO_TARGET_DIR = Join-Path $Root '.build\rust'
$env:CARGO_HOME = Join-Path $Root '.build\cargo'
New-Item -ItemType Directory -Force $env:TEMP, $env:CARGO_TARGET_DIR, $env:CARGO_HOME | Out-Null
cargo build --locked --features desktop --manifest-path desktop/src-tauri/Cargo.toml
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
Write-Host "Built Windows executable: $env:CARGO_TARGET_DIR\debug\uma.exe"
