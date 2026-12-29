param(
    [Parameter(Mandatory = $true)]
    [string]$TargetDir,
    [string]$ManifestPath = (Join-Path (Resolve-Path (Join-Path $PSScriptRoot "..")).Path "native\skia-nodng\manifest.json"),
    [string]$LocalBundleZip = ""
)

$ErrorActionPreference = "Stop"

function Read-SkiaManifest([string]$Path) {
    if (-not (Test-Path $Path)) {
        throw "Skia no-DNG manifest not found at '$Path'."
    }
    return Get-Content -Path $Path -Raw | ConvertFrom-Json
}

function Resolve-OverrideBundleZip([string]$OverrideZip) {
    if (-not (Test-Path $OverrideZip)) {
        throw "LocalBundleZip '$OverrideZip' does not exist."
    }
    return (Resolve-Path $OverrideZip).Path
}

function Test-BundleHashMatches([string]$ZipPath, [string]$ExpectedSha256) {
    if (-not (Test-Path $ZipPath)) {
        return $false
    }
    $existingHash = (Get-FileHash -Path $ZipPath -Algorithm SHA256).Hash
    return ($existingHash -eq $ExpectedSha256)
}

function Assert-BundleHashMatches([string]$ZipPath, [string]$ExpectedSha256) {
    $actualZipHash = (Get-FileHash -Path $ZipPath -Algorithm SHA256).Hash
    if ($actualZipHash -eq $ExpectedSha256) {
        return
    }
    Remove-Item -Force $ZipPath -ErrorAction SilentlyContinue
    throw "SHA-256 mismatch on skia-nodng-win-x64.zip: expected '$ExpectedSha256', got '$actualZipHash'."
}

function Resolve-VerifiedBundleZip($Manifest, [string]$OverrideZip) {
    if (-not [string]::IsNullOrWhiteSpace($OverrideZip)) {
        return Resolve-OverrideBundleZip -OverrideZip $OverrideZip
    }

    $repoRoot = (Resolve-Path (Join-Path $PSScriptRoot "..")).Path
    $cacheDir = Join-Path $repoRoot ".cache\skia-nodng\$($Manifest.releaseTag)"
    New-Item -ItemType Directory -Force -Path $cacheDir | Out-Null
    $cachedZip = Join-Path $cacheDir "skia-nodng-win-x64.zip"

    if (-not (Test-BundleHashMatches -ZipPath $cachedZip -ExpectedSha256 $Manifest.bundleSha256)) {
        Write-Host "[SkiaNoDng] Downloading $($Manifest.bundleUrl)..." -ForegroundColor Cyan
        Invoke-WebRequest -Uri $Manifest.bundleUrl -OutFile $cachedZip -UseBasicParsing
    }

    Assert-BundleHashMatches -ZipPath $cachedZip -ExpectedSha256 $Manifest.bundleSha256
    return $cachedZip
}

function Replace-TargetSkiaBinaries([string]$ResolvedTarget, [string]$ExtractedDir) {
    $sourceDll = Join-Path $ExtractedDir "libSkiaSharp.dll"

    Get-ChildItem -Path $ResolvedTarget -Recurse -Include "libSkiaSharp.so*", "libSkiaSharp.dylib" -ErrorAction SilentlyContinue |
        Remove-Item -Force

    $rootDll = Join-Path $ResolvedTarget "libSkiaSharp.dll"
    if (Test-Path $rootDll) {
        Get-ChildItem -Path (Join-Path $ResolvedTarget "runtimes") -Recurse -Filter "libSkiaSharp.dll" -ErrorAction SilentlyContinue |
            Remove-Item -Force
        Copy-Item -Force $sourceDll $rootDll
        return 1
    }

    $winX64RuntimeDll = Join-Path $ResolvedTarget "runtimes\win-x64\native\libSkiaSharp.dll"
    Get-ChildItem -Path (Join-Path $ResolvedTarget "runtimes") -Recurse -Filter "libSkiaSharp.dll" -ErrorAction SilentlyContinue |
        Where-Object { $_.FullName -ne $winX64RuntimeDll } |
        Remove-Item -Force

    New-Item -ItemType Directory -Force -Path (Split-Path -Parent $winX64RuntimeDll) | Out-Null
    Copy-Item -Force $sourceDll $winX64RuntimeDll
    return 1
}

if (-not (Test-Path $TargetDir)) {
    throw "TargetDir '$TargetDir' does not exist."
}
$resolvedTarget = (Resolve-Path $TargetDir).Path
$manifest = Read-SkiaManifest -Path $ManifestPath
$zipPath = Resolve-VerifiedBundleZip -Manifest $manifest -OverrideZip $LocalBundleZip

$tempExtract = Join-Path $env:TEMP ("lss-skia-nodng-" + [Guid]::NewGuid().ToString("N"))
New-Item -ItemType Directory -Force -Path $tempExtract | Out-Null
try {
    Expand-Archive -Path $zipPath -DestinationPath $tempExtract -Force
    $extractedDll = Join-Path $tempExtract "libSkiaSharp.dll"
    if (-not (Test-Path $extractedDll)) {
        throw "Extracted bundle '$zipPath' does not contain libSkiaSharp.dll."
    }

    $dllHash = (Get-FileHash -Path $extractedDll -Algorithm SHA256).Hash
    if ($dllHash -ne $manifest.dllSha256) {
        throw "Extracted libSkiaSharp.dll SHA-256 mismatch: expected '$($manifest.dllSha256)', got '$dllHash'."
    }

    $count = Replace-TargetSkiaBinaries -ResolvedTarget $resolvedTarget -ExtractedDir $tempExtract

    $licensesDir = Join-Path $resolvedTarget "licenses"
    New-Item -ItemType Directory -Force -Path $licensesDir | Out-Null
    Copy-Item -Force (Join-Path $tempExtract "THIRD-PARTY-NOTICES-SKIA-NODNG.txt") (Join-Path $licensesDir "THIRD-PARTY-NOTICES-SKIA-NODNG.txt")
    Copy-Item -Force (Join-Path $tempExtract "skia-nodng-provenance.json") (Join-Path $licensesDir "skia-nodng-provenance.json")

    Write-Host "[SkiaNoDng] Installed DNG-free libSkiaSharp.dll ($count target, SHA-256=$dllHash) and notices into '$resolvedTarget'." -ForegroundColor Green
} finally {
    Remove-Item -Recurse -Force $tempExtract -ErrorAction SilentlyContinue
}
