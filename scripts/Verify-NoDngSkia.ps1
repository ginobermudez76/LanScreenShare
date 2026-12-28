param(
    [Parameter(Mandatory = $true)]
    [string]$TargetDir,
    [string]$ManifestPath = (Join-Path (Resolve-Path (Join-Path $PSScriptRoot "..")).Path "native\skia-nodng\manifest.json")
)

$ErrorActionPreference = "Stop"

function Assert-NoUnapprovedRidBinaries([string]$Root) {
    $foreign = @(Get-ChildItem -Path $Root -Recurse -Include "libSkiaSharp.so*", "libSkiaSharp.dylib" -ErrorAction SilentlyContinue)
    if ($foreign.Count -gt 0) {
        $paths = ($foreign | ForEach-Object { $_.FullName }) -join ", "
        throw "GATE FAILED: Unapproved non-Windows Skia binaries present in staging: $paths"
    }

    $otherWinArch = @(Get-ChildItem -Path $Root -Recurse -Filter "libSkiaSharp.dll" -ErrorAction SilentlyContinue |
        Where-Object { $_.FullName -match "runtimes\\win-(x86|arm64)\\" })
    if ($otherWinArch.Count -gt 0) {
        $paths = ($otherWinArch | ForEach-Object { $_.FullName }) -join ", "
        throw "GATE FAILED: Unapproved non-x64 Windows Skia binaries present in staging: $paths"
    }
}

function Assert-ApprovedDllHashAndNoDngMarkers([string]$DllPath, $Manifest) {
    $hash = (Get-FileHash -Path $DllPath -Algorithm SHA256).Hash
    if ($hash -eq $Manifest.bannedOfficialNuGetSha256) {
        throw "GATE FAILED: '$DllPath' matches banned official DNG-bearing NuGet libSkiaSharp.dll ($hash)."
    }
    if ($hash -ne $Manifest.dllSha256) {
        throw "GATE FAILED: '$DllPath' SHA-256 '$hash' does not match approved manifest SHA-256 '$($Manifest.dllSha256)'."
    }

    $ascii = [System.Text.Encoding]::ASCII.GetString([System.IO.File]::ReadAllBytes($DllPath))
    $forbidden = @("dng_negative", "dng_host", "dng_info", "DefloatStage2", "SkRawCodec", "piex::")
    foreach ($marker in $forbidden) {
        if ($ascii.Contains($marker)) {
            throw "GATE FAILED: Forbidden DNG/RAW marker '$marker' detected inside '$DllPath'."
        }
    }
}

function Assert-LegalNoticesPresent([string]$Root) {
    $noticesFile = Join-Path $Root "licenses\THIRD-PARTY-NOTICES-SKIA-NODNG.txt"
    $provFile = Join-Path $Root "licenses\skia-nodng-provenance.json"
    if (-not (Test-Path $noticesFile) -or (Get-Item $noticesFile).Length -lt 1024) {
        throw "GATE FAILED: Missing or incomplete '$noticesFile'."
    }
    if (-not (Test-Path $provFile) -or (Get-Item $provFile).Length -lt 128) {
        throw "GATE FAILED: Missing or incomplete '$provFile'."
    }

    $noticesText = [System.IO.File]::ReadAllText($noticesFile)
    if (-not $noticesText.Contains("Independent JPEG Group")) {
        throw "GATE FAILED: '$noticesFile' is missing required Independent JPEG Group attribution."
    }
}

if (-not (Test-Path $TargetDir)) {
    throw "TargetDir '$TargetDir' does not exist."
}
if (-not (Test-Path $ManifestPath)) {
    throw "ManifestPath '$ManifestPath' does not exist."
}

$resolvedRoot = (Resolve-Path $TargetDir).Path
$manifest = Get-Content -Path $ManifestPath -Raw | ConvertFrom-Json

Assert-NoUnapprovedRidBinaries -Root $resolvedRoot

$dlls = @(Get-ChildItem -Path $resolvedRoot -Recurse -Filter "libSkiaSharp.dll" -ErrorAction SilentlyContinue)
if ($dlls.Count -eq 0) {
    throw "GATE FAILED: No libSkiaSharp.dll found inside '$resolvedRoot'."
}

foreach ($dll in $dlls) {
    Assert-ApprovedDllHashAndNoDngMarkers -DllPath $dll.FullName -Manifest $manifest
}

Assert-LegalNoticesPresent -Root $resolvedRoot
Write-Host "[SkiaNoDng] VERIFIED: $($dlls.Count) libSkiaSharp.dll file(s) in '$resolvedRoot' match approved DNG-free SHA-256 ($($manifest.dllSha256)), 0 DNG markers, notices present." -ForegroundColor Green
