param(
    [ValidateSet('x64', 'arm64')]
    [string]$Architecture = 'x64',
    [switch]$IncludeMsi
)

$ErrorActionPreference = 'Stop'
$Root = (Resolve-Path (Join-Path $PSScriptRoot '..')).Path
$Build = Join-Path $Root '.build'
$Target = if ($Architecture -eq 'arm64') { 'aarch64-pc-windows-msvc' } else { 'x86_64-pc-windows-msvc' }
$Bundles = if ($IncludeMsi) { 'nsis,msi' } else { 'nsis' }
$Tools = Join-Path $Build 'windows-tools'
$Tauri = Join-Path $Tools 'node_modules\.bin\tauri.cmd'
$Products = Join-Path $Build "products\windows-$Architecture"

foreach ($Command in @('cargo', 'npm.cmd')) {
    if (-not (Get-Command $Command -ErrorAction SilentlyContinue)) {
        throw "$Command is required to build the Windows installer."
    }
}

$env:TEMP = Join-Path $Build 'tmp'
$env:TMP = $env:TEMP
$env:CARGO_TARGET_DIR = Join-Path $Build 'rust'
$env:CARGO_HOME = Join-Path $Build 'cargo'
$env:npm_config_cache = Join-Path $Build 'npm-cache'
New-Item -ItemType Directory -Force $env:TEMP, $env:CARGO_TARGET_DIR, $env:CARGO_HOME, $Tools, $Products | Out-Null

if (-not (Test-Path $Tauri)) {
    & npm.cmd install --prefix $Tools --no-save --no-package-lock '@tauri-apps/cli@2.9.6'
    if ($LASTEXITCODE -ne 0) { throw 'Tauri CLI installation failed.' }
}

Push-Location (Join-Path $Root 'desktop')
try {
    & $Tauri build --target $Target --features desktop,custom-protocol --bundles $Bundles -- --locked
    if ($LASTEXITCODE -ne 0) { throw 'Windows installer build failed.' }
} finally {
    Pop-Location
}

$BundleRoot = Join-Path $env:CARGO_TARGET_DIR "$Target\release\bundle"
$Installers = @(Get-ChildItem (Join-Path $BundleRoot 'nsis') -Filter '*-setup.exe' -File)
if ($IncludeMsi) {
    $Installers += @(Get-ChildItem (Join-Path $BundleRoot 'msi') -Filter '*.msi' -File)
}
if ($Installers.Count -eq 0) { throw 'No Windows installer was produced.' }
foreach ($Installer in $Installers) {
    Copy-Item $Installer.FullName $Products -Force
    Write-Host "Built: $(Join-Path $Products $Installer.Name)"
}
Write-Host 'The installer registers an uninstaller in Windows Installed apps.'
