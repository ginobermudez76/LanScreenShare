param(
    [string]$WorkRoot = (Join-Path $env:TEMP "lss-skia-nodng-build"),
    [string]$OutputDir = (Join-Path $PSScriptRoot "dist"),
    [string]$ReleaseTag = "skia-nodng-4.152.1-r1"
)

$ErrorActionPreference = "Stop"

$SkiaRepoUrl = "https://github.com/mono/skia.git"
$SkiaCommit = "723c5a03a7d18de5fb1a041e6cae2f09c4cb3c7e"
$SkiaSharpVersion = "4.152.1"
$BannedOfficialSha256 = "3DEEAA66897FB0C4EBDA7D85044702B05B7FBFB380DF9BA86DACB82DF2171D3D"

$DepsNoDngPath = Join-Path $PSScriptRoot "DEPS.nodng"
$BaseArgsGnPath = Join-Path $PSScriptRoot "win-x64.args.gn"
$ExpectedExportsPath = Join-Path $PSScriptRoot "expected-exports-4.152.1.txt"
$NoticesPath = Join-Path $PSScriptRoot "THIRD-PARTY-NOTICES-SKIA-NODNG.txt"

function Resolve-ToolchainPaths {
    $vswhere = Join-Path ${env:ProgramFiles(x86)} "Microsoft Visual Studio\Installer\vswhere.exe"
    if (-not (Test-Path $vswhere)) {
        throw "vswhere.exe not found at '$vswhere'."
    }

    $vsInstall = (& $vswhere -latest -products * -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath | Select-Object -First 1)
    if ([string]::IsNullOrWhiteSpace($vsInstall) -or -not (Test-Path $vsInstall)) {
        throw "Visual Studio with VC.Tools.x86.x64 not found."
    }

    $vcvars = Join-Path $vsInstall "VC\Auxiliary\Build\vcvars64.bat"
    $dumpbin = Get-ChildItem -Path (Join-Path $vsInstall "VC\Tools\MSVC") -Recurse -Filter "dumpbin.exe" |
        Where-Object { $_.FullName -match "Hostx64\\x64\\dumpbin\.exe$" } |
        Sort-Object FullName -Descending |
        Select-Object -First 1

    $ninjaCmd = Get-Command "ninja.exe" -ErrorAction SilentlyContinue
    $ninjaPath = if ($ninjaCmd) {
        $ninjaCmd.Source
    } else {
        Join-Path $vsInstall "Common7\IDE\CommonExtensions\Microsoft\CMake\Ninja\ninja.exe"
    }

    $pythonCmd = Get-Command "python.exe" -All -ErrorAction SilentlyContinue |
        Where-Object { $_.Source -notmatch "WindowsApps" } |
        Select-Object -First 1
    if (-not $pythonCmd) {
        throw "Real CPython python.exe not found on PATH."
    }

    return @{
        VsInstall = $vsInstall
        VcDir     = (Join-Path $vsInstall "VC") -replace '\\', '/'
        VcVars    = $vcvars
        Dumpbin   = $dumpbin.FullName
        Ninja     = $ninjaPath
        Python    = $pythonCmd.Source
        PythonDir = (Split-Path -Parent $pythonCmd.Source)
    }
}

function Sync-SkiaCheckout([string]$SkiaDir, [hashtable]$Tools) {
    New-Item -ItemType Directory -Force -Path $SkiaDir | Out-Null
    Push-Location $SkiaDir
    try {
        if (-not (Test-Path ".git")) {
            & git init
            & git remote add origin $SkiaRepoUrl
        }
        & git fetch --depth 1 origin $SkiaCommit
        if ($LASTEXITCODE -ne 0) { throw "git fetch mono/skia failed." }
        & git checkout --force FETCH_HEAD
        if ($LASTEXITCODE -ne 0) { throw "git checkout FETCH_HEAD failed." }

        $actualHead = (& git rev-parse HEAD).Trim()
        if ($actualHead -ne $SkiaCommit) {
            throw "Unexpected mono/skia commit '$actualHead' (expected '$SkiaCommit')."
        }

        Copy-Item -Force $DepsNoDngPath (Join-Path $SkiaDir "DEPS.nodng")
        $env:GIT_SYNC_DEPS_PATH = Join-Path $SkiaDir "DEPS.nodng"
        $env:GIT_SYNC_DEPS_SKIP_EMSDK = "1"
        & $Tools.Python "tools\git-sync-deps"
        if ($LASTEXITCODE -ne 0) { throw "tools/git-sync-deps failed." }
    } finally {
        Pop-Location
    }

    if (Test-Path (Join-Path $SkiaDir "third_party\externals\dng_sdk")) {
        throw "SECURITY/LICENSE GATE FAILED: third_party/externals/dng_sdk exists on disk."
    }
    if (Test-Path (Join-Path $SkiaDir "third_party\externals\piex")) {
        throw "SECURITY/LICENSE GATE FAILED: third_party/externals/piex exists on disk."
    }
}

function New-CorrespondingSourceArchive([string]$SkiaDir, [string]$ArchivePath) {
    $recipeDir = Join-Path $SkiaDir "lanscreenshare-build-recipe"
    New-Item -ItemType Directory -Force -Path $recipeDir | Out-Null
    Copy-Item -Force $DepsNoDngPath (Join-Path $recipeDir "DEPS.nodng")
    Copy-Item -Force $BaseArgsGnPath (Join-Path $recipeDir "win-x64.args.gn")
    Copy-Item -Force $ExpectedExportsPath (Join-Path $recipeDir "expected-exports-4.152.1.txt")
    Copy-Item -Force $NoticesPath (Join-Path $recipeDir "THIRD-PARTY-NOTICES-SKIA-NODNG.txt")
    Copy-Item -Force $PSCommandPath (Join-Path $recipeDir "Build-SkiaNoDng.ps1")

    if (Test-Path $ArchivePath) { Remove-Item -Force $ArchivePath }
    $parentDir = Split-Path -Parent $SkiaDir
    $leafName = Split-Path -Leaf $SkiaDir
    & tar.exe -czf $ArchivePath `
        --exclude=".git" `
        --exclude="out" `
        --exclude="bin/gn.exe" `
        --exclude="third_party/gn" `
        -C $parentDir $leafName
    if ($LASTEXITCODE -ne 0) { throw "Failed to create Corresponding Source tar.gz archive." }
}

function Invoke-GnAndCompile([string]$SkiaDir, [hashtable]$Tools) {
    $outRel = "out/windows/x64"
    $outAbs = Join-Path $SkiaDir "out\windows\x64"
    New-Item -ItemType Directory -Force -Path $outAbs | Out-Null

    $baseArgs = [System.IO.File]::ReadAllText($BaseArgsGnPath).Trim()
    $effectiveArgs = "$baseArgs`nwin_vc = `"$($Tools.VcDir)`"`n"
    [System.IO.File]::WriteAllText((Join-Path $outAbs "args.gn"), $effectiveArgs, [System.Text.UTF8Encoding]::new($false))

    $gnExe = Join-Path $SkiaDir "bin\gn.exe"
    $env:PATH = "$($Tools.PythonDir);$env:PATH"

    Push-Location $SkiaDir
    try {
        & $gnExe gen $outRel "--script-executable=$($Tools.Python)"
        if ($LASTEXITCODE -ne 0) { throw "gn gen failed." }

        $gnDeps = & $gnExe desc $outRel "//:SkiaSharp" deps --all "--script-executable=$($Tools.Python)"
        if ($LASTEXITCODE -ne 0) { throw "gn desc failed." }
        $forbiddenGn = @($gnDeps | Select-String -Pattern "dng|piex")
        if ($forbiddenGn.Count -gt 0) {
            throw "GN GRAPH GATE FAILED: Found DNG/PIEX targets in //:SkiaSharp closure: $($forbiddenGn -join '; ')"
        }

        $ninjaInputs = & $Tools.Ninja -C $outAbs -t inputs SkiaSharp
        if ($LASTEXITCODE -ne 0) { throw "ninja -t inputs failed." }
        $forbiddenInputs = @($ninjaInputs | Select-String -Pattern "dng|piex|SkRaw")
        if ($forbiddenInputs.Count -gt 0) {
            throw "NINJA INPUT GATE FAILED: Found DNG/PIEX/SkRaw inputs: $($forbiddenInputs -join '; ')"
        }

        $env:VSLANG = "1033"
        $sw = [System.Diagnostics.Stopwatch]::StartNew()
        & cmd.exe /c "`"$($Tools.VcVars)`" && `"$($Tools.Ninja)`" -C `"$outAbs`" SkiaSharp"
        if ($LASTEXITCODE -ne 0) { throw "Ninja compilation failed with exit code $LASTEXITCODE." }
        $sw.Stop()

        return @{
            DllPath          = Join-Path $outAbs "libSkiaSharp.dll"
            PdbPath          = Join-Path $outAbs "libSkiaSharp.pdb"
            GnDepsCount      = $gnDeps.Count
            NinjaInputsCount = $ninjaInputs.Count
            CompileSeconds   = [math]::Round($sw.Elapsed.TotalSeconds, 1)
        }
    } finally {
        Pop-Location
    }
}

function Assert-BinaryAbiAndDngAbsence([string]$DllPath, [hashtable]$Tools) {
    $dllHash = (Get-FileHash -Path $DllPath -Algorithm SHA256).Hash
    if ($dllHash -eq $BannedOfficialSha256) {
        throw "ABI GATE FAILED: Output hash matches banned official NuGet DLL."
    }

    $actualExports = & $Tools.Dumpbin /exports $DllPath | ForEach-Object {
        if ($_ -match '^\s+\d+\s+[0-9A-F]+\s+[0-9A-F]+\s+(\S+)') { $Matches[1] }
    } | Sort-Object
    $expectedExports = Get-Content $ExpectedExportsPath | Where-Object { -not [string]::IsNullOrWhiteSpace($_) } | Sort-Object

    $missing = @($expectedExports | Where-Object { $actualExports -notcontains $_ })
    $added = @($actualExports | Where-Object { $expectedExports -notcontains $_ })
    if ($missing.Count -gt 0 -or $added.Count -gt 0) {
        throw "ABI EXPORT GATE FAILED: missing=$($missing.Count) ($($missing -join ',')), added=$($added.Count) ($($added -join ','))"
    }

    $depDump = (& $Tools.Dumpbin /dependents $DllPath) -join "`n"
    if ($depDump -match "VCRUNTIME|MSVCP|ucrtbase") {
        throw "ABI DEPENDENTS GATE FAILED: Unexpected dynamic CRT dependency in libSkiaSharp.dll:`n$depDump"
    }

    $asciiText = [System.Text.Encoding]::ASCII.GetString([System.IO.File]::ReadAllBytes($DllPath))
    $forbiddenMarkers = @("dng_negative", "dng_host", "dng_info", "DefloatStage2", "SkRawCodec", "piex::")
    foreach ($marker in $forbiddenMarkers) {
        if ($asciiText.Contains($marker)) {
            throw "BINARY MARKER GATE FAILED: Forbidden marker '$marker' found inside '$DllPath'."
        }
    }

    return @{
        Sha256      = $dllHash
        SizeBytes   = (Get-Item $DllPath).Length
        ExportCount = $actualExports.Count
    }
}

Write-Host "[1/5] Resolving Visual Studio C++ x64 toolchain, Ninja, and Python..." -ForegroundColor Cyan
$tools = Resolve-ToolchainPaths
$skiaDir = Join-Path $WorkRoot "skia"
New-Item -ItemType Directory -Force -Path $OutputDir | Out-Null

Write-Host "[2/5] Syncing mono/skia @ $SkiaCommit without dng_sdk or piex..." -ForegroundColor Cyan
Sync-SkiaCheckout -SkiaDir $skiaDir -Tools $tools

$sourceTarPath = Join-Path $OutputDir "skia-nodng-$SkiaSharpVersion-corresponding-source.tar.gz"
Write-Host "[3/5] Packaging AGPLv3 Corresponding Source archive ($sourceTarPath)..." -ForegroundColor Cyan
New-CorrespondingSourceArchive -SkiaDir $skiaDir -ArchivePath $sourceTarPath
$sourceTarHash = (Get-FileHash -Path $sourceTarPath -Algorithm SHA256).Hash

Write-Host "[4/5] Running GN graph verification and compiling libSkiaSharp.dll (win-x64 Release)..." -ForegroundColor Cyan
$buildInfo = Invoke-GnAndCompile -SkiaDir $skiaDir -Tools $tools

Write-Host "[5/5] Verifying PE ABI exports (990 symbols), static CRT, and zero DNG markers..." -ForegroundColor Cyan
$abiInfo = Assert-BinaryAbiAndDngAbsence -DllPath $buildInfo.DllPath -Tools $tools

$bundleStage = Join-Path $WorkRoot "bundle-stage"
if (Test-Path $bundleStage) { Remove-Item -Recurse -Force $bundleStage }
New-Item -ItemType Directory -Force -Path $bundleStage | Out-Null

$provenance = [ordered]@{
    releaseTag                = $ReleaseTag
    skiaSharpVersion          = $SkiaSharpVersion
    skiaRepository            = $SkiaRepoUrl
    skiaCommit                = $SkiaCommit
    targetRid                 = "win-x64"
    skiaUseDngSdk             = $false
    skiaUsePiex               = $false
    dllFileName               = "libSkiaSharp.dll"
    dllSizeBytes              = $abiInfo.SizeBytes
    dllSha256                 = $abiInfo.Sha256
    exportedSymbolCount       = $abiInfo.ExportCount
    gnTargetClosureCount      = $buildInfo.GnDepsCount
    ninjaInputCount           = $buildInfo.NinjaInputsCount
    compileSeconds            = $buildInfo.CompileSeconds
    correspondingSourceFile   = (Split-Path -Leaf $sourceTarPath)
    correspondingSourceSha256 = $sourceTarHash
    bannedOfficialNuGetSha256 = $BannedOfficialSha256
    builtAtUtc                = (Get-Date).ToUniversalTime().ToString("o")
    githubRunUrl              = if ($env:GITHUB_SERVER_URL -and $env:GITHUB_REPOSITORY -and $env:GITHUB_RUN_ID) {
        "$($env:GITHUB_SERVER_URL)/$($env:GITHUB_REPOSITORY)/actions/runs/$($env:GITHUB_RUN_ID)"
    } else {
        "local"
    }
}

$provenanceJson = $provenance | ConvertTo-Json -Depth 5
$provenanceOutPath = Join-Path $OutputDir "skia-nodng-provenance.json"
[System.IO.File]::WriteAllText($provenanceOutPath, $provenanceJson, [System.Text.UTF8Encoding]::new($false))

Copy-Item -Force $buildInfo.DllPath (Join-Path $bundleStage "libSkiaSharp.dll")
Copy-Item -Force $NoticesPath (Join-Path $bundleStage "THIRD-PARTY-NOTICES-SKIA-NODNG.txt")
Copy-Item -Force $provenanceOutPath (Join-Path $bundleStage "skia-nodng-provenance.json")

$zipPath = Join-Path $OutputDir "skia-nodng-win-x64.zip"
if (Test-Path $zipPath) { Remove-Item -Force $zipPath }
Compress-Archive -Path (Join-Path $bundleStage "*") -DestinationPath $zipPath -Force
$zipHash = (Get-FileHash -Path $zipPath -Algorithm SHA256).Hash

Write-Host "SUCCESS: Built and verified DNG-free libSkiaSharp.dll" -ForegroundColor Green
Write-Host "  DLL SHA-256 : $($abiInfo.Sha256) ($($abiInfo.SizeBytes) bytes)"
Write-Host "  ZIP SHA-256 : $zipHash ($zipPath)"
Write-Host "  SRC SHA-256 : $sourceTarHash ($sourceTarPath)"
