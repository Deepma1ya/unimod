<#Requires -Version 5.1
<#
.SYNOPSIS
  Builds UNIMOD (unless -SkipBuild) and stages the runnable artifact set —
  portable exe, NSIS installer when present, SHA256SUMS and a README — into
  the Publish\ folder at the repo root.

.PARAMETER SkipBuild
  Only stage existing build outputs (used by CI after tauri-action builds).

.EXAMPLE
  .\scripts\publish.ps1
  .\scripts\publish.ps1 -SkipBuild
#>
[CmdletBinding()]
param(
  [switch]$SkipBuild
)

$ErrorActionPreference = "Stop"

$repoRoot = Split-Path -Parent $PSScriptRoot
$publishDir = Join-Path $repoRoot "Publish"
$tauriDir = Join-Path $repoRoot "src-tauri"
$targetDir = Join-Path $tauriDir "target\x86_64-pc-windows-msvc\release"

if (-not $SkipBuild) {
  Write-Host "Building UNIMOD (Tauri, MSVC)…" -ForegroundColor Cyan
  Push-Location $repoRoot
  try {
    $env:RUSTUP_TOOLCHAIN = "stable-x86_64-pc-windows-msvc"
    $env:Path = "$env:USERPROFILE\.cargo\bin;$env:Path"
    $vcvars = "C:\Program Files (x86)\Microsoft Visual Studio\18\BuildTools\VC\Auxiliary\Build\vcvarsall.bat"
    if (Test-Path $vcvars) {
      cmd /c "`"$vcvars`" x64 >nul 2>&1 && npm run tauri build -- --target x86_64-pc-windows-msvc"
    } else {
      npm run tauri build -- --target x86_64-pc-windows-msvc
    }
    if ($LASTEXITCODE -ne 0) { throw "tauri build failed with exit code $LASTEXITCODE" }
  } finally {
    Pop-Location
  }
}

if (-not (Test-Path $targetDir)) {
  throw "Release output not found at $targetDir — run a build first (without -SkipBuild)."
}

# Recreate Publish from scratch so stale artifacts never linger.
if (Test-Path $publishDir) { Remove-Item $publishDir -Recurse -Force }
New-Item -ItemType Directory -Path $publishDir | Out-Null

$exe = Join-Path $targetDir "unimod.exe"
if (-not (Test-Path $exe)) { throw "Portable exe not found: $exe" }
Copy-Item $exe (Join-Path $publishDir "unimod.exe")
Write-Host "  unimod.exe"

$bundleDir = Join-Path $targetDir "bundle\nsis"
$installer = Get-ChildItem $bundleDir -Filter "*-setup.exe" -ErrorAction SilentlyContinue | Select-Object -First 1
if ($installer) {
  Copy-Item $installer.FullName (Join-Path $publishDir $installer.Name)
  Write-Host "  $($installer.Name)"
} else {
  Write-Warning "No NSIS installer found under $bundleDir (portable exe only)."
}

$readme = @"
UNIMOD - Universal single-player game trainer manager
======================================================

Files
-----
unimod.exe                 Portable build. Run directly.
UNIMOD_*-setup.exe         Installer (per-user, NSIS). Preferred on a clean
                           machine: it installs the Microsoft Edge WebView2
                           runtime via the download bootstrapper.

Portable exe requires the WebView2 runtime (present on Windows 11 and most
Windows 10 machines; otherwise install "Microsoft Edge WebView2 Runtime").

Data
----
Catalog + settings : %APPDATA%\com.unimod.app\unimod.db
Trainer cache      : %APPDATA%\com.unimod.app\trainers\

Hotkeys
-------
Alt+M        Toggle in-game overlay
Ctrl+Alt+Q   Panic detach (detach everything)
Ctrl+K       Command palette (in UNIMOD)

Single-player only. UNIMOD refuses memory-writing modes while a known
anti-cheat is running; never use trainers in multiplayer.
"@
Set-Content -Path (Join-Path $publishDir "README.txt") -Value $readme -Encoding UTF8

Get-ChildItem $publishDir -File | Where-Object { $_.Name -ne "SHA256SUMS.txt" } | Sort-Object Name | ForEach-Object {
  $hash = (Get-FileHash $_.FullName -Algorithm SHA256).Hash.ToLowerInvariant()
  "{0}  {1}" -f $hash, $_.Name
} | Set-Content -Path (Join-Path $publishDir "SHA256SUMS.txt") -Encoding ASCII

Write-Host ""
Write-Host "Publish bundle ready:" -ForegroundColor Green
Get-ChildItem $publishDir -File | Sort-Object Name | ForEach-Object {
  "  {0,-42} {1,10:N0} bytes" -f $_.Name, $_.Length
}
